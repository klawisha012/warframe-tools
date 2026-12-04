//! Precomputed 2D `Kinodynamic Reachability Table` (ADR-0023, #121 / #122).
//!
//! Flat `33 x 57` (`1881` cells, ~30 KB) LUT over `(dy in [-6.0, +10.0] m, dxz in [0.0, 28.0] m)`
//! with `0.5 m` step, integrating `PhysicsModel` trajectories for parkour combos plus analytical
//! `VoidSling` and `Flight3D` when enabled by `ReachabilityCapabilities`.

use std::sync::OnceLock;

use crate::physics::PhysicsModel;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum ReachCombo {
    #[default]
    None = 0,
    BulletJump = 1,
    BjAirRoll = 2,
    BjDoubleJump = 3,
    BjDoubleJumpAirRoll = 4,
    VoidSling = 5,
    Flight3D = 6,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReachEntry {
    pub min_time_s: f32,
    pub pitch_rad: f32,
    pub apex_y_m: f32,
    pub combo: ReachCombo,
    pub flags: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReachabilityCapabilities {
    pub speed_scale: f32,
    pub allow_void_sling: bool,
    pub allow_flight_3d: bool,
    pub flight_speed_m_s: f32,
    pub sling_range_m: f32,
}

impl Default for ReachabilityCapabilities {
    fn default() -> Self {
        Self {
            speed_scale: 1.0,
            allow_void_sling: false,
            allow_flight_3d: false,
            flight_speed_m_s: 20.0,
            sling_range_m: 20.0,
        }
    }
}

pub const DY_MIN: f32 = -6.0;
pub const DY_MAX: f32 = 10.0;
pub const DXZ_MAX: f32 = 28.0;
pub const GRID_STEP: f32 = 0.5;
pub const DY_ROWS: usize = 33;
pub const DXZ_COLS: usize = 57;

const SIM_DT: f32 = 0.015;
const MAX_STEPS: usize = 160;
const PITCH_MIN_DEG: f32 = -20.0;
const PITCH_STEP_DEG: f32 = 2.5;
const PITCH_COUNT: usize = 43; // -20.0 deg ..= +85.0 deg
const MAX_PITCH_RAD: f32 = 1.48;
const TIE_EPS_S: f32 = 0.025;

#[derive(Clone, Debug)]
pub struct ReachabilityTable {
    caps: ReachabilityCapabilities,
    ground_spd: f32,
    max_climb: f32,
    cells: Vec<ReachEntry>,
}

#[inline]
fn record_cell(
    cells: &mut [ReachEntry],
    x: f32,
    y: f32,
    t: f32,
    pitch_rad: f32,
    apex_y_m: f32,
    combo: ReachCombo,
) {
    if x < -0.25 || x > DXZ_MAX + 0.25 || y < DY_MIN - 1e-3 || y > DY_MAX + 0.25 {
        return;
    }
    // Floor on `y` ensures `cell_dy <= y <= apex_y_m` (never claims a cell above true apex).
    let r = ((y - DY_MIN + 1e-3) / GRID_STEP)
        .floor()
        .clamp(0.0, (DY_ROWS - 1) as f32) as usize;
    let c = (x / GRID_STEP).round().clamp(0.0, (DXZ_COLS - 1) as f32) as usize;
    let cell = &mut cells[r * DXZ_COLS + c];
    let better = cell.combo == ReachCombo::None
        || t + TIE_EPS_S < cell.min_time_s
        || ((t - cell.min_time_s).abs() <= TIE_EPS_S
            && ((combo as u8) < (cell.combo as u8)
                || (combo == cell.combo && t < cell.min_time_s)));
    if better {
        *cell = ReachEntry {
            min_time_s: t,
            pitch_rad,
            apex_y_m,
            combo,
            flags: 0,
        };
    }
}

/// Integrates one 2D parkour trajectory using `PhysicsModel` air kinematics and stamps cells.
/// Returns the peak `y` (`apex_y_m`) reached by the trajectory.
fn simulate_combo(
    cells: &mut [ReachEntry],
    m: &PhysicsModel,
    pitch: f32,
    combo: ReachCombo,
    air_ctrl_sign: f32,
    dj_vx_mult: f32,
) -> f32 {
    let v0 = m.bj_launch([1.0, 0.0], pitch);
    let mut x = 0.0f32;
    let mut y = 0.0f32;
    let mut vx = v0[0];
    let mut vy = v0[1];
    let mut t = 0.0f32;
    let mut apex_y = 0.0f32;
    let mut jumped = false;
    let mut rolled = false;

    let drag = (1.0 - m.air_drag * SIM_DT).max(0.0);
    let air_ctrl = m.air_control * air_ctrl_sign;
    let mut pts = [(0.0f32, 0.0f32, 0.0f32, false); MAX_STEPS];
    let mut n = 0usize;

    for _ in 0..MAX_STEPS {
        match combo {
            ReachCombo::BulletJump => {}
            ReachCombo::BjAirRoll => {
                if !rolled && vy <= m.air_roll_vy {
                    rolled = true;
                    vx += m.air_roll_boost;
                    vy = vy.min(m.air_roll_vy);
                }
            }
            ReachCombo::BjDoubleJump => {
                if !jumped && vy <= 0.0 {
                    jumped = true;
                    vx *= dj_vx_mult;
                    vy = vy.max(m.double_jump_vv);
                }
            }
            ReachCombo::BjDoubleJumpAirRoll => {
                if !jumped && vy <= 0.0 {
                    jumped = true;
                    vx *= dj_vx_mult;
                    vy = vy.max(m.double_jump_vv);
                } else if jumped && !rolled && vy <= m.air_roll_vy {
                    rolled = true;
                    vx += m.air_roll_boost;
                    vy = vy.min(m.air_roll_vy);
                }
            }
            ReachCombo::None | ReachCombo::VoidSling | ReachCombo::Flight3D => break,
        }

        vx = vx * drag + air_ctrl * SIM_DT;
        let vy0 = vy;
        let vy1 = vy0 - m.gravity * SIM_DT;
        vy = vy1;
        x += vx * SIM_DT;
        y += 0.5 * (vy0 + vy1) * SIM_DT;
        t += SIM_DT;
        apex_y = apex_y.max(y);

        let active = match combo {
            ReachCombo::BulletJump => true,
            ReachCombo::BjAirRoll => rolled,
            ReachCombo::BjDoubleJump => jumped,
            ReachCombo::BjDoubleJumpAirRoll => rolled,
            _ => false,
        };
        pts[n] = (x, y, t, active);
        n += 1;

        if y < DY_MIN - 0.5 || x > DXZ_MAX + 0.5 || x < -0.5 {
            break;
        }
    }

    for &(px, py, pt, active) in &pts[..n] {
        if active {
            record_cell(cells, px, py, pt, pitch, apex_y, combo);
        }
    }
    apex_y
}

/// Fills narrow interior horizontal discretization gaps within each `dy` row
/// strictly between two already-reachable parkour cells (never extends height or max range).
fn fill_interior_gaps(cells: &mut [ReachEntry]) {
    const MAX_GAP: usize = 4;
    for r in 0..DY_ROWS {
        let row = &mut cells[r * DXZ_COLS..(r + 1) * DXZ_COLS];
        let mut last: Option<usize> = None;
        for c in 0..DXZ_COLS {
            if row[c].combo != ReachCombo::None {
                if let Some(prev) = last {
                    let gap = c - prev - 1;
                    if gap >= 1 && gap <= MAX_GAP {
                        let a = row[prev];
                        let b = row[c];
                        let combo = if (a.combo as u8) >= (b.combo as u8) {
                            a.combo
                        } else {
                            b.combo
                        };
                        let span = (c - prev) as f32;
                        for k in 1..=gap {
                            let w = k as f32 / span;
                            row[prev + k] = ReachEntry {
                                min_time_s: a.min_time_s + (b.min_time_s - a.min_time_s) * w,
                                pitch_rad: a.pitch_rad + (b.pitch_rad - a.pitch_rad) * w,
                                apex_y_m: a.apex_y_m.min(b.apex_y_m),
                                combo,
                                flags: 0,
                            };
                        }
                    }
                }
                last = Some(c);
            }
        }
    }
}

impl ReachabilityTable {
    pub fn build(model: &PhysicsModel, caps: ReachabilityCapabilities) -> Self {
        let s = caps.speed_scale.clamp(0.7, 2.5);
        let sv = s.min(1.5);
        let mut scaled = *model;
        scaled.bj_vh *= s;
        scaled.bj_vv *= sv;
        scaled.bj_pitch_vv *= sv;
        scaled.air_roll_boost *= s;
        scaled.sprint_speed *= s;

        let mut cells = vec![ReachEntry::default(); DY_ROWS * DXZ_COLS];
        let mut max_climb = 0.0f32;

        for i in 0..PITCH_COUNT {
            let deg = PITCH_MIN_DEG + i as f32 * PITCH_STEP_DEG;
            let pitch = deg.to_radians().min(MAX_PITCH_RAD);

            let a_bj = simulate_combo(&mut cells, &scaled, pitch, ReachCombo::BulletJump, 1.0, 1.0);
            let a_ar = simulate_combo(&mut cells, &scaled, pitch, ReachCombo::BjAirRoll, 1.0, 1.0);
            let a_dj =
                simulate_combo(&mut cells, &scaled, pitch, ReachCombo::BjDoubleJump, 1.0, 1.0);
            let a_djar = simulate_combo(
                &mut cells,
                &scaled,
                pitch,
                ReachCombo::BjDoubleJumpAirRoll,
                1.0,
                1.0,
            );
            max_climb = max_climb.max(a_bj).max(a_ar).max(a_dj).max(a_djar);

            // Steep climbs can air-brake (K_S) or brake/redirect DoubleJump to land on tight ledges.
            if deg >= 55.0 {
                let a_brk =
                    simulate_combo(&mut cells, &scaled, pitch, ReachCombo::BulletJump, -1.0, 1.0);
                let a_in = simulate_combo(
                    &mut cells,
                    &scaled,
                    pitch,
                    ReachCombo::BjDoubleJump,
                    -1.0,
                    -0.5,
                );
                let a_bdj1 = simulate_combo(
                    &mut cells,
                    &scaled,
                    pitch,
                    ReachCombo::BjDoubleJump,
                    -1.0,
                    0.62,
                );
                let a_bdj2 = simulate_combo(
                    &mut cells,
                    &scaled,
                    pitch,
                    ReachCombo::BjDoubleJump,
                    0.0,
                    0.62,
                );
                max_climb = max_climb.max(a_brk).max(a_in).max(a_bdj1).max(a_bdj2);
            }
        }

        fill_interior_gaps(&mut cells);

        if caps.allow_void_sling {
            let range = caps.sling_range_m.max(0.0);
            max_climb = max_climb.max(range.min(18.0));
            for r in 0..DY_ROWS {
                let dy = DY_MIN + r as f32 * GRID_STEP;
                for c in 0..DXZ_COLS {
                    let dxz = c as f32 * GRID_STEP;
                    let dist = dxz.hypot(dy);
                    if dist <= range {
                        let t = 0.24 + 0.015 * dist;
                        let pitch = dy.atan2(dxz.max(0.05)).clamp(-MAX_PITCH_RAD, MAX_PITCH_RAD);
                        let apex_y = dy.max(0.0) + 0.45;
                        record_cell(&mut cells, dxz, dy, t, pitch, apex_y, ReachCombo::VoidSling);
                    }
                }
            }
        }

        if caps.allow_flight_3d {
            let spd = caps.flight_speed_m_s.max(1.0);
            max_climb = max_climb.max(18.0);
            for r in 0..DY_ROWS {
                let dy = DY_MIN + r as f32 * GRID_STEP;
                for c in 0..DXZ_COLS {
                    let dxz = c as f32 * GRID_STEP;
                    let dist = dxz.hypot(dy);
                    let t = (dist / spd).max(0.05);
                    let pitch = dy.atan2(dxz.max(0.05)).clamp(-MAX_PITCH_RAD, MAX_PITCH_RAD);
                    let apex_y = dy.max(0.0);
                    record_cell(&mut cells, dxz, dy, t, pitch, apex_y, ReachCombo::Flight3D);
                }
            }
        }

        Self {
            caps,
            ground_spd: scaled.sprint_speed.max(4.0),
            max_climb,
            cells,
        }
    }

    pub fn needs_rebuild(&self, caps: ReachabilityCapabilities) -> bool {
        (self.caps.speed_scale - caps.speed_scale).abs() > 0.05
            || self.caps.allow_void_sling != caps.allow_void_sling
            || self.caps.allow_flight_3d != caps.allow_flight_3d
            || (caps.allow_flight_3d
                && (self.caps.flight_speed_m_s - caps.flight_speed_m_s).abs() > 0.5)
            || (caps.allow_void_sling
                && (self.caps.sling_range_m - caps.sling_range_m).abs() > 0.5)
    }

    pub fn lookup(&self, dy: f32, dxz: f32) -> Option<ReachEntry> {
        if dy < DY_MIN || dy > DY_MAX || dxz < 0.0 || dxz > DXZ_MAX {
            return None;
        }
        let r = ((dy - DY_MIN) / GRID_STEP).round() as usize;
        let c = (dxz / GRID_STEP).round() as usize;
        let e = self.cells.get(r * DXZ_COLS + c).copied()?;
        (e.combo != ReachCombo::None).then_some(e)
    }

    pub fn best_pitch_for(&self, dy: f32, dxz: f32, railing_margin_m: f32) -> Option<f32> {
        let margin = railing_margin_m.max(0.0);
        let required_apex = dy + margin;
        if let Some(e) = self.lookup(dy, dxz) {
            if e.apex_y_m + 1e-3 >= required_apex {
                return Some(e.pitch_rad.clamp(0.0, MAX_PITCH_RAD));
            }
        }
        self.lookup(required_apex, dxz)
            .map(|e| e.pitch_rad.clamp(0.0, MAX_PITCH_RAD))
    }

    pub fn capabilities(&self) -> ReachabilityCapabilities {
        self.caps
    }

    pub fn max_climb_y(&self) -> f32 {
        self.max_climb
    }

    pub fn ground_speed_eff(&self) -> f32 {
        self.ground_spd
    }

    /// Canonical cached default table calibrated to live Warframe parkour kinematics (`bj_vh = 21.0`).
    pub fn default_calibrated() -> &'static Self {
        static DEFAULT: OnceLock<ReachabilityTable> = OnceLock::new();
        DEFAULT.get_or_init(|| {
            let model = PhysicsModel {
                sprint_speed: 7.6,
                slide_speed: 11.4,
                ground_roll_speed: 14.5,
                bj_vh: 21.0,
                ground_accel: 14.0,
                ..PhysicsModel::default()
            };
            Self::build(&model, ReachabilityCapabilities::default())
        })
    }
}

//! Frozen-contract scaffold for `Kinodynamic Reachability Table` (ADR-0023, #121).
//! Replaced with full physics-integrated 2D LUT by Slice 01 (#122).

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

#[derive(Clone, Debug)]
pub struct ReachabilityTable {
    caps: ReachabilityCapabilities,
    ground_spd: f32,
    max_climb: f32,
    cells: Vec<ReachEntry>,
}

impl ReachabilityTable {
    pub fn build(model: &PhysicsModel, caps: ReachabilityCapabilities) -> Self {
        let s = caps.speed_scale.clamp(0.7, 2.5);
        let bj_h = ((model.bj_vv + model.bj_pitch_vv) * s.min(1.5)).powi(2) / (2.0 * model.gravity);
        let dj_h = model.double_jump_vv.powi(2) / (2.0 * model.gravity);
        let mut max_climb = bj_h + dj_h;
        if caps.allow_void_sling {
            max_climb = max_climb.max(caps.sling_range_m.min(18.0));
        }
        if caps.allow_flight_3d {
            max_climb = max_climb.max(18.0);
        }
        let mut cells = vec![ReachEntry::default(); DY_ROWS * DXZ_COLS];
        for r in 0..DY_ROWS {
            let dy = DY_MIN + r as f32 * GRID_STEP;
            for c in 0..DXZ_COLS {
                let dxz = c as f32 * GRID_STEP;
                if dy <= max_climb && dxz <= 22.0 * s {
                    let combo = if dy > bj_h {
                        ReachCombo::BjDoubleJump
                    } else if dxz > 14.0 * s {
                        ReachCombo::BjAirRoll
                    } else {
                        ReachCombo::BulletJump
                    };
                    let pitch = (dy.max(0.0) / dxz.max(1.5)).atan().clamp(0.0, 1.48);
                    let t = (dxz.hypot(dy.max(0.0)) / (model.bj_vh * s).max(10.0)).max(0.25);
                    cells[r * DXZ_COLS + c] = ReachEntry {
                        min_time_s: t,
                        pitch_rad: pitch,
                        apex_y_m: dy.max(0.0) + 0.5,
                        combo,
                        flags: 0,
                    };
                }
            }
        }
        Self {
            caps,
            ground_spd: (model.sprint_speed * s).max(4.0),
            max_climb,
            cells,
        }
    }

    pub fn needs_rebuild(&self, caps: ReachabilityCapabilities) -> bool {
        (self.caps.speed_scale - caps.speed_scale).abs() > 0.05
            || self.caps.allow_void_sling != caps.allow_void_sling
            || self.caps.allow_flight_3d != caps.allow_flight_3d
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
        self.lookup(dy + railing_margin_m.max(0.0), dxz)
            .map(|e| e.pitch_rad.clamp(0.0, 1.48))
    }

    pub fn max_climb_y(&self) -> f32 {
        self.max_climb
    }

    pub fn ground_speed_eff(&self) -> f32 {
        self.ground_spd
    }
}

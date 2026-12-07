//! Layer 2 physics: `TasPhysics` wrapping `wf_spatial::physics::PhysicsModel` with exact
//! `Geometry::capsule_sweep` + analytical `DynamicObstacle` collision and `RespawnPit` guards.

use serde::{Deserialize, Serialize};
use wf_spatial::d3;
use wf_spatial::physx::{Capsule, DynamicObstacle, DynamicObstacleKind, Geometry};
use wf_spatial::physics::PhysicsModel;

use crate::abilities::AbilityBuildParams;
use crate::state::{AgentState, MoveMode, MovementProfile, TasAction};

/// Hard-excluded respawn pit AABB (in-session RAM only, cleared on world/mission change).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RespawnPit {
    pub lo: [f32; 3],
    pub hi: [f32; 3],
}

impl RespawnPit {
    #[inline]
    pub fn contains(&self, p: [f32; 3]) -> bool {
        p[0] >= self.lo[0]
            && p[0] <= self.hi[0]
            && p[1] >= self.lo[1]
            && p[1] <= self.hi[1]
            && p[2] >= self.lo[2]
            && p[2] <= self.hi[2]
    }
}

/// Exact slab intersection of segment `a -> b` with AABB `[lo, hi]`, returning `t_enter ∈ [0, 1]`.
pub fn seg_aabb_hit(a: [f32; 3], b: [f32; 3], lo: [f32; 3], hi: [f32; 3]) -> Option<f32> {
    let mut tmin = 0.0f32;
    let mut tmax = 1.0f32;
    for ax in 0..3 {
        let d = b[ax] - a[ax];
        if d.abs() < 1e-8 {
            if a[ax] < lo[ax] || a[ax] > hi[ax] {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t0 = (lo[ax] - a[ax]) * inv;
            let mut t1 = (hi[ax] - a[ax]) * inv;
            if t0 > t1 {
                std::mem::swap(&mut t0, &mut t1);
            }
            tmin = tmin.max(t0);
            tmax = tmax.min(t1);
            if tmin > tmax {
                return None;
            }
        }
    }
    Some(tmin)
}

/// Borrowed world view passed to `TasPhysics` and `NavV2Pipeline`.
#[derive(Clone, Copy, Default)]
pub struct TasWorldRef<'a> {
    pub geom: Option<&'a Geometry>,
    pub dynamics: &'a [DynamicObstacle],
    pub pits: &'a [RespawnPit],
}

/// Outcome of simulating one `TasAction` over `dt_total`.
#[derive(Clone, Debug)]
pub struct StepResult {
    pub state: AgentState,
    pub hit_wall: bool,
    pub hit_normal: Option<[f32; 3]>,
    pub min_clearance: f32,
    pub energy_used: f32,
    pub points: Vec<[f32; 3]>,
}

/// Multi-mode kinodynamic simulator wrapping `wf_spatial::physics::PhysicsModel`.
#[derive(Clone, Copy, Debug)]
pub struct TasPhysics {
    pub model: PhysicsModel,
    pub speed_scale: f32,
    pub abilities: AbilityBuildParams,
}

impl Default for TasPhysics {
    fn default() -> Self {
        // Calibrated against live Warframe parkour kinematics (measured BJ median 21.4 m/s,
        // GroundRoll ~14.5 m/s): accurate horizontal launch range ensures MPC chains BulletJump
        // in clear corridors while never launching blindly into walls/chasms 10 m ahead.
            let model = PhysicsModel {
                sprint_speed: 7.6,
                slide_speed: 11.4,
                ground_roll_speed: 14.5,
                bj_vh: 21.0,
                ground_accel: 14.0,
                ..PhysicsModel::default()
            };
        Self {
            model,
            speed_scale: 1.0,
            abilities: AbilityBuildParams::default(),
        }
    }
}

impl TasPhysics {
    pub fn new(model: PhysicsModel, speed_scale: f32) -> Self {
        Self {
            model,
            speed_scale: speed_scale.clamp(0.7, 2.5),
            abilities: AbilityBuildParams::default(),
        }
    }

    pub fn with_abilities(mut self, abilities: AbilityBuildParams) -> Self {
        self.abilities = abilities;
        self
    }

    /// Queries torso-height clearance around `p` (m) directly against 3D `Static World Collision` (`Geometry`).
    /// Probes at chest height (`+1.15 m`) so flat floor beneath feet never falsely clamps clearance to `0.20 m`.
    pub fn sample_clearance(p: [f32; 3], world: &TasWorldRef<'_>) -> f32 {
        let probe = [p[0], p[1] + 1.15, p[2]];
        if let Some(g) = world.geom {
            return g.point_distance(probe, 1.4);
        }
        1.4
    }

    /// Exact segment sweep combining `RespawnPit`, analytical `DynamicObstacle`s,
    /// and `Geometry::capsule_sweep` (zero thin-wall tunneling).
    pub fn sweep_segment(
        a: [f32; 3],
        b: [f32; 3],
        r_eff: f32,
        cap_h: f32,
        grounded_lift: bool,
        world: &TasWorldRef<'_>,
    ) -> Option<f32> {
        Self::sweep_segment_ext(a, b, r_eff, cap_h, if grounded_lift { 0.36 } else { 0.0 }, false, world)
    }

    /// Extended segment sweep with optional `ignore_dynamic_barriers` (for Wukong Cloud Walker ghost flight).
    pub fn sweep_segment_ext(
        a: [f32; 3],
        b: [f32; 3],
        r_eff: f32,
        cap_h: f32,
        lift: f32,
        ignore_dynamic_barriers: bool,
        world: &TasWorldRef<'_>,
    ) -> Option<f32> {
        let mut best_t: Option<f32> = None;

        // 1. Respawn pit exclusion.
        for pit in world.pits {
            if let Some(t) = seg_aabb_hit(a, b, pit.lo, pit.hi) {
                best_t = Some(best_t.map_or(t, |bt| bt.min(t)));
            }
        }

        // 2. Analytical DynamicObstacle check (PopUpBarrier & solid TallPillar; skip automatic
        //    Void sliding doors/gates & wide rotating rings, and skip all in Wukong ghost flight).
        if !ignore_dynamic_barriers {
            for obs in world.dynamics {
                if !matches!(obs.kind, DynamicObstacleKind::PopUpBarrier | DynamicObstacleKind::TallPillar) {
                    continue;
                }
                let lo = [obs.lo[0] - r_eff, obs.lo[1] - cap_h, obs.lo[2] - r_eff];
                let hi = [obs.hi[0] + r_eff, obs.hi[1], obs.hi[2] + r_eff];
                let starts_inside = a[0] >= lo[0]
                    && a[0] <= hi[0]
                    && a[1] >= lo[1]
                    && a[1] <= hi[1]
                    && a[2] >= lo[2]
                    && a[2] <= hi[2];
                if starts_inside {
                    // Allow trajectories that escape OUT of a conservative rotating/door AABB
                    // rather than returning `t=0` in every direction (`de = 0.0` freeze).
                    let c = [
                        0.5 * (obs.lo[0] + obs.hi[0]),
                        0.5 * (obs.lo[1] + obs.hi[1]),
                        0.5 * (obs.lo[2] + obs.hi[2]),
                    ];
                    let da = (a[0] - c[0]).hypot(a[2] - c[2]);
                    let db = (b[0] - c[0]).hypot(b[2] - c[2]);
                    if db > da + 0.02 {
                        continue;
                    }
                }
                if let Some(t) = seg_aabb_hit(a, b, lo, hi) {
                    best_t = Some(best_t.map_or(t, |bt| bt.min(t)));
                }
            }
        }

        // 3. Static geometry: direct 3D `Geometry::capsule_sweep`.
        if let Some(g) = world.geom {
            let cap = Capsule { radius: r_eff, height: (cap_h - lift).max(r_eff * 2.0 + 0.05) };
            let sa = [a[0], a[1] + lift, a[2]];
            let sb = [b[0], b[1] + lift, b[2]];
            if let Some(t) = g.capsule_sweep(sa, sb, cap) {
                best_t = Some(best_t.map_or(t, |bt| bt.min(t)));
            }
        }

        best_t
    }

    /// Finds the highest walkable 3D `Static World Collision` floor beneath `pos` within
    /// `[pos.y - max_drop, pos.y + up_margin]` using center + 4 capsule-rim foot probes.
    pub fn find_floor_below(
        pos: [f32; 3],
        geom: Option<&Geometry>,
        up_margin: f32,
        max_drop: f32,
    ) -> Option<f32> {
        let g = geom?;
        const OFFSETS: [[f32; 2]; 5] = [[0.0, 0.0], [0.30, 0.0], [-0.30, 0.0], [0.0, 0.30], [0.0, -0.30]];
        let mut best: Option<f32> = None;
        for [ox, oz] in OFFSETS {
            let top = [pos[0] + ox, pos[1] + up_margin, pos[2] + oz];
            let bot = [pos[0] + ox, pos[1] - max_drop, pos[2] + oz];
            if let Some((t, n)) = g.raycast_normal(top, bot) {
                if n[1] >= 0.55 {
                    let gy = top[1] + (bot[1] - top[1]) * t;
                    best = Some(best.map_or(gy, |b| b.max(gy)));
                    if ox == 0.0 && oz == 0.0 {
                        break;
                    }
                }
            }
        }
        best
    }

    /// Returns `true` when `pos` sits perched on an elevated narrow ledge/railing or hangs in air
    /// more than `min_height_m` above a lower walkable `Static World Collision` floor within `max_drop_m`.
    pub fn is_perched_above_floor(
        pos: [f32; 3],
        geom: Option<&Geometry>,
        min_height_m: f32,
        max_drop_m: f32,
    ) -> bool {
        let Some(g) = geom else {
            return false;
        };
        const OFFSETS: [[f32; 2]; 5] = [[0.0, 0.0], [0.45, 0.0], [-0.45, 0.0], [0.0, 0.45], [0.0, -0.45]];
        for [ox, oz] in OFFSETS {
            let top = [pos[0] + ox, pos[1] + 0.25, pos[2] + oz];
            let bot = [pos[0] + ox, pos[1] - max_drop_m, pos[2] + oz];
            if let Some((t, n)) = g.raycast_normal(top, bot) {
                if n[1] >= 0.55 {
                    let fy = top[1] + (bot[1] - top[1]) * t;
                    if pos[1] - fy > min_height_m {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Detects floor height directly beneath `pos` via 3D `Static World Collision` (`Geometry::raycast_normal`).
    pub fn find_ground(pos: [f32; 3], world: &TasWorldRef<'_>) -> Option<f32> {
        Self::find_floor_below(pos, world.geom, 0.55, 0.45)
    }

    /// Finds the closest near-vertical wall normal within `max_dist` around chest height for `WallHop`.
    pub fn find_wall_hop_normal(pos: [f32; 3], geom: Option<&Geometry>, max_dist: f32) -> Option<[f32; 3]> {
        let g = geom?;
        let origin = [pos[0], pos[1] + 1.0, pos[2]];
        let dirs: [[f32; 2]; 8] = [
            [1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0],
            [0.707, 0.707], [-0.707, 0.707], [0.707, -0.707], [-0.707, -0.707],
        ];
        let mut best: Option<(f32, [f32; 3])> = None;
        for d in dirs {
            let end = [origin[0] + d[0] * max_dist, origin[1], origin[2] + d[1] * max_dist];
            if let Some((t, n)) = g.raycast_normal(origin, end) {
                if n[1].abs() < 0.45 && best.is_none_or(|(bt, _)| t < bt) {
                    best = Some((t, n));
                }
            }
        }
        best.map(|(_, n)| n)
    }

    /// Returns the safe straight-line 3D sweep distance (m) along unit `dir3` up to `max_dist`
    /// using exact 3D `capsule_sweep` with `r_eff`.
    pub fn sling_clear_dist(
        pos: [f32; 3],
        dir3: [f32; 3],
        max_dist: f32,
        r_eff: f32,
        grounded: bool,
        world: &TasWorldRef<'_>,
    ) -> f32 {
        let d = norm3(dir3);
        // Operator VoidSling curls into a compact ~1.05 m orb after a small takeoff lift, fitting
        // cleanly through standard 2.4 m Orokin doorways (`0.45 + 1.05 + 0.35 = 1.85 m < 2.4 m`).
        let lift = if grounded { 0.45 } else { 0.25 };
        let sling_r = r_eff.min(0.32);
        let a = [pos[0], pos[1] + lift, pos[2]];
        let b = [a[0] + d[0] * max_dist, a[1] + d[1] * max_dist, a[2] + d[2] * max_dist];
        match Self::sweep_segment(a, b, sling_r, 1.05, false, world) {
            Some(t) => ((t * max_dist) - sling_r).max(0.0),
            None => max_dist,
        }
    }

    /// Returns safe forward sweep distance (m) for a flat Warframe `BulletJump` using the real
    /// airborne parkour capsule (`height = 1.15 m`, `+0.40 m` launch lift) instead of the taller
    /// Operator standing capsule (`2.30 m` top), so normal `2.4 m` Void doorways stay passable.
    pub fn bj_clear_dist(
        pos: [f32; 3],
        dir3: [f32; 3],
        max_dist: f32,
        r_eff: f32,
        world: &TasWorldRef<'_>,
    ) -> f32 {
        let d = norm3(dir3);
        let a = [pos[0], pos[1] + 0.40, pos[2]];
        let b = [a[0] + d[0] * max_dist, a[1] + d[1] * max_dist, a[2] + d[2] * max_dist];
        let cap = MovementProfile::UniversalParkour.capsule(false);
        let bj_r = r_eff.min(0.36);
        match Self::sweep_segment(a, b, bj_r, cap.height, false, world) {
            Some(t) => ((t * max_dist) - bj_r).max(0.0),
            None => max_dist,
        }
    }

    /// Propagates `state` forward by `tau_lag_s` (transport lag compensation) without changing actions.
    pub fn propagate_lag(&self, state: &AgentState, tau_lag_s: f32, r_eff: f32, world: &TasWorldRef<'_>) -> AgentState {
        if tau_lag_s <= 1e-4 {
            return *state;
        }
        let mut st = *state;
        let next_pos = [
            st.pos[0] + st.vel[0] * tau_lag_s,
            st.pos[1] + st.vel[1] * tau_lag_s
                - if !st.grounded && st.mode != MoveMode::Flight3D {
                    0.5 * self.model.gravity * tau_lag_s * tau_lag_s
                } else {
                    0.0
                },
            st.pos[2] + st.vel[2] * tau_lag_s,
        ];
        let cap = MovementProfile::UniversalParkour.capsule(st.grounded);
        if let Some(t) = Self::sweep_segment(st.pos, next_pos, r_eff, cap.height, st.grounded, world) {
            let safe = (t - 0.05).max(0.0);
            st.pos = [
                st.pos[0] + (next_pos[0] - st.pos[0]) * safe,
                st.pos[1] + (next_pos[1] - st.pos[1]) * safe,
                st.pos[2] + (next_pos[2] - st.pos[2]) * safe,
            ];
            st.vel[0] *= 0.2;
            st.vel[2] *= 0.2;
        } else {
            st.pos = next_pos;
            if !st.grounded && st.mode != MoveMode::Flight3D {
                st.vel[1] -= self.model.gravity * tau_lag_s;
            }
        }
        st
    }

    /// Simulates one `TasAction` over `dt_total` with substepping and exact collision verification.
    pub fn step_action(
        &self,
        init: &AgentState,
        action: TasAction,
        dt_total: f32,
        r_eff: f32,
        profile: MovementProfile,
        world: &TasWorldRef<'_>,
        record_points: bool,
    ) -> StepResult {
        let mut st = *init;
        let s = self.speed_scale;
        let m = &self.model;
        let ab = &self.abilities;
        let speed_mult = if profile == MovementProfile::VoltSpeed && st.buff_remaining_s > 0.0 {
            ab.speed_multiplier.clamp(1.0, 3.0)
        } else {
            1.0
        };
        let is_gauss_rush = profile == MovementProfile::GaussRush
            && (st.mode == MoveMode::SpeedSprint || st.buff_remaining_s > 0.0);
        let mut energy_used = 0.0f32;
        let mut glide_active = false;
        let mut wish_xz = [0.0f32; 2];
        let mut ground_target_speed = m.sprint_speed * s * speed_mult;
        let mut flight_target: Option<[f32; 3]> = None;
        let mut sling_active: Option<([f32; 3], f32, f32)> = None;
        let mut is_sling_action = false;
        let mut teleported = false;
        let launched_from_ground = init.grounded;
        let cancel_landing = matches!(
            action,
            TasAction::LandingCancel { .. }
                | TasAction::Slide { .. }
                | TasAction::AimGlide { .. }
                | TasAction::AirRoll { .. }
                | TasAction::GlideRoll { .. }
        );

        // Apply instantaneous impulse / mode transition at t = 0.
        match action {
            TasAction::Sprint { dir } => {
                wish_xz = norm2(dir);
                if is_gauss_rush && st.grounded && st.frame_energy > 1.0 {
                    ground_target_speed = ab.gauss_rush_speed * s;
                    st.mode = MoveMode::SpeedSprint;
                    // Real Gauss Mach Rush snaps to full rush velocity immediately.
                    st.vel[0] = wish_xz[0] * ground_target_speed;
                    st.vel[2] = wish_xz[1] * ground_target_speed;
                    if ab.gauss_hold_rush {
                        let drain = (3.0 * dt_total).min(st.frame_energy);
                        st.frame_energy = (st.frame_energy - drain).max(0.0);
                        energy_used += drain * 0.25;
                    }
                } else if profile == MovementProfile::VoltSpeed && st.buff_remaining_s > 0.0 && st.grounded {
                    ground_target_speed = m.sprint_speed * s * speed_mult;
                    st.mode = MoveMode::SpeedSprint;
                } else {
                    ground_target_speed = m.sprint_speed * s;
                    if st.grounded {
                        st.mode = MoveMode::ParkourGround;
                    }
                }
            }
            TasAction::Slide { dir } | TasAction::LandingCancel { dir } => {
                wish_xz = norm2(dir);
                if st.grounded {
                    st.mode = if speed_mult > 1.01 { MoveMode::SpeedSprint } else { MoveMode::ParkourGround };
                    let cur_h = st.speed_xz();
                    // In Warframe, sliding boosts cleanly from walking/sprinting speed (`>= 3.5 m/s`);
                    // only holding Slide from a near standstill (`< 3.5 m/s`) decays to crouch-walk.
                    if matches!(action, TasAction::Slide { .. }) && cur_h < 3.5 {
                        ground_target_speed = m.sprint_speed * 0.72 * s * speed_mult;
                    } else {
                        ground_target_speed = m.slide_speed * s * speed_mult;
                        let h = if matches!(action, TasAction::Slide { .. }) {
                            // Real Warframe slides cap directional redirect speed (~1.15x slide_speed)
                            // rather than redirecting 35 m/s landing velocity instantaneously.
                            cur_h
                                .min(m.slide_speed * 1.15 * s * speed_mult)
                                .max(m.slide_speed * s * speed_mult)
                        } else {
                            cur_h.max(m.slide_speed * s * speed_mult)
                        };
                        st.vel[0] = wish_xz[0] * h;
                        st.vel[2] = wish_xz[1] * h;
                    }
                    st.action_lock_s = 0.0;
                } else {
                    ground_target_speed = m.slide_speed * s * speed_mult;
                }
            }
            TasAction::GroundRoll { dir } => {
                wish_xz = norm2(dir);
                ground_target_speed = m.ground_roll_speed * s * speed_mult;
                if st.grounded && st.action_lock_s <= 0.60 {
                    st.mode = if speed_mult > 1.01 { MoveMode::SpeedSprint } else { MoveMode::ParkourGround };
                    let roll_spd = m.ground_roll_speed * s * speed_mult;
                    let h = (st.speed_xz() * 0.35 + roll_spd * 0.65).clamp(roll_spd, roll_spd * 1.15);
                    st.vel[0] = wish_xz[0] * h;
                    st.vel[2] = wish_xz[1] * h;
                    st.action_lock_s = m.ground_roll_s;
                    st.transference_cd_s = st.transference_cd_s.max(0.88);
                }
            }
            TasAction::BulletJump { yaw, pitch } => {
                let d = [yaw.sin(), yaw.cos()];
                wish_xz = d;
                if st.action_lock_s <= 0.60 {
                    let pk_mult = speed_mult.min(1.25);
                    let mut v = m.bj_launch(d, pitch);
                    v[0] *= s * pk_mult;
                    v[2] *= s * pk_mult;
                    v[1] *= s.min(1.5);
                    st.vel = v;
                    st.grounded = false;
                    st.mode = MoveMode::ParkourAir;
                    st.air_jumps = 1;
                    st.air_roll_ok = true;
                }
            }
            TasAction::GlideRoll { yaw } => {
                let d = [yaw.sin(), yaw.cos()];
                wish_xz = d;
                ground_target_speed = m.ground_roll_speed * s * speed_mult;
                glide_active = true;
                if !st.grounded && st.air_roll_ok {
                    st.air_roll_ok = false;
                    // Real Warframe air-roll carries ~35% of existing horizontal momentum while
                    // applying roll thrust along `d`; straight rolls hit full `speed + boost`,
                    // while 90-180 deg reversals realistically drift and lose speed instead of snapping.
                    let h = st.speed_xz();
                    let thrust = h * 0.65 + m.ctrl_roll_boost * s * speed_mult.min(1.25);
                    st.vel[0] = st.vel[0] * 0.35 + d[0] * thrust;
                    st.vel[2] = st.vel[2] * 0.35 + d[1] * thrust;
                    st.vel[1] = st.vel[1].clamp(-0.6, m.ctrl_roll_vy);
                    st.mode = MoveMode::ParkourAir;
                    st.transference_cd_s = st.transference_cd_s.max(0.88);
                }
            }
            TasAction::AirRoll { yaw } => {
                let d = [yaw.sin(), yaw.cos()];
                wish_xz = d;
                ground_target_speed = m.ground_roll_speed * s * speed_mult;
                if !st.grounded && st.air_roll_ok {
                    st.air_roll_ok = false;
                    let h = st.speed_xz();
                    // Live-calibrated Warframe AirRoll stacks on BulletJump to 32-38 m/s (+9 m/s).
                    let thrust = h * 0.65 + (m.air_roll_boost * 1.65) * s * speed_mult.min(1.25);
                    st.vel[0] = st.vel[0] * 0.35 + d[0] * thrust;
                    st.vel[2] = st.vel[2] * 0.35 + d[1] * thrust;
                    st.vel[1] = st.vel[1].min(m.air_roll_vy);
                    st.mode = MoveMode::ParkourAir;
                    st.transference_cd_s = st.transference_cd_s.max(0.88);
                }
            }
            TasAction::DoubleJump { dir } => {
                let d = norm2(dir);
                wish_xz = d;
                if !st.grounded && st.air_jumps > 0 {
                    st.air_jumps -= 1;
                    // Real Warframe DoubleJump preserves horizontal speed while redirecting cleanly.
                    let h = st.speed_xz();
                    let thrust = (h * 0.80).max(m.sprint_speed * s);
                    st.vel[0] = st.vel[0] * 0.20 + d[0] * thrust;
                    st.vel[2] = st.vel[2] * 0.20 + d[1] * thrust;
                    st.vel[1] = st.vel[1].max(m.double_jump_vv);
                    st.mode = MoveMode::ParkourAir;
                }
            }
            TasAction::BrakeDoubleJump => {
                if !st.grounded && st.air_jumps > 0 {
                    st.air_jumps -= 1;
                    st.vel[0] *= 0.62;
                    st.vel[2] *= 0.62;
                    st.vel[1] = st.vel[1].max(m.double_jump_vv);
                    st.mode = MoveMode::ParkourAir;
                }
            }
            TasAction::AimGlide { dir } => {
                wish_xz = norm2(dir);
                glide_active = true;
            }
            TasAction::WallHop { normal, exit_yaw } => {
                let d = [exit_yaw.sin(), exit_yaw.cos()];
                let n_xz = norm2([normal[0], normal[2]]);
                let into_wall = d[0] * n_xz[0] + d[1] * n_xz[1];
                if into_wall < -0.15 {
                    // Vertical wall-climb hop (goal is above/beyond the wall facing us): push
                    // gently off the wall face while climbing vertically instead of slamming 11.5 m/s
                    // straight into solid concrete!
                    let tang = [d[0] - n_xz[0] * into_wall, d[1] - n_xz[1] * into_wall];
                    let climb_push = norm2([tang[0] + n_xz[0] * 0.45, tang[1] + n_xz[1] * 0.45]);
                    wish_xz = climb_push;
                    st.vel[0] = climb_push[0] * 2.4;
                    st.vel[2] = climb_push[1] * 2.4;
                    st.vel[1] = m.wall_hop_vv.max(9.2);
                } else {
                    // Side-wall parkour hop: blend push-off along wall normal to clear the wall.
                    let push = norm2([d[0] + normal[0] * 0.35, d[1] + normal[2] * 0.35]);
                    wish_xz = push;
                    let h = st.speed_xz().max(m.wall_hop_vh * s);
                    st.vel[0] = push[0] * h;
                    st.vel[2] = push[1] * h;
                    st.vel[1] = m.wall_hop_vv;
                }
                st.grounded = false;
                st.mode = MoveMode::ParkourAir;
                // Critical Warframe mechanic: WallHop resets both DoubleJump and AirRoll charges!
                st.air_jumps = 1;
                st.air_roll_ok = true;
                st.wall_hop_cd_s = 0.25;
            }
            TasAction::MeleeSlam { dir } => {
                let d = norm2(dir);
                wish_xz = d;
                st.vel[0] = d[0] * 6.0;
                st.vel[2] = d[1] * 6.0;
                st.vel[1] = m.slam_vy;
                st.grounded = false;
                st.mode = MoveMode::ParkourAir;
            }
            TasAction::TransferenceToggle => {
                if st.transference_cd_s <= 0.0 {
                    let exiting = st.mode == MoveMode::OperatorSling;
                    st.mode = if exiting {
                        if st.grounded { MoveMode::ParkourGround } else { MoveMode::ParkourAir }
                    } else {
                        MoveMode::OperatorSling
                    };
                    // Measured live in EE.log: Warframe->Operator takes 94 ms, Operator->Warframe takes 500 ms.
                    // Transference spawns the swapped avatar cleanly in place at current feet; damp
                    // velocity on BOTH entry and exit so exiting Operator near a wall (`clr=0.46`)
                    // never triggers a phantom `wall_clip` rejection and traps the player in Operator.
                    st.vel[0] *= 0.25;
                    st.vel[2] *= 0.25;
                    st.action_lock_s = if exiting { 0.12 } else { 0.09 };
                    st.transference_cd_s = 0.25;
                    energy_used += 0.0;
                }
            }
            TasAction::VoidSling { yaw, pitch, charge_s } => {
                if st.sling_energy >= 25.0 {
                    is_sling_action = true;
                    let charge = charge_s.clamp(0.0, 0.35);
                    // Live-calibrated Warframe Void Sling travels ~12.5 m on a quick tap (55 ms)
                    // and ~24 m on full charge (190 ms).
                    let max_dist = 12.5 + (charge / 0.35) * 11.5;
                    // Scale drain proportionally to dt_total (25 energy per full ~0.38 s sling).
                    let drain = (25.0 * (dt_total / 0.38).min(1.0)).min(st.sling_energy);
                    st.sling_energy = (st.sling_energy - drain).max(0.0);
                    // Sling energy regenerates passively (~44/s), so apply only a tiny tiebreaker cost.
                    energy_used += 0.5 * (dt_total / 0.38).min(1.0);
                    if st.mode != MoveMode::OperatorSling {
                        st.mode = MoveMode::OperatorSling;
                        st.action_lock_s = st.action_lock_s.max(0.18);
                        st.transference_cd_s = 0.25;
                    }
                    let cp = pitch.cos();
                    let mut dir3 = norm3([yaw.sin() * cp, pitch.sin(), yaw.cos() * cp]);
                    if launched_from_ground && dir3[1] < 0.02 && pitch > -0.35 {
                        dir3 = norm3([dir3[0], 0.02, dir3[2]]);
                    }
                    // Grounded Operator hops cleanly (`+0.45 m`) into the compact `1.05 m` VoidSling
                    // orb (matching `sling_clear_dist` exactly — `sling_r = r_eff.min(0.32)` and no
                    // double `+0.22 m` `floor_lift` in the sweep loop below!).
                    let sling_r = r_eff.min(0.32);
                    if launched_from_ground {
                        let lifted = [st.pos[0], st.pos[1] + 0.45, st.pos[2]];
                        if Self::sweep_segment(st.pos, lifted, sling_r, 1.05, false, world).is_none() {
                            st.pos = lifted;
                        }
                    }
                    // Deliver the full calibrated `max_dist` over `dt_total` (previously dividing by
                    // `0.35` cut tap-sling distance from 12.5 m down to 8.5 m over `act_dt = 0.24 s`!).
                    let sling_spd = (max_dist / dt_total.max(0.18)).clamp(42.0, 82.0) * s;
                    sling_active = Some((dir3, sling_spd, max_dist));
                    st.vel = [dir3[0] * sling_spd, dir3[1] * sling_spd, dir3[2] * sling_spd];
                    st.grounded = false;
                }
            }
            TasAction::FlightThrust3D { dir, boost } => {
                let d3_n = norm3(dir);
                match profile {
                    MovementProfile::WukongCloud => {
                        if st.buff_remaining_s > 0.0 {
                            let spd = if boost { 34.0 * s } else { 22.0 * s };
                            flight_target = Some([d3_n[0] * spd, d3_n[1] * spd, d3_n[2] * spd]);
                            st.grounded = false;
                            st.mode = MoveMode::Flight3D;
                        } else {
                            st.mode = if st.grounded { MoveMode::ParkourGround } else { MoveMode::ParkourAir };
                        }
                    }
                    MovementProfile::TitaniaFlight => {
                        let drain = if boost { 2.5 * dt_total } else { 1.2 * dt_total };
                        if st.frame_energy > 0.1 {
                            let spd = if boost { 34.0 * s } else { 20.0 * s };
                            flight_target = Some([d3_n[0] * spd, d3_n[1] * spd, d3_n[2] * spd]);
                            st.grounded = false;
                            st.mode = MoveMode::Flight3D;
                            st.frame_energy = (st.frame_energy - drain).max(0.0);
                            energy_used += drain;
                        } else {
                            st.mode = MoveMode::ParkourAir;
                        }
                    }
                    _ => {
                        let spd = if boost { 34.0 * s } else { 19.0 * s };
                        flight_target = Some([d3_n[0] * spd, d3_n[1] * spd, d3_n[2] * spd]);
                        st.grounded = false;
                        st.mode = MoveMode::Flight3D;
                        let drain = if boost { 2.5 * dt_total } else { 1.0 * dt_total };
                        energy_used += drain;
                        st.frame_energy = (st.frame_energy - drain).max(0.0);
                    }
                }
            }
            TasAction::AbilityCast(slot) => match (profile, slot) {
                (MovementProfile::TitaniaFlight, 4) => {
                    if st.mode == MoveMode::Flight3D {
                        st.mode = if st.grounded { MoveMode::ParkourGround } else { MoveMode::ParkourAir };
                        st.buff_remaining_s = 0.0;
                        st.action_lock_s = 0.15;
                    } else if st.frame_energy >= ab.titania_energy_min {
                        st.frame_energy = (st.frame_energy - 25.0).max(0.0);
                        energy_used += 2.5;
                        st.mode = MoveMode::Flight3D;
                        st.grounded = false;
                        st.vel[1] = st.vel[1].max(2.0);
                        st.action_lock_s = 0.20;
                    }
                }
                (MovementProfile::WukongCloud, 2) => {
                    let cost = ab.cloud_energy_cost;
                    if st.frame_energy >= cost {
                        st.frame_energy -= cost;
                        energy_used += cost * 0.15;
                        st.mode = MoveMode::Flight3D;
                        st.grounded = false;
                        st.buff_remaining_s = ab.cloud_duration_s;
                        st.action_lock_s = 0.12;
                    }
                }
                (MovementProfile::VoltSpeed, 2) => {
                    let cost = ab.speed_energy_cost;
                    if st.frame_energy >= cost {
                        st.frame_energy -= cost;
                        // Amortize 10 s Speed buff cost over this MPC step so receding-horizon MPC values it.
                        energy_used += cost * (dt_total / ab.speed_duration_s.max(1.0)).min(0.25);
                        st.buff_remaining_s = ab.speed_duration_s;
                        let vm = ab.speed_multiplier.clamp(1.0, 3.0);
                        if st.grounded {
                            st.mode = MoveMode::SpeedSprint;
                            ground_target_speed = m.sprint_speed * s * vm;
                            if st.speed_xz() > 0.5 {
                                wish_xz = norm2([st.vel[0], st.vel[2]]);
                            }
                        }
                    }
                }
                (MovementProfile::GaussRush, 1) => {
                    let cost = ab.gauss_energy_cost;
                    if st.frame_energy >= cost {
                        st.frame_energy -= cost;
                        energy_used += cost * 0.25;
                        st.mode = MoveMode::SpeedSprint;
                        st.buff_remaining_s = 1.5;
                        ground_target_speed = ab.gauss_rush_speed * s;
                        if st.speed_xz() > 0.5 {
                            wish_xz = norm2([st.vel[0], st.vel[2]]);
                            st.vel[0] = wish_xz[0] * ground_target_speed;
                            st.vel[2] = wish_xz[1] * ground_target_speed;
                        }
                    }
                }
                _ => {
                    let cost = 25.0;
                    if st.frame_energy >= cost {
                        st.frame_energy -= cost;
                        energy_used += cost;
                        st.buff_remaining_s = 8.0;
                    }
                }
            },
            TasAction::WormholeCast { target } => {
                let cost = ab.wormhole_energy_cost;
                if st.frame_energy >= cost {
                    st.frame_energy -= cost;
                    energy_used += cost * 0.25;
                    let eye = [st.pos[0], st.pos[1] + 1.25, st.pos[2]];
                    let tgt_eye = [target[0], target[1] + 1.25, target[2]];
                    let los_clear = world.geom.map_or(true, |g| g.raycast_normal(eye, tgt_eye).is_none());
                    if los_clear && Self::sample_clearance(target, world) > r_eff * 0.75 {
                        st.pos = target;
                        st.vel = [0.0; 3];
                        st.grounded = Self::find_ground(st.pos, world)
                            .is_some_and(|gy| (st.pos[1] - gy).abs() <= 0.30);
                        st.mode = if st.grounded { MoveMode::ParkourGround } else { MoveMode::ParkourAir };
                        teleported = true;
                    }
                }
            }
        }

        // Substep integration (<= 0.14 s per substep; continuous `capsule_sweep` prevents thin-wall tunneling at any speed).
        let max_sub_dt = if record_points { 0.05 } else { 0.14 };
        let sub_steps = ((dt_total / max_sub_dt).ceil() as usize).max(1);
        let sub_dt = dt_total / sub_steps as f32;
        let mut hit_wall = false;
        let mut hit_normal = None;
        let mut sling_traveled = 0.0f32;
        let mut min_clearance = 4.0f32;
        let mut points = if record_points { Vec::with_capacity(sub_steps + 1) } else { Vec::new() };
        if record_points {
            points.push(st.pos);
        }

        for sub_i in 0..sub_steps {
            let prev_lock = st.action_lock_s;
            st.wall_hop_cd_s = (st.wall_hop_cd_s - sub_dt).max(0.0);
            st.action_lock_s = (st.action_lock_s - sub_dt).max(0.0);
            st.transference_cd_s = (st.transference_cd_s - sub_dt).max(0.0);
            let prev_buff = st.buff_remaining_s;
            st.buff_remaining_s = (st.buff_remaining_s - sub_dt).max(0.0);
            if prev_buff > 0.0 && st.buff_remaining_s <= 0.0 {
                if profile == MovementProfile::WukongCloud && st.mode == MoveMode::Flight3D {
                    st.mode = MoveMode::ParkourAir;
                    flight_target = None;
                } else if matches!(profile, MovementProfile::VoltSpeed | MovementProfile::GaussRush)
                    && st.mode == MoveMode::SpeedSprint
                {
                    st.mode = if st.grounded { MoveMode::ParkourGround } else { MoveMode::ParkourAir };
                }
            }
            if st.mode != MoveMode::OperatorSling {
                st.sling_energy = (st.sling_energy + 25.0 * sub_dt).min(100.0);
            } else if !is_sling_action {
                st.sling_energy = (st.sling_energy + 12.0 * sub_dt).min(100.0);
            }

            if teleported {
                if record_points {
                    points.push(st.pos);
                }
                continue;
            }

            let prev = st.pos;
            let next = if let Some((dir3, spd, ref mut rem_dist)) = sling_active {
                let move_dt = (sub_dt - prev_lock).max(0.0);
                let step_d = (spd * move_dt).min(*rem_dist);
                *rem_dist = (*rem_dist - step_d).max(0.0);
                if step_d > 1e-4 {
                    st.vel = [dir3[0] * spd, dir3[1] * spd, dir3[2] * spd];
                    [prev[0] + dir3[0] * step_d, prev[1] + dir3[1] * step_d, prev[2] + dir3[2] * step_d]
                } else {
                    // Waiting out transference animation delay before sling fires.
                    st.vel[0] *= 0.85;
                    st.vel[2] *= 0.85;
                    [prev[0] + st.vel[0] * sub_dt, prev[1], prev[2] + st.vel[2] * sub_dt]
                }
            } else if let Some(tv) = flight_target {
                // Responsive 6-DOF 3D acceleration with zero gravity.
                let k = (40.0 * sub_dt).min(1.0);
                for ax in 0..3 {
                    st.vel[ax] += (tv[ax] - st.vel[ax]) * k;
                }
                [prev[0] + st.vel[0] * sub_dt, prev[1] + st.vel[1] * sub_dt, prev[2] + st.vel[2] * sub_dt]
            } else if st.mode == MoveMode::Flight3D {
                // Hover lift during Razorwing / Cloud Walker activation cast (zero gravity).
                st.vel[1] = st.vel[1].max(1.0);
                [prev[0] + st.vel[0] * sub_dt, prev[1] + st.vel[1] * sub_dt, prev[2] + st.vel[2] * sub_dt]
            } else if st.grounded {
                if prev_lock > 0.0 && !matches!(action, TasAction::GroundRoll { .. }) {
                    // Warframe heavy-landing stagger / recovery lock halts ground locomotion until lock expires.
                    st.vel[0] *= 0.2;
                    st.vel[2] *= 0.2;
                    st.vel[1] = 0.0;
                    [prev[0] + st.vel[0] * sub_dt, prev[1], prev[2] + st.vel[2] * sub_dt]
                } else {
                    let target_vx = wish_xz[0] * ground_target_speed;
                    let target_vz = wish_xz[1] * ground_target_speed;
                    let rate = if st.speed_xz() > ground_target_speed + 0.1 {
                        m.ground_friction
                    } else {
                        m.ground_accel
                    };
                    let k = (rate * sub_dt).min(1.0);
                    st.vel[0] += (target_vx - st.vel[0]) * k;
                    st.vel[2] += (target_vz - st.vel[2]) * k;
                    st.vel[1] = 0.0;
                    let nx = prev[0] + st.vel[0] * sub_dt;
                    let nz = prev[2] + st.vel[2] * sub_dt;
                    let step_h = (nx - prev[0]).hypot(nz - prev[2]);
                    // PhysX-style step-up on ascending stairs/ramps (<= ~42 deg, <= 0.72 m per substep):
                    // probe both destination center and leading capsule rim so 0.30 m risers never cause
                    // false horizontal wall hits before the center reaches the next tread.
                    let mut ny = prev[1];
                    if step_h > 0.02 {
                        let max_up = (step_h * 0.85).clamp(0.32, 0.55);
                        if let Some(gy) = Self::find_floor_below([nx, prev[1], nz], world.geom, max_up, 0.15) {
                            if gy > prev[1] + 0.04
                                && gy <= prev[1] + max_up
                                && world.geom.map_or(true, |g| {
                                    g.raycast([prev[0], prev[1] + 0.65, prev[2]], [nx, gy + 0.65, nz]).is_none()
                                })
                            {
                                ny = gy;
                            }
                        }
                    }
                    [nx, ny, nz]
                }
            } else {
                let drag = (1.0 - m.air_drag * sub_dt).max(0.0);
                st.vel[0] = st.vel[0] * drag + wish_xz[0] * m.air_control * sub_dt;
                st.vel[2] = st.vel[2] * drag + wish_xz[1] * m.air_control * sub_dt;
                let g = if glide_active { m.gravity * m.glide_gravity_scale } else { m.gravity };
                let vy0 = st.vel[1];
                let mut vy1 = vy0 - g * sub_dt;
                if glide_active {
                    vy1 = vy1.max(m.glide_vy_min);
                }
                st.vel[1] = vy1;
                [
                    prev[0] + st.vel[0] * sub_dt,
                    prev[1] + 0.5 * (vy0 + vy1) * sub_dt,
                    prev[2] + st.vel[2] * sub_dt,
                ]
            };

            let cap = profile.capsule_for(st.grounded, st.mode, ab.titania_capsule_radius);
            let is_crouched = st.grounded
                && matches!(action, TasAction::Slide { .. } | TasAction::GroundRoll { .. });
            let is_curled_parkour = matches!(
                action,
                TasAction::BulletJump { .. } | TasAction::AirRoll { .. } | TasAction::GlideRoll { .. }
            );
            let sweep_r = if is_sling_action {
                r_eff.min(0.32)
            } else if is_crouched {
                r_eff.min(0.32)
            } else if is_curled_parkour {
                r_eff.min(0.36)
            } else {
                r_eff
            };
            let sweep_h = if is_sling_action {
                1.05
            } else if is_crouched {
                0.96
            } else {
                cap.height
            };
            let ignore_dyn = profile == MovementProfile::WukongCloud && st.mode == MoveMode::Flight3D;
            // PhysX `PxController::stepOffset`: standing clears 0.36 m risers; crouched Slide/GroundRoll
            // clears 0.28 m extraction curbs/steps while keeping total capsule top <= 0.97 m for low overhangs.
            let floor_lift = if is_sling_action {
                0.0
            } else if is_crouched {
                0.28
            } else if st.grounded || (sub_i == 0 && launched_from_ground && next[1] >= prev[1] - 0.05) {
                0.36
            } else {
                0.0
            };
            let mut sweep_hit = Self::sweep_segment_ext(prev, next, sweep_r, sweep_h, floor_lift, ignore_dyn, world);
            // If brushing a wall/ledge at t=0 (starting contact) while steering AWAY into open air,
            // allow a small ray- and reduced-capsule-verified separation step so escape branches aren't
            // falsely rejected without ever tunneling through thin wall skins.
            if sub_i == 0 && sweep_hit.is_some_and(|t| t <= 1e-4) {
                let dseg = [next[0] - prev[0], next[1] - prev[1], next[2] - prev[2]];
                let dlen = (dseg[0] * dseg[0] + dseg[1] * dseg[1] + dseg[2] * dseg[2]).sqrt();
                if dlen > 0.02 {
                    let dir = [dseg[0] / dlen, dseg[1] / dlen, dseg[2] / dlen];
                    let chest_a = [prev[0], prev[1] + 0.95, prev[2]];
                    let chest_b = [chest_a[0] + dir[0] * 1.1, chest_a[1] + dir[1] * 1.1, chest_a[2] + dir[2] * 1.1];
                    let knee_y = if dir[1] > 0.25 { 0.70 } else { 0.45 };
                    let knee_a = [prev[0], prev[1] + knee_y, prev[2]];
                    let knee_b = [knee_a[0] + dir[0] * 1.1, knee_a[1] + dir[1] * 1.1, knee_a[2] + dir[2] * 1.1];
                    let ray_clear = world.geom.map_or(true, |g| {
                        g.raycast_normal(chest_a, chest_b).is_none() && g.raycast_normal(knee_a, knee_b).is_none()
                    });
                    if ray_clear {
                        let sep = 0.14f32.min(dlen * 0.5);
                        let nudged = [prev[0] + dir[0] * sep, prev[1] + dir[1] * sep, prev[2] + dir[2] * sep];
                        let tight_r = (r_eff * 0.55).max(0.20);
                        let tight_h = (cap.height - 0.25).max(tight_r * 2.0 + 0.10);
                        let sep_ok = Self::sweep_segment_ext(prev, nudged, tight_r, tight_h, floor_lift, ignore_dyn, world).is_none();
                        if sep_ok {
                            sweep_hit = Self::sweep_segment_ext(nudged, next, r_eff, cap.height, floor_lift, ignore_dyn, world);
                        }
                    }
                }
            }
            if let Some(t) = sweep_hit {
                let seg_len = d3(prev, next).max(1e-4);
                let safe = (t - (0.04 / seg_len).min(0.15)).max(0.0);
                st.pos = [
                    prev[0] + (next[0] - prev[0]) * safe,
                    prev[1] + (next[1] - prev[1]) * safe,
                    prev[2] + (next[2] - prev[2]) * safe,
                ];
                sling_traveled += d3(prev, st.pos);
                if hit_normal.is_none() {
                    if let Some(g) = world.geom {
                        let pa = [prev[0], prev[1] + 0.8, prev[2]];
                        let pb = [next[0], next[1] + 0.8, next[2]];
                        hit_normal = g.raycast_normal(pa, pb).map(|(_, n)| n).or_else(|| {
                            let fa = [prev[0], prev[1] + 0.25, prev[2]];
                            let fb = [next[0], next[1] + 0.25, next[2]];
                            g.raycast_normal(fa, fb).map(|(_, n)| n)
                        });
                    }
                }
                // Check whether a falling airborne capsule touched a walkable floor/ramp rather than a vertical wall.
                let landed_gy = if flight_target.is_none() && st.mode != MoveMode::Flight3D && !st.grounded && st.vel[1] < -0.1 {
                    Self::find_floor_below(st.pos, world.geom, 0.55, 0.60)
                        .filter(|&gy| (st.pos[1] - gy).abs() <= 0.55)
                } else {
                    None
                };
                if let Some(gy) = landed_gy {
                    let hard_landing = !cancel_landing && st.vel[1] < -6.5;
                    st.pos[1] = gy;
                    if hard_landing {
                        st.vel = [0.0; 3];
                        st.action_lock_s = st.action_lock_s.max(1.15);
                    } else {
                        st.vel[0] *= m.landing_keep;
                        st.vel[2] *= m.landing_keep;
                        st.vel[1] = 0.0;
                    }
                    st.grounded = true;
                    if !matches!(st.mode, MoveMode::OperatorSling | MoveMode::Flight3D | MoveMode::SpeedSprint) {
                        st.mode = MoveMode::ParkourGround;
                    }
                    st.air_jumps = 1;
                    st.air_roll_ok = true;
                    if record_points {
                        points.push(st.pos);
                    }
                    break;
                }
                // VoidSling projects its orb and stops safely before a wall; only flag hit_wall if immediately blocked.
                if !is_sling_action || sling_traveled < 1.0 {
                    hit_wall = true;
                }
                // Gently separate from vertical wall normal so the next tick is never embedded at d=0.
                let wall_n = hit_normal.or_else(|| Self::find_wall_hop_normal(st.pos, world.geom, r_eff + 0.30));
                if let Some(n) = wall_n {
                    if n[1].abs() < 0.5 {
                        let sep = [st.pos[0] + n[0] * 0.10, st.pos[1], st.pos[2] + n[2] * 0.10];
                        if Self::sweep_segment_ext(st.pos, sep, r_eff * 0.80, cap.height, floor_lift, false, world).is_none() {
                            st.pos = sep;
                        }
                    }
                }
                if !st.grounded && st.mode != MoveMode::Flight3D {
                    // Slide/fall along walls instead of gluing motionless in mid-air at vy = 0.
                    if let Some(n) = wall_n.filter(|n| n[1].abs() < 0.5) {
                        let n_len = n[0].hypot(n[2]).max(1e-4);
                        let nx = n[0] / n_len;
                        let nz = n[2] / n_len;
                        let into = st.vel[0] * nx + st.vel[2] * nz;
                        let tx = if into < 0.0 { st.vel[0] - into * nx } else { st.vel[0] };
                        let tz = if into < 0.0 { st.vel[2] - into * nz } else { st.vel[2] };
                        st.vel = [tx * 0.65, st.vel[1].min(-1.5), tz * 0.65];
                    } else {
                        st.vel = [0.0, st.vel[1].min(-1.5), 0.0];
                    }
                } else {
                    st.vel = [0.0; 3];
                }
                if hit_wall {
                    min_clearance = 0.0;
                }
                if record_points {
                    points.push(st.pos);
                }
                break;
            }

            sling_traveled += d3(prev, next);
            st.pos = next;
            if flight_target.is_none()
                && st.mode != MoveMode::Flight3D
                && sling_active.is_none()
                && (st.grounded || st.vel[1] <= 0.0)
            {
                let ground_drop = if st.grounded { 0.68 } else { 0.45 };
                if let Some(gy) = Self::find_floor_below(st.pos, world.geom, 0.55, ground_drop) {
                    if st.pos[1] <= gy + if st.grounded { 0.68 } else { 0.12 } && st.vel[1] <= 0.0 {
                        let hard_landing = !st.grounded && !cancel_landing && st.vel[1] < -6.5;
                        if hard_landing {
                            st.vel = [0.0; 3];
                            st.action_lock_s = st.action_lock_s.max(1.15);
                        } else if !st.grounded {
                            st.vel[0] *= m.landing_keep;
                            st.vel[2] *= m.landing_keep;
                        }
                        st.pos[1] = gy;
                        st.vel[1] = 0.0;
                        st.grounded = true;
                        if !matches!(st.mode, MoveMode::OperatorSling | MoveMode::Flight3D | MoveMode::SpeedSprint) {
                            st.mode = MoveMode::ParkourGround;
                        }
                        st.air_jumps = 1;
                        st.air_roll_ok = true;
                    }
                } else if st.grounded {
                    st.grounded = false;
                    if !matches!(st.mode, MoveMode::OperatorSling | MoveMode::Flight3D) {
                        st.mode = MoveMode::ParkourAir;
                    }
                }
            }

            if record_points {
                points.push(st.pos);
            }
        }

        if is_sling_action && !hit_wall {
            // Live Warframe Void Sling stops cleanly at the orb destination (~4.5 m/s residual
            // momentum, not 68 m/s), so Depth 2 Sprint/Transference never simulates rocketing
            // 30 m past the destination into a far wall or chasm.
            if let Some((dir3, _, _)) = sling_active {
                st.vel = [dir3[0] * 4.5, dir3[1].min(0.0) * 2.0, dir3[2] * 4.5];
            }
        }

        if !hit_wall {
            min_clearance = Self::sample_clearance(st.pos, world);
        }

        StepResult { state: st, hit_wall, hit_normal, min_clearance, energy_used, points }
    }
}

#[inline]
pub(crate) fn norm2(v: [f32; 2]) -> [f32; 2] {
    let l = v[0].hypot(v[1]);
    if l > 1e-5 { [v[0] / l, v[1] / l] } else { [0.0, 1.0] }
}

#[inline]
pub(crate) fn norm3(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-5 { [v[0] / l, v[1] / l, v[2] / l] } else { [0.0, 0.0, 1.0] }
}

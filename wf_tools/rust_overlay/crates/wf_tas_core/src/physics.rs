//! Layer 2 physics: `TasPhysics` wrapping `wf_nav::physics::PhysicsModel` with exact
//! `WorldClearance` sphere-skip + `Geometry::capsule_sweep` + analytical `DynamicObstacle` collision.

use wf_nav::d3;
use wf_nav::navmesh::Nav;
use wf_nav::physx::{Capsule, DynamicObstacle, DynamicObstacleKind, Geometry, WorldClearance};
use wf_nav::physics::PhysicsModel;

use crate::abilities::AbilityBuildParams;
use crate::air_field::{seg_aabb_hit, RespawnPit};
use crate::state::{AgentState, MoveMode, MovementProfile, TasAction};

/// Borrowed world view passed to `TasPhysics` and `TasMpc`.
#[derive(Clone, Copy, Default)]
pub struct TasWorldRef<'a> {
    pub geom: Option<&'a Geometry>,
    pub clearance: Option<&'a WorldClearance>,
    pub nav: Option<&'a Nav>,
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

/// Multi-mode kinodynamic simulator wrapping `wf_nav::physics::PhysicsModel`.
#[derive(Clone, Copy, Debug)]
pub struct TasPhysics {
    pub model: PhysicsModel,
    pub speed_scale: f32,
    pub abilities: AbilityBuildParams,
}

impl Default for TasPhysics {
    fn default() -> Self {
        Self {
            model: PhysicsModel::default(),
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

    /// Queries conservative clearance around `p` (m) using `WorldClearance` first, then `Geometry`.
    pub fn sample_clearance(p: [f32; 3], world: &TasWorldRef<'_>) -> f32 {
        let probe = [p[0], p[1] + 0.60, p[2]];
        if let Some(wc) = world.clearance {
            if let Some(c) = wc.clearance(probe) {
                return (c - 0.40).max(0.0);
            }
        }
        if let Some(g) = world.geom {
            return g.point_distance(probe, 1.4);
        }
        1.4
    }

    /// Exact segment sweep combining `RespawnPit`, analytical `DynamicObstacle`s,
    /// `WorldClearance` sphere-skip, and `Geometry::capsule_sweep` (zero thin-wall tunneling).
    pub fn sweep_segment(
        a: [f32; 3],
        b: [f32; 3],
        r_eff: f32,
        cap_h: f32,
        grounded_lift: bool,
        world: &TasWorldRef<'_>,
    ) -> Option<f32> {
        Self::sweep_segment_ext(a, b, r_eff, cap_h, grounded_lift, false, world)
    }

    /// Extended segment sweep with optional `ignore_dynamic_barriers` (for Wukong Cloud Walker ghost flight).
    pub fn sweep_segment_ext(
        a: [f32; 3],
        b: [f32; 3],
        r_eff: f32,
        cap_h: f32,
        grounded_lift: bool,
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

        // 2. Analytical DynamicObstacle check (PopUpBarrier & TallPillar are solid; skipped in Wukong ghost flight).
        if !ignore_dynamic_barriers {
            for obs in world.dynamics {
                if !matches!(obs.kind, DynamicObstacleKind::PopUpBarrier | DynamicObstacleKind::TallPillar) {
                    continue;
                }
                let lo = [obs.lo[0] - r_eff, obs.lo[1] - cap_h, obs.lo[2] - r_eff];
                let hi = [obs.hi[0] + r_eff, obs.hi[1], obs.hi[2] + r_eff];
                if let Some(t) = seg_aabb_hit(a, b, lo, hi) {
                    best_t = Some(best_t.map_or(t, |bt| bt.min(t)));
                }
            }
        }

        // 3. Static geometry: WorldClearance sphere-skip -> exact Geometry::capsule_sweep.
        if let Some(g) = world.geom {
            let seg_len = d3(a, b);
            let skip = world.clearance.is_some_and(|wc| {
                let mid = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1]) + 0.60, 0.5 * (a[2] + b[2])];
                wc.clearance(mid).is_some_and(|c| c - 0.40 > 0.5 * seg_len + r_eff + 0.15)
            });
            if !skip {
                let lift = if grounded_lift { 0.22 } else { 0.0 };
                let cap = Capsule { radius: r_eff, height: (cap_h - lift).max(r_eff * 2.0 + 0.05) };
                let sa = [a[0], a[1] + lift, a[2]];
                let sb = [b[0], b[1] + lift, b[2]];
                if let Some(t) = g.capsule_sweep(sa, sb, cap) {
                    best_t = Some(best_t.map_or(t, |bt| bt.min(t)));
                }
            }
        }

        best_t
    }

    /// Detects floor height directly beneath `pos` via `Geometry::raycast_normal` and `Nav::ground`.
    pub fn find_ground(pos: [f32; 3], world: &TasWorldRef<'_>) -> Option<f32> {
        let mut best: Option<f32> = None;
        if let Some(g) = world.geom {
            let top = [pos[0], pos[1] + 0.55, pos[2]];
            let bot = [pos[0], pos[1] - 0.45, pos[2]];
            if let Some((t, n)) = g.raycast_normal(top, bot) {
                if n[1] > 0.55 {
                    best = Some(top[1] + (bot[1] - top[1]) * t);
                }
            }
        }
        if let Some(nav) = world.nav {
            if let Some(gy) = nav.ground(pos[0], pos[2], pos[1]) {
                if (gy - pos[1]).abs() <= 0.60 {
                    best = Some(best.map_or(gy, |b| if (gy - pos[1]).abs() < (b - pos[1]).abs() { gy } else { b }));
                }
            }
        }
        best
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
    /// using `WorldClearance` sphere-skip + exact `capsule_sweep` with `r_eff`.
    pub fn sling_clear_dist(
        pos: [f32; 3],
        dir3: [f32; 3],
        max_dist: f32,
        r_eff: f32,
        grounded: bool,
        world: &TasWorldRef<'_>,
    ) -> f32 {
        let d = norm3(dir3);
        let lift = if grounded { 0.25 } else { 0.0 };
        let a = [pos[0], pos[1] + lift, pos[2]];
        let b = [a[0] + d[0] * max_dist, a[1] + d[1] * max_dist, a[2] + d[2] * max_dist];
        let cap = MovementProfile::OperatorParkour.capsule(false);
        match Self::sweep_segment(a, b, r_eff, cap.height, false, world) {
            Some(t) => ((t * max_dist) - r_eff).max(0.0),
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

        // Apply instantaneous impulse / mode transition at t = 0.
        match action {
            TasAction::Sprint { dir } => {
                wish_xz = norm2(dir);
                if is_gauss_rush && st.grounded && st.frame_energy > 1.0 {
                    ground_target_speed = ab.gauss_rush_speed * s;
                    st.mode = MoveMode::SpeedSprint;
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
                ground_target_speed = m.slide_speed * s * speed_mult;
                if st.grounded {
                    st.mode = if speed_mult > 1.01 { MoveMode::SpeedSprint } else { MoveMode::ParkourGround };
                    let h = st.speed_xz().max(m.slide_speed * s * speed_mult);
                    st.vel[0] = wish_xz[0] * h;
                    st.vel[2] = wish_xz[1] * h;
                    st.action_lock_s = 0.0;
                }
            }
            TasAction::GroundRoll { dir } => {
                wish_xz = norm2(dir);
                ground_target_speed = m.ground_roll_speed * s * speed_mult;
                if st.grounded {
                    st.mode = if speed_mult > 1.01 { MoveMode::SpeedSprint } else { MoveMode::ParkourGround };
                    let h = st.speed_xz().max(m.ground_roll_speed * s * speed_mult);
                    st.vel[0] = wish_xz[0] * h;
                    st.vel[2] = wish_xz[1] * h;
                    st.action_lock_s = m.ground_roll_s;
                }
            }
            TasAction::BulletJump { yaw, pitch } => {
                let d = [yaw.sin(), yaw.cos()];
                wish_xz = d;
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
            TasAction::GlideRoll { yaw } => {
                let d = [yaw.sin(), yaw.cos()];
                wish_xz = d;
                glide_active = true;
                if !st.grounded && st.air_roll_ok {
                    st.air_roll_ok = false;
                    let h = st.speed_xz() + m.ctrl_roll_boost * s * speed_mult.min(1.25);
                    st.vel[0] = d[0] * h;
                    st.vel[2] = d[1] * h;
                    st.vel[1] = st.vel[1].clamp(-0.6, m.ctrl_roll_vy);
                    st.mode = MoveMode::ParkourAir;
                }
            }
            TasAction::AirRoll { yaw } => {
                let d = [yaw.sin(), yaw.cos()];
                wish_xz = d;
                if !st.grounded && st.air_roll_ok {
                    st.air_roll_ok = false;
                    let h = st.speed_xz() + m.air_roll_boost * s * speed_mult.min(1.25);
                    st.vel[0] = d[0] * h;
                    st.vel[2] = d[1] * h;
                    st.vel[1] = st.vel[1].min(m.air_roll_vy);
                    st.mode = MoveMode::ParkourAir;
                }
            }
            TasAction::DoubleJump { dir } => {
                let d = norm2(dir);
                wish_xz = d;
                if !st.grounded && st.air_jumps > 0 {
                    st.air_jumps -= 1;
                    let h = st.speed_xz().max(m.sprint_speed * s);
                    st.vel[0] = d[0] * h;
                    st.vel[2] = d[1] * h;
                    st.vel[1] = st.vel[1].max(m.double_jump_vv);
                    st.mode = MoveMode::ParkourAir;
                }
            }
            TasAction::BrakeDoubleJump => {
                if !st.grounded && st.air_jumps > 0 {
                    st.air_jumps -= 1;
                    st.vel[0] *= 0.35;
                    st.vel[2] *= 0.35;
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
                // Blend slight push-off along wall normal so capsule cleanly separates from wall.
                let push = norm2([d[0] + normal[0] * 0.35, d[1] + normal[2] * 0.35]);
                wish_xz = push;
                let h = st.speed_xz().max(m.wall_hop_vh * s);
                st.vel[0] = push[0] * h;
                st.vel[2] = push[1] * h;
                st.vel[1] = m.wall_hop_vv;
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
                    st.mode = if st.mode == MoveMode::OperatorSling {
                        if st.grounded { MoveMode::ParkourGround } else { MoveMode::ParkourAir }
                    } else {
                        MoveMode::OperatorSling
                    };
                    // ~180 ms Warframe <-> Operator transference animation delay.
                    st.action_lock_s = 0.18;
                    st.transference_cd_s = 0.25;
                }
            }
            TasAction::VoidSling { yaw, pitch, charge_s } => {
                if st.sling_energy >= 25.0 {
                    is_sling_action = true;
                    let charge = charge_s.clamp(0.0, 0.35);
                    let max_dist = 16.0 + (charge / 0.35) * 8.0;
                    // Scale drain proportionally to dt_total (25 energy per full ~0.38 s sling).
                    let drain = (25.0 * (dt_total / 0.38).min(1.0)).min(st.sling_energy);
                    st.sling_energy = (st.sling_energy - drain).max(0.0);
                    // Sling energy regenerates passively, so only apply a light tiebreaker cost.
                    energy_used += 2.0 * (dt_total / 0.38).min(1.0);
                    if st.mode != MoveMode::OperatorSling {
                        st.mode = MoveMode::OperatorSling;
                        st.action_lock_s = st.action_lock_s.max(0.18);
                        st.transference_cd_s = 0.25;
                    }
                    let cp = pitch.cos();
                    let mut dir3 = norm3([yaw.sin() * cp, pitch.sin(), yaw.cos() * cp]);
                    if launched_from_ground && dir3[1] < 0.05 {
                        dir3 = norm3([dir3[0], 0.05, dir3[2]]);
                    }
                    let sling_spd = (max_dist / 0.38).clamp(38.0, 56.0) * s;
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
        let mut min_clearance = if world.clearance.is_some() {
            Self::sample_clearance(st.pos, world)
        } else {
            4.0
        };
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
                [prev[0] + st.vel[0] * sub_dt, prev[1], prev[2] + st.vel[2] * sub_dt]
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
            let ignore_dyn = profile == MovementProfile::WukongCloud && st.mode == MoveMode::Flight3D;
            let floor_lift = st.grounded || (sub_i == 0 && launched_from_ground && next[1] >= prev[1] - 0.05);
            if let Some(t) = Self::sweep_segment_ext(prev, next, r_eff, cap.height, floor_lift, ignore_dyn, world) {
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
                        hit_normal = g.raycast_normal(pa, pb).map(|(_, n)| n);
                    }
                }
                // Check whether a falling airborne capsule touched a walkable floor rather than a vertical wall.
                let landed_gy = if flight_target.is_none() && st.mode != MoveMode::Flight3D && !st.grounded && st.vel[1] < -0.1 {
                    Self::find_ground(st.pos, world).filter(|&gy| (st.pos[1] - gy).abs() <= 0.25)
                } else {
                    None
                };
                if let Some(gy) = landed_gy {
                    st.pos[1] = gy;
                    st.vel[0] *= m.landing_keep;
                    st.vel[2] *= m.landing_keep;
                    st.vel[1] = 0.0;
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
                if let Some(n) = hit_normal {
                    if n[1].abs() < 0.5 {
                        let sep = [st.pos[0] + n[0] * 0.04, st.pos[1], st.pos[2] + n[2] * 0.04];
                        if Self::sweep_segment(st.pos, sep, r_eff * 0.9, cap.height, floor_lift, world).is_none() {
                            st.pos = sep;
                        }
                    }
                }
                st.vel = [0.0; 3];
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
                if let Some(gy) = Self::find_ground(st.pos, world) {
                    if st.pos[1] <= gy + 0.12 && st.vel[1] <= 0.0 {
                        if !st.grounded {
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

            if world.clearance.is_some() {
                let c = Self::sample_clearance(st.pos, world);
                if c < min_clearance {
                    min_clearance = c;
                }
            }
            if record_points {
                points.push(st.pos);
            }
        }

        if !hit_wall && world.clearance.is_none() {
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

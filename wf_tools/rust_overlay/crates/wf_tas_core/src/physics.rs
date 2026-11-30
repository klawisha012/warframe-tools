//! Layer 2 physics: `TasPhysics` wrapping `wf_nav::physics::PhysicsModel` with exact
//! `WorldClearance` sphere-skip + `Geometry::capsule_sweep` + analytical `DynamicObstacle` collision.

use wf_nav::d3;
use wf_nav::navmesh::Nav;
use wf_nav::physx::{Capsule, DynamicObstacle, DynamicObstacleKind, Geometry, WorldClearance};
use wf_nav::physics::PhysicsModel;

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
}

impl Default for TasPhysics {
    fn default() -> Self {
        Self { model: PhysicsModel::default(), speed_scale: 1.0 }
    }
}

impl TasPhysics {
    pub fn new(model: PhysicsModel, speed_scale: f32) -> Self {
        Self { model, speed_scale: speed_scale.clamp(0.7, 2.5) }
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
        let mut best_t: Option<f32> = None;

        // 1. Respawn pit exclusion.
        for pit in world.pits {
            if let Some(t) = seg_aabb_hit(a, b, pit.lo, pit.hi) {
                best_t = Some(best_t.map_or(t, |bt| bt.min(t)));
            }
        }

        // 2. Analytical DynamicObstacle check (PopUpBarrier & TallPillar are solid; DoorLeaf opens).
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
        let mut energy_used = 0.0f32;
        let mut glide_active = false;
        let mut wish_xz = [0.0f32; 2];
        let mut ground_target_speed = m.sprint_speed * s;
        let mut flight_vel: Option<[f32; 3]> = None;

        // Apply instantaneous impulse / mode transition at t = 0.
        match action {
            TasAction::Sprint { dir } => {
                wish_xz = norm2(dir);
                ground_target_speed = m.sprint_speed * s;
                if st.grounded {
                    st.mode = MoveMode::ParkourGround;
                }
            }
            TasAction::Slide { dir } | TasAction::LandingCancel { dir } => {
                wish_xz = norm2(dir);
                ground_target_speed = m.slide_speed * s;
                if st.grounded {
                    st.mode = MoveMode::ParkourGround;
                    let h = st.speed_xz().max(m.slide_speed * s);
                    st.vel[0] = wish_xz[0] * h;
                    st.vel[2] = wish_xz[1] * h;
                    st.action_lock_s = 0.0;
                }
            }
            TasAction::GroundRoll { dir } => {
                wish_xz = norm2(dir);
                ground_target_speed = m.ground_roll_speed * s;
                if st.grounded {
                    st.mode = MoveMode::ParkourGround;
                    let h = st.speed_xz().max(m.ground_roll_speed * s);
                    st.vel[0] = wish_xz[0] * h;
                    st.vel[2] = wish_xz[1] * h;
                    st.action_lock_s = m.ground_roll_s;
                }
            }
            TasAction::BulletJump { yaw, pitch } => {
                let d = [yaw.sin(), yaw.cos()];
                wish_xz = d;
                let mut v = m.bj_launch(d, pitch);
                v[0] *= s;
                v[2] *= s;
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
                    let h = st.speed_xz() + m.ctrl_roll_boost * s;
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
                    let h = st.speed_xz() + m.air_roll_boost * s;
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
                    st.vel[1] = m.double_jump_vv;
                    st.mode = MoveMode::ParkourAir;
                }
            }
            TasAction::BrakeDoubleJump => {
                if !st.grounded && st.air_jumps > 0 {
                    st.air_jumps -= 1;
                    st.vel[0] *= 0.35;
                    st.vel[2] *= 0.35;
                    st.vel[1] = m.double_jump_vv;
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
                    st.transference_cd_s = 0.25;
                }
            }
            TasAction::VoidSling { yaw, pitch, charge_s } => {
                let cost = (25.0 + 15.0 * charge_s.clamp(0.0, 0.5)).min(st.sling_energy);
                if st.sling_energy >= 20.0 {
                    st.sling_energy = (st.sling_energy - cost).max(0.0);
                    energy_used += cost;
                    let cp = pitch.cos();
                    let dir3 = [yaw.sin() * cp, pitch.sin(), yaw.cos() * cp];
                    let sling_spd = 30.0 * s;
                    flight_vel = Some([dir3[0] * sling_spd, dir3[1] * sling_spd, dir3[2] * sling_spd]);
                    st.vel = flight_vel.unwrap();
                    st.grounded = false;
                    st.mode = MoveMode::OperatorSling;
                }
            }
            TasAction::FlightThrust3D { dir, boost } => {
                let d3_n = norm3(dir);
                let spd = if boost { 34.0 * s } else { 19.0 * s };
                flight_vel = Some([d3_n[0] * spd, d3_n[1] * spd, d3_n[2] * spd]);
                st.vel = flight_vel.unwrap();
                st.grounded = false;
                st.mode = MoveMode::Flight3D;
                energy_used += if boost { 2.5 * dt_total } else { 1.0 * dt_total };
                st.frame_energy = (st.frame_energy - energy_used).max(0.0);
            }
            TasAction::AbilityCast(_slot) => {
                let cost = 25.0;
                if st.frame_energy >= cost {
                    st.frame_energy -= cost;
                    energy_used += cost;
                    st.buff_remaining_s = 8.0;
                }
            }
            TasAction::WormholeCast { target } => {
                let cost = 50.0;
                if st.frame_energy >= cost {
                    st.frame_energy -= cost;
                    energy_used += cost;
                    let cap = profile.capsule(false);
                    if Self::sweep_segment(st.pos, target, r_eff, cap.height, false, world).is_none() {
                        st.pos = target;
                    }
                }
            }
        }

        // Substep integration (<= 0.10 s per substep; continuous `capsule_sweep` prevents thin-wall tunneling at any speed).
        let max_sub_dt = if record_points { 0.05 } else { 0.11 };
        let sub_steps = ((dt_total / max_sub_dt).ceil() as usize).max(1);
        let sub_dt = dt_total / sub_steps as f32;
        let mut hit_wall = false;
        let mut hit_normal = None;
        let mut min_clearance = if world.clearance.is_some() {
            Self::sample_clearance(st.pos, world)
        } else {
            4.0
        };
        let mut points = if record_points { Vec::with_capacity(sub_steps + 1) } else { Vec::new() };
        if record_points {
            points.push(st.pos);
        }

        for _ in 0..sub_steps {
            st.wall_hop_cd_s = (st.wall_hop_cd_s - sub_dt).max(0.0);
            st.action_lock_s = (st.action_lock_s - sub_dt).max(0.0);
            st.transference_cd_s = (st.transference_cd_s - sub_dt).max(0.0);
            st.buff_remaining_s = (st.buff_remaining_s - sub_dt).max(0.0);
            if st.mode != MoveMode::OperatorSling {
                st.sling_energy = (st.sling_energy + 25.0 * sub_dt).min(100.0);
            }

            let prev = st.pos;
            let next = if let Some(fv) = flight_vel {
                st.vel = fv;
                [prev[0] + fv[0] * sub_dt, prev[1] + fv[1] * sub_dt, prev[2] + fv[2] * sub_dt]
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

            let cap = profile.capsule(st.grounded);
            if let Some(t) = Self::sweep_segment(prev, next, r_eff, cap.height, st.grounded, world) {
                hit_wall = true;
                let safe = (t - 0.05).max(0.0);
                st.pos = [
                    prev[0] + (next[0] - prev[0]) * safe,
                    prev[1] + (next[1] - prev[1]) * safe,
                    prev[2] + (next[2] - prev[2]) * safe,
                ];
                if hit_normal.is_none() {
                    if let Some(g) = world.geom {
                        let pa = [prev[0], prev[1] + 0.8, prev[2]];
                        let pb = [next[0], next[1] + 0.8, next[2]];
                        hit_normal = g.raycast_normal(pa, pb).map(|(_, n)| n);
                    }
                }
                st.vel = [0.0; 3];
                min_clearance = 0.0;
                if record_points {
                    points.push(st.pos);
                }
                break;
            }

            st.pos = next;
            if flight_vel.is_none() && (st.grounded || st.vel[1] <= 0.0) {
                if let Some(gy) = Self::find_ground(st.pos, world) {
                    if st.pos[1] <= gy + 0.12 && st.vel[1] <= 0.0 {
                        if !st.grounded {
                            st.vel[0] *= m.landing_keep;
                            st.vel[2] *= m.landing_keep;
                        }
                        st.pos[1] = gy;
                        st.vel[1] = 0.0;
                        st.grounded = true;
                        st.mode = MoveMode::ParkourGround;
                        st.air_jumps = 1;
                        st.air_roll_ok = true;
                    }
                } else if st.grounded {
                    st.grounded = false;
                    st.mode = MoveMode::ParkourAir;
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

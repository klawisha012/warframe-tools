//! Speed-frame ability build parameters, physical desync observer, Nova Wormhole targeting,
//! and Open-World `Archwing` / `K-Drive` dynamics (#57, #65).

use serde::{Deserialize, Serialize};
use wf_spatial::d3;
use wf_spatial::physx::DynamicObstacleKind;

use crate::air_field::{seg_aabb_hit, AirField};
use crate::physics::{norm2, norm3, TasPhysics, TasWorldRef};
use crate::state::{AgentState, MoveMode, MovementProfile};

fn default_gauss_cancel_s() -> f32 { 0.25 }
fn default_gauss_cancel_m() -> f32 { 7.0 }
fn default_gauss_max_turn_deg() -> f32 { 38.0 }
fn default_zephyr_energy_cost() -> f32 { 25.0 }
fn default_zephyr_min_ceiling_m() -> f32 { 4.5 }
fn default_archwing_afterburner_speed() -> f32 { 58.0 }
fn default_archwing_damping() -> f32 { 6.5 }
fn default_archwing_blink_range_m() -> f32 { 100.0 }
fn default_archwing_blink_cooldown_s() -> f32 { 3.0 }
fn default_archwing_blink_min_los_m() -> f32 { 90.0 }
fn default_kdrive_cruise_speed() -> f32 { 27.0 }
fn default_kdrive_min_turn_radius_m() -> f32 { 6.5 }
fn default_vehicle_dismount_dist_m() -> f32 { 15.0 }

/// Optional per-profile build parameters with sensible Warframe defaults.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AbilityBuildParams {
    pub titania_energy_min: f32,
    pub titania_capsule_radius: f32,
    pub cloud_duration_s: f32,
    pub cloud_energy_cost: f32,
    pub speed_duration_s: f32,
    pub speed_multiplier: f32,
    pub speed_energy_cost: f32,
    pub gauss_hold_rush: bool,
    pub gauss_rush_speed: f32,
    pub gauss_energy_cost: f32,
    pub wormhole_range_m: f32,
    pub wormhole_energy_cost: f32,
    pub wormhole_min_gain_s: f32,
    #[serde(default = "default_gauss_cancel_s")]
    pub gauss_pre_turn_cancel_s: f32,
    #[serde(default = "default_gauss_cancel_m")]
    pub gauss_pre_turn_cancel_m: f32,
    #[serde(default = "default_gauss_max_turn_deg")]
    pub gauss_max_turn_deg: f32,
    #[serde(default = "default_zephyr_energy_cost")]
    pub zephyr_tailwind_energy_cost: f32,
    #[serde(default = "default_zephyr_min_ceiling_m")]
    pub zephyr_min_ceiling_m: f32,
    #[serde(default = "default_archwing_afterburner_speed")]
    pub archwing_afterburner_speed: f32,
    #[serde(default = "default_archwing_damping")]
    pub archwing_damping: f32,
    #[serde(default = "default_archwing_blink_range_m")]
    pub archwing_blink_range_m: f32,
    #[serde(default = "default_archwing_blink_cooldown_s")]
    pub archwing_blink_cooldown_s: f32,
    #[serde(default = "default_archwing_blink_min_los_m")]
    pub archwing_blink_min_los_m: f32,
    #[serde(default = "default_kdrive_cruise_speed")]
    pub kdrive_cruise_speed: f32,
    #[serde(default = "default_kdrive_min_turn_radius_m")]
    pub kdrive_min_turn_radius_m: f32,
    #[serde(default = "default_vehicle_dismount_dist_m")]
    pub vehicle_dismount_dist_m: f32,
}

impl AbilityBuildParams {
    pub const fn default_const() -> Self {
        Self {
            titania_energy_min: 35.0,
            titania_capsule_radius: 0.26,
            cloud_duration_s: 2.0,
            cloud_energy_cost: 25.0,
            speed_duration_s: 10.0,
            speed_multiplier: 1.60,
            speed_energy_cost: 25.0,
            gauss_hold_rush: true,
            gauss_rush_speed: 26.0,
            gauss_energy_cost: 15.0,
            wormhole_range_m: 50.0,
            wormhole_energy_cost: 75.0,
            wormhole_min_gain_s: 0.85,
            gauss_pre_turn_cancel_s: 0.25,
            gauss_pre_turn_cancel_m: 7.0,
            gauss_max_turn_deg: 38.0,
            zephyr_tailwind_energy_cost: 25.0,
            zephyr_min_ceiling_m: 4.5,
            archwing_afterburner_speed: 58.0,
            archwing_damping: 6.5,
            archwing_blink_range_m: 100.0,
            archwing_blink_cooldown_s: 3.0,
            archwing_blink_min_los_m: 90.0,
            kdrive_cruise_speed: 27.0,
            kdrive_min_turn_radius_m: 6.5,
            vehicle_dismount_dist_m: 15.0,
        }
    }
}

impl Default for AbilityBuildParams {
    fn default() -> Self {
        Self::default_const()
    }
}

/// Recovery directive emitted by [`DesyncObserver`] for unmapped toggle abilities.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DesyncCorrection {
    #[default]
    None,
    /// Gravity pulled the agent downward while ascending in `Flight3D`, or Razorwing energy stopped draining.
    ResetToParkourAir,
    /// `TitaniaFlight` is hovering near an `[X]` interact stop: toggle `[4]` and block `[X]` until grounded.
    ExitFlightForInteract,
}

/// Physical desync observer for unmapped toggle/duration abilities (`Titania [4]`, `Wukong [2]`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DesyncObserver {
    fall_since_ms: Option<u64>,
    energy_stall_since_ms: Option<u64>,
    last_energy: Option<f32>,
}

impl DesyncObserver {
    pub const GRAVITY_FALL_VY_M_S: f32 = -3.0;
    pub const GRAVITY_DESYNC_MS: u64 = 150;
    pub const ENERGY_STALL_MS: u64 = 600;
    pub const HOVER_VY_EPS_M_S: f32 = 0.5;

    pub fn reset(&mut self) {
        self.fall_since_ms = None;
        self.energy_stall_since_ms = None;
        self.last_energy = None;
    }

    /// Evaluates one live tick and returns a [`DesyncCorrection`] if physical motion or energy
    /// contradicts the modeled ability toggle state.
    #[allow(clippy::too_many_arguments)]
    pub fn observe(
        &mut self,
        now_ms: u64,
        profile: MovementProfile,
        mode: MoveMode,
        vel: [f32; 3],
        grounded: bool,
        frame_energy: f32,
        holding_ascend: bool,
        interact_requested: bool,
    ) -> DesyncCorrection {
        // Interact [X] guard: Titania hovering in Razorwing must exit ([4]) and land before [X].
        if interact_requested
            && profile == MovementProfile::TitaniaFlight
            && mode == MoveMode::Flight3D
            && !grounded
            && vel[1].abs() < Self::HOVER_VY_EPS_M_S
        {
            self.fall_since_ms = None;
            self.energy_stall_since_ms = None;
            self.last_energy = Some(frame_energy);
            return DesyncCorrection::ExitFlightForInteract;
        }

        if mode != MoveMode::Flight3D || grounded {
            self.fall_since_ms = None;
            self.energy_stall_since_ms = None;
            self.last_energy = Some(frame_energy);
            return DesyncCorrection::None;
        }

        // 1. Gravity-fall guard: falling faster than -3.0 m/s for > 150 ms while holding ascend.
        if holding_ascend && vel[1] < Self::GRAVITY_FALL_VY_M_S {
            let start = *self.fall_since_ms.get_or_insert(now_ms);
            if now_ms.saturating_sub(start) > Self::GRAVITY_DESYNC_MS {
                self.reset();
                return DesyncCorrection::ResetToParkourAir;
            }
        } else {
            self.fall_since_ms = None;
        }

        // 2. Razorwing energy-drain guard: airborne in TitaniaFlight with zero drain for > 600 ms.
        if profile == MovementProfile::TitaniaFlight {
            let draining = self.last_energy.is_some_and(|prev| frame_energy < prev - 0.01);
            self.last_energy = Some(frame_energy);
            if draining {
                self.energy_stall_since_ms = None;
            } else {
                let start = *self.energy_stall_since_ms.get_or_insert(now_ms);
                if now_ms.saturating_sub(start) > Self::ENERGY_STALL_MS {
                    self.reset();
                    return DesyncCorrection::ResetToParkourAir;
                }
            }
        } else {
            self.energy_stall_since_ms = None;
            self.last_energy = Some(frame_energy);
        }

        DesyncCorrection::None
    }

    /// Applies a `ResetToParkourAir` correction directly to an [`AgentState`].
    pub fn apply_correction(state: &mut AgentState, correction: DesyncCorrection) {
        if correction == DesyncCorrection::ResetToParkourAir {
            state.mode = MoveMode::ParkourAir;
            state.buff_remaining_s = 0.0;
        }
    }
}

/// Casts 3D LOS rays along `-∇V(x)` plus a small cone up to `params.wormhole_range_m` via
/// `Geometry::raycast_normal`, verifying landing clearance `> r_safe` and
/// `V(dest) + cast_cost + params.wormhole_min_gain_s < V(now)`.
pub fn find_wormhole_target(
    pos: [f32; 3],
    frame_energy: f32,
    air_field: &AirField,
    world: &TasWorldRef<'_>,
    r_safe: f32,
    params: &AbilityBuildParams,
) -> Option<[f32; 3]> {
    const CAST_COST_S: f32 = 0.25;
    const MIN_PORTAL_DIST_M: f32 = 8.0;

    if frame_energy < params.wormhole_energy_cost || params.wormhole_range_m < MIN_PORTAL_DIST_M {
        return None;
    }

    let v_now = air_field.cost_to_go(pos);
    let desc = air_field.descent_dir(pos);
    let local_goal = air_field.local_goal();
    let goal_dir = norm3([
        local_goal[0] - pos[0],
        local_goal[1] - pos[1],
        local_goal[2] - pos[2],
    ]);
    let range = params.wormhole_range_m;
    let eye = [pos[0], pos[1] + 1.25, pos[2]];
    let goal_dist = d3(pos, local_goal);

    // Base headings: local -∇V(x) plus direct line to local_goal (avoids 1.5 m grid quantization hitting side walls).
    let bases = [desc, goal_dir];
    const CONE: &[(f32, f32)] = &[
        (0.0, 0.0),
        (0.0, 0.12),
        (0.16, 0.0),
        (-0.16, 0.0),
    ];

    let mut best: Option<(f32, [f32; 3])> = None;

    for base in bases {
        let yaw0 = base[0].atan2(base[2]);
        let pitch0 = base[1].clamp(-0.999, 0.999).asin();
        for &(dy, dp) in CONE {
            let y = yaw0 + dy;
            let p = (pitch0 + dp).clamp(-1.35, 1.35);
            let cp = p.cos();
            let dir3 = norm3([y.sin() * cp, p.sin(), y.cos() * cp]);
            let ray_end = [eye[0] + dir3[0] * range, eye[1] + dir3[1] * range, eye[2] + dir3[2] * range];

            let mut max_clear = range;
            if let Some(g) = world.geom {
                if let Some((t, _n)) = g.raycast_normal(eye, ray_end) {
                    max_clear = max_clear.min((t * range - (r_safe + 0.55)).max(0.0));
                }
            }
            // Clip ray against solid dynamic barriers and respawn pits.
            for obs in world.dynamics {
                if !matches!(obs.kind, DynamicObstacleKind::PopUpBarrier | DynamicObstacleKind::TallPillar) {
                    continue;
                }
                let lo = [obs.lo[0] - r_safe, obs.lo[1] - 1.2, obs.lo[2] - r_safe];
                let hi = [obs.hi[0] + r_safe, obs.hi[1], obs.hi[2] + r_safe];
                if let Some(t) = seg_aabb_hit(eye, ray_end, lo, hi) {
                    max_clear = max_clear.min((t * range - (r_safe + 0.35)).max(0.0));
                }
            }
            if max_clear < MIN_PORTAL_DIST_M {
                continue;
            }

            // Test full clear reach, local-goal distance (avoids overshooting), and 70% reach.
            let dists = [
                max_clear,
                goal_dist.min(max_clear),
                max_clear * 0.70,
            ];
            for dist in dists {
                if dist < MIN_PORTAL_DIST_M {
                    continue;
                }
                let dest = [
                    pos[0] + dir3[0] * dist,
                    pos[1] + dir3[1] * dist,
                    pos[2] + dir3[2] * dist,
                ];
                // Reject destinations inside respawn pits.
                if world.pits.iter().any(|pit| pit.contains(dest)) {
                    continue;
                }
                if TasPhysics::sample_clearance(dest, world) <= r_safe {
                    continue;
                }
                let v_dest = air_field.cost_to_go(dest);
                if v_dest + CAST_COST_S + params.wormhole_min_gain_s < v_now
                    && best.is_none_or(|(bv, _)| v_dest < bv)
                {
                    best = Some((v_dest, dest));
                }
            }
        }
    }

    best.map(|(_, dest)| dest)
}

/// Returns `true` when Gauss `MachRush` must proactively cancel (`0.25 s` / `7 m` before a
/// `> 38 deg` sharp corner or dead-end wall) so Gauss never slams head-first into corridor walls.
#[inline]
pub fn should_cancel_gauss_rush(
    corridor_straight_m: f32,
    upcoming_turn_deg: f32,
    speed_m_s: f32,
    params: &AbilityBuildParams,
) -> bool {
    let eff_speed = speed_m_s.max(params.gauss_rush_speed * 0.8);
    let cancel_dist_m =
        (eff_speed * params.gauss_pre_turn_cancel_s).max(params.gauss_pre_turn_cancel_m);
    (upcoming_turn_deg > params.gauss_max_turn_deg && corridor_straight_m <= cancel_dist_m)
        || corridor_straight_m <= 4.0
}

/// Measures clear 3D LOS distance along `dir3` up to `max_range_m` against `Geometry` and solid `DynamicObstacle`s.
pub fn clear_los_range_m(
    pos: [f32; 3],
    dir3: [f32; 3],
    max_range_m: f32,
    r_safe: f32,
    world: &TasWorldRef<'_>,
) -> f32 {
    let d = norm3(dir3);
    let eye = [pos[0], pos[1] + 1.25, pos[2]];
    let end = [
        eye[0] + d[0] * max_range_m,
        eye[1] + d[1] * max_range_m,
        eye[2] + d[2] * max_range_m,
    ];
    let mut clear = max_range_m;
    if let Some(g) = world.geom {
        if let Some((t, _)) = g.raycast_normal(eye, end) {
            clear = clear.min((t * max_range_m - r_safe).max(0.0));
        }
    }
    for obs in world.dynamics {
        if !matches!(
            obs.kind,
            DynamicObstacleKind::PopUpBarrier | DynamicObstacleKind::TallPillar
        ) {
            continue;
        }
        let lo = [obs.lo[0] - r_safe, obs.lo[1] - 1.2, obs.lo[2] - r_safe];
        let hi = [obs.hi[0] + r_safe, obs.hi[1], obs.hi[2] + r_safe];
        if let Some(t) = seg_aabb_hit(eye, end, lo, hi) {
            clear = clear.min((t * max_range_m - r_safe).max(0.0));
        }
    }
    clear
}

/// Simulates Open-World `Archwing` 6-DoF high-speed thrust, exponential velocity damping,
/// and cooldown `Blink` forward pulse (`>= 90 m` clear LOS).
#[allow(clippy::too_many_arguments)]
pub fn step_archwing_6dof(
    pos: [f32; 3],
    vel: [f32; 3],
    wish_dir: [f32; 3],
    afterburner: bool,
    request_blink: bool,
    dt_s: f32,
    world: &TasWorldRef<'_>,
    params: &AbilityBuildParams,
) -> ([f32; 3], [f32; 3], bool) {
    let dt = dt_s.max(0.0);
    let dir = norm3(wish_dir);
    let probe_range = params.archwing_blink_range_m.max(params.archwing_blink_min_los_m);
    let clear_los = clear_los_range_m(pos, dir, probe_range, 0.65, world);

    let mut base_pos = pos;
    let mut blinked = false;
    if request_blink && clear_los >= params.archwing_blink_min_los_m {
        let blink_dist = if world.geom.is_some() || !world.dynamics.is_empty() {
            (clear_los - 1.5).clamp(params.archwing_blink_min_los_m * 0.95, params.archwing_blink_range_m)
        } else {
            params.archwing_blink_range_m
        };
        base_pos = [
            pos[0] + dir[0] * blink_dist,
            pos[1] + dir[1] * blink_dist,
            pos[2] + dir[2] * blink_dist,
        ];
        blinked = true;
    }

    let target_spd = if afterburner {
        params.archwing_afterburner_speed
    } else {
        params.archwing_afterburner_speed * 0.55
    };
    let target_vel = [dir[0] * target_spd, dir[1] * target_spd, dir[2] * target_spd];
    let damp = 1.0 - (-params.archwing_damping.max(0.5) * dt).exp();
    let mut next_vel = [
        vel[0] + (target_vel[0] - vel[0]) * damp,
        vel[1] + (target_vel[1] - vel[1]) * damp,
        vel[2] + (target_vel[2] - vel[2]) * damp,
    ];
    let raw_next = [
        base_pos[0] + next_vel[0] * dt,
        base_pos[1] + next_vel[1] * dt,
        base_pos[2] + next_vel[2] * dt,
    ];
    let next_pos = if let Some(t) = TasPhysics::sweep_segment(base_pos, raw_next, 0.45, 1.2, false, world) {
        let safe = (t - 0.05).max(0.0);
        next_vel = [next_vel[0] * 0.25, next_vel[1] * 0.25, next_vel[2] * 0.25];
        [
            base_pos[0] + (raw_next[0] - base_pos[0]) * safe,
            base_pos[1] + (raw_next[1] - base_pos[1]) * safe,
            base_pos[2] + (raw_next[2] - base_pos[2]) * safe,
        ]
    } else {
        raw_next
    };
    (next_pos, next_vel, blinked)
}

#[inline]
fn wrap_pi(mut rad: f32) -> f32 {
    while rad > std::f32::consts::PI {
        rad -= std::f32::consts::TAU;
    }
    while rad < -std::f32::consts::PI {
        rad += std::f32::consts::TAU;
    }
    rad
}

/// Simulates Open-World `K-Drive` ground steering with minimum turn-radius kinematics
/// (`omega_max = v / kdrive_min_turn_radius_m`), turn speed modulation, and small-obstacle hops.
pub fn step_kdrive_turn(
    pos: [f32; 3],
    vel_xz: [f32; 2],
    wish_dir_xz: [f32; 2],
    jump_obstacle: bool,
    dt_s: f32,
    params: &AbilityBuildParams,
) -> ([f32; 3], [f32; 3], f32) {
    let dt = dt_s.max(0.0);
    let w = norm2(wish_dir_xz);
    let cur_spd = vel_xz[0].hypot(vel_xz[1]);
    let cur_yaw = if cur_spd > 0.5 {
        vel_xz[0].atan2(vel_xz[1])
    } else {
        w[0].atan2(w[1])
    };
    let wish_yaw = w[0].atan2(w[1]);
    let raw_delta = wrap_pi(wish_yaw - cur_yaw);

    let r_min = params.kdrive_min_turn_radius_m.max(1.5);
    let turn_spd = cur_spd.max(params.kdrive_cruise_speed * 0.5);
    let max_yaw_step = (turn_spd / r_min) * dt;
    let applied_delta = raw_delta.clamp(-max_yaw_step, max_yaw_step);
    let next_yaw = cur_yaw + applied_delta;
    let dir = [next_yaw.sin(), next_yaw.cos()];

    let excess_turn = (raw_delta.abs() - max_yaw_step).clamp(0.0, 1.2);
    let turn_throttle = (1.0 - 0.30 * excess_turn).clamp(0.65, 1.0);
    let target_spd = params.kdrive_cruise_speed * turn_throttle;
    let next_spd = cur_spd + (target_spd - cur_spd) * (8.5 * dt).min(1.0);
    let vy = if jump_obstacle { 7.5 } else { 0.0 };

    let next_vel = [dir[0] * next_spd, vy, dir[1] * next_spd];
    let next_pos = [
        pos[0] + next_vel[0] * dt,
        pos[1] + vy * dt,
        pos[2] + next_vel[2] * dt,
    ];
    (next_pos, next_vel, applied_delta)
}

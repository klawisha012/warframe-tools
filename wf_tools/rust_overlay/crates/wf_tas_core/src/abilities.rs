//! Speed-frame ability build parameters, physical desync observer, and Nova Wormhole targeting (#57).

use serde::{Deserialize, Serialize};
use wf_nav::d3;
use wf_nav::physx::DynamicObstacleKind;

use crate::air_field::{seg_aabb_hit, AirField};
use crate::physics::{norm3, TasPhysics, TasWorldRef};
use crate::state::{AgentState, MoveMode, MovementProfile};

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
}

impl AbilityBuildParams {
    pub const fn default_const() -> Self {
        Self {
            titania_energy_min: 35.0,
            titania_capsule_radius: 0.26,
            cloud_duration_s: 2.0,
            cloud_energy_cost: 25.0,
            speed_duration_s: 10.0,
            speed_multiplier: 1.50,
            speed_energy_cost: 25.0,
            gauss_hold_rush: true,
            gauss_rush_speed: 26.0,
            gauss_energy_cost: 15.0,
            wormhole_range_m: 50.0,
            wormhole_energy_cost: 75.0,
            wormhole_min_gain_s: 0.85,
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
        // Interact [X] guard: Titania hovering must exit Razorwing ([4]) and land before [X].
        if interact_requested
            && profile == MovementProfile::TitaniaFlight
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
                if world.pits.iter().any(|pit| {
                    dest[0] >= pit.lo[0]
                        && dest[0] <= pit.hi[0]
                        && dest[1] >= pit.lo[1]
                        && dest[1] <= pit.hi[1]
                        && dest[2] >= pit.lo[2]
                        && dest[2] <= pit.hi[2]
                }) {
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

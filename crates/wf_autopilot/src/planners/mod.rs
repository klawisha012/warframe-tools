//! Per-medium candidate generators and stability gates (ADR-0016).
//!
//! Splits monolithic candidate selection by **Locomotion Medium**:
//! - `ground`: walking, `Slide`, `GroundRoll`, stability-gated `BulletJump`, precision `[X]` approach, speed-frame buffs.
//! - `air`: `LandingCancel` on steep falls, wall-safe `AirRoll`/`GlideRoll`, `BrakeDoubleJump`, `DoubleJump`, `AimGlide`, `WallHop`.
//! - `water_flight`: 6-DOF 3D navigation shared by Sharkwing (`Water`), `Flight3D`, Titania Razorwing, and Wukong Cloud Walker.
//! - `operator`: `VoidSling` corridor/shaft chaining and clean `[5]` return to Warframe.

pub mod air;
pub mod ground;
pub mod operator;
pub mod water_flight;

use serde::{Deserialize, Serialize};
use wf_spatial::d3;

use crate::abilities::AbilityBuildParams;
use crate::air_field::AirField;
use crate::mpc::{is_near_combat, TasMpcConfig};
use crate::physics::{norm2, norm3, TasPhysics, TasWorldRef};
use crate::state::{AgentState, MoveMode, MovementProfile, TasAction};

/// Physical movement domain determining which specialized planner generates candidates (ADR-0016).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LocomotionMedium {
    Ground,
    Air,
    Water,
    Flight3D,
    Operator,
}

/// Resolves the active **Locomotion Medium** from current kinodynamic state and profile.
#[inline]
pub fn detect_medium(st: &AgentState, profile: MovementProfile) -> LocomotionMedium {
    if st.in_water {
        LocomotionMedium::Water
    } else if st.mode == MoveMode::OperatorSling {
        LocomotionMedium::Operator
    } else if st.mode == MoveMode::Flight3D || profile == MovementProfile::Flight3D {
        LocomotionMedium::Flight3D
    } else if st.grounded {
        LocomotionMedium::Ground
    } else {
        LocomotionMedium::Air
    }
}

#[inline]
pub fn allows_operator_profile(profile: MovementProfile) -> bool {
    matches!(
        profile,
        MovementProfile::OperatorParkour
            | MovementProfile::WukongCloud
            | MovementProfile::VoltSpeed
            | MovementProfile::GaussRush
            | MovementProfile::NovaPortal
    )
}

/// Precomputed per-node context passed to the active **Locomotion Medium** planner.
pub struct PlanContext<'a> {
    pub st: &'a AgentState,
    pub profile: MovementProfile,
    pub ab: &'a AbilityBuildParams,
    pub air_field: &'a AirField,
    pub world: &'a TasWorldRef<'a>,
    pub cfg: &'a TasMpcConfig,
    pub r_eff: f32,
    pub is_root: bool,
    pub desc: [f32; 3],
    pub lg: [f32; 3],
    pub goal_dir: [f32; 3],
    pub goal_dir_xz: [f32; 2],
    pub dir_xz: [f32; 2],
    pub yaw: f32,
    pub pitch: f32,
    pub local_clr: f32,
    pub dist_interact: Option<f32>,
    pub interact_same_floor: bool,
    pub near_interact: bool,
    pub approach_interact: bool,
    pub near_combat: bool,
    pub op_allowed: bool,
    pub skip_roll_for_op: bool,
    pub can_enter_op_now: bool,
}

/// Builds `PlanContext` and dispatches to the dedicated planner for the current **Locomotion Medium**.
#[allow(clippy::too_many_arguments)]
pub fn generate_for_medium(
    st: &AgentState,
    profile: MovementProfile,
    ab: &AbilityBuildParams,
    air_field: &AirField,
    world: &TasWorldRef<'_>,
    cfg: &TasMpcConfig,
    r_eff: f32,
    is_root: bool,
    out: &mut Vec<TasAction>,
) {
    let desc = air_field.descent_dir(st.pos);
    let lg = air_field.local_goal();
    let goal_dir = norm3([lg[0] - st.pos[0], lg[1] - st.pos[1], lg[2] - st.pos[2]]);
    let goal_dir_xz = norm2([lg[0] - st.pos[0], lg[2] - st.pos[2]]);
    let dir_xz = norm2([desc[0], desc[2]]);
    let yaw = dir_xz[0].atan2(dir_xz[1]);
    let pitch = desc[1].clamp(-0.999, 0.999).asin();
    let local_clr = TasPhysics::sample_clearance(st.pos, world);

    let interact_need_climb = cfg.interact_stop.is_some_and(|stop| (stop[1] - st.pos[1]) > 3.0);
    let interact_same_floor = cfg.interact_stop.is_some_and(|stop| (stop[1] - st.pos[1]).abs() <= 3.5);
    let dist_interact = cfg.interact_stop.map(|stop| d3(st.pos, stop));
    let near_interact = !interact_need_climb && dist_interact.is_some_and(|d| d <= 6.5);
    let approach_interact = !interact_need_climb && dist_interact.is_some_and(|d| d <= 18.0);
    let near_combat = is_near_combat(st.pos, cfg.combat_stop, world.geom);
    let op_allowed = cfg.allow_operator && allows_operator_profile(profile);

    let offer_operator_base = match profile {
        MovementProfile::OperatorParkour => true,
        MovementProfile::WukongCloud => st.frame_energy < ab.cloud_energy_cost,
        MovementProfile::VoltSpeed => st.frame_energy < ab.speed_energy_cost || desc[1] > 0.25,
        MovementProfile::GaussRush => st.frame_energy < ab.gauss_energy_cost || desc[1] > 0.25 || !st.grounded,
        MovementProfile::NovaPortal => true,
        _ => false,
    };
    let op_corridor_ready = if is_root
        && op_allowed
        && offer_operator_base
        && !approach_interact
        && !(interact_same_floor && dist_interact.is_some_and(|d| d <= 30.0))
        && !near_combat
        && local_clr >= 0.32
    {
        let climbing_entry = (lg[1] - st.pos[1]) > 3.2;
        let min_energy = if climbing_entry { 52.0 } else { 54.0 };
        if st.sling_energy >= min_energy {
            let desc_aligned = (dir_xz[0] * goal_dir_xz[0] + dir_xz[1] * goal_dir_xz[1]) >= 0.65;
            let level_dir = norm3([dir_xz[0], 0.08, dir_xz[1]]);
            let mut clear = TasPhysics::sling_clear_dist(st.pos, goal_dir, 25.0, r_eff, st.grounded, world);
            if climbing_entry || desc_aligned {
                clear = clear
                    .max(TasPhysics::sling_clear_dist(st.pos, desc, 25.0, r_eff, st.grounded, world))
                    .max(TasPhysics::sling_clear_dist(st.pos, level_dir, 25.0, r_eff, st.grounded, world));
            }
            let min_entry_clear = if climbing_entry { 8.0 } else { 11.0 };
            let dist_ok = climbing_entry || d3(st.pos, lg) >= 10.5;
            dist_ok && clear > min_entry_clear
        } else {
            false
        }
    } else {
        false
    };
    let can_enter_op_now = op_corridor_ready && st.transference_cd_s <= 0.0;
    let skip_roll_for_op = profile == MovementProfile::OperatorParkour && op_corridor_ready;

    let ctx = PlanContext {
        st,
        profile,
        ab,
        air_field,
        world,
        cfg,
        r_eff,
        is_root,
        desc,
        lg,
        goal_dir,
        goal_dir_xz,
        dir_xz,
        yaw,
        pitch,
        local_clr,
        dist_interact,
        interact_same_floor,
        near_interact,
        approach_interact,
        near_combat,
        op_allowed,
        skip_roll_for_op,
        can_enter_op_now,
    };

    let medium = detect_medium(st, profile);
    match medium {
        LocomotionMedium::Water | LocomotionMedium::Flight3D => {
            water_flight::generate(&ctx, medium, out);
        }
        LocomotionMedium::Operator => {
            operator::generate(&ctx, out);
        }
        LocomotionMedium::Ground => {
            ground::generate(&ctx, out);
        }
        LocomotionMedium::Air => {
            air::generate(&ctx, out);
        }
    }
}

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
pub(crate) mod safety;
pub mod water_flight;

use serde::{Deserialize, Serialize};
use wf_spatial::d3;
use wf_spatial::reachability::ReachabilityTable;

use crate::abilities::AbilityBuildParams;
use crate::air_field::AirField;
use crate::mpc::TasMpcConfig;
use crate::physics::{norm2, norm3, TasPhysics, TasWorldRef};
use crate::planners::safety::{
    CorridorSafetyEnvelope, INTERACT_NEAR_DIST_M, INTERACT_SAME_FLOOR_DY_M,
};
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
    pub dist_interact: Option<f32>,
    pub near_interact: bool,
    pub(crate) safety: CorridorSafetyEnvelope,
    pub op_allowed: bool,
    pub skip_roll_for_op: bool,
    pub can_enter_op_now: bool,
    pub reachability: &'a ReachabilityTable,
}

impl PlanContext<'_> {
    #[inline]
    pub(crate) fn interact_same_floor(&self) -> bool {
        self.cfg
            .interact_stop
            .is_some_and(|stop| (stop[1] - self.st.pos[1]).abs() <= INTERACT_SAME_FLOOR_DY_M)
    }
}

pub fn default_parkour_reachability() -> &'static ReachabilityTable {
    ReachabilityTable::default_calibrated()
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
    generate_for_medium_with_reachability(
        st,
        profile,
        ab,
        air_field,
        world,
        cfg,
        r_eff,
        is_root,
        default_parkour_reachability(),
        out,
    );
}

/// Same as [`generate_for_medium`], using an explicit live **Kinodynamic Reachability Table**.
#[allow(clippy::too_many_arguments)]
pub fn generate_for_medium_with_reachability(
    st: &AgentState,
    profile: MovementProfile,
    ab: &AbilityBuildParams,
    air_field: &AirField,
    world: &TasWorldRef<'_>,
    cfg: &TasMpcConfig,
    r_eff: f32,
    is_root: bool,
    reachability: &ReachabilityTable,
    out: &mut Vec<TasAction>,
) {
    let desc = air_field.descent_dir_los(st.pos, world.geom);
    let dir_xz = norm2([desc[0], desc[2]]);
    let safety = CorridorSafetyEnvelope::evaluate(st.pos, desc, dir_xz, air_field, world, cfg);
    generate_for_medium_with_safety(
        st,
        profile,
        ab,
        air_field,
        world,
        cfg,
        r_eff,
        is_root,
        reachability,
        desc,
        safety,
        out,
    );
}

/// Internal entry point sharing a precomputed [`CorridorSafetyEnvelope`] with `mpc.rs`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn generate_for_medium_with_safety(
    st: &AgentState,
    profile: MovementProfile,
    ab: &AbilityBuildParams,
    air_field: &AirField,
    world: &TasWorldRef<'_>,
    cfg: &TasMpcConfig,
    r_eff: f32,
    is_root: bool,
    reachability: &ReachabilityTable,
    desc: [f32; 3],
    safety: CorridorSafetyEnvelope,
    out: &mut Vec<TasAction>,
) {
    let lg = air_field.local_goal();
    let goal_dir = norm3([lg[0] - st.pos[0], lg[1] - st.pos[1], lg[2] - st.pos[2]]);
    let goal_dir_xz = norm2([lg[0] - st.pos[0], lg[2] - st.pos[2]]);
    let dir_xz = norm2([desc[0], desc[2]]);
    let yaw = dir_xz[0].atan2(dir_xz[1]);
    let pitch = desc[1].clamp(-0.999, 0.999).asin();

    let interact_need_climb =
        cfg.interact_stop.is_some_and(|stop| (stop[1] - st.pos[1]) > INTERACT_SAME_FLOOR_DY_M);
    let interact_same_floor =
        cfg.interact_stop.is_some_and(|stop| (stop[1] - st.pos[1]).abs() <= INTERACT_SAME_FLOOR_DY_M);
    let dist_interact = cfg.interact_stop.map(|stop| d3(st.pos, stop));
    let near_interact =
        !interact_need_climb && dist_interact.is_some_and(|d| d <= INTERACT_NEAR_DIST_M);
    let op_allowed = cfg.allow_operator && allows_operator_profile(profile);

    let offer_operator_base = match profile {
        MovementProfile::OperatorParkour => true,
        MovementProfile::WukongCloud => st.frame_energy < ab.cloud_energy_cost,
        MovementProfile::VoltSpeed => st.frame_energy < ab.speed_energy_cost || desc[1] > 0.25,
        MovementProfile::GaussRush => st.frame_energy < ab.gauss_energy_cost || desc[1] > 0.25 || !st.grounded,
        MovementProfile::NovaPortal => true,
        _ => false,
    };
    let (op_corridor_ready, op_long_hall) = if is_root
        && op_allowed
        && offer_operator_base
        && !safety.near_interact_precision
        && !(interact_same_floor && dist_interact.is_some_and(|d| d <= 20.0))
        && !safety.near_combat
        && safety.local_clr >= 0.48
    {
        let climbing_entry = (lg[1] - st.pos[1]) > 3.2;
        let min_energy = if climbing_entry { 35.0 } else { 78.0 };
        if st.sling_energy >= min_energy {
            let level_dir = norm3([dir_xz[0], 0.02, dir_xz[1]]);
            let elev_y = if climbing_entry { 0.24 } else { 0.05 };
            let elev_dir = norm3([dir_xz[0], elev_y, dir_xz[1]]);
            let far_desc = air_field.descent_dir_los_range(st.pos, world.geom, 14.0);
            let clear = TasPhysics::sling_clear_dist(st.pos, goal_dir, 25.0, r_eff, st.grounded, world)
                .max(TasPhysics::sling_clear_dist(st.pos, desc, 25.0, r_eff, st.grounded, world))
                .max(TasPhysics::sling_clear_dist(st.pos, far_desc, 25.0, r_eff, st.grounded, world))
                .max(TasPhysics::sling_clear_dist(st.pos, level_dir, 25.0, r_eff, st.grounded, world))
                .max(TasPhysics::sling_clear_dist(st.pos, elev_dir, 25.0, r_eff, st.grounded, world));
            let min_entry_clear = if climbing_entry { 5.5 } else { 15.5 };
            let dist_ok = climbing_entry || d3(st.pos, lg) >= 15.5;
            let ready = dist_ok && clear > min_entry_clear;
            let long_hall = ready
                && st.sling_energy >= min_energy
                && (climbing_entry || (clear > 15.5 && d3(st.pos, lg) > 15.5));
            (ready, long_hall)
        } else {
            (false, false)
        }
    } else {
        (false, false)
    };
    let can_enter_op_now = op_corridor_ready && st.transference_cd_s <= 0.0;
    // Suppress GroundRoll ONLY on a verified Operator runway (`> 15.5 m`, energy >= 78 -> 3-4
    // multi-room VoidSlings at 28-35 m/s) so PM_DODGE drains cleanly for [5], while NEVER
    // suppressing airborne `AirRoll` on an already-launched BulletJump.
    let reserve_roll_for_op = op_long_hall && st.sling_energy >= 78.0;
    let skip_roll_for_op =
        profile == MovementProfile::OperatorParkour && reserve_roll_for_op;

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
        dist_interact,
        near_interact,
        safety,
        op_allowed,
        skip_roll_for_op,
        can_enter_op_now,
        reachability,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approach_interact_suppresses_flat_bj_and_operator_exits_when_blocked() {
        let mut b = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        b.add_static_box([-10.0, -0.5, -10.0], [20.0, 0.0, 20.0]);
        let geom = b.build();
        let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
        let stop = [0.0, 0.7, 10.0];
        let af = AirField::from_pts(vec![[0.0, 0.0, 0.0], stop], stop, MovementProfile::OperatorParkour, 0);
        let cfg = TasMpcConfig { interact_stop: Some(stop), ..TasMpcConfig::default() };
        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let mut out = Vec::new();
        generate_for_medium(
            &st,
            MovementProfile::OperatorParkour,
            &AbilityBuildParams::default(),
            &af,
            &world,
            &cfg,
            0.35,
            true,
            &mut out,
        );
        assert!(
            !out.iter().any(|a| matches!(a, TasAction::BulletJump { .. })),
            "must not emit flat BulletJump within 10 m of downed [X] target; got {out:?}"
        );

        // Operator boxed in front of a wall with full 100% energy must still offer TransferenceToggle.
        let mut b2 = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        b2.add_static_box([-10.0, -0.5, -10.0], [10.0, 0.0, 10.0]);
        b2.add_static_box([-4.0, 0.0, 2.0], [4.0, 5.0, 2.6]);
        let geom2 = b2.build();
        let world2 = TasWorldRef { geom: Some(&geom2), dynamics: &[], pits: &[] };
        let goal2 = [0.0, 0.0, 12.0];
        let af2 = AirField::from_pts(vec![[0.0, 0.0, 0.0], goal2], goal2, MovementProfile::OperatorParkour, 0);
        let mut op_st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        op_st.mode = MoveMode::OperatorSling;
        op_st.sling_energy = 100.0;
        let mut out2 = Vec::new();
        generate_for_medium(
            &op_st,
            MovementProfile::OperatorParkour,
            &AbilityBuildParams::default(),
            &af2,
            &world2,
            &TasMpcConfig::default(),
            0.35,
            true,
            &mut out2,
        );
        assert!(
            out2.contains(&TasAction::TransferenceToggle),
            "Operator without clear sling must offer TransferenceToggle even at 100% energy; got {out2:?}"
        );
    }

    #[test]
    fn operator_slings_along_l_corridor_and_air_skips_head_on_wall_hop() {
        // L-shaped hallway: straight +Z for 22 m then +X for 25 m (local_goal is >45 deg off +Z).
        let mut b = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        b.add_static_box([-4.0, -0.5, -2.0], [30.0, 0.0, 26.0]);
        let geom = b.build();
        let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
        let goal = [24.0, 0.0, 20.0];
        let af = AirField::from_pts(
            vec![[0.0, 0.0, 0.0], [0.0, 0.0, 20.0], goal],
            goal,
            MovementProfile::OperatorParkour,
            0,
        );
        let mut op_st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        op_st.mode = MoveMode::OperatorSling;
        op_st.sling_energy = 80.0;
        let mut op_cfg = TasMpcConfig::default();
        op_cfg.allow_operator = true;
        let mut out = Vec::new();
        generate_for_medium(
            &op_st,
            MovementProfile::OperatorParkour,
            &AbilityBuildParams::default(),
            &af,
            &world,
            &op_cfg,
            0.35,
            true,
            &mut out,
        );
        assert!(
            out.iter().any(|a| matches!(a, TasAction::VoidSling { .. })),
            "Operator must emit VoidSling along straight +Z leg of L-corridor; got {out:?}"
        );

        // Head-on wall 0.8 m ahead along +Z must NOT emit backward-kicking WallHop.
        let mut b2 = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        b2.add_static_box([-4.0, -0.5, -4.0], [4.0, 0.0, 4.0]);
        b2.add_static_box([-4.0, 0.0, 0.7], [4.0, 4.0, 1.2]);
        let geom2 = b2.build();
        let world2 = TasWorldRef { geom: Some(&geom2), dynamics: &[], pits: &[] };
        let af2 = AirField::from_pts(
            vec![[0.0, 0.0, 0.0], [0.0, 0.0, 12.0]],
            [0.0, 0.0, 12.0],
            MovementProfile::OperatorParkour,
            0,
        );
        let mut air_st = AgentState::new_grounded([0.0, 1.0, 0.0]);
        air_st.grounded = false;
        air_st.mode = MoveMode::ParkourAir;
        let mut out2 = Vec::new();
        generate_for_medium(
            &air_st,
            MovementProfile::OperatorParkour,
            &AbilityBuildParams::default(),
            &af2,
            &world2,
            &TasMpcConfig::default(),
            0.35,
            true,
            &mut out2,
        );
        assert!(
            !out2.iter().any(|a| matches!(a, TasAction::WallHop { .. })),
            "air planner must suppress backward-kicking head-on WallHop; got {out2:?}"
        );
    }

    #[test]
    fn mpc_enters_operator_void_sling_over_low_floor_curb() {
        // 30 m corridor with a 0.25 m floor curb 1.5 m ahead: grounded VoidSling jumps +0.50 m
        // before dashing, so MPC must choose TransferenceToggle cleanly without false depth-1 hit_wall.
        let mut b = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        b.add_static_box([-4.0, -0.5, -2.0], [4.0, 0.0, 34.0]);
        b.add_static_box([-4.0, 0.0, 1.4], [4.0, 0.25, 2.2]);
        let geom = b.build();
        let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
        let goal = [0.0, 0.0, 30.0];
        let af = AirField::from_pts(vec![[0.0, 0.0, 0.0], goal], goal, MovementProfile::OperatorParkour, 0);
        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let mut op_cfg = TasMpcConfig::default();
        op_cfg.allow_operator = true;
        let plan = crate::mpc::plan_mpc(
            &st,
            MovementProfile::OperatorParkour,
            &TasPhysics::default(),
            &af,
            &world,
            None,
            &op_cfg,
        );
        assert_eq!(
            plan.action,
            TasAction::TransferenceToggle,
            "MPC must enter Operator for VoidSling over a 0.25 m floor seam; got {:?}",
            plan.action
        );
    }

    #[test]
    fn operator_void_sling_fits_through_standard_2_4m_void_doorway() {
        let mut b = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        b.add_static_box([-4.0, -0.5, -2.0], [4.0, 0.0, 32.0]);
        // Standard 2.4 m tall Orokin doorway lintel at z = 6..7 m (y = 2.4..5.0 m).
        b.add_static_box([-4.0, 2.4, 6.0], [4.0, 5.0, 7.0]);
        let geom = b.build();
        let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
        let goal = [0.0, 0.0, 28.0];
        let af = AirField::from_pts(vec![[0.0, 0.0, 0.0], goal], goal, MovementProfile::OperatorParkour, 0);
        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let mut op_cfg = TasMpcConfig::default();
        op_cfg.allow_operator = true;
        let plan = crate::mpc::plan_mpc(
            &st,
            MovementProfile::OperatorParkour,
            &TasPhysics::default(),
            &af,
            &world,
            None,
            &op_cfg,
        );
        assert_eq!(
            plan.action,
            TasAction::TransferenceToggle,
            "Operator VoidSling must clear a 2.4 m Void doorway lintel; got {:?}",
            plan.action
        );
    }

    #[test]
    fn pm_dodge_drains_on_long_hall_while_short_room_keeps_ground_roll() {
        let mut b = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        b.add_static_box([-4.0, -0.5, -2.0], [4.0, 0.0, 32.0]);
        let geom = b.build();
        let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
        let ab = AbilityBuildParams::default();
        let mut cfg = TasMpcConfig::default();
        cfg.allow_operator = true;

        // Verified > 10.5 m corridor while PM_DODGE (transference_cd_s = 0.45) is draining:
        // GroundRoll must be suppressed so it doesn't reset PM_DODGE to 0.88 s forever.
        let long_af = AirField::from_pts(
            vec![[0.0, 0.0, 0.0], [0.0, 0.0, 28.0]],
            [0.0, 0.0, 28.0],
            MovementProfile::OperatorParkour,
            0,
        );
        let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        st.sling_energy = 100.0;
        st.transference_cd_s = 0.45;
        let mut long_cands = Vec::new();
        generate_for_medium(&st, MovementProfile::OperatorParkour, &ab, &long_af, &world, &cfg, 0.35, true, &mut long_cands);
        assert!(
            !long_cands.iter().any(|a| matches!(a, TasAction::GroundRoll { .. })),
            "long corridor must let PM_DODGE drain instead of re-rolling; got {:?}",
            long_cands
        );

        // Short 9 m room (wall at z = 9.0): GroundRoll must remain available.
        let mut b2 = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        b2.add_static_box([-4.0, -0.5, -2.0], [4.0, 0.0, 10.0]);
        b2.add_static_box([-4.0, 0.0, 9.0], [4.0, 4.0, 10.0]);
        let short_geom = b2.build();
        let short_world = TasWorldRef { geom: Some(&short_geom), dynamics: &[], pits: &[] };
        let short_af = AirField::from_pts(
            vec![[0.0, 0.0, 0.0], [0.0, 0.0, 8.5]],
            [0.0, 0.0, 8.5],
            MovementProfile::OperatorParkour,
            0,
        );
        let mut short_cands = Vec::new();
        generate_for_medium(&st, MovementProfile::OperatorParkour, &ab, &short_af, &short_world, &cfg, 0.35, true, &mut short_cands);
        assert!(
            short_cands.iter().any(|a| matches!(a, TasAction::GroundRoll { .. })),
            "short < 10.5 m room must keep GroundRoll; got {:?}",
            short_cands
        );
    }
}

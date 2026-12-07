//! End-to-end Nav v2 integration tests (`#165`):
//! corridor bake -> CornerSlideRoll -> ParkourLaunch -> AirChain -> GuidedClimb ->
//! PrecisionArrival -> HazardRecovery -> PolicyAdapter -> Landscape -> PredictiveInputArbiter.

use wf_autopilot::abilities::AbilityBuildParams;
use wf_autopilot::goal_router::CorridorRebuildEvent;
use wf_autopilot::nav_v2::{
    ArrivalTargetKind, FlatInputOwner, NavV2Pipeline, NavV2TickInput, PredictiveArbiterInput,
    PredictiveInputArbiter, SkillState, HARD_CAM_ACCEL_RAD_S2, SCAN_ARCHWING_LAUNCHER,
};
use wf_autopilot::session_hazards::SessionHazardKind;
use wf_autopilot::tas_arbiter::{
    matrix_from_yaw_pitch, SCAN_2, SCAN_5, SCAN_CTRL, SCAN_SHIFT, SCAN_SPACE,
};
use wf_autopilot::{AgentState, MoveMode, MovementProfile, TasAction, TasPhysics, TasWorldRef};
use wf_proto::{CapabilitySnapshot, FrameKind, LocomotionPolicy, WorldTopology};
use wf_spatial::d3;
use wf_spatial::landscape::LandscapeGeometryBuilder;
use wf_spatial::navmesh::{IndoorNavMesh, NavMeshBakeConfig};
use wf_spatial::physx::{DynamicObstacle, DynamicObstacleKind, Geometry};
use wf_spatial::reachability::ReachabilityTable;

#[allow(clippy::too_many_arguments)]
fn make_base_input<'a>(
    state: &'a AgentState,
    mission_goal: [f32; 3],
    geom: Option<&'a Geometry>,
    navmesh: Option<&'a IndoorNavMesh>,
    dynamics: &'a [DynamicObstacle],
    policy: &'a LocomotionPolicy,
    capabilities: &'a CapabilitySnapshot,
    camera_matrix: [f32; 16],
    now_s: f32,
    dt_s: f32,
) -> NavV2TickInput<'a> {
    NavV2TickInput {
        state,
        mission_goal,
        mission_goal_vel: [0.0; 3],
        hud_waypoint: None,
        stop_goal: None,
        arrival_target_kind: ArrivalTargetKind::InteractX,
        interact_radius_m: 1.6,
        combat_target: None,
        combat_owns_camera: false,
        camera_matrix,
        now_s,
        dt_s,
        geom,
        navmesh,
        dynamics,
        pits: &[],
        policy,
        capabilities,
        profile: MovementProfile::UniversalParkour,
        ability_params: AbilityBuildParams::default_const(),
        speed_scale: 1.0,
        interact_active: false,
        waiting_for_opening_door: false,
        suppress_teleport: false,
        suppress_cam_kinematics: false,
        gauss_rush_active: false,
        in_operator: false,
        in_archwing: false,
        in_kdrive: false,
    }
}

/// L-corridor with a short 6.5 m +Z entry leg (too short for BJ -> CornerSlideRoll + pre-turn)
/// turning 90 deg right onto a 28 m +X straightaway (ParkourLaunch -> AirChain -> PrecisionArrival).
fn build_corner_into_straight_corridor() -> Geometry {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-3.5, -0.5, -3.0], [33.0, 0.0, 11.0]); // floor
    b.add_static_box([-3.5, 4.5, -3.0], [33.0, 5.0, 11.0]); // ceiling
    b.add_static_box([-3.5, 0.0, -3.0], [-2.5, 4.5, 11.0]); // left wall
    b.add_static_box([-3.5, 0.0, 10.0], [33.0, 4.5, 11.0]); // far wall
    b.add_static_box([2.5, 0.0, -3.0], [33.0, 4.5, 5.0]); // inner corner wall
    b.add_static_box([32.0, 0.0, 5.0], [33.0, 4.5, 11.0]); // end cap wall
    b.build()
}

#[test]
fn end_to_end_corridor_bake_corner_slide_roll_parkour_chain_precision_arrival_and_arbiter() {
    let geom = build_corner_into_straight_corridor();
    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach)
        .expect("bake L-corridor IndoorNavMesh");
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let phys = TasPhysics::default();
    let policy = LocomotionPolicy::default();
    let caps = CapabilitySnapshot::default();

    let start = [0.0, 0.0, 0.0];
    let goal = [29.0, 0.0, 7.5];

    let mut pipeline = NavV2Pipeline::new();
    let mut arbiter = PredictiveInputArbiter::new();
    let mut st = AgentState::new_grounded(start);
    let mut yaw = 0.0f32;
    let mut pitch = 0.0f32;
    let dt = 1.0 / 60.0;

    let mut saw_initial_rebuild = false;
    let mut saw_corner_slide_roll = false;
    let mut saw_parkour_launch = false;
    let mut saw_air_chain = false;
    let mut saw_precision_arrival = false;
    let mut saw_ready_to_interact = false;
    let mut saw_arbiter_bj_combo = false;
    let mut max_cam_accel = 0.0f32;

    for tick in 0..420u64 {
        let now_s = tick as f32 * dt;
        let cam = matrix_from_yaw_pitch(yaw, pitch);
        let mut inp = make_base_input(
            &st,
            goal,
            Some(&geom),
            Some(&nav),
            &[],
            &policy,
            &caps,
            cam,
            now_s,
            dt,
        );
        inp.stop_goal = Some(goal);
        inp.arrival_target_kind = ArrivalTargetKind::InteractX;
        inp.interact_radius_m = 1.8;

        let out = pipeline.tick(&inp);
        assert_eq!(out.topology, WorldTopology::Indoor);
        assert!(out.live_clearance_m.is_finite());
        assert!(out.goal_angle_deg.is_finite());

        if tick == 0 {
            assert_eq!(out.route_rebuilt, Some(CorridorRebuildEvent::Initial));
            saw_initial_rebuild = true;
        }

        match out.directive.state {
            SkillState::CornerSlideRoll => saw_corner_slide_roll = true,
            SkillState::ParkourLaunch => saw_parkour_launch = true,
            SkillState::AirChain => saw_air_chain = true,
            SkillState::PrecisionArrival => saw_precision_arrival = true,
            _ => {}
        }

        for sub in 0..4u64 {
            let now_ms = tick * 16 + sub * 4;
            let seq = tick * 4 + sub + 1;
            let a_out = arbiter.step(&PredictiveArbiterInput {
                now_ms,
                matrix_seq: seq,
                camera_matrix: matrix_from_yaw_pitch(yaw, pitch),
                focused: true,
                owner: FlatInputOwner::Locomotion,
                directive: Some(out.directive),
                combat_aim_dir: None,
                combat_fire: false,
                interact_scan: None,
                grounded: st.grounded,
                owner_keys: &[],
            });
            max_cam_accel = max_cam_accel.max(a_out.camera_step.alpha_mag);
            let (px_x, px_y) = arbiter.px_per_rad();
            yaw += a_out.frame.mouse_dx as f32 / px_x;
            pitch = (pitch - a_out.frame.mouse_dy as f32 / px_y).clamp(-1.4, 1.4);

            if out.directive.state == SkillState::ParkourLaunch && a_out.impulse_fired {
                assert!(a_out.frame.is_down(SCAN_CTRL) || a_out.frame.is_down(SCAN_SPACE));
                saw_arbiter_bj_combo = true;
            }
            if out.directive.state == SkillState::PrecisionArrival {
                assert!(
                    !a_out.frame.is_down(SCAN_SHIFT),
                    "PrecisionArrival must suppress Shift to avoid accidental roll overshoot"
                );
            }
            assert!(
                !a_out.frame.is_down(SCAN_5),
                "default allow_operator=false must never emit SCAN_5"
            );
        }

        if out.ready_to_interact {
            saw_ready_to_interact = true;
            assert!(out.hold_keys_released);
            break;
        }

        let phys_act = match out.directive.action {
            TasAction::BulletJump { yaw: y, .. } if !st.grounded => {
                TasAction::Sprint { dir: [y.sin(), y.cos()] }
            }
            TasAction::GroundRoll { dir } if !st.grounded => TasAction::Sprint { dir },
            other => other,
        };
        let step = phys.step_action(
            &st,
            phys_act,
            dt,
            dt,
            MovementProfile::UniversalParkour,
            &world,
            false,
        );
        st = step.state;
        if st.grounded {
            st.air_jumps = 1;
            st.air_roll_ok = true;
        }
    }

    assert!(saw_initial_rebuild);
    assert!(saw_corner_slide_roll, "expected CornerSlideRoll on short entry leg into 90 deg corner");
    assert!(saw_parkour_launch, "expected ParkourLaunch on 28 m +X straightaway");
    assert!(saw_air_chain, "expected AirChain after BulletJump");
    assert!(saw_precision_arrival, "expected PrecisionArrival within 10 m of StopGoal");
    assert!(
        saw_ready_to_interact,
        "expected settled arrival at goal {:?}, ended at {:?} (dist={:.2}m)",
        goal,
        st.pos,
        d3(st.pos, goal)
    );
    assert!(saw_arbiter_bj_combo, "expected PredictiveInputArbiter to fire BJ combo");
    assert!(
        pipeline.route_generation() <= 3,
        "full-mission corridor must not thrash rebuilds, got {}",
        pipeline.route_generation()
    );
    assert!(
        max_cam_accel <= HARD_CAM_ACCEL_RAD_S2 + 1e-2,
        "camera accel must stay <= 75 rad/s^2, got {max_cam_accel}"
    );
}

#[test]
fn end_to_end_guided_climb_reaches_elevated_balcony_via_parkour_offmesh_link() {
    // Lower hall x in [0, 12], z in [-4, 4], y=0; upper balcony x in [13, 24], z in [-4, 4], y=3.2 m.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([0.0, -0.5, -4.0], [12.0, 0.0, 4.0]);
    b.add_static_box([13.0, 2.7, -4.0], [24.0, 3.2, 4.0]);
    let geom = b.build();
    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach)
        .expect("bake balcony IndoorNavMesh");
    assert!(nav.link_count() > 0, "expected Pass-2 Parkour Off-Mesh Links onto balcony");

    let policy = LocomotionPolicy::default();
    let caps = CapabilitySnapshot::default();
    let mut pipeline = NavV2Pipeline::new();
    let goal = [20.0, 3.2, 0.0];

    // Stand near the climb launch pad (x=10.5, y=0) facing +X toward the balcony.
    let st = AgentState::new_grounded([10.5, 0.0, 0.0]);
    let cam = matrix_from_yaw_pitch(std::f32::consts::FRAC_PI_2, 0.0);
    let inp = make_base_input(
        &st,
        goal,
        Some(&geom),
        Some(&nav),
        &[],
        &policy,
        &caps,
        cam,
        0.016,
        1.0 / 60.0,
    );
    let out = pipeline.tick(&inp);
    assert!(
        out.active_path.reached_goal && out.active_path.jumps.iter().any(|&j| j),
        "IndoorNavMesh must connect ground -> balcony via Parkour Off-Mesh Link"
    );
    assert_eq!(
        out.directive.state,
        SkillState::GuidedClimb,
        "pipeline must dispatch GuidedClimb on balcony ParkourEdge, got {:?}",
        out.directive
    );
}

#[test]
fn end_to_end_updraft_detection_stamps_navmesh_triggers_recovery_and_detours_without_bj_false_positive() {
    // Wide open hall x in [-2, 24], z in [-12, 12], floor y=0.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -12.0], [24.0, 0.0, 12.0]);
    let geom = b.build();
    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach)
        .expect("bake open hall IndoorNavMesh");

    let policy = LocomotionPolicy::default();
    let caps = CapabilitySnapshot::default();
    let cam = matrix_from_yaw_pitch(std::f32::consts::FRAC_PI_2, 0.0);
    let goal = [21.0, 0.0, 0.0];
    let dt = 1.0 / 60.0;

    let mut pipeline = NavV2Pipeline::new();

    // Tick 0: grounded at [1, 0, 0] -> initial corridor straight through x=10, z=0; launches BJ.
    let st0 = AgentState::new_grounded([1.0, 0.0, 0.0]);
    let out0 = pipeline.tick(&make_base_input(
        &st0,
        goal,
        Some(&geom),
        Some(&nav),
        &[],
        &policy,
        &caps,
        cam,
        0.0,
        dt,
    ));
    assert_eq!(out0.route_rebuilt, Some(CorridorRebuildEvent::Initial));
    assert!(out0.active_hazards.is_empty());

    // Normal commanded BulletJump ascent (vy = +11.0 m/s) must NOT stamp a false updraft.
    let mut st_bj = AgentState::new_grounded([3.0, 1.0, 0.0]);
    st_bj.grounded = false;
    st_bj.vel = [18.0, 11.0, 0.0];
    for i in 1..=3 {
        let out_bj = pipeline.tick(&make_base_input(
            &st_bj,
            goal,
            Some(&geom),
            Some(&nav),
            &[],
            &policy,
            &caps,
            cam,
            i as f32 * dt,
            dt,
        ));
        assert!(
            out_bj.active_hazards.is_empty(),
            "normal BulletJump ascent must not false-stamp UpdraftCylinder"
        );
    }

    // Touch down and enter an uncommanded +59.6 m/s Orokin updraft at [10, 1, 0] for 2 consecutive ticks.
    let st_land = AgentState::new_grounded([9.5, 0.0, 0.0]);
    let _ = pipeline.tick(&make_base_input(
        &st_land,
        goal,
        Some(&geom),
        Some(&nav),
        &[],
        &policy,
        &caps,
        cam,
        0.10,
        dt,
    ));

    let mut st_up1 = AgentState::new_grounded([10.0, 1.5, 0.0]);
    st_up1.grounded = false;
    st_up1.vel = [0.0, 59.6, 0.0];
    let _ = pipeline.tick(&make_base_input(
        &st_up1,
        goal,
        Some(&geom),
        Some(&nav),
        &[],
        &policy,
        &caps,
        cam,
        0.12,
        dt,
    ));

    let mut st_up2 = AgentState::new_grounded([10.0, 2.8, 0.0]);
    st_up2.grounded = false;
    st_up2.vel = [0.0, 59.6, 0.0];
    let out_up2 = pipeline.tick(&make_base_input(
        &st_up2,
        goal,
        Some(&geom),
        Some(&nav),
        &[],
        &policy,
        &caps,
        cam,
        0.14,
        dt,
    ));

    assert!(
        out_up2
            .active_hazards
            .iter()
            .any(|h| h.kind == SessionHazardKind::UpdraftCylinder),
        "2 consecutive +59.6 m/s updraft ticks must stamp UpdraftCylinder"
    );
    assert!(
        out_up2.recovery_active && out_up2.directive.state == SkillState::HazardRecovery,
        "pipeline must engage HazardRecovery lateral exit inside updraft, got {:?}",
        out_up2.directive
    );
    assert_eq!(
        out_up2.route_rebuilt,
        Some(CorridorRebuildEvent::HazardIntersected),
        "newly stamped updraft on corridor must trigger HazardIntersected rebuild"
    );
    // Once outside the updraft column (approaching from x=1 toward goal x=21), the corridor must
    // detour laterally around the stamped r=3.5 m updraft centered at [10, 2.8, 0].
    let st_outside = AgentState::new_grounded([1.0, 0.0, 0.0]);
    let mut pipeline_detour = pipeline;
    pipeline_detour.reset_cam_telemetry();
    // Force a fresh query from outside the stamped column (GoalChanged via shifting goal slightly > 10 m?
    // Or simply stand outside at [-2, 0, 0] -> >10 m off the [10..21] corridor triggers OffCorridor!).
    let st_approach = AgentState::new_grounded([-1.0, 0.0, 0.0]);
    let out_detour = pipeline_detour.tick(&make_base_input(
        &st_approach,
        goal,
        Some(&geom),
        Some(&nav),
        &[],
        &policy,
        &caps,
        cam,
        0.20,
        dt,
    ));
    let _ = st_outside;
    let detour_z = out_detour
        .active_path
        .pts
        .iter()
        .map(|p| p[2].abs())
        .fold(0.0f32, f32::max);
    assert!(
        detour_z >= 3.5,
        "detoured corridor from outside updraft must swing around r=3.5m column, got pts={:?}",
        out_detour.active_path.pts
    );
}

#[test]
fn end_to_end_locked_door_escalates_without_rebuild_storm_and_clears_on_unlock() {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -2.5], [22.0, 0.0, 2.5]);
    b.add_static_box([-2.0, 3.6, -3.5], [22.0, 4.1, 3.5]); // indoor ceiling seals single-exit hall
    b.add_static_box([-2.0, 0.0, -3.5], [22.0, 4.0, -2.5]);
    b.add_static_box([-2.0, 0.0, 2.5], [22.0, 4.0, 3.5]);
    let geom = b.build();
    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach)
        .expect("bake hallway IndoorNavMesh");

    let door = DynamicObstacle {
        lo: [10.0, 0.0, -2.2],
        hi: [10.5, 2.8, 2.2],
        kind: DynamicObstacleKind::DoorLeaf,
        pose: None,
        shape: None,
    };
    let dynamics = [door];
    let policy = LocomotionPolicy::default();
    let caps = CapabilitySnapshot::default();
    let cam = matrix_from_yaw_pitch(std::f32::consts::FRAC_PI_2, 0.0);
    let goal = [20.0, 0.0, 0.0];
    let st = AgentState::new_grounded([9.2, 0.0, 0.0]);

    let mut pipeline = NavV2Pipeline::new();
    let mut escalated = false;
    let mut locked_center = None;
    let dt = 0.05;
    let mut last_hazards = Vec::new();
    let mut last_pts = Vec::new();
    let mut last_dir = None;
    for i in 0..35 {
        let out = pipeline.tick(&make_base_input(
            &st,
            goal,
            Some(&geom),
            Some(&nav),
            &dynamics,
            &policy,
            &caps,
            cam,
            i as f32 * dt,
            dt,
        ));
        last_hazards = out.active_hazards.clone();
        last_pts = out.active_path.pts.clone();
        last_dir = Some(out.directive);
        if out.needs_door_console_escalation {
            escalated = true;
            locked_center = out.locked_door_center;
        }
    }

    assert!(
        escalated,
        "stuck closed DoorLeaf >= 1.2 s must escalate to console (hazards={last_hazards:?}, pts={last_pts:?}, dir={last_dir:?})"
    );
    assert!(locked_center.is_some());
    assert!(
        pipeline.route_generation() <= 3,
        "single-exit locked door must not spam rebuilds, got {}",
        pipeline.route_generation()
    );

    // Console unlock clears temporary LockedDoor hazards immediately.
    pipeline.clear_door_hazards();
    assert!(pipeline.hazards().active_hazards(2.0).is_empty());
}

#[test]
fn end_to_end_policy_sanitization_blocks_operator_and_enables_frame_buffs_and_flight() {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-4.0, -0.5, -4.0], [34.0, 0.0, 4.0]);
    let geom = b.build();
    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach).unwrap();
    let goal = [30.0, 0.0, 0.0];
    let cam = matrix_from_yaw_pitch(std::f32::consts::FRAC_PI_2, 0.0);

    // 1. allow_operator == false MUST never emit TransferenceToggle, VoidSling, or SCAN_5
    //    even if in_operator == true and profile == OperatorParkour.
    let mut policy = LocomotionPolicy::default();
    policy.allow_operator = false;
    let mut caps = CapabilitySnapshot::default();
    caps.operator_available = true;
    caps.operator_energy = 100.0;
    let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
    st.sling_energy = 100.0;

    let mut pipeline = NavV2Pipeline::new();
    let mut inp = make_base_input(
        &st,
        goal,
        Some(&geom),
        Some(&nav),
        &[],
        &policy,
        &caps,
        cam,
        0.016,
        1.0 / 60.0,
    );
    inp.profile = MovementProfile::OperatorParkour;
    inp.in_operator = true;
    let out = pipeline.tick(&inp);
    assert!(!matches!(
        out.directive.action,
        TasAction::TransferenceToggle | TasAction::VoidSling { .. }
    ));
    assert!(out
        .ability_trigger
        .is_none_or(|t| t.scan_code != Some(SCAN_5)
            && !matches!(
                t.action,
                TasAction::TransferenceToggle | TasAction::VoidSling { .. }
            )));

    // 2. Volt speed buff fires non-blocking SCAN_2 without interrupting ParkourLaunch.
    caps.frame = FrameKind::Volt;
    caps.frame_energy = 150.0;
    caps.speed_buff_remaining_s = 0.0;
    st.frame_energy = 150.0;
    let mut inp_volt = make_base_input(
        &st,
        goal,
        Some(&geom),
        Some(&nav),
        &[],
        &policy,
        &caps,
        cam,
        0.032,
        1.0 / 60.0,
    );
    inp_volt.profile = MovementProfile::VoltSpeed;
    let out_volt = pipeline.tick(&inp_volt);
    let trig = out_volt
        .ability_trigger
        .expect("Volt with empty speed buff must emit non-blocking [2] trigger");
    assert_eq!(trig.scan_code, Some(SCAN_2));
    assert!(trig.non_blocking);

    // 3. Titania Razorwing in Flight3D routes through FlightFollowCorridor.
    caps.frame = FrameKind::Titania;
    let mut st_fly = AgentState::new_grounded([2.0, 2.0, 0.0]);
    st_fly.grounded = false;
    st_fly.mode = MoveMode::Flight3D;
    st_fly.frame_energy = 150.0;
    let mut inp_fly = make_base_input(
        &st_fly,
        goal,
        Some(&geom),
        Some(&nav),
        &[],
        &policy,
        &caps,
        cam,
        0.048,
        1.0 / 60.0,
    );
    inp_fly.profile = MovementProfile::TitaniaFlight;
    let out_fly = pipeline.tick(&inp_fly);
    assert_eq!(out_fly.directive.state, SkillState::FlightFollow);
    assert!(matches!(out_fly.directive.action, TasAction::FlightThrust3D { .. }));
}

#[test]
fn end_to_end_combat_standoff_and_sanitized_telemetry_metrics() {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-10.0, -0.5, -10.0], [30.0, 0.0, 10.0]);
    let geom = b.build();
    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach).unwrap();
    let policy = LocomotionPolicy::default();
    let caps = CapabilitySnapshot::default();
    let goal = [20.0, 0.0, 0.0];

    let mut pipeline = NavV2Pipeline::new();
    let st = AgentState::new_grounded([0.0, 0.0, 0.0]);

    // Facing +Z (yaw = 0) while corridor runs +X -> goal_angle_deg must be ~ +90 deg!
    let cam_z = matrix_from_yaw_pitch(0.0, 0.0);
    let mut inp = make_base_input(
        &st,
        goal,
        Some(&geom),
        Some(&nav),
        &[],
        &policy,
        &caps,
        cam_z,
        0.016,
        0.016,
    );
    inp.combat_owns_camera = true;
    inp.combat_target = Some([6.5, 0.0, 0.0]); // inside 5..=8 m standoff ring -> WASD strafe!
    let out = pipeline.tick(&inp);

    assert_eq!(out.directive.state, SkillState::PrecisionArrival);
    assert!(matches!(out.directive.action, TasAction::Sprint { .. }));
    assert!(
        (out.goal_angle_deg - 90.0).abs() < 8.0,
        "expected signed goal_angle_deg ~ +90 deg (corridor +X from +Z cam), got {}",
        out.goal_angle_deg
    );
    assert!(
        out.live_clearance_m >= 7.5,
        "open room must report true torso clearance ~8.0 m, got {}",
        out.live_clearance_m
    );

    // Suppress scripted camera snap, then resume smoothly with zero artificial accel spike.
    inp.suppress_cam_kinematics = true;
    let out_sup = pipeline.tick(&inp);
    assert_eq!((out_sup.cam_vel, out_sup.cam_accel), (0.0, 0.0));

    inp.suppress_cam_kinematics = false;
    inp.camera_matrix = matrix_from_yaw_pitch(0.10, 0.0);
    let out_r1 = pipeline.tick(&inp);
    assert_eq!(out_r1.cam_accel, 0.0, "first resumed sample must not emit accel spike");
    inp.camera_matrix = matrix_from_yaw_pitch(0.20, 0.0);
    let out_r2 = pipeline.tick(&inp);
    assert!(out_r2.cam_vel > 5.0 && out_r2.cam_accel == 0.0);
}

#[test]
fn end_to_end_landscape_bridge_routes_open_world_and_triggers_archwing() {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_heightfield(
        [-200.0, 0.0, -200.0],
        21,
        21,
        20.0,
        20.0,
        vec![0.0; 21 * 21],
        Vec::new(),
    );
    let geom = b.build();

    let policy = LocomotionPolicy::default();
    let mut caps = CapabilitySnapshot::default();
    caps.archwing_gear_ready = true;
    let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
    let goal = [160.0, 0.0, 120.0];
    let cam = matrix_from_yaw_pitch(0.7, 0.0);

    let mut pipeline = NavV2Pipeline::new();
    let out = pipeline.tick(&make_base_input(
        &st,
        goal,
        Some(&geom),
        None,
        &[],
        &policy,
        &caps,
        cam,
        0.016,
        1.0 / 60.0,
    ));

    assert_eq!(out.topology, WorldTopology::Landscape);
    assert_eq!(out.route_rebuilt, Some(CorridorRebuildEvent::Initial));
    assert!(out.active_path.pts.len() >= 2);
    assert_eq!(
        out.ability_trigger.and_then(|t| t.scan_code),
        Some(SCAN_ARCHWING_LAUNCHER),
        "open-world Landscape with allow_archwing & ready launcher must recommend Archwing F9"
    );
}

#[test]
fn predictive_arbiter_handles_all_interact_gates_ui_cursor_and_live_mouse_interval() {
    use wf_autopilot::tas_arbiter::{InteractGate, SCAN_4, SCAN_X};
    use wf_proto::CursorMode;

    let mut arb = PredictiveInputArbiter::new();
    arb.set_min_mouse_interval_ms(14);

    // 1. ReviveDowned holds SCAN_X continuously across multiple ticks after atomic handoff.
    let base = PredictiveArbiterInput {
        now_ms: 0,
        matrix_seq: 1,
        focused: true,
        owner: FlatInputOwner::Interact,
        grounded: true,
        ..Default::default()
    };
    let r0 = arb.step_interact_gate(&base, InteractGate::ReviveDowned, false);
    assert!(r0.frame.is_down(SCAN_X));
    let r1 = arb.step_interact_gate(
        &PredictiveArbiterInput {
            now_ms: 500,
            matrix_seq: 10,
            ..base
        },
        InteractGate::ReviveDowned,
        false,
    );
    assert!(r1.frame.is_down(SCAN_X), "ReviveDowned must hold SCAN_X continuously");

    // 2. HoldPosition emits zero keys (never taps [X]).
    arb.reset();
    let hold = arb.step_interact_gate(&base, InteractGate::HoldPosition, false);
    assert!(hold.frame.keys_down.is_empty());

    // 3. ExitFlightForInteract taps SCAN_4.
    arb.reset();
    let exit_fly = arb.step_interact_gate(&base, InteractGate::ExitFlightForInteract, false);
    assert!(exit_fly.frame.is_down(SCAN_4));

    // 4. AbsoluteUiCursor transitions cleanly with atomic release and moves normalized UI cursor.
    let (handoff, _) = arb.step_ui_cursor(
        CursorMode::AbsoluteUiCursor {
            norm_x: 0.32,
            norm_y: 0.52,
            click_left: true,
            click_right: false,
        },
        600,
        true,
        &[],
    );
    assert!(handoff.atomic_release);
    let (ui_out, ui_step) = arb.step_ui_cursor(
        CursorMode::AbsoluteUiCursor {
            norm_x: 0.32,
            norm_y: 0.52,
            click_left: true,
            click_right: false,
        },
        620,
        true,
        &[],
    );
    assert!(ui_step.ui_norm_pos.is_some());
    assert_eq!(ui_out.active_owner, FlatInputOwner::UiModal);

    // 5. Mouse send interval throttles rapid 200 FPS matrix updates (< 14 ms apart).
    arb.reset();
    let dir = wf_autopilot::nav_v2::SkillDirective {
        state: SkillState::CornerSlideRoll,
        action: TasAction::Sprint { dir: [1.0, 0.0] },
        move_dir_xz: [1.0, 0.0],
        look_dir: [1.0, 0.0, 0.0],
        pre_turn_camera: true,
        reason: "test",
    };
    let mut fired_ms = None;
    let mut seq = 1u64;
    for t_step in 0..8u64 {
        let now_ms = 100 + t_step * 4;
        let out = arb.step(&PredictiveArbiterInput {
            now_ms,
            matrix_seq: seq,
            directive: Some(dir),
            ..Default::default()
        });
        seq += 1;
        if out.frame.mouse_dx != 0 {
            fired_ms = Some(now_ms);
            break;
        }
    }
    let t_fire = fired_ms.expect("S-curve must emit a non-zero mouse delta during ramp-up");
    let throttled = arb.step(&PredictiveArbiterInput {
        now_ms: t_fire + 4,
        matrix_seq: seq,
        directive: Some(dir),
        ..Default::default()
    });
    assert_eq!(
        throttled.frame.mouse_dx, 0,
        "4 ms after previous mouse delta must be throttled by min_mouse_interval_ms=14"
    );
    let resumed = arb.step(&PredictiveArbiterInput {
        now_ms: t_fire + 16,
        matrix_seq: seq + 1,
        directive: Some(dir),
        ..Default::default()
    });
    assert_ne!(
        resumed.frame.mouse_dx, 0,
        ">= 14 ms after previous mouse delta must emit next delta"
    );
}

#[test]
fn end_to_end_online_impulse_calibration_and_corridor_dp_chain() {
    // 55 m wide straight hall with 6 m ceiling so a fast 36 m/s BulletJump build can run
    // multiple clean launches and adapt `ImpulseCalibrator` live through `NavV2Pipeline::tick`.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -5.0], [58.0, 0.0, 5.0]);
    b.add_static_box([-2.0, 6.0, -5.0], [58.0, 6.5, 5.0]);
    b.add_static_box([-2.0, 0.0, -5.0], [58.0, 6.0, -4.5]);
    b.add_static_box([-2.0, 0.0, 4.5], [58.0, 6.0, 5.0]);
    let geom = b.build();
    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach)
        .expect("bake 55m straight hall IndoorNavMesh");

    let mut fast_phys = TasPhysics::default();
    fast_phys.model.bj_vh = 36.0;
    fast_phys.model.bj_vv = 12.0;
    fast_phys.model.air_roll_boost = 7.0;
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };

    let policy = LocomotionPolicy::default();
    let caps = CapabilitySnapshot::default();
    let cam = matrix_from_yaw_pitch(std::f32::consts::FRAC_PI_2, 0.0);
    let mut pipeline = NavV2Pipeline::new();
    let base_bj_vh = pipeline.calibrated_model().bj_vh;
    let mut st = AgentState::new_grounded([2.0, 0.0, 0.0]);
    let goal = [54.0, 0.0, 0.0];
    let dt = 1.0 / 60.0;

    let mut saw_dp_or_bj = false;
    for tick in 0..180u64 {
        let now_s = tick as f32 * dt;
        let inp = make_base_input(
            &st,
            goal,
            Some(&geom),
            Some(&nav),
            &[],
            &policy,
            &caps,
            cam,
            now_s,
            dt,
        );
        let out = pipeline.tick(&inp);
        if matches!(out.directive.action, TasAction::BulletJump { .. }) {
            saw_dp_or_bj = true;
        }
        let step = fast_phys.step_action(
            &st,
            out.directive.action,
            dt,
            dt,
            MovementProfile::UniversalParkour,
            &world,
            false,
        );
        st = step.state;
        if st.grounded {
            st.air_jumps = 1;
            st.air_roll_ok = true;
        }
        if st.pos[0] >= 50.0 {
            break;
        }
    }

    assert!(saw_dp_or_bj, "expected Corridor DP / ParkourLaunch BulletJump in 55 m hall");
    assert!(
        pipeline.impulse_calibrator().sample_count() >= 1,
        "expected online ImpulseCalibrator to ingest at least 1 clean impulse sample"
    );
    assert!(
        pipeline.calibrated_model().bj_vh > base_bj_vh + 2.0,
        "expected online calibrated bj_vh to adapt upward from {base_bj_vh:.1}, got {:.1}",
        pipeline.calibrated_model().bj_vh
    );
}

#[test]
fn end_to_end_moving_capture_intercept_and_repeated_static_pin_detour() {
    // 40 m hall with central pillar creating two parallel lanes so a 2nd StaticPin at the same
    // cluster stamps a 50x detour box and forces GoalRouter to rebuild around the trap.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -6.0], [42.0, 0.0, 6.0]);
    b.add_static_box([-2.0, 5.0, -6.0], [42.0, 5.5, 6.0]);
    b.add_static_box([-2.0, 0.0, -6.0], [42.0, 5.0, -5.5]);
    b.add_static_box([-2.0, 0.0, 5.5], [42.0, 5.0, 6.0]);
    b.add_static_box([14.0, 0.0, -1.5], [16.0, 5.0, 1.5]); // central pillar
    let geom = b.build();
    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach)
        .expect("bake dual-lane hall IndoorNavMesh");

    let policy = LocomotionPolicy::default();
    let caps = CapabilitySnapshot::default();
    let cam = matrix_from_yaw_pitch(std::f32::consts::FRAC_PI_2, 0.0);
    let mut pipeline = NavV2Pipeline::new();

    // 1. Moving Capture target at x=20 moving +X at 8 m/s -> pipeline must lead ahead of x=20.
    let st_chase = AgentState::new_grounded([2.0, 0.0, 0.0]);
    let mut inp = make_base_input(
        &st_chase,
        [20.0, 0.0, 0.0],
        Some(&geom),
        Some(&nav),
        &[],
        &policy,
        &caps,
        cam,
        0.0,
        1.0 / 60.0,
    );
    inp.mission_goal_vel = [8.0, 0.0, 0.0];
    let out_chase = pipeline.tick(&inp);
    let end_x = out_chase.active_path.pts.last().copied().unwrap_or([0.0; 3])[0];
    assert!(
        end_x > 24.0 && end_x <= 41.5,
        "moving mission_goal_vel must lead Capture target along NavMesh surface, got end_x={end_x:.2}"
    );

    // 2. Two consecutive StaticPin stalls at the same spot against the central pillar (`x=13.4`)
    //    must suppress parkour on hit 1 and bypass `redundant_static_pin_replan` on hit 2,
    //    syncing the 50x detour box into HazardDetector and incrementing route_generation.
    pipeline.reset();
    let mut st_pin = AgentState::new_grounded([13.4, 0.0, 0.0]);
    st_pin.vel = [0.0, 0.0, 0.0];
    let dt = 0.10;
    let mut now_s = 0.0f32;
    let mut initial_gen = 0u64;
    let mut saw_suppressed = false;
    let mut saw_detour_box = false;

    for i in 0..85 {
        now_s += dt;
        let inp_pin = make_base_input(
            &st_pin,
            [38.0, 0.0, 0.0],
            Some(&geom),
            Some(&nav),
            &[],
            &policy,
            &caps,
            cam,
            now_s,
            dt,
        );
        let out = pipeline.tick(&inp_pin);
        if i == 0 {
            initial_gen = out.route_generation;
        }
        if pipeline.hazards().is_parkour_suppressed(st_pin.pos, now_s) {
            saw_suppressed = true;
        }
        if !pipeline.hazards().to_dynamic_cost_boxes(now_s).is_empty() {
            saw_detour_box = true;
        }
    }

    assert!(saw_suppressed, "1st StaticPin must suppress parkour locally via SpatialFailureMemory");
    assert!(saw_detour_box, "2nd StaticPin in same cluster must sync 50x detour box into HazardDetector");
    assert!(
        pipeline.route_generation() > initial_gen,
        "2nd StaticPin (`failure_hit_count >= 2`) must bypass redundant_static_pin_replan and rebuild route (initial={initial_gen}, final={})",
        pipeline.route_generation()
    );
}

#[test]
fn combat_owns_camera_never_poisons_impulse_calibrator_with_ghost_samples() {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -5.0], [50.0, 0.0, 5.0]);
    b.add_static_box([-2.0, 6.0, -5.0], [50.0, 6.5, 5.0]);
    let geom = b.build();
    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach)
        .expect("bake straight hall IndoorNavMesh");

    let policy = LocomotionPolicy::default();
    let caps = CapabilitySnapshot::default();
    let cam = matrix_from_yaw_pitch(std::f32::consts::FRAC_PI_2, 0.0);
    let mut pipeline = NavV2Pipeline::new();
    let base_model = pipeline.calibrated_model();

    // Airborne state where executor wants AirRoll/DoubleJump, but `combat_owns_camera = true`
    // (meaning FlatInputOwner::CombatAim suppresses locomotion impulses in the arbiter).
    let mut st = AgentState::new_grounded([5.0, 2.0, 0.0]);
    st.grounded = false;
    st.vel = [10.0, 0.5, 0.0];
    st.air_jumps = 1;
    st.air_roll_ok = true;

    for tick in 0..20u64 {
        let now_s = tick as f32 * (1.0 / 60.0);
        let mut inp = make_base_input(
            &st,
            [45.0, 0.0, 0.0],
            Some(&geom),
            Some(&nav),
            &[],
            &policy,
            &caps,
            cam,
            now_s,
            1.0 / 60.0,
        );
        inp.combat_owns_camera = true;
        inp.combat_target = Some([30.0, 1.5, 0.0]); // outside 14 m standoff so core AirChain runs
        let _ = pipeline.tick(&inp);
        st.pos[0] += st.vel[0] * (1.0 / 60.0);
    }

    assert_eq!(
        pipeline.impulse_calibrator().sample_count(),
        0,
        "combat_owns_camera=true must never arm ghost ImpulseCalibrator samples"
    );
    assert_eq!(pipeline.calibrated_model().air_roll_boost, base_model.air_roll_boost);
    assert_eq!(pipeline.calibrated_model().double_jump_vv, base_model.double_jump_vv);
}

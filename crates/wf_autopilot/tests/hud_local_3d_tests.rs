use wf_autopilot::escape::{
    validate_landing_zone, LandingReject, LandingTargetKind, DEFAULT_MAX_DROP_M,
};
use wf_autopilot::{
    AgentState, HudWaypointConfig, HudWaypointStabilizer, MoveMode, MovementProfile,
    NavigationMode, RespawnPit, TasAction, TasPhysics, TasPlanner, TasWorldRef,
};
use wf_spatial::landscape::LandscapeGeometryBuilder;

#[test]
fn hud_waypoint_stabilizer_holds_inertia_across_dropout_and_filters_single_frame_glitch() {
    let cfg = HudWaypointConfig {
        dropout_hold_s: 2.5,
        confirm_ticks: 3,
        stall_timeout_s: 1.0,
        ..HudWaypointConfig::default()
    };
    let mut stab = HudWaypointStabilizer::new(cfg);
    let player = [0.0, 0.0, 0.0];
    let wp_fwd = [20.0, 0.0, 0.0];

    // 1. Initial lock
    let out0 = stab.update(Some(wp_fwd), player, 0.05).expect("must lock initial waypoint");
    assert_eq!(out0.pos, wp_fwd);
    assert!(!out0.holding_inertia);
    assert!(!out0.rejected_glitch);

    // 2. Hold inertia across a 2.0 s dropout (40 ticks @ 20 Hz)
    for i in 0..40 {
        let out = stab
            .update(None, [0.2 * i as f32, 0.0, 0.0], 0.05)
            .expect("must hold last valid waypoint across 2.0 s dropout");
        assert_eq!(out.pos, wp_fwd);
        assert!(out.holding_inertia);
    }

    // 3. Exceed dropout window (> 2.5 s total) -> expires cleanly
    let mut expired = false;
    for _ in 0..15 {
        if stab.update(None, [8.0, 0.0, 0.0], 0.05).is_none() {
            expired = true;
            break;
        }
    }
    assert!(expired, "waypoint must expire after dropout_hold_s");

    // 4. Re-lock and inject a 1-frame backward glitch jump -> must reject without reversing!
    let _ = stab.update(Some(wp_fwd), player, 0.05).unwrap();
    let glitch = stab
        .update(Some([-25.0, 0.0, 0.0]), player, 0.05)
        .expect("must keep holding forward waypoint on single-frame glitch");
    assert!(glitch.rejected_glitch, "single-frame back-flip must be flagged rejected_glitch");
    assert_eq!(glitch.pos, wp_fwd, "must not reverse direction on 1-frame glitch");

    // 5. Genuine sustained waypoint change (3 consecutive ticks) -> accepted!
    let new_wp = [20.0, 0.0, 18.0];
    let r1 = stab.update(Some(new_wp), player, 0.05).unwrap();
    assert!(r1.rejected_glitch);
    let r2 = stab.update(Some(new_wp), player, 0.05).unwrap();
    assert!(r2.rejected_glitch);
    let r3 = stab.update(Some(new_wp), player, 0.05).unwrap();
    assert!(!r3.rejected_glitch, "3rd consistent tick must confirm new waypoint");
    assert_eq!(r3.pos, new_wp);

    // 6. Stall detection when player makes no progress toward stabilized waypoint
    let mut saw_stall = false;
    for _ in 0..25 {
        let s = stab.update(Some(new_wp), player, 0.05).unwrap();
        if s.stalled {
            saw_stall = true;
            break;
        }
    }
    assert!(saw_stall, "stationary player must trigger stalled flag for EscapeSolver escalation");
}

#[test]
fn tas_planner_hud_local_3d_mode_navigates_wall_without_navmesh_and_preserves_landscape() {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -8.0], [20.0, 0.0, 10.0]);
    b.add_static_box([7.5, 0.0, -8.0], [8.5, 4.0, 3.5]);
    b.add_static_box([7.5, 0.0, 6.5], [8.5, 4.0, 10.0]);
    let geom = b.build();

    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    planner.nav_mode = NavigationMode::HudWaypointLocal3D;

    let st = AgentState::new_grounded([1.0, 0.0, 0.0]);
    // Tick 1: valid HUD doorway waypoint behind dividing wall
    let plan1 = planner.plan_step_hud_dt(&st, Some([15.0, 0.0, 0.0]), 0.05, &world);
    assert!(plan1.eval_branches > 0 || !plan1.trajectory.is_empty());
    let local_path = planner
        .last_local_3d_path()
        .expect("HudWaypointLocal3D mode must populate last_local_3d_path without NavMesh");
    assert!(local_path.reached_goal);
    assert!(local_path.pts.iter().any(|p| p[2] > 3.0), "local 3D path must bend toward doorway");

    // Tick 2: HUD waypoint drops out (None) -> stabilizer holds inertia!
    let plan2 = planner.plan_step_hud_dt(&st, None, 0.05, &world);
    assert!(!plan2.trajectory.is_empty());
    assert!(planner.hud_waypoint.current().is_some(), "stabilizer must hold waypoint during dropout");

    // Landscape topology must STILL use TerrainSkyRouter / SkyRayField even in HudWaypointLocal3D mode!
    let mut ow = LandscapeGeometryBuilder::new();
    ow.add_heightfield([0.0, 0.0, 0.0], 11, 11, 100.0, 100.0, vec![0.0; 121], Vec::new());
    let ow_geom = ow.build();
    let ow_world = TasWorldRef {
        geom: Some(&ow_geom),
        dynamics: &[],
        pits: &[],
    };
    let mut ow_planner = TasPlanner::new(MovementProfile::TitaniaFlight, TasPhysics::default());
    ow_planner.nav_mode = NavigationMode::HudWaypointLocal3D;
    let mut flyer = AgentState::new_grounded([120.0, 22.0, 120.0]);
    flyer.grounded = false;
    flyer.mode = MoveMode::Flight3D;
    let sky_plan = ow_planner.plan_step_dt(&flyer, [820.0, 25.0, 820.0], 0.05, &ow_world);
    assert_eq!(ow_planner.active_topology(), wf_proto::WorldTopology::Landscape);
    assert!(ow_planner.sky_field().is_some());
    assert!(matches!(sky_plan.action, TasAction::FlightThrust3D { .. }));
}

#[test]
fn pure_3d_physx_reuses_air_field_across_ticks_and_routes_multi_floor_climb_and_drop() {
    // Two-level room: lower floor y = 0 (x in [-4, 16], z in [-4, 4]),
    // upper platform y = 3.2 (x in [7.5, 16], z in [-4, 4]) reachable via 3D climb/drop.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-4.0, -0.5, -4.0], [16.0, 0.0, 4.0]);
    b.add_static_box([7.5, 2.9, -4.0], [16.0, 3.2, 4.0]);
    let geom = b.build();

    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };

    // 1. Climb from lower floor y = 0 to upper platform y = 3.2 + verify AirField reuse across ticks.
    let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    let st_low = AgentState::new_grounded([1.0, 0.0, 0.0]);
    let goal_high = [12.0, 3.2, 0.0];

    let _ = planner.plan_step_hud_dt(&st_low, Some(goal_high), 0.05, &world);
    let gen1 = planner.air_field_gen();
    let climb_path = planner
        .last_local_3d_path()
        .expect("3D PhysX router must build climb path")
        .clone();
    assert!(climb_path.pts.len() >= 2);
    assert!(
        climb_path.pts.last().is_some_and(|p| p[1] >= 2.5),
        "climb path must ascend toward upper platform, got {:?}",
        climb_path.pts
    );

    // Consecutive ticks within 0.65 s staleness window without moving far reuse the cached AirField.
    for _ in 0..5 {
        let _ = planner.plan_step_hud_dt(&st_low, Some(goal_high), 0.05, &world);
    }
    assert_eq!(
        planner.air_field_gen(),
        gen1,
        "in-memory AirField / Local3DPath must be reused across consecutive ticks"
    );

    // 2. Drop from upper platform y = 3.2 down to lower floor y = 0.0.
    let mut drop_planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    let st_high = AgentState::new_grounded([12.0, 3.2, 0.0]);
    let goal_low = [1.0, 0.0, 0.0];
    let _ = drop_planner.plan_step_hud_dt(&st_high, Some(goal_low), 0.05, &world);
    let drop_path = drop_planner
        .last_local_3d_path()
        .expect("3D PhysX router must build drop path");
    assert!(drop_path.reached_goal, "multi-floor drop must reach lower goal");
    assert!(
        drop_path.pts.last().is_some_and(|p| p[1] <= 0.6),
        "drop path must descend to lower floor, got {:?}",
        drop_path.pts
    );
}

#[test]
fn pure_3d_physx_narrow_corridor_clearance_and_in_session_respawn_pit_avoidance() {
    // Narrow 2.2 m wide x 3.2 m tall corridor along +X (x in [-2, 18], z in [-1.1, 1.1])
    // opening into a wider hall with an in-session RespawnPit blocking center path (x in [7, 11], z in [-1.8, 1.8]).
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -5.0], [20.0, 0.0, 5.0]);
    // Narrow corridor walls & ceiling for x in [-2, 5]
    b.add_static_box([-2.0, 0.0, -5.0], [5.0, 3.5, -1.1]);
    b.add_static_box([-2.0, 0.0, 1.1], [5.0, 3.5, 5.0]);
    b.add_static_box([-2.0, 3.2, -1.5], [5.0, 3.6, 1.5]);
    let geom = b.build();

    let pit = RespawnPit {
        lo: [7.0, -2.0, -1.8],
        hi: [11.0, 2.0, 1.8],
    };
    let pits = [pit];
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &pits,
    };

    // Pure 3D clearance probe inside narrow corridor detects wall distance without WorldClearance.
    let clr = TasPhysics::sample_clearance([1.0, 0.0, 0.0], &world);
    assert!(
        clr >= 0.85 && clr <= 1.25,
        "narrow corridor center clearance must reflect ~1.1 m PhysX walls, got {clr:.3}"
    );
    // Pure 3D floor probe detects solid floor directly beneath feet without NavMesh.
    assert!(
        TasPhysics::find_ground([1.0, 0.0, 0.0], &world).is_some_and(|y| y.abs() < 0.05),
        "find_ground must resolve floor purely from Geometry"
    );

    // Local 3D PhysX router routes cleanly through narrow corridor AND around the RespawnPit.
    let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
    let plan = planner.plan_step_hud_dt(&st, Some([15.0, 0.0, 0.0]), 0.05, &world);
    assert!(!plan.trajectory.is_empty());
    let path = planner
        .last_local_3d_path()
        .expect("narrow corridor + pit scenario must produce Local3DPath");
    assert!(path.reached_goal);
    assert!(
        path.pts.iter().all(|&p| !pit.contains(p)),
        "3D PhysX route must never step into in-session RespawnPit: {:?}",
        path.pts
    );

    // Self-contained landing validation rejects floorless drop & RespawnPit, exempts Elevator/Extraction.
    assert_eq!(
        validate_landing_zone(
            &[[0.0, 0.5, 0.0], [9.0, 0.5, 0.0]],
            [9.0, 0.5, 0.0],
            Some(&geom),
            &pits,
            DEFAULT_MAX_DROP_M,
            LandingTargetKind::Standard,
        ),
        Err(LandingReject::RespawnPit)
    );
    assert_eq!(
        validate_landing_zone(
            &[[0.0, 0.5, 0.0], [0.0, 0.5, 25.0]],
            [0.0, 0.5, 25.0],
            Some(&geom),
            &pits,
            DEFAULT_MAX_DROP_M,
            LandingTargetKind::Standard,
        ),
        Err(LandingReject::Floorless)
    );
    assert_eq!(
        validate_landing_zone(
            &[[0.0, 0.5, 25.0]],
            [0.0, 0.5, 25.0],
            Some(&geom),
            &pits,
            DEFAULT_MAX_DROP_M,
            LandingTargetKind::ExtractionPad,
        ),
        Ok(0.5)
    );
}

#[test]
fn escape_recovery_without_taboo_steps_out_of_overhang_stall_and_resumes_routing() {
    // Low 1.95 m overhang (blocks upward BulletJump's 2.25 m headroom, clears grounded escape)
    // + front wall at x = 1.1 m, open room behind (-X) and sideways (±Z).
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-10.0, -0.5, -10.0], [10.0, 0.0, 10.0]);
    b.add_static_box([-2.0, 1.95, -2.0], [2.0, 2.45, 2.0]);
    b.add_static_box([1.05, 0.0, -2.5], [1.55, 4.0, 2.5]);
    let geom = b.build();

    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };

    let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
    let goal = [8.0, 0.0, 0.0];

    let mut escaped = false;
    for _ in 0..24 {
        let plan = planner.plan_step_hud_dt(&st, Some(goal), 0.05, &world);
        if planner.commitment_remaining_s() > 0.0 {
            // Committed escape must NEVER be an upward BulletJump into the 1.8 m ceiling.
            assert!(
                !matches!(plan.action, TasAction::BulletJump { pitch, .. } if pitch > 0.25),
                "escape under overhang emitted upward BulletJump: {:?}",
                plan.action
            );
            // Stepping the escape action must actually move clear of the pinned spot.
            let step = planner.physics.step_action(
                &st,
                plan.action,
                0.25,
                0.38,
                planner.profile,
                &world,
                false,
            );
            st = step.state;
            if st.pos[0] < -0.4 || st.pos[2].abs() > 0.6 {
                escaped = true;
                break;
            }
        }
    }
    assert!(
        escaped,
        "EscapeSolver without TabooMemory must free agent from overhang wall stall, ended at {:?}",
        st.pos
    );
}

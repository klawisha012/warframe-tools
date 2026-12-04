use wf_autopilot::escape::{
    validate_landing_zone, LandingReject, LandingTargetKind, DEFAULT_MAX_DROP_M,
};
use wf_autopilot::{
    AgentState, CorridorRebuildReason, HudWaypointConfig, HudWaypointStabilizer, MoveMode,
    MovementProfile, NavigationMode, RespawnPit, TasAction, TasPhysics, TasPlanner, TasWorldRef,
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

#[test]
fn corridor_rebuild_reason_initial_no_geom_and_zero_extra_rebuilds_over_30m() {
    assert_eq!(CorridorRebuildReason::Initial.as_str(), "initial");
    assert_eq!(CorridorRebuildReason::TargetShifted.as_str(), "target_shifted");
    assert_eq!(CorridorRebuildReason::OffPath.as_str(), "off_path");
    assert_eq!(CorridorRebuildReason::NearPartialEnd.as_str(), "near_partial_end");
    assert_eq!(CorridorRebuildReason::DynBlocked.as_str(), "dyn_blocked");
    assert_eq!(CorridorRebuildReason::PostEscape.as_str(), "post_escape");
    assert_eq!(CorridorRebuildReason::NoGeom.as_str(), "no_geom");

    // 1. No-geometry fallback records `no_geom` cleanly without `ensure_air_field_3d`.
    let no_geom_world = TasWorldRef {
        geom: None,
        dynamics: &[],
        pits: &[],
    };
    let mut no_geom_planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    let _ = no_geom_planner.plan_step_dt(
        &AgentState::new_grounded([0.0, 0.0, 0.0]),
        [30.0, 0.0, 0.0],
        0.05,
        &no_geom_world,
    );
    assert_eq!(no_geom_planner.last_rebuild_reason(), "no_geom");

    // 1b. Transitioning from `NoGeom` to `Some(geom)` for the same target must record `initial`, not `target_shifted`.
    let mut geom_b = LandscapeGeometryBuilder::new();
    geom_b.add_static_box([-2.0, -0.5, -3.5], [50.0, 0.0, 3.5]);
    let transition_geom = geom_b.build();
    let transition_world = TasWorldRef {
        geom: Some(&transition_geom),
        dynamics: &[],
        pits: &[],
    };
    let _ = no_geom_planner.plan_step_dt(
        &AgentState::new_grounded([0.0, 0.0, 0.0]),
        [30.0, 0.0, 0.0],
        0.05,
        &transition_world,
    );
    assert_eq!(
        no_geom_planner.last_rebuild_reason(),
        "initial",
        "first 3D corridor build after NoGeom must record `initial`, not `target_shifted`"
    );

    // 2. Clean 48 m indoor corridor: traveling > 30 m along the valid corridor yields 0 extra rebuilds.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -3.5], [50.0, 0.0, 3.5]);
    b.add_static_box([-2.0, 0.0, -4.0], [50.0, 4.0, -3.5]);
    b.add_static_box([-2.0, 0.0, 3.5], [50.0, 4.0, 4.0]);
    let geom = b.build();
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };

    let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    let goal = [44.0, 0.0, 0.0];
    let _ = planner.plan_step_dt(&AgentState::new_grounded([0.0, 0.0, 0.0]), goal, 0.05, &world);
    let initial_gen = planner.air_field_gen();
    assert_eq!(initial_gen, 1);
    assert_eq!(planner.last_rebuild_reason(), "initial");
    assert!(
        planner.last_local_3d_path().is_some_and(|p| p.reached_goal && !p.partial),
        "44 m open corridor must produce a full non-partial corridor"
    );

    // Walk 34.5 m along the corridor (> 24 m old moved_far threshold and > 30 m ADR-0021 target).
    for step in 1..=23 {
        let x = step as f32 * 1.5;
        let st = AgentState::new_grounded([x, 0.0, 0.0]);
        let _ = planner.plan_step_dt(&st, goal, 0.05, &world);
    }
    assert_eq!(
        planner.air_field_gen(),
        initial_gen,
        "traveling > 30 m along a valid corridor must yield 0 extra rebuilds (last reason: {})",
        planner.last_rebuild_reason()
    );
    assert_eq!(planner.last_rebuild_reason(), "initial");
}

#[test]
fn corridor_rebuilds_strictly_on_four_adr0021_events_with_exact_reasons() {
    use wf_spatial::physx::{DynamicObstacle, DynamicObstacleKind};

    // Wide open room: x in [-4, 56], z in [-16, 24], floor y = 0.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-4.0, -0.5, -16.0], [56.0, 0.0, 24.0]);
    let geom = b.build();
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };

    // 1. TargetShifted
    let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    let st0 = AgentState::new_grounded([0.0, 0.0, 0.0]);
    let _ = planner.plan_step_dt(&st0, [30.0, 0.0, 0.0], 0.05, &world);
    assert_eq!(planner.last_rebuild_reason(), "initial");
    let g0 = planner.air_field_gen();
    // Confirm a large goal shift through HudWaypointStabilizer (3 ticks).
    for _ in 0..3 {
        let _ = planner.plan_step_dt(&st0, [30.0, 0.0, 20.0], 0.05, &world);
    }
    assert_eq!(planner.air_field_gen(), g0 + 1);
    assert_eq!(planner.last_rebuild_reason(), "target_shifted");

    // 2. OffPath: > 6.5 m XZ grounded, > 10.5 m XZ airborne, or |dy| > 9.0 m (no rebuild inside thresholds).
    let mut off_planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    let goal = [30.0, 0.0, 0.0];
    let _ = off_planner.plan_step_dt(&st0, goal, 0.05, &world);
    let g_off = off_planner.air_field_gen();
    // Grounded 7.5 m lateral offset (<= 8.0 m): must NOT rebuild.
    let _ = off_planner.plan_step_dt(&AgentState::new_grounded([10.0, 0.0, 7.5]), goal, 0.05, &world);
    assert_eq!(off_planner.air_field_gen(), g_off, "grounded 7.5 m <= 8.0 m must not rebuild");
    // Airborne 7.2 m lateral offset + 5.0 m vertical arc (<= 13.5 m XZ, <= 9.0 m Y): must NOT rebuild.
    let mut air_ok = AgentState::new_grounded([10.0, 5.0, 7.2]);
    air_ok.grounded = false;
    air_ok.mode = MoveMode::ParkourAir;
    let _ = off_planner.plan_step_dt(&air_ok, goal, 0.05, &world);
    assert_eq!(off_planner.air_field_gen(), g_off, "airborne 7.2 m XZ / 5.0 m Y must not rebuild");
    // Grounded 8.5 m lateral offset (> 8.0 m): MUST rebuild with `off_path`.
    let _ = off_planner.plan_step_dt(&AgentState::new_grounded([10.0, 0.0, 8.5]), goal, 0.05, &world);
    assert_eq!(off_planner.air_field_gen(), g_off + 1);
    assert_eq!(off_planner.last_rebuild_reason(), "off_path");
    // From the new corridor passing through z=8.5, airborne >13.5 m XZ offset MUST rebuild with `off_path`.
    let g_off2 = off_planner.air_field_gen();
    let mut air_far = AgentState::new_grounded([10.0, 1.5, -8.0]);
    air_far.grounded = false;
    air_far.mode = MoveMode::ParkourAir;
    let _ = off_planner.plan_step_dt(&air_far, goal, 0.05, &world);
    assert_eq!(off_planner.air_field_gen(), g_off2 + 1);
    assert_eq!(off_planner.last_rebuild_reason(), "off_path");

    // 3. NearPartialEnd: < 10.0 m to end of a partial corridor (and NOT for non-partial corridors).
    let mut partial_planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    partial_planner.local_3d_cfg.max_radius_m = 20.0;
    let far_goal = [48.0, 0.0, 0.0];
    let _ = partial_planner.plan_step_dt(&st0, far_goal, 0.05, &world);
    let p_init = partial_planner
        .last_local_3d_path()
        .expect("must produce initial partial path")
        .clone();
    assert!(p_init.partial, "20 m radius cap on 48 m goal must produce partial path");
    let end_x = p_init.pts.last().unwrap()[0];
    let g_part = partial_planner.air_field_gen();
    // Stay >= 10.5 m from partial end -> no rebuild.
    let before_x = (end_x - 11.0).max(1.0);
    let _ = partial_planner.plan_step_dt(&AgentState::new_grounded([before_x, 0.0, 0.0]), far_goal, 0.05, &world);
    assert_eq!(partial_planner.air_field_gen(), g_part, "distance >= 10 m to partial end must not rebuild");
    // Step within < 10.0 m of partial end (while > 3 m from final goal) -> `near_partial_end`.
    let near_x = (end_x - 8.5).max(1.0);
    let _ = partial_planner.plan_step_dt(&AgentState::new_grounded([near_x, 0.0, 0.0]), far_goal, 0.05, &world);
    assert_eq!(partial_planner.air_field_gen(), g_part + 1);
    assert_eq!(partial_planner.last_rebuild_reason(), "near_partial_end");

    // 3b. Flight3D near a partial end must not hammer plan_local_3d every tick when stationary / within 4 m.
    let mut sealed_b = LandscapeGeometryBuilder::new();
    sealed_b.add_static_box([-2.0, -0.5, -6.0], [20.0, 0.0, 6.0]);
    sealed_b.add_static_box([7.5, 0.0, -6.0], [8.5, 8.0, 6.0]);
    let sealed_geom = sealed_b.build();
    let sealed_world = TasWorldRef {
        geom: Some(&sealed_geom),
        dynamics: &[],
        pits: &[],
    };
    let mut fly_planner = TasPlanner::new(MovementProfile::Flight3D, TasPhysics::default());
    let mut fly_st = AgentState::new_grounded([4.0, 1.5, 0.0]);
    fly_st.grounded = false;
    fly_st.mode = MoveMode::Flight3D;
    let _ = fly_planner.plan_step_dt(&fly_st, [15.0, 1.5, 0.0], 0.05, &sealed_world);
    assert!(fly_planner.last_local_3d_path().is_some_and(|p| p.partial));
    let g_fly = fly_planner.air_field_gen();
    for step in 1..=4 {
        fly_st.pos[0] = 4.0 + step as f32 * 0.25;
        let _ = fly_planner.plan_step_dt(&fly_st, [15.0, 1.5, 0.0], 0.05, &sealed_world);
    }
    assert_eq!(
        fly_planner.air_field_gen(),
        g_fly,
        "Flight3D within 4 m of last_build_pos near a partial end must not spin rebuilds"
    );

    // 4. DynBlocked: blocking TallPillar intersecting polyline triggers `dyn_blocked` once (no thrash);
    //    DoorLeaf does not trigger useless corridor rebuilds.
    let mut dyn_planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    let _ = dyn_planner.plan_step_dt(&st0, [30.0, 0.0, 0.0], 0.05, &world);
    let g_dyn = dyn_planner.air_field_gen();
    let door_only = [DynamicObstacle {
        lo: [9.5, 0.0, -1.5],
        hi: [10.0, 3.0, 1.5],
        kind: DynamicObstacleKind::DoorLeaf,
        pose: None,
        shape: None,
    }];
    let door_world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &door_only,
        pits: &[],
    };
    let _ = dyn_planner.plan_step_dt(&st0, [30.0, 0.0, 0.0], 0.05, &door_world);
    assert_eq!(dyn_planner.air_field_gen(), g_dyn, "DoorLeaf must not trigger corridor rebuild");

    let pillar = [DynamicObstacle {
        lo: [9.0, 0.0, -1.5],
        hi: [11.0, 4.0, 1.5],
        kind: DynamicObstacleKind::TallPillar,
        pose: None,
        shape: None,
    }];
    let pillar_world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &pillar,
        pits: &[],
    };
    let _ = dyn_planner.plan_step_dt(&st0, [30.0, 0.0, 0.0], 0.05, &pillar_world);
    assert_eq!(dyn_planner.air_field_gen(), g_dyn + 1);
    assert_eq!(dyn_planner.last_rebuild_reason(), "dyn_blocked");
    // Re-ticking with the same pillar after detouring around it must NOT thrash.
    let _ = dyn_planner.plan_step_dt(&st0, [30.0, 0.0, 0.0], 0.05, &pillar_world);
    assert_eq!(dyn_planner.air_field_gen(), g_dyn + 1, "detoured corridor must not thrash on TallPillar");
}

#[test]
fn escape_solver_waits_for_1s_ignores_early_triggers_and_forces_post_escape_rebuild() {
    use wf_spatial::physx::{DynamicObstacle, DynamicObstacleKind};

    // Raised 3.0 m perch above a wide y=0 floor (triggers `is_perched_above_floor`),
    // plus a front wall at x = 1.1 m and a closed DoorLeaf at x = 1.0 m.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-12.0, -0.5, -12.0], [12.0, 0.0, 12.0]);
    b.add_static_box([-2.5, 2.7, -2.5], [1.0, 3.0, 2.5]);
    b.add_static_box([1.1, 0.0, -3.0], [1.6, 6.0, 3.0]);
    let geom = b.build();

    let door = [DynamicObstacle {
        lo: [0.85, 3.0, -1.5],
        hi: [1.05, 5.5, 1.5],
        kind: DynamicObstacleKind::DoorLeaf,
        pose: None,
        shape: None,
    }];
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &door,
        pits: &[],
    };

    let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    // Aggressive HUD stall timeout (0.20 s) to prove `HudWaypointStabilizer::stalled` no longer
    // boosts `stuck_s` or triggers early EscapeSolver before 1.0 s!
    planner.hud_waypoint = HudWaypointStabilizer::new(HudWaypointConfig {
        stall_timeout_s: 0.20,
        ..HudWaypointConfig::default()
    });

    let st = AgentState::new_grounded([0.0, 3.0, 0.0]);
    let goal = [10.0, 3.0, 0.0];

    // Tick 0 sets stuck_anchor (stuck_s = 0.0); ticks 1..=19 reach stuck_s = 0.95 s (< 1.0 s)
    // without firing EscapeSolver.
    for tick in 0..20 {
        let plan = planner.plan_step_hud_dt(&st, Some(goal), 0.05, &world);
        assert_ne!(
            plan.candidates.first().map(|c| c.reject_reason.as_str()),
            Some("door_wait"),
            "door_wait intercept must be removed (tick {tick})"
        );
        assert_eq!(
            planner.commitment_remaining_s(),
            0.0,
            "EscapeSolver must NOT fire before 1.0 s (tick {tick})"
        );
        assert!(
            planner.last_arc_probes().is_empty(),
            "EscapeSolver must NOT emit probes before 1.0 s (tick {tick})"
        );
    }

    // Tick 20 reaches stuck_s = 1.00 s -> EscapeSolver MUST fire now!
    let first_escape = planner.plan_step_hud_dt(&st, Some(goal), 0.05, &world);
    assert!(
        planner.commitment_remaining_s() > 0.0 && !planner.last_arc_probes().is_empty(),
        "EscapeSolver must fire at stuck_s >= 1.0 s"
    );
    let first_chosen = first_escape
        .candidates
        .iter()
        .find(|c| c.chosen)
        .map(|c| c.name.clone())
        .unwrap_or_default();
    let gen_at_escape = planner.air_field_gen();

    // Advance through the 0.55 s escape commitment: no premature rebuild while committed,
    // and immediate forced `post_escape` rebuild upon completion!
    let mut completed = false;
    for _ in 0..14 {
        let _ = planner.plan_step_hud_dt(&st, Some(goal), 0.05, &world);
        if planner.commitment_remaining_s() > 0.0 {
            assert_eq!(
                planner.air_field_gen(),
                gen_at_escape,
                "corridor must not rebuild prematurely during active escape commitment"
            );
        } else {
            completed = true;
            break;
        }
    }
    assert!(completed, "escape commitment must complete within 0.60 s");
    assert_eq!(
        planner.air_field_gen(),
        gen_at_escape + 1,
        "completing EscapeSolver must force a corridor rebuild"
    );
    assert_eq!(
        planner.last_rebuild_reason(),
        "post_escape",
        "post-escape corridor rebuild must record exact reason `post_escape`"
    );

    // Stay pinned at the same spot through the 1.5 s post-escape cooldown until EscapeSolver
    // fires a second time -> failed_picks rotation must choose a different candidate.
    let mut second_chosen = None;
    for _ in 0..35 {
        let p = planner.plan_step_hud_dt(&st, Some(goal), 0.05, &world);
        if planner.commitment_remaining_s() > 0.0 && !planner.last_arc_probes().is_empty() {
            second_chosen = p.candidates.iter().find(|c| c.chosen).map(|c| c.name.clone());
            break;
        }
    }
    let second_chosen = second_chosen.expect("EscapeSolver must fire again after 1.5 s post-escape cooldown");
    assert_ne!(
        second_chosen, first_chosen,
        "EscapeSolver failed_picks rotation must not repeat identical candidate ({first_chosen})"
    );
}

#[test]
fn second_floor_sealed_elevator_commits_drop_ledge_instead_of_pingpong() {
    // 2nd-floor balcony (`y = 2.4 m`, x in [-8, +12], z in [-5, +5]) with a sealed elevator wall
    // at `z = +5.0` hiding `goal = [0.0, 3.8, 9.0]`, a `1.1 m` railing along the open drop edge
    // at `x = -8.0`, and a solid 1st-floor deck below at `y = -10.0 m` (`x in [-24, +12]`).
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-24.0, -10.5, -12.0], [16.0, -10.0, 12.0]); // 1st floor
    b.add_static_box([-8.0, 2.0, -5.0], [12.0, 2.4, 5.0]);        // 2nd floor balcony
    b.add_static_box([-8.0, 2.4, 4.8], [12.0, 7.0, 5.4]);         // sealed elevator wall (north)
    b.add_static_box([-8.0, 2.4, -5.4], [12.0, 7.0, -4.8]);       // back wall (south)
    b.add_static_box([11.6, 2.4, -5.0], [12.2, 7.0, 5.0]);        // east wall
    b.add_static_box([-8.1, 2.4, -5.0], [-7.8, 3.5, 5.0]);        // 1.1 m balcony railing (west drop edge)
    let geom = b.build();

    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    planner.mpc_cfg.allow_operator = false;
    let phys = TasPhysics::default();

    let mut st = AgentState::new_grounded([6.0, 2.4, 0.0]);
    let goal = [0.0, 3.8, 9.0];
    let mut min_y = st.pos[1];
    for _ in 0..100 {
        let plan = planner.plan_step_dt(&st, goal, 0.05, &world);
        let res = phys.step_action(&st, plan.action, 0.05, 0.36, planner.profile, &world, false);
        st = res.state;
        min_y = min_y.min(st.pos[1]);
        if st.pos[1] < -4.0 {
            break;
        }
    }
    assert!(
        min_y < -4.0,
        "bot must drop off the 2nd-floor balcony onto the 1st floor when elevator wall is sealed (min_y={min_y:.1})"
    );

    // Conversely, when actively interacting with an elevator console (`interact_stop = Some`),
    // drop-off detour MUST NOT hijack the console stop.
    let mut planner_elev = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    planner_elev.mpc_cfg.interact_stop = Some([4.0, 2.4, 3.5]);
    let st_elev = AgentState::new_grounded([4.0, 2.4, 3.5]);
    for _ in 0..20 {
        let _ = planner_elev.plan_step_dt(&st_elev, [4.0, 2.4, 3.5], 0.05, &world);
    }
    assert!(
        planner_elev
            .last_local_3d_path()
            .and_then(|p| p.pts.last().copied())
            .is_none_or(|end| end[1] > 0.0),
        "active elevator interact_stop must not be hijacked by drop-off detour"
    );
}

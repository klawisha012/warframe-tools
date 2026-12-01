use wf_autopilot::{
    AgentState, HudWaypointConfig, HudWaypointStabilizer, MoveMode, MovementProfile,
    NavigationMode, TasAction, TasPhysics, TasPlanner, TasWorldRef,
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
        clearance: None,
        nav: None,
        dynamics: &[],
        pits: &[],
    };
    let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    planner.nav_mode = NavigationMode::HudWaypointLocal3D;

    let st = AgentState::new_grounded([1.0, 0.0, 0.0]);
    // Tick 1: valid HUD doorway waypoint behind dividing wall
    let plan1 = planner.plan_step_hud_dt(&st, Some([15.0, 0.0, 0.0]), 0.05, &world, &[]);
    assert!(plan1.eval_branches > 0 || !plan1.trajectory.is_empty());
    let local_path = planner
        .last_local_3d_path()
        .expect("HudWaypointLocal3D mode must populate last_local_3d_path without NavMesh");
    assert!(local_path.reached_goal);
    assert!(local_path.pts.iter().any(|p| p[2] > 3.0), "local 3D path must bend toward doorway");

    // Tick 2: HUD waypoint drops out (None) -> stabilizer holds inertia!
    let plan2 = planner.plan_step_hud_dt(&st, None, 0.05, &world, &[]);
    assert!(!plan2.trajectory.is_empty());
    assert!(planner.hud_waypoint.current().is_some(), "stabilizer must hold waypoint during dropout");

    // Landscape topology must STILL use TerrainSkyRouter / SkyRayField even in HudWaypointLocal3D mode!
    let mut ow = LandscapeGeometryBuilder::new();
    ow.add_heightfield([0.0, 0.0, 0.0], 11, 11, 100.0, 100.0, vec![0.0; 121], Vec::new());
    let ow_geom = ow.build();
    let ow_world = TasWorldRef {
        geom: Some(&ow_geom),
        clearance: None,
        nav: None,
        dynamics: &[],
        pits: &[],
    };
    let mut ow_planner = TasPlanner::new(MovementProfile::TitaniaFlight, TasPhysics::default());
    ow_planner.nav_mode = NavigationMode::HudWaypointLocal3D;
    let mut flyer = AgentState::new_grounded([120.0, 22.0, 120.0]);
    flyer.grounded = false;
    flyer.mode = MoveMode::Flight3D;
    let sky_plan = ow_planner.plan_step_dt(&flyer, [820.0, 25.0, 820.0], 0.05, &ow_world, None, &[]);
    assert_eq!(ow_planner.active_topology(), wf_proto::WorldTopology::Landscape);
    assert!(ow_planner.sky_field().is_some());
    assert!(matches!(sky_plan.action, TasAction::FlightThrust3D { .. }));
}

use wf_autopilot::goal_router::{
    predict_intercept_goal, CorridorRebuildEvent, GoalRouteInput, GoalRouter, TelemetrySanitizer,
};
use wf_autopilot::session_hazards::{HazardDetector, HazardTickInput, SessionHazardKind};
use wf_spatial::d3;
use wf_spatial::landscape::LandscapeGeometryBuilder;
use wf_spatial::navmesh::{
    funnel_portal_corridor, price_parkour_link, IndoorNavMesh, LinkCostFn, NavMeshBakeConfig,
    NavMeshQueryBackend, ParkourLinkSpec, StraightPathStep,
};
use wf_spatial::physx::{DynamicObstacle, DynamicObstacleKind};
use wf_spatial::reachability::ReachabilityTable;

fn tick_input(
    now_s: f32,
    pos: [f32; 3],
    vel: [f32; 3],
    grounded: bool,
    expected_vy: f32,
) -> HazardTickInput<'static> {
    HazardTickInput {
        now_s,
        dt_s: 0.05,
        pos,
        vel,
        grounded,
        expected_vy,
        desired_dir_xz: [1.0, 0.0],
        suppress_teleport: false,
        dynamics: &[],
    }
}

#[test]
fn updraft_detector_stamps_without_upper_vy_cap_after_two_ticks_and_detours_navmesh() {
    // Verify high-velocity Orokin/Europa updrafts (+25, +59.6, +97 m/s) stamp on tick 2,
    // while 1-tick glitches and commanded BulletJumps do not stamp.
    let mut det = HazardDetector::new();

    // Commanded BulletJump: vy = +14.0 matches expected_vy = +14.0 -> must NOT stamp.
    for i in 0..4 {
        let stamped = det.update(&tick_input(i as f32 * 0.05, [2.0, 1.5, 0.0], [0.0, 14.0, 0.0], false, 14.0));
        assert!(stamped.is_empty(), "commanded jump must not trigger updraft");
    }

    // Single-tick vy=+59.6 glitch followed by normal fall -> must NOT stamp.
    assert!(det.update(&tick_input(0.25, [10.0, 1.0, 0.0], [0.0, 59.6, 0.0], false, 0.0)).is_empty());
    assert!(det.update(&tick_input(0.30, [10.0, 1.0, 0.0], [0.0, -2.0, 0.0], false, -2.0)).is_empty());
    assert!(det.active_hazards(0.30).is_empty());

    // Sustained 2-tick updraft at vy=+59.6 m/s -> stamps UpdraftCylinder with r=3.5, y in [pos.y-6, pos.y+24].
    assert!(det.update(&tick_input(0.35, [10.0, 1.0, 0.0], [0.0, 59.6, 0.0], false, 0.0)).is_empty());
    let stamped_59 = det.update(&tick_input(0.40, [10.0, 4.0, 0.0], [0.0, 59.6, 0.0], false, -1.0));
    assert_eq!(stamped_59.len(), 1, "must stamp on 2nd consecutive updraft tick");
    let h = stamped_59[0];
    assert_eq!(h.kind, SessionHazardKind::UpdraftCylinder);
    assert!((h.radius_m - 3.5).abs() < 1e-4);
    assert!((h.lo[1] - (4.0 - 6.0)).abs() < 1e-4);
    assert!((h.hi[1] - (4.0 + 24.0)).abs() < 1e-4);
    assert_eq!(h.expires_at_s, None, "updraft hazard must persist for session");
    assert!(det.contains_updraft([10.0, 2.0, 0.0], 999.0).is_some());

    // Deduplication: 3rd tick inside same shaft must NOT create a second hazard.
    let dup = det.update(&tick_input(0.45, [10.5, 7.0, 0.2], [0.0, 59.6, 0.0], false, -2.0));
    assert!(dup.is_empty(), "same updraft column must deduplicate");
    assert_eq!(det.active_hazards(0.45).len(), 1);

    // Extreme +97 m/s updraft in another room must also stamp (zero upper vy cap!).
    assert!(det.update(&tick_input(1.00, [30.0, 2.0, 0.0], [0.0, 97.0, 0.0], false, 0.0)).is_empty());
    let stamped_97 = det.update(&tick_input(1.05, [30.0, 6.8, 0.0], [0.0, 97.0, 0.0], false, -1.0));
    assert_eq!(stamped_97.len(), 1, "vy=+97 m/s updraft must stamp without upper cap");
    assert_eq!(stamped_97[0].kind, SessionHazardKind::UpdraftCylinder);

    // Moderate +25 m/s updraft in a third location also stamps.
    assert!(det.update(&tick_input(2.00, [50.0, 0.5, 0.0], [0.0, 25.0, 0.0], false, 0.0)).is_empty());
    let stamped_25 = det.update(&tick_input(2.05, [50.0, 1.7, 0.0], [0.0, 25.0, 0.0], false, -1.0));
    assert_eq!(stamped_25.len(), 1, "vy=+25 m/s updraft must stamp");

    // Verify real IndoorNavMesh detours around a stamped UpdraftCylinder via DynamicCostBox.
    // Open hall x in [-2, 22], z in [-12, 12], straight path from [1,0,0] to [19,0,0] crosses [10,0,0].
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -12.0], [22.0, 0.0, 12.0]);
    let geom = b.build();
    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach)
        .expect("navmesh must bake");

    let boxes = det.to_dynamic_cost_boxes(3.0);
    assert_eq!(boxes.len(), 3);
    assert_eq!(det.to_hazard_aabbs(3.0).len(), 3);

    let corridor = nav
        .find_portal_corridor_priced([1.0, 0.0, 0.0], [19.0, 0.0, 0.0], reach, price_parkour_link, &boxes)
        .expect("detour corridor must succeed");
    assert!(corridor.reached_goal);
    let (pts, _, _) = funnel_portal_corridor(&corridor, &geom, &[], &|uid| nav.link_meta(uid));
    assert!(
        !det.intersects_corridor(&pts, 3.0),
        "detour corridor must not intersect stamped updraft at [10,0,0], got pts={pts:?}"
    );
    let max_detour_z = pts.iter().map(|p| p[2].abs()).fold(0.0f32, f32::max);
    assert!(
        max_detour_z >= 4.0,
        "route must swing laterally around r=3.5m updraft at [10,0,0], got pts={pts:?}"
    );
}

#[test]
fn respawn_pit_detector_stamps_persistent_aabb_on_fall_teleport_only() {
    let mut det = HazardDetector::new();

    // Normal grounded walk + jump teleport (grounded prior tick) must NOT stamp a pit.
    assert!(det.update(&tick_input(0.05, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], true, 0.0)).is_empty());
    assert!(det.update(&tick_input(0.10, [25.0, 0.0, 0.0], [0.0, 0.0, 0.0], true, 0.0)).is_empty());
    assert!(det.to_pit_aabbs().is_empty());

    // Falling (!grounded, vy = -11.5 < -4.0) at pit_pos=[14, -8, 4], then single-tick teleport
    // back to safe ledge [0, 0, 0] (displacement = 16.6 m > 15 m) with spurious huge vy=+160 from diff.
    let pit_pos = [14.0, -8.0, 4.0];
    assert!(det.update(&tick_input(0.50, pit_pos, [0.0, -11.5, 0.0], false, -11.5)).is_empty());
    let stamped = det.update(&tick_input(0.55, [0.0, 0.0, 0.0], [-280.0, 160.0, -80.0], false, 0.0));
    assert_eq!(stamped.len(), 1, "fall-teleport must stamp exactly one RespawnPit");
    assert_eq!(stamped[0].kind, SessionHazardKind::RespawnPit);
    assert_eq!(stamped[0].center, pit_pos);
    assert_eq!(stamped[0].expires_at_s, None, "RespawnPit must persist for session");
    assert_eq!(det.to_pit_aabbs().len(), 1);
    assert!(det.to_hazard_aabbs(100.0).is_empty(), "pit belongs in to_pit_aabbs, not AREA_HAZARD");
    assert_eq!(det.to_dynamic_cost_boxes(100.0).len(), 1);

    // Ensure spurious upward velocity on the teleport tick did NOT poison updraft streak.
    assert!(det.update(&tick_input(0.60, [0.0, 1.0, 0.0], [0.0, 30.0, 0.0], false, 0.0)).is_empty());

    // Deliberate teleport (suppress_teleport = true, e.g. Operator transference) must NOT stamp pit.
    assert!(det.update(&tick_input(1.00, [40.0, -10.0, 0.0], [0.0, -12.0, 0.0], false, -12.0)).is_empty());
    let suppressed = det.update(&HazardTickInput {
        now_s: 1.05,
        dt_s: 0.05,
        pos: [10.0, 0.0, 0.0],
        vel: [0.0, 0.0, 0.0],
        grounded: true,
        expected_vy: 0.0,
        desired_dir_xz: [1.0, 0.0],
        suppress_teleport: true,
        dynamics: &[],
    });
    assert!(suppressed.is_empty(), "suppress_teleport must skip pit stamping");
    assert_eq!(det.to_pit_aabbs().len(), 1);
}

#[test]
fn stuck_door_leaf_stamps_locked_door_after_1_2s_expires_and_clears_on_console_unlock() {
    let mut det = HazardDetector::new();

    let door_at = |x: f32, z: f32| DynamicObstacle {
        lo: [x - 0.25, 0.0, z - 1.2],
        hi: [x + 0.25, 2.8, z + 1.2],
        kind: DynamicObstacleKind::DoorLeaf,
        pose: None,
        shape: None,
    };

    // Case 1: Sliding door opens (> 0.30 m displacement) before 1.2 s -> must NOT stamp LockedDoor.
    for i in 0..30 {
        let now_s = (i + 1) as f32 * 0.05;
        let slide_z = if i >= 12 { 0.80 } else { 0.0 };
        let dyn_obs = [door_at(10.0, slide_z)];
        let stamped = det.update(&HazardTickInput {
            now_s,
            dt_s: 0.05,
            pos: [8.6, 0.0, 0.0], // 1.15 m from door surface (< 1.8 m)
            vel: [0.0; 3],
            grounded: true,
            expected_vy: 0.0,
            desired_dir_xz: [1.0, 0.0],
            suppress_teleport: false,
            dynamics: &dyn_obs,
        });
        assert!(stamped.is_empty(), "opening door must not stamp LockedDoor at tick {i}");
    }

    // Case 2: Stuck-closed door (< 1.8 m along desired_dir_xz) stays still (<= 0.30 m) for 1.2 s.
    let closed_door = [door_at(20.0, 0.0)];
    let mut stamped_at = None;
    for i in 0..30 {
        let now_s = 5.0 + (i + 1) as f32 * 0.05;
        let stamped = det.update(&HazardTickInput {
            now_s,
            dt_s: 0.05,
            pos: [18.6, 0.0, 0.0], // 1.15 m from door surface along +X
            vel: [0.0; 3],
            grounded: true,
            expected_vy: 0.0,
            desired_dir_xz: [1.0, 0.0],
            suppress_teleport: false,
            dynamics: &closed_door,
        });
        if !stamped.is_empty() {
            stamped_at = Some((now_s, stamped[0]));
            break;
        }
    }
    let (t_stamp, h) = stamped_at.expect("stuck closed door must stamp LockedDoor after 1.2 s");
    assert_eq!(h.kind, SessionHazardKind::LockedDoor);
    assert!((t_stamp - 6.2).abs() <= 0.06, "must stamp around 1.2 s elapsed, got t={t_stamp}");
    let exp = h.expires_at_s.expect("LockedDoor must expire");
    assert!((exp - (t_stamp + 10.0)).abs() < 1e-3, "expiry must be now_s + 10.0");

    // Corridor passing through x=20 intersects LockedDoor while active, stops intersecting after expiry.
    let corridor = [[16.0, 0.0, 0.0], [24.0, 0.0, 0.0]];
    assert!(det.intersects_corridor(&corridor, t_stamp + 1.0));
    assert!(!det.intersects_corridor(&corridor, exp + 0.1));

    // Also add a persistent updraft, then call clear_door_hazards():
    // LockedDoor disappears immediately while persistent UpdraftCylinder remains intact.
    det.stamp_hazard(
        SessionHazardKind::UpdraftCylinder,
        [0.0, -6.0, 0.0],
        [7.0, 24.0, 7.0],
        [3.5, 0.0, 3.5],
        3.5,
        None,
    );
    det.clear_door_hazards();
    assert!(!det.intersects_corridor(&corridor, t_stamp + 1.0));
    let active = det.active_hazards(t_stamp + 1.0);
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].kind, SessionHazardKind::UpdraftCylinder);
}

/// Dual-doorway test room: floor x in [-2, 32], z in [-12, 12], dividing wall at x in [14.5, 15.5]
/// with symmetric 3 m doorways at South (z = -6) and North (z = +6).
fn build_dual_doorway_room() -> (wf_spatial::physx::Geometry, IndoorNavMesh) {
    let mut b = LandscapeGeometryBuilder::new();
    // Floor + 9.5 m tall indoor ceiling slab (so routing must pass through the doorways).
    b.add_static_box([-2.0, -0.5, -12.0], [32.0, 0.0, 12.0]);
    b.add_static_box([-2.0, 9.5, -12.0], [32.0, 10.0, 12.0]);
    // Dividing wall segments at x in [14.5, 15.5]:
    // south outer [-12, -7.5], middle [-4.5, +4.5], north outer [+7.5, +12]
    b.add_static_box([14.5, 0.0, -12.0], [15.5, 9.5, -7.5]);
    b.add_static_box([14.5, 0.0, -4.5], [15.5, 9.5, 4.5]);
    b.add_static_box([14.5, 0.0, 7.5], [15.5, 9.5, 12.0]);
    let geom = b.build();
    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach)
        .expect("dual-doorway navmesh must bake");
    (geom, nav)
}

#[test]
fn goal_router_uses_hud_waypoint_as_doorway_branch_bias_and_ignores_180m_ping_pong() {
    let (geom, nav) = build_dual_doorway_room();
    let reach = ReachabilityTable::default_calibrated();
    let hazards = HazardDetector::new();

    let start = [1.0, 0.0, 0.0];
    let mission_goal = [29.0, 0.0, 0.0];
    let north_door = [15.0, 0.0, 6.0];
    let south_door = [15.0, 0.0, -6.0];

    // Bias North door -> full-mission path to mission_goal passes through z > +4 around x=15.
    let mut router_n = GoalRouter::new();
    let u_n = router_n.update(&GoalRouteInput {
        pos: start,
        mission_goal,
        hud_waypoint: Some(north_door),
        now_s: 0.0,
        geom: Some(&geom),
        navmesh: Some(&nav),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert_eq!(u_n.rebuilt, Some(CorridorRebuildEvent::Initial));
    assert!(!u_n.using_hud_fallback);
    assert!(u_n.path.reached_goal && !u_n.path.partial);
    assert!(
        d3(*u_n.path.pts.last().unwrap(), mission_goal) < 1.5,
        "full-mission corridor must reach mission_goal directly without PortalPassthrough"
    );
    let max_z_n = u_n.path.pts.iter().map(|p| p[2]).fold(f32::NEG_INFINITY, f32::max);
    assert!(max_z_n > 4.0, "HUD waypoint at north door must bias route through north branch: {:?}", u_n.path.pts);

    // Bias South door -> full-mission path passes through z < -4 around x=15.
    let mut router_s = GoalRouter::new();
    let u_s = router_s.update(&GoalRouteInput {
        pos: start,
        mission_goal,
        hud_waypoint: Some(south_door),
        now_s: 0.0,
        geom: Some(&geom),
        navmesh: Some(&nav),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert_eq!(u_s.rebuilt, Some(CorridorRebuildEvent::Initial));
    let min_z_s = u_s.path.pts.iter().map(|p| p[2]).fold(f32::INFINITY, f32::min);
    assert!(min_z_s < -4.0, "HUD waypoint at south door must bias route through south branch: {:?}", u_s.path.pts);

    // 180 m HUD waypoint ping-pong + HUD dropouts (`None`) while advancing along active corridor:
    // MUST cause ZERO rebuilds and ZERO repeated `Initial` wipes!
    for tick in 1..=60 {
        let hud = match tick % 3 {
            0 => None,
            1 => Some([-165.0, 0.0, 60.0]), // 180 m backward glitch
            _ => Some([210.0, 0.0, -40.0]), // 180 m forward glitch
        };
        let t = tick as f32 * 0.05;
        let prog_x = 1.0 + (tick as f32) * 0.12; // moving smoothly along north approach
        let prog_z = (prog_x - 1.0) / 14.0 * 6.0;
        let upd = router_n.update(&GoalRouteInput {
            pos: [prog_x, 0.0, prog_z],
            mission_goal,
            hud_waypoint: hud,
            now_s: t,
            geom: Some(&geom),
            navmesh: Some(&nav),
            dynamics: &[],
            pits: &[],
            hazards: &hazards,
            reach,
            allow_flight_los: false,
        });
        assert_eq!(
            upd.rebuilt, None,
            "180m HUD ping-pong / dropout at tick {tick} must NOT trigger rebuild"
        );
    }
    let counts = router_n.event_counts();
    assert_eq!(counts.initial, 1, "must have exactly 1 Initial build and zero repeated Initial wipes");
    assert_eq!(counts.total(), 1, "zero runtime rebuilds during 180m HUD ping-pong");
}

#[test]
fn goal_router_rebuilds_strictly_on_three_events_and_detours_stamped_updraft() {
    let (geom, nav) = build_dual_doorway_room();
    let reach = ReachabilityTable::default_calibrated();
    let mut hazards = HazardDetector::new();
    let mut router = GoalRouter::new();

    let mission_goal = [29.0, 0.0, 0.0];
    let north_door = [15.0, 0.0, 6.0];

    // 1. Initial route through North door.
    let u0 = router.update(&GoalRouteInput {
        pos: [1.0, 0.0, 0.0],
        mission_goal,
        hud_waypoint: Some(north_door),
        now_s: 0.0,
        geom: Some(&geom),
        navmesh: Some(&nav),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert_eq!(u0.rebuilt, Some(CorridorRebuildEvent::Initial));
    assert!(u0.path.pts.iter().any(|p| p[2] > 4.0));

    // 2. Stamp vy=+59.6 m/s updraft right inside the North doorway -> triggers HazardIntersected
    //    and immediately detours through the South doorway!
    hazards.update(&tick_input(0.50, [15.0, 1.0, 6.0], [0.0, 59.6, 0.0], false, 0.0));
    hazards.update(&tick_input(0.55, [15.0, 4.0, 6.0], [0.0, 59.6, 0.0], false, -1.0));
    let u_haz = router.update(&GoalRouteInput {
        pos: [2.0, 0.0, 0.4],
        mission_goal,
        hud_waypoint: Some(north_door), // even if HUD still points at blocked north door!
        now_s: 0.55,
        geom: Some(&geom),
        navmesh: Some(&nav),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert_eq!(u_haz.rebuilt, Some(CorridorRebuildEvent::HazardIntersected));
    assert!(
        !hazards.intersects_corridor(&u_haz.path.pts, 0.55),
        "rebuilt corridor must detour around stamped updraft: {:?}",
        u_haz.path.pts
    );
    let min_z = u_haz.path.pts.iter().map(|p| p[2]).fold(f32::INFINITY, f32::min);
    assert!(min_z < -4.0, "detour must switch to south doorway: {:?}", u_haz.path.pts);

    // Next tick with same hazard active must NOT re-trigger HazardIntersected.
    let u_steady = router.update(&GoalRouteInput {
        pos: [2.5, 0.0, -0.5],
        mission_goal,
        hud_waypoint: Some(north_door),
        now_s: 0.60,
        geom: Some(&geom),
        navmesh: Some(&nav),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert_eq!(u_steady.rebuilt, None);

    // 3. OffCorridor: within <= 10 m XZ and <= 4 m Y -> NO rebuild; > 10 m XZ or > 4 m Y -> OffCorridor.
    let u_in_tol = router.update(&GoalRouteInput {
        pos: [2.5, 3.5, -0.5], // dy = 3.5 <= 4.0
        mission_goal,
        hud_waypoint: None,
        now_s: 0.65,
        geom: Some(&geom),
        navmesh: Some(&nav),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert_eq!(u_in_tol.rebuilt, None, "dy=3.5m <= 4.0m must not trigger OffCorridor");

    let u_off_y = router.update(&GoalRouteInput {
        pos: [2.5, 4.6, -0.5], // dy = 4.6 > 4.0
        mission_goal,
        hud_waypoint: None,
        now_s: 0.70,
        geom: Some(&geom),
        navmesh: Some(&nav),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert_eq!(u_off_y.rebuilt, Some(CorridorRebuildEvent::OffCorridor));

    // Land back at floor y=0 (on-corridor) then deviate > 10 m XZ.
    let u_reanchor = router.update(&GoalRouteInput {
        pos: [2.5, 0.0, -0.5],
        mission_goal,
        hud_waypoint: None,
        now_s: 0.75,
        geom: Some(&geom),
        navmesh: Some(&nav),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert_eq!(u_reanchor.rebuilt, None);
    let u_off_xz = router.update(&GoalRouteInput {
        pos: [2.5, 0.0, 11.0], // > 10 m lateral deviation from south route
        mission_goal,
        hud_waypoint: None,
        now_s: 0.80,
        geom: Some(&geom),
        navmesh: Some(&nav),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert_eq!(u_off_xz.rebuilt, Some(CorridorRebuildEvent::OffCorridor));

    // 4. GoalChanged: moving goal by > 10 m onto the active corridor does NOT rebuild,
    //    while moving goal by > 10 m off the corridor triggers GoalChanged.
    let on_corridor_goal = [15.0, 0.0, -6.0]; // > 10 m from [29,0,0], right on south route!
    let u_on_corridor = router.update(&GoalRouteInput {
        pos: [2.5, 0.0, 11.0],
        mission_goal: on_corridor_goal,
        hud_waypoint: None,
        now_s: 0.85,
        geom: Some(&geom),
        navmesh: Some(&nav),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert_eq!(
        u_on_corridor.rebuilt, None,
        "goal > 10m away but lying on active corridor must not trigger GoalChanged"
    );

    let off_corridor_goal = [28.0, 0.0, 10.5]; // > 10 m from [29,0,0] AND off south corridor
    let u_goal_changed = router.update(&GoalRouteInput {
        pos: [2.5, 0.0, 11.0],
        mission_goal: off_corridor_goal,
        hud_waypoint: None,
        now_s: 0.90,
        geom: Some(&geom),
        navmesh: Some(&nav),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert_eq!(u_goal_changed.rebuilt, Some(CorridorRebuildEvent::GoalChanged));

    let c = router.event_counts();
    assert_eq!(c.initial, 1);
    assert_eq!(c.hazard_intersected, 1);
    assert_eq!(c.off_corridor, 2);
    assert_eq!(c.goal_changed, 1);
}

#[test]
fn goal_router_uses_hud_fallback_only_while_unbaked_or_disconnected() {
    struct UnbakedOrPartialBackend {
        has_tile: bool,
        full_goal_connected: bool,
    }

    impl NavMeshQueryBackend for UnbakedOrPartialBackend {
        fn has_tile_at(&self, _pos: [f32; 3]) -> bool {
            self.has_tile
        }

        fn find_straight_path(
            &self,
            start: [f32; 3],
            goal: [f32; 3],
            _link_cost: LinkCostFn<'_>,
        ) -> Option<(Vec<StraightPathStep>, bool)> {
            let is_far_mission_goal = d3(start, goal) > 50.0;
            if is_far_mission_goal && !self.full_goal_connected {
                return Some((
                    vec![
                        StraightPathStep { pos: start, is_offmesh_link: false, link_user_id: 0 },
                        StraightPathStep { pos: [start[0] + 5.0, start[1], start[2]], is_offmesh_link: false, link_user_id: 0 },
                    ],
                    false,
                ));
            }
            Some((
                vec![
                    StraightPathStep { pos: start, is_offmesh_link: false, link_user_id: 0 },
                    StraightPathStep { pos: goal, is_offmesh_link: false, link_user_id: 0 },
                ],
                true,
            ))
        }

        fn mark_box_area(&mut self, _lo: [f32; 3], _hi: [f32; 3], _area: u8) {}
        fn link_meta(&self, _user_id: u32) -> Option<ParkourLinkSpec> {
            None
        }
    }

    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-5.0, -0.5, -5.0], [110.0, 0.0, 5.0]);
    let geom = b.build();
    let reach = ReachabilityTable::default_calibrated();
    let hazards = HazardDetector::new();
    let mut router = GoalRouter::new();

    let mission_goal = [100.0, 0.0, 0.0];
    let hud_wp = [15.0, 0.0, 0.0];

    // 1. Tile not yet baked -> falls back to temporary hud_waypoint.
    let unbaked = UnbakedOrPartialBackend { has_tile: false, full_goal_connected: false };
    let u1 = router.update(&GoalRouteInput {
        pos: [0.0, 0.0, 0.0],
        mission_goal,
        hud_waypoint: Some(hud_wp),
        now_s: 0.0,
        geom: Some(&geom),
        navmesh: Some(&unbaked),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert_eq!(u1.rebuilt, Some(CorridorRebuildEvent::Initial));
    assert!(u1.using_hud_fallback, "unbaked tile must use temporary HUD fallback");
    assert!(d3(u1.target, hud_wp) < 1.0);

    // 2. Tiles finish baking and connect full mission_goal -> upgrades directly to mission_goal!
    let baked = UnbakedOrPartialBackend { has_tile: true, full_goal_connected: true };
    let u2 = router.update(&GoalRouteInput {
        pos: [1.0, 0.0, 0.0],
        mission_goal,
        hud_waypoint: Some(hud_wp),
        now_s: 0.05,
        geom: Some(&geom),
        navmesh: Some(&baked),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert_eq!(u2.rebuilt, Some(CorridorRebuildEvent::GoalChanged));
    assert!(!u2.using_hud_fallback, "once baked and connected, must route directly to mission_goal");
    assert!(d3(u2.target, mission_goal) < 1.0);

    // 3. Disconnected full-mission graph with baked start tile also falls back to HUD waypoint.
    let mut router_disc = GoalRouter::new();
    let disconnected = UnbakedOrPartialBackend { has_tile: true, full_goal_connected: false };
    let u3 = router_disc.update(&GoalRouteInput {
        pos: [0.0, 0.0, 0.0],
        mission_goal,
        hud_waypoint: Some(hud_wp),
        now_s: 0.0,
        geom: Some(&geom),
        navmesh: Some(&disconnected),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert!(u3.using_hud_fallback, "disconnected full-mission route must fall back to HUD waypoint");
    assert!(d3(u3.target, hud_wp) < 1.0);
}

#[test]
fn telemetry_sanitizer_live_clearance_measures_pos_only_without_floor_ceiling_or_horizon_bias() {
    // 6 m wide hallway along X: walls at z = -3.0 and z = +3.0, floor at y = 0.0,
    // low ceiling at y = 2.2, and a dead-end wall 14 m ahead (on the lookahead horizon).
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -4.0], [16.0, 0.0, 4.0]); // floor
    b.add_static_box([-2.0, 2.2, -4.0], [16.0, 2.6, 4.0]);  // low ceiling (must NOT mask wall clr)
    b.add_static_box([-2.0, 0.0, -4.0], [16.0, 2.6, -3.0]); // south wall at z = -3.0
    b.add_static_box([-2.0, 0.0, 3.0], [16.0, 2.6, 4.0]);   // north wall at z = +3.0
    b.add_static_box([14.0, 0.0, -4.0], [15.0, 2.6, 4.0]);  // far wall at x = 14.0
    let geom = b.build();

    // Centered at z=0 -> true torso-height Wall Clearance is 3.0 m (NOT 1.05 m floor or 1.15 m ceiling).
    let clr_center = TelemetrySanitizer::live_clearance([0.0, 0.0, 0.0], Some(&geom));
    assert!(
        (clr_center - 3.0).abs() < 0.08,
        "center of 6 m hallway must report ~3.0 m Wall Clearance, got {clr_center}"
    );

    // Close to south wall at z = -2.65 -> true Wall Clearance is 0.35 m (Close Block).
    let clr_tight = TelemetrySanitizer::live_clearance([0.0, 0.0, -2.65], Some(&geom));
    assert!(
        (clr_tight - 0.35).abs() < 0.05,
        "0.35 m from wall must report ~0.35 m Wall Clearance, got {clr_tight}"
    );

    // Horizon isolation: standing at x=0 with wall at x=14 vs open hallway gives identical clearance at pos.
    let mut open_b = LandscapeGeometryBuilder::new();
    open_b.add_static_box([-2.0, -0.5, -4.0], [20.0, 0.0, 4.0]);
    open_b.add_static_box([-2.0, 0.0, -4.0], [20.0, 2.6, -3.0]);
    open_b.add_static_box([-2.0, 0.0, 3.0], [20.0, 2.6, 4.0]);
    let open_geom = open_b.build();
    let clr_open = TelemetrySanitizer::live_clearance([0.0, 0.0, 0.0], Some(&open_geom));
    assert!(
        (clr_center - clr_open).abs() < 1e-3,
        "horizon wall 14 m ahead must never contaminate live_clearance at pos ({clr_center} vs {clr_open})"
    );
}

#[test]
fn telemetry_sanitizer_goal_angle_deg_is_signed_and_accurate() {
    // Warframe convention: cam_fwd = +Z ([0, 1]), right = +X ([1, 0]).
    assert!((TelemetrySanitizer::goal_angle_deg([0.0, 1.0], [0.0, 1.0]) - 0.0).abs() < 1e-3);
    assert!((TelemetrySanitizer::goal_angle_deg([0.0, 1.0], [1.0, 0.0]) - 90.0).abs() < 1e-3);
    assert!((TelemetrySanitizer::goal_angle_deg([0.0, 1.0], [-1.0, 0.0]) - (-90.0)).abs() < 1e-3);
    assert!((TelemetrySanitizer::goal_angle_deg([0.0, 1.0], [1.0, 1.0]) - 45.0).abs() < 1e-3);
    assert!((TelemetrySanitizer::goal_angle_deg([0.0, 1.0], [-1.0, 1.0]) - (-45.0)).abs() < 1e-3);
    let back = TelemetrySanitizer::goal_angle_deg([0.0, 1.0], [0.0, -1.0]);
    assert!(back.abs() <= 180.0 && (back.abs() - 180.0).abs() < 1e-3);
    assert_eq!(TelemetrySanitizer::goal_angle_deg([0.0, 0.0], [1.0, 0.0]), 0.0);
}

#[test]
fn telemetry_sanitizer_cam_accel_filters_dt_spikes_scripted_anims_and_pi_wrap() {
    let mut san = TelemetrySanitizer::new();

    // Baseline tick -> (0, 0).
    assert_eq!(san.sample_cam_accel(0.0, 0.0, 0.05, false), (0.0, 0.0));

    // Constant angular rate: +0.5 rad per 0.05 s = 10.0 rad/s.
    // First velocity sample after baseline has accel = 0 (no synthetic v/dt spike).
    let (v1, a1) = san.sample_cam_accel(0.5, 0.0, 0.05, false);
    assert!((v1 - 10.0).abs() < 0.05, "expected ~10 rad/s, got {v1}");
    assert_eq!(a1, 0.0);

    // Steady rate: v = 10 rad/s, accel ~ 0.
    let (v2, a2) = san.sample_cam_accel(1.0, 0.0, 0.05, false);
    assert!((v2 - 10.0).abs() < 0.05);
    assert!(a2 < 0.05, "constant rate must report ~0 accel, got {a2}");

    // Smooth acceleration: +0.6 rad in 0.05 s -> v = 12.0 rad/s -> accel = (12 - 10)/0.05 = 40 rad/s^2.
    let (v3, a3) = san.sample_cam_accel(1.6, 0.0, 0.05, false);
    assert!((v3 - 12.0).abs() < 0.05);
    assert!((a3 - 40.0).abs() < 0.5, "expected ~40 rad/s^2, got {a3}");

    // Attach gap (dt = 0.25 s > 0.08 s) with huge yaw jump -> rejected (0, 0), AND next valid tick has no accel spike!
    assert_eq!(san.sample_cam_accel(3.0, 0.2, 0.25, false), (0.0, 0.0));
    let (v_after_gap, a_after_gap) = san.sample_cam_accel(3.1, 0.2, 0.05, false);
    assert!((v_after_gap - 2.0).abs() < 0.1, "expected ~2 rad/s after gap, got {v_after_gap}");
    assert_eq!(a_after_gap, 0.0, "first valid tick after attach gap must not emit accel spike");

    // Duplicate/sub-2ms poll (dt = 0.0005 s < 0.002 s) -> rejected (0, 0), no 400+ rad/s^2 spike!
    assert_eq!(san.sample_cam_accel(3.14, 0.2, 0.0005, false), (0.0, 0.0));

    // Scripted animation ([X] / transference) resets baseline cleanly.
    assert_eq!(san.sample_cam_accel(-2.5, 0.5, 0.05, true), (0.0, 0.0));
    assert_eq!(san.sample_cam_accel(3.10, 0.0, 0.05, false), (0.0, 0.0));

    // Wrap across +PI -> -PI: delta = +0.10 rad in 0.05 s -> v = 2.0 rad/s, NOT 2*PI/0.05!
    let next_yaw = 3.10 + 0.10 - std::f32::consts::TAU;
    let (v_wrap, a_wrap) = san.sample_cam_accel(next_yaw, 0.0, 0.05, false);
    assert!((v_wrap - 2.0).abs() < 0.1, "PI wrap must give ~2 rad/s, got {v_wrap}");
    assert_eq!(a_wrap, 0.0);
}

#[test]
fn locked_door_triggers_hazard_intersected_detour_and_180m_initial_hud_glitch_is_rejected() {
    let (geom, nav) = build_dual_doorway_room();
    let reach = ReachabilityTable::default_calibrated();
    let mut hazards = HazardDetector::new();

    let mission_goal = [29.0, 0.0, 0.0];
    let north_door = [15.0, 0.0, 6.0];

    // 1. Even on Initial build, a 180 m glitched HUD waypoint is ignored cleanly.
    let mut glitch_router = GoalRouter::new();
    let u_glitch = glitch_router.update(&GoalRouteInput {
        pos: [1.0, 0.0, 0.0],
        mission_goal,
        hud_waypoint: Some([-179.0, 0.0, 40.0]),
        now_s: 0.0,
        geom: Some(&geom),
        navmesh: Some(&nav),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert_eq!(u_glitch.rebuilt, Some(CorridorRebuildEvent::Initial));
    assert!(!u_glitch.using_hud_fallback);
    assert!(!u_glitch.biased_by_hud, "180m HUD glitch must not bias route");
    assert!(d3(*u_glitch.path.pts.last().unwrap(), mission_goal) < 1.5);

    // 2. Active route through North door; stuck-closed DoorLeaf in North door stamps after 1.2 s,
    //    triggers HazardIntersected, and GoalRouter immediately detours via South door.
    let mut router = GoalRouter::new();
    let u0 = router.update(&GoalRouteInput {
        pos: [1.0, 0.0, 0.0],
        mission_goal,
        hud_waypoint: Some(north_door),
        now_s: 0.0,
        geom: Some(&geom),
        navmesh: Some(&nav),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert!(u0.path.pts.iter().any(|p| p[2] > 4.0), "initial route should use north door");

    let stuck_north_leaf = [DynamicObstacle {
        lo: [14.75, 0.0, 4.6],
        hi: [15.25, 3.0, 7.4],
        kind: DynamicObstacleKind::DoorLeaf,
        pose: None,
        shape: None,
    }];
    let mut t = 0.0f32;
    for _ in 0..24 {
        t += 0.05;
        hazards.update(&HazardTickInput {
            now_s: t,
            dt_s: 0.05,
            pos: [13.5, 0.0, 6.0], // 1.25 m from closed north DoorLeaf
            vel: [0.0; 3],
            grounded: true,
            expected_vy: 0.0,
            desired_dir_xz: [1.0, 0.0],
            suppress_teleport: false,
            dynamics: &stuck_north_leaf,
        });
    }
    assert!(hazards.intersects_corridor(&u0.path.pts, t));

    let u_detour = router.update(&GoalRouteInput {
        pos: [13.5, 0.0, 6.0],
        mission_goal,
        hud_waypoint: Some(north_door),
        now_s: t,
        geom: Some(&geom),
        navmesh: Some(&nav),
        dynamics: &stuck_north_leaf,
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert_eq!(u_detour.rebuilt, Some(CorridorRebuildEvent::HazardIntersected));
    assert!(
        !hazards.intersects_corridor(&u_detour.path.pts, t),
        "detour must avoid LockedDoor: {:?}",
        u_detour.path.pts
    );
    assert!(
        u_detour.path.pts.iter().any(|p| p[2] < -4.0),
        "detour must route through south door: {:?}",
        u_detour.path.pts
    );

    // Console unlock clears LockedDoor so a fresh route can use the north doorway again.
    hazards.clear_door_hazards();
    router.reset();
    let u_unlocked = router.update(&GoalRouteInput {
        pos: [1.0, 0.0, 0.0],
        mission_goal,
        hud_waypoint: Some(north_door),
        now_s: t + 0.05,
        geom: Some(&geom),
        navmesh: Some(&nav),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert!(u_unlocked.path.pts.iter().any(|p| p[2] > 4.0));
}

#[test]
fn goal_router_scales_goal_changed_deadband_for_far_moving_capture_target() {
    struct StraightMockBackend;
    impl NavMeshQueryBackend for StraightMockBackend {
        fn has_tile_at(&self, _pos: [f32; 3]) -> bool {
            true
        }
        fn find_straight_path(
            &self,
            start: [f32; 3],
            goal: [f32; 3],
            _link_cost: LinkCostFn<'_>,
        ) -> Option<(Vec<StraightPathStep>, bool)> {
            Some((
                vec![
                    StraightPathStep { pos: start, is_offmesh_link: false, link_user_id: 0 },
                    StraightPathStep { pos: goal, is_offmesh_link: false, link_user_id: 0 },
                ],
                true,
            ))
        }
        fn mark_box_area(&mut self, _lo: [f32; 3], _hi: [f32; 3], _area: u8) {}
        fn link_meta(&self, _user_id: u32) -> Option<ParkourLinkSpec> {
            None
        }
    }

    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-10.0, -0.5, -10.0], [220.0, 0.0, 220.0]);
    let geom = b.build();
    let reach = ReachabilityTable::default_calibrated();
    let hazards = HazardDetector::new();
    let nav = StraightMockBackend;
    let mut router = GoalRouter::new();

    let u0 = router.update(&GoalRouteInput {
        pos: [0.0, 0.0, 0.0],
        mission_goal: [60.0, 0.0, 0.0],
        hud_waypoint: None,
        now_s: 0.0,
        geom: Some(&geom),
        navmesh: Some(&nav),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert_eq!(u0.rebuilt, Some(CorridorRebuildEvent::Initial));

    // Target 60 m away shifts 12 m sideways in 1.25 s -> suppressed by far deadband & chase cooldown.
    let u1 = router.update(&GoalRouteInput {
        pos: [4.0, 0.0, 0.0],
        mission_goal: [60.0, 0.0, 12.0],
        hud_waypoint: None,
        now_s: 1.25,
        geom: Some(&geom),
        navmesh: Some(&nav),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert_eq!(u1.rebuilt, None, "12 m shift at 60 m range must not spam GoalChanged");

    // Capture -> Extraction phase jump (> 35 m) rebuilds immediately without waiting on cooldown.
    let u2 = router.update(&GoalRouteInput {
        pos: [6.0, 0.0, 0.0],
        mission_goal: [200.0, 0.0, 180.0],
        hud_waypoint: None,
        now_s: 1.30,
        geom: Some(&geom),
        navmesh: Some(&nav),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert_eq!(u2.rebuilt, Some(CorridorRebuildEvent::GoalChanged));
}

#[test]
fn goal_router_windowed_projection_stays_on_current_floor_loop_and_detects_true_off_corridor() {
    struct MultiFloorSpiralBackend;
    impl NavMeshQueryBackend for MultiFloorSpiralBackend {
        fn has_tile_at(&self, _pos: [f32; 3]) -> bool {
            true
        }
        fn find_straight_path(
            &self,
            _start: [f32; 3],
            _goal: [f32; 3],
            _link_cost: LinkCostFn<'_>,
        ) -> Option<(Vec<StraightPathStep>, bool)> {
            // Floor 1 (y = 0.0): segs 0..2, spiral ramp: segs 2..8, Floor 2 directly overhead (y = 3.2): segs 8..10.
            let pts = [
                [0.0, 0.0, 0.0],
                [10.0, 0.0, 0.0],
                [20.0, 0.0, 0.0],
                [20.0, 0.0, 10.0],
                [20.0, 1.0, 18.0],
                [10.0, 2.0, 18.0],
                [0.0, 2.8, 18.0],
                [0.0, 3.2, 10.0],
                [0.0, 3.2, 0.0],
                [10.0, 3.2, 0.0],
                [20.0, 3.2, 0.0],
            ];
            let steps = pts
                .into_iter()
                .map(|pos| StraightPathStep {
                    pos,
                    is_offmesh_link: false,
                    link_user_id: 0,
                })
                .collect();
            Some((steps, true))
        }
        fn mark_box_area(&mut self, _lo: [f32; 3], _hi: [f32; 3], _area: u8) {}
        fn link_meta(&self, _user_id: u32) -> Option<ParkourLinkSpec> {
            None
        }
    }

    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-5.0, -0.5, -20.0], [25.0, 0.0, 25.0]);
    let geom = b.build();
    let reach = ReachabilityTable::default_calibrated();
    let hazards = HazardDetector::new();
    let nav = MultiFloorSpiralBackend;
    let mut router = GoalRouter::new();
    let goal = [20.0, 3.2, 0.0];

    let u0 = router.update(&GoalRouteInput {
        pos: [1.0, 0.0, 0.0],
        mission_goal: goal,
        hud_waypoint: None,
        now_s: 0.0,
        geom: Some(&geom),
        navmesh: Some(&nav),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert_eq!(u0.rebuilt, Some(CorridorRebuildEvent::Initial));
    assert_eq!(router.active_seg_idx(), 0);

    // Jump 2.0 m up while still on Floor 1: closer in 3D to Floor 2 (y = 3.2, dy = 1.2 m)
    // than Floor 1 (y = 0.0, dy = 2.0 m). Windowed projection must NOT jump to seg 8..9!
    let u1 = router.update(&GoalRouteInput {
        pos: [6.0, 2.0, 0.0],
        mission_goal: goal,
        hud_waypoint: None,
        now_s: 0.10,
        geom: Some(&geom),
        navmesh: Some(&nav),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert_eq!(u1.rebuilt, None);
    assert!(
        router.active_seg_idx() <= 1,
        "windowed projection must stay on Floor 1 (seg <= 1), jumped to seg {}",
        router.active_seg_idx()
    );

    // True OffCorridor deviation (> 10 m XZ from every segment) still falls back and rebuilds.
    let u2 = router.update(&GoalRouteInput {
        pos: [6.0, 0.0, -14.0],
        mission_goal: goal,
        hud_waypoint: None,
        now_s: 0.20,
        geom: Some(&geom),
        navmesh: Some(&nav),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: false,
    });
    assert_eq!(u2.rebuilt, Some(CorridorRebuildEvent::OffCorridor));
}

#[test]
fn predict_intercept_goal_leads_moving_target_clamps_to_walls_and_navmesh_and_collapses_when_slow() {
    // Open floor x in [-2, 42], z in [-6, 6] with a side wall blocking at x in [26, 27] in a second scene.
    let mut b_open = LandscapeGeometryBuilder::new();
    b_open.add_static_box([-2.0, -0.5, -6.0], [42.0, 0.0, 6.0]);
    let geom_open = b_open.build();
    let reach = ReachabilityTable::default_calibrated();
    let nav_open = IndoorNavMesh::bake_all(&geom_open, NavMeshBakeConfig::default(), reach)
        .expect("open floor navmesh must bake");

    // 1. Slow / stationary target (|v| < 0.5 m/s) collapses cleanly to exact target.
    let target = [20.0, 0.0, 0.0];
    let slow = predict_intercept_goal(
        [0.0, 0.0, 0.0],
        target,
        [0.3, 0.0, 0.2],
        10.0,
        Some(&nav_open),
        Some(&geom_open),
    );
    assert_eq!(slow, target, "|target_vel| < 0.5 m/s must collapse to target");

    // 2. Moving target on open floor: dist=20, closing_speed=10 -> t_lead = 2.0 s -> x = 20 + 5*2 = 30.
    let open_lead = predict_intercept_goal(
        [0.0, 0.0, 0.0],
        target,
        [5.0, 0.0, 0.0],
        10.0,
        Some(&nav_open),
        Some(&geom_open),
    );
    assert!(
        (open_lead[0] - 30.0).abs() < 0.5 && open_lead[2].abs() < 0.5,
        "expected lead ~[30, 0, 0], got {open_lead:?}"
    );

    // 3. Lead time clamps cleanly to [0.5, 2.8] s.
    let min_lead = predict_intercept_goal::<IndoorNavMesh>(
        [18.0, 0.0, 0.0], // dist = 2 m -> 2/20 = 0.1 clamped to 0.5 s -> x = 22.5
        target,
        [5.0, 0.0, 0.0],
        20.0,
        None,
        Some(&geom_open),
    );
    assert!(
        (min_lead[0] - 22.5).abs() < 0.1,
        "expected min t_lead=0.5s -> x=22.5, got {min_lead:?}"
    );
    let max_lead = predict_intercept_goal::<IndoorNavMesh>(
        [-80.0, 0.0, 0.0], // dist = 100 m -> 100/10 = 10 clamped to 2.8 s -> x = 20 + 5*2.8 = 34.0
        target,
        [5.0, 0.0, 0.0],
        10.0,
        None,
        Some(&geom_open),
    );
    assert!(
        (max_lead[0] - 34.0).abs() < 0.1,
        "expected max t_lead=2.8s -> x=34.0, got {max_lead:?}"
    );

    // 4. Blocking wall at x = 26.0: predicted intercept must clamp on target's side (never clip through).
    let mut b_wall = LandscapeGeometryBuilder::new();
    b_wall.add_static_box([-2.0, -0.5, -6.0], [42.0, 0.0, 6.0]);
    b_wall.add_static_box([26.0, 0.0, -6.0], [27.0, 4.0, 6.0]);
    let geom_wall = b_wall.build();
    let nav_wall = IndoorNavMesh::bake_all(&geom_wall, NavMeshBakeConfig::default(), reach)
        .expect("walled floor navmesh must bake");
    let wall_lead = predict_intercept_goal(
        [0.0, 0.0, 0.0],
        target,
        [5.0, 0.0, 0.0],
        10.0,
        Some(&nav_wall),
        Some(&geom_wall),
    );
    assert!(
        wall_lead[0] > target[0] + 2.0 && wall_lead[0] <= 25.6,
        "intercept must lead target without clipping wall at x=26, got {wall_lead:?}"
    );

    // 5. Cliff edge at x = 28.0 (floor/NavMesh ends, no wall): must never leave walkable NavMesh surface.
    let mut b_cliff = LandscapeGeometryBuilder::new();
    b_cliff.add_static_box([-2.0, -0.5, -6.0], [28.0, 0.0, 6.0]);
    let geom_cliff = b_cliff.build();
    let nav_cliff = IndoorNavMesh::bake_all(&geom_cliff, NavMeshBakeConfig::default(), reach)
        .expect("cliff floor navmesh must bake");
    let cliff_lead = predict_intercept_goal(
        [0.0, 0.0, 0.0],
        [24.0, 0.0, 0.0],
        [10.0, 0.0, 0.0],
        10.0,
        Some(&nav_cliff),
        Some(&geom_cliff),
    );
    assert!(
        cliff_lead[0] <= 28.0 && cliff_lead[0] >= 24.0,
        "intercept must stay on walkable floor/NavMesh before cliff x=28, got {cliff_lead:?}"
    );
    assert!(
        nav_cliff.has_tile_at(cliff_lead),
        "intercept {cliff_lead:?} must remain inside baked NavMesh tiles"
    );
}

#[test]
fn goal_router_flight_shortcut_simplifies_dense_l_corridor_without_clipping_inner_wall() {
    // Walled L-corridor: Leg 1 (+Z) x in [-2, 2], z in [-2, 16]; Leg 2 (+X) x in [-2, 26], z in [12, 16].
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-3.0, -0.5, -3.0], [27.0, 0.0, 17.0]); // floor
    b.add_static_box([-3.0, 5.0, -3.0], [27.0, 5.5, 17.0]);  // ceiling
    b.add_static_box([-3.0, 0.0, -3.0], [-2.0, 5.0, 17.0]);  // west wall
    b.add_static_box([-3.0, 0.0, 16.0], [27.0, 5.0, 17.0]);  // north wall
    b.add_static_box([2.0, 0.0, -3.0], [27.0, 5.0, 12.0]);   // inner corner block
    let geom = b.build();
    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach)
        .expect("L-corridor navmesh must bake");
    let hazards = HazardDetector::new();
    let mut router = GoalRouter::new();

    let upd = router.update(&GoalRouteInput {
        pos: [0.0, 0.0, 0.0],
        mission_goal: [24.0, 0.0, 14.0],
        hud_waypoint: None,
        now_s: 0.0,
        geom: Some(&geom),
        navmesh: Some(&nav),
        dynamics: &[],
        pits: &[],
        hazards: &hazards,
        reach,
        allow_flight_los: true,
    });
    assert!(upd.path.reached_goal && !upd.path.partial);
    assert!(
        upd.path.pts.len() >= 3 && upd.path.pts.len() <= 5,
        "flight shortcutting should keep clean minimal L-corner path, got {} pts: {:?}",
        upd.path.pts.len(),
        upd.path.pts
    );
    for w in upd.path.pts.windows(2) {
        let a = [w[0][0], w[0][1] + 0.35, w[0][2]];
        let b = [w[1][0], w[1][1] + 0.35, w[1][2]];
        assert!(
            geom.capsule_sweep(a, b, wf_spatial::physx::Capsule::AIRBORNE).is_none(),
            "flight-shortcutted segment {a:?}->{b:?} clipped wall!"
        );
    }
}

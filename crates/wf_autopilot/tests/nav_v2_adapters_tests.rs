use wf_autopilot::nav_v2::{
    landscape_route_to_corridor, AheadWindow, LandscapeTopologyBridge,
};
use wf_proto::{
    CapabilitySnapshot, FrameKind, LocomotionPolicy, VehicleKind, WorldTopology,
};
use wf_spatial::landscape::{
    LandscapeConfig, LandscapeGeometryBuilder, LandscapeLocomotion, LandscapeZone,
    MacroLandscapeRoute, TerrainSkyRouter,
};
use wf_spatial::navmesh::{CorridorEdgeKind, ParkourLinkKind};

/// Builds a compact `800 x 800 m` open-world landscape with a plateau, gentle ramp into a
/// rock-roofed cave chamber, and clear sky outside for deterministic corridor & handoff tests.
fn build_test_landscape() -> (wf_spatial::physx::Geometry, LandscapeConfig, [f32; 3], [f32; 3]) {
    let rows = 51usize;
    let cols = 51usize;
    let step = 16.0f32; // 800 x 800 m in [-400..400]
    let origin = [-400.0f32, 0.0, -400.0];
    let mut heights = Vec::with_capacity(rows * cols);
    let mut holes = vec![0u8; rows * cols];

    for r in 0..rows {
        let x = origin[0] + r as f32 * step;
        for c in 0..cols {
            let z = origin[2] + c as f32 * step;
            let plateau = 12.0 * ((x - 40.0) / 80.0).clamp(0.0, 1.0);
            heights.push(plateau);
            // Cave opening & subterranean tunnel in x=[144..288], z=[-16..16].
            if (144.0..=288.0).contains(&x) && (-16.0..=16.0).contains(&z) {
                holes[r * cols + c] = 1;
            }
        }
    }

    let mut b = LandscapeGeometryBuilder::new();
    b.add_heightfield(origin, rows, cols, step, step, heights, holes);
    // Cave lintel roof over mouth x=[152..180], y=[9.5..13.5] and main cave roof x=[180..296], y=[-2.0..13.5].
    b.add_static_box([152.0, 9.5, -20.0], [180.0, 13.5, 20.0]);
    b.add_static_box([180.0, -2.0, -20.0], [296.0, 13.5, 20.0]);
    // Cave side and back walls.
    b.add_static_box([152.0, -14.0, -20.0], [296.0, 13.5, -15.0]);
    b.add_static_box([152.0, -14.0, 15.0], [296.0, 13.5, 20.0]);
    b.add_static_box([290.0, -14.0, -20.0], [296.0, 13.5, 20.0]);
    // Cave entrance ramp from x=136,y=12 down to x=180,y=-12 and flat cave floor x=180..292,y=-12.
    b.add_static_mesh(vec![
        [[136.0, 12.0, -16.0], [180.0, -12.0, -16.0], [180.0, -12.0, 16.0]],
        [[136.0, 12.0, -16.0], [180.0, -12.0, 16.0], [136.0, 12.0, 16.0]],
        [[180.0, -12.0, -16.0], [292.0, -12.0, -16.0], [292.0, -12.0, 16.0]],
        [[180.0, -12.0, -16.0], [292.0, -12.0, 16.0], [180.0, -12.0, 16.0]],
    ]);

    let cfg = LandscapeConfig {
        cell_m: 16.0,
        cruise_agl_m: 24.0,
        min_sky_agl_m: 18.0,
        max_sky_agl_m: 35.0,
        max_ground_slope_deg: 42.0,
        water_level_y: None,
        min_water_hazard_depth_m: 1.8,
        min_sky_span_m: 65.0,
    };
    let cave_mouth = [152.0, 5.0, 0.0];
    let cave_goal = [245.0, -11.0, 0.0];
    (b.build(), cfg, cave_mouth, cave_goal)
}

#[test]
fn landscape_sky_and_ground_routes_convert_to_typed_local3d_corridors() {
    let (geom, cfg, _, _) = build_test_landscape();
    let router = TerrainSkyRouter::from_geometry(&geom, cfg).expect("router must build");
    let start = [-250.0, 1.5, -80.0];
    let goal = [90.0, 13.5, 60.0];

    let sky_route = router
        .plan_route(Some(&geom), start, goal, LandscapeLocomotion::SkyFlight)
        .expect("sky route must succeed");
    assert!(matches!(sky_route, MacroLandscapeRoute::Sky(_)));

    let sky_corridor = landscape_route_to_corridor(&sky_route, goal, Some(&geom));
    assert!(sky_corridor.pts.len() >= 3);
    assert_eq!(sky_corridor.segments.len(), sky_corridor.pts.len() - 1);
    assert_eq!(sky_corridor.jumps.len(), sky_corridor.pts.len() - 1);
    assert!(sky_corridor.reached_goal);
    assert!(!sky_corridor.partial);
    for seg in &sky_corridor.segments {
        assert!(seg.portal_width_m >= 4.0, "open sky width too narrow: {}", seg.portal_width_m);
        assert!(seg.ceiling_h_m >= 10.0, "open sky ceiling too low: {}", seg.ceiling_h_m);
        assert!(seg.turn_angle_rad.is_finite() && seg.turn_angle_rad >= 0.0);
    }
    assert_eq!(
        sky_corridor.segments.last().unwrap().turn_angle_rad,
        0.0,
        "final segment turn angle must be 0"
    );
    // Vertical launch / descent ends are tagged cleanly as flight/drop parkour edges.
    assert!(matches!(
        sky_corridor.segments[0].edge_kind,
        CorridorEdgeKind::Parkour(ParkourLinkKind::HighClimbOrFlight) | CorridorEdgeKind::Walk
    ));

    // Ground route converts into the exact same Local3DPath contract and drives AheadWindow.
    let ground_route = router
        .plan_route(Some(&geom), start, goal, LandscapeLocomotion::SurfaceTrack)
        .expect("ground route must succeed");
    assert!(matches!(ground_route, MacroLandscapeRoute::Ground(_)));

    let ground_corridor = landscape_route_to_corridor(&ground_route, goal, Some(&geom));
    assert!(ground_corridor.pts.len() >= 2);
    assert_eq!(ground_corridor.segments.len(), ground_corridor.pts.len() - 1);
    assert_eq!(ground_corridor.jumps.len(), ground_corridor.pts.len() - 1);
    assert!(ground_corridor.reached_goal);
    for seg in &ground_corridor.segments {
        assert_eq!(seg.edge_kind, CorridorEdgeKind::Walk);
        assert!(seg.portal_width_m >= 2.2);
        assert!(seg.ceiling_h_m >= 4.0);
    }

    let win = AheadWindow::compute(start, &ground_corridor, None, 5.0, Some(&geom), &[]);
    assert!(
        win.straight_clear_m >= 10.0,
        "ground corridor should feed AheadWindow cleanly, got {}",
        win.straight_clear_m
    );
}

#[test]
fn landscape_topology_bridge_hands_off_at_cave_entrance_and_returns_to_landscape_outdoors() {
    let (geom, cfg, _cave_mouth, cave_goal) = build_test_landscape();
    let mut bridge = LandscapeTopologyBridge::from_geometry(&geom, cfg, 5.0)
        .expect("LandscapeTopologyBridge must build");

    // 1. Far outdoors -> Landscape topology, no dismount, sky route chosen when Archwing allowed.
    let open_pos = [60.0, 12.5, 0.0];
    let u_open = bridge.update(&geom, open_pos, Some(cave_goal));
    assert_eq!(u_open.zone, LandscapeZone::OpenSky);
    assert_eq!(u_open.topology, WorldTopology::Landscape);
    assert!(!u_open.handoff_to_indoor);
    assert!(!u_open.should_dismount_vehicle);

    let cap_arch = CapabilitySnapshot {
        frame: FrameKind::Generic,
        vehicle: VehicleKind::None,
        archwing_gear_ready: true,
        ..CapabilitySnapshot::default()
    };
    let policy_allow_arch = LocomotionPolicy::default();
    assert_eq!(
        bridge.choose_locomotion(&policy_allow_arch, &cap_arch, Some(&geom), open_pos, cave_goal),
        LandscapeLocomotion::SkyFlight
    );
    let mut policy_no_arch = LocomotionPolicy::default();
    policy_no_arch.allow_archwing = false;
    assert_eq!(
        bridge.choose_locomotion(&policy_no_arch, &cap_arch, Some(&geom), open_pos, cave_goal),
        LandscapeLocomotion::SurfaceTrack
    );

    let outdoor_corridor = bridge
        .plan_corridor(Some(&geom), open_pos, cave_goal, &policy_no_arch, &cap_arch)
        .expect("bridge must emit typed Local3DPath outdoors");
    assert_eq!(outdoor_corridor.segments.len(), outdoor_corridor.pts.len() - 1);
    assert!(
        outdoor_corridor.partial && !outdoor_corridor.reached_goal,
        "route to subterranean goal stops at cave mouth approach -> partial=true"
    );

    // 2. Approaching cave mouth -> CaveEntrance triggers vehicle dismount + IndoorNavMesh handoff.
    let u_mouth = bridge.update(&geom, [142.0, 10.5, 0.0], Some(cave_goal));
    assert!(
        matches!(u_mouth.zone, LandscapeZone::CaveEntrance { .. }),
        "expected CaveEntrance near mouth, got {:?}",
        u_mouth.zone
    );
    assert_eq!(u_mouth.topology, WorldTopology::Indoor);
    assert!(u_mouth.handoff_to_indoor);
    assert!(u_mouth.should_dismount_vehicle);
    assert!(u_mouth.cave_portal.is_some());

    // 3. Inside cave -> SubterraneanIndoor stays on IndoorNavMesh.
    let _ = bridge.update(&geom, [166.0, -3.0, 0.0], Some(cave_goal));
    let u_inside = bridge.update(&geom, [205.0, -11.0, 0.0], Some(cave_goal));
    assert_eq!(u_inside.zone, LandscapeZone::SubterraneanIndoor);
    assert_eq!(u_inside.topology, WorldTopology::Indoor);
    assert!(u_inside.handoff_to_indoor);
    assert!(u_inside.should_dismount_vehicle);

    // 4. Exiting cave past hysteresis -> cleanly hands back to Landscape outdoors.
    let u_exit = bridge.update(&geom, [110.0, 13.0, 0.0], Some([-100.0, 1.5, 0.0]));
    assert_eq!(u_exit.zone, LandscapeZone::OpenSky);
    assert_eq!(u_exit.topology, WorldTopology::Landscape);
    assert!(!u_exit.handoff_to_indoor);
    assert!(!u_exit.should_dismount_vehicle);
}

use wf_autopilot::nav_v2::{
    FlightFollowCorridor, FlightKind, SkillContext, SkillState, SkillTickInput,
    FLIGHT_BOOST_MIN_CHORD_M, FLIGHT_LOS_SCAN_M, FLIGHT_WALL_REPULSION_CLR_M,
};
use wf_autopilot::state::{AgentState, MoveMode, MovementProfile, TasAction};
use wf_spatial::local_3d::Local3DPath;
use wf_spatial::navmesh::CorridorSegment;

fn make_corridor(pts: Vec<[f32; 3]>) -> Local3DPath {
    let n = pts.len().saturating_sub(1);
    Local3DPath {
        pts,
        jumps: vec![false; n],
        segments: vec![
            CorridorSegment {
                portal_width_m: 4.0,
                ceiling_h_m: 4.0,
                turn_angle_rad: 0.0,
                edge_kind: CorridorEdgeKind::Walk,
                link_user_id: None,
            };
            n
        ],
        reached_goal: true,
        partial: false,
        expanded_nodes: 0,
        compute_us: 0,
    }
}

fn eval_flight(
    ctrl: &FlightFollowCorridor,
    kind: FlightKind,
    pos: [f32; 3],
    path: &Local3DPath,
    geom: Option<&wf_spatial::physx::Geometry>,
) -> wf_autopilot::nav_v2::FlightFollowDecision {
    let mut state = AgentState::new_grounded(pos);
    state.mode = MoveMode::Flight3D;
    state.grounded = false;
    state.in_water = kind == FlightKind::Sharkwing;
    let ahead = AheadWindow::compute(pos, path, None, 5.0, geom, &[]);
    let input = SkillTickInput {
        state: &state,
        path,
        geom,
        dynamics: &[],
        profile: match kind {
            FlightKind::Titania => MovementProfile::TitaniaFlight,
            FlightKind::Wukong => MovementProfile::WukongCloud,
            FlightKind::Archwing | FlightKind::Sharkwing => MovementProfile::Flight3D,
        },
        stop_goal: None,
        dt_s: 1.0 / 60.0,
        ahead: Some(ahead),
    };
    let ctx = SkillContext {
        input: &input,
        ahead: &ahead,
        live_ceil_h: 4.0,
        live_clr: 2.0,
        t_air_s: 0.5,
        low_speed_s: 0.0,
        crouch_latched: false,
    };
    ctrl.evaluate(&ctx, kind)
}

#[test]
fn flight_follow_corridor_takes_3d_los_chord_shortcuts_and_boosts_on_long_clear_chords() {
    // Wide open chamber (x in [-4, 16], y in [0, 10], z in [-2, 38]) so the diagonal chord is clear.
    let mut open = LandscapeGeometryBuilder::new();
    open.add_static_box([-5.0, -0.5, -3.0], [17.0, 0.0, 39.0]);
    open.add_static_box([-5.0, 10.0, -3.0], [17.0, 10.5, 39.0]);
    open.add_static_box([-5.0, 0.0, -3.0], [-4.0, 10.0, 39.0]);
    open.add_static_box([16.0, 0.0, -3.0], [17.0, 10.0, 39.0]);
    let open_geom = open.build();

    let bent_path = make_corridor(vec![
        [0.0, 1.8, 0.0],
        [0.0, 1.8, 10.0],
        [10.0, 3.6, 20.0],
        [10.0, 4.8, 34.0],
    ]);
    let ctrl = FlightFollowCorridor::default();

    for kind in [
        FlightKind::Titania,
        FlightKind::Wukong,
        FlightKind::Archwing,
        FlightKind::Sharkwing,
    ] {
        let dec = eval_flight(&ctrl, kind, [0.0, 1.8, 0.0], &bent_path, Some(&open_geom));
        assert_eq!(dec.directive.state, SkillState::FlightFollow);
        let TasAction::FlightThrust3D { dir, boost } = dec.directive.action else {
            panic!("expected FlightThrust3D for {kind:?}, got {:?}", dec.directive.action);
        };
        assert!(
            dir[0] > 0.30 && dir[2] > 0.70 && dir[1] > 0.04,
            "{kind:?} should cut 3D diagonal chord across bend, got dir={dir:?}"
        );
        assert!(
            dec.chord_dist_m >= FLIGHT_BOOST_MIN_CHORD_M && dec.chord_dist_m <= FLIGHT_LOS_SCAN_M + 0.5,
            "{kind:?} chord_dist_m out of range: {}",
            dec.chord_dist_m
        );
        assert!(boost, "{kind:?} must activate boost on clear chord >= 18 m");
        assert_eq!(dec.blink_recommended, kind == FlightKind::Archwing);
    }

    // Tight walled L-corridor blocking the diagonal at inner corner [2, 0..6, 10]:
    // Leg 1 (+Z): x in [-2, 2], z in [-2, 14]; Leg 2 (+X): x in [-2, 22], z in [10, 14].
    let mut walled = LandscapeGeometryBuilder::new();
    walled.add_static_box([-3.0, -0.5, -3.0], [23.0, 0.0, 15.0]);
    walled.add_static_box([-3.0, 6.0, -3.0], [23.0, 6.5, 15.0]);
    walled.add_static_box([-3.0, 0.0, -3.0], [-2.0, 6.0, 15.0]);
    walled.add_static_box([-3.0, 0.0, 14.0], [23.0, 6.0, 15.0]);
    walled.add_static_box([2.0, 0.0, -3.0], [23.0, 6.0, 10.0]);
    let walled_geom = walled.build();
    let l_path = make_corridor(vec![[0.0, 2.0, 0.0], [0.0, 2.0, 12.0], [20.0, 2.0, 12.0]]);

    let dec_walled = eval_flight(&ctrl, FlightKind::Archwing, [0.0, 2.0, 0.0], &l_path, Some(&walled_geom));
    let TasAction::FlightThrust3D { dir, boost } = dec_walled.directive.action else {
        panic!("expected FlightThrust3D");
    };
    assert!(
        dir[2] > 0.90 && dir[0].abs() < 0.25,
        "walled L-corner must block diagonal clip through inner wall, got dir={dir:?}"
    );
    assert!(dec_walled.chord_dist_m < FLIGHT_BOOST_MIN_CHORD_M);
    assert!(!boost, "boost must stay off when clear chord < 18 m");
}

#[test]
fn flight_follow_corridor_titania_razorwing_radius_threads_narrow_gap_blocking_standard_flight() {
    // 0.78 m wide vertical slot at z=[10, 11]: fits Titania (r=0.25 -> 0.50 m) but blocks r=0.45 (0.90 m).
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-4.0, -0.5, -2.0], [4.0, 0.0, 32.0]);
    b.add_static_box([-4.0, 6.0, -2.0], [4.0, 6.5, 32.0]);
    b.add_static_box([-4.0, 0.0, 10.0], [-0.39, 6.0, 11.0]);
    b.add_static_box([0.39, 0.0, 10.0], [4.0, 6.0, 11.0]);
    let geom = b.build();
    let path = make_corridor(vec![[0.0, 2.0, 0.0], [0.0, 2.0, 26.0]]);
    let ctrl = FlightFollowCorridor::default();

    let titania = eval_flight(&ctrl, FlightKind::Titania, [0.0, 2.0, 0.0], &path, Some(&geom));
    assert!(
        titania.chord_dist_m >= 22.0,
        "Titania (r=0.25 m) should thread 0.78 m slot cleanly, got chord={}",
        titania.chord_dist_m
    );
    assert!(matches!(
        titania.directive.action,
        TasAction::FlightThrust3D { boost: true, .. }
    ));

    let archwing = eval_flight(&ctrl, FlightKind::Archwing, [0.0, 2.0, 0.0], &path, Some(&geom));
    assert!(
        archwing.chord_dist_m < 11.0,
        "Archwing (r=0.45 m) must stop LOS chord before 0.78 m slot, got chord={}",
        archwing.chord_dist_m
    );
    assert!(matches!(
        archwing.directive.action,
        TasAction::FlightThrust3D { boost: false, .. }
    ));
}

#[test]
fn flight_follow_corridor_applies_wall_and_ceiling_repulsion_below_1_1m_clearance() {
    // 4 m wide x 4 m tall tunnel along +Z: x in [-2, 2], y in [0, 4], z in [-2, 40].
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-3.0, -0.5, -2.0], [3.0, 0.0, 42.0]);
    b.add_static_box([-3.0, 4.0, -2.0], [3.0, 4.5, 42.0]);
    b.add_static_box([-3.0, 0.0, -2.0], [-2.0, 4.0, 42.0]);
    b.add_static_box([2.0, 0.0, -2.0], [3.0, 4.0, 42.0]);
    let geom = b.build();

    // Path offset near right wall so pure chord without repulsion has dir[0] == 0.
    let path_right = make_corridor(vec![[1.55, 1.8, 0.0], [1.55, 1.8, 36.0]]);
    let ctrl = FlightFollowCorridor::default();

    for kind in [
        FlightKind::Titania,
        FlightKind::Wukong,
        FlightKind::Archwing,
        FlightKind::Sharkwing,
    ] {
        let dec = eval_flight(&ctrl, kind, [1.55, 1.8, 2.0], &path_right, Some(&geom));
        assert!(
            dec.live_clearance_m < FLIGHT_WALL_REPULSION_CLR_M,
            "{kind:?} expected live clearance < 1.1 m near wall, got {}",
            dec.live_clearance_m
        );
        let TasAction::FlightThrust3D { dir, .. } = dec.directive.action else {
            panic!("expected FlightThrust3D");
        };
        assert!(
            dir[0] < -0.15 && dir[2] > 0.70,
            "{kind:?} near +X wall must repel toward -X while moving +Z, got dir={dir:?}"
        );
    }

    // Near ceiling: center at y = 3.55 -> 0.45 m below y=4.0 ceiling, pure path along y=3.2.
    let path_high = make_corridor(vec![[0.0, 3.2, 0.0], [0.0, 3.2, 36.0]]);
    let dec_ceil = eval_flight(&ctrl, FlightKind::Titania, [0.0, 3.2, 2.0], &path_high, Some(&geom));
    assert!(dec_ceil.live_clearance_m < FLIGHT_WALL_REPULSION_CLR_M);
    let TasAction::FlightThrust3D { dir, .. } = dec_ceil.directive.action else {
        panic!("expected FlightThrust3D");
    };
    assert!(
        dir[1] < -0.10 && dir[2] > 0.70,
        "flight near ceiling must repel downward while advancing +Z, got dir={dir:?}"
    );
}

use std::f32::consts::FRAC_PI_2;
use wf_autopilot::nav_v2::{
    AbilityTrigger, PolicyAdapter, PolicyAdapterInput, PolicySkillExtension, TacticalSkillExecutor,
};
use wf_autopilot::tas_arbiter::{SCAN_1, SCAN_2, SCAN_3, SCAN_4, SCAN_5, SCAN_SPACE};
use wf_proto::FrameSourceMode;

fn run_policy_ability(
    adapter: &mut PolicyAdapter,
    state: &AgentState,
    path: &Local3DPath,
    geom: Option<&wf_spatial::physx::Geometry>,
    policy_ctx: &PolicyAdapterInput<'_>,
) -> Option<AbilityTrigger> {
    let ahead = AheadWindow::compute(state.pos, path, None, 5.0, geom, &[]);
    let input = SkillTickInput {
        state,
        path,
        geom,
        dynamics: &[],
        profile: MovementProfile::UniversalParkour,
        stop_goal: None,
        dt_s: 1.0 / 60.0,
        ahead: Some(ahead),
    };
    let ctx = SkillContext {
        input: &input,
        ahead: &ahead,
        live_ceil_h: ahead.min_ceil_h,
        live_clr: 2.0,
        t_air_s: if state.grounded { 0.0 } else { 0.35 },
        low_speed_s: 0.0,
        crouch_latched: false,
    };
    adapter.evaluate_ability_modifier(&ctx, policy_ctx)
}

fn make_typed_corridor(pts: Vec<[f32; 3]>, ceil_h: f32, turn_angles: Vec<f32>) -> Local3DPath {
    let n = pts.len().saturating_sub(1);
    let segments = (0..n)
        .map(|i| CorridorSegment {
            portal_width_m: 6.0,
            ceiling_h_m: ceil_h,
            turn_angle_rad: turn_angles.get(i).copied().unwrap_or(0.0),
            edge_kind: CorridorEdgeKind::Walk,
            link_user_id: None,
        })
        .collect();
    Local3DPath {
        pts,
        jumps: vec![false; n],
        segments,
        reached_goal: true,
        partial: false,
        expanded_nodes: 0,
        compute_us: 0,
    }
}

#[test]
fn kdrive_surface_steering_respects_allow_kdrive_policy_and_hops_small_obstacles() {
    let path = make_typed_corridor(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 20.0], [20.0, 0.0, 40.0]],
        30.0,
        vec![0.78, 0.0],
    );
    let mut state = AgentState::new_grounded([0.0, 0.0, 2.0]);
    state.vel = [0.0, 0.0, 22.0];
    let ahead = AheadWindow::compute(state.pos, &path, None, 6.0, None, &[]);
    let input = SkillTickInput {
        state: &state,
        path: &path,
        geom: None,
        dynamics: &[],
        profile: MovementProfile::UniversalParkour,
        stop_goal: None,
        dt_s: 1.0 / 60.0,
        ahead: Some(ahead),
    };
    let ctx = SkillContext {
        input: &input,
        ahead: &ahead,
        live_ceil_h: 30.0,
        live_clr: 5.0,
        t_air_s: 0.0,
        low_speed_s: 0.0,
        crouch_latched: false,
    };

    let mut adapter = PolicyAdapter::default();
    let policy_on = LocomotionPolicy::default();
    let cap = CapabilitySnapshot {
        vehicle: VehicleKind::KDrive,
        kdrive_gear_ready: true,
        ..CapabilitySnapshot::default()
    };

    // Allowed outdoors on K-Drive -> smooth Sprint steering.
    let mut pctx = PolicyAdapterInput::new(&policy_on, &cap);
    pctx.topology = WorldTopology::Landscape;
    pctx.in_kdrive = true;
    let dir = adapter
        .try_kdrive_steer(&ctx, &pctx)
        .expect("K-Drive must steer outdoors when allow_kdrive=true");
    assert!(matches!(dir.action, TasAction::Sprint { .. }));
    assert_eq!(dir.reason, "kdrive_surface_steer");

    // Small obstacle ahead -> K-Drive DoubleJump hop.
    pctx.small_obstacle_ahead = true;
    let hop = adapter
        .try_kdrive_steer(&ctx, &pctx)
        .expect("K-Drive must hop small obstacles");
    assert!(matches!(hop.action, TasAction::DoubleJump { .. }));
    assert_eq!(hop.reason, "kdrive_obstacle_hop");

    // Disabled in LocomotionPolicy -> strictly blocked.
    let mut policy_off = LocomotionPolicy::default();
    policy_off.allow_kdrive = false;
    let mut pctx_off = PolicyAdapterInput::new(&policy_off, &cap);
    pctx_off.topology = WorldTopology::Landscape;
    pctx_off.in_kdrive = true;
    assert!(
        adapter.try_kdrive_steer(&ctx, &pctx_off).is_none(),
        "allow_kdrive=false must block K-Drive steering"
    );

    // Indoor topology or near interact -> strictly blocked (dismount zone).
    let mut pctx_indoor = PolicyAdapterInput::new(&policy_on, &cap);
    pctx_indoor.topology = WorldTopology::Indoor;
    pctx_indoor.in_kdrive = true;
    assert!(adapter.try_kdrive_steer(&ctx, &pctx_indoor).is_none());

    let mut pctx_interact = PolicyAdapterInput::new(&policy_on, &cap);
    pctx_interact.topology = WorldTopology::Landscape;
    pctx_interact.in_kdrive = true;
    pctx_interact.near_interact = true;
    assert!(adapter.try_kdrive_steer(&ctx, &pctx_interact).is_none());

    // Vehicle launcher respects allow_archwing and allow_kdrive independently.
    let cap_foot = CapabilitySnapshot {
        vehicle: VehicleKind::None,
        archwing_gear_ready: true,
        kdrive_gear_ready: true,
        ..CapabilitySnapshot::default()
    };
    let mut p_launch = PolicyAdapterInput::new(&policy_on, &cap_foot);
    p_launch.topology = WorldTopology::Landscape;
    let trig_arch = adapter
        .try_vehicle_launch(&ctx, &p_launch)
        .expect("outdoors with Archwing allowed launches Archwing");
    assert_eq!(trig_arch.reason, "archwing_launcher");

    let mut policy_kdrive_only = LocomotionPolicy::default();
    policy_kdrive_only.allow_archwing = false;
    let mut p_kd = PolicyAdapterInput::new(&policy_kdrive_only, &cap_foot);
    p_kd.topology = WorldTopology::Landscape;
    let trig_kd = adapter
        .try_vehicle_launch(&ctx, &p_kd)
        .expect("outdoors with allow_archwing=false falls back to K-Drive launcher");
    assert_eq!(trig_kd.reason, "kdrive_launcher");

    policy_kdrive_only.allow_kdrive = false;
    let mut p_none = PolicyAdapterInput::new(&policy_kdrive_only, &cap_foot);
    p_none.topology = WorldTopology::Landscape;
    assert!(adapter.try_vehicle_launch(&ctx, &p_none).is_none());
}

#[test]
fn policy_adapter_flight_follow_enforces_archwing_and_frame_toggles_through_executor() {
    let path = make_typed_corridor(vec![[0.0, 2.0, 0.0], [0.0, 2.0, 30.0]], 10.0, vec![0.0]);
    let mut exec = TacticalSkillExecutor::new();
    let mut adapter = PolicyAdapter::default();

    // 1. Archwing enabled -> SkillState::FlightFollow via PolicySkillExtension.
    let mut st = AgentState::new_grounded([0.0, 2.0, 0.0]);
    st.mode = MoveMode::Flight3D;
    st.grounded = false;
    let policy_on = LocomotionPolicy::default();
    let cap_arch = CapabilitySnapshot {
        vehicle: VehicleKind::Archwing,
        ..CapabilitySnapshot::default()
    };
    let mut pctx_arch = PolicyAdapterInput::new(&policy_on, &cap_arch);
    pctx_arch.topology = WorldTopology::Landscape;
    pctx_arch.in_archwing = true;
    let input = SkillTickInput {
        state: &st,
        path: &path,
        geom: None,
        dynamics: &[],
        profile: MovementProfile::Flight3D,
        stop_goal: None,
        dt_s: 1.0 / 60.0,
        ahead: None,
    };
    let mut ext = PolicySkillExtension::new(&mut adapter, pctx_arch);
    let d = exec.tick_with_extension(&input, &mut ext);
    assert_eq!(d.state, SkillState::FlightFollow);
    assert_eq!(d.reason, "flight_follow_archwing_blink_boost");

    // 2. allow_archwing=false -> adapter.try_flight_follow returns None!
    let mut policy_no_arch = LocomotionPolicy::default();
    policy_no_arch.allow_archwing = false;
    let mut pctx_no_arch = PolicyAdapterInput::new(&policy_no_arch, &cap_arch);
    pctx_no_arch.in_archwing = true;
    let ahead = AheadWindow::compute(st.pos, &path, None, 5.0, None, &[]);
    let ctx = SkillContext {
        input: &input,
        ahead: &ahead,
        live_ceil_h: 10.0,
        live_clr: 5.0,
        t_air_s: 0.5,
        low_speed_s: 0.0,
        crouch_latched: false,
    };
    assert!(adapter.try_flight_follow(&ctx, &pctx_no_arch).is_none());

    // 3. Sharkwing in_water works even when allow_archwing=false!
    let mut st_water = st;
    st_water.in_water = true;
    let input_water = SkillTickInput {
        state: &st_water,
        ..input
    };
    let ctx_water = SkillContext {
        input: &input_water,
        ..ctx
    };
    let d_shark = adapter
        .try_flight_follow(&ctx_water, &pctx_no_arch)
        .expect("Sharkwing in_water must remain active even with allow_archwing=false");
    assert_eq!(d_shark.state, SkillState::FlightFollow);
    assert!(d_shark.reason.starts_with("flight_follow_sharkwing"));

    // 4. Titania & Wukong flight follow obey frame_ability_enabled.
    for (frame, disable_fn) in [
        (FrameKind::Titania, (|p: &mut LocomotionPolicy| p.frames.titania = false) as fn(&mut LocomotionPolicy)),
        (FrameKind::Wukong, (|p: &mut LocomotionPolicy| p.frames.wukong = false) as fn(&mut LocomotionPolicy)),
    ] {
        let cap_f = CapabilitySnapshot {
            frame,
            ..CapabilitySnapshot::default()
        };
        let p_en = PolicyAdapterInput::new(&policy_on, &cap_f);
        assert!(
            adapter.try_flight_follow(&ctx, &p_en).is_some(),
            "{frame:?} FlightFollow must be active when enabled"
        );
        let mut pol_dis = LocomotionPolicy::default();
        disable_fn(&mut pol_dis);
        let p_dis = PolicyAdapterInput::new(&pol_dis, &cap_f);
        assert!(
            adapter.try_flight_follow(&ctx, &p_dis).is_none(),
            "{frame:?} FlightFollow must be blocked when disabled in policy"
        );
    }
}

#[test]
fn all_seven_warframe_abilities_trigger_when_enabled_and_block_when_disabled() {
    let long_corridor = make_typed_corridor(vec![[0.0, 0.0, 0.0], [0.0, 0.0, 35.0]], 8.0, vec![0.0]);
    let short_corridor = make_typed_corridor(vec![[0.0, 0.0, 0.0], [0.0, 0.0, 8.0]], 8.0, vec![0.0]);
    let low_ceil_corridor =
        make_typed_corridor(vec![[0.0, 0.0, 0.0], [0.0, 0.0, 30.0]], 3.2, vec![0.0]);
    let sharp_turn_corridor = make_typed_corridor(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 5.0], [20.0, 0.0, 5.0]],
        8.0,
        vec![FRAC_PI_2, 0.0],
    );

    let mut adapter = PolicyAdapter::default();
    let grounded_st = AgentState::new_grounded([0.0, 0.0, 0.0]);
    let policy_all = LocomotionPolicy::default();
    let policy_off = LocomotionPolicy {
        frame_source: FrameSourceMode::AbilitiesOff,
        ..LocomotionPolicy::default()
    };

    // 1. Titania: [4] toggle into FlightFollow
    {
        let cap = CapabilitySnapshot {
            frame: FrameKind::Titania,
            frame_energy: 100.0,
            ..CapabilitySnapshot::default()
        };
        let pctx = PolicyAdapterInput::new(&policy_all, &cap);
        let trig = run_policy_ability(&mut adapter, &grounded_st, &long_corridor, None, &pctx)
            .expect("Titania [4] must trigger when enabled");
        assert_eq!(trig.scan_code, Some(SCAN_4));
        assert_eq!(trig.action, TasAction::AbilityCast(4));
        assert!(!trig.non_blocking);

        let mut pol_dis = policy_all;
        pol_dis.frames.titania = false;
        assert!(run_policy_ability(
            &mut adapter,
            &grounded_st,
            &long_corridor,
            None,
            &PolicyAdapterInput::new(&pol_dis, &cap)
        )
        .is_none());
        assert!(run_policy_ability(
            &mut adapter,
            &grounded_st,
            &long_corridor,
            None,
            &PolicyAdapterInput::new(&policy_off, &cap)
        )
        .is_none());
    }

    // 2. Wukong: [2] Cloud Walker when straight_clear_m >= 12 m and energy sufficient
    {
        let cap = CapabilitySnapshot {
            frame: FrameKind::Wukong,
            frame_energy: 100.0,
            ..CapabilitySnapshot::default()
        };
        let pctx = PolicyAdapterInput::new(&policy_all, &cap);
        let trig = run_policy_ability(&mut adapter, &grounded_st, &long_corridor, None, &pctx)
            .expect("Wukong [2] must trigger on >= 12 m straightaway");
        assert_eq!(trig.scan_code, Some(SCAN_2));
        assert_eq!(trig.action, TasAction::AbilityCast(2));
        // Short corridor (< 12 m) -> must not cast Cloud Walker.
        assert!(run_policy_ability(&mut adapter, &grounded_st, &short_corridor, None, &pctx).is_none());

        let mut pol_dis = policy_all;
        pol_dis.frames.wukong = false;
        assert!(run_policy_ability(
            &mut adapter,
            &grounded_st,
            &long_corridor,
            None,
            &PolicyAdapterInput::new(&pol_dis, &cap)
        )
        .is_none());
    }

    // 3. Volt: [2] non-blocking Speed buff refresh
    {
        let cap = CapabilitySnapshot {
            frame: FrameKind::Volt,
            frame_energy: 100.0,
            speed_buff_remaining_s: 0.4,
            ..CapabilitySnapshot::default()
        };
        let pctx = PolicyAdapterInput::new(&policy_all, &cap);
        let trig = run_policy_ability(&mut adapter, &grounded_st, &long_corridor, None, &pctx)
            .expect("Volt [2] must refresh speed buff");
        assert_eq!(trig.scan_code, Some(SCAN_2));
        assert_eq!(trig.action, TasAction::AbilityCast(2));
        assert!(trig.non_blocking, "Volt Speed refresh must be non-blocking");

        let cap_active = CapabilitySnapshot {
            speed_buff_remaining_s: 8.0,
            ..cap
        };
        assert!(run_policy_ability(
            &mut adapter,
            &grounded_st,
            &long_corridor,
            None,
            &PolicyAdapterInput::new(&policy_all, &cap_active)
        )
        .is_none());

        let mut pol_dis = policy_all;
        pol_dis.frames.volt = false;
        assert!(run_policy_ability(
            &mut adapter,
            &grounded_st,
            &long_corridor,
            None,
            &PolicyAdapterInput::new(&pol_dis, &cap)
        )
        .is_none());
    }

    // 4. Saryn: [2] non-blocking Molt speed buff refresh
    {
        let cap = CapabilitySnapshot {
            frame: FrameKind::Saryn,
            frame_energy: 100.0,
            speed_buff_remaining_s: 0.0,
            ..CapabilitySnapshot::default()
        };
        let pctx = PolicyAdapterInput::new(&policy_all, &cap);
        let trig = run_policy_ability(&mut adapter, &grounded_st, &long_corridor, None, &pctx)
            .expect("Saryn [2] Molt must refresh speed buff");
        assert_eq!(trig.scan_code, Some(SCAN_2));
        assert_eq!(trig.action, TasAction::AbilityCast(2));
        assert!(trig.non_blocking, "Saryn Molt refresh must be non-blocking");

        let mut pol_dis = policy_all;
        pol_dis.frames.saryn = false;
        assert!(run_policy_ability(
            &mut adapter,
            &grounded_st,
            &long_corridor,
            None,
            &PolicyAdapterInput::new(&pol_dis, &cap)
        )
        .is_none());
    }

    // 5. Gauss: [1] Mach Rush on >= 16 m straightaway + auto-cancel before sharp 90-deg turn
    {
        let cap = CapabilitySnapshot {
            frame: FrameKind::Gauss,
            frame_energy: 100.0,
            ..CapabilitySnapshot::default()
        };
        let pctx = PolicyAdapterInput::new(&policy_all, &cap);
        let trig = run_policy_ability(&mut adapter, &grounded_st, &long_corridor, None, &pctx)
            .expect("Gauss [1] must trigger on >= 16 m straightaway");
        assert_eq!(trig.scan_code, Some(SCAN_1));
        assert_eq!(trig.action, TasAction::AbilityCast(1));
        assert!(trig.non_blocking);
        assert!(trig.hold);

        // Short straightaway (< 16 m) -> no Mach Rush start.
        assert!(run_policy_ability(&mut adapter, &grounded_st, &short_corridor, None, &pctx).is_none());

        // Active Mach Rush approaching sharp 90-deg turn at 5 m -> auto-cancel!
        let mut rushing_st = grounded_st;
        rushing_st.mode = MoveMode::SpeedSprint;
        rushing_st.vel = [0.0, 0.0, 26.0];
        let mut pctx_rush = PolicyAdapterInput::new(&policy_all, &cap);
        pctx_rush.gauss_rush_active = true;
        let cancel =
            run_policy_ability(&mut adapter, &rushing_st, &sharp_turn_corridor, None, &pctx_rush)
                .expect("Gauss must auto-cancel before sharp 90-deg turn");
        assert_eq!(cancel.scan_code, None);
        assert!(matches!(cancel.action, TasAction::Slide { .. }));
        assert!(!cancel.hold);
        assert_eq!(cancel.reason, "gauss_mach_rush_cancel");

        let mut pol_dis = policy_all;
        pol_dis.frames.gauss = false;
        assert!(run_policy_ability(
            &mut adapter,
            &grounded_st,
            &long_corridor,
            None,
            &PolicyAdapterInput::new(&pol_dis, &cap)
        )
        .is_none());
    }

    // 6. Nova: [3] Wormhole on clear >= 20 m LOS chord
    {
        let cap = CapabilitySnapshot {
            frame: FrameKind::Nova,
            frame_energy: 120.0,
            ..CapabilitySnapshot::default()
        };
        let pctx = PolicyAdapterInput::new(&policy_all, &cap);
        let trig = run_policy_ability(&mut adapter, &grounded_st, &long_corridor, None, &pctx)
            .expect("Nova [3] Wormhole must trigger on >= 20 m clear LOS chord");
        assert_eq!(trig.scan_code, Some(SCAN_3));
        match trig.action {
            TasAction::WormholeCast { target } => {
                assert!(target[2] >= 20.0, "Wormhole target should be >= 20 m ahead, got {target:?}");
            }
            other => panic!("expected WormholeCast, got {other:?}"),
        }

        // Wall at z=12 blocks LOS < 20 m -> no Wormhole.
        let mut wall_b = LandscapeGeometryBuilder::new();
        wall_b.add_static_box([-5.0, 0.0, 12.0], [5.0, 6.0, 13.0]);
        let wall_geom = wall_b.build();
        assert!(run_policy_ability(
            &mut adapter,
            &grounded_st,
            &long_corridor,
            Some(&wall_geom),
            &pctx
        )
        .is_none());

        let mut pol_dis = policy_all;
        pol_dis.frames.nova = false;
        assert!(run_policy_ability(
            &mut adapter,
            &grounded_st,
            &long_corridor,
            None,
            &PolicyAdapterInput::new(&pol_dis, &cap)
        )
        .is_none());
    }

    // 7. Zephyr: [1] TailWind on clear >= 18 m open/air chord
    {
        let cap = CapabilitySnapshot {
            frame: FrameKind::Zephyr,
            frame_energy: 100.0,
            ..CapabilitySnapshot::default()
        };
        let pctx = PolicyAdapterInput::new(&policy_all, &cap);
        let trig = run_policy_ability(&mut adapter, &grounded_st, &long_corridor, None, &pctx)
            .expect("Zephyr [1] TailWind must trigger on clear >= 18 m open chord");
        assert_eq!(trig.scan_code, Some(SCAN_1));
        assert_eq!(trig.action, TasAction::AbilityCast(1));

        // Low ceiling (< 4.5 m) -> TailWind suppressed.
        assert!(
            run_policy_ability(&mut adapter, &grounded_st, &low_ceil_corridor, None, &pctx).is_none()
        );

        let mut pol_dis = policy_all;
        pol_dis.frames.zephyr = false;
        assert!(run_policy_ability(
            &mut adapter,
            &grounded_st,
            &long_corridor,
            None,
            &PolicyAdapterInput::new(&pol_dis, &cap)
        )
        .is_none());
    }

    // Manual override + nullified guard.
    let cap_generic = CapabilitySnapshot {
        frame: FrameKind::Generic,
        frame_energy: 100.0,
        speed_buff_remaining_s: 0.0,
        ..CapabilitySnapshot::default()
    };
    let pol_manual_volt = LocomotionPolicy {
        frame_source: FrameSourceMode::Manual(FrameKind::Volt),
        ..LocomotionPolicy::default()
    };
    let trig_man = run_policy_ability(
        &mut adapter,
        &grounded_st,
        &long_corridor,
        None,
        &PolicyAdapterInput::new(&pol_manual_volt, &cap_generic),
    )
    .expect("Manual(Volt) override must enable Volt Speed");
    assert_eq!(trig_man.scan_code, Some(SCAN_2));

    let cap_null = CapabilitySnapshot {
        nullified: true,
        ..cap_generic
    };
    assert!(run_policy_ability(
        &mut adapter,
        &grounded_st,
        &long_corridor,
        None,
        &PolicyAdapterInput::new(&pol_manual_volt, &cap_null)
    )
    .is_none());
}

#[test]
fn operator_disabled_never_emits_transference_void_sling_or_scan_5_under_any_state() {
    let long_corridor = make_typed_corridor(vec![[0.0, 0.0, 0.0], [0.0, 0.0, 35.0]], 8.0, vec![0.0]);
    let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
    let mut adapter = PolicyAdapter::default();

    // Default policy has allow_operator == false.
    let policy_no_op = LocomotionPolicy::default();
    assert!(!policy_no_op.allow_operator);

    // Exhaustively check all operator/vehicle/capability combinations with allow_operator == false.
    for in_op in [false, true] {
        for op_avail in [false, true] {
            for carrying in [false, true] {
                for near_interact in [false, true] {
                    for vehicle in [VehicleKind::None, VehicleKind::Operator] {
                        let cap = CapabilitySnapshot {
                            frame: FrameKind::Generic,
                            vehicle,
                            operator_available: op_avail,
                            carrying_item: carrying,
                            operator_energy: 100.0,
                            ..CapabilitySnapshot::default()
                        };
                        let mut pctx = PolicyAdapterInput::new(&policy_no_op, &cap);
                        pctx.in_operator = in_op;
                        pctx.near_interact = near_interact;
                        if let Some(trig) =
                            run_policy_ability(&mut adapter, &st, &long_corridor, None, &pctx)
                        {
                            assert_ne!(
                                trig.scan_code,
                                Some(SCAN_5),
                                "SCAN_5 emitted while allow_operator=false: {trig:?}"
                            );
                            assert!(
                                !matches!(
                                    trig.action,
                                    TasAction::TransferenceToggle | TasAction::VoidSling { .. }
                                ),
                                "Operator action emitted while allow_operator=false: {trig:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    // sanitize_action and sanitize_scan_code enforce hard invariant directly.
    assert_eq!(
        PolicyAdapter::sanitize_action(TasAction::TransferenceToggle, &policy_no_op),
        None
    );
    assert_eq!(
        PolicyAdapter::sanitize_action(
            TasAction::VoidSling {
                yaw: 0.0,
                pitch: 0.1,
                charge_s: 0.25
            },
            &policy_no_op
        ),
        None
    );
    assert_eq!(
        PolicyAdapter::sanitize_action(TasAction::AbilityCast(5), &policy_no_op),
        None
    );
    assert_eq!(PolicyAdapter::sanitize_scan_code(SCAN_5, &policy_no_op), None);
    assert!(PolicyAdapter::sanitize_action(
        TasAction::Sprint { dir: [0.0, 1.0] },
        &policy_no_op
    )
    .is_some());

    // When allow_operator == true, Operator triggers ONLY if operator_available && !carrying && !near_interact.
    let policy_op = LocomotionPolicy {
        allow_operator: true,
        ..LocomotionPolicy::default()
    };
    assert!(PolicyAdapter::sanitize_action(TasAction::TransferenceToggle, &policy_op).is_some());
    assert!(PolicyAdapter::sanitize_scan_code(SCAN_5, &policy_op).is_some());

    let cap_op = CapabilitySnapshot {
        frame: FrameKind::Generic,
        vehicle: VehicleKind::None,
        operator_available: true,
        carrying_item: false,
        operator_energy: 100.0,
        ..CapabilitySnapshot::default()
    };
    let p_enter = PolicyAdapterInput::new(&policy_op, &cap_op);
    let enter = run_policy_ability(&mut adapter, &st, &long_corridor, None, &p_enter)
        .expect("allow_operator=true must allow Transference entry on long clear chord");
    assert_eq!(enter.scan_code, Some(SCAN_5));
    assert_eq!(enter.action, TasAction::TransferenceToggle);

    let mut p_sling = PolicyAdapterInput::new(&policy_op, &cap_op);
    p_sling.in_operator = true;
    let sling = run_policy_ability(&mut adapter, &st, &long_corridor, None, &p_sling)
        .expect("allow_operator=true while in_operator must emit VoidSling");
    assert_eq!(sling.scan_code, Some(SCAN_SPACE));
    assert!(matches!(sling.action, TasAction::VoidSling { .. }));

    // Blocked when carrying_item, near_interact, or !operator_available.
    let mut cap_carry = cap_op;
    cap_carry.carrying_item = true;
    let mut p_carry = PolicyAdapterInput::new(&policy_op, &cap_carry);
    p_carry.in_operator = true;
    assert!(run_policy_ability(&mut adapter, &st, &long_corridor, None, &p_carry).is_none());

    let mut p_near = PolicyAdapterInput::new(&policy_op, &cap_op);
    p_near.in_operator = true;
    p_near.near_interact = true;
    assert!(run_policy_ability(&mut adapter, &st, &long_corridor, None, &p_near).is_none());

    let mut cap_unavail = cap_op;
    cap_unavail.operator_available = false;
    let mut p_unavail = PolicyAdapterInput::new(&policy_op, &cap_unavail);
    p_unavail.in_operator = true;
    assert!(run_policy_ability(&mut adapter, &st, &long_corridor, None, &p_unavail).is_none());
}

#[test]
fn non_blocking_frame_modifiers_preserve_parkour_execution_and_titania_exits_for_interact() {
    let long_corridor = make_typed_corridor(vec![[0.0, 0.0, 0.0], [0.0, 0.0, 35.0]], 8.0, vec![0.0]);
    let mut exec = TacticalSkillExecutor::new();
    let mut adapter = PolicyAdapter::default();
    let policy = LocomotionPolicy::default();

    // Volt non-blocking Speed refresh triggers while TacticalSkillExecutor still launches BulletJump.
    let st_ground = AgentState::new_grounded([0.0, 0.0, 0.0]);
    let cap_volt = CapabilitySnapshot {
        frame: FrameKind::Volt,
        frame_energy: 100.0,
        speed_buff_remaining_s: 0.0,
        ..CapabilitySnapshot::default()
    };
    let input = SkillTickInput {
        state: &st_ground,
        path: &long_corridor,
        geom: None,
        dynamics: &[],
        profile: MovementProfile::VoltSpeed,
        stop_goal: None,
        dt_s: 1.0 / 60.0,
        ahead: None,
    };
    let mut ext = PolicySkillExtension::new(&mut adapter, PolicyAdapterInput::new(&policy, &cap_volt));
    let directive = exec.tick_with_extension(&input, &mut ext);
    assert_eq!(directive.state, SkillState::ParkourLaunch);
    assert!(matches!(directive.action, TasAction::BulletJump { .. }));
    let ability = ext
        .last_ability()
        .expect("Volt Speed refresh must surface via PolicySkillExtension");
    assert!(ability.non_blocking);
    assert_eq!(ability.scan_code, Some(SCAN_2));

    // Titania hovering in Flight3D near an interact target emits [4] exit toggle instead of FlightFollow.
    let mut st_titania = AgentState::new_grounded([0.0, 1.5, 0.0]);
    st_titania.mode = MoveMode::Flight3D;
    st_titania.grounded = false;
    let cap_titania = CapabilitySnapshot {
        frame: FrameKind::Titania,
        frame_energy: 100.0,
        ..CapabilitySnapshot::default()
    };
    let mut pctx_interact = PolicyAdapterInput::new(&policy, &cap_titania);
    pctx_interact.near_interact = true;
    let exit_trig = run_policy_ability(&mut adapter, &st_titania, &long_corridor, None, &pctx_interact)
        .expect("Titania hovering near interact must emit [4] exit trigger");
    assert_eq!(exit_trig.scan_code, Some(SCAN_4));
    assert_eq!(exit_trig.reason, "titania_razorwing_exit");
}

#[test]
fn flight_follow_corridor_binary_search_finds_exact_furthest_clear_chord_before_wall() {
    // 60 m corridor along +Z with a full blocking wall placed at several distances (8, 18, 30, none).
    let path = make_corridor(vec![[0.0, 2.0, 0.0], [0.0, 2.0, 60.0]]);
    let ctrl = FlightFollowCorridor {
        scan_horizon_m: 48.0,
        sample_step_m: 1.0, // 48 samples -> exercises binary search depth cleanly
        ..FlightFollowCorridor::default()
    };

    for wall_z in [8.0f32, 18.0, 30.0] {
        let mut b = LandscapeGeometryBuilder::new();
        b.add_static_box([-4.0, -0.5, -2.0], [4.0, 0.0, 62.0]);
        b.add_static_box([-4.0, 6.0, -2.0], [4.0, 6.5, 62.0]);
        b.add_static_box([-4.0, 0.0, wall_z], [4.0, 6.0, wall_z + 1.0]);
        let geom = b.build();

        let dec = eval_flight(&ctrl, FlightKind::Archwing, [0.0, 2.0, 0.0], &path, Some(&geom));
        // Archwing capsule radius is 0.45 m, sample step 1.0 m -> furthest clear sample sits
        // in [wall_z - 1.5, wall_z - 0.45], never clipping through wall_z.
        assert!(
            dec.shortcut_target[2] < wall_z - 0.40 && dec.shortcut_target[2] >= wall_z - 2.0,
            "wall_z={wall_z}: expected furthest clear sample right before wall, got target={:?} (chord={})",
            dec.shortcut_target,
            dec.chord_dist_m
        );
        assert!(
            geom.capsule_sweep([0.0, 2.0, 0.0], dec.shortcut_target, FlightKind::Archwing.capsule())
                .is_none(),
            "wall_z={wall_z}: returned chord must be capsule-clear"
        );
        assert_eq!(
            matches!(dec.directive.action, TasAction::FlightThrust3D { boost: true, .. }),
            dec.chord_dist_m >= ctrl.boost_min_chord_m
        );
    }

    // Completely unobstructed 60 m hall: hits full 48 m scan horizon in 1 check.
    let mut open = LandscapeGeometryBuilder::new();
    open.add_static_box([-4.0, -0.5, -2.0], [4.0, 0.0, 62.0]);
    open.add_static_box([-4.0, 6.0, -2.0], [4.0, 6.5, 62.0]);
    let open_geom = open.build();
    let dec_open = eval_flight(&ctrl, FlightKind::Archwing, [0.0, 2.0, 0.0], &path, Some(&open_geom));
    assert!(
        (dec_open.chord_dist_m - 48.0).abs() < 0.5,
        "open corridor must reach full 48 m horizon, got {}",
        dec_open.chord_dist_m
    );
}

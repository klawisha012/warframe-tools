use std::collections::HashMap;
use std::sync::Mutex;

use wf_spatial::landscape::LandscapeGeometryBuilder;
use wf_spatial::local_3d::{audit_corridor_clips, SMOOTH_CLEARANCE_MIN_M};
use wf_spatial::navmesh::{
    mark_respawn_pits, plan_indoor_corridor, plan_indoor_navmesh, plan_indoor_navmesh_with_pricer,
    IndoorCorridorQuery, IndoorNavMesh, LinkCostFn, NavMeshBakeConfig, NavMeshQueryBackend,
    ParkourLinkKind, ParkourLinkSpec, StraightPathStep, AREA_PIT, DISALLOWED_LINK_COST,
};
use wf_spatial::physics::PhysicsModel;
use wf_spatial::physx::{DynamicObstacle, DynamicObstacleKind};
use wf_spatial::reachability::{ReachabilityCapabilities, ReachabilityTable};

struct FakeBackend {
    steps: Vec<StraightPathStep>,
    reached_goal: bool,
    links: HashMap<u32, ParkourLinkSpec>,
    marked_boxes: Vec<([f32; 3], [f32; 3], u8)>,
    observed_link_costs: Mutex<Vec<(u32, f32)>>,
}

impl FakeBackend {
    fn new(steps: Vec<StraightPathStep>, reached_goal: bool) -> Self {
        Self {
            steps,
            reached_goal,
            links: HashMap::new(),
            marked_boxes: Vec::new(),
            observed_link_costs: Mutex::new(Vec::new()),
        }
    }
}

impl NavMeshQueryBackend for FakeBackend {
    fn has_tile_at(&self, _pos: [f32; 3]) -> bool {
        true
    }

    fn find_straight_path(
        &self,
        _start: [f32; 3],
        _goal: [f32; 3],
        link_cost: LinkCostFn<'_>,
    ) -> Option<(Vec<StraightPathStep>, bool)> {
        let mut obs = self.observed_link_costs.lock().unwrap();
        for step in &self.steps {
            if step.is_offmesh_link {
                let c = link_cost(step.link_user_id, 1.0);
                obs.push((step.link_user_id, c));
            }
        }
        Some((self.steps.clone(), self.reached_goal))
    }

    fn mark_box_area(&mut self, lo: [f32; 3], hi: [f32; 3], area: u8) {
        self.marked_boxes.push((lo, hi, area));
    }

    fn link_meta(&self, user_id: u32) -> Option<ParkourLinkSpec> {
        self.links.get(&user_id).copied()
    }
}

#[test]
fn mark_respawn_pits_forwards_area_pit_for_each_aabb() {
    let mut backend = FakeBackend::new(Vec::new(), true);
    let pits = [
        ([1.0, -2.0, -1.0], [4.0, 2.0, 1.0]),
        ([8.0, -3.0, 2.0], [12.0, 1.5, 6.0]),
    ];

    mark_respawn_pits(&mut backend, &pits);

    assert_eq!(backend.marked_boxes.len(), 2);
    assert_eq!(backend.marked_boxes[0], (pits[0].0, pits[0].1, AREA_PIT));
    assert_eq!(backend.marked_boxes[1], (pits[1].0, pits[1].1, AREA_PIT));
}

#[test]
fn offmesh_steps_set_jumps_and_invoke_dynamic_pricer() {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -5.0], [16.0, 0.0, 5.0]);
    b.add_static_box([6.0, 3.2, -4.0], [15.0, 3.6, 4.0]);
    let geom = b.build();

    let steps = vec![
        StraightPathStep { pos: [1.0, 0.0, 0.0], is_offmesh_link: false, link_user_id: 0 },
        StraightPathStep { pos: [5.0, 0.0, 0.0], is_offmesh_link: true, link_user_id: 42 },
        StraightPathStep { pos: [7.0, 3.6, 0.0], is_offmesh_link: false, link_user_id: 0 },
        StraightPathStep { pos: [12.0, 3.6, 0.0], is_offmesh_link: true, link_user_id: 99 },
        StraightPathStep { pos: [14.0, 3.6, 0.0], is_offmesh_link: false, link_user_id: 0 },
    ];
    let mut backend = FakeBackend::new(steps, true);
    backend.links.insert(
        42,
        ParkourLinkSpec {
            start: [5.0, 0.0, 0.0],
            end: [7.0, 3.6, 0.0],
            dy: 3.6,
            dxz: 2.0,
            kind: ParkourLinkKind::Climb,
            bidirectional: false,
            user_id: 42,
            apex_y_m: 4.05,
            ceiling_h_m: 8.0,
            launch_pitch_rad: 1.0,
            wall_pos: None,
            wall_normal_xz: None,
        },
    );

    fn custom_pricer(spec: &ParkourLinkSpec, _reach: &ReachabilityTable) -> Option<f32> {
        (spec.user_id == 42).then_some(1.25)
    }

    let reach = ReachabilityTable::default_calibrated();
    let path = plan_indoor_navmesh_with_pricer(
        &backend,
        &geom,
        [1.0, 0.0, 0.0],
        [14.0, 3.6, 0.0],
        reach,
        custom_pricer,
        false,
    )
    .expect("must return Local3DPath");

    assert!(path.reached_goal);
    assert!(!path.partial);
    assert_eq!(path.expanded_nodes, 5);
    assert_eq!(path.pts.len(), 5);
    assert_eq!(path.jumps, vec![false, true, false, true]);

    {
        let observed = backend.observed_link_costs.lock().unwrap();
        let expected_m = 1.25 * reach.ground_speed_eff().max(4.0);
        assert_eq!(observed.len(), 2);
        assert_eq!(observed[0].0, 42);
        assert!((observed[0].1 - expected_m).abs() < 1e-3);
        assert_eq!(observed[1], (99, DISALLOWED_LINK_COST));
    }

    let path_default =
        plan_indoor_navmesh(&backend, &geom, [1.0, 0.0, 0.0], [14.0, 3.6, 0.0], reach, false)
            .expect("default facade must return Local3DPath");
    assert_eq!(path_default.jumps, vec![false, true, false, true]);
}

#[test]
fn wide_hallway_corners_center_to_smooth_clearance_zero_clips() {
    // 6 m wide hallway along X (z in [-3, +3]) with a single side wall at z = -3.0.
    // Raw Detour straight-path hugs the wall at z = -2.62 (0.38 m clearance).
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -4.0], [14.0, 0.0, 4.0]); // floor
    b.add_static_box([-2.0, 0.0, -4.0], [14.0, 4.0, -3.0]); // south wall at z = -3.0
    b.add_static_box([-2.0, 0.0, 3.0], [14.0, 4.0, 4.0]);   // north wall at z = +3.0
    let geom = b.build();

    let steps = vec![
        StraightPathStep { pos: [0.0, 0.0, 0.0], is_offmesh_link: false, link_user_id: 0 },
        StraightPathStep { pos: [6.0, 0.0, -2.62], is_offmesh_link: false, link_user_id: 0 },
        StraightPathStep { pos: [12.0, 0.0, 0.0], is_offmesh_link: false, link_user_id: 0 },
    ];
    let backend = FakeBackend::new(steps, true);
    let reach = ReachabilityTable::default_calibrated();

    let path = plan_indoor_navmesh(&backend, &geom, [0.0, 0.0, 0.0], [12.0, 0.0, 0.0], reach, false)
        .expect("must return corridor");

    let mid = path.pts[1];
    let mid_clr = geom.point_distance([mid[0], mid[1] + 0.90, mid[2]], 1.5);
    assert!(
        mid_clr >= SMOOTH_CLEARANCE_MIN_M - 0.02,
        "corner should be centered away from wall to >= {:.2}m, got {:.2}m (pt={:?})",
        SMOOTH_CLEARANCE_MIN_M,
        mid_clr,
        mid
    );
    assert!(audit_corridor_clips(&geom, &path.pts, &path.jumps).is_empty());
}

#[test]
fn narrow_doorway_remains_passable_without_clipping() {
    // 1.0 m wide doorway centered at z = 0 (jambs at z = -0.50 and z = +0.50, x in [4.8, 5.2]).
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-1.0, -0.5, -4.0], [11.0, 0.0, 4.0]); // floor
    b.add_static_box([4.8, 0.0, -4.0], [5.2, 3.5, -0.50]);  // left jamb
    b.add_static_box([4.8, 0.0, 0.50], [5.2, 3.5, 4.0]);    // right jamb
    let geom = b.build();

    let steps = vec![
        StraightPathStep { pos: [1.0, 0.0, 0.0], is_offmesh_link: false, link_user_id: 0 },
        StraightPathStep { pos: [5.0, 0.0, 0.0], is_offmesh_link: false, link_user_id: 0 },
        StraightPathStep { pos: [9.0, 0.0, 0.0], is_offmesh_link: false, link_user_id: 0 },
    ];
    let backend = FakeBackend::new(steps, true);
    let reach = ReachabilityTable::default_calibrated();

    let path = plan_indoor_navmesh(&backend, &geom, [1.0, 0.0, 0.0], [9.0, 0.0, 0.0], reach, false)
        .expect("narrow doorway must remain passable");

    assert_eq!(path.pts.len(), 3);
    assert!(path.pts[1][2].abs() < 0.14, "must stay centered in 1.0m doorway: {:?}", path.pts[1]);
    assert!(audit_corridor_clips(&geom, &path.pts, &path.jumps).is_empty());
}

#[test]
fn flight_los_shortcuts_open_air_and_respects_walls() {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -6.0], [16.0, 0.0, 6.0]); // open floor, no ceiling/walls
    let open_geom = b.build();

    let detour = vec![
        StraightPathStep { pos: [0.0, 0.0, 0.0], is_offmesh_link: false, link_user_id: 0 },
        StraightPathStep { pos: [4.0, 0.0, 4.0], is_offmesh_link: false, link_user_id: 0 },
        StraightPathStep { pos: [8.0, 0.0, 4.0], is_offmesh_link: false, link_user_id: 0 },
        StraightPathStep { pos: [12.0, 0.0, 0.0], is_offmesh_link: false, link_user_id: 0 },
    ];
    let backend = FakeBackend::new(detour.clone(), true);
    let reach = ReachabilityTable::default_calibrated();

    let flight_path =
        plan_indoor_navmesh(&backend, &open_geom, [0.0, 0.0, 0.0], [12.0, 0.0, 0.0], reach, true)
            .expect("flight path");
    assert_eq!(flight_path.pts.len(), 2, "open air should shortcut directly to goal");

    // Now place a solid wall across x = 6.0 blocking direct flight.
    let mut b2 = LandscapeGeometryBuilder::new();
    b2.add_static_box([-2.0, -0.5, -6.0], [16.0, 0.0, 6.0]);
    b2.add_static_box([5.5, 0.0, -2.0], [6.5, 5.0, 2.5]);
    let walled_geom = b2.build();

    let blocked_path =
        plan_indoor_navmesh(&backend, &walled_geom, [0.0, 0.0, 0.0], [12.0, 0.0, 0.0], reach, true)
            .expect("walled flight path");
    assert!(
        blocked_path.pts.len() >= 3,
        "must NOT shortcut through a solid wall: {:?}",
        blocked_path.pts
    );
}

#[test]
fn repro_angled_doorway_entry_centers_away_from_jamb() {
    // L-shaped approach into a 2.4 m wide doorway at z = 5.0 (x in [-1.2, 1.2]), matching images 2, 3, 5.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-6.0, -0.5, -1.0], [6.0, 0.0, 14.0]); // floor
    b.add_static_box([-6.0, 0.0, 4.7], [-1.2, 4.0, 5.3]);   // left wall + jamb
    b.add_static_box([1.2, 0.0, 4.7], [6.0, 4.0, 5.3]);     // right wall + jamb
    let geom = b.build();

    // Detour's funnel string-pull from a corner beside the doorway (matching images 2, 3, 5)
    // hugs the inner jamb corner at x = -0.80, z = 4.65 (clr = 0.40 m).
    let start = [-2.0, 0.0, 4.35]; // 0.35 m from the wall at z = 4.7 (corner beside doorway!)
    let funnel_steps = vec![
        StraightPathStep { pos: start, is_offmesh_link: false, link_user_id: 0 },
        StraightPathStep { pos: [-0.80, 0.0, 4.65], is_offmesh_link: false, link_user_id: 0 },
        StraightPathStep { pos: [-0.80, 0.0, 5.35], is_offmesh_link: false, link_user_id: 0 },
        StraightPathStep { pos: [0.0, 0.0, 12.0], is_offmesh_link: false, link_user_id: 0 },
    ];
    let backend = FakeBackend::new(funnel_steps, true);
    let reach = ReachabilityTable::default_calibrated();
    let path = plan_indoor_navmesh(&backend, &geom, start, [0.0, 0.0, 12.0], reach, false)
        .expect("angled doorway path");

    for p in &path.pts {
        if (p[2] - 5.0).abs() <= 0.6 {
            let clr = geom.point_distance([p[0], p[1] + 1.0, p[2]], 2.0);
            assert!(
                clr >= 0.70,
                "doorway waypoint {:?} hugs jamb (clearance {:.2} m < 0.70 m); full pts={:?}",
                p,
                clr,
                path.pts
            );
        }
    }
}

#[test]
fn corner_start_separation_rejects_wall_clipping_sep() {
    // Narrow lane between north wall (z = 4.0) and a pillar (x in [0.6, 1.2], z in [2.2, 3.10]).
    // Start at z = 3.58 has 0.42 m clearance (< 0.50 m trigger, >= 0.36 m tight capsule), so the
    // raw lane pts[0] -> pts[1] is clear (0.42 m to wall, 0.48 m to pillar), while pushing `sep`
    // in -Z to z = 3.20 makes `sep -> pts[1]` clip the pillar at (0.6, 3.10).
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-4.0, -0.5, -4.0], [12.0, 0.0, 6.0]); // floor
    b.add_static_box([-4.0, 0.0, 4.0], [12.0, 4.0, 5.0]);   // north wall at z = 4.0
    b.add_static_box([0.6, 0.0, 2.2], [1.2, 4.0, 3.10]);    // pillar flanking the lane
    let geom = b.build();

    let steps = vec![
        StraightPathStep { pos: [0.0, 0.0, 3.58], is_offmesh_link: false, link_user_id: 0 },
        StraightPathStep { pos: [2.0, 0.0, 3.58], is_offmesh_link: false, link_user_id: 0 },
        StraightPathStep { pos: [6.0, 0.0, 3.58], is_offmesh_link: false, link_user_id: 0 },
    ];
    let backend = FakeBackend::new(steps, true);
    let reach = ReachabilityTable::default_calibrated();

    let path = plan_indoor_navmesh(&backend, &geom, [0.0, 0.0, 3.58], [6.0, 0.0, 3.58], reach, false)
        .expect("must return corridor");

    let clips = audit_corridor_clips(&geom, &path.pts, &path.jumps);
    assert!(
        clips.is_empty(),
        "corner-start separation must not introduce wall clips; clips={:?}, pts={:?}",
        clips,
        path.pts
    );
}

#[test]
fn plan_indoor_corridor_uses_baked_navmesh_primary_with_zero_clips() {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -4.0], [18.0, 0.0, 4.0]); // floor
    b.add_static_box([-2.0, 0.0, -4.0], [18.0, 4.0, -3.0]); // south wall
    b.add_static_box([-2.0, 0.0, 3.0], [18.0, 4.0, 4.0]);   // north wall
    let geom = b.build();

    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach)
        .expect("bake indoor navmesh");
    assert!(nav.baked_tile_count() > 0);

    let path = plan_indoor_corridor(&IndoorCorridorQuery {
        geom: &geom,
        navmesh: Some(&nav),
        start: [1.0, 0.0, 0.0],
        goal: [15.0, 0.0, 0.0],
        dynamics: &[],
        pits: &[],
        reach,
        allow_flight_los: false,
        sheer_climb_max_dy: 14.0,
    })
    .expect("baked navmesh must return corridor");

    assert!(path.reached_goal && !path.partial, "expected full navmesh corridor: {:?}", path);
    assert!(path.pts.len() >= 2);
    assert!(audit_corridor_clips(&geom, &path.pts, &path.jumps).is_empty());
}

#[test]
fn plan_indoor_corridor_falls_back_to_local_3d_when_navmesh_none_or_unbaked() {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -4.0], [18.0, 0.0, 4.0]); // floor
    b.add_static_box([-2.0, 0.0, -4.0], [18.0, 4.0, -3.0]); // south wall
    b.add_static_box([-2.0, 0.0, 3.0], [18.0, 4.0, 4.0]);   // north wall
    let geom = b.build();

    let reach = ReachabilityTable::default_calibrated();

    let path_none = plan_indoor_corridor(&IndoorCorridorQuery {
        geom: &geom,
        navmesh: None,
        start: [1.0, 0.0, 0.0],
        goal: [15.0, 0.0, 0.0],
        dynamics: &[],
        pits: &[],
        reach,
        allow_flight_los: false,
        sheer_climb_max_dy: 14.0,
    })
    .expect("None navmesh must fall back to Local 3D PhysX Router");
    assert!(path_none.reached_goal && !path_none.partial);
    assert!(audit_corridor_clips(&geom, &path_none.pts, &path_none.jumps).is_empty());

    let unbaked_nav = IndoorNavMesh::new(&geom, NavMeshBakeConfig::default())
        .expect("empty unbaked navmesh");
    assert_eq!(unbaked_nav.baked_tile_count(), 0);

    let path_unbaked = plan_indoor_corridor(&IndoorCorridorQuery {
        geom: &geom,
        navmesh: Some(&unbaked_nav),
        start: [1.0, 0.0, 0.0],
        goal: [15.0, 0.0, 0.0],
        dynamics: &[],
        pits: &[],
        reach,
        allow_flight_los: false,
        sheer_climb_max_dy: 14.0,
    })
    .expect("unbaked navmesh must fall back to Local 3D PhysX Router");
    assert!(path_unbaked.reached_goal && !path_unbaked.partial);
    assert!(audit_corridor_clips(&geom, &path_unbaked.pts, &path_unbaked.jumps).is_empty());
}

#[test]
fn plan_indoor_corridor_retries_sheer_shaft_climb_when_above_ground_cap() {
    // Lower floor at y = 0.0, upper balcony at y = 9.0 (dy = 9.0 > 7.8 m ground parkour cap).
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-4.0, -0.5, -4.0], [10.0, 0.0, 4.0]); // lower floor
    b.add_static_box([3.0, 8.5, -4.0], [10.0, 9.0, 4.0]);   // upper balcony at y = 9.0
    let geom = b.build();

    let reach = ReachabilityTable::build(
        &PhysicsModel::default(),
        ReachabilityCapabilities {
            allow_void_sling: true,
            ..ReachabilityCapabilities::default()
        },
    );

    let capped = plan_indoor_corridor(&IndoorCorridorQuery {
        geom: &geom,
        navmesh: None,
        start: [0.0, 0.0, 0.0],
        goal: [6.0, 9.0, 0.0],
        dynamics: &[],
        pits: &[],
        reach: &reach,
        allow_flight_los: false,
        sheer_climb_max_dy: 7.8,
    });
    assert!(
        capped.as_ref().is_none_or(|p| p.partial),
        "with sheer_climb_max_dy=7.8, a +9m sheer shaft should not be reached in one hop: {:?}",
        capped
    );

    let climbed = plan_indoor_corridor(&IndoorCorridorQuery {
        geom: &geom,
        navmesh: None,
        start: [0.0, 0.0, 0.0],
        goal: [6.0, 9.0, 0.0],
        dynamics: &[],
        pits: &[],
        reach: &reach,
        allow_flight_los: false,
        sheer_climb_max_dy: 14.0,
    })
    .expect("sheer-shaft retry with sheer_climb_max_dy=14.0 must reach balcony");
    assert!(
        climbed.reached_goal && !climbed.partial,
        "expected full sheer-shaft climb corridor: {:?}",
        climbed
    );
    assert!(climbed.jumps.iter().any(|&j| j), "sheer climb must mark jump segment");
}

#[test]
fn plan_indoor_corridor_relaxes_pits_when_pit_seals_only_exit() {
    // Single 4 m wide corridor sealed across its full width by a RespawnPit AABB.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -3.0], [16.0, 0.0, 3.0]); // floor
    b.add_static_box([-2.0, 0.0, -3.0], [16.0, 4.0, -2.0]); // south wall
    b.add_static_box([-2.0, 0.0, 2.0], [16.0, 4.0, 3.0]);   // north wall
    let geom = b.build();

    let pits = [([6.0, -1.0, -2.5], [8.5, 3.0, 2.5])];
    let reach = ReachabilityTable::default_calibrated();

    let path = plan_indoor_corridor(&IndoorCorridorQuery {
        geom: &geom,
        navmesh: None,
        start: [1.0, 0.0, 0.0],
        goal: [13.0, 0.0, 0.0],
        dynamics: &[],
        pits: &pits,
        reach,
        allow_flight_los: false,
        sheer_climb_max_dy: 14.0,
    })
    .expect("pit-relaxed retry must return corridor");

    assert!(
        path.reached_goal && !path.partial,
        "pit covering the only exit must not seal room into partial path: {:?}",
        path
    );
}

#[test]
fn plan_indoor_corridor_relaxes_dynamics_when_tall_pillar_seals_only_exit() {
    // Single 3 m wide corridor sealed across its full width by a dynamic TallPillar.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -2.5], [16.0, 0.0, 2.5]); // floor
    b.add_static_box([-2.0, 0.0, -2.5], [16.0, 4.0, -1.5]); // south wall
    b.add_static_box([-2.0, 0.0, 1.5], [16.0, 4.0, 2.5]);   // north wall
    let geom = b.build();

    let dynamics = [DynamicObstacle {
        lo: [6.0, 0.0, -2.0],
        hi: [8.0, 4.0, 2.0],
        kind: DynamicObstacleKind::TallPillar,
        pose: None,
        shape: None,
    }];
    let reach = ReachabilityTable::default_calibrated();

    let path = plan_indoor_corridor(&IndoorCorridorQuery {
        geom: &geom,
        navmesh: None,
        start: [1.0, 0.0, 0.0],
        goal: [13.0, 0.0, 0.0],
        dynamics: &dynamics,
        pits: &[],
        reach,
        allow_flight_los: false,
        sheer_climb_max_dy: 14.0,
    })
    .expect("dynamic-relaxed retry must return corridor");

    assert!(
        path.reached_goal && !path.partial,
        "dynamic TallPillar sealing the only exit must trigger static retry: {:?}",
        path
    );
}

#[test]
fn plan_indoor_corridor_routes_around_partition_wall_strictly_via_navmesh_zero_clips() {
    // Room with a solid partition wall at x=9..10 (z=-6..3) and wide open passage at z=3..8.
    let mut b_wall = LandscapeGeometryBuilder::new();
    b_wall.add_static_box([-2.0, -0.5, -8.0], [20.0, 0.0, 8.0]);
    b_wall.add_static_box([9.0, 0.0, -6.0], [10.0, 4.0, 3.0]);
    let geom_wall = b_wall.build();
    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom_wall, NavMeshBakeConfig::default(), reach)
        .expect("partition room navmesh must bake");

    let path = plan_indoor_corridor(&IndoorCorridorQuery {
        geom: &geom_wall,
        navmesh: Some(&nav),
        start: [1.0, 0.0, 0.0],
        goal: [17.0, 0.0, 0.0],
        dynamics: &[],
        pits: &[],
        reach,
        allow_flight_los: false,
        sheer_climb_max_dy: 14.0,
    })
    .expect("navmesh must route around partition wall");

    assert!(path.reached_goal && !path.partial);
    assert!(
        !path.segments.is_empty(),
        "must route strictly through IndoorNavMesh (not plan_local_3d fallback)"
    );
    let clips = audit_corridor_clips(&geom_wall, &path.pts, &path.jumps);
    assert!(
        clips.is_empty(),
        "plan_indoor_corridor must produce 0 wall_clips, got {clips:?} on {:?}",
        path.pts
    );
}

#[test]
fn plan_indoor_corridor_avoids_dynamic_tall_pillar_strictly_via_navmesh() {
    // Open room where static IndoorNavMesh would otherwise route straight along z = 0.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -8.0], [20.0, 0.0, 8.0]);
    let geom = b.build();
    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach)
        .expect("open floor navmesh must bake");

    // Live TallPillar rises directly across z = -2.5..2.5 at x = 8.5..10.5.
    let dynamics = [DynamicObstacle {
        lo: [8.5, 0.0, -2.5],
        hi: [10.5, 4.0, 2.5],
        kind: DynamicObstacleKind::TallPillar,
        pose: None,
        shape: None,
    }];

    let path = plan_indoor_corridor(&IndoorCorridorQuery {
        geom: &geom,
        navmesh: Some(&nav),
        start: [1.0, 0.0, 0.0],
        goal: [17.0, 0.0, 0.0],
        dynamics: &dynamics,
        pits: &[],
        reach,
        allow_flight_los: false,
        sheer_climb_max_dy: 14.0,
    })
    .expect("must detour around dynamic TallPillar via IndoorNavMesh");

    assert!(path.reached_goal && !path.partial);
    assert!(
        !path.segments.is_empty(),
        "must avoid dynamic TallPillar strictly via IndoorNavMesh (never silent plan_local_3d)"
    );
    // Verify no segment passes through the TallPillar footprint x=[8.5..10.5], z=[-2.5..2.5].
    for (idx, w) in path.pts.windows(2).enumerate() {
        if path.jumps.get(idx).copied().unwrap_or(false) {
            continue;
        }
        let mut hit = false;
        for s in 0..=20 {
            let t = s as f32 / 20.0;
            let x = w[0][0] + (w[1][0] - w[0][0]) * t;
            let z = w[0][2] + (w[1][2] - w[0][2]) * t;
            if (8.5..=10.5).contains(&x) && (-2.5..=2.5).contains(&z) {
                hit = true;
                break;
            }
        }
        assert!(
            !hit,
            "corridor segment {idx} {:?} -> {:?} clipped dynamic TallPillar (full path {:?})",
            w[0], w[1], path.pts
        );
    }
}

#[test]
fn indoor_navmesh_link_meta_callback_does_not_deadlock_with_concurrent_writer() {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    };
    use std::time::Duration;

    // Two-level ledge scene so bake_all generates off-mesh parkour links and Detour invokes cost_fn.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-4.0, -0.5, -4.0], [4.0, 0.0, 4.0]); // lower floor
    b.add_static_box([5.0, 2.5, -4.0], [12.0, 3.0, 4.0]); // upper ledge
    let geom = b.build();
    let reach = ReachabilityTable::default_calibrated();
    let nav = Arc::new(
        IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach)
            .expect("two-ledge navmesh must bake"),
    );

    let (cb_entered_tx, cb_entered_rx) = mpsc::channel::<()>();
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let fired = Arc::new(AtomicBool::new(false));

    let nav_w = Arc::clone(&nav);
    std::thread::spawn(move || {
        if cb_entered_rx.recv().is_ok() {
            nav_w.mark_pits(&[([100.0, -1.0, 100.0], [101.0, 1.0, 101.0])]);
        }
    });

    let nav_r = Arc::clone(&nav);
    let fired_r = Arc::clone(&fired);
    std::thread::spawn(move || {
        let _ = nav_r.find_straight_path([0.0, 0.0, 0.0], [8.0, 3.0, 0.0], &|uid, _| {
            if !fired_r.swap(true, Ordering::AcqRel) {
                let _ = cb_entered_tx.send(());
                // Give writer thread time to block on `inner.write()` before re-entering `link_meta`.
                std::thread::sleep(Duration::from_millis(40));
            }
            let _ = nav_r.link_meta(uid);
            1.0
        });
        let _ = done_tx.send(());
    });

    done_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("DEADLOCK: link_meta inside find_straight_path callback blocked on concurrent writer");
    assert!(fired.load(Ordering::Acquire), "expected Detour to invoke off-mesh link cost callback");
}

#[test]
fn indoor_navmesh_offmesh_link_cost_is_never_sub_euclidean() {
    // Repro from Ukko replay tas_1796592268736 route v14:
    // Off-mesh Vault/GapLeap links priced at airborne BulletJump speed (~21 m/s) multiplied by
    // ground_speed_eff (~10 m/s) produced meter-equivalent costs < Euclidean distance (e.g. 8 m
    // for a 14 m link), violating Detour's heuristic admissibility and pulling routes 14 m sideways
    // into side balconies just to chain off-mesh links instead of walking straight.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-4.0, -0.5, -4.0], [20.0, 0.0, 4.0]);
    let geom = b.build();

    let steps = vec![
        StraightPathStep { pos: [0.0, 0.0, 0.0], is_offmesh_link: true, link_user_id: 77 },
        StraightPathStep { pos: [14.0, 0.0, 0.0], is_offmesh_link: false, link_user_id: 0 },
    ];
    let mut backend = FakeBackend::new(steps, true);
    backend.links.insert(
        77,
        ParkourLinkSpec {
            start: [0.0, 0.0, 0.0],
            end: [14.0, 0.0, 0.0],
            dy: 0.0,
            dxz: 14.0,
            kind: ParkourLinkKind::Vault,
            bidirectional: false,
            user_id: 77,
            apex_y_m: 1.5,
            ceiling_h_m: 8.0,
            launch_pitch_rad: 0.3,
            wall_pos: None,
            wall_normal_xz: None,
        },
    );
    let reach = ReachabilityTable::default_calibrated();
    let _ = plan_indoor_navmesh(&backend, &geom, [0.0, 0.0, 0.0], [14.0, 0.0, 0.0], reach, false)
        .expect("must return corridor");

    let recorded = backend.observed_link_costs.lock().unwrap();
    let &(_, cost) = recorded
        .iter()
        .find(|&&(id, _)| id == 77)
        .expect("must query cost for link 77");
    assert!(
        cost >= 14.0,
        "14 m off-mesh Vault link must never cost less than its Euclidean distance (got {:.2} m < 14.0 m)",
        cost
    );
}

#[test]
fn nav_v2_bake_config_defaults_and_parallel_multi_tile_bake_preserve_narrow_doorway_and_links() {
    let cfg = NavMeshBakeConfig::default();
    assert!((cfg.agent_radius_m - 0.42).abs() < 1e-4, "agent_radius_m={}", cfg.agent_radius_m);
    assert!((cfg.agent_max_climb_m - 0.75).abs() < 1e-4, "agent_max_climb_m={}", cfg.agent_max_climb_m);
    assert!((cfg.agent_height_m - 1.05).abs() < 1e-4, "agent_height_m={}", cfg.agent_height_m);
    assert!((cfg.agent_max_slope_deg - 50.0).abs() < 1e-4, "agent_max_slope_deg={}", cfg.agent_max_slope_deg);

    // 3-tile corridor (60 m along X) with a narrow 1.10 m doorway at x=20 and an elevated balcony at x=46, y=3.5.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([0.0, -0.5, -4.0], [44.0, 0.0, 4.0]); // lower floor spanning 3 tiles
    b.add_static_box([19.8, 0.0, -4.0], [20.2, 3.5, -0.55]); // south doorway jamb (1.10 m gap)
    b.add_static_box([19.8, 0.0, 0.55], [20.2, 3.5, 4.0]);   // north doorway jamb
    b.add_static_box([45.0, 3.0, -4.0], [56.0, 3.5, 4.0]);   // elevated balcony (+3.5 m, requires Parkour Climb)
    let geom = b.build();

    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom, cfg, reach).expect("parallel bake_all must succeed");
    assert!(nav.baked_tile_count() >= 3, "expected >= 3 baked tiles, got {}", nav.baked_tile_count());

    // Must connect across tiles through the 1.10 m doorway and climb up onto the +3.5 m balcony.
    let path = plan_indoor_navmesh(&nav, &geom, [2.0, 0.0, 0.0], [52.0, 3.5, 0.0], reach, false)
        .expect("parallel navmesh must route through 1.10 m doorway and up balcony");
    assert!(path.reached_goal && !path.partial, "expected full route to balcony: {:?}", path);
    assert!(path.jumps.iter().any(|&j| j), "expected parkour climb jump onto balcony: {:?}", path);

    // Priority batch followed by remaining batch via bake_tiles_parallel must also mount everything cleanly.
    let nav_staged = IndoorNavMesh::new(&geom, cfg).expect("empty navmesh");
    let grid = nav_staged.tile_grid(&geom);
    let mid = grid.len() / 2;
    let mounted_a = nav_staged.bake_tiles_parallel(&geom, &grid[..mid], reach);
    let mounted_b = nav_staged.bake_tiles_parallel(&geom, &grid[mid..], reach);
    assert!(mounted_a + mounted_b >= 3);
    assert!(nav_staged.has_tile_at([2.0, 0.0, 0.0]));
    assert!(nav_staged.has_tile_at([52.0, 3.5, 0.0]));
}

#[test]
fn clearance_biased_funnel_centers_doorway_pulls_wide_corner_and_populates_segment_metadata() {
    use wf_spatial::navmesh::CorridorEdgeKind;

    // L-shaped 6 m wide hallway turning 90 deg at x=12 into +Z, passing through a 1.4 m doorway
    // at z=10 (x in [11.3, 12.7]), then under a 1.40 m low crouch vent at z=14..17.
    let mut b = LandscapeGeometryBuilder::new();
    // Floor covering the whole L-shape: east wing x=[0..15], z=[-3..3]; north wing x=[9..15], z=[3..22]
    b.add_static_box([0.0, -0.5, -3.5], [15.5, 0.0, 3.5]);
    b.add_static_box([8.5, -0.5, 3.0], [15.5, 0.0, 22.0]);
    // Outer walls (6 m tall — above 4.5 m vault cap so route walks around the L-corner).
    b.add_static_box([0.0, 0.0, -3.5], [15.5, 6.0, -3.0]);  // south wall
    b.add_static_box([0.0, 0.0, 3.0], [9.0, 6.0, 3.5]);     // inner corner north-west wall
    b.add_static_box([8.5, 0.0, 3.0], [9.0, 6.0, 22.0]);    // west wall of north wing
    b.add_static_box([15.0, 0.0, -3.5], [15.5, 6.0, 22.0]); // east wall
    // 1.4 m doorway at z=9.8..10.2 centered at x=12.0 (opening x in [11.3, 12.7])
    b.add_static_box([9.0, 0.0, 9.8], [11.3, 6.0, 10.2]);
    b.add_static_box([12.7, 0.0, 9.8], [15.0, 6.0, 10.2]);
    // Low crouch vent ceiling at y=1.40 over z=14..17, plus room roof at y=6.0 so the vent is
    // genuinely enclosed (cannot jump onto the outside roof above an indoor corridor).
    b.add_static_box([9.0, 1.40, 14.0], [15.0, 6.0, 17.0]);
    b.add_static_box([0.0, 5.8, -3.5], [15.5, 6.3, 22.0]);
    let geom = b.build();

    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach)
        .expect("L-hallway + doorway + vent must bake");

    let path = plan_indoor_navmesh(&nav, &geom, [2.0, 0.0, 0.0], [12.0, 0.0, 20.0], reach, false)
        .expect("must route through L-corner, doorway, and low vent");

    assert!(path.reached_goal && !path.partial, "expected full path: {:?}", path);
    assert_eq!(path.segments.len(), path.pts.len() - 1, "one CorridorSegment per polyline segment");
    assert_eq!(path.jumps.len(), path.segments.len());
    // All non-LowVent walking segments must pass standing audit_corridor_clips; LowVent segments
    // must pass crouch-height capsule sweep (standing 1.68 m capsule hits the 1.40 m vent ceiling).
    let clips = audit_corridor_clips(&geom, &path.pts, &path.jumps);
    let wall_clips: Vec<_> = clips
        .into_iter()
        .filter(|&(idx, _, _)| path.segments[idx].edge_kind != CorridorEdgeKind::LowVent)
        .collect();
    assert!(
        wall_clips.is_empty(),
        "clearance-biased funnel must have 0 static wall clips: clips={wall_clips:?} pts={:?} segs={:?}",
        path.pts,
        path.segments
    );
    for (idx, seg) in path.segments.iter().enumerate() {
        if seg.edge_kind == CorridorEdgeKind::LowVent {
            let crouch = wf_spatial::physx::Capsule { radius: 0.36, height: 0.75 };
            let a = path.pts[idx];
            let b = path.pts[idx + 1];
            assert!(
                geom.capsule_sweep([a[0], a[1] + 0.25, a[2]], [b[0], b[1] + 0.25, b[2]], crouch).is_none(),
                "LowVent segment {idx} must be clear for crouch capsule: {:?} -> {:?}",
                a,
                b
            );
        }
    }

    // Wide L-corner interior vertices (before doorway z < 8.5) must stay well clear of walls (>= 0.85 m).
    for &p in &path.pts[1..path.pts.len() - 1] {
        if p[2] < 8.5 {
            let clr = geom.point_distance([p[0], p[1] + 0.90, p[2]], 3.0);
            assert!(
                clr >= 0.85,
                "wide L-corner waypoint {:?} should be pulled >= 0.85 m off corner, got {:.2} m (pts={:?})",
                p, clr, path.pts
            );
        }
    }

    // Must cross doorway near x=12.0 center.
    let mut crossed_door = false;
    for w in path.pts.windows(2) {
        if (w[0][2] <= 10.0 && w[1][2] >= 10.0) || (w[0][2] >= 10.0 && w[1][2] <= 10.0) {
            let t = (10.0 - w[0][2]) / (w[1][2] - w[0][2]).max(1e-4);
            let x_at_door = w[0][0] + (w[1][0] - w[0][0]) * t;
            assert!(
                (x_at_door - 12.0).abs() <= 0.30,
                "doorway crossing should be dead-center near x=12.0, got x={x_at_door:.2}"
            );
            crossed_door = true;
        }
    }
    assert!(crossed_door, "path must cross doorway plane z=10");

    // Metadata checks: LowVent detected under 1.40 m ceiling, turn angle > 0.5 rad at 90-deg corner, final turn == 0.
    assert!(
        path.segments.iter().any(|s| s.edge_kind == CorridorEdgeKind::LowVent && s.ceiling_h_m < 1.65),
        "must emit LowVent segment with ceiling_h_m < 1.65: {:?}",
        path.segments
    );
    assert!(
        path.segments.iter().any(|s| s.turn_angle_rad > 0.5),
        "90-deg hallway corner must populate non-trivial turn_angle_rad: {:?}",
        path.segments
    );
    assert_eq!(path.segments.last().unwrap().turn_angle_rad, 0.0);
    assert!(
        path.segments.iter().all(|s| s.portal_width_m.is_finite() && s.portal_width_m > 0.0),
        "every segment must have finite positive portal_width_m: {:?}",
        path.segments
    );
}

#[test]
fn offmesh_parkour_segment_emits_typed_edge_kind_and_link_user_id() {
    use wf_spatial::navmesh::CorridorEdgeKind;

    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-4.0, -0.5, -4.0], [4.0, 0.0, 4.0]); // lower floor
    b.add_static_box([5.0, 2.8, -4.0], [12.0, 3.3, 4.0]);  // upper balcony (+3.3 m)
    let geom = b.build();

    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach)
        .expect("balcony scene must bake");
    let path = plan_indoor_navmesh(&nav, &geom, [0.0, 0.0, 0.0], [9.0, 3.3, 0.0], reach, false)
        .expect("must climb onto balcony via off-mesh link");

    assert!(path.reached_goal && !path.partial);
    assert_eq!(path.segments.len(), path.jumps.len());
    let parkour_seg = path
        .segments
        .iter()
        .enumerate()
        .find(|(_, s)| matches!(s.edge_kind, CorridorEdgeKind::Parkour(ParkourLinkKind::Climb)));
    assert!(
        parkour_seg.is_some(),
        "climb transition must emit CorridorEdgeKind::Parkour(Climb): {:?}",
        path.segments
    );
    let (idx, seg) = parkour_seg.unwrap();
    assert!(path.jumps[idx], "parkour segment must set jumps[idx] = true");
    assert!(seg.link_user_id.is_some(), "parkour segment must carry link_user_id");
}

#[test]
fn plan_indoor_corridor_strict_navmesh_handles_popup_door_pit_and_never_cascades_to_local_3d() {
    // Wide open room x=[-2..20], z=[-8..8] so IndoorNavMesh has baked tiles at start.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -8.0], [20.0, 0.0, 8.0]);
    let geom = b.build();
    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach)
        .expect("open room must bake");

    // 1) PopUpBarrier across centerline -> skirted strictly via IndoorNavMesh (`!segments.is_empty()`).
    let popup = [DynamicObstacle {
        lo: [8.5, 0.0, -2.0],
        hi: [10.0, 1.4, 2.0],
        kind: DynamicObstacleKind::PopUpBarrier,
        pose: None,
        shape: None,
    }];
    let p_popup = plan_indoor_corridor(&IndoorCorridorQuery {
        geom: &geom,
        navmesh: Some(&nav),
        start: [1.0, 0.0, 0.0],
        goal: [17.0, 0.0, 0.0],
        dynamics: &popup,
        pits: &[],
        reach,
        allow_flight_los: false,
        sheer_climb_max_dy: 14.0,
    })
    .expect("must route around PopUpBarrier via IndoorNavMesh");
    assert!(p_popup.reached_goal && !p_popup.partial);
    assert!(
        !p_popup.segments.is_empty(),
        "must stay on IndoorNavMesh rather than falling back to Local3D"
    );
    assert!(
        p_popup.pts.iter().any(|p| p[2].abs() >= 2.0),
        "must detour laterally around PopUpBarrier: {:?}",
        p_popup.pts
    );

    // 2) DoorLeaf across centerline -> remains strictly passable straight through.
    let door = [DynamicObstacle {
        lo: [8.5, 0.0, -2.0],
        hi: [9.5, 3.0, 2.0],
        kind: DynamicObstacleKind::DoorLeaf,
        pose: None,
        shape: None,
    }];
    let p_door = plan_indoor_corridor(&IndoorCorridorQuery {
        geom: &geom,
        navmesh: Some(&nav),
        start: [1.0, 0.0, 0.0],
        goal: [17.0, 0.0, 0.0],
        dynamics: &door,
        pits: &[],
        reach,
        allow_flight_los: false,
        sheer_climb_max_dy: 14.0,
    })
    .expect("DoorLeaf must remain passable");
    assert!(p_door.reached_goal && !p_door.partial);
    assert!(!p_door.segments.is_empty());
    assert!(
        p_door.pts.iter().all(|p| p[2].abs() < 0.8),
        "DoorLeaf must NOT trigger a lateral detour: {:?}",
        p_door.pts
    );

    // 3) RespawnPit sealing full width -> read-only pit box relaxes strictly on IndoorNavMesh
    //    WITHOUT mutating dtNavMesh permanently (`!segments.is_empty()`, subsequent query works).
    let sealing_pit = [([7.5, -1.0, -9.0], [10.5, 3.0, 9.0])];
    let p_pit = plan_indoor_corridor(&IndoorCorridorQuery {
        geom: &geom,
        navmesh: Some(&nav),
        start: [1.0, 0.0, 0.0],
        goal: [17.0, 0.0, 0.0],
        dynamics: &[],
        pits: &sealing_pit,
        reach,
        allow_flight_los: false,
        sheer_climb_max_dy: 14.0,
    })
    .expect("sealing pit must still route via IndoorNavMesh");
    assert!(p_pit.reached_goal && !p_pit.partial);
    assert!(!p_pit.segments.is_empty(), "pit relaxation must stay on IndoorNavMesh");

    // Subsequent clean query with `pits = &[]` must remain completely unmutated & straight!
    let p_after = plan_indoor_corridor(&IndoorCorridorQuery {
        geom: &geom,
        navmesh: Some(&nav),
        start: [1.0, 0.0, 0.0],
        goal: [17.0, 0.0, 0.0],
        dynamics: &[],
        pits: &[],
        reach,
        allow_flight_los: false,
        sheer_climb_max_dy: 14.0,
    })
    .expect("subsequent query after pit must succeed without permanent navmesh mutation");
    assert!(p_after.reached_goal && !p_after.partial && !p_after.segments.is_empty());

    // 4) Sealed separate room with baked tile at start -> returns IndoorNavMesh partial corridor
    //    (`!segments.is_empty()`) instead of cascading into 4 `plan_local_3d` retries.
    let mut b_sealed = LandscapeGeometryBuilder::new();
    b_sealed.add_static_box([0.0, -0.5, -4.0], [8.0, 0.0, 4.0]);   // west room
    b_sealed.add_static_box([7.8, 0.0, -4.0], [8.2, 8.0, 4.0]);    // solid 8 m dividing wall
    b_sealed.add_static_box([8.0, -0.5, -4.0], [16.0, 0.0, 4.0]);  // east room
    b_sealed.add_static_box([0.0, 7.5, -4.0], [16.0, 8.0, 4.0]);   // sealed roof
    let geom_sealed = b_sealed.build();
    let nav_sealed = IndoorNavMesh::bake_all(&geom_sealed, NavMeshBakeConfig::default(), reach)
        .expect("sealed rooms must bake");
    let p_sealed = plan_indoor_corridor(&IndoorCorridorQuery {
        geom: &geom_sealed,
        navmesh: Some(&nav_sealed),
        start: [2.0, 0.0, 0.0],
        goal: [14.0, 0.0, 0.0],
        dynamics: &[],
        pits: &[],
        reach,
        allow_flight_los: false,
        sheer_climb_max_dy: 14.0,
    })
    .expect("sealed room with baked start tile must return IndoorNavMesh partial corridor");
    assert!(p_sealed.partial && !p_sealed.reached_goal);
    assert!(
        !p_sealed.segments.is_empty(),
        "partial navmesh corridor must NOT silently cascade into plan_local_3d (which leaves segments empty)"
    );
}

#[test]
fn generated_parkour_links_populate_verified_apex_ceiling_and_reachability_pitch_metadata() {
    use wf_spatial::navmesh::{generate_parkour_links, BorderEdge};

    let reach = ReachabilityTable::default_calibrated();

    // 1) Climb over railing vs railing-free balcony (and Drop back down), plus vertical shift (-12 m).
    let build_balcony = |y0: f32, with_railing: bool| {
        let mut b = LandscapeGeometryBuilder::new();
        b.add_static_box([0.0, y0 - 0.5, -4.0], [8.0, y0, 4.0]); // lower floor
        b.add_static_box([6.0, y0 + 3.0, -4.0], [12.0, y0 + 3.5, 4.0]); // +3.5 m balcony
        if with_railing {
            b.add_static_box([6.0, y0 + 3.5, -4.0], [6.2, y0 + 4.6, 4.0]); // 1.1 m railing
        }
        b.add_static_box([0.0, y0 + 8.0, -4.0], [12.0, y0 + 8.5, 4.0]); // ceiling at +8.0 m
        b.build()
    };
    let make_edges = |y0: f32| {
        [
            BorderEdge {
                a: [4.8, y0, -2.0],
                b: [4.8, y0, 2.0],
                outward_xz: [1.0, 0.0],
                poly_ref: 10,
            },
            BorderEdge {
                a: [6.8, y0 + 3.5, -2.0],
                b: [6.8, y0 + 3.5, 2.0],
                outward_xz: [-1.0, 0.0],
                poly_ref: 20,
            },
        ]
    };

    let geom_rail = build_balcony(0.0, true);
    let links_rail = generate_parkour_links(&geom_rail, &make_edges(0.0), &[], reach, 22.0);
    let climb_rail = links_rail
        .iter()
        .find(|l| l.kind == ParkourLinkKind::Climb)
        .expect("must emit Climb over 1.1 m railing");
    assert!(
        climb_rail.apex_y_m >= 4.6 && climb_rail.apex_y_m <= 5.2,
        "railing Climb apex_y_m must clear 1.1 m railing above +3.5 m balcony, got {}",
        climb_rail.apex_y_m
    );
    assert!(
        (climb_rail.ceiling_h_m - 8.0).abs() < 0.25,
        "Climb ceiling_h_m should measure ~8.0 m ceiling clearance, got {}",
        climb_rail.ceiling_h_m
    );
    assert!(
        climb_rail.launch_pitch_rad > 0.3 && climb_rail.launch_pitch_rad <= 1.48,
        "Climb launch_pitch_rad must come from reachability table, got {}",
        climb_rail.launch_pitch_rad
    );
    assert!(climb_rail.wall_pos.is_none() && climb_rail.wall_normal_xz.is_none());

    let drop_rail = links_rail
        .iter()
        .find(|l| l.kind == ParkourLinkKind::Drop)
        .expect("must emit Drop from railing balcony");
    assert!(drop_rail.apex_y_m >= 1.0, "railing Drop must arch over 1.1 m railing, got {}", drop_rail.apex_y_m);
    assert!(
        (drop_rail.ceiling_h_m - 4.5).abs() < 0.30,
        "Drop ceiling_h_m from +3.5 m balcony under +8.0 m ceiling should be ~4.5 m, got {}",
        drop_rail.ceiling_h_m
    );
    assert!(drop_rail.launch_pitch_rad.is_finite() && drop_rail.launch_pitch_rad > 0.0);

    // Same balcony shifted to y = -12.0 m: relative traversal metadata must be translation-invariant.
    let geom_shifted = build_balcony(-12.0, true);
    let links_shifted = generate_parkour_links(&geom_shifted, &make_edges(-12.0), &[], reach, 22.0);
    let climb_shifted = links_shifted
        .iter()
        .find(|l| l.kind == ParkourLinkKind::Climb)
        .expect("shifted balcony must emit Climb");
    assert!((climb_shifted.apex_y_m - climb_rail.apex_y_m).abs() < 0.05);
    assert!((climb_shifted.ceiling_h_m - climb_rail.ceiling_h_m).abs() < 0.05);
    assert!((climb_shifted.launch_pitch_rad - climb_rail.launch_pitch_rad).abs() < 0.02);

    // Railing-free balcony: lower apex_y_m than railing balcony, walk-off Drop with pitch ~ 0.
    let geom_open = build_balcony(0.0, false);
    let links_open = generate_parkour_links(&geom_open, &make_edges(0.0), &[], reach, 22.0);
    let climb_open = links_open
        .iter()
        .find(|l| l.kind == ParkourLinkKind::Climb)
        .expect("open balcony must emit Climb");
    assert!(
        climb_open.apex_y_m < climb_rail.apex_y_m - 0.5,
        "open balcony apex ({}) should be lower than railing balcony apex ({})",
        climb_open.apex_y_m,
        climb_rail.apex_y_m
    );
    let drop_open = links_open
        .iter()
        .find(|l| l.kind == ParkourLinkKind::Drop)
        .expect("open balcony must emit Drop");
    assert!(drop_open.launch_pitch_rad.abs() < 1e-4, "walk-off Drop should have ~0 pitch, got {}", drop_open.launch_pitch_rad);

    // 2) Vault over 2.2 m barrier under 7.0 m ceiling.
    let mut bv = LandscapeGeometryBuilder::new();
    bv.add_static_box([0.0, -0.5, -3.0], [10.0, 0.0, 3.0]);
    bv.add_static_box([4.8, 0.0, -3.0], [5.2, 2.2, 3.0]);
    bv.add_static_box([0.0, 7.0, -3.0], [10.0, 7.5, 3.0]);
    let geom_vault = bv.build();
    let lv = generate_parkour_links(
        &geom_vault,
        &[BorderEdge { a: [4.0, 0.0, -1.5], b: [4.0, 0.0, 1.5], outward_xz: [1.0, 0.0], poly_ref: 1 }],
        &[BorderEdge { a: [6.0, 0.0, -1.5], b: [6.0, 0.0, 1.5], outward_xz: [-1.0, 0.0], poly_ref: 2 }],
        reach,
        22.0,
    );
    let vault = lv.iter().find(|l| l.kind == ParkourLinkKind::Vault).expect("must emit Vault");
    assert!(vault.apex_y_m >= 2.3 && vault.apex_y_m <= 2.9, "Vault apex_y_m={}", vault.apex_y_m);
    assert!((vault.ceiling_h_m - 7.0).abs() < 0.25, "Vault ceiling_h_m={}", vault.ceiling_h_m);
    assert!(vault.launch_pitch_rad > 0.1 && vault.launch_pitch_rad <= 1.48);

    // 3) GapLeap across 5 m chasm under 6.0 m ceiling.
    let mut bg = LandscapeGeometryBuilder::new();
    bg.add_static_box([0.0, -0.5, -3.0], [4.0, 0.0, 3.0]);
    bg.add_static_box([9.0, -0.5, -3.0], [13.0, 0.0, 3.0]);
    bg.add_static_box([0.0, 6.0, -3.0], [13.0, 6.5, 3.0]);
    let geom_gap = bg.build();
    let lg = generate_parkour_links(
        &geom_gap,
        &[BorderEdge { a: [3.8, 0.0, -1.5], b: [3.8, 0.0, 1.5], outward_xz: [1.0, 0.0], poly_ref: 1 }],
        &[BorderEdge { a: [9.2, 0.0, -1.5], b: [9.2, 0.0, 1.5], outward_xz: [-1.0, 0.0], poly_ref: 2 }],
        reach,
        22.0,
    );
    let gap = lg.iter().find(|l| l.kind == ParkourLinkKind::GapLeap).expect("must emit GapLeap");
    assert!(gap.apex_y_m >= 0.3 && gap.apex_y_m <= 1.0, "GapLeap apex_y_m={}", gap.apex_y_m);
    assert!((gap.ceiling_h_m - 6.0).abs() < 0.25, "GapLeap ceiling_h_m={}", gap.ceiling_h_m);
    assert!(gap.launch_pitch_rad.is_finite() && gap.launch_pitch_rad >= 0.0);

    // 4) Open-air +15 m shaft without walls -> HighClimbOrFlight with accurate metadata.
    let mut bh = LandscapeGeometryBuilder::new();
    bh.add_static_box([0.0, -0.5, -3.0], [6.0, 0.0, 3.0]);
    bh.add_static_box([4.0, 14.5, -3.0], [10.0, 15.0, 3.0]);
    let geom_high = bh.build();
    let lh = generate_parkour_links(
        &geom_high,
        &[BorderEdge { a: [3.0, 0.0, -1.5], b: [3.0, 0.0, 1.5], outward_xz: [1.0, 0.0], poly_ref: 1 }],
        &[BorderEdge { a: [4.5, 15.0, -1.5], b: [4.5, 15.0, 1.5], outward_xz: [-1.0, 0.0], poly_ref: 2 }],
        reach,
        22.0,
    );
    let high = lh
        .iter()
        .find(|l| l.kind == ParkourLinkKind::HighClimbOrFlight)
        .expect("open-air +15 m shaft without wall must emit HighClimbOrFlight");
    assert!(high.apex_y_m >= 15.1, "HighClimbOrFlight apex_y_m={}", high.apex_y_m);
    assert!(high.ceiling_h_m > high.apex_y_m, "ceiling_h_m={}", high.ceiling_h_m);
    assert!(high.launch_pitch_rad > 0.8 && high.launch_pitch_rad <= 1.48);
    assert!(high.wall_pos.is_none() && high.wall_normal_xz.is_none());
}

#[test]
fn wall_hop_shaft_routes_grounded_parkour_up_14m_walled_shaft_and_populates_wall_metadata() {
    use wf_spatial::navmesh::{price_parkour_link, CorridorEdgeKind};

    // Lower room floor y=0, solid 14 m climbable vertical wall at x=4..5, upper balcony y=14 (x=4..14), ceiling y=20.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-6.0, -0.5, -5.0], [5.0, 0.0, 5.0]);    // lower floor
    b.add_static_box([4.0, 0.0, -5.0], [5.0, 14.0, 5.0]);     // climbable vertical shaft wall (face at x=4.0)
    b.add_static_box([4.0, 13.5, -5.0], [14.0, 14.0, 5.0]);   // upper balcony (+14.0 m)
    b.add_static_box([-6.0, 20.0, -5.0], [14.0, 20.5, 5.0]);  // high ceiling
    let geom = b.build();

    let reach = ReachabilityTable::default_calibrated(); // grounded: allow_flight_3d=false, allow_void_sling=false
    let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach)
        .expect("14 m walled shaft must bake");

    let path = plan_indoor_navmesh(&nav, &geom, [0.0, 0.0, 0.0], [10.0, 14.0, 0.0], reach, false)
        .expect("grounded parkour must route up +14 m WallHopShaft");
    assert!(
        path.reached_goal && !path.partial,
        "expected full WallHopShaft route up +14 m shaft, got {:?}",
        path
    );
    let (_, shaft_seg) = path
        .segments
        .iter()
        .enumerate()
        .find(|(_, s)| matches!(s.edge_kind, CorridorEdgeKind::Parkour(ParkourLinkKind::WallHopShaft)))
        .unwrap_or_else(|| {
            panic!("expected WallHopShaft corridor segment, got {:?}", path.segments)
        });
    let uid = shaft_seg
        .link_user_id
        .expect("WallHopShaft segment must carry link_user_id");
    let spec = nav.link_meta(uid).expect("link_meta must return WallHopShaft spec");

    assert_eq!(spec.kind, ParkourLinkKind::WallHopShaft);
    assert!((spec.dy - 14.0).abs() < 0.35, "dy={}", spec.dy);
    assert!(spec.apex_y_m >= 14.1 && spec.apex_y_m < spec.ceiling_h_m, "apex={} ceil={}", spec.apex_y_m, spec.ceiling_h_m);
    assert!(spec.launch_pitch_rad > 0.7 && spec.launch_pitch_rad <= 1.48, "pitch={}", spec.launch_pitch_rad);

    let wp = spec.wall_pos.expect("WallHopShaft must store wall_pos");
    let wn = spec.wall_normal_xz.expect("WallHopShaft must store wall_normal_xz");
    assert!((wp[0] - 4.0).abs() < 0.35, "wall_pos x should lie on x=4.0 wall face, got {wp:?}");
    assert!(wp[1] > 0.5 && wp[1] < 13.5, "wall_pos y should lie along shaft wall, got {wp:?}");
    assert!((wn[0].hypot(wn[1]) - 1.0).abs() < 1e-3, "wall_normal_xz must be unit length, got {wn:?}");
    assert!(wn[0] < -0.9, "wall_normal_xz must point -X into open shaft, got {wn:?}");

    let t_s = price_parkour_link(&spec, reach)
        .expect("grounded parkour must price WallHopShaft in seconds");
    assert!(
        (2.4..=4.2).contains(&t_s),
        "expected ~dy/5.5+0.6 (~3.15 s) for +14 m WallHopShaft, got {t_s:.2} s"
    );
}

#[test]
fn wall_hop_shaft_connects_21m_side_walled_shaft_and_rejects_overhang_and_open_air() {
    use wf_spatial::navmesh::{generate_parkour_links, BorderEdge, CorridorEdgeKind};

    let reach = ReachabilityTable::default_calibrated();

    // (a) +21.0 m shaft with overhanging upper balcony (no wall directly underneath) and solid side wall at z=2.0.
    let mut b_side = LandscapeGeometryBuilder::new();
    b_side.add_static_box([-4.0, -0.5, -3.0], [8.0, 0.0, 2.5]);    // lower floor
    b_side.add_static_box([4.0, 20.5, -3.0], [12.0, 21.0, 2.5]);   // upper balcony at +21.0 m
    b_side.add_static_box([-4.0, 0.0, 2.0], [12.0, 24.0, 2.5]);    // solid climbable side wall at z=2.0
    let geom_side = b_side.build();
    let nav_side = IndoorNavMesh::bake_all(&geom_side, NavMeshBakeConfig::default(), reach)
        .expect("21 m side-walled shaft must bake");
    let path_side = plan_indoor_navmesh(&nav_side, &geom_side, [0.0, 0.0, 0.0], [8.0, 21.0, 0.0], reach, false)
        .expect("grounded parkour must route up +21 m side-walled WallHopShaft");
    assert!(
        path_side.reached_goal && !path_side.partial,
        "expected full +21 m WallHopShaft route via side wall, got {:?}",
        path_side
    );
    let shaft_uid = path_side
        .segments
        .iter()
        .find_map(|s| {
            matches!(s.edge_kind, CorridorEdgeKind::Parkour(ParkourLinkKind::WallHopShaft))
                .then_some(s.link_user_id)
                .flatten()
        })
        .expect("must use WallHopShaft segment");
    let spec_side = nav_side.link_meta(shaft_uid).unwrap();
    let wn = spec_side.wall_normal_xz.expect("side wall normal");
    assert!(wn[1] < -0.9, "side wall normal must point -Z into shaft, got {wn:?}");

    // (b) Same +14 m walled shaft blocked mid-height by a protruding horizontal overhang at y=7.0 -> rejected.
    let mut b_blk = LandscapeGeometryBuilder::new();
    b_blk.add_static_box([-4.0, -0.5, -4.0], [5.0, 0.0, 4.0]);
    b_blk.add_static_box([4.0, 0.0, -4.0], [5.0, 14.0, 4.0]);
    b_blk.add_static_box([-4.0, 6.8, -4.0], [4.0, 7.3, 4.0]); // solid slab sealing the shaft
    b_blk.add_static_box([4.0, 13.5, -4.0], [12.0, 14.0, 4.0]);
    let geom_blk = b_blk.build();
    let links_blk = generate_parkour_links(
        &geom_blk,
        &[BorderEdge { a: [3.2, 0.0, -2.0], b: [3.2, 0.0, 2.0], outward_xz: [1.0, 0.0], poly_ref: 1 }],
        &[BorderEdge { a: [4.8, 14.0, -2.0], b: [4.8, 14.0, 2.0], outward_xz: [-1.0, 0.0], poly_ref: 2 }],
        reach,
        22.0,
    );
    assert!(
        links_blk.iter().all(|l| l.kind != ParkourLinkKind::WallHopShaft),
        "solid mid-shaft overhang must reject WallHopShaft, got {links_blk:?}"
    );

    // (c) Open-air +14 m gap with no wall within <= 3.0 m -> must NOT emit WallHopShaft.
    let mut b_air = LandscapeGeometryBuilder::new();
    b_air.add_static_box([-4.0, -0.5, -4.0], [5.0, 0.0, 4.0]);
    b_air.add_static_box([4.0, 13.5, -4.0], [12.0, 14.0, 4.0]);
    let geom_air = b_air.build();
    let nav_air = IndoorNavMesh::bake_all(&geom_air, NavMeshBakeConfig::default(), reach)
        .expect("open air platforms must bake");
    let snap_air = nav_air.debug_snapshot(1);
    assert!(
        snap_air.links.iter().all(|l| l.kind != ParkourLinkKind::WallHopShaft),
        "open-air +14 m platforms with no wall must NOT emit WallHopShaft: {:?}",
        snap_air.links
    );
}

#[test]
fn penalize_link_reroutes_climb_via_stairs_without_rebake_and_clear_restores_shortcut() {
    use wf_spatial::navmesh::CorridorEdgeKind;

    // Two-level room:
    // - Lower floor: x in [-4..6], z in [-3..10], y = 0.0
    // - Upper balcony: x in [7..16], z in [-3..10], y = 3.2 (separated by 1 m climb gap along z in [-3..5])
    // - Walkable stepped ramp ("stairs") connecting lower floor (x=2, z=7.5, y=0) to upper balcony (x=10, z=7.5, y=3.2)
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-4.0, -0.5, -3.5], [6.0, 0.0, 10.0]);   // lower floor
    b.add_static_box([7.0, 2.7, -3.5], [16.0, 3.2, 10.0]);    // upper balcony (+3.2 m)
    // Build 10 walkable stair steps (0.32 m rise x 0.9 m run each) along z in [5.5..9.5], x in [1.0..10.0]
    for step in 0..10 {
        let x0 = 1.0 + step as f32 * 0.70;
        let x1 = x0 + 0.90;
        let top = (step + 1) as f32 * 0.32;
        b.add_static_box([x0, top - 0.5, 5.5], [x1, top, 9.5]);
    }
    let geom = b.build();

    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach)
        .expect("balcony + stairs room must bake");
    let baked_before = nav.baked_tile_count();

    let start = [4.0, 0.0, -1.0];
    let goal = [10.0, 3.2, -1.0];

    // 1) Baseline: direct Climb shortcut across the ledge at z ~ -1 is much shorter than detouring via z = 7.5 stairs.
    let base = plan_indoor_navmesh(&nav, &geom, start, goal, reach, false)
        .expect("baseline route must succeed");
    assert!(base.reached_goal && !base.partial);
    let climb_uid = base
        .segments
        .iter()
        .find_map(|s| {
            matches!(s.edge_kind, CorridorEdgeKind::Parkour(ParkourLinkKind::Climb))
                .then_some(s.link_user_id)
                .flatten()
        })
        .unwrap_or_else(|| {
            panic!("baseline should pick Climb shortcut over distant stairs, got {:?}", base.segments)
        });
    assert!((nav.link_penalty(climb_uid) - 1.0).abs() < 1e-6);

    // 2) Penalize the chosen Climb link -> must NOT select that penalized link anymore!
    nav.penalize_link(climb_uid, 50.0);
    assert!((nav.link_penalty(climb_uid) - 50.0).abs() < 1e-6);
    let after_one = plan_indoor_navmesh(&nav, &geom, start, goal, reach, false)
        .expect("reroute after single link penalty must succeed");
    assert!(after_one.reached_goal && !after_one.partial);
    assert!(
        after_one.segments.iter().all(|s| s.link_user_id != Some(climb_uid)),
        "penalized link {climb_uid} must not be selected when alternate route exists: {:?}",
        after_one.segments
    );

    // 3) Penalize all Climb links along the ledge -> must deterministically reroute via the walkable stairs!
    for l in nav.debug_snapshot(0).links {
        if l.kind == ParkourLinkKind::Climb {
            nav.penalize_link(l.user_id, 50.0);
        }
    }
    let stair_path = plan_indoor_navmesh(&nav, &geom, start, goal, reach, false)
        .expect("penalized climb links must reroute via stairs");
    assert!(stair_path.reached_goal && !stair_path.partial);
    assert!(
        stair_path
            .segments
            .iter()
            .all(|s| !matches!(s.edge_kind, CorridorEdgeKind::Parkour(_))),
        "stair detour must use zero parkour links, got {:?}",
        stair_path.segments
    );
    assert!(
        stair_path.pts.iter().any(|p| p[2] > 5.0),
        "stair detour must traverse the north stairs at z > 5.0, got {:?}",
        stair_path.pts
    );
    assert_eq!(nav.baked_tile_count(), baked_before, "penalties must NOT rebake tiles");

    // 4) Clear penalties -> Climb shortcut immediately restored without rebake!
    nav.clear_link_penalties();
    assert!((nav.link_penalty(climb_uid) - 1.0).abs() < 1e-6);
    let restored = plan_indoor_navmesh(&nav, &geom, start, goal, reach, false)
        .expect("restored route must succeed");
    assert!(restored.reached_goal && !restored.partial);
    assert!(
        restored
            .segments
            .iter()
            .any(|s| matches!(s.edge_kind, CorridorEdgeKind::Parkour(ParkourLinkKind::Climb))),
        "clearing link penalties must restore Climb shortcut, got {:?}",
        restored.segments
    );

    // Edge cases: reset via 1.0, heavy disallow via 0.0, ignore NaN.
    nav.penalize_link(climb_uid, 12.0);
    nav.penalize_link(climb_uid, f32::NAN);
    assert!((nav.link_penalty(climb_uid) - 12.0).abs() < 1e-6);
    nav.penalize_link(climb_uid, 1.0);
    assert!((nav.link_penalty(climb_uid) - 1.0).abs() < 1e-6);
    nav.penalize_link(climb_uid, 0.0);
    assert!(nav.link_penalty(climb_uid) >= DISALLOWED_LINK_COST);
    nav.clear_link_penalties();
}

#[test]
fn link_penalty_scales_pricer_fallback_and_is_deadlock_free_under_concurrent_updates() {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    struct PenalizedFake {
        inner: FakeBackend,
        penalties: HashMap<u32, f32>,
    }
    impl NavMeshQueryBackend for PenalizedFake {
        fn has_tile_at(&self, pos: [f32; 3]) -> bool {
            self.inner.has_tile_at(pos)
        }
        fn find_straight_path(
            &self,
            start: [f32; 3],
            goal: [f32; 3],
            link_cost: LinkCostFn<'_>,
        ) -> Option<(Vec<StraightPathStep>, bool)> {
            self.inner.find_straight_path(start, goal, link_cost)
        }
        fn mark_box_area(&mut self, lo: [f32; 3], hi: [f32; 3], area: u8) {
            self.inner.mark_box_area(lo, hi, area);
        }
        fn link_meta(&self, user_id: u32) -> Option<ParkourLinkSpec> {
            self.inner.link_meta(user_id)
        }
        fn link_penalty(&self, user_id: u32) -> f32 {
            self.penalties.get(&user_id).copied().unwrap_or(1.0)
        }
    }

    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -5.0], [16.0, 0.0, 5.0]);
    b.add_static_box([6.0, 3.2, -4.0], [15.0, 3.6, 4.0]);
    let geom = b.build();

    let steps = vec![
        StraightPathStep { pos: [1.0, 0.0, 0.0], is_offmesh_link: false, link_user_id: 0 },
        StraightPathStep { pos: [5.0, 0.0, 0.0], is_offmesh_link: true, link_user_id: 42 },
        StraightPathStep { pos: [7.0, 3.6, 0.0], is_offmesh_link: false, link_user_id: 0 },
    ];
    let mut inner = FakeBackend::new(steps, true);
    inner.links.insert(
        42,
        ParkourLinkSpec {
            start: [5.0, 0.0, 0.0],
            end: [7.0, 3.6, 0.0],
            dy: 3.6,
            dxz: 2.0,
            kind: ParkourLinkKind::Climb,
            bidirectional: false,
            user_id: 42,
            apex_y_m: 4.05,
            ceiling_h_m: 8.0,
            launch_pitch_rad: 1.0,
            wall_pos: None,
            wall_normal_xz: None,
        },
    );
    // Default NavMeshQueryBackend::link_penalty must be 1.0.
    assert!((inner.link_penalty(42) - 1.0).abs() < 1e-6);

    let mut backend = PenalizedFake {
        inner,
        penalties: HashMap::from([(42, 4.0)]),
    };
    fn unit_pricer(_spec: &ParkourLinkSpec, _reach: &ReachabilityTable) -> Option<f32> {
        Some(1.25)
    }
    let reach = ReachabilityTable::default_calibrated();
    let _ = plan_indoor_navmesh_with_pricer(
        &backend,
        &geom,
        [1.0, 0.0, 0.0],
        [7.0, 3.6, 0.0],
        reach,
        unit_pricer,
        false,
    )
    .expect("must return path");
    {
        let obs = backend.inner.observed_link_costs.lock().unwrap();
        let expected = 1.25 * reach.ground_speed_eff().max(4.0) * 4.0;
        assert!((obs[0].1 - expected).abs() < 1e-2, "expected penalized cost {expected}, got {}", obs[0].1);
    }
    backend.penalties.clear();

    // Concurrent penalty updates + mark_pits + priced corridor queries must never deadlock.
    let nav = Arc::new(
        IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach).expect("bake"),
    );
    let ids: Vec<u32> = nav.debug_snapshot(0).links.iter().map(|l| l.user_id).collect();
    let nav_w = Arc::clone(&nav);
    let ids_w = ids.clone();
    let t_start = Instant::now();
    let h1 = std::thread::spawn(move || {
        for i in 0..200 {
            for &id in &ids_w {
                nav_w.penalize_link(id, if i % 2 == 0 { 25.0 } else { 1.0 });
            }
            if i % 10 == 0 {
                nav_w.clear_link_penalties();
            }
        }
    });
    let nav_p = Arc::clone(&nav);
    let h2 = std::thread::spawn(move || {
        for _ in 0..40 {
            nav_p.mark_pits(&[([100.0, -1.0, 100.0], [101.0, 1.0, 101.0])]);
        }
    });
    for _ in 0..80 {
        let _ = plan_indoor_navmesh(&*nav, &geom, [1.0, 0.0, 0.0], [10.0, 3.6, 0.0], reach, false);
    }
    h1.join().unwrap();
    h2.join().unwrap();
    assert!(t_start.elapsed() < Duration::from_secs(5));
}

#[test]
fn cross_tile_wall_hop_shaft_attaches_to_start_tile_across_20m_tile_seam() {
    use wf_spatial::navmesh::CorridorEdgeKind;

    // Origin at x = 0.0 -> tile seam sits at x = 20.0 (tile_size_m = 20.0).
    // Lower floor spans x = [0..20.1], vertical wall sits at x = 20.1..21.0 (height 14 m),
    // upper balcony spans x = [20.1..36.0] at y = 14.0.
    // Downward probe from upper balcony edge (tile tx=1, x ~ 20.4) lands on lower floor in tile tx=0 (x ~ 19.3)!
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([0.0, -0.5, -5.0], [20.5, 0.0, 5.0]);    // lower floor in tile tx=0
    b.add_static_box([20.1, 0.0, -5.0], [21.0, 14.0, 5.0]);   // vertical shaft wall just past x=20 seam
    b.add_static_box([20.1, 13.5, -5.0], [36.0, 14.0, 5.0]);  // upper balcony in tile tx=1
    let geom = b.build();

    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach)
        .expect("cross-tile walled shaft must bake");
    assert!(nav.baked_tile_count() >= 2, "must span at least 2 tiles across x=20 seam");

    let path = plan_indoor_navmesh(&nav, &geom, [10.0, 0.0, 0.0], [30.0, 14.0, 0.0], reach, false)
        .expect("grounded parkour must traverse cross-tile WallHopShaft across 20 m tile seam");
    assert!(
        path.reached_goal && !path.partial,
        "cross-tile WallHopShaft must connect tx=0 lower floor to tx=1 balcony: {:?}",
        path
    );
    assert!(
        path.segments
            .iter()
            .any(|s| matches!(s.edge_kind, CorridorEdgeKind::Parkour(ParkourLinkKind::WallHopShaft))),
        "expected cross-tile WallHopShaft segment: {:?}",
        path.segments
    );
}

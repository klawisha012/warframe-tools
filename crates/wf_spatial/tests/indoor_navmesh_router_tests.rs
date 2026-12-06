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
fn plan_indoor_corridor_rejects_wall_clipping_navmesh_and_falls_back_zero_clips() {
    // Bake navmesh over an open room so Detour routes straight across z=0...
    let mut b_open = LandscapeGeometryBuilder::new();
    b_open.add_static_box([-2.0, -0.5, -8.0], [20.0, 0.0, 8.0]);
    let geom_open = b_open.build();
    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom_open, NavMeshBakeConfig::default(), reach)
        .expect("open floor navmesh must bake");

    // ...then query against live PhysX collision that has a solid partition wall at x=9..10 (z=-6..3)
    // with a wide open doorway around it at z=3..8.
    let mut b_wall = LandscapeGeometryBuilder::new();
    b_wall.add_static_box([-2.0, -0.5, -8.0], [20.0, 0.0, 8.0]);
    b_wall.add_static_box([9.0, 0.0, -6.0], [10.0, 4.0, 3.0]);
    let geom_wall = b_wall.build();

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
    .expect("must fall back to local_3d around wall");

    assert!(path.reached_goal && !path.partial);
    let clips = audit_corridor_clips(&geom_wall, &path.pts, &path.jumps);
    assert!(
        clips.is_empty(),
        "plan_indoor_corridor must reject clipped navmesh and produce 0 wall_clips, got {clips:?} on {:?}",
        path.pts
    );
}

#[test]
fn plan_indoor_corridor_rejects_navmesh_clipping_dynamic_tall_pillar() {
    // Open room where baked IndoorNavMesh routes straight along z = 0.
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
    .expect("must fall back to local_3d around dynamic TallPillar");

    assert!(path.reached_goal && !path.partial);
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

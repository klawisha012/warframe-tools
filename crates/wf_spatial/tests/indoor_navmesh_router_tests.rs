use std::collections::HashMap;
use std::sync::Mutex;

use wf_spatial::landscape::LandscapeGeometryBuilder;
use wf_spatial::local_3d::{audit_corridor_clips, SMOOTH_CLEARANCE_MIN_M};
use wf_spatial::navmesh::{
    mark_respawn_pits, plan_indoor_navmesh, plan_indoor_navmesh_with_pricer, LinkCostFn,
    NavMeshQueryBackend, ParkourLinkKind, ParkourLinkSpec, StraightPathStep, AREA_PIT,
    DISALLOWED_LINK_COST,
};
use wf_spatial::reachability::ReachabilityTable;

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

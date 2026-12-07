use std::sync::atomic::{AtomicUsize, Ordering};

use wf_spatial::landscape::LandscapeGeometryBuilder;
use wf_spatial::navmesh::ffi::{bake_tile, DetourNavMesh};
use wf_spatial::navmesh::{
    IndoorNavMesh, LinkCostFn, NavMeshBakeConfig, NavMeshQueryBackend, ParkourLinkKind,
    ParkourLinkSpec, StraightPathStep, TileCoord, TriangleSoup, AREA_HAZARD, AREA_LOW_CEIL,
    AREA_NARROW, AREA_PIT, AREA_WIDE,
};
use wf_spatial::physics::PhysicsModel;
use wf_spatial::reachability::{ReachabilityCapabilities, ReachabilityTable};

/// Appends an axis-aligned solid box `[lo, hi]` with outward-facing CCW triangles (Recast Y-up).
fn push_box(soup: &mut TriangleSoup, lo: [f32; 3], hi: [f32; 3]) {
    let base = soup.verts.len() as u32;
    let [x0, y0, z0] = lo;
    let [x1, y1, z1] = hi;
    soup.verts.extend_from_slice(&[
        [x0, y0, z0], // 0
        [x1, y0, z0], // 1
        [x1, y0, z1], // 2
        [x0, y0, z1], // 3
        [x0, y1, z0], // 4
        [x1, y1, z0], // 5
        [x1, y1, z1], // 6
        [x0, y1, z1], // 7
    ]);
    let tris: [[u32; 3]; 12] = [
        // Top (+Y)
        [4, 7, 6],
        [4, 6, 5],
        // Bottom (-Y)
        [0, 1, 2],
        [0, 2, 3],
        // Front (+Z)
        [3, 2, 6],
        [3, 6, 7],
        // Back (-Z)
        [1, 0, 4],
        [1, 4, 5],
        // Right (+X)
        [2, 1, 5],
        [2, 5, 6],
        // Left (-X)
        [0, 3, 7],
        [0, 7, 4],
    ];
    for [a, b, c] in tris {
        soup.indices.push([base + a, base + b, base + c]);
    }
}

/// Appends a walkable ramp sloping up from `(x0..x1, y0, z0)` to `(x0..x1, y1, z1)`.
fn push_ramp_z(soup: &mut TriangleSoup, x0: f32, x1: f32, y0: f32, y1: f32, z0: f32, z1: f32) {
    let base = soup.verts.len() as u32;
    soup.verts.extend_from_slice(&[
        [x0, y0, z0],
        [x1, y0, z0],
        [x1, y1, z1],
        [x0, y1, z1],
    ]);
    // Outward normal points +Y / -Z (CCW when viewed from above)
    soup.indices.push([base, base + 3, base + 2]);
    soup.indices.push([base, base + 2, base + 1]);
}

#[test]
fn synthetic_scene_floor_ramp_two_floors_narrow_doorway_and_low_vent() {
    let cfg = NavMeshBakeConfig::default();
    let origin = [0.0, -2.0, 0.0];
    let bounds_lo = [0.0, -2.0, 0.0];
    let bounds_hi = [20.0, 8.0, 20.0];

    // 1) Floor + ramp + 2nd floor + partition wall with a narrow 1.0 m doorway (x in [4.0, 5.0])
    let mut soup_door = TriangleSoup::default();
    push_box(&mut soup_door, [1.0, -0.5, 1.0], [19.0, 0.0, 19.0]); // ground floor
    // Partition wall at z in [9.8, 10.2] spanning x in [1, 19], leaving ONLY x in [4.0, 5.0] open (1.0 m doorway)
    push_box(&mut soup_door, [1.0, 0.0, 9.8], [4.0, 3.0, 10.2]);
    push_box(&mut soup_door, [5.0, 0.0, 9.8], [19.0, 3.0, 10.2]);
    // Ramp on the north side (z = 11 -> 16) climbing to 2nd floor at y = 3.0 (x in [12, 18], z in [16, 19])
    push_ramp_z(&mut soup_door, 12.5, 17.5, 0.0, 3.0, 11.0, 16.0);
    push_box(&mut soup_door, [12.0, 2.5, 16.0], [18.5, 3.0, 19.0]);

    let tile = bake_tile(
        TileCoord { tx: 0, tz: 0 },
        bounds_lo,
        bounds_hi,
        &soup_door,
        &cfg,
        &[],
    )
    .expect("tile bake should succeed for synthetic doorway + 2-floor scene");

    let mut nav = DetourNavMesh::new(origin, cfg.tile_size_m, 16, 4096)
        .expect("DetourNavMesh::new should succeed");
    assert!(nav.add_tile(tile));
    assert!(nav.has_tile_at([4.5, 0.0, 4.0]));

    // Border edge export must produce outward unit normals
    let borders = nav.export_tile_borders(0, 0);
    assert!(
        !borders.is_empty(),
        "baked tile must export non-empty border edges"
    );
    for e in &borders {
        let norm_len = (e.outward_xz[0].powi(2) + e.outward_xz[1].powi(2)).sqrt();
        assert!(
            (norm_len - 1.0).abs() < 1e-3,
            "outward_xz must be unit length, got {norm_len}"
        );
        assert_ne!(e.poly_ref, 0, "poly_ref must be non-zero");
    }

    // Path through the 1.0 m doorway (south -> north)
    let cost_fn = |_uid: u32, dist: f32| dist;
    let (door_steps, door_reached) = nav
        .find_straight_path([4.5, 0.0, 4.0], [4.5, 0.0, 14.0], &cost_fn)
        .expect("should find path through 1.0 m doorway");
    assert!(
        door_reached,
        "path should pass through 1.0 m doorway, got {door_steps:?}"
    );

    // Path through the 1.0 m doorway and up the ramp to the 2nd floor
    let (steps, reached) = nav
        .find_straight_path([4.5, 0.0, 4.0], [15.0, 3.0, 17.5], &cost_fn)
        .expect("should find path through 1.0 m doorway and up ramp to 2nd floor");
    assert!(
        reached,
        "path should reach 2nd floor goal, got {steps:?}"
    );
    assert!(steps.len() >= 2);
    assert!(
        (steps.last().unwrap().pos[1] - 3.0).abs() < 0.5,
        "final step should be on 2nd floor y≈3.0, got {:?}",
        steps.last()
    );

    // 2) Low 1.0 m crouch vent (wall spanning full width with 1.0 m high opening at x in [8.0, 11.0])
    let mut soup_vent = TriangleSoup::default();
    push_box(&mut soup_vent, [1.0, -0.5, 1.0], [19.0, 0.0, 19.0]);
    push_box(&mut soup_vent, [1.0, 0.0, 9.8], [8.0, 3.0, 10.2]);
    push_box(&mut soup_vent, [11.0, 0.0, 9.8], [19.0, 3.0, 10.2]);
    // Lintel at y = 1.00 .. 3.00 over the vent opening
    push_box(&mut soup_vent, [8.0, 1.0, 9.8], [11.0, 3.0, 10.2]);

    let vent_tile = bake_tile(
        TileCoord { tx: 0, tz: 0 },
        bounds_lo,
        bounds_hi,
        &soup_vent,
        &cfg,
        &[],
    )
    .expect("tile bake should succeed for low 1.0 m vent");
    assert!(nav.add_tile(vent_tile));

    let (vent_steps, vent_reached) = nav
        .find_straight_path([9.5, 0.0, 4.0], [9.5, 0.0, 15.0], &cost_fn)
        .expect("should find path through 1.0 m low crouch vent");
    assert!(vent_reached, "path must pass under 1.0 m crouch vent");
    assert!(vent_steps.len() >= 2);
}

#[test]
fn offmesh_parkour_link_dynamic_cost_switches_route() {
    let cfg = NavMeshBakeConfig::default();
    let origin = [0.0, -2.0, 0.0];
    let bounds_lo = [0.0, -2.0, 0.0];
    let bounds_hi = [20.0, 6.0, 20.0];

    // Floor with a central wall at x in [9.6, 10.4], z in [1.0, 15.0].
    // Walkable detour goes around z = 17.0 (~28 m).
    // Off-mesh parkour link vaults directly across the wall at z = 4.0 (~4 m).
    let mut soup = TriangleSoup::default();
    push_box(&mut soup, [1.0, -0.5, 1.0], [19.0, 0.0, 19.0]);
    push_box(&mut soup, [9.6, 0.0, 1.0], [10.4, 2.5, 15.0]);

    const LINK_ID: u32 = 42;
    let link = ParkourLinkSpec {
        start: [8.0, 0.0, 4.0],
        end: [12.0, 0.0, 4.0],
        dy: 0.0,
        dxz: 4.0,
        kind: ParkourLinkKind::Vault,
        bidirectional: true,
        user_id: LINK_ID,
        apex_y_m: 2.95,
        ceiling_h_m: 6.0,
        launch_pitch_rad: 0.6,
        wall_pos: None,
        wall_normal_xz: None,
    };

    let tile = bake_tile(
        TileCoord { tx: 0, tz: 0 },
        bounds_lo,
        bounds_hi,
        &soup,
        &cfg,
        &[link],
    )
    .expect("bake with off-mesh link should succeed");

    let mut nav = DetourNavMesh::new(origin, cfg.tile_size_m, 16, 4096).unwrap();
    assert!(nav.add_tile(tile));

    let start = [4.0, 0.0, 4.0];
    let goal = [16.0, 0.0, 4.0];

    // Cheap link -> must take off-mesh parkour shortcut
    let cb_hits = AtomicUsize::new(0);
    let cheap_cost = |uid: u32, _dist: f32| {
        if uid == LINK_ID {
            cb_hits.fetch_add(1, Ordering::Relaxed);
            1.0
        } else {
            100.0
        }
    };
    let (cheap_steps, cheap_reached) = nav
        .find_straight_path(start, goal, &cheap_cost)
        .expect("cheap-link query should succeed");
    assert!(cheap_reached);
    assert!(
        cb_hits.load(Ordering::Relaxed) > 0,
        "custom dtQueryFilter::getCost must invoke Rust LinkCostFn"
    );
    assert!(
        cheap_steps
            .iter()
            .any(|s| s.is_offmesh_link && s.link_user_id == LINK_ID),
        "cheap link must be selected in straight path, got {cheap_steps:?}"
    );

    // Expensive link (same mounted tile, no rebuild!) -> must detour around wall
    let expensive_cost = |uid: u32, dist: f32| if uid == LINK_ID { 500.0 } else { dist };
    let (detour_steps, detour_reached) = nav
        .find_straight_path(start, goal, &expensive_cost)
        .expect("expensive-link query should succeed via walkable detour");
    assert!(detour_reached);
    assert!(
        !detour_steps.iter().any(|s| s.is_offmesh_link),
        "expensive link must be avoided in favor of walkable detour, got {detour_steps:?}"
    );
    assert!(
        detour_steps.iter().any(|s| s.pos[2] > 14.5),
        "walkable detour must go around the wall at z > 14.5, got {detour_steps:?}"
    );
}

#[test]
fn mark_box_area_pit_excludes_polygons_without_tile_rebuild() {
    let cfg = NavMeshBakeConfig::default();
    let origin = [0.0, -2.0, 0.0];
    let bounds_lo = [0.0, -2.0, 0.0];
    let bounds_hi = [20.0, 4.0, 20.0];

    // Open floor with small pillars/ribs or plain floor subdivided by polygons
    let mut soup = TriangleSoup::default();
    push_box(&mut soup, [1.0, -0.5, 1.0], [19.0, 0.0, 19.0]);
    // Place two small pillars at z = 6 and z = 14 so Detour creates distinct polygons
    // across the central corridor (z in [7, 13]) and side corridors (z < 6, z > 14).
    push_box(&mut soup, [9.5, 0.0, 5.5], [10.5, 2.0, 6.5]);
    push_box(&mut soup, [9.5, 0.0, 13.5], [10.5, 2.0, 14.5]);

    let tile = bake_tile(
        TileCoord { tx: 0, tz: 0 },
        bounds_lo,
        bounds_hi,
        &soup,
        &cfg,
        &[],
    )
    .expect("floor bake should succeed");

    let mut nav = DetourNavMesh::new(origin, cfg.tile_size_m, 16, 4096).unwrap();
    assert!(nav.add_tile(tile));

    let start = [3.0, 0.0, 10.0];
    let goal = [17.0, 0.0, 10.0];
    let cost_fn = |_uid: u32, dist: f32| dist;

    // Before marking pit: straight line across z ≈ 10
    let (before_steps, before_reached) = nav
        .find_straight_path(start, goal, &cost_fn)
        .expect("baseline path should succeed");
    assert!(before_reached);
    assert!(
        before_steps.iter().all(|s| (s.pos[2] - 10.0).abs() < 1.5),
        "baseline path should go straight through center, got {before_steps:?}"
    );

    // Mark central box as AREA_PIT without rebuilding the tile
    nav.mark_box_area([8.5, -1.0, 7.5], [11.5, 2.0, 12.5], AREA_PIT);

    let (after_steps, after_reached) = nav
        .find_straight_path(start, goal, &cost_fn)
        .expect("path should still reach goal by detouring around pit");
    assert!(after_reached);
    assert!(
        after_steps.iter().any(|s| (s.pos[2] - 10.0).abs() > 2.5),
        "path after AREA_PIT marking must detour around central pit, got {after_steps:?}"
    );
}

#[test]
fn navmesh_is_send_sync_and_supports_tile_remove() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<DetourNavMesh>();

    let cfg = NavMeshBakeConfig::default();
    let mut soup = TriangleSoup::default();
    push_box(&mut soup, [1.0, -0.5, 1.0], [19.0, 0.0, 19.0]);

    let tile = bake_tile(
        TileCoord { tx: 0, tz: 0 },
        [0.0, -2.0, 0.0],
        [20.0, 4.0, 20.0],
        &soup,
        &cfg,
        &[],
    )
    .unwrap();

    let mut nav = DetourNavMesh::new([0.0, -2.0, 0.0], cfg.tile_size_m, 8, 2048).unwrap();
    assert!(!nav.has_tile_at([10.0, 0.0, 10.0]));
    assert!(nav.add_tile(tile));
    assert!(nav.has_tile_at([10.0, 0.0, 10.0]));
    assert!(nav.remove_tile(TileCoord { tx: 0, tz: 0 }));
    assert!(!nav.has_tile_at([10.0, 0.0, 10.0]));
}

#[test]
fn portal_corridor_exports_portals_offmesh_links_and_dynamic_cost_detour_without_mutation() {
    use wf_spatial::navmesh::DynamicCostBox;

    let cfg = NavMeshBakeConfig::default();
    let origin = [0.0, -2.0, 0.0];
    let bounds_lo = [0.0, -2.0, 0.0];
    let bounds_hi = [20.0, 6.0, 20.0];

    // Floor with two pillars creating a central lane (z in [6.5, 13.5]) and side lanes (z < 5.5, z > 14.5).
    let mut soup = TriangleSoup::default();
    push_box(&mut soup, [1.0, -0.5, 1.0], [19.0, 0.0, 19.0]);
    push_box(&mut soup, [9.5, 0.0, 5.5], [10.5, 2.5, 6.5]);
    push_box(&mut soup, [9.5, 0.0, 13.5], [10.5, 2.5, 14.5]);

    let tile = bake_tile(TileCoord { tx: 0, tz: 0 }, bounds_lo, bounds_hi, &soup, &cfg, &[])
        .expect("bake tile");
    let mut nav = DetourNavMesh::new(origin, cfg.tile_size_m, 16, 4096).unwrap();
    assert!(nav.add_tile(tile));

    let start = [3.0, 0.0, 10.0];
    let goal = [17.0, 0.0, 10.0];
    let cost_fn = |_uid: u32, dist: f32| dist;

    // 1) Baseline portal corridor straight through center.
    let base = nav
        .find_portal_corridor(start, goal, &cost_fn, &[])
        .expect("baseline portal corridor");
    assert!(base.reached_goal);
    assert!(base.poly_count >= 1);
    assert!(
        base.portals.iter().all(|p| {
            let mz = 0.5 * (p.left[2] + p.right[2]);
            (mz - 10.0).abs() < 3.0
        }),
        "baseline portals should traverse central lane: {:?}",
        base.portals
    );

    // 2) Read-only DynamicCostBox blocking central lane -> must detour around side lane.
    let dyn_box = DynamicCostBox {
        lo: [8.5, -1.0, 6.5],
        hi: [11.5, 3.0, 13.5],
        cost_mult: 80.0,
    };
    let detoured = nav
        .find_portal_corridor(start, goal, &cost_fn, &[dyn_box])
        .expect("detoured portal corridor");
    assert!(detoured.reached_goal);
    assert!(
        detoured.portals.iter().any(|p| {
            let mz = 0.5 * (p.left[2] + p.right[2]);
            (mz - 10.0).abs() > 3.5
        }),
        "dynamic cost box must deflect Detour corridor into side lane: {:?}",
        detoured.portals
    );

    // 3) Re-querying with empty dynamic_boxes immediately returns straight through center (no mesh mutation).
    let restored = nav
        .find_portal_corridor(start, goal, &cost_fn, &[])
        .expect("restored portal corridor");
    assert!(restored.reached_goal);
    assert!(
        restored.portals.iter().all(|p| {
            let mz = 0.5 * (p.left[2] + p.right[2]);
            (mz - 10.0).abs() < 3.0
        }),
        "mesh must remain unmutated after dynamic query: {:?}",
        restored.portals
    );

    // 4) Off-mesh link must appear in exported portals with is_offmesh_link=true and user_id preserved.
    let mut soup_link = TriangleSoup::default();
    push_box(&mut soup_link, [1.0, -0.5, 1.0], [19.0, 0.0, 19.0]);
    push_box(&mut soup_link, [9.6, 0.0, 1.0], [10.4, 2.5, 15.0]);
    const LINK_ID: u32 = 777;
    let link = ParkourLinkSpec {
        start: [8.0, 0.0, 4.0],
        end: [12.0, 0.0, 4.0],
        dy: 0.0,
        dxz: 4.0,
        kind: ParkourLinkKind::Vault,
        bidirectional: true,
        user_id: LINK_ID,
        apex_y_m: 2.95,
        ceiling_h_m: 6.0,
        launch_pitch_rad: 0.6,
        wall_pos: None,
        wall_normal_xz: None,
    };
    let tile_link = bake_tile(TileCoord { tx: 0, tz: 0 }, bounds_lo, bounds_hi, &soup_link, &cfg, &[link])
        .expect("bake linked tile");
    assert!(nav.add_tile(tile_link));
    let cheap = |uid: u32, dist: f32| if uid == LINK_ID { 1.0 } else { dist };
    let link_corridor = nav
        .find_portal_corridor([4.0, 0.0, 4.0], [16.0, 0.0, 4.0], &cheap, &[])
        .expect("off-mesh link corridor");
    assert!(link_corridor.reached_goal);
    assert!(
        link_corridor
            .portals
            .iter()
            .any(|p| p.is_offmesh_link && p.link_user_id == LINK_ID),
        "portal corridor must expose off-mesh link entry with user_id={LINK_ID}, got {:?}",
        link_corridor.portals
    );
}

#[test]
fn time_weighted_areas_prefer_longer_wide_hall_over_shorter_narrow_corridor() {
    assert_eq!(AREA_WIDE, 6);
    assert_eq!(AREA_NARROW, 7);

    // Two-branch synthetic level:
    // - South lobby (z in [1.0, 5.5]) and North lobby (z in [20.5, 25.0]) spanning x in [2.0, 10.0].
    // - Left branch (shorter, straight 20 m): 1.4 m narrow corridor x in [2.0, 3.4], z in [5.5, 20.5].
    // - Solid divider: x in [3.4, 6.0], z in [5.5, 20.5].
    // - Right branch (longer ~26.7 m): 4.0 m wide hall x in [6.0, 10.0], z in [5.5, 20.5].
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([0.0, -0.5, 0.0], [12.0, 0.0, 26.0]); // continuous floor
    b.add_static_box([0.0, 0.0, 0.0], [12.0, 3.5, 1.0]); // south outer wall
    b.add_static_box([0.0, 0.0, 25.0], [12.0, 3.5, 26.0]); // north outer wall
    b.add_static_box([0.0, 0.0, 1.0], [2.0, 3.5, 25.0]); // west outer wall
    b.add_static_box([10.0, 0.0, 1.0], [12.0, 3.5, 25.0]); // east outer wall
    b.add_static_box([3.4, 0.0, 5.5], [6.0, 3.5, 20.5]); // central divider wall
    b.add_static_box([0.0, 3.5, 0.0], [12.0, 4.0, 26.0]); // ceiling slab (true indoor halls)
    let geom = b.build();

    let reach = ReachabilityTable::build(&PhysicsModel::default(), ReachabilityCapabilities::default());
    let cfg = NavMeshBakeConfig::default();
    let nav = IndoorNavMesh::bake_all(&geom, cfg, &reach)
        .expect("IndoorNavMesh::bake_all should succeed on two-branch level");

    let snap = nav.debug_snapshot(0);
    assert!(
        snap.polys.iter().any(|p| p.area == AREA_WIDE),
        "wide 4.0 m hall must bake AREA_WIDE polygons"
    );
    assert!(
        snap.polys.iter().any(|p| p.area == AREA_NARROW),
        "narrow 1.4 m corridor must bake AREA_NARROW polygons"
    );

    let start = [2.7, 0.0, 3.0];
    let goal = [2.7, 0.0, 23.0];
    let cost_fn = |_uid: u32, _dist: f32| 1.0e6f32;
    let corridor = nav
        .find_portal_corridor(start, goal, &cost_fn, &[])
        .expect("find_portal_corridor should find a route");
    assert!(corridor.reached_goal, "corridor must reach goal");

    let mid_portals: Vec<_> = corridor
        .portals
        .iter()
        .filter(|p| {
            let mz = 0.5 * (p.left[2] + p.right[2]);
            (7.5..=18.5).contains(&mz)
        })
        .collect();
    assert!(
        !mid_portals.is_empty(),
        "corridor should cross mid-level portals, got {:?}",
        corridor.portals
    );
    assert!(
        mid_portals.iter().all(|p| {
            let mx = 0.5 * (p.left[0] + p.right[0]);
            mx >= 5.5
        }),
        "route must take the 4.0 m wide hall (x >= 5.5) instead of the shorter 1.4 m narrow corridor, got {:?}",
        mid_portals
    );
    assert!(
        corridor.portals.iter().any(|p| p.area == AREA_WIDE),
        "corridor through wide hall must traverse AREA_WIDE polygons, got {:?}",
        corridor.portals
    );
}

#[test]
fn special_areas_low_ceil_hazard_and_pit_semantics_preserved_with_clearance_tagging() {
    // Same two-branch layout as above, except the 4.0 m wide hall has a 1.35 m low crouch ceiling
    // in the middle (z in [9.0, 17.0]). AREA_LOW_CEIL (cost 12.0) must NOT be overwritten by
    // AREA_WIDE (cost 1.0), so Detour routes through the standing 1.4 m narrow corridor (cost 2.0).
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([0.0, -0.5, 0.0], [12.0, 0.0, 26.0]);
    b.add_static_box([0.0, 0.0, 0.0], [12.0, 3.5, 1.0]);
    b.add_static_box([0.0, 0.0, 25.0], [12.0, 3.5, 26.0]);
    b.add_static_box([0.0, 0.0, 1.0], [2.0, 3.5, 25.0]);
    b.add_static_box([10.0, 0.0, 1.0], [12.0, 3.5, 25.0]);
    b.add_static_box([3.4, 0.0, 5.5], [6.0, 3.5, 20.5]);
    b.add_static_box([6.0, 1.35, 9.0], [10.0, 3.5, 17.0]); // low crouch ceiling over wide hall
    b.add_static_box([0.0, 3.5, 0.0], [12.0, 4.0, 26.0]);
    let geom = b.build();

    let reach = ReachabilityTable::build(&PhysicsModel::default(), ReachabilityCapabilities::default());
    let mut nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), &reach)
        .expect("bake low-ceil two-branch level");

    let snap = nav.debug_snapshot(0);
    assert!(
        snap.polys.iter().any(|p| p.area == AREA_LOW_CEIL),
        "1.35 m crouch zone in wide hall must preserve AREA_LOW_CEIL"
    );
    assert!(
        snap.polys.iter().any(|p| p.area == AREA_NARROW),
        "1.4 m standing corridor must bake AREA_NARROW"
    );

    let start = [8.0, 0.0, 3.0];
    let goal = [8.0, 0.0, 23.0];
    let cost_fn = |_uid: u32, _dist: f32| 1.0e6f32;

    // Standing narrow corridor (cost 2.0) beats low-ceiling crouch hall (cost 12.0).
    let standing = nav
        .find_portal_corridor(start, goal, &cost_fn, &[])
        .expect("corridor avoiding low ceiling");
    assert!(standing.reached_goal);
    assert!(
        standing.portals.iter().any(|p| {
            let mx = 0.5 * (p.left[0] + p.right[0]);
            let mz = 0.5 * (p.left[2] + p.right[2]);
            (9.0..=17.0).contains(&mz) && mx < 4.0
        }),
        "route should avoid AREA_LOW_CEIL (12.0) via standing narrow corridor (2.0), got {:?}",
        standing.portals
    );

    // Mark the narrow corridor as AREA_HAZARD (cost 25.0) -> now low-ceiling hall (12.0) wins.
    nav.mark_box_area([1.5, -1.0, 10.0], [3.6, 2.0, 16.0], AREA_HAZARD);
    let vs_hazard = nav
        .find_portal_corridor(start, goal, &cost_fn, &[])
        .expect("corridor avoiding AREA_HAZARD");
    assert!(vs_hazard.reached_goal);
    assert!(
        vs_hazard.portals.iter().any(|p| p.area == AREA_LOW_CEIL),
        "AREA_HAZARD (25.0) on narrow corridor must deflect route back to AREA_LOW_CEIL (12.0), got {:?}",
        vs_hazard.portals
    );

    // Mark the low-ceiling hall as AREA_PIT -> excluded completely, forcing route through AREA_HAZARD.
    nav.mark_box_area([5.8, -1.0, 11.0], [10.2, 2.0, 15.0], AREA_PIT);
    let vs_pit = nav
        .find_portal_corridor(start, goal, &cost_fn, &[])
        .expect("corridor excluding AREA_PIT");
    assert!(vs_pit.reached_goal);
    assert!(
        vs_pit.portals.iter().all(|p| p.area != AREA_PIT),
        "AREA_PIT polygons must never be traversed, got {:?}",
        vs_pit.portals
    );
    assert!(
        vs_pit.portals.iter().any(|p| p.area == AREA_HAZARD),
        "excluding wide hall with AREA_PIT must route through AREA_HAZARD branch, got {:?}",
        vs_pit.portals
    );
}

#[test]
fn move_along_surface_projects_forward_clamps_walls_and_returns_none_without_tile() {
    // 1) Default trait implementation on mock backend returns None.
    struct MinimalMockBackend;
    impl NavMeshQueryBackend for MinimalMockBackend {
        fn has_tile_at(&self, _pos: [f32; 3]) -> bool {
            false
        }
        fn find_straight_path(
            &self,
            _start: [f32; 3],
            _goal: [f32; 3],
            _link_cost: LinkCostFn<'_>,
        ) -> Option<(Vec<StraightPathStep>, bool)> {
            None
        }
        fn mark_box_area(&mut self, _lo: [f32; 3], _hi: [f32; 3], _area: u8) {}
        fn link_meta(&self, _user_id: u32) -> Option<ParkourLinkSpec> {
            None
        }
    }
    assert_eq!(
        MinimalMockBackend.move_along_surface([0.0, 0.0, 0.0], [2.0, 0.0, 0.0]),
        None
    );

    // 2) L-shaped indoor corridor:
    //    - South leg: x in [1, 13], z in [1, 5]
    //    - West leg:  x in [1, 5],  z in [1, 13]
    //    - Solid corner block: x in [5, 13], z in [5, 13]
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([0.0, -0.5, 0.0], [14.0, 0.0, 14.0]);
    b.add_static_box([0.0, 0.0, 0.0], [14.0, 3.0, 1.0]);
    b.add_static_box([0.0, 0.0, 13.0], [14.0, 3.0, 14.0]);
    b.add_static_box([0.0, 0.0, 1.0], [1.0, 3.0, 13.0]);
    b.add_static_box([13.0, 0.0, 1.0], [14.0, 3.0, 13.0]);
    b.add_static_box([5.0, 0.0, 5.0], [13.0, 3.0, 13.0]);
    let geom = b.build();

    let reach = ReachabilityTable::build(&PhysicsModel::default(), ReachabilityCapabilities::default());
    let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), &reach)
        .expect("bake L-shaped corridor");

    // Clear forward step stays on floor at target.
    let fwd = nav
        .move_along_surface([3.0, 0.0, 3.0], [9.0, 0.0, 3.0])
        .expect("clear forward move_along_surface should succeed");
    assert!(
        (fwd[0] - 9.0).abs() < 0.25 && (fwd[2] - 3.0).abs() < 0.25 && fwd[1].abs() < 0.25,
        "forward step should project onto [9, 0, 3], got {fwd:?}"
    );

    // Forward step aimed straight into solid wall at z = 5.0 must clamp before the wall.
    let wall_clamped = nav
        .move_along_surface([8.0, 0.0, 3.0], [8.0, 0.0, 10.0])
        .expect("wall-clamped move_along_surface should succeed");
    assert!(
        wall_clamped[2] > 3.5 && wall_clamped[2] < 5.0 && (wall_clamped[0] - 8.0).abs() < 0.5,
        "step into solid wall z=5 must clamp cleanly before z=5 without tunneling, got {wall_clamped:?}"
    );

    // Diagonal step aimed into solid inner corner [5..13] x [5..13] must not tunnel into solid block.
    let corner_clamped = nav
        .move_along_surface([3.0, 0.0, 3.0], [10.0, 0.0, 10.0])
        .expect("corner-clamped move_along_surface should succeed");
    assert!(
        !(corner_clamped[0] > 5.0 && corner_clamped[2] > 5.0),
        "diagonal corner step must never tunnel into solid block [5..13]x[5..13], got {corner_clamped:?}"
    );
    assert!(
        corner_clamped[0] > 1.0 && corner_clamped[2] > 1.0,
        "corner-clamped point must stay inside corridor bounds, got {corner_clamped:?}"
    );

    // No tile covering start -> returns None.
    assert_eq!(
        nav.move_along_surface([80.0, 0.0, 80.0], [85.0, 0.0, 80.0]),
        None,
        "move_along_surface must return None when no tile exists at start"
    );
}

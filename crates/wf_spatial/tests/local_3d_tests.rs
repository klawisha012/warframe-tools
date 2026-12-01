use wf_spatial::landscape::LandscapeGeometryBuilder;
use wf_spatial::local_3d::{plan_local_3d, Local3DConfig};
use wf_spatial::navmesh::Nav;
use wf_spatial::taboo::{seg_hits_aabb, TabooMemory};

#[test]
fn doorway_and_wall_around_pure_static_collision_zero_corridor_clips() {
    let mut b = LandscapeGeometryBuilder::new();
    // Solid floor: x in [-2, 20], z in [-8, 10], top at y = 0.0
    b.add_static_box([-2.0, -0.5, -8.0], [20.0, 0.0, 10.0]);
    // Dividing wall at x in [7.5, 8.5] with a 3.0 m doorway at z in [3.5, 6.5]
    b.add_static_box([7.5, 0.0, -8.0], [8.5, 4.0, 3.5]);
    b.add_static_box([7.5, 0.0, 6.5], [8.5, 4.0, 10.0]);
    // Lintel above doorway at y in [2.6, 4.0]
    b.add_static_box([7.5, 2.6, 3.5], [8.5, 4.0, 6.5]);
    let geom = b.build();

    let cfg = Local3DConfig::default();
    let start = [1.0, 0.0, 0.0];
    let goal = [15.0, 0.0, 0.0];
    let path = plan_local_3d(&geom, None, start, goal, &[], &[], None, &cfg)
        .expect("must find 3D corridor through offset doorway");

    assert!(path.reached_goal, "expected full reach to goal, got partial={}", path.partial);
    assert!(path.pts.len() >= 3, "must bend through offset doorway, pts={:?}", path.pts);
    // Must pass through the doorway opening (z in [3.5, 6.5]) near x = 8
    assert!(
        path.pts.iter().any(|p| p[2] > 3.2),
        "path must route through doorway around z=5, got {:?}",
        path.pts
    );
    // Corridor Integrity Guard: zero wall clips on all walking segments!
    let clips = Nav::audit_corridor_clips(&geom, &path.pts, &path.jumps);
    assert!(clips.is_empty(), "Corridor Integrity Guard failed with clips: {:?}", clips);
}

#[test]
fn multi_floor_balcony_climb_and_drop_pure_static_collision() {
    let mut b = LandscapeGeometryBuilder::new();
    // Ground floor: x in [-2, 16], z in [-5, 5], top at y = 0.0
    b.add_static_box([-2.0, -0.5, -5.0], [16.0, 0.0, 5.0]);
    // Raised balcony: x in [6.0, 15.0], z in [-4.0, 4.0], top at y = 3.6 (solid slab 3.2..3.6)
    b.add_static_box([6.0, 3.2, -4.0], [15.0, 3.6, 4.0]);
    let geom = b.build();

    let cfg = Local3DConfig::default();
    // 1. Climb from ground floor up onto balcony
    let climb = plan_local_3d(&geom, None, [1.0, 0.0, 0.0], [11.0, 3.6, 0.0], &[], &[], None, &cfg)
        .expect("must find parkour climb path onto balcony");
    assert!(climb.reached_goal, "expected to reach balcony goal");
    assert!(
        climb.jumps.iter().any(|&j| j),
        "climbing 3.6 m balcony must include a parkour jump segment"
    );
    let last_y = climb.pts.last().unwrap()[1];
    assert!((last_y - 3.6).abs() < 0.6, "must land on balcony y=3.6, got {last_y}");
    let climb_clips = Nav::audit_corridor_clips(&geom, &climb.pts, &climb.jumps);
    assert!(climb_clips.is_empty(), "balcony climb walking clips: {:?}", climb_clips);

    // 2. Drop from balcony back to ground floor
    let drop = plan_local_3d(&geom, None, [11.0, 3.6, 0.0], [1.0, 0.0, 0.0], &[], &[], None, &cfg)
        .expect("must find drop path from balcony to ground");
    assert!(drop.reached_goal, "expected to reach ground goal from balcony");
    assert!(drop.jumps.iter().any(|&j| j), "dropping 3.6 m must include a jump/drop segment");
    let drop_clips = Nav::audit_corridor_clips(&geom, &drop.pts, &drop.jumps);
    assert!(drop_clips.is_empty(), "balcony drop walking clips: {:?}", drop_clips);
}

#[test]
fn respawn_pit_and_taboo_memory_avoidance() {
    let mut b = LandscapeGeometryBuilder::new();
    // Wide open floor: x in [-2, 20], z in [-10, 10], top at y = 0.0
    b.add_static_box([-2.0, -0.5, -10.0], [20.0, 0.0, 10.0]);
    let geom = b.build();

    let pit = ([5.5, -2.0, -2.5], [10.5, 2.5, 2.5]);
    let cfg = Local3DConfig::default();
    let start = [1.0, 0.0, 0.0];
    let goal = [16.0, 0.0, 0.0];

    // 1. Avoid RespawnPit in the middle of the room
    let path_pit = plan_local_3d(&geom, None, start, goal, &[], &[pit], None, &cfg)
        .expect("must route around RespawnPit");
    assert!(path_pit.reached_goal);
    for w in path_pit.pts.windows(2) {
        assert!(
            !seg_hits_aabb(w[0], w[1], pit.0, pit.1),
            "segment {:?} -> {:?} must not enter RespawnPit {:?}",
            w[0],
            w[1],
            pit
        );
    }

    // 2. Add TabooMemory stall hotspot on the +Z detour side -> must choose the -Z detour side!
    let mut taboo = TabooMemory::new();
    taboo.record_stall([8.0, 0.0, 4.5], [1.0, 0.0, 0.0], None, 10.0);
    taboo.record_stall([8.0, 0.0, 4.5], [1.0, 0.0, 0.0], None, 10.1);
    let path_taboo = plan_local_3d(&geom, None, start, goal, &[], &[pit], Some((&taboo, 10.5)), &cfg)
        .expect("must route around both RespawnPit and TabooMemory");
    assert!(path_taboo.reached_goal);
    assert!(
        path_taboo.pts.iter().any(|p| p[2] < -2.2),
        "with +Z blocked by TabooMemory, route must detour via -Z, got {:?}",
        path_taboo.pts
    );
}

#[test]
fn sealed_room_returns_best_progress_partial_path() {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -6.0], [20.0, 0.0, 6.0]);
    // Completely solid wall across the whole room at x = 8
    b.add_static_box([7.5, 0.0, -6.0], [8.5, 8.0, 6.0]);
    let geom = b.build();

    let cfg = Local3DConfig {
        max_expansions: 300,
        ..Local3DConfig::default()
    };
    let path = plan_local_3d(&geom, None, [1.0, 0.0, 0.0], [15.0, 0.0, 0.0], &[], &[], None, &cfg)
        .expect("must gracefully return partial best-progress path");
    assert!(!path.reached_goal, "goal behind sealed wall must not report reached_goal");
    assert!(path.partial, "must flag partial path");
    let end = *path.pts.last().unwrap();
    assert!(end[0] > 4.0 && end[0] < 7.5, "partial path must advance toward wall without clipping, end={:?}", end);
    let clips = Nav::audit_corridor_clips(&geom, &path.pts, &path.jumps);
    assert!(clips.is_empty(), "partial path must still pass Corridor Integrity Guard: {:?}", clips);
}

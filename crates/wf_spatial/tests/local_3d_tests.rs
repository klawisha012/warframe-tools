use wf_spatial::landscape::LandscapeGeometryBuilder;
use wf_spatial::local_3d::{
    audit_corridor_clips, plan_local_3d, plan_local_3d_with_reachability, seg_hits_aabb,
    Local3DConfig, SMOOTH_CLEARANCE_MIN_M, WALL_CENTER_PENALTY_RADIUS_M,
};
use wf_spatial::physics::PhysicsModel;
use wf_spatial::reachability::{ReachabilityCapabilities, ReachabilityTable};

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
    let path = plan_local_3d(&geom, start, goal, &[], &[], &cfg)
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
    let clips = audit_corridor_clips(&geom, &path.pts, &path.jumps);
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
    let climb = plan_local_3d(&geom, [1.0, 0.0, 0.0], [11.0, 3.6, 0.0], &[], &[], &cfg)
        .expect("must find parkour climb path onto balcony");
    assert!(climb.reached_goal, "expected to reach balcony goal");
    assert!(
        climb.jumps.iter().any(|&j| j),
        "climbing 3.6 m balcony must include a parkour jump segment"
    );
    let last_y = climb.pts.last().unwrap()[1];
    assert!((last_y - 3.6).abs() < 0.6, "must land on balcony y=3.6, got {last_y}");
    let climb_clips = audit_corridor_clips(&geom, &climb.pts, &climb.jumps);
    assert!(climb_clips.is_empty(), "balcony climb walking clips: {:?}", climb_clips);

    // 2. Drop from balcony back to ground floor
    let drop = plan_local_3d(&geom, [11.0, 3.6, 0.0], [1.0, 0.0, 0.0], &[], &[], &cfg)
        .expect("must find drop path from balcony to ground");
    assert!(drop.reached_goal, "expected to reach ground goal from balcony");
    assert!(drop.jumps.iter().any(|&j| j), "dropping 3.6 m must include a jump/drop segment");
    let drop_clips = audit_corridor_clips(&geom, &drop.pts, &drop.jumps);
    assert!(drop_clips.is_empty(), "balcony drop walking clips: {:?}", drop_clips);
}

#[test]
fn respawn_pit_avoidance() {
    let mut b = LandscapeGeometryBuilder::new();
    // Wide open floor: x in [-2, 20], z in [-10, 10], top at y = 0.0
    b.add_static_box([-2.0, -0.5, -10.0], [20.0, 0.0, 10.0]);
    let geom = b.build();

    let pit_center = ([5.5, -2.0, -2.5], [10.5, 2.5, 2.5]);
    let cfg = Local3DConfig::default();
    let start = [1.0, 0.0, 0.0];
    let goal = [16.0, 0.0, 0.0];

    // 1. Avoid RespawnPit in the middle of the room
    let path_pit = plan_local_3d(&geom, start, goal, &[], &[pit_center], &cfg)
        .expect("must route around RespawnPit");
    assert!(path_pit.reached_goal);
    for w in path_pit.pts.windows(2) {
        assert!(
            !seg_hits_aabb(w[0], w[1], pit_center.0, pit_center.1),
            "segment {:?} -> {:?} must not enter RespawnPit {:?}",
            w[0],
            w[1],
            pit_center
        );
    }

    // 2. Add second RespawnPit blocking the +Z detour side -> must choose the -Z detour side!
    let pit_plus_z = ([5.5, -2.0, 2.5], [10.5, 2.5, 10.5]);
    let path_dual = plan_local_3d(&geom, start, goal, &[], &[pit_center, pit_plus_z], &cfg)
        .expect("must route around both RespawnPits via -Z");
    assert!(path_dual.reached_goal);
    for w in path_dual.pts.windows(2) {
        assert!(!seg_hits_aabb(w[0], w[1], pit_center.0, pit_center.1));
        assert!(!seg_hits_aabb(w[0], w[1], pit_plus_z.0, pit_plus_z.1));
    }
    assert!(
        path_dual.pts.iter().any(|p| p[2] < -2.2),
        "with +Z blocked by RespawnPit, route must detour via -Z, got {:?}",
        path_dual.pts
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
    let path = plan_local_3d(&geom, [1.0, 0.0, 0.0], [15.0, 0.0, 0.0], &[], &[], &cfg)
        .expect("must gracefully return partial best-progress path");
    assert!(!path.reached_goal, "goal behind sealed wall must not report reached_goal");
    assert!(path.partial, "must flag partial path");
    let end = *path.pts.last().unwrap();
    assert!(end[0] > 4.0 && end[0] < 7.5, "partial path must advance toward wall without clipping, end={:?}", end);
    let clips = audit_corridor_clips(&geom, &path.pts, &path.jumps);
    assert!(clips.is_empty(), "partial path must still pass Corridor Integrity Guard: {:?}", clips);
}

#[test]
fn two_band_climb_finds_mezzanine_under_high_rafter_with_clear_apex() {
    let mut b = LandscapeGeometryBuilder::new();
    // Ground floor: x in [-2, 16], z in [-5, 5], top at y = 0.0
    b.add_static_box([-2.0, -0.5, -5.0], [16.0, 0.0, 5.0]);
    // Mezzanine balcony at y = 4.0 with thick vertical front face (0.0..4.0) so diagonal is blocked
    b.add_static_box([6.0, 0.0, -4.0], [15.0, 4.0, 4.0]);
    // High decorative Orokin rafter/roof slab at y = 11.5 directly above the mezzanine
    b.add_static_box([5.5, 11.0, -5.0], [15.5, 11.5, 5.0]);
    let geom = b.build();

    let cfg = Local3DConfig::default();
    let climb = plan_local_3d(&geom, [2.0, 0.0, 0.0], [11.0, 4.0, 0.0], &[], &[], &cfg)
        .expect("must find mezzanine climb even with high rafter overhead");
    assert!(climb.reached_goal, "expected to reach mezzanine under rafter, pts={:?}", climb.pts);
    assert!(
        climb.pts.iter().any(|p| p[1] > 4.05 && p[0] < 6.0),
        "must emit vertical climb apex before crossing solid front lip, pts={:?}",
        climb.pts
    );
    let clips = audit_corridor_clips(&geom, &climb.pts, &climb.jumps);
    assert!(clips.is_empty(), "mezzanine climb walking clips: {:?}", clips);
}

#[test]
fn narrow_doorway_remains_passable_with_tight_capsule_clearance() {
    assert!((SMOOTH_CLEARANCE_MIN_M - 0.70).abs() < 1e-6);
    assert!((WALL_CENTER_PENALTY_RADIUS_M - 1.10).abs() < 1e-6);

    let mut b = LandscapeGeometryBuilder::new();
    // Solid floor: x in [-2, 20], z in [-5, 5], top at y = 0.0
    b.add_static_box([-2.0, -0.5, -5.0], [20.0, 0.0, 5.0]);
    // Dividing wall at x in [7.5, 8.5] with a narrow 1.10 m doorway at z in [-0.55, 0.55]
    b.add_static_box([7.5, 0.0, -5.0], [8.5, 4.0, -0.55]);
    b.add_static_box([7.5, 0.0, 0.55], [8.5, 4.0, 5.0]);
    b.add_static_box([7.5, 2.5, -0.55], [8.5, 4.0, 0.55]);
    let geom = b.build();

    let cfg = Local3DConfig::default();
    assert!((cfg.capsule_radius_m - 0.36).abs() < 1e-6);

    // 1. Centered approach through 1.10 m doorway (half-width 0.55 m < SMOOTH_CLEARANCE_MIN_M)
    let path = plan_local_3d(&geom, [1.0, 0.0, 0.0], [15.0, 0.0, 0.0], &[], &[], &cfg)
        .expect("must route through narrow 1.10 m doorway");
    assert!(path.reached_goal, "narrow 1.10 m doorway must remain reachable, pts={:?}", path.pts);
    let clips = audit_corridor_clips(&geom, &path.pts, &path.jumps);
    assert!(clips.is_empty(), "narrow doorway walking clips: {:?}", clips);

    // 2. Slightly off-center start/goal whose direct line passes cleanly through the 1.10 m opening
    let off = plan_local_3d(&geom, [1.0, 0.0, -0.30], [15.0, 0.0, 0.30], &[], &[], &cfg)
        .expect("must route diagonally through narrow 1.10 m doorway");
    assert!(off.reached_goal, "off-center narrow doorway must remain reachable, pts={:?}", off.pts);
    let off_clips = audit_corridor_clips(&geom, &off.pts, &off.jumps);
    assert!(off_clips.is_empty(), "off-center narrow doorway walking clips: {:?}", off_clips);
}

fn z_at_x(pts: &[[f32; 3]], x: f32) -> Option<f32> {
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        if (a[0] <= x && b[0] >= x) || (a[0] >= x && b[0] <= x) {
            let dx = b[0] - a[0];
            if dx.abs() < 1e-5 {
                return Some(0.5 * (a[2] + b[2]));
            }
            let t = (x - a[0]) / dx;
            return Some(a[2] + (b[2] - a[2]) * t);
        }
    }
    None
}

#[test]
fn wide_doorway_and_hallway_center_route_away_from_walls() {
    // 1. Wide 3.6 m offset doorway (z in [2.4, 6.0], center 4.2): route must center instead of grazing jamb at z=3.0.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -4.0], [20.0, 0.0, 10.0]);
    b.add_static_box([7.5, 0.0, -4.0], [8.5, 4.0, 2.4]);
    b.add_static_box([7.5, 0.0, 6.0], [8.5, 4.0, 10.0]);
    b.add_static_box([7.5, 2.6, 2.4], [8.5, 4.0, 6.0]);
    let geom = b.build();

    let cfg = Local3DConfig::default();
    let path = plan_local_3d(&geom, [1.0, 0.0, 0.0], [15.0, 0.0, 0.0], &[], &[], &cfg)
        .expect("must route through wide offset doorway");
    assert!(path.reached_goal, "wide doorway must reach goal, pts={:?}", path.pts);
    let door_z = z_at_x(&path.pts, 8.0).expect("path must cross doorway plane x=8.0");
    assert!(
        door_z >= 3.5 && door_z <= 4.9,
        "route must pass near doorway center (z~4.2, >=1.1 m from jambs [2.4, 6.0]), got door_z={door_z:.2}, pts={:?}",
        path.pts
    );
    let clips = audit_corridor_clips(&geom, &path.pts, &path.jumps);
    assert!(clips.is_empty(), "wide doorway walking clips: {:?}", clips);

    // 2. Wide straight hallway (z in [-3.0, 3.0]): endpoints 0.60 m from north wall must pull inward toward center.
    let mut hb = LandscapeGeometryBuilder::new();
    hb.add_static_box([-2.0, -0.5, -3.5], [20.0, 0.0, 3.5]);
    hb.add_static_box([-2.0, 0.0, -3.5], [20.0, 4.0, -3.0]);
    hb.add_static_box([-2.0, 0.0, 3.0], [20.0, 4.0, 3.5]);
    let hgeom = hb.build();

    let hpath = plan_local_3d(&hgeom, [1.0, 0.0, 2.40], [16.0, 0.0, 2.40], &[], &[], &cfg)
        .expect("must route down wide hallway");
    assert!(hpath.reached_goal, "wide hallway must reach goal, pts={:?}", hpath.pts);
    let mid_z = z_at_x(&hpath.pts, 8.5).expect("hallway path must cross midpoint x=8.5");
    assert!(
        mid_z < 3.0 - WALL_CENTER_PENALTY_RADIUS_M,
        "hallway route must pull > {:.2} m away from z=3.0 wall, got mid_z={mid_z:.2}, pts={:?}",
        WALL_CENTER_PENALTY_RADIUS_M,
        hpath.pts
    );
    let hclips = audit_corridor_clips(&hgeom, &hpath.pts, &hpath.jumps);
    assert!(hclips.is_empty(), "wide hallway walking clips: {:?}", hclips);
}

#[test]
fn wide_low_ceiling_hallway_still_centers_route_laterally() {
    // Wide hallway (z in [-3.0, 3.0]) with a low 2.1 m ceiling: low ceiling (<= 2.25 m)
    // must NOT mask lateral wall distance in A* centering.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -3.5], [20.0, 0.0, 3.5]);
    b.add_static_box([-2.0, 0.0, -3.5], [20.0, 2.5, -3.0]);
    b.add_static_box([-2.0, 0.0, 3.0], [20.0, 2.5, 3.5]);
    b.add_static_box([-2.0, 2.1, -3.5], [20.0, 2.5, 3.5]);
    let geom = b.build();

    let cfg = Local3DConfig::default();
    let path = plan_local_3d(&geom, [1.0, 0.0, 2.40], [16.0, 0.0, 2.40], &[], &[], &cfg)
        .expect("must route down low-ceiling wide hallway");
    assert!(path.reached_goal, "low-ceiling hallway must reach goal, pts={:?}", path.pts);
    let mid_z = z_at_x(&path.pts, 8.5).expect("hallway path must cross midpoint x=8.5");
    assert!(
        mid_z < 3.0 - WALL_CENTER_PENALTY_RADIUS_M,
        "low-ceiling (2.1 m) hallway must still pull > {:.2} m away from z=3.0 wall, got mid_z={mid_z:.2}, pts={:?}",
        WALL_CENTER_PENALTY_RADIUS_M,
        path.pts
    );
    let clips = audit_corridor_clips(&geom, &path.pts, &path.jumps);
    assert!(clips.is_empty(), "low-ceiling hallway walking clips: {:?}", clips);
}

#[test]
fn smooth_walking_runs_does_not_cut_corners_below_smooth_clearance_min() {
    let mut b = LandscapeGeometryBuilder::new();
    // 4.5 m wide L-shaped corridor with sharp 90-degree inner corner at (x=5.2, z=4.5).
    // From start (1.5, 2.0), the greedy shortcut to (7.5, 5.0) passes ~0.58 m from the corner:
    // accepted by legacy 0.54 m smoothing, rejected by SMOOTH_CLEARANCE_MIN_M (0.70 m).
    b.add_static_box([-2.0, -0.5, -2.0], [14.0, 0.0, 14.0]);
    b.add_static_box([-2.0, 0.0, -1.0], [12.0, 4.0, 0.0]);
    b.add_static_box([10.0, 0.0, -1.0], [11.0, 4.0, 12.0]);
    b.add_static_box([-2.0, 0.0, 4.5], [5.2, 4.0, 12.0]);
    let geom = b.build();

    let cfg = Local3DConfig::default();
    let path = plan_local_3d(&geom, [1.5, 0.0, 2.0], [7.5, 0.0, 8.0], &[], &[], &cfg)
        .expect("must route around 90-degree L-corner");
    assert!(path.reached_goal, "L-corner route must reach goal, pts={:?}", path.pts);

    for (i, w) in path.pts.windows(2).enumerate() {
        if path.jumps[i] {
            continue;
        }
        assert!(
            geom.corridor_sweep(w[0], w[1], SMOOTH_CLEARANCE_MIN_M).is_none(),
            "walking segment {i} ({:?} -> {:?}) cut corner below SMOOTH_CLEARANCE_MIN_M ({} m); pts={:?}",
            w[0],
            w[1],
            SMOOTH_CLEARANCE_MIN_M,
            path.pts
        );
    }
    let clips = audit_corridor_clips(&geom, &path.pts, &path.jumps);
    assert!(clips.is_empty(), "L-corner walking clips: {:?}", clips);
}

#[test]
fn wall_grazing_start_nudges_off_wall_and_sweeps_seg_zero_clean() {
    let mut b = LandscapeGeometryBuilder::new();
    // Wide hallway: floor y = 0, walls at z = -3.0 and z = 3.0.
    b.add_static_box([-2.0, -0.5, -3.5], [18.0, 0.0, 3.5]);
    b.add_static_box([-2.0, 0.0, -3.5], [18.0, 4.0, -3.0]);
    b.add_static_box([-2.0, 0.0, 3.0], [18.0, 4.0, 3.5]);
    let geom = b.build();

    let cfg = Local3DConfig::default();
    // Start is 0.15 m from the z=3.0 wall (< capsule_radius_m = 0.36 m).
    let path = plan_local_3d(&geom, [1.0, 0.0, 2.85], [14.0, 0.0, 0.0], &[], &[], &cfg)
        .expect("must recover from wall-grazing start");
    assert!(
        path.reached_goal && path.pts.len() >= 2,
        "wall-grazing start must still reach goal instead of 1-point fallback; pts={:?}",
        path.pts
    );
    assert!(
        geom.corridor_sweep(path.pts[0], path.pts[1], cfg.capsule_radius_m).is_none(),
        "seg_idx == 0 ({:?} -> {:?}) must pass corridor_sweep",
        path.pts[0],
        path.pts[1]
    );
    let clips = audit_corridor_clips(&geom, &path.pts, &path.jumps);
    assert!(clips.is_empty(), "wall-grazing start walking clips: {:?}", clips);
}

fn build_balcony_with_railing_and_stairs(low_ceiling_y: Option<f32>) -> wf_spatial::physx::Geometry {
    let mut b = LandscapeGeometryBuilder::new();
    // Ground floor: x in [-2, 18], z in [-20, 4.5], top at y = 0.0
    b.add_static_box([-2.0, -0.5, -20.0], [18.0, 0.0, 4.5]);
    // North and east room walls (balcony sits in the NE corner)
    b.add_static_box([-2.0, 0.0, 4.0], [16.5, 8.0, 4.5]);
    b.add_static_box([16.0, 0.0, -20.0], [16.5, 8.0, 4.5]);
    // Raised balcony: x in [6.0, 16.0], z in [-4.0, 4.0], top at y = 4.0
    b.add_static_box([6.0, 0.0, -4.0], [16.0, 4.0, 4.0]);
    // 1.2 m front railing along the balcony edge (y in [4.0, 5.2])
    b.add_static_box([6.0, 4.0, -4.0], [6.35, 5.2, 4.0]);
    // 1.2 m side railing on the -Z balcony edge outside the staircase opening (x in [7.0, 12.0])
    b.add_static_box([6.0, 4.0, -4.0], [7.0, 5.2, -3.65]);
    b.add_static_box([12.0, 4.0, -4.0], [16.0, 5.2, -3.65]);
    // 14 m side staircase along -Z (z from -18.0 up to -4.0, width x in [7.0, 12.0])
    // 16 steps of 0.25 m rise each, 0.875 m tread depth -> total run 14.0 m, total rise 4.0 m.
    // Side balustrades along x in [6.65, 7.0] and [12.0, 12.35] so the stairwell is entered from z=-18.
    b.add_static_box([6.65, 0.0, -18.0], [7.0, 5.2, -4.0]);
    b.add_static_box([12.0, 0.0, -18.0], [12.35, 5.2, -4.0]);
    for step in 0..16 {
        let y_top = (step + 1) as f32 * 0.25;
        let z0 = -18.0 + step as f32 * 0.875;
        let z1 = z0 + 0.875;
        b.add_static_box([7.0, 0.0, z0], [12.0, y_top, z1]);
    }
    if let Some(cy) = low_ceiling_y {
        // Low ceiling spanning the room and balcony
        b.add_static_box([-2.0, cy, -20.0], [18.0, cy + 0.5, 4.5]);
    }
    b.build()
}

fn default_test_reachability() -> ReachabilityTable {
    let model = PhysicsModel {
        bj_vh: 21.0,
        sprint_speed: 7.6,
        ..PhysicsModel::default()
    };
    ReachabilityTable::build(&model, ReachabilityCapabilities::default())
}

#[test]
fn balcony_with_railing_and_side_staircase_routes_direct_parkour_shortcut() {
    let geom = build_balcony_with_railing_and_stairs(None);
    let cfg = Local3DConfig::default();
    let reach = default_test_reachability();

    let path = plan_local_3d_with_reachability(
        &geom,
        [2.0, 0.0, 0.0],
        [11.0, 4.0, 0.0],
        &[],
        &[],
        &cfg,
        &reach,
    )
    .expect("must find direct parkour shortcut over balcony railing");

    assert!(path.reached_goal, "must reach balcony goal, pts={:?}", path.pts);
    assert!(
        path.jumps.iter().any(|&j| j),
        "must choose direct parkour jump over 1.2 m railing instead of 14 m staircase; pts={:?}",
        path.pts
    );
    assert!(
        path.pts.iter().all(|p| p[2] > -6.0),
        "shortcut must stay near balcony front instead of detouring down -Z stairs; pts={:?}",
        path.pts
    );
    let clips = audit_corridor_clips(&geom, &path.pts, &path.jumps);
    assert!(clips.is_empty(), "balcony railing shortcut walking clips: {:?}", clips);
}

#[test]
fn central_partition_with_ground_detour_routes_via_vault_or_gap_leap() {
    let mut b = LandscapeGeometryBuilder::new();
    // Wide open floor: x in [-2, 20], z in [-16, 16], top at y = 0.0
    b.add_static_box([-2.0, -0.5, -16.0], [20.0, 0.0, 16.0]);
    // Central 3.5 m partition at x in [7.5, 8.5], z in [-12.0, 12.0] (long ground detour)
    b.add_static_box([7.5, 0.0, -12.0], [8.5, 3.5, 12.0]);
    let geom = b.build();

    let cfg = Local3DConfig::default();
    let reach = default_test_reachability();

    let path = plan_local_3d_with_reachability(
        &geom,
        [2.0, 0.0, 0.0],
        [15.0, 0.0, 0.0],
        &[],
        &[],
        &cfg,
        &reach,
    )
    .expect("must vault over central 3.5 m partition");

    assert!(path.reached_goal, "must reach goal across partition, pts={:?}", path.pts);
    assert!(
        path.jumps.iter().any(|&j| j),
        "must choose Vault / Gap-Leap over 3.5 m partition instead of 24+ m ground detour; pts={:?}",
        path.pts
    );
    assert!(
        path.pts.iter().all(|p| p[2].abs() < 4.5),
        "vault route must go over partition near z=0 instead of detouring to |z|>12; pts={:?}",
        path.pts
    );
    let clips = audit_corridor_clips(&geom, &path.pts, &path.jumps);
    assert!(clips.is_empty(), "central partition vault walking clips: {:?}", clips);
}

#[test]
fn balcony_with_low_ceiling_blocking_railing_vault_falls_back_to_stairs() {
    // Ceiling at y = 6.5 -> max capsule bottom is 6.5 - 1.33 - 0.05 = 5.12 < 5.2 railing top,
    // while standing headroom on balcony (2.5 m) remains clear for walking the stairs.
    let geom = build_balcony_with_railing_and_stairs(Some(6.5));
    let cfg = Local3DConfig::default();
    let reach = default_test_reachability();

    let path = plan_local_3d_with_reachability(
        &geom,
        [2.0, 0.0, 0.0],
        [11.0, 4.0, 0.0],
        &[],
        &[],
        &cfg,
        &reach,
    )
    .expect("must fall back to staircase when low ceiling blocks railing vault");

    assert!(path.reached_goal, "must reach balcony goal via stairs, pts={:?}", path.pts);
    assert!(
        path.pts.iter().any(|p| p[2] < -10.0),
        "low ceiling blocking railing vault must fall back to -Z staircase; pts={:?}",
        path.pts
    );
    assert!(
        path.pts.iter().all(|p| p[1] < 5.0),
        "low ceiling fallback must not vault above 5.2 m railing; pts={:?}",
        path.pts
    );
    let clips = audit_corridor_clips(&geom, &path.pts, &path.jumps);
    assert!(clips.is_empty(), "low-ceiling staircase fallback walking clips: {:?}", clips);
}

#[test]
fn elastic_corridor_centering_eliminates_pillar_barrier_zigzag_and_smooths_ramp() {
    use wf_spatial::physx::{DynamicObstacle, DynamicObstacleKind};

    // 1. Wide Orokin hall with a protruding corner pillar + mid-lane PopUpBarrier on the left
    //    and a wide-open right lane: elastic centering + 2nd string-pull must avoid hugging the
    //    pillar/barrier corner and emit a smooth, low-vertex centered path.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-4.0, -0.5, -2.0], [16.0, 0.0, 22.0]);
    b.add_static_box([-4.0, 0.0, -2.0], [-3.0, 5.0, 22.0]);
    b.add_static_box([14.0, 0.0, -2.0], [15.0, 5.0, 22.0]);
    // Protruding pillar on the left side of the corridor (x in [-3, 3.0], z in [6, 12]).
    b.add_static_box([-3.0, 0.0, 6.0], [3.0, 5.0, 12.0]);
    let geom = b.build();
    let barrier = DynamicObstacle {
        kind: DynamicObstacleKind::PopUpBarrier,
        lo: [3.2, 0.0, 8.2],
        hi: [4.2, 1.3, 10.2],
        pose: None,
        shape: None,
    };

    let cfg = Local3DConfig::default();
    let path = plan_local_3d(&geom, [0.5, 0.0, 1.0], [1.0, 0.0, 19.0], &[barrier], &[], &cfg)
        .expect("must route smoothly around pillar and PopUpBarrier");
    assert!(path.reached_goal, "must reach goal, pts={:?}", path.pts);
    assert!(
        path.pts.len() <= 6,
        "smoothed route around pillar/barrier should collapse zig-zags (<= 6 pts), got {}: {:?}",
        path.pts.len(),
        path.pts
    );
    let min_mid_x = path.pts[1..path.pts.len() - 1]
        .iter()
        .map(|p| p[0])
        .fold(f32::INFINITY, f32::min);
    assert!(
        min_mid_x >= 4.4,
        "elastic centering must push interior waypoints clear of pillar+PopUpBarrier (x >= 4.4), got min_x={:.2}, pts={:?}",
        min_mid_x,
        path.pts
    );
    let clips = audit_corridor_clips(&geom, &path.pts, &path.jumps);
    assert!(clips.is_empty(), "centered corridor must have zero clips: {:?}", clips);

    // 2. Long straight staircase (14 m run, 4.0 m rise): sloped string-pull must collapse
    //    per-step grid nodes into a clean straight climb instead of a multi-kink staircase.
    let mut sb = LandscapeGeometryBuilder::new();
    sb.add_static_box([0.0, -0.5, -2.0], [6.0, 0.0, 2.0]);
    for step in 0..16 {
        let y_top = (step + 1) as f32 * 0.25;
        let z0 = 2.0 + step as f32 * 0.875;
        sb.add_static_box([0.0, 0.0, z0], [6.0, y_top, z0 + 0.875]);
    }
    sb.add_static_box([0.0, 0.0, 16.0], [6.0, 4.0, 20.0]);
    let sgeom = sb.build();
    let spath = plan_local_3d(&sgeom, [3.0, 0.0, 0.0], [3.0, 4.0, 18.0], &[], &[], &cfg)
        .expect("must route up straight staircase");
    assert!(spath.reached_goal, "staircase route must reach top, pts={:?}", spath.pts);
    assert!(
        spath.pts.len() <= 4,
        "sloped string-pull must collapse 14 m straight staircase to <= 4 pts, got {}: {:?}",
        spath.pts.len(),
        spath.pts
    );
}

#[test]
fn local_3d_does_not_detour_sideways_via_sub_walking_vault_edges() {
    // Repro from Ukko replay tas_1796592268736 route v15 (z=76.5 -> 49.5):
    // Wide open hall where walking straight down x = 1.5 m is completely clear, while a thin
    // center post at x = 0 blocks the fast direct-line shortcut and a low 1.0 m curb at
    // x = -1.5..0.0 blocks the diagonal-left walk step (triggering 2c. Vault / Gap-Leap).
    // Pricing Vault edges at airborne BulletJump speed (~21 m/s) while pricing walking at ground
    // speed (~10 m/s) makes a 7+ m diagonal Vault detour cheaper than walking straight!
    let mut b = LandscapeGeometryBuilder::new();
    // Wide hall floor with an open side pit on the left (x in [-5.5, -0.8], z in [2.5, 8.5])
    // and a thin center post at x = 0 blocking only the fast direct-line shortcut.
    b.add_static_box([-0.8, -0.5, -2.0], [14.0, 0.0, 32.0]);  // main straight corridor (14.8 m wide!)
    b.add_static_box([-14.0, -0.5, -2.0], [-5.5, 0.0, 32.0]); // left walkway beyond side pit
    b.add_static_box([-5.5, -0.5, -2.0], [-0.8, 0.0, 2.5]);   // floor before pit
    b.add_static_box([-5.5, -0.5, 8.5], [-0.8, 0.0, 32.0]);   // floor after pit
    b.add_static_box([-0.3, 0.0, 14.0], [0.3, 2.5, 15.0]);    // thin post blocking direct-line
    let geom = b.build();

    let cfg = Local3DConfig::default();
    let path = plan_local_3d(&geom, [0.0, 0.0, 1.5], [0.0, 0.0, 28.0], &[], &[], &cfg)
        .expect("must route straight through hall");
    assert!(path.reached_goal, "must reach goal, pts={:?}", path.pts);
    let max_abs_x = path
        .pts
        .iter()
        .map(|p| p[0].abs())
        .fold(0.0f32, f32::max);
    assert!(
        max_abs_x <= 3.5,
        "must not detour sideways via cheap Vault edges (max |x|={:.2} m > 3.5 m), pts={:?}",
        max_abs_x,
        path.pts
    );
}

#[test]
fn slanted_buttress_and_narrow_lane_centering_avoids_clip() {
    use wf_spatial::level_render::{analyze_path_clearance, ClearanceClass};

    // Corridor with Orokin-style low knee-height buttresses (y in 0.15..0.65) and high shoulder
    // ribs (y in 1.25..1.85) jutting out 0.65 m from the z=2.0 wall — invisible to a waist-only
    // (y+0.90) clearance probe!
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -2.5], [22.0, 0.0, 2.5]); // floor
    b.add_static_box([-2.0, 0.0, -2.5], [22.0, 3.5, -2.0]); // -Z wall
    b.add_static_box([-2.0, 0.0, 2.0], [22.0, 3.5, 2.5]); // +Z wall
    // Protruding knee-height & shoulder-height wall ribs at x=5..15, z=1.15..2.0
    b.add_static_box([4.0, 0.15, 1.15], [16.0, 0.65, 2.0]);
    b.add_static_box([4.0, 1.25, 1.15], [16.0, 1.85, 2.0]);
    let geom = b.build();

    let cfg = Local3DConfig::default();
    let path = plan_local_3d(&geom, [0.5, 0.0, 1.55], [19.5, 0.0, 1.55], &[], &[], &cfg)
        .expect("must route down buttressed corridor");
    assert!(path.reached_goal, "must reach goal, pts={:?}", path.pts);
    let cls = analyze_path_clearance(&path.pts, Some(&geom), &[]);
    let interior_clips = cls
        .iter()
        .enumerate()
        .filter(|&(i, &c)| i > 0 && i + 1 < cls.len() && c == ClearanceClass::Clip)
        .count();
    assert_eq!(
        interior_clips, 0,
        "interior waypoints must clear knee/shoulder buttresses (0 Clip), got {interior_clips}, pts={:?}, cls={:?}",
        path.pts, cls
    );
}

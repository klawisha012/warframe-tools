use std::f32::consts::FRAC_PI_2;
use std::path::PathBuf;

use wf_nav::d3;
use wf_nav::physx::{Capsule, DynamicObstacle, DynamicObstacleKind, Geometry};
use wf_nav::TilePlacement;
use wf_tas_core::air_field::AirField;
use wf_tas_core::shortcut_cache::{
    bake_tile_shortcuts, load_shortcuts, save_shortcuts, BakeConfig, ProfileFamily, ShortcutStep,
    ShortcutTracker, TileGeomSnapshot, TileShortcut, TileShortcutGraph, WorldShortcut,
    WorldShortcutStep,
};
use wf_tas_core::state::{MovementProfile, TasAction};

fn box_tris(lo: [f32; 3], hi: [f32; 3]) -> Vec<[[f32; 3]; 3]> {
    let [x0, y0, z0] = lo;
    let [x1, y1, z1] = hi;
    vec![
        [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0]],
        [[x0, y0, z0], [x1, y1, z0], [x0, y1, z0]],
        [[x0, y0, z1], [x1, y1, z1], [x1, y0, z1]],
        [[x0, y0, z1], [x0, y1, z1], [x1, y1, z1]],
        [[x0, y0, z0], [x0, y1, z1], [x0, y0, z1]],
        [[x0, y0, z0], [x0, y1, z0], [x0, y1, z1]],
        [[x1, y0, z0], [x1, y0, z1], [x1, y1, z1]],
        [[x1, y0, z0], [x1, y1, z1], [x1, y1, z0]],
        [[x0, y0, z0], [x1, y0, z1], [x1, y0, z0]],
        [[x0, y0, z0], [x0, y0, z1], [x1, y0, z1]],
        [[x0, y1, z0], [x1, y1, z0], [x1, y1, z1]],
        [[x0, y1, z0], [x1, y1, z1], [x0, y1, z1]],
    ]
}

fn temp_test_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "wf_tas_shortcut_test_{tag}_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

#[test]
fn shortcut_round_trip_disk_persistence() {
    let dir = temp_test_dir("roundtrip");

    // 1. TileGeomSnapshot round-trip.
    let snap = TileGeomSnapshot {
        tile_id: "Orokin/Void_Hall_01".to_owned(),
        tris_local: box_tris([-5.0, -0.5, -2.0], [5.0, 0.0, 14.0]),
        portals_local: vec![[0.0, 0.0, 0.0], [0.0, 2.5, 12.0]],
        local_lo: [-5.0, -0.5, -2.0],
        local_hi: [5.0, 4.0, 14.0],
    };
    let tg_path = snap.save_to_dir(&dir).expect("save tilegeom");
    let loaded_snap = TileGeomSnapshot::load_from_file(&tg_path).expect("load tilegeom");
    assert_eq!(loaded_snap, snap);

    // Reject corrupted magic bytes.
    let mut bad_tg = snap.to_bytes();
    bad_tg[0] = b'X';
    assert!(TileGeomSnapshot::from_bytes(&bad_tg).is_none());

    // 2. TileShortcutGraph round-trip across diverse TasAction variants.
    let graph = TileShortcutGraph {
        tile_id: "Orokin/Void_Hall_01".to_owned(),
        family: ProfileFamily::Parkour,
        shortcuts: vec![TileShortcut {
            id: 7,
            entry_local: [0.0, 0.0, 0.0],
            exit_local: [0.0, 2.5, 12.0],
            total_duration_s: 0.92,
            tube_radius_m: 0.85,
            steps: vec![
                ShortcutStep {
                    action: TasAction::BulletJump { yaw: 0.15, pitch: 0.42 },
                    local_start: [0.0, 0.0, 0.0],
                    local_end: [0.6, 2.2, 5.5],
                    duration_s: 0.42,
                    min_clearance_m: 1.4,
                    tube_radius_m: 0.91,
                },
                ShortcutStep {
                    action: TasAction::WallHop { normal: [-1.0, 0.0, 0.0], exit_yaw: 0.05 },
                    local_start: [0.6, 2.2, 5.5],
                    local_end: [0.1, 2.6, 9.2],
                    duration_s: 0.28,
                    min_clearance_m: 1.3,
                    tube_radius_m: 0.85,
                },
                ShortcutStep {
                    action: TasAction::AirRoll { yaw: 0.0 },
                    local_start: [0.1, 2.6, 9.2],
                    local_end: [0.0, 2.5, 12.0],
                    duration_s: 0.22,
                    min_clearance_m: 1.5,
                    tube_radius_m: 0.97,
                },
            ],
        }],
    };

    let _saved_path = save_shortcuts(&dir, &graph).expect("save shortcuts");
    let loaded_graph =
        load_shortcuts(&dir, &graph.tile_id, graph.family).expect("load shortcuts");
    assert_eq!(loaded_graph, graph);

    let mut bad_sc = graph.to_bytes();
    bad_sc[3] = b'0';
    assert!(TileShortcutGraph::from_bytes(&bad_sc).is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rotated_and_translated_tile_transform_invariance() {
    // 90-degree Y rotation: local +X -> world -Z, local +Z -> world +X, plus translation [100, 10, -50].
    let matrix: [f32; 16] = [
        0.0, 0.0, -1.0, 0.0,
        0.0, 1.0,  0.0, 0.0,
        1.0, 0.0,  0.0, 0.0,
        100.0, 10.0, -50.0, 1.0,
    ];
    // Inverse of the above rigid transform.
    let inv_matrix: [f32; 16] = [
         0.0, 0.0, 1.0, 0.0,
         0.0, 1.0, 0.0, 0.0,
        -1.0, 0.0, 0.0, 0.0,
        -50.0, -10.0, -100.0, 1.0,
    ];
    let tile = TilePlacement {
        tile_id: "rot_tile".to_owned(),
        matrix,
        inv_matrix,
        world_lo: [95.0, 8.0, -55.0],
        world_hi: [120.0, 20.0, -45.0],
        verts_n: 0,
        edges_n: 0,
    };

    // Sanity check rigid inverse.
    let test_pt = [3.0, 2.0, 7.0];
    let round = tile.world_to_local(tile.local_to_world(test_pt));
    assert!(d3(test_pt, round) < 1e-4);

    let sc = TileShortcut {
        id: 1,
        entry_local: [0.0, 0.0, 0.0],
        exit_local: [0.0, 2.0, 10.0],
        total_duration_s: 0.70,
        tube_radius_m: 0.9,
        steps: vec![
            ShortcutStep {
                action: TasAction::BulletJump { yaw: 0.0, pitch: 0.35 },
                local_start: [0.0, 0.0, 0.0],
                local_end: [0.0, 2.0, 5.0],
                duration_s: 0.35,
                min_clearance_m: 1.5,
                tube_radius_m: 0.9,
            },
            ShortcutStep {
                action: TasAction::WallHop { normal: [1.0, 0.0, 0.0], exit_yaw: 0.0 },
                local_start: [0.0, 2.0, 5.0],
                local_end: [0.0, 2.0, 10.0],
                duration_s: 0.35,
                min_clearance_m: 1.5,
                tube_radius_m: 0.9,
            },
        ],
    };

    let wsc = sc.to_world(&tile);
    assert!(d3(wsc.entry_world, [100.0, 10.0, -50.0]) < 1e-4);
    assert!(d3(wsc.exit_world, [110.0, 12.0, -50.0]) < 1e-4);

    // Local yaw = 0 (+Z) must rotate to world +X (yaw = +FRAC_PI_2).
    match wsc.steps[0].action {
        TasAction::BulletJump { yaw, pitch } => {
            assert!((yaw - FRAC_PI_2).abs() < 1e-4, "expected yaw=+PI/2, got {yaw}");
            assert!((pitch - 0.35).abs() < 1e-5);
        }
        other => panic!("expected BulletJump, got {other:?}"),
    }
    // Local normal +X must rotate to world -Z, and exit_yaw = 0 -> +FRAC_PI_2.
    match wsc.steps[1].action {
        TasAction::WallHop { normal, exit_yaw } => {
            assert!(d3(normal, [0.0, 0.0, -1.0]) < 1e-4, "expected normal=[0,0,-1], got {normal:?}");
            assert!((exit_yaw - FRAC_PI_2).abs() < 1e-4, "expected exit_yaw=+PI/2, got {exit_yaw}");
        }
        other => panic!("expected WallHop, got {other:?}"),
    }
}

#[test]
fn dynamic_obstacle_invalidates_cached_tube_for_mpc_fallback() {
    let wsc = WorldShortcut {
        id: 1,
        tile_id: "void_corridor".to_owned(),
        entry_world: [0.0, 0.0, 0.0],
        exit_world: [0.0, 0.0, 10.0],
        total_duration_s: 0.50,
        tube_radius_m: 1.0,
        steps: vec![WorldShortcutStep {
            action: TasAction::BulletJump { yaw: 0.0, pitch: 0.2 },
            start: [0.0, 0.0, 0.0],
            end: [0.0, 0.0, 10.0],
            duration_s: 0.50,
            min_clearance_m: 1.5,
            tube_radius_m: 1.0,
        }],
    };

    let cap = Capsule::AIRBORNE;
    assert!(wsc.is_tube_clear_of_dynamics(&[], cap));

    let mut tracker = ShortcutTracker::new();
    tracker.activate(wsc.clone());
    // Inside clear tube -> returns cached action.
    assert!(tracker.track([0.0, 0.0, 2.0], &[], cap).is_some());

    // Live PopUpBarrier enters the middle of the shortcut tube -> instant fallback to None (MPC).
    let barrier = DynamicObstacle {
        lo: [-1.0, 0.0, 4.5],
        hi: [1.0, 1.8, 5.5],
        kind: DynamicObstacleKind::PopUpBarrier,
        pose: None,
        shape: None,
    };
    assert!(!wsc.is_tube_clear_of_dynamics(&[barrier.clone()], cap));
    assert!(tracker.track([0.0, 0.0, 2.5], &[barrier], cap).is_none());
    assert!(tracker.active().is_none());

    // Player drifting outside tube_radius_m -> instant fallback to None (MPC).
    tracker.activate(wsc);
    assert!(tracker.track([3.0, 0.0, 2.0], &[], cap).is_none());
    assert!(tracker.active().is_none());
}

#[test]
fn air_field_inject_shortcuts_lowers_cost_at_entry_funnel() {
    // Solid barrier wall forcing a long detour unless the cached shortcut is injected.
    let mut tris = Vec::new();
    tris.extend(box_tris([-8.0, -0.5, -2.0], [8.0, 0.0, 16.0])); // floor
    tris.extend(box_tris([-8.0, 0.0, 6.5], [4.0, 7.0, 7.5]));   // tall wall leaving detour on +X
    let geom = Geometry::from_tris(tris);

    let start = [0.0, 0.2, 1.0];
    let goal = [0.0, 0.2, 13.0];
    let mut af = AirField::build(
        start,
        goal,
        MovementProfile::UniversalParkour,
        Some(&geom),
        None,
        None,
        None,
        &[],
        &[],
        &[],
    );

    let entry = [0.0, 0.5, 2.0];
    let before_entry = af.cost_to_go(entry);
    let before_funnel = af.cost_to_go([0.0, 0.5, 0.8]);

    let fast_sc = WorldShortcut {
        id: 1,
        tile_id: "test_room".to_owned(),
        entry_world: entry,
        exit_world: goal,
        total_duration_s: 0.25,
        tube_radius_m: 0.9,
        steps: vec![WorldShortcutStep {
            action: TasAction::WormholeCast { target: goal },
            start: entry,
            end: goal,
            duration_s: 0.25,
            min_clearance_m: 1.5,
            tube_radius_m: 0.9,
        }],
    };

    // A dynamically blocked shortcut must NOT be injected.
    let blocker = DynamicObstacle {
        lo: [-1.0, 0.0, 6.0],
        hi: [1.0, 3.0, 7.0],
        kind: DynamicObstacleKind::TallPillar,
        pose: None,
        shape: None,
    };
    assert_eq!(af.inject_shortcuts(&[fast_sc.clone()], &[blocker], Capsule::AIRBORNE, Some(&geom)), 0);

    // Clear shortcut injects and lowers cost both at entry and in its local funnel.
    let n = af.inject_shortcuts(&[fast_sc], &[], Capsule::AIRBORNE, Some(&geom));
    assert_eq!(n, 1);
    let after_entry = af.cost_to_go(entry);
    let after_funnel = af.cost_to_go([0.0, 0.5, 0.8]);
    assert!(
        after_entry + 0.15 < before_entry,
        "expected entry cost to drop: before={before_entry:.3}, after={after_entry:.3}"
    );
    assert!(
        after_funnel + 0.05 < before_funnel,
        "expected funnel cost near entry to drop: before={before_funnel:.3}, after={after_funnel:.3}"
    );
}

#[test]
fn bake_tile_shortcuts_discovers_verified_3d_portal_cut() {
    // 3D room with floor and a 2.0 m central barrier wall; upper air (y > 2.0 m) is open.
    let mut tris = Vec::new();
    tris.extend(box_tris([-5.0, -0.5, -1.0], [5.0, 0.0, 14.0])); // floor
    tris.extend(box_tris([-5.0, 0.0, 5.7], [5.0, 2.0, 6.3]));    // low-mid barrier across full room
    let snap = TileGeomSnapshot {
        tile_id: "barrier_vault_tile".to_owned(),
        tris_local: tris,
        portals_local: vec![[0.0, 0.0, 1.0], [0.0, 0.0, 11.5]],
        local_lo: [-5.0, -0.5, -1.0],
        local_hi: [5.0, 6.0, 14.0],
    };

    let geom = snap.to_geometry();
    let cfg = BakeConfig {
        max_iters: 400,
        time_budget_ms: 800,
        goal_tolerance_m: 2.0,
        seed: 42,
    };

    // Test both Parkour (aerial BJ cut over the 2.0 m barrier) and Flight3D.
    for family in [ProfileFamily::Parkour, ProfileFamily::Flight3D] {
        let graph = bake_tile_shortcuts(&snap, family, &cfg);
        assert!(
            !graph.shortcuts.is_empty(),
            "baker must discover at least one 3D portal cut for {family:?}"
        );
        let cap = family.default_profile().capsule(false);
        for sc in &graph.shortcuts {
            assert!(sc.total_duration_s > 0.0);
            assert!(!sc.steps.is_empty());
            for st in &sc.steps {
                // Every baked step must be collision-free under exact capsule_sweep.
                let lift = 0.22;
                let check_cap = Capsule {
                    radius: cap.radius,
                    height: (cap.height - lift).max(cap.radius * 2.0 + 0.05),
                };
                let sa = [st.local_start[0], st.local_start[1] + lift, st.local_start[2]];
                let sb = [st.local_end[0], st.local_end[1] + lift, st.local_end[2]];
                assert!(
                    geom.capsule_sweep(sa, sb, check_cap).is_none(),
                    "baked step {:?} collided with static geometry ({sa:?} -> {sb:?})",
                    st.action
                );
            }
        }
    }
}

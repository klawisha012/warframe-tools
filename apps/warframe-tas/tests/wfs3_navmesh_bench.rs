//! Offline A/B benchmark harness comparing `Local 3D PhysX Router` (baseline) vs `Indoor NavMesh`
//! (ADR-0024, Spec #126) on real saved `WFS3` replays in `%LOCALAPPDATA%/warframe-overlay/replays`.
//!
//! Run with:
//! `cargo test -p warframe-tas --release --test wfs3_navmesh_bench -- --ignored --nocapture`
//! Optionally filter to a single replay via `WFS3_REPLAY_ID=<replay_dir_name>`.

use std::path::PathBuf;

use wf_replay::replay::{replays_root, world_file_name, LoadedReplay, ReplayStore};
use wf_replay::scene::SceneDump;
use wf_spatial::d3;
use wf_spatial::level_render::{analyze_path_clearance, ClearanceClass};
use wf_spatial::local_3d::{audit_corridor_clips, plan_local_3d, Local3DConfig, Local3DPath};
use wf_spatial::physx::Geometry;

/// Aggregated A/B metrics for a single router over one `WFS3` replay.
#[derive(Clone, Debug, Default)]
pub struct RouterBenchStats {
    pub routes: usize,
    pub found: usize,
    pub partial: usize,
    /// Path points with `< 0.45 m` clearance (`ClearanceClass::Clip`).
    pub route_clr_clips: usize,
    /// Walking segments intersecting static collision (`audit_corridor_clips`).
    pub wall_clips: usize,
    /// Vertical climb queries (`goal.y - start.y >= 4.0 m`) that failed or returned partial.
    pub vertical_stalls: usize,
    pub bake_ms: f64,
    pub p50_us: u64,
    pub p95_us: u64,
    pub max_us: u64,
}

fn load_wfs3(id: &str) -> Option<(PathBuf, LoadedReplay, Geometry)> {
    let dir = replays_root().join(id);
    if !dir.exists() {
        return None;
    }
    let loaded = ReplayStore::load(&dir).ok()?;
    let wp = dir.join(world_file_name(0));
    let dump = SceneDump::load(&wp).ok()?;
    let geom = Geometry::from_snap_simulation(dump.collision?);
    Some((dir, loaded, geom))
}

fn discover_wfs3_ids(limit: usize) -> Vec<String> {
    if let Ok(single) = std::env::var("WFS3_REPLAY_ID") {
        if !single.trim().is_empty() {
            return vec![single];
        }
    }
    let root = replays_root();
    let Ok(entries) = std::fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut ids: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.path().join(world_file_name(0)).exists())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    ids.sort_by(|a, b| b.cmp(a));
    ids.truncate(limit);
    ids
}

fn extract_route_pairs(loaded: &LoadedReplay) -> Vec<([f32; 3], [f32; 3])> {
    loaded
        .frames
        .iter()
        .step_by(25)
        .filter_map(|f| {
            let wp = f.hud_waypoint.as_ref()?;
            (d3(f.player, wp.pos) >= 8.0).then_some((f.player, wp.pos))
        })
        .collect()
}

/// Evaluates any router's `Local3DPath` outputs with identical clearance, clip, stall, and latency metrics.
pub fn evaluate_candidate_paths(
    geom: &Geometry,
    pairs: &[([f32; 3], [f32; 3])],
    bake_ms: f64,
    paths: &[Option<Local3DPath>],
) -> RouterBenchStats {
    let mut stats = RouterBenchStats {
        routes: pairs.len(),
        bake_ms,
        ..Default::default()
    };
    let mut latencies_us = Vec::with_capacity(pairs.len());

    for (&(start, goal), path_opt) in pairs.iter().zip(paths.iter()) {
        let is_vertical_climb = goal[1] - start[1] >= 4.0;
        match path_opt {
            Some(path) => {
                stats.found += 1;
                if path.partial {
                    stats.partial += 1;
                    if is_vertical_climb {
                        stats.vertical_stalls += 1;
                    }
                }
                let clr = analyze_path_clearance(&path.pts, Some(geom), &[]);
                stats.route_clr_clips += clr
                    .iter()
                    .filter(|&&c| c == ClearanceClass::Clip)
                    .count();
                stats.wall_clips += audit_corridor_clips(geom, &path.pts, &path.jumps).len();
                latencies_us.push(path.compute_us);
            }
            None => {
                if is_vertical_climb {
                    stats.vertical_stalls += 1;
                }
            }
        }
    }

    latencies_us.sort_unstable();
    if !latencies_us.is_empty() {
        stats.p50_us = latencies_us[latencies_us.len() / 2];
        stats.p95_us = latencies_us[(latencies_us.len() * 95) / 100];
        stats.max_us = *latencies_us.last().unwrap();
    }
    stats
}

fn bench_local_3d_baseline(geom: &Geometry, pairs: &[([f32; 3], [f32; 3])]) -> RouterBenchStats {
    let cfg = Local3DConfig::default();
    let paths: Vec<Option<Local3DPath>> = pairs
        .iter()
        .map(|&(start, goal)| plan_local_3d(geom, start, goal, &[], &[], &cfg))
        .collect();
    evaluate_candidate_paths(geom, pairs, 0.0, &paths)
}

/// Integration Wiring (Spec #126 Step 5): bakes `IndoorNavMesh` over `geom` and queries every
/// `(start, goal)` pair via `plan_indoor_navmesh_with_pricer` + `price_parkour_link`.
fn bench_indoor_navmesh_candidate(
    geom: &Geometry,
    pairs: &[([f32; 3], [f32; 3])],
) -> Option<RouterBenchStats> {
    let t_bake = std::time::Instant::now();
    let reach = wf_spatial::reachability::ReachabilityTable::default_calibrated();
    let cfg = wf_spatial::navmesh::NavMeshBakeConfig::default();
    let nav = wf_spatial::navmesh::IndoorNavMesh::bake_all(geom, cfg, reach)?;
    let bake_ms = t_bake.elapsed().as_secs_f64() * 1000.0;

    let paths: Vec<Option<Local3DPath>> = pairs
        .iter()
        .map(|&(start, goal)| {
            wf_spatial::navmesh::plan_indoor_navmesh_with_pricer(
                &nav,
                geom,
                start,
                goal,
                reach,
                wf_spatial::navmesh::price_parkour_link,
                false,
            )
        })
        .collect();
    Some(evaluate_candidate_paths(geom, pairs, bake_ms, &paths))
}

fn print_stats_row(id: &str, label: &str, s: &RouterBenchStats) {
    println!(
        "[{id}] {label:<14} routes={:3} found={:3} partial={:3} route_clr_clips={:3} wall_clips={:3} v_stall={:2} bake={:6.1}ms us(p50={:5}/p95={:5}/max={:6})",
        s.routes,
        s.found,
        s.partial,
        s.route_clr_clips,
        s.wall_clips,
        s.vertical_stalls,
        s.bake_ms,
        s.p50_us,
        s.p95_us,
        s.max_us,
    );
}

#[test]
#[ignore]
fn wfs3_indoor_navmesh_ab_bench() {
    let ids = discover_wfs3_ids(5);
    assert!(
        !ids.is_empty(),
        "no saved WFS3 replays found under {}",
        replays_root().display()
    );

    for id in ids {
        let Some((_, loaded, geom)) = load_wfs3(&id) else {
            println!("[{id}] skipped (missing or unreadable WFS3)");
            continue;
        };
        let pairs = extract_route_pairs(&loaded);
        if pairs.is_empty() {
            println!("[{id}] skipped (no >=8m HUD waypoint pairs)");
            continue;
        }

        let baseline = bench_local_3d_baseline(&geom, &pairs);
        print_stats_row(&id, "Local3D", &baseline);

        match bench_indoor_navmesh_candidate(&geom, &pairs) {
            Some(candidate) => print_stats_row(&id, "IndoorNavMesh", &candidate),
            None => println!("[{id}] IndoorNavMesh  (hook pending Integration Wiring Step 5)"),
        }
    }
}

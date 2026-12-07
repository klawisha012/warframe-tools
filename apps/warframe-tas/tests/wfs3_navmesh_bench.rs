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
use wf_spatial::navmesh::{
    plan_indoor_navmesh_with_pricer, price_parkour_link, CorridorEdgeKind, NavMeshQueryBackend,
    ParkourLinkKind, ParkourLinkSpec,
};
use wf_spatial::physx::Geometry;
use wf_spatial::reachability::ReachabilityTable;

/// Aggregated A/B metrics for a single router over one `WFS3` replay.
#[derive(Clone, Debug, Default)]
pub struct RouterBenchStats {
    pub routes: usize,
    pub found: usize,
    pub partial: usize,
    /// Path points with `< 0.45 m` clearance (`ClearanceClass::Clip`).
    pub route_clr_clips: usize,
    /// Interior walking vertices on wide (`>= 2.2 m`) passages with `< 0.45 m` clearance.
    pub wide_walk_clr_clips: usize,
    /// Walking segments intersecting static collision (`audit_corridor_clips`), excluding `LowVent` crouch tunnels.
    pub wall_clips: usize,
    /// Crouch-vent (`CorridorEdgeKind::LowVent`) segments where standing capsule touches `< 1.85 m` ceiling.
    pub low_vent_clips: usize,
    /// Vertical climb queries (`goal.y - start.y >= 4.0 m`) that failed or returned partial.
    pub vertical_stalls: usize,
    pub prio_ms: f64,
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
                for (i, &c) in clr.iter().enumerate() {
                    if c != ClearanceClass::Clip || i == 0 || i + 1 >= path.pts.len() {
                        continue;
                    }
                    let jprev = path.jumps.get(i.saturating_sub(1)).copied().unwrap_or(false);
                    let jnext = path.jumps.get(i).copied().unwrap_or(false);
                    if jprev || jnext {
                        continue;
                    }
                    let wide = path
                        .segments
                        .get(i.saturating_sub(1))
                        .is_none_or(|s| s.portal_width_m >= 2.2)
                        && path.segments.get(i).is_none_or(|s| s.portal_width_m >= 2.2);
                    if wide && geom.point_distance([path.pts[i][0], path.pts[i][1] + 0.90, path.pts[i][2]], 1.0) < 0.45 {
                        stats.wide_walk_clr_clips += 1;
                    }
                }
                for (seg_idx, _, _) in audit_corridor_clips(geom, &path.pts, &path.jumps) {
                    let is_low_vent = path
                        .segments
                        .get(seg_idx)
                        .is_some_and(|s| s.edge_kind == wf_spatial::navmesh::CorridorEdgeKind::LowVent);
                    if is_low_vent {
                        stats.low_vent_clips += 1;
                    } else {
                        stats.wall_clips += 1;
                    }
                }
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

/// Integration Wiring (Spec #126 / Nav v2 #158): measures staged parallel immediate priority bake
/// (`<= 40 m` around `player`) + full-mission parallel bake (`< 400 ms`), then queries every
/// `(start, goal)` pair via `plan_indoor_corridor` strictly on `IndoorNavMesh`.
fn bench_indoor_navmesh_candidate(
    geom: &Geometry,
    player_spawn: [f32; 3],
    pairs: &[([f32; 3], [f32; 3])],
) -> Option<(wf_spatial::navmesh::IndoorNavMesh, RouterBenchStats)> {
    let reach = wf_spatial::reachability::ReachabilityTable::default_calibrated();
    let cfg = wf_spatial::navmesh::NavMeshBakeConfig::default();

    // Measure Stage 1 immediate player-priority (`<= 40 m`) base readiness + full parallel bake.
    let t_start = std::time::Instant::now();
    let nav = wf_spatial::navmesh::IndoorNavMesh::new(geom, cfg)?;
    let origin = nav.origin();
    let all_grid = nav.tile_grid(geom);
    let (mut immediate, rest): (Vec<_>, Vec<_>) = all_grid.into_iter().partition(|c| {
        let cx = origin[0] + (c.tx as f32 + 0.5) * cfg.tile_size_m;
        let cz = origin[2] + (c.tz as f32 + 0.5) * cfg.tile_size_m;
        (cx - player_spawn[0]).hypot(cz - player_spawn[2]) <= 40.0
    });
    let mut rest_vec = rest;
    if immediate.is_empty() && !rest_vec.is_empty() {
        let take = rest_vec.len().min(8);
        immediate.extend(rest_vec.drain(..take));
    }
    let mut pass1 = nav.bake_tiles_base_parallel(geom, &immediate);
    let prio_ms = t_start.elapsed().as_secs_f64() * 1000.0;
    if !rest_vec.is_empty() {
        pass1.extend(nav.bake_tiles_base_parallel(geom, &rest_vec));
    }
    let _ = nav.attach_parkour_links_parallel(geom, pass1, reach);
    let bake_ms = t_start.elapsed().as_secs_f64() * 1000.0;

    let paths: Vec<Option<Local3DPath>> = pairs
        .iter()
        .map(|&(start, goal)| {
            wf_spatial::navmesh::plan_indoor_corridor(&wf_spatial::navmesh::IndoorCorridorQuery {
                geom,
                navmesh: Some(&nav),
                start,
                goal,
                dynamics: &[],
                pits: &[],
                reach,
                allow_flight_los: false,
                sheer_climb_max_dy: 14.0,
            })
        })
        .collect();
    let mut stats = evaluate_candidate_paths(geom, pairs, bake_ms, &paths);
    stats.prio_ms = prio_ms;
    Some((nav, stats))
}

fn print_stats_row(id: &str, label: &str, s: &RouterBenchStats) {
    println!(
        "[{id}] {label:<14} routes={:3} found={:3} partial={:3} clr_clips={:3}(wide_w={:2}) wall_clips={:3}(vent={:2}) v_stall={:2} prio={:5.1}ms bake={:6.1}ms us(p50={:5}/p95={:5}/max={:6})",
        s.routes,
        s.found,
        s.partial,
        s.route_clr_clips,
        s.wide_walk_clr_clips,
        s.wall_clips,
        s.low_vent_clips,
        s.vertical_stalls,
        s.prio_ms,
        s.bake_ms,
        s.p50_us,
        s.p95_us,
        s.max_us,
    );
}

fn extract_mission_milestones(loaded: &LoadedReplay) -> Option<([f32; 3], [f32; 3], [f32; 3])> {
    let w0: Vec<&wf_replay::replay::DecisionFrame> = loaded
        .frames
        .iter()
        .filter(|f| f.world_version == 0)
        .collect();
    if w0.len() < 3 {
        return None;
    }
    let spawn = w0.first()?.player;
    let objective = w0[w0.len() / 2].player;
    let extraction = w0.last()?.player;
    Some((spawn, objective, extraction))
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

    let reach = wf_spatial::reachability::ReachabilityTable::default_calibrated();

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
        let spawn = loaded.frames.first().map_or([0.0; 3], |f| f.player);

        let baseline = bench_local_3d_baseline(&geom, &pairs);
        print_stats_row(&id, "Local3D", &baseline);

        match bench_indoor_navmesh_candidate(&geom, spawn, &pairs) {
            Some((nav, candidate)) => {
                print_stats_row(&id, "IndoorNavMesh", &candidate);
                if let Some((sp, obj, ext)) = extract_mission_milestones(&loaded) {
                    let q_leg = |a: [f32; 3], b: [f32; 3]| {
                        wf_spatial::navmesh::plan_indoor_corridor(
                            &wf_spatial::navmesh::IndoorCorridorQuery {
                                geom: &geom,
                                navmesh: Some(&nav),
                                start: a,
                                goal: b,
                                dynamics: &[],
                                pits: &[],
                                reach,
                                allow_flight_los: false,
                                sheer_climb_max_dy: 14.0,
                            },
                        )
                    };
                    let leg1 = q_leg(sp, obj);
                    let leg2 = q_leg(obj, ext);
                    let leg_full = q_leg(sp, ext);
                    let fmt_leg = |p: &Option<Local3DPath>| match p {
                        Some(p) => format!(
                            "ok(reached={},polys={},segs={},end={:?},us={})",
                            p.reached_goal && !p.partial,
                            p.expanded_nodes,
                            p.segments.len(),
                            p.pts.last().copied().unwrap_or([0.0; 3]),
                            p.compute_us
                        ),
                        None => "none".to_string(),
                    };
                    println!(
                        "[{id}] FullMission    spawn->obj({:.0}m)={} | obj->ext({:.0}m)={} | spawn->ext({:.0}m)={}",
                        d3(sp, obj),
                        fmt_leg(&leg1),
                        d3(obj, ext),
                        fmt_leg(&leg2),
                        d3(sp, ext),
                        fmt_leg(&leg_full),
                    );
                }
            }
            None => println!("[{id}] IndoorNavMesh  (bake failed)"),
        }
    }
}

fn pricer_without_wall_hop(spec: &ParkourLinkSpec, reach: &ReachabilityTable) -> Option<f32> {
    if spec.kind == ParkourLinkKind::WallHopShaft {
        return None;
    }
    price_parkour_link(spec, reach)
}

/// Nav v2 #159 vertical-stall benchmark across saved `WFS3` replays (including timeout/stuck_timeout
/// runs): verifies typed `ParkourLinkSpec` metadata, `WallHopShaft` generation, and vertical-stall
/// reduction (`Local3D` vs `IndoorNavMesh` without `WallHopShaft` vs with `WallHopShaft`).
#[test]
#[ignore]
fn wfs3_wall_hop_shaft_vertical_stall_bench() {
    let limit = std::env::var("WFS3_LIMIT")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(10);
    let ids = discover_wfs3_ids(limit);
    assert!(
        !ids.is_empty(),
        "no saved WFS3 replays found under {}",
        replays_root().display()
    );

    let reach = ReachabilityTable::default_calibrated();
    let mut tot_v_queries = 0usize;
    let mut tot_l3d_vstalls = 0usize;
    let mut tot_noshift_vstalls = 0usize;
    let mut tot_nav_vstalls = 0usize;
    let mut tot_shaft_links = 0usize;
    let mut tot_shaft_routes = 0usize;

    for id in ids {
        let Some((_, loaded, geom)) = load_wfs3(&id) else {
            continue;
        };
        let pairs = extract_route_pairs(&loaded);
        let v_pairs: Vec<_> = pairs
            .iter()
            .copied()
            .filter(|&(a, b)| b[1] - a[1] >= 4.0)
            .collect();
        if v_pairs.is_empty() {
            continue;
        }
        let spawn = loaded.frames.first().map_or([0.0; 3], |f| f.player);
        let l3d_stats = bench_local_3d_baseline(&geom, &v_pairs);
        let Some((nav, nav_stats)) = bench_indoor_navmesh_candidate(&geom, spawn, &v_pairs) else {
            continue;
        };

        let no_shaft_paths: Vec<Option<Local3DPath>> = v_pairs
            .iter()
            .map(|&(s, g)| {
                plan_indoor_navmesh_with_pricer(
                    &nav,
                    &geom,
                    s,
                    g,
                    reach,
                    pricer_without_wall_hop,
                    false,
                )
            })
            .collect();
        let nav_paths: Vec<Option<Local3DPath>> = v_pairs
            .iter()
            .map(|&(s, g)| wf_spatial::navmesh::plan_indoor_navmesh(&nav, &geom, s, g, reach, false))
            .collect();
        let count_grounded_stalls = |paths: &[Option<Local3DPath>],
                                     pricer: fn(&ParkourLinkSpec, &ReachabilityTable) -> Option<f32>|
         -> usize {
            paths
                .iter()
                .filter(|p_opt| {
                    let Some(p) = p_opt else {
                        return true;
                    };
                    if p.partial {
                        return true;
                    }
                    p.segments.iter().any(|seg| {
                        seg.link_user_id.is_some_and(|uid| {
                            nav.link_meta(uid)
                                .is_none_or(|spec| pricer(&spec, reach).is_none())
                        })
                    })
                })
                .count()
        };
        let no_shaft_vstalls = count_grounded_stalls(&no_shaft_paths, pricer_without_wall_hop);
        let nav_grounded_vstalls = count_grounded_stalls(&nav_paths, price_parkour_link);

        let snap = nav.debug_snapshot(0);
        let shaft_links = snap
            .links
            .iter()
            .filter(|l| l.kind == ParkourLinkKind::WallHopShaft)
            .count();
        // Every emitted link must carry finite verified traversal metadata.
        for l in &snap.links {
            assert!(
                l.apex_y_m.is_finite()
                    && l.apex_y_m > 0.0
                    && l.ceiling_h_m.is_finite()
                    && l.ceiling_h_m >= 0.0
                    && l.launch_pitch_rad.is_finite(),
                "[{id}] invalid metadata on link {l:?}"
            );
            if l.kind == ParkourLinkKind::WallHopShaft {
                assert!(
                    l.wall_pos.is_some() && l.wall_normal_xz.is_some(),
                    "[{id}] WallHopShaft missing wall metadata: {l:?}"
                );
            }
        }
        let shaft_routes = nav_paths
            .iter()
            .filter(|p_opt| {
                p_opt.as_ref().is_some_and(|p| {
                    !p.partial
                        && p.segments.iter().any(|seg| {
                            seg.edge_kind == CorridorEdgeKind::Parkour(ParkourLinkKind::WallHopShaft)
                        })
                })
            })
            .count();

        tot_v_queries += v_pairs.len();
        tot_l3d_vstalls += l3d_stats.vertical_stalls;
        tot_noshift_vstalls += no_shaft_vstalls;
        tot_nav_vstalls += nav_grounded_vstalls;
        tot_shaft_links += shaft_links;
        tot_shaft_routes += shaft_routes;

        println!(
            "[{id}] v_queries={:3} shaft_links={:3} shaft_routes={:2} | grounded_v_stall: Local3D={:3} -> NavMesh(no_shaft)={:3} -> NavMesh(+WallHopShaft)={:3} (partial={:2}, bake={:.1}ms)",
            v_pairs.len(),
            shaft_links,
            shaft_routes,
            l3d_stats.vertical_stalls,
            no_shaft_vstalls,
            nav_grounded_vstalls,
            nav_stats.vertical_stalls,
            nav_stats.bake_ms,
        );
    }

    println!(
        "[SUMMARY] v_queries={tot_v_queries} shaft_links={tot_shaft_links} shaft_routes={tot_shaft_routes} | v_stall: Local3D={tot_l3d_vstalls} -> NavMesh(no_shaft)={tot_noshift_vstalls} -> NavMesh(+WallHopShaft)={tot_nav_vstalls}"
    );
    assert!(
        tot_shaft_links > 0,
        "expected saved WFS3 missions to generate capsule-verified WallHopShaft links"
    );
    assert!(
        tot_nav_vstalls <= tot_noshift_vstalls,
        "enabling WallHopShaft must never regress vertical stalls ({tot_nav_vstalls} > {tot_noshift_vstalls})"
    );
    assert!(
        tot_nav_vstalls <= tot_l3d_vstalls,
        "IndoorNavMesh + WallHopShaft must reduce vertical stalls vs Local3D ({tot_nav_vstalls} > {tot_l3d_vstalls})"
    );
}

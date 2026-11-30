//! Offline WFS2 benchmark CLI for `wf_tas_core` (`wf-tas-sim`).

#[allow(dead_code)]
#[path = "../dev_proto.rs"]
mod dev_proto;
#[allow(dead_code)]
#[path = "../geometry.rs"]
mod geometry;
#[allow(dead_code)]
#[path = "../nav.rs"]
mod nav;
#[allow(dead_code)]
#[path = "../scene.rs"]
mod scene;
#[allow(dead_code)]
#[path = "../replay.rs"]
mod replay;

use std::path::{Path, PathBuf};

use geometry::Geometry;
use nav::Nav;
use replay::{LoadedReplay, ReplayStore};
use wf_nav::d3;
use wf_nav::hpa::HpaGraph;
use wf_tas_core::shortcut_cache::{
    bake_tile_shortcuts, default_shortcuts_dir, default_tiles_dir, save_shortcuts, BakeConfig,
    ProfileFamily, TileGeomSnapshot,
};
use wf_tas_core::{AgentState, MovementProfile, TasPhysics, TasPlanner, TasWorldRef};

struct BenchStats {
    reached: bool,
    gameplay_s: f32,
    distance_m: f32,
    avg_speed: f32,
    wall_hits: u32,
    stuck_s: f32,
    mpc_p50_ms: f32,
    mpc_p95_ms: f32,
    af_avg_ms: f32,
    af_max_ms: f32,
    af_builds: usize,
}

fn percentile_ms(samples_us: &mut [u64], pct: f32) -> f32 {
    if samples_us.is_empty() {
        return 0.0;
    }
    samples_us.sort_unstable();
    let idx = ((samples_us.len() - 1) as f32 * pct).round() as usize;
    samples_us[idx.min(samples_us.len() - 1)] as f32 / 1000.0
}

fn run_replay_bench(lr: &LoadedReplay, profile: MovementProfile, max_s: f32) -> Result<BenchStats, String> {
    let world = lr.worlds.last().ok_or_else(|| "replay has no world snapshot".to_owned())?;
    let nav = Nav::from_snap(world.nav.clone());
    let geom = world.collision.clone().map(Geometry::from_snap_simulation);
    let hpa = HpaGraph::build(&nav, &[]);

    let start = lr.frames.first().map(|f| f.player).unwrap_or(world.player);
    let goal = lr
        .frames
        .last()
        .map(|f| f.player)
        .or(world.stop)
        .or_else(|| world.route_pts.last().copied())
        .unwrap_or(start);

    let world_ref = TasWorldRef {
        geom: geom.as_ref(),
        clearance: None,
        nav: Some(&nav),
        dynamics: &world.dynamic_obstacles,
        pits: &[],
    };

    let mut planner = TasPlanner::new(profile, TasPhysics::default());
    // Offline sim applies actions immediately at `state` (zero Win32 SendInput transport lag).
    planner.mpc_cfg.tau_lag_s = 0.0;
    let mut state = AgentState::new_grounded(start);
    let dt = 0.05f32;
    let max_ticks = (max_s / dt) as usize;

    let mut mpc_us: Vec<u64> = Vec::with_capacity(512);
    let mut af_us: Vec<u64> = Vec::with_capacity(32);
    let mut last_af_gen: u64 = 0;

    let mut dist = 0.0f32;
    let mut wall_hits = 0u32;
    let mut stuck_ticks = 0usize;
    let mut reached = false;
    let mut ticks_run = 0usize;
    let mut anchor_pos = start;
    let mut anchor_ticks = 0usize;

    for tick in 0..max_ticks {
        ticks_run = tick + 1;
        if d3(state.pos, goal) <= 3.0 {
            reached = true;
            break;
        }

        // Replan at 20 Hz (every tick at 0.05s, matching real-time MPC budget).
        let plan = planner.plan_step(&state, goal, &world_ref, Some(&hpa), &[]);
        mpc_us.push(plan.compute_us);
        let gen = planner.air_field_gen();
        if gen != last_af_gen {
            last_af_gen = gen;
            if let Some(af) = planner.air_field() {
                af_us.push(af.build_us());
            }
        }

        let cap = profile.capsule(state.grounded);
        let step = planner.physics.step_action(&state, plan.action, dt, cap.radius, profile, &world_ref, false);

        let moved = d3(state.pos, step.state.pos);
        dist += moved;
        if step.hit_wall {
            wall_hits += 1;
        }
        if moved / dt < 1.0 {
            stuck_ticks += 1;
        }
        state = step.state;
        // Synthetic regenerating energy for offline traversal benchmarking.
        state.frame_energy = (state.frame_energy + 10.0 * dt).min(150.0);

        if d3(state.pos, anchor_pos) >= 3.0 {
            anchor_pos = state.pos;
            anchor_ticks = 0;
        } else {
            anchor_ticks += 1;
            if anchor_ticks as f32 * dt >= 20.0 {
                break;
            }
        }
    }

    let gameplay_s = ticks_run as f32 * dt;
    let af_builds = af_us.len();
    let af_avg_ms = if af_builds > 0 {
        af_us.iter().sum::<u64>() as f32 / af_builds as f32 / 1000.0
    } else {
        0.0
    };
    let af_max_ms = af_us.iter().copied().max().unwrap_or(0) as f32 / 1000.0;

    Ok(BenchStats {
        reached,
        gameplay_s,
        distance_m: dist,
        avg_speed: if gameplay_s > 0.0 { dist / gameplay_s } else { 0.0 },
        wall_hits,
        stuck_s: stuck_ticks as f32 * dt,
        mpc_p50_ms: percentile_ms(&mut mpc_us, 0.50),
        mpc_p95_ms: percentile_ms(&mut mpc_us, 0.95),
        af_avg_ms,
        af_max_ms,
        af_builds,
    })
}

fn collect_targets(path: &Path) -> Vec<PathBuf> {
    if !path.exists() {
        return Vec::new();
    }
    if path.is_file() || path.join("meta.json").is_file() || path.join("world.wfs").is_file() {
        return vec![path.to_path_buf()];
    }
    let Ok(rd) = std::fs::read_dir(path) else { return Vec::new() };
    let mut out: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            (p.is_dir() && (p.join("meta.json").is_file() || p.join("world.wfs").is_file()))
                || matches!(p.extension().and_then(|s| s.to_str()), Some("wfscene" | "wfs" | "json"))
        })
        .collect();
    out.sort();
    out
}

fn parse_profile(s: &str) -> MovementProfile {
    match s.to_ascii_lowercase().as_str() {
        "operator" | "operatorparkour" => MovementProfile::OperatorParkour,
        "flight" | "flight3d" => MovementProfile::Flight3D,
        _ => MovementProfile::UniversalParkour,
    }
}

fn parse_families(s: &str) -> Result<Vec<ProfileFamily>, String> {
    if s.eq_ignore_ascii_case("all") {
        return Ok(ProfileFamily::ALL.to_vec());
    }
    ProfileFamily::parse(s)
        .map(|f| vec![f])
        .ok_or_else(|| format!("unknown --family '{s}' (expected parkour|operator|flight|portal|all)"))
}

fn collect_tilegeoms(path: &Path) -> Vec<PathBuf> {
    if !path.exists() {
        return Vec::new();
    }
    if path.is_file() {
        return vec![path.to_path_buf()];
    }
    let Ok(rd) = std::fs::read_dir(path) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("tilegeom"))
        .collect();
    out.sort();
    out
}

fn run_bake_cmd(args: &[String]) {
    let mut tiles_dir: Option<PathBuf> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut families: Vec<ProfileFamily> = ProfileFamily::ALL.to_vec();
    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                if let Some(v) = args.get(i + 1) {
                    out_dir = Some(PathBuf::from(v));
                }
                i += 2;
            }
            "--family" => {
                if let Some(v) = args.get(i + 1) {
                    match parse_families(v) {
                        Ok(fs) => families = fs,
                        Err(e) => {
                            eprintln!("wf-tas-sim bake: {e}");
                            std::process::exit(2);
                        }
                    }
                }
                i += 2;
            }
            p => {
                tiles_dir = Some(PathBuf::from(p));
                i += 1;
            }
        }
    }

    let in_dir = tiles_dir.unwrap_or_else(default_tiles_dir);
    let out_dir = out_dir.unwrap_or_else(default_shortcuts_dir);
    let files = collect_tilegeoms(&in_dir);
    if files.is_empty() {
        eprintln!("wf-tas-sim bake: no .tilegeom files found at {}", in_dir.display());
        std::process::exit(1);
    }

    let cfg = BakeConfig::default();
    let mut tiles_baked = 0usize;
    let mut total_shortcuts = 0usize;
    let mut total_duration_s = 0.0f32;

    println!(
        "wf-tas-sim bake: {} tilegeom file(s) | families={:?} | out={}",
        files.len(),
        families.iter().map(|f| f.as_str()).collect::<Vec<_>>(),
        out_dir.display()
    );

    for path in &files {
        let snap = match TileGeomSnapshot::load_from_file(path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("  [ERR] {}: {e}", path.display());
                continue;
            }
        };
        tiles_baked += 1;
        for &family in &families {
            let graph = bake_tile_shortcuts(&snap, family, &cfg);
            let n = graph.shortcuts.len();
            let sum_dur: f32 = graph.shortcuts.iter().map(|s| s.total_duration_s).sum();
            total_shortcuts += n;
            total_duration_s += sum_dur;
            match save_shortcuts(&out_dir, &graph) {
                Ok(saved) => {
                    let avg = if n > 0 { sum_dur / n as f32 } else { 0.0 };
                    println!(
                        "  [OK ] {:24} family={:8} shortcuts={:2} avg_dur={:4.2}s -> {}",
                        snap.tile_id,
                        family.as_str(),
                        n,
                        avg,
                        saved.display()
                    );
                }
                Err(e) => eprintln!("  [ERR] save {} ({}): {e}", snap.tile_id, family.as_str()),
            }
        }
    }

    let avg_dur = if total_shortcuts > 0 {
        total_duration_s / total_shortcuts as f32
    } else {
        0.0
    };
    println!(
        "Summary: tiles_baked={tiles_baked} shortcuts_found={total_shortcuts} avg_duration={avg_dur:.2}s"
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!(
            "wf-tas-sim — offline WFS2 benchmark & per-tile shortcut baker for wf_tas_core\n\
             Usage:\n\
               wf-tas-sim bench [path] [--profile parkour|operator|flight] [--max-s N]\n\
               wf-tas-sim bake <tiles_dir> [--out <dir>] [--family parkour|operator|flight|portal|all]"
        );
        return;
    }

    if args[0] == "bake" {
        run_bake_cmd(&args);
        return;
    }

    if args[0] != "bench" {
        eprintln!(
            "wf-tas-sim — offline WFS2 benchmark & per-tile shortcut baker for wf_tas_core\n\
             Usage:\n\
               wf-tas-sim bench [path] [--profile parkour|operator|flight] [--max-s N]\n\
               wf-tas-sim bake <tiles_dir> [--out <dir>] [--family parkour|operator|flight|portal|all]"
        );
        return;
    }

    let mut path_arg: Option<PathBuf> = None;
    let mut profile = MovementProfile::UniversalParkour;
    let mut max_s = 120.0f32;
    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--profile" => {
                if let Some(v) = args.get(i + 1) {
                    profile = parse_profile(v);
                }
                i += 2;
            }
            "--max-s" => {
                if let Some(v) = args.get(i + 1).and_then(|s| s.parse::<f32>().ok()) {
                    max_s = v;
                }
                i += 2;
            }
            p => {
                path_arg = Some(PathBuf::from(p));
                i += 1;
            }
        }
    }

    let root = path_arg.unwrap_or_else(replay::replays_root);
    let targets = collect_targets(&root);
    if targets.is_empty() {
        eprintln!("wf-tas-sim bench: no WFS2 replays found at {}", root.display());
        std::process::exit(1);
    }

    println!("wf-tas-sim bench: {} replay(s) | profile={profile:?}", targets.len());
    for target in &targets {
        match ReplayStore::load(target) {
            Ok(lr) => match run_replay_bench(&lr, profile, max_s) {
                Ok(s) => {
                    let tag = if s.reached { "OK" } else { "PARTIAL" };
                    println!(
                        "  [{tag:7}] {:20} time={:5.2}s dist={:6.1}m avg={:4.1}m/s wh={:2} stuck={:4.2}s | MPC p50={:.2}ms p95={:.2}ms | AirField avg={:.2}ms max={:.2}ms (n={})",
                        lr.meta.id,
                        s.gameplay_s,
                        s.distance_m,
                        s.avg_speed,
                        s.wall_hits,
                        s.stuck_s,
                        s.mpc_p50_ms,
                        s.mpc_p95_ms,
                        s.af_avg_ms,
                        s.af_max_ms,
                        s.af_builds
                    );
                }
                Err(e) => eprintln!("  [ERR    ] {}: {e}", lr.meta.id),
            },
            Err(e) => eprintln!("  [ERR    ] {}: {e}", target.display()),
        }
    }
}

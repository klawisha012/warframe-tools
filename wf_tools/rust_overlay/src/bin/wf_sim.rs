//! Офлайн 3D-симулятор физики Warframe + калибратор + параллельный перебор + гейт регрессий (`wf-sim`).
//! Гоняет единое ядро `walk_core::WalkEngine` поверх компактных бинарных дампов комнат (`.wfscene`).

#[path = "../cache.rs"]
mod cache;
#[path = "../dev_proto.rs"]
mod dev_proto;
#[path = "../geometry.rs"]
mod geometry;
#[allow(dead_code)]
#[path = "../nav.rs"]
mod nav;
#[path = "../scene.rs"]
mod scene;
#[path = "../vitals.rs"]
mod vitals;
#[path = "../walk_core.rs"]
mod walk_core;
#[path = "../mpc.rs"]
mod mpc;
#[path = "../recording.rs"]
mod recording;
#[path = "../replay.rs"]
mod replay;
#[path = "../rollout.rs"]
mod rollout;

use dev_proto::{TuneParams, WalkCounters};
use geometry::Geometry;
use nav::Nav;
use rayon::prelude::*;
use scene::SceneDump;
use std::path::{Path, PathBuf};
use walk_core::{CameraArbiter, TickInput, WalkEngine};
use wf_nav::physics::PhysicsModel;

#[derive(Clone, Debug)]
struct SimResult {
    reached: bool,
    duration_s: f32,
    distance_m: f32,
    avg_speed: f32,
    stuck_s: f32,
    max_cam_accel: f32,
    /// Самый длинный непрерывный застой (< 1 м/с) и число возвратов игрой из ямы.
    max_stuck_ep_s: f32,
    respawns: u32,
    counters: WalkCounters,
}

struct LoadedScene {
    name: String,
    nav: Nav,
    geom: Option<Geometry>,
    dump: SceneDump,
}

impl LoadedScene {
    fn load(path: &Path) -> Result<Self, String> {
        let mut dump = SceneDump::load(path)?;
        let nav = Nav::from_snap(dump.nav.clone());
        // Дамп тайла обрезает маршрут на первой точке за коробкой тайла: цель может лежать в соседнем
        // тайле без пола в дампе. Цель сцены — последняя точка маршрута над сохранённым навмешем.
        if dump.stop.or(dump.route_pts.last().copied()).is_some_and(|s| nav.locate(s).is_none()) {
            dump.clip_route_end(|p| nav.ground(p[0], p[2], p[1]).is_some_and(|g| (g - p[1]).abs() < 1.5));
        }
        let geom = dump.collision.clone().map(Geometry::from_snap_simulation);
        Ok(Self { name: dump.name.clone(), nav, geom, dump })
    }
}

fn simulate(sc: &LoadedScene, tp: TuneParams, phys: PhysicsModel, max_s: f32) -> SimResult {
    simulate_ex(sc, tp, phys, max_s, std::env::var_os("WF_SIM_TRACE").is_some())
}

fn simulate_ex(sc: &LoadedScene, tp: TuneParams, phys: PhysicsModel, max_s: f32, trace: bool) -> SimResult {
    let mut eng = WalkEngine::new();
    let mut cam = CameraArbiter::new();
    let mut pos = sc.dump.player;
    let mut vel = [0.0f32; 3];
    let mut yaw = if sc.dump.route_pts.len() >= 2 {
        let dx = sc.dump.route_pts[1][0] - pos[0];
        let dz = sc.dump.route_pts[1][2] - pos[2];
        dx.atan2(dz)
    } else {
        0.0
    };
    let mut pitch = 0.0f32;
    let stop = sc.dump.stop.or_else(|| sc.dump.route_pts.last().copied()).unwrap_or(pos);
    if let Some(gt) = sc.nav.locate(stop) {
        let ff = wf_nav::flow_field::LocalFlowField::build(&sc.nav, gt, stop, None, 35.0, None, &[], 0.0);
        eng.set_flow_field(Some(std::sync::Arc::new(ff)));
    }
    let dt = 0.02f32;
    let max_ticks = (max_s / dt) as u64;
    let mut dist = 0.0f32;
    let mut spd_sum = 0.0f32;
    let mut stuck_ticks = 0u64;
    let (mut ep_ticks, mut max_ep_ticks, mut respawns) = (0u64, 0u64, 0u32);
    let mut reached = false;
    let mut ticks_run = 0u64;
    let mut roll_timer = 0.0f32;
    let mut prev_yaw_vel = 0.0f32;
    let mut max_cam_accel = 0.0f32;

    let mut route_pts = sc.dump.route_pts.clone();
    let mut route_jumps = sc.dump.route_jumps.clone();
    let mut avoid_zones: Vec<[f32; 3]> = Vec::new();
    // Модель ямы возрождения игры: падение > 8 м ниже последней опоры без пола под ногами
    // (нет ни навмеша, ни коллизии) возвращает игрока на последнюю безопасную точку.
    let mut last_safe = pos;

    for tick in 0..max_ticks {
        ticks_run = tick + 1;
        let now_ms = tick * 20;
        let cam_fwd = [yaw.sin(), yaw.cos()];
        let ground_y = sc.nav.ground(pos[0], pos[2], pos[1]);
        let grounded = walk_core::is_grounded(sc.geom.as_ref(), ground_y, pos, vel[1]);
        if grounded && sc.nav.locate(pos).is_some() {
            last_safe = pos;
        } else if pos[1] < last_safe[1] - 8.0
            && ground_y.is_none()
            && sc.geom.as_ref().is_none_or(|g| g.raycast(pos, [pos[0], pos[1] - 60.0, pos[2]]).is_none())
        {
            pos = last_safe;
            vel = [0.0; 3];
            respawns += 1;
        }
        let inp = TickInput {
            now_ms,
            player: pos,
            vel,
            cam_forward: cam_fwd,
            grounded,
            nav: Some(&sc.nav),
            geom: sc.geom.as_ref(),
            clearance: None,
            dynamic_obstacles: &sc.dump.dynamic_obstacles,
            interactive_barriers: &sc.dump.interactive_barriers,
            route_pts: &route_pts,
            route_jumps: &route_jumps,
            stop,
            extracting: true,
            parkour_on: true,
            sprint_on: true,
            aiming: false,
            hold_progress: false,
            aligned_override: None,
            vitals: None,
            combat_hint: walk_core::CombatMovementHint::default(),
            tp,
        };
        let out = eng.tick(&inp);
        let ban = out.forward_blocked.or(out.banned_link);
        if let Some(ban_pt) = ban {
            avoid_zones.push(ban_pt);
            if avoid_zones.len() > 8 { avoid_zones.remove(0); }
        }
        if ban.is_some() || out.replan {
            if let (Some(st), Some(gt)) = (sc.nav.locate_player(pos), sc.nav.locate(stop)) {
                let s = sc.nav.search_avoiding_portal_ex(st, pos, &avoid_zones, 2.6, 250.0, None, None, None, Some((gt, stop)));
                if let Some((_, end_tri)) = sc.nav.cost(&s, gt, stop) {
                    let raw = sc.nav.path_raw(&s, end_tri, stop);
                    let opt = sc.nav.optimize_path_avoiding(&raw, sc.geom.as_ref(), None, &avoid_zones, 2.6).0;
                    if opt.pts.len() >= 2 {
                        route_pts = opt.pts;
                        route_jumps = opt.jumps;
                        eng.reset_leg();
                    }
                }
            }
        }
        if trace && (tick % 5 == 0 || tick < 5 || out.do_bj || out.do_air_roll || out.do_ground_roll || out.do_jump || out.forward_blocked.is_some() || out.banned_link.is_some()) {
            let ks: String = ['W','A','S','D','^'].iter().zip(out.keys).map(|(c, on)| if on { *c } else { '.' }).collect();
            println!(
                "  {:5.2}s pos=({:6.1},{:5.1},{:6.1}) spd={:4.1} vy={:+4.1} g={} cb={} bj={:4.1} rl={:4.1} ang={:+4.0}° leg={}/{} rem={:5.1} [{ks}] {} | rej={} fb={} ban={}",
                tick as f32 * dt, pos[0], pos[1], pos[2], vel[0].hypot(vel[2]), vel[1],
                grounded as u8, out.close_block as u8, out.bj_clear, out.roll_clear,
                out.goal_angle_deg, out.leg_idx, sc.dump.route_pts.len().saturating_sub(1), out.rem,
                out.action, out.bj_reject, out.forward_blocked.is_some() as u8, out.banned_link.is_some() as u8
            );
        }
        if out.arrived {
            reached = true;
            break;
        }

        let target_yaw = out.look_dir[0].atan2(out.look_dir[2]);
        let mut dyaw = target_yaw - yaw;
        while dyaw > std::f32::consts::PI { dyaw -= std::f32::consts::TAU; }
        while dyaw < -std::f32::consts::PI { dyaw += std::f32::consts::TAU; }
        let target_pitch = out.look_dir[1].clamp(-0.99, 0.99).asin();
        let dpitch = target_pitch - pitch;
        let cs = cam.step(dyaw, dpitch, dt, now_ms, 1080.0, out.critical_camera);
        let yaw_vel = cs.dyaw_rad / dt;
        max_cam_accel = max_cam_accel.max((yaw_vel - prev_yaw_vel).abs() / dt);
        prev_yaw_vel = yaw_vel;
        yaw += cs.dyaw_rad;
        pitch = (pitch + cs.dpitch_rad).clamp(-1.35, 1.35);

        let mut body = rollout::SimBody { pos, vel, roll_timer, yaw, grounded };
        let next = rollout::step_physics(&mut body, &out, &phys, &sc.nav, sc.geom.as_ref(), dt);
        vel = body.vel;
        roll_timer = body.roll_timer;

        let step_d = (next[0] - pos[0]).hypot(next[2] - pos[2]);
        dist += step_d;
        let cur_spd = step_d / dt;
        spd_sum += cur_spd;
        if cur_spd < 1.0 {
            stuck_ticks += 1;
            ep_ticks += 1;
            max_ep_ticks = max_ep_ticks.max(ep_ticks);
        } else {
            ep_ticks = 0;
        }
        pos = next;
    }

    let duration_s = ticks_run as f32 * dt;
    SimResult {
        reached,
        duration_s,
        distance_m: dist,
        avg_speed: if ticks_run > 0 { spd_sum / ticks_run as f32 } else { 0.0 },
        stuck_s: stuck_ticks as f32 * dt,
        max_cam_accel,
        max_stuck_ep_s: max_ep_ticks as f32 * dt,
        respawns,
        counters: eng.counters,
    }
}

fn collect_scenes(dir: &Path, pinned: bool, out: &mut Vec<(PathBuf, bool)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut paths: Vec<PathBuf> = rd.flatten()
        .map(|e| e.path())
        .filter(|p| matches!(p.extension().and_then(|s| s.to_str()), Some("wfscene" | "json")))
        .collect();
    paths.sort();
    for p in paths {
        out.push((p, pinned));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!(
            "wf-sim — офлайн 3D-симулятор, калибратор и регрессионный гейт Warframe\n\
             Использование:\n\
               wf-sim run <scene.wfscene>\n\
               wf-sim calibrate <scene.wfscene>\n\
               wf-sim sweep <scene1.wfscene> [scene2.wfscene...]\n\
               wf-sim regress [--dir <path>] [--pinned-only]\n\
               wf-sim audit-route [--dir <path>] [--pinned-only]"
        );
        return;
    }
    match args[0].as_str() {
        "run" => {
            if args.len() < 2 { eprintln!("usage: wf-sim run <scene> [--trace] [--max-s N]"); std::process::exit(1); }
            let sc = LoadedScene::load(&PathBuf::from(&args[1])).unwrap_or_else(|e| { eprintln!("Ошибка: {e}"); std::process::exit(1); });
            let trace = args.iter().any(|a| a == "--trace");
            let max_s = args.windows(2).find(|w| w[0] == "--max-s").and_then(|w| w[1].parse::<f32>().ok()).unwrap_or(120.0);
            let tp = TuneParams::default();
            if trace {
                println!("  route={:?} jumps={:?} stop={:?}", sc.dump.route_pts, sc.dump.route_jumps, sc.dump.stop);
            }
            let res = simulate_ex(&sc, tp, PhysicsModel::default(), max_s, trace);
            println!(
                "Сцена '{}' ({} точек): reached={} time={:.2}с dist={:.1}м avg={:.2}м/с stuck={:.2}с | BJ={} AirRoll={} Roll={} Jump={} wh={}",
                sc.name, sc.dump.route_pts.len(), res.reached, res.duration_s, res.distance_m, res.avg_speed, res.stuck_s,
                res.counters.bullet_jumps, res.counters.air_rolls, res.counters.ground_rolls, res.counters.jumps, res.counters.wall_hits
            );
        }
        "replay-bench" => {
            let recorded_only = args.iter().any(|a| a == "--recorded-route");
            let sweep = args.iter().any(|a| a == "--sweep");
            let save_name = args.windows(2).find(|w| w[0] == "--save").map(|w| w[1].clone());
            let mut targets: Vec<PathBuf> = Vec::new();
            let store = replay::ReplayStore::default_store();
            let mut i = 1usize;
            while i < args.len() {
                match args[i].as_str() {
                    "--recorded-route" | "--sweep" => i += 1,
                    "--save" => i += 2,
                    s => {
                        match store.resolve_target(Some(s)) {
                            Ok(p) => targets.push(p),
                            Err(e) => { eprintln!("Ошибка: {e}"); std::process::exit(1); }
                        }
                        i += 1;
                    }
                }
            }
            if targets.is_empty() {
                for entry in store.list().into_iter().take(2) {
                    targets.push(entry.path);
                }
            }
            if targets.is_empty() {
                eprintln!("wf-sim replay-bench: нет записанных Run Replays");
                std::process::exit(1);
            }
            let mode = if recorded_only { rollout::RoutePlanMode::Recorded } else { rollout::RoutePlanMode::ReplanCurrent };
            let loaded: Vec<(PathBuf, replay::LoadedReplay, PhysicsModel)> = targets
                .into_iter()
                .map(|p| {
                    let lr = replay::ReplayStore::load(&p).unwrap_or_else(|e| { eprintln!("Ошибка {}: {e}", p.display()); std::process::exit(1); });
                    let phys = recording::load_profile(&recording::profile_key(&lr.meta.loadout));
                    (p, lr, phys)
                })
                .collect();

            if sweep {
                let mut grid: Vec<TuneParams> = Vec::new();
                for &bj_min in &[3.8f32, 4.5, 5.2] {
                    for &bj_every in &[160u64, 200, 260] {
                        for &air_roll in &[80u64, 95, 120] {
                            let mut tp = TuneParams::default();
                            tp.bj_min = bj_min;
                            tp.bj_every_ms = bj_every;
                            tp.air_roll_after_ms = air_roll;
                            grid.push(tp);
                        }
                    }
                }
                let t0 = std::time::Instant::now();
                let mut scored: Vec<(f32, f32, usize, TuneParams)> = grid
                    .into_par_iter()
                    .map(|tp| {
                        let (mut t_sum, mut spd_sum, mut pass_n) = (0.0f32, 0.0f32, 0usize);
                        for (_, lr, phys) in &loaded {
                            if let Ok(r) = rollout::run_mission_benchmark_rollout(lr, mode, tp, *phys) {
                                t_sum += r.total_gameplay_s + if r.gate_passed { 0.0 } else { 120.0 };
                                spd_sum += r.net_speed;
                                if r.gate_passed { pass_n += 1; }
                            }
                        }
                        (t_sum / loaded.len() as f32, spd_sum / loaded.len() as f32, pass_n, tp)
                    })
                    .collect();
                scored.sort_by(|a, b| a.0.total_cmp(&b.0));
                println!("replay-bench sweep: {} комбинаций × {} реплеев за {:.2}с", scored.len(), loaded.len(), t0.elapsed().as_secs_f32());
                for (rank, (avg_t, avg_spd, pass_n, tp)) in scored.iter().take(5).enumerate() {
                    println!(
                        "  #{}: avg_gameplay={:.1}с net={:.1}м/с gate={}/{} | bj_min={} bj_every_ms={} air_roll_after_ms={}",
                        rank + 1, avg_t, avg_spd, pass_n, loaded.len(), tp.bj_min, tp.bj_every_ms, tp.air_roll_after_ms
                    );
                }
            } else {
                let tp = TuneParams::default();
                for (path, lr, phys) in &loaded {
                    match rollout::run_mission_benchmark_rollout(lr, mode, tp, *phys) {
                        Ok(mut r) => {
                            let delta_pct = if r.recorded_gameplay_s > 1.0 {
                                (r.total_gameplay_s - r.recorded_gameplay_s) / r.recorded_gameplay_s * 100.0
                            } else { 0.0 };
                            let gate_tag = if r.gate_passed { "PASS" } else { "FAIL" };
                            println!(
                                "[{gate_tag}] {} [{}]: sim={:.1}с (move={:.1}с + ovh={:.1}с) vs real={:.1}с ({:+.1}%) | net={:.1}м/с | route={:.0}м (rec={:.0}м) jumps={} (rec={}) clips={} | stuck={:.1}с slow={:.1}с cam_a={:.0}",
                                lr.meta.id, r.route_mode, r.total_gameplay_s, r.duration_s, r.overhead_s,
                                r.recorded_gameplay_s, delta_pct, r.net_speed,
                                r.route_length_m, r.recorded_route_length_m, r.route_jumps, r.recorded_route_jumps,
                                r.wall_clips, r.stuck_s, r.slow_s, r.cam_accel_max
                            );
                            if !r.gate_notes.is_empty() {
                                println!("  gate notes: {}", r.gate_notes.join(", "));
                            }
                            let mut phase_ms: std::collections::BTreeMap<&str, f32> = std::collections::BTreeMap::new();
                            let mut tile_slow_s: std::collections::BTreeMap<&str, f32> = std::collections::BTreeMap::new();
                            let mut bj_rej: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
                            for f in &r.frames {
                                *phase_ms.entry(f.phase.as_str()).or_default() += 0.02;
                                if f.speed < 4.0 && !f.tile_id.is_empty() {
                                    *tile_slow_s.entry(f.tile_id.as_str()).or_default() += 0.02;
                                }
                                if !f.bj_reject.is_empty() {
                                    *bj_rej.entry(f.bj_reject.as_str()).or_default() += 1;
                                }
                            }
                            if !phase_ms.is_empty() {
                                let ps: Vec<String> = phase_ms.into_iter().map(|(k, v)| format!("{k}={v:.1}с")).collect();
                                println!("  phases: {}", ps.join(" · "));
                            }
                            let mut slow_tiles: Vec<(&str, f32)> = tile_slow_s.into_iter().collect();
                            slow_tiles.sort_by(|a, b| b.1.total_cmp(&a.1));
                            if !slow_tiles.is_empty() {
                                let ts: Vec<String> = slow_tiles.into_iter().take(4).map(|(k, v)| format!("{}…={v:.1}с", &k[..k.len().min(8)])).collect();
                                println!("  slow_tiles: {}", ts.join(" · "));
                            }
                            let mut top_rej: Vec<(&str, usize)> = bj_rej.into_iter().collect();
                            top_rej.sort_by(|a, b| b.1.cmp(&a.1));
                            if !top_rej.is_empty() {
                                let s: Vec<String> = top_rej.into_iter().take(5).map(|(k, v)| format!("{k}={v}")).collect();
                                println!("  bj_reject: {}", s.join(", "));
                            }
                            if let Some(ref name) = save_name {
                                r.name = name.clone();
                                if path.is_dir() {
                                    match replay::ReplayStore::save_rollout(path, name, &r) {
                                        Ok(sp) => println!("  saved rollout: {}", sp.display()),
                                        Err(e) => eprintln!("  save rollout error: {e}"),
                                    }
                                }
                            }
                        }
                        Err(e) => eprintln!("[ERR] {}: {e}", lr.meta.id),
                    }
                }
            }
        }
        "calibrate" => {
            if args.len() < 2 { eprintln!("usage: wf-sim calibrate <scene>"); std::process::exit(1); }
            let sc = LoadedScene::load(&PathBuf::from(&args[1])).unwrap_or_else(|e| { eprintln!("Ошибка: {e}"); std::process::exit(1); });
            let real_n = sc.dump.trace_samples.len();
            let real_avg = if real_n > 0 {
                sc.dump.trace_samples.iter().map(|s| s.speed).sum::<f32>() / real_n as f32
            } else { 0.0 };
            let sim = simulate(&sc, TuneParams::default(), PhysicsModel::default(), 120.0);
            println!(
                "Калибровка '{}': real_samples={} real_avg={:.2}м/с | sim_avg={:.2}м/с (delta={:+.2}м/с, reached={}, time={:.1}с)",
                sc.name, real_n, real_avg, sim.avg_speed, sim.avg_speed - real_avg, sim.reached, sim.duration_s
            );
        }
        "sweep" => {
            if args.len() < 2 { eprintln!("usage: wf-sim sweep <scene1> ..."); std::process::exit(1); }
            let scenes: Vec<LoadedScene> = args[1..].iter()
                .map(|p| LoadedScene::load(&PathBuf::from(p)).unwrap_or_else(|e| { eprintln!("Ошибка {p}: {e}"); std::process::exit(1); }))
                .collect();
            let mut grid: Vec<TuneParams> = Vec::new();
            for &bj_min in &[4.2f32, 4.5, 5.2] {
                for &bj_every in &[180u64, 200, 260] {
                    for &air_roll in &[85u64, 95, 120] {
                        for &strafe in &[1.0f32, 1.2, 1.45] {
                            let mut tp = TuneParams::default();
                            tp.bj_min = bj_min;
                            tp.bj_every_ms = bj_every;
                            tp.air_roll_after_ms = air_roll;
                            tp.wall_strafe_gain = strafe;
                            grid.push(tp);
                        }
                    }
                }
            }
            let t0 = std::time::Instant::now();
            let mut scored: Vec<(f32, f32, u64, usize, TuneParams)> = grid.into_par_iter().map(|tp| {
                let mut total_t = 0.0f32;
                let mut total_spd = 0.0f32;
                let mut total_wh = 0u64;
                let mut reached_n = 0usize;
                for sc in &scenes {
                    let r = simulate(sc, tp, PhysicsModel::default(), 120.0);
                    total_t += r.duration_s + if r.reached { 0.0 } else { 60.0 };
                    total_spd += r.avg_speed;
                    total_wh += r.counters.wall_hits;
                    if r.reached { reached_n += 1; }
                }
                let score = total_t + total_wh as f32 * 3.0;
                (score, total_spd / scenes.len() as f32, total_wh, reached_n, tp)
            }).collect();
            scored.sort_by(|a, b| a.0.total_cmp(&b.0));
            println!("Sweep {} комбинаций × {} сцен за {:.2} с. Топ-5:", scored.len(), scenes.len(), t0.elapsed().as_secs_f32());
            for (rank, (score, avg_spd, wh, reached, tp)) in scored.iter().take(5).enumerate() {
                println!(
                    "  #{}: score={:.1} reached={}/{} avg={:.2}м/с wh={} | bj_min={} bj_every_ms={} air_roll_after_ms={} wall_strafe_gain={}",
                    rank + 1, score, reached, scenes.len(), avg_spd, wh,
                    tp.bj_min, tp.bj_every_ms, tp.air_roll_after_ms, tp.wall_strafe_gain
                );
            }
        }
        "audit-route" => {
            let pinned_only = args.iter().any(|a| a == "--pinned-only");
            let custom_dir = args.windows(2).find(|w| w[0] == "--dir").map(|w| PathBuf::from(&w[1]));
            let mut list: Vec<(PathBuf, bool)> = Vec::new();
            if let Some(d) = custom_dir {
                collect_scenes(&d, true, &mut list);
            } else {
                collect_scenes(&cache::pinned_dir(), true, &mut list);
                if !pinned_only {
                    collect_scenes(&cache::last_run_dir(), false, &mut list);
                }
            }
            if list.is_empty() {
                println!("audit-route: дампов не найдено (0 проверок).");
                return;
            }
            let mut total_clips = 0usize;
            let mut max_cam_a = 0.0f32;
            for (path, _) in &list {
                let sc = match LoadedScene::load(path) {
                    Ok(s) => s,
                    Err(e) => { eprintln!("  [SKIP] {}: {e}", path.display()); continue; }
                };
                let clips = sc.geom.as_ref().map_or(0, |g| {
                    Nav::audit_corridor_clips(g, &sc.dump.route_pts, &sc.dump.route_jumps).len()
                });
                let sim = simulate(&sc, TuneParams::default(), PhysicsModel::default(), 40.0);
                total_clips += clips;
                max_cam_a = max_cam_a.max(sim.max_cam_accel);
                println!(
                    "  [{}] {}: clips={} cam_a={:.1}rad/s2 wh={} reached={}",
                    if clips == 0 && sim.max_cam_accel <= 75.0 { "OK" } else { "WARN" },
                    sc.name, clips, sim.max_cam_accel, sim.counters.wall_hits, sim.reached
                );
            }
            println!("Итого audit-route ({} сцен): wall_clips={total_clips} · max_cam_accel={max_cam_a:.1} rad/s²", list.len());
            if max_cam_a > 75.0 {
                std::process::exit(1);
            }
        }
        "regress" => {
            let pinned_only = args.iter().any(|a| a == "--pinned-only");
            let custom_dir = args.windows(2).find(|w| w[0] == "--dir").map(|w| PathBuf::from(&w[1]));
            let mut list: Vec<(PathBuf, bool)> = Vec::new();
            if let Some(d) = custom_dir {
                collect_scenes(&d, true, &mut list);
            } else {
                collect_scenes(&cache::pinned_dir(), true, &mut list);
                if !pinned_only {
                    collect_scenes(&cache::last_run_dir(), false, &mut list);
                }
            }
            if list.is_empty() {
                println!("wf-sim regress: нет сохранённых сцен в pinned/ или last_run/ (OK)");
                return;
            }
            let t0 = std::time::Instant::now();
            let tp = TuneParams::default();
            let phys = PhysicsModel::default();
            let results: Vec<(String, bool, Option<String>, Option<String>, Result<SimResult, String>)> = list.into_par_iter().map(|(path, pinned)| {
                let label = path.file_stem().and_then(|s| s.to_str()).unwrap_or("scene").to_owned();
                match LoadedScene::load(&path) {
                    Ok(sc) => {
                        let r = simulate(&sc, tp, phys, 60.0);
                        (sc.name, pinned, sc.dump.tile_id, sc.dump.incident_kind, Ok(r))
                    }
                    Err(e) => (label, pinned, None, None, Err(e)),
                }
            }).collect();
            let mut failed = 0usize;
            for (name, pinned, tid, kind, res) in &results {
                let tag = if *pinned { "PIN" } else { "RUN" };
                match res {
                    Ok(r) => {
                        let ok = r.reached && r.stuck_s < 4.5;
                        if !ok { failed += 1; }
                        println!(
                            "  [{}] ({tag}) {:28} tile={:<16} kind={:<10} reached={} t={:5.2}с avg={:4.1}м/с stuck={:4.2}с ep={:4.2}с pit={} wh={} cam_a={:.0}",
                            if ok { "PASS" } else { "FAIL" },
                            name,
                            tid.as_deref().unwrap_or("-"),
                            kind.as_deref().unwrap_or("-"),
                            r.reached, r.duration_s, r.avg_speed, r.stuck_s, r.max_stuck_ep_s, r.respawns, r.counters.wall_hits, r.max_cam_accel
                        );
                    }
                    Err(e) => {
                        failed += 1;
                        println!("  [ERR ] ({tag}) {name}: {e}");
                    }
                }
            }
            println!(
                "wf-sim regress: {}/{} прошло за {:.2} с",
                results.len() - failed, results.len(), t0.elapsed().as_secs_f32()
            );
            if failed > 0 {
                std::process::exit(1);
            }
        }
        "bench-nav" => {
            let mut list: Vec<(PathBuf, bool)> = Vec::new();
            collect_scenes(&cache::pinned_dir(), true, &mut list);
            collect_scenes(&cache::last_run_dir(), false, &mut list);
            if list.is_empty() {
                println!("wf-sim bench-nav: нет сохранённых сцен");
                return;
            }
            let (mut a_ms_sum, mut b_ms_sum) = (0.0f64, 0.0f64);
            let (mut a_clips_sum, mut b_clips_sum) = (0usize, 0usize);
            let (mut a_pts_sum, mut b_pts_sum) = (0usize, 0usize);
            let (mut a_len_sum, mut b_len_sum) = (0.0f32, 0.0f32);
            let mut n = 0usize;
            for (path, _) in &list {
                let Ok(sc) = LoadedScene::load(path) else { continue };
                let start = sc.dump.player;
                let goal = sc.dump.stop.or_else(|| sc.dump.route_pts.last().copied()).unwrap_or(start);
                let (Some(st), Some(gt)) = (sc.nav.locate(start), sc.nav.locate(goal)) else { continue };
                let hpa = wf_nav::hpa::HpaGraph::build(&sc.nav, &[]);
                let iters = 10u32;

                // Baseline A*: search_avoiding_portal_ex + optimize_path_avoiding
                let t_a = std::time::Instant::now();
                let mut a_path = None;
                for _ in 0..iters {
                    let s = sc.nav.search_avoiding_portal_ex(st, start, &[], 0.0, 0.0, None, None, None, Some((gt, goal)));
                    if let Some((_, end)) = sc.nav.cost(&s, gt, goal) {
                        let raw = sc.nav.path_raw(&s, end, goal);
                        a_path = Some(sc.nav.optimize_path_avoiding(&raw, sc.geom.as_ref(), None, &[], 0.0).0);
                    }
                }
                let a_ms = t_a.elapsed().as_secs_f64() * 1000.0 / iters as f64;

                // Three-tier: HPA* + Lazy Theta*
                let t_b = std::time::Instant::now();
                let mut b_path = None;
                for _ in 0..iters {
                    b_path = wf_nav::plan_three_tier(
                        &sc.nav, Some(&hpa), sc.geom.as_ref(), None,
                        st, start, gt, goal, &[], 0.0, 0.0, None, None,
                    );
                }
                let b_ms = t_b.elapsed().as_secs_f64() * 1000.0 / iters as f64;

                if let (Some(ap), Some(bp)) = (a_path, b_path) {
                    let ac = sc.geom.as_ref().map_or(0, |g| nav::Nav::audit_corridor_clips_ex(g, &ap.pts, &ap.jumps, sc.nav.exempt_boxes()).len());
                    let bc = sc.geom.as_ref().map_or(0, |g| nav::Nav::audit_corridor_clips_ex(g, &bp.pts, &bp.jumps, sc.nav.exempt_boxes()).len());
                    let al = ap.length();
                    let bl = bp.length();
                    println!(
                        "  {:28} | A*: {:5.2}ms pts={:2} len={:5.1}m clips={} | HPA+Theta*: {:5.2}ms pts={:2} len={:5.1}m clips={}",
                        sc.name, a_ms, ap.pts.len(), al, ac, b_ms, bp.pts.len(), bl, bc
                    );
                    a_ms_sum += a_ms; b_ms_sum += b_ms;
                    a_clips_sum += ac; b_clips_sum += bc;
                    a_pts_sum += ap.pts.len(); b_pts_sum += bp.pts.len();
                    a_len_sum += al; b_len_sum += bl;
                    n += 1;
                }
            }
            if n > 0 {
                println!(
                    "Итого bench-nav ({n} сцен): A* avg={:.2}ms pts={a_pts_sum} len={a_len_sum:.1}m clips={a_clips_sum} | HPA*+LazyTheta* avg={:.2}ms pts={b_pts_sum} len={b_len_sum:.1}m clips={b_clips_sum}",
                    a_ms_sum / n as f64, b_ms_sum / n as f64
                );
            }
        }
        "inspect-point" => {
            if args.len() < 5 {
                eprintln!("использование: wf-sim inspect-point <scene> <x> <y> <z>");
                return;
            }
            let target = &args[1];
            let p = [
                args[2].parse::<f32>().unwrap_or(0.0),
                args[3].parse::<f32>().unwrap_or(0.0),
                args[4].parse::<f32>().unwrap_or(0.0),
            ];
            let mut list = Vec::new();
            collect_scenes(&cache::pinned_dir(), true, &mut list);
            collect_scenes(&cache::last_run_dir(), false, &mut list);
            if let Some((path, _)) = list.iter().find(|(p, _)| p.to_string_lossy().contains(target)) {
                let sc = LoadedScene::load(path).expect("load scene");
                if let Some(ref g) = sc.geom {
                    if args[2] == "stats" {
                        let mut hist = std::collections::BTreeMap::<(u8, String), usize>::new();
                        for info in g.infos() {
                            *hist.entry((info.flags, format!("{:?}", info.kind))).or_default() += 1;
                        }
                        println!("flags/kind histogram in {} ({} shapes):", sc.name, g.shapes());
                        for ((f, k), c) in hist {
                            println!("  flags={f:#04x} kind={k:12} count={c}");
                        }
                        return;
                    }
                    let hits = g.shapes_near(p, 0.6);
                    println!("shapes_near({p:?}, r=0.6) in {}: {} hits", sc.name, hits.len());
                    for (info, lo, hi, dist) in hits.iter().take(15) {
                        println!(
                            "  d={dist:.3}m kind={:?} flags={:#04x} q0={:#010x} ext=({:.1},{:.1},{:.1}) lo=({:.1},{:.1},{:.1}) hi=({:.1},{:.1},{:.1})",
                            info.kind, info.flags, info.query[0],
                            hi[0]-lo[0], hi[1]-lo[1], hi[2]-lo[2],
                            lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]
                        );
                    }
                }
            } else {
                eprintln!("сцена '{target}' не найдена");
            }
        }
        "diagnose-route" => {
            let target = args.get(1).map(String::as_str).unwrap_or("hallway_zigzag");
            let mut list = Vec::new();
            collect_scenes(&cache::pinned_dir(), true, &mut list);
            collect_scenes(&cache::last_run_dir(), false, &mut list);
            let Some((path, _)) = list.iter().find(|(p, _)| p.to_string_lossy().contains(target)) else {
                eprintln!("сцена '{target}' не найдена");
                return;
            };
            let sc = LoadedScene::load(path).expect("load scene");
            let start = sc.dump.player;
            let goal = sc.dump.stop.or_else(|| sc.dump.route_pts.last().copied()).unwrap_or(start);
            // Покрытие опорой вдоль маршрута дампа: '#' навмеш+коллизия, 'n' только навмеш, 'p' только коллизия, '.' пусто.
            for w in sc.dump.route_pts.windows(2) {
                let n = ((w[1][0] - w[0][0]).hypot(w[1][2] - w[0][2]) / 2.0).ceil().max(1.0) as usize;
                let row: String = (0..=n).map(|i| {
                    let k = i as f32 / n as f32;
                    let p = [w[0][0] + (w[1][0] - w[0][0]) * k, w[0][1] + (w[1][1] - w[0][1]) * k, w[0][2] + (w[1][2] - w[0][2]) * k];
                    let nav_ok = sc.nav.ground(p[0], p[2], p[1]).is_some_and(|g| (g - p[1]).abs() < 1.5);
                    let phys_ok = sc.geom.as_ref().is_some_and(|g| g.raycast([p[0], p[1] + 1.0, p[2]], [p[0], p[1] - 1.5, p[2]]).is_some());
                    match (nav_ok, phys_ok) { (true, true) => '#', (true, false) => 'n', (false, true) => 'p', _ => '.' }
                }).collect();
                eprintln!("  {:?} -> {:?}: {row}", w[0].map(|v| v.round()), w[1].map(|v| v.round()));
            }
            let (Some(st), Some(gt)) = (sc.nav.locate(start), sc.nav.locate(goal)) else {
                eprintln!("start/goal off-mesh: start={} goal={}", sc.nav.locate(start).is_some(), sc.nav.locate(goal).is_some());
                return;
            };
            let s = sc.nav.search_avoiding_portal_ex(st, start, &[], 0.0, 0.0, None, None, None, Some((gt, goal)));
            let Some((_, end)) = sc.nav.cost(&s, gt, goal) else {
                eprintln!("no path");
                return;
            };
            let raw = sc.nav.path_raw(&s, end, goal);
            let raw_jumps = raw.jumps.iter().filter(|&&j| j).count();
            let (opt, clip) = sc.nav.optimize_path_avoiding(&raw, sc.geom.as_ref(), None, &[], 0.0);
            let opt_jumps = opt.jumps.iter().filter(|&&j| j).count();
            let mut len_buckets = [0usize; 5]; // <1, 1..3, 3..6, 6..12, >=12
            let mut flat_fail = 0usize;
            let mut walk_fail = 0usize;
            let mut sweep45_fail = 0usize;
            let mut sweep36_fail = 0usize;
            let mut clear_kept = 0usize;
            let mut sharp_turn = 0usize;
            let mut gentle_kept = 0usize;
            for i in 0..opt.pts.len().saturating_sub(1) {
                let d = (opt.pts[i + 1][0] - opt.pts[i][0]).hypot(opt.pts[i + 1][2] - opt.pts[i][2]);
                let b = if d < 1.0 { 0 } else if d < 3.0 { 1 } else if d < 6.0 { 2 } else if d < 12.0 { 3 } else { 4 };
                len_buckets[b] += 1;
            }
            for i in 1..opt.pts.len().saturating_sub(1) {
                if opt.jumps[i - 1] || opt.jumps[i] { continue; }
                let (a, b, c) = (opt.pts[i - 1], opt.pts[i], opt.pts[i + 1]);
                let v1 = [b[0] - a[0], b[2] - a[2]];
                let v2 = [c[0] - b[0], c[2] - b[2]];
                let l1 = v1[0].hypot(v1[1]);
                let l2 = v2[0].hypot(v2[1]);
                let cos = if l1 > 1e-3 && l2 > 1e-3 { ((v1[0] * v2[0] + v1[1] * v2[1]) / (l1 * l2)).clamp(-1.0, 1.0) } else { 1.0 };
                if cos < 0.82 { sharp_turn += 1; } else { gentle_kept += 1; }
                let t = if l1 + l2 > 1e-3 { l1 / (l1 + l2) } else { 0.5 };
                let flat_ok = (b[1] - (a[1] + (c[1] - a[1]) * t)).abs() <= 0.50;
                if !flat_ok { flat_fail += 1; continue; }
                if !sc.nav.walkable(a, c) { walk_fail += 1; continue; }
                if let Some(ref g) = sc.geom {
                    if g.corridor_sweep(a, c, 0.45).is_some() {
                        sweep45_fail += 1;
                        if g.corridor_sweep(a, c, 0.36).is_some() { sweep36_fail += 1; }
                        continue;
                    }
                }
                clear_kept += 1;
            }
            println!(
                "diagnose-route '{}': raw_pts={} (jumps={}) -> opt_pts={} (jumps={}) len={:.1}m clip={:?}",
                sc.name, raw.pts.len(), raw_jumps, opt.pts.len(), opt_jumps, opt.length(), clip.is_some()
            );
            let raw_no_ground = raw.pts.iter().filter(|p| sc.nav.ground(p[0], p[2], p[1]).is_none_or(|g| (g - p[1]).abs() > 1.0)).count();
            let opt_no_ground = opt.pts.iter().filter(|p| sc.nav.ground(p[0], p[2], p[1]).is_none_or(|g| (g - p[1]).abs() > 1.0)).count();
            println!("  ground_coverage: raw_missing_ground={raw_no_ground}/{} | opt_missing_ground={opt_no_ground}/{} | tris={}",
                raw.pts.len(), opt.pts.len(), sc.nav.tri_count());
            println!(
                "  seg_len_buckets: <1m={} | 1..3m={} | 3..6m={} | 6..12m={} | >=12m={}",
                len_buckets[0], len_buckets[1], len_buckets[2], len_buckets[3], len_buckets[4]
            );
            println!(
                "  kept_corners (angle>35°={} <=35°={}): flat_y_fail={} walkable_fail={} sweep45_fail={} (sweep36_fail={}) clear_but_kept={}",
                sharp_turn, gentle_kept, flat_fail, walk_fail, sweep45_fail, sweep36_fail, clear_kept
            );
            // Print first 20 short non-jump vertices with angle & failure reason for deep inspection.
            let mut shown = 0;
            for i in 1..opt.pts.len().saturating_sub(1) {
                if opt.jumps[i - 1] || opt.jumps[i] { continue; }
                let (a, b, c) = (opt.pts[i - 1], opt.pts[i], opt.pts[i + 1]);
                let l1 = (b[0] - a[0]).hypot(b[2] - a[2]);
                let l2 = (c[0] - b[0]).hypot(c[2] - b[2]);
                if l1 > 4.0 && l2 > 4.0 { continue; }
                let ang = if l1 > 1e-3 && l2 > 1e-3 {
                    (((b[0] - a[0]) * (c[0] - b[0]) + (b[2] - a[2]) * (c[2] - b[2])) / (l1 * l2)).clamp(-1.0, 1.0).acos().to_degrees()
                } else { 0.0 };
                let t = if l1 + l2 > 1e-3 { l1 / (l1 + l2) } else { 0.5 };
                let dy = (b[1] - (a[1] + (c[1] - a[1]) * t)).abs();
                let walk_ok = sc.nav.walkable(a, c);
                let s45 = sc.geom.as_ref().and_then(|g| g.corridor_sweep(a, c, 0.45));
                let s36 = sc.geom.as_ref().and_then(|g| g.corridor_sweep(a, c, 0.36));
                println!(
                    "    pt#{i:3} ({:.1},{:.1},{:.1}) l1={:.1} l2={:.1} ang={:4.0}° dy={:.2} walk={} s45={:?} s36={:?}",
                    b[0], b[1], b[2], l1, l2, ang, dy, walk_ok, s45.map(|u| (u * 100.0).round() / 100.0), s36.map(|u| (u * 100.0).round() / 100.0)
                );
                if shown == 3 || shown == 14 {
                    let ga = sc.nav.ground(a[0], a[2], a[1]);
                    let gb = sc.nav.ground(b[0], b[2], b[1]);
                    let gc = sc.nav.ground(c[0], c[2], c[1]);
                    let pa = sc.geom.as_ref().and_then(|g| g.raycast([a[0], a[1] + 0.8, a[2]], [a[0], a[1] - 1.2, a[2]]).map(|u| a[1] + 0.8 - u * 2.0));
                    let pb = sc.geom.as_ref().and_then(|g| g.raycast([b[0], b[1] + 0.8, b[2]], [b[0], b[1] - 1.2, b[2]]).map(|u| b[1] + 0.8 - u * 2.0));
                    let pc = sc.geom.as_ref().and_then(|g| g.raycast([c[0], c[1] + 0.8, c[2]], [c[0], c[1] - 1.2, c[2]]).map(|u| c[1] + 0.8 - u * 2.0));
                    println!("      DETAIL a_y={:.2} nav={:?} physx={:?} | b_y={:.2} nav={:?} physx={:?} | c_y={:.2} nav={:?} physx={:?}",
                        a[1], ga, pa, b[1], gb, pb, c[1], gc, pc);
                }
                shown += 1;
                if shown >= 20 { break; }
            }
        }
        other => eprintln!("неизвестная команда wf-sim: {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{DynamicObstacle, DynamicObstacleKind};
    use crate::nav::RawMesh;

    fn grid_room(x0: f32, z0: f32, nx: usize, nz: usize, y: f32) -> RawMesh {
        let mut verts = Vec::new();
        for iz in 0..=nz {
            for ix in 0..=nx {
                verts.push([x0 + ix as f32, y, z0 + iz as f32]);
            }
        }
        let idx = |ix: usize, iz: usize| (iz * (nx + 1) + ix) as u16;
        // BTreeMap: порядок рёбер (а значит и узлов навмеша) одинаков в каждом запуске теста.
        let mut emap = std::collections::BTreeMap::<(u16, u16), Vec<u16>>::new();
        let mut pid = 0u16;
        for iz in 0..nz {
            for ix in 0..nx {
                let (a, b, c, d) = (idx(ix, iz), idx(ix + 1, iz), idx(ix + 1, iz + 1), idx(ix, iz + 1));
                for tri in [[a, b, c], [a, c, d]] {
                    for e in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
                        let k = if e.0 < e.1 { e } else { (e.1, e.0) };
                        emap.entry(k).or_default().push(pid);
                    }
                    pid += 1;
                }
            }
        }
        let edges = emap.into_iter().map(|((a, b), ps)| [a, b, ps[0], *ps.get(1).unwrap_or(&0xFFFF)]).collect();
        RawMesh { verts, edges }
    }

    #[test]
    fn sim_e2e_completes_centered_corner_and_pop_up_barrier_with_smooth_camera() {
        // Г-образный коридор: z=0..16 (x=-2..2), поворот на 90° направо к x=2..18 (z=12..16),
        // плюс выдвигаемый барьер высотой 1.2 м на z=7.
        let m1 = grid_room(-2.0, 0.0, 4, 16, 0.0);
        let m2 = grid_room(2.0, 12.0, 16, 4, 0.0);
        let wall_x = |x: f32, z0: f32, z1: f32| vec![
            [[x, 0.0, z0], [x, 0.0, z1], [x, 3.5, z1]],
            [[x, 0.0, z0], [x, 3.5, z1], [x, 3.5, z0]],
        ];
        let wall_z = |z: f32, x0: f32, x1: f32| vec![
            [[x0, 0.0, z], [x1, 0.0, z], [x1, 3.5, z]],
            [[x0, 0.0, z], [x1, 3.5, z], [x0, 3.5, z]],
        ];
        let mut tris = Vec::new();
        tris.extend(wall_x(-2.0, 0.0, 16.0));
        tris.extend(wall_x(2.0, 0.0, 12.0));
        tris.extend(wall_z(16.0, -2.0, 18.0));
        tris.extend(wall_z(12.0, 2.0, 18.0));
        let geom = Geometry::from_tris(tris);
        let nav = Nav::build_linked_geom(&[m1, m2], &[], Some(&geom));
        let start = [0.0, 0.0, 1.0];
        let goal = [16.5, 0.0, 14.0];
        let s_tri = nav.locate(start).unwrap();
        let g_tri = nav.locate(goal).unwrap();
        let search = nav.search(s_tri, start);
        let (_, end_n) = nav.cost(&search, g_tri, goal).unwrap();
        let raw = nav.path_raw(&search, end_n, goal);
        let (path, _) = nav.optimize_path(&raw, Some(&geom), None);

        let dump = SceneDump {
            name: "synthetic_corner_popup".into(),
            tile_id: None,
            incident_kind: None,
            ts_ms: 0,
            player: start,
            matrix: [0.0; 16],
            phase: "Эвакуация".into(),
            nav: nav.export_snap(),
            collision: Some(geom.export_snap()),
            view: None,
            visual: None,
            route_pts: path.pts,
            route_jumps: path.jumps,
            stop: Some(goal),
            trace_samples: vec![],
            dynamic_obstacles: vec![DynamicObstacle {
                lo: [-1.8, 0.0, 6.8],
                hi: [1.8, 1.2, 7.2],
                kind: DynamicObstacleKind::PopUpBarrier,
                pose: None,
                shape: None,
            }],
            interactive_barriers: vec![],
        };
        let sc = LoadedScene { name: dump.name.clone(), nav, geom: Some(geom), dump };
        let res = simulate(&sc, TuneParams::default(), PhysicsModel::default(), 15.0);
        assert!(res.reached, "must reach goal around 90° corner and over pop-up barrier: {res:?}");
        assert_eq!(res.counters.wall_hits, 0, "must complete corner corridor with zero wall hits: {res:?}");
        assert!(res.max_cam_accel <= 75.0, "Camera Arbiter angular acceleration must stay bounded, got {}", res.max_cam_accel);
        assert!(res.counters.bullet_jumps >= 1, "must use parkour / barrier vaulting");
    }

    #[test]
    fn sim_e2e_takes_vertical_drop_over_stairs_and_escapes_pit_with_bounded_camera() {
        // 1. Многоэтажная комната с обходной лестницей на x=28: симулятор спрыгивает напрямую вниз за < 4 с.
        let top = grid_room(0.0, 0.0, 30, 6, 6.0);
        let bot = grid_room(0.0, 6.8, 30, 6, 0.0);
        let stair = crate::nav::LinkBox { kind: crate::nav::LinkKind::Bridge, lo: [27.0, -0.5, 4.0], hi: [30.0, 7.0, 9.0] };
        let nav = Nav::build_linked_geom(&[top, bot], &[stair], None);
        let start = [6.0, 6.0, 4.5];
        let goal = [6.0, 0.0, 10.5];
        let s_tri = nav.locate(start).unwrap();
        let g_tri = nav.locate(goal).unwrap();
        let search = nav.search(s_tri, start);
        let (_, end_n) = nav.cost(&search, g_tri, goal).unwrap();
        let path = nav.path(&search, end_n, goal);
        assert!(path.length() < 20.0, "router must pick vertical drop over 50m stair detour, got {:.1}", path.length());

        let dump = SceneDump {
            name: "synthetic_stair_drop".into(),
            tile_id: None,
            incident_kind: None,
            ts_ms: 0,
            player: start,
            matrix: [0.0; 16],
            phase: "Эвакуация".into(),
            nav: nav.export_snap(),
            collision: None,
            view: None,
            visual: None,
            route_pts: path.pts,
            route_jumps: path.jumps,
            stop: Some(goal),
            trace_samples: vec![],
            dynamic_obstacles: vec![],
            interactive_barriers: vec![],
        };
        let sc = LoadedScene { name: dump.name.clone(), nav, geom: None, dump };
        let res = simulate(&sc, TuneParams::default(), PhysicsModel::default(), 8.0);
        assert!(res.reached, "must drop cleanly onto lower floor and reach goal: {res:?}");
        assert!(res.duration_s < 4.5, "vertical drop must be fast, took {:.2}s", res.duration_s);
        assert!(res.max_cam_accel <= 75.0, "bounded camera accel on drop: {}", res.max_cam_accel);

        // 2. Яма вне Navigation Mesh (пол y=3.0 на z=2..12, игрок в яме y=0.0 у z=0.5 на PhysX-полу): мгновенный Pit Escape.
        let floor_nav = Nav::build_linked_geom(&[grid_room(0.0, 2.0, 8, 10, 3.0)], &[], None);
        let pit_floor = Geometry::from_tris(vec![
            [[-2.0, 0.0, -2.0], [10.0, 0.0, -2.0], [10.0, 0.0, 2.0]],
            [[-2.0, 0.0, -2.0], [10.0, 0.0, 2.0], [-2.0, 0.0, 2.0]],
        ]);
        let pit_dump = SceneDump {
            name: "synthetic_pit_escape".into(),
            tile_id: None,
            incident_kind: None,
            ts_ms: 0,
            player: [4.0, 0.0, 0.5],
            matrix: [0.0; 16],
            phase: "Эвакуация".into(),
            nav: floor_nav.export_snap(),
            collision: Some(pit_floor.export_snap()),
            view: None,
            visual: None,
            route_pts: vec![[4.0, 3.0, 3.0], [4.0, 3.0, 10.0]],
            route_jumps: vec![false],
            stop: Some([4.0, 3.0, 10.0]),
            trace_samples: vec![],
            dynamic_obstacles: vec![],
            interactive_barriers: vec![],
        };
        let sc_pit = LoadedScene { name: pit_dump.name.clone(), nav: floor_nav, geom: Some(pit_floor), dump: pit_dump };
        let res_pit = simulate(&sc_pit, TuneParams::default(), PhysicsModel::default(), 10.0);
        assert!(res_pit.reached, "must escape pit immediately and reach upper floor goal: {res_pit:?}");
        assert!(res_pit.counters.bullet_jumps >= 1, "Pit Escape must fire Bullet Jump");
    }

    #[test]
    fn sim_e2e_portal_aware_two_floor_room_avoids_oscillation_and_drops_when_exit_lower() {
        let floor2 = grid_room(0.0, 0.0, 22, 5, 5.0);
        let floor1 = grid_room(0.0, 5.8, 22, 5, 0.0);
        let stair = crate::nav::LinkBox { kind: crate::nav::LinkKind::Bridge, lo: [19.0, -0.5, 3.5], hi: [22.0, 6.0, 7.5] };
        let nav = Nav::build_linked_geom(&[floor2, floor1], &[stair], None);

        // 1. Выходной Tile Portal на 2 floor: сквозная симуляция летит прямо по 2 floor без спрыга и без клипов.
        let start2 = [18.0, 5.0, 2.5];
        let exit2 = [2.0, 5.0, 2.5];
        let s2 = nav.search_avoiding_portal(nav.locate(start2).unwrap(), start2, &[], 0.0, 0.0, Some(exit2[1]), None);
        let (_, e2) = nav.cost(&s2, nav.locate(exit2).unwrap(), exit2).unwrap();
        let p2 = nav.path(&s2, e2, exit2);
        let dump2 = SceneDump {
            name: "synthetic_two_floor_same".into(),
            tile_id: None, incident_kind: None, ts_ms: 0,
            player: start2, matrix: [0.0; 16], phase: "Эвакуация".into(),
            nav: nav.export_snap(), collision: None, view: None, visual: None,
            route_pts: p2.pts, route_jumps: p2.jumps, stop: Some(exit2),
            trace_samples: vec![], dynamic_obstacles: vec![], interactive_barriers: vec![],
        };
        let sc2 = LoadedScene { name: dump2.name.clone(), nav: Nav::from_snap(dump2.nav.clone()), geom: None, dump: dump2 };
        let res2 = simulate(&sc2, TuneParams::default(), PhysicsModel::default(), 8.0);
        assert!(res2.reached, "same-floor 2F exit must complete cleanly: {res2:?}");
        assert_eq!(res2.counters.wall_hits, 0);
        assert!(res2.max_cam_accel <= 75.0, "bounded cam accel: {}", res2.max_cam_accel);

        // 2. Выходной Tile Portal на 1 floor: бот спрыгивает напрямую и быстро достигает цели.
        let start_l = [3.0, 5.0, 3.5];
        let exit1 = [3.0, 0.0, 8.5];
        let s1 = nav.search_avoiding_portal(nav.locate(start_l).unwrap(), start_l, &[], 0.0, 0.0, Some(exit1[1]), None);
        let (_, e1) = nav.cost(&s1, nav.locate(exit1).unwrap(), exit1).unwrap();
        let p1 = nav.path(&s1, e1, exit1);
        let dump1 = SceneDump {
            name: "synthetic_two_floor_drop".into(),
            tile_id: None, incident_kind: None, ts_ms: 0,
            player: start_l, matrix: [0.0; 16], phase: "Эвакуация".into(),
            nav: nav.export_snap(), collision: None, view: None, visual: None,
            route_pts: p1.pts, route_jumps: p1.jumps, stop: Some(exit1),
            trace_samples: vec![], dynamic_obstacles: vec![], interactive_barriers: vec![],
        };
        let sc1 = LoadedScene { name: dump1.name.clone(), nav: Nav::from_snap(dump1.nav.clone()), geom: None, dump: dump1 };
        let res1 = simulate(&sc1, TuneParams::default(), PhysicsModel::default(), 8.0);
        assert!(res1.reached, "lower 1F exit must drop and reach goal cleanly: {res1:?}");
        assert!(res1.duration_s < 4.5, "direct drop must be fast, took {:.2}s", res1.duration_s);
        assert!(res1.max_cam_accel <= 75.0, "bounded cam accel: {}", res1.max_cam_accel);
    }

    #[test]
    fn sim_e2e_broken_first_floor_crosses_physx_horizontal_air_bridge() {
        let f1_left = grid_room(0.0, 5.8, 8, 5, 0.0);
        let f1_right = grid_room(14.0, 5.8, 8, 5, 0.0);
        let f2 = grid_room(0.0, 0.0, 22, 5, 5.0);
        let stair = crate::nav::LinkBox { kind: crate::nav::LinkKind::Bridge, lo: [19.0, -0.5, 3.5], hi: [22.0, 6.0, 7.5] };
        let floor_slab = Geometry::from_tris(vec![
            [[0.0, 0.0, 5.0], [22.0, 0.0, 5.0], [22.0, 0.0, 11.5]],
            [[0.0, 0.0, 5.0], [22.0, 0.0, 11.5], [0.0, 0.0, 11.5]],
        ]);
        let nav = Nav::build_linked_geom(&[f1_left, f1_right, f2], &[stair], Some(&floor_slab));
        let start = [17.0, 0.0, 8.3];
        let goal = [3.0, 0.0, 8.3];
        let s = nav.search_avoiding_portal(nav.locate(start).unwrap(), start, &[], 0.0, 0.0, Some(goal[1]), None);
        let (_, end) = nav.cost(&s, nav.locate(goal).unwrap(), goal).expect("air-bridge path on 1 floor");
        let raw = nav.path_raw(&s, end, goal);
        let (path, _) = nav.optimize_path(&raw, Some(&floor_slab), None);
        assert!(path.pts.iter().all(|q| q[1] < 2.5), "path must stay on 1 floor: {:?}", path.pts);
        let dump = SceneDump {
            name: "synthetic_broken_1f_air_bridge".into(),
            tile_id: None, incident_kind: None, ts_ms: 0,
            player: start, matrix: [0.0; 16], phase: "Эвакуация".into(),
            nav: nav.export_snap(), collision: Some(floor_slab.export_snap()), view: None, visual: None,
            route_pts: path.pts, route_jumps: path.jumps, stop: Some(goal),
            trace_samples: vec![], dynamic_obstacles: vec![], interactive_barriers: vec![],
        };
        let sc = LoadedScene { name: dump.name.clone(), nav, geom: Some(floor_slab), dump };
        let res = simulate(&sc, TuneParams::default(), PhysicsModel::default(), 8.0);
        assert!(res.reached, "must fly straight across broken 1st floor via air-bridge: {res:?}");
        assert_eq!(res.counters.wall_hits, 0);
        assert!(res.max_cam_accel <= 75.0, "bounded cam accel: {}", res.max_cam_accel);
    }

    #[test]
    fn sim_e2e_crouch_slides_under_low_lintel_corridor() {
        let floor = grid_room(-2.0, 0.0, 4, 16, 0.0);
        // Low lintel ceiling at y=1.35 across z=5..9: requires CrouchSlide to pass smoothly without wall_hits.
        let lintel = Geometry::from_tris(vec![
            [[-2.0, 1.35, 5.0], [2.0, 1.35, 5.0], [2.0, 1.35, 9.0]],
            [[-2.0, 1.35, 5.0], [2.0, 1.35, 9.0], [-2.0, 1.35, 9.0]],
        ]);
        let nav = Nav::build_linked_geom(&[floor], &[], Some(&lintel));
        let start = [0.0, 0.0, 1.0];
        let goal = [0.0, 0.0, 14.5];
        let dump = SceneDump {
            name: "synthetic_low_lintel".into(),
            tile_id: None, incident_kind: None, ts_ms: 0,
            player: start, matrix: [0.0; 16], phase: "Эвакуация".into(),
            nav: nav.export_snap(), collision: Some(lintel.export_snap()), view: None, visual: None,
            route_pts: vec![start, goal], route_jumps: vec![false], stop: Some(goal),
            trace_samples: vec![], dynamic_obstacles: vec![], interactive_barriers: vec![],
        };
        let sc = LoadedScene { name: dump.name.clone(), nav, geom: Some(lintel), dump };
        let res = simulate(&sc, TuneParams::default(), PhysicsModel::default(), 8.0);
        assert!(res.reached, "must slide under low lintel and reach goal: {res:?}");
        assert_eq!(res.counters.wall_hits, 0, "low lintel slide must have zero wall hits: {res:?}");
    }

    #[test]
    fn decision_frame_candidates_and_phase_are_consistent_across_sim() {
        let floor = grid_room(-2.0, 0.0, 4, 24, 0.0);
        let geom = Geometry::from_tris(vec![
            [[-2.0, 0.0, 0.0], [-2.0, 0.0, 24.0], [-2.0, 4.0, 24.0]],
            [[2.0, 0.0, 0.0], [2.0, 0.0, 24.0], [2.0, 4.0, 24.0]],
            [[-2.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 0.0, 24.0]],
            [[-2.0, 0.0, 0.0], [2.0, 0.0, 24.0], [-2.0, 0.0, 24.0]],
        ]);
        let nav = Nav::build_linked_geom(&[floor], &[], Some(&geom));
        let route_pts = vec![[0.0, 0.0, 1.0], [0.0, 0.0, 22.0]];
        let route_jumps = vec![false];
        let stop = [0.0, 0.0, 22.0];
        let mut eng = WalkEngine::new();
        let tp = TuneParams::default();
        let phys = PhysicsModel::default();
        let mut pos = [0.0, 0.0, 1.0];
        let mut vel = [0.0, 0.0, 0.0];
        let mut grounded = true;
        let mut saw_non_grounded = false;
        let mut saw_arc_probes = false;

        for step in 0..80u64 {
            let now_ms = step * 20;
            let out = eng.tick(&TickInput {
                now_ms,
                player: pos,
                vel,
                cam_forward: [0.0, 1.0],
                grounded,
                nav: Some(&nav),
                geom: Some(&geom),
                clearance: None,
                dynamic_obstacles: &[],
                interactive_barriers: &[],
                route_pts: &route_pts,
                route_jumps: &route_jumps,
                stop,
                extracting: true,
                parkour_on: true,
                sprint_on: true,
                aiming: false,
                hold_progress: false,
                aligned_override: Some(true),
                vitals: None,
                combat_hint: Default::default(),
                tp,
            });

            assert!(
                matches!(out.maneuver_phase, "Grounded" | "Launching" | "Airborne" | "Recovery"),
                "tick {step}: invalid maneuver_phase {:?}",
                out.maneuver_phase
            );
            assert!(!out.candidates.is_empty(), "tick {step}: candidates must be non-empty");
            let chosen_cnt = out.candidates.iter().filter(|c| c.chosen).count();
            assert_eq!(
                chosen_cnt, 1,
                "tick {step}: expected exactly 1 chosen candidate, got {chosen_cnt} ({:?})",
                out.candidates
            );
            for c in &out.candidates {
                if !c.feasible {
                    assert!(
                        !c.reject_reason.is_empty(),
                        "tick {step}: rejected candidate {:?} must have non-empty reject_reason",
                        c.name
                    );
                }
            }
            if out.maneuver_phase != "Grounded" {
                saw_non_grounded = true;
            }
            if out.arc_probes.iter().any(|p| p.kind == "bj")
                && out.arc_probes.iter().any(|p| p.kind == "roll")
                && out.arc_probes.iter().any(|p| p.kind == "ceiling")
            {
                saw_arc_probes = true;
            }
            if out.arrived {
                break;
            }

            // Minimal physics step to drive Grounded -> Launching -> Airborne -> Grounded transitions.
            if out.do_bj {
                let pitch = out.look_dir[1].clamp(-0.4, 0.8).asin();
                vel = phys.bj_launch([0.0, 1.0], pitch);
                grounded = false;
            } else if out.do_ground_roll {
                vel = [0.0, 0.0, phys.sprint_speed * 1.4];
            } else if grounded {
                vel = [0.0, 0.0, phys.sprint_speed];
            } else {
                vel[1] -= phys.gravity * 0.02;
            }
            pos[0] += vel[0] * 0.02;
            pos[1] += vel[1] * 0.02;
            pos[2] += vel[2] * 0.02;
            if pos[1] <= 0.0 {
                pos[1] = 0.0;
                vel[1] = 0.0;
                grounded = true;
            }
        }

        assert!(saw_non_grounded, "expected simulation to exercise non-Grounded maneuver_phase");
        assert!(saw_arc_probes, "expected simulation to emit ceiling/bj/roll arc_probes");
    }

    #[test]
    fn counterfactual_rollout_is_deterministic_and_aligns_with_replay_session() {
        use crate::dev_proto::TraceSample;
        use crate::replay::{ReplaySession, ReplayStore};
        use crate::rollout::run_counterfactual_rollout;

        let floor = grid_room(-2.0, 0.0, 4, 24, 0.0);
        let geom = Geometry::from_tris(vec![
            [[-2.0, 0.0, 0.0], [-2.0, 0.0, 24.0], [-2.0, 4.0, 24.0]],
            [[2.0, 0.0, 0.0], [2.0, 0.0, 24.0], [2.0, 4.0, 24.0]],
        ]);
        let nav = Nav::build_linked_geom(&[floor], &[], Some(&geom));
        let start = [0.0, 0.0, 1.0];
        let goal = [0.0, 0.0, 20.0];
        let mut trace_samples = Vec::new();
        for i in 0..10u64 {
            trace_samples.push(TraceSample {
                ts_ms: 1000 + i * 100,
                t_s: i as f32 * 0.1,
                player: [0.0, 0.0, 1.0 + i as f32 * 0.5],
                speed: 5.0,
                grounded: true,
                has_route: true,
                stuck: false,
                backtracking: false,
                close_block: false,
                aiming: false,
                bj_clear: 12.0,
                roll_clear: 12.0,
                stop_dist: 19.0 - i as f32 * 0.5,
                keys: [true, false, false, false, true],
                action: "sprint".into(),
                phase: "Эвакуация".into(),
                bj_reject: String::new(),
                aim_reject: String::new(),
                tile_id: "corridor_01".into(),
                goal_angle_deg: 0.0,
                leg_idx: 0,
                ceil_ok: true,
                arc_ok: true,
                route_mode: "static".into(),
                route_gen: 1,
                cam_vel: 0.0,
                cam_accel: 0.0,
                dyn_obs_near: 0,
            });
        }
        let dump = SceneDump {
            name: "synthetic_rollout_corridor".into(),
            tile_id: Some("corridor_01".into()),
            incident_kind: None,
            ts_ms: 1000,
            player: start,
            matrix: [0.0; 16],
            phase: "Эвакуация".into(),
            nav: nav.export_snap(),
            collision: Some(geom.export_snap()),
            view: None,
            visual: None,
            route_pts: vec![start, goal],
            route_jumps: vec![false],
            stop: Some(goal),
            trace_samples,
            dynamic_obstacles: vec![],
            interactive_barriers: vec![],
        };

        let tmp = std::env::temp_dir().join(format!(
            "wf_sim_rollout_test_{}.wfscene",
            std::process::id()
        ));
        dump.save(&tmp).expect("save synthetic wfscene");
        let loaded = ReplayStore::load(&tmp).expect("load synthetic wfscene");
        let _ = std::fs::remove_file(&tmp);

        let r1 = run_counterfactual_rollout(&loaded, 0, 8.0).expect("rollout #1");
        let r2 = run_counterfactual_rollout(&loaded, 0, 8.0).expect("rollout #2");

        assert!(r1.reached, "rollout must reach corridor goal");
        assert!(!r1.frames.is_empty());
        assert_eq!(r1.frames.len(), r2.frames.len(), "deterministic frame count");
        assert_eq!(
            r1.frames.last().unwrap().player,
            r2.frames.last().unwrap().player,
            "deterministic final position"
        );
        let actions1: Vec<&str> = r1.frames.iter().map(|f| f.action.as_str()).collect();
        let actions2: Vec<&str> = r2.frames.iter().map(|f| f.action.as_str()).collect();
        assert_eq!(actions1, actions2, "deterministic actions");

        // Проверяем выравнивание тиков в ReplaySession::rollout_frame_at_cursor().
        let mut session = ReplaySession::new(loaded);
        session.rollout = Some(r1);
        session.seek_frame(0);
        assert_eq!(session.rollout_frame_at_cursor().unwrap().t_ms, 0);
        session.seek_frame(3); // t_ms = 300 ms -> rollout tick 15 (300 ms)
        assert_eq!(session.rollout_frame_at_cursor().unwrap().t_ms, 300);
        session.seek_frame(5); // t_ms = 500 ms -> rollout tick 25 (500 ms)
        assert_eq!(session.rollout_frame_at_cursor().unwrap().t_ms, 500);
    }

    #[test]
    fn mission_benchmark_rollout_and_optimization_gate() {
        let (ok, notes) = rollout::check_optimization_gate(0, 60.0, true, 1.0);
        assert!(ok && notes.is_empty());
        let (ok_clip, notes_clip) = rollout::check_optimization_gate(2, 60.0, true, 1.0);
        assert!(!ok_clip && notes_clip.iter().any(|n| n.contains("wall_clips")));
        let (ok_cam, notes_cam) = rollout::check_optimization_gate(0, 92.0, true, 1.0);
        assert!(!ok_cam && notes_cam.iter().any(|n| n.contains("cam_accel_max")));

        // Синтетический двухфазный Run Replay: Start (z=1) -> Capture (z=14) -> Extraction (z=26)
        let nav = Nav::build(&[crate::nav::RawMesh {
            verts: vec![
                [-4.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 0.0, 30.0], [-4.0, 0.0, 30.0],
            ],
            edges: vec![
                [0, 1, 0, 0xFFFF], [1, 2, 0, 0xFFFF], [2, 0, 0, 1],
                [2, 3, 1, 0xFFFF], [3, 0, 1, 0xFFFF],
            ],
        }]);
        let world = SceneDump {
            name: "two_phase".into(),
            tile_id: Some("tile_main".into()),
            incident_kind: None,
            ts_ms: 5000,
            player: [0.0, 0.0, 1.0],
            matrix: [0.0; 16],
            phase: "Захват: цель".into(),
            nav: nav.export_snap(),
            collision: None,
            view: None,
            visual: None,
            route_pts: vec![[0.0, 0.0, 1.0], [0.0, 0.0, 14.0]],
            route_jumps: vec![false],
            stop: Some([0.0, 0.0, 14.0]),
            trace_samples: vec![],
            dynamic_obstacles: vec![],
            interactive_barriers: vec![],
        };
        let mut frames = Vec::new();
        for i in 0..8u32 {
            frames.push(replay::DecisionFrame {
                idx: i, t_ms: 200 + i * 200, ts_ms: 5000 + i as u64 * 200, route_version: 0,
                player: [0.0, 0.0, 1.0 + i as f32 * 1.6], phase: "Захват: цель".into(), tile_id: "t_cap".into(),
                ..Default::default()
            });
        }
        for i in 0..4u32 {
            frames.push(replay::DecisionFrame {
                idx: 8 + i, t_ms: 1800 + i * 1500, ts_ms: 6800 + i as u64 * 1500, route_version: 0,
                player: [0.0, 0.0, 14.0], phase: "Захват: захватить [X]".into(), action: "Захват [X]".into(), tile_id: "t_cap".into(),
                ..Default::default()
            });
        }
        for i in 0..8u32 {
            frames.push(replay::DecisionFrame {
                idx: 12 + i, t_ms: 7800 + i * 200, ts_ms: 12800 + i as u64 * 200, route_version: 1,
                player: [0.0, 0.0, 14.0 + i as f32 * 1.7], phase: "Захват: эвакуация".into(), tile_id: "t_ext".into(),
                ..Default::default()
            });
        }
        let loaded = replay::LoadedReplay {
            meta: replay::ReplayMeta { id: "synth_ukko".into(), duration_s: 9.2, finalized: true, ..Default::default() },
            path: PathBuf::new(),
            is_legacy_scene: false,
            worlds: vec![world],
            routes: vec![
                replay::RouteSnapshot { version: 0, pts: vec![[0.0, 0.0, 1.0], [0.0, 0.0, 14.0]], jumps: vec![false], stop: Some([0.0, 0.0, 14.0]), ..Default::default() },
                replay::RouteSnapshot { version: 1, pts: vec![[0.0, 0.0, 14.0], [0.0, 0.0, 26.0]], jumps: vec![false], stop: Some([0.0, 0.0, 26.0]), ..Default::default() },
            ],
            frames,
            events: vec![],
        };
        let r_replan = rollout::run_mission_benchmark_rollout(&loaded, rollout::RoutePlanMode::ReplanCurrent, TuneParams::default(), PhysicsModel::default()).unwrap();
        let r_rec = rollout::run_mission_benchmark_rollout(&loaded, rollout::RoutePlanMode::Recorded, TuneParams::default(), PhysicsModel::default()).unwrap();
        assert_eq!(r_replan.planned_routes.len(), 2);
        assert_eq!(r_rec.planned_routes.len(), 2);
        assert_eq!(r_replan.start_t_ms, 200, "start_t_ms must match replay frame 0");
        assert!(r_replan.overhead_s >= 4.0);
        assert!(r_replan.reached && r_rec.reached);
        assert!(r_replan.gate_passed);
    }
}

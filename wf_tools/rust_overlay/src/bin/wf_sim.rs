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
#[path = "../walk_core.rs"]
mod walk_core;

use dev_proto::{TuneParams, WalkCounters};
use geometry::Geometry;
use nav::Nav;
use rayon::prelude::*;
use scene::SceneDump;
use std::path::{Path, PathBuf};
use walk_core::{right_xz, CameraArbiter, TickInput, WalkEngine};

/// Параметры 3D-физики Warframe (калибруются по реальным `trace_samples` из дампов).
#[derive(Clone, Copy, Debug)]
struct PhysicsParams {
    sprint_speed: f32,
    walk_speed: f32,
    bj_speed_xz: f32,
    bj_speed_y: f32,
    air_roll_boost: f32,
    ground_roll_speed: f32,
    double_jump_y: f32,
    jump_y: f32,
    gravity: f32,
    ground_accel: f32,
    air_drag: f32,
    radius: f32,
}

impl Default for PhysicsParams {
    fn default() -> Self {
        Self {
            sprint_speed: 7.5,
            walk_speed: 5.2,
            bj_speed_xz: 17.5,
            bj_speed_y: 7.4,
            air_roll_boost: 7.2,
            ground_roll_speed: 13.0,
            double_jump_y: 7.2,
            jump_y: 6.4,
            gravity: 19.6,
            ground_accel: 28.0,
            air_drag: 0.45,
            radius: 0.42,
        }
    }
}

#[derive(Clone, Debug)]
struct SimResult {
    reached: bool,
    duration_s: f32,
    distance_m: f32,
    avg_speed: f32,
    stuck_s: f32,
    max_cam_accel: f32,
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
        let dump = SceneDump::load(path)?;
        let nav = Nav::from_snap(dump.nav.clone());
        let geom = dump.collision.clone().map(Geometry::from_snap);
        Ok(Self { name: dump.name.clone(), nav, geom, dump })
    }
}

/// Скольжение горизонтального перемещения `(hdx, hdz)` вдоль нормалей PhysX (до 2 итераций).
fn slide_horizontal(g: &Geometry, pos: [f32; 3], mut hdx: f32, mut hdz: f32, vel: &mut [f32; 3], radius: f32) -> [f32; 2] {
    let (mut cx, mut cz) = (pos[0], pos[2]);
    for _ in 0..2 {
        let hlen = hdx.hypot(hdz);
        if hlen <= 1e-4 { break; }
        let probe_d = hlen + radius;
        let dx = hdx / hlen * probe_d;
        let dz = hdz / hlen * probe_d;
        let a = [cx, pos[1] + 1.0, cz];
        if let Some((hit_t, norm)) = g.raycast_normal(a, [a[0] + dx, a[1], a[2] + dz]) {
            let hit_dist = hit_t * probe_d;
            let allowed = (hit_dist - radius).max(0.0);
            cx += hdx / hlen * allowed;
            cz += hdz / hlen * allowed;
            let rem = (hlen - allowed).max(0.0);
            let nlen = norm[0].hypot(norm[2]);
            if nlen > 0.15 {
                let (nx, nz) = (norm[0] / nlen, norm[2] / nlen);
                // Если точка уже вплотную к стене (< radius), слегка выталкиваем наружу по нормали, чтобы не залипнуть.
                if hit_dist < radius {
                    let push = (radius - hit_dist).min(0.08);
                    cx += nx * push;
                    cz += nz * push;
                }
                let rdx = hdx / hlen * rem;
                let rdz = hdz / hlen * rem;
                let vn = vel[0] * nx + vel[2] * nz;
                if vn < 0.0 {
                    vel[0] = (vel[0] - nx * vn) * 0.88;
                    vel[2] = (vel[2] - nz * vn) * 0.88;
                }
                let dn = rdx * nx + rdz * nz;
                hdx = (rdx - nx * dn) * 0.92;
                hdz = (rdz - nz * dn) * 0.92;
            } else {
                vel[0] *= 0.25;
                vel[2] *= 0.25;
                break;
            }
        } else {
            cx += hdx;
            cz += hdz;
            break;
        }
    }
    [cx, cz]
}

fn simulate(sc: &LoadedScene, tp: TuneParams, phys: PhysicsParams, max_s: f32) -> SimResult {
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
    let dt = 0.02f32;
    let max_ticks = (max_s / dt) as u64;
    let mut dist = 0.0f32;
    let mut spd_sum = 0.0f32;
    let mut stuck_ticks = 0u64;
    let mut reached = false;
    let mut ticks_run = 0u64;
    let mut roll_timer = 0.0f32;
    let mut prev_yaw_vel = 0.0f32;
    let mut max_cam_accel = 0.0f32;

    for tick in 0..max_ticks {
        ticks_run = tick + 1;
        let now_ms = tick * 20;
        let cam_fwd = [yaw.sin(), yaw.cos()];
        let ground_y = sc.nav.ground(pos[0], pos[2], pos[1]);
        let grounded = walk_core::is_grounded(sc.geom.as_ref(), ground_y, pos, vel[1]);

        let inp = TickInput {
            now_ms,
            player: pos,
            vel,
            cam_forward: cam_fwd,
            grounded,
            nav: Some(&sc.nav),
            geom: sc.geom.as_ref(),
            dynamic_obstacles: &sc.dump.dynamic_obstacles,
            interactive_barriers: &sc.dump.interactive_barriers,
            route_pts: &sc.dump.route_pts,
            route_jumps: &sc.dump.route_jumps,
            stop,
            extracting: true,
            parkour_on: true,
            sprint_on: true,
            aiming: false,
            stuck: false,
            stuck_for_ms: 0,
            aligned_override: None,
            tp,
        };
        let out = eng.tick(&inp);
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

        let fwd = [yaw.sin(), yaw.cos()];
        let rgt = right_xz(fwd);
        let mut wish = [0.0f32, 0.0f32];
        if out.keys[0] { wish[0] += fwd[0]; wish[1] += fwd[1]; }
        if out.keys[2] { wish[0] -= fwd[0]; wish[1] -= fwd[1]; }
        if out.keys[3] { wish[0] += rgt[0]; wish[1] += rgt[1]; }
        if out.keys[1] { wish[0] -= rgt[0]; wish[1] -= rgt[1]; }
        let wlen = wish[0].hypot(wish[1]);
        if wlen > 1e-3 { wish = [wish[0] / wlen, wish[1] / wlen]; }

        if out.do_bj {
            let lxz = out.look_dir[0].hypot(out.look_dir[2]).max(1e-3);
            let h_spd = phys.bj_speed_xz * (1.0 - 0.55 * out.look_dir[1].max(0.0));
            vel[0] = (out.look_dir[0] / lxz) * h_spd;
            vel[2] = (out.look_dir[2] / lxz) * h_spd;
            vel[1] = phys.bj_speed_y + out.look_dir[1].max(0.0) * 6.0;
        } else if out.do_air_roll {
            vel[0] += fwd[0] * phys.air_roll_boost;
            vel[2] += fwd[1] * phys.air_roll_boost;
            vel[1] = vel[1].min(1.0);
        } else if out.do_double_jump {
            vel[1] = phys.double_jump_y;
            if wlen > 1e-3 {
                vel[0] = wish[0] * phys.sprint_speed * 1.15;
                vel[2] = wish[1] * phys.sprint_speed * 1.15;
            }
        } else if out.do_jump {
            vel[1] = phys.jump_y;
            if wlen > 1e-3 {
                vel[0] = wish[0] * phys.sprint_speed;
                vel[2] = wish[1] * phys.sprint_speed;
            }
        } else if out.do_ground_roll {
            roll_timer = 0.36;
            let dir = if wlen > 1e-3 { wish } else { fwd };
            vel[0] = dir[0] * phys.ground_roll_speed;
            vel[2] = dir[1] * phys.ground_roll_speed;
        } else if grounded {
            if roll_timer > 0.0 {
                roll_timer -= dt;
            } else {
                let target_spd = if out.keys[4] { phys.sprint_speed } else { phys.walk_speed };
                let tx = wish[0] * target_spd;
                let tz = wish[1] * target_spd;
                let blend = (phys.ground_accel * dt).min(1.0);
                vel[0] += (tx - vel[0]) * blend;
                vel[2] += (tz - vel[2]) * blend;
            }
        } else {
            let drag = (1.0 - phys.air_drag * dt).max(0.0);
            vel[0] *= drag;
            vel[2] *= drag;
            vel[0] += wish[0] * 3.5 * dt;
            vel[2] += wish[1] * 3.5 * dt;
        }

        if !grounded || vel[1] > 0.0 {
            vel[1] -= phys.gravity * dt;
        }

        let mut next = [pos[0] + vel[0] * dt, pos[1] + vel[1] * dt, pos[2] + vel[2] * dt];
        if let Some(g) = sc.geom.as_ref() {
            let [nx, nz] = slide_horizontal(g, pos, vel[0] * dt, vel[2] * dt, &mut vel, phys.radius);
            next[0] = nx;
            next[2] = nz;
            if vel[1] > 0.0 && g.blocked([pos[0], pos[1] + 1.4, pos[2]], [pos[0], next[1] + 1.75, pos[2]]) {
                next[1] = pos[1];
                vel[1] = 0.0;
            }
        }

        let mut landed = false;
        if let Some(gy) = sc.nav.ground(next[0], next[2], next[1]) {
            if next[1] <= gy + 0.05 && next[1] >= gy - 1.5 && vel[1] <= 0.0 {
                next[1] = gy;
                vel[1] = 0.0;
                landed = true;
            }
        }
        // Если игрок вне `Navigation Mesh` (например, в яме или на бортике), опора берётся по `Static World Collision`.
        if !landed && vel[1] <= 0.0 {
            if let Some(g) = sc.geom.as_ref() {
                let top_y = pos[1] + 0.6;
                let bot_y = next[1] - 0.15;
                if top_y > bot_y {
                    if let Some(t) = g.raycast([next[0], top_y, next[2]], [next[0], bot_y, next[2]]) {
                        next[1] = top_y + (bot_y - top_y) * t;
                        vel[1] = 0.0;
                    }
                }
            }
        }

        let step_d = (next[0] - pos[0]).hypot(next[2] - pos[2]);
        dist += step_d;
        let cur_spd = step_d / dt;
        spd_sum += cur_spd;
        if cur_spd < 1.0 { stuck_ticks += 1; }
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
            if args.len() < 2 { eprintln!("usage: wf-sim run <scene>"); std::process::exit(1); }
            let sc = LoadedScene::load(&PathBuf::from(&args[1])).unwrap_or_else(|e| { eprintln!("Ошибка: {e}"); std::process::exit(1); });
            let tp = TuneParams::default();
            let res = simulate(&sc, tp, PhysicsParams::default(), 120.0);
            println!(
                "Сцена '{}' ({} точек): reached={} time={:.2}с dist={:.1}м avg={:.2}м/с stuck={:.2}с | BJ={} AirRoll={} Roll={} Jump={} wh={}",
                sc.name, sc.dump.route_pts.len(), res.reached, res.duration_s, res.distance_m, res.avg_speed, res.stuck_s,
                res.counters.bullet_jumps, res.counters.air_rolls, res.counters.ground_rolls, res.counters.jumps, res.counters.wall_hits
            );
        }
        "calibrate" => {
            if args.len() < 2 { eprintln!("usage: wf-sim calibrate <scene>"); std::process::exit(1); }
            let sc = LoadedScene::load(&PathBuf::from(&args[1])).unwrap_or_else(|e| { eprintln!("Ошибка: {e}"); std::process::exit(1); });
            let real_n = sc.dump.trace_samples.len();
            let real_avg = if real_n > 0 {
                sc.dump.trace_samples.iter().map(|s| s.speed).sum::<f32>() / real_n as f32
            } else { 0.0 };
            let sim = simulate(&sc, TuneParams::default(), PhysicsParams::default(), 120.0);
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
                    let r = simulate(sc, tp, PhysicsParams::default(), 120.0);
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
                let sim = simulate(&sc, TuneParams::default(), PhysicsParams::default(), 40.0);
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
            let phys = PhysicsParams::default();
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
                            "  [{}] ({tag}) {:28} tile={:<16} kind={:<10} reached={} t={:5.2}с avg={:4.1}м/с stuck={:4.2}с wh={} cam_a={:.0}",
                            if ok { "PASS" } else { "FAIL" },
                            name,
                            tid.as_deref().unwrap_or("-"),
                            kind.as_deref().unwrap_or("-"),
                            r.reached, r.duration_s, r.avg_speed, r.stuck_s, r.counters.wall_hits, r.max_cam_accel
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
        let mut emap = std::collections::HashMap::<(u16, u16), Vec<u16>>::new();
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
        let mut path = nav.path(&search, end_n, goal);
        nav.smooth_geom(&mut path, Some(&geom));
        nav.simplify_with_clearance(&mut path, Some(&geom), None, 5.5);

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
            route_pts: path.pts,
            route_jumps: path.jumps,
            stop: Some(goal),
            trace_samples: vec![],
            dynamic_obstacles: vec![DynamicObstacle {
                lo: [-1.8, 0.0, 6.8],
                hi: [1.8, 1.2, 7.2],
                kind: DynamicObstacleKind::PopUpBarrier,
            }],
            interactive_barriers: vec![],
        };
        let sc = LoadedScene { name: dump.name.clone(), nav, geom: Some(geom), dump };
        let res = simulate(&sc, TuneParams::default(), PhysicsParams::default(), 15.0);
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
            route_pts: path.pts,
            route_jumps: path.jumps,
            stop: Some(goal),
            trace_samples: vec![],
            dynamic_obstacles: vec![],
            interactive_barriers: vec![],
        };
        let sc = LoadedScene { name: dump.name.clone(), nav, geom: None, dump };
        let res = simulate(&sc, TuneParams::default(), PhysicsParams::default(), 8.0);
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
            route_pts: vec![[4.0, 3.0, 3.0], [4.0, 3.0, 10.0]],
            route_jumps: vec![false],
            stop: Some([4.0, 3.0, 10.0]),
            trace_samples: vec![],
            dynamic_obstacles: vec![],
            interactive_barriers: vec![],
        };
        let sc_pit = LoadedScene { name: pit_dump.name.clone(), nav: floor_nav, geom: Some(pit_floor), dump: pit_dump };
        let res_pit = simulate(&sc_pit, TuneParams::default(), PhysicsParams::default(), 10.0);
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
        let mut p2 = nav.path(&s2, e2, exit2);
        nav.smooth_geom(&mut p2, None);
        let dump2 = SceneDump {
            name: "synthetic_two_floor_same".into(),
            tile_id: None, incident_kind: None, ts_ms: 0,
            player: start2, matrix: [0.0; 16], phase: "Эвакуация".into(),
            nav: nav.export_snap(), collision: None, view: None,
            route_pts: p2.pts, route_jumps: p2.jumps, stop: Some(exit2),
            trace_samples: vec![], dynamic_obstacles: vec![], interactive_barriers: vec![],
        };
        let sc2 = LoadedScene { name: dump2.name.clone(), nav: Nav::from_snap(dump2.nav.clone()), geom: None, dump: dump2 };
        let res2 = simulate(&sc2, TuneParams::default(), PhysicsParams::default(), 8.0);
        assert!(res2.reached, "same-floor 2F exit must complete cleanly: {res2:?}");
        assert_eq!(res2.counters.wall_hits, 0);
        assert!(res2.max_cam_accel <= 75.0, "bounded cam accel: {}", res2.max_cam_accel);

        // 2. Выходной Tile Portal на 1 floor: бот спрыгивает напрямую и быстро достигает цели.
        let start_l = [3.0, 5.0, 3.5];
        let exit1 = [3.0, 0.0, 8.5];
        let s1 = nav.search_avoiding_portal(nav.locate(start_l).unwrap(), start_l, &[], 0.0, 0.0, Some(exit1[1]), None);
        let (_, e1) = nav.cost(&s1, nav.locate(exit1).unwrap(), exit1).unwrap();
        let mut p1 = nav.path(&s1, e1, exit1);
        nav.smooth_geom(&mut p1, None);
        let dump1 = SceneDump {
            name: "synthetic_two_floor_drop".into(),
            tile_id: None, incident_kind: None, ts_ms: 0,
            player: start_l, matrix: [0.0; 16], phase: "Эвакуация".into(),
            nav: nav.export_snap(), collision: None, view: None,
            route_pts: p1.pts, route_jumps: p1.jumps, stop: Some(exit1),
            trace_samples: vec![], dynamic_obstacles: vec![], interactive_barriers: vec![],
        };
        let sc1 = LoadedScene { name: dump1.name.clone(), nav: Nav::from_snap(dump1.nav.clone()), geom: None, dump: dump1 };
        let res1 = simulate(&sc1, TuneParams::default(), PhysicsParams::default(), 8.0);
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
        let mut path = nav.path(&s, end, goal);
        nav.smooth_geom(&mut path, Some(&floor_slab));
        assert!(path.pts.iter().all(|q| q[1] < 2.5), "path must stay on 1 floor: {:?}", path.pts);
        let dump = SceneDump {
            name: "synthetic_broken_1f_air_bridge".into(),
            tile_id: None, incident_kind: None, ts_ms: 0,
            player: start, matrix: [0.0; 16], phase: "Эвакуация".into(),
            nav: nav.export_snap(), collision: Some(floor_slab.export_snap()), view: None,
            route_pts: path.pts, route_jumps: path.jumps, stop: Some(goal),
            trace_samples: vec![], dynamic_obstacles: vec![], interactive_barriers: vec![],
        };
        let sc = LoadedScene { name: dump.name.clone(), nav, geom: Some(floor_slab), dump };
        let res = simulate(&sc, TuneParams::default(), PhysicsParams::default(), 8.0);
        assert!(res.reached, "must fly straight across broken 1st floor via air-bridge: {res:?}");
        assert_eq!(res.counters.wall_hits, 0);
        assert!(res.max_cam_accel <= 75.0, "bounded cam accel: {}", res.max_cam_accel);
    }
}

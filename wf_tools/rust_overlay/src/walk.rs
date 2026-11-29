//! Тонкий адаптер автохода (50 Гц): связывает `router::ROUTE`, чистое ядро `walk_core::WalkEngine`
//! и единый 250 Гц арбитр ввода/камеры `input_arbiter`.
//!
//! Без `LockedLeg`, без локального `CameraArbiter`, без `SendInput` и без блокирующих `thread::sleep`.

use crate::dev_proto::{TuneParams, WalkCounters};
use crate::input_arbiter::{ActionPulse, NavIntent};
use crate::router::RouteInvalidation;
use crate::walk_core::{
    d3, dxz, is_grounded_with_dynamic, InteractiveBarrier, InteractiveBarrierKind, TickInput,
    WalkEngine,
};
use crate::Shared;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub struct Walk {
    pub on: bool,
    pub key: u32,
    pub sprint: bool,
    pub parkour: bool,
}
pub static WALK: Mutex<Walk> = Mutex::new(Walk { on: false, key: 0x75, sprint: true, parkour: true }); // F6
pub static STATUS: Mutex<String> = Mutex::new(String::new());
pub static VISITED: Mutex<Vec<[f32; 3]>> = Mutex::new(Vec::new());
pub const VISITED_R: f32 = 1.0;

static TUNE: RwLock<Option<TuneParams>> = RwLock::new(None);
pub fn tune() -> TuneParams { TUNE.read().unwrap().unwrap_or_default() }
pub fn set_tune(params: TuneParams) { *TUNE.write().unwrap() = Some(params); }
pub fn reset_tune() { *TUNE.write().unwrap() = None; }

#[derive(Clone, Debug, Default)]
pub struct Telemetry {
    pub action: String,
    pub backtracking: bool,
    pub deadend_attempts: u8,
    pub speed: f32,
    pub vy: f32,
    pub grounded: bool,
    pub bj_clear: f32,
    pub roll_clear: f32,
    pub ceil_ok: bool,
    pub arc_ok: bool,
    pub ceil_above: bool,
    pub wall_ahead_air: bool,
    pub close_block: bool,
    pub aligned: bool,
    pub aiming: bool,
    pub stop_dist: f32,
    pub stop_dy: f32,
    pub stuck_ms: u64,
    pub keys: [bool; 5],
    pub goal: Option<[f32; 3]>,
    pub straight_dir: Option<[f32; 2]>,
    pub counters: WalkCounters,
    pub bj_reject: String,
    pub aim_reject: String,
    pub tile_id: String,
    pub goal_angle_deg: f32,
    pub leg_idx: usize,
    pub cam_vel: f32,
    pub cam_accel: f32,
    pub cam_state: (f32, f32, bool, bool),
    pub ballistic: wf_nav::physics::PhysicsModel,
    pub dyn_obs_near: usize,
}

pub static TELEMETRY: RwLock<Option<Telemetry>> = RwLock::new(None);

/// Откалиброванная модель физики текущего фрейма: грузится из профиля при первом обращении,
/// обновляется после каждого прогона бота (`hf_record::stop`).
pub static PHYSICS: std::sync::LazyLock<RwLock<wf_nav::physics::PhysicsModel>> = std::sync::LazyLock::new(|| {
    let loadout = format!("{:?}", crate::aim::AIM.lock().unwrap().loadout);
    RwLock::new(crate::recording::load_profile(&crate::recording::profile_key(&loadout)))
});

pub fn telemetry() -> Telemetry { TELEMETRY.read().unwrap().clone().unwrap_or_default() }

pub fn avoid_radius() -> f32 { tune().avoid_radius }
pub fn avoid_penalty() -> f32 { tune().avoid_penalty }

#[derive(Clone, Copy)]
struct BlockedZone {
    pos: [f32; 3],
    radius: f32,
    penalty: f32,
    until: Instant,
}

const BLOCKED_DEDUP_R: f32 = 2.0;
const BLOCKED_MAX: usize = 24;
static BLOCKED_ZONES: Mutex<Vec<BlockedZone>> = Mutex::new(Vec::new());
static BLOCKED_GEN: AtomicU64 = AtomicU64::new(0);

pub fn active_blocked_zones() -> Vec<([f32; 3], f32)> {
    let now = Instant::now();
    let mut z = BLOCKED_ZONES.lock().unwrap();
    z.retain(|b| b.until > now);
    z.iter().map(|b| (b.pos, b.radius)).collect()
}

pub fn active_blocked_penalty() -> f32 {
    let now = Instant::now();
    let mut z = BLOCKED_ZONES.lock().unwrap();
    z.retain(|b| b.until > now);
    z.iter().map(|b| b.penalty).fold(avoid_penalty(), f32::max)
}

pub fn active_blocked_positions() -> Vec<[f32; 3]> {
    active_blocked_zones().into_iter().map(|(p, _)| p).collect()
}

/// Проецирует мировой горизонтальный вектор `dir_xz` в клавиши `[W, A, S, D, sprint]` относительно камеры.
fn keys_toward(dir_xz: [f32; 2], cam_forward: [f32; 2], sprint: bool) -> [bool; 5] {
    let cam_r = crate::walk_core::right_xz(cam_forward);
    let [w, a, s_, d] = crate::walk_core::keys_for([
        dir_xz[0] * cam_r[0] + dir_xz[1] * cam_r[1],
        dir_xz[0] * cam_forward[0] + dir_xz[1] * cam_forward[1],
    ]);
    [w, a, s_, d, sprint]
}

pub fn blocked_gen() -> u64 { BLOCKED_GEN.load(Ordering::Relaxed) }

pub fn clear_blocked_zones() {
    BLOCKED_ZONES.lock().unwrap().clear();
    BLOCKED_GEN.fetch_add(1, Ordering::Relaxed);
    crate::router::notify_dirty();
}

fn record_blocked_zone(pos: [f32; 3], radius: f32, penalty: f32, ttl: Duration, inv: RouteInvalidation) {
    let now = Instant::now();
    let until = now + ttl;
    let mut z = BLOCKED_ZONES.lock().unwrap();
    z.retain(|b| b.until > now);
    if let Some(existing) = z.iter_mut().find(|b| d3(b.pos, pos) < BLOCKED_DEDUP_R) {
        existing.pos = pos;
        existing.radius = (existing.radius.max(radius) + 1.1).min(4.8);
        existing.penalty = (existing.penalty.max(penalty) * 2.2).min(600.0);
        existing.until = existing.until.max(until);
    } else {
        z.push(BlockedZone { pos, radius, penalty, until });
        if z.len() > BLOCKED_MAX {
            z.remove(0);
        }
    }
    BLOCKED_GEN.fetch_add(1, Ordering::Relaxed);
    crate::router::request_invalidation(inv);
}

const ARRIVE: f32 = 2.2;
const ARRIVE_DY: f32 = 3.0;
const STUCK_WINDOW: Duration = Duration::from_millis(420);
const STUCK_MOVE: f32 = 0.32;

#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(key: i32) -> i16;
}

pub fn release_all() {
    crate::input_arbiter::publish_nav(NavIntent::default());
    crate::input_arbiter::release_all_hardware();
}

pub fn active() -> bool { WALK.lock().unwrap().on }

fn visit(p: [f32; 3]) {
    let mut v = VISITED.lock().unwrap();
    if !v.iter().any(|q| dxz(*q, p) < VISITED_R) {
        v.push(p);
        crate::router::notify_dirty();
    }
}

fn collect_barriers(snap: &crate::Snapshot, player: [f32; 3]) -> Vec<InteractiveBarrier> {
    let mut out_b = Vec::new();
    for o in snap.objects.iter().chain(snap.catalog.iter()) {
        if dxz(o.pos, player) > 16.0 || (o.pos[1] - player[1]).abs() > 3.5 {
            continue;
        }
        let k = o.kind.as_str();
        if k.contains("Hatch") || k.contains("Grate") || k.contains("Vent") {
            out_b.push(InteractiveBarrier { pos: o.pos, kind: InteractiveBarrierKind::DestructibleGrate });
        } else if (k.contains("PanicButton") || k.contains("Console") || k.contains("Elevator"))
            && !k.contains("PressurePlate") && !k.contains("FloorSwitch")
        {
            out_b.push(InteractiveBarrier { pos: o.pos, kind: InteractiveBarrierKind::ConsoleX });
        } else {
            let low = k.to_ascii_lowercase();
            let is_hazard = (low.contains("updraft") || low.contains("waterfall") || low.contains("waterjet")
                || low.contains("geyser") || low.contains("airstream") || low.contains("windtunnel")
                || low.contains("windvolume") || low.contains("pushvolume") || low.contains("forcevolume")
                || low.contains("bouncepad") || low.contains("jumppad") || low.contains("icefloor")
                || low.contains("cryofloor") || low.contains("conveyor") || low.contains("lasertrap")
                || low.contains("orokinlaser") || (low.contains("fan") && !low.contains("infant")))
                && !low.contains("pickup") && !low.contains("marker") && !low.contains("crate") && !low.contains("deco");
            if is_hazard {
                out_b.push(InteractiveBarrier { pos: o.pos, kind: InteractiveBarrierKind::ForceHazard });
            }
        }
    }
    out_b
}

fn nearest_elevator_console(barriers: &[InteractiveBarrier], player: [f32; 3]) -> Option<(f32, [f32; 3])> {
    barriers.iter()
        .filter(|b| b.kind == InteractiveBarrierKind::ConsoleX && (b.pos[1] - player[1]).abs() < 3.0)
        .filter_map(|b| {
            let d = dxz(player, b.pos);
            (d < 8.5).then_some((d, b.pos))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
}

fn should_melee_at_stop(
    label: Option<&str>,
    has_enemy_near_stop: bool,
    ranged_autofire: bool,
    close_melee: bool,
    melee_allowed: bool,
) -> bool {
    if !melee_allowed {
        return false;
    }
    let is_capture = label == Some("Захват: цель");
    let is_exterminate = label.is_some_and(|s| s.starts_with("Зачистка:") && !s.contains("эвакуация"));
    (is_capture || (is_exterminate && has_enemy_near_stop)) && (!ranged_autofire || close_melee)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VoidSlingPhase {
    Idle,
    Entering { since: Instant, slings_left: u8 },
    Slinging { since: Instant, slings_left: u8, chained: bool },
    Exiting { since: Instant, last_press: Instant, retries: u8 },
}

pub fn start(shared: Arc<RwLock<Shared>>) {
    std::thread::spawn(move || {
        let boot = Instant::now();
        let (mut last_key, mut was_down, mut was_on) = (0, false, false);
        let mut engine = WalkEngine::new();
        let mpc_worker = crate::mpc::MpcWorker::spawn();
        let mut last_route_gen = 0u64;
        let mut prev_live_pos = None::<([f32; 3], Instant)>;
        let mut trail: VecDeque<(Instant, [f32; 3])> = VecDeque::new();
        let (mut stuck_since, mut last_label, mut target) = (None::<Instant>, None::<&'static str>, None::<[f32; 3]>);
        let mut stuck_origin: Option<[f32; 3]> = None;
        let (mut prog_anchor, mut last_progress_at) = (None::<[f32; 3]>, Instant::now());
        let mut deadlock_anchor: Option<([f32; 3], f32, Instant)> = None;
        let mut door_grace_anchor: Option<([f32; 3], Instant)> = None;
        let mut last_buff_at: Option<Instant> = None;
        let mut last_sling_at: Option<Instant> = None;
        let mut last_transference_fix_at: Option<Instant> = None;
        let mut sling_phase = VoidSlingPhase::Idle;
        let mut hard_stop_since: Option<Instant> = None;
        let (mut capture_wait_since, mut last_interact_at, mut last_revive_at) =
            (None::<Instant>, None::<Instant>, None::<Instant>);
        let mut no_route_still = None::<(Instant, [f32; 3])>;
        let mut elevator_ride = None::<(f32, Instant)>;
        let mut last_elev_console = None::<([f32; 3], Instant)>;
        let mut was_stuck = false;

        loop {
            std::thread::sleep(Duration::from_millis(20));
            let now = Instant::now();
            let now_ms = boot.elapsed().as_millis() as u64;
            let tp = tune();
            let cfg = {
                let mut g = WALK.lock().unwrap();
                let down = g.key != 0 && unsafe { GetAsyncKeyState(g.key as i32) } < 0;
                if g.key == last_key && down && !was_down {
                    g.on = !g.on;
                }
                (last_key, was_down) = (g.key, down);
                *g
            };
            if cfg.on && !was_on {
                VISITED.lock().unwrap().clear();
                clear_blocked_zones();
                engine.reset_all();
                (stuck_since, stuck_origin, was_stuck, last_label, target) = (None, None, false, None, None);
                (prog_anchor, last_progress_at) = (None, now);
                deadlock_anchor = None;
                door_grace_anchor = None;
                last_buff_at = None;
                last_sling_at = None;
                last_transference_fix_at = None;
                sling_phase = VoidSlingPhase::Idle;
                hard_stop_since = None;
                (capture_wait_since, no_route_still) = (None, None);
                (elevator_ride, last_elev_console) = (None, None);
                trail.clear();
            }
            was_on = cfg.on;
            if !cfg.on {
                if !crate::dev_api::probe_active() {
                    crate::input_arbiter::publish_nav(NavIntent::default());
                }
                engine.reset_all();
                mpc_worker.clear();
                prev_live_pos = None;
                elevator_ride = None;
                sling_phase = VoidSlingPhase::Idle;
                hard_stop_since = None;
                trail.clear();
                (stuck_since, stuck_origin, was_stuck) = (None, None, false);
                if let Ok(mut st) = STATUS.lock() { st.clear(); }
                *TELEMETRY.write().unwrap() = Some(Telemetry { counters: engine.counters, ..Telemetry::default() });
                continue;
            }

            let Some(snap) = shared.read().unwrap().snapshot.clone() else {
                crate::input_arbiter::publish_nav(NavIntent::default());
                continue;
            };
            if snap.hidden || snap.updated.elapsed() > Duration::from_secs(1) || !crate::aim::game_focused(snap.pid) {
                crate::input_arbiter::publish_nav(NavIntent::default());
                continue;
            }

            let player = crate::LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
            if !player.iter().all(|v| v.is_finite()) {
                crate::input_arbiter::publish_nav(NavIntent::default());
                continue;
            }
            let matrix = crate::LIVE.read().unwrap().unwrap_or(snap.matrix);
            let Some(basis) = crate::route::radar_basis(&matrix) else {
                crate::input_arbiter::publish_nav(NavIntent::default());
                continue;
            };
            let vitals = *crate::LIVE_VITALS.read().unwrap();
            let combat_hint = crate::aim::latest_movement_hint();
            let arb_tel = crate::input_arbiter::telemetry();

            let (vel, speed, vy) = trail
                .iter()
                .rev()
                .find(|(t, _)| now - *t >= Duration::from_millis(60))
                .and_then(|(t, pos)| {
                    trail.back().map(|(t1, p1)| {
                        let dt = (*t1 - *t).as_secs_f32();
                        if dt > 0.03 {
                            let vx = (p1[0] - pos[0]) / dt;
                            let vy = (p1[1] - pos[1]) / dt;
                            let vz = (p1[2] - pos[2]) / dt;
                            ([vx, vy, vz], vx.hypot(vz), vy)
                        } else {
                            ([0.0; 3], 0.0, 0.0)
                        }
                    })
                })
                .unwrap_or(([0.0; 3], 0.0, 0.0));

            let vy_ground = trail
                .iter()
                .rev()
                .find(|(t, _)| now - *t >= Duration::from_millis(50))
                .and_then(|(t, pos)| {
                    trail.back().map(|(t1, p1)| {
                        let dt = (*t1 - *t).as_secs_f32();
                        if dt > 0.025 { (p1[1] - pos[1]) / dt } else { vy }
                    })
                })
                .unwrap_or(vy);

            let route = crate::router::ROUTE.read().unwrap().clone();
            let geom = crate::router::COLLISION.read().unwrap().clone().or_else(|| crate::router::GEOM.read().unwrap().clone());
            let clearance = crate::router::CLEARANCE.read().unwrap().clone();
            let dyn_obs = crate::router::DYNAMIC_OBSTACLES.read().unwrap().clone();
            // Ориентация опоры только по 3D PhysX + MovingPlatform (без навмеша).
            let grounded = is_grounded_with_dynamic(geom.as_deref(), &dyn_obs, None, player, vy_ground);

            // Прямой захват цели [X] даже если `route`/`legs`/`stops` пустые (цель упала вплотную или вне navmesh).
            let route_missing_leg = route.as_ref().is_none_or(|r| r.legs.is_empty() || r.stops.is_empty() || r.legs[0].pts.len() < 2);
            if route_missing_leg {
                let downed_stop = route
                    .as_ref()
                    .filter(|r| r.label == Some("Захват: захватить [X]"))
                    .and_then(|r| r.stops.first().map(|s| s.pos))
                    .or_else(|| {
                        snap.objects
                            .iter()
                            .filter(|o| crate::scenarios::is_capture_downed_marker(o))
                            .min_by(|a, b| dxz(a.pos, player).total_cmp(&dxz(b.pos, player)))
                            .map(|o| o.pos)
                    });
                if let Some(stop) = downed_stop {
                    let stop_dist = dxz(stop, player);
                    let stop_dy = (stop[1] - player[1]).abs();
                    if stop_dist < 10.0 && stop_dy < 3.5 {
                        no_route_still = None;
                        let is_dead = vitals.dead == Some(true) || vitals.hp.is_some_and(|hp| hp <= 0);
                        let mut pulses = Vec::new();
                        let mut wait_s = 0.0f32;
                        if stop_dist < 4.0 {
                            wait_s = capture_wait_since.get_or_insert(now).elapsed().as_secs_f32();
                            if (is_dead || wait_s >= 8.0)
                                && last_revive_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(12))
                            {
                                pulses.push(ActionPulse::ReviveHoldX);
                                last_revive_at = Some(now);
                                capture_wait_since = Some(now);
                            } else if last_interact_at.is_none_or(|t| t.elapsed() >= Duration::from_millis(250)) {
                                pulses.push(ActionPulse::InteractX);
                                last_interact_at = Some(now);
                            }
                        }
                        // Подходим вплотную (0.55 м); если захват не стартовал за 2 с — чередуем центр и смещение 0.7 м.
                        let target_pt = if !is_dead && wait_s >= 2.0 {
                            let step = (wait_s / 0.85).floor() as i32;
                            if step % 2 == 0 {
                                stop
                            } else {
                                let ang = (step / 2) as f32 * 1.57;
                                [stop[0] + ang.cos() * 0.7, stop[1], stop[2] + ang.sin() * 0.7]
                            }
                        } else {
                            stop
                        };
                        let keys = if !is_dead && (dxz(target_pt, player) > 0.55) {
                            keys_toward([target_pt[0] - player[0], target_pt[2] - player[2]], basis.1, false)
                        } else {
                            [false; 5]
                        };
                        // H11.19: если цель захвата упала за перилами/уступом (speed < 0.8 при движении к ней) — перепрыгиваем!
                        if !is_dead && grounded && dxz(target_pt, player) > 0.7 && speed < 0.8
                            && (wait_s >= 1.2 || stop_dy > 1.0)
                            && ((wait_s * 1000.0) as u64 % 1100) < 60
                        {
                            pulses.push(ActionPulse::Jump);
                        }
                        crate::input_arbiter::publish_nav(NavIntent {
                            active: true,
                            keys,
                            look_pt: Some([stop[0], stop[1] + 0.9, stop[2]]),
                            pulses,
                            ..NavIntent::default()
                        });
                        *TELEMETRY.write().unwrap() = Some(Telemetry {
                            action: "Захват [X]".into(),
                            speed,
                            vy,
                            grounded,
                            stop_dist,
                            stop_dy,
                            keys,
                            goal: Some(stop),
                            counters: engine.counters,
                            cam_vel: arb_tel.cam_vel,
                            cam_accel: arb_tel.cam_accel,
                            cam_state: arb_tel.cam_state,
                            ..Telemetry::default()
                        });
                        continue;
                    }
                }
            }

            let Some(route) = route.filter(|r| !r.legs.is_empty() && !r.stops.is_empty() && r.legs[0].pts.len() >= 2) else {
                // Нет активного маршрута: проверяем неблокирующее оживление по `vitals.dead` или 4.5 с неподвижности,
                // а при простое >= 1.8 с (островок навмеша / unreachable) — выходим в открытом направлении.
                let still_ms = match no_route_still {
                    Some((t0, p0)) if d3(p0, player) < 0.35 => t0.elapsed().as_millis() as u64,
                    _ => {
                        no_route_still = Some((now, player));
                        0
                    }
                };
                let mut pulses = Vec::new();
                let mut keys = [false; 5];
                let mut look_pt = None;
                let mut act = "ожидание маршрута";
                let is_dead = vitals.dead == Some(true) || vitals.hp.is_some_and(|hp| hp <= 0);
                if (is_dead || still_ms >= 4500)
                    && last_revive_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(14))
                {
                    pulses.push(ActionPulse::ReviveHoldX);
                    last_revive_at = Some(now);
                    no_route_still = None;
                } else if still_ms >= 1000 && vitals.dead != Some(true) {
                    // Без маршрута ориентируемся только по 3D PhysX: выбираем самое открытое направление на 8 м.
                    let dir = geom.as_deref().map_or(basis.1, |g| {
                        let o = [player[0], player[1] + 1.05, player[2]];
                        [0.0f32, 35.0, -35.0, 75.0, -75.0, 120.0, -120.0, 180.0]
                            .into_iter()
                            .map(|deg| {
                                let d = crate::walk_core::rot_right(basis.1, deg);
                                let dist = g.raycast(o, [o[0] + d[0] * 8.0, o[1], o[2] + d[1] * 8.0]).map_or(8.0, |t| t * 8.0);
                                let score = dist - deg.abs() * 0.015;
                                (score, d)
                            })
                            .max_by(|a, b| a.0.total_cmp(&b.0))
                            .map_or(basis.1, |(_, d)| d)
                    });
                    keys = keys_toward([dir[0] * 3.0, dir[1] * 3.0], basis.1, cfg.sprint);
                    look_pt = Some([player[0] + dir[0] * 6.0, player[1] + 1.5, player[2] + dir[1] * 6.0]);
                    if still_ms % 1200 < 60 && grounded {
                        pulses.push(ActionPulse::Jump);
                    }
                    act = "3D-выход";
                }
                crate::input_arbiter::publish_nav(NavIntent { active: true, keys, look_pt, pulses, ..NavIntent::default() });
                *TELEMETRY.write().unwrap() = Some(Telemetry {
                    action: act.into(),
                    speed,
                    vy,
                    grounded,
                    keys,
                    counters: engine.counters,
                    cam_vel: arb_tel.cam_vel,
                    cam_accel: arb_tel.cam_accel,
                    cam_state: arb_tel.cam_state,
                    ..Telemetry::default()
                });
                continue;
            };
            no_route_still = None;

            let leg = &route.legs[0];
            let stop = route.stops[0].pos;
            let stop_dist = dxz(stop, player);
            let stop_dy = (stop[1] - player[1]).abs();
            let extracting = matches!(route.label, Some("Эвакуация" | "Захват: эвакуация" | "Зачистка: эвакуация"));
            let interact_capture = route.label == Some("Захват: захватить [X]");
            let in_capture_kneel = interact_capture && stop_dist < 4.2 && stop_dy < 2.5;
            let has_enemy_near_stop = snap.objects.iter().any(|o| {
                o.categories.iter().any(|c| c == "enemies")
                    && dxz(o.pos, stop) < 3.5
                    && (o.pos[1] - stop[1]).abs() < 2.5
            });
            let (ranged_autofire, melee_allowed) = {
                let a = crate::aim::AIM.lock().unwrap();
                (a.on && a.autofire, a.loadout.melee || combat_hint.close_melee_target.is_some())
            };
            let combat_target = should_melee_at_stop(
                route.label,
                has_enemy_near_stop,
                ranged_autofire,
                combat_hint.close_melee_target.is_some(),
                melee_allowed,
            );

            // Лифт: если реальная цель недостижима по вертикали (`unreachable > 0`), подходим к консоли `[X]` и ждём поездку.
            if let Some((start_y, since)) = elevator_ride {
                if since.elapsed() >= Duration::from_secs(12)
                    || (route.unreachable == 0 && (player[1] - start_y).abs() > 4.0 && vy.abs() < 0.3)
                {
                    elevator_ride = None;
                } else {
                    let mut pulses = Vec::new();
                    if since.elapsed() < Duration::from_secs(3)
                        && (player[1] - start_y).abs() < 0.5
                        && last_interact_at.is_none_or(|t| t.elapsed() >= Duration::from_millis(400))
                    {
                        pulses.push(ActionPulse::InteractX);
                        last_interact_at = Some(now);
                    }
                    crate::input_arbiter::publish_nav(NavIntent { active: true, pulses, ..NavIntent::default() });
                    *TELEMETRY.write().unwrap() = Some(Telemetry {
                        action: "Лифт (поездка)".into(),
                        speed,
                        vy,
                        grounded,
                        stop_dist,
                        stop_dy,
                        counters: engine.counters,
                        cam_vel: arb_tel.cam_vel,
                        cam_accel: arb_tel.cam_accel,
                        cam_state: arb_tel.cam_state,
                        ..Telemetry::default()
                    });
                    engine.reset_leg();
                    continue;
                }
            }
            if route.unreachable > 0 && !interact_capture && !combat_target && stop_dist < 7.5 && stop_dy < 3.0 {
                let barriers = collect_barriers(&snap, player);
                if let Some((cdist, cpos)) = nearest_elevator_console(&barriers, player) {
                    let cooled = last_elev_console
                        .is_none_or(|(p, t)| dxz(p, cpos) > 3.0 || (p[1] - cpos[1]).abs() > 3.0 || t.elapsed() >= Duration::from_secs(45));
                    if cooled {
                        let mut pulses = Vec::new();
                        let (keys, act) = if cdist <= 1.25 {
                            pulses.push(ActionPulse::InteractX);
                            last_interact_at = Some(now);
                            elevator_ride = Some((player[1], now));
                            last_elev_console = Some((cpos, now));
                            ([false; 5], "Лифт [X]")
                        } else {
                            (keys_toward([cpos[0] - player[0], cpos[2] - player[2]], basis.1, false), "К лифту [X]")
                        };
                        crate::input_arbiter::publish_nav(NavIntent {
                            active: true,
                            keys,
                            look_pt: Some([cpos[0], cpos[1] + 1.0, cpos[2]]),
                            pulses,
                            ..NavIntent::default()
                        });
                        *TELEMETRY.write().unwrap() = Some(Telemetry {
                            action: act.into(),
                            speed,
                            vy,
                            grounded,
                            stop_dist,
                            stop_dy,
                            counters: engine.counters,
                            cam_vel: arb_tel.cam_vel,
                            cam_accel: arb_tel.cam_accel,
                            cam_state: arb_tel.cam_state,
                            ..Telemetry::default()
                        });
                        engine.reset_leg();
                        continue;
                    }
                }
            }

            if route.generation != 0 && last_route_gen != route.generation {
                last_route_gen = route.generation;
                engine.counters.route_refreshes += 1;
                // Не сбрасываем активную фазу полёта `ManeuverPhase` при обновлении маршрута в воздухе!
                if grounded {
                    engine.min_tail = None;
                }
            }

            // Неблокирующий захват цели `[X]` и оживление без `thread::sleep`.
            let is_dead_now = vitals.dead == Some(true) || vitals.hp.is_some_and(|hp| hp <= 0);
            if is_dead_now {
                let mut pulses = Vec::new();
                if last_revive_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(12)) {
                    pulses.push(ActionPulse::ReviveHoldX);
                    last_revive_at = Some(now);
                }
                crate::input_arbiter::publish_nav(NavIntent { active: true, pulses, ..NavIntent::default() });
                *TELEMETRY.write().unwrap() = Some(Telemetry {
                    action: "Оживление [X]".into(),
                    speed,
                    vy,
                    grounded,
                    stop_dist,
                    stop_dy,
                    counters: engine.counters,
                    cam_vel: arb_tel.cam_vel,
                    cam_accel: arb_tel.cam_accel,
                    cam_state: arb_tel.cam_state,
                    ..Telemetry::default()
                });
                engine.reset_leg();
                continue;
            }
            let mut extra_pulses = Vec::new();
            let mut cap_wait_s = 0.0f32;
            if interact_capture && stop_dist < 4.2 && stop_dy < 2.5 {
                cap_wait_s = capture_wait_since.get_or_insert(now).elapsed().as_secs_f32();
                if (is_dead_now || cap_wait_s >= 8.0)
                    && last_revive_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(12))
                {
                    extra_pulses.push(ActionPulse::ReviveHoldX);
                    last_revive_at = Some(now);
                    capture_wait_since = Some(now);
                } else if last_interact_at.is_none_or(|t| t.elapsed() >= Duration::from_millis(120)) {
                    extra_pulses.push(ActionPulse::InteractX);
                    last_interact_at = Some(now);
                }
            } else {
                capture_wait_since = None;
            }

            let arrive = if interact_capture {
                1.05
            } else if combat_target {
                2.6
            } else if extracting {
                0.85
            } else {
                ARRIVE
            };
            if route.unreachable == 0 && stop_dist < arrive && stop_dy < ARRIVE_DY {
                if route.mark_visited {
                    visit(stop);
                }
                if combat_target {
                    extra_pulses.push(ActionPulse::MeleeE);
                }
                let nudge_keys = if interact_capture && !is_dead_now && cap_wait_s >= 2.0 {
                    let step = (cap_wait_s / 0.85).floor() as i32;
                    let tp = if step % 2 == 0 {
                        stop
                    } else {
                        let ang = (step / 2) as f32 * 1.57;
                        [stop[0] + ang.cos() * 0.7, stop[1], stop[2] + ang.sin() * 0.7]
                    };
                    keys_toward([tp[0] - player[0], tp[2] - player[2]], basis.1, false)
                } else if combat_target && !is_dead_now && stop_dist > 1.0 {
                    keys_toward([stop[0] - player[0], stop[2] - player[2]], basis.1, true)
                } else {
                    [false; 5]
                };
                crate::input_arbiter::publish_nav(NavIntent {
                    active: true,
                    keys: nudge_keys,
                    look_pt: cfg.parkour.then_some([stop[0], stop[1] + 0.6, stop[2]]),
                    pulses: extra_pulses,
                    ..NavIntent::default()
                });
                *TELEMETRY.write().unwrap() = Some(Telemetry {
                    action: if interact_capture { "Захват [X]" } else if combat_target { "Ближний бой [E]" } else { "У цели" }.into(),
                    speed,
                    vy,
                    grounded,
                    stop_dist,
                    stop_dy,
                    counters: engine.counters,
                    cam_vel: arb_tel.cam_vel,
                    cam_accel: arb_tel.cam_accel,
                    cam_state: arb_tel.cam_state,
                    ..Telemetry::default()
                });
                engine.reset_leg();
                continue;
            }

            let phase_changed = last_label != route.label;
            // Авто-детектор `Respawn Pit` (только в RAM, без навмеша и без дискового кэша; игнорируем катсцену эвакуации).
            if let Some((prev_p, prev_t)) = prev_live_pos {
                if !phase_changed
                    && !(extracting && stop_dist < 22.0)
                    && sling_phase == VoidSlingPhase::Idle
                    && last_sling_at.is_none_or(|t| t.elapsed() >= Duration::from_millis(1100))
                    && now.saturating_duration_since(prev_t) < Duration::from_millis(350)
                    && d3(prev_p, player) > 8.0
                    && d3(prev_p, player) < 120.0
                {
                    record_blocked_zone(prev_p, 2.5, 250.0, Duration::from_secs(45), RouteInvalidation::ForwardBlocked);
                }
            }
            prev_live_pos = Some((player, now));

            let major_target_switch = phase_changed || target.is_none_or(|t| dxz(t, stop) > 12.0);
            if major_target_switch {
                (last_label, target, stuck_since, stuck_origin, was_stuck) = (route.label, Some(stop), None, None, false);
                engine.reset_leg();
                mpc_worker.clear();
                (prog_anchor, last_progress_at) = (Some(player), now);
                deadlock_anchor = Some((player, stop_dist, now));
                trail.clear();
            } else if prog_anchor.is_none_or(|a| dxz(a, player) >= 3.2 || (a[1] - player[1]).abs() >= 2.2) {
                prog_anchor = Some(player);
                last_progress_at = now;
            }
            if in_capture_kneel {
                prog_anchor = Some(player);
                last_progress_at = now;
                deadlock_anchor = Some((player, stop_dist, now));
            } else {
                // WANS 3.9 Deadlock/Oscillation Detector: если 12с кружимся в одном 14-метровом кармане
                // (например, вертикальные качели падения/запрыга на балкон) без приближения к цели на 10м —
                // жёстко баним проблемный сегмент (r=4.5м, pen=500, 90с), чтобы A* увёл по лестнице/обходу.
                let progressed = deadlock_anchor.is_none_or(|(ap, sd, _)| {
                    dxz(ap, player) > 14.0 || stop_dist < sd - 10.0
                });
                if progressed {
                    deadlock_anchor = Some((player, stop_dist, now));
                } else if let Some((_, _, since)) = deadlock_anchor {
                    if since.elapsed() >= Duration::from_secs(12) && !(extracting && stop_dist < 8.0) {
                        let ban_pt = leg.pts.get((engine.counters.jumps as usize).min(0) + 1)
                            .copied()
                            .unwrap_or(player);
                        let seg_pt = crate::walk_core::segment(&leg.pts, &leg.jumps, player, engine.min_tail).0;
                        let target_ban = leg.pts.get(seg_pt + 1).copied().unwrap_or(ban_pt);
                        let mid_ban = [
                            0.5 * (player[0] + target_ban[0]),
                            0.5 * (player[1] + target_ban[1]),
                            0.5 * (player[2] + target_ban[2]),
                        ];
                        record_blocked_zone(mid_ban, 4.5, 500.0, Duration::from_secs(90), RouteInvalidation::BannedLink);
                        engine.reset_leg();
                        deadlock_anchor = Some((player, stop_dist, now));
                    }
                }
            }

            trail.push_back((now, player));
            while trail.front().is_some_and(|f| now - f.0 > STUCK_WINDOW) {
                trail.pop_front();
            }
            let full = trail.front().is_some_and(|f| now - f.0 >= STUCK_WINDOW * 3 / 4);
            let prev_stuck_for = stuck_since.map_or(Duration::ZERO, |s| s.elapsed());
            let barriers = collect_barriers(&snap, player);

            let nav = crate::router::NAV.read().unwrap().clone();
            engine.physics = *PHYSICS.read().unwrap();
            let inp = TickInput {
                now_ms,
                player,
                vel,
                cam_forward: basis.1,
                grounded,
                nav: nav.as_deref(),
                geom: geom.as_deref(),
                clearance: clearance.as_deref(),
                vitals: Some(vitals),
                combat_hint,
                dynamic_obstacles: &dyn_obs,
                interactive_barriers: &barriers,
                route_pts: &leg.pts,
                route_jumps: &leg.jumps,
                stop,
                extracting,
                parkour_on: cfg.parkour,
                sprint_on: cfg.sprint,
                aiming: combat_hint.engaged_firing,
                stuck: was_stuck,
                stuck_for_ms: prev_stuck_for.as_millis() as u64,
                aligned_override: None,
                tp,
            };
            let latest_mpc = mpc_worker
                .latest()
                .filter(|p| p.is_fresh(now_ms, player, route.generation));
            engine.set_mpc_plan(latest_mpc);
            engine.set_flow_field(crate::router::FLOW_FIELD.read().unwrap().clone());
            let out = engine.tick(&inp);

            if cfg.parkour && !in_capture_kneel {
                let (sub_pts, sub_jumps) = crate::mpc::slice_local_route(&leg.pts, &leg.jumps, player, 12);
                let near_dyn: Vec<_> = dyn_obs
                    .iter()
                    .copied()
                    .filter(|o| {
                        let cx = 0.5 * (o.lo[0] + o.hi[0]);
                        let cz = 0.5 * (o.lo[2] + o.hi[2]);
                        (cx - player[0]).hypot(cz - player[2]) < 26.0
                    })
                    .collect();
                mpc_worker.submit(crate::mpc::MpcRequest {
                    now_ms,
                    route_gen: route.generation,
                    player,
                    vel,
                    cam_forward: basis.1,
                    grounded,
                    can_double_jump: engine.can_double_jump,
                    can_air_roll: engine.can_air_roll_now(),
                    bj_cd_ok: engine.bj_cd_ok_now(now_ms, tp),
                    roll_cd_ok: engine.roll_cd_ok_now(now_ms, tp),
                    aligned: out.aligned,
                    extracting,
                    stop,
                    route_pts: sub_pts,
                    route_jumps: sub_jumps,
                    physics: engine.physics,
                    combat_hint,
                    prev_first: engine.last_mpc_first(),
                    geom: geom.clone(),
                    clearance: clearance.clone(),
                    nav: nav.clone(),
                    flow_field: crate::router::FLOW_FIELD.read().unwrap().clone(),
                    dynamic_obstacles: near_dyn,
                });
            }

            if let Some(ban_pt) = out.banned_link {
                record_blocked_zone(ban_pt, 2.0, 200.0, Duration::from_secs(30), RouteInvalidation::BannedLink);
                engine.reset_leg();
            }
            if let Some(fb_pt) = out.forward_blocked {
                if !(extracting && stop_dist < 5.5) {
                    let is_locked_door = out.action == "Дверь заперта (обход)";
                    // На 1-м зацепе за косяк — умеренный бан (r=2.0м, pen=55м, 22с): выводит из локальных ловушек без
                    // 200-метровых кругов A*; при повторе в той же точке `record_blocked_zone` эскалирует (55 -> 121 -> 266).
                    let ban_r = if is_locked_door { 4.0 } else { 2.0 };
                    let ban_pen = if is_locked_door { 600.0 } else { 55.0 };
                    let ban_ttl = if is_locked_door { Duration::from_secs(60) } else { Duration::from_secs(22) };
                    record_blocked_zone(fb_pt, ban_r, ban_pen, ban_ttl, RouteInvalidation::ForwardBlocked);
                    engine.reset_leg();
                }
            }

            let in_extract_cutscene = extracting
                && ((stop_dist < 18.0 && out.goal_angle_deg.abs() > 140.0) || (stop_dist < 5.5 && speed < 0.8));
            // Ограничиваем grace-окно ожидания двери максимум 1.5 с на одну точку (3.5 м), чтобы мерцание
            // `Дверь (ожидание)` у запертой двери (как в `662d9782`) не сбрасывало `stuck_since` бесконечно.
            let door_waiting_grace = if out.waiting_door && out.door_wait_ms < 1000 {
                let fresh_spot = door_grace_anchor.is_none_or(|(p, _)| dxz(p, player) > 3.5);
                if fresh_spot {
                    door_grace_anchor = Some((player, now));
                }
                door_grace_anchor.is_some_and(|(_, t0)| t0.elapsed() < Duration::from_millis(1500))
            } else {
                if door_grace_anchor.is_some_and(|(p, _)| dxz(p, player) > 4.0) {
                    door_grace_anchor = None;
                }
                false
            };
            let sling_in_flight = sling_phase != VoidSlingPhase::Idle;
            if door_waiting_grace || sling_in_flight {
                prog_anchor = Some(player);
                last_progress_at = now;
            }
            // Мгновенный детектор жёсткого упора (`speed < 0.65` при зажатом WASD на земле): будит перепрыг/LocalBypass
            // через 380 мс вместо 1250 мс простоя в ступеньке/косяке.
            let pushing_move = out.keys[0] || out.keys[1] || out.keys[2] || out.keys[3];
            if grounded
                && speed < 0.65
                && pushing_move
                && !sling_in_flight
                && !out.waiting_door
                && !in_capture_kneel
                && !combat_hint.engaged_firing
                && !in_extract_cutscene
            {
                hard_stop_since.get_or_insert(now);
            } else {
                hard_stop_since = None;
            }
            let hard_stopped = hard_stop_since.is_some_and(|t| t.elapsed() >= Duration::from_millis(380));
            let no_prog_ms = if out.close_block { 900 } else { 1250 };
            let firing_pause = combat_hint.engaged_firing && last_progress_at.elapsed() < Duration::from_millis(2000);
            let no_progress = !in_extract_cutscene
                && !in_capture_kneel
                && !firing_pause
                && !door_waiting_grace
                && !sling_in_flight
                && (hard_stopped || last_progress_at.elapsed() >= Duration::from_millis(no_prog_ms));
            let raw_stuck = !in_extract_cutscene
                && !in_capture_kneel
                && !firing_pause
                && !door_waiting_grace
                && !sling_in_flight
                && (no_progress || (full && trail.front().is_some_and(|f| dxz(f.1, player) < STUCK_MOVE)));
            // Гистерезис выхода из `stuck`: после срабатывания не сбрасываем `stuck` на 0.4м откате
            // (иначе `Локальный обход` пинг-понгом бьётся в ту же стену 10с и никогда не доходит до ReplanBan),
            // а требуем реального выхода >= 1.8м от точки застревания или разгона >= 5.5 м/с.
            let escaped_stuck = stuck_origin.is_none_or(|o| dxz(o, player) >= 1.0 || (o[1] - player[1]).abs() >= 1.0)
                || speed >= 4.2;
            let stuck = !in_extract_cutscene
                && !in_capture_kneel
                && !firing_pause
                && !door_waiting_grace
                && !sling_in_flight
                && (raw_stuck || (was_stuck && !escaped_stuck));
            if stuck && !was_stuck {
                engine.counters.stuck_events += 1;
                stuck_origin = Some(player);
            }
            was_stuck = stuck;
            let stuck_for = if stuck {
                let elapsed = stuck_since.get_or_insert(now).elapsed();
                if no_progress { elapsed.max(Duration::from_millis(tp.backtrack_after_ms.max(600))) } else { elapsed }
            } else {
                stuck_since = None;
                stuck_origin = None;
                Duration::ZERO
            };

            // Передаём все импульсы и клавиши в единый 250 Гц `InputArbiter` (ноль `thread::sleep`).
            let mut pulses = extra_pulses;
            let mut operator_stuck = false;
            // Замкнутый автомат Operator Void Sling (с 20 Гц контролем `snap.in_operator` и воздушной цепочкой до 4 слингов).
            match sling_phase {
                VoidSlingPhase::Idle => {
                    // Входим в Оператора на длинных прямых (`bj_clear >= 18 м, stop_dist > 34 м`), где 2–4 слинга
                    // подряд дают 35–50 м/с и кратно окупают накладные расходы Переноса `[5]`.
                    let want_void_sling = !snap.in_operator
                        && cfg.parkour
                        && !in_capture_kneel
                        && !combat_hint.engaged_firing
                        && !was_stuck
                        && !out.waiting_door
                        && grounded
                        && out.aligned
                        && out.goal_angle_deg.abs() < 11.0
                        && out.bj_clear >= 18.0
                        && out.ceil_ok
                        && !out.ceil_above
                        && stop_dist > 34.0
                        && last_sling_at.is_none_or(|t| t.elapsed() >= Duration::from_millis(900));
                    if want_void_sling {
                        let slings_left = if stop_dist > 70.0 { 4 } else if stop_dist > 48.0 { 3 } else { 2 };
                        pulses.push(ActionPulse::Transference5);
                        engine.counters.void_slings += 1;
                        sling_phase = VoidSlingPhase::Entering { since: now, slings_left };
                        last_sling_at = Some(now);
                    } else if snap.in_operator
                        && last_sling_at.is_none_or(|t| snap.frame_captured > t + Duration::from_millis(260))
                        && last_transference_fix_at.is_none_or(|t| t.elapsed() >= Duration::from_millis(320))
                    {
                        operator_stuck = true;
                        pulses.push(ActionPulse::Transference5);
                        last_transference_fix_at = Some(now);
                    }
                }
                VoidSlingPhase::Entering { since, slings_left } => {
                    if in_capture_kneel || combat_hint.engaged_firing {
                        if snap.in_operator {
                            pulses.push(ActionPulse::Transference5);
                            sling_phase = VoidSlingPhase::Exiting { since: now, last_press: now, retries: 0 };
                        } else {
                            sling_phase = VoidSlingPhase::Idle;
                        }
                    } else if (snap.in_operator && since.elapsed() >= Duration::from_millis(65))
                        || since.elapsed() >= Duration::from_millis(190)
                    {
                        pulses.push(ActionPulse::SlingDash);
                        sling_phase = VoidSlingPhase::Slinging {
                            since: now,
                            slings_left: slings_left.saturating_sub(1),
                            chained: false,
                        };
                        last_sling_at = Some(now);
                    }
                }
                VoidSlingPhase::Slinging { since, slings_left, chained } => {
                    let wait_ms = if chained { 340 } else { 390 };
                    if since.elapsed() >= Duration::from_millis(wait_ms) {
                        let can_chain = slings_left > 0
                            && !in_capture_kneel
                            && !combat_hint.engaged_firing
                            && !out.waiting_door
                            && !out.close_block
                            && out.bj_clear >= 13.0
                            && out.goal_angle_deg.abs() < 16.0
                            && stop_dist > 22.0;
                        if can_chain {
                            pulses.push(ActionPulse::SlingChain);
                            engine.counters.void_slings += 1;
                            sling_phase = VoidSlingPhase::Slinging {
                                since: now,
                                slings_left: slings_left - 1,
                                chained: true,
                            };
                            last_sling_at = Some(now);
                        } else {
                            pulses.push(ActionPulse::Transference5);
                            sling_phase = VoidSlingPhase::Exiting {
                                since: now,
                                last_press: now,
                                retries: 0,
                            };
                            last_sling_at = Some(now);
                        }
                    }
                }
                VoidSlingPhase::Exiting { since, last_press, retries } => {
                    if !snap.in_operator && since.elapsed() >= Duration::from_millis(80) {
                        sling_phase = VoidSlingPhase::Idle;
                        last_sling_at = Some(now);
                    } else if snap.in_operator && last_press.elapsed() >= Duration::from_millis(240) && retries < 5 {
                        pulses.push(ActionPulse::Transference5);
                        sling_phase = VoidSlingPhase::Exiting {
                            since,
                            last_press: now,
                            retries: retries + 1,
                        };
                        last_sling_at = Some(now);
                    } else if since.elapsed() >= Duration::from_millis(1400) {
                        sling_phase = VoidSlingPhase::Idle;
                        last_sling_at = Some(now);
                    }
                }
            }
            let sling_busy = sling_phase != VoidSlingPhase::Idle || operator_stuck;
            // Одноручный бафф скорости `[2]` (Molt/Speed, +50% скорости без анимации): держим почти 100% аптайм (5.0 с).
            if !sling_busy
                && !snap.in_operator
                && cfg.parkour
                && !in_capture_kneel
                && !combat_hint.engaged_firing
                && !was_stuck
                && !out.waiting_door
                && stop_dist > 14.0
                && speed >= 2.5
                && out.goal_angle_deg.abs() < 35.0
                && out.bj_clear >= 5.0
                && vitals.energy.is_none_or(|e| e >= 50.0)
                && last_buff_at.is_none_or(|t| t.elapsed() >= Duration::from_millis(5000))
            {
                pulses.push(ActionPulse::SpeedBuff2);
                engine.counters.speed_buffs += 1;
                last_buff_at = Some(now);
            }
            if out.do_revive_hold {
                pulses.push(ActionPulse::ReviveHoldX);
            } else if out.do_melee {
                pulses.push(ActionPulse::MeleeE);
            } else if out.do_interact_x {
                pulses.push(ActionPulse::InteractX);
            } else if !sling_busy {
                if out.do_landing_slide {
                    pulses.push(ActionPulse::LandingSlide);
                } else if out.do_bj {
                    pulses.push(ActionPulse::BulletJump);
                } else if out.do_wall_hop {
                    pulses.push(ActionPulse::WallHop);
                } else if out.do_double_jump || out.do_jump {
                    pulses.push(ActionPulse::Jump);
                } else if out.do_air_roll {
                    pulses.push(ActionPulse::AirRoll);
                } else if out.do_ground_roll {
                    pulses.push(ActionPulse::GroundRoll);
                }
            }

            let action_text = if operator_stuck {
                "Возврат из Оператора [5]"
            } else if sling_phase != VoidSlingPhase::Idle {
                "Void Sling [5]"
            } else {
                out.action
            };

            crate::input_arbiter::publish_nav(NavIntent {
                active: true,
                keys: out.keys,
                crouch_slide: out.crouch_slide && !sling_busy,
                aim_glide: out.aim_glide && !sling_busy,
                look_pt: cfg.parkour.then_some(out.look_pt),
                critical_camera: cfg.parkour && (out.critical_camera || sling_phase != VoidSlingPhase::Idle),
                pulses,
                roll_scan_override: None,
            });

            if let Ok(mut st) = STATUS.lock() {
                *st = format!(
                    "{} · BJ {:.0} м / Roll {:.0} м · потолок {} · {:.1} м/с",
                    action_text,
                    out.bj_clear,
                    out.roll_clear,
                    if out.ceil_above { "над головой" } else if out.ceil_ok { "ок" } else { "низкий" },
                    speed
                );
            }
            let cur_tile_id = crate::cache::locate_tile(player).map_or_else(String::new, |(t, _)| t.tile_id);
            *TELEMETRY.write().unwrap() = Some(Telemetry {
                action: action_text.into(),
                backtracking: out.backtracking,
                deadend_attempts: out.deadend_attempts,
                speed,
                vy,
                grounded,
                bj_clear: out.bj_clear,
                roll_clear: out.roll_clear,
                ceil_ok: out.ceil_ok,
                arc_ok: out.arc_ok,
                ceil_above: out.ceil_above,
                wall_ahead_air: out.wall_ahead_air,
                close_block: out.close_block,
                aligned: out.aligned,
                aiming: combat_hint.engaged_firing,
                stop_dist,
                stop_dy,
                stuck_ms: stuck_for.as_millis() as u64,
                keys: out.keys,
                goal: Some(out.goal),
                straight_dir: out.straight_dir,
                counters: engine.counters,
                bj_reject: out.bj_reject.into(),
                aim_reject: crate::aim::reject_reason().into(),
                tile_id: cur_tile_id,
                goal_angle_deg: out.goal_angle_deg,
                leg_idx: out.leg_idx,
                cam_vel: arb_tel.cam_vel,
                cam_accel: arb_tel.cam_accel,
                cam_state: arb_tel.cam_state,
                ballistic: engine.physics,
                dyn_obs_near: dyn_obs.len(),
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::walk_core::{
        adaptive_lookahead, ahead, depenetrate_if_touching, keys_for, nearest_forward,
        past_edge, right_xz, rot_right, segment, straight_run,
    };

    #[test]
    fn keys_follow_direction_relative_to_camera() {
        assert_eq!(keys_for([0.0, 5.0]), [true, false, false, false]);
        assert_eq!(keys_for([3.0, 3.0]), [true, false, false, true]);
        assert_eq!(keys_for([-4.0, -0.5]), [false, true, false, false]);
        assert_eq!(keys_for([0.0, -2.0]), [false, false, true, false]);
        assert_eq!(keys_for([0.05, 0.1]), [false; 4]);
    }

    #[test]
    fn lookahead_follows_the_path_and_stops_at_a_jump() {
        let pts = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 5.0], [1.0, 3.0, 6.0]];
        let jumps = [false, false, true];
        assert_eq!(nearest_forward(&pts, [0.5, 0.0, 0.3], None).map(|(s, t, _)| (s, t)), Some((0, 0.5)));
        let p = ahead(&pts, &jumps, 0, 0.5, 2.0);
        assert!(dxz(p, [1.0, 0.0, 1.5]) < 1e-4, "{p:?}");
        assert_eq!(ahead(&pts, &jumps, 1, 0.9, 2.0), [1.0, 0.0, 5.0]);
        assert_eq!(ahead(&pts, &jumps, 2, 0.1, 2.0), [1.0, 3.0, 6.0]);
    }

    #[test]
    fn at_the_edge_the_drop_is_taken_and_aims_past_the_edge() {
        let pts = [[0.0, 10.0, 0.0], [4.0, 10.0, 0.0], [4.1, 2.0, 0.0]];
        let jumps = [false, true];
        let at_edge = [3.9, 10.0, 0.0];
        assert_eq!(segment(&pts, &jumps, at_edge, None).0, 1);
        let g = past_edge(&pts, 1, at_edge);
        assert!((g[0] - 5.6).abs() < 1e-3 && g[2].abs() < 1e-3);
    }

    #[test]
    fn straight_run_merges_collinear_segments_and_stops_at_turn() {
        let pts = [[0.0, 0.0, 0.0], [6.0, 0.0, 0.0], [14.0, 0.2, 1.0], [14.0, 0.2, 12.0]];
        let jumps = [false, false, false];
        let (len, dir, slope) = straight_run(&pts, &jumps, 0, 0.0);
        assert!(len > 13.5 && len < 15.0);
        assert!(dir[0] > 0.99 && slope.abs() < 0.05);
    }

    #[test]
    fn right_handedness_and_lookahead_scale_with_speed() {
        assert_eq!(right_xz([0.0, 1.0]), [1.0, 0.0]);
        let r90 = rot_right([0.0, 1.0], 90.0);
        assert!((r90[0] - 1.0).abs() < 1e-5 && r90[1].abs() < 1e-5);
        let tp = TuneParams::default();
        assert!(adaptive_lookahead(0.0, tp) < adaptive_lookahead(10.0, tp));
        assert!(adaptive_lookahead(10.0, tp) < adaptive_lookahead(18.0, tp));
    }

    #[test]
    fn depenetrate_passes_through_without_geometry() {
        let (st, touching) = depenetrate_if_touching(None, None, [0.0; 3], [0.0, 5.0], false);
        assert!(!touching && (st[1] - 5.0).abs() < 1e-3);
    }

    #[test]
    fn melee_stop_and_elevator_console_helpers() {
        assert!(!should_melee_at_stop(Some("Зачистка: ближайший враг"), false, false, false, true));
        assert!(!should_melee_at_stop(Some("Зачистка: ближайший враг"), true, true, false, true));
        assert!(should_melee_at_stop(Some("Зачистка: ближайший враг"), true, true, true, true));
        assert!(!should_melee_at_stop(Some("Зачистка: ближайший враг"), true, false, true, false));
        assert!(should_melee_at_stop(Some("Захват: цель"), false, false, false, true));
        assert!(!should_melee_at_stop(Some("Захват: цель"), false, false, false, false));
        let barriers = [
            InteractiveBarrier { pos: [0.0, 50.0, 2.0], kind: InteractiveBarrierKind::ConsoleX },
            InteractiveBarrier { pos: [3.0, 0.5, 4.0], kind: InteractiveBarrierKind::ConsoleX },
        ];
        let (d, pos) = nearest_elevator_console(&barriers, [0.0, 0.0, 0.0]).unwrap();
        assert!((d - 5.0).abs() < 1e-3 && pos == [3.0, 0.5, 4.0]);
    }
}

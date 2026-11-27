//! Автоход по маршруту: персонаж идёт к первой остановке по первому участку маршрута. Поток 50 Гц.
//!
//! Следование по маршруту (Pure Pursuit в мировых координатах):
//! - Прогресс вдоль участка отслеживается монотонно по оставшейся дистанции до цели (`tail`), с допуском по высоте
//!   до 5,5 м (для полёта в Bullet Jump + Double Jump): пройденные промежуточные вершины никогда не тянут назад.
//! - Дистанция упреждения (`lookahead`) растёт со скоростью игрока: от 2,8 м при шаге до 7,5 м в паркуре —
//!   убирает «орбиту» и кручение вокруг опорных точек.
//! - `W/A/S/D` пересчитываются каждый тик по свежей матрице камеры `LIVE`, поэтому персонаж продолжает ровно идти
//!   по пути даже когда `aim.rs` активно крутит камеру на врагов.
//!
//! Паркур (Maneuvers 2.0) + обход препятствий по PhysX (`router::GEOM`):
//! - Чистая прямая ≥ 9 м с высоким потолком: Bullet Jump (`Ctrl + Space`) → Double Jump (`Space`) → Air Roll (`Shift`).
//! - Средняя прямая (≥ 6 м) или низкий потолок / дверной проём: наземный перекат (короткий `Shift`).
//! - Во время автонаводки (`aim.rs`): камеру и Bullet Jump не трогаем, перекат — только при движении передом (`W`),
//!   чтобы не делать медленное сальто назад.
//! - За 7,5–8 м до конечной остановки новые рывки/перекаты отключаются, а ближе 2,5 м снимается спринт для точного захода.
//! - Усы PhysX плавно уводят от стен/колонн (с правильной правой осью Warframe и ограничением угла, без отворота от самой цели).

use crate::dev_proto::{TuneParams, WalkCounters};
use crate::geometry::Geometry;
use crate::walk_core::{
    avoid_obstacles, d3, dxz, is_grounded, keys_for, CameraArbiter, InteractiveBarrier,
    InteractiveBarrierKind, TickInput, WalkEngine,
};
#[cfg(test)]
use crate::walk_core::{ahead, nearest_forward, past_edge, segment, straight_run};
use crate::Shared;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub struct Walk { pub on: bool, pub key: u32, pub sprint: bool, pub parkour: bool } // key — виртуальный код клавиши, 0 = нет
pub static WALK: Mutex<Walk> = Mutex::new(Walk { on: false, key: 0x75, sprint: true, parkour: true }); // F6
/// Краткий статус последнего действия автохода/паркура для отображения во вкладке «Маршрут».
pub static STATUS: Mutex<String> = Mutex::new(String::new());
/// Остановки, до которых автоход дошёл (или от которых отказался, застряв); очищается при включении автохода.
pub static VISITED: Mutex<Vec<[f32; 3]>> = Mutex::new(Vec::new());
/// Остановка считается посещённой, если объект ближе этого к отмеченной точке.
pub const VISITED_R: f32 = 1.0;

/// Настраиваемые на лету параметры паркура и обхода (через `wf-dev tune`).
static TUNE: RwLock<Option<TuneParams>> = RwLock::new(None);

pub fn tune() -> TuneParams {
    TUNE.read().unwrap().unwrap_or_default()
}

pub fn set_tune(params: TuneParams) {
    *TUNE.write().unwrap() = Some(params);
}

pub fn reset_tune() {
    *TUNE.write().unwrap() = None;
}

/// Живая телеметрия последнего тика автохода для `dev_api` и «чёрного ящика».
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
    pub ballistic: crate::walk_core::BallisticProfile,
    pub dyn_obs_near: usize,
}

pub static TELEMETRY: RwLock<Option<Telemetry>> = RwLock::new(None);
pub static CRUMBS_SNAP: RwLock<Vec<[f32; 3]>> = RwLock::new(Vec::new());

pub fn telemetry() -> Telemetry {
    TELEMETRY.read().unwrap().clone().unwrap_or_default()
}

pub fn crumbs_snapshot() -> Vec<[f32; 3]> {
    CRUMBS_SNAP.read().unwrap().clone()
}

/// Временные штрафные зоны тупиков: Дейкстра обходит их стороной (+avoid_penalty м), не разрывая граф.
pub fn avoid_radius() -> f32 { tune().avoid_radius }
pub fn avoid_penalty() -> f32 { tune().avoid_penalty }
const AVOID_TTL: Duration = Duration::from_secs(45);
const AVOID_DEDUP_R: f32 = 2.5;
const AVOID_MAX: usize = 24;
static AVOID_ZONES: Mutex<Vec<([f32; 3], Instant)>> = Mutex::new(Vec::new());
static AVOID_GEN: AtomicU64 = AtomicU64::new(0);

/// Активные (не истёкшие) штрафные зоны тупиков для `router.rs`.
pub fn active_avoid_zones() -> Vec<[f32; 3]> {
    let mut z = AVOID_ZONES.lock().unwrap();
    z.retain(|(_, at)| at.elapsed() < AVOID_TTL);
    z.iter().map(|(p, _)| *p).collect()
}

pub fn avoid_gen() -> u64 {
    AVOID_GEN.load(Ordering::Relaxed)
}

/// Очищает штрафные зоны тупиков (при смене уровня/навмеша или перевключении автохода).
pub fn clear_avoid_zones() {
    AVOID_ZONES.lock().unwrap().clear();
    AVOID_GEN.fetch_add(1, Ordering::Relaxed);
    crate::router::notify_dirty();
}

fn record_avoid_zone_only(p: [f32; 3], now: Instant) {
    let mut z = AVOID_ZONES.lock().unwrap();
    z.retain(|(_, at)| now.saturating_duration_since(*at) < AVOID_TTL);
    if let Some(existing) = z.iter_mut().find(|(q, _)| d3(*q, p) < AVOID_DEDUP_R) {
        *existing = (p, now);
    } else {
        z.push((p, now));
        if z.len() > AVOID_MAX {
            z.remove(0);
        }
    }
    AVOID_GEN.fetch_add(1, Ordering::Relaxed);
    crate::router::notify_dirty();
}

fn record_avoid_zone(p: [f32; 3], now: Instant) {
    record_avoid_zone_only(p, now);
    let _ = crate::cache::record_world_incident(p, "backtrack", avoid_radius());
}

/// Адаптивное упреждение Pure Pursuit: от tune.lookahead_min (шаг/подход) до tune.lookahead_max (полёт паркуром).
const ARRIVE: f32 = 2.2;
const ARRIVE_DY: f32 = 3.0;
/// Застрял: за 0,65 с с зажатыми клавишами сдвинулся меньше STUCK_MOVE.
const STUCK_WINDOW: Duration = Duration::from_millis(650);
const STUCK_MOVE: f32 = 0.35;
/// Максимальная длительность одного возврата и таймаут застревания внутри возврата.
const BACKTRACK_MAX_TIME: Duration = Duration::from_secs(6);
const BACKTRACK_STUCK: Duration = Duration::from_millis(600);
const ESCAPE_DUR: Duration = Duration::from_millis(550);
/// Каскадная глубина возврата из тупика (м) при повторных застреваниях подряд.
const BACKTRACK_DISTS: [f32; 3] = [3.2, 8.0, 16.0];
/// Шаг записи хлебных крошек и глубина истории (~60 м пройденного пути).
const CRUMB_STEP: f32 = 1.5;
const MAX_CRUMBS: usize = 40;
const TELEPORT_JUMP: f32 = 15.0;
/// Повтор прыжка в режиме возврата.
const JUMP_EVERY: Duration = Duration::from_millis(420);
const BJ_EVERY: Duration = Duration::from_millis(320);

/// Скан-коды W, A, S, D, левого Shift (спринт/перекат), пробела и левого Ctrl: игра читает скан-коды.
const KEYS: [u16; 5] = [0x11, 0x1E, 0x1F, 0x20, 0x2A];
const SHIFT: u16 = 0x2A;
const SPACE: u16 = 0x39;
const CTRL: u16 = 0x1D;
/// Какие из KEYS сейчас зажаты автоходом (биты по порядку KEYS); нужно, чтобы отпустить их при выходе.
static HELD: AtomicU8 = AtomicU8::new(0);

/// INPUT с KEYBDINPUT: 40 байт, как у MOUSEINPUT в aim.rs.
#[repr(C)]
struct KeyInput { kind: u32, _pad: u32, vk: u16, scan: u16, flags: u32, time: u32, _pad2: u32, extra: usize, _tail: u64 }

#[allow(clashing_extern_declarations)] // в aim.rs та же функция с INPUT мыши; различается только тип указателя
#[link(name = "user32")]
extern "system" { fn SendInput(n: u32, inputs: *const KeyInput, size: i32) -> u32; fn GetAsyncKeyState(key: i32) -> i16; }

fn key(scan: u16, down: bool) {
    let i = KeyInput { kind: 1, _pad: 0, vk: 0, scan, flags: 0x0008 | if down { 0 } else { 0x0002 }, time: 0, _pad2: 0, extra: 0, _tail: 0 };
    unsafe { SendInput(1, &i, std::mem::size_of::<KeyInput>() as i32); }
}

/// Зажимает ровно клавиши из `want` (W, A, S, D, Shift), остальные отпускает.
fn hold(want: [bool; 5]) {
    let (held, bits) = (HELD.load(Ordering::Relaxed), want.iter().enumerate().fold(0u8, |b, (i, &w)| b | (w as u8) << i));
    for (i, &k) in KEYS.iter().enumerate() {
        if (held ^ bits) >> i & 1 != 0 { key(k, want[i]); }
    }
    HELD.store(bits, Ordering::Relaxed);
}

/// Отпускает зажатые автоходом клавиши (при выходе из программы, чтобы W/Shift/Ctrl не остались зажаты).
pub fn release_all() {
    hold([false; 5]);
    key(CTRL, false);
    key(SPACE, false);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct KeyPulse {
    at_ms: u64,
    scan: u16,
    down: bool,
}

/// Неблокирующая очередь импульсов клавиш (`Ctrl`, `Space`, `Shift`) для 50 Гц цикла без `thread::sleep` (ADR-0007).
#[derive(Default)]
struct KeyPulseQueue {
    events: Vec<KeyPulse>,
    shift_busy_until: u64,
    resume_sprint: bool,
    ctrl_down: bool,
    space_down: bool,
}

impl KeyPulseQueue {
    fn enqueue_jump(&mut self, now_ms: u64) {
        self.events.push(KeyPulse { at_ms: now_ms, scan: SPACE, down: true });
        self.events.push(KeyPulse { at_ms: now_ms + 20, scan: SPACE, down: false });
    }

    fn enqueue_bj(&mut self, now_ms: u64) {
        self.events.push(KeyPulse { at_ms: now_ms, scan: CTRL, down: true });
        self.events.push(KeyPulse { at_ms: now_ms + 20, scan: SPACE, down: true });
        self.events.push(KeyPulse { at_ms: now_ms + 40, scan: SPACE, down: false });
        self.events.push(KeyPulse { at_ms: now_ms + 40, scan: CTRL, down: false });
    }

    fn enqueue_roll(&mut self, now_ms: u64, held_shift: bool, resume_sprint: bool) {
        if held_shift {
            self.events.push(KeyPulse { at_ms: now_ms, scan: SHIFT, down: false });
            self.events.push(KeyPulse { at_ms: now_ms + 20, scan: SHIFT, down: true });
            self.events.push(KeyPulse { at_ms: now_ms + 40, scan: SHIFT, down: false });
            self.shift_busy_until = now_ms + 60;
        } else {
            self.events.push(KeyPulse { at_ms: now_ms, scan: SHIFT, down: true });
            self.events.push(KeyPulse { at_ms: now_ms + 20, scan: SHIFT, down: false });
            self.shift_busy_until = now_ms + 40;
        }
        self.resume_sprint = resume_sprint;
    }

    fn enqueue_landing_slide(&mut self, now_ms: u64) {
        self.events.push(KeyPulse { at_ms: now_ms, scan: CTRL, down: true });
        self.events.push(KeyPulse { at_ms: now_ms + 180, scan: CTRL, down: false });
    }

    fn shift_busy(&self, now_ms: u64) -> bool {
        now_ms < self.shift_busy_until
    }

    fn poll(&mut self, now_ms: u64) -> Vec<(u16, bool)> {
        self.events.sort_by_key(|e| e.at_ms);
        let mut out = Vec::new();
        let mut rest = Vec::new();
        for ev in self.events.drain(..) {
            if ev.at_ms <= now_ms {
                if ev.scan == CTRL { self.ctrl_down = ev.down; }
                else if ev.scan == SPACE { self.space_down = ev.down; }
                out.push((ev.scan, ev.down));
            } else {
                rest.push(ev);
            }
        }
        self.events = rest;
        if self.resume_sprint && self.shift_busy_until > 0 && now_ms >= self.shift_busy_until {
            self.resume_sprint = false;
            self.shift_busy_until = 0;
            out.push((SHIFT, true));
        }
        out
    }

    fn abort(&mut self) -> Vec<(u16, bool)> {
        self.events.clear();
        self.shift_busy_until = 0;
        self.resume_sprint = false;
        // Release only keys this queue actually pressed; sending key-up while idle breaks Ctrl+Shift / Win+Space layout switching.
        let mut out = Vec::new();
        if std::mem::take(&mut self.ctrl_down) { out.push((CTRL, false)); }
        if std::mem::take(&mut self.space_down) { out.push((SPACE, false)); }
        out
    }
}

fn abort_pulses(pulses: &mut KeyPulseQueue) {
    for (scan, down) in pulses.abort() {
        key(scan, down);
    }
}

fn flush_pulses(pulses: &mut KeyPulseQueue, now_ms: u64) {
    for (scan, down) in pulses.poll(now_ms) {
        key(scan, down);
        if scan == SHIFT {
            if down {
                HELD.fetch_or(1 << 4, Ordering::Relaxed);
            } else {
                HELD.fetch_and(!(1 << 4), Ordering::Relaxed);
            }
        }
    }
}

fn hold_with_pulses(mut want: [bool; 5], pulses: &KeyPulseQueue, now_ms: u64) {
    if pulses.shift_busy(now_ms) {
        want[4] = (HELD.load(Ordering::Relaxed) >> 4) & 1 != 0;
    }
    hold(want);
}

/// История реальных позиций игрока («хлебные крошки») для гарантированного выхода назад из тупиков.
struct Breadcrumbs {
    pts: VecDeque<[f32; 3]>,
}

impl Breadcrumbs {
    fn new() -> Self { Self { pts: VecDeque::with_capacity(MAX_CRUMBS) } }
    fn clear(&mut self) { self.pts.clear(); }

    /// Записывает точку каждые CRUMB_STEP м; при телепорте (смена зоны/респавн) сбрасывает след.
    fn push(&mut self, p: [f32; 3]) {
        if let Some(&last) = self.pts.back() {
            if dxz(last, p) > TELEPORT_JUMP || (last[1] - p[1]).abs() > TELEPORT_JUMP {
                self.pts.clear();
                self.pts.push_back(p);
                return;
            }
            if d3(last, p) < CRUMB_STEP { return; }
        }
        self.pts.push_back(p);
        while self.pts.len() > MAX_CRUMBS { self.pts.pop_front(); }
    }

    /// Извлекает путь возврата назад длиной ~`target_dist` м, срезая тупиковый хвост из истории,
    /// чтобы повторная эскалация уводила ещё дальше назад, а не зацикливалась в тупике.
    fn take_backtrack(&mut self, from: [f32; 3], target_dist: f32) -> Vec<[f32; 3]> {
        let mut out = Vec::new();
        let mut prev = from;
        let mut acc = 0.0f32;
        while let Some(pt) = self.pts.pop_back() {
            if out.is_empty() && dxz(from, pt) < 1.2 && (from[1] - pt[1]).abs() < 1.2 {
                continue;
            }
            acc += d3(prev, pt);
            prev = pt;
            out.push(pt);
            if acc >= target_dist { break; }
        }
        out
    }
}

/// 360°-скан PhysX (12 лучей каждые 30° на уровне пояса и груди): выбирает самое открытое направление выхода.
fn best_open_dir(geom: Option<&Geometry>, player: [f32; 3], prefer: Option<[f32; 2]>) -> [f32; 2] {
    let pref = prefer.and_then(|v| {
        let l = v[0].hypot(v[1]);
        (l > 1e-3).then(|| [v[0] / l, v[1] / l])
    });
    let Some(g) = geom else { return pref.unwrap_or([0.0, 1.0]); };
    let probe_len = 12.0f32;
    let mut best_dir = pref.unwrap_or([0.0, 1.0]);
    let mut best_score = -1.0f32;
    for k in 0..12 {
        let (s, c) = ((k as f32) * 30.0).to_radians().sin_cos();
        let d = [c, s];
        let cast = |y: f32| {
            let a = [player[0], player[1] + y, player[2]];
            let b = [a[0] + d[0] * probe_len, a[1], a[2] + d[1] * probe_len];
            g.raycast(a, b).map_or(probe_len, |t| t * probe_len)
        };
        // H9.2a: проверяем все 4 высоты (колено +0.35, пояс +0.55, грудь +1.15, голова +1.65),
        // чтобы не заклиниваться под наклонным козырьком лестницы.
        let clear = cast(0.35).min(cast(0.55)).min(cast(1.15)).min(cast(1.65));
        let bias = pref.map_or(0.0, |p| (d[0] * p[0] + d[1] * p[1]) * 1.5);
        let score = clear + bias;
        if score > best_score {
            best_score = score;
            best_dir = d;
        }
    }
    best_dir
}

/// Истинный тупик по PhysX: во всём переднем секторе `±60°` к цели (5 лучей каждые 30°)
/// на уровне груди (`+1,15 м`) нет прохода длиннее 2,5 м (исключает дверные косяки, колонны и низкие перила).
fn is_dead_end(geom: Option<&Geometry>, player: [f32; 3], to_goal: [f32; 2]) -> bool {
    let Some(g) = geom else { return false };
    let len = to_goal[0].hypot(to_goal[1]);
    if len < 1e-3 { return false; }
    let fwd = [to_goal[0] / len, to_goal[1] / len];
    let probe = 2.5f32;
    let origin = [player[0], player[1] + 1.15, player[2]];
    [-60.0f32, -30.0, 0.0, 30.0, 60.0].into_iter().all(|deg| {
        let d = crate::walk_core::rot_right(fwd, deg);
        let end = [origin[0] + d[0] * probe, origin[1], origin[2] + d[1] * probe];
        g.raycast(origin, end).is_some()
    })
}

/// Состояние активного возврата из тупика.
struct Backtrack {
    pts: Vec<[f32; 3]>,
    idx: usize,
    started: Instant,
    stuck_since: Option<Instant>,
    escape: Option<([f32; 2], Instant)>,
    escaped_idx: Option<usize>,
    trail: VecDeque<(Instant, [f32; 3])>,
}

/// Тип интерактивного механизма, мешающего пройти дальше (кнопка двери или терминал `[X]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UnblockKind {
    InteractX,
}

/// Цель для разблокировки прохода (плита, кнопка двери, пульт лифта, терминал).
struct UnblockTarget {
    pos: [f32; 3],
    kind: UnblockKind,
    label: String,
    started: Instant,
    arrived_at: Option<Instant>,
    taps: u8,
}

const UNBLOCK_RADIUS: f32 = 10.0;
const UNBLOCK_TTL: Duration = Duration::from_secs(25);
const UNBLOCK_TIMEOUT: Duration = Duration::from_millis(2500);

/// Ищет ближайшую кнопку или терминал (`[X]`) в радиусе `UNBLOCK_RADIUS` на текущем этаже (с прямой видимостью по PhysX).
/// Напольные нажимные плиты Орокин (секретные комнаты с лутом) пропускаются, чтобы не уводить с основного маршрута.
fn find_unblock_target(objects: &[crate::Object], catalog: &[crate::Object], player: [f32; 3], geom: Option<&Geometry>, tried: &[([f32; 3], Instant)], now: Instant) -> Option<UnblockTarget> {
    let mut best: Option<(u8, f32, [f32; 3], UnblockKind, String)> = None;
    for o in objects.iter().chain(catalog.iter()) {
        let d = dxz(o.pos, player);
        if d > UNBLOCK_RADIUS || (o.pos[1] - player[1]).abs() > 3.5 { continue; }
        if tried.iter().any(|(tp, at)| now.saturating_duration_since(*at) < UNBLOCK_TTL && d3(*tp, o.pos) < 2.5) {
            continue;
        }
        let low = o.kind.to_ascii_lowercase();
        if low.contains("pickup") || low.contains("ammo") || low.contains("locker")
            || low.contains("crate") || low.contains("zipline") || low.contains("turret")
            || low.contains("rampart") || low.contains("revive") || low.contains("capture")
            || low.contains("jump") || low.contains("bridge") || low.contains("teleport")
            || low.contains("markerinfo") || low.contains("lensflare") || low.ends_with("deco")
        {
            continue;
        }
        let has_cat = |c: &str| o.categories.iter().any(|x| x == c);
        let has_h = |h: &str| o.hierarchy.iter().any(|x| x == h);
        let cand = if has_cat("interaction") || has_cat("door_control") || has_h("CipherAction") {
            Some((1u8, UnblockKind::InteractX))
        } else {
            None
        };
        let Some((prio, kind)) = cand else { continue };
        if geom.is_some_and(|g| g.blocked([player[0], player[1] + 1.0, player[2]], [o.pos[0], o.pos[1] + 0.6, o.pos[2]])) {
            continue;
        }
        if best.as_ref().is_none_or(|b| (prio, d) < (b.0, b.1)) {
            best = Some((prio, d, o.pos, kind, o.kind.clone()));
        }
    }
    best.map(|(_, _, pos, kind, label)| UnblockTarget {
        pos, kind, label, started: now, arrived_at: None, taps: 0,
    })
}

/// Свежий контекст игрока и камеры для тика возврата (не зависит от валидности текущего `ROUTE`).
struct LiveCtx {
    player: [f32; 3],
    matrix: [f32; 16],
    size: [f32; 2],
    basis: ([f32; 2], [f32; 2]),
    geom: Option<Arc<Geometry>>,
    grounded: bool,
    ceil_above: bool,
}

fn live_ctx(shared: &RwLock<Shared>, vy: f32) -> Option<LiveCtx> {
    let snap = shared.read().unwrap().snapshot.clone()?;
    if snap.hidden || snap.updated.elapsed() > Duration::from_secs(1) || !crate::aim::game_focused(snap.pid) { return None; }
    let player = crate::LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
    let matrix = crate::LIVE.read().unwrap().unwrap_or(snap.matrix);
    let basis = crate::route::radar_basis(&matrix)?;
    let nav_ground = crate::router::NAV.read().unwrap().as_ref()
        .and_then(|n| n.ground(player[0], player[2], player[1]));
    let geom = crate::router::COLLISION.read().unwrap().clone().or_else(|| crate::router::GEOM.read().unwrap().clone());
    let grounded = is_grounded(geom.as_deref(), nav_ground, player, vy);
    let ceil_above = geom.as_deref().is_some_and(|g| {
        g.blocked([player[0], player[1] + 1.2, player[2]], [player[0], player[1] + 3.2, player[2]])
    });
    Some(LiveCtx {
        player, matrix, size: [snap.rect[2] as f32, snap.rect[3] as f32], basis, geom, grounded, ceil_above,
    })
}

#[cfg(test)]
fn adaptive_lookahead(speed: f32) -> f32 {
    crate::walk_core::adaptive_lookahead(speed, tune())
}

#[cfg(test)]
fn nearest(pts: &[[f32; 3]], p: [f32; 3]) -> Option<(usize, f32)> {
    nearest_forward(pts, p, None).map(|(s, t, _)| (s, t))
}

fn visit(p: [f32; 3]) {
    let mut v = VISITED.lock().unwrap();
    if !v.iter().any(|q| dxz(*q, p) < VISITED_R) {
        v.push(p);
        crate::router::notify_dirty();
    }
}

pub fn active() -> bool { WALK.lock().unwrap().on }

/// Зафиксированный участок маршрута для бота, синхронизированный по `route.generation`
/// без слепого притягивания `pts[0] = player` сквозь стены (ADR-0005).
#[derive(Clone)]
struct LockedLeg {
    pts: Vec<[f32; 3]>,
    jumps: Vec<bool>,
    stop: [f32; 3],
    label: Option<&'static str>,
    mark_visited: bool,
    avoid_gen: u64,
    route_gen: u64,
}

impl LockedLeg {
    fn from_route(route: &crate::router::Route, player: [f32; 3], geom: Option<&Geometry>, avoid_gen: u64) -> Option<Self> {
        let (leg, stop) = (route.legs.first()?, route.stops.first()?.pos);
        if leg.pts.len() < 2 { return None; }
        let mut pts = leg.pts.clone();
        let mut jumps = leg.jumps.clone();
        // Отбрасываем начальные не-прыжковые опорные точки вплотную к игроку или позади него,
        // только если объём приподнятой ходовой капсулы `player → p2` полностью чист по `Static World Collision`.
        while pts.len() >= 3 && !jumps[0] && !jumps[1] {
            let p1 = pts[1];
            let p2 = pts[2];
            let d1 = dxz(player, p1);
            let vx = p1[0] - player[0];
            let vz = p1[2] - player[2];
            let fx = p2[0] - p1[0];
            let fz = p2[2] - p1[2];
            let behind = d1 < 8.0 && (vx * fx + vz * fz) < 0.0;
            let clear = geom.is_none_or(|g| g.corridor_sweep(player, p2, 0.36).is_none());
            if ((d1 < 1.5 || behind) && clear) || (d1 < 1.2 && behind) {
                pts.remove(1);
                jumps.remove(0);
            } else {
                break;
            }
        }
        // Запрещаем слепо ставить `pts[0] = player`, если отрезок `player → pts[1]` режет стену/угол.
        if !jumps[0] && pts.len() >= 2 && geom.is_none_or(|g| g.corridor_sweep(player, pts[1], 0.36).is_none()) {
            pts[0] = player;
        }
        Some(Self {
            pts,
            jumps,
            stop,
            label: route.label,
            mark_visited: route.mark_visited,
            avoid_gen,
            route_gen: route.generation,
        })
    }

    fn should_refresh(
        &self,
        live_stop: [f32; 3],
        live_label: Option<&'static str>,
        player: [f32; 3],
        grounded: bool,
        avoid_gen: u64,
        avoid: &[[f32; 3]],
        avoid_r: f32,
        goal_drift_max: f32,
        off_path_max: f32,
    ) -> bool {
        if self.label != live_label { return true; }
        // В полёте (Bullet Jump / Air Roll) не перестраиваем участок, чтобы не поймать откат к точке отталкивания.
        if !grounded { return false; }
        let drift = d3(self.stop, live_stop);
        if drift > goal_drift_max { return true; }
        // Вплотную к движущейся цели обновляем раньше, чтобы точно навестись на неё.
        if dxz(player, self.stop) < 8.0 && drift > 2.5 { return true; }
        // Реагируем только на НОВУЮ зону тупика (сменилось поколение `avoid_gen`), чтобы не обновлять участок 50 Гц.
        if avoid_gen != self.avoid_gen
            && !avoid.is_empty()
            && self.pts.iter().any(|&q| dxz(q, player) < 25.0 && avoid.iter().any(|&a| d3(q, a) < avoid_r))
        {
            return true;
        }
        // Если игрок уже у конца зафиксированной ломаной, но реальная цель ещё далеко — сразу обновляем.
        if let Some(&last_pt) = self.pts.last() {
            if dxz(player, last_pt) < 2.5 && dxz(player, live_stop) > 3.5 {
                return true;
            }
        }
        // Если игрок сильно сошёл с зафиксированной ломаной (например, упал с балкона) — перестраиваем.
        let min_d = self.pts.windows(2).map(|w| {
            let (a, b) = (w[0], w[1]);
            let (dx, dz) = (b[0] - a[0], b[2] - a[2]);
            let l2 = dx * dx + dz * dz;
            let t = if l2 > 1e-9 { (((player[0] - a[0]) * dx + (player[2] - a[2]) * dz) / l2).clamp(0.0, 1.0) } else { 0.0 };
            (player[0] - a[0] - t * dx).hypot(player[2] - a[2] - t * dz)
        }).fold(f32::MAX, f32::min);
        min_d > off_path_max
    }
}

/// Снимок живой сцены и активного участка маршрута, передаваемый в единое `Movement Core` (`WalkEngine::tick`).
struct LiveFrame {
    player: [f32; 3],
    matrix: [f32; 16],
    size: [f32; 2],
    basis: ([f32; 2], [f32; 2]),
    nav: Option<Arc<crate::nav::Nav>>,
    geom: Option<Arc<Geometry>>,
    grounded: bool,
    pts: Vec<[f32; 3]>,
    jumps: Vec<bool>,
    stop: [f32; 3],
    stop_dist: f32,
    stop_dy: f32,
    capturing: bool,
    extracting: bool,
    mark_visited: bool,
    label: Option<&'static str>,
}

fn capture_live_frame(
    shared: &RwLock<Shared>,
    tp: TuneParams,
    vy: f32,
    engine: &mut WalkEngine,
    locked_leg: &mut Option<LockedLeg>,
    last_route_gen: &mut u64,
    combat_close_melee: &mut Option<([f32; 3], [f32; 3], [f32; 16], [f32; 2])>,
) -> Option<LiveFrame> {
    *combat_close_melee = None;
    let snap = shared.read().unwrap().snapshot.clone()?;
    if snap.hidden || snap.updated.elapsed() > Duration::from_secs(1) || !crate::aim::game_focused(snap.pid) { return None; }
    let player = crate::LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
    let matrix = crate::LIVE.read().unwrap().unwrap_or(snap.matrix);
    let basis = crate::route::radar_basis(&matrix)?;
    let route = crate::router::ROUTE.read().unwrap().clone()?;
    let (live_leg, live_stop) = (route.legs.first()?, route.stops.first()?.pos);
    if route.mark_visited && VISITED.lock().unwrap().iter().any(|q| dxz(*q, live_stop) < VISITED_R) {
        *locked_leg = None;
        engine.reset_leg();
        return None;
    }
    let nav = crate::router::NAV.read().unwrap().clone();
    let nav_ground = nav.as_ref().and_then(|n| n.ground(player[0], player[2], player[1]));
    let geom = crate::router::COLLISION.read().unwrap().clone().or_else(|| crate::router::GEOM.read().unwrap().clone());
    let dyn_obs_g = crate::router::DYNAMIC_OBSTACLES.read().unwrap().clone();
    let grounded = crate::walk_core::is_grounded_with_dynamic(geom.as_deref(), &dyn_obs_g, nav_ground, player, vy);
    let live_stop_dist = dxz(live_stop, player);
    let live_stop_dy = (live_stop[1] - player[1]).abs();
    let interact_capture = route.label == Some("Захват: захватить [X]");
    let combat_target = matches!(route.label, Some("Захват: цель"))
        || route.label.is_some_and(|s| s.starts_with("Зачистка:") && !s.contains("эвакуация"));
    static CAPTURE_WAIT_SINCE: Mutex<Option<Instant>> = Mutex::new(None);
    if interact_capture && live_stop_dist < 4.0 && live_stop_dy < 2.5 {
        static LAST_INTERACT: Mutex<Option<Instant>> = Mutex::new(None);
        static LAST_CAP_REVIVE: Mutex<Option<Instant>> = Mutex::new(None);
        let wait_s = CAPTURE_WAIT_SINCE.lock().unwrap().get_or_insert_with(Instant::now).elapsed().as_secs_f32();
        let mut lcr = LAST_CAP_REVIVE.lock().unwrap();
        if wait_s >= 5.5 && lcr.is_none_or(|t| t.elapsed() > Duration::from_secs(12)) {
            // Если захват [X] не завершился за 7.5 с — варфрейм вероятно мёртв: держим [X] 2.2 с для самовозрождения.
            key(0x2D, true);
            std::thread::sleep(Duration::from_millis(2200));
            key(0x2D, false);
            *lcr = Some(Instant::now());
            *CAPTURE_WAIT_SINCE.lock().unwrap() = Some(Instant::now());
        } else {
            let mut li = LAST_INTERACT.lock().unwrap();
            if li.is_none_or(|t| t.elapsed() > Duration::from_millis(250)) {
                key(0x2D, true); // X
                std::thread::sleep(Duration::from_millis(120));
                key(0x2D, false);
                *li = Some(Instant::now());
            }
        }
    } else if !interact_capture {
        *CAPTURE_WAIT_SINCE.lock().unwrap() = None;
    }
    let arrive = if interact_capture { 1.85 } else if combat_target { 2.6 } else { ARRIVE };
    if live_stop_dist < arrive && live_stop_dy < ARRIVE_DY {
        if route.mark_visited { visit(live_stop); }
        if combat_target {
            *combat_close_melee = Some((player, live_stop, matrix, [snap.rect[2] as f32, snap.rect[3] as f32]));
        }
        *locked_leg = None;
        engine.reset_leg();
        return None;
    }
    let avoid = active_avoid_zones();
    let avoid_gen = AVOID_GEN.load(Ordering::Relaxed);
    let need_refresh = locked_leg.as_ref().is_none_or(|ll| {
        (route.mode == crate::router::RouteMode::Static && route.generation != 0 && ll.route_gen != route.generation && grounded)
            || ll.should_refresh(live_stop, route.label, player, grounded, avoid_gen, &avoid, tp.avoid_radius, tp.route_lock_drift, tp.route_lock_off_path)
    });
    if need_refresh {
        if dxz(live_leg.pts[0], player) > 16.0 {
            if locked_leg.is_none() {
                return None;
            }
        } else {
            *locked_leg = LockedLeg::from_route(&route, player, geom.as_deref(), avoid_gen);
            engine.reset_leg();
            if route.generation != 0 && *last_route_gen != route.generation {
                *last_route_gen = route.generation;
                engine.counters.route_refreshes += 1;
            }
        }
    }
    let active_leg = locked_leg.as_ref()?;
    let extracting = matches!(active_leg.label, Some("Эвакуация" | "Захват: эвакуация" | "Зачистка: эвакуация"));
    Some(LiveFrame {
        player,
        matrix,
        size: [snap.rect[2] as f32, snap.rect[3] as f32],
        basis,
        nav,
        geom,
        grounded,
        pts: active_leg.pts.clone(),
        jumps: active_leg.jumps.clone(),
        stop: live_stop,
        stop_dist: live_stop_dist,
        stop_dy: live_stop_dy,
        capturing: interact_capture && live_stop_dist < 5.0,
        extracting,
        mark_visited: active_leg.mark_visited,
        label: active_leg.label,
    })
}

pub fn start(shared: Arc<RwLock<Shared>>) {
    std::thread::spawn(move || {
        let boot = Instant::now();
        let (mut last_key, mut was_down, mut was_on) = (0, false, false);
        let mut engine = WalkEngine::new();
        let mut camera = CameraArbiter::new();
        let mut prev_cam_vel = [0.0f32; 2];
        let mut last_cam_step_ms = 0u64;
        let mut last_route_gen = 0u64;
        let mut last_combat_melee = None::<Instant>;
        let mut prev_live_pos = None::<([f32; 3], Instant)>;
        let mut trail: VecDeque<(Instant, [f32; 3])> = VecDeque::new();
        let mut crumbs = Breadcrumbs::new();
        let mut backtrack: Option<Backtrack> = None;
        let mut locked_leg: Option<LockedLeg> = None;
        let mut unblock: Option<UnblockTarget> = None;
        let mut tried_unblocks: Vec<([f32; 3], Instant)> = Vec::new();
        let (mut deadend_attempts, mut last_deadend) = (0u8, None::<[f32; 3]>);
        let (mut stuck_since, mut no_route_since, mut target) = (None::<Instant>, None::<Instant>, None::<[f32; 3]>);
        let (mut last_label, mut prog_anchor, mut last_progress_at) = (None::<&'static str>, None::<[f32; 3]>, Instant::now());
        let (mut capturing_since, mut last_revive_try) = (None::<Instant>, None::<Instant>);
        let mut was_stuck = false;
        let mut pulses = KeyPulseQueue::default();
        loop {
            std::thread::sleep(Duration::from_millis(20));
            let now = Instant::now();
            let now_ms = boot.elapsed().as_millis() as u64;
            flush_pulses(&mut pulses, now_ms);
            let tp = tune();
            let cfg = {
                let mut g = WALK.lock().unwrap();
                let down = g.key != 0 && unsafe { GetAsyncKeyState(g.key as i32) } < 0;
                if g.key == last_key && down && !was_down { g.on = !g.on; }
                (last_key, was_down) = (g.key, down);
                *g
            };
            if cfg.on && !was_on {
                VISITED.lock().unwrap().clear();
                clear_avoid_zones();
                crumbs.clear();
                CRUMBS_SNAP.write().unwrap().clear();
                backtrack = None;
                locked_leg = None;
                unblock = None;
                tried_unblocks.clear();
                engine.reset_all();
                camera.reset();
                (deadend_attempts, last_deadend, was_stuck) = (0, None, false);
            }
            was_on = cfg.on;
            if !cfg.on {
                abort_pulses(&mut pulses);
                hold([false; 5]);
                engine.reset_all();
                camera.reset();
                prev_cam_vel = [0.0, 0.0];
                last_cam_step_ms = 0;
                prev_live_pos = None;
                (trail, stuck_since) = (VecDeque::new(), None);
                (last_label, prog_anchor, last_progress_at) = (None, None, now);
                (capturing_since, last_revive_try) = (None, None);
                backtrack = None;
                locked_leg = None;
                unblock = None;
                (deadend_attempts, last_deadend, was_stuck) = (0, None, false);
                if let Ok(mut st) = STATUS.lock() { st.clear(); }
                *TELEMETRY.write().unwrap() = Some(Telemetry { counters: engine.counters, ..Telemetry::default() });
                continue;
            }

            // Режим активации найденного механизма (кнопка двери, терминал/пульт `[X]`).
            if let Some(ut) = unblock.as_mut() {
                let Some(ctx) = live_ctx(&shared, 0.0) else {
                    hold([false; 5]);
                    continue;
                };
                let dist = dxz(ctx.player, ut.pos);
                let dy = (ut.pos[1] - ctx.player[1]).abs();
                let mut done = ut.started.elapsed() > UNBLOCK_TIMEOUT;
                let mut u_keys = [false; 5];
                let u_action = match ut.kind {
                    UnblockKind::InteractX => "Терминал [X]",
                };
                if !done {
                    let aiming = crate::aim::LAST_MOVE.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_millis(180));
                    if aiming {
                        camera.on_aim_active(now_ms);
                    } else if cfg.parkour {
                        let eye = [ctx.player[0], ctx.player[1] + crate::aim::HEAD, ctx.player[2]];
                        let look = [ut.pos[0], ut.pos[1] + crate::aim::HEAD * 0.7, ut.pos[2]];
                        let (cs, _) = camera.step_toward_point(&ctx.matrix, eye, look, 0.02, now_ms, ctx.size[1], false);
                        if cs.dx_px != 0 || cs.dy_px != 0 {
                            crate::aim::move_mouse(cs.dx_px, cs.dy_px);
                        }
                    }
                    match ut.kind {
                        UnblockKind::InteractX => {
                            if dist < 2.2 && dy < 2.5 {
                                hold([false; 5]);
                                let at = *ut.arrived_at.get_or_insert(now);
                                if ut.taps == 0 || (ut.taps == 1 && at.elapsed() >= Duration::from_millis(300)) {
                                    key(0x2D, true); // X
                                    std::thread::sleep(Duration::from_millis(60));
                                    key(0x2D, false);
                                    ut.taps += 1;
                                }
                                if ut.taps >= 2 && at.elapsed() >= Duration::from_millis(550) { done = true; }
                            } else {
                                let raw = [ut.pos[0] - ctx.player[0], ut.pos[2] - ctx.player[2]];
                                let (steered, cb) = avoid_obstacles(ctx.geom.as_deref(), ctx.player, raw, !ctx.grounded, tp.bj_shoulder, tp.wall_strafe_gain, &mut engine.prev_steer);
                                let [w, a, s_, d] = keys_for(crate::route::to_radar(ctx.basis, steered[0], steered[1]));
                                u_keys = [w, a, s_, d, cfg.sprint && dist > 2.5 && !cb];
                                hold(u_keys);
                            }
                        }
                    }
                    if let Ok(mut st) = STATUS.lock() {
                        *st = format!("{u_action}: {} ({dist:.1} м)", ut.label);
                    }
                }
                if done {
                    tried_unblocks.retain(|(_, at)| now.saturating_duration_since(*at) < UNBLOCK_TTL);
                    tried_unblocks.push((ut.pos, now));
                    unblock = None;
                    locked_leg = None;
                    engine.reset_for_backtrack(false);
                    (stuck_since, was_stuck) = (None, false);
                    (prog_anchor, last_progress_at) = (None, now);
                    trail.clear();
                } else {
                    *TELEMETRY.write().unwrap() = Some(Telemetry {
                        action: u_action.into(),
                        grounded: ctx.grounded,
                        keys: u_keys,
                        goal: Some(ut.pos),
                        stop_dist: dist,
                        stop_dy: dy,
                        counters: engine.counters,
                        ..Telemetry::default()
                    });
                }
                continue;
            }

            // Режим возврата из тупика: ведём персонажа назад по хлебным крошкам (или в самый открытый проход 360°),
            // пока не выйдем на открытое место, где роутер уже перестроит путь в обход штрафной зоны.
            if let Some(bt) = backtrack.as_mut() {
                let (bt_spd, bt_vy) = bt.trail.iter().rev().find(|(t, _)| now - *t >= Duration::from_millis(100))
                    .and_then(|(t, pos)| bt.trail.back().map(|(t1, p1)| {
                        let dt = (*t1 - *t).as_secs_f32();
                        if dt > 0.02 { (dxz(*p1, *pos) / dt, (p1[1] - pos[1]) / dt) } else { (0.0, 0.0) }
                    })).unwrap_or((0.0, 0.0));
                let Some(ctx) = live_ctx(&shared, bt_vy) else {
                    abort_pulses(&mut pulses);
                    hold([false; 5]);
                    continue;
                };
                while bt.idx < bt.pts.len()
                    && dxz(ctx.player, bt.pts[bt.idx]) < 1.8
                    && (bt.pts[bt.idx][1] - ctx.player[1]).abs() < 2.5
                {
                    bt.idx += 1;
                    bt.stuck_since = None;
                }
                if bt.escape.is_some_and(|(_, until)| now >= until) {
                    bt.escape = None;
                }
                let live_label_now = crate::router::ROUTE.read().unwrap().as_ref().and_then(|r| r.label);
                let bt_phase_switched = live_label_now.is_some() && last_label.is_some() && live_label_now != last_label;
                if bt_phase_switched || (bt.idx >= bt.pts.len() && bt.escape.is_none()) || bt.started.elapsed() > BACKTRACK_MAX_TIME {
                    backtrack = None;
                    locked_leg = None;
                    engine.reset_for_backtrack(false);
                    (stuck_since, was_stuck) = (None, false);
                    (prog_anchor, last_progress_at) = (None, now);
                    trail.clear();
                    continue;
                }
                let aiming = crate::aim::LAST_MOVE.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_millis(180));
                if ctx.grounded {
                    engine.on_backtrack_grounded(now_ms);
                }
                let mut bt_keys = [false; 5];
                let mut bt_action = "Возврат";
                let mut bt_goal = None;
                // Запланированный Double Jump после вертикального Pit-Escape BJ срабатывает даже в режиме `bt.escape`.
                if engine.take_scheduled_double_jump(now_ms) {
                    pulses.enqueue_jump(now_ms);
                    flush_pulses(&mut pulses, now_ms);
                    bt_action = "Возврат DJ";
                }
                if let Some((edir, _)) = bt.escape {
                    let [w, a, s_, d] = keys_for(crate::route::to_radar(ctx.basis, edir[0] * 3.0, edir[1] * 3.0));
                    bt_keys = [w, a, s_, d, cfg.sprint];
                    hold_with_pulses(bt_keys, &pulses, now_ms);
                    // H9.2: поворачиваем камеру вдоль вектора выхода, чтобы не упираться в тот же уступ спиной.
                    if cfg.parkour && !aiming {
                        let eye = [ctx.player[0], ctx.player[1] + crate::aim::HEAD, ctx.player[2]];
                        let look = [ctx.player[0] + edir[0] * 6.0, ctx.player[1] + crate::aim::HEAD, ctx.player[2] + edir[1] * 6.0];
                        let (cs, _) = camera.step_toward_point_tuned(&ctx.matrix, eye, look, 0.02, now_ms, ctx.size[1], false, tp);
                        if cs.dx_px != 0 || cs.dy_px != 0 {
                            crate::aim::move_mouse(cs.dx_px, cs.dy_px);
                        }
                    }
                    if bt_action == "Возврат" { bt_action = "Обход 360°"; }
                    if let Ok(mut st) = STATUS.lock() {
                        *st = format!("Выход из тупика (360° обход) · попытка {}", deadend_attempts);
                    }
                } else if bt.idx < bt.pts.len() {
                    let pt = bt.pts[bt.idx];
                    bt_goal = Some(pt);
                    let raw_xz = [pt[0] - ctx.player[0], pt[2] - ctx.player[2]];
                    let (steered_xz, close_block) = avoid_obstacles(ctx.geom.as_deref(), ctx.player, raw_xz, !ctx.grounded, tp.bj_shoulder, tp.wall_strafe_gain, &mut engine.prev_steer);
                    let [w, a, s_, d] = keys_for(crate::route::to_radar(ctx.basis, steered_xz[0], steered_xz[1]));
                    bt_keys = [w, a, s_, d, cfg.sprint && !close_block];
                    hold_with_pulses(bt_keys, &pulses, now_ms);
                    let dy = pt[1] - ctx.player[1];
                    let steer = cfg.parkour && !aiming;
                    let mut aligned = false;
                    if aiming {
                        camera.on_aim_active(now_ms);
                    } else if steer {
                        let eye = [ctx.player[0], ctx.player[1] + crate::aim::HEAD, ctx.player[2]];
                        let look = [pt[0], pt[1] + if dy > 1.2 { 1.4 } else { crate::aim::HEAD }, pt[2]];
                        let (cs, ok) = camera.step_toward_point(&ctx.matrix, eye, look, 0.02, now_ms, ctx.size[1], dy > 1.2);
                        if cs.dx_px != 0 || cs.dy_px != 0 {
                            crate::aim::move_mouse(cs.dx_px, cs.dy_px);
                        }
                        aligned = ok;
                    }
                    if dy > 1.2 {
                        if steer && aligned && ctx.grounded && !ctx.ceil_above && now_ms.saturating_sub(engine.last_bj_ms) > BJ_EVERY.as_millis() as u64 {
                            pulses.enqueue_bj(now_ms);
                            flush_pulses(&mut pulses, now_ms);
                            engine.trigger_pit_escape_bj(now_ms, tp);
                            bt_action = "Возврат BJ";
                        } else if !ctx.ceil_above && now_ms.saturating_sub(engine.last_jump_ms) > JUMP_EVERY.as_millis() as u64 {
                            pulses.enqueue_jump(now_ms);
                            flush_pulses(&mut pulses, now_ms);
                            engine.record_external_jump(now_ms);
                        }
                    }
                    bt.trail.push_back((now, ctx.player));
                    while bt.trail.front().is_some_and(|f| now - f.0 > STUCK_WINDOW) { bt.trail.pop_front(); }
                    let bt_full = bt.trail.front().is_some_and(|f| now - f.0 >= STUCK_WINDOW * 9 / 10);
                    let bt_stuck = [w, a, s_, d].iter().any(|&k| k)
                        && bt_full
                        && bt.trail.front().is_some_and(|f| dxz(f.1, ctx.player) < STUCK_MOVE);
                    let bt_stuck_for = if bt_stuck { bt.stuck_since.get_or_insert(now).elapsed() } else { bt.stuck_since = None; Duration::ZERO };
                    if bt_stuck_for >= BACKTRACK_STUCK {
                        let edir = best_open_dir(ctx.geom.as_deref(), ctx.player, Some([-raw_xz[0], -raw_xz[1]]));
                        bt.escape = Some((edir, now + ESCAPE_DUR));
                        if !ctx.ceil_above && now_ms.saturating_sub(engine.last_jump_ms) > JUMP_EVERY.as_millis() as u64 {
                            pulses.enqueue_jump(now_ms);
                            flush_pulses(&mut pulses, now_ms);
                            engine.record_external_jump(now_ms);
                        }
                        if bt.escaped_idx == Some(bt.idx) {
                            bt.idx = (bt.idx + 1).min(bt.pts.len());
                        } else {
                            bt.escaped_idx = Some(bt.idx);
                        }
                        bt.stuck_since = None;
                        bt.trail.clear();
                    }
                    let rem_pts = bt.pts.len().saturating_sub(bt.idx);
                    let mut rem_dist = dxz(ctx.player, pt);
                    if bt.idx < bt.pts.len() {
                        for win in bt.pts[bt.idx..].windows(2) { rem_dist += dxz(win[0], win[1]); }
                    }
                    if let Ok(mut st) = STATUS.lock() {
                        *st = format!("Возврат из тупика · попытка {} · осталось {} ({:.0} м)", deadend_attempts, rem_pts, rem_dist);
                    }
                }
                *TELEMETRY.write().unwrap() = Some(Telemetry {
                    action: bt_action.into(),
                    backtracking: true,
                    deadend_attempts,
                    speed: bt_spd,
                    vy: bt_vy,
                    grounded: ctx.grounded,
                    ceil_above: ctx.ceil_above,
                    aiming,
                    keys: bt_keys,
                    goal: bt_goal,
                    counters: engine.counters,
                    ..Telemetry::default()
                });
                continue;
            }

            // Горизонтальная, вертикальная скорости и вектор `vel` игрока в мировых координатах (за ~100 мс).
            let (vel, speed, vy) = trail.iter().rev().find(|(t, _)| now - *t >= Duration::from_millis(100))
                .and_then(|(t, pos)| trail.back().map(|(t1, p1)| {
                    let dt = (*t1 - *t).as_secs_f32();
                    if dt > 0.02 {
                        let vx = (p1[0] - pos[0]) / dt;
                        let vy = (p1[1] - pos[1]) / dt;
                        let vz = (p1[2] - pos[2]) / dt;
                        ([vx, vy, vz], vx.hypot(vz), vy)
                    } else { ([0.0; 3], 0.0, 0.0) }
                })).unwrap_or(([0.0; 3], 0.0, 0.0));
            let mut combat_close_melee = None;
            let Some(frame) = capture_live_frame(&shared, tp, vy, &mut engine, &mut locked_leg, &mut last_route_gen, &mut combat_close_melee) else {
                abort_pulses(&mut pulses);
                hold([false; 5]);
                if let Some((pl, tgt, mat, size)) = combat_close_melee {
                    // Вплотную к живой цели/врагу: отдаём приоритет ближнему бою [E] (не перебиваем комбо выстрелом ЛКМ).
                    crate::aim::set_nav_priority(Duration::from_millis(260));
                    if cfg.parkour {
                        let eye = [pl[0], pl[1] + crate::aim::HEAD, pl[2]];
                        let look = [tgt[0], tgt[1] + 1.1, tgt[2]];
                        let (cs, _) = camera.step_toward_point_tuned(&mat, eye, look, 0.02, now_ms, size[1], false, tp);
                        if cs.dx_px != 0 || cs.dy_px != 0 {
                            crate::aim::move_mouse(cs.dx_px, cs.dy_px);
                        }
                    }
                    let melee_dist = dxz(pl, tgt);
                    let m_keys = if melee_dist > 0.35 {
                        if let Some(basis) = crate::route::radar_basis(&mat) {
                            let [w, a, s_, d] = keys_for(crate::route::to_radar(basis, tgt[0] - pl[0], tgt[2] - pl[2]));
                            [w, a, s_, d, cfg.sprint]
                        } else { [false; 5] }
                    } else { [false; 5] };
                    hold(m_keys);
                    if last_combat_melee.is_none_or(|t| t.elapsed() >= Duration::from_millis(180)) {
                        key(0x12, true); // E — быстрый удар ближнего боя
                        std::thread::sleep(Duration::from_millis(35));
                        key(0x12, false);
                        last_combat_melee = Some(Instant::now());
                    }
                    if let Ok(mut st) = STATUS.lock() { *st = "Ближний бой [E]".into(); }
                    *TELEMETRY.write().unwrap() = Some(Telemetry {
                        action: "Ближний бой [E]".into(),
                        speed,
                        vy,
                        keys: m_keys,
                        goal: Some(tgt),
                        stop_dist: melee_dist,
                        stop_dy: (tgt[1] - pl[1]).abs(),
                        counters: engine.counters,
                        ..Telemetry::default()
                    });
                    continue;
                }
                let route_broken = crate::router::ROUTE.read().unwrap().as_ref()
                    .is_some_and(|r| r.stops.is_empty() && (r.unreachable > 0 || r.player_off_mesh));
                if route_broken {
                    // Мгновенный `Pit Escape` при сходе с `Navigation Mesh` без ожидания 900 мс.
                    if let Some(ctx) = live_ctx(&shared, vy) {
                        let nav_arc = crate::router::NAV.read().unwrap().clone();
                        if cfg.parkour && ctx.grounded {
                            if let Some((edge, portal)) = nav_arc.as_deref().and_then(|n| n.find_pit_escape(ctx.player, ctx.geom.as_deref())) {
                                camera.request_critical_priority(now_ms);
                                crate::aim::set_nav_priority(Duration::from_millis(420));
                                let eye = [ctx.player[0], ctx.player[1] + crate::aim::HEAD, ctx.player[2]];
                                let (cs, ok) = camera.step_toward_point(&ctx.matrix, eye, portal, 0.02, now_ms, ctx.size[1], true);
                                if cs.dx_px != 0 || cs.dy_px != 0 {
                                    crate::aim::move_mouse(cs.dx_px, cs.dy_px);
                                }
                                let raw = [edge[0] - ctx.player[0], edge[2] - ctx.player[2]];
                                let [w, a, s_, d] = keys_for(crate::route::to_radar(ctx.basis, raw[0], raw[1]));
                                hold_with_pulses([w, a, s_, d, cfg.sprint], &pulses, now_ms);
                                if ok && now_ms.saturating_sub(engine.last_bj_ms) > tp.bj_every_ms.max(120) {
                                    pulses.enqueue_bj(now_ms);
                                    flush_pulses(&mut pulses, now_ms);
                                    engine.trigger_pit_escape_bj(now_ms, tp);
                                }
                                *TELEMETRY.write().unwrap() = Some(Telemetry {
                                    action: "Pit Escape BJ".into(),
                                    speed,
                                    vy,
                                    grounded: ctx.grounded,
                                    keys: [w, a, s_, d, cfg.sprint],
                                    goal: Some(edge),
                                    counters: engine.counters,
                                    ..Telemetry::default()
                                });
                                continue;
                            }
                        }
                        if engine.take_scheduled_double_jump(now_ms) {
                            pulses.enqueue_jump(now_ms);
                            flush_pulses(&mut pulses, now_ms);
                        }
                    }
                    if no_route_since.get_or_insert(now).elapsed() >= Duration::from_millis(900) {
                        if let Some(ctx) = live_ctx(&shared, vy) {
                            if let Some(snap) = shared.read().unwrap().snapshot.clone() {
                                if let Some(ut) = find_unblock_target(&snap.objects, &snap.catalog, ctx.player, ctx.geom.as_deref(), &tried_unblocks, now) {
                                    unblock = Some(ut);
                                    no_route_since = None;
                                    locked_leg = None;
                                    engine.reset_for_backtrack(false);
                                    (trail, stuck_since, was_stuck) = (VecDeque::new(), None, false);
                                    continue;
                                }
                            }
                            let pts = crumbs.take_backtrack(ctx.player, 18.0);
                            *CRUMBS_SNAP.write().unwrap() = crumbs.pts.iter().copied().collect();
                            let escape = if pts.is_empty() {
                                let prefer = shared.read().unwrap().snapshot.as_ref().and_then(|s| {
                                    s.objects.iter()
                                        .find(|o| crate::scenarios::is_exit_marker(o) || o.categories.iter().any(|c| c == "objectives"))
                                        .map(|o| [o.pos[0] - ctx.player[0], o.pos[2] - ctx.player[2]])
                                });
                                Some((best_open_dir(ctx.geom.as_deref(), ctx.player, prefer), now + Duration::from_millis(1600)))
                            } else {
                                None
                            };
                            backtrack = Some(Backtrack {
                                pts, idx: 0, started: now, stuck_since: None, escape, escaped_idx: None, trail: VecDeque::new(),
                            });
                            last_label = crate::router::ROUTE.read().unwrap().as_ref().and_then(|r| r.label);
                            engine.counters.backtracks += 1;
                            no_route_since = None;
                            locked_leg = None;
                            engine.reset_for_backtrack(false);
                            (trail, stuck_since, was_stuck) = (VecDeque::new(), None, false);
                            continue;
                        }
                    }
                } else {
                    no_route_since = None;
                }
                // Если варфрейм погиб вне радиуса `[X]` в ветке `ожидание маршрута`, не висим 60 с — держим `[X]` 2.2 с.
                if let Some(ctx) = live_ctx(&shared, vy) {
                    static NR_POS: Mutex<Option<(Instant, [f32; 3])>> = Mutex::new(None);
                    let mut nr = NR_POS.lock().unwrap();
                    let still_4s = match *nr {
                        Some((t0, p0)) if d3(p0, ctx.player) < 0.15 => t0.elapsed() >= Duration::from_millis(4500),
                        _ => { *nr = Some((now, ctx.player)); false }
                    };
                    let extracting_here = crate::router::ROUTE.read().unwrap().as_ref()
                        .is_some_and(|r| matches!(r.label, Some("Эвакуация" | "Захват: эвакуация" | "Зачистка: эвакуация")) && r.stops.first().is_some_and(|s| dxz(s.pos, ctx.player) < 6.0));
                    if still_4s && !extracting_here && last_revive_try.is_none_or(|t| t.elapsed() >= Duration::from_secs(14)) {
                        *nr = None;
                        drop(nr);
                        if let Ok(mut st) = STATUS.lock() { *st = "Оживление [X]...".into(); }
                        key(0x2D, true);
                        std::thread::sleep(Duration::from_millis(2200));
                        key(0x2D, false);
                        std::thread::sleep(Duration::from_millis(350));
                        last_revive_try = Some(Instant::now());
                        continue;
                    }
                }
                engine.reset_for_backtrack(false);
                (trail, stuck_since, was_stuck) = (VecDeque::new(), None, false);
                if let Ok(mut st) = STATUS.lock() { st.clear(); }
                *TELEMETRY.write().unwrap() = Some(Telemetry { action: "ожидание маршрута".into(), speed, vy, counters: engine.counters, ..Telemetry::default() });
                continue;
            };
            no_route_since = None;

            let aiming = crate::aim::LAST_MOVE.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_millis(180));
            let active_capture_anim = if frame.capturing {
                capturing_since.get_or_insert(now).elapsed() < Duration::from_secs(10)
            } else {
                capturing_since = None;
                false
            };
            let phase_changed = last_label != frame.label;
            // Авто-детектор `Respawn Pit` (ADR-0006): неожиданный скачок позиции > 8 м за < 350 мс без
            // легитимного `Teleport`-линка и без смены фазы -> мгновенно фиксируем точку падения в памяти `Tile`.
            if let Some((prev_p, prev_t)) = prev_live_pos {
                if !phase_changed
                    && now.saturating_duration_since(prev_t) < Duration::from_millis(350)
                    && d3(prev_p, frame.player) > 8.0
                    && frame.nav.as_deref().is_none_or(|n| !n.has_teleport_near(prev_p, 6.0))
                {
                    record_avoid_zone_only(prev_p, now);
                    let _ = crate::cache::record_respawn_pit(prev_p);
                }
            }
            prev_live_pos = Some((frame.player, now));
            let major_target_switch = phase_changed || target.is_none_or(|t| dxz(t, frame.stop) > 12.0);
            if major_target_switch {
                (last_label, target, stuck_since, was_stuck) = (frame.label, Some(frame.stop), None, false);
                engine.reset_leg();
                (prog_anchor, last_progress_at) = (Some(frame.player), now);
                trail.clear();
            } else {
                if target.is_some_and(|t| dxz(t, frame.stop) > 4.0) {
                    target = Some(frame.stop);
                    engine.reset_leg();
                }
                if prog_anchor.is_none_or(|a| dxz(a, frame.player) >= 3.2 || (a[1] - frame.player[1]).abs() >= 2.2) {
                    prog_anchor = Some(frame.player);
                    last_progress_at = now;
                }
            }
            if active_capture_anim || aiming {
                prog_anchor = Some(frame.player);
                last_progress_at = now;
            }
            trail.push_back((now, frame.player));
            while trail.front().is_some_and(|f| now - f.0 > STUCK_WINDOW) { trail.pop_front(); }
            let full = trail.front().is_some_and(|f| now - f.0 >= STUCK_WINDOW * 3 / 4);

            // Предварительно оцениваем stuck до тика `Movement Core` (close_block обновится ниже).
            let prev_stuck_for = stuck_since.map_or(Duration::ZERO, |s| s.elapsed());
            let dyn_obs = crate::router::DYNAMIC_OBSTACLES.read().unwrap().clone();
            let barriers: Vec<InteractiveBarrier> = shared.read().unwrap().snapshot.as_ref().map_or_else(Vec::new, |snap| {
                let mut out_b = Vec::new();
                for o in snap.objects.iter().chain(snap.catalog.iter()) {
                    if dxz(o.pos, frame.player) > 16.0 || (o.pos[1] - frame.player[1]).abs() > 3.5 { continue; }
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
            });
            let inp = TickInput {
                now_ms,
                player: frame.player,
                vel,
                cam_forward: frame.basis.1,
                grounded: frame.grounded,
                nav: frame.nav.as_deref(),
                geom: frame.geom.as_deref(),
                dynamic_obstacles: &dyn_obs,
                interactive_barriers: &barriers,
                route_pts: &frame.pts,
                route_jumps: &frame.jumps,
                stop: frame.stop,
                extracting: frame.extracting,
                parkour_on: cfg.parkour,
                sprint_on: cfg.sprint,
                aiming,
                stuck: was_stuck,
                stuck_for_ms: prev_stuck_for.as_millis() as u64,
                aligned_override: None,
                tp,
            };
            let mut out = engine.tick(&inp);
            if let Some(ban_pt) = out.banned_link {
                // Записываем ровно 1 инцидент `parkour_link_ban` без двойного счёта с `backtrack`.
                record_avoid_zone_only(ban_pt, now);
                let _ = crate::cache::record_world_incident(ban_pt, "parkour_link_ban", avoid_radius());
                locked_leg = None;
                engine.reset_leg();
            }
            if out.critical_camera && cfg.parkour {
                camera.request_critical_priority(now_ms);
                crate::aim::set_nav_priority(Duration::from_millis(420));
            }
            let nav_cam_allowed = cfg.parkour && (!aiming || camera.has_critical_priority(now_ms));
            let mut cam_vel_now = 0.0f32;
            let mut cam_accel_now = 0.0f32;
            if aiming && !camera.has_critical_priority(now_ms) {
                camera.on_aim_active(now_ms);
                let (cvy, cvp, _, _) = camera.snapshot(now_ms);
                prev_cam_vel = [cvy, cvp];
                last_cam_step_ms = now_ms;
            } else if nav_cam_allowed {
                let eye = [frame.player[0], frame.player[1] + crate::aim::HEAD, frame.player[2]];
                let (cs, ok) = camera.step_toward_point_tuned(&frame.matrix, eye, out.look_pt, 0.02, now_ms, frame.size[1], out.critical_camera, tp);
                if cs.dx_px != 0 || cs.dy_px != 0 {
                    crate::aim::move_mouse(cs.dx_px, cs.dy_px);
                }
                let vx = cs.dyaw_rad / 0.02;
                let vp = cs.dpitch_rad / 0.02;
                cam_vel_now = vx.hypot(vp);
                // Считаем ускорение только между смежными тиками навигации (dt <= 45 мс), чтобы пропуск тиков
                // на `ожидание маршрута`/`backtrack`/`Ближний бой` не давал ложный пик из старой скорости.
                cam_accel_now = if last_cam_step_ms != 0 && now_ms.saturating_sub(last_cam_step_ms) <= 45 {
                    let dt_s = (now_ms.saturating_sub(last_cam_step_ms).max(16) as f32) / 1000.0;
                    (vx - prev_cam_vel[0]).hypot(vp - prev_cam_vel[1]) / dt_s
                } else {
                    0.0
                };
                prev_cam_vel = [vx, vp];
                last_cam_step_ms = now_ms;
                out.aligned = ok;
            }
            hold_with_pulses(out.keys, &pulses, now_ms);
            if frame.grounded {
                let prev_len = crumbs.pts.len();
                let prev_last = crumbs.pts.back().copied();
                crumbs.push(frame.player);
                if crumbs.pts.len() != prev_len || crumbs.pts.back().copied() != prev_last {
                    *CRUMBS_SNAP.write().unwrap() = crumbs.pts.iter().copied().collect();
                }
            }

            let no_move_keys = !out.keys[..4].iter().any(|&k| k);
            if no_move_keys && !active_capture_anim && !out.waiting_door && frame.stop_dist > ARRIVE
                && prev_stuck_for >= Duration::from_millis(400)
            {
                locked_leg = None;
                engine.reset_leg();
            }
            let door_waiting_grace = out.waiting_door && out.door_wait_ms < 1000;
            if door_waiting_grace {
                prog_anchor = Some(frame.player);
                last_progress_at = now;
            }
            let in_extract_cutscene = frame.extracting
                && ((frame.stop_dist < 18.0 && out.goal_angle_deg.abs() > 140.0)
                    || (frame.stop_dist < 5.5 && speed < 0.8));
            let no_prog_ms = if out.close_block { 1300 } else { 1800 };
            let no_progress = !in_extract_cutscene && !active_capture_anim && !aiming && !door_waiting_grace && last_progress_at.elapsed() >= Duration::from_millis(no_prog_ms);
            let stuck = !in_extract_cutscene && !active_capture_anim && !aiming && !door_waiting_grace && (no_progress || ((!no_move_keys || frame.stop_dist > ARRIVE) && full && trail.front().is_some_and(|f| dxz(f.1, frame.player) < STUCK_MOVE)));
            if stuck && !was_stuck { engine.counters.stuck_events += 1; }
            was_stuck = stuck;
            let stuck_for = if stuck {
                let elapsed = stuck_since.get_or_insert(now).elapsed();
                if no_progress { elapsed.max(Duration::from_millis(tp.backtrack_after_ms.max(600))) } else { elapsed }
            } else {
                stuck_since = None;
                Duration::ZERO
            };
            if !stuck && last_deadend.is_some_and(|de| dxz(de, frame.player) >= 10.0) {
                deadend_attempts = 0;
                last_deadend = None;
            }
            let revive_cd_ok = last_revive_try.is_none_or(|t| t.elapsed() >= Duration::from_secs(18));
            let corpse_immobile = !in_extract_cutscene && !active_capture_anim && revive_cd_ok
                && stuck_for >= Duration::from_millis(2800)
                && trail.front().is_some_and(|f| d3(f.1, frame.player) < 0.15);
            if corpse_immobile {
                abort_pulses(&mut pulses);
                hold([false; 5]);
                if let Ok(mut st) = STATUS.lock() { *st = "Оживление [X]...".into(); }
                key(0x2D, true);
                std::thread::sleep(Duration::from_millis(2200));
                key(0x2D, false);
                std::thread::sleep(Duration::from_millis(400));
                last_revive_try = Some(Instant::now());
                engine.reset_leg();
                (stuck_since, was_stuck) = (None, false);
                (prog_anchor, last_progress_at) = (None, Instant::now());
                trail.clear();
                continue;
            }
            let nav_g = frame.nav.as_deref().and_then(|n| n.ground(frame.player[0], frame.player[2], frame.player[1]));
            let in_pit_below_nav = nav_g.is_some_and(|g| g > frame.player[1] + 1.4);
            let wp = frame.pts[(out.leg_idx + 1).min(frame.pts.len() - 1)];
            let to_wp_xz = [wp[0] - frame.player[0], wp[2] - frame.player[2]];
            let to_goal_xz = [out.goal[0] - frame.player[0], out.goal[2] - frame.player[2]];
            // H8.1: тупик только если перекрыты оба направления — и к ближайшей точке проёма, и к lookahead-цели;
            // если боковой обход (900 мс) не помог за 3.2 с — принудительно запускаем возврат, чтобы не висеть 60 с на карнизе.
            let dead_end = in_pit_below_nav
                || stuck_for >= Duration::from_millis(3200)
                || (is_dead_end(frame.geom.as_deref(), frame.player, to_wp_xz)
                    && is_dead_end(frame.geom.as_deref(), frame.player, to_goal_xz));
            if !in_extract_cutscene && !frame.capturing && dead_end && stuck_for >= Duration::from_millis(tp.backtrack_after_ms.max(600)) {
                let revive_cd_ok = last_revive_try.is_none_or(|t| t.elapsed() >= Duration::from_secs(18));
                let likely_dead = revive_cd_ok && (
                    (deadend_attempts >= 2 && last_deadend.is_some_and(|de| d3(de, frame.player) < 0.35))
                    || (deadend_attempts >= 3 && last_deadend.is_some_and(|de| d3(de, frame.player) < 2.8))
                );
                if likely_dead {
                    hold([false; 5]);
                    if let Ok(mut st) = STATUS.lock() { *st = "Оживление [X]...".into(); }
                    key(0x2D, true);
                    std::thread::sleep(Duration::from_millis(2200));
                    key(0x2D, false);
                    std::thread::sleep(Duration::from_millis(400));
                    last_revive_try = Some(Instant::now());
                    engine.reset_leg();
                    (stuck_since, was_stuck) = (None, false);
                    (prog_anchor, last_progress_at) = (None, Instant::now());
                    trail.clear();
                    continue;
                }
                if !(frame.extracting && frame.stop_dist < 18.0) {
                    record_avoid_zone(frame.player, now);
                }
                if let Some(snap) = shared.read().unwrap().snapshot.clone() {
                    if let Some(ut) = find_unblock_target(&snap.objects, &snap.catalog, frame.player, frame.geom.as_deref(), &tried_unblocks, now) {
                        unblock = Some(ut);
                        locked_leg = None;
                        engine.reset_for_backtrack(false);
                        (stuck_since, was_stuck) = (None, false);
                        (prog_anchor, last_progress_at) = (None, now);
                        trail.clear();
                        continue;
                    }
                }
                if cfg.parkour {
                    let held_shift = (HELD.load(Ordering::Relaxed) >> 4) & 1 != 0;
                    pulses.enqueue_roll(now_ms, held_shift, cfg.sprint);
                    flush_pulses(&mut pulses, now_ms);
                    engine.record_external_roll(now_ms);
                }
                deadend_attempts = deadend_attempts.saturating_add(1);
                engine.counters.backtracks += 1;
                last_deadend = Some(frame.player);
                if deadend_attempts >= 3 && frame.mark_visited {
                    if let Some(s) = target { visit(s); }
                }
                let depth = BACKTRACK_DISTS[(deadend_attempts as usize - 1).min(BACKTRACK_DISTS.len() - 1)];
                let in_underpass = in_pit_below_nav && out.ceil_above;
                let in_pit = (in_pit_below_nav && !out.ceil_above) || (out.climb && out.climb_dy > 1.4);
                let off_nav = !frame.grounded || nav_g.is_none_or(|g| (frame.player[1] - g).abs() > 1.6);
                let pts = if (off_nav && !in_pit) || in_underpass { Vec::new() } else { crumbs.take_backtrack(frame.player, depth) };
                *CRUMBS_SNAP.write().unwrap() = crumbs.pts.iter().copied().collect();
                let mut fired_pit_bj = false;
                let escape = if pts.is_empty() {
                    let dur = if in_underpass {
                        Duration::from_millis(2200)
                    } else if off_nav {
                        Duration::from_millis(850)
                    } else {
                        Duration::from_millis(700)
                    };
                    let to_goal = [out.goal[0] - frame.player[0], out.goal[2] - frame.player[2]];
                    let base = if out.close_block { [-to_goal[0], -to_goal[1]] } else { to_goal };
                    let prefer = if deadend_attempts >= 2 {
                        Some(crate::walk_core::rot_right(base, (deadend_attempts as f32 - 1.0) * 75.0))
                    } else {
                        Some(base)
                    };
                    if cfg.parkour && !out.ceil_above {
                        if in_pit && frame.grounded {
                            camera.request_critical_priority(now_ms);
                            crate::aim::set_nav_priority(Duration::from_millis(420));
                            let eye = [frame.player[0], frame.player[1] + crate::aim::HEAD, frame.player[2]];
                            let up_pt = [frame.player[0] + frame.basis.1[0] * 1.5, frame.player[1] + 5.5, frame.player[2] + frame.basis.1[1] * 1.5];
                            let (cs, _) = camera.step_toward_point(&frame.matrix, eye, up_pt, 0.04, now_ms, frame.size[1], true);
                            if cs.dx_px != 0 || cs.dy_px != 0 {
                                crate::aim::move_mouse(cs.dx_px, cs.dy_px);
                            }
                            pulses.enqueue_bj(now_ms);
                            flush_pulses(&mut pulses, now_ms);
                            engine.trigger_pit_escape_bj(now_ms, tp);
                            fired_pit_bj = true;
                        } else if now_ms.saturating_sub(engine.last_jump_ms) > JUMP_EVERY.as_millis() as u64 {
                            pulses.enqueue_jump(now_ms);
                            flush_pulses(&mut pulses, now_ms);
                            engine.record_external_jump(now_ms);
                        }
                    }
                    Some((best_open_dir(frame.geom.as_deref(), frame.player, prefer), now + dur))
                } else {
                    None
                };
                backtrack = Some(Backtrack {
                    pts, idx: 0, started: now, stuck_since: None, escape, escaped_idx: None, trail: VecDeque::new(),
                });
                locked_leg = None;
                engine.reset_for_backtrack(fired_pit_bj);
                (stuck_since, was_stuck) = (None, false);
                (prog_anchor, last_progress_at) = (None, now);
                trail.clear();
                continue;
            }

            // Исполняем решение единого `Movement Core` (`WalkEngine::tick`) через неблокирующую очередь импульсов.
            if out.do_melee {
                key(0x12, true); // E — ближний бой по разрушаемой решётке
                std::thread::sleep(Duration::from_millis(50));
                key(0x12, false);
            } else if out.do_interact_x {
                key(0x2D, true); // X — консоль двери / лифта
                std::thread::sleep(Duration::from_millis(60));
                key(0x2D, false);
            } else if out.do_landing_slide {
                pulses.enqueue_landing_slide(now_ms);
                flush_pulses(&mut pulses, now_ms);
            } else if out.do_bj {
                pulses.enqueue_bj(now_ms);
                flush_pulses(&mut pulses, now_ms);
            } else if out.do_double_jump {
                pulses.enqueue_jump(now_ms);
                flush_pulses(&mut pulses, now_ms);
            } else if out.do_air_roll || out.do_ground_roll {
                let held_shift = (HELD.load(Ordering::Relaxed) >> 4) & 1 != 0;
                pulses.enqueue_roll(now_ms, held_shift, out.keys[4]);
                flush_pulses(&mut pulses, now_ms);
            } else if out.do_jump {
                pulses.enqueue_jump(now_ms);
                flush_pulses(&mut pulses, now_ms);
            }

            if let Ok(mut st) = STATUS.lock() {
                *st = format!("{} · BJ {:.0} м / Roll {:.0} м · потолок {} · {:.1} м/с",
                    out.action, out.bj_clear, out.roll_clear, if out.ceil_above { "над головой" } else if out.ceil_ok { "ок" } else { "низкий" }, speed);
            }
            let cur_tile_id = crate::cache::locate_tile(frame.player).map_or_else(String::new, |(t, _)| t.tile_id);
            *TELEMETRY.write().unwrap() = Some(Telemetry {
                action: out.action.into(),
                backtracking: false,
                deadend_attempts,
                speed,
                vy,
                grounded: frame.grounded,
                bj_clear: out.bj_clear,
                roll_clear: out.roll_clear,
                ceil_ok: out.ceil_ok,
                arc_ok: out.arc_ok,
                ceil_above: out.ceil_above,
                wall_ahead_air: out.wall_ahead_air,
                close_block: out.close_block,
                aligned: out.aligned,
                aiming,
                stop_dist: frame.stop_dist,
                stop_dy: frame.stop_dy,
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
                cam_vel: cam_vel_now,
                cam_accel: cam_accel_now,
                cam_state: camera.snapshot(now_ms),
                ballistic: engine.ballistic,
                dyn_obs_near: dyn_obs.len(),
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::walk_core::{right_xz, rot_right};

    #[test]
    fn keys_follow_direction_relative_to_camera() {
        assert_eq!(keys_for([0.0, 5.0]), [true, false, false, false]); // вперёд: W
        assert_eq!(keys_for([3.0, 3.0]), [true, false, false, true]); // вперёд-вправо: W+D
        assert_eq!(keys_for([-4.0, -0.5]), [false, true, false, false]); // влево: A
        assert_eq!(keys_for([0.0, -2.0]), [false, false, true, false]); // назад: S
        assert_eq!(keys_for([0.05, 0.1]), [false; 4]); // у цели стоим
    }

    #[test]
    fn lookahead_follows_the_path_and_stops_at_a_jump() {
        let pts = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 5.0], [1.0, 3.0, 6.0]];
        let jumps = [false, false, true];
        assert_eq!(nearest(&pts, [0.5, 0.0, 0.3]), Some((0, 0.5)));
        let p = ahead(&pts, &jumps, 0, 0.5, 2.0); // 0,5 м до поворота, ещё 1,5 м после
        assert!(dxz(p, [1.0, 0.0, 1.5]) < 1e-4, "{p:?}");
        assert_eq!(ahead(&pts, &jumps, 1, 0.9, 2.0), [1.0, 0.0, 5.0], "перед прыжком цель — его начало");
        assert_eq!(ahead(&pts, &jumps, 2, 0.1, 2.0), [1.0, 3.0, 6.0], "в прыжке — его конец");
        assert_eq!(nearest(&pts, [1.0, 9.0, 2.0]), None, "отрезки другого этажа не берутся");
        assert!(nearest(&pts, [0.5, 4.0, 0.3]).is_some(), "в полёте Bullet Jump (4 м) путь не теряется");
        // Путь уходит на 20 м и возвращается за стеной в 0,8 м от игрока: текущий — всё равно первый отрезок.
        let back = [[0.0, 0.0, 0.0], [20.0, 0.0, 0.0], [20.0, 0.0, 2.0], [0.5, 0.0, 2.0]];
        assert_eq!(nearest(&back, [0.5, 0.0, 1.2]).map(|x| x.0), Some(0));
    }

    #[test]
    fn at_the_edge_the_drop_is_taken_and_aims_past_the_edge() {
        // Подход по +x к краю (4,10,0), спуск почти отвесно на (4.1,2,0).
        let pts = [[0.0, 10.0, 0.0], [4.0, 10.0, 0.0], [4.1, 2.0, 0.0]];
        let jumps = [false, true];
        let at_edge = [3.9, 10.0, 0.0];
        assert_eq!(nearest(&pts, at_edge).map(|x| x.0), Some(0), "без поправки ближайший — отрезок до края");
        assert_eq!(segment(&pts, &jumps, at_edge, None).0, 1, "у края уже спуск");
        assert_eq!(segment(&pts, &jumps, [2.0, 10.0, 0.0], None).0, 0, "далеко от края — ещё подход");
        let g = past_edge(&pts, 1, at_edge);
        assert!((g[0] - 5.6).abs() < 1e-3 && g[2].abs() < 1e-3, "точка за краем по направлению подхода: {g:?}");
        assert!(keys_for([g[0] - at_edge[0], 0.0]).iter().any(|&k| k), "клавиши жмутся, а не стоим у края");
    }

    #[test]
    fn straight_run_merges_collinear_segments_and_stops_at_turn() {
        let pts = [[0.0, 0.0, 0.0], [6.0, 0.0, 0.0], [14.0, 0.2, 1.0], [14.0, 0.2, 12.0]];
        let jumps = [false, false, false];
        let (len, dir, slope) = straight_run(&pts, &jumps, 0, 0.0);
        assert!(len > 13.5 && len < 15.0, "два почти прямых отрезка объединяются, поворот на 90° отсекается: {len}");
        assert!(dir[0] > 0.99);
        assert!(slope.abs() < 0.05);
    }

    #[test]
    fn monotonic_progress_prevents_backtracking_on_hairpin() {
        // Шпилька: (0,0) → (10,0) → (10,2) → (0,2). Игрок дошёл до обратного колена (tail ≈ 8 м),
        // и даже в 1,5 м от старого отрезка прогресс не откатывает его на сегмент 0.
        let pts = [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 0.0, 2.0], [0.0, 0.0, 2.0]];
        let (s, _, rem) = nearest_forward(&pts, [7.5, 0.0, 1.1], Some(8.0)).unwrap();
        assert_eq!(s, 2, "не должен откатываться на пройденный сегмент 0");
        assert!(rem <= 9.5);
    }

    #[test]
    fn right_handedness_matches_radar_and_lookahead_scales_with_speed() {
        assert_eq!(right_xz([0.0, 1.0]), [1.0, 0.0]);
        assert_eq!(right_xz([1.0, 0.0]), [0.0, -1.0]);
        let r90 = rot_right([0.0, 1.0], 90.0);
        assert!((r90[0] - 1.0).abs() < 1e-5 && r90[1].abs() < 1e-5);
        assert!(adaptive_lookahead(0.0) < adaptive_lookahead(10.0));
        assert!(adaptive_lookahead(10.0) < adaptive_lookahead(18.0));
    }

    #[test]
    fn breadcrumbs_record_escalate_backtrack_and_reset_on_teleport() {
        let mut c = Breadcrumbs::new();
        for i in 0..=30 {
            c.push([i as f32 * 1.0, 0.0, 0.0]);
        }
        // Шаг записи >= 1.5 м, поэтому записалось ~16 точек вдоль [0..30].
        assert!(c.pts.len() >= 14 && c.pts.len() <= 20, "len={}", c.pts.len());
        // Попытка 1 (8 м): откатывается назад и срезает тупиковый хвост.
        let p1 = c.take_backtrack([30.0, 0.0, 0.0], 8.0);
        assert!(!p1.is_empty());
        assert!(p1[0][0] < 29.0, "не берет саму точку тупика: {:?}", p1[0]);
        let end1 = *p1.last().unwrap();
        assert!(30.0 - end1[0] >= 8.0 && 30.0 - end1[0] <= 11.5, "откат ~8 м: {end1:?}");

        // Попытка 2 (16 м): продолжает откат ещё дальше назад, не возвращаясь к x=30.
        let p2 = c.take_backtrack(end1, 16.0);
        assert!(!p2.is_empty());
        assert!(p2[0][0] < end1[0], "должен идти дальше назад: {:?} vs {end1:?}", p2[0]);
        assert!(end1[0] - p2.last().unwrap()[0] >= 15.0 || p2.last().unwrap()[0] <= 1.0);

        // Телепорт (> 15 м) сбрасывает старую историю.
        c.push([100.0, 0.0, 100.0]);
        assert_eq!(c.pts.len(), 1);
        assert_eq!(c.pts[0], [100.0, 0.0, 100.0]);
    }

    #[test]
    fn best_open_dir_picks_open_exit_out_of_three_walled_dead_end() {
        // П-образный тупик вокруг игрока (0, 0, 0): стены с +X (x=1.5), -X (x=-1.5) и +Z (z=1.5); открыто только -Z.
        let wall = |a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]| vec![[a, b, c], [a, c, d]];
        let mut tris = Vec::new();
        tris.extend(wall([1.5, 0.0, -2.0], [1.5, 0.0, 2.0], [1.5, 3.0, 2.0], [1.5, 3.0, -2.0]));
        tris.extend(wall([-1.5, 0.0, -2.0], [-1.5, 0.0, 2.0], [-1.5, 3.0, 2.0], [-1.5, 3.0, -2.0]));
        tris.extend(wall([-2.0, 0.0, 1.5], [2.0, 0.0, 1.5], [2.0, 3.0, 1.5], [-2.0, 3.0, 1.5]));
        let geom = Geometry::from_tris(tris);
        let dir = best_open_dir(Some(&geom), [0.0, 0.0, 0.0], None);
        assert!(dir[1] < -0.7, "должен выбрать открытый выход на -Z, получено {dir:?}");
        assert!(is_dead_end(Some(&geom), [0.0, 0.0, 0.0], [0.0, 1.0]), "П-образный тупик впереди — тупик");
        assert!(!is_dead_end(Some(&geom), [0.0, 0.0, 0.0], [0.0, -1.0]), "цель в сторону открытого выхода — не тупик");
        assert!(!is_dead_end(None, [0.0, 0.0, 0.0], [0.0, 1.0]), "без PhysX-геометрии не считаем тупиком");
    }

    #[test]
    fn is_dead_end_rejects_doorframe_pillar_and_low_railing() {
        let wall = |a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]| vec![[a, b, c], [a, c, d]];
        // 1. Дверной косяк: стена слева (x ∈ [-3, 0.1]), открытый проём справа (x > 0.1).
        let door = Geometry::from_tris(wall([-3.0, 0.0, 1.0], [0.1, 0.0, 1.0], [0.1, 3.0, 1.0], [-3.0, 3.0, 1.0]));
        assert!(!is_dead_end(Some(&door), [0.0, 0.0, 0.0], [0.0, 1.0]), "дверной косяк — не тупик");
        // 2. Колонна шириной 1 м прямо перед игроком.
        let pillar = Geometry::from_tris(wall([-0.5, 0.0, 1.0], [0.5, 0.0, 1.0], [0.5, 3.0, 1.0], [-0.5, 3.0, 1.0]));
        assert!(!is_dead_end(Some(&pillar), [0.0, 0.0, 0.0], [0.0, 1.0]), "колонна — не тупик");
        // 3. Низкое ограждение/перила (высота 0.8 м < 1.15 м).
        let rail = Geometry::from_tris(wall([-4.0, 0.0, 1.0], [4.0, 0.0, 1.0], [4.0, 0.8, 1.0], [-4.0, 0.8, 1.0]));
        assert!(!is_dead_end(Some(&rail), [0.0, 0.0, 0.0], [0.0, 1.0]), "низкие перила — не тупик");
    }

    #[test]
    fn locked_leg_stays_static_event_driven_and_never_refreshes_airborne() {
        let ll = LockedLeg {
            pts: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [40.0, 0.0, 0.0]],
            jumps: vec![false, false],
            stop: [40.0, 0.0, 0.0],
            label: Some("Захват: цель"),
            mark_visited: false,
            avoid_gen: 1,
            route_gen: 1,
        };
        assert!(!ll.should_refresh([43.0, 0.0, 0.0], Some("Захват: цель"), [5.0, 0.0, 0.5], true, 1, &[[10.0, 0.0, 0.0]], 3.5, 8.0, 9.0), "старое поколение avoid_gen не вызывает спам обновлений");
        assert!(ll.should_refresh([43.0, 0.0, 0.0], Some("Захват: цель"), [5.0, 0.0, 0.5], true, 2, &[[10.0, 0.0, 0.0]], 3.5, 8.0, 9.0), "новое поколение avoid_gen обновляет маршрут");
        assert!(ll.should_refresh([49.0, 0.0, 0.0], Some("Захват: цель"), [5.0, 0.0, 0.5], true, 1, &[], 3.5, 8.0, 9.0), "сильный сдвиг цели (>8м) обновляет маршрут");
        assert!(!ll.should_refresh([49.0, 0.0, 0.0], Some("Захват: цель"), [5.0, 2.0, 0.5], false, 1, &[], 3.5, 8.0, 9.0), "в полёте не обновляем при той же фазе");
        assert!(ll.should_refresh([40.0, 0.0, 0.0], Some("Эвакуация"), [5.0, 2.0, 0.5], false, 1, &[], 3.5, 8.0, 9.0), "смена фазы обновляет маршрут даже в полёте");
        assert!(ll.should_refresh([40.0, 0.0, 0.0], Some("Захват: цель"), [5.0, 0.0, 12.0], true, 1, &[], 3.5, 8.0, 9.0), "уход далеко от линии обновляет маршрут");
    }

    #[test]
    fn long_locked_corridor_progresses_past_near_scan_without_snapping_back() {
        // Прямой коридор 100 м: игрок пролетел 45 м по зафиксированной ломаной — nearest_forward не должен откатывать на 15 м.
        let pts = [[0.0, 0.0, 0.0], [20.0, 0.0, 0.0], [40.0, 0.0, 0.0], [60.0, 0.0, 0.0], [100.0, 0.0, 0.0]];
        let jumps = [false, false, false, false];
        let mut max_tail = None;
        for step in 1..=12 {
            let x = step as f32 * 5.0; // 5..60 м
            let (s, t, rem) = segment(&pts, &jumps, [x, 0.0, 0.2], max_tail);
            let g = ahead(&pts, &jumps, s, t, 6.0);
            assert!(g[0] > x + 4.0, "при x={x} цель впереди, а не позади: g={g:?}, s={s}, t={t}, rem={rem}");
            max_tail = Some(max_tail.map_or(rem, |m: f32| m.min(rem)));
        }
    }

    #[test]
    fn steep_drop_segment_does_not_reject_player_at_upper_ledge() {
        // Балкон спавна y=-2.0 -> пол y=-10.0 без флага jump: у края балкона сегмент не должен отбрасываться.
        let pts = [[255.9, -2.0, 10.2], [248.5, -10.0, 7.5], [240.0, -10.0, 5.0]];
        let jumps = [false, false];
        let (s, t, _) = segment(&pts, &jumps, [252.5, -2.0, 9.6], None);
        assert_eq!(s, 0);
        assert!(t > 0.35, "проекция должна оставаться впереди у края балкона, t={t}");
        let g = ahead(&pts, &jumps, s, t, 3.0);
        assert!(g[0] < 251.0, "цель должна вести вперёд с балкона, а не назад: {g:?}");
    }

    #[test]
    fn locked_leg_prunes_leading_waypoints_behind_player() {
        let route = crate::router::Route {
            stops: vec![crate::router::Stop { pos: [30.0, 0.0, 0.0], rarity: crate::Rarity::Common }],
            legs: vec![crate::router::Leg {
                pts: vec![[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [30.0, 0.0, 0.0]],
                jumps: vec![false, false],
            }],
            label: Some("Эвакуация"),
            ..Default::default()
        };
        // Игрок уже на x=7 (пролетел точку x=4 позади себя) — начальная точка позади отбрасывается.
        let ll = LockedLeg::from_route(&route, [7.0, 0.0, 0.0], None, 0).unwrap();
        assert_eq!(ll.pts.len(), 2, "точка x=4 позади игрока должна быть отброшена: {:?}", ll.pts);
        assert_eq!(ll.pts[0], [7.0, 0.0, 0.0]);
        assert_eq!(ll.pts[1], [30.0, 0.0, 0.0]);
    }

    #[test]
    fn find_unblock_picks_terminals_and_skips_secret_floor_plates() {
        let now = Instant::now();
        let make = |kind: &str, pos: [f32; 3], cats: &[&str], h: &[&str]| crate::Object {
            pos,
            kind: kind.into(),
            hierarchy: h.iter().map(|s| (*s).into()).collect(),
            categories: cats.iter().map(|s| (*s).into()).collect(),
            projected: None,
            distance: 0.0,
            rarity: crate::Rarity::Common,
            head: None,
            service: false,
        };
        let objs = vec![
            make("PanicButtonOrokin", [4.0, 0.0, 0.0], &["interaction"], &["PanicButtonOrokin", "ContextAction"]),
            make("OrokinPressurePlate", [2.0, 0.0, 0.0], &["floor_switch"], &["OrokinPressurePlate", "Trigger"]),
            make("OrokinStorageLocker", [1.0, 0.0, 0.0], &["containers"], &["OrokinStorageLocker"]),
        ];
        // Напольные секретные плиты пропускаются, выбирается реальный терминал [X].
        let u1 = find_unblock_target(&objs, &[], [0.0, 0.0, 0.0], None, &[], now).expect("должен найти терминал");
        assert_eq!(u1.kind, UnblockKind::InteractX);
        assert_eq!(u1.label, "PanicButtonOrokin");
        // После попытки терминал пропускается.
        assert!(find_unblock_target(&objs, &[], [0.0, 0.0, 0.0], None, &[([4.0, 0.0, 0.0], now)], now).is_none());
        // Trigger+Mover секретной комнаты Орокин тоже игнорируется.
        let cat = vec![
            make("Mover", [7.0, 0.05, 0.0], &[], &["Mover"]),
            make("Trigger", [7.0, 0.30, 0.0], &[], &["Trigger"]),
        ];
        assert!(find_unblock_target(&[], &cat, [0.0, 0.0, 0.0], None, &[], now).is_none());
    }

    #[test]
    fn key_pulse_queue_dispatches_bj_roll_landing_slide_and_aborts_cleanly() {
        let mut q = KeyPulseQueue::default();
        // Bullet Jump: Ctrl down @100, Space down @120, Space+Ctrl up @140.
        q.enqueue_bj(100);
        assert_eq!(q.poll(100), vec![(CTRL, true)]);
        assert_eq!(q.poll(120), vec![(SPACE, true)]);
        assert_eq!(q.poll(140), vec![(SPACE, false), (CTRL, false)]);

        // Roll while holding sprint: Shift up @200, Shift down @220, Shift up @240, resume sprint @260.
        q.enqueue_roll(200, true, true);
        assert!(q.shift_busy(200));
        assert_eq!(q.poll(200), vec![(SHIFT, false)]);
        assert_eq!(q.poll(220), vec![(SHIFT, true)]);
        assert_eq!(q.poll(240), vec![(SHIFT, false)]);
        assert_eq!(q.poll(260), vec![(SHIFT, true)]);
        assert!(!q.shift_busy(260));

        // Landing Slide: Ctrl down @300, Ctrl up @480, and abort releases only held keys (idle abort is a no-op).
        q.enqueue_landing_slide(300);
        assert_eq!(q.poll(300), vec![(CTRL, true)]);
        assert!(q.poll(400).is_empty());
        assert_eq!(q.abort(), vec![(CTRL, false)]);
        assert!(q.abort().is_empty());
        assert!(q.poll(500).is_empty());
    }
}

//! Автоход по маршруту: персонаж идёт к первой остановке по первому участку маршрута. Поток 50 Гц.
//!
//! Движение в игре идёт относительно камеры, поэтому W/A/S/D жмутся по направлению на точку пути в LOOKAHEAD м
//! впереди, разложенному по базису камеры (8 направлений). Спуск по связи — шагом за край (урона от падения нет),
//! подъём и перелёт — прыжком у края (на уступ игра забирается сама). Дойдя до остановки, отмечаем её в VISITED,
//! и маршрут её пропускает: контейнер сам не исчезает, и без отметки персонаж топтался бы у него.
//!
//! Паркур (по вики Warframe, Maneuvers): спринт — удерживаемый Shift; рывок (bullet jump) — Ctrl + пробел,
//! 14,5 м/с, летит в прицел, а не по клавишам. Поэтому в паркуре автоход сам поворачивает камеру на путь (мышью, как
//! aim.rs) и делает рывок на длинных прямых и к краю подъёма/перелёта; пока автонаведение ведёт прицел, камеру не трогает.
//! Клавиши жмутся, только пока окно игры в фокусе; при выключении и потере фокуса отпускаются.

use crate::Shared;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub struct Walk { pub on: bool, pub key: u32, pub sprint: bool, pub parkour: bool } // key — виртуальный код клавиши, 0 = нет
pub static WALK: Mutex<Walk> = Mutex::new(Walk { on: false, key: 0x75, sprint: true, parkour: false }); // F6
/// Остановки, до которых автоход дошёл (или от которых отказался, застряв); очищается при включении автохода.
pub static VISITED: Mutex<Vec<[f32; 3]>> = Mutex::new(Vec::new());
/// Остановка считается посещённой, если объект ближе этого к отмеченной точке.
pub const VISITED_R: f32 = 1.0;

const LOOKAHEAD: f32 = 2.0;
/// Остановка достигнута ближе этого (с запасом: на ходу и в рывке персонаж проходит мимо, и маршрут возвращал его назад).
const ARRIVE: f32 = 1.5;
/// Текущий отрезок ищется только в первых NEAR_SCAN м пути: дальний отрезок, проходящий рядом за стеной, разворачивал назад.
const NEAR_SCAN: f32 = 15.0;
/// Клавиша жмётся, если проекция направления на её ось больше sin 22,5°: 8 направлений по 45°.
const SECTOR: f32 = 0.383;
/// Ближе этого к началу прыжка/спуска персонаж уже выполняет его: иначе точка «впереди» упиралась в край и он вставал.
const AT_JUMP: f32 = 0.6;
/// Спуск: цель — точка за краем, иначе точка приземления бывает почти под краем.
const EDGE_OUT: f32 = 1.5;
/// Застрял: за секунду с зажатыми клавишами сдвинулся меньше STUCK_MOVE. Тогда прыжок, через STUCK_BJ — рывок,
/// через SKIP_AFTER — следующая остановка.
const STUCK_WINDOW: Duration = Duration::from_millis(1000);
const STUCK_MOVE: f32 = 0.4;
const STUCK_BJ: Duration = Duration::from_secs(2);
const SKIP_AFTER: Duration = Duration::from_secs(4);
/// Повтор прыжка: второй нажим в воздухе — двойной прыжок.
const JUMP_EVERY: Duration = Duration::from_millis(450);
/// Камера в паркуре смотрит на точку пути в LOOK_AHEAD м впереди на LOOK_UP выше глаз: рывок уходит вперёд с подъёмом.
const LOOK_AHEAD: f32 = 15.0;
const LOOK_UP: f32 = 1.0;
/// Рывок по прямой, если до её конца не меньше BJ_MIN м; двойной прыжок через DOUBLE_AFTER, если не меньше BJ_DOUBLE.
const BJ_MIN: f32 = 12.0;
const BJ_DOUBLE: f32 = 20.0;
/// Ближе этого к остановке рывков по прямой нет: перелёт мимо неё — это возврат.
const BJ_STOP: f32 = 20.0;
const BJ_EVERY: Duration = Duration::from_millis(900);
const DOUBLE_AFTER: Duration = Duration::from_millis(400);
/// Поворот камеры: доля смещения точки от центра экрана за тик и предел шага; рывок — только когда прицел на точке.
const TURN_GAIN: f32 = 0.35;
const TURN_MAX: f32 = 80.0;
const ALIGNED_PX: f32 = 40.0;
/// Персонаж на земле, если пол навмеша под ним ближе этого (рывок один на касание земли).
const GROUND_DY: f32 = 0.6;

/// Скан-коды W, A, S, D, левого Shift (спринт), пробела и левого Ctrl: игра читает скан-коды.
const KEYS: [u16; 5] = [0x11, 0x1E, 0x1F, 0x20, 0x2A];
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

/// Отпускает зажатые автоходом клавиши (при выходе из программы, чтобы W не осталась зажатой в игре).
pub fn release_all() { hold([false; 5]); }

fn tap_jump() { key(SPACE, true); std::thread::sleep(Duration::from_millis(30)); key(SPACE, false); }

/// Рывок: прыжок из приседа.
fn bullet_jump() {
    key(CTRL, true);
    std::thread::sleep(Duration::from_millis(40));
    tap_jump();
    key(CTRL, false);
}

fn dxz(a: [f32; 3], b: [f32; 3]) -> f32 { (a[0] - b[0]).hypot(a[2] - b[2]) }

/// Ближайшая к игроку точка первых NEAR_SCAN м пути: (отрезок, параметр). Отрезки с другого этажа (по высоте дальше
/// 3 м) не берутся.
fn nearest(pts: &[[f32; 3]], p: [f32; 3]) -> Option<(usize, f32)> {
    let mut walked = 0.0;
    (0..pts.len().saturating_sub(1)).take_while(|&s| { let ok = walked <= NEAR_SCAN; walked += dxz(pts[s], pts[s + 1]); ok }).filter_map(|s| {
        let (a, b) = (pts[s], pts[s + 1]);
        let (dx, dz) = (b[0] - a[0], b[2] - a[2]);
        let l2 = dx * dx + dz * dz;
        let t = if l2 > 1e-9 { (((p[0] - a[0]) * dx + (p[2] - a[2]) * dz) / l2).clamp(0.0, 1.0) } else { 0.0 };
        ((p[1] - (a[1] + (b[1] - a[1]) * t)).abs() < 3.0).then(|| ((p[0] - a[0] - t * dx).hypot(p[2] - a[2] - t * dz), s, t))
    }).min_by(|x, y| x.0.total_cmp(&y.0)).map(|(_, s, t)| (s, t))
}

/// Текущий отрезок: ближайший, а у самого начала прыжка или спуска — уже он.
fn segment(pts: &[[f32; 3]], jumps: &[bool], p: [f32; 3]) -> (usize, f32) {
    let (s, t) = nearest(pts, p).unwrap_or((0, 0.0));
    if !jumps[s] && jumps.get(s + 1) == Some(&true) && dxz(p, pts[s + 1]) < AT_JUMP { (s + 1, 0.0) } else { (s, t) }
}

/// Точка на `dist` м дальше по пути от (s, t). Прыжок не срезается: на его участке цель — его конец, перед ним — его начало.
fn ahead(pts: &[[f32; 3]], jumps: &[bool], s: usize, t: f32, dist: f32) -> [f32; 3] {
    if jumps[s] { return pts[s + 1]; }
    let lerp = |a: [f32; 3], b: [f32; 3], t: f32| [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t);
    let (mut cur, mut k, mut left) = (lerp(pts[s], pts[s + 1], t), s, dist);
    loop {
        let d = dxz(cur, pts[k + 1]);
        if d >= left { return lerp(cur, pts[k + 1], left / d); }
        (left, cur, k) = (left - d, pts[k + 1], k + 1);
        if k + 1 >= pts.len() || jumps[k] { return cur; }
    }
}

/// Спуск по отрезку s: точка за точкой приземления на EDGE_OUT м по направлению спуска, а если приземление почти под
/// краем — по направлению подхода к краю.
fn past_edge(pts: &[[f32; 3]], s: usize, player: [f32; 3]) -> [f32; 3] {
    let (a, b) = (pts[s], pts[s + 1]);
    let from = if dxz(a, b) > 0.3 { a } else if s > 0 { pts[s - 1] } else { player };
    let (dx, dz) = (b[0] - from[0], b[2] - from[2]);
    let l = dx.hypot(dz).max(1e-3);
    [b[0] + dx / l * EDGE_OUT, b[1], b[2] + dz / l * EDGE_OUT]
}

/// Клавиши W, A, S, D для движения на `v` (x вправо, y вперёд по камере); у самой цели — стоим.
fn keys_for(v: [f32; 2]) -> [bool; 4] {
    let len = v[0].hypot(v[1]);
    if len < 0.2 { return [false; 4]; }
    [v[1] > SECTOR * len, v[0] < -SECTOR * len, v[1] < -SECTOR * len, v[0] > SECTOR * len]
}

fn visit(p: [f32; 3]) {
    let mut v = VISITED.lock().unwrap();
    if !v.iter().any(|q| dxz(*q, p) < VISITED_R) { v.push(p); }
}

pub fn active() -> bool { WALK.lock().unwrap().on }

/// Решение на тик: клавиши, куда смотреть камере, на подъёме ли, длина прямой впереди, на земле ли.
struct Plan { keys: [bool; 5], look: [f32; 3], side: f32, climb: bool, straight: f32, grounded: bool, matrix: [f32; 16], size: [f32; 2], player: [f32; 3] }

fn plan(shared: &RwLock<Shared>, cfg: Walk) -> Option<Plan> {
    let snap = shared.read().unwrap().snapshot.clone()?;
    if snap.hidden || snap.updated.elapsed() > Duration::from_secs(1) || !crate::aim::game_focused(snap.pid) { return None; }
    let player = crate::LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
    let matrix = crate::LIVE.read().unwrap().unwrap_or(snap.matrix);
    let basis = crate::route::radar_basis(&matrix)?;
    let route = crate::router::ROUTE.read().unwrap().clone()?;
    let (leg, stop) = (route.legs.first()?, route.stops.first()?.pos);
    // Маршрут пересчитывается 10 Гц: пока он не учёл отметку посещения или начинается не у игрока, стоим.
    if dxz(leg.pts[0], player) > 5.0 || VISITED.lock().unwrap().iter().any(|q| dxz(*q, stop) < VISITED_R) { return None; }
    if dxz(stop, player) < ARRIVE && (stop[1] - player[1]).abs() < 2.5 { visit(stop); return None; }
    let (s, t) = segment(&leg.pts, &leg.jumps, player);
    let end = leg.pts[s + 1];
    let down = leg.jumps[s] && end[1] < player[1] - 0.7;
    let goal = if down { past_edge(&leg.pts, s, player) } else { ahead(&leg.pts, &leg.jumps, s, t, LOOKAHEAD) };
    let rel = |q: [f32; 3]| crate::route::to_radar(basis, q[0] - player[0], q[2] - player[2]);
    let [w, a, s_, d] = keys_for(rel(goal));
    let look = if leg.jumps[s] && !down { [end[0], end[1] + LOOK_UP, end[2]] } else {
        let q = if down { goal } else { ahead(&leg.pts, &leg.jumps, s, t, LOOK_AHEAD) };
        [q[0], q[1].max(player[1]) + crate::aim::HEAD + LOOK_UP, q[2]]
    };
    let grounded = crate::router::NAV.read().unwrap().as_ref()
        .and_then(|n| n.ground(player[0], player[2], player[1])).is_some_and(|g| (player[1] - g).abs() < GROUND_DY);
    Some(Plan { keys: [w, a, s_, d, cfg.sprint], look, side: rel(look)[0], climb: leg.jumps[s] && !down,
        straight: if leg.jumps[s] || dxz(player, stop) < BJ_STOP { 0.0 } else { dxz(player, end) }, grounded, matrix,
        size: [snap.rect[2] as f32, snap.rect[3] as f32], player })
}

pub fn start(shared: Arc<RwLock<Shared>>) {
    std::thread::spawn(move || {
        let (mut last_key, mut was_down, mut was_on) = (0, false, false);
        let mut trail: VecDeque<(Instant, [f32; 3])> = VecDeque::new();
        let (mut last_jump, mut last_bj, mut double_at) = (Instant::now(), Instant::now(), None::<Instant>);
        let (mut stuck_since, mut target) = (None::<Instant>, None::<[f32; 3]>);
        loop {
            std::thread::sleep(Duration::from_millis(20));
            let cfg = {
                let mut g = WALK.lock().unwrap();
                // Хоткей переключает по фронту нажатия; при смене клавиши в GUI первое нажатие (назначение) не считается.
                let down = g.key != 0 && unsafe { GetAsyncKeyState(g.key as i32) } < 0;
                if g.key == last_key && down && !was_down { g.on = !g.on; }
                (last_key, was_down) = (g.key, down);
                *g
            };
            if cfg.on && !was_on { VISITED.lock().unwrap().clear(); }
            was_on = cfg.on;
            let Some(p) = cfg.on.then(|| plan(&shared, cfg)).flatten() else {
                hold([false; 5]);
                (trail, stuck_since, double_at) = (VecDeque::new(), None, None);
                continue;
            };
            hold(p.keys);
            let now = Instant::now();
            let stop = crate::router::ROUTE.read().unwrap().as_ref().and_then(|r| r.stops.first().map(|s| s.pos));
            if stop != target { (target, stuck_since) = (stop, None); trail.clear(); }
            trail.push_back((now, p.player));
            while trail.front().is_some_and(|f| now - f.0 > STUCK_WINDOW) { trail.pop_front(); }
            let full = trail.front().is_some_and(|f| now - f.0 >= STUCK_WINDOW * 9 / 10);
            let stuck = p.keys[..4].iter().any(|&k| k) && full && trail.front().is_some_and(|f| dxz(f.1, p.player) < STUCK_MOVE);
            let stuck_for = if stuck { stuck_since.get_or_insert(now).elapsed() } else { stuck_since = None; Duration::ZERO };
            if stuck_for > SKIP_AFTER {
                if let Some(s) = target { visit(s); }
                stuck_since = None;
            }
            // Паркур: камера на путь, пока прицелом не управляет автонаведение.
            let aiming = crate::aim::LAST_MOVE.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_millis(300));
            let steer = cfg.parkour && !aiming;
            let mut aligned = false;
            if steer {
                let off = crate::aim::offset_px(&p.matrix, p.look, p.size);
                let step = |v: f32| (v * TURN_GAIN).clamp(-TURN_MAX, TURN_MAX).round() as i32;
                match off {
                    Some([ox, oy]) if ox.hypot(oy) > 3.0 => crate::aim::move_mouse(step(ox), step(oy)),
                    Some(_) => {}
                    None => crate::aim::move_mouse(if p.side >= 0.0 { TURN_MAX } else { -TURN_MAX } as i32, 0), // точка позади камеры
                }
                aligned = off.is_some_and(|o| o[0].hypot(o[1]) < ALIGNED_PX);
            }
            if steer && aligned && p.grounded && last_bj.elapsed() > BJ_EVERY && (p.climb || p.straight >= BJ_MIN || stuck_for > STUCK_BJ) {
                bullet_jump();
                last_bj = Instant::now();
                double_at = (p.climb || p.straight >= BJ_DOUBLE).then(|| last_bj + DOUBLE_AFTER);
            } else if double_at.is_some_and(|t| now >= t) {
                tap_jump();
                double_at = None;
            } else if ((p.climb && !steer) || stuck) && last_jump.elapsed() > JUMP_EVERY {
                tap_jump();
                last_jump = Instant::now();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let p = ahead(&pts, &jumps, 0, 0.5, LOOKAHEAD); // 0,5 м до поворота, ещё 1,5 м после
        assert!(dxz(p, [1.0, 0.0, 1.5]) < 1e-4, "{p:?}");
        assert_eq!(ahead(&pts, &jumps, 1, 0.9, LOOKAHEAD), [1.0, 0.0, 5.0], "перед прыжком цель — его начало");
        assert_eq!(ahead(&pts, &jumps, 2, 0.1, LOOKAHEAD), [1.0, 3.0, 6.0], "в прыжке — его конец");
        assert_eq!(nearest(&pts, [1.0, 9.0, 2.0]), None, "отрезки другого этажа не берутся");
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
        assert_eq!(segment(&pts, &jumps, at_edge), (1, 0.0), "у края уже спуск");
        assert_eq!(segment(&pts, &jumps, [2.0, 10.0, 0.0]).0, 0, "далеко от края — ещё подход");
        let g = past_edge(&pts, 1, at_edge);
        assert!((g[0] - 5.6).abs() < 1e-3 && g[2].abs() < 1e-3, "точка за краем по направлению подхода: {g:?}");
        assert!(keys_for([g[0] - at_edge[0], 0.0]).iter().any(|&k| k), "клавиши жмутся, а не стоим у края");
    }
}

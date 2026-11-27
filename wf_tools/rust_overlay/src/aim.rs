//! Автонаведение прицела на ближайшего врага в пределах дистанции из GUI. Поток 100 Гц.
//!
//! Замкнутый контур: на каждом тике считаем, на сколько пикселей цель смещена от центра окна игры, и двигаем
//! мышь на долю этого смещения (`gain`). Чувствительность игры не нужна: ошибка сама уменьшается.
//! Работает только пока окно игры в фокусе, чтобы не уводить мышь из других программ.

use crate::Shared;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

#[derive(Clone, Copy)]
pub struct Aim { pub on: bool, pub autofire: bool, pub dist: f32, pub gain: f32, pub key: u32, pub visible_only: bool } // key — виртуальный код клавиши, 0 = нет
pub static AIM: Mutex<Aim> = Mutex::new(Aim { on: false, autofire: false, dist: 20.0, gain: 0.3, key: 0x76, visible_only: true }); // F7

/// Биты маски запросов PhysX (word0), с которыми форма участвует в проверке видимости. Детальные меши уровня,
/// повторяющие картинку, помечены 0x22 и только для запросов; коллизия движения (0x33C0ECD и т. п.) их не содержит
/// и включает невидимые стены.
pub const VIEW_BITS: u32 = 0x22;

/// Закрывает ли форма обзор: статическая, участвует в запросах сцены, не триггер, в маске есть VIEW_BITS.
/// Динамические формы (двери, тела врагов) не берём: их позы устаревают сразу после чтения.
pub fn blocks_view(s: &crate::geometry::ShapeInfo) -> bool {
    use crate::geometry::{FLAG_SCENE_QUERY, FLAG_TRIGGER};
    !s.dynamic && s.flags & FLAG_SCENE_QUERY != 0 && s.flags & FLAG_TRIGGER == 0 && s.query[0] & VIEW_BITS != 0
}

/// Высота головы над ступнями: глаза игрока и запасная точка врага, если голова из памяти не прочиталась (у игрока +0x4B0 ровно 1,6).
pub const HEAD: f32 = 1.6;

#[link(name = "user32")]
extern "system" { fn GetAsyncKeyState(key: i32) -> i16; }

/// Первая нажатая клавиша (без мыши) — для назначения хоткея в GUI.
pub fn pressed_key() -> Option<u32> { (0x08..0xFF).find(|&k| unsafe { GetAsyncKeyState(k as i32) } < 0) }

pub fn key_name(k: u32) -> String {
    match k { 0 => "нет".into(), 0x70..=0x87 => format!("F{}", k - 0x6F), 0x30..=0x39 | 0x41..=0x5A => (k as u8 as char).to_string(), _ => format!("0x{k:02X}") }
}
const DEADZONE_PX: f32 = 3.0;
/// Порог автострельбы по расстоянию прицела до цели (при высоте окна 1080): с гистерезисом, чтобы не дребезжала ЛКМ.
const FIRE_ON_PX: f32 = 30.0;
const FIRE_OFF_PX: f32 = 45.0;

static FIRING: AtomicBool = AtomicBool::new(false);

#[repr(C)]
struct Input { kind: u32, _pad: u32, dx: i32, dy: i32, data: u32, flags: u32, time: u32, _pad2: u32, extra: usize }

#[link(name = "user32")]
extern "system" {
    fn SendInput(n: u32, inputs: *const Input, size: i32) -> u32;
    fn GetForegroundWindow() -> isize;
    fn GetWindowThreadProcessId(window: isize, pid: *mut u32) -> u32;
}

pub fn game_focused(pid: u32) -> bool {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut p) != 0 && p == pid }
}

/// Когда автонаведение последний раз двигало прицел: автоход в паркуре в это время камеру не трогает.
pub static LAST_MOVE: Mutex<Option<std::time::Instant>> = Mutex::new(None);
/// Единый `Camera Arbiter` (ADR-0004), разделяемый между боевым наведением (`aim.rs`) и навигацией (`walk.rs`).
pub static ARBITER: Mutex<Option<crate::walk_core::CameraArbiter>> = Mutex::new(None);
/// Краткое окно высшего приоритета `Movement Core` в `Camera Arbiter` (окно/балкон/выход из ямы).
static NAV_PRIORITY_UNTIL: Mutex<Option<std::time::Instant>> = Mutex::new(None);

pub fn with_arbiter<R>(f: impl FnOnce(&mut crate::walk_core::CameraArbiter) -> R) -> R {
    let mut g = ARBITER.lock().unwrap();
    let arb = g.get_or_insert_with(crate::walk_core::CameraArbiter::new);
    f(arb)
}

pub fn set_nav_priority(dur: Duration) {
    let until = std::time::Instant::now() + dur;
    let mut g = NAV_PRIORITY_UNTIL.lock().unwrap();
    if g.is_none_or(|cur| until > cur) {
        *g = Some(until);
    }
}

pub fn nav_has_priority() -> bool {
    NAV_PRIORITY_UNTIL.lock().unwrap().is_some_and(|u| std::time::Instant::now() < u)
}
/// Последняя причина отказа/пропуска наводки (`""` — цель захвачена и ведётся).
static REJECT_REASON: RwLock<&'static str> = RwLock::new("");

pub fn reject_reason() -> &'static str {
    *REJECT_REASON.read().unwrap()
}

fn set_reject(reason: &'static str) {
    *REJECT_REASON.write().unwrap() = reason;
}

pub fn move_mouse(dx: i32, dy: i32) {
    let i = Input { kind: 0, _pad: 0, dx, dy, data: 0, flags: 0x0001, time: 0, _pad2: 0, extra: 0 }; // MOUSEEVENTF_MOVE
    unsafe { SendInput(1, &i, std::mem::size_of::<Input>() as i32); }
}

/// Удерживает или отпускает ЛКМ (идемпотентно, только при смене состояния).
fn set_fire(down: bool) {
    if FIRING.swap(down, Ordering::Relaxed) == down { return; }
    let flags = if down { 0x0002 } else { 0x0004 }; // MOUSEEVENTF_LEFTDOWN / MOUSEEVENTF_LEFTUP
    let i = Input { kind: 0, _pad: 0, dx: 0, dy: 0, data: 0, flags, time: 0, _pad2: 0, extra: 0 };
    unsafe { SendInput(1, &i, std::mem::size_of::<Input>() as i32); }
}

/// Отпускает ЛКМ при выходе из программы, чтобы кнопка стрельбы не осталась зажатой.
pub fn release_all() { set_fire(false); }

fn should_fire(err_px: f32, win_h: f32, was_firing: bool) -> bool {
    let scale = (win_h / 1080.0).max(0.5);
    let thresh = if was_firing { FIRE_OFF_PX } else { FIRE_ON_PX } * scale;
    err_px <= thresh
}

/// Смещение точки от центра окна в пикселях (x вправо, y вниз); None, если точка позади камеры.
pub fn offset_px(m: &[f32; 16], p: [f32; 3], size: [f32; 2]) -> Option<[f32; 2]> {
    let clip = |k: usize| p[0] * m[k] + p[1] * m[4 + k] + p[2] * m[8 + k] + m[12 + k];
    let w = clip(3);
    if !w.is_finite() || w <= 0.01 { return None; }
    let (x, y) = (clip(0) / w, clip(1) / w);
    (x.is_finite() && y.is_finite()).then(|| [x * size[0] / 2.0, -y * size[1] / 2.0])
}

pub fn start(shared: Arc<RwLock<Shared>>) {
    std::thread::spawn(move || {
    let (mut last_key, mut was_down) = (0, false);
    loop {
        std::thread::sleep(Duration::from_millis(10));
        // Блокировка живёт только в этом блоке: GUI берёт её каждый кадр и не должен ждать тяжёлую часть итерации.
        let cfg = {
            let mut g = AIM.lock().unwrap();
            // Хоткей переключает по фронту нажатия; при смене клавиши в GUI первое нажатие (назначение) не считается.
            let down = g.key != 0 && unsafe { GetAsyncKeyState(g.key as i32) } < 0;
            if g.key == last_key && down && !was_down { g.on = !g.on; }
            (last_key, was_down) = (g.key, down);
            *g
        };
        if !cfg.on { set_fire(false); set_reject("off"); continue; }
        let Some(snap) = shared.read().unwrap().snapshot.clone() else { set_fire(false); set_reject("no_snap"); continue };
        if snap.hidden || snap.updated.elapsed() > Duration::from_secs(1) || !game_focused(snap.pid) { set_fire(false); set_reject("unfocused"); continue; }
        let matrix = crate::LIVE.read().unwrap().unwrap_or(snap.matrix);
        let player = crate::LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
        let size = [snap.rect[2] as f32, snap.rect[3] as f32];
        // «Виден» = в кадре, перед камерой и луч от глаз игрока до головы цели не перекрыт геометрией уровня (PhysX);
        // пока геометрия не прочитана — приблизительно по навмешу (см. Nav::visible).
        let geom = if cfg.visible_only { crate::router::GEOM.read().unwrap().clone() } else { None };
        let coll = crate::router::COLLISION.read().unwrap().clone();
        let nav = if cfg.visible_only && geom.is_none() { crate::router::NAV.read().unwrap().clone() } else { None };
        let eye = [player[0], player[1] + HEAD, player[2]];
        // Проверка чистого выстрела от ствола (справа от камеры) по полной коллизии COLLISION на первые 6 м:
        // не даёт стрелять из взрывного оружия (Огрис и т. п.) в ближайшую колонну или косяк двери.
        let muzzle_clear = |head: [f32; 3]| -> bool {
            let Some(c) = coll.as_deref() else { return true };
            let (dx, dy, dz) = (head[0] - eye[0], head[1] - eye[1], head[2] - eye[2]);
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            if dist < 0.8 { return true; }
            let max_clear = crate::walk::tune().muzzle_clear_m.clamp(0.5, 25.0);
            let check_d = (dist - 0.5).clamp(0.5, max_clear);
            let k = check_d / dist;
            let end_c = [eye[0] + dx * k, eye[1] + dy * k, eye[2] + dz * k];
            if c.blocked(eye, end_c) { return false; }
            let hlen = dx.hypot(dz);
            if hlen > 0.2 {
                let (rx, rz) = (dz / hlen * 0.45, -dx / hlen * 0.45);
                let muzzle_r = [eye[0] + rx, eye[1] - 0.15, eye[2] + rz];
                let muzzle_l = [eye[0] - rx * 0.6, eye[1] - 0.15, eye[2] - rz * 0.6];
                if c.blocked(muzzle_r, end_c) || c.blocked(muzzle_l, end_c) { return false; }
            }
            true
        };
        // В режиме автохода во время эвакуации или захвата сбитой цели [X] не перехватываем камеру на прохожих мобов.
        let walking = crate::walk::active();
        if walking && nav_has_priority() {
            set_fire(false);
            set_reject("parkour_priority");
            continue;
        }
        let route_label = crate::router::ROUTE.read().unwrap().as_ref().and_then(|r| r.label);
        if walking && matches!(route_label, Some("Эвакуация" | "Захват: эвакуация" | "Зачистка: эвакуация" | "Захват: захватить [X]")) {
            set_fire(false);
            set_reject("phase_skip");
            continue;
        }
        // На захвате при автоходе приоритет — сама цель захвата; пока она дальше `cfg.dist`, не мешаем паркуру.
        let cap_marker = walking.then(|| {
            snap.objects.iter().find(|o| o.kind == "CaptureTargetObjectiveMarker")
        }).flatten();
        if let Some(cm) = cap_marker {
            let d_cap = ((cm.pos[0] - player[0]).powi(2) + (cm.pos[1] - player[1]).powi(2) + (cm.pos[2] - player[2]).powi(2)).sqrt();
            // В воздухе (во время BJ) стреляем по цели до 20 м без потери скорости, на земле — только ближе 7.5 м,
            // чтобы не тормозить паркур-погоню за убегающей целью.
            let max_cap_dist = if crate::walk::telemetry().grounded { cfg.dist.min(7.5) } else { cfg.dist.min(20.0) };
            if d_cap > max_cap_dist {
                set_fire(false);
                set_reject("far_cap");
                continue;
            }
        }
        let mut fail_reason: &'static str = "no_enemy";
        let target = if let Some(cm) = cap_marker {
            let cap_head = snap.objects.iter()
                .filter(|o| o.categories.iter().any(|c| c == "enemies"))
                .filter(|o| ((o.pos[0] - cm.pos[0]).powi(2) + (o.pos[1] - cm.pos[1]).powi(2) + (o.pos[2] - cm.pos[2]).powi(2)).sqrt() < 4.5)
                .min_by(|a, b| {
                    let da = (a.pos[0] - cm.pos[0]).hypot(a.pos[2] - cm.pos[2]);
                    let db = (b.pos[0] - cm.pos[0]).hypot(b.pos[2] - cm.pos[2]);
                    da.total_cmp(&db)
                })
                .map(|o| [o.pos[0], o.pos[1] + 0.90, o.pos[2]])
                .unwrap_or([cm.pos[0], cm.pos[1] + 0.3, cm.pos[2]]);
            match offset_px(&matrix, cap_head, size) {
                None => { fail_reason = "behind_cam"; None }
                Some(off) if cfg.visible_only && (off[0].abs() > size[0] / 2.0 || off[1].abs() > size[1] / 2.0) => {
                    fail_reason = "off_screen"; None
                }
                Some(off) => {
                    let vis = match (&geom, &nav) {
                        (Some(g), _) => !g.blocked(eye, cap_head),
                        (None, Some(nv)) => nv.visible(eye, cap_head),
                        _ => true,
                    };
                    if !vis {
                        fail_reason = "los_blocked"; None
                    } else if !muzzle_clear(cap_head) {
                        fail_reason = "muzzle_blocked"; None
                    } else {
                        Some((off, cm.distance, cap_head))
                    }
                }
            }
        } else {
            let mut best: Option<([f32; 2], f32, [f32; 3])> = None;
            for o in snap.objects.iter().filter(|o| o.distance <= cfg.dist && o.categories.iter().any(|c| c == "enemies")) {
                let head = o.head.unwrap_or([o.pos[0], o.pos[1] + HEAD, o.pos[2]]);
                let Some(off) = offset_px(&matrix, head, size) else {
                    if fail_reason == "no_enemy" { fail_reason = "behind_cam"; }
                    continue;
                };
                if cfg.visible_only && (off[0].abs() > size[0] / 2.0 || off[1].abs() > size[1] / 2.0) {
                    if matches!(fail_reason, "no_enemy" | "behind_cam") { fail_reason = "off_screen"; }
                    continue;
                }
                let vis = match (&geom, &nav) {
                    (Some(g), _) => !g.blocked(eye, head),
                    (None, Some(nv)) => nv.visible(eye, head),
                    _ => true,
                };
                if !vis {
                    if !matches!(fail_reason, "muzzle_blocked") { fail_reason = "los_blocked"; }
                    continue;
                }
                if !muzzle_clear(head) {
                    fail_reason = "muzzle_blocked";
                    continue;
                }
                if best.is_none_or(|b| o.distance < b.1) {
                    best = Some((off, o.distance, head));
                }
            }
            best
        };
        let Some(([ox, oy], _, target_world)) = target else { set_fire(false); set_reject(fail_reason); continue };
        set_reject("");
        let err = ox.hypot(oy);
        let fire = cfg.autofire && should_fire(err, size[1], FIRING.load(Ordering::Relaxed));
        if fire {
            // Импульсный сброс ЛКМ каждые 180 мс позволяет быстро стрелять и из полуавтомата (Кува Огрис), и из автомата.
            static LAST_PULSE: Mutex<Option<std::time::Instant>> = Mutex::new(None);
            let mut lp = LAST_PULSE.lock().unwrap();
            if FIRING.load(Ordering::Relaxed) && lp.is_some_and(|t| t.elapsed() >= Duration::from_millis(180)) {
                set_fire(false);
                std::thread::sleep(Duration::from_millis(25));
                set_fire(true);
                *lp = Some(std::time::Instant::now());
            } else {
                if !FIRING.load(Ordering::Relaxed) { *lp = Some(std::time::Instant::now()); }
                set_fire(true);
            }
        } else {
            set_fire(false);
        }
        *LAST_MOVE.lock().unwrap() = Some(std::time::Instant::now());
        if err < DEADZONE_PX { continue; }
        let cs = with_arbiter(|arb| {
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64);
            let tp = crate::walk::tune();
            let (step, _) = arb.step_toward_point_tuned(&matrix, eye, target_world, 0.01, now_ms, size[1], true, tp);
            step
        });
        if cs.dx_px != 0 || cs.dy_px != 0 {
            move_mouse(cs.dx_px, cs.dy_px);
        }
    }});
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn offset_is_zero_at_center_and_none_behind() {
        let m = [1.,0.,0.,0., 0.,1.,0.,0., 0.,0.,1.,0., 0.,0.,0.,1.];
        assert_eq!(offset_px(&m, [0.,0.,0.], [100., 100.]), Some([0., 0.]));
        assert_eq!(offset_px(&m, [0.5,0.5,0.], [100., 100.]), Some([25., -25.]));
        let mut behind = m; behind[15] = -1.;
        assert_eq!(offset_px(&behind, [0.,0.,0.], [100., 100.]), None);
    }

    #[test] fn autofire_threshold_uses_hysteresis_and_scales_with_height() {
        assert!(should_fire(26.0, 1080.0, false));
        assert!(!should_fire(36.0, 1080.0, false));
        assert!(should_fire(36.0, 1080.0, true), "гистерезис держит огонь до FIRE_OFF_PX");
        assert!(!should_fire(48.0, 1080.0, true));
        assert!(should_fire(45.0, 2160.0, false), "на 4K порог масштабируется с высотой окна");
    }
}

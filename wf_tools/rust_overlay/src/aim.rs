//! Автонаведение прицела на ближайшего врага в пределах дистанции из GUI. Поток 100 Гц.
//!
//! Замкнутый контур: на каждом тике считаем, на сколько пикселей цель смещена от центра окна игры, и двигаем
//! мышь на долю этого смещения (`gain`). Чувствительность игры не нужна: ошибка сама уменьшается.
//! Работает только пока окно игры в фокусе, чтобы не уводить мышь из других программ.

use crate::Shared;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

#[derive(Clone, Copy)]
pub struct Aim { pub on: bool, pub dist: f32, pub gain: f32, pub key: u32, pub visible_only: bool } // key — виртуальный код клавиши, 0 = нет
pub static AIM: Mutex<Aim> = Mutex::new(Aim { on: false, dist: 20.0, gain: 0.3, key: 0x76, visible_only: true }); // F7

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
const MAX_STEP_PX: f32 = 60.0;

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

pub fn move_mouse(dx: i32, dy: i32) {
    let i = Input { kind: 0, _pad: 0, dx, dy, data: 0, flags: 0x0001, time: 0, _pad2: 0, extra: 0 }; // MOUSEEVENTF_MOVE
    unsafe { SendInput(1, &i, std::mem::size_of::<Input>() as i32); }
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
        if !cfg.on { continue; }
        let Some(snap) = shared.read().unwrap().snapshot.clone() else { continue };
        if snap.hidden || snap.updated.elapsed() > Duration::from_secs(1) || !game_focused(snap.pid) { continue; }
        let matrix = crate::LIVE.read().unwrap().unwrap_or(snap.matrix);
        let size = [snap.rect[2] as f32, snap.rect[3] as f32];
        // «Виден» = в кадре, перед камерой и луч от глаз игрока до головы цели не перекрыт геометрией уровня (PhysX);
        // пока геометрия не прочитана — приблизительно по навмешу (см. Nav::visible).
        let geom = if cfg.visible_only { crate::router::GEOM.read().unwrap().clone() } else { None };
        let nav = if cfg.visible_only && geom.is_none() { crate::router::NAV.read().unwrap().clone() } else { None };
        let eye = [snap.player[0], snap.player[1] + HEAD, snap.player[2]];
        let Some(([ox, oy], _, _)) = snap.objects.iter()
            .filter(|o| o.distance <= cfg.dist && o.categories.iter().any(|c| c == "enemies"))
            .map(|o| (o.head.unwrap_or([o.pos[0], o.pos[1] + HEAD, o.pos[2]]), o.distance))
            .filter_map(|(head, d)| offset_px(&matrix, head, size).map(|off| (off, d, head)))
            .filter(|(off, _, _)| !cfg.visible_only || (off[0].abs() <= size[0] / 2.0 && off[1].abs() <= size[1] / 2.0))
            .filter(|(_, _, head)| match (&geom, &nav) {
                (Some(g), _) => !g.blocked(eye, *head),
                (None, Some(nv)) => nv.visible(eye, *head),
                _ => true,
            })
            .min_by(|a, b| a.1.total_cmp(&b.1)) else { continue };
        if ox.hypot(oy) < DEADZONE_PX { continue; }
        let step = |v: f32| (v * cfg.gain).clamp(-MAX_STEP_PX, MAX_STEP_PX).round() as i32;
        move_mouse(step(ox), step(oy));
        *LAST_MOVE.lock().unwrap() = Some(std::time::Instant::now());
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
}

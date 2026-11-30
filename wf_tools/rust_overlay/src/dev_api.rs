//! Локальный HTTP/JSON API разработки внутри `warframe-overlay` (`127.0.0.1:47291`).
//!
//! Обеспечивает агентный доступ в стиле CLI-Anything без расхода лишних vision-токенов:
//! - JSON-first телеметрия (`/state`, `/route`, `/objects`, `/raycast`, `/trace/report`, `/trace/events`);
//! - точечные компактные изображения по запросу (`/screenshot` JPEG ≤960×540 или кроп миникарты/HUD,
//!   `/map` программный 2D-рентген 512×512 PNG навмеша/PhysX/маршрута/лучей,
//!   `/trace/strip` контакт-лист 2×2 вокруг инцидента в одном JPEG);
//! - фоновый «чёрный ящик» 20 Гц с авто-триггерами событий и кольцевым буфером кадров;
//! - «горячий» тюнинг параметров (`/tune`), управление (`/ctrl`) и безопасный таймер автотеста (`/run`).

mod cinematics;
mod hf_record;
mod probe;

pub fn probe_active() -> bool {
    probe::PROBE_ACTIVE.load(Ordering::SeqCst)
}
use crate::dev_proto::*;
use crate::{Shared, Snapshot};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{self, FilterType};
use image::{Rgb, RgbImage};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_CAPTURE_FILES: usize = 30;
const MAX_INCIDENT_MISSIONS: usize = 3;
const MAX_SAMPLES: usize = 12000; // 600 с на 20 Гц (раньше 120 с: длинные прогоны теряли начало)
const MAX_EVENTS: usize = 200;
const THUMB_W: u32 = 480;
const THUMB_H: u32 = 270;
const THUMB_RING: usize = 8;

/// Команда на переключение радара из `dev_api` (применяется в `App::update` для синхронизации чекбокса GUI).
pub static RADAR_CMD: Mutex<Option<bool>> = Mutex::new(None);

#[derive(Clone)]
struct Sample {
    ts: Instant,
    ts_ms: u64,
    player: [f32; 3],
    speed: f32,
    grounded: bool,
    has_route: bool,
    stuck: bool,
    backtracking: bool,
    close_block: bool,
    aiming: bool,
    bj_clear: f32,
    roll_clear: f32,
    stop_dist: f32,
    keys: [bool; 5],
    action: String,
    phase: String,
    wall_hits: u64,
    backtracks: u64,
    stuck_events: u64,
    bj_reject: String,
    aim_reject: String,
    tile_id: String,
    goal_angle_deg: f32,
    leg_idx: usize,
    ceil_ok: bool,
    arc_ok: bool,
    route_mode: String,
    route_gen: u64,
    rebuild_reason: String,
    cam_vel: f32,
    cam_accel: f32,
    dyn_obs_near: usize,
    wall_clips: usize,
}

struct StoredEvent {
    info: TraceEvent,
    frames: Vec<RgbImage>, // до 4 кадров 480×270: [-1.5s, -0.5s, 0s, +0.5s]
    need_after_at: Option<Instant>,
}

struct Recorder {
    recording: bool,
    started_at: Instant,
    start_counters: WalkCounters,
    samples: VecDeque<Sample>,
    events: VecDeque<StoredEvent>,
    next_event_id: u64,
    thumbs: VecDeque<(Instant, RgbImage)>,
    last_thumb: Instant,
    // Предыдущие состояния для детектора переходов (edge-triggered events)
    prev_stuck: bool,
    prev_backtrack: bool,
    prev_has_route: bool,
    prev_has_exit: bool,
    prev_phase: String,
    prev_wall_hits: u64,
    last_route_lost: Instant,
    last_bj_blocked: Instant,
    last_map_save: Instant,
    // Персистентная статистика по тайлам и авто-дамп инцидентов последнего забега
    auto_dump: bool,
    auto_dumps_n: usize,
    last_dump_tile: HashMap<String, Instant>,
    cur_tile: String,
    cur_tile_since: Instant,
    cur_tile_spd_sum: f32,
    cur_tile_samples: usize,
    mission_id: u64,
    in_mission: bool,
    last_nav_tris: usize,
}

impl Default for Recorder {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            recording: false,
            started_at: now,
            start_counters: WalkCounters::default(),
            samples: VecDeque::with_capacity(MAX_SAMPLES),
            events: VecDeque::with_capacity(MAX_EVENTS),
            next_event_id: 1,
            thumbs: VecDeque::with_capacity(THUMB_RING),
            last_thumb: now - Duration::from_secs(10),
            prev_stuck: false,
            prev_backtrack: false,
            prev_has_route: false,
            prev_has_exit: false,
            prev_phase: String::new(),
            prev_wall_hits: 0,
            last_route_lost: now - Duration::from_secs(10),
            last_bj_blocked: now - Duration::from_secs(10),
            last_map_save: now - Duration::from_secs(10),
            auto_dump: true,
            auto_dumps_n: 0,
            last_dump_tile: HashMap::new(),
            cur_tile: String::new(),
            cur_tile_since: now,
            cur_tile_spd_sum: 0.0,
            cur_tile_samples: 0,
            mission_id: now_ms(),
            in_mission: false,
            last_nav_tris: 0,
        }
    }
}

static RECORDER: Mutex<Option<Recorder>> = Mutex::new(None);
static RUN_CANCEL: AtomicBool = AtomicBool::new(false);

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn capture_dir() -> PathBuf {
    let dir = std::env::var_os("WF_DEV_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("warframe_dev_captures"));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn prune_capture_dir(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(SystemTime, PathBuf)> = rd.flatten()
        .filter_map(|e| {
            let p = e.path();
            let ext = p.extension()?.to_str()?;
            if !matches!(ext, "jpg" | "jpeg" | "png") { return None; }
            let m = e.metadata().ok()?.modified().ok()?;
            Some((m, p))
        })
        .collect();
    if files.len() <= MAX_CAPTURE_FILES { return; }
    files.sort_by_key(|(m, _)| *m);
    for (_, p) in files.iter().take(files.len() - MAX_CAPTURE_FILES) {
        let _ = std::fs::remove_file(p);
    }
}

fn encode_jpeg(img: &RgbImage, quality: u8) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    let mut enc = JpegEncoder::new_with_quality(&mut buf, quality.clamp(30, 95));
    enc.encode(img.as_raw(), img.width(), img.height(), image::ExtendedColorType::Rgb8)
        .map_err(|e| format!("jpeg encode: {e}"))?;
    Ok(buf)
}

// ---------- Win32 GDI захват окна игры ----------

#[repr(C)]
struct BitmapInfoHeader {
    size: u32, width: i32, height: i32, planes: u16, bit_count: u16, compression: u32,
    size_image: u32, xpels: i32, ypels: i32, clr_used: u32, clr_important: u32,
}

#[link(name = "user32")]
extern "system" {
    fn GetDC(hwnd: isize) -> isize;
    fn ReleaseDC(hwnd: isize, hdc: isize) -> i32;
    fn SetCursorPos(x: i32, y: i32) -> i32;
}

#[repr(C)]
struct RawKeyInput { kind: u32, _pad: u32, vk: u16, scan: u16, flags: u32, time: u32, _pad2: u32, extra: usize, _tail: u64 }

#[repr(C)]
struct RawMouseInput { kind: u32, _pad: u32, dx: i32, dy: i32, data: u32, flags: u32, time: u32, _pad2: u32, extra: usize }

#[allow(clashing_extern_declarations)]
#[link(name = "user32")]
extern "system" {
    fn SendInput(n: u32, inputs: *const u8, size: i32) -> u32;
}

fn send_scan(scan: u16, down: bool) {
    let flags = 0x0008 | if down { 0 } else { 0x0002 }; // KEYEVENTF_SCANCODE | KEYUP
    let inp = RawKeyInput { kind: 1, _pad: 0, vk: 0, scan, flags, time: 0, _pad2: 0, extra: 0, _tail: 0 };
    unsafe { SendInput(1, (&inp as *const RawKeyInput).cast(), std::mem::size_of::<RawKeyInput>() as i32); }
}

fn send_unicode_char(ch: u16) {
    let down = RawKeyInput { kind: 1, _pad: 0, vk: 0, scan: ch, flags: 0x0004, time: 0, _pad2: 0, extra: 0, _tail: 0 };
    let up = RawKeyInput { kind: 1, _pad: 0, vk: 0, scan: ch, flags: 0x0004 | 0x0002, time: 0, _pad2: 0, extra: 0, _tail: 0 };
    unsafe {
        SendInput(1, (&down as *const RawKeyInput).cast(), std::mem::size_of::<RawKeyInput>() as i32);
        SendInput(1, (&up as *const RawKeyInput).cast(), std::mem::size_of::<RawKeyInput>() as i32);
    }
}

fn send_mouse_btn(flags: u32) {
    let inp = RawMouseInput { kind: 0, _pad: 0, dx: 0, dy: 0, data: 0, flags, time: 0, _pad2: 0, extra: 0 };
    unsafe { SendInput(1, (&inp as *const RawMouseInput).cast(), std::mem::size_of::<RawMouseInput>() as i32); }
}

fn key_to_scancode(name: &str) -> Option<u16> {
    Some(match name.to_ascii_lowercase().as_str() {
        "esc" | "escape" => 0x01,
        "1" => 0x02, "2" => 0x03, "3" => 0x04, "4" => 0x05, "5" => 0x06,
        "6" => 0x07, "7" => 0x08, "8" => 0x09, "9" => 0x0A, "0" => 0x0B,
        "backspace" => 0x0E, "tab" => 0x0F,
        "q" => 0x10, "w" => 0x11, "e" => 0x12, "r" => 0x13, "t" => 0x14,
        "y" => 0x15, "u" => 0x16, "i" => 0x17, "o" => 0x18, "p" => 0x19,
        "enter" | "return" => 0x1C, "ctrl" | "lctrl" => 0x1D,
        "a" => 0x1E, "s" => 0x1F, "d" => 0x20, "f" => 0x21, "g" => 0x22,
        "h" => 0x23, "j" => 0x24, "k" => 0x25, "l" => 0x26,
        "shift" | "lshift" => 0x2A,
        "z" => 0x2C, "x" => 0x2D, "c" => 0x2E, "v" => 0x2F, "b" => 0x30,
        "n" => 0x31, "m" => 0x32,
        "alt" | "lalt" => 0x38, "space" => 0x39,
        "f1" => 0x3B, "f2" => 0x3C, "f3" => 0x3D, "f4" => 0x3E,
        "f5" => 0x3F, "f6" => 0x40, "f7" => 0x41, "f8" => 0x42,
        _ => return None,
    })
}

fn execute_input(shared: &RwLock<Shared>, req: &InputRequest) -> Result<InputResponse, String> {
    let snap = shared.read().unwrap().snapshot.clone().ok_or("нет активного снимка игры")?;
    if snap.hidden || !crate::aim::game_focused(snap.pid) {
        let fg = crate::aim::foreground_pid();
        return Err(format!("окно Warframe не в фокусе — ввод заблокирован для безопасности (hidden={} fg_pid={} wf_pid={})", snap.hidden, fg, snap.pid));
    }
    let [ox, oy, w, h] = snap.rect;
    match req {
        InputRequest::Key { key, hold_ms } => {
            let scan = key_to_scancode(key).ok_or_else(|| format!("неизвестная клавиша: '{key}'"))?;
            let hold = (*hold_ms).clamp(35, 3000);
            send_scan(scan, true);
            std::thread::sleep(Duration::from_millis(hold));
            send_scan(scan, false);
            Ok(InputResponse { ok: true, detail: format!("key {key} ({hold}ms)") })
        }
        InputRequest::Move { nx, ny } => {
            let x = ox + (nx.clamp(0.0, 1.0) * w as f32).round() as i32;
            let y = oy + (ny.clamp(0.0, 1.0) * h as f32).round() as i32;
            unsafe { SetCursorPos(x, y); }
            Ok(InputResponse { ok: true, detail: format!("move ({x},{y})") })
        }
        InputRequest::Click { nx, ny, right, double } => {
            let x = ox + (nx.clamp(0.0, 1.0) * w as f32).round() as i32;
            let y = oy + (ny.clamp(0.0, 1.0) * h as f32).round() as i32;
            unsafe { SetCursorPos(x, y); }
            std::thread::sleep(Duration::from_millis(40));
            let (down, up) = if *right { (0x0008, 0x0010) } else { (0x0002, 0x0004) };
            let clicks = if *double { 2 } else { 1 };
            for c in 0..clicks {
                send_mouse_btn(down);
                std::thread::sleep(Duration::from_millis(40));
                send_mouse_btn(up);
                if c + 1 < clicks { std::thread::sleep(Duration::from_millis(70)); }
            }
            Ok(InputResponse { ok: true, detail: format!("click ({x},{y}) right={right} double={double}") })
        }
        InputRequest::Type { text } => {
            for ch in text.encode_utf16() {
                send_unicode_char(ch);
                std::thread::sleep(Duration::from_millis(15));
            }
            Ok(InputResponse { ok: true, detail: format!("typed {} chars", text.chars().count()) })
        }
    }
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(hdc: isize) -> isize;
    fn DeleteDC(hdc: isize) -> i32;
    fn CreateCompatibleBitmap(hdc: isize, cx: i32, cy: i32) -> isize;
    fn SelectObject(hdc: isize, h: isize) -> isize;
    fn DeleteObject(h: isize) -> i32;
    fn BitBlt(dst: isize, x: i32, y: i32, cx: i32, cy: i32, src: isize, x1: i32, y1: i32, rop: u32) -> i32;
    fn GetDIBits(hdc: isize, hbm: isize, start: u32, lines: u32, bits: *mut u8, bmi: *mut BitmapInfoHeader, usage: u32) -> i32;
}

/// Захватывает прямоугольник экрана `[x, y, w, h]` в `RgbImage`.
fn capture_screen_rect(rect: [i32; 4]) -> Result<RgbImage, String> {
    let [x, y, w, h] = rect;
    if w <= 0 || h <= 0 || w > 8192 || h > 8192 {
        return Err(format!("некорректный размер окна: {w}x{h}"));
    }
    unsafe {
        let screen = GetDC(0);
        if screen == 0 { return Err("GetDC(0) failed".into()); }
        let mem = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, w, h);
        if mem == 0 || bmp == 0 {
            if bmp != 0 { DeleteObject(bmp); }
            if mem != 0 { DeleteDC(mem); }
            ReleaseDC(0, screen);
            return Err("CreateCompatibleBitmap failed".into());
        }
        let prev = SelectObject(mem, bmp);
        let ok = BitBlt(mem, 0, 0, w, h, screen, x, y, 0x00CC0020 | 0x40000000); // SRCCOPY | CAPTUREBLT
        let mut hdr = BitmapInfoHeader {
            size: std::mem::size_of::<BitmapInfoHeader>() as u32,
            width: w, height: -h, // top-down DIB
            planes: 1, bit_count: 32, compression: 0,
            size_image: 0, xpels: 0, ypels: 0, clr_used: 0, clr_important: 0,
        };
        let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
        let lines = if ok != 0 { GetDIBits(mem, bmp, 0, h as u32, bgra.as_mut_ptr(), &mut hdr, 0) } else { 0 };
        SelectObject(mem, prev);
        DeleteObject(bmp);
        DeleteDC(mem);
        ReleaseDC(0, screen);
        if lines == 0 { return Err("BitBlt/GetDIBits failed".into()); }
        let mut rgb = Vec::with_capacity((w as usize) * (h as usize) * 3);
        for px in bgra.chunks_exact(4) {
            rgb.push(px[2]);
            rgb.push(px[1]);
            rgb.push(px[0]);
        }
        RgbImage::from_raw(w as u32, h as u32, rgb).ok_or_else(|| "RgbImage::from_raw failed".into())
    }
}

fn crop_rect(rect: [i32; 4], crop: &str) -> [i32; 4] {
    let [x, y, w, h] = rect;
    let u = h as f32 / 1080.0;
    match crop {
        "minimap" => {
            let x0 = (24.0 * u).round() as i32;
            let y0 = (28.0 * u).round() as i32;
            let cw = (320.0 * u).round() as i32;
            let ch = (210.0 * u).round() as i32;
            [x + x0, y + y0, cw.min(w - x0).max(16), ch.min(h - y0).max(16)]
        }
        "center" => {
            let cw = (w / 2).max(16);
            let ch = (h / 2).max(16);
            [x + (w - cw) / 2, y + (h - ch) / 2, cw, ch]
        }
        "hud" => {
            let cw = ((w as f32 * 0.65) as i32).max(16);
            let ch = ((h as f32 * 0.65) as i32).max(16);
            [x, y, cw.min(w), ch.min(h)]
        }
        _ => rect,
    }
}

fn take_screenshot(shared: &RwLock<Shared>, crop: &str, max_w: u32, quality: u8) -> Result<ScreenshotResponse, String> {
    let snap = shared.read().unwrap().snapshot.clone().ok_or("нет активного снимка игры")?;
    if snap.hidden { return Err("окно Warframe свёрнуто".into()); }
    let sub = crop_rect(snap.rect, crop);
    let mut img = capture_screen_rect(sub)?;
    let max_w = max_w.clamp(160, 1920);
    if img.width() > max_w {
        let new_h = ((img.height() as f32) * (max_w as f32 / img.width() as f32)).round().max(1.0) as u32;
        img = imageops::resize(&img, max_w, new_h, FilterType::Triangle);
    }
    let bytes = encode_jpeg(&img, quality)?;
    let dir = capture_dir();
    let path = dir.join(format!("shot_{}_{}.jpg", crop, now_ms()));
    std::fs::write(&path, &bytes).map_err(|e| format!("write screenshot: {e}"))?;
    prune_capture_dir(&dir);
    let tel = crate::walk::telemetry();
    let st = crate::scenarios::STATUS.lock().unwrap().clone();
    let player = crate::LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
    Ok(ScreenshotResponse {
        path: path.to_string_lossy().into_owned(),
        crop: crop.into(),
        width: img.width(),
        height: img.height(),
        bytes: bytes.len(),
        player,
        action: tel.action,
        phase: st.phase.into(),
    })
}

// ---------- Программный 2D-«рентген» (512×512 PNG) ----------

fn put_px(img: &mut RgbImage, x: i32, y: i32, c: [u8; 3]) {
    if x >= 0 && y >= 0 && (x as u32) < img.width() && (y as u32) < img.height() {
        img.put_pixel(x as u32, y as u32, Rgb(c));
    }
}

fn draw_line(img: &mut RgbImage, x0: i32, y0: i32, x1: i32, y1: i32, c: [u8; 3], thick: i32) {
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let (mut x, mut y, mut err) = (x0, y0, dx + dy);
    let steps = (dx.max(-dy) + 1).min(4096);
    for _ in 0..steps {
        if thick <= 1 {
            put_px(img, x, y, c);
        } else {
            for ox in -1i32..=1 { for oy in -1i32..=1 { if ox.abs() + oy.abs() <= thick - 1 { put_px(img, x + ox, y + oy, c); } } }
        }
        if x == x1 && y == y1 { break; }
        let e2 = 2 * err;
        if e2 >= dy { err += dy; x += sx; }
        if e2 <= dx { err += dx; y += sy; }
    }
}

fn draw_disc(img: &mut RgbImage, cx: i32, cy: i32, r: i32, c: [u8; 3]) {
    let r2 = r * r;
    for dy in -r..=r {
        for dx in -r..=r {
            if dx * dx + dy * dy <= r2 { put_px(img, cx + dx, cy + dy, c); }
        }
    }
}

fn draw_circle(img: &mut RgbImage, cx: i32, cy: i32, r: i32, c: [u8; 3]) {
    let steps = (r * 6).max(24);
    let mut prev = None;
    for i in 0..=steps {
        let a = (i as f32) * std::f32::consts::TAU / (steps as f32);
        let p = (cx + (a.cos() * r as f32).round() as i32, cy + (a.sin() * r as f32).round() as i32);
        if let Some((px, py)) = prev { draw_line(img, px, py, p.0, p.1, c, 1); }
        prev = Some(p);
    }
}

const MAP_BG: [u8; 3] = [14, 17, 22];

#[inline]
fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t).round().clamp(0.0, 255.0) as u8
}

#[inline]
fn blend_rgb(fg: [u8; 3], bg: [u8; 3], alpha: f32) -> [u8; 3] {
    [
        lerp_u8(bg[0], fg[0], alpha),
        lerp_u8(bg[1], fg[1], alpha),
        lerp_u8(bg[2], fg[2], alpha),
    ]
}

fn clip_line(p0: (f32, f32), p1: (f32, f32), max_x: f32, max_y: f32) -> Option<(i32, i32, i32, i32)> {
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    let dx = p1.0 - p0.0;
    let dy = p1.1 - p0.1;
    for (p, q) in [(-dx, p0.0), (dx, max_x - p0.0), (-dy, p0.1), (dy, max_y - p0.1)] {
        if p.abs() < 1e-6 {
            if q < 0.0 { return None; }
        } else {
            let r = q / p;
            if p < 0.0 {
                if r > t1 { return None; }
                t0 = t0.max(r);
            } else {
                if r < t0 { return None; }
                t1 = t1.min(r);
            }
        }
    }
    Some((
        (p0.0 + t0 * dx).round() as i32,
        (p0.1 + t0 * dy).round() as i32,
        (p0.0 + t1 * dx).round() as i32,
        (p0.1 + t1 * dy).round() as i32,
    ))
}

fn draw_line_clipped(img: &mut RgbImage, p0: (f32, f32), p1: (f32, f32), c: [u8; 3], thick: i32) {
    let max_x = (img.width().saturating_sub(1)) as f32;
    let max_y = (img.height().saturating_sub(1)) as f32;
    if let Some((x0, y0, x1, y1)) = clip_line(p0, p1, max_x, max_y) {
        draw_line(img, x0, y0, x1, y1, c, thick);
    }
}

fn fill_tri(img: &mut RgbImage, a: (f32, f32), b: (f32, f32), c: (f32, f32), col: [u8; 3]) {
    let w = img.width() as i32;
    let h = img.height() as i32;
    let min_x = a.0.min(b.0).min(c.0).floor().max(0.0) as i32;
    let max_x = a.0.max(b.0).max(c.0).ceil().min((w - 1) as f32) as i32;
    let min_y = a.1.min(b.1).min(c.1).floor().max(0.0) as i32;
    let max_y = a.1.max(b.1).max(c.1).ceil().min((h - 1) as f32) as i32;
    if min_x > max_x || min_y > max_y { return; }
    let edge = |p: (f32, f32), q: (f32, f32), r: (f32, f32)| -> f32 {
        (r.0 - p.0) * (q.1 - p.1) - (r.1 - p.1) * (q.0 - p.0)
    };
    let area = edge(a, b, c);
    if area.abs() < 1e-4 { return; }
    let sign = area.signum();
    let px_col = Rgb(col);
    for y in min_y..=max_y {
        let fy = y as f32 + 0.5;
        for x in min_x..=max_x {
            let p = (x as f32 + 0.5, fy);
            if edge(a, b, p) * sign >= 0.0
                && edge(b, c, p) * sign >= 0.0
                && edge(c, a, p) * sign >= 0.0
            {
                img.put_pixel(x as u32, y as u32, px_col);
            }
        }
    }
}

fn edge_floor_band(e: &wf_nav::level_render::FeatureEdge, ref_y: f32) -> wf_nav::level_render::FloorBand {
    if e.y_min <= ref_y + 3.0 && e.y_max >= ref_y - 3.0 {
        wf_nav::level_render::FloorBand::Current
    } else {
        wf_nav::level_render::floor_band(0.5 * (e.y_min + e.y_max), ref_y)
    }
}

fn hf_elevation_color(h_norm: f32, band: wf_nav::level_render::FloorBand) -> [u8; 3] {
    let t = h_norm.clamp(0.0, 1.0);
    let base = if t < 0.5 {
        let u = t * 2.0;
        [lerp_u8(24, 36, u), lerp_u8(52, 78, u), lerp_u8(72, 56, u)]
    } else {
        let u = (t - 0.5) * 2.0;
        [lerp_u8(36, 102, u), lerp_u8(78, 88, u), lerp_u8(56, 52, u)]
    };
    match band {
        wf_nav::level_render::FloorBand::Current => base,
        wf_nav::level_render::FloorBand::Upper => blend_rgb([160, 125, 62], MAP_BG, 0.35),
        wf_nav::level_render::FloorBand::Lower => blend_rgb([55, 100, 155], MAP_BG, 0.35),
    }
}

fn nav_contour_color(band: wf_nav::level_render::FloorBand) -> [u8; 3] {
    match band {
        wf_nav::level_render::FloorBand::Current => [78, 128, 168],
        wf_nav::level_render::FloorBand::Upper => blend_rgb([210, 160, 75], MAP_BG, 0.35),
        wf_nav::level_render::FloorBand::Lower => blend_rgb([75, 135, 210], MAP_BG, 0.35),
    }
}

fn edge_style(layer: wf_nav::level_render::LayerKind, band: wf_nav::level_render::FloorBand) -> ([u8; 3], i32) {
    use wf_nav::level_render::{FloorBand, LayerKind};
    match band {
        FloorBand::Current => match layer {
            LayerKind::StaticCollision => ([230, 105, 95], 1),
            LayerKind::SightGeometry => ([195, 185, 130], 1),
            LayerKind::VisualStatic => ([125, 140, 160], 1),
            LayerKind::HeightField => ([65, 105, 85], 1),
            LayerKind::DynamicObstacle => ([255, 165, 55], 2),
            _ => ([150, 165, 185], 1),
        },
        FloorBand::Upper => match layer {
            LayerKind::StaticCollision => (blend_rgb([235, 175, 75], MAP_BG, 0.45), 1),
            LayerKind::DynamicObstacle => (blend_rgb([255, 185, 70], MAP_BG, 0.50), 1),
            LayerKind::SightGeometry => (blend_rgb([210, 165, 85], MAP_BG, 0.38), 1),
            _ => (blend_rgb([190, 150, 80], MAP_BG, 0.32), 1),
        },
        FloorBand::Lower => match layer {
            LayerKind::StaticCollision => (blend_rgb([85, 155, 235], MAP_BG, 0.45), 1),
            LayerKind::DynamicObstacle => (blend_rgb([95, 180, 250], MAP_BG, 0.50), 1),
            LayerKind::SightGeometry => (blend_rgb([90, 145, 210], MAP_BG, 0.38), 1),
            _ => (blend_rgb([80, 130, 190], MAP_BG, 0.32), 1),
        },
    }
}

fn render_map_image_from_level(
    level: &wf_nav::level_render::LevelGeometry,
    player: [f32; 3],
    basis: ([f32; 2], [f32; 2]),
    radius: f32,
    size: u32,
    clearance: Option<&crate::geometry::WorldClearance>,
) -> RgbImage {
    use wf_nav::level_render::{floor_band, FloorBand, LayerKind};
    let size = size.clamp(256, 1024);
    let radius = radius.clamp(8.0, 120.0);
    let half = (size as f32) * 0.5;
    let scale = half / radius;
    let to_px_f = |q: [f32; 3]| -> (f32, f32) {
        let r = crate::route::to_radar(basis, q[0] - player[0], q[2] - player[2]);
        (half + r[0] * scale, half - r[1] * scale)
    };

    let mut img = RgbImage::from_pixel(size, size, Rgb(MAP_BG));

    // 0. Опциональная тепловая карта `Clearance Field` (`--clearance`).
    if let Some(wc) = clearance {
        let step_px = 4u32;
        let mut py = 0u32;
        while py < size {
            let mut px = 0u32;
            while px < size {
                let rx = (px as f32 + 2.0 - half) / scale;
                let ry = (half - (py as f32 + 2.0)) / scale;
                let wx = player[0] + basis.0[0] * rx + basis.1[0] * ry;
                let wz = player[2] + basis.0[1] * rx + basis.1[1] * ry;
                if let Some(c) = wc.clearance([wx, player[1] + 1.0, wz]) {
                    let col = if c < 0.7 {
                        Rgb([72, 22, 26])
                    } else if c < 1.4 {
                        Rgb([62, 52, 20])
                    } else {
                        Rgb([18, 52, 34])
                    };
                    for dy in 0..step_px {
                        for dx in 0..step_px {
                            if px + dx < size && py + dy < size {
                                img.put_pixel(px + dx, py + dy, col);
                            }
                        }
                    }
                }
                px += step_px;
            }
            py += step_px;
        }
    }

    // 1. Ячейки `HeightField` (дырки уже пропущены в `LevelGeometry::build`) с градиентом высоты.
    for target_band in [FloorBand::Lower, FloorBand::Upper, FloorBand::Current] {
        for cell in &level.hf_cells {
            let band = floor_band(cell.y_avg, player[1]);
            if band != target_band { continue; }
            let col = hf_elevation_color(cell.h_norm, band);
            let p0 = to_px_f(cell.corners[0]);
            let p1 = to_px_f(cell.corners[1]);
            let p2 = to_px_f(cell.corners[2]);
            let p3 = to_px_f(cell.corners[3]);
            fill_tri(&mut img, p0, p1, p2, col);
            fill_tri(&mut img, p0, p2, p3, col);
        }
    }

    // 2. Сетка каждые 5 м (концентрические кольца + оси) для мгновенной оценки масштаба.
    let mut step = 5.0f32;
    while step < radius {
        draw_circle(&mut img, half as i32, half as i32, (step * scale).round() as i32, [24, 30, 38]);
        step += 5.0;
    }
    draw_line(&mut img, 0, half as i32, size as i32 - 1, half as i32, [26, 33, 42], 1);
    draw_line(&mut img, half as i32, 0, half as i32, size as i32 - 1, [26, 33, 42], 1);

    // 3. Внешние и дырочные контуры `Navigation Mesh` (без диагоналей треугольников) по этажам.
    for target_band in [FloorBand::Lower, FloorBand::Upper, FloorBand::Current] {
        let col = nav_contour_color(target_band);
        for c in &level.nav_contours {
            if floor_band(c.y_avg, player[1]) != target_band { continue; }
            draw_line_clipped(&mut img, to_px_f(c.a), to_px_f(c.b), col, 1);
        }
    }

    // 4. Ребра архитектуры и препятствий (`StaticCollision`, `SightGeometry`, `VisualStatic`, `HeightField`, `DynamicObstacle`).
    //    Сначала нижний и верхний этажи (приглушённые), затем текущий этаж поверх всех.
    for target_band in [FloorBand::Lower, FloorBand::Upper, FloorBand::Current] {
        for draw_dynamic in [false, true] {
            for e in &level.edges {
                let is_dyn = e.layer == LayerKind::DynamicObstacle;
                if is_dyn != draw_dynamic { continue; }
                if edge_floor_band(e, player[1]) != target_band { continue; }
                let (col, thick) = edge_style(e.layer, target_band);
                draw_line_clipped(&mut img, to_px_f(e.a), to_px_f(e.b), col, thick);
            }
        }
    }

    img
}

fn render_map_image(shared: &RwLock<Shared>, radius: f32, size: u32, north_up: bool, show_clearance: bool) -> Result<(RgbImage, [f32; 3]), String> {
    let snap = shared.read().unwrap().snapshot.clone().ok_or("нет активного снимка игры")?;
    let player = crate::LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
    let matrix = crate::LIVE.read().unwrap().unwrap_or(snap.matrix);
    let basis = if north_up {
        ([1.0f32, 0.0], [0.0f32, 1.0])
    } else {
        crate::route::radar_basis(&matrix).unwrap_or(([1.0, 0.0], [0.0, 1.0]))
    };
    let size = size.clamp(256, 1024);
    let radius = radius.clamp(8.0, 120.0);
    let half = (size as f32) * 0.5;
    let scale = half / radius;
    let to_px = |q: [f32; 3]| -> (i32, i32) {
        let r = crate::route::to_radar(basis, q[0] - player[0], q[2] - player[2]);
        ((half + r[0] * scale).round() as i32, (half - r[1] * scale).round() as i32)
    };

    let box_r = radius * 1.45;
    let lo = [player[0] - box_r, -1e5, player[2] - box_r];
    let hi = [player[0] + box_r, 1e5, player[2] + box_r];
    let nav_ref = crate::router::NAV.read().unwrap().clone();
    let nav_snap = nav_ref.as_deref().map(|n| n.export_snap_box(lo, hi));
    let coll_snap = crate::router::COLLISION.read().unwrap().as_deref().map(|g| g.export_snap_box(lo, hi));
    let sight_snap = crate::router::GEOM.read().unwrap().as_deref().map(|g| g.export_snap_box(lo, hi));
    let visual_snap = crate::router::VISUAL_STATIC.read().unwrap().clone();
    let dynamics = crate::router::DYNAMIC_OBSTACLES.read().unwrap().clone();
    let level = wf_nav::level_render::LevelGeometry::build(
        coll_snap.as_ref(),
        sight_snap.as_ref(),
        visual_snap.as_deref(),
        nav_snap.as_ref(),
        &dynamics,
    );
    let clearance = if show_clearance {
        crate::router::CLEARANCE.read().unwrap().clone()
    } else {
        None
    };

    let mut img = render_map_image_from_level(&level, player, basis, radius, size, clearance.as_deref());

    // 5. Временные заблокированные зоны (красные окружности).
    for (z, zr) in crate::walk::active_blocked_zones() {
        let (zx, zy) = to_px(z);
        draw_circle(&mut img, zx, zy, (zr * scale).round().max(4.0) as i32, [255, 65, 95]);
        draw_disc(&mut img, zx, zy, 3, [255, 65, 95]);
    }

    // 5.5. `Interactive Barrier` (решётки/консоли).
    for o in snap.objects.iter().chain(snap.catalog.iter()) {
        if (o.pos[0] - player[0]).hypot(o.pos[2] - player[2]) > radius { continue; }
        let k = o.kind.as_str();
        let col = if k.contains("Hatch") || k.contains("Grate") || k.contains("Vent") {
            Some([85, 240, 125])
        } else if (k.contains("PanicButton") || k.contains("Console") || k.contains("Elevator"))
            && !k.contains("PressurePlate") && !k.contains("FloorSwitch")
        {
            Some([90, 165, 255])
        } else {
            None
        };
        if let Some(c) = col {
            let (bx, by) = to_px(o.pos);
            draw_disc(&mut img, bx, by, 4, c);
        }
    }

    // 6. Текущий маршрут (цвет по высоте, баллистические Parkour Links, жирные точки резких подъёмов/спусков, остановки).
    if let Some(route) = crate::router::ROUTE.read().unwrap().clone() {
        let phys = wf_nav::physics::PhysicsModel::default();
        let (mut y_min, mut y_max) = (player[1], player[1]);
        for leg in &route.legs {
            for q in &leg.pts { y_min = y_min.min(q[1]); y_max = y_max.max(q[1]); }
        }
        let span = (y_max - y_min).max(6.0);
        for leg in &route.legs {
            for i in 0..leg.jumps.len() {
                let (a, b) = (leg.pts[i], leg.pts[i + 1]);
                let (x0, y0) = to_px(a);
                let (x1, y1) = to_px(b);
                let c = crate::height_color(0.5 * (a[1] + b[1]), y_min, span);
                draw_line(&mut img, x0, y0, x1, y1, [c.r(), c.g(), c.b()], if leg.jumps[i] { 3 } else { 2 });
                if leg.jumps[i] {
                    if let Some(plan) = nav_ref.as_deref().and_then(|n| n.ballistic_plan_for_segment(a, b)) {
                        let pts = wf_nav::off_mesh::sample_ballistic_arc(a, b, plan, &phys);
                        for seg in pts.windows(2) {
                            let (px0, py0) = to_px(seg[0]);
                            let (px1, py1) = to_px(seg[1]);
                            draw_line(&mut img, px0, py0, px1, py1, [70, 255, 255], 2);
                        }
                        draw_disc(&mut img, x0, y0, 3, [70, 255, 255]);
                    }
                }
                if leg.jumps[i] && (b[1] - a[1]).abs() >= 1.5 {
                    let dot = if b[1] > a[1] { [70, 235, 255] } else { [225, 110, 255] };
                    draw_disc(&mut img, x0, y0, 5, [255, 255, 255]);
                    draw_disc(&mut img, x0, y0, 4, dot);
                }
            }
        }
        for s in &route.stops {
            let (sx, sy) = to_px(s.pos);
            draw_disc(&mut img, sx, sy, 5, [255, 215, 90]);
        }
    }

    // 7. Текущая цель Pure Pursuit и лучи паркура (BJ / Roll).
    let tel = crate::walk::telemetry();
    if let Some(g) = tel.goal {
        let (gx, gy) = to_px(g);
        draw_line(&mut img, half as i32, half as i32, gx, gy, [255, 235, 95], 1);
        draw_disc(&mut img, gx, gy, 4, [255, 235, 95]);
    }
    if let Some(sd) = tel.straight_dir {
        if tel.bj_clear > 0.5 {
            let end = [player[0] + sd[0] * tel.bj_clear, player[1], player[2] + sd[1] * tel.bj_clear];
            let (ex, ey) = to_px(end);
            draw_line(&mut img, half as i32, half as i32, ex, ey, [60, 225, 255], 2);
        }
    }

    // 8. Игрок в центре + стрелка направления камеры.
    if let Some(cam) = crate::route::radar_basis(&matrix) {
        let fwd = [player[0] + cam.1[0] * 3.5, player[1], player[2] + cam.1[1] * 3.5];
        let (fx, fy) = to_px(fwd);
        draw_line(&mut img, half as i32, half as i32, fx, fy, [255, 255, 255], 2);
    }
    draw_disc(&mut img, half as i32, half as i32, 4, [255, 255, 255]);

    Ok((img, player))
}

fn prune_incident_missions(base_dir: &Path, keep: usize) {
    let Ok(rd) = std::fs::read_dir(base_dir) else { return };
    let mut dirs: Vec<(u64, PathBuf)> = rd.flatten()
        .filter_map(|e| {
            let p = e.path();
            if !p.is_dir() { return None; }
            let id = p.file_name()?.to_str()?.strip_prefix("mission_")?.parse::<u64>().ok()?;
            Some((id, p))
        })
        .collect();
    if dirs.len() <= keep { return; }
    dirs.sort_by_key(|(id, _)| *id);
    for (_, p) in dirs.iter().take(dirs.len() - keep) {
        let _ = std::fs::remove_dir_all(p);
    }
}

/// Сохраняет тактическую карту навмеша (`map_*.png`) при трудности в папку Windows `Изображения\warframe-issues\mission_<id>`,
/// оставляя скриншоты только за последние `MAX_INCIDENT_MISSIONS` миссий.
fn save_incident_map(shared: &RwLock<Shared>, mission_id: u64, kind: &str, tile_key: &str) {
    let Ok((img, _)) = render_map_image(shared, 35.0, 512, true, false) else { return };
    let base_dir = std::env::var_os("USERPROFILE")
        .map(|u| PathBuf::from(u).join("Pictures").join("warframe-issues"))
        .unwrap_or_else(capture_dir);
    let dir = base_dir.join(format!("mission_{mission_id}"));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("map_{}_{}_{}.png", now_ms(), kind, tile_key));
    let _ = img.save(&path);
    prune_incident_missions(&base_dir, MAX_INCIDENT_MISSIONS);
}

fn take_map(shared: &RwLock<Shared>, radius: f32, size: u32, north_up: bool, show_clearance: bool) -> Result<MapResponse, String> {
    let (img, player) = render_map_image(shared, radius, size, north_up, show_clearance)?;
    let dir = capture_dir();
    let path = dir.join(format!("map_{}.png", now_ms()));
    img.save(&path).map_err(|e| format!("save map png: {e}"))?;
    prune_capture_dir(&dir);
    let tel = crate::walk::telemetry();
    let st = crate::scenarios::STATUS.lock().unwrap().clone();
    Ok(MapResponse {
        path: path.to_string_lossy().into_owned(),
        width: img.width(),
        height: img.height(),
        radius_m: radius,
        player,
        action: tel.action,
        phase: st.phase.into(),
    })
}

// ---------- Сбор состояния, маршрута, объектов и отчёта «чёрного ящика» ----------

fn scenario_mode_name(m: crate::scenarios::Mode) -> &'static str {
    match m {
        crate::scenarios::Mode::Auto => "auto",
        crate::scenarios::Mode::Manual(crate::scenarios::ScenarioId::Capture) => "capture",
        crate::scenarios::Mode::Manual(crate::scenarios::ScenarioId::Exterminate) => "exterminate",
        crate::scenarios::Mode::Off => "off",
    }
}

fn route_summary() -> RouteSummary {
    match crate::router::ROUTE.read().unwrap().as_ref() {
        Some(r) => RouteSummary {
            navmesh: r.navmesh,
            player_off_mesh: r.player_off_mesh,
            stops: r.stops.len(),
            unreachable: r.unreachable,
            total_m: r.total,
            first_m: r.cum.first().copied().unwrap_or(0.0),
            jumps: r.jumps,
            objective: r.objective,
            mark_visited: r.mark_visited,
            label: r.label.map(str::to_owned),
            mode: r.mode.as_str().into(),
            generation: r.generation,
            rebuild_reason: r.rebuild_reason.into(),
            wall_clips: r.wall_clips,
        },
        None => RouteSummary {
            navmesh: crate::router::NAV.read().unwrap().is_some(),
            ..RouteSummary::default()
        },
    }
}

fn build_state(shared: &RwLock<Shared>) -> StateResponse {
    let (snap, err) = {
        let s = shared.read().unwrap();
        (s.snapshot.clone(), s.error.clone())
    };
    let wcfg = *crate::walk::WALK.lock().unwrap();
    let acfg = *crate::aim::AIM.lock().unwrap();
    let wstatus = crate::walk::STATUS.lock().unwrap().clone();
    let tel = crate::walk::telemetry();
    let sc_mode = *crate::scenarios::MODE.lock().unwrap();
    let sc_st = crate::scenarios::STATUS.lock().unwrap().clone();
    let (trace_recording, trace_events) = RECORDER.lock().unwrap().as_ref()
        .map_or((false, 0), |r| (r.recording, r.events.len()));

    let mut counts = WorldCounts {
        nav_tris: crate::router::NAV.read().unwrap().as_ref().map_or(0, |n| n.triangles()),
        coll_shapes: crate::router::COLLISION.read().unwrap().as_ref().map_or(0, |g| g.shapes()),
        view_shapes: crate::router::GEOM.read().unwrap().as_ref().map_or(0, |g| g.shapes()),
        ..WorldCounts::default()
    };

    let (attached, pid, focused, hidden, rect, player, cam_right, cam_forward) = match snap {
        Some(s) => {
            counts.objects = s.objects.len();
            counts.enemies = s.objects.iter().filter(|o| o.categories.iter().any(|c| c == "enemies")).count();
            counts.objectives = s.objects.iter().filter(|o| o.categories.iter().any(|c| c == "objectives")).count();
            counts.exits = s.objects.iter().filter(|o| crate::scenarios::is_exit_marker(o)).count();
            let p = crate::LIVE_PLAYER.read().unwrap().unwrap_or(s.player);
            let m = crate::LIVE.read().unwrap().unwrap_or(s.matrix);
            let basis = crate::route::radar_basis(&m);
            (true, s.pid, crate::aim::game_focused(s.pid), s.hidden, s.rect, p, basis.map(|b| b.0), basis.map(|b| b.1))
        }
        None => (false, 0, false, true, [0; 4], [0.0; 3], None, None),
    };

    StateResponse {
        attached, error: err, pid, focused, hidden, rect, player,
        speed: tel.speed, vy: tel.vy, grounded: tel.grounded,
        cam_forward, cam_right,
        radar_on: crate::router::RADAR_ON.load(Ordering::Relaxed),
        aim_on: acfg.on,
        autofire_on: acfg.autofire,
        loadout: LoadoutPolicyDto {
            primary: acfg.loadout.primary,
            secondary: acfg.loadout.secondary,
            melee: acfg.loadout.melee,
        },
        scenario: ScenarioInfo {
            mode: scenario_mode_name(sc_mode).into(),
            active: sc_st.active.map(|id| id.title().into()),
            switched_from: sc_st.switched_from.map(|id| id.title().into()),
            phase: sc_st.phase.into(),
        },
        walk: WalkInfo {
            on: wcfg.on, sprint: wcfg.sprint, parkour: wcfg.parkour,
            action: tel.action, status: wstatus,
            backtracking: tel.backtracking, deadend_attempts: tel.deadend_attempts,
            stuck_ms: tel.stuck_ms, bj_clear: tel.bj_clear, roll_clear: tel.roll_clear,
            ceil_ok: tel.ceil_ok, ceil_above: tel.ceil_above,
            wall_ahead_air: tel.wall_ahead_air, close_block: tel.close_block,
            aligned: tel.aligned, aiming: tel.aiming,
            stop_dist: tel.stop_dist, stop_dy: tel.stop_dy,
            keys: tel.keys, avoid_zones: crate::walk::active_blocked_positions(),
            bj_reject: tel.bj_reject,
            aim_reject: tel.aim_reject,
            tile_id: tel.tile_id,
            goal_angle_deg: tel.goal_angle_deg,
            leg_idx: tel.leg_idx,
            arc_ok: tel.arc_ok,
            cam_vel: tel.cam_vel,
            cam_accel: tel.cam_accel,
        },
        route: route_summary(),
        counters: tel.counters,
        counts,
        trace_recording,
        trace_events,
    }
}

fn build_route_response(do_audit: bool) -> RouteResponse {
    let summary = route_summary();
    let route_arc = crate::router::ROUTE.read().unwrap().clone();
    let (stops, first_leg_pts, first_leg_jumps) = match route_arc.as_deref() {
        Some(r) => (
            r.stops.iter().take(24).map(|s| s.pos).collect(),
            r.legs.first().map_or(Vec::new(), |l| l.pts.iter().take(64).copied().collect()),
            r.legs.first().map_or(Vec::new(), |l| l.jumps.iter().take(63).copied().collect()),
        ),
        None => (Vec::new(), Vec::new(), Vec::new()),
    };
    let audit = if do_audit {
        let geom = crate::router::COLLISION.read().unwrap().clone().or_else(|| crate::router::GEOM.read().unwrap().clone());
        let nav = crate::router::NAV.read().unwrap().clone();
        let clearance = crate::router::CLEARANCE.read().unwrap().clone();
        let (full_pts, full_jumps) = route_arc.as_deref()
            .and_then(|r| r.legs.first())
            .map_or((Vec::new(), Vec::new()), |l| (l.pts.clone(), l.jumps.clone()));
        let checked_segments = full_jumps.iter().filter(|&&j| !j).count();
        let wall_clips = geom.as_deref().map_or_else(Vec::new, |g| {
            let exempt = nav.as_deref().map_or(&[][..], |n| n.exempt_boxes());
            crate::nav::Nav::audit_corridor_clips_ex(g, &full_pts, &full_jumps, exempt)
                .into_iter()
                .map(|(seg_idx, hit_t, hit_pos)| RouteWallClip {
                    seg_idx,
                    from: full_pts[seg_idx],
                    to: full_pts[seg_idx + 1],
                    hit_t,
                    hit_pos,
                })
                .collect()
        });
        let mut ballistic_links = Vec::new();
        if let Some(nv) = nav.as_deref() {
            for i in 0..full_jumps.len().min(full_pts.len().saturating_sub(1)) {
                if !full_jumps[i] { continue; }
                let (a, b) = (full_pts[i], full_pts[i + 1]);
                if let Some(plan) = nv.ballistic_plan_for_segment(a, b) {
                    ballistic_links.push(RouteBallisticLinkDto {
                        seg_idx: i,
                        takeoff: a,
                        landing: b,
                        maneuver: format!("{:?}", plan.maneuver),
                        launch_pitch_deg: plan.launch_pitch.to_degrees(),
                        flight_time_s: plan.flight_time_s,
                        dy: b[1] - a[1],
                    });
                }
            }
        }
        let mut c_min = f32::MAX;
        let mut c_sum = 0.0f32;
        let mut c_n = 0usize;
        for &pt in &full_pts {
            let sample = [pt[0], pt[1] + 1.0, pt[2]];
            let c = clearance.as_deref().and_then(|wc| wc.clearance(sample))
                .or_else(|| geom.as_deref().map(|g| g.point_distance(sample, 3.0)));
            if let Some(val) = c {
                c_min = c_min.min(val);
                c_sum += val;
                c_n += 1;
            }
        }
        Some(RouteAuditDto {
            checked_segments,
            wall_clips,
            ballistic_links,
            min_clearance_m: (c_n > 0).then_some(c_min),
            avg_clearance_m: (c_n > 0).then_some(c_sum / c_n as f32),
            pruned_edges: nav.as_deref().map_or(0, |n| n.pruned_edges),
            exit_portal_y: route_arc.as_deref().and_then(|r| r.exit_portal_y),
        })
    } else {
        None
    };
    RouteResponse { summary, stops, first_leg_pts, first_leg_jumps, audit }
}

fn build_world_response(shared: &RwLock<Shared>) -> WorldSnapshotResponse {
    let snap = shared.read().unwrap().snapshot.clone();
    let player = snap.as_ref()
        .map(|s| crate::LIVE_PLAYER.read().unwrap().unwrap_or(s.player))
        .unwrap_or([0.0; 3]);
    let rsum = route_summary();
    let mut dynamic_obstacles: Vec<DynamicObstacleDto> = crate::router::DYNAMIC_OBSTACLES.read().unwrap().iter().map(|o| {
        let cx = 0.5 * (o.lo[0] + o.hi[0]);
        let cz = 0.5 * (o.lo[2] + o.hi[2]);
        let kind = match o.kind {
            crate::geometry::DynamicObstacleKind::PopUpBarrier => "PopUpBarrier",
            crate::geometry::DynamicObstacleKind::TallPillar => "TallPillar",
            crate::geometry::DynamicObstacleKind::DoorLeaf => "DoorLeaf",
            crate::geometry::DynamicObstacleKind::MovingPlatform => "MovingPlatform",
        };
        DynamicObstacleDto {
            kind: kind.into(),
            lo: o.lo,
            hi: o.hi,
            dist_m: (cx - player[0]).hypot(cz - player[2]),
        }
    }).collect();
    dynamic_obstacles.sort_by(|a, b| a.dist_m.total_cmp(&b.dist_m));

    let mut interactive_barriers = Vec::new();
    if let Some(s) = snap.as_ref() {
        for o in s.objects.iter().chain(s.catalog.iter()) {
            let d = (o.pos[0] - player[0]).hypot(o.pos[2] - player[2]);
            if d > 25.0 { continue; }
            let k = o.kind.as_str();
            let kind = if k.contains("Hatch") || k.contains("Grate") || k.contains("Vent") {
                Some("DestructibleGrate")
            } else if (k.contains("PanicButton") || k.contains("Console") || k.contains("Elevator"))
                && !k.contains("PressurePlate") && !k.contains("FloorSwitch")
            {
                Some("ConsoleX")
            } else {
                None
            };
            if let Some(kind) = kind {
                interactive_barriers.push(InteractiveBarrierDto { kind: kind.into(), pos: o.pos, dist_m: d });
            }
        }
    }
    interactive_barriers.sort_by(|a, b| a.dist_m.total_cmp(&b.dist_m));

    let warm_map: HashMap<String, usize> = crate::router::CLEARANCE.read().unwrap().as_ref()
        .map(|wc| wc.tile_statuses().into_iter().collect())
        .unwrap_or_default();
    let clearance_tiles: Vec<ClearanceTileStatusDto> = crate::cache::active_tiles().into_iter().map(|t| {
        let voxels = warm_map.get(&t.tile_id).copied().unwrap_or(0);
        ClearanceTileStatusDto { tile_id: t.tile_id, warm: voxels > 0, voxels }
    }).collect();

    let tel = crate::walk::telemetry();
    let (s_cached, s_building, s_total) = crate::cache::surface_build_status();
    let (air_bridges, physx_surfaces) = crate::router::NAV.read().unwrap().as_deref()
        .map_or((0, 0), |n| (n.air_bridges, n.physx_surfaces));
    let respawn_pits = crate::cache::active_respawn_pits_count();
    WorldSnapshotResponse {
        player,
        route_mode: rsum.mode,
        route_gen: rsum.generation,
        dynamic_obstacles,
        interactive_barriers,
        clearance_tiles,
        ballistic: BallisticProfileDto {
            bj_vh: tel.ballistic.bj_vh,
            bj_vv: tel.ballistic.bj_vv,
            gravity: tel.ballistic.gravity,
        },
        camera: CameraArbiterDto {
            vel_yaw: tel.cam_state.0,
            vel_pitch: tel.cam_state.1,
            critical_active: tel.cam_state.2,
            handoff_active: tel.cam_state.3,
        },
        surface_tiles_cached: s_cached,
        surface_tiles_building: s_building,
        surface_tiles_total: s_total,
        air_bridges,
        physx_surfaces,
        respawn_pits,
    }
}

fn build_objects_response(shared: &RwLock<Shared>, filter: &str, category: &str, limit: usize) -> ObjectsResponse {
    let Some(snap) = shared.read().unwrap().snapshot.clone() else {
        return ObjectsResponse { total_matched: 0, items: Vec::new() };
    };
    let player = crate::LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
    let nav = crate::router::NAV.read().unwrap().clone();
    let psearch = nav.as_ref().and_then(|n| n.locate_player(player).map(|t| n.search_avoiding(t, player, &[], 0.0, 0.0)));
    let f_low = filter.to_ascii_lowercase();
    let use_catalog = category.eq_ignore_ascii_case("catalog");
    let source: &[crate::Object] = if use_catalog { &snap.catalog } else { &snap.objects };
    let mut matched: Vec<&crate::Object> = source.iter().filter(|o| {
        let cat_ok = use_catalog || category.is_empty() || o.categories.iter().any(|c| c.eq_ignore_ascii_case(category));
        let txt_ok = f_low.is_empty()
            || o.kind.to_ascii_lowercase().contains(&f_low)
            || o.hierarchy.iter().any(|h| h.to_ascii_lowercase().contains(&f_low));
        cat_ok && txt_ok
    }).collect();
    matched.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    let total_matched = matched.len();
    let items = matched.into_iter().take(limit.clamp(1, 100)).map(|o| {
        let tri = nav.as_ref().and_then(|n| n.locate(o.pos));
        let cost = nav.as_ref().zip(psearch.as_ref()).zip(tri).and_then(|((n, s), t)| n.cost(s, t, o.pos).map(|c| c.0));
        ObjectEntry {
            kind: o.kind.clone(),
            distance: o.distance,
            pos: o.pos,
            dy: o.pos[1] - player[1],
            categories: o.categories.clone(),
            on_navmesh: tri.is_some(),
            reachable: cost.is_some(),
            path_cost: cost,
        }
    }).collect();
    ObjectsResponse { total_matched, items }
}

fn do_raycast(req: &RaycastRequest) -> Result<RaycastResponse, String> {
    let geom = if req.layer.eq_ignore_ascii_case("view") {
        crate::router::GEOM.read().unwrap().clone()
    } else {
        crate::router::COLLISION.read().unwrap().clone().or_else(|| crate::router::GEOM.read().unwrap().clone())
    };
    let g = geom.ok_or("геометрия PhysX ещё не загружена")?;
    let total = ((req.to[0] - req.from[0]).powi(2) + (req.to[1] - req.from[1]).powi(2) + (req.to[2] - req.from[2]).powi(2)).sqrt();
    let t = g.raycast(req.from, req.to);
    let hit_pos = t.map(|u| [0, 1, 2].map(|k| req.from[k] + (req.to[k] - req.from[k]) * u));
    Ok(RaycastResponse {
        layer: req.layer.clone(),
        hit: t.is_some(),
        t,
        dist_m: t.map_or(total, |u| u * total),
        hit_pos,
    })
}

fn apply_ctrl(req: &CtrlRequest) {
    if req.walk.is_some() || req.parkour.is_some() || req.sprint.is_some() {
        let mut w = crate::walk::WALK.lock().unwrap();
        if let Some(v) = req.walk { w.on = v; }
        if let Some(v) = req.parkour { w.parkour = v; }
        if let Some(v) = req.sprint { w.sprint = v; }
    }
    let loadout_changed = req.allow_primary.is_some() || req.allow_secondary.is_some() || req.allow_melee.is_some();
    if req.aim.is_some() || req.autofire.is_some() || loadout_changed {
        let mut a = crate::aim::AIM.lock().unwrap();
        if let Some(v) = req.aim { a.on = v; }
        if let Some(v) = req.autofire { a.autofire = v; }
        if let Some(v) = req.allow_primary { a.loadout.primary = v; }
        if let Some(v) = req.allow_secondary { a.loadout.secondary = v; }
        if let Some(v) = req.allow_melee { a.loadout.melee = v; }
    }
    if loadout_changed {
        crate::aim::save_loadout();
    }
    if let Some(v) = req.radar {
        crate::router::RADAR_ON.store(v, Ordering::Relaxed);
        *RADAR_CMD.lock().unwrap() = Some(v);
        crate::router::notify_dirty();
    }
    if let Some(ref sc) = req.scenario {
        let mode = match sc.to_ascii_lowercase().as_str() {
            "auto" => Some(crate::scenarios::Mode::Auto),
            "capture" => Some(crate::scenarios::Mode::Manual(crate::scenarios::ScenarioId::Capture)),
            "exterminate" => Some(crate::scenarios::Mode::Manual(crate::scenarios::ScenarioId::Exterminate)),
            "off" => Some(crate::scenarios::Mode::Off),
            _ => None,
        };
        if let Some(m) = mode {
            *crate::scenarios::MODE.lock().unwrap() = m;
            crate::router::notify_dirty();
        }
    }
    if req.clear_avoid == Some(true) { crate::walk::clear_blocked_zones(); }
    if req.clear_visited == Some(true) {
        crate::walk::VISITED.lock().unwrap().clear();
        crate::router::notify_dirty();
    }
}

// ---------- Фоновый «чёрный ящик» (Flight Recorder) ----------

fn push_event(rec: &mut Recorder, kind: &str, player: [f32; 3], speed: f32, action: &str, phase: &str, detail: String, now: Instant) {
    let id = rec.next_event_id;
    rec.next_event_id += 1;
    // Берём до 3 мини-кадров из кольцевого буфера (-1.5с, -0.5с, 0с); 4-й (+0.5с) доснимем асинхронно.
    let mut frames = Vec::new();
    let n = rec.thumbs.len();
    if n >= 3 {
        frames.push(rec.thumbs[n.saturating_sub(4).min(n - 1)].1.clone());
        frames.push(rec.thumbs[n - 2].1.clone());
        frames.push(rec.thumbs[n - 1].1.clone());
    } else if n > 0 {
        for (_, im) in &rec.thumbs { frames.push(im.clone()); }
    }
    let has_frames = !frames.is_empty();
    let ev = StoredEvent {
        info: TraceEvent {
            id, ts_ms: now_ms(), kind: kind.into(), player, speed,
            action: action.into(), phase: phase.into(), detail, has_frames,
        },
        frames,
        need_after_at: has_frames.then(|| now + Duration::from_millis(500)),
    };
    rec.events.push_back(ev);
    while rec.events.len() > MAX_EVENTS { rec.events.pop_front(); }
}

fn build_report(rec: &Recorder) -> TraceReport {
    let cur_counters = crate::walk::telemetry().counters;
    let delta_counters = cur_counters.delta(rec.start_counters);
    let duration_s = rec.samples.front().zip(rec.samples.back())
        .map_or(0.0, |(a, b)| b.ts.saturating_duration_since(a.ts).as_secs_f32());
    let mut dist = 0.0f32;
    let mut spd_sum = 0.0f32;
    let mut max_spd = 0.0f32;
    let mut grounded_n = 0usize;
    let mut no_route_n = 0usize;
    let mut stuck_n = 0usize;
    let mut bt_n = 0usize;
    let mut aiming_n = 0usize;
    let mut close_block_n = 0usize;
    let mut slow_n = 0usize;
    let n = rec.samples.len();
    let dt_sample = if n > 1 { duration_s / (n - 1) as f32 } else { 0.05 };

    // Разбивка по фазам миссии (в порядке появления) и кластеризация «дыр времени» (speed < 4 м/с).
    struct PhaseAcc {
        phase: String,
        samples: usize,
        dist: f32,
        spd_sum: f32,
        first_wh: u64, last_wh: u64,
        first_bt: u64, last_bt: u64,
        first_st: u64, last_st: u64,
    }
    let mut phase_accs: Vec<PhaseAcc> = Vec::new();
    struct HotCluster {
        sum: [f32; 3],
        n: usize,
        ts_start: u64,
        ts_end: u64,
        reasons: [usize; 6], // no_route, backtrack, aiming, close_block, stuck, slow
    }
    let mut clusters: Vec<HotCluster> = Vec::new();

    for (i, s) in rec.samples.iter().enumerate() {
        let step = if i > 0 {
            let p = &rec.samples[i - 1];
            let d = (s.player[0] - p.player[0]).hypot(s.player[2] - p.player[2]);
            if d < 12.0 { d } else { 0.0 }
        } else { 0.0 };
        dist += step;
        // H9.3: отсекаем телепорт-скачки скорости (> 45 м/с при эвакуации/респавне), чтобы средняя/макс скорость была честной.
        let spd = if s.speed.is_finite() && s.speed <= 45.0 { s.speed } else { 0.0 };
        let in_cutscene = s.phase.contains("эвакуация") && s.stop_dist < 6.0 && spd < 0.8;
        spd_sum += spd;
        max_spd = max_spd.max(spd);
        if s.grounded { grounded_n += 1; }
        if !s.has_route && !in_cutscene { no_route_n += 1; }
        if s.stuck && !in_cutscene { stuck_n += 1; }
        if s.backtracking { bt_n += 1; }
        if s.aiming { aiming_n += 1; }
        if s.close_block && !in_cutscene { close_block_n += 1; }
        if spd < 4.0 && !in_cutscene {
            slow_n += 1;
            let r_idx = if !s.has_route { 0 } else if s.backtracking { 1 } else if s.aiming { 2 } else if s.close_block { 3 } else if s.stuck { 4 } else { 5 };
            if let Some(cl) = clusters.iter_mut().find(|c| {
                let cx = c.sum[0] / c.n as f32;
                let cz = c.sum[2] / c.n as f32;
                (cx - s.player[0]).hypot(cz - s.player[2]) <= 6.0
            }) {
                cl.sum[0] += s.player[0];
                cl.sum[1] += s.player[1];
                cl.sum[2] += s.player[2];
                cl.n += 1;
                cl.ts_end = s.ts_ms;
                cl.reasons[r_idx] += 1;
            } else {
                let mut reasons = [0usize; 6];
                reasons[r_idx] = 1;
                clusters.push(HotCluster { sum: s.player, n: 1, ts_start: s.ts_ms, ts_end: s.ts_ms, reasons });
            }
        }
        let ph_name = if s.phase.is_empty() { "(без фазы)" } else { s.phase.as_str() };
        if let Some(pa) = phase_accs.iter_mut().find(|a| a.phase == ph_name) {
            pa.samples += 1;
            pa.dist += step;
            pa.spd_sum += spd;
            pa.last_wh = s.wall_hits;
            pa.last_bt = s.backtracks;
            pa.last_st = s.stuck_events;
        } else {
            phase_accs.push(PhaseAcc {
                phase: ph_name.to_owned(),
                samples: 1,
                dist: step,
                spd_sum: spd,
                first_wh: s.wall_hits, last_wh: s.wall_hits,
                first_bt: s.backtracks, last_bt: s.backtracks,
                first_st: s.stuck_events, last_st: s.stuck_events,
            });
        }
    }
    let phases: Vec<PhaseSummary> = phase_accs.into_iter().map(|a| PhaseSummary {
        phase: a.phase,
        duration_s: a.samples as f32 * dt_sample,
        distance_m: a.dist,
        avg_speed: if a.samples > 0 { a.spd_sum / a.samples as f32 } else { 0.0 },
        wall_hits: a.last_wh.saturating_sub(a.first_wh),
        backtracks: a.last_bt.saturating_sub(a.first_bt),
        stuck_events: a.last_st.saturating_sub(a.first_st),
    }).collect();
    let reason_names = ["no_route", "backtrack", "aiming", "close_block", "stuck", "slow"];
    clusters.sort_by(|a, b| b.n.cmp(&a.n));
    let hotspots: Vec<Hotspot> = clusters.into_iter()
        .filter(|c| c.n as f32 * dt_sample >= 1.0)
        .take(3)
        .map(|c| {
            let best_r = c.reasons.iter().enumerate().max_by_key(|(_, &v)| v).map_or(5, |(idx, _)| idx);
            Hotspot {
                pos: [c.sum[0] / c.n as f32, c.sum[1] / c.n as f32, c.sum[2] / c.n as f32],
                lost_s: c.n as f32 * dt_sample,
                dominant_reason: reason_names[best_r].into(),
                ts_start_ms: c.ts_start,
                ts_end_ms: c.ts_end,
            }
        }).collect();
    let time_loss = TimeLossBreakdown {
        aiming_s: aiming_n as f32 * dt_sample,
        close_block_s: close_block_n as f32 * dt_sample,
        backtrack_s: bt_n as f32 * dt_sample,
        no_route_s: no_route_n as f32 * dt_sample,
        slow_s: slow_n as f32 * dt_sample,
        route_refreshes: delta_counters.route_refreshes,
    };
    let mut by_kind: BTreeMap<String, usize> = BTreeMap::new();
    for e in &rec.events { *by_kind.entry(e.info.kind.clone()).or_default() += 1; }
    let recent_events = rec.events.iter().rev().take(15).map(|e| e.info.clone()).collect();
    let rows: Vec<NetRow> = rec.samples.iter().enumerate().map(|(i, s)| {
        let step = if i > 0 {
            let p = &rec.samples[i - 1];
            let d = (s.player[0] - p.player[0]).hypot(s.player[2] - p.player[2]);
            if d < 12.0 { d } else { 0.0 }
        } else { 0.0 };
        let spd = if s.speed.is_finite() && s.speed <= 45.0 { s.speed } else { 0.0 };
        NetRow {
            step,
            grounded: s.grounded,
            kneel: s.phase.contains("захватить") && s.stop_dist < 4.5 && spd < 4.0,
            cutscene: s.phase.contains("эвакуация") && s.stop_dist < 6.0 && spd < 0.8,
            tile: s.tile_id.as_str(),
        }
    }).collect();
    let net = net_metrics(&rows, dt_sample);
    TraceReport {
        recording: rec.recording,
        duration_s,
        samples: n,
        distance_m: dist,
        avg_speed: if n > 0 { spd_sum / n as f32 } else { 0.0 },
        max_speed: max_spd,
        grounded_pct: if n > 0 { grounded_n as f32 * 100.0 / n as f32 } else { 0.0 },
        no_route_pct: if n > 0 { no_route_n as f32 * 100.0 / n as f32 } else { 0.0 },
        stuck_s: stuck_n as f32 * dt_sample,
        backtrack_s: bt_n as f32 * dt_sample,
        counters: delta_counters,
        phases,
        time_loss,
        hotspots,
        events_by_kind: by_kind,
        recent_events,
        net_speed: net.net_speed,
        kneel_s: net.kneel_s,
        cutscene_s: net.cutscene_s,
        tiles: net.tiles,
    }
}

struct NetRow<'a> {
    step: f32,
    grounded: bool,
    kneel: bool,
    cutscene: bool,
    tile: &'a str,
}

struct NetMetrics {
    net_speed: f32,
    kneel_s: f32,
    cutscene_s: f32,
    tiles: Vec<TileSpeed>,
}

/// Чистая скорость без кнелинга `[X]` и катсцены + скорости по тайлам в порядке прохождения.
fn net_metrics(rows: &[NetRow], dt: f32) -> NetMetrics {
    let (mut dist, mut kneel_n, mut cut_n) = (0.0f32, 0usize, 0usize);
    let mut tiles: Vec<(TileSpeed, usize, usize)> = Vec::new(); // (dto, samples, grounded)
    for r in rows {
        dist += r.step;
        if r.kneel { kneel_n += 1; }
        if r.cutscene { cut_n += 1; }
        if r.tile.is_empty() { continue; }
        if tiles.last().is_none_or(|t| t.0.tile_id != r.tile) {
            tiles.push((TileSpeed { tile_id: r.tile.to_owned(), ..Default::default() }, 0, 0));
        }
        let t = tiles.last_mut().unwrap();
        t.0.distance_m += r.step;
        t.1 += 1;
        if r.grounded { t.2 += 1; }
    }
    let total_s = rows.len().saturating_sub(1) as f32 * dt;
    let active_s = total_s - (kneel_n + cut_n) as f32 * dt;
    NetMetrics {
        net_speed: if active_s > 0.5 { dist / active_s } else { 0.0 },
        kneel_s: kneel_n as f32 * dt,
        cutscene_s: cut_n as f32 * dt,
        tiles: tiles.into_iter().map(|(mut t, n, g)| {
            t.duration_s = n as f32 * dt;
            t.avg_speed = if t.duration_s > 0.0 { t.distance_m / t.duration_s } else { 0.0 };
            t.grounded_pct = if n > 0 { g as f32 * 100.0 / n as f32 } else { 0.0 };
            t
        }).collect(),
    }
}

#[cfg(test)]
mod net_metrics_tests {
    use super::*;

    #[test]
    fn net_speed_excludes_kneel_and_cutscene_and_splits_tiles_in_order() {
        let row = |step, kneel, cutscene, tile| NetRow { step, grounded: true, kneel, cutscene, tile };
        // 10 м/с на тайле A (1 с), 1 с кнелинга на B, 1 с катсцены на B: 11 проб по 0.1 с... шаг 1 м на пробу.
        let mut rows = vec![row(0.0, false, false, "A")];
        rows.extend((0..10).map(|_| row(1.0, false, false, "A")));
        rows.extend((0..10).map(|_| row(0.0, true, false, "B")));
        rows.extend((0..10).map(|_| row(0.0, false, true, "B")));
        let m = net_metrics(&rows, 0.1);
        assert!((m.kneel_s - 1.0).abs() < 1e-4 && (m.cutscene_s - 1.0).abs() < 1e-4);
        assert!((m.net_speed - 10.0).abs() < 0.01, "net={}", m.net_speed);
        assert_eq!(m.tiles.iter().map(|t| t.tile_id.as_str()).collect::<Vec<_>>(), ["A", "B"]);
        assert!((m.tiles[0].avg_speed - 10.0 / 1.1).abs() < 0.01);
    }
}

fn build_samples_response(around_event: Option<u64>, around_ts: Option<u64>, window_s: f32, limit: usize) -> TraceSamplesResponse {
    let g = RECORDER.lock().unwrap();
    let Some(rec) = g.as_ref() else {
        return TraceSamplesResponse { total_samples: 0, center_ts_ms: None, items: Vec::new() };
    };
    let total_samples = rec.samples.len();
    let t0_ms = rec.samples.front().map_or(0, |s| s.ts_ms);
    let center = around_ts.or_else(|| {
        around_event.and_then(|eid| rec.events.iter().find(|e| e.info.id == eid).map(|e| e.info.ts_ms))
    });
    let half_ms = (window_s.clamp(0.5, 240.0) * 500.0) as u64;
    let lim = limit.clamp(1, MAX_SAMPLES);
    let to_dto = |s: &Sample| TraceSample {
        ts_ms: s.ts_ms, t_s: s.ts_ms.saturating_sub(t0_ms) as f32 / 1000.0,
        player: s.player, speed: s.speed, grounded: s.grounded, has_route: s.has_route,
        stuck: s.stuck, backtracking: s.backtracking, close_block: s.close_block,
        aiming: s.aiming, bj_clear: s.bj_clear, roll_clear: s.roll_clear,
        stop_dist: s.stop_dist, keys: s.keys, action: s.action.clone(), phase: s.phase.clone(),
        bj_reject: s.bj_reject.clone(), aim_reject: s.aim_reject.clone(),
        tile_id: s.tile_id.clone(), goal_angle_deg: s.goal_angle_deg, leg_idx: s.leg_idx,
        ceil_ok: s.ceil_ok, arc_ok: s.arc_ok, route_mode: s.route_mode.clone(),
        route_gen: s.route_gen, cam_vel: s.cam_vel, cam_accel: s.cam_accel,
        dyn_obs_near: s.dyn_obs_near,
    };
    let items: Vec<TraceSample> = match center {
        Some(c) => rec.samples.iter()
            .filter(|s| s.ts_ms >= c.saturating_sub(half_ms) && s.ts_ms <= c.saturating_add(half_ms))
            .take(lim)
            .map(to_dto).collect(),
        None => rec.samples.iter().rev().take(lim).collect::<Vec<_>>().into_iter().rev()
            .map(to_dto).collect(),
    };
    TraceSamplesResponse { total_samples, center_ts_ms: center, items }
}

fn build_trace_summary() -> TraceSummaryResponse {
    let g = RECORDER.lock().unwrap();
    let Some(rec) = g.as_ref() else { return TraceSummaryResponse::default(); };
    let n = rec.samples.len();
    if n == 0 { return TraceSummaryResponse::default(); }
    let dt_s = if n >= 2 {
        (rec.samples.back().unwrap().ts_ms.saturating_sub(rec.samples.front().unwrap().ts_ms) as f32 / 1000.0)
            / (n - 1) as f32
    } else {
        0.05
    };
    let duration_s = n as f32 * dt_s;
    let mut spd_sum = 0.0f32;
    let mut slow_n = 0usize;
    let mut door_n = 0usize;
    let mut aim_n = 0usize;
    let mut cb_n = 0usize;
    let mut wall_clips_seen = 0usize;
    let mut bj_map: HashMap<String, usize> = HashMap::new();
    let mut aim_map: HashMap<String, usize> = HashMap::new();
    let mut act_map: HashMap<String, usize> = HashMap::new();
    let mut reb_map: HashMap<String, usize> = HashMap::new();
    let mut slow_map: HashMap<String, usize> = HashMap::new();
    let mut spd_buckets = [0usize; 5]; // <4, 4..9, 9..15, 15..22, >=22
    let mut cam_vels = Vec::with_capacity(n);
    let mut cam_accs = Vec::with_capacity(n);
    let mut prev_gen: Option<u64> = None;
    let mut route_rebuilds = 0usize;
    for s in &rec.samples {
        let spd = if s.speed.is_finite() && s.speed <= 45.0 { s.speed } else { 0.0 };
        let in_cutscene = s.phase.contains("эвакуация") && s.stop_dist < 6.0 && spd < 0.8;
        spd_sum += spd;
        let sb = if spd < 4.0 { 0 } else if spd < 9.0 { 1 } else if spd < 15.0 { 2 } else if spd < 22.0 { 3 } else { 4 };
        spd_buckets[sb] += 1;
        if spd < 4.0 && !in_cutscene {
            slow_n += 1;
            let key = if s.phase.contains("захватить") && s.stop_dist < 4.5 {
                "capture_kneel".to_owned()
            } else if s.action == "Дверь (ожидание)" {
                "door_wait".to_owned()
            } else if s.stuck {
                format!("stuck:{}", s.action)
            } else if s.close_block {
                format!("cb:{}", s.action)
            } else if !s.bj_reject.is_empty() {
                format!("{}:{}", s.action, s.bj_reject)
            } else {
                s.action.clone()
            };
            *slow_map.entry(key).or_default() += 1;
        }
        if s.action == "Дверь (ожидание)" { door_n += 1; }
        if s.aiming { aim_n += 1; }
        if s.close_block && !in_cutscene { cb_n += 1; }
        wall_clips_seen = wall_clips_seen.max(s.wall_clips);
        if !s.bj_reject.is_empty() { *bj_map.entry(s.bj_reject.clone()).or_default() += 1; }
        if !s.aim_reject.is_empty() { *aim_map.entry(s.aim_reject.clone()).or_default() += 1; }
        if !s.action.is_empty() { *act_map.entry(s.action.clone()).or_default() += 1; }
        cam_vels.push(s.cam_vel);
        cam_accs.push(s.cam_accel);
        if s.route_gen != 0 {
            if let Some(pg) = prev_gen {
                if s.route_gen != pg {
                    route_rebuilds += 1;
                    let key = if s.rebuild_reason.is_empty() { "unknown" } else { s.rebuild_reason.as_str() };
                    *reb_map.entry(key.to_owned()).or_default() += 1;
                }
            }
            prev_gen = Some(s.route_gen);
        }
    }
    let sort_hist = |m: HashMap<String, usize>| -> Vec<(String, usize)> {
        let mut v: Vec<(String, usize)> = m.into_iter().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        v.truncate(12);
        v
    };
    cam_vels.sort_by(|a, b| a.total_cmp(b));
    cam_accs.sort_by(|a, b| a.total_cmp(b));
    let pct = |v: &[f32], p: f32| -> f32 {
        if v.is_empty() { 0.0 } else { v[((v.len() - 1) as f32 * p).round() as usize] }
    };
    TraceSummaryResponse {
        samples: n,
        duration_s,
        avg_speed: spd_sum / n as f32,
        slow_pct: slow_n as f32 * 100.0 / n as f32,
        bj_rejects: sort_hist(bj_map),
        aim_rejects: sort_hist(aim_map),
        actions: sort_hist(act_map),
        rebuild_reasons: sort_hist(reb_map),
        slow_breakdown: sort_hist(slow_map).into_iter().map(|(k, c)| (k, c as f32 * dt_s)).collect(),
        speed_buckets_s: spd_buckets.map(|c| c as f32 * dt_s),
        cam_vel_p50: pct(&cam_vels, 0.50),
        cam_vel_p95: pct(&cam_vels, 0.95),
        cam_accel_p50: pct(&cam_accs, 0.50),
        cam_accel_p95: pct(&cam_accs, 0.95),
        cam_accel_max: cam_accs.last().copied().unwrap_or(0.0),
        route_rebuilds,
        wall_clips_seen,
        door_wait_s: door_n as f32 * dt_s,
        aiming_s: aim_n as f32 * dt_s,
        close_block_s: cb_n as f32 * dt_s,
    }
}

fn flush_tile_visit(rec: &mut Recorder, now: Instant) {
    if !rec.cur_tile.is_empty() && rec.cur_tile_samples > 0 {
        let dur = now.saturating_duration_since(rec.cur_tile_since).as_secs_f32();
        let avg = rec.cur_tile_spd_sum / rec.cur_tile_samples as f32;
        crate::cache::record_tile_visit(&rec.cur_tile, dur, avg);
    }
    rec.cur_tile.clear();
    rec.cur_tile_since = now;
    rec.cur_tile_spd_sum = 0.0;
    rec.cur_tile_samples = 0;
}

fn start_trace(clear: bool, auto_dump: bool) {
    let mut g = RECORDER.lock().unwrap();
    let rec = g.get_or_insert_with(Recorder::default);
    if clear {
        rec.samples.clear();
        rec.events.clear();
        rec.thumbs.clear();
        rec.started_at = Instant::now();
        rec.start_counters = crate::walk::telemetry().counters;
        rec.auto_dumps_n = 0;
        rec.last_dump_tile.clear();
        rec.cur_tile.clear();
        rec.cur_tile_since = rec.started_at;
        rec.cur_tile_spd_sum = 0.0;
        rec.cur_tile_samples = 0;
        rec.mission_id = now_ms().max(rec.mission_id + 1);
        rec.in_mission = true;
        rec.last_nav_tris = 0;
        crate::cache::clear_last_run_dir();
    }
    rec.auto_dump = auto_dump;
    rec.recording = true;
}

fn stop_trace() -> TraceReport {
    let mut g = RECORDER.lock().unwrap();
    let rec = g.get_or_insert_with(Recorder::default);
    flush_tile_visit(rec, Instant::now());
    rec.recording = false;
    build_report(rec)
}

/// Собирает контакт-лист 2×2 (960×540 JPEG) для указанного события (или последнего с кадрами).
fn save_strip(event_id: Option<u64>) -> Result<StripResponse, String> {
    let (id, kind, frames) = {
        let g = RECORDER.lock().unwrap();
        let rec = g.as_ref().ok_or("запись не инициализирована")?;
        let ev = match event_id {
            Some(eid) => rec.events.iter().find(|e| e.info.id == eid),
            None => rec.events.iter().rev().find(|e| !e.frames.is_empty()),
        }.ok_or("событие с кадрами не найдено (включи trace start перед прогоном)")?;
        if ev.frames.is_empty() { return Err("у этого события нет сохранённых кадров".into()); }
        (ev.info.id, ev.info.kind.clone(), ev.frames.clone())
    };
    let mut canvas = RgbImage::from_pixel(THUMB_W * 2, THUMB_H * 2, Rgb([12, 14, 18]));
    let offsets = [(0u32, 0u32), (THUMB_W, 0), (0, THUMB_H), (THUMB_W, THUMB_H)];
    for (idx, frame) in frames.iter().take(4).enumerate() {
        let resized = if frame.width() == THUMB_W && frame.height() == THUMB_H {
            frame.clone()
        } else {
            imageops::resize(frame, THUMB_W, THUMB_H, FilterType::Triangle)
        };
        let (ox, oy) = offsets[idx];
        imageops::overlay(&mut canvas, &resized, ox as i64, oy as i64);
    }
    // Разделительные линии 2×2.
    draw_line(&mut canvas, THUMB_W as i32, 0, THUMB_W as i32, (THUMB_H * 2 - 1) as i32, [220, 220, 220], 1);
    draw_line(&mut canvas, 0, THUMB_H as i32, (THUMB_W * 2 - 1) as i32, THUMB_H as i32, [220, 220, 220], 1);
    let bytes = encode_jpeg(&canvas, 75)?;
    let dir = capture_dir();
    let path = dir.join(format!("strip_ev{}_{}_{}.jpg", id, kind, now_ms()));
    std::fs::write(&path, &bytes).map_err(|e| format!("write strip: {e}"))?;
    prune_capture_dir(&dir);
    Ok(StripResponse {
        event_id: id, kind, path: path.to_string_lossy().into_owned(),
        frames: frames.len().min(4), width: canvas.width(), height: canvas.height(), bytes: bytes.len(),
    })
}

fn spawn_recorder(shared: Arc<RwLock<Shared>>) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(50)); // 20 Гц
            let now = Instant::now();
            let snap_opt: Option<Snapshot> = shared.read().unwrap().snapshot.clone();
            let Some(snap) = snap_opt else {
                if let Some(rec) = RECORDER.lock().unwrap().as_mut() {
                    rec.in_mission = false;
                    rec.last_nav_tris = 0;
                }
                continue;
            };
            let player = crate::LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
            let tel = crate::walk::telemetry();
            let route = route_summary();
            let sc = crate::scenarios::STATUS.lock().unwrap().clone();
            let has_exit = snap.objects.iter().any(|o| crate::scenarios::is_exit_marker(o));

            // Снимаем мини-кадр 480×270 раз в 500 мс ТОЛЬКО пока идёт активная запись (ноль нагрузки в простое).
            let need_thumb = {
                let g = RECORDER.lock().unwrap();
                g.as_ref().is_some_and(|r| r.recording && !snap.hidden && now.saturating_duration_since(r.last_thumb) >= Duration::from_millis(500))
            };
            let new_thumb = if need_thumb {
                capture_screen_rect(snap.rect).ok().map(|im| imageops::resize(&im, THUMB_W, THUMB_H, FilterType::Triangle))
            } else {
                None
            };

            let mut g = RECORDER.lock().unwrap();
            let rec = g.get_or_insert_with(Recorder::default);
            if !rec.recording { continue; }
            let nav_tris = crate::router::NAV.read().unwrap().as_ref().map_or(0, |n| n.triangles());
            if nav_tris >= 800 {
                if !rec.in_mission || (rec.last_nav_tris >= 800 && nav_tris.abs_diff(rec.last_nav_tris) > 300) {
                    rec.mission_id = now_ms().max(rec.mission_id + 1);
                }
                rec.in_mission = true;
                rec.last_nav_tris = nav_tris;
            }
            if let Some(th) = new_thumb {
                rec.last_thumb = now;
                rec.thumbs.push_back((now, th.clone()));
                while rec.thumbs.len() > THUMB_RING { rec.thumbs.pop_front(); }
                // Дописываем 4-й кадр (+0.5с) к недавним событиям.
                for ev in rec.events.iter_mut() {
                    if ev.need_after_at.is_some_and(|t| now >= t) {
                        if ev.frames.len() < 4 { ev.frames.push(th.clone()); }
                        ev.need_after_at = None;
                    }
                }
            }
            let stuck_now = tel.stuck_ms >= 800;
            let has_route = route.stops > 0;
            let phase = sc.phase;
            let cur_tile_id = if !tel.tile_id.is_empty() {
                tel.tile_id.clone()
            } else {
                crate::cache::locate_tile(player).map_or_else(String::new, |(t, _)| t.tile_id)
            };
            if cur_tile_id != rec.cur_tile {
                flush_tile_visit(rec, now);
                rec.cur_tile = cur_tile_id.clone();
                rec.cur_tile_since = now;
            }
            if !rec.cur_tile.is_empty() {
                rec.cur_tile_spd_sum += tel.speed;
                rec.cur_tile_samples += 1;
            }
            rec.samples.push_back(Sample {
                ts: now, ts_ms: now_ms(), player, speed: tel.speed, grounded: tel.grounded,
                has_route, stuck: stuck_now, backtracking: tel.backtracking,
                close_block: tel.close_block, aiming: tel.aiming,
                bj_clear: tel.bj_clear, roll_clear: tel.roll_clear, stop_dist: tel.stop_dist,
                keys: tel.keys, action: tel.action.clone(), phase: phase.to_owned(),
                wall_hits: tel.counters.wall_hits, backtracks: tel.counters.backtracks,
                stuck_events: tel.counters.stuck_events,
                bj_reject: tel.bj_reject.clone(), aim_reject: tel.aim_reject.clone(),
                tile_id: cur_tile_id.clone(), goal_angle_deg: tel.goal_angle_deg, leg_idx: tel.leg_idx,
                ceil_ok: tel.ceil_ok, arc_ok: tel.arc_ok, route_mode: route.mode.clone(),
                route_gen: route.generation, rebuild_reason: route.rebuild_reason.clone(),
                cam_vel: tel.cam_vel, cam_accel: tel.cam_accel,
                dyn_obs_near: tel.dyn_obs_near, wall_clips: route.wall_clips,
            });
            while rec.samples.len() > MAX_SAMPLES { rec.samples.pop_front(); }
            let mut auto_dump_kind: Option<&'static str> = None;
            if stuck_now && !rec.prev_stuck {
                push_event(rec, "stuck", player, tel.speed, &tel.action, phase,
                    format!("stuck_ms={} stop_dist={:.1} tile={} bj={}", tel.stuck_ms, tel.stop_dist, cur_tile_id, tel.bj_reject), now);
                auto_dump_kind = Some("stuck");
            }
            if tel.backtracking && !rec.prev_backtrack {
                push_event(rec, "backtrack_start", player, tel.speed, &tel.action, phase,
                    format!("attempt={} tile={}", tel.deadend_attempts, cur_tile_id), now);
                auto_dump_kind = Some("backtrack");
            }
            if tel.counters.wall_hits > rec.prev_wall_hits {
                push_event(rec, "wall_hit", player, tel.speed, &tel.action, phase,
                    format!("close_block={} air_wall={} tile={}", tel.close_block, tel.wall_ahead_air, cur_tile_id), now);
                if auto_dump_kind.is_none() { auto_dump_kind = Some("wall_hit"); }
            }
            let spawn_dump = if let Some(kind) = auto_dump_kind {
                let tile_key = if cur_tile_id.is_empty() { "unknown".to_owned() } else { cur_tile_id.clone() };
                let cool = rec.last_dump_tile.get(&tile_key).is_none_or(|t| now.saturating_duration_since(*t) > Duration::from_secs(3));
                if rec.auto_dump && rec.auto_dumps_n < 12 && cool {
                    rec.auto_dumps_n += 1;
                    rec.last_dump_tile.insert(tile_key.clone(), now);
                    Some((kind, tile_key, rec.auto_dumps_n))
                } else {
                    None
                }
            } else {
                None
            };
            let mut map_kind: Option<&'static str> = auto_dump_kind;
            if rec.prev_has_route && !has_route && crate::walk::active() && now.saturating_duration_since(rec.last_route_lost) > Duration::from_secs(3) {
                rec.last_route_lost = now;
                push_event(rec, "route_lost", player, tel.speed, &tel.action, phase,
                    format!("unreachable={} off_mesh={}", route.unreachable, route.player_off_mesh), now);
                if map_kind.is_none() { map_kind = Some("route_lost"); }
            }
            if has_exit && !has_route && (!rec.prev_has_exit || now.saturating_duration_since(rec.last_route_lost) > Duration::from_secs(5)) {
                rec.last_route_lost = now;
                push_event(rec, "extraction_lost", player, tel.speed, &tel.action, phase,
                    format!("exits_active=true unreachable={}", route.unreachable), now);
                if map_kind.is_none() { map_kind = Some("extraction_lost"); }
            }
            let spawn_map = map_kind.and_then(|kind| {
                if now.saturating_duration_since(rec.last_map_save) >= Duration::from_secs(4) {
                    rec.last_map_save = now;
                    let tile_key = if cur_tile_id.is_empty() { "unknown".to_owned() } else { cur_tile_id.clone() };
                    Some((rec.mission_id, kind, tile_key))
                } else {
                    None
                }
            });
            if !phase.is_empty() && phase != rec.prev_phase {
                push_event(rec, "scenario_switch", player, tel.speed, &tel.action, phase,
                    format!("{} -> {}", rec.prev_phase, phase), now);
            }
            if crate::walk::active() && tel.grounded && tel.roll_clear >= 10.0 && !tel.ceil_ok
                && now.saturating_duration_since(rec.last_bj_blocked) > Duration::from_secs(4)
            {
                rec.last_bj_blocked = now;
                push_event(rec, "bj_blocked", player, tel.speed, &tel.action, phase,
                    format!("roll_clear={:.1} bj_clear={:.1} ceil_ok=false", tel.roll_clear, tel.bj_clear), now);
            }
            rec.prev_stuck = stuck_now;
            rec.prev_backtrack = tel.backtracking;
            rec.prev_has_route = has_route;
            rec.prev_has_exit = has_exit;
            rec.prev_phase = phase.to_owned();
            rec.prev_wall_hits = tel.counters.wall_hits;
            drop(g);
            if let Some((kind, tile_key, seq)) = spawn_dump {
                let sh = shared.clone();
                std::thread::spawn(move || {
                    let name = format!("{seq:02}_{kind}_{tile_key}");
                    let _ = save_scene_dump(&sh, &name, true, false, Some(kind));
                });
            }
            if let Some((mission_id, kind, tile_key)) = spawn_map {
                let sh = shared.clone();
                std::thread::spawn(move || save_incident_map(&sh, mission_id, kind, &tile_key));
            }
        }
    });
}

// ---------- Безопасный ограниченный по времени прогон (/run) ----------

fn execute_run(shared: &RwLock<Shared>, req: &RunRequest) -> RunResponse {
    let dur = Duration::from_secs_f32(req.duration_s.clamp(1.0, 600.0));
    RUN_CANCEL.store(false, Ordering::SeqCst);
    start_trace(true, req.auto_dump);
    hf_record::start("bot", "");
    let prev_walk = *crate::walk::WALK.lock().unwrap();
    let prev_aim = *crate::aim::AIM.lock().unwrap();
    apply_ctrl(&CtrlRequest {
        walk: Some(true),
        parkour: req.parkour,
        sprint: req.sprint,
        aim: req.aim,
        autofire: req.autofire,
        allow_primary: req.allow_primary,
        allow_secondary: req.allow_secondary,
        allow_melee: req.allow_melee,
        radar: Some(true),
        scenario: req.scenario.clone(),
        profile: req.profile.clone(),
        clear_avoid: Some(true),
        clear_visited: Some(false),
    });
    let started = Instant::now();
    let mut stop_reason = "duration".to_owned();
    let mut lost_snap_since: Option<Instant> = None;
    let mut progress_anchor: Option<[f32; 3]> = None;
    let mut last_progress_at = Instant::now();
    while started.elapsed() < dur {
        std::thread::sleep(Duration::from_millis(50));
        if RUN_CANCEL.load(Ordering::SeqCst) {
            stop_reason = "cancelled".into();
            break;
        }
        // Мгновенно завершаем прогон при фиксации исхода миссии по `EE.log` — без 10-секундной катсцены и ложного `focus_lost`.
        if started.elapsed() > Duration::from_secs(5) {
            if let Some(outcome) = cinematics::finish_since(started) {
                stop_reason = match outcome {
                    cinematics::MissionOutcome::Succeeded(_) => "mission_complete".into(),
                    cinematics::MissionOutcome::Failed => "mission_failed".into(),
                };
                break;
            }
        }
        let snap = shared.read().unwrap().snapshot.clone();
        if snap.is_none() {
            // При эвакуации и загрузке обратно в Орбитер снимок пропадает — фиксируем завершение миссии.
            if lost_snap_since.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(1200) && started.elapsed() > Duration::from_secs(5) {
                stop_reason = "mission_complete".into();
                break;
            }
            continue;
        }
        lost_snap_since = None;
        if let Some(ref s) = snap {
            let p = crate::LIVE_PLAYER.read().unwrap().unwrap_or(s.player);
            let moved = progress_anchor.is_none_or(|a| {
                ((p[0] - a[0]).powi(2) + (p[1] - a[1]).powi(2) + (p[2] - a[2]).powi(2)).sqrt() >= 3.0
            });
            if moved {
                progress_anchor = Some(p);
                last_progress_at = Instant::now();
            } else if last_progress_at.elapsed() >= Duration::from_secs(60) {
                stop_reason = "stuck_timeout".into();
                break;
            }
        }
        let focused = snap.as_ref().is_some_and(|s| !s.hidden && crate::aim::game_focused(s.pid));
        if !focused && started.elapsed() > Duration::from_millis(1200) {
            stop_reason = "focus_lost".into();
            break;
        }
        if !crate::walk::active() {
            stop_reason = "stopped_manually".into();
            break;
        }
    }
    // Гарантированно выключаем автоход и восстанавливаем aim.
    {
        let mut w = crate::walk::WALK.lock().unwrap();
        w.on = false;
        w.parkour = prev_walk.parkour;
        w.sprint = prev_walk.sprint;
    }
    {
        let mut a = crate::aim::AIM.lock().unwrap();
        a.on = prev_aim.on;
        a.autofire = prev_aim.autofire;
        a.loadout = prev_aim.loadout;
    }
    crate::walk::release_all();
    crate::aim::release_all();
    let report = stop_trace();
    let finish = cinematics::finish_since(started);
    let gameplay_s = match finish {
        Some(cinematics::MissionOutcome::Succeeded(seconds)) => seconds,
        Some(cinematics::MissionOutcome::Failed) => {
            stop_reason = "mission_failed".into();
            None
        }
        None => {
            if req.require_mission_success && stop_reason == "mission_complete" {
                stop_reason = "snapshot_lost".into();
            }
            None
        }
    };
    hf_record::stop(&stop_reason, report.distance_m, report.net_speed);
    RunResponse { stop_reason, report, gameplay_s, elapsed_s: started.elapsed().as_secs_f64() }
}

// ---------- Минималистичный HTTP/1.1 сервер (127.0.0.1) ----------

fn parse_query(qs: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for pair in qs.split('&').filter(|s| !s.is_empty()) {
        let mut it = pair.splitn(2, '=');
        if let (Some(k), Some(v)) = (it.next(), it.next()) {
            out.insert(k.to_owned(), url_decode(v));
        }
    }
    out
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(b);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn read_http_request(stream: &mut TcpStream) -> Option<(String, String, Vec<u8>)> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    let header_end = loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 { return None; }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        if buf.len() > 64 * 1024 { return None; }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = head.lines();
    let req_line = lines.next()?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next()?.to_owned();
    let target = parts.next()?.to_owned();
    let mut content_len = 0usize;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse().unwrap_or(0).min(1024 * 1024);
            }
        }
    }
    let mut body = buf[header_end..].to_vec();
    while body.len() < content_len {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 { break; }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(content_len);
    Some((method, target, body))
}

fn write_json(stream: &mut TcpStream, status: u16, body: &str) {
    let reason = match status { 200 => "OK", 400 => "Bad Request", 404 => "Not Found", _ => "Error" };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
}

fn json_ok<T: serde::Serialize>(v: &T) -> (u16, String) {
    match serde_json::to_string(v) {
        Ok(s) => (200, s),
        Err(e) => (500, serde_json::json!({ "error": e.to_string() }).to_string()),
    }
}

fn json_err(status: u16, msg: impl Into<String>) -> (u16, String) {
    (status, serde_json::json!({ "error": msg.into() }).to_string())
}

/// Перезапускает `warframe-overlay.exe --minimized` из текущей интерактивной десктоп-сессии Windows
/// (опционально пересобирая release-бинарники после выхода текущего PID, чтобы не терять доступ к EnumWindows).
fn execute_reload(req: &ReloadRequest) -> Result<ReloadResponse, String> {
    use std::os::windows::process::CommandExt;
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let exe_str = exe.to_string_lossy().replace('\'', "''");
    let pid = std::process::id();
    let workdir = exe.parent().and_then(|p| p.parent()).and_then(|p| p.parent())
        .map(|p| p.to_string_lossy().replace('\'', "''"))
        .unwrap_or_default();
    let build_step = if req.build && !workdir.is_empty() {
        format!("Set-Location '{workdir}'; cargo build --release --bins | Out-Null; ")
    } else {
        String::new()
    };
    let script = format!(
        "Wait-Process -Id {pid} -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 150; \
         {build_step}Start-Process -FilePath '{exe_str}' -ArgumentList '--minimized' -WorkingDirectory '{}'",
        exe.parent().map(|p| p.to_string_lossy().replace('\'', "''")).unwrap_or_default()
    );
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("spawn reload helper: {e}"))?;
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(120));
        crate::walk::release_all();
        crate::aim::release_all();
        std::process::exit(0);
    });
    Ok(ReloadResponse {
        ok: true,
        detail: if req.build { "rebuilding and relaunching minimized".into() } else { "relaunching minimized".into() },
    })
}

fn save_scene_dump(
    shared: &RwLock<Shared>,
    raw_name: &str,
    tile_only: bool,
    pin: bool,
    incident_kind: Option<&str>,
) -> Result<DumpResponse, String> {
    let snap = shared.read().unwrap().snapshot.clone().ok_or("нет активного снимка игры")?;
    let nav = crate::router::NAV.read().unwrap().clone().ok_or("навмеш ещё не загружен")?;
    let coll = crate::router::COLLISION.read().unwrap().clone();
    let view = if tile_only { None } else { crate::router::GEOM.read().unwrap().clone() };
    let route = crate::router::ROUTE.read().unwrap().clone();
    let player = crate::LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
    let matrix = crate::LIVE.read().unwrap().unwrap_or(snap.matrix);
    let phase = crate::scenarios::STATUS.lock().unwrap().phase.to_owned();
    let located = crate::cache::locate_tile(player);
    let tile_id = located.as_ref().map(|(t, _)| t.tile_id.clone());
    let (mut route_pts, mut route_jumps, mut stop) = match route.as_ref() {
        Some(r) => (
            r.legs.first().map_or(Vec::new(), |l| l.pts.clone()),
            r.legs.first().map_or(Vec::new(), |l| l.jumps.clone()),
            r.stops.first().map(|s| s.pos),
        ),
        None => (Vec::new(), Vec::new(), None),
    };
    let (nav_snap, coll_snap, view_snap) = if tile_only {
        let (lo, hi) = if let Some((ref tp, _)) = located {
            let m = 8.0f32;
            (
                [tp.world_lo[0] - m, tp.world_lo[1] - m, tp.world_lo[2] - m],
                [tp.world_hi[0] + m, tp.world_hi[1] + m, tp.world_hi[2] + m],
            )
        } else {
            let m = 28.0f32;
            (
                [player[0] - m, player[1] - 12.0, player[2] - m],
                [player[0] + m, player[1] + 16.0, player[2] + m],
            )
        };
        // Обрезаем маршрут до выхода из коробки тайла, чтобы симулятор тестировал прохождение именно этой комнаты.
        if route_pts.len() >= 2 {
            let in_box = |p: [f32; 3]| {
                p[0] >= lo[0] && p[0] <= hi[0] && p[1] >= lo[1] && p[1] <= hi[1] && p[2] >= lo[2] && p[2] <= hi[2]
            };
            let start_i = route_pts.iter().enumerate()
                .min_by(|(_, a), (_, b)| {
                    let da = (a[0] - player[0]).hypot(a[2] - player[2]);
                    let db = (b[0] - player[0]).hypot(b[2] - player[2]);
                    da.total_cmp(&db)
                }).map_or(0, |(idx, _)| idx);
            let mut end_i = (start_i + 1).min(route_pts.len() - 1);
            while end_i + 1 < route_pts.len() && in_box(route_pts[end_i]) {
                end_i += 1;
            }
            if end_i > start_i {
                route_pts = route_pts[start_i..=end_i].to_vec();
                route_jumps = route_jumps[start_i..end_i].to_vec();
                stop = route_pts.last().copied();
            }
        }
        (
            nav.export_snap_box(lo, hi),
            coll.as_deref().map(|g| g.export_snap_box(lo, hi)),
            None,
        )
    } else {
        (
            nav.export_snap(),
            coll.as_deref().map(|g| g.export_snap()),
            view.as_deref().map(|g| g.export_snap()),
        )
    };
    let trace_samples = build_samples_response(None, None, 10.0, if tile_only { 200 } else { 2400 }).items;
    // Для авто-дампов инцидентов откатываем стартовую точку на ~1.5 с назад (к подходу в комнату),
    // чтобы `wf-sim` проигрывал реальный заход, а не спавнился носом внутри стены.
    let start_player = if incident_kind.is_some() {
        trace_samples.iter().rev().nth(25).map(|s| s.player).unwrap_or(player)
    } else {
        player
    };
    let safe_name: String = raw_name.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let name = if safe_name.is_empty() { format!("scene_{}", now_ms()) } else { safe_name };
    let nav_tris = nav.triangles();
    let coll_shapes = coll.as_ref().map_or(0, |g| g.shape_count());
    let dump = crate::scene::SceneDump {
        name: name.clone(),
        tile_id: tile_id.clone(),
        incident_kind: incident_kind.map(str::to_owned),
        ts_ms: now_ms(),
        player: start_player,
        matrix,
        phase,
        nav: nav_snap,
        collision: coll_snap,
        view: view_snap,
        visual: (!tile_only).then(crate::reader::capture_visual_static).flatten(),
        route_pts,
        route_jumps,
        stop,
        trace_samples,
        dynamic_obstacles: crate::router::DYNAMIC_OBSTACLES.read().unwrap().clone(),
        interactive_barriers: snap.objects.iter().chain(snap.catalog.iter())
            .filter(|o| (o.pos[0] - start_player[0]).hypot(o.pos[2] - start_player[2]) < 30.0)
            .filter_map(|o| {
                let k = o.kind.as_str();
                if k.contains("Hatch") || k.contains("Grate") || k.contains("Vent") {
                    Some(crate::walk_core::InteractiveBarrier { pos: o.pos, kind: crate::walk_core::InteractiveBarrierKind::DestructibleGrate })
                } else if (k.contains("PanicButton") || k.contains("Console") || k.contains("Elevator")) && !k.contains("PressurePlate") {
                    Some(crate::walk_core::InteractiveBarrier { pos: o.pos, kind: crate::walk_core::InteractiveBarrierKind::ConsoleX })
                } else {
                    None
                }
            })
            .collect(),
    };
    let dir = if pin {
        crate::cache::pinned_dir()
    } else {
        crate::cache::last_run_dir()
    };
    let path = dir.join(format!("{name}.wfscene"));
    let bytes = dump.save(&path)?;
    Ok(DumpResponse {
        ok: true,
        path: path.to_string_lossy().into_owned(),
        bytes,
        nav_tris,
        coll_shapes,
        trace_samples: dump.trace_samples.len(),
        tile_id,
    })
}

fn execute_dump(shared: &RwLock<Shared>, req: &DumpRequest) -> Result<DumpResponse, String> {
    save_scene_dump(shared, &req.name, req.tile_only, req.pin, None)
}

fn tile_knowledge_to_dto(tk: &crate::cache::TileKnowledge, active_set: &std::collections::HashSet<String>) -> TileEntryDto {
    let avoid_spots: Vec<TileAvoidDto> = tk.avoid_spots.iter().map(|s| TileAvoidDto {
        local_pos: s.local_pos,
        radius: s.radius,
        hits: s.hits,
        manual: s.manual,
        active: s.is_active(),
        last_reason: s.last_reason.clone(),
        last_ts_ms: s.last_ts_ms,
    }).collect();
    let active_avoids = avoid_spots.iter().filter(|a| a.active).count();
    let total_avoids = avoid_spots.len();
    TileEntryDto {
        tile_id: tk.tile_id.clone(),
        active_in_level: active_set.contains(&tk.tile_id),
        visits: tk.visits,
        avg_speed: tk.avg_speed,
        best_time_s: tk.best_time_s,
        worst_time_s: tk.worst_time_s,
        incidents: tk.incidents,
        active_avoids,
        total_avoids,
        avoid_spots,
    }
}

fn build_tiles_list(shared: &RwLock<Shared>) -> TilesListResponse {
    let active_tiles = crate::cache::active_tiles();
    let active_set: std::collections::HashSet<String> = active_tiles.iter().map(|t| t.tile_id.clone()).collect();
    let current_tile = shared.read().unwrap().snapshot.as_ref().and_then(|s| {
        let p = crate::LIVE_PLAYER.read().unwrap().unwrap_or(s.player);
        crate::cache::locate_tile(p).map(|(t, _)| t.tile_id)
    });
    let mut map: HashMap<String, TileEntryDto> = HashMap::new();
    for tk in crate::cache::list_knowledge() {
        map.insert(tk.tile_id.clone(), tile_knowledge_to_dto(&tk, &active_set));
    }
    for t in &active_tiles {
        map.entry(t.tile_id.clone()).or_insert_with(|| TileEntryDto {
            tile_id: t.tile_id.clone(),
            active_in_level: true,
            ..TileEntryDto::default()
        });
    }
    let mut tiles: Vec<TileEntryDto> = map.into_values().collect();
    tiles.sort_by(|a, b| {
        b.active_avoids.cmp(&a.active_avoids)
            .then_with(|| b.incidents.cmp(&a.incidents))
            .then_with(|| b.active_in_level.cmp(&a.active_in_level))
            .then_with(|| b.visits.cmp(&a.visits))
    });
    let ds = crate::cache::disk_summary();
    let cache = CacheStatsDto {
        root: ds.root,
        mesh_files: ds.mesh_files,
        tile_files: ds.tile_files,
        knowledge_files: ds.knowledge_files,
        last_run_files: ds.last_run_files,
        pinned_files: ds.pinned_files,
        total_mb: ds.total_bytes as f32 / (1024.0 * 1024.0),
        cap_mb: ds.cap_bytes as f32 / (1024.0 * 1024.0),
        mesh_disk_hits: ds.runtime.mesh_disk_hits,
        mesh_disk_misses: ds.runtime.mesh_disk_misses,
        tile_disk_hits: ds.runtime.tile_disk_hits,
        tile_disk_misses: ds.runtime.tile_disk_misses,
    };
    TilesListResponse { current_tile, active_count: active_set.len(), tiles, cache }
}

fn handle_request(shared: &RwLock<Shared>, port: u16, method: &str, target: &str, body: &[u8]) -> (u16, String) {
    let (path, qs) = target.split_once('?').unwrap_or((target, ""));
    let q = parse_query(qs);
    match (method, path) {
        ("GET", "/ping") => {
            let s = shared.read().unwrap();
            json_ok(&PingResponse {
                ok: true,
                version: env!("CARGO_PKG_VERSION").into(),
                port,
                pid: std::process::id(),
                attached: s.snapshot.is_some(),
                error: s.error.clone(),
            })
        }
        ("GET", "/state") => json_ok(&build_state(shared)),
        ("GET", "/route") => {
            let audit = q.get("audit").is_some_and(|v| v == "1" || v == "true");
            json_ok(&build_route_response(audit))
        }
        ("GET", "/world") => json_ok(&build_world_response(shared)),
        ("GET", "/objects") => {
            let filter = q.get("filter").map(String::as_str).unwrap_or("");
            let cat = q.get("category").map(String::as_str).unwrap_or("");
            let limit = q.get("limit").and_then(|v| v.parse().ok()).unwrap_or(25);
            json_ok(&build_objects_response(shared, filter, cat, limit))
        }
        ("POST", "/raycast") => match serde_json::from_slice::<RaycastRequest>(body) {
            Ok(req) => match do_raycast(&req) { Ok(r) => json_ok(&r), Err(e) => json_err(400, e) },
            Err(e) => json_err(400, format!("bad json: {e}")),
        },
        ("GET", "/tune") => json_ok(&crate::walk::tune()),
        ("POST", "/tune") => match serde_json::from_slice::<TuneParams>(body) {
            Ok(p) => { crate::walk::set_tune(p); json_ok(&p) }
            Err(e) => json_err(400, format!("bad tune json: {e}")),
        },
        ("POST", "/tune/reset") => {
            crate::walk::reset_tune();
            json_ok(&crate::walk::tune())
        }
        ("POST", "/ctrl") => match serde_json::from_slice::<CtrlRequest>(body) {
            Ok(req) => { apply_ctrl(&req); json_ok(&build_state(shared)) }
            Err(e) => json_err(400, format!("bad ctrl json: {e}")),
        },
        ("POST", "/screenshot") => {
            let crop = q.get("crop").map(String::as_str).unwrap_or("full");
            let max_w = q.get("max_w").and_then(|v| v.parse().ok()).unwrap_or(960);
            let quality = q.get("quality").and_then(|v| v.parse().ok()).unwrap_or(75);
            match take_screenshot(shared, crop, max_w, quality) {
                Ok(r) => json_ok(&r),
                Err(e) => json_err(400, e),
            }
        }
        ("POST", "/map") => {
            let radius = q.get("radius").and_then(|v| v.parse().ok()).unwrap_or(35.0);
            let size = q.get("size").and_then(|v| v.parse().ok()).unwrap_or(512);
            let north_up = q.get("north").is_some_and(|v| v == "1" || v == "true");
            let show_clearance = q.get("clearance").is_some_and(|v| v == "1" || v == "true");
            match take_map(shared, radius, size, north_up, show_clearance) {
                Ok(r) => json_ok(&r),
                Err(e) => json_err(400, e),
            }
        }
        ("GET", "/trace/summary") => json_ok(&build_trace_summary()),
        ("POST", "/trace/start") => {
            let clear = q.get("clear").map_or(true, |v| v != "0" && v != "false");
            let auto_dump = q.get("auto_dump").map_or(true, |v| v != "0" && v != "false");
            start_trace(clear, auto_dump);
            json_ok(&serde_json::json!({ "recording": true, "cleared": clear, "auto_dump": auto_dump }))
        }
        ("POST", "/trace/stop") => json_ok(&stop_trace()),
        ("GET", "/trace/report") => {
            let mut g = RECORDER.lock().unwrap();
            let rec = g.get_or_insert_with(Recorder::default);
            json_ok(&build_report(rec))
        }
        ("GET", "/trace/events") => {
            let limit: usize = q.get("limit").and_then(|v| v.parse().ok()).unwrap_or(30);
            let kind_f = q.get("kind").map(String::as_str).unwrap_or("");
            let g = RECORDER.lock().unwrap();
            let events: Vec<TraceEvent> = g.as_ref().map_or(Vec::new(), |r| {
                r.events.iter().rev()
                    .filter(|e| kind_f.is_empty() || e.info.kind == kind_f)
                    .take(limit.clamp(1, 200))
                    .map(|e| e.info.clone())
                    .collect()
            });
            json_ok(&events)
        }
        ("GET", "/trace/samples") => {
            let around_ev = q.get("event").and_then(|v| v.parse().ok());
            let around_ts = q.get("ts").and_then(|v| v.parse().ok());
            let window_s = q.get("window").and_then(|v| v.parse().ok()).unwrap_or(4.0);
            let limit = q.get("limit").and_then(|v| v.parse().ok()).unwrap_or(120);
            json_ok(&build_samples_response(around_ev, around_ts, window_s, limit))
        }
        ("POST", "/reload") => match serde_json::from_slice::<ReloadRequest>(body) {
            Ok(req) => match execute_reload(&req) { Ok(r) => json_ok(&r), Err(e) => json_err(500, e) },
            Err(e) => json_err(400, format!("bad reload json: {e}")),
        },
        ("POST", "/dump") => match serde_json::from_slice::<DumpRequest>(body) {
            Ok(req) => match execute_dump(shared, &req) { Ok(r) => json_ok(&r), Err(e) => json_err(400, e) },
            Err(e) => json_err(400, format!("bad dump json: {e}")),
        },
        ("GET", "/tiles") => json_ok(&build_tiles_list(shared)),
        ("GET", "/tiles/inspect") => {
            let id = q.get("id").map(String::as_str).unwrap_or("");
            let active_set: std::collections::HashSet<String> = crate::cache::active_tiles().into_iter().map(|t| t.tile_id).collect();
            match crate::cache::get_knowledge(id) {
                Some(tk) => json_ok(&tile_knowledge_to_dto(&tk, &active_set)),
                None => json_err(404, format!("тайл '{id}' не найден в tile_knowledge")),
            }
        }
        ("POST", "/tiles/mark-avoid") => match serde_json::from_slice::<TileMarkAvoidRequest>(body) {
            Ok(req) => {
                let radius = req.radius.unwrap_or_else(crate::walk::avoid_radius).clamp(1.0, 15.0);
                let reason = req.reason.as_deref().unwrap_or("manual");
                let resolved = match (req.tile_id.as_deref(), req.local_pos) {
                    (Some(tid), Some(lp)) if !tid.is_empty() && tid != "current" => Ok((tid.to_owned(), lp)),
                    _ => {
                        let player = shared.read().unwrap().snapshot.as_ref()
                            .map(|s| crate::LIVE_PLAYER.read().unwrap().unwrap_or(s.player));
                        match player.and_then(crate::cache::locate_tile) {
                            Some((t, lp)) => Ok((t.tile_id, req.local_pos.unwrap_or(lp))),
                            None => Err("не удалось определить текущий тайл игрока".to_owned()),
                        }
                    }
                };
                match resolved {
                    Ok((tid, lp)) => {
                        let hits = crate::cache::record_tile_incident(&tid, lp, reason, radius, true);
                        json_ok(&serde_json::json!({ "ok": true, "tile_id": tid, "local_pos": lp, "radius": radius, "hits": hits }))
                    }
                    Err(e) => json_err(400, e),
                }
            }
            Err(e) => json_err(400, format!("bad mark-avoid json: {e}")),
        },
        ("POST", "/tiles/clear-avoid") => match serde_json::from_slice::<TileClearAvoidRequest>(body) {
            Ok(req) => {
                let removed = crate::cache::clear_tile_avoid(req.tile_id.as_deref().filter(|s| !s.is_empty()));
                json_ok(&serde_json::json!({ "ok": true, "removed": removed }))
            }
            Err(e) => json_err(400, format!("bad clear-avoid json: {e}")),
        },
        ("POST", "/trace/strip") => {
            let eid = q.get("event_id").and_then(|v| v.parse().ok());
            match save_strip(eid) { Ok(r) => json_ok(&r), Err(e) => json_err(400, e) }
        }
        ("POST", "/mission/arm") => {
            let Some(pid) = shared.read().unwrap().snapshot.as_ref().map(|s| s.pid) else {
                return json_err(400, "нет активного снимка игры");
            };
            cinematics::arm(pid);
            json_ok(&serde_json::json!({"ok": true}))
        }
        ("GET", "/mission/ready") => json_ok(&cinematics::ready()),
        ("POST", "/probe") => {
            let kind = q.get("kind").map_or("bj", String::as_str);
            let n = q.get("n").and_then(|v| v.parse().ok()).unwrap_or(8u32).clamp(1, 40);
            match probe::run(shared, kind, n) {
                Ok(v) => json_ok(&v),
                Err(e) => json_err(400, e),
            }
        }
        ("POST", "/record/start") => {
            let mode = q.get("mode").map_or("human", String::as_str);
            let label = q.get("label").map_or("", String::as_str);
            start_trace(true, false);
            hf_record::start(mode, label);
            json_ok(&serde_json::json!({ "ok": true, "mode": mode }))
        }
        ("POST", "/record/stop") => {
            let report = stop_trace();
            match hf_record::stop("manual", report.distance_m, report.net_speed) {
                Some((dir, meta)) => json_ok(&serde_json::json!({ "ok": true, "path": dir.to_string_lossy(), "meta": meta })),
                None => json_err(400, "запись не активна или слишком короткая"),
            }
        }
        ("POST", "/run") => match serde_json::from_slice::<RunRequest>(body) {
            Ok(req) => json_ok(&execute_run(shared, &req)),
            Err(e) => json_err(400, format!("bad run json: {e}")),
        },
        ("POST", "/run/cancel") => {
            RUN_CANCEL.store(true, Ordering::SeqCst);
            crate::walk::WALK.lock().unwrap().on = false;
            crate::walk::release_all();
            crate::aim::release_all();
            json_ok(&serde_json::json!({ "cancelled": true }))
        }
        ("POST", "/input") => match serde_json::from_slice::<InputRequest>(body) {
            Ok(req) => match execute_input(shared, &req) { Ok(r) => json_ok(&r), Err(e) => json_err(400, e) },
            Err(e) => json_err(400, format!("bad input json: {e}")),
        },
        _ => json_err(404, format!("unknown endpoint: {method} {path}")),
    }
}

pub fn start(shared: Arc<RwLock<Shared>>) {
    cinematics::start(shared.clone());
    spawn_recorder(shared.clone());
    hf_record::spawn(shared.clone());
    let port: u16 = std::env::var("WF_DEV_PORT").ok().and_then(|s| s.parse().ok()).unwrap_or(DEFAULT_PORT);
    std::thread::spawn(move || {
        let Ok(listener) = TcpListener::bind(("127.0.0.1", port)) else { return };
        for stream in listener.incoming().flatten() {
            let sh = shared.clone();
            std::thread::spawn(move || {
                let mut stream = stream;
                let Some((method, target, body)) = read_http_request(&mut stream) else { return };
                let (code, resp) = handle_request(&sh, port, &method, &target, &body);
                write_json(&mut stream, code, &resp);
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_parser_and_crop_rects_stay_within_window() {
        let q = parse_query("crop=minimap&max_w=640&filter=Exit%20Marker");
        assert_eq!(q.get("crop").map(String::as_str), Some("minimap"));
        assert_eq!(q.get("max_w").map(String::as_str), Some("640"));
        assert_eq!(q.get("filter").map(String::as_str), Some("Exit Marker"));

        let win = [100, 50, 1920, 1080];
        for mode in ["full", "minimap", "center", "hud"] {
            let r = crop_rect(win, mode);
            assert!(r[0] >= win[0] && r[1] >= win[1]);
            assert!(r[2] > 0 && r[3] > 0 && r[0] + r[2] <= win[0] + win[2] && r[1] + r[3] <= win[1] + win[3], "{mode}: {r:?}");
        }
    }

    #[test]
    fn jpeg_encoder_and_2d_drawing_produce_valid_compact_images() {
        let mut img = RgbImage::from_pixel(512, 512, Rgb([14, 17, 22]));
        draw_circle(&mut img, 256, 256, 80, [60, 225, 255]);
        draw_line(&mut img, 100, 100, 400, 350, [255, 215, 90], 2);
        draw_disc(&mut img, 256, 256, 5, [255, 255, 255]);
        let jpg = encode_jpeg(&img, 75).unwrap();
        assert!(jpg.len() > 1000 && jpg.len() < 40_000, "compact jpeg size: {}", jpg.len());
        assert_eq!(&jpg[..2], &[0xFF, 0xD8]); // JPEG SOI
    }

    #[test]
    fn build_state_returns_without_deadlock() {
        let shared = RwLock::new(Shared { snapshot: None, error: String::new() });
        let st = build_state(&shared);
        assert!(!st.attached);
        assert_eq!(key_to_scancode("esc"), Some(0x01));
        assert_eq!(key_to_scancode("x"), Some(0x2D));
        assert_eq!(key_to_scancode("unknown_key"), None);
    }

    #[test]
    fn prune_incident_missions_keeps_only_last_three() {
        let root = std::env::temp_dir().join(format!("wf_prune_missions_test_{}", now_ms()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        for id in [100u64, 200, 300, 400, 500] {
            let d = root.join(format!("mission_{id}"));
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("map_1_stuck_abc.png"), b"png").unwrap();
        }
        std::fs::write(root.join("keep_me.txt"), b"ok").unwrap();

        prune_incident_missions(&root, MAX_INCIDENT_MISSIONS);

        for id in [100u64, 200] {
            assert!(!root.join(format!("mission_{id}")).exists(), "mission_{id} should be pruned");
        }
        for id in [300u64, 400, 500] {
            assert!(root.join(format!("mission_{id}")).exists(), "mission_{id} should be kept");
        }
        assert!(root.join("keep_me.txt").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    fn box_tris(lo: [f32; 3], hi: [f32; 3]) -> Vec<[[f32; 3]; 3]> {
        let [x0, y0, z0] = lo;
        let [x1, y1, z1] = hi;
        let c = [
            [x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0],
            [x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1],
        ];
        const F: [[usize; 3]; 12] = [
            [0, 3, 2], [0, 2, 1], [4, 5, 6], [4, 6, 7],
            [0, 1, 5], [0, 5, 4], [3, 7, 6], [3, 6, 2],
            [0, 4, 7], [0, 7, 3], [1, 2, 6], [1, 6, 5],
        ];
        F.iter().map(|&[i, j, k]| [c[i], c[j], c[k]]).collect()
    }

    fn wall_quad_tris(x0: f32, x1: f32, y0: f32, y1: f32, z: f32) -> Vec<[[f32; 3]; 3]> {
        vec![
            [[x0, y0, z], [x1, y0, z], [x1, y1, z]],
            [[x0, y0, z], [x1, y1, z], [x0, y1, z]],
        ]
    }

    #[test]
    fn map_renders_occluded_rear_wall_behind_pillar() {
        let mut tris = box_tris([-1.5, 0.0, 4.0], [1.5, 3.0, 6.0]); // pillar blocking +Z rays
        tris.extend(wall_quad_tris(-4.0, 4.0, 0.0, 3.0, 12.0)); // rear wall directly behind pillar
        let coll_snap = crate::geometry::Geometry::from_tris(tris).export_snap();
        let level = wf_nav::level_render::LevelGeometry::build(Some(&coll_snap), None, None, None, &[]);

        let size = 512u32;
        let radius = 20.0f32;
        let img = render_map_image_from_level(
            &level,
            [0.0, 0.0, 0.0],
            ([1.0, 0.0], [0.0, 1.0]),
            radius,
            size,
            None,
        );

        // Rear wall at (x = 0.0, z = 12.0) projects to px = (256, 256 - 12/20*256) = (256, 102).
        // Check a 3x3 neighborhood at x = 256 + 15 (off the center axis line) and at x = 256 directly behind pillar.
        let half = (size as f32) * 0.5;
        let scale = half / radius;
        let wy = (half - 12.0 * scale).round() as u32;
        let wx_behind_pillar = (half + 0.5 * scale).round() as u32; // x = 0.5 m: still occluded by [-1.5, 1.5] pillar, off center axis
        let px = img.get_pixel(wx_behind_pillar, wy).0;
        assert_ne!(px, MAP_BG, "rear occluded wall behind pillar must be drawn, got bg at ({wx_behind_pillar}, {wy})");
        assert!(px[0] > 150, "current-floor rear wall should be bright collision color, got {px:?}");
    }

    #[test]
    fn map_encodes_multi_floor_walls_with_distinct_tint_and_brightness() {
        let mut tris = Vec::new();
        // Current floor (ΔY = 0 m): z = 6
        tris.extend(wall_quad_tris(-4.0, 4.0, -1.0, 1.0, 6.0));
        // Upper floor (ΔY = +6 m): z = 10
        tris.extend(wall_quad_tris(-4.0, 4.0, 5.0, 7.0, 10.0));
        // Lower floor (ΔY = -6 m): z = 14
        tris.extend(wall_quad_tris(-4.0, 4.0, -7.0, -5.0, 14.0));
        // Overlapping current + upper wall at x = -6..=-2, z = -8: current must render on top
        tris.extend(wall_quad_tris(-6.0, -2.0, 5.0, 7.0, -8.0));
        tris.extend(wall_quad_tris(-6.0, -2.0, -1.0, 1.0, -8.0));

        let coll_snap = crate::geometry::Geometry::from_tris(tris).export_snap();
        let mut level = wf_nav::level_render::LevelGeometry::build(Some(&coll_snap), None, None, None, &[]);
        // Synthetic HeightField cell at (-8..-4, +4..+8) on current floor to verify elevation fill
        level.hf_cells.push(wf_nav::level_render::HeightCell {
            corners: [
                [-8.0, 0.0, 4.0],
                [-4.0, 0.0, 4.0],
                [-4.0, 0.0, 8.0],
                [-8.0, 0.0, 8.0],
            ],
            h_norm: 0.75,
            y_avg: 0.0,
            shape_idx: 0,
        });

        let size = 512u32;
        let radius = 20.0f32;
        let img = render_map_image_from_level(
            &level,
            [0.0, 0.0, 0.0],
            ([1.0, 0.0], [0.0, 1.0]),
            radius,
            size,
            None,
        );

        let half = (size as f32) * 0.5;
        let scale = half / radius;
        let sample = |x: f32, z: f32| -> [u8; 3] {
            let px = (half + x * scale).round() as u32;
            let py = (half - z * scale).round() as u32;
            img.get_pixel(px, py).0
        };
        let luma = |c: [u8; 3]| -> u32 { c[0] as u32 + c[1] as u32 + c[2] as u32 };

        let cur = sample(1.5, 6.0);
        let upp = sample(1.5, 10.0);
        let low = sample(1.5, 14.0);
        let overlap = sample(-4.0, -8.0);
        let hf_px = sample(-6.0, 6.0);

        for (label, c) in [("current", cur), ("upper", upp), ("lower", low), ("hf", hf_px)] {
            assert_ne!(c, MAP_BG, "{label} should be drawn, got background");
        }
        assert_ne!(cur, upp);
        assert_ne!(cur, low);
        assert_ne!(upp, low);
        assert!(luma(cur) > luma(upp), "current ({cur:?}) should be brighter than upper ({upp:?})");
        assert!(luma(cur) > luma(low), "current ({cur:?}) should be brighter than lower ({low:?})");
        assert!(upp[0] > upp[1] && upp[1] > upp[2], "upper floor should have warm amber tint, got {upp:?}");
        assert!(low[2] > low[1] && low[1] > low[0], "lower floor should have cool blue tint, got {low:?}");
        assert_eq!(overlap, cur, "current floor edge must draw on top of upper floor edge");
    }
}

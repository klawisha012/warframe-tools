#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, Pos2, Stroke, Vec2};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

mod names;
mod reader;
mod route;
mod nav;
mod router;
mod aim;
mod geometry;
mod presets;
mod scenarios;
mod walk;
mod dev_proto;
mod dev_api;
mod scene;
mod cache;
mod walk_core;

#[link(name = "winmm")]
extern "system" { fn timeBeginPeriod(ms: u32) -> u32; }

#[link(name = "gdi32")]
extern "system" { fn D3DKMTSetProcessSchedulingPriorityClass(process: isize, class: i32) -> i32; }
#[link(name = "kernel32")]
extern "system" { fn GetCurrentProcess() -> isize; }

#[link(name = "user32")]
extern "system" { fn GetAsyncKeyState(key: i32) -> i16; fn SetProcessDpiAwarenessContext(value: isize) -> i32; }

#[link(name = "user32")]
extern "system" {
    fn FindWindowW(class: *const u16, title: *const u16) -> isize;
    fn GetWindowThreadProcessId(window: isize, pid: *mut u32) -> u32;
    fn GetWindowLongPtrW(window: isize, index: i32) -> isize;
    fn SetWindowLongPtrW(window: isize, index: i32, value: isize) -> isize;
    fn SetWindowPos(window: isize, after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    fn SetLayeredWindowAttributes(window: isize, color: u32, alpha: u8, flags: u32) -> i32;
    fn ShowWindow(window: isize, cmd: i32) -> i32;
    fn IsIconic(window: isize) -> i32;
    fn IsWindowVisible(window: isize) -> i32;
    fn PostMessageW(window: isize, msg: u32, w: usize, l: isize) -> i32;
}

// F8 сворачивает/разворачивает GUI, End закрывает. Опрос идёт в своём потоке и
// напрямую через Win32: свёрнутое окно может не получать перерисовок, и update() не вызывается.
fn spawn_hotkeys() {
    std::thread::spawn(|| {
        let title: Vec<u16> = "Warframe — объекты".encode_utf16().chain(Some(0)).collect();
        let (mut f8_prev, mut end_prev) = (false, false);
        loop {
            std::thread::sleep(Duration::from_millis(30));
            let f8 = unsafe { GetAsyncKeyState(0x77) } < 0;
            let end = unsafe { GetAsyncKeyState(0x23) } < 0;
            let (f8_press, end_press) = (f8 && !f8_prev, end && !end_prev);
            f8_prev = f8; end_prev = end;
            if !f8_press && !end_press { continue; }
            unsafe {
                let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
                let mut pid = 0;
                if hwnd == 0 || GetWindowThreadProcessId(hwnd, &mut pid) == 0 || pid != std::process::id() { continue; }
                if end_press { PostMessageW(hwnd, 0x0010, 0, 0); } // WM_CLOSE
                else { ShowWindow(hwnd, if IsIconic(hwnd) != 0 { 9 } else { 6 }); } // SW_RESTORE / SW_MINIMIZE
            }
        }
    });
}

// WGL alpha composition is driver-dependent on Windows. A color-keyed layered
// window also makes an opaque black framebuffer transparent. Configure it
// before showing the child so a failed setup cannot cover the user's screen.
// Returns true when the overlay is configured and still hidden (needs Visible(true) once).
fn configure_overlay_window() -> bool {
    let title: Vec<u16> = format!("Warframe overlay {}", std::process::id())
        .encode_utf16().chain(Some(0)).collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        let mut pid = 0;
        if hwnd == 0 || GetWindowThreadProcessId(hwnd, &mut pid) == 0 || pid != std::process::id() {
            return false;
        }
        const GWL_EXSTYLE: i32 = -20;
        const WS_EX_LAYERED: isize = 0x0008_0000;
        const WS_EX_TRANSPARENT: isize = 0x0000_0020;
        const WS_EX_TOOLWINDOW: isize = 0x0000_0080;
        const WS_EX_NOACTIVATE: isize = 0x0800_0000;
        const REQUIRED: isize = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        const SWP_FLAGS: u32 = 0x0001 | 0x0002 | 0x0004 | 0x0010 | 0x0020; // NOSIZE|NOMOVE|NOZORDER|NOACTIVATE|FRAMECHANGED
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if (style & REQUIRED) != REQUIRED {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | REQUIRED);
            // Flush cached ex-style so Windows applies click-through/no-activate immediately.
            SetWindowPos(hwnd, 0, 0, 0, 0, 0, SWP_FLAGS);
            if SetLayeredWindowAttributes(hwnd, 0, 0, 1) == 0 {
                return false;
            }
        }
        IsWindowVisible(hwnd) == 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rarity { Common, Uncommon, Rare, Unknown }

impl Rarity {
    fn name(self) -> &'static str { match self { Self::Common => "common", Self::Uncommon => "uncommon", Self::Rare => "rare", Self::Unknown => "unknown" } }
    fn index(self) -> usize { match self { Self::Common => 0, Self::Uncommon => 1, Self::Rare => 2, Self::Unknown => 3 } }
    fn color(self) -> Color32 { match self {
        Self::Common => Color32::LIGHT_GRAY, Self::Uncommon => Color32::from_rgb(112, 207, 239),
        Self::Rare => Color32::from_rgb(255, 215, 120), Self::Unknown => Color32::from_rgb(166, 189, 195),
    }}
}

fn rarity(name: &str) -> Rarity {
    if name.contains("Uncommon") { Rarity::Uncommon }
    else if name.contains("Rare") { Rarity::Rare }
    else if name.contains("Common") || name == "NewLokaDogTagPickup" { Rarity::Common }
    else { Rarity::Unknown }
}

#[derive(Clone)]
struct Name { name_ru: String, kind: String }
#[derive(Clone)]
struct Object { pos: [f32; 3], kind: String, hierarchy: Vec<String>, categories: Vec<String>, projected: Option<[f32; 2]>, distance: f32, rarity: Rarity, head: Option<[f32; 3]>, service: bool }
#[derive(Clone)]
/// `objects` — то, что читается каждый тик (выбранное, враги, категории); `catalog` — все сущности снимка (раз в секунду).
struct Snapshot { pid: u32, rect: [i32; 4], objects: Arc<Vec<Object>>, catalog: Arc<Vec<Object>>, names: Arc<HashMap<String, Name>>, partial: bool, hidden: bool, updated: Instant, camera: u64, avatar: u64, matrix: [f32; 16], player: [f32; 3] }
// Матрица камеры, которую быстрый поток обновляет сотни раз в секунду; позиции объектов приходят с 20 Гц.
static LIVE: RwLock<Option<[f32; 16]>> = RwLock::new(None);
// Позиция игрока из того же быстрого потока: миникарта якорится на игроке, и с позицией 20 Гц при живом повороте путь съезжал.
static LIVE_PLAYER: RwLock<Option<[f32; 3]>> = RwLock::new(None);
struct Shared { snapshot: Option<Snapshot>, error: String }

fn project(m: &[f32; 16], p: &[f32; 3]) -> Option<[f32; 2]> {
    let clip = |k| p[0] * m[k] + p[1] * m[4+k] + p[2] * m[8+k] + m[12+k];
    let w = clip(3);
    if !w.is_finite() || w <= 0.01 { return None; }
    let x = clip(0) / w;
    let y = clip(1) / w;
    if !x.is_finite() || !y.is_finite() || x.abs() > 0.98 || y.abs() > 0.98 { None }
    else { Some([(1.0 + x) / 2.0, (1.0 - y) / 2.0]) }
}

fn label(name: &str, names: &HashMap<String, Name>) -> String {
    match names.get(name) {
        Some(info) => format!("{}{}", if info.kind == "description" { "" } else { "≈ " }, info.name_ru),
        None => format!("≈ {name}"),
    }
}

fn is_selected(object: &Object, exact: &HashSet<String>, hierarchy: &HashSet<String>,
               categories: &HashSet<String>, rarities: &[bool; 4]) -> bool {
    rarities[object.rarity.index()] && (exact.contains(&object.kind)
        || object.hierarchy.iter().any(|h| hierarchy.contains(h))
        || object.categories.iter().any(|c| categories.contains(c)))
}

struct LuaObj { label: String, kind: String, x: f32, y: f32, dist: f32, rarity: &'static str }
enum Cmd { Circle(Pos2, f32, Color32), Text(Pos2, String, Color32) }

impl Cmd {
    fn draw(&self, p: &egui::Painter) {
        match self {
            Cmd::Circle(pos, r, c) => { p.circle_stroke(*pos, *r, Stroke::new(2.0_f32, *c)); }
            Cmd::Text(pos, s, c) => {
                let f = egui::FontId::proportional(14.0);
                p.text(*pos + Vec2::new(1.0, 1.0), egui::Align2::CENTER_BOTTOM, s, f.clone(), Color32::BLACK);
                p.text(*pos, egui::Align2::CENTER_BOTTOM, s, f, *c);
            }
        }
    }
}

// overlay.lua лежит рядом с exe или в текущем каталоге; иначе встроенная копия.
// shortcut: новое Lua-состояние на каждый кадр (20 Гц, скрипт крошечный); кэшировать, если скрипт станет тяжёлым.
fn run_lua(objs: &[LuaObj]) -> Result<Vec<Cmd>, String> {
    use mlua::{Lua, Table};
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("overlay.lua")));
    let src = exe_dir.and_then(|p| std::fs::read_to_string(p).ok())
        .or_else(|| std::fs::read_to_string("overlay.lua").ok())
        .unwrap_or_else(|| include_str!("../overlay.lua").to_owned());
    thread_local!(static LUA: std::cell::RefCell<Option<(Lua, String)>> = const { std::cell::RefCell::new(None) });
    LUA.with(|cell| {
    let mut slot = cell.borrow_mut();
    if slot.as_ref().map_or(true, |(_, s)| *s != src) {
        let lua = Lua::new();
        lua.load(&src).exec().map_err(|e| e.to_string())?;
        *slot = Some((lua, src));
    }
    let lua = &slot.as_ref().unwrap().0;
    let list = lua.create_table().map_err(|e| e.to_string())?;
    for (i, o) in objs.iter().enumerate() {
        let t = lua.create_table().map_err(|e| e.to_string())?;
        for (k, v) in [("label", o.label.as_str()), ("kind", o.kind.as_str()), ("rarity", o.rarity)] { t.set(k, v).map_err(|e| e.to_string())?; }
        for (k, v) in [("x", o.x), ("y", o.y), ("dist", o.dist)] { t.set(k, v).map_err(|e| e.to_string())?; }
        list.set(i + 1, t).map_err(|e| e.to_string())?;
    }
    let f: mlua::Function = lua.globals().get("on_frame").map_err(|e| e.to_string())?;
    let out: Table = f.call(list).map_err(|e| e.to_string())?;
    let color = |t: &Table| { let c: u32 = t.get("color").unwrap_or(0xFFFFFF); Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8) };
    let mut cmds = Vec::new();
    for t in out.sequence_values::<Table>() {
        let t = t.map_err(|e| e.to_string())?;
        let (x, y): (f32, f32) = (t.get("x").map_err(|e| e.to_string())?, t.get("y").map_err(|e| e.to_string())?);
        match t.get::<String>("t").map_err(|e| e.to_string())?.as_str() {
            "circle" => cmds.push(Cmd::Circle(Pos2::new(x, y), t.get("r").unwrap_or(6.0), color(&t))),
            "text" => cmds.push(Cmd::Text(Pos2::new(x, y), t.get("s").unwrap_or_default(), color(&t))),
            other => return Err(format!("неизвестная команда {other}")),
        }
    }
    Ok(cmds)
    })
}

/// Наложение на родную миникарту игры (слева сверху). Миникарта повёрнута по камере (вперёд = вверх) и
/// якорится на маркере игрока. Размеры заданы в пикселях при высоте окна 1080 и масштабируются под окно.
/// Значения подобраны автоматически: контур навмеша, спроецированный по памяти игры, совмещён с контурами
/// миникарты на снимке (масштаб ≈ 2,37 пикс/м, карта повёрнута вперёд-вверх, зеркала нет, остаток поворота ≈ −2,6°).
#[derive(Clone, Copy)]
struct Calib { ax: f32, ay: f32, scale: f32, rot: f32, debug: bool }
impl Default for Calib { fn default() -> Self { Self { ax: 173.0, ay: 117.0, scale: 2.37, rot: -2.6, debug: false } } }
impl Calib {
    /// Начальные значения из `MM_CALIB="x,y,пикс/м,поворот,контур(0|1)"`; остальное берётся по умолчанию.
    fn from_env() -> Self {
        let mut c = Self::default();
        if let Ok(v) = std::env::var("MM_CALIB") {
            let n: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            if let [ax, ay, scale, rot, dbg] = n[..] { c = Self { ax, ay, scale, rot, debug: dbg != 0.0 }; }
        }
        c
    }
}
static CALIB: RwLock<Calib> = RwLock::new(Calib { ax: 173.0, ay: 117.0, scale: 2.37, rot: -2.6, debug: false });
/// Область, которой миникарта ограничена на экране (x0, y0, x1, y1), в тех же пикселях.
const MINIMAP_CLIP: [f32; 4] = [30.0, 36.0, 312.0, 200.0];

/// Цвет участка маршрута по высоте: самый низ — зелёный, выше — жёлтый → оранжевый → красно-малиновый.
fn height_color(y: f32, y_min: f32, span: f32) -> Color32 {
    const STOPS: [[f32; 3]; 4] = [
        [60.0, 230.0, 95.0],   // самый низ: зелёный
        [245.0, 225.0, 65.0],  // средне-низкий: жёлтый
        [255.0, 140.0, 45.0],  // средне-высокий: оранжевый
        [245.0, 65.0, 95.0],   // самый верх: красный
    ];
    let t = ((y - y_min) / span).clamp(0.0, 1.0) * (STOPS.len() - 1) as f32;
    let i = (t.floor() as usize).min(STOPS.len() - 2);
    let f = t - i as f32;
    let lerp = |k: usize| (STOPS[i][k] + (STOPS[i + 1][k] - STOPS[i][k]) * f).round() as u8;
    Color32::from_rgb(lerp(0), lerp(1), lerp(2))
}

fn draw_minimap(p: &egui::Painter, rect: egui::Rect, matrix: &[f32; 16], player: [f32; 3], route: &router::Route,
                nav: Option<&nav::Nav>, c: &Calib) {
    static LAST: std::sync::Mutex<Option<([f32; 2], [f32; 2])>> = std::sync::Mutex::new(None);
    // Камера, глядящая строго вниз, базиса не даёт: остаёмся при последнем направлении.
    let basis = { let mut last = LAST.lock().unwrap(); if let Some(b) = route::radar_basis(matrix) { *last = Some(b); } *last };
    let Some(basis) = basis else { return };
    let u = rect.height() / 1080.0;
    let origin = rect.left_top();
    let anchor = origin + Vec2::new(c.ax, c.ay) * u;
    let clip = egui::Rect::from_min_max(origin + Vec2::new(MINIMAP_CLIP[0], MINIMAP_CLIP[1]) * u, origin + Vec2::new(MINIMAP_CLIP[2], MINIMAP_CLIP[3]) * u);
    let label_at = Pos2::new(clip.left() + 4.0, clip.bottom() + 2.0);
    let p = p.with_clip_rect(clip);
    let (sin, cos) = c.rot.to_radians().sin_cos();
    let at = |q: [f32; 3]| {
        let v = route::to_radar(basis, q[0] - player[0], q[2] - player[2]);
        anchor + Vec2::new(v[0] * cos - v[1] * sin, -(v[0] * sin + v[1] * cos)) * (c.scale * u)
    };
    if c.debug {
        for (a, b) in nav.map(|n| n.boundary()).unwrap_or_default() {
            p.line_segment([at(*a), at(*b)], Stroke::new(0.8_f32, Color32::from_rgb(255, 0, 255)));
        }
        p.circle_stroke(anchor, 5.0, Stroke::new(1.5_f32, Color32::RED));
    }
    let (mut y_min, mut y_max) = (player[1], player[1]);
    for leg in &route.legs {
        for q in &leg.pts { y_min = y_min.min(q[1]); y_max = y_max.max(q[1]); }
    }
    let span = (y_max - y_min).max(6.0);
    for (k, leg) in route.legs.iter().enumerate() {
        let mut draw_pts: Vec<[f32; 3]> = leg.pts.clone();
        let mut draw_jumps: Vec<bool> = leg.jumps.clone();
        // На первом участке неизменного мирового маршрута обрезаем пройденный хвост по проекции игрока,
        // не притягивая `pts[0]` к маркеру игрока сквозь стены (вращение карты остаётся 60+ Гц по `radar_basis`).
        let mut offset_connector: Option<Pos2> = None;
        if k == 0 && draw_pts.len() >= 2 {
            if let Some((seg_i, _t, proj, dist_xz)) = router::project_on_leg(&draw_pts, player) {
                if seg_i < draw_jumps.len() && !draw_jumps[seg_i] {
                    let mut trimmed_pts = vec![proj];
                    trimmed_pts.extend_from_slice(&draw_pts[seg_i + 1..]);
                    let trimmed_jumps = draw_jumps[seg_i..].to_vec();
                    draw_pts = trimmed_pts;
                    draw_jumps = trimmed_jumps;
                }
                if dist_xz > 2.0 && dist_xz < 20.0 {
                    offset_connector = Some(at(proj));
                }
            }
        }
        let pts: Vec<Pos2> = draw_pts.iter().map(|&q| at(q)).collect();
        if let Some(proj_px) = offset_connector {
            p.line_segment([anchor, proj_px], Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(200, 220, 255, 130)));
        }
        // Цвет каждого отрезка задаётся его средней высотой (самый низ — зелёный, выше — жёлтый → оранжевый → красный);
        // прыжки и переходы по высоте рисуются чуть толще, а точки резкого подъёма/спуска (не лестницы) — жирной точкой.
        for i in 0..draw_jumps.len() {
            let (Some(&a), Some(&b)) = (pts.get(i), pts.get(i + 1)) else { break };
            let mid_y = 0.5 * (draw_pts[i][1] + draw_pts[i + 1][1]);
            let width: f32 = if draw_jumps[i] { 2.4 } else { 1.8 };
            p.line_segment([a, b], Stroke::new(width, height_color(mid_y, y_min, span)));
        }
        for i in 0..draw_jumps.len() {
            if !draw_jumps[i] { continue; }
            let (Some(&a), Some(&wa), Some(&wb)) = (pts.get(i), draw_pts.get(i), draw_pts.get(i + 1)) else { continue };
            let dy = wb[1] - wa[1];
            if dy.abs() < 1.5 { continue; }
            // Жирная точка в месте резкого подъёма (голубая) или спрыгивания (фиолетовая) с контрастным ободком.
            let fill = if dy > 0.0 { Color32::from_rgb(70, 235, 255) } else { Color32::from_rgb(225, 110, 255) };
            p.circle_filled(a, 5.2, Color32::from_rgb(15, 15, 20));
            p.circle_filled(a, 3.8, fill);
            p.circle_stroke(a, 4.4, Stroke::new(1.0_f32, Color32::WHITE));
        }
    }
    for (n, stop) in route.stops.iter().enumerate() {
        let pt = at(stop.pos);
        p.circle_filled(pt, 3.0, stop.rarity.color());
        if n < 9 {
            let dist = route.cum.get(n).map_or(String::new(), |d| format!(" {d:.0}"));
            p.text(pt + Vec2::new(5.0, -5.0), egui::Align2::LEFT_BOTTOM, format!("{}{dist}", n + 1), egui::FontId::proportional(11.0), Color32::WHITE);
        }
    }
    let mut unreachable = if route.unreachable > 0 { format!(" · недостижимо: {}", route.unreachable) } else { String::new() };
    if route.skipped > 0 { unreachable += &format!(" · не вошли: {}", route.skipped); }
    if route.crossings > 0 { unreachable += &format!(" · пересечений: {}", route.crossings); }
    let mode_tag = match route.mode { router::RouteMode::Static => "[S]", router::RouteMode::Dynamic => "[D]" };
    let text = if !route.navmesh { "навмеш недоступен".to_owned() }
        else if route.player_off_mesh { "игрок вне навмеша".to_owned() }
        else if route.stops.is_empty() { format!("нет достижимых объектов{unreachable}") }
        else {
            let jumps = if route.jumps > 0 { format!(" · прыжков: {}", route.jumps) } else { String::new() };
            let title = route.label.unwrap_or(if route.objective { "К цели миссии" } else { "Маршрут" });
            format!("{mode_tag} {title}: {} · до 1-й {:.0} м · всего {:.0} м{jumps}{unreachable}", route.stops.len(), route.cum.first().copied().unwrap_or(0.0), route.total)
        };
    p.ctx().layer_painter(egui::LayerId::background()).text(label_at, egui::Align2::LEFT_TOP, text, egui::FontId::proportional(13.0), Color32::WHITE);
}

struct App {
    shared: Arc<RwLock<Shared>>, exact: HashSet<String>, hierarchy: HashSet<String>,
    categories: HashSet<String>,
    rarity: [bool; 4], query: String, hierarchy_mode: bool, hide_service: bool, radar: bool, calib: Calib, tab: Tab,
    presets: Vec<presets::Preset>, preset_name: String, preset_status: String,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        if let Ok(font) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
            let mut fonts = FontDefinitions::default();
            fonts.font_data.insert("segoe".into(), Arc::new(FontData::from_owned(font)));
            fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "segoe".into());
            cc.egui_ctx.set_fonts(fonts);
        }
        let shared = Arc::new(RwLock::new(Shared { snapshot: None, error: "Подключение…".into() }));
        let pid = std::env::args().skip_while(|a| a != "--pid").nth(1).and_then(|v| v.parse().ok());
        reader::start(shared.clone(), pid);
        router::start(shared.clone());
        aim::start(shared.clone());
        walk::start(shared.clone());
        dev_api::start(shared.clone());
        let hierarchy: HashSet<String> = ["SyndicateObjectPickup".to_owned()].into();
        // OVERLAY_SELECT=all предвыбирает все категории (удобно для проверки маршрута без кликов в GUI).
        let categories: HashSet<String> = if std::env::var("OVERLAY_SELECT").is_ok_and(|v| v == "all") {
            ["caches", "containers", "safes", "scan", "syndicate", "pickups", "interaction", "enemies"].map(String::from).into() } else { HashSet::new() };
        Self { shared, exact: HashSet::new(), hierarchy, categories,
               rarity: [true; 4], query: String::new(), hierarchy_mode: true, hide_service: true, radar: true, calib: Calib::from_env(), tab: Tab::Draw,
               presets: presets::load(), preset_name: String::new(), preset_status: String::new() }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab { Draw, Route, Aim }

impl App {
    /// Отрисовка меток: какие объекты выбраны (выбор общий с маршрутом).
    fn draw_tab(&mut self, ui: &mut egui::Ui, snapshot: Option<&Snapshot>) {
        ui.label("≈ — приблизительное название. Выбранные объекты рисуются метками и входят в маршрут. Сверху ближайшие.");
        self.presets_row(ui);
        ui.label("Категории:");
        ui.horizontal_wrapped(|ui| {
            for (id, title) in [("caches", "Тайники"), ("containers", "Контейнеры"), ("safes", "Сейфы"),
                ("scan", "Сканирование"), ("syndicate", "Жетоны"),
                ("pickups", "Предметы"), ("interaction", "Терминалы"), ("enemies", "Враги")] {
                let count = snapshot.map_or(0, |s| s.catalog.iter().filter(|o|
                    self.rarity[o.rarity.index()] && o.categories.iter().any(|c| c == id)).count());
                let mut enabled = self.categories.contains(id);
                if ui.checkbox(&mut enabled, format!("{title} ({count})")).changed() {
                    if enabled { self.categories.insert(id.to_owned()); } else { self.categories.remove(id); }
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Редкость:");
            for (i, name) in ["Обычная", "Необычная", "Редкая", "Неизвестна"].iter().enumerate() { ui.checkbox(&mut self.rarity[i], *name); }
        });
        ui.horizontal(|ui| { ui.label("Поиск:"); ui.text_edit_singleline(&mut self.query); });
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut self.hierarchy_mode, true, "Иерархия");
            ui.radio_value(&mut self.hierarchy_mode, false, "Точный тип");
            let service_count = snapshot.map_or(0, |s| s.catalog.iter().filter(|o|
                self.rarity[o.rarity.index()] && o.service).count());
            ui.checkbox(&mut self.hide_service, format!("Скрыть служебные ({service_count})"))
                .on_hover_text("Убирает служебные и фоновые сущности движка (декорации, эффекты, триггеры, свет, маркеры, кат-сцены, хинты, спавнеры, игрока и спутников)");
            if ui.button("Убрать все выделенные").clicked() { self.exact.clear(); self.hierarchy.clear(); self.categories.clear(); }
        });
        let Some(snap) = snapshot else { return };
        let selected: Vec<_> = snap.objects.iter().filter(|object| {
            is_selected(object, &self.exact, &self.hierarchy, &self.categories, &self.rarity)
        }).collect();
        let visible = selected.iter().filter(|object| object.projected.is_some()).count();
        ui.label(format!("Выбрано {} · в кадре {}", selected.len(), visible));
        // Тип → (число, расстояние до ближайшего); выбранные типы, которых сейчас нет, — в конце.
        let mut counts = HashMap::<String, (usize, f32)>::new();
        const BASES: &[&str] = &["PickUp", "LotusPickUp", "WeaponPickUp", "SyndicateObjectPickup", "BaseDogTagPickup", "BaseDogTagPickupScript", "BaseMediumLootCrate"];
        for object in snap.catalog.iter() {
            if !self.rarity[object.rarity.index()] || (self.hide_service && object.service) { continue; }
            let mut add = |name: &String| { let e = counts.entry(name.clone()).or_insert((0, f32::INFINITY)); e.0 += 1; e.1 = e.1.min(object.distance); };
            if self.hierarchy_mode {
                let names: HashSet<_> = object.hierarchy.iter().filter(|n| **n == object.kind || BASES.contains(&n.as_str())).collect();
                for name in names { add(name); }
            } else { add(&object.kind); }
        }
        let chosen = if self.hierarchy_mode { &mut self.hierarchy } else { &mut self.exact };
        for name in chosen.iter() { counts.entry(name.clone()).or_insert((0, f32::INFINITY)); }
        let mut counts: Vec<_> = counts.into_iter().collect();
        counts.sort_by(|a, b| a.1 .1.total_cmp(&b.1 .1).then_with(|| a.0.cmp(&b.0)));
        let needle = self.query.to_lowercase();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (name, (count, near)) in counts {
                let title = label(&name, &snap.names);
                if !format!("{title} {name}").to_lowercase().contains(&needle) { continue; }
                let mut selected = chosen.contains(&name);
                let near = if near.is_finite() { format!(" · {near:.0} м") } else { String::new() };
                if ui.checkbox(&mut selected, format!("{title} · {name} ({count}){near}")).changed() {
                    if selected { chosen.insert(name); } else { chosen.remove(&name); }
                }
            }
        });
    }

    /// Пресеты: сохранить текущий выбор под именем, загрузить или удалить (файл переживает перезапуск).
    fn presets_row(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Пресет:");
            let mut load = None;
            egui::ComboBox::from_id_salt("preset").selected_text(if self.presets.is_empty() { "нет сохранённых" } else { "загрузить…" })
                .show_ui(ui, |ui| for (i, p) in self.presets.iter().enumerate() {
                    if ui.selectable_label(false, &p.name).clicked() { load = Some(i); }
                });
            if let Some(i) = load {
                let p = self.presets[i].clone();
                (self.exact, self.hierarchy, self.categories, self.rarity, self.hierarchy_mode) = (p.exact, p.hierarchy, p.categories, p.rarity, p.hierarchy_mode);
                self.preset_status = format!("загружен «{}»", p.name);
                self.preset_name = p.name;
            }
            ui.add(egui::TextEdit::singleline(&mut self.preset_name).hint_text("имя, например миссия").desired_width(140.0));
            let name = presets::clean_name(&self.preset_name);
            let exists = self.presets.iter().position(|p| p.name == name);
            let mut changed = false;
            if ui.add_enabled(!name.is_empty(), egui::Button::new(if exists.is_some() { "Перезаписать" } else { "Сохранить" })).clicked() {
                let p = presets::Preset { name: name.clone(), hierarchy_mode: self.hierarchy_mode, rarity: self.rarity,
                    exact: self.exact.clone(), hierarchy: self.hierarchy.clone(), categories: self.categories.clone() };
                match exists { Some(i) => self.presets[i] = p, None => self.presets.push(p) }
                self.preset_status = format!("сохранён «{name}»");
                changed = true;
            }
            if ui.add_enabled(exists.is_some(), egui::Button::new("Удалить")).clicked() {
                self.presets.remove(exists.unwrap());
                self.preset_status = format!("удалён «{name}»");
                changed = true;
            }
            if changed {
                if let Err(e) = presets::save(&self.presets) { self.preset_status = format!("не удалось сохранить: {e}"); }
            }
            if !self.preset_status.is_empty() { ui.weak(&self.preset_status); }
        });
    }

    /// Маршрут на миникарте игры и её калибровка.
    fn route_tab(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(&mut self.radar, "Маршрут на миникарте игры");
        ui.label("Маршрут строится от игрока до объектов, выбранных во вкладке «Отрисовка», либо по активному сценарию миссии (10 Гц).");
        {
            let mut mode = *scenarios::MODE.lock().unwrap();
            ui.horizontal(|ui| {
                ui.label("Сценарий миссии:");
                egui::ComboBox::from_id_salt("scenario_mode").selected_text(mode.title()).show_ui(ui, |ui| {
                    ui.selectable_value(&mut mode, scenarios::Mode::Auto, "Авто")
                        .on_hover_text("Если в «Отрисовке» выбраны объекты — ведёт к ним; иначе сам определяет Захват/Зачистку и переключает Захват → Зачистка");
                    ui.selectable_value(&mut mode, scenarios::Mode::Manual(scenarios::ScenarioId::Capture), "Захват")
                        .on_hover_text("Ведёт к цели захвата, затем к эвакуации; при смене плана миссии сам переключается на Зачистку");
                    ui.selectable_value(&mut mode, scenarios::Mode::Manual(scenarios::ScenarioId::Exterminate), "Зачистка")
                        .on_hover_text("Ведёт к ближайшему живому врагу (или маркеру зоны врагов), затем к эвакуации");
                    ui.selectable_value(&mut mode, scenarios::Mode::Off, "Выкл")
                        .on_hover_text("Сценарии выключены: маршрут только по выбранным объектам или общим маркерам цели");
                });
            });
            *scenarios::MODE.lock().unwrap() = mode;
            let st = scenarios::STATUS.lock().unwrap().clone();
            if let Some(active) = st.active {
                let text = match st.switched_from {
                    Some(prev) if !st.phase.is_empty() => format!("Сценарий переключён: {} → {} ({})", prev.title(), active.title(), st.phase),
                    Some(prev) => format!("Сценарий переключён: {} → {}", prev.title(), active.title()),
                    None if !st.phase.is_empty() => format!("Активный сценарий: {}", st.phase),
                    None => format!("Активный сценарий: {}", active.title()),
                };
                ui.weak(text);
            }
        }
        let mut full = router::FULL_CHAIN.load(std::sync::atomic::Ordering::Relaxed);
        ui.horizontal(|ui| {
            ui.label("Построение:");
            egui::ComboBox::from_id_salt("route_mode").selected_text(if full { "Полная цепочка" } else { "Только до ближайшей" })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut full, true, "Полная цепочка").on_hover_text("Обход всех выбранных объектов без пересечений участков");
                    ui.selectable_value(&mut full, false, "Только до ближайшей").on_hover_text("Путь до ближайшего объекта по длине пути, а не по прямой");
                });
        });
        router::FULL_CHAIN.store(full, std::sync::atomic::Ordering::Relaxed);
        {
            let mut w = walk::WALK.lock().unwrap();
            ui.horizontal(|ui| { ui.checkbox(&mut w.on, "Автоход по маршруту"); hotkey(ui, "walkkey", &mut w.key); });
            ui.horizontal(|ui| {
                ui.checkbox(&mut w.sprint, "Спринт (держит Shift)").on_hover_text("Нужна настройка игры по умолчанию: спринт удержанием");
                ui.checkbox(&mut w.parkour, "Паркур").on_hover_text("Bullet Jump → Double Jump → Air Roll на чистых прямых, перекат в проёмах и обход препятствий по PhysX");
            });
        }
        ui.label("Персонаж идёт к первой остановке клавишами W/A/S/D относительно камеры. Без паркура мышь свободна; \
                  в паркуре камерой управляет автоход, кроме моментов, когда прицел ведёт автонаведение. \
                  Дошёл — остановка пропускается; застрял — прыжок, рывок, через 4 с следующая. Работает, пока игра в фокусе.");
        if let Some(r) = router::ROUTE.read().unwrap().as_ref() {
            if r.navmesh && !r.stops.is_empty() {
                ui.label(format!("Остановок {} · до первой {:.0} м · всего {:.0} м", r.stops.len(), r.cum.first().copied().unwrap_or(0.0), r.total));
            }
        }
        let wst = walk::STATUS.lock().unwrap().clone();
        if !wst.is_empty() { ui.weak(format!("Автоход: {wst}")); }
        ui.separator();
        ui.label("Калибровка миникарты:");
        ui.add(egui::Slider::new(&mut self.calib.ax, 0.0..=400.0).text("X якоря"));
        ui.add(egui::Slider::new(&mut self.calib.ay, 0.0..=400.0).text("Y якоря"));
        ui.add(egui::Slider::new(&mut self.calib.scale, 0.05..=2.0).logarithmic(true).text("пикс/м"));
        ui.add(egui::Slider::new(&mut self.calib.rot, -180.0..=180.0).text("поворот °"));
        ui.checkbox(&mut self.calib.debug, "Контур навмеша (для подгонки)");
    }
}

/// Назначение хоткея: нажми кнопку, затем любую клавишу (Esc — убрать хоткей).
fn hotkey(ui: &mut egui::Ui, id: &str, key: &mut u32) {
    let (ctx, id) = (ui.ctx().clone(), egui::Id::new(id));
    if ctx.memory(|m| m.data.get_temp::<bool>(id).unwrap_or(false)) {
        ctx.request_repaint();
        if let Some(k) = aim::pressed_key() { *key = if k == 0x1B { 0 } else { k }; ctx.memory_mut(|m| m.data.insert_temp(id, false)); }
        let _ = ui.button("нажми клавишу…");
    } else if ui.button(format!("Хоткей: {}", aim::key_name(*key))).clicked() {
        ctx.memory_mut(|m| m.data.insert_temp(id, true));
    }
}

/// Автонаведение на врагов: настройки живут в `aim::AIM`, их читает поток наведения.
fn aim_tab(ui: &mut egui::Ui) {
    let mut a = aim::AIM.lock().unwrap();
    ui.horizontal(|ui| {
        ui.checkbox(&mut a.on, "Автонаведение на врагов");
        hotkey(ui, "aimkey", &mut a.key);
    });
    ui.checkbox(&mut a.autofire, "Автострельба (ЛКМ при наведении на цель)")
        .on_hover_text("Зажимает ЛКМ, пока автонаведение удерживает прицел на враге; отпускает при потере цели или фокуса");
    ui.checkbox(&mut a.visible_only, "Только видимые (в кадре, не за стенами и перекрытиями)");
    ui.add(egui::Slider::new(&mut a.dist, 2.0..=60.0).text("дистанция, м"));
    ui.add(egui::Slider::new(&mut a.gain, 0.05..=1.0).text("плавность (доля за тик)"));
    let shapes = router::GEOM.read().unwrap().as_ref().map(|g| g.shapes());
    ui.label(match shapes {
        Some(n) => format!("Видимость: геометрия уровня ({n} форм)"),
        None => "Видимость: по навмешу (геометрия уровня ещё не прочитана)".to_owned(),
    });
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] { [0.0, 0.0, 0.0, 0.0] }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) { walk::release_all(); aim::release_all(); }
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let (snapshot, error) = { let s = self.shared.read().unwrap(); (s.snapshot.clone(), s.error.clone()) };
        if let Some(r) = dev_api::RADAR_CMD.lock().unwrap().take() { self.radar = r; }
        router::RADAR_ON.store(self.radar, std::sync::atomic::Ordering::Relaxed);
        *CALIB.write().unwrap() = self.calib;
        *router::SELECTION.lock().unwrap() = Some(router::Selection { exact: self.exact.clone(), hierarchy: self.hierarchy.clone(),
            categories: self.categories.clone(), rarity: self.rarity });
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("Warframe — оверлей");
            ui.label("F8 — панель, End — выход.");
            match &snapshot {
                Some(s) => ui.label(format!("PID {} · объектов {}{}", s.pid, s.objects.len(), if s.partial { " · неполный снимок" } else { "" })),
                None => ui.label(format!("Ожидание: {error}")),
            };
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.tab, Tab::Draw, "Отрисовка");
                ui.selectable_value(&mut self.tab, Tab::Route, "Маршрут");
                ui.selectable_value(&mut self.tab, Tab::Aim, "Наводка");
            });
            ui.separator();
            match self.tab {
                Tab::Draw => self.draw_tab(ui, snapshot.as_ref()),
                Tab::Route => self.route_tab(ui),
                Tab::Aim => aim_tab(ui),
            }
        });
        if let Some(snap) = snapshot.filter(|s| !s.hidden && s.updated.elapsed() < Duration::from_secs(3) && s.rect[2] > 0 && s.rect[3] > 0) {
            let scale = ctx.pixels_per_point();
            let viewport_id = egui::ViewportId::from_hash_of("overlay");
            let builder = egui::ViewportBuilder::default().with_title(format!("Warframe overlay {}", std::process::id())).with_decorations(false)
                .with_transparent(true).with_always_on_top().with_mouse_passthrough(true).with_taskbar(false)
                .with_active(false)
                .with_visible(false)
                .with_position(Pos2::new(snap.rect[0] as f32 / scale, snap.rect[1] as f32 / scale))
                .with_inner_size(Vec2::new(snap.rect[2] as f32 / scale, snap.rect[3] as f32 / scale));
            let exact = self.exact.clone(); let hierarchy = self.hierarchy.clone(); let rarities = self.rarity;
            let categories = self.categories.clone(); let shared = self.shared.clone();
            let radar = self.radar;
            ctx.show_viewport_deferred(viewport_id, builder, move |ctx, _| {
                let painter = ctx.layer_painter(egui::LayerId::background());
                let rect = ctx.screen_rect();
                // Снимок берём заново на каждом кадре: замыкание живёт дольше, чем снимок.
                let Some(snap) = shared.read().unwrap().snapshot.clone() else { return };
                if snap.hidden || snap.updated.elapsed() > Duration::from_secs(3) { return; }
                // Проекция на каждом кадре: позиции из снимка (20 Гц) × свежая матрица камеры (LIVE).
                let matrix = LIVE.read().unwrap().unwrap_or(snap.matrix);
                let pts: Vec<LuaObj> = snap.objects.iter()
                    .filter(|o| is_selected(o, &exact, &hierarchy, &categories, &rarities))
                    .filter_map(|o| project(&matrix, &o.pos).map(|[x, y]| LuaObj {
                        label: label(&o.kind, &snap.names), kind: o.kind.clone(),
                        x: rect.left() + x * rect.width(), y: rect.top() + y * rect.height(),
                        dist: o.distance, rarity: o.rarity.name() })).collect();
                match run_lua(&pts) {
                    Ok(cmds) => for c in cmds { c.draw(&painter); },
                    Err(e) => { painter.text(Pos2::new(10.0, 10.0), egui::Align2::LEFT_TOP, format!("overlay.lua: {e}"),
                        egui::FontId::proportional(14.0), Color32::RED); }
                }
                if radar {
                    let route = router::ROUTE.read().unwrap().clone().unwrap_or_default();
                    let nav = router::NAV.read().unwrap().clone();
                    let player = LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
                    draw_minimap(&painter, rect, &matrix, player, &route, nav.as_deref(), &CALIB.read().unwrap());
                }
                ctx.request_repaint(); // темп задаёт vsync окна
            });
            if configure_overlay_window() {
                ctx.send_viewport_cmd_to(viewport_id, egui::ViewportCommand::Visible(true));
            }
            ctx.request_repaint_of(viewport_id);
        }
        ctx.request_repaint_after(Duration::from_millis(50));
    }
}

fn main() -> eframe::Result {
    // Физические пиксели в GetClientRect нужны до создания окон (winit выставит то же позже).
    unsafe { SetProcessDpiAwarenessContext(-4); timeBeginPeriod(1); } // 1 мс гранулярность sleep для 200+ Гц
    // Игра без лимита FPS держит GPU на 99%, и SwapBuffers оверлея стоял в очереди драйвера до секунды.
    // REALTIME (5) убрал эти зависания на замере, HIGH (4) не помог. Ставится без прав админа.
    unsafe { D3DKMTSetProcessSchedulingPriorityClass(GetCurrentProcess(), 5); }
    // eframe selects the shared OpenGL framebuffer from the root viewport's
    // transparency setting, including for transparent child viewports.
    let minimized = std::env::args().any(|a| a == "--minimized");
    let mut vp = egui::ViewportBuilder::default().with_inner_size([620.0, 650.0]).with_transparent(true).with_always_on_top();
    if minimized {
        vp = vp.with_active(false);
        std::thread::spawn(|| {
            let title: Vec<u16> = "Warframe — объекты".encode_utf16().chain(Some(0)).collect();
            for _ in 0..80 {
                std::thread::sleep(Duration::from_millis(50));
                unsafe {
                    let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
                    let mut pid = 0;
                    if hwnd != 0 && GetWindowThreadProcessId(hwnd, &mut pid) != 0 && pid == std::process::id() {
                        ShowWindow(hwnd, 7); // SW_SHOWMINNOACTIVE
                        break;
                    }
                }
            }
        });
    }
    let options = eframe::NativeOptions { viewport: vp, ..Default::default() };
    spawn_hotkeys();
    eframe::run_native("Warframe — объекты", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn category_selection_respects_rarity_and_unions_with_manual_selection() {
        let obj = Object { pos: [0.0; 3], kind: "OrokinStorageLockerCache".into(), hierarchy: vec![],
            categories: vec!["caches".into(), "containers".into()], projected: None,
            distance: 0.0, rarity: Rarity::Unknown, head: None, service: false };
        let none = HashSet::new();
        let categories = ["caches".to_owned()].into();
        assert!(is_selected(&obj, &none, &none, &categories, &[true; 4]));
        assert!(!is_selected(&obj, &none, &none, &categories, &[true, true, true, false]));
        let exact = [obj.kind.clone()].into();
        assert!(is_selected(&obj, &exact, &none, &none, &[true; 4]));
        assert!(!is_selected(&obj, &none, &none, &none, &[true; 4]));
    }
    #[test] fn rarity_is_conservative_and_ordered() {
        assert_eq!(rarity("NewLokaDogTagUncommonPickup"), Rarity::Uncommon);
        assert_eq!(rarity("NewLokaDogTagRarePickup"), Rarity::Rare);
        assert_eq!(rarity("NewLokaDogTagPickup"), Rarity::Common);
        assert_eq!(rarity("CorpusStorageLocker"), Rarity::Unknown);
    }
    #[test] fn projects_and_rejects_behind_camera() {
        let m = [1.,0.,0.,0., 0.,1.,0.,0., 0.,0.,1.,0., 0.,0.,0.,1.];
        assert_eq!(project(&m, &[0.,0.,0.]), Some([0.5,0.5]));
        let mut behind = m; behind[15] = -1.;
        assert_eq!(project(&behind, &[0.,0.,0.]), None);
    }
    #[test] fn height_color_goes_from_green_at_bottom_to_red_at_top() {
        let low = height_color(0.0, 0.0, 12.0);
        let mid = height_color(6.0, 0.0, 12.0);
        let high = height_color(12.0, 0.0, 12.0);
        assert!(low.g() > low.r() && low.g() > low.b(), "самый низ должен быть зелёным: {low:?}");
        assert!(high.r() > high.g() && high.r() > high.b(), "самый верх должен быть красным: {high:?}");
        assert_ne!(low, mid);
        assert_ne!(mid, high);
    }
}

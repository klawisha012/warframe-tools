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
mod recording;
mod replay;
mod dev_api;
mod scene;
mod cache;
mod walk_core;
mod mpc;
mod vitals;
mod combat_core;
mod input_arbiter;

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
    #[allow(dead_code)]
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
struct Snapshot { pid: u32, rect: [i32; 4], objects: Arc<Vec<Object>>, catalog: Arc<Vec<Object>>, names: Arc<HashMap<String, Name>>, partial: bool, hidden: bool, updated: Instant, #[allow(dead_code)] frame_captured: Instant, in_operator: bool, camera: u64, avatar: u64, matrix: [f32; 16], player: [f32; 3] }
// Матрица камеры, которую быстрый поток обновляет сотни раз в секунду; позиции объектов приходят с 20 Гц.
static LIVE: RwLock<Option<[f32; 16]>> = RwLock::new(None);
// Позиция игрока из того же быстрого потока: миникарта якорится на игроке, и с позицией 20 Гц при живом повороте путь съезжал.
static LIVE_PLAYER: RwLock<Option<[f32; 3]>> = RwLock::new(None);
// Живые показатели игрока и оружия (read-only цепочки из `vitals.rs`, обновляются 20 Гц).
static LIVE_VITALS: RwLock<vitals::PlayerVitals> = RwLock::new(vitals::PlayerVitals {
    hp: None,
    base_max_hp: None,
    shield: None,
    energy: None,
    dead: None,
});
static LIVE_WEAPON: RwLock<vitals::WeaponState> = RwLock::new(vitals::WeaponState {
    active_slot: vitals::WeaponSlot::Primary,
    clip_size: None,
    ammo_in_clip: None,
    reserve_ammo: None,
});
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

/// Цвет участка маршрута по высоте (используется `dev_api` для карт трассировки `wf-dev`).
fn height_color(y: f32, y_min: f32, span: f32) -> Color32 {
    const STOPS: [[f32; 3]; 4] = [
        [60.0, 230.0, 95.0],
        [245.0, 225.0, 65.0],
        [255.0, 140.0, 45.0],
        [245.0, 65.0, 95.0],
    ];
    let t = ((y - y_min) / span).clamp(0.0, 1.0) * (STOPS.len() - 1) as f32;
    let i = (t.floor() as usize).min(STOPS.len() - 2);
    let f = t - i as f32;
    let lerp = |k: usize| (STOPS[i][k] + (STOPS[i + 1][k] - STOPS[i][k]) * f).round() as u8;
    Color32::from_rgb(lerp(0), lerp(1), lerp(2))
}

const HUD_MAX_SEGMENTS: usize = 12_000;

#[derive(Clone, Copy, Debug)]
struct HudSegment {
    a: [f32; 2],
    b: [f32; 2],
    color: Color32,
    width: f32,
}

#[inline]
fn hud_layer_visible(layer: wf_nav::level_render::LayerKind, vis: &replay::LayerVisibility) -> bool {
    use wf_nav::level_render::LayerKind;
    match layer {
        LayerKind::StaticCollision => vis.static_collision,
        LayerKind::SightGeometry => vis.sight_geometry,
        LayerKind::VisualStatic => vis.visual_static,
        LayerKind::HeightField => vis.heightfield,
        LayerKind::NavMesh => vis.navmesh,
        LayerKind::DynamicObstacle => vis.dynamic_obstacles,
        LayerKind::ClearanceField => vis.clearance_field,
    }
}

#[inline]
fn hud_layer_style(layer: wf_nav::level_render::LayerKind) -> (Color32, f32) {
    use wf_nav::level_render::LayerKind;
    // Strictly non-black RGB values so Win32 LWA_COLORKEY never punches holes in lines.
    match layer {
        LayerKind::StaticCollision => (Color32::from_rgb(130, 190, 235), 1.2),
        LayerKind::SightGeometry => (Color32::from_rgb(245, 200, 95), 1.0),
        LayerKind::VisualStatic => (Color32::from_rgb(135, 145, 165), 0.9),
        LayerKind::HeightField => (Color32::from_rgb(120, 215, 165), 1.1),
        LayerKind::NavMesh => (Color32::from_rgb(70, 230, 130), 1.5),
        LayerKind::DynamicObstacle => (Color32::from_rgb(255, 115, 70), 1.8),
        LayerKind::ClearanceField => (Color32::from_rgb(230, 90, 220), 1.0),
    }
}

#[inline]
fn hud_dist_sq(p: [f32; 3], q: [f32; 3]) -> f32 {
    let (dx, dy, dz) = (p[0] - q[0], p[1] - q[1], p[2] - q[2]);
    dx * dx + dy * dy + dz * dz
}

fn collect_hud_screen_segments(
    level: &wf_nav::level_render::LevelGeometry,
    vp: &[f32; 16],
    screen_w: f32,
    screen_h: f32,
    player: [f32; 3],
    radius: f32,
    vis: &replay::LayerVisibility,
) -> Vec<HudSegment> {
    if !(screen_w > 0.0 && screen_h > 0.0 && radius > 0.0) {
        return Vec::new();
    }
    let r2 = radius * radius;
    let mut ranked: Vec<(f32, HudSegment)> = Vec::new();

    let mut push_seg = |a: [f32; 3], b: [f32; 3], layer: wf_nav::level_render::LayerKind| {
        let mid = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1]), 0.5 * (a[2] + b[2])];
        let d2 = hud_dist_sq(mid, player).min(hud_dist_sq(a, player)).min(hud_dist_sq(b, player));
        if d2 > r2 {
            return;
        }
        if let Some((p0, p1)) = wf_nav::level_render::project_clip_segment(vp, a, b) {
            let sa = [p0[0] * screen_w, p0[1] * screen_h];
            let sb = [p1[0] * screen_w, p1[1] * screen_h];
            if sa[0].is_finite() && sa[1].is_finite() && sb[0].is_finite() && sb[1].is_finite() {
                let (color, width) = hud_layer_style(layer);
                ranked.push((d2, HudSegment { a: sa, b: sb, color, width }));
            }
        }
    };

    for e in &level.edges {
        if hud_layer_visible(e.layer, vis) {
            push_seg(e.a, e.b, e.layer);
        }
    }
    if vis.navmesh {
        for c in &level.nav_contours {
            push_seg(c.a, c.b, wf_nav::level_render::LayerKind::NavMesh);
        }
    }

    if ranked.len() > HUD_MAX_SEGMENTS {
        ranked.select_nth_unstable_by(HUD_MAX_SEGMENTS, |x, y| x.0.total_cmp(&y.0));
        ranked.truncate(HUD_MAX_SEGMENTS);
    }
    ranked.into_iter().map(|(_, s)| s).collect()
}

#[derive(Default)]
struct HudLevelCache {
    collision: Option<Arc<geometry::Geometry>>,
    sight: Option<Arc<geometry::Geometry>>,
    visual: Option<Arc<geometry::GeometrySnap>>,
    nav: Option<Arc<nav::Nav>>,
    level: Arc<wf_nav::level_render::LevelGeometry>,
}

impl HudLevelCache {
    fn clear(&mut self) {
        if self.collision.is_some() || self.sight.is_some() || self.visual.is_some() || self.nav.is_some() {
            *self = Self::default();
        }
    }

    fn arc_eq<T>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
        match (a, b) {
            (Some(x), Some(y)) => Arc::ptr_eq(x, y),
            (None, None) => true,
            _ => false,
        }
    }

    fn get_or_rebuild(&mut self) -> Arc<wf_nav::level_render::LevelGeometry> {
        let collision = router::COLLISION.read().unwrap().clone();
        let sight = router::GEOM.read().unwrap().clone();
        let visual = router::VISUAL_STATIC.read().unwrap().clone();
        let nav = router::NAV.read().unwrap().clone();
        if Self::arc_eq(&self.collision, &collision)
            && Self::arc_eq(&self.sight, &sight)
            && Self::arc_eq(&self.visual, &visual)
            && Self::arc_eq(&self.nav, &nav)
        {
            return self.level.clone();
        }
        let col_snap = collision.as_deref().map(|g| g.export_snap());
        let sight_snap = sight.as_deref().map(|g| g.export_snap());
        let nav_snap = nav.as_deref().map(|n| n.export_snap());
        let built = wf_nav::level_render::LevelGeometry::build(
            col_snap.as_ref(),
            sight_snap.as_ref(),
            visual.as_deref(),
            nav_snap.as_ref(),
            &[],
        );
        self.collision = collision;
        self.sight = sight;
        self.visual = visual;
        self.nav = nav;
        self.level = Arc::new(built);
        self.level.clone()
    }
}

struct App {
    shared: Arc<RwLock<Shared>>, exact: HashSet<String>, hierarchy: HashSet<String>,
    categories: HashSet<String>,
    rarity: [bool; 4], query: String, hierarchy_mode: bool, hide_service: bool, radar: bool, tab: Tab,
    presets: Vec<presets::Preset>, preset_name: String, preset_status: String,
    hud_geom: bool, hud_radius: f32, hud_layers: replay::LayerVisibility,
    hud_cache: Arc<std::sync::Mutex<HudLevelCache>>,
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
        input_arbiter::start(shared.clone());
        aim::start(shared.clone());
        walk::start(shared.clone());
        dev_api::start(shared.clone());
        let hierarchy: HashSet<String> = ["SyndicateObjectPickup".to_owned()].into();
        // OVERLAY_SELECT=all предвыбирает все категории (удобно для проверки маршрута без кликов в GUI).
        let categories: HashSet<String> = if std::env::var("OVERLAY_SELECT").is_ok_and(|v| v == "all") {
            ["caches", "containers", "safes", "scan", "syndicate", "pickups", "interaction", "enemies"].map(String::from).into() } else { HashSet::new() };
        Self { shared, exact: HashSet::new(), hierarchy, categories,
               rarity: [true; 4], query: String::new(), hierarchy_mode: true, hide_service: true, radar: true, tab: Tab::Draw,
               presets: presets::load(), preset_name: String::new(), preset_status: String::new(),
               hud_geom: false, hud_radius: 50.0, hud_layers: replay::LayerVisibility::default(),
               hud_cache: Arc::new(std::sync::Mutex::new(HudLevelCache::default())) }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab { Draw, Route, Aim, Loadout }

impl App {
    /// Отрисовка меток: какие объекты выбраны (выбор общий с маршрутом).
    fn draw_tab(&mut self, ui: &mut egui::Ui, snapshot: Option<&Snapshot>) {
        ui.label("≈ — приблизительное название. Выбранные объекты рисуются метками и входят в маршрут. Сверху ближайшие.");
        if ui.checkbox(&mut self.hud_geom, "3D геометрия уровня (HUD)").changed() {
            router::LIVE_HUD_GEOM_ENABLED.store(self.hud_geom, std::sync::atomic::Ordering::Relaxed);
        }
        if self.hud_geom {
            ui.indent("hud_geom_opts", |ui| {
                ui.horizontal(|ui| {
                    ui.label("Радиус:");
                    ui.add(egui::Slider::new(&mut self.hud_radius, 10.0..=150.0).suffix(" м"));
                });
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut self.hud_layers.static_collision, "Collision");
                    ui.checkbox(&mut self.hud_layers.sight_geometry, "Sight");
                    ui.checkbox(&mut self.hud_layers.visual_static, "Visual");
                    ui.checkbox(&mut self.hud_layers.heightfield, "HeightField");
                    ui.checkbox(&mut self.hud_layers.navmesh, "NavMesh");
                    ui.checkbox(&mut self.hud_layers.dynamic_obstacles, "Dynamic");
                });
            });
        }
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
        ui.checkbox(&mut self.radar, "Трассировка маршрута (wf-dev / автоход)");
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

fn loadout_tab(ui: &mut egui::Ui) {
    ui.label("Разрешённые слоты оружия для бота (снятая галочка блокирует слот в бою).");
    ui.weak("Если у всех разрешённых огнестрелов кончатся патроны (0/0), бот временно задействует запасное оружие. Ломание решёток [E] на маршруте не блокируется.");
    ui.separator();

    let weapon = *LIVE_WEAPON.read().unwrap();
    let slot_name = match weapon.active_slot {
        vitals::WeaponSlot::Primary => "Основное",
        vitals::WeaponSlot::Secondary => "Вторичное",
        vitals::WeaponSlot::Melee => "Ближний бой",
        vitals::WeaponSlot::Unknown(_) => "Неизвестно",
    };
    ui.weak(format!("Сейчас в руках: {slot_name}"));
    ui.add_space(4.0);

    let preset_label = |p: combat_core::WeaponPreset| match p {
        combat_core::WeaponPreset::HitscanAuto => "Хитскан автомат",
        combat_core::WeaponPreset::HitscanSemi => "Хитскан полуавтомат",
        combat_core::WeaponPreset::ProjectileAuto => "Снаряды автомат",
        combat_core::WeaponPreset::AoELauncher => "Взрывное (AoE)",
        combat_core::WeaponPreset::Beam => "Лучевое",
        combat_core::WeaponPreset::BowCharge => "Лук / зарядное",
    };
    let all_presets = [
        combat_core::WeaponPreset::HitscanAuto,
        combat_core::WeaponPreset::HitscanSemi,
        combat_core::WeaponPreset::ProjectileAuto,
        combat_core::WeaponPreset::AoELauncher,
        combat_core::WeaponPreset::Beam,
        combat_core::WeaponPreset::BowCharge,
    ];

    let mut changed = false;
    {
        let mut a = aim::AIM.lock().unwrap();
        ui.horizontal(|ui| {
            changed |= ui.checkbox(&mut a.loadout.primary, "Основное оружие").changed();
            ui.add_enabled_ui(a.loadout.primary, |ui| {
                egui::ComboBox::from_id_salt("primary_preset")
                    .selected_text(preset_label(a.primary_preset))
                    .show_ui(ui, |ui| {
                        for p in all_presets {
                            changed |= ui.selectable_value(&mut a.primary_preset, p, preset_label(p)).changed();
                        }
                    });
            });
        });
        ui.horizontal(|ui| {
            changed |= ui.checkbox(&mut a.loadout.secondary, "Вторичное оружие").changed();
            ui.add_enabled_ui(a.loadout.secondary, |ui| {
                egui::ComboBox::from_id_salt("secondary_preset")
                    .selected_text(preset_label(a.secondary_preset))
                    .show_ui(ui, |ui| {
                        for p in all_presets {
                            changed |= ui.selectable_value(&mut a.secondary_preset, p, preset_label(p)).changed();
                        }
                    });
            });
        });
        changed |= ui.checkbox(&mut a.loadout.melee, "Ближний бой (в бою)").changed();
    }
    if changed {
        aim::save_loadout();
    }

    ui.separator();
    ui.weak("Прочие механики (скоро):");
    let mut stub = false;
    ui.add_enabled(false, egui::Checkbox::new(&mut stub, "Способности (1–4) — скоро"));
    ui.add_enabled(false, egui::Checkbox::new(&mut stub, "Оператор — скоро"));
    ui.add_enabled(false, egui::Checkbox::new(&mut stub, "Арчган — скоро"));
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] { [0.0, 0.0, 0.0, 0.0] }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) { walk::release_all(); aim::release_all(); input_arbiter::release_all_hardware(); }
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let (snapshot, error) = { let s = self.shared.read().unwrap(); (s.snapshot.clone(), s.error.clone()) };
        if let Some(r) = dev_api::RADAR_CMD.lock().unwrap().take() { self.radar = r; }
        router::RADAR_ON.store(self.radar, std::sync::atomic::Ordering::Relaxed);
        router::LIVE_HUD_GEOM_ENABLED.store(self.hud_geom, std::sync::atomic::Ordering::Relaxed);
        if !self.hud_geom {
            if let Ok(mut cache) = self.hud_cache.lock() { cache.clear(); }
        }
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
                ui.selectable_value(&mut self.tab, Tab::Loadout, "Снаряжение");
            });
            ui.separator();
            match self.tab {
                Tab::Draw => self.draw_tab(ui, snapshot.as_ref()),
                Tab::Route => self.route_tab(ui),
                Tab::Aim => aim_tab(ui),
                Tab::Loadout => loadout_tab(ui),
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
            let hud_geom = self.hud_geom; let hud_radius = self.hud_radius; let hud_layers = self.hud_layers;
            let hud_cache = self.hud_cache.clone();
            ctx.show_viewport_deferred(viewport_id, builder, move |ctx, _| {
                let painter = ctx.layer_painter(egui::LayerId::background());
                let rect = ctx.screen_rect();
                // Снимок берём заново на каждом кадре: замыкание живёт дольше, чем снимок.
                let Some(snap) = shared.read().unwrap().snapshot.clone() else { return };
                if snap.hidden || snap.updated.elapsed() > Duration::from_secs(3) { return; }
                // Проекция на каждом кадре: позиции из снимка (20 Гц) × свежая матрица камеры (LIVE).
                let matrix = LIVE.read().unwrap().unwrap_or(snap.matrix);
                if hud_geom {
                    let player = LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
                    let level = hud_cache.lock().unwrap().get_or_rebuild();
                    let paint_segs = |segs: Vec<HudSegment>| {
                        for s in segs {
                            painter.line_segment(
                                [
                                    Pos2::new(rect.left() + s.a[0], rect.top() + s.a[1]),
                                    Pos2::new(rect.left() + s.b[0], rect.top() + s.b[1]),
                                ],
                                Stroke::new(s.width, s.color),
                            );
                        }
                    };
                    paint_segs(collect_hud_screen_segments(
                        &level, &matrix, rect.width(), rect.height(), player, hud_radius, &hud_layers,
                    ));
                    if hud_layers.dynamic_obstacles {
                        let dynamics = router::DYNAMIC_OBSTACLES.read().unwrap().clone();
                        if !dynamics.is_empty() {
                            let dyn_level = wf_nav::level_render::LevelGeometry::build(None, None, None, None, &dynamics);
                            paint_segs(collect_hud_screen_segments(
                                &dyn_level, &matrix, rect.width(), rect.height(), player, hud_radius, &hud_layers,
                            ));
                        }
                    }
                }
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

    fn test_perspective_vp() -> [f32; 16] {
        // 90° FOV looking along +Z from origin: clip = [x, y, z, z].
        [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 1.0,
            0.0, 0.0, 0.0, 0.0,
        ]
    }

    #[test]
    fn hud_segments_filter_by_radius_and_layer_toggles_and_stay_non_black() {
        use wf_nav::level_render::{FeatureEdge, LayerKind, LevelGeometry, NavContour};
        let edge = |a, b, layer| FeatureEdge {
            a,
            b,
            layer,
            shape_idx: 0,
            y_min: a[1].min(b[1]),
            y_max: a[1].max(b[1]),
        };
        let level = LevelGeometry {
            edges: vec![
                edge([-1.0, 0.0, 10.0], [1.0, 0.0, 10.0], LayerKind::StaticCollision),
                edge([-1.0, 0.0, 80.0], [1.0, 0.0, 80.0], LayerKind::StaticCollision), // outside 30m radius
                edge([-1.0, 1.0, 12.0], [1.0, 1.0, 12.0], LayerKind::SightGeometry),
                edge([-1.0, 2.0, 14.0], [1.0, 2.0, 14.0], LayerKind::VisualStatic),
                edge([-1.0, -1.0, 15.0], [1.0, -1.0, 15.0], LayerKind::HeightField),
                edge([-1.0, -2.0, 16.0], [1.0, -2.0, 16.0], LayerKind::DynamicObstacle),
            ],
            nav_contours: vec![NavContour {
                a: [-1.0, -0.5, 11.0],
                b: [1.0, -0.5, 11.0],
                y_avg: -0.5,
            }],
            ..Default::default()
        };
        let vp = test_perspective_vp();
        let all = replay::LayerVisibility {
            static_collision: true,
            sight_geometry: true,
            visual_static: true,
            heightfield: true,
            navmesh: true,
            dynamic_obstacles: true,
            clearance_field: false,
            clipping_overlay: false,
        };
        let segs = collect_hud_screen_segments(&level, &vp, 1920.0, 1080.0, [0.0, 0.0, 0.0], 30.0, &all);
        assert_eq!(segs.len(), 6, "5 near edges + 1 nav contour; far 80m edge must be filtered out");
        for s in &segs {
            assert!(s.a[0].is_finite() && s.a[1].is_finite() && s.b[0].is_finite() && s.b[1].is_finite());
            assert!(s.a[0] >= -1e-2 && s.a[0] <= 1920.01 && s.a[1] >= -1e-2 && s.a[1] <= 1080.01);
            assert!(s.b[0] >= -1e-2 && s.b[0] <= 1920.01 && s.b[1] >= -1e-2 && s.b[1] <= 1080.01);
            assert_ne!(s.color, Color32::BLACK, "LWA_COLORKEY requires strictly non-black line colors");
            assert!(s.width > 0.0);
        }

        // Disabling each layer independently removes exactly its segment.
        let mut only_nav = replay::LayerVisibility {
            static_collision: false,
            sight_geometry: false,
            visual_static: false,
            heightfield: false,
            navmesh: true,
            dynamic_obstacles: false,
            clearance_field: false,
            clipping_overlay: false,
        };
        assert_eq!(collect_hud_screen_segments(&level, &vp, 1920.0, 1080.0, [0.0; 3], 30.0, &only_nav).len(), 1);
        only_nav.navmesh = false;
        assert!(collect_hud_screen_segments(&level, &vp, 1920.0, 1080.0, [0.0; 3], 30.0, &only_nav).is_empty());
    }

    #[test]
    fn hud_segments_clip_frustum_and_cap_nearest_segments() {
        use wf_nav::level_render::{FeatureEdge, LayerKind, LevelGeometry};
        let vp = test_perspective_vp();
        let vis = replay::LayerVisibility::default();
        let level = LevelGeometry {
            edges: vec![
                // Completely behind camera -> culled.
                FeatureEdge { a: [0.0, 0.0, -10.0], b: [1.0, 0.0, -2.0], layer: LayerKind::StaticCollision, shape_idx: 0, y_min: 0.0, y_max: 0.0 },
                // Crosses near plane -> clipped to finite in-bounds screen segment.
                FeatureEdge { a: [0.0, 0.0, -5.0], b: [2.0, 1.0, 10.0], layer: LayerKind::StaticCollision, shape_idx: 0, y_min: 0.0, y_max: 1.0 },
            ],
            ..Default::default()
        };
        let segs = collect_hud_screen_segments(&level, &vp, 1280.0, 720.0, [0.0; 3], 50.0, &vis);
        assert_eq!(segs.len(), 1, "behind-camera edge culled, near-plane crossing edge clipped");
        assert!(segs[0].a[0].is_finite() && segs[0].b[0].is_finite());

        // Cap test: more than HUD_MAX_SEGMENTS visible edges are capped cleanly.
        let mut dense = LevelGeometry::default();
        for i in 0..(HUD_MAX_SEGMENTS + 300) {
            let z = 5.0 + (i % 20) as f32;
            dense.edges.push(FeatureEdge {
                a: [-0.5, 0.0, z],
                b: [0.5, 0.0, z],
                layer: LayerKind::StaticCollision,
                shape_idx: 0,
                y_min: 0.0,
                y_max: 0.0,
            });
        }
        let capped = collect_hud_screen_segments(&dense, &vp, 1280.0, 720.0, [0.0; 3], 50.0, &vis);
        assert_eq!(capped.len(), HUD_MAX_SEGMENTS);
    }
}

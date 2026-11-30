//! Standalone `warframe-tas.exe`: clean-sheet 3D TAS movement & mid-flight combat binary.
//! Reuses read-only readers (`reader.rs`, `vitals.rs`, `geometry.rs`, `names.rs`, `presets.rs`,
//! `scenarios/`, `scene.rs`, `replay.rs`, `cache.rs`, `nav.rs`) with zero legacy `walk_core` /
//! `walk` / `router` / `aim` / `combat_core` dependencies.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, Pos2, Stroke, Vec2};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use wf_tas_core::{FireMode, MoveMode, MovementProfile};

#[allow(dead_code)]
#[path = "../names.rs"]
mod names;
#[allow(dead_code)]
#[path = "../reader.rs"]
mod reader;
#[cfg(test)]
#[allow(dead_code)]
#[path = "../route.rs"]
mod route;
#[allow(dead_code)]
#[path = "../nav.rs"]
mod nav;
#[allow(dead_code)]
#[path = "../geometry.rs"]
mod geometry;
#[allow(dead_code)]
#[path = "../presets.rs"]
mod presets;
#[allow(dead_code)]
#[path = "../scenarios/mod.rs"]
mod scenarios;
#[allow(dead_code)]
#[path = "../dev_proto.rs"]
mod dev_proto;
#[allow(dead_code)]
#[path = "../replay.rs"]
mod replay;
#[allow(dead_code)]
#[path = "../scene.rs"]
mod scene;
#[allow(dead_code)]
#[path = "../cache.rs"]
mod cache;
#[allow(dead_code)]
#[path = "../vitals.rs"]
mod vitals;
#[path = "../tas/mod.rs"]
mod tas;

// Thin `router` & `aim` shims required by `reader.rs` (shared world statics only).
pub use tas::world::aim_shim as aim;
pub use tas::world::router_shim as router;

const WINDOW_TITLE: &str = "Warframe TAS — объекты";

#[link(name = "winmm")]
extern "system" {
    fn timeBeginPeriod(ms: u32) -> u32;
}
#[link(name = "gdi32")]
extern "system" {
    fn D3DKMTSetProcessSchedulingPriorityClass(process: isize, class: i32) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> isize;
}
#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(key: i32) -> i16;
    fn SetProcessDpiAwarenessContext(value: isize) -> i32;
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

fn spawn_hotkeys() {
    std::thread::spawn(|| {
        let title: Vec<u16> = WINDOW_TITLE.encode_utf16().chain(Some(0)).collect();
        let (mut f8_prev, mut end_prev) = (false, false);
        loop {
            std::thread::sleep(Duration::from_millis(30));
            let f8 = unsafe { GetAsyncKeyState(0x77) } < 0;
            let end = unsafe { GetAsyncKeyState(0x23) } < 0;
            let (f8_press, end_press) = (f8 && !f8_prev, end && !end_prev);
            f8_prev = f8;
            end_prev = end;
            if !f8_press && !end_press {
                continue;
            }
            unsafe {
                let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
                let mut pid = 0;
                if hwnd == 0 || GetWindowThreadProcessId(hwnd, &mut pid) == 0 || pid != std::process::id() {
                    continue;
                }
                if end_press {
                    PostMessageW(hwnd, 0x0010, 0, 0); // WM_CLOSE
                } else {
                    ShowWindow(hwnd, if IsIconic(hwnd) != 0 { 9 } else { 6 });
                }
            }
        }
    });
}

fn configure_overlay_window() -> bool {
    let title: Vec<u16> = format!("Warframe TAS overlay {}", std::process::id())
        .encode_utf16()
        .chain(Some(0))
        .collect();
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
        const SWP_FLAGS: u32 = 0x0001 | 0x0002 | 0x0004 | 0x0010 | 0x0020;
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if (style & REQUIRED) != REQUIRED {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | REQUIRED);
            SetWindowPos(hwnd, 0, 0, 0, 0, 0, SWP_FLAGS);
            if SetLayeredWindowAttributes(hwnd, 0, 0, 1) == 0 {
                return false;
            }
        }
        IsWindowVisible(hwnd) == 0
    }
}

// ── Shared root types expected by `reader.rs` & `scenarios/` ─────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rarity {
    Common,
    Uncommon,
    Rare,
    Unknown,
}

impl Rarity {
    fn name(self) -> &'static str {
        match self {
            Self::Common => "common",
            Self::Uncommon => "uncommon",
            Self::Rare => "rare",
            Self::Unknown => "unknown",
        }
    }
    fn index(self) -> usize {
        match self {
            Self::Common => 0,
            Self::Uncommon => 1,
            Self::Rare => 2,
            Self::Unknown => 3,
        }
    }
}

pub fn rarity(name: &str) -> Rarity {
    if name.contains("Uncommon") {
        Rarity::Uncommon
    } else if name.contains("Rare") {
        Rarity::Rare
    } else if name.contains("Common") || name == "NewLokaDogTagPickup" {
        Rarity::Common
    } else {
        Rarity::Unknown
    }
}

#[derive(Clone)]
pub struct Name {
    pub name_ru: String,
    pub kind: String,
}

#[derive(Clone)]
pub struct Object {
    pub pos: [f32; 3],
    pub kind: String,
    pub hierarchy: Vec<String>,
    pub categories: Vec<String>,
    pub projected: Option<[f32; 2]>,
    pub distance: f32,
    pub rarity: Rarity,
    pub head: Option<[f32; 3]>,
    pub service: bool,
}

#[derive(Clone)]
pub struct Snapshot {
    pub pid: u32,
    pub rect: [i32; 4],
    pub objects: Arc<Vec<Object>>,
    pub catalog: Arc<Vec<Object>>,
    pub names: Arc<HashMap<String, Name>>,
    pub partial: bool,
    pub hidden: bool,
    pub updated: Instant,
    #[allow(dead_code)]
    pub frame_captured: Instant,
    pub in_operator: bool,
    #[allow(dead_code)]
    pub camera: u64,
    #[allow(dead_code)]
    pub avatar: u64,
    pub matrix: [f32; 16],
    pub player: [f32; 3],
}

pub static LIVE: RwLock<Option<[f32; 16]>> = RwLock::new(None);
pub static LIVE_PLAYER: RwLock<Option<[f32; 3]>> = RwLock::new(None);
pub static LIVE_VITALS: RwLock<vitals::PlayerVitals> = RwLock::new(vitals::PlayerVitals {
    hp: None,
    base_max_hp: None,
    shield: None,
    energy: None,
    dead: None,
});
pub static LIVE_WEAPON: RwLock<vitals::WeaponState> = RwLock::new(vitals::WeaponState {
    active_slot: vitals::WeaponSlot::Primary,
    clip_size: None,
    ammo_in_clip: None,
    reserve_ammo: None,
});

pub struct Shared {
    pub snapshot: Option<Snapshot>,
    pub error: String,
}

pub fn project(m: &[f32; 16], p: &[f32; 3]) -> Option<[f32; 2]> {
    let clip = |k| p[0] * m[k] + p[1] * m[4 + k] + p[2] * m[8 + k] + m[12 + k];
    let w = clip(3);
    if !w.is_finite() || w <= 0.01 {
        return None;
    }
    let x = clip(0) / w;
    let y = clip(1) / w;
    if !x.is_finite() || !y.is_finite() || x.abs() > 0.98 || y.abs() > 0.98 {
        None
    } else {
        Some([(1.0 + x) / 2.0, (1.0 - y) / 2.0])
    }
}

fn label(name: &str, names: &HashMap<String, Name>) -> String {
    match names.get(name) {
        Some(info) => format!("{}{}", if info.kind == "description" { "" } else { "≈ " }, info.name_ru),
        None => format!("≈ {name}"),
    }
}

pub fn is_selected(
    object: &Object,
    exact: &HashSet<String>,
    hierarchy: &HashSet<String>,
    categories: &HashSet<String>,
    rarities: &[bool; 4],
) -> bool {
    rarities[object.rarity.index()]
        && (exact.contains(&object.kind)
            || object.hierarchy.iter().any(|h| hierarchy.contains(h))
            || object.categories.iter().any(|c| categories.contains(c)))
}

// ── Lua HUD object drawing ───────────────────────────────────────────────────────────────────────

struct LuaObj {
    label: String,
    kind: String,
    x: f32,
    y: f32,
    dist: f32,
    rarity: &'static str,
}

enum Cmd {
    Circle(Pos2, f32, Color32),
    Text(Pos2, String, Color32),
}

impl Cmd {
    fn draw(&self, p: &egui::Painter) {
        match self {
            Cmd::Circle(pos, r, c) => {
                p.circle_stroke(*pos, *r, Stroke::new(2.0_f32, *c));
            }
            Cmd::Text(pos, s, c) => {
                let f = egui::FontId::proportional(14.0);
                p.text(*pos + Vec2::new(1.0, 1.0), egui::Align2::CENTER_BOTTOM, s, f.clone(), Color32::from_rgb(1, 1, 1));
                p.text(*pos, egui::Align2::CENTER_BOTTOM, s, f, *c);
            }
        }
    }
}

fn run_lua(objs: &[LuaObj]) -> Result<Vec<Cmd>, String> {
    use mlua::{Lua, Table};
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("overlay.lua")));
    let src = exe_dir
        .and_then(|p| std::fs::read_to_string(p).ok())
        .or_else(|| std::fs::read_to_string("overlay.lua").ok())
        .unwrap_or_else(|| include_str!("../../overlay.lua").to_owned());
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
            for (k, v) in [("label", o.label.as_str()), ("kind", o.kind.as_str()), ("rarity", o.rarity)] {
                t.set(k, v).map_err(|e| e.to_string())?;
            }
            for (k, v) in [("x", o.x), ("y", o.y), ("dist", o.dist)] {
                t.set(k, v).map_err(|e| e.to_string())?;
            }
            list.set(i + 1, t).map_err(|e| e.to_string())?;
        }
        let f: mlua::Function = lua.globals().get("on_frame").map_err(|e| e.to_string())?;
        let out: Table = f.call(list).map_err(|e| e.to_string())?;
        let color = |t: &Table| {
            let c: u32 = t.get("color").unwrap_or(0xFFFFFF);
            Color32::from_rgb(((c >> 16) as u8).max(1), (c >> 8) as u8, c as u8)
        };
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

// ── 3D HUD level geometry & MPC trajectory spline ────────────────────────────────────────────────

const HUD_MAX_SEGMENTS: usize = 12_000;

#[derive(Clone, Copy)]
struct HudSegment {
    a: [f32; 2],
    b: [f32; 2],
    color: Color32,
    width: f32,
}

fn hud_layer_style(layer: wf_nav::level_render::LayerKind) -> (Color32, f32) {
    use wf_nav::level_render::LayerKind;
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

fn mode_spline_color(mode: MoveMode) -> Color32 {
    match mode {
        MoveMode::ParkourGround => Color32::from_rgb(80, 235, 130),
        MoveMode::ParkourAir => Color32::from_rgb(70, 200, 255),
        MoveMode::WallLatch => Color32::from_rgb(255, 210, 70),
        MoveMode::OperatorSling => Color32::from_rgb(195, 110, 255),
        MoveMode::Flight3D => Color32::from_rgb(255, 135, 60),
        MoveMode::SpeedSprint => Color32::from_rgb(95, 255, 220),
    }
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
    let dist_sq = |p: [f32; 3], q: [f32; 3]| (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2);
    let mut ranked: Vec<(f32, HudSegment)> = Vec::new();

    let mut push_seg = |a: [f32; 3], b: [f32; 3], layer: wf_nav::level_render::LayerKind| {
        let mid = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1]), 0.5 * (a[2] + b[2])];
        let d2 = dist_sq(mid, player).min(dist_sq(a, player)).min(dist_sq(b, player));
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
        if vis.is_visible(e.layer) {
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

// ── GUI Application ──────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Objects,
    Route,
    AutoRun,
    Aim,
    Loadout,
}

struct TasApp {
    shared: Arc<RwLock<Shared>>,
    exact: HashSet<String>,
    hierarchy: HashSet<String>,
    categories: HashSet<String>,
    rarity: [bool; 4],
    query: String,
    hierarchy_mode: bool,
    hide_service: bool,
    tab: Tab,
    presets: Vec<presets::Preset>,
    preset_name: String,
    preset_status: String,
    hud_geom: bool,
    hud_radius: f32,
    hud_layers: replay::LayerVisibility,
    hud_trajectory: bool,
    hud_cache: Arc<std::sync::Mutex<HudLevelCache>>,
}

impl TasApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        if let Ok(font) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
            let mut fonts = FontDefinitions::default();
            fonts.font_data.insert("segoe".into(), Arc::new(FontData::from_owned(font)));
            fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "segoe".into());
            cc.egui_ctx.set_fonts(fonts);
        }
        let shared = Arc::new(RwLock::new(Shared {
            snapshot: None,
            error: "Подключение…".into(),
        }));
        let pid = std::env::args()
            .skip_while(|a| a != "--pid")
            .nth(1)
            .and_then(|v| v.parse().ok());
        reader::start(shared.clone(), pid);
        tas::engine::start(shared.clone());
        tas::dev_api::start(shared.clone());

        let hierarchy: HashSet<String> = ["SyndicateObjectPickup".to_owned()].into();
        Self {
            shared,
            exact: HashSet::new(),
            hierarchy,
            categories: HashSet::new(),
            rarity: [true; 4],
            query: String::new(),
            hierarchy_mode: true,
            hide_service: true,
            tab: Tab::AutoRun,
            presets: presets::load(),
            preset_name: String::new(),
            preset_status: String::new(),
            hud_geom: false,
            hud_radius: 50.0,
            hud_layers: replay::LayerVisibility::default(),
            hud_trajectory: true,
            hud_cache: Arc::new(std::sync::Mutex::new(HudLevelCache::default())),
        }
    }

    fn objects_tab(&mut self, ui: &mut egui::Ui, snapshot: Option<&Snapshot>) {
        ui.label("≈ — приблизительное название. Выбранные объекты рисуются метками и могут служить целью.");
        ui.horizontal(|ui| {
            if ui.checkbox(&mut self.hud_geom, "3D геометрия уровня (HUD)").changed() {
                router::LIVE_HUD_GEOM_ENABLED.store(self.hud_geom, std::sync::atomic::Ordering::Relaxed);
            }
            ui.checkbox(&mut self.hud_trajectory, "3D сплайн MPC / выстрел (HUD)");
        });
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
            for (id, title) in [
                ("caches", "Тайники"),
                ("containers", "Контейнеры"),
                ("safes", "Сейфы"),
                ("scan", "Сканирование"),
                ("syndicate", "Жетоны"),
                ("pickups", "Предметы"),
                ("interaction", "Терминалы"),
                ("enemies", "Враги"),
            ] {
                let count = snapshot.map_or(0, |s| {
                    s.catalog
                        .iter()
                        .filter(|o| self.rarity[o.rarity.index()] && o.categories.iter().any(|c| c == id))
                        .count()
                });
                let mut enabled = self.categories.contains(id);
                if ui.checkbox(&mut enabled, format!("{title} ({count})")).changed() {
                    if enabled {
                        self.categories.insert(id.to_owned());
                    } else {
                        self.categories.remove(id);
                    }
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Редкость:");
            for (i, name) in ["Обычная", "Необычная", "Редкая", "Неизвестна"].iter().enumerate() {
                ui.checkbox(&mut self.rarity[i], *name);
            }
        });
        ui.horizontal(|ui| {
            ui.label("Поиск:");
            ui.text_edit_singleline(&mut self.query);
        });
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut self.hierarchy_mode, true, "Иерархия");
            ui.radio_value(&mut self.hierarchy_mode, false, "Точный тип");
            let service_count = snapshot.map_or(0, |s| {
                s.catalog.iter().filter(|o| self.rarity[o.rarity.index()] && o.service).count()
            });
            ui.checkbox(&mut self.hide_service, format!("Скрыть служебные ({service_count})"));
            if ui.button("Убрать все выделенные").clicked() {
                self.exact.clear();
                self.hierarchy.clear();
                self.categories.clear();
            }
        });
        let Some(snap) = snapshot else { return };
        let mut counts = HashMap::<String, (usize, f32)>::new();
        const BASES: &[&str] = &[
            "PickUp",
            "LotusPickUp",
            "WeaponPickUp",
            "SyndicateObjectPickup",
            "BaseDogTagPickup",
            "BaseDogTagPickupScript",
            "BaseMediumLootCrate",
        ];
        for object in snap.catalog.iter() {
            if !self.rarity[object.rarity.index()] || (self.hide_service && object.service) {
                continue;
            }
            let mut add = |name: &String| {
                let e = counts.entry(name.clone()).or_insert((0, f32::INFINITY));
                e.0 += 1;
                e.1 = e.1.min(object.distance);
            };
            if self.hierarchy_mode {
                let names: HashSet<_> = object
                    .hierarchy
                    .iter()
                    .filter(|n| **n == object.kind || BASES.contains(&n.as_str()))
                    .collect();
                for name in names {
                    add(name);
                }
            } else {
                add(&object.kind);
            }
        }
        let chosen = if self.hierarchy_mode { &mut self.hierarchy } else { &mut self.exact };
        for name in chosen.iter() {
            counts.entry(name.clone()).or_insert((0, f32::INFINITY));
        }
        let mut counts: Vec<_> = counts.into_iter().collect();
        counts.sort_by(|a, b| a.1 .1.total_cmp(&b.1 .1).then_with(|| a.0.cmp(&b.0)));
        let needle = self.query.to_lowercase();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (name, (count, near)) in counts {
                let title = label(&name, &snap.names);
                if !format!("{title} {name}").to_lowercase().contains(&needle) {
                    continue;
                }
                let mut selected = chosen.contains(&name);
                let near = if near.is_finite() { format!(" · {near:.0} м") } else { String::new() };
                if ui.checkbox(&mut selected, format!("{title} · {name} ({count}){near}")).changed() {
                    if selected {
                        chosen.insert(name);
                    } else {
                        chosen.remove(&name);
                    }
                }
            }
        });
    }

    fn presets_row(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Пресет:");
            let mut load = None;
            egui::ComboBox::from_id_salt("preset")
                .selected_text(if self.presets.is_empty() { "нет сохранённых" } else { "загрузить…" })
                .show_ui(ui, |ui| {
                    for (i, p) in self.presets.iter().enumerate() {
                        if ui.selectable_label(false, &p.name).clicked() {
                            load = Some(i);
                        }
                    }
                });
            if let Some(i) = load {
                let p = self.presets[i].clone();
                (self.exact, self.hierarchy, self.categories, self.rarity, self.hierarchy_mode) =
                    (p.exact, p.hierarchy, p.categories, p.rarity, p.hierarchy_mode);
                self.preset_status = format!("загружен «{}»", p.name);
                self.preset_name = p.name;
            }
            ui.add(egui::TextEdit::singleline(&mut self.preset_name).hint_text("имя").desired_width(120.0));
            let name = presets::clean_name(&self.preset_name);
            let exists = self.presets.iter().position(|p| p.name == name);
            let mut changed = false;
            if ui
                .add_enabled(!name.is_empty(), egui::Button::new(if exists.is_some() { "Перезаписать" } else { "Сохранить" }))
                .clicked()
            {
                let p = presets::Preset {
                    name: name.clone(),
                    hierarchy_mode: self.hierarchy_mode,
                    rarity: self.rarity,
                    exact: self.exact.clone(),
                    hierarchy: self.hierarchy.clone(),
                    categories: self.categories.clone(),
                };
                match exists {
                    Some(i) => self.presets[i] = p,
                    None => self.presets.push(p),
                }
                self.preset_status = format!("сохранён «{name}»");
                changed = true;
            }
            if ui.add_enabled(exists.is_some(), egui::Button::new("Удалить")).clicked() {
                self.presets.remove(exists.unwrap());
                self.preset_status = format!("удалён «{name}»");
                changed = true;
            }
            if changed {
                if let Err(e) = presets::save(&self.presets) {
                    self.preset_status = format!("ошибка: {e}");
                }
            }
            if !self.preset_status.is_empty() {
                ui.weak(&self.preset_status);
            }
        });
    }

    fn route_tab(&mut self, ui: &mut egui::Ui) {
        ui.label("Двухуровневый 3D-планировщик: HpaGraph + локальное 3D AirField + Kinodynamic MPC.");
        let mut mode = *scenarios::MODE.lock().unwrap();
        ui.horizontal(|ui| {
            ui.label("Сценарий миссии:");
            egui::ComboBox::from_id_salt("tas_scenario_mode")
                .selected_text(mode.title())
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut mode, scenarios::Mode::Auto, "Авто");
                    ui.selectable_value(&mut mode, scenarios::Mode::Manual(scenarios::ScenarioId::Capture), "Захват");
                    ui.selectable_value(&mut mode, scenarios::Mode::Manual(scenarios::ScenarioId::Exterminate), "Зачистка");
                    ui.selectable_value(&mut mode, scenarios::Mode::Off, "Выкл");
                });
        });
        *scenarios::MODE.lock().unwrap() = mode;

        let st = scenarios::STATUS.lock().unwrap().clone();
        if let Some(active) = st.active {
            ui.weak(format!("Активный сценарий: {} ({})", active.title(), st.phase));
        }

        let tel = tas::engine::TELEMETRY.read().unwrap().clone();
        ui.separator();
        ui.label(format!(
            "Цель: {} · дистанция {:.1} м · тайл {}",
            if tel.goal.is_some() { "активна" } else { "нет" },
            tel.stop_dist,
            if tel.tile_id.is_empty() { "—" } else { &tel.tile_id[..tel.tile_id.len().min(10)] }
        ));
        let nav_tris = router::NAV.read().unwrap().as_ref().map_or(0, |n| n.triangles());
        let coll_n = router::COLLISION.read().unwrap().as_ref().map_or(0, |g| g.shapes());
        ui.weak(format!("NavMesh: {nav_tris} тр. · PhysX Collision: {coll_n} форм"));
        ui.checkbox(&mut self.hud_trajectory, "Рисовать 3D траекторию MPC на HUD");
    }

    fn autorun_tab(&mut self, ui: &mut egui::Ui) {
        let mut turn_off = false;
        {
            let mut cfg = tas::engine::CONFIG.lock().unwrap();
            ui.horizontal(|ui| {
                let btn_label = if cfg.on { "■ Стоп TAS" } else { "▶ Старт TAS" };
                if ui.button(btn_label).clicked() {
                    cfg.on = !cfg.on;
                    if !cfg.on {
                        turn_off = true;
                    }
                }
                hotkey(ui, "tas_walk_key", &mut cfg.hotkey);
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Профиль движения:");
                egui::ComboBox::from_id_salt("tas_profile")
                    .selected_text(tas::engine::profile_label(cfg.profile))
                    .show_ui(ui, |ui| {
                        for p in tas::engine::ALL_PROFILES {
                            ui.selectable_value(&mut cfg.profile, p, tas::engine::profile_label(p));
                        }
                    });
            });
            match cfg.profile {
                MovementProfile::TitaniaFlight => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Razorwing [4]:");
                        ui.add(egui::DragValue::new(&mut cfg.abilities.titania_energy_min).range(10.0..=150.0).prefix("min E ").suffix(""));
                        ui.add(egui::DragValue::new(&mut cfg.abilities.titania_capsule_radius).range(0.18..=0.40).speed(0.01).prefix("R ").suffix(" м"));
                    });
                }
                MovementProfile::WukongCloud => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Cloud Walker [2]:");
                        ui.add(egui::DragValue::new(&mut cfg.abilities.cloud_duration_s).range(0.8..=8.0).speed(0.1).suffix(" с"));
                        ui.add(egui::DragValue::new(&mut cfg.abilities.cloud_energy_cost).range(5.0..=75.0).prefix("E "));
                    });
                }
                MovementProfile::VoltSpeed => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Speed [2]:");
                        ui.add(egui::DragValue::new(&mut cfg.abilities.speed_duration_s).range(3.0..=35.0).speed(0.5).suffix(" с"));
                        ui.add(egui::DragValue::new(&mut cfg.abilities.speed_multiplier).range(1.10..=2.80).speed(0.05).suffix("×"));
                        ui.add(egui::DragValue::new(&mut cfg.abilities.speed_energy_cost).range(5.0..=75.0).prefix("E "));
                    });
                }
                MovementProfile::GaussRush => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Mach Rush [1]:");
                        ui.checkbox(&mut cfg.abilities.gauss_hold_rush, "удерживать");
                        ui.add(egui::DragValue::new(&mut cfg.abilities.gauss_rush_speed).range(16.0..=42.0).speed(0.5).suffix(" м/с"));
                        ui.add(egui::DragValue::new(&mut cfg.abilities.gauss_energy_cost).range(5.0..=50.0).prefix("E "));
                    });
                }
                MovementProfile::NovaPortal => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Wormhole [3]:");
                        ui.add(egui::DragValue::new(&mut cfg.abilities.wormhole_range_m).range(15.0..=120.0).speed(1.0).suffix(" м"));
                        ui.add(egui::DragValue::new(&mut cfg.abilities.wormhole_energy_cost).range(15.0..=100.0).prefix("E "));
                        ui.add(egui::DragValue::new(&mut cfg.abilities.wormhole_min_gain_s).range(0.20..=3.0).speed(0.05).prefix("Δt ").suffix(" с"));
                    });
                }
                _ => {}
            }
            ui.checkbox(&mut cfg.record_replay, "Записывать WFS2 Run Replay (wf-replay)");
            ui.checkbox(&mut cfg.use_shortcut_cache, "Использовать потайловый кэш срезок (RRT*)");
        }
        if turn_off {
            tas::engine::release_all();
        }

        ui.separator();
        ui.strong("Телеметрия TAS (live)");
        let tel = tas::engine::TELEMETRY.read().unwrap().clone();
        egui::Grid::new("tas_telemetry_grid").num_columns(2).spacing([14.0, 4.0]).show(ui, |ui| {
            ui.label("MoveMode / Action:");
            ui.monospace(format!("{:?} · {}", tel.mode, if tel.action_name.is_empty() { "—" } else { &tel.action_name }));
            ui.end_row();

            ui.label("MPC / ветви:");
            ui.monospace(format!("{:.2} мс · {} ветвей · clr {:.2} м", tel.mpc_ms, tel.eval_branches, tel.min_clearance));
            ui.end_row();

            ui.label("speed_scale:");
            ui.monospace(format!("{:.2}×", tel.speed_scale));
            ui.end_row();

            ui.label("px_per_rad / frame_dt:");
            ui.monospace(format!("({:.0}, {:.0}) · {:.1} мс", tel.px_per_rad_x, tel.px_per_rad_y, tel.frame_dt_ms));
            ui.end_row();

            ui.label("Camera Owner:");
            ui.monospace(format!("{:?}", tel.camera_owner));
            ui.end_row();

            ui.label("Скорость (cur / avg / max):");
            ui.monospace(format!("{:.1} / {:.1} / {:.1} м/с (g={})", tel.cur_speed, tel.avg_speed, tel.max_speed, tel.grounded as u8));
            ui.end_row();

            ui.label("Счётчики:");
            let c = tel.counters;
            ui.monospace(format!("BJ={} DJ={} AirRoll={} Roll={} Sling={}", c.bullet_jumps, c.double_jumps, c.air_rolls, c.ground_rolls, c.void_slings));
            ui.end_row();
        });

        if !tel.status.is_empty() {
            ui.weak(format!("Статус: {}", tel.status));
        }
        if let Some(ref p) = tel.last_replay_path {
            ui.weak(format!("Последний WFS2: {p}"));
        }
        ui.weak(format!("HTTP API (wf-dev): 127.0.0.1:{}", tas::dev_api::configured_port()));
    }

    fn aim_tab(&mut self, ui: &mut egui::Ui) {
        let mut cfg = tas::engine::CONFIG.lock().unwrap();
        ui.checkbox(&mut cfg.combat_on, "TAS-бой в полёте (Free-Frame 1-кадровые снапы)");
        ui.checkbox(&mut cfg.autofire, "Автострельба (ЛКМ / ближний бой [E] / решётки)");
        ui.label("Стрельба выполняется только в Free Frames с подтверждением по матрице LIVE (< 2°), без торможения паркура.");
        let shapes = router::GEOM.read().unwrap().as_ref().map(|g| g.shapes());
        ui.weak(match shapes {
            Some(n) => format!("Sight Geometry: {n} форм"),
            None => "Sight Geometry: ожидание PhysX…".to_owned(),
        });
    }

    fn loadout_tab(&mut self, ui: &mut egui::Ui) {
        ui.label("Политика снаряжения для TAS-боя (TasCombat).");
        let weapon = *LIVE_WEAPON.read().unwrap();
        let slot_name = match weapon.active_slot {
            vitals::WeaponSlot::Primary => "Основное",
            vitals::WeaponSlot::Secondary => "Вторичное",
            vitals::WeaponSlot::Melee => "Ближний бой",
            vitals::WeaponSlot::Unknown(_) => "Неизвестно",
        };
        ui.weak(format!(
            "В руках: {slot_name} · патроны {:?}/{:?} (запас {:?})",
            weapon.ammo_in_clip, weapon.clip_size, weapon.reserve_ammo
        ));
        ui.separator();

        let fire_label = |m: FireMode| match m {
            FireMode::Auto => "Авто",
            FireMode::Semi => "Полуавто",
            FireMode::Burst => "Отсечка",
            FireMode::Charge => "Зарядное",
        };
        let all_modes = [FireMode::Auto, FireMode::Semi, FireMode::Burst, FireMode::Charge];

        let mut cfg = tas::engine::CONFIG.lock().unwrap();
        ui.horizontal(|ui| {
            ui.checkbox(&mut cfg.loadout.allow_primary, "Основное");
            ui.add_enabled_ui(cfg.loadout.allow_primary, |ui| {
                egui::ComboBox::from_id_salt("tas_pri_mode")
                    .selected_text(fire_label(cfg.loadout.primary.fire_mode))
                    .show_ui(ui, |ui| {
                        for m in all_modes {
                            ui.selectable_value(&mut cfg.loadout.primary.fire_mode, m, fire_label(m));
                        }
                    });
                ui.add(egui::DragValue::new(&mut cfg.loadout.primary.range_m).range(5.0..=120.0).suffix(" м"));
            });
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut cfg.loadout.allow_secondary, "Вторичное");
            ui.add_enabled_ui(cfg.loadout.allow_secondary, |ui| {
                egui::ComboBox::from_id_salt("tas_sec_mode")
                    .selected_text(fire_label(cfg.loadout.secondary.fire_mode))
                    .show_ui(ui, |ui| {
                        for m in all_modes {
                            ui.selectable_value(&mut cfg.loadout.secondary.fire_mode, m, fire_label(m));
                        }
                    });
                ui.add(egui::DragValue::new(&mut cfg.loadout.secondary.range_m).range(5.0..=100.0).suffix(" м"));
            });
        });
        ui.checkbox(&mut cfg.loadout.allow_melee, "Ближний бой [E]");
    }
}

fn hotkey(ui: &mut egui::Ui, id: &str, key: &mut u32) {
    let (ctx, id) = (ui.ctx().clone(), egui::Id::new(id));
    if ctx.memory(|m| m.data.get_temp::<bool>(id).unwrap_or(false)) {
        ctx.request_repaint();
        if let Some(k) = aim::pressed_key() {
            *key = if k == 0x1B { 0 } else { k };
            ctx.memory_mut(|m| m.data.insert_temp(id, false));
        }
        let _ = ui.button("нажми клавишу…");
    } else if ui.button(format!("Хоткей: {}", aim::key_name(*key))).clicked() {
        ctx.memory_mut(|m| m.data.insert_temp(id, true));
    }
}

impl eframe::App for TasApp {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        tas::engine::release_all();
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let (snapshot, error) = {
            let s = self.shared.read().unwrap();
            (s.snapshot.clone(), s.error.clone())
        };
        router::LIVE_HUD_GEOM_ENABLED.store(self.hud_geom, std::sync::atomic::Ordering::Relaxed);
        if !self.hud_geom {
            if let Ok(mut cache) = self.hud_cache.lock() {
                cache.clear();
            }
        }
        *router::SELECTION.lock().unwrap() = Some(router::Selection {
            exact: self.exact.clone(),
            hierarchy: self.hierarchy.clone(),
            categories: self.categories.clone(),
            rarity: self.rarity,
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("Warframe TAS");
            ui.label("F8 — панель, End — выход.");
            match &snapshot {
                Some(s) => ui.label(format!(
                    "PID {} · объектов {}{}",
                    s.pid,
                    s.objects.len(),
                    if s.partial { " · неполный снимок" } else { "" }
                )),
                None => ui.label(format!("Ожидание: {error}")),
            };
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.tab, Tab::Objects, "Объекты");
                ui.selectable_value(&mut self.tab, Tab::Route, "Маршрут");
                ui.selectable_value(&mut self.tab, Tab::AutoRun, "Автоход");
                ui.selectable_value(&mut self.tab, Tab::Aim, "Прицел");
                ui.selectable_value(&mut self.tab, Tab::Loadout, "Снаряжение");
            });
            ui.separator();
            match self.tab {
                Tab::Objects => self.objects_tab(ui, snapshot.as_ref()),
                Tab::Route => self.route_tab(ui),
                Tab::AutoRun => self.autorun_tab(ui),
                Tab::Aim => self.aim_tab(ui),
                Tab::Loadout => self.loadout_tab(ui),
            }
        });

        // Transparent click-through HUD overlay over the game window.
        if let Some(snap) = snapshot.filter(|s| {
            !s.hidden && s.updated.elapsed() < Duration::from_secs(3) && s.rect[2] > 0 && s.rect[3] > 0
        }) {
            let scale = ctx.pixels_per_point();
            let viewport_id = egui::ViewportId::from_hash_of("tas_overlay");
            let builder = egui::ViewportBuilder::default()
                .with_title(format!("Warframe TAS overlay {}", std::process::id()))
                .with_decorations(false)
                .with_transparent(true)
                .with_always_on_top()
                .with_mouse_passthrough(true)
                .with_taskbar(false)
                .with_active(false)
                .with_visible(false)
                .with_position(Pos2::new(snap.rect[0] as f32 / scale, snap.rect[1] as f32 / scale))
                .with_inner_size(Vec2::new(snap.rect[2] as f32 / scale, snap.rect[3] as f32 / scale));
            let exact = self.exact.clone();
            let hierarchy = self.hierarchy.clone();
            let rarities = self.rarity;
            let categories = self.categories.clone();
            let shared = self.shared.clone();
            let hud_geom = self.hud_geom;
            let hud_radius = self.hud_radius;
            let hud_layers = self.hud_layers;
            let hud_trajectory = self.hud_trajectory;
            let hud_cache = self.hud_cache.clone();

            ctx.show_viewport_deferred(viewport_id, builder, move |ctx, _| {
                let painter = ctx.layer_painter(egui::LayerId::background());
                let rect = ctx.screen_rect();
                let Some(snap) = shared.read().unwrap().snapshot.clone() else { return };
                if snap.hidden || snap.updated.elapsed() > Duration::from_secs(3) {
                    return;
                }
                let matrix = LIVE.read().unwrap().unwrap_or(snap.matrix);
                let player = LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);

                // 1. Optional 3D level geometry layers.
                if hud_geom {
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
                        &level,
                        &matrix,
                        rect.width(),
                        rect.height(),
                        player,
                        hud_radius,
                        &hud_layers,
                    ));
                    if hud_layers.dynamic_obstacles {
                        let dynamics = router::DYNAMIC_OBSTACLES.read().unwrap().clone();
                        if !dynamics.is_empty() {
                            let dyn_level = wf_nav::level_render::LevelGeometry::build(None, None, None, None, &dynamics);
                            paint_segs(collect_hud_screen_segments(
                                &dyn_level,
                                &matrix,
                                rect.width(),
                                rect.height(),
                                player,
                                hud_radius,
                                &hud_layers,
                            ));
                        }
                    }
                }

                // 2. Winning MPC trajectory spline (colored by MoveMode) + red Free-Frame combat snap line.
                if hud_trajectory {
                    let tel = tas::engine::TELEMETRY.read().unwrap().clone();
                    let spline_col = mode_spline_color(tel.mode);
                    for w in tel.trajectory.windows(2) {
                        if let Some((p0, p1)) = wf_nav::level_render::project_clip_segment(&matrix, w[0], w[1]) {
                            painter.line_segment(
                                [
                                    Pos2::new(rect.left() + p0[0] * rect.width(), rect.top() + p0[1] * rect.height()),
                                    Pos2::new(rect.left() + p1[0] * rect.width(), rect.top() + p1[1] * rect.height()),
                                ],
                                Stroke::new(2.8_f32, spline_col),
                            );
                        }
                    }
                    if let Some((eye, tgt)) = tel.combat_snap_line {
                        if let Some((p0, p1)) = wf_nav::level_render::project_clip_segment(&matrix, eye, tgt) {
                            let b = Pos2::new(rect.left() + p1[0] * rect.width(), rect.top() + p1[1] * rect.height());
                            painter.line_segment(
                                [
                                    Pos2::new(rect.left() + p0[0] * rect.width(), rect.top() + p0[1] * rect.height()),
                                    b,
                                ],
                                Stroke::new(2.4_f32, Color32::from_rgb(255, 55, 65)),
                            );
                            painter.circle_stroke(b, 7.0, Stroke::new(2.0_f32, Color32::from_rgb(255, 55, 65)));
                        }
                    }
                }

                // 3. Lua overlay.lua object markers.
                let pts: Vec<LuaObj> = snap
                    .objects
                    .iter()
                    .filter(|o| is_selected(o, &exact, &hierarchy, &categories, &rarities))
                    .filter_map(|o| {
                        project(&matrix, &o.pos).map(|[x, y]| LuaObj {
                            label: label(&o.kind, &snap.names),
                            kind: o.kind.clone(),
                            x: rect.left() + x * rect.width(),
                            y: rect.top() + y * rect.height(),
                            dist: o.distance,
                            rarity: o.rarity.name(),
                        })
                    })
                    .collect();
                match run_lua(&pts) {
                    Ok(cmds) => {
                        for c in cmds {
                            c.draw(&painter);
                        }
                    }
                    Err(e) => {
                        painter.text(
                            Pos2::new(10.0, 10.0),
                            egui::Align2::LEFT_TOP,
                            format!("overlay.lua: {e}"),
                            egui::FontId::proportional(14.0),
                            Color32::from_rgb(255, 60, 60),
                        );
                    }
                }
                ctx.request_repaint();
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
    unsafe {
        SetProcessDpiAwarenessContext(-4);
        timeBeginPeriod(1);
        D3DKMTSetProcessSchedulingPriorityClass(GetCurrentProcess(), 5);
    }
    let minimized = std::env::args().any(|a| a == "--minimized");
    let mut vp = egui::ViewportBuilder::default()
        .with_inner_size([620.0, 650.0])
        .with_transparent(true)
        .with_always_on_top();
    if minimized {
        vp = vp.with_active(false);
        std::thread::spawn(|| {
            let title: Vec<u16> = WINDOW_TITLE.encode_utf16().chain(Some(0)).collect();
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
    eframe::run_native(WINDOW_TITLE, options, Box::new(|cc| Ok(Box::new(TasApp::new(cc)))))
}

//! Интерактивная панель 2D-карты (Navigation Mesh + архитектурные рёбра уровня) с едиными слоями,
//! многоэтажным ΔY-кодированием, подсветкой клиппинга и 2D click-to-inspect для `wf-replay` (ADR-0009, ADR-0011).
#![allow(dead_code)]

use crate::geometry::Geometry;
use crate::replay::{
    dynamic_obstacles_fingerprint, nearest_point_on_route, InspectedShape, LayerVisibility,
    ReplaySession, RouteSnapshot, SharedLayers,
};
use crate::scene::SceneDump;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use wf_spatial::level_render::{
    analyze_path_clearance, floor_band, pick_shape_2d_filtered, ClearanceClass, FloorBand,
    LayerKind, LevelGeometry,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorMode2D {
    Elevation,
    Tile,
}

pub struct Map2DState {
    pub follow: bool,
    pub zoom: f32,
    pub pan: [f32; 2],
    pub color_mode: ColorMode2D,
    pub show_view_cone: bool,
    pub show_future_trail: bool,
    /// Опциональный ручной Y-фильтр `(y_min, y_max)` для отсечения этажей; `None` показывает все этажи с ΔY-кодированием.
    pub y_filter: Option<(f32, f32)>,
    /// Видимость архитектурных слоёв уровня и оверлея клиппинга (ADR-0011).
    pub layer_vis: LayerVisibility,
    /// Последняя выбранная кликом форма уровня для отображения в инспекторе.
    pub inspected: Option<InspectedShape>,

    cached_world_key: Option<u64>,
    cached_level: Option<LevelGeometry>,
    cached_collision: Option<Geometry>,
    cached_clearance_samples: Option<Vec<([f32; 3], f32)>>,
    cached_route_key: Option<(u64, u32, u64, usize, u64)>,
    cached_route_clearance: Vec<ClearanceClass>,
    cached_trail_key: Option<(u64, usize, u64)>,
    cached_trail_clearance: Vec<ClearanceClass>,
}

impl Default for Map2DState {
    fn default() -> Self {
        Self {
            follow: true,
            zoom: 8.0,
            pan: [0.0, 0.0],
            color_mode: ColorMode2D::Elevation,
            show_view_cone: true,
            show_future_trail: true,
            y_filter: None,
            layer_vis: LayerVisibility::default(),
            inspected: None,
            cached_world_key: None,
            cached_level: None,
            cached_collision: None,
            cached_clearance_samples: None,
            cached_route_key: None,
            cached_route_clearance: Vec::new(),
            cached_trail_key: None,
            cached_trail_clearance: Vec::new(),
        }
    }
}

impl Map2DState {
    /// Возвращает закэшированную `LevelGeometry`, пересобирая её только при смене `world_key`.
    pub fn ensure_level_geometry(&mut self, world_key: u64, world: &SceneDump) -> &LevelGeometry {
        if self.cached_world_key != Some(world_key) || self.cached_level.is_none() {
            let level = LevelGeometry::build(
                world.collision.as_ref(),
                world.view.as_ref(),
                world.visual.as_ref(),
                Some(&world.nav),
                &world.dynamic_obstacles,
            );
            self.cached_collision = world
                .collision
                .as_ref()
                .map(|snap| Geometry::from_snap_simulation(snap.clone()));
            self.cached_level = Some(level);
            self.cached_world_key = Some(world_key);
            self.cached_clearance_samples = None;
            self.cached_route_key = None;
            self.cached_route_clearance.clear();
            self.cached_trail_key = None;
            self.cached_trail_clearance.clear();
        }
        self.cached_level.as_ref().expect("level geometry just populated")
    }

    pub fn cached_level(&self) -> Option<&LevelGeometry> {
        self.cached_level.as_ref()
    }

    /// Лениво кэширует сэмплы клиренса по центроидам треугольников `nav_tris` для оверлея `Clearance Field`.
    pub fn ensure_clearance_samples(&mut self) -> &[([f32; 3], f32)] {
        if self.cached_clearance_samples.is_none() {
            let mut samples = Vec::new();
            if let Some(level) = &self.cached_level {
                samples.reserve(level.nav_tris.len());
                for tri in &level.nav_tris {
                    let c = [
                        (tri[0][0] + tri[1][0] + tri[2][0]) / 3.0,
                        (tri[0][1] + tri[1][1] + tri[2][1]) / 3.0,
                        (tri[0][2] + tri[1][2] + tri[2][2]) / 3.0,
                    ];
                    let d = self
                        .cached_collision
                        .as_ref()
                        .map_or(2.0, |g| g.point_distance([c[0], c[1] + 0.9, c[2]], 2.0));
                    samples.push((c, d));
                }
            }
            self.cached_clearance_samples = Some(samples);
        }
        self.cached_clearance_samples.as_deref().unwrap_or(&[])
    }

    /// Сбрасывает кэш геометрии, клиренса и выделенную форму (например, при открытии другого прогона).
    pub fn invalidate_cache(&mut self) {
        self.cached_world_key = None;
        self.cached_level = None;
        self.cached_collision = None;
        self.cached_clearance_samples = None;
        self.cached_route_key = None;
        self.cached_route_clearance.clear();
        self.cached_trail_key = None;
        self.cached_trail_clearance.clear();
        self.inspected = None;
    }

    /// Выбирает ближайшую видимую форму уровня в мировых координатах `(wx, wz)` с учётом `y_filter` и `layer_vis`.
    pub fn inspect_at_world(
        &mut self,
        wx: f32,
        wz: f32,
        ref_y: f32,
        tol: f32,
    ) -> Option<InspectedShape> {
        let level = self.cached_level.as_ref()?;
        let vis = self.layer_vis;
        let hit = pick_shape_2d_filtered(level, wx, wz, self.y_filter, tol, |l| vis.is_visible(l))
            .map(|meta| {
                let clearance = self
                    .cached_collision
                    .as_ref()
                    .map(|g| g.point_distance([wx, ref_y + 0.9, wz], 10.0));
                InspectedShape {
                    meta,
                    clearance,
                    world_pos: [wx, ref_y, wz],
                }
            });
        self.inspected = hit;
        hit
    }

    /// Выбирает форму уровня по экранной позиции клика на 2D-карте.
    pub fn inspect_at_screen(
        &mut self,
        view: View2D,
        click_pos: Pos2,
        ref_y: f32,
    ) -> Option<InspectedShape> {
        let [wx, wz] = view.screen_to_world(click_pos);
        let tol = (10.0 / view.zoom.max(1e-3)).clamp(0.4, 3.0);
        self.inspect_at_world(wx, wz, ref_y, tol)
    }

    fn ensure_route_clearance(
        &mut self,
        world_key: u64,
        route: &RouteSnapshot,
        dynamics: &[crate::geometry::DynamicObstacle],
    ) -> &[ClearanceClass] {
        let dyn_fp = dynamic_obstacles_fingerprint(dynamics);
        let key = (world_key, route.version, route.generation, route.pts.len(), dyn_fp);
        if self.cached_route_key != Some(key) {
            self.cached_route_clearance =
                analyze_path_clearance(&route.pts, self.cached_collision.as_ref(), dynamics);
            self.cached_route_key = Some(key);
        }
        &self.cached_route_clearance
    }

    fn ensure_trail_clearance(
        &mut self,
        world_key: u64,
        session: &ReplaySession,
        dynamics: &[crate::geometry::DynamicObstacle],
    ) -> &[ClearanceClass] {
        let dyn_fp = dynamic_obstacles_fingerprint(dynamics);
        let key = (world_key, session.replay.frames.len(), dyn_fp);
        if self.cached_trail_key != Some(key) {
            let pts: Vec<[f32; 3]> = session.replay.frames.iter().map(|f| f.player).collect();
            self.cached_trail_clearance =
                analyze_path_clearance(&pts, self.cached_collision.as_ref(), dynamics);
            self.cached_trail_key = Some(key);
        }
        &self.cached_trail_clearance
    }
}

/// Параметры проекции 2D-карты (центр экрана, мировой пан и масштаб).
#[derive(Clone, Copy, Debug)]
pub struct View2D {
    pub center: Pos2,
    pub pan: [f32; 2],
    pub zoom: f32,
}

impl View2D {
    /// Проецирует мировые координаты `(x, z)` в экранные координаты 2D-карты (+X вправо, +Z вверх).
    #[inline]
    pub fn world_to_screen(self, x: f32, z: f32) -> Pos2 {
        Pos2::new(
            self.center.x + (x - self.pan[0]) * self.zoom,
            self.center.y - (z - self.pan[1]) * self.zoom,
        )
    }

    /// Обратное преобразование из экранных координат 2D-карты в мировые `[x, z]`.
    #[inline]
    pub fn screen_to_world(self, pos: Pos2) -> [f32; 2] {
        let inv = 1.0 / self.zoom.max(1e-6);
        [
            self.pan[0] + (pos.x - self.center.x) * inv,
            self.pan[1] - (pos.y - self.center.y) * inv,
        ]
    }
}

fn apply_click_to_seek(view: View2D, click_pos: Pos2, session: &mut ReplaySession) -> Option<usize> {
    let [wx, wz] = view.screen_to_world(click_pos);
    let max_dist = (18.0 / view.zoom).max(2.5);
    let idx = session.seek_nearest_2d(wx, wz, max_dist)?;
    session.playing = false;
    Some(idx)
}

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t).round().clamp(0.0, 255.0) as u8
}

/// Цвет индикатора отклонения от маршрута (зелёный < 1.5 м, жёлтый 1.5–4 м, красный > 4 м).
pub fn deviation_color(dist_m: f32) -> Color32 {
    if dist_m < 1.5 {
        Color32::from_rgb(72, 220, 138)
    } else if dist_m < 4.0 {
        Color32::from_rgb(248, 192, 68)
    } else {
        Color32::from_rgb(245, 92, 84)
    }
}

/// Проверяет, пересекает ли вертикальный интервал `[y_min, y_max]` ручной `y_filter`.
pub fn passes_y_filter(y_min: f32, y_max: f32, y_filter: Option<(f32, f32)>) -> bool {
    let Some((a, b)) = y_filter else {
        return true;
    };
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    y_max >= lo && y_min <= hi
}

/// Применяет многоэтажное ΔY-кодирование к базовому цвету:
/// - `Current` (`|ΔY| <= 3 м`): исходная яркость и непрозрачность.
/// - `Upper` (`ΔY > 3 м`): тёплый янтарный оттенок с ~45% непрозрачности.
/// - `Lower` (`ΔY < -3 м`): холодный синий оттенок с ~45% непрозрачности.
pub fn floor_band_color(base: Color32, band: FloorBand) -> Color32 {
    match band {
        FloorBand::Current => base,
        FloorBand::Upper => Color32::from_rgba_unmultiplied(
            lerp_u8(base.r(), 245, 0.45),
            lerp_u8(base.g(), 175, 0.45),
            lerp_u8(base.b(), 75, 0.45),
            ((base.a() as f32) * 0.45).round().clamp(0.0, 255.0) as u8,
        ),
        FloorBand::Lower => Color32::from_rgba_unmultiplied(
            lerp_u8(base.r(), 75, 0.45),
            lerp_u8(base.g(), 135, 0.45),
            lerp_u8(base.b(), 225, 0.45),
            ((base.a() as f32) * 0.45).round().clamp(0.0, 255.0) as u8,
        ),
    }
}

/// Цветовая шкала HeightField в стиле `physx_topview.py`: синий -> бирюзовый -> зелёный -> жёлтый -> кремовый.
pub fn heightfield_color(h_norm: f32, band: FloorBand) -> Color32 {
    const STOPS: [(u8, u8, u8); 5] = [
        (32, 74, 158),   // 0.00 blue
        (42, 162, 198),  // 0.25 cyan
        (68, 184, 110),  // 0.50 green
        (226, 206, 86),  // 0.75 yellow
        (246, 238, 208), // 1.00 cream
    ];
    let t = h_norm.clamp(0.0, 1.0) * 4.0;
    let idx = (t.floor() as usize).min(3);
    let u = t - idx as f32;
    let (r0, g0, b0) = STOPS[idx];
    let (r1, g1, b1) = STOPS[idx + 1];
    let base = Color32::from_rgba_unmultiplied(
        lerp_u8(r0, r1, u),
        lerp_u8(g0, g1, u),
        lerp_u8(b0, b1, u),
        155,
    );
    floor_band_color(base, band)
}

/// Цвет подсветки клиренса маршрута/следа (`Clip` < 0.45 м — красный, `Tight` 0.45..0.75 м — янтарный).
pub fn clearance_color(cls: ClearanceClass) -> Option<Color32> {
    match cls {
        ClearanceClass::Clip => Some(Color32::from_rgb(248, 64, 64)),
        ClearanceClass::Tight => Some(Color32::from_rgb(250, 178, 42)),
        ClearanceClass::Clear => None,
    }
}

/// Классифицирует ребро с вертикальным диапазоном `[y_min, y_max]` относительно `ref_y`:
/// любая высокая стена, пересекающая текущий этаж `[ref_y - 3, ref_y + 3]`, относится к `Current`.
pub fn edge_floor_band(y_min: f32, y_max: f32, ref_y: f32) -> FloorBand {
    if y_min <= ref_y + 3.0 && y_max >= ref_y - 3.0 {
        FloorBand::Current
    } else {
        floor_band(0.5 * (y_min + y_max), ref_y)
    }
}

fn layer_edge_visible(layer: LayerKind, vis: &LayerVisibility, shared: &SharedLayers) -> bool {
    vis.is_visible(layer)
        && match layer {
            LayerKind::NavMesh => shared.navmesh,
            LayerKind::DynamicObstacle => shared.dynamic_obstacles,
            _ => true,
        }
}

fn layer_edge_style(layer: LayerKind, band: FloorBand) -> (Color32, f32) {
    let (base, width): (Color32, f32) = match layer {
        LayerKind::StaticCollision => (Color32::from_rgba_unmultiplied(195, 212, 232, 215), 1.15),
        LayerKind::SightGeometry => (Color32::from_rgba_unmultiplied(145, 165, 225, 165), 0.9),
        LayerKind::VisualStatic => (Color32::from_rgba_unmultiplied(115, 135, 162, 145), 0.85),
        LayerKind::DynamicObstacle => (Color32::from_rgba_unmultiplied(255, 120, 70, 230), 1.5),
        LayerKind::HeightField => (Color32::from_rgba_unmultiplied(120, 180, 190, 150), 0.8),
        LayerKind::NavMesh => (Color32::from_rgba_unmultiplied(88, 215, 225, 210), 1.35),
        LayerKind::ClearanceField => (Color32::from_rgba_unmultiplied(120, 220, 140, 150), 0.9),
    };
    let w = if band == FloorBand::Current { width } else { (width * 0.8).max(0.65) };
    (floor_band_color(base, band), w)
}

fn compute_world_key(session: &ReplaySession, world: &SceneDump) -> u64 {
    let mut h = DefaultHasher::new();
    session.replay.meta.id.hash(&mut h);
    session.current_frame().map_or(0, |f| f.world_version).hash(&mut h);
    world.name.hash(&mut h);
    world.ts_ms.hash(&mut h);
    world.dynamic_obstacles.len().hash(&mut h);
    h.finish()
}

fn draw_dashed_line(
    painter: &egui::Painter,
    a: Pos2,
    b: Pos2,
    dash_px: f32,
    gap_px: f32,
    stroke: Stroke,
) {
    let delta = b - a;
    let len = delta.length();
    if len < 1e-3 {
        return;
    }
    let dir = delta / len;
    let step = (dash_px + gap_px).max(1.0);
    let mut t = 0.0_f32;
    while t < len {
        let end = (t + dash_px).min(len);
        painter.line_segment([a + dir * t, a + dir * end], stroke);
        t += step;
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TabooCircle2D {
    pub center: Pos2,
    pub radius_px: f32,
    pub arrow_end: Pos2,
    pub fill: Color32,
    pub stroke: Stroke,
}

pub fn extract_taboo_zones_from_probes(
    probes: &[crate::replay::ArcProbe],
) -> Vec<wf_spatial::taboo::TabooZoneRender> {
    probes
        .iter()
        .filter_map(wf_spatial::taboo::TabooZoneRender::from_arc_probe)
        .collect()
}

pub fn build_2d_taboo_primitives(
    view: View2D,
    ref_y: f32,
    y_filter: Option<(f32, f32)>,
    zones: &[wf_spatial::taboo::TabooZoneRender],
) -> Vec<TabooCircle2D> {
    let mut out = Vec::with_capacity(zones.len());
    for z in zones {
        let y_min = z.center[1] - z.half_height_m;
        let y_max = z.center[1] + z.half_height_m;
        if !passes_y_filter(y_min, y_max, y_filter) {
            continue;
        }
        let band = edge_floor_band(y_min, y_max, ref_y);
        let fill_alpha = (54 + (z.strikes.saturating_sub(1) as u16) * 20).min(118) as u8;
        let base_fill = Color32::from_rgba_unmultiplied(245, 58, 108, fill_alpha);
        let base_ring = Color32::from_rgba_unmultiplied(255, 96, 142, 225);
        let width = if band == FloorBand::Current { 1.8_f32 } else { 1.25_f32 };
        let r = z.radius_m.max(0.25);
        out.push(TabooCircle2D {
            center: view.world_to_screen(z.center[0], z.center[2]),
            radius_px: (r * view.zoom).max(3.0),
            arrow_end: view.world_to_screen(
                z.center[0] + z.forward_dir[0] * r,
                z.center[2] + z.forward_dir[2] * r,
            ),
            fill: floor_band_color(base_fill, band),
            stroke: Stroke::new(width, floor_band_color(base_ring, band)),
        });
    }
    out
}

pub fn draw_2d_taboo_zones(
    painter: &egui::Painter,
    rect: Rect,
    view: View2D,
    ref_y: f32,
    y_filter: Option<(f32, f32)>,
    zones: &[wf_spatial::taboo::TabooZoneRender],
) {
    for prim in build_2d_taboo_primitives(view, ref_y, y_filter, zones) {
        if !rect.expand(prim.radius_px + 4.0).contains(prim.center) {
            continue;
        }
        painter.circle_filled(prim.center, prim.radius_px, prim.fill);
        painter.circle_stroke(prim.center, prim.radius_px, prim.stroke);
        let delta = prim.arrow_end - prim.center;
        let len = delta.length();
        if len > 4.0 {
            painter.line_segment([prim.center, prim.arrow_end], prim.stroke);
            let dir = delta / len;
            let perp = Vec2::new(-dir.y, dir.x);
            let head = (len * 0.25).clamp(3.5, 7.5);
            painter.line_segment(
                [prim.arrow_end, prim.arrow_end - dir * head + perp * (head * 0.6)],
                prim.stroke,
            );
            painter.line_segment(
                [prim.arrow_end, prim.arrow_end - dir * head - perp * (head * 0.6)],
                prim.stroke,
            );
        }
    }
}

fn draw_2d_overlays(
    painter: &egui::Painter,
    rect: Rect,
    zoom: f32,
    dev_m: Option<f32>,
    clipping_overlay: bool,
) {
    let bg = Color32::from_rgba_unmultiplied(13, 17, 24, 205);
    let border = Stroke::new(1.0_f32, Color32::from_rgb(44, 54, 72));
    let font = FontId::proportional(11.0);
    let mono = FontId::monospace(11.5);

    // Плашка отклонения в левом верхнем углу
    if let Some(d) = dev_m {
        let col = deviation_color(d);
        let badge = Rect::from_min_size(rect.min + Vec2::new(8.0, 8.0), Vec2::new(124.0, 22.0));
        painter.rect_filled(badge, 5.0, bg);
        painter.rect_stroke(badge, 5.0, Stroke::new(1.0_f32, col.gamma_multiply(0.7)), StrokeKind::Inside);
        painter.text(
            badge.center(),
            Align2::CENTER_CENTER,
            format!("Откл.: {d:.2} м"),
            mono.clone(),
            col,
        );
    }

    // Компактная легенда в левом нижнем углу
    let mut items: Vec<(Color32, &str)> = vec![
        (Color32::from_rgb(70, 235, 130), "Маршрут"),
        (Color32::from_rgb(255, 105, 50), "Прыжок"),
        (Color32::from_rgb(250, 200, 70), "След"),
    ];
    if clipping_overlay {
        items.push((Color32::from_rgb(248, 64, 64), "Клип"));
    }
    let leg_w = (items.len() as f32) * 76.0 + 10.0;
    if rect.width() > leg_w + 110.0 && rect.height() > 90.0 {
        let leg = Rect::from_min_size(
            Pos2::new(rect.left() + 8.0, rect.bottom() - 28.0),
            Vec2::new(leg_w, 20.0),
        );
        painter.rect_filled(leg, 5.0, bg);
        painter.rect_stroke(leg, 5.0, border, StrokeKind::Inside);
        let mut x = leg.left() + 8.0;
        let cy = leg.center().y;
        for (col, label) in items {
            painter.line_segment(
                [Pos2::new(x, cy), Pos2::new(x + 12.0, cy)],
                Stroke::new(2.6_f32, col),
            );
            painter.text(
                Pos2::new(x + 16.0, cy),
                Align2::LEFT_CENTER,
                label,
                font.clone(),
                Color32::from_rgb(210, 218, 230),
            );
            x += 74.0;
        }
    }

    // Масштабная линейка в правом нижнем углу
    let target_m = [1.0_f32, 2.0, 5.0, 10.0, 20.0, 50.0]
        .into_iter()
        .find(|&m| m * zoom >= 44.0)
        .unwrap_or(50.0);
    let bar_px = (target_m * zoom).clamp(36.0, 110.0);
    let sb = Rect::from_min_size(
        Pos2::new(rect.right() - bar_px - 22.0, rect.bottom() - 28.0),
        Vec2::new(bar_px + 14.0, 20.0),
    );
    painter.rect_filled(sb, 5.0, bg);
    painter.rect_stroke(sb, 5.0, border, StrokeKind::Inside);
    let y_bar = sb.bottom() - 5.0;
    let x0 = sb.left() + 7.0;
    let x1 = x0 + bar_px;
    let bar_stroke = Stroke::new(1.6_f32, Color32::from_rgb(185, 200, 220));
    painter.line_segment([Pos2::new(x0, y_bar), Pos2::new(x1, y_bar)], bar_stroke);
    painter.line_segment([Pos2::new(x0, y_bar - 3.0), Pos2::new(x0, y_bar + 1.0)], bar_stroke);
    painter.line_segment([Pos2::new(x1, y_bar - 3.0), Pos2::new(x1, y_bar + 1.0)], bar_stroke);
    painter.text(
        Pos2::new((x0 + x1) * 0.5, sb.top() + 7.0),
        Align2::CENTER_CENTER,
        format!("{target_m:.0} м"),
        FontId::monospace(10.0),
        Color32::from_rgb(200, 212, 228),
    );
}

pub fn draw_2d_navmesh(
    ui: &mut egui::Ui,
    state: &mut Map2DState,
    layers: &SharedLayers,
    session: &mut ReplaySession,
) {
    let ref_y_initial = session.current_frame().map_or(0.0, |f| f.player[1]);

    // Только специфичные для 2D настройки (без дублирования общих слоёв)
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.strong("2D-карта");
        ui.separator();
        ui.checkbox(&mut state.follow, "Автофокус")
            .on_hover_text("Центрировать карту на позиции бота");
        ui.separator();
        ui.selectable_value(&mut state.color_mode, ColorMode2D::Elevation, "Высота")
            .on_hover_text("Окраска пола по высоте ΔY");
        ui.selectable_value(&mut state.color_mode, ColorMode2D::Tile, "Тайл")
            .on_hover_text("Однотонная подложка этажей");
        ui.separator();
        ui.toggle_value(&mut state.show_view_cone, "Конус")
            .on_hover_text("Направление взгляда камеры бота");
        ui.toggle_value(&mut state.show_future_trail, "Будущий след")
            .on_hover_text("Тусклый контур траектории после текущего кадра");
        let mut y_slice_on = state.y_filter.is_some();
        if ui
            .toggle_value(&mut y_slice_on, "Срез Y")
            .on_hover_text("Ручной Y-фильтр этажей (по умолчанию показаны все этажи с ΔY; ПКМ / Alt+ЛКМ — инспект формы)")
            .changed()
        {
            state.y_filter = if y_slice_on {
                Some((ref_y_initial - 3.5, ref_y_initial + 3.5))
            } else {
                None
            };
        }
        if let Some((mut y_min, mut y_max)) = state.y_filter {
            let min_changed = ui
                .add(
                    egui::DragValue::new(&mut y_min)
                        .speed(0.25)
                        .prefix("Y:")
                        .suffix(" м"),
                )
                .changed();
            ui.weak("..");
            let max_changed = ui
                .add(
                    egui::DragValue::new(&mut y_max)
                        .speed(0.25)
                        .suffix(" м"),
                )
                .changed();
            if min_changed && y_min > y_max {
                y_max = y_min;
            } else if max_changed && y_max < y_min {
                y_min = y_max;
            }
            state.y_filter = Some((y_min, y_max));
        }
    });

    let avail = ui.available_size();
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(avail.x.max(120.0), avail.y.max(120.0)),
        Sense::click_and_drag(),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, Color32::from_rgb(15, 19, 26));
    painter.rect_stroke(
        rect,
        6.0,
        Stroke::new(1.0_f32, Color32::from_rgb(38, 46, 62)),
        StrokeKind::Inside,
    );

    let Some(mut frame) = session.current_frame().cloned() else {
        return;
    };

    if resp.dragged() {
        state.follow = false;
        let d = resp.drag_delta();
        state.pan[0] -= d.x / state.zoom;
        state.pan[1] += d.y / state.zoom;
    } else if state.follow {
        state.pan = [frame.player[0], frame.player[2]];
    }

    let scroll = ui.input(|i| i.smooth_scroll_delta.y);
    if resp.hovered() && scroll.abs() > 0.1 {
        state.zoom = (state.zoom * (1.0 + scroll * 0.002)).clamp(1.5, 40.0);
    }

    let center = rect.center();
    let alt_held = ui.input(|i| i.modifiers.alt);
    let inspect_click = resp.secondary_clicked() || (resp.clicked() && alt_held);
    if resp.clicked() && !alt_held {
        if let Some(pos) = resp.interact_pointer_pos() {
            let click_view = View2D { center, pan: state.pan, zoom: state.zoom };
            if apply_click_to_seek(click_view, pos, session).is_some() {
                if let Some(updated) = session.current_frame().cloned() {
                    frame = updated;
                    if state.follow {
                        state.pan = [frame.player[0], frame.player[2]];
                    }
                }
            }
        }
    }

    let view = View2D { center, pan: state.pan, zoom: state.zoom };
    let to_s = |x: f32, z: f32| view.world_to_screen(x, z);
    let ref_y = frame.player[1];

    // Обновляем кэш LevelGeometry для текущего мира (пересборка только при смене world_key)
    let world_key = if let Some(world) = session.current_world() {
        let key = compute_world_key(session, world);
        state.ensure_level_geometry(key, world);
        Some(key)
    } else {
        None
    };

    // 2D Click-to-Inspect (ПКМ или Alt+ЛКМ) после того как LevelGeometry готова
    if inspect_click {
        if let Some(pos) = resp.interact_pointer_pos() {
            state.inspect_at_screen(view, pos, ref_y);
        }
    }

    // 1. Архитектурные слои уровня с многоэтажным порядком отрисовки: Lower -> Upper -> Current
    let frame_dyn_level = if layers.dynamic_obstacles
        && state.layer_vis.dynamic_obstacles
        && !frame.dynamic_obstacles.is_empty()
    {
        Some(LevelGeometry::build(
            None,
            None,
            None,
            None,
            &frame.dynamic_obstacles,
        ))
    } else {
        None
    };

    if state.layer_vis.clearance_field {
        state.ensure_clearance_samples();
    }

    if let Some(level) = state.cached_level() {
        let show_nav = layers.navmesh && state.layer_vis.navmesh;
        let show_hf = state.layer_vis.heightfield;
        let show_clr = state.layer_vis.clearance_field;
        let clearance_samples = state.cached_clearance_samples.as_deref().unwrap_or(&[]);
        let y_filter = state.y_filter;

        for band in [FloorBand::Lower, FloorBand::Upper, FloorBand::Current] {
            // 1a. HeightField клетки (цветовая шкала высоты, дыры уже пропущены в LevelGeometry)
            if show_hf {
                for cell in &level.hf_cells {
                    if !passes_y_filter(cell.y_avg, cell.y_avg, y_filter)
                        || floor_band(cell.y_avg, ref_y) != band
                    {
                        continue;
                    }
                    let pts = [
                        to_s(cell.corners[0][0], cell.corners[0][2]),
                        to_s(cell.corners[1][0], cell.corners[1][2]),
                        to_s(cell.corners[2][0], cell.corners[2][2]),
                        to_s(cell.corners[3][0], cell.corners[3][2]),
                    ];
                    if !rect.intersects(Rect::from_points(&pts)) {
                        continue;
                    }
                    painter.add(egui::Shape::convex_polygon(
                        pts.to_vec(),
                        heightfield_color(cell.h_norm, band),
                        Stroke::NONE,
                    ));
                }
            }

            // 1b. Navigation Mesh: плоская заливка пола (БЕЗ внутренних диагоналей треугольников!)
            if show_nav {
                let nav_fill_base = match state.color_mode {
                    ColorMode2D::Elevation => Color32::from_rgba_unmultiplied(46, 126, 148, 56),
                    ColorMode2D::Tile => Color32::from_rgba_unmultiplied(54, 110, 146, 52),
                };
                let nav_fill = floor_band_color(nav_fill_base, band);
                for tri in &level.nav_tris {
                    let y_min = tri[0][1].min(tri[1][1]).min(tri[2][1]);
                    let y_max = tri[0][1].max(tri[1][1]).max(tri[2][1]);
                    if !passes_y_filter(y_min, y_max, y_filter) {
                        continue;
                    }
                    let avg_y = (tri[0][1] + tri[1][1] + tri[2][1]) / 3.0;
                    if floor_band(avg_y, ref_y) != band {
                        continue;
                    }
                    let s0 = to_s(tri[0][0], tri[0][2]);
                    let s1 = to_s(tri[1][0], tri[1][2]);
                    let s2 = to_s(tri[2][0], tri[2][2]);
                    if !rect.intersects(Rect::from_points(&[s0, s1, s2])) {
                        continue;
                    }
                    painter.add(egui::Shape::convex_polygon(
                        vec![s0, s1, s2],
                        nav_fill,
                        Stroke::NONE,
                    ));
                }

                // 1c. Navigation Mesh: внешние и дырочные контуры (level.nav_contours)
                let (contour_col, contour_w) = layer_edge_style(LayerKind::NavMesh, band);
                let contour_stroke = Stroke::new(contour_w, contour_col);
                for c in &level.nav_contours {
                    if !passes_y_filter(c.y_avg, c.y_avg, y_filter)
                        || floor_band(c.y_avg, ref_y) != band
                    {
                        continue;
                    }
                    let a = to_s(c.a[0], c.a[2]);
                    let b = to_s(c.b[0], c.b[2]);
                    if rect.intersects(Rect::from_two_pos(a, b)) {
                        painter.line_segment([a, b], contour_stroke);
                    }
                }
            }

            // 1c-bis. Clearance Field (запас до стен по центроидам nav_tris)
            if show_clr {
                let disc_r = (0.45 * view.zoom).clamp(2.0, 7.0);
                let clip = rect.expand(disc_r + 2.0);
                for &(p, dist) in clearance_samples {
                    if !passes_y_filter(p[1], p[1], y_filter) || floor_band(p[1], ref_y) != band {
                        continue;
                    }
                    let sp = to_s(p[0], p[2]);
                    if !clip.contains(sp) {
                        continue;
                    }
                    let base = if dist < 0.45 {
                        Color32::from_rgba_unmultiplied(248, 64, 64, 115)
                    } else if dist < 0.75 {
                        Color32::from_rgba_unmultiplied(250, 178, 42, 105)
                    } else {
                        Color32::from_rgba_unmultiplied(72, 220, 138, 85)
                    };
                    painter.circle_filled(sp, disc_r, floor_band_color(base, band));
                }
            }

            // 1d. Архитектурные feature-рёбра (VisualStatic, SightGeometry, StaticCollision, DynamicObstacle)
            for e in &level.edges {
                if e.layer == LayerKind::DynamicObstacle && frame_dyn_level.is_some() {
                    continue;
                }
                if !layer_edge_visible(e.layer, &state.layer_vis, layers) {
                    continue;
                }
                if !passes_y_filter(e.y_min, e.y_max, y_filter) {
                    continue;
                }
                if edge_floor_band(e.y_min, e.y_max, ref_y) != band {
                    continue;
                }
                let a = to_s(e.a[0], e.a[2]);
                let b = to_s(e.b[0], e.b[2]);
                if rect.intersects(Rect::from_two_pos(a, b)) {
                    let (col, w) = layer_edge_style(e.layer, band);
                    painter.line_segment([a, b], Stroke::new(w, col));
                }
            }

            // 1e. Покадровые Dynamic Obstacles (истинные формы Box/Capsule/Sphere/Convex)
            if let Some(dyn_lvl) = &frame_dyn_level {
                let (col, w) = layer_edge_style(LayerKind::DynamicObstacle, band);
                let dyn_stroke = Stroke::new(w, col);
                for e in &dyn_lvl.edges {
                    if !passes_y_filter(e.y_min, e.y_max, y_filter) {
                        continue;
                    }
                    if edge_floor_band(e.y_min, e.y_max, ref_y) != band {
                        continue;
                    }
                    let a = to_s(e.a[0], e.a[2]);
                    let b = to_s(e.b[0], e.b[2]);
                    if rect.intersects(Rect::from_two_pos(a, b)) {
                        painter.line_segment([a, b], dyn_stroke);
                    }
                }
            }
        }

        // Подсветка выбранной формы (2D click-to-inspect)
        if let Some(insp) = state.inspected {
            let hi_stroke = Stroke::new(2.4_f32, Color32::from_rgb(80, 245, 255));
            for e in &level.edges {
                if e.shape_idx != insp.meta.idx {
                    continue;
                }
                let a = to_s(e.a[0], e.a[2]);
                let b = to_s(e.b[0], e.b[2]);
                if rect.intersects(Rect::from_two_pos(a, b)) {
                    painter.line_segment([a, b], hi_stroke);
                }
            }
            let bb = Rect::from_two_pos(
                to_s(insp.meta.lo[0], insp.meta.lo[2]),
                to_s(insp.meta.hi[0], insp.meta.hi[2]),
            );
            if rect.intersects(bb) {
                painter.rect_stroke(
                    bb,
                    0.0,
                    Stroke::new(1.2_f32, Color32::from_rgba_unmultiplied(160, 250, 255, 190)),
                    StrokeKind::Outside,
                );
            }
            let wp = to_s(insp.world_pos[0], insp.world_pos[2]);
            if rect.expand(8.0).contains(wp) {
                painter.circle_stroke(wp, 5.0, Stroke::new(1.6_f32, Color32::from_rgb(80, 245, 255)));
            }
        }
    }

    // 2. Off-Mesh Links (баллистические Parkour Links и телепорты)
    if let Some(world) = session.current_world() {
        if layers.off_mesh {
            let ballistic = world.nav.ballistic_links();
            let phys = wf_spatial::physics::PhysicsModel::default();
            let jump_col = Color32::from_rgb(60, 225, 245);
            let jump_stroke = Stroke::new(1.5_f32, jump_col);
            for &(from, to, plan) in &ballistic {
                if !passes_y_filter(from[1].min(to[1]), from[1].max(to[1]), state.y_filter) {
                    continue;
                }
                let a = to_s(from[0], from[2]);
                let b = to_s(to[0], to[2]);
                if !rect.intersects(Rect::from_two_pos(a, b)) {
                    continue;
                }
                let pts = wf_spatial::off_mesh::sample_ballistic_arc(from, to, plan, &phys);
                let screen_pts: Vec<Pos2> = pts.iter().map(|p| to_s(p[0], p[2])).collect();
                for seg in screen_pts.windows(2) {
                    painter.line_segment([seg[0], seg[1]], jump_stroke);
                }
                painter.circle_filled(b, 2.5, jump_col);
            }
            for (from, to, is_tele) in world.nav.off_mesh_links() {
                if !is_tele && !ballistic.is_empty() {
                    continue;
                }
                if !passes_y_filter(from[1].min(to[1]), from[1].max(to[1]), state.y_filter) {
                    continue;
                }
                let a = to_s(from[0], from[2]);
                let b = to_s(to[0], to[2]);
                if !rect.intersects(Rect::from_two_pos(a, b)) {
                    continue;
                }
                let col = if is_tele {
                    Color32::from_rgb(195, 110, 255)
                } else {
                    jump_col
                };
                draw_dashed_line(&painter, a, b, 5.0, 3.0, Stroke::new(1.5_f32, col));
                painter.circle_filled(b, 2.5, col);
            }
        }
    }

    // 3. Active Route (Зафиксированный префикс vs динамический хвост + прыжки + подсветка клиренса)
    let world_dyn_ref: &[crate::geometry::DynamicObstacle] = session
        .current_world()
        .map_or(&[], |w| w.dynamic_obstacles.as_slice());
    let current_route = session.current_route().cloned();
    let deviation = current_route
        .as_ref()
        .and_then(|r| nearest_point_on_route(frame.player, r));
    if layers.route {
        if let Some(route) = &current_route {
            let route_clearance: &[ClearanceClass] =
                if state.layer_vis.clipping_overlay && world_key.is_some() {
                    let dyn_for_route = if !frame.dynamic_obstacles.is_empty() {
                        frame.dynamic_obstacles.as_slice()
                    } else {
                        world_dyn_ref
                    };
                    state.ensure_route_clearance(world_key.unwrap(), route, dyn_for_route)
                } else {
                    &[]
                };
            let committed_col = Color32::from_rgb(70, 235, 130);
            let dynamic_col = Color32::from_rgb(250, 175, 55);
            let jump_col = Color32::from_rgb(255, 95, 45);
            for (i, w) in route.pts.windows(2).enumerate() {
                let a = to_s(w[0][0], w[0][2]);
                let b = to_s(w[1][0], w[1][2]);
                if !rect.intersects(Rect::from_two_pos(a, b)) {
                    continue;
                }
                let clr_override = route_clearance.get(i).copied().and_then(clearance_color);
                let is_jump = route.jumps.get(i).copied().unwrap_or(false);
                if let Some(col) = clr_override {
                    let width = if route_clearance.get(i) == Some(&ClearanceClass::Clip) {
                        3.6_f32
                    } else {
                        3.0_f32
                    };
                    painter.line_segment([a, b], Stroke::new(width, col));
                } else if is_jump {
                    painter.line_segment([a, b], Stroke::new(3.2_f32, jump_col));
                    let mid = Pos2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
                    painter.circle_filled(mid, 2.5, Color32::from_rgb(255, 225, 145));
                } else {
                    let is_committed = i + 1 < route.committed_prefix_len;
                    let col = if is_committed { committed_col } else { dynamic_col };
                    painter.line_segment([a, b], Stroke::new(2.5_f32, col));
                }
            }
            if let Some(stop) = route.stop {
                let sp = to_s(stop[0], stop[2]);
                if rect.expand(8.0).contains(sp) {
                    painter.circle_stroke(
                        sp,
                        5.5,
                        Stroke::new(1.8_f32, Color32::from_rgb(255, 215, 70)),
                    );
                }
            }
        }
    }

    // 4. След: пройденный (яркий, выделяем текущий route_version + клиренс) + будущий (тусклый)
    if layers.trail && session.replay.frames.len() >= 2 {
        let cur_idx = session.cursor.min(session.replay.frames.len() - 1);
        let cur_rv = frame.route_version;
        let show_future_trail = state.show_future_trail;

        let trail_clearance: &[ClearanceClass] =
            if state.layer_vis.clipping_overlay && world_key.is_some() {
                state.ensure_trail_clearance(world_key.unwrap(), session, world_dyn_ref)
            } else {
                &[]
            };

        // Будущий след (cursor..end)
        if show_future_trail && cur_idx + 1 < session.replay.frames.len() {
            let future_stroke = Stroke::new(1.1_f32, Color32::from_rgba_unmultiplied(170, 190, 215, 58));
            for w in session.replay.frames[cur_idx..].windows(2) {
                let a = to_s(w[0].player[0], w[0].player[2]);
                let b = to_s(w[1].player[0], w[1].player[2]);
                if rect.intersects(Rect::from_two_pos(a, b)) {
                    painter.line_segment([a, b], future_stroke);
                }
            }
        }

        // Пройденный след (0..=cursor)
        let old_stroke = Stroke::new(1.4_f32, Color32::from_rgba_unmultiplied(215, 175, 75, 95));
        let active_stroke = Stroke::new(2.2_f32, Color32::from_rgb(252, 204, 72));
        for (i, w) in session.replay.frames[..=cur_idx].windows(2).enumerate() {
            let a = to_s(w[0].player[0], w[0].player[2]);
            let b = to_s(w[1].player[0], w[1].player[2]);
            if rect.intersects(Rect::from_two_pos(a, b)) {
                let stroke = if let Some(col) = trail_clearance.get(i).copied().and_then(clearance_color) {
                    let width = if trail_clearance.get(i) == Some(&ClearanceClass::Clip) {
                        3.0_f32
                    } else {
                        2.4_f32
                    };
                    Stroke::new(width, col)
                } else if w[1].route_version == cur_rv {
                    active_stroke
                } else {
                    old_stroke
                };
                painter.line_segment([a, b], stroke);
            }
        }
    }

    // 6. TabooVolumes и баллистические/escape-зонды (`layers.arc_probes`)
    if layers.arc_probes && !frame.arc_probes.is_empty() {
        let taboo_zones = extract_taboo_zones_from_probes(&frame.arc_probes);
        if !taboo_zones.is_empty() {
            draw_2d_taboo_zones(&painter, rect, view, ref_y, state.y_filter, &taboo_zones);
        }
        for probe in &frame.arc_probes {
            if probe.kind.starts_with(wf_spatial::taboo::TABOO_ARC_PROBE_PREFIX)
                || probe.points.len() < 2
            {
                continue;
            }
            let col = if probe.clear {
                Color32::from_rgba_unmultiplied(64, 238, 120, 195)
            } else {
                Color32::from_rgba_unmultiplied(250, 72, 72, 185)
            };
            let stroke = Stroke::new(1.5_f32, col);
            for w in probe.points.windows(2) {
                let a = to_s(w[0][0], w[0][2]);
                let b = to_s(w[1][0], w[1][2]);
                if rect.intersects(Rect::from_two_pos(a, b)) {
                    painter.line_segment([a, b], stroke);
                }
            }
        }
    }

    // Линия отклонения от позиции бота к ближайшей точке активного маршрута
    let p_scr = to_s(frame.player[0], frame.player[2]);
    if layers.deviation {
        if let Some((nearest, dist_m)) = deviation {
            let n_scr = to_s(nearest[0], nearest[2]);
            let col = deviation_color(dist_m);
            draw_dashed_line(&painter, p_scr, n_scr, 4.0, 3.0, Stroke::new(1.6_f32, col));
            painter.circle_stroke(n_scr, 3.5, Stroke::new(1.4_f32, col));
        }
    }

    // 7. Позиция бота + конус взгляда
    if state.show_view_cone {
        let cone_len = (36.0 / view.zoom).clamp(2.5, 8.0);
        let half_fov = 0.52_f32;
        let a_l = frame.yaw - half_fov;
        let a_r = frame.yaw + half_fov;
        let left = to_s(
            frame.player[0] + a_l.sin() * cone_len,
            frame.player[2] + a_l.cos() * cone_len,
        );
        let right = to_s(
            frame.player[0] + a_r.sin() * cone_len,
            frame.player[2] + a_r.cos() * cone_len,
        );
        painter.add(egui::Shape::convex_polygon(
            vec![p_scr, left, right],
            Color32::from_rgba_unmultiplied(90, 225, 255, 55),
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(90, 225, 255, 145)),
        ));
    }

    painter.circle_filled(p_scr, 5.2, Color32::from_rgb(255, 85, 85));
    painter.circle_stroke(p_scr, 5.2, Stroke::new(1.4_f32, Color32::WHITE));

    draw_2d_overlays(
        &painter,
        rect,
        view.zoom,
        deviation.map(|(_, d)| d),
        state.layer_vis.clipping_overlay,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay::{DecisionFrame, LoadedReplay, ReplayMeta};
    use std::path::PathBuf;

    #[test]
    fn world_screen_roundtrip() {
        let cases = [
            (Pos2::new(200.0, 150.0), [0.0, 0.0], 8.0, 12.5, -7.25),
            (Pos2::new(320.0, 240.0), [-15.0, 42.0], 2.5, -3.0, 50.5),
            (Pos2::new(500.0, 400.0), [100.0, -80.0], 35.0, 102.25, -78.75),
        ];
        for (center, pan, zoom, wx, wz) in cases {
            let view = View2D { center, pan, zoom };
            let scr = view.world_to_screen(wx, wz);
            let [rx, rz] = view.screen_to_world(scr);
            assert!((rx - wx).abs() < 1e-4, "x mismatch: {rx} vs {wx}");
            assert!((rz - wz).abs() < 1e-4, "z mismatch: {rz} vs {wz}");
        }
        // +X moves right, +Z moves up (smaller screen Y)
        let view = View2D { center: Pos2::new(100.0, 100.0), pan: [0.0, 0.0], zoom: 10.0 };
        let p = view.world_to_screen(2.0, 3.0);
        assert_eq!(p, Pos2::new(120.0, 70.0));
    }

    #[test]
    fn click_to_seek_synchronizes_session() {
        let frames = vec![
            DecisionFrame { idx: 0, t_ms: 0, player: [0.0, 0.0, 0.0], ..Default::default() },
            DecisionFrame { idx: 1, t_ms: 500, player: [10.0, 0.0, 0.0], ..Default::default() },
            DecisionFrame { idx: 2, t_ms: 1000, player: [20.0, 1.0, 15.0], ..Default::default() },
        ];
        let loaded = LoadedReplay {
            meta: ReplayMeta::default(),
            path: PathBuf::new(),
            is_legacy_scene: false,
            worlds: Vec::new(),
            routes: Vec::new(),
            frames,
            events: Vec::new(),
        };
        let mut session = ReplaySession::new(loaded);
        session.playing = true;

        let view = View2D { center: Pos2::new(300.0, 200.0), pan: [10.0, 5.0], zoom: 8.0 };

        // Click near frame 2 -> seeks to frame 2 and pauses playback
        let click_f2 = view.world_to_screen(20.4, 14.7);
        let hit = apply_click_to_seek(view, click_f2, &mut session);
        assert_eq!(hit, Some(2));
        assert_eq!(session.cursor, 2);
        assert!(!session.playing);

        // Click far away -> does not move cursor or change playing state
        session.playing = true;
        let click_far = view.world_to_screen(-50.0, -50.0);
        let miss = apply_click_to_seek(view, click_far, &mut session);
        assert_eq!(miss, None);
        assert_eq!(session.cursor, 2);
        assert!(session.playing);
    }

    #[test]
    fn floor_band_color_and_alpha_by_delta_y() {
        use wf_spatial::level_render::{floor_band, FloorBand};
        let base = Color32::from_rgba_unmultiplied(200, 200, 200, 200);

        // Current floor (|ΔY| <= 3 m): full brightness/opacity
        assert_eq!(floor_band(10.0, 10.0), FloorBand::Current);
        assert_eq!(floor_band(12.9, 10.0), FloorBand::Current);
        let cur = floor_band_color(base, FloorBand::Current);
        assert_eq!(cur, base);

        // Upper floor (ΔY > 3 m): warm/amber tint at ~45% opacity
        assert_eq!(floor_band(15.0, 10.0), FloorBand::Upper);
        let up = floor_band_color(base, FloorBand::Upper);
        assert!(up.a() >= 80 && up.a() <= 100, "upper alpha should be ~45% of 200, got {}", up.a());
        assert!(up.r() > up.b(), "upper floor should be warm/amber tinted: {up:?}");

        // Lower floor (ΔY < -3 m): cool/blue tint at ~45% opacity
        assert_eq!(floor_band(4.0, 10.0), FloorBand::Lower);
        let lo = floor_band_color(base, FloorBand::Lower);
        assert!(lo.a() >= 80 && lo.a() <= 100, "lower alpha should be ~45% of 200, got {}", lo.a());
        assert!(lo.b() > lo.r(), "lower floor should be cool/blue tinted: {lo:?}");
    }

    #[test]
    fn y_filter_predicate_checks_overlap_and_none() {
        assert!(passes_y_filter(-100.0, -90.0, None));
        assert!(passes_y_filter(0.0, 5.0, Some((2.0, 8.0))));
        assert!(passes_y_filter(0.0, 5.0, Some((8.0, 2.0)))); // reversed bounds still work
        assert!(!passes_y_filter(-5.0, 1.0, Some((2.0, 8.0))));
        assert!(!passes_y_filter(9.0, 12.0, Some((2.0, 8.0))));
        assert!(passes_y_filter(2.0, 2.0, Some((2.0, 8.0))));
    }

    #[test]
    fn level_geometry_caching_and_2d_picking() {
        use crate::geometry::Geometry;
        use crate::nav::{Nav, RawMesh};
        use crate::scene::SceneDump;
        use wf_spatial::level_render::LayerKind;

        let nav = Nav::build(&[RawMesh {
            verts: vec![
                [0.0, 0.0, 0.0],
                [10.0, 0.0, 0.0],
                [10.0, 0.0, 10.0],
                [0.0, 0.0, 10.0],
            ],
            edges: vec![
                [0, 1, 0, 0xFFFF],
                [1, 2, 0, 0xFFFF],
                [2, 0, 0, 1],
                [2, 3, 1, 0xFFFF],
                [3, 0, 1, 0xFFFF],
            ],
        }])
        .export_snap();
        let wall = Geometry::from_tris(vec![
            [[4.0, 0.0, 2.0], [6.0, 0.0, 2.0], [6.0, 3.0, 2.0]],
            [[4.0, 0.0, 2.0], [6.0, 3.0, 2.0], [4.0, 3.0, 2.0]],
        ])
        .export_snap();
        let world = SceneDump {
            name: "test_tile".into(),
            tile_id: None,
            incident_kind: None,
            ts_ms: 42,
            player: [1.0, 0.0, 1.0],
            matrix: [0.0; 16],
            phase: "Run".into(),
            nav,
            collision: Some(wall),
            view: None,
            visual: None,
            route_pts: vec![],
            route_jumps: vec![],
            stop: None,
            trace_samples: vec![],
            dynamic_obstacles: vec![],
            interactive_barriers: vec![],
        };

        let mut state = Map2DState::default();
        assert!(state.cached_level().is_none());

        // First build populates cache
        let ptr1 = state.ensure_level_geometry(100, &world) as *const _;
        assert_eq!(state.cached_level().unwrap().nav_contours.len(), 4);
        assert_eq!(state.cached_level().unwrap().edges.len(), 4);

        // Same key returns cached instance without rebuilding
        let ptr2 = state.ensure_level_geometry(100, &world) as *const _;
        assert_eq!(ptr1, ptr2);

        // 2D click-to-inspect picks the wall shape and records clearance
        let picked = state.inspect_at_world(5.0, 2.1, 0.0, 0.5);
        assert!(picked.is_some());
        let insp = picked.unwrap();
        assert_eq!(insp.meta.layer, LayerKind::StaticCollision);
        assert!(insp.clearance.is_some());
        assert!(state.inspected.is_some());

        // Y-filter excluding the wall prevents picking it
        state.y_filter = Some((10.0, 20.0));
        let missed = state.inspect_at_world(5.0, 2.1, 0.0, 0.5);
        assert!(missed.is_none());
        assert!(state.inspected.is_none());

        // Hidden layer prevents picking even when Y-filter is None
        state.y_filter = None;
        state.layer_vis.static_collision = false;
        assert!(state.inspect_at_world(5.0, 2.1, 0.0, 0.5).is_none());
        state.layer_vis.static_collision = true;

        // Clearance field samples are built from nav_tris and cleared on invalidate_cache
        let samples = state.ensure_clearance_samples();
        assert_eq!(samples.len(), 2);
        assert!(samples.iter().all(|&(_, d)| d >= 0.0 && d <= 2.0));

        // Moving dynamic obstacles invalidate route clearance cache immediately
        let route = RouteSnapshot {
            version: 1,
            generation: 1,
            pts: vec![[0.0, 0.0, 5.0], [10.0, 0.0, 5.0]],
            ..Default::default()
        };
        let clear_cls = state.ensure_route_clearance(100, &route, &[]).to_vec();
        assert_eq!(clear_cls, vec![ClearanceClass::Clear]);

        let door_blocking = vec![crate::geometry::DynamicObstacle {
            lo: [4.5, 0.0, 4.5],
            hi: [5.5, 3.0, 5.5],
            kind: crate::geometry::DynamicObstacleKind::PopUpBarrier,
            pose: None,
            shape: None,
        }];
        let clip_cls = state.ensure_route_clearance(100, &route, &door_blocking).to_vec();
        assert_eq!(clip_cls, vec![ClearanceClass::Clip]);

        let door_moved_away = vec![crate::geometry::DynamicObstacle {
            lo: [20.0, 0.0, 20.0],
            hi: [21.0, 3.0, 21.0],
            kind: crate::geometry::DynamicObstacleKind::PopUpBarrier,
            pose: None,
            shape: None,
        }];
        let clear_again = state.ensure_route_clearance(100, &route, &door_moved_away).to_vec();
        assert_eq!(clear_again, vec![ClearanceClass::Clear]);
    }

    #[test]
    fn tall_wall_overlapping_current_floor_is_classified_as_current() {
        assert_eq!(edge_floor_band(0.0, 10.0, 1.0), FloorBand::Current);
        assert_eq!(edge_floor_band(5.0, 12.0, 1.0), FloorBand::Upper);
        assert_eq!(edge_floor_band(-10.0, -3.0, 1.0), FloorBand::Lower);
    }

    #[test]
    fn taboo_volume_2d_circles_project_scale_filter_and_decode_probes() {
        use wf_spatial::taboo::TabooZoneRender;

        let zone_cur = TabooZoneRender {
            center: [4.0, 1.0, -2.0],
            forward_dir: [0.0, 0.0, 1.0],
            radius_m: 3.1,
            half_height_m: 1.6,
            remaining_ttl_s: 20.0,
            strikes: 2,
            portal_edge: Some((1, 2)),
        };
        let zone_upper = TabooZoneRender {
            center: [0.0, 12.0, 0.0],
            forward_dir: [1.0, 0.0, 0.0],
            radius_m: 2.2,
            half_height_m: 1.6,
            remaining_ttl_s: 15.0,
            strikes: 1,
            portal_edge: None,
        };

        let view = View2D {
            center: Pos2::new(200.0, 200.0),
            pan: [0.0, 0.0],
            zoom: 10.0,
        };

        let prims = build_2d_taboo_primitives(view, 1.0, None, &[zone_cur.clone(), zone_upper.clone()]);
        assert_eq!(prims.len(), 2);
        assert!((prims[0].radius_px - 31.0).abs() < 1e-3);
        // +Z forward_dir moves UP in screen space (smaller Y).
        assert!(prims[0].arrow_end.y < prims[0].center.y - 10.0);
        // Upper floor band dims alpha relative to Current floor.
        assert!(prims[1].stroke.color.a() < prims[0].stroke.color.a());

        // Manual Y-filter culls out-of-band taboo volume.
        let filtered = build_2d_taboo_primitives(view, 1.0, Some((-1.0, 3.0)), &[zone_cur.clone(), zone_upper]);
        assert_eq!(filtered.len(), 1);

        // Decodes taboo zones embedded in ArcProbes without touching SharedLayers.
        let probes = vec![zone_cur.to_arc_probe()];
        let extracted = extract_taboo_zones_from_probes(&probes);
        assert_eq!(extracted.len(), 1);
        assert_eq!(extracted[0].strikes, 2);
    }
}

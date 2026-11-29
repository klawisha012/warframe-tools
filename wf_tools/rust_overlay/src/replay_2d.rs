//! Интерактивная панель 2D-карты (Navigation Mesh) с едиными слоями, разделением следа,
//! визуализацией отклонения от маршрута и синхронным click-to-seek для `wf-replay` (ADR-0009).
#![allow(dead_code)]

use crate::replay::{nearest_point_on_route, ReplaySession, SharedLayers};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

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
        }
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

/// Градиент высоты: синий (низ) -> бирюзовый (середина) -> янтарный (верх).
fn elevation_colors(y: f32, y_min: f32, y_max: f32) -> (Color32, Color32) {
    let span = y_max - y_min;
    let t = if span > 1e-3 {
        ((y - y_min) / span).clamp(0.0, 1.0)
    } else {
        0.5
    };
    let (r, g, b) = if t < 0.5 {
        let u = t * 2.0;
        (lerp_u8(34, 38, u), lerp_u8(78, 158, u), lerp_u8(146, 150, u))
    } else {
        let u = (t - 0.5) * 2.0;
        (lerp_u8(38, 218, u), lerp_u8(158, 158, u), lerp_u8(150, 56, u))
    };
    (
        Color32::from_rgba_unmultiplied(r, g, b, 86),
        Color32::from_rgba_unmultiplied(
            r.saturating_add(28),
            g.saturating_add(28),
            b.saturating_add(28),
            125,
        ),
    )
}

const TILE_PALETTE: [(u8, u8, u8); 12] = [
    (66, 135, 200),
    (56, 168, 148),
    (128, 182, 74),
    (212, 162, 62),
    (214, 110, 74),
    (184, 92, 162),
    (112, 118, 212),
    (74, 178, 198),
    (168, 154, 72),
    (198, 96, 114),
    (92, 158, 114),
    (150, 112, 196),
];

fn tile_colors(comp: u32) -> (Color32, Color32) {
    let idx = (comp.wrapping_mul(2_654_435_761) >> 24) as usize % TILE_PALETTE.len();
    let (r, g, b) = TILE_PALETTE[idx];
    (
        Color32::from_rgba_unmultiplied(r, g, b, 90),
        Color32::from_rgba_unmultiplied(
            r.saturating_add(30),
            g.saturating_add(30),
            b.saturating_add(30),
            135,
        ),
    )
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

fn draw_2d_overlays(
    painter: &egui::Painter,
    rect: Rect,
    zoom: f32,
    dev_m: Option<f32>,
    has_rollout: bool,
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
    if has_rollout {
        items.push((Color32::from_rgb(235, 95, 235), "Призрак"));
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
    // Только специфичные для 2D настройки (без дублирования общих слоёв)
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.strong("2D-карта");
        ui.separator();
        ui.checkbox(&mut state.follow, "Автофокус")
            .on_hover_text("Центрировать карту на позиции бота");
        ui.separator();
        ui.selectable_value(&mut state.color_mode, ColorMode2D::Elevation, "Высота")
            .on_hover_text("Окраска навмеша по высоте Y");
        ui.selectable_value(&mut state.color_mode, ColorMode2D::Tile, "Тайл")
            .on_hover_text("Окраска навмеша по компонентам тайлов");
        ui.separator();
        ui.toggle_value(&mut state.show_view_cone, "Конус")
            .on_hover_text("Направление взгляда камеры бота");
        ui.toggle_value(&mut state.show_future_trail, "Будущий след")
            .on_hover_text("Тусклый контур траектории после текущего кадра");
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
    if resp.clicked() {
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

    // 1. Navigation Mesh polygons
    if let Some(world) = session.current_world() {
        if layers.navmesh {
            let tris = world.nav.tri_vertices();
            let (y_min, y_max) = if state.color_mode == ColorMode2D::Elevation && !tris.is_empty() {
                let mut lo = f32::INFINITY;
                let mut hi = f32::NEG_INFINITY;
                for (tri, _) in &tris {
                    for v in tri {
                        lo = lo.min(v[1]);
                        hi = hi.max(v[1]);
                    }
                }
                (lo, hi)
            } else {
                (0.0, 0.0)
            };

            for (tri, comp) in &tris {
                let s0 = to_s(tri[0][0], tri[0][2]);
                let s1 = to_s(tri[1][0], tri[1][2]);
                let s2 = to_s(tri[2][0], tri[2][2]);
                if !rect.intersects(Rect::from_points(&[s0, s1, s2])) {
                    continue;
                }
                let (fill, edge) = match state.color_mode {
                    ColorMode2D::Elevation => {
                        let avg_y = (tri[0][1] + tri[1][1] + tri[2][1]) / 3.0;
                        elevation_colors(avg_y, y_min, y_max)
                    }
                    ColorMode2D::Tile => tile_colors(*comp),
                };
                painter.add(egui::Shape::convex_polygon(
                    vec![s0, s1, s2],
                    fill,
                    Stroke::new(0.5_f32, edge),
                ));
            }
        }

        // 2. Off-Mesh Links (Паркур-связи = бирюзовые, телепорты = фиолетовые)
        if layers.off_mesh {
            for (from, to, is_tele) in world.nav.off_mesh_links() {
                let a = to_s(from[0], from[2]);
                let b = to_s(to[0], to[2]);
                if !rect.intersects(Rect::from_two_pos(a, b)) {
                    continue;
                }
                let col = if is_tele {
                    Color32::from_rgb(195, 110, 255)
                } else {
                    Color32::from_rgb(60, 225, 245)
                };
                draw_dashed_line(&painter, a, b, 5.0, 3.0, Stroke::new(1.5_f32, col));
                painter.circle_filled(b, 2.5, col);
            }
        }

        // 3. Tile Portals (оранжево-золотые ромбы)
        if layers.portals {
            let portal_fill = Color32::from_rgba_unmultiplied(255, 180, 45, 165);
            let portal_stroke = Stroke::new(1.2_f32, Color32::from_rgb(255, 210, 90));
            let clip = rect.expand(8.0);
            for p in world.nav.portal_points() {
                let sp = to_s(p[0], p[2]);
                if !clip.contains(sp) {
                    continue;
                }
                let r = 4.5_f32;
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        Pos2::new(sp.x, sp.y - r),
                        Pos2::new(sp.x + r, sp.y),
                        Pos2::new(sp.x, sp.y + r),
                        Pos2::new(sp.x - r, sp.y),
                    ],
                    portal_fill,
                    portal_stroke,
                ));
            }
        }
    }

    // 4. Dynamic Obstacles
    if layers.dynamic_obstacles {
        let fill = Color32::from_rgba_unmultiplied(235, 85, 45, 95);
        let stroke = Stroke::new(1.2_f32, Color32::from_rgb(255, 120, 70));
        for obs in &frame.dynamic_obstacles {
            let r = Rect::from_two_pos(to_s(obs.lo[0], obs.lo[2]), to_s(obs.hi[0], obs.hi[2]));
            if !rect.intersects(r) {
                continue;
            }
            painter.rect_filled(r, 0.0, fill);
            painter.rect_stroke(r, 0.0, stroke, StrokeKind::Inside);
        }
    }

    // 5. Active Route (Зафиксированный префикс vs динамический хвост + прыжки)
    let current_route = session.current_route();
    let deviation = current_route.and_then(|r| nearest_point_on_route(frame.player, r));
    if layers.route {
        if let Some(route) = current_route {
            let committed_col = Color32::from_rgb(70, 235, 130);
            let dynamic_col = Color32::from_rgb(250, 175, 55);
            let jump_col = Color32::from_rgb(255, 95, 45);
            for (i, w) in route.pts.windows(2).enumerate() {
                let a = to_s(w[0][0], w[0][2]);
                let b = to_s(w[1][0], w[1][2]);
                if !rect.intersects(Rect::from_two_pos(a, b)) {
                    continue;
                }
                let is_jump = route.jumps.get(i).copied().unwrap_or(false);
                if is_jump {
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

    // 6. След: пройденный (яркий, выделяем текущий route_version) + будущий (тусклый)
    if layers.trail && session.replay.frames.len() >= 2 {
        let cur_idx = session.cursor.min(session.replay.frames.len() - 1);
        let cur_rv = frame.route_version;

        // Будущий след (cursor..end)
        if state.show_future_trail && cur_idx + 1 < session.replay.frames.len() {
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
        for w in session.replay.frames[..=cur_idx].windows(2) {
            let a = to_s(w[0].player[0], w[0].player[2]);
            let b = to_s(w[1].player[0], w[1].player[2]);
            if rect.intersects(Rect::from_two_pos(a, b)) {
                let stroke = if w[1].route_version == cur_rv {
                    active_stroke
                } else {
                    old_stroke
                };
                painter.line_segment([a, b], stroke);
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

    // Призрак Counterfactual Rollout / Mission Benchmark Rollout (маршрут + траектория)
    if layers.rollout_ghost {
        if let Some(rollout) = &session.rollout {
            // Перестроенные маршруты симуляции (ярко-голубой)
            let sim_route_stroke = Stroke::new(2.0_f32, Color32::from_rgb(55, 225, 255));
            for pr in &rollout.planned_routes {
                for w in pr.pts.windows(2) {
                    let a = to_s(w[0][0], w[0][2]);
                    let b = to_s(w[1][0], w[1][2]);
                    if rect.intersects(Rect::from_two_pos(a, b)) {
                        painter.line_segment([a, b], sim_route_stroke);
                    }
                }
            }
            if rollout.frames.len() >= 2 {
                let ghost_stroke = Stroke::new(2.0_f32, Color32::from_rgb(235, 95, 235));
                for w in rollout.frames.windows(2) {
                    let a = to_s(w[0].player[0], w[0].player[2]);
                    let b = to_s(w[1].player[0], w[1].player[2]);
                    if rect.intersects(Rect::from_two_pos(a, b)) {
                        painter.line_segment([a, b], ghost_stroke);
                    }
                }
            }
        }
    }

    // 7. Позиция бота + конус взгляда + маркер призрака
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

    if layers.rollout_ghost {
        if let Some(rf) = session.rollout_frame_at_cursor() {
            let g_scr = to_s(rf.player[0], rf.player[2]);
            painter.circle_filled(g_scr, 4.5, Color32::from_rgb(235, 95, 235));
            painter.circle_stroke(g_scr, 4.5, Stroke::new(1.2_f32, Color32::WHITE));
        }
    }

    painter.circle_filled(p_scr, 5.2, Color32::from_rgb(255, 85, 85));
    painter.circle_stroke(p_scr, 5.2, Stroke::new(1.4_f32, Color32::WHITE));

    draw_2d_overlays(
        &painter,
        rect,
        view.zoom,
        deviation.map(|(_, d)| d),
        session.rollout.is_some() && layers.rollout_ghost,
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
}

//! Интерактивная панель 2D Navigation Mesh с диагностическими слоями и синхронным click-to-seek
//! для `wf-replay` (Ticket #34, ADR-0009).
#![allow(dead_code)]

use crate::replay::ReplaySession;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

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
    pub show_route: bool,
    pub show_portals: bool,
    pub show_off_mesh: bool,
    pub show_dynamic: bool,
    pub show_trail: bool,
    pub show_view_cone: bool,
    pub show_rollout: bool,
}

impl Default for Map2DState {
    fn default() -> Self {
        Self {
            follow: true,
            zoom: 8.0,
            pan: [0.0, 0.0],
            color_mode: ColorMode2D::Elevation,
            show_route: true,
            show_portals: true,
            show_off_mesh: true,
            show_dynamic: true,
            show_trail: true,
            show_view_cone: true,
            show_rollout: true,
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
        Color32::from_rgba_unmultiplied(r, g, b, 92),
        Color32::from_rgba_unmultiplied(r.saturating_add(30), g.saturating_add(30), b.saturating_add(30), 135),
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
        Color32::from_rgba_unmultiplied(r, g, b, 95),
        Color32::from_rgba_unmultiplied(r.saturating_add(32), g.saturating_add(32), b.saturating_add(32), 140),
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

pub fn draw_2d_navmesh(ui: &mut egui::Ui, state: &mut Map2DState, session: &mut ReplaySession) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        ui.checkbox(&mut state.follow, "Follow");
        ui.separator();
        ui.selectable_value(&mut state.color_mode, ColorMode2D::Elevation, "Y");
        ui.selectable_value(&mut state.color_mode, ColorMode2D::Tile, "Tile");
        ui.separator();
        ui.toggle_value(&mut state.show_route, "Route");
        ui.toggle_value(&mut state.show_portals, "Portals");
        ui.toggle_value(&mut state.show_off_mesh, "Off-Mesh");
        ui.toggle_value(&mut state.show_dynamic, "DynObs");
        ui.toggle_value(&mut state.show_trail, "Trail");
        ui.toggle_value(&mut state.show_view_cone, "Cone");
        ui.toggle_value(&mut state.show_rollout, "Ghost");
    });

    let avail = ui.available_size();
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(avail.x.max(120.0), avail.y.max(120.0)),
        Sense::click_and_drag(),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, Color32::from_rgb(16, 20, 26));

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

        // 2. Off-Mesh Links (Parkour Links = cyan, teleports = purple)
        if state.show_off_mesh {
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

        // 3. Tile Portals (orange-gold diamonds)
        if state.show_portals {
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

    // 4. Dynamic Obstacles (translucent red/orange XZ rectangles)
    if state.show_dynamic {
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

    // 5. Active Route (Committed Prefix vs Dynamic Tail + jump highlights)
    if state.show_route {
        if let Some(route) = session.current_route() {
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
                    painter.line_segment([a, b], Stroke::new(3.0_f32, jump_col));
                    let mid = Pos2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
                    painter.circle_filled(mid, 2.5, Color32::from_rgb(255, 220, 140));
                } else {
                    let is_committed = i + 1 < route.committed_prefix_len;
                    let col = if is_committed { committed_col } else { dynamic_col };
                    painter.line_segment([a, b], Stroke::new(2.2_f32, col));
                }
            }
            if let Some(stop) = route.stop {
                let sp = to_s(stop[0], stop[2]);
                if rect.expand(8.0).contains(sp) {
                    painter.circle_stroke(sp, 5.5, Stroke::new(1.5_f32, Color32::from_rgb(255, 215, 70)));
                }
            }
        }
    }

    // 6. Recorded trajectory trail + Counterfactual Rollout ghost trail
    if state.show_trail && session.replay.frames.len() >= 2 {
        let trail_stroke = Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(215, 175, 70, 175));
        for w in session.replay.frames.windows(2) {
            let a = to_s(w[0].player[0], w[0].player[2]);
            let b = to_s(w[1].player[0], w[1].player[2]);
            if rect.intersects(Rect::from_two_pos(a, b)) {
                painter.line_segment([a, b], trail_stroke);
            }
        }
    }
    if state.show_rollout {
        if let Some(rollout) = &session.rollout {
            // Новый перестроенный маршрут симуляции (голубой) для сравнения со старым записанным (зелёный)
            let sim_route_stroke = Stroke::new(2.2_f32, Color32::from_rgb(55, 225, 255));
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
                let ghost_stroke = Stroke::new(2.0_f32, Color32::from_rgb(245, 75, 225));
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

    // 7. Bot position + view cone + rollout ghost marker
    let p_scr = to_s(frame.player[0], frame.player[2]);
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

    if state.show_rollout {
        if let Some(rf) = session.rollout_frame_at_cursor() {
            let g_scr = to_s(rf.player[0], rf.player[2]);
            painter.circle_filled(g_scr, 4.5, Color32::from_rgb(245, 75, 225));
            painter.circle_stroke(g_scr, 4.5, Stroke::new(1.2_f32, Color32::WHITE));
        }
    }

    painter.circle_filled(p_scr, 5.0, Color32::from_rgb(255, 85, 85));
    painter.circle_stroke(p_scr, 5.0, Stroke::new(1.2_f32, Color32::WHITE));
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

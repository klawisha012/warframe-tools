//! Standalone native **Run Replay** 3D viewer (`wf-replay`, ADR-0009 & ADR-0017).

pub use wf_replay::{replay, scene};
pub mod geometry {
    pub use wf_spatial::physx::*;
}

mod navmesh_overlay;
mod replay_3d;
mod replay_inspector;

use eframe::egui::{self, Color32, CornerRadius, Key, Stroke, Vec2};
use replay::{InspectedShape, LayerVisibility, ReplayEntry, ReplaySession, ReplayStore, SharedLayers};
use replay_3d::{CameraMode, Viewport3DState};
use std::path::PathBuf;
use wf_spatial::level_render::LayerKind;

type InspectedKey = (usize, LayerKind, [u32; 3]);

fn inspected_key(ins: Option<InspectedShape>) -> Option<InspectedKey> {
    ins.map(|i| (i.meta.idx, i.meta.layer, i.world_pos.map(f32::to_bits)))
}

fn sync_layer_visibility(
    layer_vis: &mut LayerVisibility,
    layers: &mut SharedLayers,
    view_3d: &mut Viewport3DState,
) {
    layers.dynamic_obstacles = layer_vis.dynamic_obstacles;
    view_3d.layer_vis = *layer_vis;
}

fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = Color32::from_rgb(17, 21, 29);
    visuals.window_fill = Color32::from_rgb(20, 25, 35);
    visuals.extreme_bg_color = Color32::from_rgb(12, 15, 22);
    visuals.faint_bg_color = Color32::from_rgb(24, 30, 42);
    visuals.selection.bg_fill = Color32::from_rgb(38, 102, 178);
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::from_rgb(110, 185, 255));
    visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(22, 27, 38);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(38, 47, 64));
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(28, 35, 48);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(46, 57, 76));
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(38, 48, 66);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(76, 104, 146));
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
    visuals.widgets.active.bg_fill = Color32::from_rgb(46, 98, 168);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(7.0, 5.0);
    style.spacing.button_padding = Vec2::new(8.0, 3.5);
    ctx.set_style(style);
}

struct ReplayApp {
    store: ReplayStore,
    entries: Vec<ReplayEntry>,
    session: Option<ReplaySession>,
    status: String,
    last_frame_time: std::time::Instant,
    layers: SharedLayers,
    layer_vis: LayerVisibility,
    show_side_panel: bool,
    view_3d: Viewport3DState,
}

impl ReplayApp {
    fn new(initial_target: Option<String>) -> Self {
        let store = ReplayStore::default_store();
        let entries = store.list();
        let mut app = Self {
            store,
            entries,
            session: None,
            status: String::new(),
            last_frame_time: std::time::Instant::now(),
            layers: SharedLayers::default(),
            layer_vis: LayerVisibility::default(),
            show_side_panel: true,
            view_3d: Viewport3DState::default(),
        };
        app.sync_layers();
        match app.store.resolve_target(initial_target.as_deref()) {
            Ok(p) => app.open_path(&p),
            Err(e) => app.status = e,
        }
        app
    }

    fn sync_layers(&mut self) {
        sync_layer_visibility(&mut self.layer_vis, &mut self.layers, &mut self.view_3d);
    }

    fn refresh_entries(&mut self) {
        self.entries = self.store.list();
    }

    fn open_path(&mut self, path: &PathBuf) {
        match ReplayStore::load(path) {
            Ok(loaded) => {
                self.status = format!(
                    "Загружен {} ({} кадр., {:.1} с)",
                    loaded.meta.id,
                    loaded.frames.len(),
                    loaded.meta.duration_s
                );
                self.session = Some(ReplaySession::new(loaded));
                self.view_3d.reset_for_new_replay();
            }
            Err(e) => {
                self.status = format!("Ошибка загрузки {}: {e}", path.display());
            }
        }
    }

    fn draw_toolbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong("wf-replay");
                ui.separator();
                let current_label = self
                    .session
                    .as_ref()
                    .map(|s| format!("{} ({:.1} с)", s.replay.meta.id, s.replay.meta.duration_s))
                    .unwrap_or_else(|| "Выбрать прогон…".into());
                let mut to_open: Option<PathBuf> = None;
                egui::ComboBox::from_id_salt("run_picker")
                    .selected_text(current_label)
                    .width(280.0)
                    .show_ui(ui, |ui| {
                        for entry in &self.entries {
                            let pin_mark = if entry.meta.pinned { "★ " } else { "" };
                            let text = format!(
                                "{}{} [{}] · {:.1} с · {} к. · {}",
                                pin_mark,
                                entry.meta.id,
                                replay::format_utc_hms(entry.meta.started_ms),
                                entry.meta.duration_s,
                                entry.meta.frames,
                                entry.meta.stop_reason
                            );
                            if ui.selectable_label(false, text).clicked() {
                                to_open = Some(entry.path.clone());
                            }
                        }
                    });
                if let Some(p) = to_open {
                    self.open_path(&p);
                }
                if ui.button("Обновить").clicked() {
                    self.refresh_entries();
                }
                if let Some(sess) = &mut self.session {
                    let mut pinned = sess.replay.meta.pinned;
                    if ui.checkbox(&mut pinned, "Закрепить").changed()
                        && self.store.set_pinned(&sess.replay.meta.id, pinned).is_ok()
                    {
                        sess.replay.meta.pinned = pinned;
                        self.refresh_entries();
                    }
                }
                ui.separator();
                ui.toggle_value(&mut self.show_side_panel, "Инспектор")
                    .on_hover_text("Скрыть/показать панель инспектора (Tab)");
                ui.separator();
                ui.weak(&self.status);
            });

            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.weak("Слои:");
                ui.toggle_value(&mut self.layers.route, "Маршрут");
                ui.toggle_value(&mut self.layers.trail, "След");
                ui.toggle_value(&mut self.layers.deviation, "Отклонение");
                ui.toggle_value(&mut self.layers.arc_probes, "Дуги");
                ui.toggle_value(&mut self.layers.dynamic_targets, "Цели / NPC");
                ui.separator();
                ui.weak("Геометрия:");
                ui.toggle_value(&mut self.layer_vis.static_collision, "Static Collision");
                ui.toggle_value(&mut self.layer_vis.dynamic_obstacles, "Dynamic Obstacles");
                ui.toggle_value(&mut self.layer_vis.clipping_overlay, "Clipping (<0.45m / <0.75m)");
            });
            ui.add_space(2.0);
            egui::CollapsingHeader::new("NavMesh (Recast/Detour)")
                .default_open(false)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let s = &mut self.view_3d.navmesh_overlay.settings;
                        ui.toggle_value(&mut s.enabled, "Включить NavMesh")
                            .on_hover_text("Ленивое фоновое запекание Indoor NavMesh поверх Static World Collision (0 мс пока выкл.)");
                        ui.add_enabled_ui(s.enabled, |ui| {
                            ui.checkbox(&mut s.show_polys, "Полигоны");
                            ui.checkbox(&mut s.show_tile_grid, "Сетка тайлов");
                            ui.checkbox(&mut s.show_borders, "BorderEdge");
                            ui.checkbox(&mut s.show_links, "Parkour Links");
                            ui.checkbox(&mut s.show_ab_route, "A/B маршрут Detour");
                            ui.separator();
                            ui.checkbox(&mut s.allow_flight_3d, "Flight3D");
                            ui.checkbox(&mut s.allow_void_sling, "VoidSling");
                        });
                    });
                    if self.view_3d.navmesh_overlay.settings.enabled {
                        let st = self.view_3d.navmesh_overlay.stats;
                        let ab_str = if st.ab_found {
                            format!(
                                "A/B: {}µs{} · clips={}",
                                st.ab_us,
                                if st.ab_partial { " (partial)" } else { "" },
                                st.ab_clips
                            )
                        } else {
                            "A/B: —".to_owned()
                        };
                        ui.weak(format!(
                            "Тайлы: {}/{} · полигоны: {} · BorderEdge: {} · Parkour Links: {} · {}",
                            st.baked_tiles,
                            st.total_tiles,
                            st.poly_count,
                            st.border_count,
                            st.link_count,
                            ab_str
                        ));
                    }
                });
            self.sync_layers();
        });
    }
}

impl eframe::App for ReplayApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = std::time::Instant::now();
        let dt = (now - self.last_frame_time).as_secs_f32().min(0.1);
        self.last_frame_time = now;

        let kbd_free = !ctx.wants_keyboard_input();
        if kbd_free && ctx.input(|i| i.key_pressed(Key::Tab)) {
            self.show_side_panel = !self.show_side_panel;
        }

        if let Some(sess) = &mut self.session {
            if kbd_free {
                let shift = ctx.input(|i| i.modifiers.shift);
                let step = if shift { 10 } else { 1 };
                if ctx.input(|i| i.key_pressed(Key::Space)) {
                    sess.playing = !sess.playing;
                }
                if ctx.input(|i| i.key_pressed(Key::ArrowLeft)) {
                    sess.playing = false;
                    sess.step(-step);
                }
                if ctx.input(|i| i.key_pressed(Key::ArrowRight)) {
                    sess.playing = false;
                    sess.step(step);
                }
                if ctx.input(|i| i.key_pressed(Key::Home)) {
                    sess.playing = false;
                    sess.seek_frame(0);
                }
                if ctx.input(|i| i.key_pressed(Key::End)) {
                    sess.playing = false;
                    sess.seek_frame(sess.frame_count().saturating_sub(1));
                }
                if ctx.input(|i| i.key_pressed(Key::OpenBracket)) {
                    replay_inspector::jump_to_adjacent_event(sess, false);
                }
                if ctx.input(|i| i.key_pressed(Key::CloseBracket)) {
                    replay_inspector::jump_to_adjacent_event(sess, true);
                }
                if ctx.input(|i| i.key_pressed(Key::Num1)) {
                    self.view_3d.set_camera_mode(CameraMode::Follow, sess.current_frame());
                }
                if ctx.input(|i| i.key_pressed(Key::Num2)) {
                    self.view_3d.set_camera_mode(CameraMode::FreeFly, sess.current_frame());
                }
                if ctx.input(|i| i.key_pressed(Key::Num3)) {
                    self.view_3d.set_camera_mode(CameraMode::FirstPerson, sess.current_frame());
                }
                if ctx.input(|i| i.key_pressed(Key::R)) {
                    if let Some(frame) = sess.current_frame() {
                        self.view_3d.reset_camera(frame);
                    }
                }
            }
            sess.advance(dt);
            if sess.playing {
                ctx.request_repaint();
            }
        }

        self.draw_toolbar(ctx);

        egui::TopBottomPanel::bottom("timeline")
            .resizable(false)
            .min_height(90.0)
            .show(ctx, |ui| {
                if let Some(sess) = &mut self.session {
                    replay_inspector::draw_timeline(ui, sess);
                } else {
                    ui.weak("Прогон не загружен.");
                }
            });

        if self.show_side_panel {
            egui::SidePanel::left("inspector_panel")
                .resizable(true)
                .default_width(380.0)
                .min_width(300.0)
                .show(ctx, |ui| {
                    if let Some(sess) = &self.session {
                        replay_inspector::draw_inspector(ui, sess, &mut self.view_3d.inspected);
                    } else {
                        ui.weak("Инспектор кадра");
                    }
                });
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            if let Some(sess) = &self.session {
                let before_3d = inspected_key(self.view_3d.inspected);
                replay_3d::draw_3d_viewport(ui, &mut self.view_3d, &self.layers, sess);
                if inspected_key(self.view_3d.inspected) != before_3d {
                    ctx.request_repaint();
                }
            } else {
                ui.centered_and_justified(|ui| {
                    ui.weak("Выберите прогон сверху.");
                });
            }
        });
    }
}

fn main() -> eframe::Result<()> {
    let target = std::env::args().nth(1);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("wf-replay — Просмотрщик прогонов Warframe")
            .with_inner_size([1560.0, 940.0]),
        depth_buffer: 24,
        ..Default::default()
    };
    eframe::run_native(
        "wf-replay",
        options,
        Box::new(move |cc| {
            apply_theme(&cc.egui_ctx);
            Ok(Box::new(ReplayApp::new(target)))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_layer_visibility_syncs_dynamic_obstacles_and_3d() {
        let mut vis = LayerVisibility {
            static_collision: false,
            sight_geometry: true,
            visual_static: false,
            heightfield: false,
            dynamic_obstacles: false,
            clipping_overlay: false,
        };
        let mut layers = SharedLayers::default();
        let mut view_3d = Viewport3DState::default();

        sync_layer_visibility(&mut vis, &mut layers, &mut view_3d);

        assert!(!vis.is_visible(LayerKind::StaticCollision));
        assert!(vis.is_visible(LayerKind::SightGeometry));
        assert!(!layers.dynamic_obstacles);
        assert_eq!(view_3d.layer_vis, vis);
    }
}

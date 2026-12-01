//! Standalone native **Run Replay** 2D/3D viewer (`wf-replay`, ADR-0009 & ADR-0017).

pub use wf_proto as dev_proto;
pub use wf_replay::{replay, scene};
pub mod geometry {
    pub use wf_spatial::physx::*;
}
pub mod nav {
    pub use wf_spatial::navmesh::*;
    pub use wf_spatial::off_mesh::*;
}

mod replay_2d;
mod replay_3d;
mod replay_inspector;

use eframe::egui::{self, Color32, CornerRadius, Key, Stroke, Vec2};
use replay::{InspectedShape, LayerVisibility, ReplayEntry, ReplaySession, ReplayStore, SharedLayers};
use replay_2d::Map2DState;
use replay_3d::Viewport3DState;
use std::path::PathBuf;
use wf_spatial::level_render::LayerKind;

type InspectedKey = (usize, LayerKind, [u32; 3]);

fn inspected_key(ins: Option<InspectedShape>) -> Option<InspectedKey> {
    ins.map(|i| (i.meta.idx, i.meta.layer, i.world_pos.map(f32::to_bits)))
}

fn sync_layer_visibility(
    layer_vis: LayerVisibility,
    layers: &mut SharedLayers,
    map_2d: &mut Map2DState,
    view_3d: &mut Viewport3DState,
) {
    layers.navmesh = layer_vis.navmesh;
    layers.dynamic_obstacles = layer_vis.dynamic_obstacles;
    map_2d.layer_vis = layer_vis;
    view_3d.layer_vis = layer_vis;
}

fn propagate_inspected_change(
    master: &mut Option<InspectedShape>,
    before: Option<InspectedKey>,
    from_view: Option<InspectedShape>,
    other_view: &mut Option<InspectedShape>,
) -> bool {
    if inspected_key(from_view) != before {
        *master = from_view;
        *other_view = from_view;
        true
    } else {
        false
    }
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
    inspected: Option<InspectedShape>,
    map_2d: Map2DState,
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
            inspected: None,
            map_2d: Map2DState::default(),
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
        sync_layer_visibility(self.layer_vis, &mut self.layers, &mut self.map_2d, &mut self.view_3d);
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
                self.map_2d.invalidate_cache();
                self.map_2d.y_filter = None;
                self.view_3d.inspected = None;
                self.inspected = None;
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
                    if !sess.replay.is_legacy_scene {
                        let mut pinned = sess.replay.meta.pinned;
                        if ui.checkbox(&mut pinned, "Закрепить").changed()
                            && self.store.set_pinned(&sess.replay.meta.id, pinned).is_ok()
                        {
                            sess.replay.meta.pinned = pinned;
                            self.refresh_entries();
                        }
                    }
                }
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
                ui.toggle_value(&mut self.layers.off_mesh, "Паркур-связи");
                ui.toggle_value(&mut self.layers.interactive_barriers, "Барьеры");
                ui.toggle_value(&mut self.layers.arc_probes, "Дуги");
            });

            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.weak("Геометрия:");
                ui.toggle_value(&mut self.layer_vis.static_collision, "Static World Collision");
                ui.toggle_value(&mut self.layer_vis.sight_geometry, "Sight Geometry");
                ui.toggle_value(&mut self.layer_vis.visual_static, "Visual Static Geometry");
                ui.toggle_value(&mut self.layer_vis.heightfield, "HeightField");
                ui.toggle_value(&mut self.layer_vis.navmesh, "Navigation Mesh");
                ui.toggle_value(&mut self.layer_vis.dynamic_obstacles, "Dynamic Obstacles");
                ui.toggle_value(&mut self.layer_vis.clearance_field, "Clearance Field");
                ui.toggle_value(&mut self.layer_vis.clipping_overlay, "Clipping (<0.45m / <0.75m)");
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

        if let Some(sess) = &mut self.session {
            if ctx.input(|i| i.key_pressed(Key::Space)) {
                sess.playing = !sess.playing;
            }
            if ctx.input(|i| i.key_pressed(Key::ArrowLeft)) {
                sess.playing = false;
                sess.step(-1);
            }
            if ctx.input(|i| i.key_pressed(Key::ArrowRight)) {
                sess.playing = false;
                sess.step(1);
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

        egui::SidePanel::left("left_column")
            .resizable(true)
            .default_width(470.0)
            .min_width(340.0)
            .show(ctx, |ui| {
                let total_h = ui.available_height();
                let top_h = (total_h * 0.48).max(190.0);
                ui.allocate_ui(Vec2::new(ui.available_width(), top_h), |ui| {
                    if let Some(sess) = &mut self.session {
                        self.map_2d.inspected = self.inspected;
                        let before_2d = inspected_key(self.map_2d.inspected);
                        replay_2d::draw_2d_navmesh(ui, &mut self.map_2d, &self.layers, sess);
                        propagate_inspected_change(
                            &mut self.inspected,
                            before_2d,
                            self.map_2d.inspected,
                            &mut self.view_3d.inspected,
                        );
                    } else {
                        ui.weak("2D-карта");
                    }
                });
                ui.separator();
                if let Some(sess) = &self.session {
                    let before_ins = inspected_key(self.inspected);
                    replay_inspector::draw_inspector(ui, sess, &mut self.inspected);
                    if inspected_key(self.inspected) != before_ins {
                        self.map_2d.inspected = self.inspected;
                        self.view_3d.inspected = self.inspected;
                    }
                } else {
                    ui.weak("Инспектор кадра");
                }
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            if let Some(sess) = &self.session {
                self.view_3d.inspected = self.inspected;
                let before_3d = inspected_key(self.view_3d.inspected);
                replay_3d::draw_3d_viewport(ui, &mut self.view_3d, &self.layers, sess);
                if propagate_inspected_change(
                    &mut self.inspected,
                    before_3d,
                    self.view_3d.inspected,
                    &mut self.map_2d.inspected,
                ) {
                    ctx.request_repaint();
                }
            } else {
                ui.centered_and_justified(|ui| {
                    ui.weak("Выберите прогон сверху или передайте путь к .wfscene.");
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
    use wf_spatial::level_render::ShapeMeta;

    fn sample_inspected(idx: usize, layer: LayerKind, pos: [f32; 3]) -> InspectedShape {
        InspectedShape {
            meta: ShapeMeta {
                idx,
                layer,
                kind_name: "TriMesh",
                flags: 0x03,
                query0: 0x0000_0001,
                lo: [0.0, 0.0, 0.0],
                hi: [1.0, 2.0, 1.0],
            },
            clearance: Some(0.62),
            world_pos: pos,
        }
    }

    #[test]
    fn sync_layer_visibility_updates_shared_layers_2d_and_3d() {
        let vis = LayerVisibility {
            static_collision: false,
            sight_geometry: true,
            visual_static: false,
            heightfield: false,
            navmesh: false,
            dynamic_obstacles: false,
            clearance_field: true,
            clipping_overlay: false,
        };
        let mut layers = SharedLayers::default();
        let mut map_2d = Map2DState::default();
        let mut view_3d = Viewport3DState::default();

        sync_layer_visibility(vis, &mut layers, &mut map_2d, &mut view_3d);

        assert!(!layers.navmesh);
        assert!(!layers.dynamic_obstacles);
        assert_eq!(map_2d.layer_vis, vis);
        assert_eq!(view_3d.layer_vis, vis);
    }

    #[test]
    fn propagate_inspected_change_syncs_bidirectionally_and_clears() {
        let mut master = None;
        let mut other = None;

        // 2D picks a shape -> master and 3D receive it
        let hit_a = Some(sample_inspected(7, LayerKind::StaticCollision, [1.0, 2.0, 3.0]));
        assert!(propagate_inspected_change(&mut master, inspected_key(None), hit_a, &mut other));
        assert_eq!(inspected_key(master), inspected_key(hit_a));
        assert_eq!(inspected_key(other), inspected_key(hit_a));

        // Unchanged view does not trigger repaint
        assert!(!propagate_inspected_change(
            &mut master,
            inspected_key(hit_a),
            hit_a,
            &mut other,
        ));

        // 3D picks a different shape -> master and 2D receive it
        let hit_b = Some(sample_inspected(12, LayerKind::VisualStatic, [4.0, 5.0, 6.0]));
        assert!(propagate_inspected_change(
            &mut master,
            inspected_key(hit_a),
            hit_b,
            &mut other,
        ));
        assert_eq!(inspected_key(master), inspected_key(hit_b));
        assert_eq!(inspected_key(other), inspected_key(hit_b));

        // Clearing selection propagates None
        assert!(propagate_inspected_change(
            &mut master,
            inspected_key(hit_b),
            None,
            &mut other,
        ));
        assert!(master.is_none());
        assert!(other.is_none());
    }
}

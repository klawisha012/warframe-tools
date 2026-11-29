//! Автономный просмотрщик **Run Replay** и `.wfscene` (`wf-replay`, ADR-0009).
//! Компоновка: сверху тулбар и единая полоса слоёв, слева сверху 2D-карта, слева снизу Инспектор кадра,
//! справа 3D OpenGL-вьюпорт (`glow`), внизу синхронизированный таймлайн.

#[path = "../cache.rs"]
mod cache;
#[path = "../dev_proto.rs"]
mod dev_proto;
#[path = "../geometry.rs"]
mod geometry;
#[path = "../mpc.rs"]
mod mpc;
#[allow(dead_code)]
#[path = "../nav.rs"]
mod nav;
#[path = "../recording.rs"]
mod recording;
#[path = "../replay.rs"]
mod replay;
#[path = "../replay_2d.rs"]
mod replay_2d;
#[path = "../replay_3d.rs"]
mod replay_3d;
#[path = "../replay_inspector.rs"]
mod replay_inspector;
#[path = "../rollout.rs"]
mod rollout;
#[path = "../scene.rs"]
mod scene;
#[path = "../vitals.rs"]
mod vitals;
#[path = "../walk_core.rs"]
mod walk_core;

use eframe::egui::{self, Color32, CornerRadius, Key, Stroke, Vec2};
use replay::{
    CounterfactualRollout, InspectedShape, LayerVisibility, ReplayEntry, ReplaySession,
    ReplayStore, RolloutEntry, SharedLayers,
};
use replay_2d::Map2DState;
use replay_3d::Viewport3DState;
use rollout::RoutePlanMode;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use wf_nav::level_render::LayerKind;

type InspectedKey = (usize, LayerKind, [u32; 3]);

fn clone_replay_for_rollout(src: &replay::LoadedReplay) -> replay::LoadedReplay {
    let worlds = src
        .worlds
        .iter()
        .map(|w| scene::SceneDump {
            name: w.name.clone(),
            tile_id: w.tile_id.clone(),
            incident_kind: w.incident_kind.clone(),
            ts_ms: w.ts_ms,
            player: w.player,
            matrix: w.matrix,
            phase: w.phase.clone(),
            nav: w.nav.clone(),
            collision: w.collision.clone(),
            view: None,
            visual: None,
            route_pts: w.route_pts.clone(),
            route_jumps: w.route_jumps.clone(),
            stop: w.stop,
            trace_samples: Vec::new(),
            dynamic_obstacles: w.dynamic_obstacles.clone(),
            interactive_barriers: w.interactive_barriers.clone(),
        })
        .collect();
    replay::LoadedReplay {
        meta: src.meta.clone(),
        path: src.path.clone(),
        is_legacy_scene: src.is_legacy_scene,
        worlds,
        routes: src.routes.clone(),
        frames: src.frames.clone(),
        events: Vec::new(),
    }
}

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
    rollouts: Vec<RolloutEntry>,
    session: Option<ReplaySession>,
    status: String,
    last_frame_time: std::time::Instant,
    layers: SharedLayers,
    layer_vis: LayerVisibility,
    inspected: Option<InspectedShape>,
    map_2d: Map2DState,
    view_3d: Viewport3DState,
    compare_rollout: bool,
    sim_duration_s: f32,
    route_mode: RoutePlanMode,
    pending_rollout: Option<Receiver<Result<CounterfactualRollout, String>>>,
}

impl ReplayApp {
    fn new(initial_target: Option<String>) -> Self {
        let store = ReplayStore::default_store();
        let entries = store.list();
        let mut app = Self {
            store,
            entries,
            rollouts: Vec::new(),
            session: None,
            status: String::new(),
            last_frame_time: std::time::Instant::now(),
            layers: SharedLayers::default(),
            layer_vis: LayerVisibility::default(),
            inspected: None,
            map_2d: Map2DState::default(),
            view_3d: Viewport3DState::default(),
            compare_rollout: false,
            sim_duration_s: 10.0,
            route_mode: RoutePlanMode::ReplanCurrent,
            pending_rollout: None,
        };
        app.sync_layers();
        let target = app.store.resolve_target(initial_target.as_deref());
        match target {
            Ok(p) => app.open_path(&p),
            Err(e) => app.status = e,
        }
        app
    }

    fn sync_layers(&mut self) {
        sync_layer_visibility(
            self.layer_vis,
            &mut self.layers,
            &mut self.map_2d,
            &mut self.view_3d,
        );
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
                self.rollouts = if path.is_dir() {
                    ReplayStore::list_rollouts(path)
                } else {
                    Vec::new()
                };
                self.session = Some(ReplaySession::new(loaded));
                self.map_2d.invalidate_cache();
                self.map_2d.y_filter = None;
                self.view_3d.inspected = None;
                self.inspected = None;
                self.pending_rollout = None;
                self.compare_rollout = false;
            }
            Err(e) => {
                self.status = format!("Ошибка загрузки {}: {e}", path.display());
            }
        }
    }

    fn trigger_rollout(&mut self, full_mission: bool) {
        let Some(sess) = &self.session else { return };
        if sess.frame_count() == 0 {
            return;
        }
        let loaded = clone_replay_for_rollout(&sess.replay);
        let start_idx = sess.cursor;
        let max_s = self.sim_duration_s;
        let mode = self.route_mode;
        let (tx, rx) = mpsc::channel();
        self.pending_rollout = Some(rx);
        self.status = if full_mission {
            format!("Симуляция миссии ({})…", mode.as_str())
        } else {
            format!("Симуляция от кадра {} ({})…", start_idx + 1, mode.as_str())
        };
        let spawn_res = std::thread::Builder::new()
            .name("wf-rollout".into())
            .stack_size(16 * 1024 * 1024)
            .spawn(move || {
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let phys = recording::load_profile(&recording::profile_key(&loaded.meta.loadout));
                    let tp = dev_proto::TuneParams::default();
                    if full_mission {
                        rollout::run_mission_benchmark_rollout(&loaded, mode, tp, phys)
                    } else {
                        rollout::run_counterfactual_rollout_ex(&loaded, start_idx, max_s, mode, tp, phys)
                    }
                }))
                .unwrap_or_else(|payload| {
                    let msg = payload
                        .downcast_ref::<&str>()
                        .copied()
                        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                        .unwrap_or("неизвестная паника");
                    Err(format!("Паника симуляции: {msg}"))
                });
                let _ = tx.send(res);
            });
        if let Err(e) = spawn_res {
            self.pending_rollout = None;
            self.status = format!("Не удалось запустить поток симуляции: {e}");
        }
    }

    fn poll_rollout(&mut self) {
        let Some(rx) = &self.pending_rollout else { return };
        match rx.try_recv() {
            Ok(Ok(rollout)) => {
                let n = rollout.frames.len();
                let dur = rollout.duration_s;
                let reached = if rollout.reached { "да" } else { "нет" };
                if let Some(sess) = &mut self.session {
                    sess.rollout = Some(rollout);
                }
                self.compare_rollout = true;
                self.status = format!("Симуляция готова: {n} кадр. ({dur:.1} с, дошёл={reached})");
                self.pending_rollout = None;
            }
            Ok(Err(e)) => {
                self.status = format!("Ошибка симуляции: {e}");
                self.pending_rollout = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.status = "Симуляция прервана (поток завершился с ошибкой)".into();
                self.pending_rollout = None;
            }
        }
    }

    fn draw_toolbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            // Строка 1: выбор прогона, симуляция и статус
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
                    .width(260.0)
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
                let mut load_rollout_path: Option<PathBuf> = None;
                if !self.rollouts.is_empty() {
                    let active_roll = self
                        .session
                        .as_ref()
                        .and_then(|s| s.rollout.as_ref())
                        .map(|r| {
                            if r.name.is_empty() {
                                format!("live ({:.1} с)", r.total_gameplay_s)
                            } else {
                                format!("{} ({:.1} с)", r.name, r.total_gameplay_s)
                            }
                        })
                        .unwrap_or_else(|| "Симуляции…".into());
                    egui::ComboBox::from_id_salt("rollout_picker")
                        .selected_text(active_roll)
                        .width(170.0)
                        .show_ui(ui, |ui| {
                            for r in &self.rollouts {
                                let badge = if r.gate_passed { "PASS" } else { "FAIL" };
                                let txt = format!(
                                    "{} [{badge}] {:.1} с · {:.1} м/с · clips={}",
                                    r.name, r.total_gameplay_s, r.net_speed, r.wall_clips
                                );
                                if ui.selectable_label(false, txt).clicked() {
                                    load_rollout_path = Some(r.path.clone());
                                }
                            }
                        });
                }
                if let Some(rp) = load_rollout_path {
                    match ReplayStore::load_rollout(&rp) {
                        Ok(r) => {
                            let label = if r.name.is_empty() { "rollout".into() } else { r.name.clone() };
                            let dur = r.total_gameplay_s;
                            if let Some(sess) = &mut self.session {
                                sess.rollout = Some(r);
                            }
                            self.compare_rollout = true;
                            self.status = format!("Загружена симуляция {label} ({dur:.1} с)");
                        }
                        Err(e) => self.status = format!("Ошибка загрузки симуляции: {e}"),
                    }
                }
                let mode_label = match self.route_mode {
                    RoutePlanMode::ReplanCurrent => "Маршрут: Перестройка",
                    RoutePlanMode::Recorded => "Маршрут: Записанный",
                };
                if ui
                    .button(mode_label)
                    .on_hover_text("Переключить режим маршрута для симуляции")
                    .clicked()
                {
                    self.route_mode = match self.route_mode {
                        RoutePlanMode::ReplanCurrent => RoutePlanMode::Recorded,
                        RoutePlanMode::Recorded => RoutePlanMode::ReplanCurrent,
                    };
                }
                let can_sim = self.session.is_some() && self.pending_rollout.is_none();
                if ui
                    .add_enabled(can_sim, egui::Button::new("Симуляция миссии"))
                    .on_hover_text("Запустить Mission Benchmark Rollout по всему прогону")
                    .clicked()
                {
                    self.trigger_rollout(true);
                }
                if ui
                    .add_enabled(can_sim, egui::Button::new("Отсюда"))
                    .on_hover_text("Запустить короткую симуляцию от текущего кадра")
                    .clicked()
                {
                    self.trigger_rollout(false);
                }
                ui.add(
                    egui::DragValue::new(&mut self.sim_duration_s)
                        .range(2.0..=60.0)
                        .speed(0.5)
                        .suffix(" с"),
                );
                if self.session.as_ref().is_some_and(|s| s.rollout.is_some())
                    && ui.button("Сбросить призрака").clicked()
                {
                    if let Some(sess) = &mut self.session {
                        sess.rollout = None;
                    }
                    self.compare_rollout = false;
                }
                ui.separator();
                ui.weak(&self.status);
            });

            ui.add_space(2.0);
            // Строка 2: навигационные оверлеи для 2D и 3D
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.weak("Слои:");
                ui.toggle_value(&mut self.layers.route, "Маршрут")
                    .on_hover_text("Плановый маршрут (2D + 3D ленты)");
                ui.toggle_value(&mut self.layers.trail, "След")
                    .on_hover_text("Фактическая траектория бота (2D + 3D ленты)");
                ui.toggle_value(&mut self.layers.deviation, "Отклонение")
                    .on_hover_text("Связка от позиции бота до ближайшей точки маршрута");
                ui.toggle_value(&mut self.layers.portals, "Порталы")
                    .on_hover_text("Порталы переходов между тайлами");
                ui.toggle_value(&mut self.layers.off_mesh, "Паркур-связи")
                    .on_hover_text("Вне-сеточные паркур-переходы и телепорты (2D)");
                ui.toggle_value(&mut self.layers.interactive_barriers, "Барьеры")
                    .on_hover_text("Интерактивные барьеры, решётки и консоли (3D)");
                ui.toggle_value(&mut self.layers.arc_probes, "Дуги")
                    .on_hover_text("Проверки баллистических дуг прыжков (3D)");
                if self.session.as_ref().is_some_and(|s| s.rollout.is_some()) {
                    ui.toggle_value(&mut self.layers.rollout_ghost, "Призрак")
                        .on_hover_text("Траектория симуляции «Сейчас»");
                }
            });

            ui.add_space(2.0);
            // Строка 3: единая видимость 7 слоёв геометрии уровня + оверлей клиппинга (ADR-0011)
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.weak("Геометрия:");
                ui.toggle_value(&mut self.layer_vis.static_collision, "Static World Collision")
                    .on_hover_text("Физическая геометрия столкновений уровня (Static World Collision)");
                ui.toggle_value(&mut self.layer_vis.sight_geometry, "Sight Geometry")
                    .on_hover_text("Геометрия видимости/прицеливания (Sight Geometry)");
                ui.toggle_value(&mut self.layer_vis.visual_static, "Visual Static Geometry")
                    .on_hover_text("Дополнительная статическая декоративная геометрия уровня");
                ui.toggle_value(&mut self.layer_vis.heightfield, "HeightField")
                    .on_hover_text("Рельеф (PxHeightField) с пропуском дыр и градиентом высоты");
                ui.toggle_value(&mut self.layer_vis.navmesh, "Navigation Mesh")
                    .on_hover_text("Контуры и полигоны навигационной сетки");
                ui.toggle_value(&mut self.layer_vis.dynamic_obstacles, "Dynamic Obstacles")
                    .on_hover_text("Динамические препятствия (двери, колонны, платформы)");
                ui.toggle_value(&mut self.layer_vis.clearance_field, "Clearance Field")
                    .on_hover_text("Поле запаса до стен (Clearance Field)");
                ui.toggle_value(
                    &mut self.layer_vis.clipping_overlay,
                    "Clipping (<0.45m / <0.75m)",
                )
                .on_hover_text("Подсветка участков маршрута/следа с клиппингом (<0.45м) и тесным проходом (<0.75м)");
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
        self.poll_rollout();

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
            if sess.playing || self.pending_rollout.is_some() {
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
                    replay_inspector::draw_inspector(
                        ui,
                        sess,
                        &mut self.compare_rollout,
                        &mut self.inspected,
                    );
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
    use wf_nav::level_render::ShapeMeta;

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

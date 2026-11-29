//! Автономный просмотрщик **Run Replay** и `.wfscene` (`wf-replay`, ADR-0009).
//! Компоновка: сверху тулбар, слева сверху 2D Navigation Mesh, слева снизу Decision Inspector,
//! справа 3D OpenGL-вьюпорт (`glow`), внизу синхронизированный таймлайн-скраббер.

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
#[path = "../replay.rs"]
mod replay;
#[path = "../replay_2d.rs"]
mod replay_2d;
#[path = "../replay_3d.rs"]
mod replay_3d;
#[path = "../replay_inspector.rs"]
mod replay_inspector;
#[path = "../replay_sim.rs"]
mod replay_sim;
#[path = "../scene.rs"]
mod scene;
#[path = "../vitals.rs"]
mod vitals;
#[path = "../walk_core.rs"]
mod walk_core;

use eframe::egui::{self, Key, Vec2};
use replay::{CounterfactualRollout, ReplayEntry, ReplaySession, ReplayStore};
use replay_2d::Map2DState;
use replay_3d::Viewport3DState;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

struct ReplayApp {
    store: ReplayStore,
    entries: Vec<ReplayEntry>,
    session: Option<ReplaySession>,
    status: String,
    last_frame_time: std::time::Instant,
    map_2d: Map2DState,
    view_3d: Viewport3DState,
    compare_rollout: bool,
    sim_duration_s: f32,
    pending_rollout: Option<Receiver<Result<CounterfactualRollout, String>>>,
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
            map_2d: Map2DState::default(),
            view_3d: Viewport3DState::default(),
            compare_rollout: false,
            sim_duration_s: 10.0,
            pending_rollout: None,
        };
        let target = app.store.resolve_target(initial_target.as_deref());
        match target {
            Ok(p) => app.open_path(&p),
            Err(e) => app.status = e,
        }
        app
    }

    fn refresh_entries(&mut self) {
        self.entries = self.store.list();
    }

    fn open_path(&mut self, path: &PathBuf) {
        match ReplayStore::load(path) {
            Ok(loaded) => {
                self.status = format!(
                    "Loaded {} ({} frames, {:.1}s)",
                    loaded.meta.id,
                    loaded.frames.len(),
                    loaded.meta.duration_s
                );
                self.session = Some(ReplaySession::new(loaded));
                self.pending_rollout = None;
                self.compare_rollout = false;
            }
            Err(e) => {
                self.status = format!("Failed to load {}: {e}", path.display());
            }
        }
    }

    fn trigger_rollout(&mut self) {
        let Some(sess) = &self.session else { return };
        if sess.frame_count() == 0 {
            return;
        }
        let path = sess.replay.path.clone();
        let start_idx = sess.cursor;
        let max_s = self.sim_duration_s;
        let (tx, rx) = mpsc::channel();
        self.pending_rollout = Some(rx);
        self.status = format!("Simulating Counterfactual Rollout from frame {}…", start_idx + 1);
        std::thread::spawn(move || {
            let res = ReplayStore::load(&path)
                .and_then(|loaded| replay_sim::run_counterfactual_rollout(&loaded, start_idx, max_s));
            let _ = tx.send(res);
        });
    }

    fn poll_rollout(&mut self) {
        let Some(rx) = &self.pending_rollout else { return };
        match rx.try_recv() {
            Ok(Ok(rollout)) => {
                let n = rollout.frames.len();
                let dur = rollout.duration_s;
                let reached = rollout.reached;
                if let Some(sess) = &mut self.session {
                    sess.rollout = Some(rollout);
                }
                self.compare_rollout = true;
                self.status = format!("Rollout ready: {n} frames ({dur:.1}s, reached={reached})");
                self.pending_rollout = None;
            }
            Ok(Err(e)) => {
                self.status = format!("Rollout failed: {e}");
                self.pending_rollout = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.pending_rollout = None;
            }
        }
    }

    fn draw_toolbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.strong("wf-replay");
                ui.separator();
                let current_label = self
                    .session
                    .as_ref()
                    .map(|s| format!("{} ({:.1}s)", s.replay.meta.id, s.replay.meta.duration_s))
                    .unwrap_or_else(|| "Select Run Replay…".into());
                let mut to_open: Option<PathBuf> = None;
                egui::ComboBox::from_id_salt("run_picker")
                    .selected_text(current_label)
                    .width(260.0)
                    .show_ui(ui, |ui| {
                        for entry in &self.entries {
                            let pin_mark = if entry.meta.pinned { "[PIN] " } else { "" };
                            let text = format!(
                                "{}{} [{}] · {:.1}s · {}f · {}",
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
                if ui.button("Refresh").clicked() {
                    self.refresh_entries();
                }
                if let Some(sess) = &mut self.session {
                    if !sess.replay.is_legacy_scene {
                        let mut pinned = sess.replay.meta.pinned;
                        if ui.checkbox(&mut pinned, "Pinned").changed()
                            && self.store.set_pinned(&sess.replay.meta.id, pinned).is_ok()
                        {
                            sess.replay.meta.pinned = pinned;
                            self.refresh_entries();
                        }
                    }
                }
                ui.separator();
                let can_sim = self.session.is_some() && self.pending_rollout.is_none();
                if ui
                    .add_enabled(can_sim, egui::Button::new("Simulate from here"))
                    .clicked()
                {
                    self.trigger_rollout();
                }
                ui.add(
                    egui::DragValue::new(&mut self.sim_duration_s)
                        .range(2.0..=60.0)
                        .speed(0.5)
                        .suffix("s"),
                );
                if self.session.as_ref().is_some_and(|s| s.rollout.is_some())
                    && ui.button("Clear ghost").clicked()
                {
                    if let Some(sess) = &mut self.session {
                        sess.rollout = None;
                    }
                    self.compare_rollout = false;
                }
                ui.separator();
                ui.label(&self.status);
            });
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
            .min_height(84.0)
            .show(ctx, |ui| {
                if let Some(sess) = &mut self.session {
                    replay_inspector::draw_timeline(ui, sess);
                } else {
                    ui.label("No replay loaded.");
                }
            });

        egui::SidePanel::left("left_column")
            .resizable(true)
            .default_width(460.0)
            .min_width(320.0)
            .show(ctx, |ui| {
                let total_h = ui.available_height();
                let top_h = (total_h * 0.50).max(180.0);
                ui.allocate_ui(Vec2::new(ui.available_width(), top_h), |ui| {
                    if let Some(sess) = &mut self.session {
                        replay_2d::draw_2d_navmesh(ui, &mut self.map_2d, sess);
                    } else {
                        ui.label("2D Navigation Mesh");
                    }
                });
                ui.separator();
                if let Some(sess) = &self.session {
                    replay_inspector::draw_inspector(ui, sess, &mut self.compare_rollout);
                } else {
                    ui.label("Decision Frame Inspector");
                }
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            if let Some(sess) = &self.session {
                replay_3d::draw_3d_viewport(ui, &mut self.view_3d, sess);
            } else {
                ui.centered_and_justified(|ui| {
                    ui.label("Select a Run Replay or pass a .wfscene path to start.");
                });
            }
        });
    }
}

fn main() -> eframe::Result<()> {
    let target = std::env::args().nth(1);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("wf-replay — Warframe Bot Run Replay Viewer")
            .with_inner_size([1520.0, 920.0]),
        depth_buffer: 24,
        ..Default::default()
    };
    eframe::run_native(
        "wf-replay",
        options,
        Box::new(move |_cc| Ok(Box::new(ReplayApp::new(target)))),
    )
}

//! Панели **Decision Inspector** и синхронизированного **Timeline Scrubber** для `wf-replay` (Ticket #32, ADR-0009).
#![allow(dead_code)]

use crate::replay::{DecisionFrame, ReplaySession, TimelineEvent};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};

const SPEEDS: &[f32] = &[0.1, 0.25, 0.5, 1.0, 2.0, 4.0];

fn action_color(f: &DecisionFrame) -> Color32 {
    if f.stuck {
        Color32::from_rgb(235, 75, 75)
    } else if f.close_block {
        Color32::from_rgb(240, 155, 55)
    } else if f.aiming {
        Color32::from_rgb(220, 95, 220)
    } else if f.action.contains("BJ") || f.action.contains("Bullet") {
        Color32::from_rgb(75, 210, 130)
    } else if f.action.contains("Roll") || f.action.contains("Перекат") {
        Color32::from_rgb(80, 185, 245)
    } else if f.maneuver_phase == "Airborne" {
        Color32::from_rgb(120, 165, 245)
    } else {
        Color32::from_rgb(110, 125, 145)
    }
}

fn event_color(kind: &str) -> Color32 {
    match kind {
        "incident" => Color32::from_rgb(255, 65, 65),
        "stuck" => Color32::from_rgb(245, 110, 70),
        "close_block" => Color32::from_rgb(245, 180, 55),
        "route_rebuild" => Color32::from_rgb(90, 200, 255),
        "tile_change" => Color32::from_rgb(165, 125, 255),
        _ => Color32::from_rgb(190, 190, 190),
    }
}

fn format_keys(keys: [bool; 5]) -> String {
    let labels = ["W", "A", "S", "D", "Shift"];
    let active: Vec<&str> = keys
        .iter()
        .zip(labels)
        .filter_map(|(&on, lbl)| on.then_some(lbl))
        .collect();
    if active.is_empty() {
        "-".into()
    } else {
        active.join("+")
    }
}

/// Рисует панель **Decision Inspector** (левая нижняя панель `wf-replay`).
pub fn draw_inspector(ui: &mut egui::Ui, session: &ReplaySession, compare_rollout: &mut bool) {
    ui.horizontal(|ui| {
        ui.strong("Decision Inspector");
        if session.rollout.is_some() {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.checkbox(compare_rollout, "Compare Then vs Now");
            });
        }
    });
    ui.separator();

    let Some(f) = session.current_frame() else {
        ui.label("No frame selected.");
        return;
    };

    egui::ScrollArea::vertical().show(ui, |ui| {
        // Основные параметры кадра и фазы
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&f.action).strong().color(action_color(f)));
            ui.label("|");
            ui.monospace(format!("Phase: {}", if f.phase.is_empty() { "-" } else { &f.phase }));
            ui.label("|");
            ui.monospace(format!("Tile: {}", if f.tile_id.is_empty() { "-" } else { &f.tile_id }));
        });
        ui.monospace(format!(
            "Commitment: {} | Speed: {:.1} m/s | Grounded: {} | Stop: {:.1}m ({:.0}°)",
            if f.maneuver_phase.is_empty() { "-" } else { &f.maneuver_phase },
            f.speed,
            f.grounded,
            f.stop_dist,
            f.goal_angle_deg
        ));
        ui.monospace(format!(
            "Pos: ({:.2}, {:.2}, {:.2}) | Vel: ({:.1}, {:.1}, {:.1})",
            f.player[0], f.player[1], f.player[2], f.vel[0], f.vel[1], f.vel[2]
        ));

        // Флаги и клавиши
        ui.horizontal_wrapped(|ui| {
            let flag = |ui: &mut egui::Ui, name: &str, on: bool, warn: bool| {
                let color = if on {
                    if warn { Color32::from_rgb(245, 95, 80) } else { Color32::from_rgb(90, 215, 130) }
                } else {
                    Color32::from_rgb(130, 135, 145)
                };
                ui.label(RichText::new(format!("{name}={}", on as u8)).monospace().color(color));
            };
            flag(ui, "stuck", f.stuck, true);
            flag(ui, "close_block", f.close_block, true);
            flag(ui, "ceil_ok", f.ceil_ok, false);
            flag(ui, "arc_ok", f.arc_ok, false);
            ui.monospace(format!("| Keys: {}", format_keys(f.keys)));
        });
        ui.monospace(format!(
            "Clear: BJ={:.1}m Roll={:.1}m | Leg: #{} | Probes: {}",
            f.bj_clear,
            f.roll_clear,
            f.leg_idx,
            f.arc_probes.len()
        ));

        ui.add_space(4.0);
        ui.strong("Maneuver Planner");
        if f.candidates.is_empty() {
            ui.weak("No candidate telemetry in this frame.");
        } else {
            egui::Grid::new("maneuver_candidates_grid")
                .num_columns(4)
                .striped(true)
                .spacing([8.0, 2.0])
                .show(ui, |ui| {
                    ui.weak("Candidate");
                    ui.weak("State");
                    ui.weak("Δs/Δt");
                    ui.weak("Reason");
                    ui.end_row();
                    for c in &f.candidates {
                        let (color, state) = if c.chosen {
                            (Color32::from_rgb(80, 225, 125), "CHOSEN")
                        } else if c.feasible {
                            (Color32::from_rgb(175, 180, 190), "feasible")
                        } else {
                            (Color32::from_rgb(235, 90, 85), "rejected")
                        };
                        ui.label(RichText::new(&c.name).monospace().color(color));
                        ui.label(RichText::new(state).monospace().color(color));
                        ui.label(RichText::new(format!("{:.1}", c.progress_rate)).monospace().color(color));
                        ui.label(
                            RichText::new(if c.reject_reason.is_empty() { "-" } else { &c.reject_reason })
                                .monospace()
                                .color(color),
                        );
                        ui.end_row();
                    }
                });
        }

        ui.add_space(4.0);
        ui.strong("Camera Arbiter");
        ui.monospace(format!(
            "Owner: {} | Reason: {} | vel={:.1} accel={:.1}",
            if f.camera_owner.is_empty() { "-" } else { &f.camera_owner },
            if f.camera_reason.is_empty() { "-" } else { &f.camera_reason },
            f.cam_vel,
            f.cam_accel
        ));

        ui.add_space(4.0);
        ui.strong("Combat & Interactive Barrier");
        let target_str = f.combat_target.map_or_else(
            || "-".into(),
            |p| format!("({:.1}, {:.1}, {:.1})", p[0], p[1], p[2]),
        );
        let barrier_str = f.active_barrier.map_or_else(
            || "-".into(),
            |b| format!("{:?} @ ({:.1}, {:.1}, {:.1})", b.kind, b.pos[0], b.pos[1], b.pos[2]),
        );
        ui.monospace(format!(
            "Target: {} | Weapon: {} | Aiming: {}",
            target_str,
            if f.weapon_slot.is_empty() { "-" } else { &f.weapon_slot },
            f.aiming
        ));
        ui.monospace(format!("Barrier: {barrier_str}"));
        if !f.bj_reject.is_empty() || !f.aim_reject.is_empty() {
            ui.monospace(format!(
                "Rejects: BJ=[{}] Aim=[{}]",
                if f.bj_reject.is_empty() { "-" } else { &f.bj_reject },
                if f.aim_reject.is_empty() { "-" } else { &f.aim_reject }
            ));
        }

        ui.add_space(4.0);
        ui.strong("Active Route");
        if let Some(r) = session.current_route() {
            ui.monospace(format!(
                "Mode: {} | v{} (gen {}) | Reason: {} | Pts: {} (commit {})",
                if r.mode.is_empty() { "-" } else { &r.mode },
                r.version,
                r.generation,
                if r.rebuild_reason.is_empty() { "-" } else { &r.rebuild_reason },
                r.pts.len(),
                r.committed_prefix_len
            ));
        } else {
            ui.weak("No route snapshot.");
        }

        // Секция сравнения «Тогда vs Сейчас» при активном Counterfactual Rollout / Mission Benchmark Rollout
        if *compare_rollout {
            if let Some(roll) = &session.rollout {
                ui.add_space(6.0);
                ui.separator();
                let gate_col = if roll.gate_passed {
                    Color32::from_rgb(90, 225, 130)
                } else {
                    Color32::from_rgb(245, 95, 95)
                };
                ui.horizontal(|ui| {
                    ui.strong(format!(
                        "Rollout [{}] ({})",
                        if roll.name.is_empty() { "live" } else { &roll.name },
                        roll.route_mode
                    ));
                    ui.colored_label(gate_col, if roll.gate_passed { "GATE PASS" } else { "GATE FAIL" });
                });
                ui.monospace(format!(
                    "Gameplay: sim {:.1}s (move {:.1}s + ovh {:.1}s) vs rec {:.1}s | net {:.1} m/s",
                    roll.total_gameplay_s, roll.duration_s, roll.overhead_s, roll.recorded_gameplay_s, roll.net_speed
                ));
                ui.monospace(format!(
                    "Route:    sim {:.0}m ({} jumps) vs rec {:.0}m ({} jumps) | clips={} | cam_a={:.0}",
                    roll.route_length_m, roll.route_jumps, roll.recorded_route_length_m, roll.recorded_route_jumps,
                    roll.wall_clips, roll.cam_accel_max
                ));
                if !roll.gate_notes.is_empty() {
                    ui.colored_label(gate_col, format!("Gate: {}", roll.gate_notes.join(", ")));
                }
            }
            if let Some(now_f) = session.rollout_frame_at_cursor() {
                ui.add_space(4.0);
                ui.strong("Compare Then vs Now (Tick)");
                let d_pos = ((f.player[0] - now_f.player[0]).powi(2)
                    + (f.player[1] - now_f.player[1]).powi(2)
                    + (f.player[2] - now_f.player[2]).powi(2))
                .sqrt();
                ui.monospace(format!("Divergence: {d_pos:.2} m | ΔSpeed: {:+.1} m/s", now_f.speed - f.speed));
                egui::Grid::new("compare_then_now_grid")
                    .num_columns(3)
                    .striped(true)
                    .spacing([10.0, 2.0])
                    .show(ui, |ui| {
                        ui.weak("Field");
                        ui.weak("Then (Recorded)");
                        ui.weak("Now (Rollout)");
                        ui.end_row();

                        ui.monospace("Action");
                        ui.monospace(&f.action);
                        ui.monospace(&now_f.action);
                        ui.end_row();

                        ui.monospace("Phase");
                        ui.monospace(&f.maneuver_phase);
                        ui.monospace(&now_f.maneuver_phase);
                        ui.end_row();

                        ui.monospace("Speed");
                        ui.monospace(format!("{:.1} m/s", f.speed));
                        ui.monospace(format!("{:.1} m/s", now_f.speed));
                        ui.end_row();

                        ui.monospace("Clear BJ/Roll");
                        ui.monospace(format!("{:.1} / {:.1}", f.bj_clear, f.roll_clear));
                        ui.monospace(format!("{:.1} / {:.1}", now_f.bj_clear, now_f.roll_clear));
                        ui.end_row();

                        ui.monospace("Flags");
                        ui.monospace(format!("stuck={} blk={}", f.stuck as u8, f.close_block as u8));
                        ui.monospace(format!("stuck={} blk={}", now_f.stuck as u8, now_f.close_block as u8));
                        ui.end_row();

                        ui.monospace("Keys");
                        ui.monospace(format_keys(f.keys));
                        ui.monospace(format_keys(now_f.keys));
                        ui.end_row();

                        ui.monospace("Camera Arbiter");
                        ui.monospace(format!("{} ({})", f.camera_owner, f.camera_reason));
                        ui.monospace(format!("{} ({})", now_f.camera_owner, now_f.camera_reason));
                        ui.end_row();

                        let then_win = f.candidates.iter().find(|c| c.chosen)
                            .map_or("—".to_owned(), |c| format!("{} ({:.1})", c.name, c.progress_rate));
                        let now_win = now_f.candidates.iter().find(|c| c.chosen)
                            .map_or("—".to_owned(), |c| format!("{} ({:.1})", c.name, c.progress_rate));
                        ui.monospace("Planner Winner");
                        ui.monospace(then_win);
                        ui.monospace(now_win);
                        ui.end_row();

                        let then_rej: Vec<String> = f.candidates.iter().filter(|c| !c.feasible)
                            .map(|c| format!("{}:{}", c.name, c.reject_reason)).collect();
                        let now_rej: Vec<String> = now_f.candidates.iter().filter(|c| !c.feasible)
                            .map(|c| format!("{}:{}", c.name, c.reject_reason)).collect();
                        ui.monospace("Rejected");
                        ui.monospace(if then_rej.is_empty() { "—".into() } else { then_rej.join(", ") });
                        ui.monospace(if now_rej.is_empty() { "—".into() } else { now_rej.join(", ") });
                        ui.end_row();
                    });
            }
        }
    });
}

/// Рисует нижнюю панель **Timeline Scrubber**: кнопки воспроизведения, полосу фаз/действий,
/// кликабельные маркеры событий (`route_rebuild`, `stuck`, `close_block`, `tile_change`, `incident`) и слайдер.
pub fn draw_timeline(ui: &mut egui::Ui, session: &mut ReplaySession) {
    let total = session.frame_count();
    let total_ms = session.replay.frames.last().map_or(0, |f| f.t_ms);
    let cur_ms = session.current_frame().map_or(0, |f| f.t_ms);

    ui.horizontal(|ui| {
        if ui.button(if session.playing { "Pause" } else { "Play" }).clicked() {
            session.playing = !session.playing;
        }
        if ui.button("◀").clicked() {
            session.playing = false;
            session.step(-1);
        }
        if ui.button("▶").clicked() {
            session.playing = false;
            session.step(1);
        }

        ui.separator();
        ui.label("Speed:");
        for &spd in SPEEDS {
            let selected = (session.speed - spd).abs() < 1e-3;
            if ui.selectable_label(selected, format!("{spd}x")).clicked() {
                session.speed = spd;
            }
        }

        ui.separator();
        ui.monospace(format!(
            "Frame {}/{} | {:.2}s / {:.2}s",
            if total == 0 { 0 } else { session.cursor + 1 },
            total,
            cur_ms as f32 / 1000.0,
            total_ms as f32 / 1000.0
        ));
    });

    if total == 0 {
        return;
    }

    // Цветная полоса фаз/действий + кликабельные маркеры событий
    let strip_h = 22.0;
    let avail_w = ui.available_width().max(120.0);
    let (rect, strip_resp) = ui.allocate_exact_size(Vec2::new(avail_w, strip_h), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, Color32::from_rgb(24, 27, 34));

    let denom = (total - 1).max(1) as f32;
    let x_for_idx = |idx: usize| -> f32 {
        rect.left() + (idx as f32 / denom).clamp(0.0, 1.0) * rect.width()
    };

    // Полоса действий (сэмплируем до ~300 сегментов для быстрой отрисовки на длинных прогонах)
    let bins = total.min(300).max(1);
    let bin_w = rect.width() / bins as f32;
    for b in 0..bins {
        let idx = (b * total) / bins;
        let col = action_color(&session.replay.frames[idx]);
        let r = Rect::from_min_max(
            Pos2::new(rect.left() + b as f32 * bin_w, rect.top() + 8.0),
            Pos2::new(rect.left() + (b + 1) as f32 * bin_w + 0.5, rect.bottom() - 2.0),
        );
        painter.rect_filled(r, 0.0, col);
    }

    // Маркеры событий в верхней части полосы
    let mut clicked_event_idx: Option<usize> = None;
    let mut hovered_event: Option<&TimelineEvent> = None;
    let hover_pos = ui.input(|i| i.pointer.hover_pos());
    for ev in &session.replay.events {
        let x = x_for_idx(ev.frame_idx);
        let center = Pos2::new(x, rect.top() + 5.0);
        let col = event_color(&ev.kind);
        painter.circle_filled(center, 3.5, col);
        painter.line_segment([Pos2::new(x, rect.top() + 8.0), Pos2::new(x, rect.bottom())], Stroke::new(1.0_f32, col.gamma_multiply(0.7)));
        if let Some(hp) = hover_pos {
            if (hp.x - x).abs() <= 5.0 && hp.y >= rect.top() && hp.y <= rect.bottom() {
                hovered_event = Some(ev);
                if strip_resp.clicked() {
                    clicked_event_idx = Some(ev.frame_idx);
                }
            }
        }
    }
    if let Some(ev) = hovered_event {
        let tip = format!("{} @ {:.2}s (frame {}): {}", ev.kind, ev.t_ms as f32 / 1000.0, ev.frame_idx + 1, ev.detail);
        strip_resp.clone().on_hover_text(tip);
    }

    // Курсор текущей позиции
    let cur_x = x_for_idx(session.cursor);
    painter.line_segment(
        [Pos2::new(cur_x, rect.top()), Pos2::new(cur_x, rect.bottom())],
        Stroke::new(2.0_f32, Color32::WHITE),
    );

    if let Some(ev_idx) = clicked_event_idx {
        session.playing = false;
        session.seek_frame(ev_idx);
    } else if strip_resp.clicked() || strip_resp.dragged() {
        if let Some(pos) = strip_resp.interact_pointer_pos() {
            let frac = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            let idx = (frac * denom).round() as usize;
            session.playing = false;
            session.seek_frame(idx);
        }
    }

    // Слайдер по кадрам
    let mut idx = session.cursor;
    let max_idx = total - 1;
    let slider = egui::Slider::new(&mut idx, 0..=max_idx).show_value(false);
    if ui.add_sized([avail_w, 18.0], slider).changed() {
        session.playing = false;
        session.seek_frame(idx);
    }
}

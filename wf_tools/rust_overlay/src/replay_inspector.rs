//! Панели **Инспектор кадра** и синхронизированный **Таймлайн** для `wf-replay` (ADR-0009).
#![allow(dead_code)]

use crate::replay::{nearest_point_on_route, DecisionFrame, InspectedShape, ReplaySession, TimelineEvent};
use crate::replay_2d::deviation_color;
use eframe::egui::{self, Color32, CornerRadius, Margin, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use wf_nav::level_render::LayerKind;

const SPEEDS: &[f32] = &[0.1, 0.25, 0.5, 1.0, 2.0, 4.0];

fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::from_rgb(24, 30, 42))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(42, 52, 70)))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(9, 7))
}

fn action_color(f: &DecisionFrame) -> Color32 {
    if f.stuck {
        Color32::from_rgb(235, 75, 75)
    } else if f.close_block {
        Color32::from_rgb(240, 155, 55)
    } else if f.aiming {
        Color32::from_rgb(220, 95, 220)
    } else if f.action.contains("BJ") || f.action.contains("Bullet") {
        Color32::from_rgb(75, 215, 132)
    } else if f.action.contains("Roll") || f.action.contains("Перекат") {
        Color32::from_rgb(80, 185, 245)
    } else if f.maneuver_phase == "Airborne" {
        Color32::from_rgb(120, 165, 245)
    } else {
        Color32::from_rgb(125, 140, 162)
    }
}

const EVENT_STYLES: &[(&str, Color32, &str)] = &[
    ("incident", Color32::from_rgb(255, 68, 68), "Инцидент"),
    ("stuck", Color32::from_rgb(245, 115, 70), "Застревание"),
    ("close_block", Color32::from_rgb(245, 185, 55), "Упор в стену"),
    ("route_rebuild", Color32::from_rgb(90, 200, 255), "Перестройка"),
    ("tile_change", Color32::from_rgb(168, 128, 255), "Смена тайла"),
];

fn event_color(kind: &str) -> Color32 {
    EVENT_STYLES
        .iter()
        .find(|(k, _, _)| *k == kind)
        .map_or(Color32::from_rgb(190, 190, 190), |(_, c, _)| *c)
}

fn event_label_ru(kind: &str) -> &'static str {
    EVENT_STYLES
        .iter()
        .find(|(k, _, _)| *k == kind)
        .map_or("Событие", |(_, _, l)| *l)
}

fn translate_route_mode(mode: &str) -> String {
    match mode {
        "" => "—".into(),
        "static" => "Статический".into(),
        "dynamic" => "Динамический".into(),
        other => other.to_owned(),
    }
}

fn translate_reason(reason: &str) -> String {
    if reason.is_empty() {
        return "—".into();
    }
    match reason {
        "invalidation_off_corridor" | "off_corridor" => "Сход с коридора".into(),
        "invalidation_forward_blocked" | "forward_blocked" => "Путь перекрыт".into(),
        "invalidation_banned_link" | "banned_link" => "Заблокированная связь".into(),
        "phase_changed" => "Смена фазы".into(),
        "physx_surface_upgrade" => "Обновление PhysX".into(),
        "close_block" => "Упор в стену".into(),
        "low_ceiling" | "ceil" | "ceiling" => "Низкий потолок".into(),
        "arc_blocked" | "arc" => "Дуга перекрыта".into(),
        "cooldown" => "Перезарядка".into(),
        "airborne" => "В воздухе".into(),
        "goal_angle" | "angle" => "Большой угол".into(),
        "too_short" | "short_leg" => "Короткий отрезок".into(),
        "critical_parkour" => "Критичный паркур".into(),
        "combat_aim" => "Прицеливание в бою".into(),
        "navigation" => "Навигация".into(),
        "off_axis" => "Сход с оси маршрута".into(),
        "lat_drift" => "Сильный боковой снос".into(),
        "align" => "Нет выравнивания".into(),
        "align_combo" => "Угол велик для комбо".into(),
        "bj_clear" => "Мало места для BJ".into(),
        "combo_clear" => "Мало места для комбо".into(),
        "roll_clear" => "Мало места для переката".into(),
        "wait_align_bj" => "Ждёт выравнивания BJ".into(),
        "stop_near" => "Близко к цели".into(),
        "bj_cd" => "Перезарядка BJ".into(),
        "roll_cd" => "Перезарядка переката".into(),
        "roll_blocked" => "Перекат заблокирован".into(),
        other => other.to_owned(),
    }
}

fn translate_commitment(phase: &str) -> &str {
    match phase {
        "" => "—",
        "Grounded" => "На земле",
        "Airborne" => "В воздухе",
        "Committed" => "Зафиксирован",
        "Landing" => "Приземление",
        other => other,
    }
}

fn draw_pill(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32) {
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, fg.gamma_multiply(0.55)))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.5).strong().color(fg));
        });
}

fn draw_key_pills(ui: &mut egui::Ui, keys: [bool; 5]) {
    let labels = ["W", "A", "S", "D", "Shift"];
    for (&on, lbl) in keys.iter().zip(labels) {
        let (fg, bg) = if on {
            (Color32::from_rgb(235, 245, 255), Color32::from_rgb(46, 108, 178))
        } else {
            (Color32::from_rgb(100, 112, 130), Color32::from_rgb(20, 25, 34))
        };
        egui::Frame::new()
            .fill(bg)
            .stroke(Stroke::new(1.0_f32, fg.gamma_multiply(0.45)))
            .corner_radius(CornerRadius::same(3))
            .inner_margin(Margin::symmetric(5, 1))
            .show(ui, |ui| {
                ui.label(RichText::new(lbl).monospace().size(11.0).color(fg));
            });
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
        "—".into()
    } else {
        active.join("+")
    }
}

pub fn layer_display_name(layer: LayerKind) -> &'static str {
    match layer {
        LayerKind::StaticCollision => "Static World Collision",
        LayerKind::SightGeometry => "Sight Geometry",
        LayerKind::VisualStatic => "Visual Static Geometry",
        LayerKind::HeightField => "HeightField",
        LayerKind::NavMesh => "Navigation Mesh",
        LayerKind::DynamicObstacle => "Dynamic Obstacle",
        LayerKind::ClearanceField => "Clearance Field",
    }
}

pub fn clearance_badge(clearance: Option<f32>) -> (String, Color32) {
    match clearance {
        Some(c) if c < 0.45 => (format!("{c:.2} м"), Color32::from_rgb(245, 85, 85)),
        Some(c) if c < 0.75 => (format!("{c:.2} м"), Color32::from_rgb(245, 185, 55)),
        Some(c) => (format!("{c:.2} м"), Color32::from_rgb(85, 220, 135)),
        None => ("—".into(), Color32::from_rgb(135, 145, 162)),
    }
}

fn draw_inspected_shape_card(ui: &mut egui::Ui, inspected: &mut Option<InspectedShape>) {
    let Some(ins) = *inspected else { return };
    let mut clear_requested = false;
    card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.strong("Выбранная форма");
            draw_pill(
                ui,
                layer_display_name(ins.meta.layer),
                Color32::from_rgb(110, 220, 255),
                Color32::from_rgb(20, 48, 66),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button("×")
                    .on_hover_text("Снять выделение формы")
                    .clicked()
                {
                    clear_requested = true;
                }
            });
        });

        ui.add_space(2.0);
        let (clr_text, clr_col) = clearance_badge(ins.clearance);
        ui.horizontal_wrapped(|ui| {
            ui.monospace(format!("Примитив: {}", ins.meta.kind_name));
            ui.weak("·");
            ui.monospace(format!("flags: 0x{:02X}", ins.meta.flags));
            ui.weak("·");
            ui.monospace(format!("query[0]: 0x{:08X}", ins.meta.query0));
        });
        ui.horizontal_wrapped(|ui| {
            ui.monospace(format!("Y: {:.2} .. {:.2} м", ins.meta.lo[1], ins.meta.hi[1]));
            ui.weak("·");
            ui.weak("Clearance:");
            draw_pill(ui, &clr_text, clr_col, clr_col.gamma_multiply(0.16));
        });
        ui.weak(format!(
            "AABB: ({:.1}, {:.1}, {:.1}) .. ({:.1}, {:.1}, {:.1})",
            ins.meta.lo[0],
            ins.meta.lo[1],
            ins.meta.lo[2],
            ins.meta.hi[0],
            ins.meta.hi[1],
            ins.meta.hi[2],
        ));
    });
    if clear_requested {
        *inspected = None;
    }
}

/// Рисует панель **Инспектор кадра** (левая нижняя панель `wf-replay`).
pub fn draw_inspector(
    ui: &mut egui::Ui,
    session: &ReplaySession,
    compare_rollout: &mut bool,
    inspected: &mut Option<InspectedShape>,
) {
    ui.horizontal(|ui| {
        ui.strong("Инспектор кадра");
        if session.rollout.is_some() {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.checkbox(compare_rollout, "Тогда vs Сейчас");
            });
        }
    });
    ui.add_space(3.0);

    let Some(f) = session.current_frame() else {
        draw_inspected_shape_card(ui, inspected);
        ui.weak("Кадр не выбран.");
        return;
    };

    let route = session.current_route();
    let dev_m = route.and_then(|r| nearest_point_on_route(f.player, r)).map(|(_, d)| d);

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;

        draw_inspected_shape_card(ui, inspected);

        // Карточка 1: Сводка кадра, скорость, отклонение и клавиши
        card_frame().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let act_col = action_color(f);
                draw_pill(
                    ui,
                    if f.action.is_empty() { "—" } else { &f.action },
                    act_col,
                    act_col.gamma_multiply(0.16),
                );
                if let Some(d) = dev_m {
                    let dc = deviation_color(d);
                    draw_pill(ui, &format!("Откл.: {d:.2} м"), dc, dc.gamma_multiply(0.16));
                }
                let gnd_col = if f.grounded {
                    Color32::from_rgb(95, 210, 145)
                } else {
                    Color32::from_rgb(125, 175, 250)
                };
                draw_pill(
                    ui,
                    if f.grounded { "На земле" } else { "В воздухе" },
                    gnd_col,
                    gnd_col.gamma_multiply(0.14),
                );
            });

            ui.add_space(3.0);
            ui.horizontal_wrapped(|ui| {
                ui.monospace(format!("Скорость: {:.1} м/с", f.speed));
                ui.weak("·");
                ui.monospace(format!("Фаза: {}", if f.phase.is_empty() { "—" } else { &f.phase }));
                ui.weak("·");
                ui.monospace(format!("Манёвр: {}", translate_commitment(&f.maneuver_phase)));
            });
            ui.horizontal_wrapped(|ui| {
                ui.monospace(format!("До цели: {:.1} м ({:.0}°)", f.stop_dist, f.goal_angle_deg));
                ui.weak("·");
                ui.monospace(format!("Тайл: {}", if f.tile_id.is_empty() { "—" } else { &f.tile_id }));
            });
            ui.weak(format!(
                "Поз.: ({:.1}, {:.1}, {:.1})  |  Запас: BJ={:.1}м · Перекат={:.1}м · Сегмент #{}",
                f.player[0], f.player[1], f.player[2], f.bj_clear, f.roll_clear, f.leg_idx
            ));

            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.weak("Клавиши:");
                draw_key_pills(ui, f.keys);
                ui.separator();
                let flag = |ui: &mut egui::Ui, name: &str, on: bool, warn: bool| {
                    let (fg, bg) = if on {
                        if warn {
                            (Color32::from_rgb(250, 100, 88), Color32::from_rgb(65, 24, 24))
                        } else {
                            (Color32::from_rgb(90, 220, 138), Color32::from_rgb(20, 52, 34))
                        }
                    } else {
                        (Color32::from_rgb(115, 125, 142), Color32::from_rgb(20, 24, 32))
                    };
                    draw_pill(ui, name, fg, bg);
                };
                if f.stuck {
                    flag(ui, "Застрял", true, true);
                }
                if f.close_block {
                    flag(ui, "Упор", true, true);
                }
                flag(ui, "Потолок", f.ceil_ok, false);
                flag(ui, "Дуга", f.arc_ok, false);
            });
        });

        // Карточка 2: Планировщик манёвров
        card_frame().show(ui, |ui| {
            ui.strong("Планировщик манёвров");
            if f.candidates.is_empty() {
                ui.weak("Нет телеметрии кандидатов на этом кадре.");
            } else {
                egui::Grid::new("maneuver_candidates_grid")
                    .num_columns(4)
                    .striped(true)
                    .spacing([10.0, 3.0])
                    .show(ui, |ui| {
                        ui.weak("Манёвр");
                        ui.weak("Статус");
                        ui.weak("м/с");
                        ui.weak("Причина");
                        ui.end_row();
                        for c in &f.candidates {
                            let (color, state) = if c.chosen {
                                (Color32::from_rgb(80, 225, 130), "ВЫБРАН")
                            } else if c.feasible {
                                (Color32::from_rgb(178, 188, 204), "Доступен")
                            } else {
                                (Color32::from_rgb(238, 95, 88), "Отклонён")
                            };
                            ui.label(RichText::new(&c.name).monospace().color(color));
                            ui.label(RichText::new(state).size(11.5).strong().color(color));
                            ui.label(RichText::new(format!("{:.1}", c.progress_rate)).monospace().color(color));
                            ui.label(RichText::new(translate_reason(&c.reject_reason)).size(11.5).color(color));
                            ui.end_row();
                        }
                    });
            }
            if !f.bj_reject.is_empty() || !f.aim_reject.is_empty() {
                ui.add_space(2.0);
                ui.weak(format!(
                    "Отказы: BJ [{}] · Прицел [{}]",
                    translate_reason(&f.bj_reject),
                    translate_reason(&f.aim_reject)
                ));
            }
        });

        // Карточка 3: Активный маршрут
        card_frame().show(ui, |ui| {
            ui.strong("Активный маршрут");
            if let Some(r) = route {
                ui.horizontal_wrapped(|ui| {
                    ui.monospace(format!("Режим: {}", translate_route_mode(&r.mode)));
                    ui.weak("·");
                    ui.monospace(format!("v{} (пок. {})", r.version, r.generation));
                    ui.weak("·");
                    ui.monospace(format!("Точек: {} (фикс. {})", r.pts.len(), r.committed_prefix_len));
                });
                ui.weak(format!("Причина перестройки: {}", translate_reason(&r.rebuild_reason)));
            } else {
                ui.weak("Нет снимка маршрута.");
            }
        });

        // Карточка 4: Камера, бой и барьеры
        card_frame().show(ui, |ui| {
            ui.strong("Камера и окружение");
            ui.monospace(format!(
                "Камера: {} ({}) | v={:.1} a={:.1}",
                if f.camera_owner.is_empty() { "—" } else { &f.camera_owner },
                translate_reason(&f.camera_reason),
                f.cam_vel,
                f.cam_accel
            ));
            let target_str = f.combat_target.map_or_else(
                || "—".into(),
                |p| format!("({:.1}, {:.1}, {:.1})", p[0], p[1], p[2]),
            );
            let barrier_str = f.active_barrier.map_or_else(
                || "—".into(),
                |b| format!("{:?} @ ({:.1}, {:.1}, {:.1})", b.kind, b.pos[0], b.pos[1], b.pos[2]),
            );
            ui.weak(format!(
                "Цель: {target_str} · Оружие: {} · Прицел: {} · Дуг: {}",
                if f.weapon_slot.is_empty() { "—" } else { &f.weapon_slot },
                if f.aiming { "да" } else { "нет" },
                f.arc_probes.len()
            ));
            if f.active_barrier.is_some() {
                ui.weak(format!("Барьер: {barrier_str}"));
            }
        });

        // Карточка 5: Сводка Mission Benchmark Rollout и сравнение «Тогда vs Сейчас»
        if *compare_rollout {
            if let Some(roll) = &session.rollout {
                card_frame().show(ui, |ui| {
                    let gate_col = if roll.gate_passed {
                        Color32::from_rgb(85, 225, 132)
                    } else {
                        Color32::from_rgb(245, 95, 92)
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(format!(
                            "Симуляция [{}] ({})",
                            if roll.name.is_empty() { "live" } else { &roll.name },
                            roll.route_mode
                        ));
                        draw_pill(
                            ui,
                            if roll.gate_passed { "GATE PASS" } else { "GATE FAIL" },
                            gate_col,
                            gate_col.gamma_multiply(0.16),
                        );
                    });
                    ui.monospace(format!(
                        "Время: сим {:.1}с (ход {:.1}с + оверхед {:.1}с) vs запись {:.1}с · {:.1} м/с",
                        roll.total_gameplay_s,
                        roll.duration_s,
                        roll.overhead_s,
                        roll.recorded_gameplay_s,
                        roll.net_speed
                    ));
                    ui.monospace(format!(
                        "Маршрут: сим {:.0}м ({} прыжк.) vs запись {:.0}м ({} прыжк.) · clips={} · cam_a={:.0}",
                        roll.route_length_m,
                        roll.route_jumps,
                        roll.recorded_route_length_m,
                        roll.recorded_route_jumps,
                        roll.wall_clips,
                        roll.cam_accel_max
                    ));
                    if !roll.gate_notes.is_empty() {
                        ui.colored_label(gate_col, format!("Гейт: {}", roll.gate_notes.join(", ")));
                    }
                });
            }
            if let Some(now_f) = session.rollout_frame_at_cursor() {
                card_frame().show(ui, |ui| {
                    ui.strong("Сравнение: Тогда vs Сейчас (кадр)");
                    let d_pos = ((f.player[0] - now_f.player[0]).powi(2)
                        + (f.player[1] - now_f.player[1]).powi(2)
                        + (f.player[2] - now_f.player[2]).powi(2))
                    .sqrt();
                    ui.monospace(format!(
                        "Расхождение: {d_pos:.2} м | ΔСкорость: {:+.1} м/с",
                        now_f.speed - f.speed
                    ));
                    egui::Grid::new("compare_then_now_grid")
                        .num_columns(3)
                        .striped(true)
                        .spacing([10.0, 2.0])
                        .show(ui, |ui| {
                            ui.weak("Поле");
                            ui.weak("Тогда (запись)");
                            ui.weak("Сейчас (симуляция)");
                            ui.end_row();

                            ui.monospace("Действие");
                            ui.monospace(&f.action);
                            ui.monospace(&now_f.action);
                            ui.end_row();

                            ui.monospace("Фаза");
                            ui.monospace(translate_commitment(&f.maneuver_phase));
                            ui.monospace(translate_commitment(&now_f.maneuver_phase));
                            ui.end_row();

                            ui.monospace("Скорость");
                            ui.monospace(format!("{:.1} м/с", f.speed));
                            ui.monospace(format!("{:.1} м/с", now_f.speed));
                            ui.end_row();

                            ui.monospace("Запас BJ/Roll");
                            ui.monospace(format!("{:.1} / {:.1}", f.bj_clear, f.roll_clear));
                            ui.monospace(format!("{:.1} / {:.1}", now_f.bj_clear, now_f.roll_clear));
                            ui.end_row();

                            ui.monospace("Флаги");
                            ui.monospace(format!("застр={} упор={}", f.stuck as u8, f.close_block as u8));
                            ui.monospace(format!("застр={} упор={}", now_f.stuck as u8, now_f.close_block as u8));
                            ui.end_row();

                            ui.monospace("Клавиши");
                            ui.monospace(format_keys(f.keys));
                            ui.monospace(format_keys(now_f.keys));
                            ui.end_row();

                            ui.monospace("Камера");
                            ui.monospace(format!("{} ({})", f.camera_owner, translate_reason(&f.camera_reason)));
                            ui.monospace(format!("{} ({})", now_f.camera_owner, translate_reason(&now_f.camera_reason)));
                            ui.end_row();

                            let then_win = f.candidates.iter().find(|c| c.chosen)
                                .map_or("—".to_owned(), |c| format!("{} ({:.1})", c.name, c.progress_rate));
                            let now_win = now_f.candidates.iter().find(|c| c.chosen)
                                .map_or("—".to_owned(), |c| format!("{} ({:.1})", c.name, c.progress_rate));
                            ui.monospace("Победитель");
                            ui.monospace(then_win);
                            ui.monospace(now_win);
                            ui.end_row();

                            let then_rej: Vec<String> = f.candidates.iter().filter(|c| !c.feasible)
                                .map(|c| format!("{}:{}", c.name, translate_reason(&c.reject_reason))).collect();
                            let now_rej: Vec<String> = now_f.candidates.iter().filter(|c| !c.feasible)
                                .map(|c| format!("{}:{}", c.name, translate_reason(&c.reject_reason))).collect();
                            ui.monospace("Отклонено");
                            ui.monospace(if then_rej.is_empty() { "—".into() } else { then_rej.join(", ") });
                            ui.monospace(if now_rej.is_empty() { "—".into() } else { now_rej.join(", ") });
                            ui.end_row();
                        });
                });
            }
        }
    });
}

fn jump_to_adjacent_event(session: &mut ReplaySession, forward: bool) {
    let cur = session.cursor;
    let target = if forward {
        session.replay.events.iter().find(|e| e.frame_idx > cur).map(|e| e.frame_idx)
    } else {
        session.replay.events.iter().rev().find(|e| e.frame_idx < cur).map(|e| e.frame_idx)
    };
    if let Some(idx) = target {
        session.playing = false;
        session.seek_frame(idx);
    }
}

/// Рисует нижнюю панель **Таймлайн**: кнопки воспроизведения, переходы по событиям,
/// полосу фаз/действий, кликабельные маркеры событий и слайдер.
pub fn draw_timeline(ui: &mut egui::Ui, session: &mut ReplaySession) {
    let total = session.frame_count();
    let total_ms = session.replay.frames.last().map_or(0, |f| f.t_ms);
    let cur_ms = session.current_frame().map_or(0, |f| f.t_ms);
    let has_events = !session.replay.events.is_empty();

    ui.horizontal_wrapped(|ui| {
        if ui.button(if session.playing { "⏸ Пауза" } else { "▶ Пуск" }).clicked() {
            session.playing = !session.playing;
        }
        if ui.button("◀").on_hover_text("Предыдущий кадр (←)").clicked() {
            session.playing = false;
            session.step(-1);
        }
        if ui.button("▶").on_hover_text("Следующий кадр (→)").clicked() {
            session.playing = false;
            session.step(1);
        }
        ui.separator();
        if ui
            .add_enabled(has_events, egui::Button::new("⏮ Событие"))
            .on_hover_text("Перейти к предыдущему событию")
            .clicked()
        {
            jump_to_adjacent_event(session, false);
        }
        if ui
            .add_enabled(has_events, egui::Button::new("Событие ⏭"))
            .on_hover_text("Перейти к следующему событию")
            .clicked()
        {
            jump_to_adjacent_event(session, true);
        }

        ui.separator();
        ui.weak("Скорость:");
        for &spd in SPEEDS {
            let selected = (session.speed - spd).abs() < 1e-3;
            if ui.selectable_label(selected, format!("{spd}x")).clicked() {
                session.speed = spd;
            }
        }

        ui.separator();
        ui.monospace(format!(
            "Кадр {}/{}  ·  {:.2}с / {:.2}с",
            if total == 0 { 0 } else { session.cursor + 1 },
            total,
            cur_ms as f32 / 1000.0,
            total_ms as f32 / 1000.0
        ));

        // Компактная легенда маркеров событий справа (из единой таблицы EVENT_STYLES)
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            for &(_, col, label) in EVENT_STYLES.iter().rev() {
                ui.label(RichText::new(format!("● {label}")).size(11.0).color(col));
            }
        });
    });

    if total == 0 {
        return;
    }

    // Цветная полоса фаз/действий + кликабельные маркеры событий
    let strip_h = 24.0;
    let avail_w = ui.available_width().max(120.0);
    let (rect, strip_resp) = ui.allocate_exact_size(Vec2::new(avail_w, strip_h), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, Color32::from_rgb(20, 24, 33));

    let denom = (total - 1).max(1) as f32;
    let x_for_idx = |idx: usize| -> f32 {
        rect.left() + (idx as f32 / denom).clamp(0.0, 1.0) * rect.width()
    };

    // Полоса действий (до 300 сегментов)
    let bins = total.min(300).max(1);
    let bin_w = rect.width() / bins as f32;
    for b in 0..bins {
        let idx = (b * total) / bins;
        let col = action_color(&session.replay.frames[idx]);
        let r = Rect::from_min_max(
            Pos2::new(rect.left() + b as f32 * bin_w, rect.top() + 9.0),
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
        painter.line_segment(
            [Pos2::new(x, rect.top() + 9.0), Pos2::new(x, rect.bottom())],
            Stroke::new(1.0_f32, col.gamma_multiply(0.7)),
        );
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
        let tip = format!(
            "{} @ {:.2}с (кадр {}): {}",
            event_label_ru(&ev.kind),
            ev.t_ms as f32 / 1000.0,
            ev.frame_idx + 1,
            ev.detail
        );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layer_display_name_covers_all_layers() {
        assert_eq!(layer_display_name(LayerKind::StaticCollision), "Static World Collision");
        assert_eq!(layer_display_name(LayerKind::SightGeometry), "Sight Geometry");
        assert_eq!(layer_display_name(LayerKind::VisualStatic), "Visual Static Geometry");
        assert_eq!(layer_display_name(LayerKind::HeightField), "HeightField");
        assert_eq!(layer_display_name(LayerKind::NavMesh), "Navigation Mesh");
        assert_eq!(layer_display_name(LayerKind::DynamicObstacle), "Dynamic Obstacle");
        assert_eq!(layer_display_name(LayerKind::ClearanceField), "Clearance Field");
    }

    #[test]
    fn clearance_badge_applies_clip_tight_clear_thresholds() {
        let (clip_txt, clip_col) = clearance_badge(Some(0.30));
        let (tight_txt, tight_col) = clearance_badge(Some(0.60));
        let (clear_txt, clear_col) = clearance_badge(Some(1.25));
        let (none_txt, none_col) = clearance_badge(None);

        assert_eq!(clip_txt, "0.30 м");
        assert_eq!(tight_txt, "0.60 м");
        assert_eq!(clear_txt, "1.25 м");
        assert_eq!(none_txt, "—");
        // Red (<0.45m), amber (<0.75m), green (>=0.75m), muted (None)
        assert!(clip_col.r() > 200 && clip_col.g() < 120);
        assert!(tight_col.r() > 200 && tight_col.g() > 150 && tight_col.b() < 100);
        assert!(clear_col.g() > 200 && clear_col.r() < 120);
        assert_eq!(none_col, Color32::from_rgb(135, 145, 162));
    }
}

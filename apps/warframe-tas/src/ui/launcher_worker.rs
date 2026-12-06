//! Standalone `StarChartLauncherWorker` (`ADR-0022`).
//!
//! Encapsulates Star Chart OCR navigation, mission variant picker classification
//! (Void Fissure / Nightmare / Kuva / Alert / Sortie), and click/retry step-machine
//! logic via injected OCR/input/sleep callbacks for deterministic offline testing.

#![allow(dead_code)]

use std::time::Duration;

use crate::ui_vision::{find_ui_label, resolve_mission_planet, OcrTextBox};

pub const DEFAULT_MAX_STEPS: usize = 9;

#[derive(Clone, Debug, PartialEq)]
pub enum PostNodeClick {
    Confirm([f32; 2], String),
    PickVariant([f32; 2], String),
    RetryNode,
    Launched,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LauncherInput {
    Move { nx: f32, ny: f32 },
    Click { nx: f32, ny: f32, double: bool },
    Key { key: &'static str, hold_ms: u32 },
}

const CONFIRM_LABELS: &[&str] = &[
    "начать таймер",
    "start timer",
    "принять",
    "accept",
    "начать миссию",
    "play now",
];

const SPECIAL_VARIANT_MARKERS: &[&str] = &[
    "разрыв бездны",
    "разрыв",
    "void fissure",
    "fissure",
    "кошмар",
    "nightmare",
    "кува",
    "kuva",
    "вторжение",
    "invasion",
    "вылазка",
    "sortie",
    "синдикат",
    "syndicate",
    "тревога",
    "alert",
    "арбитраж",
    "arbitration",
    "архонт",
    "archon",
];

const NORMAL_MISSION_LABELS: &[&str] = &[
    "захват",
    "capture",
    "обычная миссия",
    "normal",
    "зачистка",
    "exterminate",
    "спасение",
    "rescue",
    "саботаж",
    "sabotage",
    "оборона",
    "defense",
    "выживание",
    "survival",
    "перехват",
    "interception",
    "шпионаж",
    "spy",
    "мобильная оборона",
    "mobile defense",
    "убийство",
    "assassination",
    "раскопки",
    "excavation",
    "сбой",
    "disruption",
    "угон",
    "hijack",
];

const ZOOM_OUT_LABELS: &[&str] = &["уменьшить масштаб", "zoom out"];
const COUNTDOWN_LABELS: &[&str] = &[
    "отмена",
    "cancel",
    "ожидание",
    "starting",
    "выбор миссии",
    "запуск",
    "launching",
];
const NAV_MENU_LABELS: &[&str] = &["звездная карта", "навигация", "navigation", "star chart"];

/// Classifies the screen state after clicking a Star Chart mission node.
///
/// When a Void Fissure / Nightmare / Kuva / Alert / Sortie shares the node, filters out
/// special-variant rows so the plain standard mission row is selected instead.
pub fn classify_post_node_click(
    post_boxes: &[OcrTextBox],
    node_label: &str,
) -> PostNodeClick {
    if let Some(confirm) = find_ui_label(post_boxes, CONFIRM_LABELS) {
        return PostNodeClick::Confirm(confirm.center, confirm.text);
    }

    let on_pause_menu = find_ui_label(post_boxes, NAV_MENU_LABELS)
        .is_some_and(|b| b.center[0] < 0.35 && b.center[1] < 0.55);
    let has_special_variant = !on_pause_menu
        && find_ui_label(post_boxes, SPECIAL_VARIANT_MARKERS).is_some();
    if has_special_variant {
        let normal_only: Vec<OcrTextBox> = post_boxes
            .iter()
            .filter(|b| {
                find_ui_label(std::slice::from_ref(*b), SPECIAL_VARIANT_MARKERS).is_none()
            })
            .cloned()
            .collect();
        if let Some(normal) = find_ui_label(&normal_only, NORMAL_MISSION_LABELS) {
            return PostNodeClick::PickVariant(normal.center, normal.text);
        }
    }

    let still_node = find_ui_label(post_boxes, &[node_label]).is_some();
    let still_chart = find_ui_label(post_boxes, ZOOM_OUT_LABELS).is_some();
    let countdown_visible = find_ui_label(post_boxes, COUNTDOWN_LABELS).is_some();
    if still_node && still_chart && !countdown_visible {
        PostNodeClick::RetryNode
    } else {
        PostNodeClick::Launched
    }
}

/// Standalone Star Chart launcher step-machine (`ADR-0022`).
pub struct StarChartLauncherWorker;

impl StarChartLauncherWorker {
    /// Drives the Star Chart OCR navigation loop using injected OCR, input, and sleep callbacks.
    pub fn launch_with<Ocr, Input, Sleep>(
        mission: &str,
        mut ocr: Ocr,
        mut input: Input,
        mut sleep: Sleep,
    ) -> Result<String, String>
    where
        Ocr: FnMut() -> Result<Vec<OcrTextBox>, String>,
        Input: FnMut(LauncherInput) -> Result<(), String>,
        Sleep: FnMut(Duration),
    {
        let mission = mission.trim();
        if mission.is_empty() {
            return Err("ожидалось непустое имя миссии".into());
        }
        let (planet_aliases, node_label) = resolve_mission_planet(mission);
        let mut trace = Vec::new();
        let mut esc_sent = false;
        let mut planet_wait_remaining: u8 = 0;
        let mut node_click_attempts = 0u8;

        for step in 0..DEFAULT_MAX_STEPS {
            let boxes = ocr()?;

            // 0. If a mission-variant picker or confirmation button is already open on screen, click it directly.
            match classify_post_node_click(&boxes, &node_label) {
                PostNodeClick::Confirm(c, txt) => {
                    input(LauncherInput::Click {
                        nx: c[0],
                        ny: c[1],
                        double: false,
                    })?;
                    trace.push(format!("step{step}:confirm('{}'@{:.3},{:.3})", txt, c[0], c[1]));
                    return Ok(trace.join(" -> "));
                }
                PostNodeClick::PickVariant(c, txt) => {
                    input(LauncherInput::Click {
                        nx: c[0],
                        ny: c[1],
                        double: false,
                    })?;
                    trace.push(format!(
                        "step{step}:pick_variant('{}'@{:.3},{:.3})",
                        txt, c[0], c[1]
                    ));
                    sleep(Duration::from_millis(750));
                    if let Ok(post2) = ocr() {
                        if let PostNodeClick::Confirm(c2, txt2) =
                            classify_post_node_click(&post2, &node_label)
                        {
                            input(LauncherInput::Click {
                                nx: c2[0],
                                ny: c2[1],
                                double: false,
                            })?;
                            trace.push(format!("confirm('{}'@{:.3},{:.3})", txt2, c2[0], c2[1]));
                        }
                    }
                    return Ok(trace.join(" -> "));
                }
                PostNodeClick::RetryNode | PostNodeClick::Launched => {}
            }

            // 1. Target node is visible on screen -> click its diamond/label and verify it actually started.
            if let Some(node_box) = find_ui_label(&boxes, &[&node_label]) {
                let trimmed = node_box.text.trim();
                let has_prefix_glyph = trimmed.chars().next().is_some_and(|c| !c.is_alphanumeric())
                    || trimmed.chars().count() > node_label.trim().chars().count();
                let (click_x, click_y) = if node_click_attempts == 0 {
                    let cx = if has_prefix_glyph {
                        (node_box.min_x + 0.007).clamp(0.02, 0.98)
                    } else {
                        (node_box.min_x - 0.005).clamp(0.02, 0.98)
                    };
                    (cx, node_box.center[1].clamp(0.02, 0.98))
                } else {
                    (
                        node_box.center[0].clamp(0.02, 0.98),
                        node_box.center[1].clamp(0.02, 0.98),
                    )
                };

                // Pre-hover so `MapRedux::NodeRollOver` registers cleanly before mouse button down.
                let _ = input(LauncherInput::Move {
                    nx: click_x,
                    ny: click_y,
                });
                sleep(Duration::from_millis(100));
                input(LauncherInput::Click {
                    nx: click_x,
                    ny: click_y,
                    double: node_click_attempts > 0,
                })?;
                node_click_attempts = node_click_attempts.saturating_add(1);
                trace.push(format!(
                    "step{step}:click_node('{}'@{:.3},{:.3})",
                    node_box.text, click_x, click_y
                ));
                sleep(Duration::from_millis(900));

                if let Ok(post_boxes) = ocr() {
                    match classify_post_node_click(&post_boxes, &node_label) {
                        PostNodeClick::Confirm(c, txt) => {
                            input(LauncherInput::Click {
                                nx: c[0],
                                ny: c[1],
                                double: false,
                            })?;
                            trace.push(format!("confirm('{}'@{:.3},{:.3})", txt, c[0], c[1]));
                            return Ok(trace.join(" -> "));
                        }
                        PostNodeClick::PickVariant(c, txt) => {
                            input(LauncherInput::Click {
                                nx: c[0],
                                ny: c[1],
                                double: false,
                            })?;
                            trace.push(format!("pick_variant('{}'@{:.3},{:.3})", txt, c[0], c[1]));
                            sleep(Duration::from_millis(750));
                            if let Ok(post2) = ocr() {
                                if let PostNodeClick::Confirm(c2, txt2) =
                                    classify_post_node_click(&post2, &node_label)
                                {
                                    input(LauncherInput::Click {
                                        nx: c2[0],
                                        ny: c2[1],
                                        double: false,
                                    })?;
                                    trace.push(format!(
                                        "confirm('{}'@{:.3},{:.3})",
                                        txt2, c2[0], c2[1]
                                    ));
                                }
                            }
                            return Ok(trace.join(" -> "));
                        }
                        PostNodeClick::RetryNode if node_click_attempts < 3 => {
                            trace.push(format!("step{step}:still_on_chart_retry"));
                            continue;
                        }
                        PostNodeClick::RetryNode => {
                            return Err(format!(
                                "узел '{node_label}' остался на звёздной карте после {node_click_attempts} кликов: {}",
                                trace.join(" -> ")
                            ));
                        }
                        PostNodeClick::Launched => {
                            return Ok(trace.join(" -> "));
                        }
                    }
                }
                return Ok(trace.join(" -> "));
            }

            // 2. Orbiter Pause Menu is open -> click "ЗВЁЗДНАЯ КАРТА" / "NAVIGATION" (upper-left band only).
            if let Some(nav_btn) = find_ui_label(&boxes, NAV_MENU_LABELS)
                .filter(|b| b.center[0] < 0.35 && b.center[1] < 0.55)
            {
                input(LauncherInput::Click {
                    nx: nav_btn.center[0],
                    ny: nav_btn.center[1],
                    double: false,
                })?;
                trace.push(format!(
                    "step{step}:open_star_chart({:.3},{:.3})",
                    nav_btn.center[0], nav_btn.center[1]
                ));
                sleep(Duration::from_millis(2200));
                continue;
            }

            // 3. Zoomed into a different planet -> click "УМЕНЬШИТЬ МАСШТАБ" / "ZOOM OUT".
            if let Some(zoom_out) = find_ui_label(&boxes, ZOOM_OUT_LABELS) {
                if planet_wait_remaining > 0 {
                    planet_wait_remaining -= 1;
                    trace.push(format!("step{step}:wait_planet_nodes"));
                    sleep(Duration::from_millis(1200));
                    continue;
                }
                input(LauncherInput::Click {
                    nx: zoom_out.center[0],
                    ny: zoom_out.center[1],
                    double: false,
                })?;
                trace.push(format!(
                    "step{step}:zoom_out({:.3},{:.3})",
                    zoom_out.center[0], zoom_out.center[1]
                ));
                sleep(Duration::from_millis(1400));
                continue;
            }
            planet_wait_remaining = 0;

            // 4. Solar System view -> click target planet if known.
            if let Some(ref p_aliases) = planet_aliases {
                let p_refs: Vec<&str> = p_aliases.iter().map(String::as_str).collect();
                if let Some(p_box) = find_ui_label(&boxes, &p_refs) {
                    input(LauncherInput::Click {
                        nx: p_box.center[0],
                        ny: p_box.center[1],
                        double: false,
                    })?;
                    trace.push(format!(
                        "step{step}:click_planet('{}'@{:.3},{:.3})",
                        p_box.text, p_box.center[0], p_box.center[1]
                    ));
                    planet_wait_remaining = 2;
                    sleep(Duration::from_millis(2200));
                    continue;
                }
            }

            // 5. Otherwise open Pause Menu via Esc once (or retry if still in Orbiter).
            input(LauncherInput::Key {
                key: "esc",
                hold_ms: 60,
            })?;
            trace.push(format!("step{step}:key_esc"));
            esc_sent = true;
            sleep(Duration::from_millis(750));
        }

        Err(format!(
            "ui_vision не нашёл узел '{node_label}' (planet={planet_aliases:?}, esc_sent={esc_sent}): {}",
            trace.join(" -> ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    fn box_at(text: &str, cx: f32, cy: f32) -> OcrTextBox {
        OcrTextBox {
            text: text.to_string(),
            center: [cx, cy],
            min_x: (cx - 0.04).clamp(0.0, 1.0),
            min_y: (cy - 0.015).clamp(0.0, 1.0),
            max_x: (cx + 0.04).clamp(0.0, 1.0),
            max_y: (cy + 0.015).clamp(0.0, 1.0),
            score: 1.0,
        }
    }

    #[test]
    fn classify_post_node_click_picks_normal_row_over_fissure_nightmare_kuva_alert_sortie() {
        for special in [
            "РАЗРЫВ: АКСИ: ЗАХВАТ",
            "VOID FISSURE: CAPTURE",
            "КОШМАР: ЗАХВАТ",
            "KUVA SIPHON: CAPTURE",
            "ALERT: CAPTURE",
            "SORTIE: CAPTURE",
        ] {
            let boxes = vec![
                box_at("ВЫБОР МИССИИ", 0.50, 0.30),
                box_at(special, 0.50, 0.42),
                box_at("ЗАХВАТ", 0.50, 0.50),
            ];
            assert_eq!(
                classify_post_node_click(&boxes, "УККО"),
                PostNodeClick::PickVariant([0.50, 0.50], "ЗАХВАТ".into()),
                "failed to exclude special variant '{special}'"
            );
        }
    }

    #[test]
    fn classify_post_node_click_handles_confirm_retry_and_launched() {
        let confirm_boxes = vec![box_at("НАЧАТЬ ТАЙМЕР", 0.72, 0.85)];
        assert_eq!(
            classify_post_node_click(&confirm_boxes, "УККО"),
            PostNodeClick::Confirm([0.72, 0.85], "НАЧАТЬ ТАЙМЕР".into())
        );

        let retry_boxes = vec![
            box_at("УККО", 0.48, 0.52),
            box_at("УМЕНЬШИТЬ МАСШТАБ", 0.88, 0.92),
        ];
        assert_eq!(
            classify_post_node_click(&retry_boxes, "УККО"),
            PostNodeClick::RetryNode
        );

        let countdown_boxes = vec![
            box_at("УККО", 0.48, 0.52),
            box_at("УМЕНЬШИТЬ МАСШТАБ", 0.88, 0.92),
            box_at("ОТМЕНА", 0.15, 0.10),
        ];
        assert_eq!(
            classify_post_node_click(&countdown_boxes, "УККО"),
            PostNodeClick::Launched
        );

        let ru_launch_bar = vec![
            box_at("Запуск Ukko (Бездна)", 0.20, 0.06),
            box_at("UKKO", 0.38, 0.71),
            box_at("УМЕНЬШИТЬ МАСШТАБ", 0.87, 0.93),
        ];
        assert_eq!(
            classify_post_node_click(&ru_launch_bar, "ukko"),
            PostNodeClick::Launched
        );

        // Pause menu with Kuva weapon in loadout + Nightwave "урон" must never trigger PickVariant.
        let pause_menu_with_kuva = vec![
            box_at("Огрис Кува [40]", 0.11, 0.16),
            box_at("ЗВЁЗДНАЯ КАРТА", 0.21, 0.32),
            box_at("ионный урон.", 0.06, 0.68),
        ];
        assert_eq!(
            classify_post_node_click(&pause_menu_with_kuva, "ukko"),
            PostNodeClick::Launched
        );
    }

    #[test]
    fn launcher_navigates_orbiter_to_planet_node_fissure_picker_and_confirm() {
        let mut frames: VecDeque<Vec<OcrTextBox>> = VecDeque::from([
            // Step 0: Orbiter HUD (bottom-center "[X] НАВИГАЦИЯ" must be ignored -> press Esc)
            vec![box_at("НАВИГАЦИЯ", 0.50, 0.80)],
            // Step 1: Pause menu (upper-left "ЗВЁЗДНАЯ КАРТА")
            vec![box_at("ЗВЁЗДНАЯ КАРТА", 0.15, 0.25)],
            // Step 2: Solar System view showing БЕЗДНА
            vec![box_at("БЕЗДНА", 0.62, 0.41)],
            // Step 3: Zoomed in on Void showing node UKKO
            vec![
                box_at("UKKO", 0.48, 0.52),
                box_at("УМЕНЬШИТЬ МАСШТАБ", 0.88, 0.92),
            ],
            // Post-click OCR: Fissure variant picker
            vec![
                box_at("ВЫБОР МИССИИ", 0.50, 0.30),
                box_at("РАЗРЫВ: АКСИ: ЗАХВАТ", 0.50, 0.42),
                box_at("ЗАХВАТ", 0.50, 0.50),
            ],
            // Post-variant OCR: Confirm button
            vec![box_at("НАЧАТЬ ТАЙМЕР", 0.72, 0.85)],
        ]);
        let mut inputs = Vec::new();
        let trace = StarChartLauncherWorker::launch_with(
            "ukko",
            || Ok(frames.pop_front().unwrap_or_default()),
            |inp| {
                inputs.push(inp);
                Ok(())
            },
            |_| {},
        )
        .expect("launch_with should succeed");

        assert!(trace.contains("key_esc"), "trace={trace}");
        assert!(trace.contains("open_star_chart"), "trace={trace}");
        assert!(trace.contains("click_planet"), "trace={trace}");
        assert!(trace.contains("click_node"), "trace={trace}");
        assert!(trace.contains("pick_variant('ЗАХВАТ'"), "trace={trace}");
        assert!(trace.contains("confirm('НАЧАТЬ ТАЙМЕР'"), "trace={trace}");

        // Verify inputs: Esc -> Star Chart -> Planet -> Move+Click node -> Click normal row -> Click confirm
        assert_eq!(
            inputs[0],
            LauncherInput::Key {
                key: "esc",
                hold_ms: 60
            }
        );
        assert_eq!(
            inputs[1],
            LauncherInput::Click {
                nx: 0.15,
                ny: 0.25,
                double: false
            }
        );
        assert_eq!(
            inputs[2],
            LauncherInput::Click {
                nx: 0.62,
                ny: 0.41,
                double: false
            }
        );
        assert!(matches!(inputs[3], LauncherInput::Move { .. }));
        assert!(matches!(
            inputs[4],
            LauncherInput::Click { double: false, .. }
        ));
        assert_eq!(
            inputs[5],
            LauncherInput::Click {
                nx: 0.50,
                ny: 0.50,
                double: false
            }
        );
        assert_eq!(
            inputs[6],
            LauncherInput::Click {
                nx: 0.72,
                ny: 0.85,
                double: false
            }
        );
    }

    #[test]
    fn launcher_zooms_out_from_wrong_planet_and_retries_node_with_double_click() {
        let mut frames: VecDeque<Vec<OcrTextBox>> = VecDeque::from([
            // Step 0: Wrong planet zoomed in (only ZOOM OUT visible)
            vec![box_at("УМЕНЬШИТЬ МАСШТАБ", 0.88, 0.92)],
            // Step 1: Solar system -> click Void
            vec![box_at("VOID", 0.60, 0.40)],
            // Step 2: Nodes still fading in after planet click -> wait instead of zooming back out
            vec![box_at("ZOOM OUT", 0.88, 0.92)],
            // Step 3: Node UKKO visible -> first click only hovers
            vec![
                box_at("UKKO", 0.48, 0.52),
                box_at("ZOOM OUT", 0.88, 0.92),
            ],
            // Post-click 1: still on chart without countdown -> RetryNode
            vec![
                box_at("UKKO", 0.48, 0.52),
                box_at("ZOOM OUT", 0.88, 0.92),
            ],
            // Step 4: Retry on UKKO with double-click
            vec![
                box_at("UKKO", 0.48, 0.52),
                box_at("ZOOM OUT", 0.88, 0.92),
            ],
            // Post-click 2: countdown visible -> Launched
            vec![
                box_at("UKKO", 0.48, 0.52),
                box_at("ZOOM OUT", 0.88, 0.92),
                box_at("CANCEL", 0.15, 0.10),
            ],
        ]);
        let mut inputs = Vec::new();
        let trace = StarChartLauncherWorker::launch_with(
            "ukko",
            || Ok(frames.pop_front().unwrap_or_default()),
            |inp| {
                inputs.push(inp);
                Ok(())
            },
            |_| {},
        )
        .expect("launch_with should recover via zoom_out and retry");

        assert!(trace.contains("zoom_out"), "trace={trace}");
        assert!(trace.contains("wait_planet_nodes"), "trace={trace}");
        assert!(trace.contains("still_on_chart_retry"), "trace={trace}");
        assert!(
            inputs.iter().any(|i| matches!(
                i,
                LauncherInput::Click {
                    nx,
                    ny,
                    double: true
                } if (*nx - 0.48).abs() < 1e-4 && (*ny - 0.52).abs() < 1e-4
            )),
            "expected double-click retry on node center, inputs={inputs:?}"
        );
    }

    #[test]
    fn launcher_errors_when_node_remains_stuck_after_three_clicks() {
        let still_chart = vec![
            box_at("UKKO", 0.48, 0.52),
            box_at("УМЕНЬШИТЬ МАСШТАБ", 0.88, 0.92),
        ];
        let err = StarChartLauncherWorker::launch_with(
            "ukko",
            || Ok(still_chart.clone()),
            |_| Ok(()),
            |_| {},
        )
        .expect_err("must fail after 3 ineffective node clicks");
        assert!(err.contains("после 3 кликов"), "err={err}");
    }

    #[test]
    fn launcher_waits_two_planet_scans_before_zooming_out() {
        let mut scans = VecDeque::from(vec![
            // Step 0: Solar system showing Void
            vec![box_at("ОБЕЗДНА", 0.13, 0.46)],
            // Step 1: Zoomed into Void, nodes still fading in (1st wait)
            vec![box_at("УМЕНЬШИТЬ МАСШТАБ", 0.87, 0.93)],
            // Step 2: Still settling (2nd wait — must NOT zoom out yet!)
            vec![box_at("УМЕНЬШИТЬ МАСШТАБ", 0.87, 0.93)],
            // Step 3: UKKO appears
            vec![
                box_at("• UKKO", 0.384, 0.711),
                box_at("УМЕНЬШИТЬ МАСШТАБ", 0.87, 0.93),
            ],
            // Post-click verification: countdown visible
            vec![box_at("ОТМЕНА", 0.20, 0.12)],
        ]);
        let res = StarChartLauncherWorker::launch_with(
            "ukko",
            || Ok(scans.pop_front().unwrap_or_default()),
            |_| Ok(()),
            |_| {},
        );
        let trace = res.expect("must wait 2 scans for planet nodes instead of zooming back out");
        assert!(
            !trace.contains("zoom_out"),
            "must not click zoom_out while planet nodes are fading in: {trace}"
        );
        assert!(trace.contains("click_node"), "must click UKKO once visible: {trace}");
    }
}

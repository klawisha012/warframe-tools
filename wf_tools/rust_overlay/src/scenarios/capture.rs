//! Сценарий «Захват» (Capture).
//!
//! Фазы:
//! 1. Ведёт к активной цели захвата (`CaptureTargetObjectiveMarker`).
//! 2. Если Лотус меняет план миссии на Зачистку (активируется `EnemyZoneMarkerInfo`, либо после исчезновения
//!    цели захвата > 3,5 с нет эвакуации и остаются активные враги / маркер атаки) — переключается в [`ScenarioId::Exterminate`].
//! 3. При штатном завершении захвата (активируется `ExitMarkerInfo`) ведёт к эвакуации.

use super::{
    is_attack_marker, is_capture_downed_marker, is_capture_marker, is_enemy_zone_marker,
    is_exit_marker, is_extraction_unlocked, ActionHint, Directive, RoutingStyle, Scenario,
    ScenarioId, Step,
};
use crate::Object;
use std::time::{Duration, Instant};

/// Задержка перед запасным переключением Захват → Зачистка, если цель исчезла, но нет ни выхода, ни `EnemyZoneMarkerInfo`.
/// 11 с перекрывают нормальную реплику Лотус после анимации захвата [X] (4–7 с) до появления `NewExtractionMarker`.
const FALLBACK_SWITCH_DELAY: Duration = Duration::from_millis(11_000);

pub struct Capture {
    saw_target: bool,
    saw_downed: bool,
    extraction_unlocked: bool,
    target_lost_at: Option<Instant>,
}

impl Capture {
    pub fn new() -> Self {
        Self { saw_target: false, saw_downed: false, extraction_unlocked: false, target_lost_at: None }
    }
}

impl Scenario for Capture {
    fn id(&self) -> ScenarioId { ScenarioId::Capture }

    fn detect(&self, objects: &[Object]) -> Option<u8> {
        objects.iter().any(is_capture_marker).then_some(100)
    }

    fn reset(&mut self) {
        self.saw_target = false;
        self.saw_downed = false;
        self.extraction_unlocked = false;
        self.target_lost_at = None;
    }

    fn step<'a>(&mut self, objects: &'a [Object], now: Instant) -> Step<'a> {
        if is_extraction_unlocked(objects) {
            self.extraction_unlocked = true;
        }
        let capture: Vec<&Object> = objects.iter().filter(|o| is_capture_marker(o)).collect();
        if !capture.is_empty() && !self.extraction_unlocked {
            self.saw_target = true;
            self.target_lost_at = None;
            let downed = capture.iter().any(|o| is_capture_downed_marker(o));
            if downed {
                self.saw_downed = true;
            }
            let in_capture = downed || self.saw_downed;
            return Step::Active(Directive {
                targets: capture,
                fallback: Vec::new(),
                style: RoutingStyle::Nearest,
                snap: 15.0,
                fallback_snap: 15.0,
                mark_visited: false,
                extraction: false,
                phase: if in_capture { "Захват: захватить [X]" } else { "Захват: цель" },
                action: if in_capture { ActionHint::Interact { scan: 0x2D, dist: 2.8 } } else { ActionHint::None },
            });
        }

        // Явный сигнал смены плана миссии Лотус: Захват → Зачистка (приоритетнее ранее открытого выхода).
        if objects.iter().any(is_enemy_zone_marker) {
            self.extraction_unlocked = false;
            return Step::Switch(ScenarioId::Exterminate);
        }

        // Штатное завершение захвата: разблокирована эвакуация (`NewExtractionMarker` или активный `ExitMarkerInfo`).
        let exits: Vec<&Object> = objects.iter().filter(|o| is_exit_marker(o)).collect();
        if !exits.is_empty() && self.extraction_unlocked {
            self.target_lost_at = None;
            return Step::Active(Directive {
                targets: exits,
                fallback: Vec::new(),
                style: RoutingStyle::Nearest,
                snap: 30.0,
                fallback_snap: 30.0,
                mark_visited: false,
                extraction: true,
                phase: "Захват: эвакуация",
                action: ActionHint::None,
            });
        }

        // Запасной детектор смены на Зачистку: цель захвата уже была, пропала > 3,5 с назад,
        // выхода нет, но есть живые враги или маркер атаки.
        if self.saw_target {
            let lost = *self.target_lost_at.get_or_insert(now);
            let has_combat = objects.iter().any(|o| o.categories.iter().any(|c| c == "enemies") || is_attack_marker(o));
            if has_combat && now.saturating_duration_since(lost) >= FALLBACK_SWITCH_DELAY {
                return Step::Switch(ScenarioId::Exterminate);
            }
        }

        // Краткий переходный момент (анимация захвата) или нестандартный маркер цели.
        let other_obj: Vec<&Object> = objects.iter()
            .filter(|o| o.categories.iter().any(|c| c == "objectives"))
            .collect();
        if !other_obj.is_empty() {
            return Step::Active(Directive {
                targets: other_obj,
                fallback: Vec::new(),
                style: RoutingStyle::Nearest,
                snap: 15.0,
                fallback_snap: 15.0,
                mark_visited: false,
                extraction: false,
                phase: if self.saw_downed { "Захват: захватить [X]" } else { "Захват: цель" },
                action: ActionHint::None,
            });
        }
        Step::Idle
    }
}

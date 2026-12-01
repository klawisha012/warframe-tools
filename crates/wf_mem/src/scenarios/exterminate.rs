//! Сценарий «Зачистка» (Exterminate).
//!
//! Фазы:
//! 1. Если есть живые противники (`enemies`) — ведёт к **ближайшему по длине пути** противнику
//!    (если все видимые враги временно недостижимы по навмешу, запасной целью служит `EnemyZoneMarkerInfo`).
//! 2. Если врагов рядом ещё нет, но активен `EnemyZoneMarkerInfo` (или `AttackMarkerInfo`) — ведёт в зону врагов.
//! 3. Когда зачистка выполнена (активируется `ExitMarkerInfo`, а `EnemyZoneMarkerInfo` пропал) — ведёт к эвакуации.

use super::{
    is_attack_marker, is_enemy_zone_marker, is_exit_marker, is_extraction_unlocked, ActionHint,
    Directive, RoutingStyle, Scenario, ScenarioId, Step,
};
use crate::Object;
use std::time::Instant;

pub struct Exterminate {
    extraction_unlocked: bool,
}

impl Exterminate {
    pub fn new() -> Self { Self { extraction_unlocked: false } }
}

impl Scenario for Exterminate {
    fn id(&self) -> ScenarioId { ScenarioId::Exterminate }

    fn reset(&mut self) {
        self.extraction_unlocked = false;
    }

    fn detect(&self, objects: &[Object]) -> Option<u8> {
        objects.iter().any(is_enemy_zone_marker).then_some(80)
    }

    fn step<'a>(&mut self, objects: &'a [Object], _now: Instant) -> Step<'a> {
        let zones: Vec<&Object> = objects.iter()
            .filter(|o| is_enemy_zone_marker(o) || is_attack_marker(o))
            .collect();
        // При смене плана Лотус (Захват -> Зачистка) старый маркер выхода может висеть рядом с EnemyZoneMarkerInfo:
        // пока активны зоны/маркеры атаки, эвакуация НЕ разблокирована!
        if !zones.is_empty() {
            self.extraction_unlocked = false;
        } else if is_extraction_unlocked(objects) {
            self.extraction_unlocked = true;
        }
        let exits: Vec<&Object> = objects.iter().filter(|o| is_exit_marker(o)).collect();
        let unlock_markers: Vec<&Object> = objects.iter()
            .filter(|o| o.categories.iter().any(|c| c == "extraction_unlocked"))
            .collect();

        // Квота убийств выполнена: эвакуация разблокирована (защёлкиваем, чтобы не мигать обратно в «к врагам»).
        if !exits.is_empty() && self.extraction_unlocked {
            return Step::Active(Directive {
                targets: exits,
                fallback: unlock_markers,
                style: RoutingStyle::Nearest,
                snap: 30.0,
                fallback_snap: 30.0,
                mark_visited: false,
                extraction: true,
                phase: "Зачистка: эвакуация",
                action: ActionHint::None,
            });
        }

        let enemies: Vec<&Object> = objects.iter()
            .filter(|o| o.categories.iter().any(|c| c == "enemies"))
            .collect();
        if !enemies.is_empty() {
            return Step::Active(Directive {
                targets: enemies,
                fallback: zones,
                style: RoutingStyle::Nearest,
                snap: 3.0,
                fallback_snap: 15.0,
                mark_visited: false,
                extraction: false,
                phase: "Зачистка: ближайший враг",
                action: ActionHint::None,
            });
        }

        if !zones.is_empty() {
            return Step::Active(Directive {
                targets: zones,
                fallback: Vec::new(),
                style: RoutingStyle::Nearest,
                snap: 15.0,
                fallback_snap: 15.0,
                mark_visited: false,
                extraction: false,
                phase: "Зачистка: к врагам",
                action: ActionHint::None,
            });
        }

        if !exits.is_empty() && is_extraction_unlocked(objects) {
            return Step::Active(Directive {
                targets: exits,
                fallback: Vec::new(),
                style: RoutingStyle::Nearest,
                snap: 30.0,
                fallback_snap: 30.0,
                mark_visited: false,
                extraction: true,
                phase: "Зачистка: эвакуация",
                action: ActionHint::None,
            });
        }

        Step::Idle
    }
}

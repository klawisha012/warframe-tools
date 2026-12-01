//! Подключаемые модули сценариев миссий (Захват, Зачистка, и задел под Шпионаж, Саботаж, Раскопки и т. д.).
//!
//! Каждый тип миссии оформлен отдельным модулем, реализующим трейт [`Scenario`], и регистрируется в [`registry`].
//! Сценарий получает живые объекты кадра (`snap.objects`) и возвращает либо [`Step::Active`] с директивой
//! для маршрутизатора (цели, режим построения, запасные цели, притяжка к навмешу, подпись фазы, хук под действия),
//! либо [`Step::Switch`] для динамического переключения в другой сценарий (например, `Захват → Зачистка`).

pub mod capture;
pub mod exterminate;

use crate::Object;
use std::sync::Mutex;
use std::time::Instant;

/// Идентификатор подключённого сценария миссии.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScenarioId {
    Capture,
    Exterminate,
}

impl ScenarioId {
    pub fn title(self) -> &'static str {
        match self {
            Self::Capture => "Захват",
            Self::Exterminate => "Зачистка",
        }
    }
}

/// Режим работы сценариев, выбираемый пользователем в GUI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// При наличии выбранных объектов в «Отрисовке» сначала обходим их, иначе автоопределение сценария.
    Auto,
    /// Ручной запуск конкретного сценария (маршрут всегда строит он, автопереключение вроде Захват → Зачистка сохраняется).
    Manual(ScenarioId),
    /// Сценарии отключены: только выбранные объекты из «Отрисовки» (или общие маркеры цели, если ничего не выбрано).
    Off,
}

impl Mode {
    pub fn title(self) -> &'static str {
        match self {
            Self::Auto => "Авто",
            Self::Manual(id) => id.title(),
            Self::Off => "Выкл",
        }
    }
}

/// Способ построения маршрута, задаваемый сценарием.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoutingStyle {
    /// Путь только до ближайшей достижимой цели (движущиеся враги, одиночная цель захвата, эвакуация).
    Nearest,
    /// Полная цепочка обхода всех целей (например, несколько терминалов/точек для будущих сценариев).
    #[allow(dead_code)]
    Chain,
}

/// Хук под будущие действия автохода (например, нажать X у сбитой цели захвата или консоли шпионажа).
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)]
pub enum ActionHint {
    None,
    Interact { scan: u16, dist: f32 },
}

/// Директива маршрутизатору от активного сценария на текущий тик.
pub struct Directive<'a> {
    /// Основные цели маршрута.
    pub targets: Vec<&'a Object>,
    /// Запасные цели на случай, если все основные временно недостижимы по навмешу (например, маркер зоны врагов).
    pub fallback: Vec<&'a Object>,
    pub style: RoutingStyle,
    /// Максимальная притяжка цели вне навмеша к ближайшему треугольнику части игрока (м).
    pub snap: f32,
    /// Запасная притяжка для `fallback` целей (м).
    pub fallback_snap: f32,
    /// Помечать ли цель в `walk::VISITED` при подходе (`false` для живых врагов, цели захвата и выхода).
    pub mark_visited: bool,
    /// Миссия выполнена и идёт фаза эвакуации: в режиме «Авто» имеет приоритет над выбранными объектами «Отрисовки».
    pub extraction: bool,
    /// Подпись активной фазы на миникарте и в панели.
    pub phase: &'static str,
    #[allow(dead_code)]
    pub action: ActionHint,
}

/// Результат одного шага сценария.
pub enum Step<'a> {
    Active(Directive<'a>),
    /// Динамическая смена сценария в ходе миссии (например, Лотус сменила Захват на Зачистку).
    Switch(ScenarioId),
    Idle,
}

/// Контракт подключаемого модуля сценария миссии.
pub trait Scenario: Send + Sync {
    fn id(&self) -> ScenarioId;
    /// Приоритет автоопределения по текущим объектам (`None` — не подходит, больше — выше приоритет).
    fn detect(&self, objects: &[Object]) -> Option<u8>;
    /// Сброс внутреннего состояния при смене уровня или перезапуске сценария.
    fn reset(&mut self) {}
    /// Вычисляет директиву маршрутизации или запрашивает переход в другой сценарий.
    fn step<'a>(&mut self, objects: &'a [Object], now: Instant) -> Step<'a>;
}

/// Текущий режим, выбранный в GUI; читает поток маршрутизатора.
pub static MODE: Mutex<Mode> = Mutex::new(Mode::Auto);

/// Снимок активного состояния для отображения в GUI на вкладке «Маршрут».
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub active: Option<ScenarioId>,
    pub switched_from: Option<ScenarioId>,
    pub phase: &'static str,
}

pub static STATUS: Mutex<Status> = Mutex::new(Status { active: None, switched_from: None, phase: "" });

/// Реестр всех подключённых модулей сценариев. Новый тип миссии подключается здесь.
pub fn registry() -> Vec<Box<dyn Scenario>> {
    vec![
        Box::new(capture::Capture::new()),
        Box::new(exterminate::Exterminate::new()),
    ]
}

/// Общие предикаты для маркеров миссии Warframe.
pub(crate) fn is_exit_marker(o: &Object) -> bool {
    o.categories.iter().any(|c| c == "exit_pad")
        || o.kind == "ExitMarkerInfo"
        || o.hierarchy.iter().any(|h| h == "ExitMarkerInfo")
}

/// Разблокирована ли эвакуация: активен эффект `NewExtractionMarker` (`extraction_unlocked`),
/// либо `ExitMarkerInfo` сам пришёл в категории `objectives` (в тестах и особых миссиях).
pub(crate) fn is_extraction_unlocked(objects: &[Object]) -> bool {
    objects.iter().any(|o| {
        o.categories.iter().any(|c| c == "extraction_unlocked")
            || (o.categories.iter().any(|c| c == "objectives") && is_exit_marker(o))
    })
}

pub(crate) fn is_enemy_zone_marker(o: &Object) -> bool {
    o.kind == "EnemyZoneMarkerInfo" || o.hierarchy.iter().any(|h| h == "EnemyZoneMarkerInfo")
}

pub(crate) fn is_attack_marker(o: &Object) -> bool {
    o.kind == "AttackMarkerInfo" || o.hierarchy.iter().any(|h| h == "AttackMarkerInfo")
}

pub(crate) fn is_capture_marker(o: &Object) -> bool {
    o.kind.contains("CaptureTarget") || o.hierarchy.iter().any(|h| h.contains("CaptureTarget"))
}

pub(crate) fn is_capture_downed_marker(o: &Object) -> bool {
    o.kind == "CaptureTargetObjectiveNoKillMarker"
        || o.hierarchy.iter().any(|h| h == "CaptureTargetObjectiveNoKillMarker")
}

/// Менеджер сценариев: выбирает активный модуль, обрабатывает переходы (`Switch`) и сбрасывает состояние при смене уровня.
pub struct Manager {
    modules: Vec<Box<dyn Scenario>>,
    active: Option<ScenarioId>,
    switched_from: Option<ScenarioId>,
    last_mode: Mode,
    last_nav: usize,
}

impl Default for Manager {
    fn default() -> Self {
        Self {
            modules: registry(),
            active: None,
            switched_from: None,
            last_mode: Mode::Auto,
            last_nav: 0,
        }
    }
}

impl Manager {
    pub fn reset(&mut self) {
        self.active = None;
        self.switched_from = None;
        for m in &mut self.modules { m.reset(); }
    }

    fn find_mut(&mut self, id: ScenarioId) -> Option<&mut Box<dyn Scenario>> {
        self.modules.iter_mut().find(|m| m.id() == id)
    }

    fn detect(&self, objects: &[Object]) -> Option<ScenarioId> {
        self.modules.iter()
            .filter_map(|m| m.detect(objects).map(|score| (score, m.id())))
            .max_by_key(|(score, _)| *score)
            .map(|(_, id)| id)
    }

    /// Выполняет шаг активного сценария. При смене уровня (`nav_id`) или ручном переключении `mode` состояние сбрасывается.
    pub fn tick<'a>(&mut self, mode: Mode, nav_id: usize, objects: &'a [Object], now: Instant) -> Option<Directive<'a>> {
        if nav_id != self.last_nav || mode != self.last_mode {
            self.reset();
            self.last_nav = nav_id;
            self.last_mode = mode;
            if let Mode::Manual(id) = mode { self.active = Some(id); }
        }
        if mode == Mode::Off {
            self.publish_status("");
            return None;
        }
        if self.active.is_none() {
            self.active = match mode {
                Mode::Auto => self.detect(objects),
                Mode::Manual(id) => Some(id),
                Mode::Off => None,
            };
        }
        // До 2 переходов за тик (например, Захват → Зачистка → сразу возврат директивы Зачистки).
        for _ in 0..3 {
            let Some(cur) = self.active else { break };
            // В режиме Auto, если более приоритетный сценарий явно проявился, когда текущий Idle, переключимся ниже.
            let step = match self.find_mut(cur) {
                Some(m) => m.step(objects, now),
                None => Step::Idle,
            };
            match step {
                Step::Active(dir) => {
                    self.publish_status(dir.phase);
                    return Some(dir);
                }
                Step::Switch(next) if next != cur => {
                    self.switched_from = Some(cur);
                    self.active = Some(next);
                    if let Some(m) = self.find_mut(next) { m.reset(); }
                }
                Step::Switch(_) | Step::Idle => {
                    if mode == Mode::Auto {
                        if let Some(detected) = self.detect(objects).filter(|&d| d != cur) {
                            self.active = Some(detected);
                            self.switched_from = None;
                            if let Some(m) = self.find_mut(detected) { m.reset(); }
                            continue;
                        }
                    }
                    self.publish_status("");
                    return None;
                }
            }
        }
        self.publish_status("");
        None
    }

    pub fn status(&self, phase: &'static str) -> Status {
        Status { active: self.active, switched_from: self.switched_from, phase }
    }

    fn publish_status(&self, phase: &'static str) {
        if let Ok(mut s) = STATUS.lock() { *s = self.status(phase); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rarity;

    fn obj(kind: &str, hierarchy: &[&str], categories: &[&str]) -> Object {
        Object {
            pos: [10.0, 0.0, 0.0],
            kind: kind.into(),
            hierarchy: hierarchy.iter().map(|s| (*s).into()).collect(),
            categories: categories.iter().map(|s| (*s).into()).collect(),
            projected: None,
            distance: 10.0,
            rarity: Rarity::Unknown,
            head: None,
            service: false,
        }
    }

    #[test]
    fn capture_routes_to_target_then_switches_to_exterminate_on_enemy_zone() {
        let mut mgr = Manager::default();
        let t0 = Instant::now();
        let cap_target = obj("CaptureTargetObjectiveMarker", &["CaptureTargetObjectiveMarker", "AttackMarkerInfo", "ObjectiveMarkerInfo"], &["objectives"]);
        let enemy = obj("EliteSpacemanAvatar", &["EliteSpacemanAvatar", "LotusNpcAvatar"], &["enemies"]);
        let zone = obj("EnemyZoneMarkerInfo", &["EnemyZoneMarkerInfo", "AttackMarkerInfo", "ObjectiveMarkerInfo"], &["objectives"]);
        let exit = obj("ExitMarkerInfo", &["ExitMarkerInfo", "MarkerInfo"], &["objectives"]);

        // Фаза 1: Захват определился автоматически и ведёт к цели захвата.
        let frame1 = vec![cap_target.clone(), enemy.clone()];
        let d1 = mgr.tick(Mode::Auto, 1, &frame1, t0).expect("capture active");
        assert_eq!(mgr.active, Some(ScenarioId::Capture));
        assert_eq!(d1.phase, "Захват: цель");
        assert_eq!(d1.targets.len(), 1);
        assert_eq!(d1.targets[0].kind, "CaptureTargetObjectiveMarker");
        assert!(!d1.mark_visited);

        // Фаза 2: Лотус сменила план на Зачистку — цель захвата исчезла, появился EnemyZoneMarkerInfo.
        let frame2 = vec![zone.clone(), enemy.clone()];
        let d2 = mgr.tick(Mode::Auto, 1, &frame2, t0 + std::time::Duration::from_secs(1)).expect("switched to exterminate");
        assert_eq!(mgr.active, Some(ScenarioId::Exterminate));
        assert_eq!(mgr.switched_from, Some(ScenarioId::Capture));
        assert_eq!(d2.phase, "Зачистка: ближайший враг");
        assert_eq!(d2.style, RoutingStyle::Nearest);
        assert_eq!(d2.targets[0].kind, "EliteSpacemanAvatar");
        assert_eq!(d2.fallback[0].kind, "EnemyZoneMarkerInfo");

        // Фаза 3: Враги зачищены, появился NewExtractionMarker (extraction_unlocked) + ExitMarkerInfo (exit_pad) → эвакуация.
        let exit_pad = obj("ExitMarkerInfo", &["ExitMarkerInfo", "MarkerInfo"], &["exit_pad"]);
        let unlocked = obj("NewExtractionMarker", &["NewExtractionMarker", "ParticleSys"], &["extraction_unlocked"]);
        let frame3 = vec![exit_pad, unlocked, exit];
        let d3 = mgr.tick(Mode::Auto, 1, &frame3, t0 + std::time::Duration::from_secs(5)).expect("extraction");
        assert_eq!(d3.phase, "Зачистка: эвакуация");
        assert_eq!(d3.targets[0].kind, "ExitMarkerInfo");
    }

    #[test]
    fn manual_capture_also_switches_to_exterminate_when_target_vanishes_without_exit() {
        let mut mgr = Manager::default();
        let t0 = Instant::now();
        let cap_target = obj("CaptureTargetObjectiveMarker", &["CaptureTargetObjectiveMarker", "AttackMarkerInfo", "ObjectiveMarkerInfo"], &["objectives"]);
        let enemy = obj("RifleLancerAvatar", &["RifleLancerAvatar", "LotusNpcAvatar"], &["enemies"]);

        let f1 = vec![cap_target, enemy.clone()];
        assert_eq!(mgr.tick(Mode::Manual(ScenarioId::Capture), 1, &f1, t0).unwrap().phase, "Захват: цель");

        // Цель пропала, выхода нет, враги живы: до 11 с держим Захват (реплика Лотус), затем переключаем на Зачистку.
        let f2 = vec![enemy];
        let _ = mgr.tick(Mode::Manual(ScenarioId::Capture), 1, &f2, t0 + std::time::Duration::from_secs(1));
        assert_eq!(mgr.active, Some(ScenarioId::Capture));
        let _ = mgr.tick(Mode::Manual(ScenarioId::Capture), 1, &f2, t0 + std::time::Duration::from_secs(7));
        assert_eq!(mgr.active, Some(ScenarioId::Capture));
        let d = mgr.tick(Mode::Manual(ScenarioId::Capture), 1, &f2, t0 + std::time::Duration::from_secs(13)).expect("fallback switch");
        assert_eq!(mgr.active, Some(ScenarioId::Exterminate));
        assert_eq!(mgr.switched_from, Some(ScenarioId::Capture));
        assert_eq!(d.phase, "Зачистка: ближайший враг");
    }

    #[test]
    fn capture_normal_completion_routes_to_extraction() {
        let mut mgr = Manager::default();
        let t0 = Instant::now();
        let cap_target = obj("CaptureTargetObjectiveMarker", &["CaptureTargetObjectiveMarker", "ObjectiveMarkerInfo"], &["objectives"]);
        let exit = obj("ExitMarkerInfo", &["ExitMarkerInfo", "MarkerInfo"], &["objectives"]);

        let f1 = vec![cap_target];
        assert_eq!(mgr.tick(Mode::Auto, 1, &f1, t0).unwrap().phase, "Захват: цель");
        let f2 = vec![exit];
        let d = mgr.tick(Mode::Auto, 1, &f2, t0 + std::time::Duration::from_secs(2)).unwrap();
        assert_eq!(mgr.active, Some(ScenarioId::Capture));
        assert_eq!(d.phase, "Захват: эвакуация");
    }
}

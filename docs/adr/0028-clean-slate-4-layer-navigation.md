# ADR-0028: Чистая 4-слойная архитектура навигации (`Nav v2`) и удаление legacy-стека

**Статус:** `Accepted` (внедрено в `warframe-tas` на ветке `feat/nav-v2`, legacy-стек удалён, подтверждено `cargo test --workspace` и живыми прогонами `ukko`: лучший забег `100.9 s`, `11.7 m/s`, `wall_hits = 0`, `cam_accel_max = 71.5 rad/s²`, `mpc_ms p50 = 0.07 ms`).  
**Отменяет / заменяет (`Supersedes`):** `ADR-0021`, `ADR-0023` (часть `Local 3D` + `Tapered MPC`), `ADR-0025`, `ADR-0027`, а также подсистему `Locomotion Coordinator` / `MovementCore` из `ADR-0022`.  
**Опирается на:** `ADR-0001`, `ADR-0017`, `ADR-0020`, `ADR-0024` (`Indoor NavMesh`), `ADR-0026` (`PaddleOCR PP-OCRv5`).

## Context

После серии итераций (`ADR-0021..0027`) навигационный стек `wf_autopilot` / `wf_spatial` вырос до ~15 000+ строк пересекающихся слоёв: решётчатый 3D A* (`local_3d.rs`), `AirField`, `HudWaypointStabilizer` + `PortalPassthrough`, многолучевой `TasMpc` (`planners/*`), компилятор `Corridor Maneuver Plan`, `MovementCore`, 12 модулей `locomotion/*`, 1 855-строчный `EscapeSolver`, `CapabilityModel` и старый `TasInputArbiter`.

Анализ реплеев `WFS3` и живой трассировки выявил системные дефекты прежней архитектуры:
- **Частые перестроения коридора (`33–61` за забег)** и торможения перед дверными проёмами из-за следования локальному `HUD Waypoint` вместо полномиссионного маршрута.
- **Конфликты между слоями управления** (`MPC` vs `EscapeSolver` vs `PortalPassthrough` vs `LocomotionCoordinator`), приводившие к пинг-понгу в коридорах, микро-подпрыгиваниям у стен, `7–17` `wall_hits` и всплескам камеры до `225.9 rad/s²`.
- **Вертикальные затупы** на многоэтажных шахтах и ложные откаты `partial`-маршрутов.
- **Скрытая сложность обслуживания** из-за дублирования логики между `local_3d`, `air_field`, `mpc`, `planners/*`, `locomotion/*` и `movement_core`.

## Decision

Перевести всю навигацию на **чистую 4-слойную архитектуру (`Nav v2`)** поверх `Indoor NavMesh` (`ADR-0024`) и полностью удалить устаревший навигационный стек (`~15 000+` строк кода, мёртвые ключи `mpc_cfg` / `nav_mode` / `use_indoor_navmesh` и устаревшие тесты):

1. **Слой 1 — Геометрия и внутрисессионные угрозы (`wf_spatial::navmesh` + `wf_autopilot::session_hazards`)**:
   - **Indoor NavMesh** (`Recast + Detour`, `agentRadius = 0.36 m`, `agentHeight = 1.0 m`, сшивание порогов дверей Бездны в `wf_recast_shim.cpp`) с **Clearance-Biased Portal Funnel** (`funnel.rs`, проверка `corridor_sweep`) и богатыми метаданными каждого сегмента (`CorridorSegment`: `portal_width_m`, `ceiling_h_m`, `turn_angle_rad`, `edge_kind`, `link_user_id`).
   - Расширенные **Parkour Off-Mesh Link**, включая `WallHopShaft` (вертикальные шахты `+4..22 m` с метаданными стены и `apex_y_m`) и O(1) динамические штрафы проваленных линков (`penalize_link` без пересборки тайлов).
   - **HazardDetector** (`session_hazards.rs`): единый RAM-реестр внутрисессионных угроз `SessionHazard` (`ForceField`, `RespawnPit`, `Laser`, `LockedDoor`, `StaticPin`), передаваемых как read-only `DynamicCostBox` в Detour без мутации полигонов тайлов.

2. **Слой 2 — Полномиссионная маршрутизация и ландшафт (`wf_autopilot::goal_router` + `wf_autopilot::nav_v2::landscape`)**:
   - **GoalRouter** (`goal_router.rs`): строит единый **Navigation Corridor** напрямую к истинной `mission_goal` по всему `Indoor NavMesh`. Опциональный `HUD Waypoint` используется строго как топологический tie-breaker развилок (без `PortalPassthrough` и торможения на порогах) и кратковременный fallback только пока не запечён стартовый тайл или полный путь разорван.
   - Строго **3 события перестроения** после `Initial`: `GoalChanged`, `HazardIntersected` и `OffCorridor` (с защитой от перезаписи полного маршрута деградировавшим `partial`-тупиком в пределах `18 m` XZ).
   - **TelemetrySanitizer**: 11-точечная санитизация сырой памяти (`pos`, `vel`, `grounded`, детекция телепортов и выбросов).
   - **LandscapeTopologyBridge** (`nav_v2/landscape.rs`): адаптер открытых локаций `WorldTopology::Landscape` поверх `TerrainSkyRouter` и `CaveTransitionDetector`.

3. **Слой 3 — Тактическое исполнение (`wf_autopilot::nav_v2::{ahead, executor, vertical_recovery, arrival, adapters, pipeline}`)**:
   - **AheadWindow** (`ahead.rs`): за O(1) снимает геометрию ближайших ~35 м коридора (`straight_m`, `turn_angle_rad`, `min_ceil_h`, `portal_width_m`, пропуск микро-фасок `< 0.90 m`, `door_ahead`, `barrier_ahead`).
   - **TacticalSkillExecutor** (`executor.rs`): детерминированный конечный автомат паркура (`ParkourLaunch`, `AirChain`, `LandingCancel`, `GroundCruise`, `CornerAlign`, `ParkourLink`, `PrecisionStop`, `HazardRecovery`) с прямым `capsule_sweep` контролем безопасности — заменяет beam-search `TasMpc` со временем тика `p50 = 0.07–0.08 ms`.
   - **VerticalAndRecoveryController** (`vertical_recovery.rs`): пошаговое прохождение `WallHopShaft` (отскоки от стен шахты, штраф линка после 2 промахов) и единый каскад `StaticPin` / `HazardRecovery` (с приоритетом `AirRoll` в воздухе), заменяющий 1 855-строчный `EscapeSolver`.
   - **PrecisionArrivalController** (`arrival.rs`): точная остановка с индивидуальными радиусами по типу цели (`PressurePlate = 0.45 m`, `ExtractionPad = 0.60 m`, `InteractX = 1.20 m` с шагом до `0.65 m`, `Console = 1.25 m`, `settled_for_x <= 1.35 m`).
   - **PolicyAdapter** (`adapters.rs`): единый слой применения `LocomotionPolicy` для всех 7 фреймов (`Titania`, `Wukong`, `Nova`, `Volt`, `Gauss`, `Zephyr`, `Saryn`), `Operator VoidSling` (выкл. по умолчанию), `Archwing` и `K-Drive` поверх `NavV2Pipeline` (`pipeline.rs`).

4. **Слой 4 — Предиктивный арбитр ввода и камеры (`wf_autopilot::nav_v2::arbiter`, `arbiter_scurve`, `tas_arbiter`)**:
   - **PredictiveInputArbiter** (`nav_v2/arbiter.rs`) на `250 Hz` с плоским владением вводом **FlatInputOwner** (`PauseOrModal > FocusGuard > CombatPriority > Interact > NavSkill`), общим `SCurveCameraArbiter` (`<= 75 rad/s²`, номинальный/срочный лимиты `34 / 44 rad/s²`), `PxPerRadCalibrator` и `KeySequencer` (включая `schedule_landing_cancel` 240 ms `Ctrl` через приземление и импульсный `schedule_slide_burst` 180/340 ms).
   - **GuardOrchestrator** (`guards/`) и **MissionDirector** (`director/`) сохранены как чистые независимые модули безопасности и логики миссий.

## Considered Options

- **Продолжать донастраивать `TasMpc` + `Corridor Maneuver Plan` (`ADR-0027`) + `EscapeSolver`**: отвергнуто — наслоение 4 планировщиков и 1 855-строчного аварийного контроллера порождало трудновоспроизводимые конфликты фаз и высокую стоимость любых правок.
- **Оставить `Local 3D PhysX Router` как вечный fallback в `GoalRouter`**: отвергнуто — Stage-1 параллельное запекание `Indoor NavMesh` вокруг игрока занимает `< 50 ms`; прямой fallback по `HUD Waypoint` закрывает окно старта без удержания 1 800 строк решётчатого 3D A*.
- **Сохранить legacy-модули под feature-флагом**: отвергнуто — двойное сопровождение нарушает принцип минимальной кодовой базы и замедляет рефакторинг.

## Consequences

- Удалены `wf_spatial::local_3d` (A* роутер, оставлены только общие `Local3DPath`, `SMOOTH_CLEARANCE_MIN_M`, `seg_hits_aabb`, `audit_corridor_clips`), `wf_autopilot::{air_field, capabilities, escape, hud_waypoint, locomotion, movement_core, mpc, planners}`, `TasPlanner` и `TasInputArbiter`, а также мёртвые поля `mpc_cfg`, `nav_mode`, `use_indoor_navmesh` в `UnifiedTasConfig`.
- Время планирования тика снизилось до `p50 = 0.07–0.08 ms`, ускорения камеры стабильно укладываются в `<= 75 rad/s²` (`p95 = 25.8–33.6 rad/s²`), в живых прогонах `ukko` достигнуты `0` `wall_hits` и `11.7 m/s` (`100.9 s` полный забег, `0` затупов обхода), а офлайн-бенчмарк `wfs3_wall_hop_shaft_vertical_stall_bench` сократил вертикальные затупы (`17 -> 9`).
- Открытое ограничение: в редкой многоуровневой комнате Бездны с закрытой лифтовой шахтой (`dy = +25.4 m`, зафиксировано в `tas_1796634280979`) статическая связность зависит от активации лифта/консоли на уровне `MissionDirector`, а не от паркур-линков.

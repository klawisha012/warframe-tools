# ADR-0029: Nav v2 Speed & Stability Suite (45–60s Target)

- **Статус:** Active
- **Дата:** 2026-12-07
- **Связанные ADR:** [ADR-0001](0001-pure-3d-physx-bvh-and-spatial-hash.md), [ADR-0024](0024-indoor-navmesh-and-parkour-offmesh-links.md), [ADR-0028](0028-clean-slate-4-layer-navigation.md)

## Контекст

Форензик-аудит 15 прогонов `ukko` на базовом `Nav v2` (`ADR-0028`) выявил 6 системных ограничений скорости и стабильности:
1. Неоткалиброванная физика импульсов (`35–38 м/с` и `+4.8..+5.0 м` реального `BulletJump` против хардкодных порогов `21 м/с` и плоской проверки отрезка вместо параболы).
2. Повторные петли `StaticPin` без локальной памяти отказов (`redundant_static_pin_replan` гасил реплан до 7 раз подряд).
3. Эскейп в `RespawnPit` без проверки пола и зацикливание `curb_step_auto_hop` у невысоких стен.
4. Перелёты `GuidedClimb` и обратные отскоки `WallHopShaft` на вертикальных шахтах.
5. Погоня «в хвост» за движущейся целью захвата и замирание на эвакуации (`r = 2.2 м`).
6. Избыточные аллокации `Vec` в `Geometry::candidates_box`, 3-кратный расчёт `Wall Clearance` за тик, линейный перебор хорд в `FlightFollowCorridor` и резкие углы SSFA без учёта ширины коридора.

## Решение

Расширяем 4-слойную архитектуру `Nav v2` без возврата к перебору 360°-углов и MPC:
1. **Слой 1 (`wf_spatial` + `session_hazards`)**:
   - Иерархический 3D top-level SAH BVH по формам в `Geometry` с thread-local zero-alloc scratch и однопроходным `Geometry::closest_point_and_normal` (1 вызов `Wall Clearance` на тик вместо 3).
   - Time-weighted зоны проходимости `AREA_WIDE` (`>= 1.5 м`, cost `1.0`), `AREA_WALKABLE` (`1.35`), `AREA_NARROW` (`< 0.9 м`, cost `2.0`) через `rcBuildDistanceField` + 2-pass morphological opening (все стоимости `>= 1.0`, эвристика A* строго допустима) и FFI `move_along_surface`.
   - Minimum-Curvature **Elastic Band Funnel** сглаживание порталов в `funnel.rs` с сохранением зазора к стенам, блокировкой `Doorway`/`LowVent`/`step_hop` и строгим откатом клипующих хорд (`wall_clips == 0`).
   - RAM-память отказов **SpatialFailureMemory** (`session_hazards.rs`, без дискового I/O): 1-й удар подавляет `BulletJump`/`curb_hop` в радиусе `3.5 м` (`TTL 12 с`), 2-й+ штампует `DynamicCostBox 50×` (`TTL 25 с`) и обходит `redundant_static_pin_replan`.
2. **Слой 2 (`goal_router` + `adapters`)**:
   - Оконная zero-alloc проекция на полилинию (`AheadWindow::compute_with_hint`, `GoalRouter::project_polyline_windowed`), `O(log N)` экспоненциальный бинпоиск хорд в `FlightFollowCorridor`/`shortcut_flight_3d` и **Predictive Capture Intercept** (`predict_intercept_goal`) вдоль `Indoor NavMesh` через `move_along_surface`.
3. **Слой 3 (`nav_v2/{ballistics,corridor_dp,executor,vertical_recovery,arrival}`)**:
   - Онлайн-идентификатор импульсов **ImpulseCalibrator** (ограниченный RLS с забыванием → калиброванный `PhysicsModel`), аналитический решатель питча `solve_ballistic_pitch`, 4-хордовая параболическая труба `sweep_parabolic_tube` и `predict_impact_point`.
   - Субмиллисекундный 1D **Corridor Velocity DP** (`plan_parkour_chain`, `45 м`, DAG по фазам паркура, zero-alloc inner loop, `< 0.1 мс`), подключённый через `ParabolicArcChecker` к `sweep_parabolic_tube`.
   - Масштабирование порогов `TacticalSkillExecutor` от калиброванного `PhysicsModel`, анти-баунс `curb_step_auto_hop` с проверкой пола за бордюром, floor-verified эскейп `compute_wall_separation_dir_xz`, closed-loop прогноз приземления в `GuidedClimb`, forward-halfplane `WallHopShaft` и активная спиральная эвакуация (`EXTRACTION_PAD_RADIUS_M = 0.65 м`).

## Последствия

- Сохранена строгая compile-time изоляция `wf_spatial` / `wf_autopilot` и нулевой дисковый I/O.
- Все 8 модулей проверены детерминированными синтетическими 3D-тестами (`wf_spatial` + `wf_autopilot`), `wall_clips == 0`.
- Появились два новых доменных модуля `nav_v2/ballistics.rs` и `nav_v2/corridor_dp.rs`, отражённых в `ARCHITECTURE.md`, `GLOSSARY.md` и Excalidraw-чертеже.

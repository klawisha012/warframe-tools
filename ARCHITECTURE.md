# Архитектура Warframe Tools (`ARCHITECTURE.md`)

> **Визуальный чертёж (7 фреймов Excalidraw):** [`docs/architecture/warframe-tools-architecture.excalidraw`](docs/architecture/warframe-tools-architecture.excalidraw)
> - **Фрейм 1:** Абстрактная архитектура (`C4 Container` — Pure 3D Lock-Free Autopilot)
> - **Фрейм 2:** Декомпозированная архитектура (`[svc]` / `[mod]` / `[infra]` и неблокирующие контуры)
> - **Фрейм 3:** Сквозной сценарий `1 -> 9` (закрытые миссии + открытые миры) и контуры защиты от затупов
> - **Фрейм 4:** Выбор архитектурных решений (`ADR-0001`, `ADR-0009 (rev)`, `ADR-0015`, `ADR-0017`, `ADR-0018 (rev)`, `ADR-0019`, `ADR-0020`, `ADR-0022`, `ADR-0024`, `ADR-0026`, `ADR-0028`), аналоги и уровни масштабирования
> - **Фрейм 5:** Карта репозитория — корневой Monorepo (`5 crates + 4 apps + tools/dumper`)
> - **Фрейм 6:** Структура `crates/` (строгий compile-time DAG без дублей и платформенных утечек)
> - **Фрейм 7:** Структура `apps/` (4 приложения) и `tools/dumper/`

---

## 1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`)

| Сущность | Тип | Стек | Ответственность |
| :--- | :--- | :--- | :--- |
| `warframe-tas` | `[svc]` | Rust (headless, `ArcSlot`) | Headless-демон автопилота (управление по HTTP `:17845` с localhost CORS/`OPTIONS` и хоткеям `F6`/`F8`/`End`): 60 Гц планировщик (`NavV2Pipeline` + `MissionDirector` + `GuardOrchestrator`) + 250 Гц исполнитель ввода (`PredictiveInputArbiter`), фоновый `NavMeshWorker` (`Indoor NavMesh`, приоритетный Stage-1 вокруг игрока + полный уровень), `ui_vision` (OCR запуск миссий через персистентный `PaddleOCR PP-OCRv5` воркер на `rapidocr` GPU/CPU, голосование endless, мини-игры), парсер `eelog`, фоновый `AsyncReplayWriter`, локальный `Dev HTTP API` с атомарным автосохранением `Locomotion Policy` в `config/tas.toml`. |
| `wf-overlay` | `[svc]` | Tauri v2 + SolidJS / TypeScript / Vite / Tailwind CSS | Тонкий настольный web-оверлей и автономная браузерная веб-консоль поверх `warframe-tas` (исключительно по локальному HTTP `:17845`): прозрачный click-through HUD-бейдж (`always-on-top`) и раскрываемая по `Insert` 5-вкладочная панель/консоль (**Локомоция**, **Автоход**, **Бой и Оружие**, **Объекты**, **Тюнинг и Трейс**) с живым инспектором телеметрии. |
| `wf_autopilot` | `[svc]` | Rust (`rlib`, чистый домен) | Детерминированный 4-слойный мозг бота без OS/UI/FS (`ADR-0028`): `MissionDirector` (универсальный 8-атомный автомат миссий, барьеров, ротаций и хабов NPC), `GuardOrchestrator` (`SafetySession`-гарды в `guards/safety.rs`), `MinigameSolver` (взлом Гринир/Корпус), `HazardDetector` (`SessionHazard` в RAM), `GoalRouter` + `TelemetrySanitizer` + `LandscapeTopologyBridge`, `NavV2Pipeline` (`AheadWindow` + `TacticalSkillExecutor` + `VerticalAndRecoveryController` + `PrecisionArrivalController` + `PolicyAdapter` для 7 фреймов, `VoidSling`, `Archwing`, `K-Drive`), `TasCombat`, `PredictiveInputArbiter` (`FlatInputOwner` + `SCurveCameraArbiter` + `KeySequencer`). |
| `wf_spatial` | `[svc]` | Rust (`rlib`, чистая 3D-геометрия) | Чистый 3D пространственный движок поверх `Static World Collision` (`PhysX BVH`, `WFG2`), `DynamicObstacle` и `HeightField`: `Indoor NavMesh` (статически слинкованный C++ `Recast + Detour`, Clearance-Biased Portal Funnel, `CorridorSegment` метаданные) + `Parkour Off-Mesh Link` (включая `WallHopShaft` и O(1) динамические штрафы линков), `Kinodynamic Reachability Table` (`reachability`), `TerrainSkyRouter` + `CaveTransitionDetector` (`WorldTopology::Indoor` / `Landscape`), общие 3D-утилиты `Local3DPath` / `audit_corridor_clips`, 3D `LevelGeometry` + `analyze_path_clearance` (`Clipping <0.45m / <0.75m`) и 3D-пикинг. |
| `wf_mem` | `[mod]` | Rust (`rlib`, `#[cfg(windows)]`) | Единственный read-only адаптер памяти (`ReadProcessMemory`): живая поза и матрица камеры, `Static World Collision`, `Sight Geometry`, `Visual Static Geometry`, `HeightField`, `DynamicObstacle`, сущности и маркеры, `HUD Waypoint Pipeline`, `capability_reader` (`PowerSuit`, `FlightJetPack`, `LotusVehicleAvatar`, `CombatOperatorAvatar`), `PlayerVitals` и `WeaponState`. Без дискового тайл-кэша и без чтения игрового `Navigation Mesh`. |
| `wf_replay` | `[mod]` | Rust (`rlib`, `serde`) | Асинхронная потоковая запись `WFR1` и чистый 3D-формат сцен `WFS3` (`SceneDump` без `NavSnap`, без legacy `WFS1`/`WFS2`/`.wfscene`), ротация `ReplayStore` (`30` обычных + `20` аномалий, лимит `3 GiB`), headless 3D-аудит геометрии, офлайн-рейкаст и офлайн `Indoor NavMesh` планировщик (`geometry_audit`), 10-классовый 3D-классификатор первопричин (`root_cause`) и `HotspotAnalyzer` по 3D-секторам `sec_X_Z`. |
| `wf_proto` | `[mod]` | Rust (`rlib`, `serde`) | Чистые wire-DTO для `Dev HTTP API` (`GET /state` с `LocomotionStateDto`, `/world`, `/route?audit=1`, `/trace/*`, `/run`, `/tune`), контракты `LocomotionPolicy` / `FrameSourceMode` / `FrameAbilityToggles`, телеметрия SLA и схемы конфигов `config/keybinds.toml` (нулевые внутренние зависимости). |
| `wf-dev` | `[svc]` | Rust CLI | Тонкий агентный CLI без зависимости от `wf_spatial`: живые прогоны (`bench`, `run`, `reload --build`, `state`, `world`, `route --audit`, `objects`, `trace`, `tune`, `compare [--best]`, `mission`, `input`, `screenshot`) и офлайн 3D-анализ реплеев (`replay list/report/hotspots/audit/raycast/plan/events/slice/diff/batch/open`). |
| `wf-replay` | `[svc]` | Rust GUI (`eframe/glow`) | Нативный 3D-просмотрщик `WFR1`/`WFS3`: 3D OpenGL-вьюпорт (камеры `За ботом`, `Свободная`, `От 1-го лица`) с GPU-буферами в памяти, оверлей `Indoor NavMesh` (`navmesh_overlay`), 3D-подсветка `Clipping (<0.45m / <0.75m)`, 3D click-to-inspect коллайдеров, динамические цели (`Dynamic Target` / NPC), Инспектор кадра и таймлайн. |
| `tools/dumper` | `[svc]` | Python 3.10+ (`ctypes`) | Read-only дамп RTTI-иерархии и `PhysX`, PE-сигнатурный поиск корневых указателей, экспорт оффсетов в `generated/offsets/`. |
| `ReplayStore WFR1/WFS3` | `[infra]` | Local FS | `%LOCALAPPDATA%/warframe-overlay/replays` — потоковые `frames.bin` (`WFR1`) + `world*.wfs` (`WFS3`) + `meta.json` в фоне (`0 мс` задержки управления); двухпульная ротация `30 + 20` (лимит `3 GiB`). |
| `In-Session Hazard RAM` | `[infra]` | RAM only | Внутрисессионный реестр `SessionHazard` (`UpdraftCylinder`, `RespawnPit`, `LockedDoor`) и штрафов `Parkour Off-Mesh Link` в RAM на время забега (сбрасывается при смене миссии, без записи на диск). |
| `Offsets & Keybinds` | `[infra]` | Codegen / TOML | `generated/offsets/{offsets.rs, warframe_x64_exe.json, physx_dll.json}` + `config/{keybinds.toml, tas.toml}`. |
| `Bench Runs & Trace` | `[infra]` | Local FS / RAM | `%LOCALAPPDATA%/warframe-tools/runs.jsonl` (база сравнений `wf-dev compare`) и in-memory `TraceSamples`. |

---

## 2. Масштабирование и целевые уровни охвата (Target = Tier 2)

- **Целевой тир:** **Tier 2 — Universal Star Chart + Open-World Nav v2 Autopilot** (1 локальный клиент `Warframe.x64.exe`, все типы узлов карты + открытые ландшафты до `4×4 км`, целевые рамки: `max_dt <= 55 мс`, `stuck_timeout = 0`, `wall_clips = 0`, `cam_accel_max <= 75 rad/s²`).
- **Первичное узкое место на целевом тире:** смена бинарных смещений `Warframe.x64.exe` при выходе крупных обновлений игры — купируется PE-сигнатурным сканером и авто-экспортом `tools/dumper -> generated/offsets/`.

| Параметр | Tier 1: Гибридный 2D/NavMesh *(Было)* | **Tier 2: Clean-Slate 4-Layer Nav v2 *(Текущий)*** | Tier 3: Регрессионная ферма *(Будущее)* |
| :--- | :--- | :--- | :--- |
| **Охват миссий и карт** | Зависимость от игрового `Navigation Mesh`, `HPA*` и тайл-кэша | Все миссии Звёздной карты (`Indoor NavMesh` + `GoalRouter` напрямую к `mission_goal` с `HUD Waypoint` tie-breaker) + открытые миры `4×4 км` (`LandscapeTopologyBridge` / `TerrainSkyRouter`) | Автоматический ночной прогон всего пула миссий на `N` стендах после каждого патча |
| **Локомоция и билды** | Ручной выбор профиля, дублирование MPC и `CapabilityModel` | `TacticalSkillExecutor` + `PolicyAdapter` под `Locomotion Policy` (живое управление через `wf-overlay` / `wf-dev`): `Parkour`, `Archwing`, `K-Drive`, `VoidSling` (выкл. по умолчанию) и скиллы 7 фреймов `Titania / Wukong / Nova / Volt / Gauss / Zephyr / Saryn` | Авто-калибровка новых варфреймов и оружия по телеметрии живых прогонов |
| **Потоки и навигация** | `AsyncTileCache` на диске, решётчатый `local_3d` A* и beam-search MPC | Lock-free `ArcSlot` + `NavMeshWorker` (Stage-1 `< 50 ms`) + `AsyncReplayWriter`, полномиссионный `Navigation Corridor` (строго 3 события ребилда), детерминированный `TacticalSkillExecutor` (`p50 ~0.07–0.08 ms`) | Централизованный прогон синтетических и записанных `WFS3` сцен в CI |
| **Выход из затупов** | `TabooMemory` или 1 855-строчный `EscapeSolver` | Единый `HazardDetector` (`UpdraftCylinder`/`RespawnPit` → `AREA_HAZARD`/`AREA_PIT`, `LockedDoor` → read-only `DynamicCostBox`) + `VerticalAndRecoveryController` (`WallHopShaft`, 2-miss штраф линка, `StaticPin` / `AirRoll`-каскад) | Автоматическая кластеризация новых геометрий из пула аномалий `WFS3` |
| **Артефакты и реплеи** | `WFS1`/`WFS2` + `NavSnap`, 2D PNG-рендер, 2D/3D просмотрщик | Чистый 3D `WFR1`/`WFS3` без `NavSnap`, 3D-only `wf-replay` с `navmesh_overlay` и `Clipping (<0.45m / <0.75m)`, группировка хотспотов по 3D-секторам `sec_X_Z` | Централизованное хранилище аномальных `WFR1`/`WFS3` + CI-проверка дампера |

---

## 3. Структура репозитория и маппинг модулей

- **Топология:** Корневой **Cargo Workspace** (`5 crates + 3 Rust apps`) + отдельное приложение `apps/wf-overlay` (`Tauri v2 + SolidJS`, исключено из корневого Cargo workspace) — всего **`5 crates + 4 apps`** + Python-пакет `tools/dumper/` + `generated/offsets/` и `config/`.
- **Стиль кода:** Hexagonal / Pure-Core Workspace — детерминированные крейты `wf_spatial` и `wf_autopilot` не содержат кода ОС/UI/ФС; вся работа с потоками, памятью, диском и окнами изолирована в `apps/*` и адаптерах `wf_mem` / `wf_replay`.
- **Удалённый legacy-балласт (`#75` и `Nav v2 #166` / `ADR-0028`):**
  - В `#75`: игровой `Navigation Mesh`, `HPA*`, `TabooMemory`, `ClearanceField`, `WorldClearance`, `WFG1`/`WFS1`/`WFS2`, 2D-карта и эндпоинты `/map`, `/tiles*`.
  - В `#166` (`ADR-0028`): решётчатый 3D A* (`plan_local_3d` / `Local3DConfig`), `air_field` (`AirField`/`SkyRayField`), `hud_waypoint` (`PortalPassthrough`), `mpc` (`TasMpc`), `planners/*`, `escape` (`EscapeSolver`), `movement_core` (`MovementCore`), `capabilities`, `locomotion/*`, `guards/navigation.rs` (Tier-3 навигационные гарды), `PreAlignGate`/`TransitionGate`, `TasPlanner`, `TasInputArbiter`, а также мёртвые ключи `mpc_cfg` / `nav_mode` / `use_indoor_navmesh`.

| Компонент (`[svc]` / `[mod]`) | Стек / Слой | Путь в репозитории | Ключевые опорные файлы |
| :--- | :--- | :--- | :--- |
| `wf_proto [mod]` | Rust / Wire & Config | `crates/wf_proto/` | `src/{lib,contracts,dev_proto,workers}.rs` |
| `wf_spatial [svc]` | Rust / Pure 3D Spatial Core | `crates/wf_spatial/` | `src/{lib,physx,local_3d,reachability,level_render,physics,telemetry}.rs`, `src/landscape/mod.rs`, `src/navmesh/{mod,types,ffi,triangulate,funnel,offmesh_links,router,corridor}.rs`, `vendor/recastnavigation/` |
| `wf_autopilot [svc]` | Rust / Pure 3D Nav v2 Brain | `crates/wf_autopilot/` | `src/{lib,goal_router,session_hazards,physics,state,abilities,tas_combat,minigames,tas_arbiter,arbiter_scurve}.rs`, `src/nav_v2/{mod,ahead,executor,vertical_recovery,arrival,adapters,arbiter,pipeline}.rs`, `src/director/{mod,entity_predicates,barriers}.rs`, `src/guards/{mod,safety}.rs` |
| `wf_mem [mod]` | Rust / Win32 RO Adapter | `crates/wf_mem/` | `src/{lib,offsets,reader,hud_waypoint,capability_reader,vitals,names,world_shims}.rs` |
| `wf_replay [mod]` | Rust / Async WFR1 + WFS3 | `crates/wf_replay/` | `src/{lib,scene,replay,async_writer,geometry_audit,root_cause}.rs` |
| `warframe-tas [svc]` | Rust / Headless Runtime | `apps/warframe-tas/` | `src/main.rs`, `src/runtime/{mod,arc_slot,eelog,input_lease,navmesh_worker}.rs`, `src/tas/{mod,config,engine,dev_api}.rs`, `src/ui/{mod,capture,modal_worker,launcher_worker,ocr_worker}.rs`, `src/ui_vision.rs`, `scripts/ocr_worker.py` |
| `wf-overlay [svc]` | Tauri v2 + SolidJS / WF Overlay | `apps/wf-overlay/` | `package.json`, `src/{App.tsx,api.ts,types.ts}`, `src/components/{ControlPanel,HudBadge,TabViews,Icons}.tsx`, `src-tauri/src/{main,lib}.rs`, `src-tauri/tauri.conf.json` |
| `wf-replay [svc]` | Rust / 3D Replay GUI | `apps/wf-replay/` | `src/{main,replay_3d,replay_inspector,navmesh_overlay}.rs` |
| `wf-dev [svc]` | Rust / Agent CLI | `apps/wf-dev/` | `src/{main,live,replay_cmd,replay_geo,compare}.rs` |
| `tools/dumper [svc]` | Python / RE Suite | `tools/dumper/` | `wfmem.py`, `entity_dump.py`, `hud_waypoint_probe.py` и вспомогательные скрипты дампа |

### Правила границ зависимостей (Compile-Time Import Guard)

| Источник (путь) | Запрещённый импорт | Правило / Причина |
| :--- | :--- | :--- |
| `crates/wf_proto` | Любые крейты workspace, `eframe`, `rayon`, `windows` | Базовый контракт DTO и конфигов (`serde`). |
| `crates/wf_spatial` | `wf_autopilot`, `wf_mem`, `wf_replay`, `windows`, `std::fs`, `eframe` | Чистое 3D геометрическое ядро данжей и открытых миров. |
| `crates/wf_autopilot` | `wf_mem`, `wf_replay`, `windows`, `eframe`, `mlua`, `std::fs`, `std::net` | Детерминированный 3D-мозг бота; получает мир только через `TasWorldRef` и `NavMeshQueryBackend`. |
| `crates/wf_mem` | `wf_autopilot`, `wf_replay`, `eframe` | Единственный крейт во всём workspace с Win32 `ReadProcessMemory`. |
| `crates/wf_replay` | `wf_autopilot`, `wf_mem`, `eframe`, `windows` | Независимый стриминг `WFR1`/`WFS3` и анализ `HotspotAnalyzer`. |
| `apps/wf-dev` | `wf_spatial`, `wf_autopilot`, `wf_mem`, `eframe` | Тонкий HTTP/CLI клиент (`wf_proto` + `wf_replay`). |
| `apps/wf-overlay` | `wf_spatial`, `wf_autopilot`, `wf_mem`, `wf_replay` | Тонкий настольный оверлей и веб-консоль (`Tauri v2 + SolidJS`), не зависит напрямую от крейтов ядра и общается с `warframe-tas` только по локальному HTTP `:17845` (`GET /state`, `/objects`, `/route?audit=1`, `/tune`; `POST /ctrl`, `/tune`, `/tune/reset`, `/trace/*`, `/cancel`; `OPTIONS`). |
| `apps/wf-replay` | `wf_autopilot`, `wf_mem`, `wf_proto` | Чистый 3D OpenGL-просмотрщик (`wf_replay` + `wf_spatial` + `eframe/glow`). |
| `apps/*` | `#[path = "..."]`, импорты соседних `apps/*` | Бинарники связывают крейты и общаются только через HTTP `:17845` или файлы `WFR1`/`WFS3`. |

---

## 4. Выбор стека и архитектурные решения (ADR Index)

| ADR | Слой | Статус | Выбранное решение | Ключевые аналоги | Причина выбора (кратко) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **ADR-0001** | Spatial `[svc]` | Active | Pure 3D PhysX BVH (`Static World Collision` + `HeightField` + `DynamicObstacle`, `WFG2`) | Игровой `Navigation Mesh`, плотные воксели | Единый источник 3D-истины для навигации, капсульных проверок, дверей и открытых миров из памяти `PhysX 4.1`. |
| **ADR-0009 (rev `#75`)** | Replay `[svc]` | Active | Чистый 3D-формат `WFR1`/`WFS3` без `NavSnap` и 3D-only `wf-replay` (`egui/glow`) + 3D `Clipping (<0.45m / <0.75m)` | 2D/3D вьюер с `TabooMemory`, совместимость с `WFS1`/`WFS2` | 2D-карта, игровой `Navigation Mesh` и `TabooMemory` создавали шум; чистый 3D `WFS3` компактен и самодостаточен. |
| **ADR-0015** | Dev CLI `[svc]` | Active | Единый `wf-dev` + HTTP `:17845` + пул аномалий `30+20` + прямой 3D `route --audit` | Разрозненные скрипты отладки, 2D PNG `/map` | Быстрый JSON-цикл диагностики и 3D-аудит клиппинга без лишних 2D-рендеров. |
| **ADR-0017 (ext ADR-0020)** | Workspace | Active | Корневой Workspace: `5 crates + 4 apps` (`3 Rust apps` в Cargo workspace + `apps/wf-overlay` на Tauri v2) + `tools/dumper` | Монолит с `#[path]`, внешние FFI DLL | Жёсткие compile-time границы крейтов, изоляция веб-оверлея от Rust-ядра и нулевой мёртвый код. |
| **ADR-0018 (rev `#75`, ext ADR-0028)** | Runtime `[svc]` | Active (runtime) | Lock-free `ArcSlot` + `AsyncReplayWriter` + `TerrainSkyRouter` (Landscape); indoor-роутинг переведён на `Indoor NavMesh` + `Nav v2` (`ADR-0024`/`ADR-0028`) | `AsyncTileCache` на диске, синхронная запись | Сохраняет 60/250 Гц без блокировок I/O и дискового тайл-кэша. |
| **ADR-0019 (ext ADR-0020)** | Brain `[svc]` | Active | Универсальный 8-атомный граф `MissionDirector` + `SCurveCameraArbiter` | Отдельный код под каждую миссию | Покрывает закрытые миссии и открытые миры под управлением `Locomotion Policy`. |
| **ADR-0020** | Overlay & Policy `[svc]` | Active | Тонкий Tauri v2 + SolidJS web-оверлей `wf-overlay` (HTTP `:17845`) + `Locomotion Policy` (7 фреймов, Оператор выкл. по умолчанию, атомарный `config/tas.toml`) | Встроенный `egui`-оверлей; Electron | Сохраняет `warframe-tas` строго headless (`0` UI-фризов) с единым источником истины `config/tas.toml`. |
| **ADR-0021** | Indoor Nav & MPC `[svc]` | **Superseded by ADR-0028** | Историческое упрощение legacy `Navigation Corridor` + `TasMpc` + `EscapeSolver` | — | Полностью заменено 4-слойным `Nav v2` (`GoalRouter` + `TacticalSkillExecutor` + `HazardDetector`). |
| **ADR-0022** | Workers & Guards `[svc]` | Partially Superseded by ADR-0028 | ([`0022-worker-and-guard-orchestration.md`](docs/adr/0022-worker-and-guard-orchestration.md)) Активны `GuardOrchestrator`, `InputLease`, `ConsoleHackingWorker`, `WorldBarrierWorker`, `ModalVisionWorker`; `Locomotion Coordinator`/`MovementCore` заменены `Nav v2` | Поток ОС на каждый воркер | Сохраняет монопольный `InputLease` и двухуровневую безопасность `GuardOrchestrator` без конфликта «двух мозгов». |
| **ADR-0023** | Reachability `[svc]` | Partially Superseded by ADR-0028 | ([`0023-kinodynamic-reachability-and-tapered-mpc.md`](docs/adr/0023-kinodynamic-reachability-and-tapered-mpc.md)) Активна **Kinodynamic Reachability Table** (`wf_spatial::reachability`) для оценки `Parkour Off-Mesh Link`; `Local 3D` и `Tapered MPC` удалены | Онлайн-интегрирование в A* | Быстрая LUT-оценка прыжков и подъёмов в `dtQueryFilter::getCost`. |
| **ADR-0024** | Indoor Nav `[svc]` | Active | **Indoor NavMesh** и **Parkour Off-Mesh Link** ([`0024-indoor-navmesh-and-parkour-offmesh-links.md`](docs/adr/0024-indoor-navmesh-and-parkour-offmesh-links.md)): статически слинкованный C++ `Recast + Detour` (`cc`, 0 внешних DLL) поверх `Static World Collision` + фоновый `NavMeshWorker` + `ArcSlot` | Решётчатый 3D A*, Pure Rust порты, `DetourTileCache` | Базовый пространственный фундамент `Nav v2` с бюджетом запроса `~0.1–0.4 ms` и нулевыми внешними DLL. |
| **ADR-0025** | Parkour & MPC `[svc]` | **Superseded by ADR-0028** | ([`0025-confident-parkour-decisions.md`](docs/adr/0025-confident-parkour-decisions.md)) `Ballistic Carry Horizon` и `Maneuver Commitment` в `TasPlanner`/`TasMpc` | — | Унаследовано геометрическим окном `AheadWindow` и `TacticalSkillExecutor` + `PredictiveInputArbiter`. |
| **ADR-0026** | UI Vision `[svc]` | Active | Персистентный Python-воркер **PaddleOCR PP-OCRv5** ([`0026-paddleocr-ui-vision-worker.md`](docs/adr/0026-paddleocr-ui-vision-worker.md)): `rapidocr` по `stdin`/`stdout` JSONL (GPU `CUDA`/`DirectML` → `CPU`), LAB CLAHE, фолдинг омоглифов, ротация 100 троек PNG | `Windows.Media.Ocr`, одноразовый спавн Python | Распознаёт `13/13` узлов Звёздной карты Бездны без утяжеления Rust-бинарника. |
| **ADR-0027** | Parkour & Nav `[svc]` | **Superseded by ADR-0028** | ([`0027-corridor-maneuver-plan.md`](docs/adr/0027-corridor-maneuver-plan.md)) Компилятор `Corridor Maneuver Plan` + `Action Safety Tube` с фоллбэком на `TasMpc` | — | Заменено чистым `NavV2Pipeline` без двойного стека компилятор/MPC. |
| **ADR-0028** | Nav v2 `[svc]` | **Active** | **Чистая 4-слойная навигация (`Nav v2`)** ([`0028-clean-slate-4-layer-navigation.md`](docs/adr/0028-clean-slate-4-layer-navigation.md)): `Indoor NavMesh` + `WallHopShaft` + `HazardDetector` → прямой `GoalRouter` (3 события ребилда) + `TelemetrySanitizer` → `AheadWindow` + `TacticalSkillExecutor` + `VerticalAndRecoveryController` + `PrecisionArrivalController` + `PolicyAdapter` → `PredictiveInputArbiter` (`FlatInputOwner` + `SCurveCameraArbiter`); полное удаление ~15 000+ LOC legacy-стека | Сохранение `local_3d` + `TasMpc` + `EscapeSolver` под A/B-флагом | Устраняет конфликты планировщиков, снижает тик до `p50 ~0.07 ms`, удерживает `cam_accel <= 75 rad/s²` и обеспечивает чистый быстрый паркур (`ukko`: `11.7 m/s`, `wh = 0`). |

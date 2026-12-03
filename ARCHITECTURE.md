# Архитектура Warframe Tools (`ARCHITECTURE.md`)

> **Визуальный чертёж (7 фреймов Excalidraw):** [`docs/architecture/warframe-tools-architecture.excalidraw`](docs/architecture/warframe-tools-architecture.excalidraw)
> - **Фрейм 1:** Абстрактная архитектура (`C4 Container` — Pure 3D Lock-Free Autopilot)
> - **Фрейм 2:** Декомпозированная архитектура (`[svc]` / `[mod]` / `[infra]` и неблокирующие контуры)
> - **Фрейм 3:** Сквозной сценарий `1 -> 9` (закрытые миссии + открытые миры) и контуры защиты от затупов
> - **Фрейм 4:** Выбор архитектурных решений (`ADR-0001`, `ADR-0009 (rev)`, `ADR-0015`, `ADR-0017`, `ADR-0018 (rev)`, `ADR-0019`, `ADR-0020`, `ADR-0021`, `ADR-0022`, `ADR-0023`), аналоги и уровни масштабирования
> - **Фрейм 5:** Карта репозитория — корневой Monorepo (`5 crates + 4 apps + tools/dumper`)
> - **Фрейм 6:** Структура `crates/` (строгий compile-time DAG без дублей и платформенных утечек)
> - **Фрейм 7:** Структура `apps/` (4 приложения) и `tools/dumper/`

---

## 1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`)

| Сущность | Тип | Стек | Ответственность |
| :--- | :--- | :--- | :--- |
| `warframe-tas` | `[svc]` | Rust (headless, `ArcSlot`) | Headless-демон автопилота (управление по HTTP `:17845` с localhost CORS/`OPTIONS` и хоткеям `F8`/`End`): 60 Гц планировщик + 250 Гц исполнитель ввода, `ui_vision` (OCR запуск миссий через `Windows.Media.Ocr`, голосование endless, мини-игры), парсер `eelog`, RAM-трекинг внутрисессионных `Respawn Pit`, фоновый `AsyncReplayWriter`, локальный `Dev HTTP API` с атомарным автосохранением `Locomotion Policy` в `config/tas.toml`. |
| `wf-overlay` | `[svc]` | Tauri v2 + SolidJS / TypeScript / Vite / Tailwind CSS | Тонкий настольный web-оверлей и автономная браузерная веб-консоль поверх `warframe-tas` (исключительно по локальному HTTP `:17845`): прозрачный click-through HUD-бейдж (`always-on-top`) и раскрываемая по `Insert` 5-вкладочная панель/консоль (**Локомоция**, **Автоход**, **Бой и Оружие**, **Объекты**, **Тюнинг и Трейс**) с живым инспектором телеметрии. |
| `wf_autopilot` | `[svc]` | Rust (`rlib`, чистый домен) | Детерминированный мозг бота без OS/UI/FS: `MissionDirector` (универсальный автомат миссий, ротаций и хабов NPC), `MinigameSolver` (взлом Гринир/Корпус), `CapabilityModel` + `Locomotion Policy` (`Titania/Wukong/Nova/Volt/Gauss/Zephyr`, `VoidSling`, `Archwing`, `K-Drive`; Оператор выключен по умолчанию), `TasPlanner` (единый `Navigation Corridor` + `TerrainSkyRouter` / `SkyRayField`), короткогоризонтный collision-free `TasMpc` (`Adaptive Tapered Beam`, `depth=2..3, 8->5`, `1.6 мс` софт-лимит на `d=2`), единый поздний капсульный `EscapeSolver` (`>= 1.0s`, `Escape Trigger`), `TasCombat`, `SCurveArbiter` & `TasArbiter`. |
| `wf_spatial` | `[svc]` | Rust (`rlib`, чистая 3D-геометрия) | Чистый 3D пространственный движок поверх `Static World Collision` (`PhysX BVH`, `WFG2`), `DynamicObstacle` и `HeightField`: `Local 3D PhysX Router` (`plan_local_3d` с временными весами, перилами и Vault-рёбрами), `Kinodynamic Reachability Table` (`reachability`), `TerrainSkyRouter` + `CaveTransitionDetector` (`WorldTopology::Indoor` / `Landscape`), 3D `LevelGeometry` + `analyze_path_clearance` (`Clipping <0.45m / <0.75m`) и 3D-пикинг. |
| `wf_mem` | `[mod]` | Rust (`rlib`, `#[cfg(windows)]`) | Единственный read-only адаптер памяти (`ReadProcessMemory`): живая поза и матрица камеры, `Static World Collision`, `Sight Geometry`, `Visual Static Geometry`, `HeightField`, `DynamicObstacle`, сущности и маркеры, `HUD Waypoint Pipeline`, `capability_reader` (`PowerSuit`, `FlightJetPack`, `LotusVehicleAvatar`, `CombatOperatorAvatar`), `PlayerVitals` и `WeaponState`. Без дискового тайл-кэша и без чтения `Navigation Mesh`. |
| `wf_replay` | `[mod]` | Rust (`rlib`, `serde`) | Асинхронная потоковая запись `WFR1` и чистый 3D-формат сцен `WFS3` (`SceneDump` без `NavSnap`, без legacy `WFS1`/`WFS2`/`.wfscene`), ротация `ReplayStore` (`30` обычных + `20` аномалий, лимит `3 GiB`), headless 3D-аудит геометрии и офлайн-рейкаст (`geometry_audit`), 10-классовый 3D-классификатор первопричин (`root_cause`) и `HotspotAnalyzer` по 3D-секторам `sec_X_Z`. |
| `wf_proto` | `[mod]` | Rust (`rlib`, `serde`) | Чистые wire-DTO для `Dev HTTP API` (`GET /state` с `LocomotionStateDto`, `/world`, `/route?audit=1`, `/trace/*`, `/run`, `/tune`), контракты `LocomotionPolicy` / `FrameSourceMode` / `FrameAbilityToggles`, телеметрия SLA и схемы конфигов `config/keybinds.toml` (нулевые внутренние зависимости). |
| `wf-dev` | `[svc]` | Rust CLI | Тонкий агентный CLI без зависимости от `wf_spatial`: живые прогоны (`bench`, `run`, `state`, `world`, `route --audit`, `objects`, `trace`, `tune`, `compare [--best]`, `mission`, `input`, `screenshot`) и офлайн 3D-анализ реплеев (`replay list/report/hotspots/audit/raycast/events/slice/diff/batch/open`). |
| `wf-replay` | `[svc]` | Rust GUI (`eframe/glow`) | Нативный 3D-просмотрщик `WFR1`/`WFS3`: 3D OpenGL-вьюпорт (камеры `За ботом`, `Свободная`, `От 1-го лица`) с GPU-буферами в памяти, 3D-подсветка `Clipping (<0.45m / <0.75m)`, 3D click-to-inspect коллайдеров, динамические цели (`Dynamic Target` / NPC), Инспектор кадра и таймлайн. |
| `tools/dumper` | `[svc]` | Python 3.10+ (`ctypes`) | Read-only дамп RTTI-иерархии и `PhysX`, PE-сигнатурный поиск корневых указателей, экспорт оффсетов в `generated/offsets/`. |
| `ReplayStore WFR1/WFS3` | `[infra]` | Local FS | `%LOCALAPPDATA%/warframe-overlay/replays` — потоковые `frames.bin` (`WFR1`) + `world*.wfs` (`WFS3`) + `meta.json` в фоне (`0 мс` задержки управления); двухпульная ротация `30 + 20` (лимит `3 GiB`). |
| `In-Session Pit Memory` | `[infra]` | RAM only | Лёгкий внутрисессионный список `Respawn Pit` в RAM на время текущего забега (сбрасывается при смене мира/остановке, без записи на диск). |
| `Offsets & Keybinds` | `[infra]` | Codegen / TOML | `generated/offsets/{offsets.rs, warframe_x64_exe.json, physx_dll.json}` + `config/{keybinds.toml, tas.toml}`. |
| `Bench Runs & Trace` | `[infra]` | Local FS / RAM | `%LOCALAPPDATA%/warframe-tools/runs.jsonl` (база сравнений `wf-dev compare`) и in-memory `TraceSamples`. |

---

## 2. Масштабирование и целевые уровни охвата (Target = Tier 2)

- **Целевой тир:** **Tier 2 — Universal Star Chart + Open-World Pure-3D Autopilot** (1 локальный клиент `Warframe.x64.exe`, все типы узлов карты + открытые ландшафты до `4×4 км`, целевые рамки: `max_dt <= 55 мс`, `stuck_timeout = 0`, `wall_clips = 0`, `cam_accel_max <= 75 rad/s²`).
- **Первичное узкое место на целевом тире:** смена бинарных смещений `Warframe.x64.exe` при выходе крупных обновлений игры — купируется PE-сигнатурным сканером и авто-экспортом `tools/dumper -> generated/offsets/`.

| Параметр | Tier 1: Гибридный 2D/NavMesh *(Было)* | **Tier 2: Pure-3D Universal + Open-World TAS *(Текущий)*** | Tier 3: Регрессионная ферма *(Будущее)* |
| :--- | :--- | :--- | :--- |
| **Охват миссий и карт** | Зависимость от `Navigation Mesh`, `HPA*` и тайл-кэша в комнатах | Все миссии Звёздной карты (`HUD Waypoint Pipeline` + `Local 3D PhysX Router`) + открытые миры `4×4 км` (`TerrainSkyRouter` / `HeightField`) | Автоматический ночной прогон всего пула миссий на `N` стендах после каждого патча |
| **Локомоция и билды** | Ручной выбор профиля, расхождение NavMesh и PhysX | `CapabilityModel` + `Locomotion Policy` (живое управление через `wf-overlay` / `wf-dev`): `Parkour`, `Archwing`, `K-Drive`, `VoidSling` (выкл. по умолчанию) и скиллы 6 фреймов `Titania / Wukong / Nova / Volt / Gauss / Zephyr` | Авто-калибровка новых варфреймов и оружия по телеметрии живых прогонов |
| **Потоки и навигация** | `AsyncTileCache` на диске, перестроения `MacroCorridor`, синхронная запись | Lock-free `ArcSlot` + фоновый `AsyncReplayWriter`, чистый 3D PhysX + единый `Navigation Corridor` с событийным ребилдом (4 триггера, без периодического `moved_far`) и LOS-ограниченным lookahead | Централизованный прогон синтетических и записанных `WFS3` сцен в CI |
| **Выход из затупов** | `TabooMemory` цилиндры, замусоривающие коридоры, и проверки пола по `Nav` | Один поздний капсульный `EscapeSolver` (`>= 1.0s`, `Escape Trigger`, обязательный реплан после выхода) + 3D PhysX-проверка пола и RAM-защита от `Respawn Pit` | Автоматическая кластеризация новых геометрий из пула аномалий `WFS3` |
| **Артефакты и реплеи** | `WFS1`/`WFS2` + `NavSnap`, 2D PNG-рендер, 2D/3D просмотрщик | Чистый 3D `WFR1`/`WFS3` без `NavSnap`, 3D-only `wf-replay` с `Clipping (<0.45m / <0.75m)`, группировка хотспотов по 3D-секторам `sec_X_Z` | Централизованное хранилище аномальных `WFR1`/`WFS3` + CI-проверка дампера |

---

## 3. Структура репозитория и маппинг модулей

- **Топология:** Корневой **Cargo Workspace** (`5 crates + 3 Rust apps`) + отдельное приложение `apps/wf-overlay` (`Tauri v2 + SolidJS`, исключено из корневого Cargo workspace) — всего **`5 crates + 4 apps`** + Python-пакет `tools/dumper/` + `generated/offsets/` и `config/`.
- **Стиль кода:** Hexagonal / Pure-Core Workspace — детерминированные крейты `wf_spatial` и `wf_autopilot` не содержат кода ОС/UI/ФС; вся работа с потоками, памятью, диском и окнами изолирована в `apps/*` и адаптерах `wf_mem` / `wf_replay`.
- **Удалённый legacy-балласт (чистый 3D-переход `#75`):** `wf_spatial::{navmesh, hpa, indoor, taboo}`, `ClearanceField`, `WorldClearance`, `TileSurfaceGraph`, `TilePlacement`, `WFG1`, 2D-пикинг; `wf_mem::{cache, presets, route}`, парсер `Navigation Mesh` и мёртвые заглушки роутера; `wf_replay::map_render`, `WFS1`/`WFS2`/`.wfscene` загрузчики; `wf-replay::replay_2d`; эндпоинты `/map`, `/tiles*` и команды `wf-dev map`, `wf-dev replay map`, `wf-dev tiles`.

| Компонент (`[svc]` / `[mod]`) | Стек / Слой | Путь в репозитории | Ключевые опорные файлы |
| :--- | :--- | :--- | :--- |
| `wf_proto [mod]` | Rust / Wire & Config | `crates/wf_proto/` | `src/{lib,contracts,dev_proto,workers}.rs` |
| `wf_spatial [svc]` | Rust / Pure 3D Spatial Core | `crates/wf_spatial/` | `src/{lib,physx,local_3d,reachability,level_render,physics,telemetry}.rs`, `src/landscape/mod.rs` |
| `wf_autopilot [svc]` | Rust / Pure 3D Brain Core | `crates/wf_autopilot/` | `src/{lib,air_field,physics,mpc,escape,hud_waypoint,tas_combat,minigames,tas_arbiter,arbiter_scurve,abilities,state}.rs`, `src/planners/{mod,ground,air,operator,water_flight}.rs`, `src/director/{mod,entity_predicates,barriers}.rs`, `src/capabilities/mod.rs`, `src/guards/{mod,safety,navigation}.rs`, `src/locomotion/{mod,coordinator,parkour,operator,titania,wukong,flight_6dof,surface_vehicle,volt,gauss,nova,zephyr}.rs` |
| `wf_mem [mod]` | Rust / Win32 RO Adapter | `crates/wf_mem/` | `src/{lib,offsets,reader,hud_waypoint,capability_reader,vitals,names,world_shims}.rs` |
| `wf_replay [mod]` | Rust / Async WFR1 + WFS3 | `crates/wf_replay/` | `src/{lib,scene,replay,async_writer,geometry_audit,root_cause}.rs` |
| `warframe-tas [svc]` | Rust / Headless Runtime | `apps/warframe-tas/` | `src/main.rs`, `src/runtime/{mod,arc_slot,eelog,input_lease}.rs`, `src/tas/{mod,engine,dev_api}.rs`, `src/ui/{mod,capture,modal_worker,launcher_worker}.rs`, `src/ui_vision.rs` |
| `wf-overlay [svc]` | Tauri v2 + SolidJS / Web Overlay | `apps/wf-overlay/` | `package.json`, `src/{App.tsx,api.ts,types.ts}`, `src/components/{ControlPanel,HudBadge,TabViews,Icons}.tsx`, `src-tauri/src/{main,lib}.rs`, `src-tauri/tauri.conf.json` |
| `wf-replay [svc]` | Rust / 3D Replay GUI | `apps/wf-replay/` | `src/{main,replay_3d,replay_inspector}.rs` |
| `wf-dev [svc]` | Rust / Agent CLI | `apps/wf-dev/` | `src/{main,live,replay_cmd,replay_geo,compare}.rs` |
| `tools/dumper [svc]` | Python / RE Suite | `tools/dumper/` | `wfmem.py`, `entity_dump.py`, `hud_waypoint_probe.py` и вспомогательные скрипты дампа |

### Правила границ зависимостей (Compile-Time Import Guard)

| Источник (путь) | Запрещённый импорт | Правило / Причина |
| :--- | :--- | :--- |
| `crates/wf_proto` | Любые крейты workspace, `eframe`, `rayon`, `windows` | Базовый контракт DTO и конфигов (`serde`). |
| `crates/wf_spatial` | `wf_autopilot`, `wf_mem`, `wf_replay`, `windows`, `std::fs`, `eframe` | Чистое 3D геометрическое ядро данжей и открытых миров. |
| `crates/wf_autopilot` | `wf_mem`, `wf_replay`, `windows`, `eframe`, `mlua`, `std::fs`, `std::net` | Детерминированный 3D-мозг бота; получает мир только через `TasWorldRef`. |
| `crates/wf_mem` | `wf_autopilot`, `wf_replay`, `eframe` | Единственный крейт во всём workspace с Win32 `ReadProcessMemory`. |
| `crates/wf_replay` | `wf_autopilot`, `wf_mem`, `eframe`, `windows` | Независимый стриминг `WFR1`/`WFS3` и анализ `HotspotAnalyzer`. |
| `apps/wf-dev` | `wf_spatial`, `wf_autopilot`, `wf_mem`, `eframe` | Тонкий HTTP/CLI клиент (`wf_proto` + `wf_replay`). |
| `apps/wf-overlay` | `wf_spatial`, `wf_autopilot`, `wf_mem`, `wf_replay` | Тонкий настольный оверлей и веб-консоль (`Tauri v2 + SolidJS`), не зависит напрямую от крейтов ядра и общается с `warframe-tas` только по локальному HTTP `:17845` (`GET /state`, `/objects`, `/route?audit=1`, `/tune`; `POST /ctrl`, `/tune`, `/tune/reset`, `/trace/*`, `/cancel`; `OPTIONS`). |
| `apps/wf-replay` | `wf_autopilot`, `wf_mem`, `wf_proto` | Чистый 3D OpenGL-просмотрщик (`wf_replay` + `wf_spatial` + `eframe/glow`). |
| `apps/*` | `#[path = "..."]`, импорты соседних `apps/*` | Бинарники связывают крейты и общаются только через HTTP `:17845` или файлы `WFR1`/`WFS3`. |

---

## 4. Выбор стека и архитектурные решения (ADR Index)

| ADR | Слой | Выбранное решение | Ключевые аналоги | Причина выбора (кратко) |
| :--- | :--- | :--- | :--- | :--- |
| **ADR-0001** | Spatial `[svc]` | Pure 3D PhysX BVH (`Static World Collision` + `HeightField` + `DynamicObstacle`, `WFG2`) | `Navigation Mesh`, плотные воксели | Единый источник 3D-истины для локальной навигации, капсульных проверок, дверей и открытых миров из памяти `PhysX 4.1`. |
| **ADR-0009 (пересмотрен в `#75`)** | Replay `[svc]` | Чистый 3D-формат `WFR1`/`WFS3` без `NavSnap` и 3D-only `wf-replay` (`egui/glow`) + 3D `Clipping (<0.45m / <0.75m)` | 2D/3D вьюер с `TabooMemory`, совместимость с `WFS1`/`WFS2` | 2D-карта, `Navigation Mesh` и `TabooMemory` создавали визуальный шум и дублировали 3D-вьюпорт; чистый 3D `WFS3` компактен и самодостаточен. |
| **ADR-0015** | Dev CLI `[svc]` | Единый `wf-dev` + HTTP `:17845` + пул аномалий `30+20` + прямой 3D `route --audit` | Разрозненные скрипты отладки, 2D PNG `/map` | Быстрый JSON-цикл диагностики и 3D-аудит клиппинга без лишних 2D-рендеров и кэш-команд. |
| **ADR-0017 (расширен в ADR-0020)** | Workspace | Корневой Workspace: `5 crates + 4 apps` (`3 Rust apps` в Cargo workspace + `apps/wf-overlay` на Tauri v2) + `tools/dumper` | Монолит с `#[path]`, внешние FFI DLL | Жёсткие compile-time границы крейтов, изоляция веб-оверлея от Rust-ядра и нулевой мёртвый код. |
| **ADR-0018 (пересмотрен в `#75`, уточнён в ADR-0021)** | Runtime & Nav `[svc]` | Lock-free `ArcSlot` + `HUD Waypoint Pipeline` + `Local 3D PhysX Router` / `Navigation Corridor` (Indoor) + `TerrainSkyRouter` (Landscape) + единый поздний капсульный `EscapeSolver` с RAM-ямами | `Indoor MacroCorridor` (`NavMesh + HPA*`), `AsyncTileCache` на диске, `3D TabooMemory` | Прямой 3D поиск по `Static World Collision` и `HUD Waypoint` сделал `NavMesh`, `HPA*`, дисковый тайл-кэш и `TabooMemory` избыточными; событийный `Navigation Corridor` сохраняет 20 Гц без I/O и без периодических ребилдов. |
| **ADR-0019 (уточнён в ADR-0020)** | Brain `[svc]` | Граф примитивов `MissionDirector` + `CapabilityModel` + `SCurveArbiter` | Отдельный код под каждую миссию, ручной выбор профиля | Покрывает закрытые миссии и открытые миры с авто-использованием способностей фреймов, `Archwing` и `K-Drive` под управлением `Locomotion Policy`. |
| **ADR-0020** | Overlay & Policy `[svc]` | Тонкий Tauri v2 + SolidJS web-оверлей `wf-overlay` (click-through HUD-бейдж + панель по `Insert`, только HTTP `:17845`) + доменный слой `Locomotion Policy` поверх `CapabilityModel` (разделение транспорта и способностей 6 фреймов, Оператор выключен по умолчанию, атомарное автосохранение `config/tas.toml`) | Встроенный `egui`-оверлей в `warframe-tas`; Electron; плоский `MovementProfile` с авто-перезаписью флагов из памяти | Сохраняет `warframe-tas` строго headless (`0` UI-фризов в 60/250 Гц), исключает зависимости оверлея от `wf_spatial`/`wf_autopilot`/`wf_mem`/`wf_replay`, задаёт `config/tas.toml` единым источником истины для `wf-overlay`/`warframe-tas`/`wf-dev` и устраняет нежелательное включение Оператора. |
| **ADR-0021** | Indoor Nav & MPC `[svc]` | Единый `Navigation Corridor` вместо `AirField` + событийный ребилд (ровно 4 триггера с явной причиной, без периодического `moved_far > 24 m`); зазор сглаживания `>= 0.70 m` при допуске A* `0.36 m` + LOS-ограниченный lookahead (`<= 6.0 m`, `r = 0.50 m`); упрощённый `TasMpc` (`depth = 2, beam = 8`, жёсткий приоритет `wall_hits == 0` без сужения капсулы, без `wedged_in_contact` и без торможения паркура перед `DoorLeaf`); один поздний `EscapeSolver` (`>= 1.0 s`, `Escape Trigger`, без `door_wait`/`perched`/`stalled`-буста, с репланом после выхода) и единый `close_block < 0.45 m` | Периодический ребилд каждые `24 m`, слепой `5.5 m` lookahead, `depth = 3` MPC со сжатием капсулы и 4 перекрывающихся аварийных контура | Резко снижает `route_refreshes` (с `88–210` до событийного минимума), `wall_hits`/`wall_clips` (убирает срез углов и прижим к косякам) и `Escape Trigger` / `backtracks` (устраняет ложные ранние срабатывания и конфликты между `door_wait`, `EscapeSolver` и `MPC`). |
| **ADR-0022** | Workers & Guards `[svc]` | Гибридная архитектура воркеров ([`0022-worker-and-guard-orchestration.md`](docs/adr/0022-worker-and-guard-orchestration.md)): чистые `Domain Worker`ы в `wf_autopilot` (`Locomotion Coordinator` + `Transition Gate` для форм и модификаторов паркура, единый пайплайн `Indoor`/`Landscape`, `Console Hacking Worker`, `UI Modal Worker`, `World Barrier Worker`) + двухуровневый `Guard Orchestrator` (`Allow`/`Constrain`/`Deny`/`Override`) + `Runtime Worker`ы в `warframe-tas` только для I/O и `60–120 Гц` модального зрения + монопольный `Input Lease` | Отдельный поток ОС на каждый воркер; сохранение плоского `MovementProfile` и двойного управления `CapabilityModel` / `TasMpc` | Устраняет конфликт «двух мозгов», размазанность логики фреймов по 8 файлам, 50 мс лаг взлома Grineer и гонки 3 точек `SendInput`, открывая изолированное добавление новых механик Warframe и поэтапную миграцию 4 вертикальными срезами. |
| **ADR-0023** | Nav & MPC `[svc]` | **Kinodynamic Reachability Table** ([`0023-kinodynamic-reachability-and-tapered-mpc.md`](docs/adr/0023-kinodynamic-reachability-and-tapered-mpc.md)): плоский 2D LUT `0.5 м` (`~30 КБ`, `BJ`/`BJ+Shift`/`BJ+Jump`/`BJ+Jump+Shift`/`VoidSling`/`Flight3D`), временные веса рёбер в `Local 3D PhysX Router` (`t_walk` vs `t_flight + risk_margin`) + 2-ступенчатая проверка перил (`+0.45 / +1.45 м`) + `DIRS8` / Vault-рёбра; снятие лимита `50°` и апекс-гейты в `ground.rs`/`air.rs`; **Adaptive Tapered Beam** (`depth = 2 [8]` → `depth = 3 [8→5]` с софт-лимитом `1.6 мс` на слое `d = 2`) | `HashMap`/онлайн-интегрирование в A*; постоянный `depth = 3, beam = 8` везде | Убирает обход прыгаемых балконов и перегородок по лестницам, открывает 3-шаговые подъёмы до `6.7 м` без удара в перила и удерживает `Maneuver Planner` в бюджете `< 2 мс`. |

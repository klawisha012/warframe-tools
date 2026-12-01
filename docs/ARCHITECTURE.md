# Архитектура Warframe Tools (`ARCHITECTURE.md`)

> **Визуальный чертёж «с нуля» (7 фреймов Excalidraw, `0 violations`):** [`docs/architecture/warframe-tools-architecture.excalidraw`](architecture/warframe-tools-architecture.excalidraw)  
> **Полная спецификация дизайна:** [`docs/superpowers/specs/2026-12-01-dual-scale-autopilot-design.md`](superpowers/specs/2026-12-01-dual-scale-autopilot-design.md)
> - **Фрейм 1:** Абстрактная архитектура (`C4 Container` — `Dual-Scale Lock-Free Autopilot`)
> - **Фрейм 2:** Декомпозированная архитектура (`[svc]` / `[mod]` / `[infra]` и 4 неблокирующих контура)
> - **Фрейм 3:** Сквозной сценарий `1 -> 9` (все миссии + открытые миры) и 4 контура защиты от затупов
> - **Фрейм 4:** Выбор архитектурных решений (`ADR-0017..0019`), аналоги и уровни масштабирования
> - **Фрейм 5:** Карта репозитория — чистый корневой Monorepo (`5 crates + 3 apps`, минус `~9 000` строк)
> - **Фрейм 6:** Структура `crates/` (строгий compile-time DAG без дублей и платформенных утечек)
> - **Фрейм 7:** Структура `apps/` (3 бинарника) и `tools/dumper/` + поэтапный план рефакторинга

---

## 1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`)

| Сущность | Тип | Стек | Ответственность |
| :--- | :--- | :--- | :--- |
| `warframe-tas` | `[svc]` | Rust (`eframe/egui`, `arc-swap`) | Живой 3D Overlay (с выбором числа ротаций `target_rotations`, режима взлома `Cipher / Minigame` и авто-заказов хаба), оркестратор **4 lock-free контуров** + `ui_vision` (захват 2D-модалок и мини-игр), `tile_cache`, `eelog`, фоновый `ReplayWorker`, HTTP API `:17845`. |
| `wf_autopilot` | `[svc]` | Rust (`rlib`, чистый домен) | Детерминированный мозг бота без OS/UI/FS: `Universal MissionDirector` (8 примитивов миссий, ротаций и хабов NPC), `MinigameSolver` (взлом Гринир/Корпус/Нармер), `CapabilityModel` (`Titania/Wukong/Volt/Gauss/Nova`, `VoidSling`, `Archwing`, `K-Drive`), `LocalField` + `Beam MPC`, капсульный `EscapeSolver`, `Predictive CombatCore`, `250 Гц S-Curve & UI-Cursor Arbiter`. |
| `wf_spatial` | `[svc]` | Rust (`rlib`, `rayon`) | Двухмасштабный пространственный движок: двухслойный `PhysX BVH` (`Mesh` + `PxHeightField` + `DynamicObstacle`), `WorldClearance`, `Indoor MacroCorridor` (`NavMesh + PortalGraph` с локом `<= 25` ребилдов), `Landscape TerrainSkyRouter` (`4×4 км` + вход в пещеры), `3D TabooMemory` и пред-детект `RespawnPits`. |
| `wf_mem` | `[mod]` | Rust (`rlib`, `#[cfg(windows)]`) | Единственный read-only адаптер памяти (`ReadProcessMemory`): `500 Гц` `EyeFill`, иерархия сущностей и маркеров, `capability_reader` (`PowerSuit`, `FlightJetPack`, `LotusVehicleAvatar`, `CombatOperatorAvatar`), `PlayerVitals`. |
| `wf_replay` | `[mod]` | Rust (`rlib`, `zstd`) | Асинхронная запись `WFR1` через SPSC кольцевой буфер, чтение с обратной совместимостью под все 33 существующих архива (`WFS2`), ротация `ReplayStore` (`30` обычных + `20` аномалий), `HotspotAnalyzer`, рендер 2D PNG-карт. |
| `wf_proto` | `[mod]` | Rust (`rlib`, `serde`) | Лёгкие DTO для HTTP `:17845`, телеметрии SLA и схемы `config/keybinds.toml` (нулевые внутренние зависимости). |
| `wf-dev` | `[svc]` | Rust CLI | Тонкий агентный CLI: живые прогоны (`bench`, `trace`, `route --audit`, `tune`, `compare`) и пакетный аудит реплеев (`replay list/report/hotspots/slice/batch/map`). |
| `wf-replay` | `[svc]` | Rust GUI (`eframe/glow`) | Облегчённый нативный 2D/3D просмотрщик `WFR1` (карта скоростей, 3D-сцена `glow`, инспектор кандидатов MPC, сфер `TabooMemory` и `cam_accel`) — без лишнего `CounterfactualRollout`. |
| `tools/dumper` | `[svc]` | Python 3.10+ (`ctypes`) | Read-only дамп RTTI-иерархии и `PhysX`, PE-сигнатурный поиск корневых указателей (устойчивость к хотфиксам), вывод оффсетов `PowerSuit` / `FlightJetPack` / `LotusVehicleAvatar` в `generated/offsets/`. |
| `ReplayStore WFR1` | `[infra]` | Local FS | Потоковые `frames.bin` + `meta.json` (фоновая запись с `0 мс` задержки управления); двухпульная ротация `30 + 20` (лимит `3 GiB`). |
| `Spatial & Pit Cache` | `[infra]` | Local FS | `~/.warframe-tools/tiles` — персистентный кэш BVH, `WorldClearance` и кросс-ранневых `RespawnPit` триггеров (через I/O-адаптер `tile_cache.rs`). |
| `Offsets & Keybinds` | `[infra]` | Codegen / TOML | `generated/offsets/{offsets.rs, warframe_x64_exe.json, physx_dll.json}` + `config/{keybinds.toml, overlay.lua}`. |
| `Bench Runs & Trace` | `[infra]` | Local FS / RAM | `%LOCALAPPDATA%/warframe-tools/runs.jsonl` (база сравнений `wf-dev compare`) и in-memory `TraceSamples`. |

---

## 2. Масштабирование и целевые уровни охвата (Target = Tier 2)

- **Целевой тир:** **Tier 2 — Universal Star Chart + Open-World Speedrun Autopilot** (1 локальный клиент `Warframe.x64.exe`, все типы узлов карты + открытые ландшафты до `4×4 км`, строгие real-time рамки: `max_dt <= 55 мс`, `stuck_timeout = 0`, `route_rebuilds <= 25`, `cam_accel_max <= 75 rad/s²`).
- **Первичное узкое место на целевом тире:** смена бинарных смещений `Warframe.x64.exe` при выходе крупных обновлений игры — купируется PE-сигнатурным сканером и авто-экспортом `tools/dumper -> generated/offsets/`.

| Параметр | Tier 1: Базовый данж-раннер *(Было)* | **Tier 2: Universal + Open-World TAS *(Целевой)*** | Tier 3: Регрессионная ферма *(Будущее)* |
| :--- | :--- | :--- | :--- |
| **Охват миссий и карт** | Только `Capture` и `Exterminate` в комнатах `< 250 м` | Все миссии Звёздной карты + многостадийные заказы открытых миров `4×4 км` (`Terrain` / `PxHeightField`) | Автоматический ночной прогон всего пула миссий на `N` стендах после каждого патча |
| **Локомоция и билды** | Ручной выбор профиля, сбои в Операторе, нет транспорта | Авто-детект из памяти: `Parkour`, `VoidSling`, `Archwing`, `K-Drive` и скиллы `Titania / Wukong / Volt / Gauss / Nova` | Авто-калибровка новых варфреймов и оружия по телеметрии живых прогонов |
| **Потоки и навигация** | Синхронный `write_world` внутри тика (`max_dt = 1057 мс`), `275–670` ребилдов маршрута | 4 Lock-Free контура (`ArcSwap` + SPSC IO, `max_dt <= 55 мс`), залоченный `MacroCorridor` (`<= 25` ребилдов) + `SkyRouter` | Общий сетевой кэш проверенных тайлов и опасных триггер-объёмов |
| **Выход из затупов** | Слепой `stuck_escape` без `capsule_sweep` (`-344.5 с` потерь в 33 реплеях) | Капсульный `EscapeSolver` + ориентированная `3D TabooMemory` (`TTL 25 с`) + бан ребра портала (`0` циклов) | Автоматическая кластеризация новых геометрий из защищённого пула аномалий |
| **Артефакты и реплеи** | `mission_stats.jsonl` в корне git, `wf-tas-sim` + `ShortcutCache` | Фоновый `ReplayStore` (`30+20`, compat с 33 реплеями) и `runs.jsonl` в `%LOCALAPPDATA%` | Централизованное S3/SQLite хранилище аномальных `WFR1` + CI-проверка дампера |

---

## 3. Структура репозитория и маппинг модулей (`To-Be` + Deletion Ledger)

- **Топология:** Чистый корневой **Cargo Workspace** (`crates/*` + `apps/*`) + единый Python-пакет `tools/dumper/` + версионируемые `generated/offsets/` и `config/`.
- **Стиль кода:** Hexagonal / Pure-Core Workspace — детерминированные крейты `wf_spatial` и `wf_autopilot` не содержат кода ОС/UI/ФС; вся работа с потоками, диском и окнами изолирована в тонких оболочках `apps/*` и адаптерах `wf_mem` / `wf_replay`.
- **Удаляемый балласт (`~9 000` строк):** `wf-tas-sim`, `tile_capture.rs`, `shortcut_cache.rs`, `rollout.rs`, `wf_nav::{ffi, mpc, physics, theta_star, flow_field}`, `recording.rs`, `hf_record.rs`, `probe.rs`, `scripts/wfmem.py`, `scripts/mission_stats*.py`.

| Компонент (`[svc]` / `[mod]`) | Стек / Слой | Целевой путь в репозитории | Ключевые опорные файлы |
| :--- | :--- | :--- | :--- |
| `wf_proto [mod]` | Rust / Wire & Config | `crates/wf_proto/` | `src/{lib,api,telemetry,keybinds}.rs` |
| `wf_spatial [svc]` | Rust / Spatial Core | `crates/wf_spatial/` | `src/{lib,physx_bvh,clearance,taboo,level_render}.rs`, `src/indoor/{navmesh,corridor}.rs`, `src/landscape/{terrain,sky_router}.rs` |
| `wf_autopilot [svc]` | Rust / Brain Core | `crates/wf_autopilot/` | `src/{lib,local_field,physics,mpc,escape,combat,minigames,arbiter}.rs`, `src/director/{mod,atoms}.rs`, `src/capabilities/{mod,frames,vehicles}.rs` |
| `wf_mem [mod]` | Rust / Win32 RO Adapter | `crates/wf_mem/` | `src/{lib,offsets,process,eye_fill,entities,capability_reader,vitals}.rs` |
| `wf_replay [mod]` | Rust / Async WFR1 | `crates/wf_replay/` | `src/{lib,wfr1,async_writer,hotspots,map_render}.rs` |
| `warframe-tas [svc]` | Rust / Live Overlay | `apps/warframe-tas/` | `src/main.rs`, `src/runtime/{mod,fast_pose_loop,world_streamer,brain_loop,hw_executor,ui_vision,tile_cache,eelog}.rs`, `src/hud/{overlay_3d,panel}.rs`, `src/dev_api/server.rs` |
| `wf-replay [svc]` | Rust / Replay GUI | `apps/wf-replay/` | `src/{main,view_2d,view_3d,inspector}.rs` |
| `wf-dev [svc]` | Rust / Agent CLI | `apps/wf-dev/` | `src/{main,live_client,bench,replay_cmd}.rs` |
| `tools/dumper [svc]` | Python / RE Suite | `tools/dumper/` | `wfmem.py`, `entity_dump.py`, `layout_infer.py`, `suit_vehicle_probe.py`, `export_offsets.py`, `tests/test_dumper.py` |

### Правила границ зависимостей (Compile-Time Import Guard)

| Источник (путь) | Запрещённый импорт | Правило / Причина |
| :--- | :--- | :--- |
| `crates/wf_proto` | Любые крейты workspace, `eframe`, `rayon`, `windows` | Базовый контракт DTO и конфигов (`serde` / `toml`). |
| `crates/wf_spatial` | `wf_autopilot`, `wf_mem`, `wf_replay`, `windows`, `std::fs`, `eframe` | Чистое геометрическое ядро данжей и открытых миров. |
| `crates/wf_autopilot` | `wf_mem`, `wf_replay`, `windows`, `eframe`, `mlua`, `std::fs`, `std::net` | Детерминированный мозг бота; получает мир только через `SpatialRef`. |
| `crates/wf_mem` | `wf_autopilot`, `wf_replay`, `eframe` | Единственный крейт во всём workspace с `#[cfg(windows)]` и `ReadProcessMemory`. |
| `crates/wf_replay` | `wf_autopilot`, `wf_mem`, `eframe`, `windows` | Независимый стриминг и анализ `WFR1` реплеев. |
| `apps/*` | `#[path = "..."]`, импорты соседних `apps/*` | Бинарники связывают крейты и общаются только через HTTP `:17845` или файлы `WFR1`. |

---

## 4. Выбор стека и архитектурные решения (ADR Index)

| ADR | Слой | Выбранное решение | Ключевые аналоги | Причина выбора (кратко) |
| :--- | :--- | :--- | :--- | :--- |
| [ADR-0001](adr/0001-hybrid-world-model.md) | Spatial `[svc]` | Two-Layer PhysX BVH (`Mesh` + `HeightField` + `DynamicObstacle`) | Только NavMesh, плотные воксели | Точные 3D-коллизии капсулы, живые двери и ландшафты открытых миров из памяти `PhysX 4.1`. |
| [ADR-0009](adr/0009-run-replay-architecture.md) | Replay `[svc]` | Потоковые архивы `WFR1` + нативный `wf-replay` (`egui/glow`) | Видеозапись, Electron-вьюер | Детерминированный разбор каждого кадра, кандидатов MPC и сфер `TabooMemory`. |
| [ADR-0015](adr/0015-unified-wf-dev-api-and-replay-diagnostics.md) | Dev CLI `[svc]` | Единый `wf-dev` + HTTP `:17845` + пул аномалий `30+20` | Разрозненные скрипты отладки | Быстрый JSON-цикл диагностики без потери редких фейлов при ротации диска. |
| [ADR-0017](adr/0017-clean-workspace-and-crate-boundaries.md) | Workspace | Корневой Workspace: `5 crates + 3 apps + tools/dumper` (`-9 000` строк) | Монолит с `#[path]`, сохранение `wf-tas-sim` и FFI DLL | Удаляет мёртвый симулятор и дубли `mpc/physics`, закрепляет границы в `Cargo.toml`. |
| [ADR-0018](adr/0018-dual-scale-lock-free-autopilot.md) | Runtime & Nav `[svc]` | 4 Lock-Free контура + Dual-Scale (`Indoor Corridor` + `Landscape SkyRouter`) + `EscapeSolver` | Синхронный тик, единое Sparse Octree, слепой `stuck_escape` | Убирает фризы `1057 мс`, сокращает ребилды маршрута в `20x` и гарантирует `0` циклов затупа. |
| [ADR-0019](adr/0019-universal-mission-director-and-capability-model.md) | Brain `[svc]` | Граф 7 примитивов `MissionDirector` + авто-модель `CapabilityModel` + S-Curve Arbiter | Отдельный код под каждую миссию, ручной выбор профиля | Покрывает все миссии и открытые миры с авто-использованием фреймов, `Archwing` и `K-Drive`. |

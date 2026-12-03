# ADR-0022: Гибридная архитектура воркеров, Guard Orchestrator и единый Input Lease

Чтобы устранить конфликт «двух мозгов» (`CapabilityModel` против `TasPlanner`/`TasMpc`), размазанность логики фреймов по 6–8 файлам, синхронный GDI-захват внутри 20 Гц планировщика и три несинхронизированные точки `SendInput` (`arbiter_thread`, `dev_api`, `eelog`), мы переводим систему на гибридную архитектуру воркеров с единым `Worker Orchestrator`, двухуровневым `Guard Orchestrator` и монопольным `Input Lease`.

- **Domain Workers (чистое детерминированное ядро `wf_autopilot`, 0 потоков ОС)**:
  - **Локомоция**: `Locomotion Coordinator` + `Transition Gate` управляют самостоятельными формами (`Parkour`, `Operator`, `Titania`, `Wukong`, `Archwing`, `K-Drive`, `Sharkwing`), а `Volt`, `Gauss` (с удержанием `[1]`), `Nova` и `Zephyr` работают как изолированные воркеры-модификаторы поверх `ParkourWorker`. Открытый мир (`Landscape`) и закрытые миссии (`Indoor`) идут через один пайплайн воркеров и различаются только источником направления (`TerrainSkyRouter`/`SkyRayField` против `Navigation Corridor`).
  - **Консоли, модалки и барьеры**: `Console Hacking Worker` (`Cipher`, `Grineer`, `Corpus`, `Narmer`), `UI Modal Worker` (`StarChartLauncher`, `MissionVariantPicker`, `EndlessVote` с визуальным детектором кнопок, `HubBountyBoard`, `CinematicSkip`, `Revive`) и `World Barrier Worker` (`DestructibleGrate`, `ConsoleX`, `PressurePlate`, `ForceHazard`, `RespawnPit`). Все связи между `MissionDirector` и воркерами строго типизированы (`phase_label` используется только для отображения).
- **Guard Orchestrator**: запускает изолированные `Guard Worker` в строгом порядке (`Safety/Session` → `Transition` → `Action/Navigation`) с типизированным вердиктом (`Allow`, `Constrain`, `Deny`, `Override`).
- **Runtime Workers (`warframe-tas`, только для I/O и другой частоты)**: on-demand `ModalVisionWorker` (`60–120 Гц` только при открытой модалке/консоли, `0%` CPU в простое), отдельный `StarChartLauncherWorker` и единый владелец ввода `Input Lease` (`FocusGuard > DevApiManual/StarChartLauncher > UiModal/ConsoleHacking > CinematicSkip > Revive > Gameplay`) с гарантированным сбросом всех зажатых клавиш при смене владельца.

## Considered Options

- **Отдельный поток ОС под каждый тип движения/UI**: отвергнут из-за гонок за камеру, клавиши и состояние мира и потери детерминированного офлайн-тестирования `wf_autopilot`.
- **Сохранить плоский `MovementProfile` + `CapabilityModel` рядом с `TasMpc`**: отвергнуто, так как добавление каждого нового фрейма/транспорта (Группа B: `Necramech`, `Atomicycle`, `Kaithe`, `Merulina`, `Jade`) требовало правок в 6–8 файлах и порождало двойные срабатывания способностей.

## Consequences

- Отказ `Transition Gate` переводит отказавший `Locomotion Worker` в временный бэкофф с немедленным откатом в безопасный фоллбэк (`ParkourWorker` / `SharkwingWorker`); `Input Lease` модалок/консолей ограничен жёстким таймаутом (с откатом `Auto → Cipher` и записью инцидентов в `Run Replay`).
- В `Decision Frame` (`WFR1`, обратно совместимо через `#[serde(default)]`) и `GET /state` добавляются поля `active_worker`, `input_lease`, `guard_verdict` и `transition_state`.
- Миграция выполняется 4 последовательными вертикальными срезами (1: доки + контракты; 2: `Input Lease` + `Guard Orchestrator` + Runtime Workers; 3: `Locomotion Coordinator` + `Transition Gate` + Group A; 4: `WorldBarrierWorker` + Console/UI Workers + телеметрия) с зелёным `cargo test --workspace` и сохранением `0 wall_clips` на `ukko` на каждом срезе.

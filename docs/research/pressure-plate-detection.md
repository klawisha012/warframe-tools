# Видимость нажимных плит (`PressurePlate`) в `wf_mem`, PhysX и `WFS3`/`WFR1`

- **Ticket:** `#106`
- **Date:** 2026-12-03
- **Verdict:** **Нет** — текущие пайплайны `wf_mem`, PhysX (`Static World Collision`, `Sight Geometry`, `Visual Static Geometry`, `DynamicObstacle`), `InteractiveBarrier` и сохранённые реплеи `WFR1`/`WFS3` **не дают надёжного сигнала** для обнаружения проходных нажимных плит (Орокин в Бездне и аналогов). Перед проектированием детектора **нужен отдельный `task`-тикет на живой дамп памяти и PhysX** прямо на плите и связанной закрытой двери (до и после нажатия).

---

## 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)

### 1.1. Реестр сущностей `wf_mem` (`crates/wf_mem/src/reader.rs`, `capability_reader.rs`, `names.rs`)

1. **Эвристика `floor_switch` уже написана, но не подтверждена и никем не читается:**
   - В `crates/wf_mem/src/reader.rs:534-547` функция `categories()` присваивает категорию `"floor_switch"` по подстрокам имени класса (`pressureplate`, `pressurepad`, `floorswitch`, `floorbutton`, `floorpad`, `steppad`, `switchplate`, `platetrigger`, либо `plate` + `trigger|switch|orokin`).
   - **Ноль потребителей:** поиск по `crates/` и `apps/` показывает, что `"floor_switch"` встречается только в `crates/wf_mem/src/reader.rs:506, 546, 554` и нигде не используется ни в планировщике, ни в `director`, ни в `dev_api`, ни в `WFR1`/`WFS3`.
   - **Риск пропуска реального класса:** строка `crates/wf_mem/src/reader.rs:539` отбрасывает все классы с суффиксом `deco` (`low.ends_with("deco")`), а в `crates/wf_mem/src/names.rs:72-84` из потенциально релевантных базовых классов зафиксированы только общие `Trigger`, `ScriptTrigger`, `Mover`, `MoverKey`. Ни одного подтверждённого имени класса нажимной плиты нет в `crates/wf_mem/src/names.rs`, `generated/offsets/offsets.rs`, `crates/wf_mem/src/capability_reader.rs` и `tools/dumper/layout_samples.json` (там всего 3 класса).
   - Поскольку `tick()` (`crates/wf_mem/src/reader.rs:1080`) на 20 Гц перечитывает только сущности с `!e.info.categories.is_empty()`, любой реальный `ScriptTrigger`/`Trigger`/`Mover`/`*Deco` без совпадения с угаданными подстроками вообще не попадает в `snap.objects` (оставаясь лишь в 1 Гц `snap.catalog` без фильтрации).

2. **`InteractiveMarker` и дверные хинты не покрывают нажимные плиты:**
   - `crates/wf_mem/src/capability_reader.rs:19-34, 169-202`: `InteractiveMarkerKind` ограничен 4 типами (`CipherConsole`, `CarryablePickup`, `ElevatorCallOrSwitch`, `BountyNpcConversation`).
   - `crates/wf_mem/src/reader.rs:624, 825-833`: дверные хинты читают только `NpcDoorHint` и `LaserDoorHint` (мировой AABB по `+0x100`/`+0x110`) для классификации соседних динамических коллайдеров в `DoorLeaf`. Связь «дверь ↔ триггер/плита открытия» не читается.

### 1.2. PhysX 4.1 (`crates/wf_spatial/src/physx.rs`, `crates/wf_mem/src/reader.rs`, `world_shims.rs`)

1. **Все 4 PhysX-читателя жёстко отбрасывают триггеры (`FLAG_TRIGGER = 4`, `crates/wf_spatial/src/physx.rs:39`):**
   - `blocks_movement` (`crates/wf_mem/src/reader.rs:838-844`): `!s.dynamic && FLAG_SIMULATION && FLAG_SCENE_QUERY && s.flags & FLAG_TRIGGER == 0`.
   - `blocks_view` (`crates/wf_mem/src/world_shims.rs:25-31`): `!s.dynamic && FLAG_SCENE_QUERY && s.flags & FLAG_TRIGGER == 0 && (s.query[0] & 0x22 != 0)`.
   - `is_visual_static` (`crates/wf_mem/src/reader.rs:850-855`): `!s.dynamic && s.flags & FLAG_TRIGGER == 0 && !blocks_movement && !blocks_view`.
   - `is_dynamic_obstacle` (`crates/wf_spatial/src/physx.rs:78-85`): `s.dynamic && s.flags & FLAG_TRIGGER == 0 && (FLAG_SIMULATION | FLAG_SCENE_QUERY) && (s.flags & 0x08 == 0) && s.kind != Capsule && (s.query[0] & 0x003C_0000 == 0x003C_0000)`.
   - **Следствие:** если объём активации нажимной плиты — это PhysX-триггер (`FLAG_TRIGGER`), он **полностью невидим** во всех слоях PhysX и не попадает в `WFS3`.

2. **Пробел классификации `DynamicObstacle` и статических полов:**
   - В `read_dynamic_near()` (`crates/wf_spatial/src/physx.rs:1533-1606`) отбрасываются объекты с `ext < DYN_MIN_EXTENT (0.35 м)` (`physx.rs:44, 1574`) и крупные не-дверные меши `> 4.0 м` (`physx.rs:1586`).
   - Даже если у плиты есть твёрдое кинематическое тело с `DYN_MOVEMENT_BITS (0x003C_0000)`, `classify_dynamic_box()` (`crates/wf_spatial/src/physx.rs:88-104`) классифицирует его лишь в `DoorLeaf`, `MovingPlatform` (`dx.max(dz) >= 2.2 && dy <= 0.65`), `PopUpBarrier` (`top_above_floor <= 2.2`) или `TallPillar`. Отдельного класса `PressurePlate` нет, а плоские напольные плиты/панели ловушек/люков в Бездне (см. §2) смешиваются в `MovingPlatform`.
   - В `Static World Collision` статические формы пола (`flags=0x03`, `query[0]=0x033c0ecd` или `0x01000ccd`) не содержат имени сущности или привязки к скрипту — отличить проходную плиту от обычного пола/решётки по одной статической геометрии невозможно.

### 1.3. `InteractiveBarrier` и запись в `WFR1`/`WFS3`

- `crates/wf_spatial/src/telemetry.rs:8-18`: `InteractiveBarrierKind` содержит только `DestructibleGrate`, `ConsoleX`, `ForceHazard`.
- `apps/warframe-tas/src/tas/engine.rs:2735-2744`: `DecisionFrame.active_barrier` заполняется **исключительно** при стрельбе/ближнем бое по `TargetKind::DestructibleGrate` (для остальных барьеров всегда `None`).
- `apps/warframe-tas/src/tas/engine.rs:1345`: `SceneDump.interactive_barriers` в `world.wfs` жёстко зашит в `Vec::new()`.
- `apps/warframe-tas/src/tas/dev_api.rs:1346-1376`: `wf-dev world` дополнительно сканирует `snap.objects` только на `Grate`/`Hatch`/`LaserBarrier`/`SecurityDoor`/`ForceField`.
- `WFR1`/`WFS3` (`crates/wf_replay/src/scene.rs`, `replay.rs`) **не сохраняет** список сущностей `RegionMgr` (`snap.objects`/`snap.catalog`), поэтому ретроспективно увидеть `Trigger`/`ScriptTrigger`/`Mover` в сохранённых прогонах нельзя.

---

## 2. Аудит сохранённых реплеев `WFR1`/`WFS3` (Ukko, Бездна Орокин)

Хранилище: `%LOCALAPPDATA%\warframe-overlay\replays` (`crates/wf_replay/src/replay.rs:280-285`), проанализированы `tas_1796259327854` и батч последних 15 прогонов Ukko (`wf-dev replay batch --limit 15`).

### 2.1. Последний прогон `tas_1796259327854` (27.3 с, 545 кадров, `focus_lost`, rev `609cf0ef`)

- **Хотспот `#1` (`wf-dev replay hotspots` / `audit` / `slice`):**
  - Интервал: `22.0..27.3 s` (`-5.4 s`), сектор `sec_-4_2`, `pos=(-120.8, -5.5, 94.5)` (центр простоя из тикета: `[-121.338, -5.589, 94.518]`), класс `vertical_stall`, `wall_clips=0`, `active_barriers=0`, `visual=0 B`.
- **Динамические препятствия (`frames.bin` / `world.wfs`):**
  - В окне простоя `20.0..27.5 s` — **0 динамических препятствий** в радиусе 25 м. Ближайший `DynamicObstacle` за весь прогон к точке простоя: `25.02 m` (`PopUpBarrier`, `mid=(-114.4, -6.1, 118.6)`; по аудиту `world.wfs` — `23.71 m`, `TallPillar`).
  - Всего за прогон встретился 121 уникальный `DynamicObstacle` (`PopUpBarrier=65`, `MovingPlatform=26`, `TallPillar=24`, `DoorLeaf=6`). Среди `MovingPlatform` возле спавна `(-63..-71, -4.6, 80..86)` видны плоские квадратные панели `2.44 × 0.17 × 2.44 m` (типичные напольные крышки/плиты Бездны), но в районе простоя `sec_-4_2` их нет.
- **Статическая геометрия `WFS3` в радиусе 5 м от `(-121.338, -5.589, 94.518)`:**
  - `COLLISION` (22 679 форм, 16 в радиусе 5 м): две парные статические вертикальные стенки `Mesh flg=0x3 q0=0x33c0ecd`, `ext=(4.62, 7.41, 0.22)` на `z=93.8..94.0` (`x=[-128.2..-123.5]` и `[-122.8..-118.2]`) с узким просветом `0.7 м` по `x=-123.5..-122.8`, и две статические напольные решётки `Mesh flg=0x3 q0=0x1000ccd`, `ext=(4.52, 0.13, 2.82)` на `y=-7.1..-6.9, z=94.3..97.1`.
  - Закрытой `DoorLeaf` и коллайдера нажимной плиты в этой точке нет — простой вызван попыткой пройти в узкий статический проём/уступ, а не дверью с плитой.

### 2.2. Прогоны Ukko с `door_or_barrier` у закрытых `DoorLeaf`

Из `wf-dev replay batch --limit 15` (`door_or_barrier=12` хотспотов) проверены 3 крупнейших прогона с длительными простоями у закрытых дверей Бездны:

| Replay ID | Хотспот (`pos`) | `DoorLeaf` рядом | `active_barriers` | Не-дверные `DynamicObstacle` в радиусе 15 м |
|---|---|---|---|---|
| `tas_1796234978720` | `#1 (60.3, 1.1, -30.2)` (`sec_1_-1`) | 8 форм на `2.09..3.15 m` (`ext 0.36..0.50 × 3.31 × 0.73..1.43`) | `0` | **0** (ближайший `PopUpBarrier` на `15.38 m`) |
| `tas_1796240883092` | `#4 (-176.9, -1.0, 91.8)` (`sec_-6_2`) | 8 форм на `2.59..3.76 m` (`ext 0.36..0.50 × 3.31 × 0.73..1.43`) | `0` | **0** (ближайший на `28.98 m`) |
| `tas_1796242336260` | `#1 (55.8, -2.0, -32.0)` (`sec_1_-2`) | 3 формы на `1.79..7.72 m` (`ext 0.84 × 2.71 × 4.72` и др.) | `0` | `PopUpBarrier`/`TallPillar` на `8.37..9.33 m`, **плоских напольных плит нет** |

**Вывод по реплеям:** рядом с закрытыми дверями Бездны в `DynamicObstacle` видны сами створки `DoorLeaf`, но **ни одного коллайдера нажимной плиты и ни одного `InteractiveBarrier` в `WFR1`/`WFS3` нет**.

---

## 3. Что отсутствует и почему нужен `task`-тикет на живой дамп

Чтобы отличить проходную нажимную плиту и связанную с ней закрытую дверь от обычного пола, декоративных плит и ловушек, в репозитории сейчас не хватает первичных данных из живого процесса игры:

1. **Реальные имена классов и флаги сущностей в `RegionMgr`:** какие именно `Entity`/`Trigger`/`ScriptTrigger`/`Mover`/`Decoration` стоят в координатах нажимной плиты Орокин (и других тайлсетов), и меняется ли у них заголовок `+0x24` (`ACTIVE_FLAG` или другой бит) после активации.
2. **PhysX-представление плиты без фильтра `FLAG_TRIGGER == 0`:** является ли зона срабатывания плиты `FLAG_TRIGGER`-формой (`flags & 4 != 0`), кинематическим `Box`/`Convex` с другим `query[0]` (без `DYN_MOVEMENT_BITS = 0x003C_0000`), или комбинацией обоих, и смещается ли актор по `-Y` при нажатии.
3. **Связка плиты с закрытой дверью:** есть ли явная ссылка в полях `ScriptTrigger`/`NpcDoorHint` (или общая зона/родитель), либо достаточно пространственной корреляции «закрытая `DoorLeaf` на маршруте + активная неактивированная `PressurePlate` в радиусе комнаты».

### Рекомендуемый объём следующего `task`-тикета (живой дамп)

1. На живом тайле Бездны (Ukko/Hepit) встать перед проходной нажимной плитой и её закрытой дверью и снять два парных дампа (**до** и **после** наступания на плиту):
   - `python tools/dumper/entity_dump.py --entities-output <before|after>.json` — выгрузить все сущности в радиусе 15 м (цепочки `TypeInfo`, `+0x70` `pos`, `+0x24` `flags`).
   - Диагностический проход PhysX (`Geometry::read` с `keep = |_| true`, без отсечения `FLAG_TRIGGER` и `DYN_MOVEMENT_BITS`) в радиусе 15 м от игрока — зафиксировать `dynamic`, `Kind`, `flags`, `query[0..3]`, `lo/hi` и дельту поз до/после нажатия.
2. По результатам дампа зафиксировать точные сигнатуры в `wf_mem` (заменить угаданную эвристику `floor_switch` в `crates/wf_mem/src/reader.rs:541-546` и при необходимости добавить чтение `FLAG_TRIGGER` или отдельного слоя плит) и только после этого проектировать детектор `PressurePlate` в `wf_autopilot`.

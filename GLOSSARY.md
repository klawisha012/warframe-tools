# Warframe Tools

Единый доменный словарь чистой 3D-системы автономного управления и диагностики Warframe (`warframe-tools`).

## 1. Модель мира и геометрия

**Static World Collision**:
Неподвижная 3D-геометрия уровня (стены, полы, потолки, уступы, колонны, рамы), служащая единственным источником истины для навигации, проверок проходимости и аудита маршрутов.

**Dynamic Obstacle**:
Подвижный или меняющий состояние коллайдер в мире рядом с персонажем (дверная створка, подвижная платформа, выдвижной барьер, колонна).

**Sight Geometry**:
Подмножество неподвижной геометрии уровня, перекрывающее линию взгляда в бою и не участвующее в навигации.

**Visual Static Geometry**:
Декоративная неподвижная геометрия вне **Static World Collision** и **Sight Geometry**, используемая только для визуализации в реплее.

**HeightField**:
Поле высот рельефа открытых локаций (Равнины Эйдолона, Долина Сфер, Камбионский Дрейф).

**World Topology**:
Тип пространства текущей миссии — закрытые коридоры (`Indoor`) или открытый ландшафт (`Landscape`), определяющий стратегию маршрутизации.

**Wall Clearance**:
Горизонтальное расстояние от персонажа до ближайшей боковой поверхности **Static World Collision**.
_Avoid_: Margin, gap

**Close Block**:
Состояние критически малого **Wall Clearance** непосредственно в текущей позиции персонажа.

**Respawn Pit**:
Зона падения за пределы уровня, вызывающая телепорт-сброс персонажа; фиксируется как **SessionHazard** только в оперативной памяти на время текущего забега.

**SessionHazard**:
Внутрисессионный 3D-инцидент в RAM (`UpdraftCylinder`, `RespawnPit`, `LockedDoor`): постоянные `RespawnPit` / `UpdraftCylinder` помечают зоны `AREA_PIT` / `AREA_HAZARD` в RAM-тайлах **Indoor NavMesh** (без записи на диск), а временный `LockedDoor` передаётся через read-only `DynamicCostBox`.

**HazardDetector**:
Детерминированный детектор **SessionHazard** по телеметрии позиции, скорости, отбрасываний, телепортов и неподвижности (`session_hazards.rs`).

**SpatialFailureMemory**:
Внутрисессионная RAM-память кластеров отказов (`StaticPin`, `HardWallSlam`, `FailedJump`) с радиусом `3.5 м` (`session_hazards.rs`, без дискового I/O): 1-й удар подавляет `BulletJump`/`curb_hop` (`TTL 12 с`), 2-й+ штампует обходной `DynamicCostBox 50×` (`TTL 25 с`) и форсирует перестроение маршрута.

**3D Spatial Sector**:
Детерминированная пространственная ячейка 3D-сетки уровня, используемая для группировки **Stall Hotspot** по локации.

**Interactive Barrier**:
Препятствие на маршруте, устраняемое действием: разрушаемая решётка, консоль или кнопка взаимодействия, силовой поток/ловушка или проходная напольная нажимная плита.

---

## 2. Навигация и поиск пути (`Nav v2`, слои 1–2)

**Indoor NavMesh**:
Тайловый полигональный граф проходимых поверхностей закрытой миссии (`Recast + Detour`), строящийся в оперативной памяти поверх **Static World Collision** с **Time-Weighted Recast Areas** (`AREA_WIDE`/`AREA_NARROW`), **Elastic Band Funnel** и богатыми метаданными каждого сегмента (`CorridorSegment`) для построения **Navigation Corridor**.
_Avoid_: игровой Navigation Mesh, TileCache, Local 3D PhysX Router

**Time-Weighted Recast Areas**:
Разметка проходимых полигонов **Indoor NavMesh** по медиальному зазору (`rcBuildDistanceField`) на `AREA_WIDE` (`cost 1.0`), `AREA_WALKABLE` (`1.35`) и `AREA_NARROW` (`2.0`) для выбора более быстрых широких залов вместо тесных проходов при сохранении строго допустимой эвристики A*.

**Elastic Band Funnel**:
Ограниченный координатный спуск минимальной кривизны поверх порталов SSFA (`wf_spatial::navmesh::funnel`), сглаживающий резкие повороты широких коридоров с сохранением зазора к стенам, блокировкой `Doorway`/`LowVent`/`step_hop` и строгим откатом клипующих хорд (`wall_clips == 0`).

**Predictive Capture Intercept**:
Предиктивный расчёт точки перехвата движущейся цели захвата (`predict_intercept_goal` в `goal_router.rs`), проецируемой строго по проходимой поверхности **Indoor NavMesh** через `move_along_surface` без вылета за стены и обрывы.

**Parkour Off-Mesh Link**:
Направленная внеполигональная связь между поверхностями **Indoor NavMesh** (`Climb`, `Drop`, `Vault`, `GapLeap`, `WallHopShaft`, `FlightOnly`), проверенная по **Static World Collision**, оцениваемая по **Kinodynamic Reachability Table** и поддерживающая O(1) динамические штрафы при срывах.
_Avoid_: jump edge, portal

**Navigation Corridor**:
Единая полномиссионная 3D-полилиния маршрута (`Local3DPath`) с метаданными проёмов, потолков и поворотов (`CorridorSegment`), строящаяся **GoalRouter** и перестраиваемая строго по 3 событиям (`GoalChanged`, `HazardIntersected`, `OffCorridor`).
_Avoid_: AirField, MacroCorridor

**GoalRouter**:
Маршрутизатор слоя 2 (`goal_router.rs`), прокладывающий **Navigation Corridor** напрямую к истинной `mission_goal` по **Indoor NavMesh** с использованием **HUD Waypoint Pipeline** исключительно как топологического tie-breaker развилок и кратковременного стартового fallback до запекания первого тайла.

**TelemetrySanitizer**:
Вычислитель и фильтр чистой телеметрии (`goal_router.rs`), отделяющий живой **Wall Clearance** от lookahead-хитов, вычисляющий `goal_angle_deg` и фильтрующий выбросы `dt` при расчёте углового ускорения камеры.

**HUD Waypoint Pipeline**:
Поток живых дверных и целевых вейпоинтов интерфейса миссии из `wf_mem`, служащий подсказкой развилок для **GoalRouter** и ориентиром при отключённом **MissionDirector**.

**TerrainSkyRouter**:
Маршрутизатор для открытых локаций поверх **HeightField** с обходом рельефа и водоёмов и переходом в подземный **Navigation Corridor** при входе в пещеры.

**LandscapeTopologyBridge**:
Адаптер слоя 2 (`nav_v2/adapters.rs`), соединяющий **TerrainSkyRouter** и `CaveTransitionDetector` с единым интерфейсом **NavV2Pipeline** для `WorldTopology::Landscape`.

---

## 3. Архитектура воркеров, безопасности и оркестрации

**Guard Orchestrator**:
Единый координатор защитных проверок (`guards/`), исполняющий сессионные **Guard Worker** (`SafetySession` в `guards/safety.rs`) и возвращающий типизированный вердикт (`Allow`, `Constrain`, `Deny`, `Override`).

**Guard Worker**:
Изолированный модуль одной сессионной защитной проверки (фокус окна, подключение к процессу, оживление, катсцена, нуллификатор, рассинхрон режима).

**Input Lease**:
Исключительное право отправки ввода в игру с жёсткой иерархией приоритетов между подсистемами и гарантированным сбросом всех зажатых клавиш при смене владельца.

**Domain Worker**:
Изолированный детерминированный модуль внутри чистого ядра без зависимостей от ОС и потоков (**Console Hacking Worker**, **UI Modal Worker**, **World Barrier Worker**, **Portau Solver**).

**Runtime Worker**:
Отдельный асинхронный исполнитель уровня процесса в `wf-bot` только для I/O и фоновых вычислений (`NavMeshWorker`, `ModalVisionWorker`, `StarChartLauncherWorker`, `OcrWorker`, `MiningWorker`, `PortauWorker`, `AsyncReplayWriter`, парсер `eelog`).

**Console Hacking Worker**:
Семейство **Domain Worker** для взлома консолей (`minigames.rs`), разделённое на решатели по фракциям (дешифратор, Гринир, Корпус, Нармер).

**Portau**:
Карточная мини-игра Warframe для двух игроков на 13 упорядоченных слотах (`A–K`) с открытыми руками по 4 карты, джокерами, захватом джокеров и обменами карт.
_Avoid_: казино-игра, карточный стол

**Portau Solver**:
**Domain Worker** для оценки ходов и автоматической игры в **Portau** в режимах Советника и Автоигры с отображением в **WF Overlay** и безопасным вводом через **Input Lease** под **Focus Guard**.
_Avoid_: бот Порто, авто-Порто

**MiningWorker**:
**Process Worker** для полуавтоматической добычи руды: читает `MiningLaserReticle.lua` напрямую из Lua VM (`wf_mem::mining_reader`) и отпускает ЛКМ через **Input Lease** под **Focus Guard** в `gemSpot` (или `sweetSpot`, если `gemSpot` отсутствует).

**Fornax Spy Console ESP**:
Автоматическая ESP-разметка порядка взлома консолей хранилищ шпионажа Fornax (`wf_mem::spy_reader` + `EspCanvas`): декодирует `VaultCodeOne`/`VaultCodeTwo`/`VaultCodeThree` из `GameRules::mMissionVars` (`Obfuscated<u32>`), сопоставляет их с `FornaxSpyHackNodeA..E` / `FornaxNodeHack` и живым прогрессом `PortCounter(HackTotal)` и подсвечивает нужную последовательность шагов (`1`, `2`, `3`) прямо поверх консолей.

**UI Modal Worker**:
Семейство воркеров для взаимодействия с 2D-экранами и модалками игры (звёздная карта, выбор варианта миссии, голосование бесконечных миссий, доска заказов хаба, пропуск катсцен, оживление).

**World Barrier Worker**:
**Domain Worker** (`director/barriers.rs`), объединяющий обнаружение, трекинг кулдаунов и телеметрию всех **Interactive Barrier** и **Respawn Pit** на маршруте.

---

## 4. Тактическое движение, физика и ввод (`Nav v2`, слои 3–4)

**NavV2Pipeline**:
Единый 60 Гц детерминированный конвейер навигации (`nav_v2/pipeline.rs`), объединяющий **HazardDetector**, **SpatialFailureMemory**, **GoalRouter**, **LandscapeTopologyBridge**, **ImpulseCalibrator**, **Corridor Velocity DP**, **AheadWindow**, **TacticalSkillExecutor**, **VerticalAndRecoveryController**, **PrecisionArrivalController** и **PolicyAdapter**.
_Avoid_: TasPlanner, Movement Core

**ImpulseCalibrator**:
Онлайн-идентификатор реальной кинематики паркура (`nav_v2/ballistics.rs`, ограниченный RLS с забыванием), обновляющий **PhysicsModel** по чистым импульсам `BulletJump`, `AirRoll` и `DoubleJump` и питающий решатель питча `solve_ballistic_pitch`, параболическую трубу `sweep_parabolic_tube`, **Corridor Velocity DP** и пороги **TacticalSkillExecutor**.

**Corridor Velocity DP**:
1D time-optimal динамическое программирование цепочек паркура вдоль ближайших `45 м` **Navigation Corridor** (`nav_v2/corridor_dp.rs`, `< 0.1 мс`), подбирающее оптимальную по времени связку `Sprint`/`Slide`/`GroundRoll`/`BulletJump`/`AirRoll`/`DoubleJump`/`LandingCancel` с учётом поворотов, потолков, `StopGoal` и 3D-проверки параболической трубы `ParabolicArcChecker`.

**AheadWindow**:
Геометрический срез ближайших ~35 м активного **Navigation Corridor** (`nav_v2/ahead.rs`): дистанция прямой с пропуском микро-фасок, минимальная высота потолка, ширина проёма, угол предстоящего поворота, дверной проём и ближайший барьер.

**TacticalSkillExecutor**:
Детерминированный тактический автомат паркура слоя 3 (`nav_v2/executor.rs`: `ParkourLaunch`, `AirChain`, `CornerSlideRoll`, `GuidedClimb`, `GuidedDrop`, `PrecisionArrival`, `HazardRecovery`, `FlightFollow`) с прямым `capsule_sweep` контролем безопасности.
_Avoid_: Maneuver Planner, TasMpc

**VerticalAndRecoveryController**:
Контроллер прохождения вертикальных шахт (`WallHopShaft` с 2-miss штрафом линка) и выхода из **SessionHazard** / `StaticPin` (`nav_v2/vertical_recovery.rs`).
_Avoid_: EscapeSolver

**PrecisionArrivalController**:
Контроллер точной финишной доводки и остановки (`nav_v2/arrival.rs`) с индивидуальными радиусами по типу цели (`PressurePlate`, `ExtractionPad`, `InteractX`, `Console`, `CombatStop`).

**PolicyAdapter**:
Слой адаптации `LocomotionPolicy` поверх паркурного контура (`nav_v2/adapters.rs`), управляющий способностями 7 фреймов (`Titania`, `Wukong`, `Nova`, `Volt`, `Gauss`, `Zephyr`, `Saryn`), `Operator VoidSling`, `Archwing` и `K-Drive` и проверкой физического десинхрона (`DesyncObserver`).

**PhysicsModel**:
Детерминированный симулятор кинематики персонажа и транспорта (`wf_spatial::physics` + `TasPhysics`) с прямыми 3D-проверками к **Static World Collision**.

**Kinodynamic Reachability Table**:
Предвычисленная таблица достижимости (`wf_spatial::reachability`), сопоставляющая смещение по высоте и горизонтали с оптимальной связкой манёвров, временем перелёта, углом запуска и требуемой высотой дуги для оценки **Parkour Off-Mesh Link**.
_Avoid_: jump cache, LUT map

**Landing Slide**:
Подкат (`schedule_landing_cancel`, 240 мс `Ctrl`) в момент приземления после падения для отмены тяжёлой анимации приземления с сохранением инерции.

**Locomotion Policy**:
Пользовательская политика разрешения и запрета форм и способностей поверх фактических возможностей персонажа в памяти игры; запрет формы полностью блокирует отправку её клавиши перехода (в частности `[5]` при запрещённом Операторе и колесо снаряжения при запрещённом `Archwing`).

**PredictiveInputArbiter**:
250 Гц детерминированный исполнитель ввода слоя 4 (`nav_v2/arbiter.rs`), объединяющий **FlatInputOwner**, **Camera Arbiter** (`SCurveCameraArbiter`), `PxPerRadCalibrator` и `KeySequencer`.
_Avoid_: TasInputArbiter

**FlatInputOwner**:
Плоская 5-уровневая иерархия владения вводом в **PredictiveInputArbiter** (`UiModal > Minigame > Interact > CombatAim > Locomotion`), исключающая конфликты клавиш и камеры между модалками, взаимодействием, боем и паркуром.

**Camera Arbiter**:
Единый владелец управления камерой (`SCurveCameraArbiter` внутри **PredictiveInputArbiter**) со сглаженными S-Curve траекториями (`<= 75 rad/s²`); для `CombatAim` закон движения выбирается — по умолчанию S-Curve, опционально **Human-Like Camera** (`ADR-0033`).

**Pre-Align Gate**:
Барьер выравнивания камеры в **Camera Arbiter**, удерживающий запуск направленного баллистического импульса до попадания фактического взгляда камеры в допустимый угловой конус целевого вектора.

---

## 5. Бой, директор миссий и интерфейсы

**MissionDirector**:
Универсальный 8-атомный автомат высокоуровневых целей миссии поверх **NavV2Pipeline** (модалки, экстренная разблокировка, перенос предметов, взаимодействие, преследование цели, удержание зоны, заказы открытого мира, эвакуация); отключаем независимо от движения, переводя автоход в чистое следование за **HUD Waypoint Pipeline**.
_Avoid_: scenario, сценарий

**Combat System**:
Боевая подсистема (`TasCombat`), управляющая выбором ближайших целей (врагов, разрушаемых объектов с добычей `DestructibleLoot` и блокирующих решёток), наведением (`auto_aim`), прицеливанием ПКМ (`auto_ads`), углом обзора наведения (`aim_fov_deg`, `0–360°`), дальностью боя (`combat_range_m`, `0–500 м`), 1 кГц отслеживанием живой анимированной позы (кости скелета `*(Avatar+0x130)` — `mHeadBone` и `GAME_C1_HEAD1`/торс из `Skeleton` с фолбэком на `Avatar.headPosition` и AABB) и живучести врагов/разрушаемых декораций (`LIVE_TARGET_REF`/`LIVE_TARGET_TRACK`, с проверкой шифрованного здоровья `decoration_hp_off > 0` и флага неуязвимости `decoration_invuln_off == 0`), автопереходом в форму Инкарнон (`auto_incarnon` по 250 Гц чтению памяти `LotusWeapon` через `LIVE_INCARNON` с полной паузой всех действий на время трансформации), стрельбой (`autofire`), плавностью наводки (`aim_smoothness`), фильтром видимости (`visible_only`) с выбором начала луча видимости — глаза игрока или камеры (`los_from_camera`), слотами оружия и разрушением решёток (**Interactive Barrier**); автонаведение, автострельба и авто-Инкарнон переключаются независимо и работают как с автопередвижением, так и отдельно от него.
_Avoid_: Автобой (устаревший главный переключатель)

**Human-Like Camera** (`aim_human`, `aim_human.rs`):
Опциональный закон движения камеры для владельца `CombatAim` в **PredictiveInputArbiter** (`ADR-0033`, по умолчанию выключен): фазовый генератор **Reaction Phase** → **Ballistic Pulse** → до 2 **Corrective Sub-movement** → **Track Servo** с шумом как позиционных процессов (OU-дрейф, тремор `8–12 Гц`, шум пропорционально скорости). Третий путь рядом с замкнутым S-Curve и мгновенным снапом, а не обёртка над ними; повороты `Locomotion` остаются на **Camera Arbiter**, события мыши — только через `can_send_mouse` с потолками `7.8 rad/s` и `44 rad/s²`.
_Avoid_: humanizer, smooth aim, «aim» без уточнения (не имя подсистемы)

**Reaction Phase**:
Первая фаза **Human-Like Camera**: пауза без движения до `now + max(20 мс, N(μ, σ) + Exp(τ))` (`aim_react_mu_ms`, `aim_react_sigma_ms`, `aim_react_tau_ms`; в среднем ≈ `270 мс` по умолчанию) после скачка ошибки больше `aim_flick_deg`; не масштабируется по дистанции.

**Ballistic Pulse**:
Рывок **Human-Like Camera**, планируемый в пространстве ошибки и исполняемый разомкнуто: доля ошибки `aim_pulse_depth_min..max` либо перелёт `aim_overshoot_mag_min..max` с вероятностью `aim_overshoot_prob` на движениях дальше `aim_overshoot_min_deg`; длительность по закону Фиттса (`aim_fitts_a_ms`, `aim_fitts_b_ms`), профиль min-jerk с time warp `aim_peak_warp` (пик скорости на 35 % времени при `0.75`).

**Corrective Sub-movement**:
До двух дополнительных **Ballistic Pulse** после основного, пока остаток ошибки больше `aim_correction_frac` исходной дистанции и двух мёртвых зон; иначе **Human-Like Camera** переходит в **Track Servo**.

**Track Servo**:
Замкнутая фаза сопровождения **Human-Like Camera**: критически демпфированная пружина (`aim_spring_omega`, `aim_spring_zeta`) с feed-forward — EMA скорости `(err − prev_err + applied_prev) / dt`, то есть движения цели, не объяснённого фактически отправленным дельта-шагом мыши; закрывает остаток после **Ballistic Pulse** и ведёт движущуюся цель.

**Aim Profile** (`Медленный` / `Обычный` / `Быстрый`):
Встроенный набор значений части `aim_*` ключей **Human-Like Camera** (реакция, наклон Фиттса, перелёт, тремор, дрейф, порог коррекции), отправляемый из **WF Overlay** через `POST /tune`; «Медленный» — живая настройка владельца, «Обычный» = ×0.75 и «Быстрый» = ×0.5 от неё по каждому ключу; умолчания движка не совпадают ни с одним профилем; отправные точки, не калибровки.
_Avoid_: пресет (занято пользовательскими снимками tune)

**Weakpoint Aiming** (`weakpoint_only`):
Режим **Combat System**, при котором прицеливание и огонь ведутся строго по видимым уязвимым точкам врага (`Weakpoint` из живых `HitProxy`-подсущностей и анимированной кости головы скелета / `Avatar.headPosition`) с максимальным множителем урона без фолбэка на торс/тело.
_Avoid_: headshot-only (у части врагов и боссов максимальный множитель не на голове)

**Avatar Form**:
Активная игровая форма персонажа (`Warframe`, `Archwing`, `Necramech`, `Operator`), определяющая текущий набор доступных **Ability Slot**.
_Avoid_: форма транспорта, класс персонажа

**Ability Slot**:
Пронумерованная ячейка способности (`1–4`, для `Operator` — `1–2`) текущей **Avatar Form**, независимая от конкретной способности (включая привитые через Гельминта).
_Avoid_: скилл, спелл

**Ability System**:
Независимая подсистема автоматического применения, продления и поддержания способностей в **Ability Slot** активной **Avatar Form**, работающая как при ручной игре, так и совместно с **NavV2Pipeline** без конфликта с **PolicyAdapter** (`ADR-0031`).
_Avoid_: автоскиллы, модуль скиллов

**Focus Guard**:
Высший по приоритету **Guard Worker**, мгновенно отзывающий **Input Lease** и сбрасывающий все зажатые клавиши и кнопки мыши при потере фокуса окна игры.

**Dev HTTP API**:
Локальный программный интерфейс управления и телеметрии `wf-bot` (`:17845`) для CLI/отладчика `wf-dev` и встроенного **WF Overlay**.

**WF Overlay**:
Интерфейс оператора в двух режимах — оверлей поверх окна игры (полностью скрыт в свёрнутом состоянии и открывает полную версию интерфейса по `Insert`, плюс прозрачное click-through ESP-окно проекции объектов и подсказок **Portau Solver**) и браузерная консоль для управления **Locomotion Policy**, **MissionDirector**, **Combat System**, **Ability System**, разделом «Интерфейс» (мини-игры с **Portau Solver** и **Console Hacking Worker**), разделом «Торговля» (**MarketWorker** / Warframe Market v2), 3D ESP, конфигурациями настроек (`config/presets/*.json`) и живой телеметрией через **Dev HTTP API**. В Linux/Wayland окно оверлея — **слой overlay**, клавиша `Insert` — через портал GlobalShortcuts (`ADR-0030`).
_Avoid_: Web Overlay

**MarketWorker**:
Фоновая торговая подсистема `wf-bot` (`apps/wf-bot/src/ui/market_worker.rs`) по архитектуре AlecaFrame поверх официального Warframe Market REST API v2 и WebSocket (`wss://ws.warframe.market/socket`, субпротокол `wfm`): живой поток новых ордеров (`@wfm|cmd/subscribe/newOrders`) с автообновлением цен и лентой ордеров, управление статусом присутствия (`ingame`/`online`/`invisible`), двуязычный каталог RU/EN (~3990 предметов), общий лимитер `<= 3 req/s` с backoff по `429`, полные живые котировки с фильтром «в игре» и рангов/реликвий, вход в аккаунт WFM + управление ордерами + массовый авто-репрайс (`BulkReprice`), автоматический учёт сделок из `EE.log` (`Dialog::CreateOkCancel` + `The trade was successful!`) и аналитика P&L (`market_cache.json`, `wfm_session.json`, `trade_history.json`).
_Avoid_: HTML-скрейпер маркета, WFM v1 парсер

**Слой overlay (Layer Shell)**:
Wayland-поверхность `zwlr_layer_shell_v1` в слое `overlay`: рисуется поверх обычных окон и панелей, не попадает в панель задач и в переключатель окон. В Wayland-сессии так оформлено окно **WF Overlay**; `always-on-top` для обычного окна KWin игнорирует.
_Avoid_: always-on-top окно (о Wayland-окне оверлея), layer window

---

## 6. Реплеи и диагностика

**Gameplay Time**:
Время от получения управления персонажем после высадки до начала кат-сцены эвакуации в успешно завершённой миссии.

**Run Replay**:
Самодостаточный чистый 3D-архив одного забега (`WFR1`/`WFS3`), включающий снимок 3D-геометрии мира, историю маршрутов с причинами перестроения, журнал инцидентов и поток **Decision Frame**.

**Decision Frame**:
Снимок одного тика **NavV2Pipeline** с позой, **3D Spatial Sector**, состоянием **HUD Waypoint Pipeline**, активным навыком, владельцем **Input Lease**, вердиктом **Guard Orchestrator**, выбранным действием, диагностикой отказов, владельцем **Camera Arbiter**, активным **Interactive Barrier** и списком **Dynamic Target**.

**Dynamic Target**:
Живая динамическая цель кадра (`LotusNpcAvatar`, враг, цель захвата, активный маркер цели или разрушаемая решётка), записываемая с дельта-кодированием в поток **Decision Frame** и отображаемая в 3D-вьюпорте `wf-dev view`.

**Stall Hotspot**:
Непрерывный интервал забега без продвижения вперёд, сгруппированный по **3D Spatial Sector** и классифицированный по первопричине.

**Attach Gap**:
Временный разрыв чтения процесса игры во время записи **Run Replay**, восстанавливаемый в рамках того же забега.

**Strict SHA-256 Gate & TypeInfo Validation**:
Трёхуровневая схема защиты read-only адаптера `wf_mem` от патчей (`type_info.rs`, `RuntimeRvas`, `VitalsOffsets`, `AbilityOffsets`): статические смещения и параметры обфускации статов (`StatCipher32`/`StatCipher16`: операции `Xor`/`Add`/`SubXor`/`XorSub`, сдвиг адреса, поворот и теневое слово `Xor`/`Add`/`Ror8`) доверяются только при точном совпадении `SHA-256` `Warframe.x64.exe`, иначе извлекаются из PE `.text`/`.rdata` с fail-closed инвалидацией в нули; типы игровых объектов проверяются по `TypeInfo` (`obj + 0x08 -> internTable`), без хрупких vtable RVA.
_Avoid_: vtable RVA check, static fallback on patch

## 7. Платформа

**Платформенная пара (Platform Twin)**:
Windows-only элемент кода под `#[cfg(windows)]` и его пара под `#[cfg(not(windows))]` с тем же именем, сигнатурой и видимостью, благодаря чему места вызовов не зависят от платформы (`ADR-0030`). Пара может быть готовым Linux-бэкендом или **Платформенной заглушкой**.

**Платформенная заглушка (Platform Stub)**:
Платформенная пара, чей бэкенд ещё не внедрён: возвращает явную ошибку вида `<элемент>: not implemented on this platform yet (Linux backend lands in phase N)`. Не паникует и не делает вид, что действие выполнено; no-op допустим только там, где на Linux делать нечего.

**Кросс-проверка Windows (Windows Cross-check)**:
`cargo check --workspace --target x86_64-pc-windows-gnu` с Linux-хоста — единственная автоматическая защита Windows-ветки при отсутствии Windows-машины и CI; проверяет типы, но не линковку и поведение.
_Avoid_: Windows CI, прогон на Windows

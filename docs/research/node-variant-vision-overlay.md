# Исследование: выбор вариантов узла в UI Vision и контракт `wf-overlay`

> Ticket: `#104` — Исследовать выбор вариантов узла в UI Vision и контракт `wf-overlay`.
> Источники: первичный код `apps/warframe-tas`, `apps/wf-dev`, `apps/wf-overlay`, `crates/wf_proto`.

---

## 1. Почему `execute_launch_vision` / `classify_post_node_click` не запустил `ukko`

При клике по узлу `UKKO` (Бездна), на котором активен Разрыв Бездны, русскоязычный клиент Warframe открывает модальное окно выбора варианта миссии с двумя строками:

- `РАЗРЫВ: НЕО: ЗАХВАТ` (Орокин 30–40)
- `ЗАХВАТ` (Орокин 30–35)

В текущей реализации `classify_post_node_click` (`apps/warframe-tas/src/tas/dev_api.rs:1591-1666`) и `find_ui_label` (`apps/warframe-tas/src/ui_vision.rs:969-1022`) сходятся **три последовательных дефекта**:

### Дефект 1 (главная причина): промах детектора `has_special_variant`

`apps/warframe-tas/src/tas/dev_api.rs:1603-1620`:

```rust
let has_special_variant = crate::ui_vision::find_ui_label(
    post_boxes,
    &[
        "разрыв бездны", "void fissure",
        "кошмар", "nightmare",
        "вторжение", "invasion",
        "вылазка", "sortie",
        "синдикат", "syndicate",
        "тревога", "alert",
    ],
).is_some();
```

1. В списке есть только двухсловная фраза `"разрыв бездны"` (13 символов) и `"void fissure"` (12 символов), но **нет** одиночных токенов `"разрыв"` / `"fissure"`.
2. `normalize_ui_token("РАЗРЫВ: НЕО: ЗАХВАТ")` (`apps/warframe-tas/src/ui_vision.rs:937-949`) удаляет двоеточия и возвращает `"разрыв нео захват"`.
3. В `find_ui_label` (`ui_vision.rs:988-1012`):
   - Tier 0 (точное совпадение строки или одного слова): `"разрыв нео захват" != "разрыв бездны"`, ни одно слово не равно `"разрыв бездны"`.
   - Tier 1 (подстрока): `"разрыв нео захват".contains("разрыв бездны") == false`.
   - Tier 2 (Левенштейн, `max_d = 2` при `a_len >= 8`): `edit_distance("разрыв нео захват", "разрыв бездны") >= 9 > 2`, и по словам `edit_distance("разрыв", "разрыв бездны") == 7 > 2`.
4. Итог: `has_special_variant == false`, ветка `PostNodeClick::PickVariant` полностью пропускается.

### Дефект 2 (каскадное ложное срабатывание / зацикливание): fallback в `classify_post_node_click`

После пропуска ветки вариантов (`dev_api.rs:1648-1665`) выполняются проверки:

```rust
let still_node = crate::ui_vision::find_ui_label(post_boxes, &[node_label]).is_some();
let still_chart = crate::ui_vision::find_ui_label(
    post_boxes,
    &["уменьшить масштаб", "zoom out"],
).is_some();
let countdown_visible = crate::ui_vision::find_ui_label(
    post_boxes,
    &["отмена", "cancel", "ожидание", "starting", "выбор миссии"],
).is_some();
if still_node && still_chart && !countdown_visible {
    PostNodeClick::RetryNode
} else {
    PostNodeClick::Launched
}
```

- **Ложный `PostNodeClick::Launched`**: список `countdown_visible` (`dev_api.rs:1656-1659`) содержит `"отмена"`, `"cancel"` и `"выбор миссии"` — маркеры, которые присутствуют в самом попапе выбора варианта миссии! Кроме того, если попап перекрывает подпись узла или кнопку `"УМЕНЬШИТЬ МАСШТАБ"`, `still_node && still_chart` становится `false`. В обоих случаях `execute_launch_vision` (`dev_api.rs:1758-1760`) немедленно возвращает `Ok(...)` (`Launched`), хотя игра осталась на экране выбора варианта и миссия не запущена.
- **Или 3 ретрая с ошибкой**: если попап не перекрыл узел/`ZOOM OUT` и OCR не захватил `"отмена"`/`"выбор миссии"`, возвращается `PostNodeClick::RetryNode` (`dev_api.rs:1748-1757`), и цикл делает повторные двойные клики по узлу, после чего падает с `узел 'ukko' остался на звёздной карте после 3 кликов`.

### Дефект 3 (скрытый баг выбора строки): `find_ui_label` кликнет **в Разрыв вместо обычной миссии**, даже если добавить `"разрыв"`

Даже при `has_special_variant == true` текущий код ищет базовую миссию через `find_ui_label(post_boxes, &["захват", "capture", ...])` (`dev_api.rs:1622-1645`).

В `find_ui_label` (`ui_vision.rs:988-1018`):

```rust
let candidate = if nb == *alias || words.iter().any(|w| *w == alias.as_str()) {
    Some((0u8, 0usize))
} ...
let better = best.is_none_or(|(bt, bp, _)| (tier, penalty) < (bt, bp));
```

Если верхняя строка попапа — `"РАЗРЫВ: НЕО: ЗАХВАТ"` (`words = ["разрыв", "нео", "захват"]`), а нижняя — `"ЗАХВАТ"` (`nb = "захват"`):

1. Верхняя строка получает `(tier = 0, penalty = 0)` за совпадение слова `"захват"` в `words`.
2. Нижняя строка `"ЗАХВАТ"` также получает `(tier = 0, penalty = 0)`.
3. Из-за строгого `<` (`(0, 0) < (0, 0) == false`) `find_ui_label` оставляет **первый** бокс — `"РАЗРЫВ: НЕО: ЗАХВАТ"`.
4. `classify_post_node_click` не исключает спец-строки перед поиском обычной миссии, поэтому кликает в Разрыв (открывая экран выбора реликвии вместо запуска обычного `UKKO`).

Причина, почему существующий unit-тест `classify_post_node_click_retries_rollover_and_picks_mission_variant` (`dev_api.rs:2564-2600`) этого не поймал: в тесте (`dev_api.rs:2579-2584`) подставлены синтетические боксы `bx("ЗАХВАТ", ...)` и `bx("РАЗРЫВ БЕЗДНЫ", ...)` без слова `ЗАХВАТ` внутри строки разрыва и с текстом `"РАЗРЫВ БЕЗДНЫ"` вместо реального `"РАЗРЫВ: НЕО: ЗАХВАТ"`.

---

## 2. Текущая классификация вариантов в `dev_api.rs` / `ui_vision.rs` и крайние случаи Warframe

### Что есть сейчас

- `classify_post_node_click` (`dev_api.rs:1591-1666`) жёстко пытается выбрать только базовую (обычную) миссию и не принимает никакой политики выбора варианта.
- `has_special_variant` (`dev_api.rs:1603-1620`) знает 6 групп (`разрыв бездны`/`void fissure`, `кошмар`/`nightmare`, `вторжение`/`invasion`, `вылазка`/`sortie`, `синдикат`/`syndicate`, `тревога`/`alert`).
- В списке **полностью отсутствуют** `Кува` / `Kuva` (`поглотитель кувы`, `поток кувы`, `kuva siphon`, `kuva flood`), одиночные `разрыв` / `fissure`, а также `арбитраж`/`arbitration`, `архонт`/`archon`, `лич`/`lich`/`сестра`/`sister`/`техноцит`/`coda`, `квест`/`quest`, `вторжение стального пути`/`incursion`.
- Список базовых режимов (`dev_api.rs:1624-1643`) покрывает только 8 типов (`захват`, `зачистка`, `спасение`, `саботаж`, `оборона`, `выживание`, `перехват`, `шпионаж` + EN + `обычная миссия`/`normal`), пропуская ~15 реальных режимов Warframe:
  - `мобильная оборона` / `mobile defense`
  - `сбой` / `disruption`
  - `убийство` / `assassination`
  - `раскопки` / `excavation`
  - `перебежчики` / `defection`
  - `улей` / `hive`
  - `налет` / `hijack`
  - `штурм` / `assault`
  - `зараженное спасение` / `infested salvage`
  - `зеркальная оборона` / `mirror defense`
  - `алхимия` / `alchemy`
  - `вознесение` / `ascension`
  - `святилище` / `shrine defense`
  - `каскад бездны` / `void cascade`, `потоп бездны` / `void flood`, `армагеддон бездны` / `void armageddon`
  - `сопряженное выживание` / `conjunction survival`
  - `арена` / `arena`, `индекс` / `index`, `перекрестный огонь` / `crossfire`

### Ключевые крайние случаи (EN + RU)

1. **Двухстрочный / многострочный формат карточек в попапе**:
   - В окне выбора варианта каждый вариант отображается карточкой: строка заголовка (`РАЗРЫВ: НЕО: ЗАХВАТ`, `ПОГЛОТИТЕЛЬ КУВЫ: ЗАХВАТ`, `КОШМАР: ЗАХВАТ`, `СИНДИКАТ: ...`, `ЗАХВАТ`) и подзаголовок с фракцией и уровнями (`Орокин (30–40)`, `Гринир (30–35)`).
   - Следовательно, **каждую OCR-строку-кандидата нужно классифицировать индивидуально** по тегам спец-вариантов (`Fissure`, `Nightmare`, `Kuva`, `Syndicate`, `OtherSpecial` = Alert/Invasion/Sortie/Archon/Lich/Quest/Arbitration). Строка базовой миссии (`Regular`) — это строка типа миссии, **не содержащая ни одного спец-тега** (и желательно с приоритетом точного совпадения `nb == alias` над вхождением слова).
2. **Геометрия попапа**:
   - Попап вариантов открывается в центральной области экрана (не в углах, где находятся `УМЕНЬШИТЬ МАСШТАБ`, кнопки отряда и панель чата). Фильтрация кандидатов по центральной/модальной области (или группировка по вертикальному списку строк с близким `min_x`) защищает от случайного совпадения со словом `Захват` / `Разрыв` в боковых панелях или чате.
3. **Различие `Regular` vs `Fissure` при совпадении названия режима**:
   - В `find_ui_label` (`ui_vision.rs:988-990`) нужно различать **полное совпадение строки** (`nb == *alias` -> tier 0, penalty 0) и **совпадение отдельного слова в многословной строке** (`words.iter().any(...)` -> tier 0, penalty `nb.len() - alias.len()` или tier 1). И главное: при выборе `Regular` **сначала отфильтровывать** все строки, классифицированные как спец-вариант (`Fissure`/`Nightmare`/`Kuva`/`Syndicate`/`OtherSpecial`), и только потом выбирать базовую строку.
4. **Отсутствие запрошенного спец-варианта на узле**:
   - Если пользователь выбрал, например, `NodeVariantPolicy::Fissure`, а на узле сейчас нет Разрыва (открылся попап только с `Кошмар` + `Захват`, либо попап вообще не открылся и миссия запустилась сразу), политика должна иметь предсказуемое поведение: **fallback на `Regular`** (если в попапе нет запрошенного спец-варианта) или явная трассировка в `trace` (`variant_fallback: regular`), чтобы не зависать на попапе.
5. **Разрыв Бездны (`Fissure`) и экран выбора реликвии**:
   - Клик по строке `РАЗРЫВ: ...` / `VOID FISSURE` в Warframe открывает экран выбора реликвии (`ВЫБОР РЕЛИКВИИ` / `SELECT A RELIC`) с кнопками подтверждения (`СНАРЯДИТЬ РЕЛИКВИЮ` / `EQUIP RELIC` или `ИГРАТЬ БЕЗ РЕЛИКВИИ` / `PLAY WITHOUT RELIC`). Текущий `execute_launch_vision` (`dev_api.rs:1736-1746`) после `PickVariant` ждёт `750 ms` и проверяет только `Confirm` (`начать таймер`/`принять`). При поддержке выбора `Fissure` стоит учитывать этот дополнительный шаг (или явно документировать, что при `Fissure` выбор реликвии либо автоподтверждается, либо оставляется пользователю).
6. **Кува-узлы на Крепости Кувы (`Kuva Fortress`)**:
   - На самой планете «Крепость Кувы» / `Kuva Fortress` слово `Кува` / `Kuva` может присутствовать в заголовке планеты в углу экрана! Поэтому детектор `Kuva`-варианта должен матчить маркеры миссии (`поглотитель кувы`, `поток кувы`, `kuva siphon`, `kuva flood`, либо `кува`/`kuva` внутри области модального окна вариантов), а не заголовок планеты.
7. **Дубликаты OCR от двух языков (`en-US` + `ru-RU`)**:
   - `execute_ui_ocr` (`dev_api.rs:1580`) запускает `Windows.Media.Ocr` последовательно для `en-US` и `ru-RU` (`ui_vision.rs:1119-1137`), возвращая объединённый вектор боксов (одна и та же строка может присутствовать дважды: латиницей и кириллицей). Классификатор строк должен устойчиво работать при дублирующихся боксах с близкими координатами.
8. **Заголовок попапа `"ВЫБОР МИССИИ"` / `"SELECT MISSION"`**:
   - Сейчас `"выбор миссии"` ошибочно включён в `countdown_visible` (`dev_api.rs:1658`), что превращает открытый попап вариантов в ложный `Launched`. Его нужно убрать из `countdown_visible` и использовать как **позитивный сигнал открытого попапа вариантов** (вместе с наличием >= 2 строк вариантов).

---

## 3. Как сейчас передаются и сохраняются настройки (`wf_proto`, `warframe-tas`, `wf-dev`, `wf-overlay`)

### Важное уточнение про `TuneParams`

`wf_proto::dev_proto::TuneParams` (`crates/wf_proto/src/dev_proto.rs:13-84`) — **legacy-структура** времён удалённого `warframe-overlay` (содержит `lookahead_min`, `bj_min`, `cam_omega` и т. д.). По поиску по всему репозиторию она **не используется** ни в `warframe-tas`, ни в `wf-dev`, ни в `wf-overlay` (только в unit-тесте `dev_proto.rs:894`).

Фактический конвейер настроек в `warframe-tools` устроен так:

| Слой | Файл и строки | Механизм |
|---|---|---|
| **Общие контракты** | `crates/wf_proto/src/contracts.rs:76-236`, `crates/wf_proto/src/lib.rs:4-5` | Канонические enum/struct политик (`LocomotionPolicy`, `FrameSourceMode`, `HackMode`) с `parse_*` / `format_*`, реэкспортируются из корня `wf_proto`. |
| **Снимок состояния (`GET /state`)** | `crates/wf_proto/src/dev_proto.rs:232-285`, `apps/warframe-tas/src/tas/dev_api.rs:422-525` | `StateResponse` несёт телеметрию + активные политики (`locomotion: LocomotionStateDto` с `#[serde(default)]` для обратной совместимости). |
| **Runtime-конфиг и персистентность** | `apps/warframe-tas/src/tas/engine.rs:75-90, 157-296, 328-414` | `engine::CONFIG: Mutex<TasConfig>`. При старте `load_config_toml` читает `config/keybinds.toml` -> `config/tas.toml` (или `WF_TAS_CONFIG`) -> `--config <path>` через плоский `key = value` парсер `apply_toml_subset`. Сохранение — атомарное (`tmp` + `rename`) через `save_locomotion_to_toml` (`engine.rs:328-394`), сохраняя все остальные ключи и комментарии в `config/tas.toml`. |
| **HTTP Tune API** | `apps/warframe-tas/src/tas/dev_api.rs:194-214, 1825-2015` | `GET /tune` (`build_tune_map`) отдаёт плоский JSON из `engine::CONFIG`. `POST /tune` (`apply_tune_patch`) принимает частичный `BTreeMap<String, Value>`, валидирует ключи, обновляет `engine::CONFIG` и сохраняет dirty-политику в `config/tas.toml`. `POST /tune/reset` сбрасывает к дефолтам и перезаписывает `config/tas.toml`. |
| **Запуск миссии через Vision** | `apps/warframe-tas/src/tas/dev_api.rs:190-193, 1668-1823` | `POST /mission/launch_vision` сейчас читает только `{"mission": "..."}` из JSON-тела; политику вариантов из `CONFIG` не читает. |
| **CLI `wf-dev`** | `apps/wf-dev/src/live.rs:44-189, 579-620, 766-793, 881-950, 1028-1037` | `build_tune_set_patch` валидирует `key=val` (например `frame_source=...`) и `DirectorCliFlags` (`--rotations`, `--hack-mode`, `--bounty-tier`), отправляет `POST /tune`. `launch_mission_vision` шлёт `POST /mission/launch_vision` с `{"mission": mission}`. |
| **GUI `wf-overlay`** | `apps/wf-overlay/src/types.ts:70-153`, `api.ts:18-87`, `App.tsx:43-129`, `components/ControlPanel.tsx:23-343` | `App.tsx` опрашивает `GET /state` каждые `250 ms`, нормализует через `normalizeStateResponse` с безопасными дефолтами и синхронизирует SolidJS store через `reconcile(next)`. Изменения из `ControlPanel` идут через `onTune(patch)`: оптимистическое обновление `applyLocalTune(patch)` + `POST /tune`. |

---

## 4. Рекомендуемый универсальный контракт `NodeVariantPolicy`

Чтобы не плодить сущности и точно повторить уже устоявшийся паттерн `LocomotionPolicy` / `FrameSourceMode` (единый источник правды в `wf_proto`, плоский ключ в `POST /tune` и `config/tas.toml`, отображение в `GET /state` для `wf-overlay`):

### 4.1. Тип в `crates/wf_proto/src/contracts.rs`

```rust
/// Policy for selecting a mission variant when a Star Chart node opens a variant picker modal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeVariantPolicy {
    #[default]
    Regular,
    Fissure,
    Nightmare,
    Kuva,
    Syndicate,
}
```

С методами `parse(s: &str) -> Option<Self>` (принимает EN/RU синонимы: `regular`/`normal`/`base`/`обычная`, `fissure`/`void_fissure`/`разрыв`, `nightmare`/`кошмар`, `kuva`/`кува`, `syndicate`/`синдикат`) и `as_str(self) -> &'static str` (`"regular" | "fissure" | "nightmare" | "kuva" | "syndicate"`).

### 4.2. Протяжка через протокол и конфиг (минимальный дифф)

1. **`crates/wf_proto/src/dev_proto.rs`**:
   - В `StateResponse` добавить поле:
     ```rust
     #[serde(default)]
     pub node_variant_policy: NodeVariantPolicy,
     ```
     Благодаря `#[serde(default)]` старые клиенты и тесты не ломаются.
2. **`apps/warframe-tas/src/tas/engine.rs`**:
   - Добавить `pub node_variant_policy: wf_proto::NodeVariantPolicy` в `TasConfig` (дефолт `Regular`).
   - Поддержать ключ `"node_variant_policy"` в `TasConfig::apply_toml_subset`.
   - Персистить `node_variant_policy = "<val>"` в `config/tas.toml` рядом с `LocomotionPolicy` (обобщив `save_locomotion_to_toml` / `save_default_tas_toml` на сохранение персистентных пользовательских политик).
3. **`apps/warframe-tas/src/tas/dev_api.rs`**:
   - `build_state`: заполнить `node_variant_policy: cfg.node_variant_policy`.
   - `build_tune_map`: отдавать `"node_variant_policy": cfg.node_variant_policy.as_str()`.
   - `apply_tune_patch`: принимать `"node_variant_policy"` (строка, валидация через `NodeVariantPolicy::parse`), помечать конфиг dirty для сохранения в `config/tas.toml`.
   - `POST /tune/reset`: сбрасывать `cfg.node_variant_policy = NodeVariantPolicy::default()`.
   - `POST /mission/launch_vision` (`execute_launch_vision`): читать политику из optional-поля JSON-тела `"node_variant_policy"` (или алиас `"variant"`), а при его отсутствии — из `engine::CONFIG.lock().unwrap().node_variant_policy`. Передавать политику в `classify_post_node_click(&post_boxes, &node_label, policy)`.
4. **`apps/wf-dev/src/live.rs`**:
   - В `build_tune_set_patch`: валидировать `node_variant_policy=<val>` через `NodeVariantPolicy::parse`.
   - Опционально в `DirectorCliFlags` / `mission launch` / `bench`: поддержать `--variant <regular|fissure|nightmare|kuva|syndicate>` (как `--hack-mode`), отправляя через `POST /tune` или в теле `POST /mission/launch_vision`.
5. **`apps/wf-overlay/src/`**:
   - `types.ts`:
     - `export type NodeVariantPolicy = "regular" | "fissure" | "nightmare" | "kuva" | "syndicate";`
     - Добавить `node_variant_policy?: NodeVariantPolicy` в `StateResponse`, `TunePatch` и `nodeVariantPolicy: NodeVariantPolicy` (дефолт `"regular"`) в `OverlaySnapshot`.
   - `api.ts`: нормализовать `raw.node_variant_policy ?? "regular"` в `normalizeStateResponse`.
   - `App.tsx`: добавить оптимистическое обновление `if (patch.node_variant_policy !== undefined) setSnapshot("nodeVariantPolicy", patch.node_variant_policy);` в `applyLocalTune`.
   - `components/ControlPanel.tsx`: компактный селектор «Вариант узла» (Обычная / Разрыв / Кошмар / Кува / Синдикат) в стиле существующего переключателя `frame_source`, вызывающий `props.onTune({ node_variant_policy: value })`.

# Handoff: кросс-платформенная поддержка Linux + Wayland + KDE

**Дата:** 8 декабря 2026. **HEAD:** `153bba3` (ветка основная, все коммиты порта лежат поверх `9fd31cf`; этот документ обновлён коммитом правки поверх него).
**Для кого:** агент или разработчик, который продолжает работу с нуля, без контекста прошлой сессии.
**Источник истины по решениям:** [`docs/adr/0029-cross-platform-linux-wayland-kde.md`](adr/0029-cross-platform-linux-wayland-kde.md) (ADR-0029). Этот файл — только состояние и остаток работ; при расхождении прав ADR-0029.

## 1. Состояние одной страницей

`warframe-tools` — headless-демон автопилота для Warframe (`warframe-tas`), CLI `wf-dev`, просмотрщик реплеев `wf-replay` и оверлей `wf-overlay`. Изначально проект был Windows-only. Порт на Linux доведён до конца Фазы 6: код всех Linux-бэкендов и оверлея написан, платформенных заглушек в Rust-коде не осталось. Не закрыты живые проверки, которым нужен владелец (разделы 2.1 и 2.2).

| Фаза | Содержание | Состояние |
| :--- | :--- | :--- |
| 1 | Win32 закрыт `#[cfg(windows)]`, воркспейс собирается и тестируется на Linux | выполнена |
| 2 | Чтение памяти (`process_vm_readv`), окно и фокус игры (X11 на Xwayland) | выполнена, проверена живьём |
| 3 | Ввод на `/dev/uinput`, горячие клавиши (`EVIOCGKEY`), перезапуск демона через `sh` | выполнена, проверена живьём |
| 4 | Захват экрана (KWin `ScreenShot2`), путь `EE.log`, OCR-воркер на Linux | выполнена, захват и OCR проверены живьём |
| 5 | Калибровка камеры, живые миссии автопилотом | **не начата** |
| 6 | `wf-overlay` под Wayland: слой `overlay`, клавиша `Insert` через портал GlobalShortcuts | код написан; слой и путь клавиши проверены живьём через меню KDE, физическое нажатие — за владельцем |

Проверено живьём на запущенной игре: подключение демона (2 с, 32 объекта, 1080 форм коллизии), захват окна (`wf-dev screenshot`), клавиатурный ввод (`w` на 300 мс сдвигает персонажа на 0,73 м), абсолютный курсор (точность меньше пикселя), `End` завершает демона, `wf-dev reload --build` пересобирает и перезапускает демона с новым PID. Оверлей: окно стало слоем `overlay` на мониторе игры с отступом 24, HUD и панель рисуются с прозрачностью, размер меняется `320×56 ⇄ 420×620`, `set_ignore_cursor_events` после показа не падает. Release-сборка, запущенная из меню KDE: портал получил app id `dev.warframe-tools.wf-overlay`, привязка `toggle-panel = Insert` записана в KGlobalAccel, активация раскрыла и свернула панель.

**Не проверено живьём:** относительная мышь (поворот камеры) — она идёт только от включённого автопилота; модальные окна, лаунчер и запуск миссий по OCR; поведение Windows в рантайме; оверлей — физическое нажатие `Insert`, сквозной клик по HUD, клавиатурный фокус панели.

## 2. Что осталось сделать

### 2.1. Фаза 5 — калибровка и живые прогоны (нужно явное согласие владельца: автопилот сам играет на его аккаунте)

С 8 декабря Фазу 5 ведёт отдельный агент; правки демона и живые прогоны — вне объёма работы над оверлеем.

- [ ] Относительная мышь: `UinputInputBackend::send_mouse_move_rel` ни разу не прошла живьём. Проверить в орбитере: `F8` включает автопилот, камера должна поворачиваться.
- [ ] Ускорение libinput: относительная мышь проходит через профиль ускорения KWin, поворот от одинаковых дельт может «плавать». Замерить разброс; при необходимости выставить плоскому профилю для устройства `warframe-tas virtual input` (Параметры системы → Мышь) и перекалибровать чувствительность: `SCurveConfig::px_per_rad_x/y` (по умолчанию `420.0`, `crates/wf_autopilot/src/arbiter_scurve.rs`) и `PxPerRadCalibrator` в `tas_arbiter.rs`.
- [ ] Прогоны `wf-dev bench <mission>` по протоколу из `AGENTS.md` («Live Testing Protocol»): миссия проходится, `stuck_timeout = 0`, `wall_clips = 0`. Сравнивать с Windows не с чем: реплеев и `runs.jsonl` с Windows-машины на этом хосте нет.
- [ ] Сквозной запуск миссии: `wf-dev mission ...` через Звёздную карту — первый настоящий прогон modal worker, launcher worker и OCR на захваченных кадрах.
- [ ] Первый абсолютный перенос курсора сразу после выхода игры из захвата указателя KWin теряет (остальные точны). Для кликов по лаунчеру возможен промах первым нажатием; рассмотреть холостой `move` перед первым кликом.
- [ ] Свёрнутое окно: `window_minimized` рассчитан на то, что KWin размапливает свёрнутые X11-окна. Не проверено: свернуть игру и посмотреть `hidden` в `wf-dev state`.
- [ ] Геометрия окна при перемещении: X11-координаты сверялись только для развёрнутого окна.
- [ ] Производительность: в debug-сборке поток `tas-planner` грузит ядро на ~95 %. Замерить release-сборку: бюджет `max_dt <= 55 мс`, циклы 60 Гц и 250 Гц.
- [x] Горячее подключение (`153bba3`): читатель клавиш перечитывает `/dev/input` не чаще раза в секунду и переоткрывает устройства, если список изменился или прошлый опрос был нездоровым (`crates/wf_mem/src/sys_input_linux.rs`). Живьём не проверялось: нужно физически вынуть и вставить клавиатуру при работающем демоне.
- [ ] `key_to_scancode` (`apps/warframe-tas/src/runtime/input_lease.rs`) не выдаёт расширенные клавиши (стрелки и т. п.); `scan_to_evdev` уже умеет форму `0xE0xx`. Добавить, если миссиям нужны такие клавиши.
- [ ] Набор текста: `send_unicode_char` печатает только ASCII на раскладке US.
- [ ] Привязка горячей клавиши через интерфейс (`aim_shim::pressed_key`) теперь работает на evdev, но через UI не проверялась.

### 2.2. Фаза 6 — `wf-overlay` под Wayland

Код написан (коммит `43fabb5`): `apps/wf-overlay/src-tauri/src/wayland.rs` (только Linux), `lib.rs`, `tauri.conf.json`, `Cargo.toml`. Решение D9 в ADR-0029: нативный Wayland, без запуска через XWayland. Приложение: Tauri v2 + `tauri-plugin-global-shortcut` + SolidJS, своё Cargo-воркспейс в `apps/wf-overlay/src-tauri` (в корневой воркспейс не входит). Версии из `Cargo.lock`: tauri 2.13.0, tao 0.38.0, wry 0.58.2, gtk 0.19.0, ashpd 0.14.3, плагин 2.4.1.

Сделано:

- [x] Клавиша `Insert`: на Wayland — портал GlobalShortcuts через `ashpd` (`create_session` → `bind_shortcuts` → `receive_activated`). Регистрация идёт в фоновой задаче и не блокирует `setup`; ошибка портала не фатальна — HUD работает, в stderr печатается подсказка. На X11 и Windows остался плагин.
- [x] Окно: создаётся скрытым (`visible: false`), в `setup` до показа превращается в слой `overlay` (якоря сверху и слева, отступ 24 вместо `x: 24, y: 24`, режим клавиатуры `on-demand`), затем показывается. Крейт `gtk-layer-shell` не подошёл: 0.8.2 собран против gtk 0.18, у Tauri 2.13 gtk 0.19. Шесть функций `gtk_layer_*` (имена именно такие) объявлены руками по заголовку 0.10.1.
- [x] Размер: на Wayland `set_size_request(w, h)` + `resize(1, 1)`, иначе прежний `set_size`.
- [x] `set_ignore_cursor_events` вызывается только после показа окна.
- [x] Прозрачность: `transparent: true` оставлен; `WEBKIT_DISABLE_DMABUF_RENDERER=1` не ставится.
- [x] Сборка без Tauri CLI: `pnpm build`, затем `cargo build` (раздел 3.5). В `bundle.icon` добавлен `icons/32x32.png`: без PNG `generate_context!` падал на Linux ещё до правок порта. Windows не затронуты — `tauri-build` ищет в списке `.ico`, не находит и берёт `icons/icon.ico`.
- [x] Авто exclusive zone у `gtk-layer-shell` по умолчанию выключена (проверено): слой ничего не резервирует и максимизированные окна не сдвигает.

Проверено живьём (временным harness-патчем, в репозитории его нет; регистрацию портала пропускали, чтобы не показывать диалог KDE без предупреждения): окно — слой (`gtk_layer_is_layer_window` = 1), KWin разместил его на DP-3, где развёрнуто окно игры, с отступом 24 (каким правилом композитор выбирает монитор, не выяснено); HUD и панель рисуются с прозрачностью; размер меняется реальным путём `320×56 → 420×620 → 320×56`; предупреждений GTK нет.

- [x] Системный пакет `gtk-layer-shell` 0.10.1 установлен; release-сборка идёт без `RUSTFLAGS`.
- [x] `.desktop` установлен в `~/.local/share/applications/dev.warframe-tools.wf-overlay.desktop` (содержимое — раздел 3.5).

Проверено живьём через меню KDE (8 декабря, release-сборка `target/release/wf-overlay`): `.desktop` даёт процессу юнит `app-dev.warframe\x2dtools.wf\x2doverlay@….service`, портал получил app id `dev.warframe-tools.wf-overlay`, привязка `toggle-panel = Insert` записана в KGlobalAccel, активация `invokeShortcut` раскрыла и свернула панель.

Осталось проверить владельцу:

- [ ] Физическое `Insert` раскрывает и сворачивает панель: активация проверена только через KGlobalAccel, без нажатия.
- [ ] HUD пропускает клики в игру; клик в панель даёт клавиатурный фокус, ввод работает.

Факты о портале (по исходникам `xdg-desktop-portal` 1.22.1 и `xdg-desktop-portal-kde` 6.8.2 — версии хоста):

- **Нужен app id.** Брокер выводит его из systemd-юнита отправителя (`app-…scope|service`) и требует файл `<app id>.desktop` в `~/.local/share/applications` или `/usr/share/applications`. Иначе `CreateSession` отвечает `An app id is required` — это поймал живой запуск из шелла агента (его cgroup — `orca_pty_….scope`). Из терминала, открытого из KDE, оверлей наследует app id терминала: портал работает, но клавиша числится за терминалом.
- **Диалог подтверждения** показывается при первой привязке; ответ D-Bus приходит только после ответа пользователя (в прогоне 8 декабря ответ `BindShortcuts` пришёл в пределах 5 с после запуска). Запоминает KGlobalAccel; отказ записывается пустой комбинацией и больше не спрашивает — вернуть клавишу можно только в Параметрах системы (Комбинации клавиш).
- `preferred_trigger` — имя keysym XKB, без учёта регистра (`Insert` подходит).
- В `Activated` нет токена активации. `set_focus()` слой не активирует (`is_active()` = `false` после раскрытия панели): клавиатурный фокус панель получает кликом.

### 2.3. Открытые вопросы

- [ ] **`eelog::start` нигде не вызывается** — на обеих платформах. Поток чтения `EE.log` не запускается, `MissionDirector` всегда получает пустое состояние. К порту отношения не имеет; решение за владельцем. Поиск пути на Linux написан (`wf_mem::game_ee_log_path`, `WF_TAS_EELOG`), но живьём не проверялся именно потому, что поток не запускается.
- [x] **`.desktop`** установлен вручную (раздел 3.5), благодаря ему клавиша числится за оверлеем. Шаблона в репозитории нет: `Exec` машинно-зависим, Tauri генерирует свой при бандлинге.
- [ ] **Фокус панели по `Insert`.** На Wayland панель получает клавиатурный фокус только кликом; для автофокуса нужен `xdg_activation` (KWin 6.8.2 объявляет `xdg_activation_v1`). Не сделано: клик по панели и так нужен.
- [ ] `AGENTS.md`: добавить в «Done Criteria» две команды проверки (раздел 3) и Linux-вариант «Live Testing Protocol» (сейчас описан только `WinSta0\Default`); обновить `.agents/skills/wf-dev/SKILL.md`. Заблокировано незакоммиченными правками владельца в `AGENTS.md` — файл не трогать без его согласия.
- [ ] Регрессия Windows в рантайме не проверялась ни разу. Чек-лист первой проверки на Windows-машине — в ADR-0029. Кросс-проверка типов с Linux проходит и для `wf-overlay` (раздел 3.5). Порядок на Windows изменился только в одном: окно теперь показывается явным `show()` в `setup`, а не при создании; `set_ignore_cursor_events` как шёл после показа, так и идёт. Итоговое состояние то же, но это не проверено.

### 2.4. Осознанно не сделано

- `tools/dumper` (Python, `ctypes.WDLL`) остаётся Windows-only: смещения уже сгенерированы, `.text`-сканер в `wf_mem` общий.
- `scripts/graphify-watch.ps1` Windows-only; хуки работают и без него.
- KWin `org_kde_kwin_fake_input` для ввода и портал RemoteDesktop/libei рассмотрены и отклонены (решение D3 в ADR-0029).
- Захват через портал ScreenCast + PipeWire — запасной путь, пока KWin `ScreenShot2` укладывается в бюджет (область 400×300 — 1,3–2,3 мс).

## 3. Как проверять

### 3.1. Тулчейн

Оба таргета проверяются изолированным официальным тулчейном, системный `rustc` из Arch для кросс-проверки не годится (его std не совпадает по коммиту со стандартной библиотекой с rust-lang.org). Тулчейн лежит в `/tmp` и пропадает после перезагрузки. Восстановление:

```bash
export RUSTUP_HOME=/tmp/opencode/rustup CARGO_HOME=/tmp/opencode/cargo-home
mkdir -p "$CARGO_HOME"; ln -sfn "$HOME/.cargo/registry" "$CARGO_HOME/registry"
curl -fsSL https://sh.rustup.rs -o /tmp/opencode/rustup-init.sh
sh /tmp/opencode/rustup-init.sh -y --profile minimal --default-toolchain 1.99.1 \
  --target x86_64-pc-windows-gnu --no-modify-path
```

`--no-modify-path` обязателен: `PATH` и системный `rustc` владельца менять нельзя. Для Windows-таргета нужен `mingw-w64-gcc` (сборка C++-шима Recast в `wf_spatial`) — на хосте установлен.

### 3.2. Перед каждым коммитом

```bash
export RUSTUP_HOME=/tmp/opencode/rustup CARGO_HOME=/tmp/opencode/cargo-home CARGO_TARGET_DIR=/tmp/opencode/wf-linux-target
CARGO="$CARGO_HOME/bin/cargo"

# Linux: warframe-tas — только с закрытым /dev/uinput, чтобы ни один тест не отправил клавишу
unshare -rm sh -c 'mount --bind /dev/null /dev/uinput || exit 97; exec "$0" test -p warframe-tas --locked' "$CARGO"
"$CARGO" test --workspace --exclude warframe-tas --locked

# Windows (только типы, не линковка и не поведение)
"$CARGO" check --workspace --all-targets --target x86_64-pc-windows-gnu --locked
```

Ожидание на HEAD: 94 + 294 теста проходят, кросс-проверка без ошибок и предупреждений.

Коммит: обычный conventional commit по файлам задачи, затем отдельный `chore(graphify): sync knowledge graph` (перед ним `graphify update .`). Не добавлять в индекс `AGENTS.md` (там правки владельца) и `.opencode/`.

### 3.3. Живые тесты (`--ignored`)

| Тест | Условие | Что делает |
| :--- | :--- | :--- |
| `wf_mem`: `live_linux_attach` | игра запущена | подключается, печатает базу, SHA, прямоугольник окна |
| `wf_mem`: `live_device_bitmap` | группа `input` | читает состояние клавиш всех устройств |
| `warframe-tas`: `live_kwin_capture_area` | игра запущена | захват 16×16 у угла окна игры |
| `warframe-tas`: `live_kwin_capture_screen_corner` | работает KWin | захват 16×16 экранной области |
| `warframe-tas`: `live_uinput_device_appears` | доступ к `/dev/uinput` | создаёт устройство **без единого события** |

```bash
"$CARGO" test -p wf_mem --lib live_linux_attach --locked -- --ignored --nocapture
"$CARGO" test -p warframe-tas --bin warframe-tas live_kwin_capture_area --locked -- --ignored --nocapture
```

### 3.4. Демон на Linux

```bash
# OCR-воркер берёт python3 из PATH: системный Python на Arch защищён, нужен venv
python3 -m venv /tmp/opencode/ocr-venv
/tmp/opencode/ocr-venv/bin/pip install rapidocr onnxruntime opencv-python-headless Pillow numpy

PATH=/tmp/opencode/ocr-venv/bin:$PATH XDG_DATA_HOME=/tmp/opencode/xdg-smoke \
  WF_TAS_CONFIG=/tmp/opencode/tas-live.toml ./target/release/warframe-tas
```

- `XDG_DATA_HOME` подменяет каталог данных, чтобы не трогать `~/.local/share`; без него реплеи и `runs.jsonl` лягут в настоящий каталог.
- `WF_TAS_CONFIG` — путь к `tas.toml`; иначе демон ищет `config/tas.toml` относительно текущего каталога. В репозитории файла `config/tas.toml` сейчас нет.
- Демон при старте создаёт устройство `warframe-tas virtual input`; после остановки устройств не остаётся.
- Команды: `wf-dev ping | state | world | screenshot | "input key w --hold 300" | "input move 0.5 0.5" | "reload --build --timeout 300"`.
- `/input` работает только при фокусе на игре (унаследованная проверка). Пока игра захватывает указатель, видимый курсор не двигается; абсолютную позицию проверять в открытом меню игры (`Esc`).
- `reload --build` запускает `cargo build --release` тем `cargo`, что в `PATH` демона, и кладёт лог в `target/release/warframe-tas.log`.

**Живой ввод — только с явного согласия владельца.** Это реальные клавиши и мышь в окно под фокусом.

### 3.5. `wf-overlay`

Отдельный воркспейс; `target-dir` берётся из `src-tauri/.cargo/config.toml` — общий `target/` репозитория, release-бинарник — `target/release/wf-overlay`. Для отладочных сборок `CARGO_TARGET_DIR=/tmp/opencode/wf-overlay-target` держит их отдельно от `target/` демона.

```bash
export RUSTUP_HOME=/tmp/opencode/rustup CARGO_HOME=/tmp/opencode/cargo-home
CARGO="$CARGO_HOME/bin/cargo"

cd apps/wf-overlay
pnpm install --frozen-lockfile   # без `pnpm-workspace.yaml` с `allowBuilds: esbuild` выходит с кодом 1 (ERR_PNPM_IGNORED_BUILDS); node_modules ставится, lock не меняется
pnpm build && pnpm test          # dist/ и 11 тестов vitest
cd src-tauri
"$CARGO" fmt -- --check
"$CARGO" build --release --locked
"$CARGO" test --locked
"$CARGO" check --all-targets --target x86_64-pc-windows-gnu --locked
```

`.desktop` — `~/.local/share/applications/dev.warframe-tools.wf-overlay.desktop`. Имя файла без `.desktop` становится app id. Проверять `desktop-file-validate`, после установки обновлять меню `kbuildsycoca6`:

```ini
[Desktop Entry]
Type=Application
Name=WF Overlay
Comment=HUD и панель warframe-tas
Exec=/home/<user>/Games/warframe-tools/target/release/wf-overlay
Icon=/home/<user>/Games/warframe-tools/apps/wf-overlay/src-tauri/icons/32x32.png
Terminal=false
Categories=Utility;
```

- Запуск для владельца — меню KDE («WF Overlay»); для агента — `kioclient exec ~/.local/share/applications/dev.warframe-tools.wf-overlay.desktop` (тот же путь лаунчера, даёт юнит `app-…`). Останов — `pkill -x wf-overlay`.
- Проверка без ввода: `busctl --user call org.kde.kglobalaccel /component/dev_warframe_tools_wf_overlay org.kde.kglobalaccel.Component invokeShortcut s toggle-panel` активирует только действие оверлея (портал → `Activated` → панель). Привязка — `allShortcutInfos` там же; вызовы портала — `journalctl --user -t xdg-desktop-portal-kde`.
- Для автоматической проверки слоя во временном патче раскрывайте и сворачивайте панель по таймеру из `setup`, а регистрацию портала пропустите. Кадры берите `org.kde.KWin.ScreenShot2.CaptureArea` только по прямоугольнику оверлея: захваченное рядом — рабочий стол владельца.
- Живой запуск оверлея показывает окно на рабочем столе владельца.

## 4. Правила, которые нельзя нарушать

- **Правило доступа к игре** (ADR-0029, раздел «Правило доступа к игре»): память — только одиночные `process_vm_readv`; пассивное чтение `/proc/<pid>/{comm,cmdline,maps,stat,status}`; X11 — только запросы без побочных эффектов; захват — только KWin `ScreenShot2`. Запрещены любой `ptrace`, `process_vm_writev`, открытый `/proc/<pid>/mem`, чтение `/proc/<pid>/environ`, `EVIOCGRAB`, XTest, `XGrab*`, `XSelectInput`, `XSendEvent`, `perf`/eBPF на игре. Требование владельца: игра не должна замечать доступ к своей памяти. Новые способы доступа к игре не добавлять.
- **Windows-код меняется только атрибутами `#[cfg(windows)]`.** Исключения — дословный перенос Win32-вызовов в cfg-хелпер с парой под Linux. Windows-машины и CI нет, поведение Windows после порта ни разу не проверялось вживую.
- **Новые зависимости под Linux** — только в `[target.'cfg(target_os = "linux")'.dependencies]`; `Cargo.lock` меняется исключительно добавлениями.
- **Тесты не отправляют ввод.** Любой тест, который дойдёт до глобальной аренды ввода (`global_input_lease()`) и отправит клавишу, внедрит её в машину владельца. Поэтому `warframe-tas` гоняется с закрытым `/dev/uinput`.
- **Крейт `gtk-layer-shell` не добавлять.** Он собран против gtk 0.18 (у Tauri — 0.19); функции `gtk_layer_*` объявлены руками в `wayland.rs` по заголовку 0.10.1. При смене версии библиотеки сверьте заголовок.
- **Оверлей на Wayland запускают через `.desktop`** (меню KDE или `kioclient exec …`). Прямой запуск из шелла не даёт app id, и `Insert` не работает. Диалог подтверждения владельцу не показывать без предупреждения.
- **Graphify первым** (AGENTS.md): до любого сырого поиска — `graphify query | outline | callers`; после правок — `graphify update .`.

## 5. Ошибки, которые поймал только живой запуск

Юнит-тесты всё ниже пропустили. После правок в этих местах — обязательно живая проверка из раздела 3.3.

| Где | Ошибка | Коммит |
| :--- | :--- | :--- |
| `ui/capture.rs` | KWin отвечает словарём `a{sv}`, а не структурой | `b6a783c` (исправлено в нём же) |
| `ui/capture.rs` | `checked_stride` возвращал размер кадра вместо байт на строку | `b6a783c` |
| `runtime/uinput_linux.rs` | `UI_SET_*BIT` принимают значение в аргументе, а не указатель (`EINVAL`) | `35f6e92` |
| `runtime/uinput_linux.rs` | все клавиши до `KEY_MAX` включали биты пера; udev считал устройство планшетом, libinput не передавал ни клавиши, ни мышь | `7d95a67` |
| `wf_mem/sys_input_linux.rs` | `EVIOCGKEY` возвращает число байт (96), а не 0 — горячие клавиши всегда «ничего не нажато» | `ca816ac` |
| `tas/dev_api.rs` | `kill -0` видит зомби: хелпер перезапуска ждал вечно, если родитель демона не делает `wait` | `9d154d3` |
| `wf-overlay/src-tauri/tauri.conf.json` | без PNG в `bundle.icon` `cargo build` на Linux падает в `generate_context!` | `43fabb5` |
| `wf-overlay/src-tauri/src/wayland.rs` | портал отвечает `An app id is required`, если процесс не в `app-*.scope` (шелл агента); видно только в stderr | ограничение запуска, код не менялся |
| `wf-overlay/src-tauri/src/wayland.rs` | `set_focus()` не активирует слой: после раскрытия панели `is_active()` = `false` | не исправлено: фокус кликом |

## 6. Факты об окружении (чтобы не выводить заново)

**Игра.** Нативного Linux-клиента нет. Рабочий запуск — Bottles с GE-Proton 9-4 через Steam Runtime Tools (`pv-adverb`, `srt-bwrap`), XWayland (`PROTON_ENABLE_WAYLAND` не установлен). Префикс `~/.local/share/bottles/bottles/warframe`; образ `drive_c/warframe/Warframe/Downloaded/Public/Warframe.x64.exe`; его SHA-256 совпадает с `EXPECTED_SHA256` в `crates/wf_mem/src/reader.rs`, так что все смещения применимы без изменений. Главный модуль на `0x140000000`. Окно X11 с заголовком `Warframe`, `_NET_WM_PID` равен Linux-PID. `EE.log`: `<префикс>/drive_c/users/steamuser/AppData/Local/Warframe/EE.log`. Версия из Steam (`compatdata/230410`) и Flatpak-Bottles не проверялись.

**Чтение памяти.** `kernel.yama.ptrace_scope = 1`. Процессы внутри контейнера Steam Runtime Tools читаются `process_vm_readv` из любого процесса пользователя; процессы вне его — нет (`EPERM`); при `EPERM` `wf_mem` печатает диагностику. Обычный `wine` без Steam Runtime Tools читаться не будет.

**Особенности Wine, учтённые в коде.** `/proc/<pid>/exe` указывает на `wine64-preloader`; `comm` обрезан до `Warframe.x64.ex`; в `/proc/<pid>/maps` есть кэш шейдеров с `Warframe.x64.exe` в имени — модуль ищется по точному имени файла; размер образа — `SizeOfImage` из файла.

**Хост.** Arch (ядро CachyOS), KDE Plasma 6.8.2, Wayland. Три монитора, scale 1: `HDMI-A-1` 1920×1080 в (0,0); `DP-3` 3440×1440 в (1920,0); `DP-1` 2560×1440 в (5360,0). Развёрнутое окно игры — на `DP-3`, прямоугольник `[1920, 52, 3440, 1388]`. Пользователь состоит в группах `input` и `uinput`. Клавиатура — `event9` (`HID 05ac:024f`), по словам владельца не Apple.

**KWin 6.8.2.** `org.kde.KWin.ScreenShot2` версии 5 вызывается из обычного процесса без desktop-файла и отвечает сырыми кадрами (`format 16` = `RGBX8888`). Время кадра: 16×16 — 0,7–1,7 мс; 400×300 — 1,3–2,3 мс; всё окно 3440×1388 — 79–91 мс (первый вызов 333 мс).

**Ввод.** Устройство `warframe-tas virtual input` видно системе в `/sys/class/input`, игре — нет (Xwayland объединяет ввод в `xwayland-keyboard` и `xwayland-pointer`). Выбор владельца — D3 в ADR-0029.

**Оверлей.** `xdg-desktop-portal` 1.22.1 и `xdg-desktop-portal-kde` 6.8.2; портал GlobalShortcuts версии 2 на шине есть. Пакет `gtk-layer-shell` 0.10.1 установлен 8 декабря; распакованная копия в `/tmp/opencode/gtk-layer-shell` больше не нужна. Юнит запуска из меню — `app-dev.warframe\x2dtools.wf\x2doverlay@<hex>.service`; объект KGlobalAccel — `/component/dev_warframe_tools_wf_overlay`, конфиг — `~/.config/kglobalshortcutsrc`. `apps/wf-overlay/pnpm-workspace.yaml` (`allowBuilds: esbuild`) появился 8 декабря в 14:13 вне этой линии работы и на момент правки не закоммичен. Авто exclusive zone у библиотеки выключена по умолчанию (проверено через GI-типлиб пакета). `@tauri-apps/cli` нет в `devDependencies`, хотя в `package.json` есть скрипт `tauri`. KWin поместил слой на DP-3, где развёрнуто окно игры; явного выбора монитора в коде нет.

**Артефакты в `/tmp/opencode`** (tmpfs 31 ГБ, пропадают после перезагрузки): `wf-linux-target` ~7,9 ГБ, `wf-overlay-target` ~5,6 ГБ, `rustup` ~0,7 ГБ, `ocr-venv` ~0,4 ГБ. При нехватке места удалять каталоги сборки потоков (`wt-*`), не трогая чужие файлы в каталоге.

## 7. Коммиты порта

`9e6603c` Фаза 1 · `e5227a3` правило доступа · `4793776` выбор uinput · `307004b` Фаза 2 · `f969a3e` Фаза 3 · `b6a783c` Фаза 4 · `35f6e92`, `7d95a67`, `ca816ac`, `9d154d3` исправления, найденные живьём · `43fabb5` Фаза 6 (оверлей) · `153bba3` hot-plug клавиатуры. Между ними — `chore(graphify): sync knowledge graph`.

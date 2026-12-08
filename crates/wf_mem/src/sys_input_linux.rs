//! Глобальное состояние клавиш Linux: только чтение `EVIOCGKEY` всех `/dev/input/event*` (ADR 0030).
//! Без `EVIOCGRAB` (он отбирает ввод у композитора), без создания устройств и без отправки ввода.

use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// `(виртуальный код Windows, код evdev)` — клавиатура US. Общие модификаторы (`VK_SHIFT`, `VK_CONTROL`,
/// `VK_MENU`) стоят первыми и повторены для правого кода: `evdev_to_vk` берёт первый подходящий — общий.
static KEYS: &[(u32, u16)] = &[
    // Буквы `A`..`Z` (`VK_A`..`VK_Z`): коды evdev следуют раскладке US.
    (0x41, 30), (0x42, 48), (0x43, 46), (0x44, 32), (0x45, 18), (0x46, 33), (0x47, 34), (0x48, 35), (0x49, 23), (0x4A, 36), (0x4B, 37),
    (0x4C, 38), (0x4D, 50), (0x4E, 49), (0x4F, 24), (0x50, 25), (0x51, 16), (0x52, 19), (0x53, 31), (0x54, 20), (0x55, 22), (0x56, 47),
    (0x57, 17), (0x58, 45), (0x59, 21), (0x5A, 44),
    // Цифры `0`..`9`: `KEY_0` = 11, `KEY_1`..`KEY_9` = 2..10.
    (0x30, 11), (0x31, 2), (0x32, 3), (0x33, 4), (0x34, 5), (0x35, 6), (0x36, 7), (0x37, 8), (0x38, 9), (0x39, 10),
    // Space, Return, Tab, Back, Esc, Capital, Pause.
    (0x20, 57), (0x0D, 28), (0x09, 15), (0x08, 14), (0x1B, 1), (0x14, 58), (0x13, 119),
    // Shift, Control, Menu: общий VK (левый код, правый код), затем левый и правый.
    (0x10, 42), (0x10, 54), (0xA0, 42), (0xA1, 54), (0x11, 29), (0x11, 97), (0xA2, 29), (0xA3, 97), (0x12, 56), (0x12, 100),
    (0xA4, 56), (0xA5, 100),
    // LWin, RWin, Apps.
    (0x5B, 125), (0x5C, 126), (0x5D, 127),
    // F1..F12.
    (0x70, 59), (0x71, 60), (0x72, 61), (0x73, 62), (0x74, 63), (0x75, 64), (0x76, 65), (0x77, 66), (0x78, 67), (0x79, 68), (0x7A, 87), (0x7B, 88),
    // Prior, Next, End, Home, Left, Up, Right, Down, Snapshot, Insert, Delete.
    (0x21, 104), (0x22, 109), (0x23, 107), (0x24, 102), (0x25, 105), (0x26, 103), (0x27, 106), (0x28, 108), (0x2C, 99), (0x2D, 110), (0x2E, 111),
    // NumLock, Scroll, NumPad0..9, Multiply, Add, Separator, Subtract, Decimal, Divide.
    (0x90, 69), (0x91, 70), (0x60, 82), (0x61, 79), (0x62, 80), (0x63, 81), (0x64, 75), (0x65, 76), (0x66, 77), (0x67, 71), (0x68, 72), (0x69, 73),
    (0x6A, 55), (0x6B, 78), (0x6C, 121), (0x6D, 74), (0x6E, 83), (0x6F, 98),
    // OEM: `;` `=` `,` `-` `.` `/` `` ` `` `[` `\` `]` `'`, затем OEM_102 (`<>`).
    (0xBA, 39), (0xBB, 13), (0xBC, 51), (0xBD, 12), (0xBE, 52), (0xBF, 53), (0xC0, 41), (0xDB, 26), (0xDC, 43), (0xDD, 27), (0xDE, 40), (0xE2, 86),
];

/// Все коды evdev виртуального кода Windows: у общего модификатора их два — левый и правый.
fn vk_codes(vk: u32) -> impl Iterator<Item = u16> {
    KEYS.iter().filter(move |k| k.0 == vk).map(|k| k.1)
}

/// Первый код evdev виртуального кода Windows (у общего модификатора — левый); нажатость проверяет `vk_down`.
pub fn vk_to_evdev(vk: u32) -> Option<u16> {
    vk_codes(vk).next()
}

/// Виртуальный код Windows для кода evdev; оба кода модификатора дают общий (`KEY_RIGHTSHIFT` → `VK_SHIFT`).
pub fn evdev_to_vk(code: u16) -> Option<u32> {
    KEYS.iter().find(|k| k.1 == code).map(|k| k.0)
}

/// Наименьший виртуальный код среди нажатых — как скан `0x08..0xFF` через `GetAsyncKeyState` (Shift+A даёт
/// `VK_SHIFT`); коды без соответствия (кнопки мыши) пропускаются.
pub fn lowest_vk(pressed: &[u16]) -> Option<u32> {
    pressed.iter().filter_map(|&c| evdev_to_vk(c)).min()
}

/// `_IOC(_IOC_READ, 'E', 0x18, len)` из `asm-generic/ioctl.h` (x86_64 и aarch64): направление — 2 старших бита,
/// затем 14 бит длины, тип `'E'` и номер `0x18`.
const fn eviocgkey(len: usize) -> u64 {
    (2u64 << 30) | ((len as u64) << 16) | ((b'E' as u64) << 8) | 0x18
}

/// `KEY_MAX / 8 + 1` байт — карта всех клавиш устройства, `bit n` = код `n`.
const BITMAP_LEN: usize = 96;

/// Состояние опроса: список последнего сканирования, открытые устройства, здоровье прошлого опроса (все узлы списка
/// открылись и каждый ответил на `EVIOCGKEY`) и время последнего пересканирования (`None` — ещё не было).
#[derive(Default)]
struct Devices {
    paths: Vec<PathBuf>,
    files: Vec<File>,
    healthy: bool,
    rescanned: Option<Instant>,
}

static DEVICES: OnceLock<Mutex<Devices>> = OnceLock::new();

/// Предупреждение, когда не открылось ни одного устройства: без группы `input` хоткеи молча не работают.
fn warn_if_no_devices(opened: usize) -> Option<String> {
    (opened == 0).then(|| "[wf-bot] hotkeys: нет доступных /dev/input/event* (нужна группа input); F7/F8/End отключены".to_owned())
}

/// Отсортированные `<dir>/event*`; недоступный каталог даёт пустой список.
fn event_paths(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .is_some_and(|n| n.as_encoded_bytes().starts_with(b"event"))
                })
                .collect()
        })
        .unwrap_or_default();
    paths.sort();
    paths
}

/// Узлы `paths`: только чтение, без блокировки, дескриптор закрывается при `exec`; не открывшиеся пропускаются.
fn open_devices(paths: &[PathBuf]) -> Vec<File> {
    paths
        .iter()
        .filter_map(|p| {
            OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
                .open(p)
                .ok()
        })
        .collect()
}

/// Карта нажатых клавиш всех устройств `/dev/input`: список пересматривается не чаще раза в секунду.
fn global_bitmap() -> [u8; BITMAP_LEN] {
    let state = DEVICES.get_or_init(|| Mutex::new(Devices::default()));
    let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
    poll(&mut state, Path::new("/dev/input"), Duration::from_secs(1))
}

/// Опрос устройств: побитовое ИЛИ карт; устройство с ошибкой (например, выдернутое) пропускается. Не чаще раза в
/// `rescan_every` список `dir` перечитывается, и все устройства переоткрываются, если список изменился или прошлый
/// опрос был нездоровым (узел не открылся; выдернутое устройство вернулось под тем же `eventN` — старый дескриптор
/// уже не отвечает).
fn poll(state: &mut Devices, dir: &Path, rescan_every: Duration) -> [u8; BITMAP_LEN] {
    if state.rescanned.is_none_or(|t| t.elapsed() >= rescan_every) {
        let first = state.rescanned.is_none();
        state.rescanned = Some(Instant::now());
        let paths = event_paths(dir);
        if first || !state.healthy || paths != state.paths {
            state.files = open_devices(&paths);
            state.paths = paths;
            // Предупреждение — только на самом первом сканировании, без спама раз в секунду.
            if let Some(warning) = warn_if_no_devices(state.files.len()).filter(|_| first) {
                eprintln!("{warning}");
            }
        }
    }
    let mut all = [0u8; BITMAP_LEN];
    state.healthy = state.files.len() == state.paths.len();
    for dev in &state.files {
        if let Some(one) = device_bitmap(dev) {
            all.iter_mut().zip(one).for_each(|(a, b)| *a |= b);
        } else {
            state.healthy = false;
        }
    }
    all
}

/// Карта клавиш устройства; `None`, если запрос не удался. Найдено живьём: `EVIOCGKEY` возвращает число
/// скопированных байт (96), а не 0, поэтому успех — неотрицательное значение.
fn device_bitmap(dev: &File) -> Option<[u8; BITMAP_LEN]> {
    let mut one = [0u8; BITMAP_LEN];
    // Безопасно: ядро пишет не больше `BITMAP_LEN` байт и только в `one`.
    let read = unsafe { libc::ioctl(dev.as_raw_fd(), eviocgkey(BITMAP_LEN) as libc::Ioctl, one.as_mut_ptr()) };
    (read >= 0).then_some(one)
}

/// Коды установленных битов карты (`bit n` = код `n`), по возрастанию.
fn pressed_codes(bitmap: &[u8]) -> Vec<u16> {
    (0..bitmap.len() * 8).filter(|&n| bitmap[n / 8] >> (n % 8) & 1 != 0).map(|n| n as u16).collect()
}

/// Нажатые сейчас коды evdev всех устройств (`KEY_*` и `BTN_*`), по возрастанию.
pub fn pressed_keys() -> Vec<u16> {
    pressed_codes(&global_bitmap())
}

/// Кнопки мыши для `vk_down`: не входят в `KEYS`, чтобы `lowest_vk` (скан `0x08..0xFF`) их пропускал.
fn mouse_vk_to_evdev(vk: u32) -> Option<u16> {
    match vk {
        0x01 => Some(272), // VK_LBUTTON -> BTN_LEFT
        0x02 => Some(273), // VK_RBUTTON -> BTN_RIGHT
        0x04 => Some(274), // VK_MBUTTON -> BTN_MIDDLE
        _ => None,
    }
}

/// Нажат ли виртуальный код среди перечисленных кодов evdev: любой из его кодов (у общего модификатора — левый
/// или правый) либо код кнопки мыши (`VK_LBUTTON`/`VK_RBUTTON`/`VK_MBUTTON`).
fn vk_in(vk: u32, pressed: &[u16]) -> bool {
    mouse_vk_to_evdev(vk)
        .into_iter()
        .chain(vk_codes(vk))
        .any(|code| pressed.contains(&code))
}

/// Нажат ли виртуальный код Windows: `VK_SHIFT`/`VK_CONTROL`/`VK_MENU` видят обе стороны, `VK_LSHIFT` … — свою.
pub fn vk_down(vk: u32) -> bool {
    vk_in(vk, &pressed_keys())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `EVIOCGKEY` возвращает число байт (96), а не 0; неудача — отрицательное значение (`ENOTTY`).
    #[test]
    fn device_bitmap_rejects_a_file_that_is_not_an_evdev_node() {
        assert!(device_bitmap(&File::open("/dev/null").unwrap()).is_none());
    }

    /// Нужен доступ к `/dev/input` (группа `input`): `cargo test -p wf_mem live_device_bitmap -- --ignored`.
    #[test]
    #[ignore]
    fn live_device_bitmap_reads_evdev_nodes() {
        let devices = open_devices(&event_paths(Path::new("/dev/input")));
        assert!(!devices.is_empty(), "нет доступных /dev/input/event*");
        let ok = devices.iter().filter(|d| device_bitmap(d).is_some()).count();
        println!("evdev nodes: {} opened, {} readable via EVIOCGKEY", devices.len(), ok);
        assert!(ok > 0, "EVIOCGKEY не удался ни на одном устройстве");
    }

    /// `(общий VK, левый VK, правый VK, левый код, правый код)`: общий видит оба кода.
    const MODIFIERS: [(u32, u32, u32, u16, u16); 3] = [(0x10, 0xA0, 0xA1, 42, 54), (0x11, 0xA2, 0xA3, 29, 97), (0x12, 0xA4, 0xA5, 56, 100)];

    #[test]
    fn table_is_well_formed_and_round_trips() {
        let mut vks: Vec<_> = KEYS.iter().map(|k| k.0).collect();
        vks.sort_unstable();
        // Повторяются только общие модификаторы — по одному разу на сторону.
        let repeated: Vec<_> = vks.windows(2).filter(|w| w[0] == w[1]).map(|w| w[0]).collect();
        assert_eq!(repeated, [0x10, 0x11, 0x12]);
        assert!(KEYS.iter().all(|k| k.1 as usize <= 0x2FF), "evdev code above KEY_MAX");
        for vk in (0x30..=0x39).chain(0x41..=0x5A).chain(0x60..=0x6F).chain(0x70..=0x7B).chain([0x13, 0x91]) {
            assert!(vk_to_evdev(vk).is_some(), "VK {vk:#X} is not mapped");
        }
        for &(vk, code) in KEYS {
            assert!(vk_codes(vk).any(|c| c == code));
            // Обратно приходит тот же VK либо общий модификатор, видящий оба кода.
            let expected = MODIFIERS.iter().find(|(_, l, r, ..)| [*l, *r].contains(&vk)).map_or(vk, |(g, ..)| *g);
            assert_eq!(evdev_to_vk(code), Some(expected));
        }
        assert_eq!((vk_to_evdev(0), evdev_to_vk(0)), (None, None));
    }

    #[test]
    fn generic_modifiers_see_both_sides_and_specific_ones_stay_specific() {
        for (generic, left, right, lcode, rcode) in MODIFIERS {
            assert_eq!(vk_codes(generic).collect::<Vec<_>>(), [lcode, rcode]);
            assert_eq!(vk_codes(left).collect::<Vec<_>>(), [lcode]);
            assert_eq!(vk_codes(right).collect::<Vec<_>>(), [rcode]);
            assert!(vk_in(generic, &[lcode]) && vk_in(generic, &[rcode]));
            assert!(vk_in(left, &[lcode]) && !vk_in(left, &[rcode]));
            assert!(vk_in(right, &[rcode]) && !vk_in(right, &[lcode]));
            assert!(!vk_in(generic, &[1, 30]));
            // Оба кода — это общий VK, поэтому скан младшего VK даёт его же для любой стороны.
            assert_eq!((evdev_to_vk(lcode), evdev_to_vk(rcode)), (Some(generic), Some(generic)));
        }
    }

    #[test]
    fn lowest_vk_matches_the_windows_scan() {
        assert_eq!(lowest_vk(&[]), None);
        assert_eq!(lowest_vk(&[272, 273]), None); // кнопки мыши без соответствия
        assert_eq!(lowest_vk(&[37]), Some(0x4B)); // K
        assert_eq!(lowest_vk(&[42, 30]), Some(0x10)); // Shift+A → VK_SHIFT
        assert_eq!(lowest_vk(&[54, 30]), Some(0x10)); // правый Shift+A → VK_SHIFT
        assert_eq!(lowest_vk(&[30, 37]), Some(0x41)); // A+K → VK_A
        assert_eq!(lowest_vk(&[273, 107]), Some(0x23)); // правая кнопка мыши + End
    }

    #[test]
    fn no_device_warning_is_emitted_only_for_zero_devices() {
        assert_eq!(warn_if_no_devices(0).as_deref(), Some("[wf-bot] hotkeys: нет доступных /dev/input/event* (нужна группа input); F7/F8/End отключены"));
        assert_eq!((warn_if_no_devices(1), warn_if_no_devices(25)), (None, None));
    }

    #[test]
    fn mouse_buttons_work_in_vk_in_without_polluting_lowest_vk() {
        assert!(vk_in(0x01, &[272]) && !vk_in(0x01, &[274]));
        assert!(vk_in(0x02, &[273]) && vk_in(0x04, &[274]));
        assert_eq!(lowest_vk(&[272, 273, 274]), None);
    }

    #[test]
    fn daemon_hotkeys_and_ioctl_number_match_kernel_headers() {
        assert_eq!(vk_to_evdev(0x23), Some(107)); // VK_END → KEY_END
        assert_eq!(vk_to_evdev(0x77), Some(66)); // VK_F8 → KEY_F8
        assert_eq!((vk_to_evdev(0x13), vk_to_evdev(0x91), vk_to_evdev(0x6C)), (Some(119), Some(70), Some(121))); // PAUSE, SCROLL, SEPARATOR
        assert_eq!(eviocgkey(BITMAP_LEN), 0x8060_4518); // EVIOCGKEY(96)
    }

    #[test]
    fn pressed_codes_lists_set_bits_ascending() {
        let mut bitmap = [0u8; BITMAP_LEN];
        assert!(pressed_codes(&bitmap).is_empty());
        bitmap[0] = 0b0000_0001; // код 0
        bitmap[8] = 0b0000_0100; // код 66 (KEY_F8)
        bitmap[13] = 0b0000_1000; // код 107 (KEY_END)
        bitmap[95] = 0b1000_0000; // код 767 — последний
        assert_eq!(pressed_codes(&bitmap), vec![0, 66, 107, 767]);
        assert_eq!(pressed_codes(&[0xFF; 3]), (0..24).collect::<Vec<_>>());
    }

    /// Горячее подключение без настоящих устройств (их тест не создаёт): обычные файлы вместо узлов evdev
    /// открываются, но не отвечают на `EVIOCGKEY`. Изменившийся список или нездоровый опрос переоткрывает
    /// устройства; чаще `rescan_every` список не перечитывается.
    #[test]
    fn poll_follows_hotplug_and_reopens_after_an_unhealthy_poll() {
        let dir =
            std::env::temp_dir().join(format!("wf_mem-input-{}-{}", std::process::id(), line!()));
        let mut state = Devices::default();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::File::create(dir.join("event1")).unwrap();
        poll(&mut state, &dir, Duration::ZERO);
        assert_eq!((state.paths.len(), state.files.len()), (1, 1));
        std::fs::File::create(dir.join("event2")).unwrap(); // подключили
        poll(&mut state, &dir, Duration::ZERO);
        assert_eq!(state.files.len(), 2);
        std::fs::remove_file(dir.join("event1")).unwrap(); // отключили
        poll(&mut state, &dir, Duration::ZERO);
        assert_eq!(state.files.len(), 1);
        // Прошлый опрос нездоровый: следующий переоткрывает устройства даже при том же списке.
        assert!(!state.healthy);
        let old = state.files.pop().unwrap(); // держит старый дескриптор открытым: новый получит другой номер
        poll(&mut state, &dir, Duration::ZERO);
        assert_eq!(state.files.len(), 1);
        assert_ne!(state.files[0].as_raw_fd(), old.as_raw_fd());
        // Реже `rescan_every` список не перечитывается: `event3` остаётся незамеченным.
        let mut throttled = Devices::default();
        poll(&mut throttled, &dir, Duration::from_secs(3600));
        std::fs::File::create(dir.join("event3")).unwrap();
        poll(&mut throttled, &dir, Duration::from_secs(3600));
        assert_eq!(throttled.files.len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Открывает настоящие `/dev/input/event*` (только чтение): запускать вручную; состояние клавиш хоста не проверяется.
    #[test]
    #[ignore]
    fn polling_real_devices_does_not_panic() {
        let _ = pressed_keys();
    }
}

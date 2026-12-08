//! Linux input backend on `/dev/uinput` (ADR-0029, D3): one combined keyboard + mouse virtual
//! device, ydotool-style, through raw `libc` — no wrapper crate.

use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;

use super::input_lease::InputBackend;

const UINPUT_PATH: &str = "/dev/uinput";
const DEVICE_NAME: &str = "warframe-tas virtual input";

// `libc` ships only the `EV_*`/`KEY_*` bounds and `INPUT_PROP_*`; the rest is from
// `<linux/input-event-codes.h>`.
const EV_SYN: u16 = 0x00;
const EV_KEY: u16 = 0x01;
const EV_REL: u16 = 0x02;
const EV_ABS: u16 = 0x03;
const SYN_REPORT: u16 = 0x00;
const REL_X: u16 = 0x00;
const REL_Y: u16 = 0x01;
const REL_HWHEEL: u16 = 0x06;
const REL_WHEEL: u16 = 0x08;
const REL_WHEEL_HI_RES: u16 = 0x0b;
const REL_HWHEEL_HI_RES: u16 = 0x0c;
const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const BTN_LEFT: u16 = 0x110;
const BTN_RIGHT: u16 = 0x111;
/// Last button before the tablet/touch tool bits (`BTN_TOOL_PEN` is `0x140`).
const BTN_BACK: u16 = 0x116;

// `<linux/uinput.h>`: `_IOC(dir, 'U', nr, size)`.
// shortcut: generic `_IOC` bit layout (x86, arm, riscv); add per-arch shifts before running on
// powerpc, sparc or mips.
const fn ioc(dir: u64, nr: u64, size: usize) -> libc::c_ulong {
    ((dir << 30) | ((size as u64) << 16) | ((b'U' as u64) << 8) | nr) as libc::c_ulong
}
const UI_DEV_CREATE: libc::c_ulong = ioc(0, 1, 0);
const UI_DEV_DESTROY: libc::c_ulong = ioc(0, 2, 0);
const UI_DEV_SETUP: libc::c_ulong = ioc(1, 3, std::mem::size_of::<libc::uinput_setup>());
/// Abs range of one axis. The kernel has no `UI_SET_ABSINFO`; this is its real name.
const UI_ABS_SETUP: libc::c_ulong = ioc(1, 4, std::mem::size_of::<libc::uinput_abs_setup>());
const UI_SET_EVBIT: libc::c_ulong = ioc(1, 100, std::mem::size_of::<libc::c_int>());
const UI_SET_KEYBIT: libc::c_ulong = ioc(1, 101, std::mem::size_of::<libc::c_int>());
const UI_SET_RELBIT: libc::c_ulong = ioc(1, 102, std::mem::size_of::<libc::c_int>());
const UI_SET_ABSBIT: libc::c_ulong = ioc(1, 103, std::mem::size_of::<libc::c_int>());
const UI_SET_PROPBIT: libc::c_ulong = ioc(1, 110, std::mem::size_of::<libc::c_int>());

/// One evdev event: `(type, code, value)`.
type Ev = (u16, u16, i32);

/// Ends every logical action, so each one reaches the compositor as a single frame.
const SYN: Ev = (EV_SYN, SYN_REPORT, 0);

/// AT Set-1 scan code → evdev key code. Extended (E0-prefixed) keys are `0xE000 | make`, e.g.
/// `0xE048` is Up; `key_to_scancode` does not emit them yet.
///
/// `None` for codes without a key: the 84-key-only numpad block `0x54..=0x56` and the rest.
pub fn scan_to_evdev(scan: u16) -> Option<u16> {
    Some(match scan {
        // evdev copies the AT Set 1 make code as is, Esc (1) through F12 (88) …
        0x01..=0x36 | 0x38..=0x53 | 0x57 | 0x58 => scan,
        // … except PrintScreen: its make code 0x37 is 55 there, which evdev gives to the keypad `*`
        // of 84-key keyboards.
        0x37 => 99,
        0xE01C => 96,  // keypad Enter
        0xE01D => 97,  // right Ctrl
        0xE035 => 98,  // keypad Divide
        0xE038 => 100, // right Alt
        0xE047 => 102, // Home
        0xE048 => 103, // Up
        0xE049 => 104, // PgUp
        0xE04B => 105, // Left
        0xE04D => 106, // Right
        0xE04F => 107, // End
        0xE050 => 108, // Down
        0xE051 => 109, // PgDn
        0xE052 => 110, // Insert
        0xE053 => 111, // Delete
        0xE05B => 125, // left Win
        0xE05C => 126, // right Win
        _ => return None,
    })
}

/// Letter rows of a US keyboard as `(letters in key order, evdev code of the first key)`: evdev
/// groups codes by row, not alphabetically.
const LETTER_ROWS: [(&str, u16); 3] = [("qwertyuiop", 16), ("asdfghjkl", 30), ("zxcvbnm", 44)];

fn letter_key(c: char) -> Option<u16> {
    LETTER_ROWS
        .iter()
        .find_map(|&(row, first)| row.find(c).map(|i| first + i as u16))
}

/// US-layout `(evdev key, shift)` that types `ch`: printable ASCII plus `\n` and `\t`.
fn char_key(ch: u16) -> Option<(u16, bool)> {
    // `from_u32` rejects lone surrogates; everything above ASCII falls through to `None`.
    let c = char::from_u32(ch as u32)?;
    Some(match c {
        '\n' => (28, false), // KEY_ENTER
        '\t' => (15, false), // KEY_TAB
        ' ' => (57, false),  // KEY_SPACE
        'a'..='z' => (letter_key(c)?, false),
        'A'..='Z' => (letter_key(c.to_ascii_lowercase())?, true),
        '0' => (11, false), // KEY_0 comes after KEY_9
        '1'..='9' => (2 + c as u16 - '1' as u16, false), // KEY_1..KEY_9
        '`' => (41, false), // KEY_GRAVE
        '~' => (41, true),
        '-' => (12, false), // KEY_MINUS
        '_' => (12, true),
        '=' => (13, false), // KEY_EQUAL
        '+' => (13, true),
        '[' => (26, false), // KEY_LEFTBRACE
        '{' => (26, true),
        ']' => (27, false), // KEY_RIGHTBRACE
        '}' => (27, true),
        '\\' => (43, false), // KEY_BACKSLASH
        '|' => (43, true),
        ';' => (39, false), // KEY_SEMICOLON
        ':' => (39, true),
        '\'' => (40, false), // KEY_APOSTROPHE
        '"' => (40, true),
        ',' => (51, false), // KEY_COMMA
        '<' => (51, true),
        '.' => (52, false), // KEY_DOT
        '>' => (52, true),
        '/' => (53, false), // KEY_SLASH
        '?' => (53, true),
        '!' => (2, true), // shifted digit row, KEY_1..KEY_9
        '@' => (3, true),
        '#' => (4, true),
        '$' => (5, true),
        '%' => (6, true),
        '^' => (7, true),
        '&' => (8, true),
        '*' => (9, true),
        '(' => (10, true),
        ')' => (11, true),
        _ => return None,
    })
}

/// Pixel coordinate → the device's absolute `0..=32767` range, rounded to nearest and clamped.
pub fn to_abs(v: i32, extent: u32) -> i32 {
    // A degenerate extent would divide by zero; one pixel wide means any x lands on it.
    let last = (extent as i64 - 1).max(1) as f64;
    (v as f64 * 32767.0 / last).round().clamp(0.0, 32767.0) as i32
}

/// Events of one key press or release; `None` when `scan` has no evdev key.
fn key_events(scan: u16, down: bool) -> Option<[Ev; 2]> {
    Some([(EV_KEY, scan_to_evdev(scan)?, down as i32), SYN])
}

fn mouse_move_events(dx: i32, dy: i32) -> [Ev; 3] {
    [(EV_REL, REL_X, dx), (EV_REL, REL_Y, dy), SYN]
}

fn mouse_btn_events(left: bool, down: bool) -> [Ev; 2] {
    [(EV_KEY, if left { BTN_LEFT } else { BTN_RIGHT }, down as i32), SYN]
}

/// `ax`/`ay` are already in the device's `0..=32767` range (see `to_abs`).
fn cursor_events(ax: i32, ay: i32) -> [Ev; 3] {
    [(EV_ABS, ABS_X, ax), (EV_ABS, ABS_Y, ay), SYN]
}

/// Types `ch` on the US layout in a single frame; `None` when there is no key for it.
fn char_events(ch: u16) -> Option<Vec<Ev>> {
    let (key, shift) = char_key(ch)?;
    let mut ev = Vec::with_capacity(5);
    if shift {
        ev.push((EV_KEY, 42, 1)); // KEY_LEFTSHIFT
    }
    ev.push((EV_KEY, key, 1));
    ev.push((EV_KEY, key, 0));
    if shift {
        ev.push((EV_KEY, 42, 0));
    }
    ev.push(SYN);
    Some(ev)
}

/// One uinput ioctl over a struct; `what` names the failing request, since a bare `os error 22` says nothing.
fn ioctl<T>(fd: RawFd, req: libc::c_ulong, arg: &T, what: &str) -> Result<(), String> {
    if unsafe { libc::ioctl(fd, req, arg as *const T) } < 0 {
        return Err(format!("{what}: {}", std::io::Error::last_os_error()));
    }
    Ok(())
}

/// The `UI_SET_*BIT` requests are encoded with `_IOW`, but the kernel reads the bit number from the
/// ioctl argument itself: a pointer there is out of range and comes back as `EINVAL`.
fn ioctl_value(fd: RawFd, req: libc::c_ulong, arg: libc::c_int, what: &str) -> Result<(), String> {
    if unsafe { libc::ioctl(fd, req, arg as libc::c_ulong) } < 0 {
        return Err(format!("{what}: {}", std::io::Error::last_os_error()));
    }
    Ok(())
}

/// The virtual device. Dropping it runs `UI_DEV_DESTROY` and closes the fd.
struct UinputDevice(File);

impl UinputDevice {
    fn create() -> Result<Self, String> {
        let file = OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(UINPUT_PATH)
            .map_err(|e| format!("open {UINPUT_PATH}: {e}"))?;
        let fd = file.as_raw_fd();
        for ev in [EV_SYN, EV_KEY, EV_REL, EV_ABS] {
            ioctl_value(fd, UI_SET_EVBIT, ev as libc::c_int, "UI_SET_EVBIT")?;
        }
        // Keys and mouse buttons up to `BTN_BACK`. Declaring the whole `KEY_MAX` range also sets the
        // `BTN_TOOL_*` / `BTN_TOUCH` / `BTN_STYLUS` bits, and with absolute axes udev then labels the
        // device a tablet: libinput delivers neither its keys nor its pointer (found live).
        for key in 1..=BTN_BACK {
            ioctl_value(fd, UI_SET_KEYBIT, key as libc::c_int, "UI_SET_KEYBIT")?;
        }
        for rel in [
            REL_X,
            REL_Y,
            REL_WHEEL,
            REL_HWHEEL,
            REL_WHEEL_HI_RES,
            REL_HWHEEL_HI_RES,
        ] {
            ioctl_value(fd, UI_SET_RELBIT, rel as libc::c_int, "UI_SET_RELBIT")?;
        }
        for axis in [ABS_X, ABS_Y] {
            ioctl_value(fd, UI_SET_ABSBIT, axis as libc::c_int, "UI_SET_ABSBIT")?;
            ioctl(
                fd,
                UI_ABS_SETUP,
                &libc::uinput_abs_setup {
                    code: axis,
                    absinfo: libc::input_absinfo {
                        value: 0,
                        minimum: 0,
                        maximum: 32767,
                        fuzz: 0,
                        flat: 0,
                        resolution: 0,
                    },
                },
                "UI_ABS_SETUP",
            )?;
        }
        ioctl_value(fd, UI_SET_PROPBIT, libc::INPUT_PROP_POINTER as libc::c_int, "UI_SET_PROPBIT")?;
        let mut setup = libc::uinput_setup {
            id: libc::input_id {
                bustype: 0x03, // BUS_USB
                vendor: 0x1,
                product: 0x1,
                version: 1,
            },
            name: [0; libc::UINPUT_MAX_NAME_SIZE],
            ff_effects_max: 0,
        };
        // The rest of `name` stays zero, which is the terminator.
        for (dst, src) in setup.name.iter_mut().zip(DEVICE_NAME.bytes()) {
            *dst = src as libc::c_char;
        }
        ioctl(fd, UI_DEV_SETUP, &setup, "UI_DEV_SETUP")?;
        ioctl(fd, UI_DEV_CREATE, &(), "UI_DEV_CREATE")?;
        Ok(Self(file))
    }

    /// Writes `events` in one `write()`.
    fn emit(&mut self, events: &[Ev]) -> std::io::Result<()> {
        let raw: Vec<libc::input_event> = events
            .iter()
            .map(|&(type_, code, value)| libc::input_event {
                time: libc::timeval { tv_sec: 0, tv_usec: 0 },
                type_,
                code,
                value,
            })
            .collect();
        // SAFETY: `input_event` is `repr(C)` plain integers and `raw` outlives the call.
        let bytes = unsafe {
            std::slice::from_raw_parts(
                raw.as_ptr().cast::<u8>(),
                std::mem::size_of_val(raw.as_slice()),
            )
        };
        self.0.write_all(bytes)
    }
}

impl Drop for UinputDevice {
    fn drop(&mut self) {
        // Closing the fd also destroys the device, so a failed destroy needs no handling.
        let _ = ioctl(self.0.as_raw_fd(), UI_DEV_DESTROY, &(), "UI_DEV_DESTROY");
    }
}

/// `InputBackend` through a `/dev/uinput` virtual device. The device is created on first use; when
/// that fails the cause is logged once and every method becomes a no-op.
#[derive(Default)]
pub struct UinputInputBackend {
    device: Option<UinputDevice>,
    /// Creation was attempted and failed: never retried, never logged again.
    create_failed: bool,
    /// Topics already reported to stderr, so a hot path cannot flood the log.
    warned: Vec<&'static str>,
}

impl UinputInputBackend {
    /// Creates the device now; `true` when it exists. Called once at daemon start because events
    /// written before the compositor has opened a new uinput device are dropped.
    pub fn ensure_device(&mut self) -> bool {
        self.device().is_some()
    }

    fn device(&mut self) -> Option<&mut UinputDevice> {
        if self.device.is_none() && !self.create_failed {
            match UinputDevice::create() {
                Ok(device) => self.device = Some(device),
                Err(cause) => {
                    self.create_failed = true;
                    eprintln!("[warframe-tas] uinput: {cause}; input is a no-op");
                }
            }
        }
        self.device.as_mut()
    }

    /// Writes one logical action (its events end in `SYN_REPORT`).
    fn send(&mut self, events: &[Ev]) {
        let result = match self.device() {
            Some(device) => device.emit(events),
            None => return,
        };
        if let Err(e) = result {
            self.warn_once("write", format_args!("event write failed: {e}"));
        }
    }

    fn warn_once(&mut self, topic: &'static str, msg: fmt::Arguments<'_>) {
        if !self.warned.contains(&topic) {
            self.warned.push(topic);
            eprintln!("[warframe-tas] uinput: {msg}");
        }
    }
}

impl InputBackend for UinputInputBackend {
    fn send_key(&mut self, scan: u16, down: bool) {
        match key_events(scan, down) {
            Some(events) => self.send(&events),
            None => self.warn_once(
                "key",
                format_args!("scan code 0x{scan:02X} has no evdev key, press skipped"),
            ),
        }
    }

    fn send_mouse_move_rel(&mut self, dx: i32, dy: i32) {
        self.send(&mouse_move_events(dx, dy));
    }

    fn send_mouse_btn(&mut self, left: bool, down: bool) {
        self.send(&mouse_btn_events(left, down));
    }

    fn set_cursor_pos(&mut self, x: i32, y: i32) {
        let Some((width, height)) = wf_mem::desktop_size() else {
            self.warn_once("desktop-size", format_args!("desktop size unknown, cursor not moved"));
            return;
        };
        self.send(&cursor_events(to_abs(x, width), to_abs(y, height)));
    }

    fn send_unicode_char(&mut self, ch: u16) {
        match char_events(ch) {
            Some(events) => self.send(&events),
            None => self.warn_once(
                "char",
                format_args!("U+{ch:04X} has no key on the US layout, character skipped"),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::runtime::input_lease::key_to_scancode;
    use super::*;
    use std::collections::HashSet;

    /// Every name `key_to_scancode` knows, aliases included.
    const KEY_NAMES: &[&str] = &[
        "esc", "escape", "1", "2", "3", "4", "5", "tab", "q", "w", "e", "r", "t", "y", "enter",
        "return", "ctrl", "lctrl", "a", "s", "d", "f", "g", "shift", "lshift", "z", "x", "c", "v",
        "space", "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8",
    ];

    #[test]
    fn scan_to_evdev_covers_every_known_key_with_a_distinct_code() {
        let scans: HashSet<u16> = KEY_NAMES
            .iter()
            .map(|name| key_to_scancode(name).expect("name is known"))
            .collect();
        let codes: HashSet<u16> = scans
            .iter()
            .map(|&scan| scan_to_evdev(scan).expect("known key has an evdev code"))
            .collect();
        assert_eq!(codes.len(), scans.len(), "two scan codes share one evdev key");

        // The whole AT base block is injective too, so keys added to `key_to_scancode` later map.
        let block: Vec<u16> = (0x01..=0x58)
            .filter(|scan| !(0x54..=0x56).contains(scan))
            .map(|scan| scan_to_evdev(scan).expect("base block code"))
            .collect();
        let unique: HashSet<u16> = block.iter().copied().collect();
        assert_eq!(unique.len(), block.len(), "base block shares an evdev key");
    }

    #[test]
    fn scan_to_evdev_exact_values() {
        let code = |name: &str| scan_to_evdev(key_to_scancode(name).expect("name is known"));
        assert_eq!(code("w"), Some(17)); // KEY_W
        assert_eq!(code("esc"), Some(1)); // KEY_ESC
        assert_eq!(code("enter"), Some(28)); // KEY_ENTER
        assert_eq!(code("f1"), Some(59)); // KEY_F1
        assert_eq!(code("f8"), Some(66)); // KEY_F8
        assert_eq!(scan_to_evdev(0x37), Some(99)); // KEY_SYSRQ (PrintScreen)
        assert_eq!(scan_to_evdev(0x47), Some(71)); // KEY_KP7
        assert_eq!(scan_to_evdev(0x53), Some(83)); // KEY_KPDOT
        assert_eq!(scan_to_evdev(0x57), Some(87)); // KEY_F11
        assert_eq!(scan_to_evdev(0x58), Some(88)); // KEY_F12
        assert_eq!(scan_to_evdev(0xE048), Some(103)); // E0 48 = Up
        assert_eq!(scan_to_evdev(0xE050), Some(108)); // E0 50 = Down
        assert_eq!(scan_to_evdev(0xE04B), Some(105)); // E0 4B = Left
        assert_eq!(scan_to_evdev(0xE04D), Some(106)); // E0 4D = Right
        assert_eq!(scan_to_evdev(0xE047), Some(102)); // Home
        assert_eq!(scan_to_evdev(0xE04F), Some(107)); // End
        assert_eq!(scan_to_evdev(0xE049), Some(104)); // PgUp
        assert_eq!(scan_to_evdev(0xE051), Some(109)); // PgDn
        assert_eq!(scan_to_evdev(0xE052), Some(110)); // Insert
        assert_eq!(scan_to_evdev(0xE053), Some(111)); // Delete
        assert_eq!(scan_to_evdev(0xE01D), Some(97)); // right Ctrl
        assert_eq!(scan_to_evdev(0xE038), Some(100)); // right Alt
        assert_eq!(scan_to_evdev(0xE035), Some(98)); // keypad Divide
        assert_eq!(scan_to_evdev(0xE01C), Some(96)); // keypad Enter
        assert_eq!(scan_to_evdev(0xE05B), Some(125)); // left Win
        assert_eq!(scan_to_evdev(0xE05C), Some(126)); // right Win
        assert_eq!(scan_to_evdev(0), None);
        assert_eq!(scan_to_evdev(0x54), None);
        assert_eq!(scan_to_evdev(0x59), None);
        assert_eq!(scan_to_evdev(0x100), None);
    }

    #[test]
    fn to_abs_rounds_and_clamps() {
        assert_eq!(to_abs(0, 1920), 0);
        assert_eq!(to_abs(1919, 1920), 32767);
        assert_eq!(to_abs(960, 1920), 16392);
        assert_eq!(to_abs(16384, 32769), 16384); // 16383.5 rounds away from zero
        // Degenerate extents do not divide by zero.
        assert_eq!(to_abs(0, 1), 0);
        assert_eq!(to_abs(1, 1), 32767);
        assert_eq!(to_abs(0, 0), 0);
        assert_eq!(to_abs(5, 0), 32767);
        // Out-of-range input clamps instead of wrapping.
        assert_eq!(to_abs(-1, 1920), 0);
        assert_eq!(to_abs(1920, 1920), 32767);
        assert_eq!(to_abs(i32::MIN, 1920), 0);
        assert_eq!(to_abs(i32::MAX, 1920), 32767);
    }

    #[test]
    fn every_printable_ascii_char_types_on_the_us_layout() {
        let keys: Vec<(u16, bool)> = (0x20..=0x7E)
            .map(|ch| char_key(ch).expect("printable ASCII has a key"))
            .collect();
        let unique: HashSet<(u16, bool)> = keys.iter().copied().collect();
        assert_eq!(unique.len(), 95, "two characters share a (key, shift) pair");
        assert_eq!(
            LETTER_ROWS.iter().map(|&(row, _)| row.len()).collect::<Vec<_>>(),
            [10, 9, 7]
        );
        for (ch, key) in [
            ('q', 16), ('w', 17), ('p', 25), ('a', 30), ('l', 38), ('z', 44), ('m', 50),
        ] {
            assert_eq!(char_key(ch as u16), Some((key, false)));
            assert_eq!(char_key(ch.to_ascii_uppercase() as u16), Some((key, true)));
        }
        assert_eq!(char_key(b'1' as u16), Some((2, false)));
        assert_eq!(char_key(b'!' as u16), Some((2, true)));
        assert_eq!(char_key(b' ' as u16), Some((57, false)));
        assert_eq!(char_key(b'\n' as u16), Some((28, false)));
        assert_eq!(char_key(b'\t' as u16), Some((15, false)));
        for ch in [0u16, 0x0D, 0x1B, 0x7F, 0x0416, 0xD800] {
            assert_eq!(char_key(ch), None, "U+{ch:04X} must not map");
        }
    }

    #[test]
    fn event_sequences_end_with_one_syn_report() {
        assert_eq!(key_events(0x11, true), Some([(EV_KEY, 17, 1), SYN]));
        assert_eq!(key_events(0x11, false), Some([(EV_KEY, 17, 0), SYN]));
        assert_eq!(key_events(0x100, true), None);
        assert_eq!(
            mouse_move_events(5, -3),
            [(EV_REL, REL_X, 5), (EV_REL, REL_Y, -3), SYN]
        );
        assert_eq!(mouse_btn_events(true, true), [(EV_KEY, BTN_LEFT, 1), SYN]);
        assert_eq!(mouse_btn_events(false, true), [(EV_KEY, BTN_RIGHT, 1), SYN]);
        assert_eq!(cursor_events(100, 200), [(EV_ABS, ABS_X, 100), (EV_ABS, ABS_Y, 200), SYN]);
        assert_eq!(
            char_events(b'A' as u16),
            Some(vec![(EV_KEY, 42, 1), (EV_KEY, 30, 1), (EV_KEY, 30, 0), (EV_KEY, 42, 0), SYN])
        );
        assert_eq!(char_events(b'a' as u16), Some(vec![(EV_KEY, 30, 1), (EV_KEY, 30, 0), SYN]));
        assert_eq!(char_events(0x0416), None);
    }

    /// Ground truth for `ioc` bit layout and struct sizes, from `<linux/uinput.h>` on x86_64.
    #[test]
    fn ioctl_numbers_match_linux_uinput_h() {
        assert_eq!(UI_DEV_CREATE, 0x5501);
        assert_eq!(UI_DEV_DESTROY, 0x5502);
        assert_eq!(UI_DEV_SETUP, 0x405c_5503);
        assert_eq!(UI_ABS_SETUP, 0x401c_5504);
        assert_eq!(UI_SET_EVBIT, 0x4004_5564);
        assert_eq!(UI_SET_KEYBIT, 0x4004_5565);
        assert_eq!(UI_SET_RELBIT, 0x4004_5566);
        assert_eq!(UI_SET_ABSBIT, 0x4004_5567);
        assert_eq!(UI_SET_PROPBIT, 0x4004_556e);
    }

    /// Creates the real device and sends nothing. Explicit run on an idle desktop only:
    /// `cargo test -p warframe-tas -- --ignored live_uinput_device_appears`.
    #[test]
    #[ignore]
    fn live_uinput_device_appears() {
        const PROC: &str = "/proc/bus/input/devices";
        let entry = format!("N: Name=\"{DEVICE_NAME}\"");
        let listed = || std::fs::read_to_string(PROC).is_ok_and(|s| s.contains(&entry));
        assert!(!listed(), "a \"{DEVICE_NAME}\" device already exists (daemon running?)");

        let device = UinputDevice::create().expect("create the virtual device");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while !listed() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(listed(), "{PROC} never listed \"{DEVICE_NAME}\"");

        drop(device);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while listed() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!listed(), "{PROC} still lists \"{DEVICE_NAME}\" after drop");
    }
}

//! Monopolistic hardware input lease (`InputLeaseManager`) with strict priority hierarchy,
//! guaranteed `release_all` on owner switch, and hard TTL timeout (ADR-0022).

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub use wf_proto::workers::InputLeaseOwner;

/// Hardware input backend seam so `InputLeaseManager` is deterministically unit-testable
/// without emitting real Win32 `SendInput` events.
pub trait InputBackend: Send {
    fn send_key(&mut self, scan: u16, down: bool);
    fn send_mouse_move_rel(&mut self, dx: i32, dy: i32);
    fn send_mouse_btn(&mut self, left: bool, down: bool);
    fn send_middle_btn(&mut self, _down: bool) {}
    fn set_cursor_pos(&mut self, x: i32, y: i32);
    fn send_unicode_char(&mut self, ch: u16);
}

#[cfg(windows)]
#[derive(Default)]
pub struct Win32InputBackend;

#[cfg(windows)]
#[repr(C)]
#[derive(Clone, Copy)]
struct MouseIn {
    dx: i32,
    dy: i32,
    data: u32,
    flags: u32,
    time: u32,
    _pad: u32,
    extra: usize,
}

#[cfg(windows)]
#[repr(C)]
#[derive(Clone, Copy)]
struct KeyIn {
    vk: u16,
    scan: u16,
    flags: u32,
    time: u32,
    _pad: u32,
    extra: usize,
    _tail: u64,
}

#[cfg(windows)]
#[repr(C)]
union RawInData {
    mouse: MouseIn,
    kb: KeyIn,
}

#[cfg(windows)]
#[repr(C)]
struct RawIn {
    kind: u32,
    _pad: u32,
    data: RawInData,
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn SendInput(n: u32, inputs: *const RawIn, size: i32) -> u32;
    fn SetCursorPos(x: i32, y: i32) -> i32;
    fn GetSystemMetrics(n_index: i32) -> i32;
}

/// Maps screen pixel `(x, y)` onto Win32 `MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK`
/// normalized `[0..=65535]` coordinates for the virtual desktop `(vx, vy, vw, vh)`.
#[cfg(any(windows, test))]
#[inline]
fn screen_to_abs_virtual(x: i32, y: i32, vx: i32, vy: i32, vw: i32, vh: i32) -> Option<(i32, i32)> {
    if vw <= 1 || vh <= 1 {
        return None;
    }
    let dw = (vw - 1) as i64;
    let dh = (vh - 1) as i64;
    let ax = (((x - vx) as i64 * 65535 + dw / 2) / dw).clamp(0, 65535) as i32;
    let ay = (((y - vy) as i64 * 65535 + dh / 2) / dh).clamp(0, 65535) as i32;
    Some((ax, ay))
}

#[cfg(windows)]
impl InputBackend for Win32InputBackend {
    fn send_key(&mut self, scan: u16, down: bool) {
        let inp = RawIn {
            kind: 1,
            _pad: 0,
            data: RawInData {
                kb: KeyIn {
                    vk: 0,
                    scan,
                    flags: 0x0008 | if down { 0 } else { 0x0002 },
                    time: 0,
                    _pad: 0,
                    extra: 0,
                    _tail: 0,
                },
            },
        };
        unsafe {
            SendInput(1, &inp, std::mem::size_of::<RawIn>() as i32);
        }
    }

    fn send_mouse_move_rel(&mut self, dx: i32, dy: i32) {
        let inp = RawIn {
            kind: 0,
            _pad: 0,
            data: RawInData {
                mouse: MouseIn {
                    dx,
                    dy,
                    data: 0,
                    flags: 0x0001,
                    time: 0,
                    _pad: 0,
                    extra: 0,
                },
            },
        };
        unsafe {
            SendInput(1, &inp, std::mem::size_of::<RawIn>() as i32);
        }
    }

    fn send_mouse_btn(&mut self, left: bool, down: bool) {
        let flags = match (left, down) {
            (true, true) => 0x0002,
            (true, false) => 0x0004,
            (false, true) => 0x0008,
            (false, false) => 0x0010,
        };
        let inp = RawIn {
            kind: 0,
            _pad: 0,
            data: RawInData {
                mouse: MouseIn {
                    dx: 0,
                    dy: 0,
                    data: 0,
                    flags,
                    time: 0,
                    _pad: 0,
                    extra: 0,
                },
            },
        };
        unsafe {
            SendInput(1, &inp, std::mem::size_of::<RawIn>() as i32);
        }
    }

    fn send_middle_btn(&mut self, down: bool) {
        let flags = if down { 0x0020 } else { 0x0040 };
        let inp = RawIn {
            kind: 0,
            _pad: 0,
            data: RawInData {
                mouse: MouseIn {
                    dx: 0,
                    dy: 0,
                    data: 0,
                    flags,
                    time: 0,
                    _pad: 0,
                    extra: 0,
                },
            },
        };
        unsafe {
            SendInput(1, &inp, std::mem::size_of::<RawIn>() as i32);
        }
    }

    fn set_cursor_pos(&mut self, x: i32, y: i32) {
        unsafe {
            // Emit a genuine hardware SendInput absolute move so games/Scaleform update
            // both Win32 cursor position and RawInput drag state (SetCursorPos alone does not).
            let vx = GetSystemMetrics(76); // SM_XVIRTUALSCREEN
            let vy = GetSystemMetrics(77); // SM_YVIRTUALSCREEN
            let vw = GetSystemMetrics(78); // SM_CXVIRTUALSCREEN
            let vh = GetSystemMetrics(79); // SM_CYVIRTUALSCREEN
            if let Some((dx, dy)) = screen_to_abs_virtual(x, y, vx, vy, vw, vh) {
                let inp = RawIn {
                    kind: 0,
                    _pad: 0,
                    data: RawInData {
                        mouse: MouseIn {
                            dx,
                            dy,
                            data: 0,
                            flags: 0x0001 | 0x4000 | 0x8000, // MOVE | VIRTUALDESK | ABSOLUTE
                            time: 0,
                            _pad: 0,
                            extra: 0,
                        },
                    },
                };
                SendInput(1, &inp, std::mem::size_of::<RawIn>() as i32);
            } else {
                SetCursorPos(x, y);
            }
        }
    }

    fn send_unicode_char(&mut self, ch: u16) {
        for flags in [0x0004u32, 0x0004 | 0x0002] {
            let inp = RawIn {
                kind: 1,
                _pad: 0,
                data: RawInData {
                    kb: KeyIn {
                        vk: 0,
                        scan: ch,
                        flags,
                        time: 0,
                        _pad: 0,
                        extra: 0,
                        _tail: 0,
                    },
                },
            };
            unsafe {
                SendInput(1, &inp, std::mem::size_of::<RawIn>() as i32);
            }
        }
    }
}

/// Backend behind the global lease: Win32 `SendInput` on Windows, a `/dev/uinput` virtual device
/// on Linux.
#[cfg(windows)]
pub type PlatformInputBackend = Win32InputBackend;
#[cfg(target_os = "linux")]
pub type PlatformInputBackend = UinputInputBackend;
#[cfg(not(any(windows, target_os = "linux")))]
compile_error!("wf-bot supports Windows and Linux only");

#[cfg(target_os = "linux")]
pub use super::uinput_linux::UinputInputBackend;

/// Converts a key name to its AT Set 1 hardware scan code.
pub fn key_to_scancode(k: &str) -> Option<u16> {
    Some(match k.to_ascii_lowercase().as_str() {
        "esc" | "escape" => 0x01,
        "1" => 0x02,
        "2" => 0x03,
        "3" => 0x04,
        "4" => 0x05,
        "5" => 0x06,
        "tab" => 0x0F,
        "q" => 0x10,
        "w" => 0x11,
        "e" => 0x12,
        "r" => 0x13,
        "t" => 0x14,
        "y" => 0x15,
        "enter" | "return" => 0x1C,
        "ctrl" | "lctrl" => 0x1D,
        "a" => 0x1E,
        "s" => 0x1F,
        "d" => 0x20,
        "f" => 0x21,
        "g" => 0x22,
        "shift" | "lshift" => 0x2A,
        "z" => 0x2C,
        "x" => 0x2D,
        "c" => 0x2E,
        "v" => 0x2F,
        "space" => 0x39,
        "f1" => 0x3B,
        "f2" => 0x3C,
        "f3" => 0x3D,
        "f4" => 0x3E,
        "f5" => 0x3F,
        "f6" => 0x40,
        "f7" => 0x41,
        "f8" => 0x42,
        _ => return None,
    })
}

/// Monopolistic input lease manager enforcing `FocusGuard > DevApiOrLauncher > UiModalOrConsole > CinematicSkip > Revive > Gameplay > None`.
pub struct InputLeaseManager<B: InputBackend = PlatformInputBackend> {
    backend: B,
    owner: InputLeaseOwner,
    expires_at: Option<Instant>,
    keys_down: Vec<u16>,
    lmb: bool,
    rmb: bool,
    mmb: bool,
}

#[cfg(windows)]
impl InputLeaseManager<PlatformInputBackend> {
    pub fn new() -> Self {
        Self::with_backend(Win32InputBackend)
    }
}

#[cfg(target_os = "linux")]
impl InputLeaseManager<PlatformInputBackend> {
    pub fn new() -> Self {
        Self::with_backend(UinputInputBackend::default())
    }
}

impl Default for InputLeaseManager<PlatformInputBackend> {
    fn default() -> Self {
        Self::new()
    }
}

impl<B: InputBackend> InputLeaseManager<B> {
    pub fn with_backend(backend: B) -> Self {
        Self {
            backend,
            owner: InputLeaseOwner::None,
            expires_at: None,
            keys_down: Vec::new(),
            lmb: false,
            rmb: false,
            mmb: false,
        }
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    pub fn owner(&self) -> InputLeaseOwner {
        self.owner
    }

    fn evict_if_expired(&mut self, now: Instant) {
        if self.owner != InputLeaseOwner::None
            && self.expires_at.is_some_and(|exp| now >= exp)
        {
            self.release_all();
            self.owner = InputLeaseOwner::None;
            self.expires_at = None;
        }
    }

    pub fn current_owner_at(&mut self, now: Instant) -> InputLeaseOwner {
        self.evict_if_expired(now);
        self.owner
    }

    pub fn current_owner(&mut self) -> InputLeaseOwner {
        self.current_owner_at(Instant::now())
    }

    pub fn acquire_at(
        &mut self,
        requester: InputLeaseOwner,
        ttl: Duration,
        now: Instant,
    ) -> bool {
        self.evict_if_expired(now);
        if requester == InputLeaseOwner::None {
            return false;
        }
        if requester == self.owner {
            self.expires_at = Some(now + ttl);
            return true;
        }
        if requester > self.owner {
            self.release_all();
            self.owner = requester;
            self.expires_at = Some(now + ttl);
            return true;
        }
        false
    }

    pub fn acquire(&mut self, requester: InputLeaseOwner, ttl: Duration) -> bool {
        self.acquire_at(requester, ttl, Instant::now())
    }

    pub fn release_at(&mut self, requester: InputLeaseOwner, now: Instant) {
        self.evict_if_expired(now);
        if requester != InputLeaseOwner::None && requester == self.owner {
            self.release_all();
            self.owner = InputLeaseOwner::None;
            self.expires_at = None;
        }
    }

    pub fn release(&mut self, requester: InputLeaseOwner) {
        self.release_at(requester, Instant::now());
    }

    pub fn abort_focus_guard_at(&mut self, ttl: Duration, now: Instant) {
        self.release_all();
        self.owner = InputLeaseOwner::FocusGuard;
        self.expires_at = Some(now + ttl);
    }

    pub fn abort_focus_guard(&mut self, ttl: Duration) {
        self.abort_focus_guard_at(ttl, Instant::now());
    }

    pub fn release_all(&mut self) {
        for scan in self.keys_down.drain(..) {
            self.backend.send_key(scan, false);
        }
        if self.lmb {
            self.lmb = false;
            self.backend.send_mouse_btn(true, false);
        }
        if self.rmb {
            self.rmb = false;
            self.backend.send_mouse_btn(false, false);
        }
        if self.mmb {
            self.mmb = false;
            self.backend.send_middle_btn(false);
        }
    }

    pub fn send_middle_btn_at(
        &mut self,
        requester: InputLeaseOwner,
        down: bool,
        now: Instant,
    ) -> bool {
        self.evict_if_expired(now);
        if requester == InputLeaseOwner::None || requester != self.owner {
            return false;
        }
        if down != self.mmb {
            self.mmb = down;
            self.backend.send_middle_btn(down);
        }
        true
    }

    pub fn send_middle_btn(&mut self, requester: InputLeaseOwner, down: bool) -> bool {
        self.send_middle_btn_at(requester, down, Instant::now())
    }

    pub fn send_key_at(
        &mut self,
        requester: InputLeaseOwner,
        scan: u16,
        down: bool,
        now: Instant,
    ) -> bool {
        self.evict_if_expired(now);
        if requester == InputLeaseOwner::None || requester != self.owner {
            return false;
        }
        if down {
            if !self.keys_down.contains(&scan) {
                self.keys_down.push(scan);
            }
        } else {
            self.keys_down.retain(|&k| k != scan);
        }
        self.backend.send_key(scan, down);
        true
    }

    pub fn send_key(&mut self, requester: InputLeaseOwner, scan: u16, down: bool) -> bool {
        self.send_key_at(requester, scan, down, Instant::now())
    }

    /// Одно относительное перемещение мыши вне кадра автопилота (dev-зонд `moverel`).
    pub fn send_mouse_move_rel(&mut self, requester: InputLeaseOwner, dx: i32, dy: i32) -> bool {
        self.evict_if_expired(Instant::now());
        if requester == InputLeaseOwner::None || requester != self.owner {
            return false;
        }
        self.backend.send_mouse_move_rel(dx, dy);
        true
    }

    pub fn apply_frame_at(
        &mut self,
        requester: InputLeaseOwner,
        keys_down: &[u16],
        mouse_dx: i32,
        mouse_dy: i32,
        lmb: bool,
        rmb: bool,
        now: Instant,
    ) -> bool {
        self.evict_if_expired(now);
        if requester == InputLeaseOwner::None || requester != self.owner {
            return false;
        }
        for &scan in &self.keys_down {
            if !keys_down.contains(&scan) {
                self.backend.send_key(scan, false);
            }
        }
        for &scan in keys_down {
            if !self.keys_down.contains(&scan) {
                self.backend.send_key(scan, true);
            }
        }
        self.keys_down.clear();
        self.keys_down.extend_from_slice(keys_down);
        if mouse_dx != 0 || mouse_dy != 0 {
            self.backend.send_mouse_move_rel(mouse_dx, mouse_dy);
        }
        if lmb != self.lmb {
            self.lmb = lmb;
            self.backend.send_mouse_btn(true, lmb);
        }
        if rmb != self.rmb {
            self.rmb = rmb;
            self.backend.send_mouse_btn(false, rmb);
        }
        true
    }

    pub fn apply_frame(
        &mut self,
        requester: InputLeaseOwner,
        keys_down: &[u16],
        mouse_dx: i32,
        mouse_dy: i32,
        lmb: bool,
        rmb: bool,
    ) -> bool {
        self.apply_frame_at(requester, keys_down, mouse_dx, mouse_dy, lmb, rmb, Instant::now())
    }

    pub fn set_cursor_pos_at(
        &mut self,
        requester: InputLeaseOwner,
        x: i32,
        y: i32,
        now: Instant,
    ) -> bool {
        self.evict_if_expired(now);
        if requester == InputLeaseOwner::None || requester != self.owner {
            return false;
        }
        self.backend.set_cursor_pos(x, y);
        true
    }

    pub fn set_cursor_pos(&mut self, requester: InputLeaseOwner, x: i32, y: i32) -> bool {
        self.set_cursor_pos_at(requester, x, y, Instant::now())
    }

    pub fn send_mouse_btn_at(
        &mut self,
        requester: InputLeaseOwner,
        left: bool,
        down: bool,
        now: Instant,
    ) -> bool {
        self.evict_if_expired(now);
        if requester == InputLeaseOwner::None || requester != self.owner {
            return false;
        }
        if left {
            self.lmb = down;
        } else {
            self.rmb = down;
        }
        self.backend.send_mouse_btn(left, down);
        true
    }

    pub fn send_mouse_btn(&mut self, requester: InputLeaseOwner, left: bool, down: bool) -> bool {
        self.send_mouse_btn_at(requester, left, down, Instant::now())
    }

    pub fn send_unicode_char_at(
        &mut self,
        requester: InputLeaseOwner,
        ch: u16,
        now: Instant,
    ) -> bool {
        self.evict_if_expired(now);
        if requester == InputLeaseOwner::None || requester != self.owner {
            return false;
        }
        self.backend.send_unicode_char(ch);
        true
    }

    pub fn send_unicode_char(&mut self, requester: InputLeaseOwner, ch: u16) -> bool {
        self.send_unicode_char_at(requester, ch, Instant::now())
    }
}

pub fn global_input_lease() -> &'static Mutex<InputLeaseManager<PlatformInputBackend>> {
    static LEASE: OnceLock<Mutex<InputLeaseManager<PlatformInputBackend>>> = OnceLock::new();
    LEASE.get_or_init(|| Mutex::new(InputLeaseManager::new()))
}

/// Creates the input device at daemon start (Linux): the compositor needs time to open a fresh
/// uinput device, and events written before that are dropped, so the first input tick must not be
/// the first use.
#[cfg(target_os = "linux")]
pub fn prime_platform_device() {
    let ready = global_input_lease()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .backend_mut()
        .ensure_device();
    if ready {
        std::thread::sleep(Duration::from_millis(300));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Default)]
    struct MockBackend {
        events: Vec<MockEvent>,
    }

    #[derive(Debug, PartialEq, Eq)]
    enum MockEvent {
        Key { scan: u16, down: bool },
        MouseRel { dx: i32, dy: i32 },
        MouseBtn { left: bool, down: bool },
        CursorPos { x: i32, y: i32 },
        Unicode(u16),
    }

    impl InputBackend for MockBackend {
        fn send_key(&mut self, scan: u16, down: bool) {
            self.events.push(MockEvent::Key { scan, down });
        }
        fn send_mouse_move_rel(&mut self, dx: i32, dy: i32) {
            self.events.push(MockEvent::MouseRel { dx, dy });
        }
        fn send_mouse_btn(&mut self, left: bool, down: bool) {
            self.events.push(MockEvent::MouseBtn { left, down });
        }
        fn set_cursor_pos(&mut self, x: i32, y: i32) {
            self.events.push(MockEvent::CursorPos { x, y });
        }
        fn send_unicode_char(&mut self, ch: u16) {
            self.events.push(MockEvent::Unicode(ch));
        }
    }

    #[test]
    fn priority_preemption_releases_all_keys_on_owner_switch() {
        let t0 = Instant::now();
        let mut mgr = InputLeaseManager::with_backend(MockBackend::default());

        assert!(mgr.acquire_at(InputLeaseOwner::Gameplay, Duration::from_secs(5), t0));
        assert!(mgr.apply_frame_at(
            InputLeaseOwner::Gameplay,
            &[0x11, 0x2A],
            0,
            0,
            true,
            false,
            t0,
        ));

        // Lower-priority requester cannot preempt active owner (None is lowest, Revive > Gameplay).
        assert!(!mgr.acquire_at(InputLeaseOwner::None, Duration::from_secs(1), t0));
        assert_eq!(mgr.current_owner_at(t0), InputLeaseOwner::Gameplay);

        // Higher-priority CinematicSkip preempts Gameplay and releases all held keys & mouse buttons.
        assert!(mgr.acquire_at(InputLeaseOwner::CinematicSkip, Duration::from_secs(2), t0));
        assert_eq!(mgr.current_owner_at(t0), InputLeaseOwner::CinematicSkip);

        let events = &mgr.backend().events;
        assert!(events.contains(&MockEvent::Key { scan: 0x11, down: false }));
        assert!(events.contains(&MockEvent::Key { scan: 0x2A, down: false }));
        assert!(events.contains(&MockEvent::MouseBtn { left: true, down: false }));

        // Preempted Gameplay can no longer send input.
        assert!(!mgr.send_key_at(InputLeaseOwner::Gameplay, 0x11, true, t0));
    }

    #[test]
    fn ttl_expiry_releases_all_and_frees_lease() {
        let t0 = Instant::now();
        let mut mgr = InputLeaseManager::with_backend(MockBackend::default());

        assert!(mgr.acquire_at(
            InputLeaseOwner::UiModalOrConsole,
            Duration::from_millis(500),
            t0,
        ));
        assert!(mgr.send_key_at(InputLeaseOwner::UiModalOrConsole, 0x39, true, t0));

        // Before TTL expires, Gameplay is denied.
        let t_mid = t0 + Duration::from_millis(250);
        assert!(!mgr.acquire_at(InputLeaseOwner::Gameplay, Duration::from_secs(1), t_mid));

        // After TTL expires, held Space is released and Gameplay can acquire.
        let t_exp = t0 + Duration::from_millis(501);
        assert_eq!(mgr.current_owner_at(t_exp), InputLeaseOwner::None);
        assert!(mgr
            .backend()
            .events
            .contains(&MockEvent::Key { scan: 0x39, down: false }));
        assert!(mgr.acquire_at(InputLeaseOwner::Gameplay, Duration::from_secs(1), t_exp));
        assert_eq!(mgr.current_owner_at(t_exp), InputLeaseOwner::Gameplay);
    }

    #[test]
    fn focus_guard_immediately_aborts_highest_other_owner() {
        let t0 = Instant::now();
        let mut mgr = InputLeaseManager::with_backend(MockBackend::default());

        assert!(mgr.acquire_at(InputLeaseOwner::DevApiOrLauncher, Duration::from_secs(10), t0));
        assert!(mgr.apply_frame_at(
            InputLeaseOwner::DevApiOrLauncher,
            &[0x1C],
            0,
            0,
            false,
            true,
            t0,
        ));

        mgr.abort_focus_guard_at(Duration::from_secs(5), t0);
        assert_eq!(mgr.current_owner_at(t0), InputLeaseOwner::FocusGuard);
        assert!(mgr
            .backend()
            .events
            .contains(&MockEvent::Key { scan: 0x1C, down: false }));
        assert!(mgr
            .backend()
            .events
            .contains(&MockEvent::MouseBtn { left: false, down: false }));

        // Even DevApiOrLauncher is blocked while FocusGuard holds the lease.
        assert!(!mgr.acquire_at(InputLeaseOwner::DevApiOrLauncher, Duration::from_secs(1), t0));
        assert!(!mgr.send_key_at(InputLeaseOwner::DevApiOrLauncher, 0x1C, true, t0));

        // Releasing FocusGuard restores availability.
        mgr.release_at(InputLeaseOwner::FocusGuard, t0);
        assert_eq!(mgr.current_owner_at(t0), InputLeaseOwner::None);
        assert!(mgr.acquire_at(InputLeaseOwner::Gameplay, Duration::from_secs(1), t0));
    }

    #[test]
    fn owner_priority_hierarchy_is_strictly_ordered() {
        assert!(InputLeaseOwner::FocusGuard > InputLeaseOwner::DevApiOrLauncher);
        assert!(InputLeaseOwner::DevApiOrLauncher > InputLeaseOwner::UiModalOrConsole);
        assert!(InputLeaseOwner::UiModalOrConsole > InputLeaseOwner::CinematicSkip);
        assert!(InputLeaseOwner::CinematicSkip > InputLeaseOwner::Revive);
        assert!(InputLeaseOwner::Revive > InputLeaseOwner::Gameplay);
        assert!(InputLeaseOwner::Gameplay > InputLeaseOwner::None);
    }

    #[test]
    fn send_mouse_move_rel_only_for_current_owner() {
        let mut mgr = InputLeaseManager::with_backend(MockBackend::default());
        assert!(mgr.acquire(InputLeaseOwner::DevApiOrLauncher, Duration::from_secs(5)));

        assert!(mgr.send_mouse_move_rel(InputLeaseOwner::DevApiOrLauncher, 12, -7));
        // Non-owner (lower priority) and None are rejected without reaching the backend.
        assert!(!mgr.send_mouse_move_rel(InputLeaseOwner::Gameplay, 99, 99));
        assert!(!mgr.send_mouse_move_rel(InputLeaseOwner::None, 99, 99));
        assert_eq!(mgr.backend().events, vec![MockEvent::MouseRel { dx: 12, dy: -7 }]);

        // An expired lease is evicted before the move reaches the backend.
        assert!(mgr.acquire(InputLeaseOwner::DevApiOrLauncher, Duration::ZERO));
        assert!(!mgr.send_mouse_move_rel(InputLeaseOwner::DevApiOrLauncher, 99, 99));
        assert_eq!(mgr.owner(), InputLeaseOwner::None);
        assert_eq!(mgr.backend().events.len(), 1);
    }

    #[test]
    fn screen_to_abs_virtual_maps_edges_and_negative_monitor_origins() {
        assert_eq!(screen_to_abs_virtual(0, 0, 0, 0, 1920, 1080), Some((0, 0)));
        assert_eq!(
            screen_to_abs_virtual(1919, 1079, 0, 0, 1920, 1080),
            Some((65535, 65535))
        );
        // Secondary monitor to the left (`vx = -1920`, total width `3840`).
        assert_eq!(
            screen_to_abs_virtual(-1920, 0, -1920, 0, 3840, 1080),
            Some((0, 0))
        );
        let (ax, ay) = screen_to_abs_virtual(960, 540, 0, 0, 1920, 1080).unwrap();
        assert!((ax - 32785).abs() <= 1 && (ay - 32798).abs() <= 1);
        assert_eq!(screen_to_abs_virtual(10, 10, 0, 0, 1, 1080), None);
    }
}

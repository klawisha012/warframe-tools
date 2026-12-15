//! Automated Warframe in-game chat sender (`ChatRuntime`).
//!
//! Sends one-shot or periodic messages to the active Warframe chat tab through the
//! monopolistic `InputLeaseManager` using hardware scan codes (`open_key`, `Enter`, `Esc`)
//! and layout-independent Unicode typing (`KEYEVENTF_UNICODE` on Windows).
//!
//! Zero CPU when idle. Auto-repeat never steals focus from other desktop apps and aborts
//! immediately if Warframe loses focus mid-message.

use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use wf_proto::{
    ChatChannelDto, ChatConfigRequest, ChatFeedDto, ChatMessageDto, ChatSendRequest, ChatStateDto,
};

use crate::aim;
use crate::runtime::input_lease::{
    global_input_lease, key_to_scancode, InputBackend, InputLeaseManager, InputLeaseOwner,
};
use crate::Shared;

pub const CHAT_MAX_LEN: usize = 255;
pub const CHAT_MIN_INTERVAL_S: u32 = 5;
pub const CHAT_MAX_INTERVAL_S: u32 = 3600;

const SCAN_ESC: u16 = 0x01;
const SCAN_ENTER: u16 = 0x1C;
const SETTLE_BEFORE_OPEN: Duration = Duration::from_millis(35);
const KEY_HOLD: Duration = Duration::from_millis(40);
const CHAT_OPEN_DELAY: Duration = Duration::from_millis(160);
const CHAR_INTERVAL: Duration = Duration::from_millis(12);
const PRE_ENTER_DELAY: Duration = Duration::from_millis(60);
const POST_ENTER_DELAY: Duration = Duration::from_millis(90);
const FOCUS_RETRY_INTERVAL: Duration = Duration::from_millis(500);
const ERROR_BACKOFF: Duration = Duration::from_secs(5);

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Normalizes a chat message onto one line and validates Warframe chat bounds.
pub fn sanitize_chat_message(raw: &str) -> Result<String, String> {
    let single_line: String = raw
        .chars()
        .map(|c| match c {
            '\r' | '\n' | '\t' => ' ',
            other => other,
        })
        .collect();
    let trimmed = single_line.trim().to_owned();
    if trimmed.is_empty() {
        return Err("Введите текст сообщения".into());
    }
    if trimmed.chars().count() > CHAT_MAX_LEN {
        return Err(format!("Сообщение превышает лимит {CHAT_MAX_LEN} символов"));
    }
    Ok(trimmed)
}

/// Parses `open_key`: `"none"` or `""` skips opening chat; otherwise maps to AT Set 1 scancode.
pub fn parse_open_key(raw: &str) -> Result<(String, Option<u16>), String> {
    let norm = raw.trim().to_ascii_lowercase();
    if norm.is_empty() || norm == "none" {
        return Ok(("none".to_owned(), None));
    }
    let scan = key_to_scancode(&norm)
        .ok_or_else(|| format!("Неизвестная клавиша открытия чата: '{raw}'"))?;
    Ok((norm, Some(scan)))
}

struct LeaseDropGuard<'a, B: InputBackend> {
    lease: &'a Mutex<InputLeaseManager<B>>,
    owner: InputLeaseOwner,
}

impl<B: InputBackend> Drop for LeaseDropGuard<'_, B> {
    fn drop(&mut self) {
        self.lease
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .release(self.owner);
    }
}

/// Executes the full chat input sequence (`open_key` -> Unicode text -> `Enter` -> optional `Esc`)
/// while releasing the lease mutex between sleeps so `FocusGuard` can preempt immediately.
pub fn dispatch_chat_sequence<B, FocusCheck, Sleep>(
    lease: &Mutex<InputLeaseManager<B>>,
    message: &str,
    open_key: &str,
    close_after_send: bool,
    mut check_focus: FocusCheck,
    mut sleep: Sleep,
) -> Result<(), String>
where
    B: InputBackend,
    FocusCheck: FnMut() -> bool,
    Sleep: FnMut(Duration),
{
    let clean = sanitize_chat_message(message)?;
    let (_, open_scan) = parse_open_key(open_key)?;
    if !check_focus() {
        return Err("Окно Warframe не в фокусе".into());
    }

    let owner = InputLeaseOwner::DevApiOrLauncher;
    let utf16: Vec<u16> = clean.encode_utf16().collect();
    let ttl = Duration::from_millis(5000 + utf16.len() as u64 * 25);
    {
        let mut mgr = lease.lock().unwrap_or_else(|e| e.into_inner());
        if !mgr.acquire(owner, ttl) {
            return Err("Ввод занят более приоритетным обработчиком".into());
        }
    }
    let _guard = LeaseDropGuard { lease, owner };

    let tap_key = |scan: u16, check_focus: &mut FocusCheck, sleep: &mut Sleep| -> Result<(), String> {
        if !check_focus() {
            return Err("Окно Warframe потеряло фокус во время отправки".into());
        }
        let ok = lease
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .send_key(owner, scan, true);
        if !ok {
            return Err("Ввод прерван более приоритетным обработчиком".into());
        }
        sleep(KEY_HOLD);
        let _ = lease
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .send_key(owner, scan, false);
        Ok(())
    };

    sleep(SETTLE_BEFORE_OPEN);

    if let Some(scan) = open_scan {
        tap_key(scan, &mut check_focus, &mut sleep)?;
        sleep(CHAT_OPEN_DELAY);
    }

    for ch in utf16 {
        if !check_focus() {
            return Err("Окно Warframe потеряло фокус во время ввода".into());
        }
        let ok = lease
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .send_unicode_char(owner, ch);
        if !ok {
            return Err("Ввод прерван более приоритетным обработчиком".into());
        }
        sleep(CHAR_INTERVAL);
    }

    sleep(PRE_ENTER_DELAY);
    tap_key(SCAN_ENTER, &mut check_focus, &mut sleep)?;

    if close_after_send {
        sleep(POST_ENTER_DELAY);
        tap_key(SCAN_ESC, &mut check_focus, &mut sleep)?;
    }

    Ok(())
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn GetForegroundWindow() -> isize;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    fn AttachThreadInput(id_attach: u32, id_attach_to: u32, attach: i32) -> i32;
    fn BringWindowToTop(hwnd: isize) -> i32;
    fn SetForegroundWindow(hwnd: isize) -> i32;
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentThreadId() -> u32;
}

#[cfg(windows)]
fn focus_warframe_window(pid: u32) -> bool {
    if aim::game_focused(pid) {
        return true;
    }
    let Some(hwnd) = crate::ui::capture::find_warframe_window(Some(pid)) else {
        return false;
    };
    unsafe {
        let fg = GetForegroundWindow();
        let fg_tid = if fg != 0 {
            GetWindowThreadProcessId(fg, std::ptr::null_mut())
        } else {
            0
        };
        let cur_tid = GetCurrentThreadId();
        let attached = fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, 1) != 0;
        BringWindowToTop(hwnd);
        SetForegroundWindow(hwnd);
        if attached {
            AttachThreadInput(cur_tid, fg_tid, 0);
        }
    }
    for _ in 0..20 {
        if aim::game_focused(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    aim::game_focused(pid)
}

#[cfg(not(windows))]
fn focus_warframe_window(pid: u32) -> bool {
    // shortcut: Wayland/X11 compositors block background focus stealing; require Warframe already focused on Linux.
    aim::game_focused(pid)
}

struct ChatInner {
    dto: ChatStateDto,
    next_send_at: Option<Instant>,
    sending: bool,
    started: bool,
}

impl Default for ChatInner {
    fn default() -> Self {
        Self {
            dto: ChatStateDto::default(),
            next_send_at: None,
            sending: false,
            started: false,
        }
    }
}

impl ChatInner {
    fn snapshot_dto(&self, now: Instant) -> ChatStateDto {
        let mut dto = self.dto.clone();
        dto.next_send_in_s = if dto.enabled {
            self.next_send_at.map(|target| {
                target
                    .saturating_duration_since(now)
                    .as_secs_f32()
                    .ceil() as u32
            })
        } else {
            None
        };
        dto
    }
}

pub struct ChatRuntime {
    inner: Mutex<ChatInner>,
    wake: Condvar,
}

impl ChatRuntime {
    pub fn global() -> &'static Self {
        static GLOBAL: OnceLock<ChatRuntime> = OnceLock::new();
        GLOBAL.get_or_init(|| Self {
            inner: Mutex::new(ChatInner::default()),
            wake: Condvar::new(),
        })
    }

    pub fn start(&'static self, shared: Arc<RwLock<Shared>>) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.started {
            return;
        }
        g.started = true;
        drop(g);

        std::thread::Builder::new()
            .name("chat-worker".into())
            .spawn(move || self.run_loop(shared))
            .expect("spawn chat-worker thread");
    }

    pub fn current_state(&self) -> ChatStateDto {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.snapshot_dto(Instant::now())
    }

    pub fn read_feed(&self, shared: &RwLock<Shared>) -> ChatFeedDto {
        let pid = {
            let s = shared.read().unwrap_or_else(|e| e.into_inner());
            s.snapshot.as_ref().map(|snap| snap.pid)
        };
        let Some(pid) = pid else {
            return ChatFeedDto::default();
        };
        match wf_mem::chat_reader::read_live_chat(pid) {
            Ok(Some(snap)) => ChatFeedDto {
                attached: true,
                connected: snap.connected,
                user: snap.user,
                active_channel: snap.active_channel,
                channels: snap
                    .channels
                    .into_iter()
                    .map(|ch| ChatChannelDto {
                        id: ch.id,
                        name: ch.name,
                        channel_type: ch.channel_type,
                        active: ch.active,
                        messages: ch
                            .messages
                            .into_iter()
                            .map(|m| ChatMessageDto {
                                sender: m.sender,
                                timestamp: m.timestamp,
                                text: m.text,
                                message_type: m.message_type,
                            })
                            .collect(),
                    })
                    .collect(),
                error: None,
            },
            Ok(None) => ChatFeedDto {
                attached: true,
                connected: false,
                error: Some("ChatRedux.lua не загружен (войдите в игру)".into()),
                ..Default::default()
            },
            Err(err) => ChatFeedDto {
                attached: true,
                connected: false,
                error: Some(err),
                ..Default::default()
            },
        }
    }

    pub fn update_config(&self, req: ChatConfigRequest) -> Result<ChatStateDto, String> {
        let parsed_key = match req.open_key.as_deref() {
            Some(k) => Some(parse_open_key(k)?.0),
            None => None,
        };

        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let next_enabled = req.enabled.unwrap_or(g.dto.enabled);
        let next_message = match req.message {
            Some(raw) => {
                let single: String = raw
                    .chars()
                    .map(|c| match c {
                        '\r' | '\n' | '\t' => ' ',
                        other => other,
                    })
                    .collect();
                let trimmed = single.trim().to_owned();
                if trimmed.chars().count() > CHAT_MAX_LEN {
                    return Err(format!(
                        "Сообщение превышает лимит {CHAT_MAX_LEN} символов"
                    ));
                }
                trimmed
            }
            None => g.dto.message.clone(),
        };

        if next_enabled {
            let _ = sanitize_chat_message(&next_message)?;
        }

        let was_enabled = g.dto.enabled;
        g.dto.message = next_message;
        if let Some(iv) = req.interval_s {
            g.dto.interval_s = iv.clamp(CHAT_MIN_INTERVAL_S, CHAT_MAX_INTERVAL_S);
        }
        if let Some(k) = parsed_key {
            g.dto.open_key = k;
        }
        if let Some(close) = req.close_after_send {
            g.dto.close_after_send = close;
        }
        g.dto.enabled = next_enabled;
        g.dto.last_error = None;

        let now = Instant::now();
        if next_enabled && !was_enabled {
            g.next_send_at = Some(now);
            g.dto.status = "Автоотправка активна".to_owned();
        } else if !next_enabled {
            g.next_send_at = None;
            g.dto.status = "Выключено".to_owned();
        }

        let dto = g.snapshot_dto(now);
        self.wake.notify_all();
        Ok(dto)
    }

    pub fn send_now(
        &self,
        shared: &RwLock<Shared>,
        req: ChatSendRequest,
    ) -> Result<ChatStateDto, String> {
        let (message, open_key, close_after_send) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.sending {
                return Err("Отправка сообщения уже выполняется".into());
            }
            let message = req.message.unwrap_or_else(|| g.dto.message.clone());
            let open_key = req.open_key.unwrap_or_else(|| g.dto.open_key.clone());
            let close_after_send = req.close_after_send.unwrap_or(g.dto.close_after_send);
            let clean = sanitize_chat_message(&message)?;
            let (norm_key, _) = parse_open_key(&open_key)?;
            g.dto.message = clean.clone();
            g.dto.open_key = norm_key.clone();
            g.dto.close_after_send = close_after_send;
            g.sending = true;
            g.dto.last_error = None;
            g.dto.status = "Отправка сообщения...".to_owned();
            (clean, norm_key, close_after_send)
        };

        let result = self.execute_send(shared, &message, &open_key, close_after_send, true);

        let now = Instant::now();
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.sending = false;
        match result {
            Ok(()) => {
                g.dto.sent_count = g.dto.sent_count.saturating_add(1);
                g.dto.last_sent_ms = Some(now_unix_ms());
                g.dto.last_error = None;
                if g.dto.enabled {
                    g.next_send_at = Some(now + Duration::from_secs(g.dto.interval_s as u64));
                    g.dto.status = "Автоотправка активна".to_owned();
                } else {
                    g.dto.status = "Сообщение отправлено".to_owned();
                }
                let dto = g.snapshot_dto(now);
                self.wake.notify_all();
                Ok(dto)
            }
            Err(err) => {
                g.dto.last_error = Some(err.clone());
                g.dto.status = if g.dto.enabled {
                    "Ошибка отправки (автоотправка активна)".to_owned()
                } else {
                    "Ошибка отправки".to_owned()
                };
                Err(err)
            }
        }
    }

    pub fn cancel_if_running(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.dto.enabled {
            g.dto.enabled = false;
            g.next_send_at = None;
            g.dto.status = "Остановлено (/cancel)".to_owned();
            self.wake.notify_all();
        }
    }

    fn execute_send(
        &self,
        shared: &RwLock<Shared>,
        message: &str,
        open_key: &str,
        close_after_send: bool,
        allow_focus_window: bool,
    ) -> Result<(), String> {
        let (pid, hidden) = {
            let s = shared.read().unwrap_or_else(|e| e.into_inner());
            let Some(snap) = s.snapshot.as_ref() else {
                return Err("Нет активного подключения к процессу Warframe".into());
            };
            (snap.pid, snap.hidden)
        };
        if hidden {
            return Err("Окно Warframe свёрнуто".into());
        }
        if allow_focus_window {
            if !focus_warframe_window(pid) {
                return Err(
                    "Не удалось переключить фокус на окно Warframe (откройте игру и повторите)"
                        .into(),
                );
            }
        } else if !aim::game_focused(pid) {
            return Err("Окно Warframe не в фокусе".into());
        }

        dispatch_chat_sequence(
            global_input_lease(),
            message,
            open_key,
            close_after_send,
            || aim::game_focused(pid),
            std::thread::sleep,
        )
    }

    fn run_loop(&self, shared: Arc<RwLock<Shared>>) {
        loop {
            let task = {
                let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                while !g.dto.enabled {
                    g = self.wake.wait(g).unwrap_or_else(|e| e.into_inner());
                }
                let now = Instant::now();
                let target = g.next_send_at.unwrap_or(now);
                if target > now {
                    let wait = target.saturating_duration_since(now).min(Duration::from_secs(1));
                    let _ = self.wake.wait_timeout(g, wait);
                    continue;
                }
                if g.sending {
                    let _ = self.wake.wait_timeout(g, Duration::from_millis(200));
                    continue;
                }
                let game = {
                    let s = shared.read().unwrap_or_else(|e| e.into_inner());
                    s.snapshot.as_ref().map(|snap| (snap.pid, snap.hidden))
                };
                match game {
                    None => {
                        g.dto.status = "Ожидание процесса Warframe...".to_owned();
                        let _ = self.wake.wait_timeout(g, Duration::from_secs(1));
                        continue;
                    }
                    Some((pid, hidden)) if hidden || !aim::game_focused(pid) => {
                        g.dto.status = "Ожидание фокуса окна Warframe...".to_owned();
                        let _ = self.wake.wait_timeout(g, FOCUS_RETRY_INTERVAL);
                        continue;
                    }
                    Some(_) => {
                        g.sending = true;
                        g.dto.status = "Отправка сообщения...".to_owned();
                        (
                            g.dto.message.clone(),
                            g.dto.open_key.clone(),
                            g.dto.close_after_send,
                        )
                    }
                }
            };

            let (message, open_key, close_after_send) = task;
            let result = self.execute_send(&shared, &message, &open_key, close_after_send, false);

            let now = Instant::now();
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.sending = false;
            match result {
                Ok(()) => {
                    g.dto.sent_count = g.dto.sent_count.saturating_add(1);
                    g.dto.last_sent_ms = Some(now_unix_ms());
                    g.dto.last_error = None;
                    if g.dto.enabled {
                        g.next_send_at = Some(now + Duration::from_secs(g.dto.interval_s as u64));
                        g.dto.status = "Автоотправка активна".to_owned();
                    }
                }
                Err(err) => {
                    g.dto.last_error = Some(err);
                    if g.dto.enabled {
                        g.next_send_at = Some(now + ERROR_BACKOFF);
                        g.dto.status = "Повтор после ошибки...".to_owned();
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Default)]
    struct RecordingBackend {
        events: Vec<Recorded>,
    }

    #[derive(Debug, PartialEq, Eq)]
    enum Recorded {
        Key(u16, bool),
        Unicode(u16),
    }

    impl InputBackend for RecordingBackend {
        fn send_key(&mut self, scan: u16, down: bool) {
            self.events.push(Recorded::Key(scan, down));
        }
        fn send_mouse_move_rel(&mut self, _: i32, _: i32) {}
        fn send_mouse_btn(&mut self, _: bool, _: bool) {}
        fn set_cursor_pos(&mut self, _: i32, _: i32) {}
        fn send_unicode_char(&mut self, ch: u16) {
            self.events.push(Recorded::Unicode(ch));
        }
    }

    #[test]
    fn sanitize_collapses_newlines_and_rejects_empty_or_oversized() {
        assert_eq!(sanitize_chat_message("  WTB\nPrime\tJunk  ").unwrap(), "WTB Prime Junk");
        assert!(sanitize_chat_message("   \n\t ").is_err());
        assert!(sanitize_chat_message(&"а".repeat(CHAT_MAX_LEN + 1)).is_err());
    }

    #[test]
    fn dispatch_sends_open_unicode_enter_and_esc_then_releases_lease() {
        let lease = Mutex::new(InputLeaseManager::with_backend(RecordingBackend::default()));
        dispatch_chat_sequence(&lease, "Привет!", "t", true, || true, |_| {}).unwrap();

        let mgr = lease.lock().unwrap();
        assert_eq!(mgr.owner(), InputLeaseOwner::None);

        let mut expected = vec![Recorded::Key(0x14, true), Recorded::Key(0x14, false)];
        for ch in "Привет!".encode_utf16() {
            expected.push(Recorded::Unicode(ch));
        }
        expected.extend([
            Recorded::Key(SCAN_ENTER, true),
            Recorded::Key(SCAN_ENTER, false),
            Recorded::Key(SCAN_ESC, true),
            Recorded::Key(SCAN_ESC, false),
        ]);
        assert_eq!(mgr.backend().events, expected);
    }

    #[test]
    fn dispatch_aborts_mid_message_when_focus_is_lost() {
        let lease = Mutex::new(InputLeaseManager::with_backend(RecordingBackend::default()));
        let mut checks = 0usize;
        let err = dispatch_chat_sequence(
            &lease,
            "hello",
            "none",
            false,
            || {
                checks += 1;
                checks <= 3 // initial check + first 2 chars only
            },
            |_| {},
        )
        .unwrap_err();

        assert!(err.contains("фокус"));
        let mgr = lease.lock().unwrap();
        assert_eq!(mgr.owner(), InputLeaseOwner::None);
        assert_eq!(
            mgr.backend().events,
            vec![Recorded::Unicode('h' as u16), Recorded::Unicode('e' as u16)]
        );
    }

    #[test]
    fn config_rejects_enabling_with_empty_message_and_clamps_interval() {
        let rt = ChatRuntime {
            inner: Mutex::new(ChatInner::default()),
            wake: Condvar::new(),
        };
        assert!(rt
            .update_config(ChatConfigRequest {
                enabled: Some(true),
                ..Default::default()
            })
            .is_err());

        let st = rt
            .update_config(ChatConfigRequest {
                enabled: Some(true),
                message: Some("/w Tenno hi".into()),
                interval_s: Some(1),
                open_key: Some("T".into()),
                close_after_send: Some(false),
            })
            .unwrap();
        assert!(st.enabled);
        assert_eq!(st.interval_s, CHAT_MIN_INTERVAL_S);
        assert_eq!(st.open_key, "t");
        assert!(!st.close_after_send);
    }
}

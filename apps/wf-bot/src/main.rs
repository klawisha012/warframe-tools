//! Unified `wf-bot.exe`: 3D TAS autopilot daemon + embedded Tauri v2 click-through HUD/ESP overlay.
//! Controlled via the built-in overlay (`Insert`), `wf-dev` CLI (HTTP `127.0.0.1:17845`), global
//! hotkeys (`F8` walk, `F7` combat, `End` clean shutdown), and TOML config (`config/keybinds.toml`,
//! `config/tas.toml`). Pass `--headless` to run without the overlay UI.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::{Arc, RwLock};
use std::time::Duration;

pub use wf_mem::{
    aim, geometry, label, names, project, rarity, reader, router, vitals, Name, Object, Rarity,
    Shared, Snapshot, LIVE, LIVE_PLAYER, LIVE_VITALS, LIVE_WEAPON,
};
pub use wf_proto as dev_proto;
pub use wf_replay::{replay, scene};

pub mod overlay;
pub mod runtime;
pub mod tas;
pub mod ui;
pub mod ui_vision;
#[cfg(target_os = "linux")]
pub(crate) mod wayland;

pub mod walk {
    pub fn active() -> bool {
        crate::tas::engine::is_active()
    }
}

#[cfg(windows)]
#[link(name = "winmm")]
extern "system" {
    fn timeBeginPeriod(ms: u32) -> u32;
}
#[cfg(windows)]
#[link(name = "gdi32")]
extern "system" {
    fn D3DKMTSetProcessSchedulingPriorityClass(process: isize, class: i32) -> i32;
}
#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> isize;
    fn CreateMutexW(attrs: *const std::ffi::c_void, initial_owner: i32, name: *const u16) -> isize;
    fn GetLastError() -> u32;
    fn CloseHandle(handle: isize) -> i32;
    fn SetConsoleCtrlHandler(
        handler: Option<unsafe extern "system" fn(u32) -> i32>,
        add: i32,
    ) -> i32;
}

#[cfg(windows)]
unsafe extern "system" fn console_ctrl_handler(ctrl_type: u32) -> i32 {
    if matches!(ctrl_type, 0 | 1 | 2 | 5 | 6) {
        tas::try_persist_all_settings();
        tas::engine::request_shutdown();
        return 1;
    }
    0
}

#[cfg(target_os = "linux")]
extern "C" fn posix_signal_handler(_sig: libc::c_int) {
    // Async-signal-safe: only atomic stores inside `request_shutdown` (`SHUTDOWN` + `RELEASE_REQUESTED`)?
    // Wait: `request_shutdown` calls `set_enabled(false)` which locks `CONFIG`! Set `SHUTDOWN` directly via helper.
    tas::engine::signal_shutdown_atomic();
}

fn install_shutdown_handlers() {
    #[cfg(windows)]
    unsafe {
        let _ = SetConsoleCtrlHandler(Some(console_ctrl_handler), 1);
    }
    #[cfg(target_os = "linux")]
    unsafe {
        libc::signal(libc::SIGINT, posix_signal_handler as libc::sighandler_t);
        libc::signal(libc::SIGTERM, posix_signal_handler as libc::sighandler_t);
    }
}

#[cfg(windows)]
const ERROR_ALREADY_EXISTS: u32 = 183;

#[cfg(windows)]
struct InstanceLock(isize);

#[cfg(windows)]
impl InstanceLock {
    fn acquire_named(name: &str) -> Result<Self, String> {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
        if handle == 0 {
            return Err(format!("CreateMutexW({name}) failed: {}", unsafe { GetLastError() }));
        }
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            unsafe { CloseHandle(handle); }
            return Err(format!("another wf-bot instance already holds {name}"));
        }
        Ok(Self(handle))
    }
}

#[cfg(windows)]
impl Drop for InstanceLock {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { CloseHandle(self.0); }
        }
    }
}

#[cfg(not(windows))]
struct InstanceLock {
    // Leading underscore: the file is held only so its `Drop` (close → unlock) runs.
    _file: std::fs::File,
}

#[cfg(not(windows))]
impl InstanceLock {
    /// Holds an exclusive advisory lock on `<name>.lock` (non-alphanumerics → `_`) in
    /// `$XDG_RUNTIME_DIR`, else the temp dir. Dropping the lock closes the file.
    fn acquire_named(name: &str) -> Result<Self, String> {
        let file_name: String = name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let dir = std::env::var_os("XDG_RUNTIME_DIR")
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_dir())
            .unwrap_or_else(std::env::temp_dir);
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .open(dir.join(format!("{file_name}.lock")))
            .map_err(|e| format!("open lock file for {name} failed: {e}"))?;
        // Every failure returns from here, dropping `file` and with it any lock we hold.
        match file.try_lock() {
            Ok(()) => Ok(Self { _file: file }),
            Err(std::fs::TryLockError::WouldBlock) => {
                Err(format!("another wf-bot instance already holds {name}"))
            }
            Err(std::fs::TryLockError::Error(e)) => Err(format!("try_lock({name}) failed: {e}")),
        }
    }
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(key: i32) -> i16;
    fn SetProcessDpiAwarenessContext(value: isize) -> i32;
}

/// Global key state: `GetAsyncKeyState` on Windows, evdev `EVIOCGKEY` on Linux.
#[cfg(windows)]
pub(crate) fn key_down(vk: i32) -> bool {
    (unsafe { GetAsyncKeyState(vk) }) < 0
}
#[cfg(target_os = "linux")]
pub(crate) fn key_down(vk: i32) -> bool {
    wf_mem::keys::vk_down(vk as u32)
}

fn spawn_hotkeys() {
    std::thread::spawn(|| {
        let mut prev = [false; 8];
        let mut last_gen = tas::engine::keybinds_generation();
        let mut was_capturing = false;
        while !tas::engine::shutdown_requested() {
            std::thread::sleep(Duration::from_millis(30));

            let vks: [i32; 8] = {
                let g = tas::engine::CONFIG.lock().unwrap();
                [
                    g.shutdown_hotkey.unwrap_or(0) as i32,
                    g.hotkey as i32,
                    g.combat_hotkey as i32,
                    g.auto_aim_hotkey.unwrap_or(0) as i32,
                    g.autofire_hotkey.unwrap_or(0) as i32,
                    g.abilities_hotkey.unwrap_or(0) as i32,
                    g.esp_hotkey.unwrap_or(0) as i32,
                    g.cancel_hotkey.unwrap_or(0) as i32,
                ]
            };

            let cur_gen = tas::engine::keybinds_generation();
            let capturing = tas::engine::is_hotkey_capture_active();
            if capturing || cur_gen != last_gen || was_capturing {
                // Sync held state without firing so keybind recording / updates never fire immediately.
                for (i, &vk) in vks.iter().enumerate() {
                    prev[i] = vk != 0 && key_down(vk);
                }
                last_gen = cur_gen;
                was_capturing = capturing;
                continue;
            }

            let mut pressed = [false; 8];
            for (i, &vk) in vks.iter().enumerate() {
                if vk != 0 {
                    let down = key_down(vk);
                    pressed[i] = down && !prev[i];
                    prev[i] = down;
                } else {
                    prev[i] = false;
                }
            }

            if pressed[0] {
                eprintln!("[wf-bot] shutdown hotkey pressed — shutting down cleanly");
                tas::persist_all_settings();
                tas::engine::request_shutdown();
                break;
            }
            if pressed[1] {
                let active = tas::engine::toggle_active();
                eprintln!(
                    "[wf-bot] autopilot {}",
                    if active { "ACTIVE" } else { "PAUSED" }
                );
            }
            if pressed[2] {
                let combat_on = tas::engine::toggle_combat();
                tas::persist_all_settings();
                eprintln!(
                    "[wf-bot] combat (auto_aim + autofire) {}",
                    if combat_on { "ON" } else { "OFF" }
                );
            }
            if pressed[3] {
                let on = tas::engine::toggle_auto_aim();
                tas::persist_all_settings();
                eprintln!("[wf-bot] auto_aim {}", if on { "ON" } else { "OFF" });
            }
            if pressed[4] {
                let on = tas::engine::toggle_autofire();
                tas::persist_all_settings();
                eprintln!("[wf-bot] autofire {}", if on { "ON" } else { "OFF" });
            }
            if pressed[5] {
                let cur = tas::abilities_store::current_config();
                let next = !cur.enabled;
                let _ = tas::abilities_store::set_enabled(next);
                eprintln!("[wf-bot] abilities {}", if next { "ON" } else { "OFF" });
            }
            if pressed[6] {
                let on = tas::dev_api::toggle_esp_enabled();
                eprintln!("[wf-bot] esp {}", if on { "ON" } else { "OFF" });
            }
            if pressed[7] {
                tas::dev_api::cancel_all();
                eprintln!("[wf-bot] cancel hotkey pressed");
            }
        }
    });
}

fn cli_arg_value(flag: &str) -> Option<String> {
    std::env::args().skip_while(|a| a != flag).nth(1)
}

fn cli_has_flag(flag: &str) -> bool {
    std::env::args().any(|a| a == flag)
}

fn install_panic_hook() {
    thread_local! {
        static IN_PANIC_HOOK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tas::try_persist_all_settings();
        let reentrant = IN_PANIC_HOOK.with(|flag| {
            let was = flag.get();
            flag.set(true);
            was
        });
        if !reentrant {
            let thread = std::thread::current();
            let name = thread.name().unwrap_or("<unnamed>");
            let loc = info
                .location()
                .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                .unwrap_or_else(|| "<unknown>".to_owned());
            let payload = info
                .payload()
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
                .unwrap_or("<non-string panic>");
            let bt = std::backtrace::Backtrace::force_capture();
            let entry = format!(
                "[{}] thread={name} panic at {loc}: {payload}\n{bt}\n",
                replay::now_unix_ms()
            );
            if let Some(dir) = replay::replays_root().parent() {
                let _ = std::fs::create_dir_all(dir);
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(dir.join("panic.log"))
                {
                    use std::io::Write;
                    let _ = f.write_all(entry.as_bytes());
                }
            }
            // Write stderr fallibly: GUI/headless Windows processes may have no attached stderr handle.
            let _ = std::io::Write::write_all(
                &mut std::io::stderr(),
                format!("[wf-bot] {entry}").as_bytes(),
            );
            IN_PANIC_HOOK.with(|flag| flag.set(false));
        }
        default_hook(info);
    }));
}

fn main() {
    install_panic_hook();
    install_shutdown_handlers();
    #[cfg(windows)]
    unsafe {
        SetProcessDpiAwarenessContext(-4);
        timeBeginPeriod(1);
        D3DKMTSetProcessSchedulingPriorityClass(GetCurrentProcess(), 5);
    }

    let pid = cli_arg_value("--pid").and_then(|v| v.parse().ok());
    let config_path = cli_arg_value("--config");
    let headless = cli_has_flag("--headless");
    tas::engine::load_config_toml(config_path.as_deref());

    let shared = Arc::new(RwLock::new(Shared {
        snapshot: None,
        error: "Подключение…".into(),
    }));
    let port = tas::configured_port();
    let instance_lock = match InstanceLock::acquire_named(&format!("Local\\wf-bot-{port}")) {
        Ok(lock) => lock,
        Err(err) => {
            eprintln!("[wf-bot] {err}; exiting");
            std::process::exit(1);
        }
    };

    reader::start(shared.clone(), pid);
    let engine_handles = tas::engine::start(shared.clone());
    tas::dev_api::start(shared);
    // Linux: the uinput device must be open before the first input tick (`prime_platform_device`).
    #[cfg(target_os = "linux")]
    runtime::input_lease::prime_platform_device();
    spawn_hotkeys();

    eprintln!(
        "[wf-bot] listening on 127.0.0.1:{port} (Insert: overlay, F8: walk, F7: combat, End: shutdown)"
    );

    if headless {
        while !tas::engine::shutdown_requested() {
            std::thread::sleep(Duration::from_millis(50));
        }
        tas::persist_all_settings();
        tas::engine::release_all();
        engine_handles.join();
        drop(instance_lock);
        eprintln!("[wf-bot] shutdown complete");
    } else {
        overlay::run(port, move || {
            tas::persist_all_settings();
            tas::engine::request_shutdown();
            tas::engine::release_all();
            engine_handles.join();
            drop(instance_lock);
            eprintln!("[wf-bot] shutdown complete");
        });
    }
}

#[cfg(test)]
mod tests {
    use super::InstanceLock;

    #[test]
    fn instance_lock_blocks_second_holder_until_dropped() {
        let name = format!("Local\\wf-bot-test-{}", std::process::id());
        let first = InstanceLock::acquire_named(&name).expect("first lock must succeed");
        assert!(InstanceLock::acquire_named(&name).is_err(), "second lock must fail while first is held");
        drop(first);
        let reacquired = InstanceLock::acquire_named(&name).expect("reacquire after drop must succeed");
        drop(reacquired);
    }
}

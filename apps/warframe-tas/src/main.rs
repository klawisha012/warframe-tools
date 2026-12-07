//! Headless `warframe-tas.exe`: 3D TAS movement & mid-flight combat daemon.
//! Controlled via `wf-dev` CLI (HTTP `127.0.0.1:17845`), global hotkeys (`F8` / configured toggle
//! and `End` for clean shutdown), and TOML config (`config/keybinds.toml`, `config/tas.toml`).

use std::sync::{Arc, RwLock};
use std::time::Duration;

pub use wf_mem::{
    aim, geometry, label, names, project, rarity, reader,
    router, vitals, Name, Object, Rarity, Shared, Snapshot, LIVE, LIVE_PLAYER, LIVE_VITALS,
    LIVE_WEAPON,
};
pub use wf_proto as dev_proto;
pub use wf_replay::{replay, scene};

pub mod runtime;
pub mod tas;
pub mod ui;
pub mod ui_vision;

pub mod walk {
    pub fn active() -> bool {
        crate::tas::engine::is_active()
    }
}

const VK_F8: i32 = 0x77;
const VK_END: i32 = 0x23;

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
            return Err(format!("another warframe-tas instance already holds {name}"));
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
                Err(format!("another warframe-tas instance already holds {name}"))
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
fn key_down(vk: i32) -> bool {
    (unsafe { GetAsyncKeyState(vk) }) < 0
}
#[cfg(target_os = "linux")]
fn key_down(vk: i32) -> bool {
    wf_mem::keys::vk_down(vk as u32)
}

fn spawn_hotkeys() {
    std::thread::spawn(|| {
        let (mut f8_prev, mut cfg_prev, mut end_prev) = (false, false, false);
        while !tas::engine::shutdown_requested() {
            std::thread::sleep(Duration::from_millis(30));

            let end = key_down(VK_END);
            let end_press = end && !end_prev;
            end_prev = end;
            if end_press {
                eprintln!("[warframe-tas] End pressed — shutting down cleanly");
                tas::engine::request_shutdown();
                break;
            }

            let f8 = key_down(VK_F8);
            let f8_press = f8 && !f8_prev;
            f8_prev = f8;

            let cfg_vk = tas::engine::CONFIG.lock().unwrap().hotkey as i32;
            let cfg_press = if cfg_vk != 0 && cfg_vk != VK_F8 {
                let down = key_down(cfg_vk);
                let press = down && !cfg_prev;
                cfg_prev = down;
                press
            } else {
                cfg_prev = false;
                false
            };

            if f8_press || cfg_press {
                let active = tas::engine::toggle_active();
                eprintln!(
                    "[warframe-tas] autopilot {}",
                    if active { "ACTIVE" } else { "PAUSED" }
                );
            }
        }
    });
}

fn cli_arg_value(flag: &str) -> Option<String> {
    std::env::args().skip_while(|a| a != flag).nth(1)
}

fn install_panic_hook() {
    thread_local! {
        static IN_PANIC_HOOK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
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
            // Write stderr fallibly: headless Windows daemons may have no attached stderr handle.
            let _ = std::io::Write::write_all(
                &mut std::io::stderr(),
                format!("[warframe-tas] {entry}").as_bytes(),
            );
            IN_PANIC_HOOK.with(|flag| flag.set(false));
        }
        default_hook(info);
    }));
}

fn main() {
    install_panic_hook();
    #[cfg(windows)]
    unsafe {
        SetProcessDpiAwarenessContext(-4);
        timeBeginPeriod(1);
        D3DKMTSetProcessSchedulingPriorityClass(GetCurrentProcess(), 5);
    }

    let pid = cli_arg_value("--pid").and_then(|v| v.parse().ok());
    let config_path = cli_arg_value("--config");
    tas::engine::load_config_toml(config_path.as_deref());

    let shared = Arc::new(RwLock::new(Shared {
        snapshot: None,
        error: "Подключение…".into(),
    }));
    let port = tas::configured_port();
    let _instance_lock = match InstanceLock::acquire_named(&format!("Local\\warframe-tas-{port}")) {
        Ok(lock) => lock,
        Err(err) => {
            eprintln!("[warframe-tas] {err}; exiting");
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
        "[warframe-tas] headless daemon listening on 127.0.0.1:{port} (F8/toggle: pause/resume, End: shutdown)"
    );

    while !tas::engine::shutdown_requested() {
        std::thread::sleep(Duration::from_millis(50));
    }

    tas::engine::release_all();
    engine_handles.join();
    eprintln!("[warframe-tas] shutdown complete");
}

#[cfg(test)]
mod tests {
    use super::InstanceLock;

    #[test]
    fn instance_lock_blocks_second_holder_until_dropped() {
        let name = format!("Local\\warframe-tas-test-{}", std::process::id());
        let first = InstanceLock::acquire_named(&name).expect("first lock must succeed");
        assert!(InstanceLock::acquire_named(&name).is_err(), "second lock must fail while first is held");
        drop(first);
        let reacquired = InstanceLock::acquire_named(&name).expect("reacquire after drop must succeed");
        drop(reacquired);
    }
}

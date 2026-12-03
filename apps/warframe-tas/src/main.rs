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

#[link(name = "winmm")]
extern "system" {
    fn timeBeginPeriod(ms: u32) -> u32;
}
#[link(name = "gdi32")]
extern "system" {
    fn D3DKMTSetProcessSchedulingPriorityClass(process: isize, class: i32) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> isize;
    fn CreateMutexW(attrs: *const std::ffi::c_void, initial_owner: i32, name: *const u16) -> isize;
    fn GetLastError() -> u32;
    fn CloseHandle(handle: isize) -> i32;
}

const ERROR_ALREADY_EXISTS: u32 = 183;

struct InstanceLock(isize);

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

impl Drop for InstanceLock {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { CloseHandle(self.0); }
        }
    }
}
#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(key: i32) -> i16;
    fn SetProcessDpiAwarenessContext(value: isize) -> i32;
}

fn spawn_hotkeys() {
    std::thread::spawn(|| {
        let (mut f8_prev, mut cfg_prev, mut end_prev) = (false, false, false);
        while !tas::engine::shutdown_requested() {
            std::thread::sleep(Duration::from_millis(30));

            let end = unsafe { GetAsyncKeyState(VK_END) } < 0;
            let end_press = end && !end_prev;
            end_prev = end;
            if end_press {
                eprintln!("[warframe-tas] End pressed — shutting down cleanly");
                tas::engine::request_shutdown();
                break;
            }

            let f8 = unsafe { GetAsyncKeyState(VK_F8) } < 0;
            let f8_press = f8 && !f8_prev;
            f8_prev = f8;

            let cfg_vk = tas::engine::CONFIG.lock().unwrap().hotkey as i32;
            let cfg_press = if cfg_vk != 0 && cfg_vk != VK_F8 {
                let down = unsafe { GetAsyncKeyState(cfg_vk) } < 0;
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

fn main() {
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

//! Headless `warframe-tas.exe`: 3D TAS movement & mid-flight combat daemon.
//! Controlled via `wf-dev` CLI (HTTP `127.0.0.1:17845`), global hotkeys (`F8` / configured toggle
//! and `End` for clean shutdown), and TOML config (`config/keybinds.toml`, `config/tas.toml`).

use std::sync::{Arc, RwLock};
use std::time::Duration;

pub use wf_mem::{
    aim, cache, geometry, is_selected, label, names, nav, presets, project, rarity, reader,
    router, vitals, Name, Object, Rarity, Shared, Snapshot, LIVE, LIVE_PLAYER, LIVE_VITALS,
    LIVE_WEAPON,
};
pub use wf_proto as dev_proto;
pub use wf_replay::{map_render, replay, scene};

pub mod runtime;
pub mod tas;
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

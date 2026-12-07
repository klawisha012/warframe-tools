//! Thin world-state statics (`router` & `aim` shims) required by `reader.rs` inside `warframe-tas`.
//! Holds only shared read-only world data — zero legacy routing, walking, or aim logic.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, RwLock};

pub mod router_shim {
    use super::*;

    pub static GEOM: RwLock<Option<Arc<crate::geometry::Geometry>>> = RwLock::new(None);
    pub static COLLISION: RwLock<Option<Arc<crate::geometry::Geometry>>> = RwLock::new(None);
    pub static VISUAL_STATIC: RwLock<Option<Arc<crate::geometry::GeometrySnap>>> = RwLock::new(None);
    pub static LIVE_HUD_GEOM_ENABLED: AtomicBool = AtomicBool::new(false);
    pub static DYNAMIC_OBSTACLES: RwLock<Vec<crate::geometry::DynamicObstacle>> = RwLock::new(Vec::new());
}

pub mod aim_shim {
    /// PhysX query mask bits (word0) that block line-of-sight.
    pub const VIEW_BITS: u32 = 0x22;
    /// Default head height above feet (m).
    #[allow(dead_code)]
    pub const HEAD: f32 = 1.6;

    /// Static non-trigger sight-blocking geometry predicate used by `reader.rs`.
    pub fn blocks_view(s: &crate::geometry::ShapeInfo) -> bool {
        use crate::geometry::{FLAG_SCENE_QUERY, FLAG_TRIGGER};
        !s.dynamic
            && s.flags & FLAG_SCENE_QUERY != 0
            && s.flags & FLAG_TRIGGER == 0
            && s.query[0] & VIEW_BITS != 0
    }

    #[cfg(windows)]
    #[link(name = "user32")]
    extern "system" {
        fn GetAsyncKeyState(key: i32) -> i16;
        fn GetForegroundWindow() -> isize;
        fn GetWindowThreadProcessId(window: isize, pid: *mut u32) -> u32;
    }

    /// First currently pressed keyboard VK (excluding mouse buttons), for GUI hotkey binding.
    #[cfg(windows)]
    pub fn pressed_key() -> Option<u32> {
        (0x08..0xFF).find(|&k| unsafe { GetAsyncKeyState(k as i32) } < 0)
    }
    // stub: key state (GetAsyncKeyState) backend lands in phase 3.
    #[cfg(not(windows))]
    pub fn pressed_key() -> Option<u32> { None }

    pub fn key_name(k: u32) -> String {
        match k {
            0 => "нет".into(),
            0x70..=0x87 => format!("F{}", k - 0x6F),
            0x30..=0x39 | 0x41..=0x5A => (k as u8 as char).to_string(),
            _ => format!("0x{k:02X}"),
        }
    }

    #[cfg(windows)]
    pub fn foreground_pid() -> u32 {
        let mut p = 0;
        unsafe {
            if GetWindowThreadProcessId(GetForegroundWindow(), &mut p) != 0 {
                p
            } else {
                0
            }
        }
    }
    // stub: window focus (GetForegroundWindow) backend lands in phase 3.
    #[cfg(not(windows))]
    pub fn foreground_pid() -> u32 { 0 }

    #[cfg(windows)]
    pub fn game_focused(pid: u32) -> bool {
        foreground_pid() == pid
    }
    // stub: window focus backend lands in phase 3.
    #[cfg(not(windows))]
    pub fn game_focused(_: u32) -> bool { false }
}

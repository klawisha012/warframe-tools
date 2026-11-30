//! Thin world-state statics (`router` & `aim` shims) required by `reader.rs` inside `warframe-tas`.
//! Holds only shared read-only world data — zero legacy routing, walking, or aim logic.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

pub mod router_shim {
    use super::*;

    #[allow(dead_code)]
    #[derive(Clone, Default)]
    pub struct Selection {
        pub exact: HashSet<String>,
        pub hierarchy: HashSet<String>,
        pub categories: HashSet<String>,
        pub rarity: [bool; 4],
    }

    pub static NAV: RwLock<Option<Arc<crate::nav::Nav>>> = RwLock::new(None);
    pub static GEOM: RwLock<Option<Arc<crate::geometry::Geometry>>> = RwLock::new(None);
    pub static COLLISION: RwLock<Option<Arc<crate::geometry::Geometry>>> = RwLock::new(None);
    pub static VISUAL_STATIC: RwLock<Option<Arc<crate::geometry::GeometrySnap>>> = RwLock::new(None);
    pub static LIVE_HUD_GEOM_ENABLED: AtomicBool = AtomicBool::new(false);
    pub static CLEARANCE: RwLock<Option<Arc<crate::geometry::WorldClearance>>> = RwLock::new(None);
    pub static DYNAMIC_OBSTACLES: RwLock<Vec<crate::geometry::DynamicObstacle>> = RwLock::new(Vec::new());
    pub static SELECTION: Mutex<Option<Selection>> = Mutex::new(None);
    pub static DIRTY_GEN: AtomicU64 = AtomicU64::new(0);

    pub fn notify_dirty() {
        DIRTY_GEN.fetch_add(1, Ordering::Release);
    }

    #[cfg(test)]
    pub static FULL_CHAIN: AtomicBool = AtomicBool::new(true);

    #[cfg(test)]
    #[derive(Default)]
    pub struct State;

    #[cfg(test)]
    pub struct DummyRoute {
        pub stops: Vec<usize>,
        pub total: f32,
        pub unreachable: usize,
        pub skipped: usize,
        pub crossings: usize,
        pub player_off_mesh: bool,
        pub legs: Vec<usize>,
    }

    #[cfg(test)]
    pub fn compute_for_test(
        _snap: &crate::Snapshot,
        _sel: &Selection,
        _nav: Option<&crate::nav::Nav>,
        _cache: &mut State,
    ) -> DummyRoute {
        DummyRoute {
            stops: Vec::new(),
            total: 0.0,
            unreachable: 0,
            skipped: 0,
            crossings: 0,
            player_off_mesh: false,
            legs: Vec::new(),
        }
    }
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

    #[link(name = "user32")]
    extern "system" {
        fn GetAsyncKeyState(key: i32) -> i16;
        fn GetForegroundWindow() -> isize;
        fn GetWindowThreadProcessId(window: isize, pid: *mut u32) -> u32;
    }

    /// First currently pressed keyboard VK (excluding mouse buttons), for GUI hotkey binding.
    pub fn pressed_key() -> Option<u32> {
        (0x08..0xFF).find(|&k| unsafe { GetAsyncKeyState(k as i32) } < 0)
    }

    pub fn key_name(k: u32) -> String {
        match k {
            0 => "нет".into(),
            0x70..=0x87 => format!("F{}", k - 0x6F),
            0x30..=0x39 | 0x41..=0x5A => (k as u8 as char).to_string(),
            _ => format!("0x{k:02X}"),
        }
    }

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

    pub fn game_focused(pid: u32) -> bool {
        foreground_pid() == pid
    }
}

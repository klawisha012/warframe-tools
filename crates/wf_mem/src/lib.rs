//! `wf_mem`: Isolated read-only Win32 `ReadProcessMemory` adapter, vitals, entity catalog, and tile cache.

pub mod cache;
pub mod capability_reader;
pub mod hud_waypoint;
pub mod names;
pub mod offsets;
pub mod presets;
pub mod reader;
#[allow(dead_code)]
pub mod route;
pub mod vitals;
pub mod world_shims;

pub mod geometry {
    pub use wf_spatial::physx::*;
}
pub mod nav {
    pub use wf_spatial::navmesh::*;
    pub use wf_spatial::off_mesh::*;
}

pub use hud_waypoint::{
    latest_hud_waypoint, latest_hud_waypoint_telemetry, HudDoorwayWaypoint, LIVE_HUD_WAYPOINT,
};
pub use world_shims::aim_shim as aim;
pub use world_shims::router_shim as router;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rarity {
    Common,
    Uncommon,
    Rare,
    Unknown,
}

impl Rarity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Common => "обычн.",
            Self::Uncommon => "необычн.",
            Self::Rare => "редк.",
            Self::Unknown => "прочее",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Common => "common",
            Self::Uncommon => "uncommon",
            Self::Rare => "rare",
            Self::Unknown => "unknown",
        }
    }

    pub fn name(self) -> &'static str {
        self.code()
    }

    pub fn index(self) -> usize {
        match self {
            Self::Common => 0,
            Self::Uncommon => 1,
            Self::Rare => 2,
            Self::Unknown => 3,
        }
    }
}

pub fn rarity(name: &str) -> Rarity {
    if name.contains("Uncommon") {
        Rarity::Uncommon
    } else if name.contains("Rare") {
        Rarity::Rare
    } else if name.contains("Common") || name == "NewLokaDogTagPickup" {
        Rarity::Common
    } else {
        Rarity::Unknown
    }
}

#[derive(Clone)]
pub struct Name {
    pub name_ru: String,
    pub kind: String,
}

#[derive(Clone)]
pub struct Object {
    pub pos: [f32; 3],
    pub kind: String,
    pub hierarchy: Vec<String>,
    pub categories: Vec<String>,
    pub projected: Option<[f32; 2]>,
    pub distance: f32,
    pub rarity: Rarity,
    pub head: Option<[f32; 3]>,
    pub service: bool,
}

#[derive(Clone)]
pub struct Snapshot {
    pub pid: u32,
    pub rect: [i32; 4],
    pub objects: Arc<Vec<Object>>,
    pub catalog: Arc<Vec<Object>>,
    pub names: Arc<HashMap<String, Name>>,
    pub partial: bool,
    pub hidden: bool,
    pub updated: Instant,
    pub frame_captured: Instant,
    pub in_operator: bool,
    pub camera: u64,
    pub avatar: u64,
    pub matrix: [f32; 16],
    pub player: [f32; 3],
}

pub static LIVE: RwLock<Option<[f32; 16]>> = RwLock::new(None);
pub static LIVE_PLAYER: RwLock<Option<[f32; 3]>> = RwLock::new(None);
pub static LIVE_VITALS: RwLock<vitals::PlayerVitals> = RwLock::new(vitals::PlayerVitals {
    hp: None,
    base_max_hp: None,
    shield: None,
    energy: None,
    dead: None,
});
pub static LIVE_WEAPON: RwLock<vitals::WeaponState> = RwLock::new(vitals::WeaponState {
    active_slot: vitals::WeaponSlot::Primary,
    clip_size: None,
    ammo_in_clip: None,
    reserve_ammo: None,
});

pub struct Shared {
    pub snapshot: Option<Snapshot>,
    pub error: String,
}

pub fn project(m: &[f32; 16], p: &[f32; 3]) -> Option<[f32; 2]> {
    let clip = |k| p[0] * m[k] + p[1] * m[4 + k] + p[2] * m[8 + k] + m[12 + k];
    let w = clip(3);
    if !w.is_finite() || w <= 0.01 {
        return None;
    }
    let x = clip(0) / w;
    let y = clip(1) / w;
    if !x.is_finite() || !y.is_finite() || x.abs() > 0.98 || y.abs() > 0.98 {
        None
    } else {
        Some([(1.0 + x) / 2.0, (1.0 - y) / 2.0])
    }
}

pub fn label(name: &str, names: &HashMap<String, Name>) -> String {
    match names.get(name) {
        Some(info) => format!(
            "{}{}",
            if info.kind == "description" { "" } else { "≈ " },
            info.name_ru
        ),
        None => format!("≈ {name}"),
    }
}

pub fn is_selected(
    object: &Object,
    exact: &HashSet<String>,
    hierarchy: &HashSet<String>,
    categories: &HashSet<String>,
    rarities: &[bool; 4],
) -> bool {
    rarities[object.rarity.index()]
        && (exact.contains(&object.kind)
            || object.hierarchy.iter().any(|h| hierarchy.contains(h))
            || object.categories.iter().any(|c| categories.contains(c)))
}

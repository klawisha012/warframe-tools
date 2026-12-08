//! `wf_mem`: Isolated read-only Win32 `ReadProcessMemory` adapter, vitals, and entity catalog.

pub mod capability_reader;
pub mod hud_waypoint;
pub mod names;
pub mod offsets;
pub mod reader;
#[cfg(target_os = "linux")]
mod sys_input_linux;
#[cfg(target_os = "linux")]
mod sys_proc_linux;
#[cfg(target_os = "linux")]
mod sys_x11_linux;
#[cfg(target_os = "linux")]
pub use sys_x11_linux::desktop_size;
/// Путь `EE.log` подключённой игры (ADR 0029): `WF_TAS_EELOG` важнее файловой системы.
#[cfg(target_os = "linux")]
pub use sys_proc_linux::game_ee_log_path;
/// Окно игры для захвата экрана: `Some` (X11 id), только когда подходит ровно одно окно `Warframe`.
#[cfg(target_os = "linux")]
pub fn find_game_window(pid: Option<u32>) -> Option<u64> {
    sys_x11_linux::find_game_window(pid).ok().map(|(window, _)| window)
}
/// Активное окно переднего плана (аналог `GetForegroundWindow`): X11 id настоящего окна клиента;
/// `None`, если активно Wayland-окно (плейсхолдер KWin) или активного окна нет.
#[cfg(target_os = "linux")]
pub fn active_window() -> Option<u64> {
    sys_x11_linux::active_window_id()
}
/// `[x, y, ширина, высота]` окна в экранных координатах; `None` — окно уничтожено или X11 недоступен.
#[cfg(target_os = "linux")]
pub fn window_rect(hwnd: u64) -> Option<[i32; 4]> {
    sys_x11_linux::client_rect(hwnd).ok()
}
/// Окно существует и отображается (не свёрнуто), как `IsWindow && !IsIconic`; уничтоженное — `false`.
#[cfg(target_os = "linux")]
pub fn window_usable(hwnd: u64) -> bool {
    sys_x11_linux::is_viewable(hwnd) == Ok(true)
}
/// Global key state on Linux: evdev codes and Windows virtual-key codes (`vk_down`, `pressed_keys`, `lowest_vk`).
#[cfg(target_os = "linux")]
pub mod keys {
    pub use super::sys_input_linux::{evdev_to_vk, lowest_vk, pressed_keys, vk_down, vk_to_evdev};
}
pub mod vitals;
pub mod world_shims;

#[cfg(not(any(windows, target_os = "linux")))]
compile_error!("wf_mem supports Windows and Linux only");

pub mod geometry {
    pub use wf_spatial::physx::*;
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weakpoint {
    pub pos: [f32; 3],
    pub multiplier: f32,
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
    /// Vulnerable hit locations sorted by damage multiplier descending (highest multiplier first).
    pub weakpoints: Vec<Weakpoint>,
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

/// Classifies a live `HitProxy` entity as an enemy weakspot and returns its damage multiplier.
/// Returns `None` for non-weakpoint proxies (doors, shields, full-body shells, player/railjack proxies).
pub fn classify_hitproxy_weakpoint_multiplier(name: &str, hierarchy: &[String]) -> Option<f32> {
    let is_hitproxy = hierarchy.iter().any(|h| h == "HitProxy")
        || name.to_ascii_lowercase().contains("hitproxy")
        || name.to_ascii_lowercase().contains("weakspot")
        || name.to_ascii_lowercase().contains("weakpoint");
    if !is_hitproxy {
        return None;
    }
    let low = name.to_ascii_lowercase();
    if low.contains("fullbody")
        || low.contains("door")
        || low.contains("shield")
        || low.contains("melee")
        || low.contains("tenno")
        || low.contains("railjack")
        || low.contains("operator")
        || low.contains("pet")
        || low.contains("sentinel")
        || low.contains("kubrow")
        || low.contains("kavat")
        || low.contains("deathorb")
        || low.contains("valve")
    {
        return None;
    }
    if low.contains("weakspot")
        || low.contains("weakpoint")
        || low.contains("synovia")
        || low.contains("vent")
        || low.contains("face")
        || low.contains("head")
    {
        return Some(4.0);
    }
    if low.contains("backpack")
        || low.contains("battery")
        || low.contains("belly")
        || low.contains("back")
        || low.contains("shoulder")
        || low.contains("chest")
        || low.contains("core")
        || low.contains("tumor")
        || low.contains("pod")
    {
        return Some(3.0);
    }
    if low.contains("leg")
        || low.contains("limb")
        || low.contains("cable")
        || low.contains("barrel")
        || low.contains("gun")
        || low.contains("tendril")
        || low.contains("tentacle")
    {
        return Some(2.0);
    }
    None
}

/// Resolves all known vulnerable hit locations for an enemy avatar, sorted by damage multiplier descending.
/// Combines live attached `HitProxy` weakspots with `Avatar.headPosition` (`+0x4B0`) and archetype rules.
pub fn resolve_enemy_weakpoints(
    kind: &str,
    hierarchy: &[String],
    pos: [f32; 3],
    head: Option<[f32; 3]>,
    attached_proxies: &[Weakpoint],
) -> Vec<Weakpoint> {
    let mut out: Vec<Weakpoint> = attached_proxies
        .iter()
        .copied()
        .filter(|w| w.multiplier > 1.0 && w.pos.iter().all(|v| v.is_finite()))
        .collect();

    let low = kind.to_ascii_lowercase();
    let has = |needle: &str| {
        low.contains(needle)
            || hierarchy.iter().any(|h| h.to_ascii_lowercase().contains(needle))
    };

    // Weakspot-gated bosses: only vulnerable on active HitProxy weakspots (vents/legs/belly/synovia).
    let proxy_only_boss = has("sargasruk")
        || has("lechkril")
        || has("juggernaut")
        || has("lephantis")
        || has("golem")
        || has("thumper")
        || has("jackal")
        || has("exploiter")
        || has("profittaker");

    if !proxy_only_boss {
        if has("nox") || has("chemstrike") {
            if let Some(h) = head {
                out.push(Weakpoint { pos: h, multiplier: 4.0 });
            }
        } else if has("moa") || has("walker") || has("biped") {
            // MOA fanny-pack/head weakpoint (3.0x); legs are 0.5x.
            let wp = head.unwrap_or([pos[0], pos[1] + 0.95, pos[2]]);
            out.push(Weakpoint { pos: wp, multiplier: 3.0 });
        } else if has("osprey") || has("drone") || has("regulator") {
            let wp = head.unwrap_or(pos);
            out.push(Weakpoint { pos: wp, multiplier: 2.0 });
        } else if has("corpus") || has("infested") || has("ancient") || has("charger") || has("sentient") {
            if let Some(h) = head {
                out.push(Weakpoint { pos: h, multiplier: 2.0 });
            }
        } else if let Some(h) = head {
            // Standard humanoid head weakpoint (Grineer / Corrupted / Scaldra / generic Avatar).
            out.push(Weakpoint { pos: h, multiplier: 3.0 });
        }
    }

    out.sort_by(|a, b| b.multiplier.total_cmp(&a.multiplier));
    out
}

#[cfg(test)]
mod weakpoint_tests {
    use super::*;

    #[test]
    fn hitproxy_classifier_filters_generic_and_ranks_weakspots() {
        let hp = vec!["HitProxy".to_owned()];
        assert_eq!(classify_hitproxy_weakpoint_multiplier("GrineerFullBody", &hp), None);
        assert_eq!(classify_hitproxy_weakpoint_multiplier("OperatorDoorHitProxy", &hp), None);
        assert_eq!(classify_hitproxy_weakpoint_multiplier("LasrianEmplacemenShieldHitproxy", &hp), None);
        assert_eq!(classify_hitproxy_weakpoint_multiplier("BossVentHitProxy", &hp), Some(4.0));
        assert_eq!(classify_hitproxy_weakpoint_multiplier("JuggernautBellyWeakSpotProxy", &hp), Some(4.0));
        assert_eq!(classify_hitproxy_weakpoint_multiplier("SargasChestHitProxy", &hp), Some(3.0));
        assert_eq!(classify_hitproxy_weakpoint_multiplier("JackalLegHitProxy", &hp), Some(2.0));
    }

    #[test]
    fn resolve_weakpoints_sorts_by_max_multiplier_and_gates_bosses() {
        let pos = [10.0, 0.0, 0.0];
        let head = Some([10.0, 1.8, 0.0]);
        let proxy = [Weakpoint { pos: [10.0, 1.2, 0.3], multiplier: 4.0 }];
        let wps = resolve_enemy_weakpoints("RifleLancerAvatar", &[], pos, head, &proxy);
        assert_eq!(wps.len(), 2);
        assert_eq!(wps[0].multiplier, 4.0);
        assert_eq!(wps[1].multiplier, 3.0);

        // Weakspot-gated boss with no active HitProxy produces zero weakpoints (do not aim at invulnerable body).
        let boss = resolve_enemy_weakpoints("SargasRukAvatar", &[], pos, head, &[]);
        assert!(boss.is_empty());

        // Nox helmet gets 4.0x.
        let nox = resolve_enemy_weakpoints("GrineerNoxAvatar", &[], pos, head, &[]);
        assert_eq!(nox.len(), 1);
        assert_eq!(nox[0].multiplier, 4.0);
    }
}

//! `wf_mem`: Isolated read-only Win32 `ReadProcessMemory` adapter, vitals, and entity catalog.

pub mod ability_reader;
pub mod capability_reader;
pub mod hud_waypoint;
pub mod names;
pub mod offsets;
pub mod portau_reader;
pub mod reader;
pub mod type_info;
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

pub use ability_reader::{
    latest_abilities, read_ability_bar, AbilityBarSnapshot, LIVE_ABILITIES,
};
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveTargetTrack {
    pub addr: u64,
    pub pos: [f32; 3],
    pub aim_pos: [f32; 3],
    pub vel: [f32; 3],
    pub alive: bool,
    pub updated: Instant,
}

#[derive(Clone)]
pub struct Object {
    pub address: u64,
    pub handle: u64,
    pub pos: [f32; 3],
    pub kind: String,
    pub hierarchy: Vec<String>,
    pub categories: Vec<String>,
    pub projected: Option<[f32; 2]>,
    pub distance: f32,
    pub rarity: Rarity,
    pub head: Option<[f32; 3]>,
    /// Live world-space entity AABB `(boundsMin +0x100, boundsMax +0x110)` when valid.
    pub bounds: Option<([f32; 3], [f32; 3])>,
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
pub static LIVE_CAMERA_POS: RwLock<Option<[f32; 3]>> = RwLock::new(None);
pub static LIVE_PLAYER: RwLock<Option<[f32; 3]>> = RwLock::new(None);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveTargetKind {
    Enemy,
    Destructible,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveTargetRef {
    pub addr: u64,
    pub handle: u64,
    pub kind: LiveTargetKind,
}

/// Currently locked combat target polled at ~1 kHz for zero-lag posture tracking and liveness.
pub static LIVE_TARGET_REF: RwLock<Option<LiveTargetRef>> = RwLock::new(None);
pub static LIVE_TARGET_TRACK: RwLock<Option<LiveTargetTrack>> = RwLock::new(None);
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
/// Active held weapon's Incarnon charge/mode state polled at ~250 Hz in the fast memory thread.
pub static LIVE_INCARNON: RwLock<vitals::IncarnonRead> =
    RwLock::new(vitals::IncarnonRead::Unavailable);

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
    if let Some(alias) = names::lookup_alias(name) {
        return alias.to_owned();
    }
    match names.get(name) {
        Some(info) if info.kind == "description" => info.name_ru.clone(),
        Some(info) if info.kind != "unknown" => format!("≈ {}", info.name_ru),
        _ => name.to_owned(),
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

/// Returns `true` for non-hostile `LotusNpcAvatar` subclasses (defense pods/objectives,
/// hostages, excavators, vehicles, player clones/decoys, specters, syndicate allies, hub/ship NPCs).
pub fn is_non_hostile_npc(name: &str, hierarchy: &[String]) -> bool {
    let has_exact = |s: &str| hierarchy.iter().any(|x| x == s);
    if has_exact("DefenseAvatar")
        || has_exact("BaseSyndicateAllyAvatar")
        || has_exact("MotorcycleAvatar")
        || has_exact("LotusVehicleAvatar")
        || has_exact("LotusCloneAvatar")
        || has_exact("LotusMirrorAvatar")
        || has_exact("TennoReplicantChromaAvatar")
        || has_exact("QuadrupedVIPAvatar")
        || has_exact("ShipBaseAvatar")
        || has_exact("CrewShipAvatar")
        || has_exact("DropshipAvatar")
        || has_exact("HunterShipAvatar")
        || has_exact("Orbiter")
    {
        return true;
    }
    let matches_any = |s: &str| {
        let low = s.to_ascii_lowercase();
        [
            "ally",
            "friendly",
            "defense",
            "cryopod",
            "excavator",
            "miningdrill",
            "hostage",
            "prisoner",
            "defector",
            "operative",
            "rescuetarget",
            "protectiontarget",
            "tennotarget",
            "hijackcore",
            "hijackrover",
            "escort",
            "decoy",
            "sarynmolt",
            "rumbler",
            "effigy",
            "replicant",
            "hubavatar",
            "shipavatar",
            "displayavatar",
            "vendor",
            "railjackcrew",
            "kahl",
            "clem",
            "tennospecter",
            "vaporspecter",
            "phasespecter",
            "forcespecter",
            "cosmicspecter",
            "syndicatespecter",
            "maggot",
            "infestedlarva",
            "niduslarva",
            "infestedgrub",
            "broodmotherpod",
            "dropship",
            "huntership",
        ]
        .iter()
        .any(|k| low.contains(k))
    };
    matches_any(name) || hierarchy.iter().any(|h| matches_any(h))
}

fn is_low_profile_enemy(kind: &str, hierarchy: &[String]) -> bool {
    let has = |needle: &str| {
        kind.to_ascii_lowercase().contains(needle)
            || hierarchy.iter().any(|h| h.to_ascii_lowercase().contains(needle))
    };
    has("crawler")
        || has("charger")
        || has("quadruped")
        || has("hyekka")
        || has("drahk")
        || has("kavat")
        || has("kubrow")
        || has("catbrow")
        || has("hound")
        || has("roller")
        || has("latcher")
        || has("maggot")
        || has("osprey")
        || has("drone")
        || has("regulator")
        || has("turret")
        || has("camera")
        || has("sentinel")
        || has("moa")
        || has("walker")
        || has("biped")
}

/// Validates that `Avatar.headPosition` (`+0x4B0`) height above `Entity.position` (`+0x70`)
/// is anatomically plausible across all postures (standing, crouched, knocked down, jumped/lifted).
pub fn is_valid_head_dy(kind: &str, hierarchy: &[String], dy: f32) -> bool {
    if !dy.is_finite() || dy > 5.0 {
        return false;
    }
    if is_low_profile_enemy(kind, hierarchy) {
        dy >= 0.15
    } else {
        // Accepts crouched (`~0.7..1.05 m`), knocked-down/staggered (`~0.25..0.7 m`),
        // standing (`~1.4..2.0 m`), and jumped/lifted postures while rejecting floor-origin `[0]` values.
        dy >= 0.25
    }
}

/// Validates a world-space entity AABB `(boundsMin +0x100, boundsMax +0x110)` relative to `pos`.
pub fn valid_entity_bounds(pos: [f32; 3], bmin: [f32; 3], bmax: [f32; 3]) -> Option<([f32; 3], [f32; 3])> {
    if !bmin.iter().chain(bmax.iter()).all(|v| v.is_finite()) {
        return None;
    }
    let sx = bmax[0] - bmin[0];
    let sy = bmax[1] - bmin[1];
    let sz = bmax[2] - bmin[2];
    if !(0.15..=8.0).contains(&sx) || !(0.25..=6.5).contains(&sy) || !(0.15..=8.0).contains(&sz) {
        return None;
    }
    let cx = 0.5 * (bmin[0] + bmax[0]);
    let cy = 0.5 * (bmin[1] + bmax[1]);
    let cz = 0.5 * (bmin[2] + bmax[2]);
    let dist_sq = (cx - pos[0]).powi(2) + (cy - pos[1]).powi(2) + (cz - pos[2]).powi(2);
    if dist_sq > 5.0 * 5.0 {
        return None;
    }
    Some((bmin, bmax))
}

/// Resolves the live posture-aware head position from `Avatar.headPosition (+0x4B0)` and
/// `boundsMin/boundsMax (+0x100/+0x110)` so crouched, knocked-down, jumped, and lifted enemies
/// are tracked at their real animated height rather than a fixed standing offset.
pub fn resolve_posture_head(
    kind: &str,
    hierarchy: &[String],
    pos: [f32; 3],
    bounds: Option<([f32; 3], [f32; 3])>,
    raw_head: Option<[f32; 3]>,
) -> Option<[f32; 3]> {
    if let Some(h) = raw_head.filter(|h| h.iter().all(|v| v.is_finite())) {
        let d_root = ((h[0] - pos[0]).powi(2) + (h[1] - pos[1]).powi(2) + (h[2] - pos[2]).powi(2)).sqrt();
        let hdist = (h[0] - pos[0]).hypot(h[2] - pos[2]);
        let dy = h[1] - pos[1];
        if d_root >= 0.12 && hdist < 2.2 {
            if let Some((bmin, bmax)) = bounds {
                let pad = 0.45;
                let in_box = h[0] >= bmin[0] - pad
                    && h[0] <= bmax[0] + pad
                    && h[1] >= bmin[1] - pad
                    && h[1] <= bmax[1] + pad
                    && h[2] >= bmin[2] - pad
                    && h[2] <= bmax[2] + pad;
                if in_box {
                    return Some(h);
                }
            } else if is_valid_head_dy(kind, hierarchy, dy) {
                return Some(h);
            }
        }
    }
    // Fallback when `+0x4B0` is stale/un-animated (e.g. behind a wall): derive head height from live AABB
    // so crouched (`bmax.y - 0.22`) or jumped/lifted postures still track accurately.
    if let Some((bmin, bmax)) = bounds {
        let cx = 0.5 * (bmin[0] + bmax[0]);
        let cz = 0.5 * (bmin[2] + bmax[2]);
        let height = bmax[1] - bmin[1];
        let inset = (height * 0.14).clamp(0.12, 0.28);
        let hy = (bmax[1] - inset).max(bmin[1] + 0.15);
        return Some([cx, hy, cz]);
    }
    None
}

/// Estimated head height above `Entity.position` when `+0x4B0` is un-animated (e.g. behind walls).
pub fn estimate_head_height(kind: &str, hierarchy: &[String]) -> f32 {
    let has = |needle: &str| {
        kind.to_ascii_lowercase().contains(needle)
            || hierarchy.iter().any(|h| h.to_ascii_lowercase().contains(needle))
    };
    if has("osprey") || has("drone") || has("regulator") || has("sentinel") || has("camera") {
        0.0
    } else if has("crawler") || has("maggot") || has("roller") || has("latcher") {
        0.40
    } else if has("charger")
        || has("quadruped")
        || has("hyekka")
        || has("drahk")
        || has("kavat")
        || has("kubrow")
        || has("catbrow")
        || has("hound")
    {
        0.85
    } else if has("moa") || has("walker") || has("biped") {
        1.05
    } else {
        1.60
    }
}

/// Classifies a live `HitProxy` entity as a genuine enemy/boss weakspot and returns its damage multiplier.
/// Rejects generic level/prop/door/shield/full-body proxies so map props never pull aim to the floor.
pub fn classify_hitproxy_weakpoint_multiplier(name: &str, hierarchy: &[String]) -> Option<f32> {
    let low = name.to_ascii_lowercase();
    let is_hitproxy = hierarchy.iter().any(|h| h == "HitProxy")
        || low.contains("hitproxy")
        || low.contains("weakspot")
        || low.contains("weakpoint");
    if !is_hitproxy {
        return None;
    }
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
        || low.contains("grate")
    {
        return None;
    }
    if low.contains("weakspot") || low.contains("weakpoint") || low.contains("synovia") {
        return Some(4.0);
    }
    let is_boss_proxy = [
        "boss",
        "sargas",
        "kril",
        "juggernaut",
        "lephantis",
        "golem",
        "thumper",
        "jackal",
        "exploiter",
        "profittaker",
        "eidolon",
        "teralyst",
        "gantulyst",
        "hydrolyst",
    ]
    .iter()
    .any(|k| low.contains(k));
    if !is_boss_proxy {
        return None;
    }
    if low.contains("vent") || low.contains("face") || low.contains("head") {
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
    if low.contains("leg") || low.contains("limb") || low.contains("cable") {
        return Some(2.0);
    }
    None
}

/// Resolves all known vulnerable hit locations for an enemy avatar, sorted by damage multiplier descending.
/// Combines live owner-attached `HitProxy` weakspots with `Avatar.headPosition` (`+0x4B0`) or
/// anatomically estimated head height when occluded/behind walls so aim never drops to feet/legs.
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
        let head_pt = head.unwrap_or([pos[0], pos[1] + estimate_head_height(kind, hierarchy), pos[2]]);
        if has("nox") || has("chemstrike") {
            out.push(Weakpoint { pos: head_pt, multiplier: 4.0 });
        } else if has("moa") || has("walker") || has("biped") {
            out.push(Weakpoint { pos: head_pt, multiplier: 3.0 });
        } else if has("osprey") || has("drone") || has("regulator") {
            out.push(Weakpoint { pos: head_pt, multiplier: 2.0 });
        } else if has("corpus") || has("infested") || has("ancient") || has("charger") || has("sentient") {
            out.push(Weakpoint { pos: head_pt, multiplier: 2.0 });
        } else {
            // Standard humanoid head weakpoint (Grineer / Corrupted / Scaldra / generic Avatar).
            out.push(Weakpoint { pos: head_pt, multiplier: 3.0 });
        }
    }

    out.sort_by(|a, b| b.multiplier.total_cmp(&a.multiplier));
    out
}

#[cfg(test)]
mod weakpoint_tests {
    use super::*;

    #[test]
    fn non_hostile_npc_excludes_defense_allies_and_keeps_enemies() {
        assert!(is_non_hostile_npc("OrokinDefensePod", &["OrokinDefensePod".into(), "DefenseAvatar".into(), "LotusNpcAvatar".into()]));
        assert!(is_non_hostile_npc("ArtifactDefenseAvatar", &["ArtifactDefenseAvatar".into(), "LotusNpcAvatar".into()]));
        assert!(is_non_hostile_npc("GrineerCryopodAvatar", &["LotusNpcAvatar".into()]));
        assert!(is_non_hostile_npc("RescueHostageAvatar", &["LotusNpcAvatar".into()]));
        assert!(is_non_hostile_npc("EntratiTechAvatar", &["EntratiTechAvatar".into(), "LotusVehicleAvatar".into(), "LotusNpcAvatar".into()]));
        assert!(is_non_hostile_npc("WukongClone", &["LotusCloneAvatar".into(), "LotusNpcAvatar".into()]));
        assert!(is_non_hostile_npc("InfestedMaggotAvatar", &["InfestedMaggotAvatar".into(), "LotusNpcAvatar".into()]));
        assert!(is_non_hostile_npc("NidusMaggotAvatar", &["NidusMaggotAvatar".into(), "LotusNpcAvatar".into()]));
        assert!(is_non_hostile_npc("CorpusDropshipAvatar", &["CorpusDropshipAvatar".into(), "LotusNpcAvatar".into()]));
        assert!(is_non_hostile_npc("HunterShipAvatar", &["HunterShipAvatar".into(), "LotusNpcAvatar".into()]));
        assert!(!is_non_hostile_npc("RifleLancerAvatar", &["RifleLancerAvatar".into(), "LotusNpcAvatar".into()]));
        assert!(!is_non_hostile_npc("OrokinShieldDroneAvatar", &["OrokinShieldDroneAvatar".into(), "LotusNpcAvatar".into()]));
    }

    #[test]
    fn posture_head_tracks_crouch_jump_and_aabb_fallback() {
        // Real live CaptureTargetCorpusMrFreezeAvatar crouching: bmin_dy=-0.11, bmax_dy=+1.14, head_dy=+0.91, hdist=0.59.
        let pos = [0.0, -2.77, 0.0];
        let bmin = [-0.4, -2.88, -0.4];
        let bmax = [0.6, -1.63, 0.6];
        let crouched_head = [0.59, -1.86, 0.0];
        let resolved = resolve_posture_head(
            "CaptureTargetCorpusMrFreezeAvatar",
            &[],
            pos,
            valid_entity_bounds(pos, bmin, bmax),
            Some(crouched_head),
        );
        assert_eq!(resolved, Some(crouched_head));

        // When +0x4B0 is un-animated (equals pos) behind a wall, AABB top still reflects crouched/lifted height.
        let aabb_only = resolve_posture_head(
            "RifleLancerAvatar",
            &[],
            [0.0, 0.0, 0.0],
            valid_entity_bounds([0.0, 0.0, 0.0], [-0.4, 2.0, -0.4], [0.4, 3.8, 0.4]),
            Some([0.0, 0.0, 0.0]),
        )
        .unwrap();
        assert!(aabb_only[1] > 3.4 && aabb_only[1] < 3.7, "expected lifted/jumped head near top of AABB, got {:?}", aabb_only);

        // When neither +0x4B0 nor bounds are available, falls back to archetype standing height.
        let behind_wall = resolve_enemy_weakpoints("RifleLancerAvatar", &[], [10.0, 0.0, 0.0], None, &[]);
        assert_eq!(behind_wall.len(), 1);
        assert!((behind_wall[0].pos[1] - 1.60).abs() < 0.01);
    }

    #[test]
    fn hitproxy_classifier_filters_generic_map_props_and_ranks_boss_weakspots() {
        let hp = vec!["HitProxy".to_owned()];
        assert_eq!(classify_hitproxy_weakpoint_multiplier("GrineerFullBody", &hp), None);
        assert_eq!(classify_hitproxy_weakpoint_multiplier("OperatorDoorHitProxy", &hp), None);
        assert_eq!(classify_hitproxy_weakpoint_multiplier("LasrianEmplacemenShieldHitproxy", &hp), None);
        assert_eq!(classify_hitproxy_weakpoint_multiplier("OrokinVentHitProxy", &hp), None);
        assert_eq!(classify_hitproxy_weakpoint_multiplier("DefensePodHitProxy", &hp), None);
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

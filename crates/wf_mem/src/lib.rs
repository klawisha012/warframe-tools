//! `wf_mem`: Isolated read-only Win32 `ReadProcessMemory` adapter, vitals, and entity catalog.

pub mod capability_reader;
pub mod hud_waypoint;
pub mod names;
pub mod offsets;
pub mod reader;
pub mod vitals;
pub mod world_shims;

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
pub static LIVE_CAMERA_POS: RwLock<Option<[f32; 3]>> = RwLock::new(None);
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
/// is anatomically plausible for the enemy class (rejects knee/pelvis LOD artifacts on humanoids).
pub fn is_valid_head_dy(kind: &str, hierarchy: &[String], dy: f32) -> bool {
    if !dy.is_finite() || dy > 4.0 {
        return false;
    }
    if is_low_profile_enemy(kind, hierarchy) {
        dy >= 0.25
    } else {
        // Bipedal humanoids: standing/crouched head sits >= 1.05 m above feet (never knees/hips).
        dy >= 1.05
    }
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
    } else if has("charger") || has("quadruped") || has("hyekka") || has("drahk") {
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
        assert!(!is_non_hostile_npc("RifleLancerAvatar", &["RifleLancerAvatar".into(), "LotusNpcAvatar".into()]));
        assert!(!is_non_hostile_npc("OrokinShieldDroneAvatar", &["OrokinShieldDroneAvatar".into(), "LotusNpcAvatar".into()]));
    }

    #[test]
    fn head_dy_rejects_humanoid_knee_artifacts_and_estimates_through_walls() {
        assert!(!is_valid_head_dy("RifleLancerAvatar", &[], 0.55));
        assert!(is_valid_head_dy("RifleLancerAvatar", &[], 1.65));
        assert!(is_valid_head_dy("InfestedCrawlerAvatar", &[], 0.40));

        let pos = [10.0, 0.0, 0.0];
        let behind_wall = resolve_enemy_weakpoints("RifleLancerAvatar", &[], pos, None, &[]);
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

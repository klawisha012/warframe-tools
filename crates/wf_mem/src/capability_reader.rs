//! Live `PowerSuit`, `FlightJetPack`, `LotusVehicleAvatar` & action sensing seam (Ticket #64).

use crate::offsets::warframe_dumper::offsets::entity_catalog::{
    BOUNTY_NPCS, CARRYABLE_ITEMS, CIPHER_CONSOLES, ELEVATOR_MARKERS, FRAME_GAUSS, FRAME_NOVA,
    FRAME_TITANIA, FRAME_VOLT, FRAME_WUKONG, FRAME_ZEPHYR, NULLIFIER_BUBBLES, OPERATOR_AVATARS,
    PICKUP_ACTION_CLASS, POWERSUIT_CLASS, VEHICLE_ARCHWING, VEHICLE_KDRIVE,
};
use crate::{Object, Snapshot};
use serde::{Deserialize, Serialize};
use std::sync::{OnceLock, RwLock};
use wf_proto::{CapabilitySnapshot, FrameKind, HackFaction, VehicleKind};

pub const CARRYABLE_ATTACH_RADIUS_M: f32 = 1.8;
pub const NULLIFIER_BUBBLE_RADIUS_M: f32 = 6.5;
pub const VEHICLE_MOUNT_RADIUS_M: f32 = 3.5;
pub const ARCHWING_MOUNT_RADIUS_M: f32 = 4.0;
pub const OPERATOR_ACTIVE_RADIUS_M: f32 = 0.75;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum InteractiveMarkerKind {
    CipherConsole,
    CarryablePickup,
    ElevatorCallOrSwitch,
    BountyNpcConversation,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InteractiveMarker {
    pub kind: InteractiveMarkerKind,
    pub class_name: String,
    pub pos: [f32; 3],
    pub distance: f32,
    pub hack_faction: HackFaction,
}

static LATEST_CAPABILITIES: OnceLock<RwLock<CapabilitySnapshot>> = OnceLock::new();
static LATEST_MARKERS: OnceLock<RwLock<Vec<InteractiveMarker>>> = OnceLock::new();

fn cap_cell() -> &'static RwLock<CapabilitySnapshot> {
    LATEST_CAPABILITIES.get_or_init(|| RwLock::new(CapabilitySnapshot::default()))
}

fn markers_cell() -> &'static RwLock<Vec<InteractiveMarker>> {
    LATEST_MARKERS.get_or_init(|| RwLock::new(Vec::new()))
}

pub fn default_capability_snapshot(in_operator: bool, frame_energy: f32) -> CapabilitySnapshot {
    CapabilitySnapshot {
        vehicle: if in_operator { VehicleKind::Operator } else { VehicleKind::None },
        frame_energy,
        ..CapabilitySnapshot::default()
    }
}

pub fn latest_capabilities() -> CapabilitySnapshot {
    *cap_cell().read().unwrap()
}

pub fn latest_interactive_markers() -> Vec<InteractiveMarker> {
    markers_cell().read().unwrap().clone()
}

pub(crate) fn publish_live_capabilities(cap: CapabilitySnapshot, markers: Vec<InteractiveMarker>) {
    *cap_cell().write().unwrap() = cap;
    *markers_cell().write().unwrap() = markers;
}

pub(crate) fn update_live_frame_energy(energy: f32) {
    if energy.is_finite() && energy >= 0.0 {
        cap_cell().write().unwrap().frame_energy = energy;
    }
}

fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (dx, dy, dz) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn contains_ci(haystack: &str, needle: &str) -> bool {
    !needle.is_empty()
        && needle.len() <= haystack.len()
        && haystack
            .as_bytes()
            .windows(needle.len())
            .any(|w| w.eq_ignore_ascii_case(needle.as_bytes()))
}

fn hierarchy_matches_any(hierarchy: &[String], patterns: &[&str]) -> bool {
    hierarchy
        .iter()
        .any(|name| patterns.iter().any(|pat| contains_ci(name, pat)))
}

const FRAME_SARYN: &[&str] = &["SarynPowerSuit", "SarynPrimePowerSuit", "Saryn"];

pub fn classify_frame_kind(hierarchy: &[String]) -> Option<FrameKind> {
    if hierarchy.is_empty() {
        return None;
    }
    if hierarchy_matches_any(hierarchy, FRAME_TITANIA) {
        return Some(FrameKind::Titania);
    }
    if hierarchy_matches_any(hierarchy, FRAME_WUKONG) {
        return Some(FrameKind::Wukong);
    }
    if hierarchy_matches_any(hierarchy, FRAME_VOLT) {
        return Some(FrameKind::Volt);
    }
    if hierarchy_matches_any(hierarchy, FRAME_GAUSS) {
        return Some(FrameKind::Gauss);
    }
    if hierarchy_matches_any(hierarchy, FRAME_NOVA) {
        return Some(FrameKind::Nova);
    }
    if hierarchy_matches_any(hierarchy, FRAME_ZEPHYR) {
        return Some(FrameKind::Zephyr);
    }
    if hierarchy_matches_any(hierarchy, FRAME_SARYN) {
        return Some(FrameKind::Saryn);
    }
    if hierarchy.iter().any(|h| {
        h == POWERSUIT_CLASS || h == "TennoAvatar" || contains_ci(h, "PowerSuit")
    }) {
        return Some(FrameKind::Generic);
    }
    None
}

pub fn classify_hack_faction(hierarchy: &[String]) -> HackFaction {
    if hierarchy.iter().any(|n| contains_ci(n, "Narmer")) {
        HackFaction::Narmer
    } else if hierarchy
        .iter()
        .any(|n| contains_ci(n, "Grineer") || contains_ci(n, "Grn"))
    {
        HackFaction::Grineer
    } else if hierarchy
        .iter()
        .any(|n| contains_ci(n, "Corpus") || contains_ci(n, "Crp"))
    {
        HackFaction::Corpus
    } else {
        HackFaction::Unknown
    }
}

fn is_carryable_entity(hierarchy: &[String]) -> bool {
    if hierarchy
        .iter()
        .any(|n| contains_ci(n, "DogTag") || contains_ci(n, "Syndicate"))
    {
        return false;
    }
    hierarchy.iter().any(|n| n == PICKUP_ACTION_CLASS)
        || hierarchy_matches_any(hierarchy, CARRYABLE_ITEMS)
}

fn is_nullifier_bubble(hierarchy: &[String]) -> bool {
    hierarchy_matches_any(hierarchy, NULLIFIER_BUBBLES)
}

fn is_archwing_entity(hierarchy: &[String]) -> bool {
    hierarchy_matches_any(hierarchy, VEHICLE_ARCHWING)
}

fn is_kdrive_entity(hierarchy: &[String]) -> bool {
    hierarchy_matches_any(hierarchy, VEHICLE_KDRIVE)
}

fn is_operator_entity(hierarchy: &[String]) -> bool {
    hierarchy_matches_any(hierarchy, OPERATOR_AVATARS)
}

pub fn classify_interactive_marker(hierarchy: &[String]) -> Option<InteractiveMarkerKind> {
    if hierarchy.is_empty() {
        return None;
    }
    let has_ctx = hierarchy.iter().any(|n| n == "ContextAction");
    if hierarchy_matches_any(hierarchy, CIPHER_CONSOLES)
        || (has_ctx
            && hierarchy
                .iter()
                .any(|n| contains_ci(n, "Hack") || contains_ci(n, "Cipher")))
    {
        return Some(InteractiveMarkerKind::CipherConsole);
    }
    if hierarchy_matches_any(hierarchy, ELEVATOR_MARKERS)
        || (has_ctx
            && hierarchy
                .iter()
                .any(|n| contains_ci(n, "Elevator") || contains_ci(n, "PanicButton")))
    {
        return Some(InteractiveMarkerKind::ElevatorCallOrSwitch);
    }
    if hierarchy_matches_any(hierarchy, BOUNTY_NPCS)
        || (has_ctx
            && hierarchy
                .iter()
                .any(|n| contains_ci(n, "Conversation") || contains_ci(n, "Bounty")))
    {
        return Some(InteractiveMarkerKind::BountyNpcConversation);
    }
    if is_carryable_entity(hierarchy) {
        return Some(InteractiveMarkerKind::CarryablePickup);
    }
    None
}

pub fn is_capability_or_marker_class(hierarchy: &[String]) -> bool {
    classify_frame_kind(hierarchy).is_some()
        || is_operator_entity(hierarchy)
        || is_archwing_entity(hierarchy)
        || is_kdrive_entity(hierarchy)
        || is_nullifier_bubble(hierarchy)
        || classify_interactive_marker(hierarchy).is_some()
}

pub fn sense_capabilities_with_suit(
    objects: &[Object],
    suit_hierarchy: &[String],
    player_pos: [f32; 3],
    in_operator: bool,
    frame_energy: f32,
) -> CapabilitySnapshot {
    let not_enemy = |o: &Object| !o.categories.iter().any(|c| c == "enemies");

    // 1. Equipped Warframe (trust live PowerSuit hierarchy when present; otherwise require an
    // actual PowerSuit/TennoAvatar within 2.5 m of player_pos so props/allies never hijack frame).
    let mut frame = classify_frame_kind(suit_hierarchy).unwrap_or(FrameKind::Generic);
    if suit_hierarchy.is_empty() && frame == FrameKind::Generic {
        let mut candidates: Vec<(bool, f32, FrameKind)> = objects
            .iter()
            .filter(|o| not_enemy(o) && dist3(o.pos, player_pos) <= 2.5)
            .filter(|o| {
                !o.hierarchy.iter().any(|h| h == "LotusNpcAvatar")
                    || o.hierarchy.iter().any(|h| h == POWERSUIT_CLASS)
            })
            .filter_map(|o| {
                let is_suit = o
                    .hierarchy
                    .iter()
                    .any(|h| h == POWERSUIT_CLASS || h == "TennoAvatar" || contains_ci(h, "PowerSuit"));
                if !is_suit {
                    return None;
                }
                let kind = classify_frame_kind(&o.hierarchy)?;
                Some((!is_suit, dist3(o.pos, player_pos), kind))
            })
            .collect();
        candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
        if let Some((_, _, specific)) = candidates
            .iter()
            .copied()
            .find(|(_, _, k)| *k != FrameKind::Generic)
        {
            frame = specific;
        }
    }

    // 2. Active Vehicle / Transference medium.
    let has_warframe_at_origin = objects.iter().any(|o| {
        not_enemy(o)
            && o.hierarchy.iter().any(|h| h == "TennoAvatar")
            && !is_operator_entity(&o.hierarchy)
            && dist3(o.pos, player_pos) <= OPERATOR_ACTIVE_RADIUS_M
    });
    let operator_at_player = objects
        .iter()
        .any(|o| is_operator_entity(&o.hierarchy) && dist3(o.pos, player_pos) <= OPERATOR_ACTIVE_RADIUS_M)
        && !has_warframe_at_origin;

    let vehicle = if in_operator || operator_at_player {
        VehicleKind::Operator
    } else if objects
        .iter()
        .any(|o| is_archwing_entity(&o.hierarchy) && dist3(o.pos, player_pos) <= ARCHWING_MOUNT_RADIUS_M)
    {
        VehicleKind::Archwing
    } else if objects.iter().any(|o| {
        not_enemy(o)
            && is_kdrive_entity(&o.hierarchy)
            && dist3(o.pos, player_pos) <= VEHICLE_MOUNT_RADIUS_M
    }) {
        VehicleKind::KDrive
    } else {
        VehicleKind::None
    };

    // 3. Carryable item attached to player & Nullifier bubble overlap.
    let carrying_item = objects
        .iter()
        .any(|o| is_carryable_entity(&o.hierarchy) && dist3(o.pos, player_pos) <= CARRYABLE_ATTACH_RADIUS_M);
    let nullified = objects
        .iter()
        .any(|o| is_nullifier_bubble(&o.hierarchy) && dist3(o.pos, player_pos) < NULLIFIER_BUBBLE_RADIUS_M);
    let energy = if frame_energy.is_finite() && frame_energy >= 0.0 {
        frame_energy
    } else {
        CapabilitySnapshot::default().frame_energy
    };

    CapabilitySnapshot {
        frame,
        vehicle,
        carrying_item,
        nullified,
        frame_energy: energy,
        ..CapabilitySnapshot::default()
    }
}

pub fn sense_capabilities_from_objects(
    objects: &[Object],
    player_pos: [f32; 3],
    in_operator: bool,
    frame_energy: f32,
) -> CapabilitySnapshot {
    sense_capabilities_with_suit(objects, &[], player_pos, in_operator, frame_energy)
}

pub fn sense_capabilities_from_snapshot(snap: &Snapshot, frame_energy: f32) -> CapabilitySnapshot {
    sense_capabilities_from_objects(&snap.catalog, snap.player, snap.in_operator, frame_energy)
}

pub fn sense_interactive_markers(
    objects: &[Object],
    player_pos: [f32; 3],
) -> Vec<InteractiveMarker> {
    let mut out: Vec<InteractiveMarker> = objects
        .iter()
        .filter_map(|o| {
            let kind = classify_interactive_marker(&o.hierarchy)?;
            let distance = dist3(o.pos, player_pos);
            let hack_faction = if kind == InteractiveMarkerKind::CipherConsole {
                classify_hack_faction(&o.hierarchy)
            } else {
                HackFaction::Unknown
            };
            Some(InteractiveMarker {
                kind,
                class_name: o.kind.clone(),
                pos: o.pos,
                distance,
                hack_faction,
            })
        })
        .collect();
    out.sort_by(|a, b| {
        a.distance
            .total_cmp(&b.distance)
            .then_with(|| a.kind.cmp(&b.kind))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rarity;

    fn obj(pos: [f32; 3], hierarchy: &[&str]) -> Object {
        Object {
            address: 0,
            handle: 0,
            pos,
            kind: hierarchy[0].to_owned(),
            hierarchy: hierarchy.iter().map(|s| (*s).to_owned()).collect(),
            categories: Vec::new(),
            projected: None,
            distance: (pos[0] * pos[0] + pos[1] * pos[1] + pos[2] * pos[2]).sqrt(),
            rarity: Rarity::Unknown,
            head: None,
            bounds: None,
            weakpoints: Vec::new(),
            service: true,
        }
    }

    #[test]
    fn classifies_all_six_warframes_and_generic_fallback() {
        let cases = [
            (&["TitaniaPrimePowerSuit", "FairyPowerSuit", "PowerSuit", "Entity"][..], FrameKind::Titania),
            (&["MonkeyKingPowerSuit", "PowerSuit", "Entity"][..], FrameKind::Wukong),
            (&["VoltPowerSuit", "PowerSuit", "Entity"][..], FrameKind::Volt),
            (&["RunnerPowerSuit", "PowerSuit", "Entity"][..], FrameKind::Gauss),
            (&["AntiMatterPowerSuit", "PowerSuit", "Entity"][..], FrameKind::Nova),
            (&["ZephyrPrimePowerSuit", "TenguPowerSuit", "PowerSuit", "Entity"][..], FrameKind::Zephyr),
            (&["SarynPrimePowerSuit", "PowerSuit", "Entity"][..], FrameKind::Saryn),
            (&["ExcaliburPowerSuit", "PowerSuit", "Entity"][..], FrameKind::Generic),
        ];
        for (hier, expected) in cases {
            let objects = vec![
                obj([0.0, 0.0, 0.0], &["TennoAvatar", "LotusAvatar", "Avatar", "Entity"]),
                obj([0.0, 0.0, 0.0], hier),
            ];
            let snap = sense_capabilities_from_objects(&objects, [0.0, 0.0, 0.0], false, 185.0);
            assert_eq!(snap.frame, expected, "hierarchy={hier:?}");
            assert_eq!(snap.frame_energy, 185.0);
        }

        // Distant or non-PowerSuit Nova/Volt entities must never hijack a Generic frame (e.g. Excalibur).
        let excal_suit = vec!["ExcaliburPrimePowerSuit".to_owned(), "PowerSuit".to_owned()];
        let noisy_objs = vec![
            obj([0.2, 0.0, 0.0], &["NovaPropMarker", "Entity"]),
            obj([18.0, 0.0, 0.0], &["NovaPrimePowerSuit", "PowerSuit", "Entity"]),
        ];
        assert_eq!(
            sense_capabilities_with_suit(&noisy_objs, &excal_suit, [0.0, 0.0, 0.0], false, 150.0).frame,
            FrameKind::Generic
        );
        assert_eq!(
            sense_capabilities_from_objects(&noisy_objs, [0.0, 0.0, 0.0], false, 150.0).frame,
            FrameKind::Generic
        );
    }

    #[test]
    fn senses_archwing_kdrive_and_operator_vehicles() {
        let archwing_objs = vec![
            obj([0.0, 0.0, 0.0], &["TennoAvatar", "Avatar", "Entity"]),
            obj([0.0, 0.5, 0.0], &["AmeshaFlightJetPack", "FlightJetPack", "Entity"]),
        ];
        let arch_snap = sense_capabilities_from_objects(&archwing_objs, [0.0, 0.0, 0.0], false, 120.0);
        assert_eq!(arch_snap.vehicle, VehicleKind::Archwing);

        for kdrive_hier in [
            &["HoverboardAvatar", "LotusVehicleAvatar", "Avatar", "Entity"][..],
            &["DuviriKaitheAvatar", "EquestrianAvatar", "LotusVehicleAvatar", "Entity"][..],
            &["1999MotorcycleAvatar", "MotorcycleAvatar", "LotusVehicleAvatar", "Entity"][..],
        ] {
            let kdrive_objs = vec![
                obj([0.0, 0.0, 0.0], &["TennoAvatar", "Avatar", "Entity"]),
                obj([0.2, 0.0, 0.1], kdrive_hier),
            ];
            let kdrive_snap = sense_capabilities_from_objects(&kdrive_objs, [0.0, 0.0, 0.0], false, 120.0);
            assert_eq!(kdrive_snap.vehicle, VehicleKind::KDrive, "vehicle={kdrive_hier:?}");
        }

        // Parked Atomicycle 25 m away must not mark player as mounted.
        let parked_objs = vec![
            obj([0.0, 0.0, 0.0], &["TennoAvatar", "Avatar", "Entity"]),
            obj([25.0, 0.0, 0.0], &["1999MotorcycleAvatar", "LotusVehicleAvatar", "Entity"]),
        ];
        assert_eq!(
            sense_capabilities_from_objects(&parked_objs, [0.0, 0.0, 0.0], false, 120.0).vehicle,
            VehicleKind::None
        );

        // Hidden tucked Operator at y + 1.5 m while Warframe is at origin stays VehicleKind::None.
        let tucked_objs = vec![
            obj([0.0, 0.0, 0.0], &["TennoAvatar", "Avatar", "Entity"]),
            obj([0.0, 1.5, 0.0], &["CombatOperatorAvatar", "TennoAvatar", "Entity"]),
        ];
        assert_eq!(
            sense_capabilities_from_objects(&tucked_objs, [0.0, 0.0, 0.0], false, 120.0).vehicle,
            VehicleKind::None
        );

        // Moving Warframe whose catalog snapshot lags player_pos by 0.45 m while spawn/tucked
        // CombatOperatorAvatar sits within OPERATOR_ACTIVE_RADIUS_M must still stay VehicleKind::None.
        let moving_wf_objs = vec![
            obj([0.45, 0.0, 0.0], &["TennoAvatar", "Avatar", "Entity"]),
            obj([0.40, 0.0, 0.0], &["CombatOperatorAvatar", "TennoAvatar", "Entity"]),
        ];
        assert_eq!(
            sense_capabilities_from_objects(&moving_wf_objs, [0.0, 0.0, 0.0], false, 120.0).vehicle,
            VehicleKind::None
        );

        let op_objs = vec![obj([0.0, 0.0, 0.0], &["CombatOperatorAvatar", "TennoAvatar", "Entity"])];
        let op_snap = sense_capabilities_from_objects(&op_objs, [0.0, 0.0, 0.0], false, 100.0);
        assert_eq!(op_snap.vehicle, VehicleKind::Operator);
    }

    #[test]
    fn detects_carryable_attachment_and_nullifier_bubble_proximity() {
        let near_objs = vec![
            obj([0.0, 0.0, 0.0], &["TennoAvatar", "Entity"]),
            obj([0.6, 0.8, 0.0], &["ExcavationPowerCellPickup", "PickUpAction", "Entity"]),
            obj([4.0, 0.0, 3.0], &["CorpusNullifierBubble", "NullifierBubble", "Entity"]),
        ];
        let snap = sense_capabilities_from_objects(&near_objs, [0.0, 0.0, 0.0], false, 90.0);
        assert!(snap.carrying_item);
        assert!(snap.nullified);

        let far_objs = vec![
            obj([0.0, 0.0, 0.0], &["TennoAvatar", "Entity"]),
            obj([12.0, 0.0, 0.0], &["DataMassPickup", "PickUpAction", "Entity"]),
            obj([7.0, 0.0, 0.0], &["NullifierBubble", "Entity"]),
            obj([0.3, 0.0, 0.0], &["NewLokaDogTagPickup", "SyndicateObjectPickup", "PickUpAction", "Entity"]),
        ];
        let far_snap = sense_capabilities_from_objects(&far_objs, [0.0, 0.0, 0.0], false, 90.0);
        assert!(!far_snap.carrying_item);
        assert!(!far_snap.nullified);
    }

    #[test]
    fn classifies_interactive_markers_and_publishes_global_snapshot() {
        let objects = vec![
            obj([18.0, 0.0, 0.0], &["KonzuConversationAction", "ConversationAction", "ContextAction", "Entity"]),
            obj([3.0, 0.0, 4.0], &["GrineerCipherConsole", "CipherAction", "ContextAction", "Entity"]),
            obj([8.0, 0.0, 0.0], &["VoidKeyCarryable", "VoidKey", "PickUpAction", "Entity"]),
            obj([12.0, 0.0, 0.0], &["ElevatorUpMarkerInfo", "MarkerInfo", "Entity"]),
            obj([15.0, 0.0, 0.0], &["PanicButtonMarkerInfo", "MarkerInfo", "Entity"]),
        ];
        let markers = sense_interactive_markers(&objects, [0.0, 0.0, 0.0]);
        assert_eq!(markers.len(), 5);
        assert_eq!(markers[0].kind, InteractiveMarkerKind::CipherConsole);
        assert_eq!(markers[0].hack_faction, HackFaction::Grineer);
        assert!((markers[0].distance - 5.0).abs() < 1e-4);
        assert_eq!(markers[1].kind, InteractiveMarkerKind::CarryablePickup);
        assert_eq!(markers[2].kind, InteractiveMarkerKind::ElevatorCallOrSwitch);
        assert_eq!(markers[3].kind, InteractiveMarkerKind::ElevatorCallOrSwitch);
        assert_eq!(markers[4].kind, InteractiveMarkerKind::BountyNpcConversation);

        let cap = CapabilitySnapshot {
            frame: FrameKind::Gauss,
            vehicle: VehicleKind::KDrive,
            frame_energy: 210.0,
            ..CapabilitySnapshot::default()
        };
        publish_live_capabilities(cap, markers.clone());
        assert_eq!(latest_capabilities(), cap);
        assert_eq!(latest_interactive_markers(), markers);
        update_live_frame_energy(175.0);
        assert_eq!(latest_capabilities().frame_energy, 175.0);
    }
}

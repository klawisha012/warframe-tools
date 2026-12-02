//! Read-only HUD doorway / objective / extraction waypoint extraction and publication (Issue #71).

use crate::geometry::Memory;
use crate::Object;
use std::sync::RwLock;
use std::time::Instant;
use wf_proto::{HudWaypointKind, HudWaypointTelemetry};

pub const ACTIVE_FLAG: u32 = 0x80000;
pub const FLAGS_OFFSET: u64 = 0x24;
pub const POS_OFFSET: u64 = 0x70;
/// Live HUD doorway waypoint `[f32; 3]` computed by Warframe's internal tile-portal router.
pub const MARKER_DOORWAY_POS_OFFSET: u64 = 0x6A8;
/// Remaining routed path distance (`f32 >= 0.0` when active on HUD; `-1.0` when inactive).
pub const MARKER_PATH_DIST_OFFSET: u64 = 0x6B4;
pub const MARKER_EFFECT_OFFSET: u64 = 0x7D0;
pub const MAX_HUD_WAYPOINT_COORD: f32 = 10_000.0;
const MIN_ORIGIN_NORM_SQ: f32 = 1e-6;

const IGNORED_MARKER_TYPES: &[&str] = &[
    "ShipFeatureMarkerInfo",
    "HubMarkerInfo",
    "EnterShipMarkerInfo",
    "CrewShipMarkerInfo",
    "CrewShipExtractionMarkerInfoAlwaysInRange",
];

#[derive(Clone, Debug, PartialEq)]
pub struct HudDoorwayWaypoint {
    pub pos: [f32; 3],
    pub kind: HudWaypointKind,
    pub updated_at: Instant,
    pub source: String,
}

impl HudDoorwayWaypoint {
    pub fn to_telemetry(&self, now: Instant) -> HudWaypointTelemetry {
        HudWaypointTelemetry {
            pos: self.pos,
            kind: self.kind,
            age_ms: now.saturating_duration_since(self.updated_at).as_millis() as u64,
            valid: is_valid_waypoint_pos(self.pos),
            source: self.source.clone(),
        }
    }
}

pub static LIVE_HUD_WAYPOINT: RwLock<Option<HudDoorwayWaypoint>> = RwLock::new(None);

pub fn publish_live_hud_waypoint(wp: Option<HudDoorwayWaypoint>) {
    *LIVE_HUD_WAYPOINT.write().unwrap() = wp.filter(|w| is_valid_waypoint_pos(w.pos));
}

pub fn latest_hud_waypoint() -> Option<HudDoorwayWaypoint> {
    LIVE_HUD_WAYPOINT.read().unwrap().clone()
}

pub fn latest_hud_waypoint_telemetry() -> Option<HudWaypointTelemetry> {
    latest_hud_waypoint().map(|w| w.to_telemetry(Instant::now()))
}

/// Rejects NaN, infinite, origin `[0, 0, 0]`, or out-of-range (`|coord| > 10_000.0`) coordinates.
pub fn is_valid_waypoint_pos(pos: [f32; 3]) -> bool {
    if !pos.iter().all(|c| c.is_finite() && c.abs() <= MAX_HUD_WAYPOINT_COORD) {
        return false;
    }
    let norm_sq = pos[0] * pos[0] + pos[1] * pos[1] + pos[2] * pos[2];
    norm_sq >= MIN_ORIGIN_NORM_SQ
}

fn contains_ci(haystack: &str, needle: &str) -> bool {
    !needle.is_empty()
        && needle.len() <= haystack.len()
        && haystack
            .as_bytes()
            .windows(needle.len())
            .any(|w| w.eq_ignore_ascii_case(needle.as_bytes()))
}

pub fn classify_waypoint_kind(hierarchy: &[String]) -> Option<HudWaypointKind> {
    if hierarchy.is_empty() {
        return None;
    }
    if hierarchy
        .iter()
        .any(|h| IGNORED_MARKER_TYPES.contains(&h.as_str()))
    {
        return None;
    }
    if hierarchy.iter().any(|h| {
        h == "ExitMarkerInfo"
            || h == "NewExtractionMarker"
            || contains_ci(h, "ExtractionMarker")
    }) {
        return Some(HudWaypointKind::Extraction);
    }
    if hierarchy.iter().any(|h| {
        contains_ci(h, "DoorwayMarker")
            || contains_ci(h, "DoorMarker")
            || contains_ci(h, "PortalMarker")
    }) {
        return Some(HudWaypointKind::Doorway);
    }
    if hierarchy.iter().any(|h| {
        h == "ObjectiveMarkerInfo"
            || h == "NewObjectiveMarker"
            || h == "NewAttackMarker"
            || h == "AttackMarkerInfo"
            || contains_ci(h, "ObjectiveMarker")
    }) {
        return Some(HudWaypointKind::Objective);
    }
    None
}

fn read_u32(mem: &dyn Memory, addr: u64) -> Option<u32> {
    let mut buf = [0u8; 4];
    mem.read(addr, &mut buf).then(|| u32::from_le_bytes(buf))
}

fn read_u64(mem: &dyn Memory, addr: u64) -> Option<u64> {
    let mut buf = [0u8; 8];
    mem.read(addr, &mut buf).then(|| u64::from_le_bytes(buf))
}

fn read_vec3(mem: &dyn Memory, addr: u64) -> Option<[f32; 3]> {
    let mut buf = [0u8; 12];
    if !mem.read(addr, &mut buf) {
        return None;
    }
    Some([
        f32::from_le_bytes(buf[0..4].try_into().unwrap()),
        f32::from_le_bytes(buf[4..8].try_into().unwrap()),
        f32::from_le_bytes(buf[8..12].try_into().unwrap()),
    ])
}

/// Read-only read of `MarkerInfo + 0x6A8` live HUD doorway position & `+ 0x6B4` path distance.
/// Inactive markers have `+0x6B4 == -1.0` and `+0x6A8 == [0, 0, 0]`.
pub fn read_marker_doorway_pos(mem: &dyn Memory, marker_addr: u64) -> Option<([f32; 3], f32)> {
    let mut buf = [0u8; 16];
    if !mem.read(marker_addr.checked_add(MARKER_DOORWAY_POS_OFFSET)?, &mut buf) {
        return None;
    }
    let pos = [
        f32::from_le_bytes(buf[0..4].try_into().unwrap()),
        f32::from_le_bytes(buf[4..8].try_into().unwrap()),
        f32::from_le_bytes(buf[8..12].try_into().unwrap()),
    ];
    let path_dist = f32::from_le_bytes(buf[12..16].try_into().unwrap());
    (path_dist.is_finite() && path_dist >= 0.0 && is_valid_waypoint_pos(pos))
        .then_some((pos, path_dist))
}

/// Read-only deref of `MarkerInfo + 0x7D0` handle -> linked HUD effect `+ 0x70` world position.
pub fn read_linked_effect_pos(mem: &dyn Memory, marker_addr: u64) -> Option<[f32; 3]> {
    let handle = read_u64(mem, marker_addr.checked_add(MARKER_EFFECT_OFFSET)?)?;
    if handle < 0x10000 {
        return None;
    }
    let effect_addr = read_u64(mem, handle)?;
    if effect_addr < 0x10000 {
        return None;
    }
    let pos = read_vec3(mem, effect_addr.checked_add(POS_OFFSET)?)?;
    is_valid_waypoint_pos(pos).then_some(pos)
}

fn dist_sq(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (dx, dy, dz) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    dx * dx + dy * dy + dz * dz
}

fn priority_rank(kind: HudWaypointKind) -> u8 {
    match kind {
        HudWaypointKind::Extraction => 0,
        HudWaypointKind::Doorway => 1,
        HudWaypointKind::Objective => 2,
        HudWaypointKind::Unknown => 3,
    }
}

/// Candidate descriptor for direct read-only memory extraction (`FakeMem` or live `Process`).
pub struct RawMarkerCandidate<'a> {
    pub address: u64,
    pub hierarchy: &'a [String],
    pub pos: [f32; 3],
}

/// Extracts the highest-priority active HUD waypoint directly from read-only memory.
pub fn extract_hud_waypoint_with_mem(
    mem: &dyn Memory,
    candidates: &[RawMarkerCandidate<'_>],
    player_pos: [f32; 3],
    now: Instant,
) -> Option<HudDoorwayWaypoint> {
    let mut extraction_unlocked = false;
    let mut resolved: Vec<(u8, u8, f32, HudDoorwayWaypoint)> = Vec::new();

    for c in candidates {
        let Some(kind) = classify_waypoint_kind(c.hierarchy) else {
            continue;
        };
        let active = read_u32(mem, c.address.wrapping_add(FLAGS_OFFSET))
            .is_some_and(|flags| flags & ACTIVE_FLAG != 0);
        let type_name = c.hierarchy.first().map(String::as_str).unwrap_or("Unknown");
        let is_marker_info = c.hierarchy.iter().any(|h| h == "MarkerInfo");
        // Non-`MarkerInfo` HUD particle/bloom effects (`NewExtractionMarker`,
        // `NewExtractionMarkerBloom`, `NewAttackMarker`, `NewObjectiveMarker`) float ~1 m from the
        // player's own head; use `NewExtractionMarker` strictly to latch `extraction_unlocked` and
        // never emit any non-`MarkerInfo` effect as a navigation waypoint!
        if !is_marker_info {
            if type_name == "NewExtractionMarker" && active {
                extraction_unlocked = true;
            }
            continue;
        }
        let doorway_pos = read_marker_doorway_pos(mem, c.address).map(|(p, _)| p);
        // Dormant room consoles (`TacticalHackMarkerInfo`) stay spawned with `ACTIVE_FLAG != 0`
        // across Orokin Void / ship tiles even when there is no lockdown (`+0x6B4 == -1.0`).
        // Only emit hack markers when Warframe's HUD is actually routing to them (`+0x6A8` active).
        if contains_ci(type_name, "HackMarker") && doorway_pos.is_none() {
            continue;
        }
        let is_exit_pad = type_name == "ExitMarkerInfo";
        if is_exit_pad && doorway_pos.is_some() {
            extraction_unlocked = true;
        }
        let effect_pos = if doorway_pos.is_none() {
            read_linked_effect_pos(mem, c.address)
        } else {
            None
        };
        let (pos, source) = if let Some(p) = doorway_pos {
            (p, format!("{type_name}+0x6A8"))
        } else if let Some(p) = effect_pos {
            (p, format!("{type_name}+0x7D0"))
        } else {
            (c.pos, type_name.to_owned())
        };
        if !is_valid_waypoint_pos(pos) {
            continue;
        }
        if active || doorway_pos.is_some() || is_exit_pad {
            // Prefer markers with a live routed `+0x6A8` doorway waypoint (`0`) over raw
            // static marker positions (`1`).
            let source_tier = if doorway_pos.is_some() { 0 } else { 1 };
            resolved.push((
                priority_rank(kind),
                source_tier,
                dist_sq(pos, player_pos),
                HudDoorwayWaypoint {
                    pos,
                    kind,
                    updated_at: now,
                    source,
                },
            ));
        }
    }

    // Drop ExitMarkerInfo unless extraction is actually unlocked.
    resolved.retain(|(_, _, _, wp)| {
        wp.kind != HudWaypointKind::Extraction
            || extraction_unlocked
            || !wp.source.starts_with("ExitMarkerInfo")
    });
    resolved.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.total_cmp(&b.2))
    });
    resolved.into_iter().next().map(|(_, _, _, wp)| wp)
}

/// Extracts the highest-priority active HUD waypoint from already-filtered `Snapshot::objects`.
pub fn extract_hud_waypoint_from_objects(
    objects: &[Object],
    player_pos: [f32; 3],
    now: Instant,
) -> Option<HudDoorwayWaypoint> {
    let extraction_unlocked = objects
        .iter()
        .any(|o| o.categories.iter().any(|c| c == "extraction_unlocked"));

    let mut best: Option<(u8, f32, HudDoorwayWaypoint)> = None;
    for o in objects {
        let Some(kind) = classify_waypoint_kind(&o.hierarchy) else {
            continue;
        };
        if kind == HudWaypointKind::Extraction
            && !extraction_unlocked
            && o.categories.iter().any(|c| c == "exit_pad")
        {
            continue;
        }
        if !is_valid_waypoint_pos(o.pos) {
            continue;
        }
        let rank = priority_rank(kind);
        let d2 = dist_sq(o.pos, player_pos);
        let replace = best
            .as_ref()
            .is_none_or(|b| (rank, d2) < (b.0, b.1));
        if replace {
            best = Some((
                rank,
                d2,
                HudDoorwayWaypoint {
                    pos: o.pos,
                    kind,
                    updated_at: now,
                    source: o.kind.clone(),
                },
            ));
        }
    }
    best.map(|(_, _, wp)| wp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::time::Duration;

    #[derive(Default)]
    struct FakeMem(HashMap<u64, u8>);

    impl FakeMem {
        fn put_bytes(&mut self, addr: u64, bytes: &[u8]) {
            for (i, &b) in bytes.iter().enumerate() {
                self.0.insert(addr + i as u64, b);
            }
        }
        fn put_u32(&mut self, addr: u64, v: u32) {
            self.put_bytes(addr, &v.to_le_bytes());
        }
        fn put_u64(&mut self, addr: u64, v: u64) {
            self.put_bytes(addr, &v.to_le_bytes());
        }
        fn put_vec3(&mut self, addr: u64, p: [f32; 3]) {
            self.put_bytes(addr, &p[0].to_le_bytes());
            self.put_bytes(addr + 4, &p[1].to_le_bytes());
            self.put_bytes(addr + 8, &p[2].to_le_bytes());
        }
    }

    impl Memory for FakeMem {
        fn read(&self, addr: u64, out: &mut [u8]) -> bool {
            for (i, slot) in out.iter_mut().enumerate() {
                let Some(&b) = self.0.get(&(addr + i as u64)) else {
                    return false;
                };
                *slot = b;
            }
            true
        }
    }

    fn hier(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn valid_active_marker_and_linked_effect_pos_extracted() {
        let mut mem = FakeMem::default();
        let marker_addr = 0x2000_0000u64;
        let fx_handle = 0x2000_1000u64;
        let fx_addr = 0x2000_2000u64;
        mem.put_u32(marker_addr + FLAGS_OFFSET, ACTIVE_FLAG);
        mem.put_u64(marker_addr + MARKER_EFFECT_OFFSET, fx_handle);
        mem.put_u64(fx_handle, fx_addr);
        mem.put_vec3(fx_addr + POS_OFFSET, [24.5, 3.0, -18.25]);

        let h = hier(&["ObjectiveMarkerInfo", "MarkerInfo", "BaseMarkerInfo", "Entity"]);
        let cands = [RawMarkerCandidate {
            address: marker_addr,
            hierarchy: &h,
            pos: [100.0, 5.0, -200.0],
        }];
        let now = Instant::now();
        let wp = extract_hud_waypoint_with_mem(&mem, &cands, [0.0, 0.0, 0.0], now).unwrap();
        assert_eq!(wp.kind, HudWaypointKind::Objective);
        assert_eq!(wp.pos, [24.5, 3.0, -18.25]);
        assert_eq!(wp.source, "ObjectiveMarkerInfo+0x7D0");

        let telem = wp.to_telemetry(now + Duration::from_millis(35));
        assert!(telem.valid);
        assert_eq!(telem.age_ms, 35);
        assert_eq!(telem.kind, HudWaypointKind::Objective);
    }

    #[test]
    fn extraction_unlocked_beats_objective_and_locked_exit_ignored() {
        let mut mem = FakeMem::default();
        let obj_addr = 0x3000_0000u64;
        let exit_addr = 0x3000_1000u64;
        let unlock_addr = 0x3000_2000u64;
        mem.put_u32(obj_addr + FLAGS_OFFSET, ACTIVE_FLAG);
        mem.put_u32(exit_addr + FLAGS_OFFSET, 0x0002_0000); // inactive flag on ExitMarkerInfo

        let h_obj = hier(&["CaptureTargetObjectiveMarker", "ObjectiveMarkerInfo", "MarkerInfo"]);
        let h_exit = hier(&["ExitMarkerInfo", "MarkerInfo", "Entity"]);
        let h_unlock = hier(&["NewExtractionMarker", "ParticleSys", "Entity"]);

        // Before extraction unlock: objective wins, locked exit is ignored.
        let cands_locked = [
            RawMarkerCandidate { address: obj_addr, hierarchy: &h_obj, pos: [10.0, 1.0, 2.0] },
            RawMarkerCandidate { address: exit_addr, hierarchy: &h_exit, pos: [90.0, 4.0, -30.0] },
        ];
        let wp1 = extract_hud_waypoint_with_mem(&mem, &cands_locked, [0.0; 3], Instant::now()).unwrap();
        assert_eq!(wp1.kind, HudWaypointKind::Objective);

        // Once NewExtractionMarker is active: extraction wins.
        mem.put_u32(unlock_addr + FLAGS_OFFSET, ACTIVE_FLAG);
        let cands_unlocked = [
            RawMarkerCandidate { address: obj_addr, hierarchy: &h_obj, pos: [10.0, 1.0, 2.0] },
            RawMarkerCandidate { address: exit_addr, hierarchy: &h_exit, pos: [90.0, 4.0, -30.0] },
            RawMarkerCandidate { address: unlock_addr, hierarchy: &h_unlock, pos: [0.0, 0.0, 0.0] },
        ];
        let wp2 = extract_hud_waypoint_with_mem(&mem, &cands_unlocked, [0.0; 3], Instant::now()).unwrap();
        assert_eq!(wp2.kind, HudWaypointKind::Extraction);
        assert_eq!(wp2.pos, [90.0, 4.0, -30.0]);
    }

    #[test]
    fn missing_or_inactive_markers_return_none() {
        let mut mem = FakeMem::default();
        let addr = 0x4000_0000u64;
        mem.put_u32(addr + FLAGS_OFFSET, 0x0002_0000); // ACTIVE_FLAG not set
        let h = hier(&["ObjectiveMarkerInfo", "MarkerInfo", "Entity"]);
        let h_ship = hier(&["ShipFeatureMarkerInfo", "MarkerInfo", "Entity"]);
        let cands = [
            RawMarkerCandidate { address: addr, hierarchy: &h, pos: [5.0, 10.0, 35.0] },
            RawMarkerCandidate { address: addr, hierarchy: &h_ship, pos: [3.0, 11.0, 31.0] },
        ];
        assert!(extract_hud_waypoint_with_mem(&mem, &cands, [0.0; 3], Instant::now()).is_none());
        assert!(extract_hud_waypoint_with_mem(&mem, &[], [0.0; 3], Instant::now()).is_none());
    }

    #[test]
    fn rejects_nan_infinite_zero_and_out_of_range_coordinates() {
        let bad = [
            [0.0, 0.0, 0.0],
            [f32::NAN, 1.0, 2.0],
            [f32::INFINITY, 1.0, 2.0],
            [f32::NEG_INFINITY, 0.0, 0.0],
            [10_000.1, 0.0, 0.0],
            [0.0, -10_001.0, 0.0],
        ];
        for p in bad {
            assert!(!is_valid_waypoint_pos(p), "expected invalid: {p:?}");
        }
        assert!(is_valid_waypoint_pos([9_999.9, -12.0, 0.5]));

        let mut mem = FakeMem::default();
        let addr = 0x5000_0000u64;
        mem.put_u32(addr + FLAGS_OFFSET, ACTIVE_FLAG);
        let h = hier(&["ObjectiveMarkerInfo", "MarkerInfo", "Entity"]);
        for p in bad {
            let cands = [RawMarkerCandidate { address: addr, hierarchy: &h, pos: p }];
            assert!(
                extract_hud_waypoint_with_mem(&mem, &cands, [0.0; 3], Instant::now()).is_none(),
                "corrupt pos {p:?} should be rejected"
            );
        }
    }

    #[test]
    fn publishes_and_clears_live_hud_waypoint() {
        let wp = HudDoorwayWaypoint {
            pos: [12.0, 1.5, -34.0],
            kind: HudWaypointKind::Doorway,
            updated_at: Instant::now(),
            source: "DoorwayMarkerInfo".into(),
        };
        publish_live_hud_waypoint(Some(wp.clone()));
        let got = latest_hud_waypoint_telemetry().unwrap();
        assert!(got.valid);
        assert_eq!(got.kind, HudWaypointKind::Doorway);
        assert_eq!(got.pos, [12.0, 1.5, -34.0]);

        // Corrupt publish is rejected and clears the slot.
        publish_live_hud_waypoint(Some(HudDoorwayWaypoint {
            pos: [f32::NAN, 0.0, 0.0],
            kind: HudWaypointKind::Objective,
            updated_at: Instant::now(),
            source: "bad".into(),
        }));
        assert!(latest_hud_waypoint().is_none());
    }

    #[test]
    fn marker_doorway_0x6a8_persists_extraction_and_ignores_new_extraction_head_pos() {
        let mut mem = FakeMem::default();
        let exit_addr = 0x6000_0000u64;
        let splash_addr = 0x6000_1000u64;
        mem.put_u32(exit_addr + FLAGS_OFFSET, 0x0002_0000);
        mem.put_vec3(exit_addr + MARKER_DOORWAY_POS_OFFSET, [8.15, 5.0, -30.7]);
        mem.put_bytes(exit_addr + MARKER_PATH_DIST_OFFSET, &394.0f32.to_le_bytes());
        mem.put_u32(splash_addr + FLAGS_OFFSET, ACTIVE_FLAG);

        let h_exit = hier(&["ExitMarkerInfo", "MarkerInfo", "Entity"]);
        let h_splash = hier(&["NewExtractionMarker", "ParticleSys", "Entity"]);
        let h_bloom = hier(&["NewExtractionMarkerBloom", "ParticleSys", "Entity"]);
        let h_attack = hier(&["NewAttackMarker", "ParticleSys", "Entity"]);

        // Even while player-head effects sit 1 m from the player, ExitMarkerInfo+0x6A8 wins.
        let cands = [
            RawMarkerCandidate { address: exit_addr, hierarchy: &h_exit, pos: [-77.25, 5.0, 112.25] },
            RawMarkerCandidate { address: splash_addr, hierarchy: &h_splash, pos: [-19.8, 3.9, -26.0] },
            RawMarkerCandidate { address: splash_addr, hierarchy: &h_bloom, pos: [-20.0, 4.1, -25.1] },
            RawMarkerCandidate { address: splash_addr, hierarchy: &h_attack, pos: [-20.1, 4.0, -25.2] },
        ];
        let wp = extract_hud_waypoint_with_mem(&mem, &cands, [-20.2, 3.0, -25.2], Instant::now()).unwrap();
        assert_eq!(wp.kind, HudWaypointKind::Extraction);
        assert_eq!(wp.pos, [8.15, 5.0, -30.7]);
        assert_eq!(wp.source, "ExitMarkerInfo+0x6A8");

        // Non-MarkerInfo blooms alone must never produce a waypoint.
        assert!(extract_hud_waypoint_with_mem(&mem, &cands[1..], [-20.2, 3.0, -25.2], Instant::now()).is_none());

        // After NewExtractionMarker despawns, ExitMarkerInfo+0x6A8 still keeps extraction unlocked!
        let wp2 = extract_hud_waypoint_with_mem(&mem, &cands[..1], [-20.2, 3.0, -25.2], Instant::now()).unwrap();
        assert_eq!(wp2.pos, [8.15, 5.0, -30.7]);
        assert_eq!(wp2.source, "ExitMarkerInfo+0x6A8");
    }

    #[test]
    fn dormant_tactical_hack_marker_never_hijacks_capture_or_extraction() {
        let mut mem = FakeMem::default();
        let hack_addr = 0x7000_0000u64;
        let cap_addr = 0x7000_1000u64;
        // Dormant TacticalHackMarkerInfo: ACTIVE_FLAG set, +0x6B4 = -1.0 (not routed on HUD).
        mem.put_u32(hack_addr + FLAGS_OFFSET, ACTIVE_FLAG);
        mem.put_vec3(hack_addr + MARKER_DOORWAY_POS_OFFSET, [0.0, 0.0, 0.0]);
        mem.put_bytes(hack_addr + MARKER_PATH_DIST_OFFSET, &(-1.0f32).to_le_bytes());

        // Real CaptureTargetObjectiveMarker: +0x6A8 routed doorway 40 m away.
        mem.put_u32(cap_addr + FLAGS_OFFSET, ACTIVE_FLAG);
        mem.put_vec3(cap_addr + MARKER_DOORWAY_POS_OFFSET, [40.0, 0.0, 0.0]);
        mem.put_bytes(cap_addr + MARKER_PATH_DIST_OFFSET, &120.0f32.to_le_bytes());

        let h_hack = hier(&["TacticalHackMarkerInfo", "ObjectiveMarkerInfo", "MarkerInfo", "Entity"]);
        let h_cap = hier(&["CaptureTargetObjectiveMarker", "ObjectiveMarkerInfo", "MarkerInfo", "Entity"]);

        // Dormant TacticalHackMarkerInfo alone must NOT be emitted.
        let hack_only = [RawMarkerCandidate { address: hack_addr, hierarchy: &h_hack, pos: [4.0, 0.0, 0.0] }];
        assert!(extract_hud_waypoint_with_mem(&mem, &hack_only, [0.0, 0.0, 0.0], Instant::now()).is_none());

        // With CaptureTargetObjectiveMarker+0x6A8 present, real Capture doorway wins even when farther.
        let both = [
            RawMarkerCandidate { address: hack_addr, hierarchy: &h_hack, pos: [4.0, 0.0, 0.0] },
            RawMarkerCandidate { address: cap_addr, hierarchy: &h_cap, pos: [120.0, 0.0, 0.0] },
        ];
        let wp = extract_hud_waypoint_with_mem(&mem, &both, [0.0, 0.0, 0.0], Instant::now()).unwrap();
        assert_eq!(wp.source, "CaptureTargetObjectiveMarker+0x6A8");
        assert_eq!(wp.pos, [40.0, 0.0, 0.0]);

        // Active Lockdown TacticalHackMarkerInfo WITH live +0x6A8 (+0x6B4 >= 0.0) IS emitted.
        mem.put_vec3(hack_addr + MARKER_DOORWAY_POS_OFFSET, [4.0, 0.0, 0.0]);
        mem.put_bytes(hack_addr + MARKER_PATH_DIST_OFFSET, &15.0f32.to_le_bytes());
        let wp_lockdown = extract_hud_waypoint_with_mem(&mem, &hack_only, [0.0, 0.0, 0.0], Instant::now()).unwrap();
        assert_eq!(wp_lockdown.source, "TacticalHackMarkerInfo+0x6A8");
    }
}

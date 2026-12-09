//! Read-only memory decoder for the active 4-slot Warframe ability bar (ADR-0031, Ticket #181).
//!
//! Strictly read-only via [`crate::geometry::Memory`] (ADR-0030): zero Win32 calls, zero writes.
//! Reads the live `LotusHudRedux` (`**(**(avatar + 0x520) + 0xB0)`) and `PowerSuitAbility`
//! runtime structures verified statically and live against `Warframe.x64.exe`
//! (`docs/Warframe_anticheat_analysis.md`).
//! Fail-closed: whenever [`AbilityOffsets`] are unverified or any vtable, pointer, SSO-string,
//! or sanity check fails (null pointer, NaN, negative or `> 3600 s` duration/cooldown, invalid
//! bool byte), every slot returns [`AbilitySlotTelemetry::Unavailable`].

use crate::capability_reader::extract_active_suit_class;
use crate::geometry::Memory;
use crate::vitals::read_active_form_energy;
use crate::Object;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::RwLock;
use wf_proto::{AbilitySlotTelemetry, AvatarForm};

/// SHA-256 of the verified `Warframe.x64.exe` build matching [`DEFAULT_OFFSETS`].
pub const EXPECTED_ABILITY_EXE_SHA256: &str =
    "dae100202115919c89440c9ef320f691113ee8dcaf01205cbd180072c35aabdb";

/// Static `internTable` RVA matching [`EXPECTED_ABILITY_EXE_SHA256`].
const STATIC_INTERN_TABLE_RVA: u64 = 0x288_E610;

/// Upper sanity bound (in seconds) for decoded ability remaining duration and cooldown.
pub const MAX_SANE_ABILITY_TIME_S: f32 = 3600.0;

/// Upper sanity bound for HUD cached energy (`LotusHudRedux + 0x500`).
const MAX_SANE_HUD_ENERGY: f32 = 100_000.0;

/// Maximum ability entries accepted from `LotusHudRedux + 0xD0`.
const MAX_HUD_ABILITY_SLOTS: usize = 32;

/// Maximum C++ active timer entries per slot inside `LotusHudRedux + 0x478`.
const MAX_CPP_TIMERS_PER_SLOT: usize = 64;

/// Maximum heap SSO timer string byte length read from `LotusHudRedux + 0x448 / +0x458`.
const MAX_SSO_HEAP_LEN: usize = 64;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AbilityBarSnapshot {
    pub form: AvatarForm,
    pub suit_class: Option<String>,
    pub in_combat_zone: bool,
    pub energy: Option<f32>,
    pub slots: [AbilitySlotTelemetry; 4],
}

impl AbilityBarSnapshot {
    pub const fn empty() -> Self {
        Self {
            form: AvatarForm::Warframe,
            suit_class: None,
            in_combat_zone: false,
            energy: None,
            slots: [AbilitySlotTelemetry::Unavailable; 4],
        }
    }
}

/// Live ability bar snapshot published by `reader.rs` alongside capabilities and vitals.
pub static LIVE_ABILITIES: RwLock<AbilityBarSnapshot> =
    RwLock::new(AbilityBarSnapshot::empty());

pub fn publish_live_abilities(snapshot: AbilityBarSnapshot) {
    *LIVE_ABILITIES.write().unwrap() = snapshot;
}

pub fn latest_abilities() -> AbilityBarSnapshot {
    LIVE_ABILITIES.read().unwrap().clone()
}

/// Verified memory layout offsets for reading the active ability bar via `LotusHudRedux`
/// and `PowerSuitAbility`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AbilityOffsets {
    /// Offset from `avatar` to the `LotusClientPlayer` owner handle slot (`0x520`).
    pub avatar_client_owner_handle_off: u64,
    /// Offset from `LotusClientPlayer` to the `LotusHudRedux` handle slot (`0xB0`, `GetLotusHudRedux`).
    pub owner_hud_handle_off: u64,
    /// Module-relative vtable RVA of `LotusHudRedux` (`0x232AD58`, optional when `intern_table_rva != 0`).
    pub vt_lotus_hud_redux_rva: u64,
    /// Module-relative vtable RVA of `PowerSuitAbility` (`0x2392BA0`, optional when `intern_table_rva != 0`).
    pub vt_power_suit_ability_rva: u64,
    /// Module-relative `internTable` RVA (`0x288E610`) for vtable-independent `TypeInfo` class validation.
    pub intern_table_rva: u64,
    /// Offset in `LotusHudRedux` to `{ ptr: u64, byte_len: u32 }` of `PowerSuitAbility` handles (`0xD0`).
    pub hud_abilities_vec_off: u64,
    /// Offset in `LotusHudRedux` to `{ ptr: u64, byte_len: u32 }` of displayed 16-byte SSO timer strings (`0x448`).
    pub hud_disp_timers_vec_off: u64,
    /// Offset in `LotusHudRedux` to `{ ptr: u64, byte_len: u32 }` of Lua-scripted 16-byte SSO timer strings (`0x458`).
    pub hud_lua_timers_vec_off: u64,
    /// Offset in `LotusHudRedux` to `{ ptr: u64, byte_len: u32 }` of per-slot C++ timer vectors (`0x478`).
    pub hud_cpp_timers_vec_off: u64,
    /// Offset in `LotusHudRedux` to `{ ptr: u64, byte_len: u32 }` of `u8` HUD ready/usable flags (`0x4B8`).
    pub hud_ready_vec_off: u64,
    /// Offset in `LotusHudRedux` to `{ ptr: u64, byte_len: u32 }` of `u8` HUD blocked flags (`0x4C8`).
    pub hud_blocked_vec_off: u64,
    /// Offset in `LotusHudRedux` to cached current energy `f32` (`0x500`).
    pub hud_energy_off: u64,
    /// Offset in `PowerSuitAbility` to `u8` toggle/channeled flag (`0x63C`).
    pub ability_channeled_off: u64,
    /// Offset in `PowerSuitAbility` to `f32` remaining cooldown seconds (`0x664`).
    pub ability_cooldown_off: u64,
    /// Offset in `PowerSuitAbility` to `u8` `mActive` flag (`0x678`).
    pub ability_active_off: u64,
}

impl AbilityOffsets {
    /// Returns `true` only when every required pointer-chain, type-validation, HUD, and
    /// `PowerSuitAbility` field offset is populated.
    pub const fn is_verified(&self) -> bool {
        let has_type_check = (self.vt_lotus_hud_redux_rva != 0 && self.vt_power_suit_ability_rva != 0)
            || self.intern_table_rva != 0;
        self.avatar_client_owner_handle_off != 0
            && self.owner_hud_handle_off != 0
            && has_type_check
            && self.hud_abilities_vec_off != 0
            && self.hud_disp_timers_vec_off != 0
            && self.hud_lua_timers_vec_off != 0
            && self.hud_cpp_timers_vec_off != 0
            && self.hud_ready_vec_off != 0
            && self.hud_blocked_vec_off != 0
            && self.hud_energy_off != 0
            && self.ability_channeled_off != 0
            && self.ability_cooldown_off != 0
            && self.ability_active_off != 0
    }
}

/// Verified offsets for `Warframe.x64.exe` (SHA-256 [`EXPECTED_ABILITY_EXE_SHA256`], image base `0x140000000`).
pub const DEFAULT_OFFSETS: AbilityOffsets = AbilityOffsets {
    avatar_client_owner_handle_off: 0x520,
    owner_hud_handle_off: 0xB0,
    vt_lotus_hud_redux_rva: 0x232_AD58,
    vt_power_suit_ability_rva: 0x239_2BA0,
    intern_table_rva: STATIC_INTERN_TABLE_RVA,
    hud_abilities_vec_off: 0xD0,
    hud_disp_timers_vec_off: 0x448,
    hud_lua_timers_vec_off: 0x458,
    hud_cpp_timers_vec_off: 0x478,
    hud_ready_vec_off: 0x4B8,
    hud_blocked_vec_off: 0x4C8,
    hud_energy_off: 0x500,
    ability_channeled_off: 0x63C,
    ability_cooldown_off: 0x664,
    ability_active_off: 0x678,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbilityOffsetSource {
    /// Executable SHA-256 matched [`EXPECTED_ABILITY_EXE_SHA256`].
    StaticVerifiedSha256,
    /// Executable SHA-256 differed; all offsets resolved from PE `.rdata`/`.text` string anchors.
    PeStringAnchorResolved,
    /// Executable SHA-256 differed and at least one anchor failed; invalidated to `AbilityOffsets::default()`.
    InvalidatedUnresolved,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AbilityOffsetResolution {
    pub sha256: String,
    pub source: AbilityOffsetSource,
    pub offsets: AbilityOffsets,
}

fn read_u8<M: Memory>(mem: &M, addr: u64) -> Option<u8> {
    let mut buf = [0u8; 1];
    mem.read(addr, &mut buf).then_some(buf[0])
}

fn read_f32<M: Memory>(mem: &M, addr: u64) -> Option<f32> {
    let mut buf = [0u8; 4];
    mem.read(addr, &mut buf).then(|| f32::from_le_bytes(buf))
}

fn read_u64<M: Memory>(mem: &M, addr: u64) -> Option<u64> {
    let mut buf = [0u8; 8];
    mem.read(addr, &mut buf).then(|| u64::from_le_bytes(buf))
}

fn deref_handle<M: Memory>(mem: &M, handle_slot_addr: u64) -> Option<u64> {
    let h = read_u64(mem, handle_slot_addr)?;
    if h == 0 {
        return None;
    }
    let ptr = read_u64(mem, h)?;
    (ptr != 0).then_some(ptr)
}

fn read_vec_header<M: Memory>(mem: &M, addr: u64) -> Option<(u64, usize)> {
    let mut buf = [0u8; 12];
    if !mem.read(addr, &mut buf) {
        return None;
    }
    let ptr = u64::from_le_bytes(buf[0..8].try_into().ok()?);
    let byte_len = u32::from_le_bytes(buf[8..12].try_into().ok()?) as usize;
    Some((ptr, byte_len))
}

fn is_sane_time(t: f32) -> bool {
    t.is_finite() && (0.0..=MAX_SANE_ABILITY_TIME_S).contains(&t)
}

/// Decodes a 16-byte Warframe SSO string (`tag = entry[15]`: `0xFF` = heap pointer + masked u32 len;
/// `<= 0x0F` = inline string of length `15 - tag`). Returns `None` on malformed tag or unreadable heap.
fn read_warframe_sso_string<M: Memory>(mem: &M, entry_addr: u64) -> Option<String> {
    let mut entry = [0u8; 16];
    if !mem.read(entry_addr, &mut entry) {
        return None;
    }
    let tag = entry[15];
    if tag == 0xFF {
        let ptr = u64::from_le_bytes(entry[0..8].try_into().ok()?);
        let len = (u32::from_le_bytes(entry[8..12].try_into().ok()?) & 0x0FFF_FFFF) as usize;
        if len == 0 {
            return Some(String::new());
        }
        if ptr == 0 || len > MAX_SSO_HEAP_LEN {
            return None;
        }
        let mut raw = vec![0u8; len];
        if !mem.read(ptr, &mut raw) {
            return None;
        }
        Some(String::from_utf8_lossy(&raw).into_owned())
    } else if tag <= 0x0F {
        let len = (15 - tag) as usize;
        Some(String::from_utf8_lossy(&entry[..len]).into_owned())
    } else {
        None
    }
}

/// Parses a HUD timer label (`"91"`, `"1.366"`, or `"1:30"`) into seconds.
/// Returns `Ok(0.0)` for empty or non-timer strings (e.g. stack icons), `Err(())` for out-of-range numbers.
fn parse_hud_timer_seconds(raw: &str) -> Result<f32, ()> {
    let s = raw.trim().trim_end_matches('\0').trim();
    if s.is_empty() {
        return Ok(0.0);
    }
    if let Some((m_str, sec_str)) = s.split_once(':') {
        if let (Ok(mins), Ok(secs)) = (m_str.trim().parse::<f32>(), sec_str.trim().parse::<f32>()) {
            let total = mins * 60.0 + secs;
            return if is_sane_time(total) { Ok(total) } else { Err(()) };
        }
        return Ok(0.0);
    }
    let stripped = s.strip_suffix('s').unwrap_or(s).trim();
    match stripped.parse::<f32>() {
        Ok(val) => {
            if is_sane_time(val) {
                Ok(val)
            } else {
                Err(())
            }
        }
        Err(_) => Ok(0.0),
    }
}

fn read_slot_sso_timer<M: Memory>(
    mem: &M,
    hud: u64,
    vec_off: u64,
    slot_idx: usize,
) -> Option<f32> {
    if vec_off == 0 {
        return Some(0.0);
    }
    let (ptr, byte_len) = read_vec_header(mem, hud.checked_add(vec_off)?)?;
    if ptr == 0 || byte_len == 0 {
        return Some(0.0);
    }
    if byte_len % 16 != 0 {
        return None;
    }
    let count = byte_len / 16;
    if slot_idx >= count {
        return Some(0.0);
    }
    let entry_addr = ptr.checked_add((slot_idx as u64).checked_mul(16)?)?;
    let text = read_warframe_sso_string(mem, entry_addr)?;
    parse_hud_timer_seconds(&text).ok()
}

fn read_slot_cpp_timer<M: Memory>(
    mem: &M,
    hud: u64,
    vec_off: u64,
    slot_idx: usize,
) -> Option<f32> {
    if vec_off == 0 {
        return Some(0.0);
    }
    let (ptr, byte_len) = read_vec_header(mem, hud.checked_add(vec_off)?)?;
    if ptr == 0 || byte_len == 0 {
        return Some(0.0);
    }
    if byte_len % 16 != 0 {
        return None;
    }
    let count = byte_len / 16;
    if slot_idx >= count {
        return Some(0.0);
    }
    let slot_vec_addr = ptr.checked_add((slot_idx as u64).checked_mul(16)?)?;
    let (entries_ptr, entries_byte_len) = read_vec_header(mem, slot_vec_addr)?;
    if entries_ptr == 0 || entries_byte_len == 0 {
        return Some(0.0);
    }
    if entries_byte_len % 16 != 0 {
        return None;
    }
    let entry_count = entries_byte_len / 16;
    if entry_count > MAX_CPP_TIMERS_PER_SLOT {
        return None;
    }
    let mut best = 0.0_f32;
    for j in 0..entry_count {
        let timer_addr = entries_ptr
            .checked_add((j as u64).checked_mul(16)?)?
            .checked_add(8)?;
        let val = read_f32(mem, timer_addr)?;
        if !is_sane_time(val) {
            return None;
        }
        best = best.max(val);
    }
    Some(best)
}

fn read_hud_u8_flag<M: Memory>(
    mem: &M,
    hud: u64,
    vec_off: u64,
    slot_idx: usize,
) -> Option<u8> {
    let (ptr, byte_len) = read_vec_header(mem, hud.checked_add(vec_off)?)?;
    if ptr == 0 || slot_idx >= byte_len || byte_len > MAX_HUD_ABILITY_SLOTS {
        return None;
    }
    let val = read_u8(mem, ptr.checked_add(slot_idx as u64)?)?;
    (val <= 1).then_some(val)
}

fn read_u32<M: Memory>(mem: &M, addr: u64) -> Option<u32> {
    let mut buf = [0u8; 4];
    mem.read(addr, &mut buf).then(|| u32::from_le_bytes(buf))
}

fn read_type_info_name<M: Memory>(
    mem: &M,
    module_base: u64,
    intern_table_rva: u64,
    obj_addr: u64,
) -> Option<String> {
    if module_base == 0 || intern_table_rva == 0 || obj_addr == 0 {
        return None;
    }
    let descriptor = read_u64(mem, obj_addr.checked_add(8)?)?;
    if descriptor == 0 {
        return None;
    }
    let intern_id = read_u32(mem, descriptor.checked_add(0x2C)?)?;
    let table = read_u64(mem, module_base.checked_add(intern_table_rva)?)?;
    if table == 0 {
        return None;
    }
    let bucket_addr = table.checked_add(((intern_id & 0xFFFF) as u64) * 16)?;
    let bucket_base = read_u64(mem, bucket_addr)?;
    if bucket_base == 0 {
        return None;
    }
    let str_addr = bucket_base.checked_add((intern_id >> 16) as u64)?;
    let mut raw = [0u8; 64];
    if !mem.read(str_addr, &mut raw) {
        return None;
    }
    let nul = raw.iter().position(|&b| b == 0)?;
    if nul == 0 || !raw[..nul].iter().all(|&b| (0x20..0x7F).contains(&b)) {
        return None;
    }
    std::str::from_utf8(&raw[..nul]).ok().map(str::to_owned)
}

/// Validates an engine object by resolved vtable RVA (fast path) or vtable-independent `TypeInfo`
/// class name via `internTable` (survives hotfix vtable shifts). Fail-closed when both fail.
fn verify_object_type<M: Memory>(
    mem: &M,
    module_base: u64,
    obj_addr: u64,
    expected_vtable_rva: u64,
    intern_table_rva: u64,
    expected_class_name: &str,
) -> bool {
    if expected_vtable_rva != 0 {
        if let Some(expected_vt) = module_base.checked_add(expected_vtable_rva) {
            if read_u64(mem, obj_addr) == Some(expected_vt) {
                return true;
            }
        }
    }
    if intern_table_rva != 0 {
        if let Some(name) = read_type_info_name(mem, module_base, intern_table_rva, obj_addr) {
            return name == expected_class_name;
        }
    }
    false
}

fn resolve_lotus_hud_redux<M: Memory>(
    mem: &M,
    module_base: u64,
    avatar: u64,
    offsets: &AbilityOffsets,
) -> Option<u64> {
    if module_base == 0 || avatar == 0 || !offsets.is_verified() {
        return None;
    }
    let owner = deref_handle(mem, avatar.checked_add(offsets.avatar_client_owner_handle_off)?)?;
    let hud = deref_handle(mem, owner.checked_add(offsets.owner_hud_handle_off)?)?;
    verify_object_type(
        mem,
        module_base,
        hud,
        offsets.vt_lotus_hud_redux_rva,
        offsets.intern_table_rva,
        "LotusHudRedux",
    )
    .then_some(hud)
}

fn read_hud_energy<M: Memory>(mem: &M, hud: u64, offsets: &AbilityOffsets) -> Option<f32> {
    if offsets.hud_energy_off == 0 {
        return None;
    }
    let e = read_f32(mem, hud.checked_add(offsets.hud_energy_off)?)?;
    (e.is_finite() && (0.0..=MAX_SANE_HUD_ENERGY).contains(&e)).then_some(e)
}

fn read_slots_from_hud<M: Memory>(
    mem: &M,
    module_base: u64,
    hud: u64,
    form: AvatarForm,
    offsets: &AbilityOffsets,
) -> [AbilitySlotTelemetry; 4] {
    let fail = [AbilitySlotTelemetry::Unavailable; 4];
    let Some((ab_ptr, ab_byte_len)) = hud
        .checked_add(offsets.hud_abilities_vec_off)
        .and_then(|a| read_vec_header(mem, a))
    else {
        return fail;
    };
    if ab_ptr == 0 || ab_byte_len == 0 || ab_byte_len % 8 != 0 {
        return fail;
    }
    let total_slots = ab_byte_len / 8;
    if total_slots == 0 || total_slots > MAX_HUD_ABILITY_SLOTS {
        return fail;
    }

    let form_slot_cap: usize = if form == AvatarForm::Operator { 2 } else { 4 };
    let decode_count = form_slot_cap.min(total_slots);
    let mut out = fail;

    for (idx, dst) in out.iter_mut().enumerate().take(decode_count) {
        let Some(handle_slot_addr) = ab_ptr.checked_add((idx as u64) * 8) else {
            return fail;
        };
        let Some(ability) = deref_handle(mem, handle_slot_addr) else {
            return fail;
        };
        if !verify_object_type(
            mem,
            module_base,
            ability,
            offsets.vt_power_suit_ability_rva,
            offsets.intern_table_rva,
            "PowerSuitAbility",
        ) {
            return fail;
        }
        let Some(raw_active) = ability
            .checked_add(offsets.ability_active_off)
            .and_then(|a| read_u8(mem, a))
            .filter(|&b| b <= 1)
        else {
            return fail;
        };
        let Some(raw_channeled) = ability
            .checked_add(offsets.ability_channeled_off)
            .and_then(|a| read_u8(mem, a))
            .filter(|&b| b <= 1)
        else {
            return fail;
        };
        let Some(cooldown_s) = ability
            .checked_add(offsets.ability_cooldown_off)
            .and_then(|a| read_f32(mem, a))
            .filter(|&t| is_sane_time(t))
        else {
            return fail;
        };
        let Some(ready_byte) = read_hud_u8_flag(mem, hud, offsets.hud_ready_vec_off, idx) else {
            return fail;
        };
        let Some(blocked_byte) = read_hud_u8_flag(mem, hud, offsets.hud_blocked_vec_off, idx)
        else {
            return fail;
        };
        let Some(cpp_timer) = read_slot_cpp_timer(mem, hud, offsets.hud_cpp_timers_vec_off, idx)
        else {
            return fail;
        };
        let Some(lua_timer) = read_slot_sso_timer(mem, hud, offsets.hud_lua_timers_vec_off, idx)
        else {
            return fail;
        };
        let Some(disp_timer) = read_slot_sso_timer(mem, hud, offsets.hud_disp_timers_vec_off, idx)
        else {
            return fail;
        };

        // `UpdateAbilityTimers` merges C++ timers (+0x478), Lua timers (+0x458), and cooldown (+0x664)
        // into the displayed string (+0x448, which rounds >=10 s values to whole integers). Prefer the
        // exact C++/Lua timer sources when present; only fall back to +0x448 when both are zero and
        // cooldown_s == 0 so neither rounding nor pure cooldowns corrupt remaining_s.
        let exact_timer = cpp_timer.max(lua_timer);
        let remaining_s = if exact_timer > 0.0 {
            exact_timer
        } else if cooldown_s > 0.0 {
            0.0
        } else {
            disp_timer
        };
        let active = raw_active != 0 || remaining_s > 0.0;
        let usable = ready_byte != 0 && blocked_byte == 0;

        *dst = AbilitySlotTelemetry::Ready {
            active,
            remaining_s,
            cooldown_s,
            channeled: raw_channeled != 0,
            usable,
        };
    }
    out
}

/// Returns `true` when `suit_hierarchy` represents a combat suit rather than a ship/hub avatar.
pub fn is_combat_suit_hierarchy(suit_hierarchy: &[String]) -> bool {
    if suit_hierarchy.is_empty() {
        return false;
    }
    let non_combat = suit_hierarchy.iter().any(|name| {
        name == "TennoShipAvatar"
            || name == "Orbiter"
            || name.contains("HubAvatar")
            || name.contains("ShipAvatar")
    });
    if non_combat {
        return false;
    }
    suit_hierarchy.iter().any(|name| {
        name == "PowerSuit"
            || name == "FlightJetPack"
            || name == "LotusMechAvatar"
            || name == "MechAvatar"
            || name.contains("PowerSuit")
            || name.contains("FlightJetPack")
            || name.contains("MechAvatar")
            || name.contains("Voidrig")
            || name.contains("Bonewidow")
            || name.contains("Operator")
            || name.contains("Drifter")
    })
}

/// Conservatively determines whether the player is in a combat zone (mission, open world,
/// or Simulacrum) rather than the Orbiter, Relay, Hub, Dojo, or a partial/loading state.
pub fn detect_in_combat_zone(
    partial: bool,
    suit_hierarchy: &[String],
    objects: &[Object],
    catalog: &[Object],
) -> bool {
    if partial {
        return false;
    }
    let is_non_combat_marker = |h: &[String]| {
        h.iter().any(|name| {
            name == "TennoShipAvatar"
                || name == "Orbiter"
                || name == "LisetDecoration"
                || name == "ShipFeatureMarkerInfo"
                || name == "EnterShipMarkerInfo"
                || name == "HubMarkerInfo"
                || name.contains("HubAvatar")
                || name.contains("ShipAvatar")
        })
    };
    if is_non_combat_marker(suit_hierarchy) {
        return false;
    }
    if objects
        .iter()
        .any(|o| o.categories.iter().any(|c| c == "enemies"))
    {
        return true;
    }
    if catalog.iter().any(|o| is_non_combat_marker(&o.hierarchy)) {
        return false;
    }
    if objects.iter().any(|o| {
        o.categories.iter().any(|c| {
            matches!(
                c.as_str(),
                "objectives" | "exit_pad" | "extraction_unlocked"
            )
        })
    }) {
        return true;
    }
    let has_hub_npc = catalog.iter().any(|o| {
        o.hierarchy.iter().any(|n| {
            n.contains("Vendor") || n.contains("ConversationAction") || n.contains("Dojo")
        })
    });
    if has_hub_npc {
        return false;
    }
    is_combat_suit_hierarchy(suit_hierarchy)
}

/// Decodes the active ability bar using explicit [`AbilityOffsets`] (primary testing seam).
pub fn read_ability_bar_with_offsets<M: Memory>(
    mem: &M,
    module_base: u64,
    avatar: u64,
    form: AvatarForm,
    suit_hierarchy: &[String],
    offsets: &AbilityOffsets,
) -> AbilityBarSnapshot {
    let allow_delegated = !matches!(form, AvatarForm::Warframe);
    let hud = resolve_lotus_hud_redux(mem, module_base, avatar, offsets);
    let hud_energy = hud.and_then(|h| read_hud_energy(mem, h, offsets));
    let energy = hud_energy
        .or_else(|| read_active_form_energy(mem, module_base, avatar, allow_delegated));
    let suit_class = extract_active_suit_class(form, suit_hierarchy, &[], [0.0; 3]);
    let in_combat_zone = is_combat_suit_hierarchy(suit_hierarchy);
    let slots = match hud {
        Some(h) => read_slots_from_hud(mem, module_base, h, form, offsets),
        None => [AbilitySlotTelemetry::Unavailable; 4],
    };
    AbilityBarSnapshot {
        form,
        suit_class,
        in_combat_zone,
        energy,
        slots,
    }
}

/// Decodes the active ability bar using verified [`DEFAULT_OFFSETS`].
pub fn read_ability_bar<M: Memory>(
    mem: &M,
    module_base: u64,
    avatar: u64,
    form: AvatarForm,
    suit_hierarchy: &[String],
) -> AbilityBarSnapshot {
    read_ability_bar_with_offsets(
        mem,
        module_base,
        avatar,
        form,
        suit_hierarchy,
        &DEFAULT_OFFSETS,
    )
}

fn find_pe_section_slice<'a>(pe: &'a [u8], section_name: &[u8]) -> Option<(u64, &'a [u8])> {
    if pe.len() < 0x100 || &pe[0..2] != b"MZ" {
        return None;
    }
    let e_lfanew = u32::from_le_bytes(pe[0x3C..0x40].try_into().ok()?) as usize;
    if e_lfanew + 24 > pe.len() || &pe[e_lfanew..e_lfanew + 4] != b"PE\0\0" {
        return None;
    }
    let num_sections = u16::from_le_bytes(pe[e_lfanew + 6..e_lfanew + 8].try_into().ok()?) as usize;
    let opt_size = u16::from_le_bytes(pe[e_lfanew + 20..e_lfanew + 22].try_into().ok()?) as usize;
    let sec_table = e_lfanew + 24 + opt_size;
    if sec_table + num_sections * 40 > pe.len() {
        return None;
    }
    for i in 0..num_sections {
        let off = sec_table + i * 40;
        let name_raw = &pe[off..off + 8];
        let name_len = name_raw.iter().position(|&b| b == 0).unwrap_or(8);
        if &name_raw[..name_len] == section_name {
            let va = u32::from_le_bytes(pe[off + 12..off + 16].try_into().ok()?) as u64;
            let raw_size = u32::from_le_bytes(pe[off + 16..off + 20].try_into().ok()?) as usize;
            let raw_ptr = u32::from_le_bytes(pe[off + 20..off + 24].try_into().ok()?) as usize;
            let end = raw_ptr.checked_add(raw_size)?.min(pe.len());
            if raw_ptr <= end {
                return Some((va, &pe[raw_ptr..end]));
            }
        }
    }
    None
}

fn find_exact_cstr_rvas(rdata: &[u8], rdata_va: u64, needle: &[u8]) -> Vec<u64> {
    let mut pat = Vec::with_capacity(needle.len() + 1);
    pat.extend_from_slice(needle);
    pat.push(0);
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos + pat.len() <= rdata.len() {
        let Some(rel) = rdata[pos..].windows(pat.len()).position(|w| w == pat.as_slice()) else {
            break;
        };
        let idx = pos + rel;
        if idx == 0 || rdata[idx - 1] == 0 {
            out.push(rdata_va + idx as u64);
        }
        pos = idx + 1;
    }
    out
}

fn find_unique_cstr_rva(rdata: &[u8], rdata_va: u64, needle: &[u8]) -> Option<u64> {
    let hits = find_exact_cstr_rvas(rdata, rdata_va, needle);
    (hits.len() == 1).then(|| hits[0])
}

fn collect_rip_lea_xrefs(
    text: &[u8],
    text_va: u64,
    targets: &[u64],
) -> HashMap<u64, Vec<usize>> {
    let mut out: HashMap<u64, Vec<usize>> = targets.iter().map(|&t| (t, Vec::new())).collect();
    if targets.is_empty() || text.len() < 7 {
        return out;
    }
    for i in 1..text.len() - 5 {
        if text[i] == 0x8D && matches!(text[i - 1], 0x48 | 0x4C) && (text[i + 1] & 0xC7) == 0x05 {
            let disp = i32::from_le_bytes(text[i + 2..i + 6].try_into().unwrap());
            if let Some(target) = (text_va + (i + 6) as u64).checked_add_signed(disp as i64) {
                if let Some(list) = out.get_mut(&target) {
                    list.push(i - 1);
                }
            }
        }
    }
    out
}

fn i32_le(slice: &[u8], off: usize) -> i32 {
    i32::from_le_bytes(slice[off..off + 4].try_into().unwrap())
}

fn resolve_class_from_registration(
    text: &[u8],
    text_va: u64,
    rdata_va: u64,
    rdata_len: usize,
    reg_off: usize,
) -> Option<(u64, u64, Option<u64>)> {
    let text_end_rva = text_va + text.len() as u64;
    let rdata_end_rva = rdata_va + rdata_len as u64;
    let end = (reg_off + 0x70).min(text.len());
    let mut factory_rva: Option<u64> = None;
    let mut parent_rva: Option<u64> = None;
    let mut typeinfo_rva: Option<u64> = None;
    let mut p = reg_off;
    while p + 7 <= end {
        let rex = text[p];
        if matches!(rex, 0x48 | 0x4C) && text[p + 1] == 0x8D && (text[p + 2] & 0xC7) == 0x05 {
            let modrm = text[p + 2];
            let disp = i32_le(text, p + 3);
            if let Some(target) = (text_va + (p + 7) as u64).checked_add_signed(disp as i64) {
                if rex == 0x48 && modrm == 0x0D && target >= text_va && target < text_end_rva && factory_rva.is_none() {
                    factory_rva = Some(target);
                } else if rex == 0x4C && modrm == 0x0D && target >= text_end_rva && parent_rva.is_none() {
                    parent_rva = Some(target);
                } else if rex == 0x48 && modrm == 0x0D && target >= text_end_rva {
                    typeinfo_rva = Some(target);
                }
            }
            p += 7;
        } else {
            p += 1;
        }
    }
    let factory_rva = factory_rva?;
    let typeinfo_rva = typeinfo_rva?;
    let mut fn_off = usize::try_from(factory_rva.checked_sub(text_va)?).ok()?;
    if fn_off + 5 <= text.len() && text[fn_off] == 0xE9 {
        let rel = i32_le(text, fn_off + 1);
        let ctor_rva = (factory_rva + 5).checked_add_signed(rel as i64)?;
        fn_off = usize::try_from(ctor_rva.checked_sub(text_va)?).ok()?;
    }
    let ctor_end = (fn_off + 0x60).min(text.len());
    let mut vt_rva = None;
    if ctor_end >= fn_off + 7 {
        for q in fn_off..=ctor_end - 7 {
            if text[q] == 0x48 && text[q + 1] == 0x8D && text[q + 2] == 0x05 {
                let disp = i32_le(text, q + 3);
                if let Some(cand) = (text_va + (q + 7) as u64).checked_add_signed(disp as i64) {
                    if cand >= rdata_va && cand < rdata_end_rva {
                        let tail_end = (q + 24).min(text.len());
                        let tail = &text[q + 7..tail_end];
                        let stores_vt = tail.windows(3).any(|w| {
                            w[0] == 0x48 && w[1] == 0x89 && matches!(w[2], 0x01 | 0x03 | 0x06 | 0x07)
                        });
                        if stores_vt {
                            vt_rva = Some(cand);
                            break;
                        }
                    }
                }
            }
        }
    }
    Some((vt_rva?, typeinfo_rva, parent_rva))
}

/// Resolves all 14 `LotusHudRedux` + `PowerSuitAbility` offsets directly from PE `.rdata`/`.text`
/// string anchors (zero hardcoded addresses or function prologues).
/// Returns `None` (fail-closed) if any single offset cannot be uniquely resolved.
pub fn resolve_ability_offsets_from_pe_bytes(
    pe: &[u8],
    intern_table_rva: u64,
) -> Option<AbilityOffsets> {
    let (text_va, text) = find_pe_section_slice(pe, b".text")?;
    let (rdata_va, rdata) = find_pe_section_slice(pe, b".rdata")?;

    let s_hud_cls = find_unique_cstr_rva(rdata, rdata_va, b"LotusHudRedux")?;
    let s_psa_cls = find_unique_cstr_rva(rdata, rdata_va, b"PowerSuitAbility")?;
    let s_panel = find_unique_cstr_rva(rdata, rdata_va, b"AbilityPanel.Ability")?;
    let s_blocked = find_unique_cstr_rva(rdata, rdata_va, b".Blocked.gotoAndPlay")?;
    let s_dots = find_unique_cstr_rva(rdata, rdata_va, b"AbilityDots.Ability")?;
    let s_atc = find_unique_cstr_rva(rdata, rdata_va, b"AbilityTimerComplete")?;
    let s_uat = find_unique_cstr_rva(rdata, rdata_va, b"UpdateAbilityTimer")?;
    let s_ebar = find_unique_cstr_rva(rdata, rdata_va, b"AbilityPanel.EnergyBar.gotoAndStop")?;
    let s_act = find_unique_cstr_rva(rdata, rdata_va, b")   Active: ")?;
    let s_cd = find_unique_cstr_rva(rdata, rdata_va, b"   Cooldown: ")?;
    let s_inuse = find_unique_cstr_rva(rdata, rdata_va, b"/Lotus/Language/Game/AbilityInUse")?;

    let anchors = [
        s_hud_cls, s_psa_cls, s_panel, s_blocked, s_dots, s_atc, s_uat, s_ebar, s_act, s_cd,
        s_inuse,
    ];
    let xrefs = collect_rip_lea_xrefs(text, text_va, &anchors);

    // 1. LotusHudRedux & PowerSuitAbility vtable RVAs + HudRedux parent TypeInfo RVA
    let hud_reg_xrefs = xrefs.get(&s_hud_cls)?;
    let psa_reg_xrefs = xrefs.get(&s_psa_cls)?;
    if hud_reg_xrefs.len() != 1 || psa_reg_xrefs.len() != 1 {
        return None;
    }
    let (vt_lotus_hud_redux_rva, _, hud_parent_ti) =
        resolve_class_from_registration(text, text_va, rdata_va, rdata.len(), hud_reg_xrefs[0])?;
    let hud_parent_ti = hud_parent_ti?;
    let (vt_power_suit_ability_rva, _, _) =
        resolve_class_from_registration(text, text_va, rdata_va, rdata.len(), psa_reg_xrefs[0])?;

    // 2. GetLotusHudRedux -> owner_hud_handle_off (0xB0) & callers -> avatar_client_owner_handle_off (0x520)
    let parent_xrefs = collect_rip_lea_xrefs(text, text_va, &[hud_parent_ti]);
    let mut owner_hud_handle_off: Option<u64> = None;
    let mut get_hud_rva: Option<u64> = None;
    for &x in parent_xrefs.get(&hud_parent_ti)? {
        let win_lo = x.saturating_sub(0x80);
        let win = &text[win_lo..x];
        if win.len() < 12 {
            continue;
        }
        for k in 0..=win.len() - 12 {
            if &win[k..k + 3] == [0x48, 0x8B, 0x81] {
                let disp = i32_le(win, k + 3);
                let tail_end = (k + 18).min(win.len());
                let has_null_cmp = win[k + 7..tail_end]
                    .windows(4)
                    .any(|w| w == [0x48, 0x83, 0x38, 0x00]);
                if (0x20..=0x400).contains(&disp) && has_null_cmp {
                    let mut fn_start = win_lo + k;
                    let floor = fn_start.saturating_sub(0x40);
                    while fn_start > floor && text[fn_start - 1] != 0xCC {
                        fn_start -= 1;
                    }
                    owner_hud_handle_off = Some(disp as u64);
                    get_hud_rva = Some(text_va + fn_start as u64);
                    break;
                }
            }
        }
        if owner_hud_handle_off.is_some() {
            break;
        }
    }
    let owner_hud_handle_off = owner_hud_handle_off?;
    let get_hud_rva = get_hud_rva?;

    let mut avatar_owner_counts: HashMap<u64, usize> = HashMap::new();
    if text.len() >= 5 {
        for idx in 0..=text.len() - 5 {
            if text[idx] == 0xE8 {
                let rel = i32_le(text, idx + 1);
                if (text_va + (idx + 5) as u64).checked_add_signed(rel as i64) == Some(get_hud_rva)
                {
                    let win = &text[idx.saturating_sub(0x24)..idx];
                    if win.len() >= 13 {
                        for k in 0..=win.len() - 13 {
                            if win[k] == 0x48
                                && win[k + 1] == 0x8B
                                && (win[k + 2] & 0xF8) == 0x80
                                && win[k + 7..k + 13] == [0x48, 0x8B, 0x08, 0x48, 0x85, 0xC9]
                            {
                                let disp = i32_le(win, k + 3);
                                if (0x100..=0x2000).contains(&disp) {
                                    *avatar_owner_counts.entry(disp as u64).or_insert(0) += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    let avatar_client_owner_handle_off = avatar_owner_counts
        .into_iter()
        .max_by_key(|&(_, count)| count)
        .map(|(off, _)| off)?;

    // 3. LotusHudRedux::UpdateAbilityBar -> hud_abilities_vec_off (0xD0), hud_ready_vec_off (0x4B8), hud_blocked_vec_off (0x4C8)
    let blocked_xrefs = xrefs.get(&s_blocked)?;
    if blocked_xrefs.len() != 1 {
        return None;
    }
    let bx = blocked_xrefs[0];
    let px = xrefs
        .get(&s_panel)?
        .iter()
        .copied()
        .filter(|&x| x >= bx.saturating_sub(0x700) && x < bx)
        .max()?;
    let dx = xrefs
        .get(&s_dots)?
        .iter()
        .copied()
        .filter(|&x| x >= bx.saturating_sub(0x400) && x < bx)
        .max()?;

    let mut hud_abilities_vec_off: Option<u64> = None;
    {
        let w = &text[px.saturating_sub(0x30)..px];
        if w.len() >= 7 {
            for k in (0..=w.len() - 7).rev() {
                if w[k] == 0x48 && w[k + 1] == 0x8D && (w[k + 2] & 0xC0) == 0x80 {
                    let disp = i32_le(w, k + 3);
                    if (0x40..=0x300).contains(&disp) {
                        hud_abilities_vec_off = Some(disp as u64);
                        break;
                    }
                }
            }
        }
    }
    let hud_abilities_vec_off = hud_abilities_vec_off?;

    let mut hud_ready_vec_off: Option<u64> = None;
    {
        let w = &text[dx..(dx + 0x80).min(text.len())];
        if w.len() >= 7 {
            for k in 0..=w.len() - 7 {
                if w[k] == 0x48 && w[k + 1] == 0x8B && (w[k + 2] & 0xC7) == 0x83 {
                    let disp = i32_le(w, k + 3);
                    if (0x200..=0x800).contains(&disp) {
                        hud_ready_vec_off = Some(disp as u64);
                        break;
                    }
                }
            }
        }
    }
    let hud_ready_vec_off = hud_ready_vec_off?;

    let mut hud_blocked_vec_off: Option<u64> = None;
    {
        let w = &text[bx.saturating_sub(0x50)..bx];
        if w.len() >= 7 {
            for k in (0..=w.len() - 7).rev() {
                if w[k] == 0x48 && w[k + 1] == 0x8B && (w[k + 2] & 0xC7) == 0x83 {
                    let disp = i32_le(w, k + 3);
                    if (0x200..=0x800).contains(&disp) {
                        hud_blocked_vec_off = Some(disp as u64);
                        break;
                    }
                }
            }
        }
    }
    let hud_blocked_vec_off = hud_blocked_vec_off?;

    // 4. LotusHudRedux::UpdateAbilityTimers -> hud_disp_timers_vec_off (0x448), hud_lua_timers_vec_off (0x458), hud_cpp_timers_vec_off (0x478)
    let atc_xrefs = xrefs.get(&s_atc)?;
    if atc_xrefs.len() != 1 {
        return None;
    }
    let ax = atc_xrefs[0];
    let ux = xrefs
        .get(&s_uat)?
        .iter()
        .copied()
        .find(|&x| x >= ax && x < ax + 0x100)?;

    let mut hud_disp_timers_vec_off: Option<u64> = None;
    {
        let w = &text[ux..(ux + 0x40).min(text.len())];
        if w.len() >= 8 {
            for k in 0..=w.len() - 8 {
                if matches!(w[k], 0x48 | 0x49 | 0x4C | 0x4D)
                    && w[k + 1] == 0x8B
                    && matches!(w[k + 2], 0x84 | 0x8C | 0x94)
                    && w[k + 3] == 0x24
                {
                    let disp = i32_le(w, k + 4);
                    if (0x200..=0x800).contains(&disp) {
                        hud_disp_timers_vec_off = Some(disp as u64);
                        break;
                    }
                }
            }
        }
    }
    let hud_disp_timers_vec_off = hud_disp_timers_vec_off?;

    let mut hud_lua_timers_vec_off: Option<u64> = None;
    {
        let w = &text[ax.saturating_sub(0x350)..ax];
        if w.len() >= 16 {
            for k in (0..=w.len() - 16).rev() {
                if matches!(w[k], 0x49 | 0x4D)
                    && w[k + 1] == 0x8B
                    && w[k + 2] == 0x94
                    && w[k + 3] == 0x24
                {
                    let disp = i32_le(w, k + 4);
                    if (0x200..=0x800).contains(&disp) && disp as u64 != hud_disp_timers_vec_off {
                        hud_lua_timers_vec_off = Some(disp as u64);
                        break;
                    }
                }
            }
        }
    }
    let hud_lua_timers_vec_off = hud_lua_timers_vec_off?;

    let mut cpp_counts: HashMap<u64, usize> = HashMap::new();
    {
        let lo = ax.saturating_sub(0x500);
        let hi = ax.saturating_sub(0x350);
        if hi > lo + 8 {
            let w = &text[lo..hi];
            for k in 0..=w.len() - 8 {
                if matches!(w[k], 0x49 | 0x4D)
                    && matches!(w[k + 1], 0x8B | 0x8D)
                    && (w[k + 2] & 0xC7) == 0x84
                    && w[k + 3] == 0x24
                {
                    let disp = i32_le(w, k + 4);
                    let d = disp as u64;
                    if (0x200..=0x800).contains(&disp)
                        && d != hud_disp_timers_vec_off
                        && d != hud_lua_timers_vec_off
                    {
                        *cpp_counts.entry(d).or_insert(0) += 1;
                    }
                }
            }
        }
    }
    let hud_cpp_timers_vec_off = cpp_counts
        .into_iter()
        .max_by_key(|&(_, count)| count)
        .map(|(off, _)| off)?;

    // 5. LotusHudRedux::UpdateEnergyBar -> hud_energy_off (0x500)
    let mut hud_energy_off: Option<u64> = None;
    for &ex in xrefs.get(&s_ebar)? {
        let w = &text[ex.saturating_sub(0x150)..ex];
        if w.len() < 8 {
            continue;
        }
        let mut disps = Vec::new();
        for k in 0..=w.len() - 8 {
            if w[k..k + 3] == [0xF3, 0x0F, 0x10] && (w[k + 3] & 0xC0) == 0x80 {
                let disp = i32_le(w, k + 4);
                if (0x100..=0x1000).contains(&disp) {
                    disps.push(disp);
                }
            }
        }
        for &d in &disps {
            if disps.contains(&(d + 4)) && disps.contains(&(d + 8)) {
                hud_energy_off = Some(d as u64);
                break;
            }
        }
        if hud_energy_off.is_some() {
            break;
        }
    }
    let hud_energy_off = hud_energy_off?;

    // 6. PowerSuit::DumpDebugInfo -> ability_active_off (0x678), ability_cooldown_off (0x664)
    let act_xrefs = xrefs.get(&s_act)?;
    let cd_xrefs = xrefs.get(&s_cd)?;
    if act_xrefs.len() != 1 || cd_xrefs.len() != 1 {
        return None;
    }
    let mut ability_active_off: Option<u64> = None;
    {
        let w = &text[act_xrefs[0]..(act_xrefs[0] + 0x50).min(text.len())];
        if w.len() >= 7 {
            for k in 0..=w.len() - 7 {
                if w[k] == 0x44 && w[k + 1] == 0x38 && (w[k + 2] & 0xC0) == 0x80 {
                    let disp = i32_le(w, k + 3);
                    if (0x400..=0x7E0).contains(&disp) {
                        ability_active_off = Some(disp as u64);
                        break;
                    }
                }
            }
        }
    }
    let ability_active_off = ability_active_off?;

    let mut ability_cooldown_off: Option<u64> = None;
    {
        let w = &text[cd_xrefs[0]..(cd_xrefs[0] + 0x30).min(text.len())];
        if w.len() >= 8 {
            for k in 0..=w.len() - 8 {
                if w[k..k + 3] == [0xF3, 0x0F, 0x10] && (w[k + 3] & 0xC0) == 0x80 {
                    let disp = i32_le(w, k + 4);
                    if (0x400..=0x7E0).contains(&disp) {
                        ability_cooldown_off = Some(disp as u64);
                        break;
                    }
                }
            }
        }
    }
    let ability_cooldown_off = ability_cooldown_off?;

    // 7. PowerSuit::TryActivateAbility -> ability_channeled_off (0x63C) anchored by AbilityInUse + ability_active_off
    let pat_act = (ability_active_off as i32).to_le_bytes();
    let pat_act1 = ((ability_active_off + 1) as i32).to_le_bytes();
    let mut ability_channeled_off: Option<u64> = None;
    for &ix in xrefs.get(&s_inuse)? {
        let w = &text[ix.saturating_sub(0x300)..ix];
        if w.len() < 12 {
            continue;
        }
        for p in 2..w.len().saturating_sub(8) {
            if w[p..p + 4] == pat_act
                && w[p - 2] == 0x80
                && (w[p - 1] & 0xF8) == 0xB8
                && w[p + 4..(p + 20).min(w.len())]
                    .windows(4)
                    .any(|win| win == pat_act1)
            {
                let modrm = w[p - 1];
                let back = &w[p.saturating_sub(0x22)..p - 2];
                let mut cands = Vec::new();
                if back.len() >= 7 {
                    for k in 0..=back.len() - 7 {
                        if back[k] == 0x80 && back[k + 1] == modrm && back[k + 6] == 0x00 {
                            let disp = i32_le(back, k + 2);
                            if (0x400..=0x7E0).contains(&disp) {
                                cands.push(disp as u64);
                            }
                        }
                    }
                }
                if cands.len() >= 2 {
                    ability_channeled_off = Some(cands[0]);
                    break;
                }
            }
        }
        if ability_channeled_off.is_some() {
            break;
        }
    }
    let ability_channeled_off = ability_channeled_off?;

    let resolved = AbilityOffsets {
        avatar_client_owner_handle_off,
        owner_hud_handle_off,
        vt_lotus_hud_redux_rva,
        vt_power_suit_ability_rva,
        intern_table_rva,
        hud_abilities_vec_off,
        hud_disp_timers_vec_off,
        hud_lua_timers_vec_off,
        hud_cpp_timers_vec_off,
        hud_ready_vec_off,
        hud_blocked_vec_off,
        hud_energy_off,
        ability_channeled_off,
        ability_cooldown_off,
        ability_active_off,
    };
    resolved.is_verified().then_some(resolved)
}

/// Strict SHA-256 invalidation gate for [`AbilityOffsets`]:
/// - `sha256 == expected_sha256` -> uses [`DEFAULT_OFFSETS`] directly;
/// - `sha256 != expected_sha256` -> does NOT trust [`DEFAULT_OFFSETS`]; runs PE string-anchor
///   resolution via [`resolve_ability_offsets_from_pe_bytes`], and invalidates to
///   [`AbilityOffsets::default`] (`is_verified() == false` -> guaranteed `Unavailable`) if any anchor fails.
pub fn resolve_ability_offsets_for_build(
    pe_bytes: &[u8],
    expected_sha256: &str,
    intern_table_rva: u64,
) -> AbilityOffsetResolution {
    let mut hasher = Sha256::new();
    hasher.update(pe_bytes);
    let sha256: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if sha256.eq_ignore_ascii_case(expected_sha256) {
        let mut offsets = DEFAULT_OFFSETS;
        if intern_table_rva != 0 {
            offsets.intern_table_rva = intern_table_rva;
        }
        return AbilityOffsetResolution {
            sha256,
            source: AbilityOffsetSource::StaticVerifiedSha256,
            offsets,
        };
    }
    match resolve_ability_offsets_from_pe_bytes(pe_bytes, intern_table_rva) {
        Some(offsets) => AbilityOffsetResolution {
            sha256,
            source: AbilityOffsetSource::PeStringAnchorResolved,
            offsets,
        },
        None => AbilityOffsetResolution {
            sha256,
            source: AbilityOffsetSource::InvalidatedUnresolved,
            offsets: AbilityOffsets::default(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rarity;
    use std::collections::HashMap;

    const VT_TENNO_AVATAR: u64 = 0x22F_5230;
    const VT_INVENTORY_CTRL: u64 = 0x233_1A78;
    const VT_POWER_SUIT: u64 = 0x239_2E10;
    const SHADOW_F32_MASK: u32 = 0x2C67_B217;
    const KEY_F32: u32 = 0x8637_D1B6;

    struct FakeMem {
        bytes: HashMap<u64, u8>,
    }

    impl FakeMem {
        fn new() -> Self {
            Self {
                bytes: HashMap::new(),
            }
        }
        fn write_bytes(&mut self, addr: u64, data: &[u8]) {
            for (i, &b) in data.iter().enumerate() {
                self.bytes.insert(addr + i as u64, b);
            }
        }
        fn write_u8(&mut self, addr: u64, v: u8) {
            self.write_bytes(addr, &[v]);
        }
        fn write_u32(&mut self, addr: u64, v: u32) {
            self.write_bytes(addr, &v.to_le_bytes());
        }
        fn write_f32(&mut self, addr: u64, v: f32) {
            self.write_bytes(addr, &v.to_le_bytes());
        }
        fn write_u64(&mut self, addr: u64, v: u64) {
            self.write_bytes(addr, &v.to_le_bytes());
        }
        fn write_vec_hdr(&mut self, addr: u64, ptr: u64, byte_len: u32) {
            self.write_u64(addr, ptr);
            self.write_u32(addr + 8, byte_len);
        }
        fn write_sso_inline(&mut self, addr: u64, s: &str) {
            assert!(s.len() <= 15);
            let mut buf = [0u8; 16];
            buf[..s.len()].copy_from_slice(s.as_bytes());
            buf[15] = (15 - s.len()) as u8;
            self.write_bytes(addr, &buf);
        }
        fn write_sso_heap(&mut self, addr: u64, heap_ptr: u64, s: &str) {
            self.write_bytes(heap_ptr, s.as_bytes());
            let mut buf = [0u8; 16];
            buf[0..8].copy_from_slice(&heap_ptr.to_le_bytes());
            buf[8..12].copy_from_slice(&(s.len() as u32).to_le_bytes());
            buf[15] = 0xFF;
            self.write_bytes(addr, &buf);
        }
        fn write_enc_f32(&mut self, field_addr: u64, val: f32) {
            let raw = (val.to_bits() ^ ((field_addr >> 3) as u32) ^ KEY_F32).rotate_right(17);
            let shadow = raw ^ SHADOW_F32_MASK;
            self.write_u32(field_addr - 4, shadow);
            self.write_u32(field_addr, raw);
        }
    }

    impl Memory for FakeMem {
        fn read(&self, addr: u64, out: &mut [u8]) -> bool {
            for (i, slot) in out.iter_mut().enumerate() {
                let Some(&b) = self.bytes.get(&(addr + i as u64)) else {
                    return false;
                };
                *slot = b;
            }
            true
        }
    }

    struct SlotSpec<'a> {
        active: u8,
        channeled: u8,
        cooldown_s: f32,
        ready: u8,
        blocked: u8,
        cpp_timers: &'a [f32],
        lua_text: &'a str,
        disp_text: &'a str,
    }

    struct FixtureAddrs {
        base: u64,
        avatar: u64,
        hud: u64,
        abilities_vec_ptr: u64,
        ready_vec_ptr: u64,
        disp_vec_ptr: u64,
        ability_addrs: [u64; 4],
    }

    fn build_hud_fixture(
        delegated: bool,
        energy: f32,
        slot_count: usize,
        slots: &[SlotSpec<'_>],
    ) -> (FakeMem, FixtureAddrs) {
        let mut mem = FakeMem::new();
        let o = DEFAULT_OFFSETS;
        let base = 0x0000_7FF7_2AF9_0000_u64;
        let avatar = 0x0000_0261_C4F9_0270_u64;
        let owner_h = 0x0000_0261_4000_0010_u64;
        let owner = 0x0000_0261_5000_0000_u64;
        let hud_h = 0x0000_0261_4000_0018_u64;
        let hud = 0x0000_0262_B9DE_6A80_u64;

        let ic_h = 0x0000_0261_4000_0020_u64;
        let ic = 0x0000_0261_4DBA_08A0_u64;
        let suit_h = 0x0000_0261_4000_0030_u64;
        let suit = 0x0000_0261_4DB0_DF90_u64;
        let suit_owner_h = 0x0000_0261_4000_0040_u64;

        let abilities_vec_ptr = 0x0000_0262_6000_0000_u64;
        let disp_vec_ptr = 0x0000_0262_6000_1000_u64;
        let lua_vec_ptr = 0x0000_0262_6000_2000_u64;
        let cpp_vec_ptr = 0x0000_0262_6000_3000_u64;
        let ready_vec_ptr = 0x0000_0262_6000_4000_u64;
        let blocked_vec_ptr = 0x0000_0262_6000_5000_u64;

        mem.write_u64(
            avatar,
            base + if delegated { 0x22F_9990 } else { VT_TENNO_AVATAR },
        );
        mem.write_u64(avatar + o.avatar_client_owner_handle_off, owner_h);
        mem.write_u64(owner_h, owner);
        mem.write_u64(owner + o.owner_hud_handle_off, hud_h);
        mem.write_u64(hud_h, hud);

        // Also wire PowerSuit energy fallback chain
        mem.write_u64(avatar + 0x8E8, ic_h);
        mem.write_u64(ic_h, ic);
        mem.write_u64(ic, base + VT_INVENTORY_CTRL);
        mem.write_u64(ic + 0xD00, suit_h);
        mem.write_u64(suit_h, suit);
        mem.write_u64(
            suit,
            base + if delegated { 0x239_9990 } else { VT_POWER_SUIT },
        );
        mem.write_u64(suit + 0xF8, suit_owner_h);
        mem.write_u64(suit_owner_h, avatar);
        mem.write_u8(suit + 0x3F10, u8::from(delegated));
        mem.write_enc_f32(suit + 0x39F8, energy);

        // LotusHudRedux header & vectors
        mem.write_u64(hud, base + o.vt_lotus_hud_redux_rva);
        mem.write_f32(hud + o.hud_energy_off, energy);
        mem.write_vec_hdr(hud + o.hud_abilities_vec_off, abilities_vec_ptr, (slot_count * 8) as u32);
        mem.write_vec_hdr(hud + o.hud_disp_timers_vec_off, disp_vec_ptr, (slot_count * 16) as u32);
        mem.write_vec_hdr(hud + o.hud_lua_timers_vec_off, lua_vec_ptr, (slot_count * 16) as u32);
        mem.write_vec_hdr(hud + o.hud_cpp_timers_vec_off, cpp_vec_ptr, (slot_count * 16) as u32);
        mem.write_vec_hdr(hud + o.hud_ready_vec_off, ready_vec_ptr, slot_count as u32);
        mem.write_vec_hdr(hud + o.hud_blocked_vec_off, blocked_vec_ptr, slot_count as u32);

        let mut ability_addrs = [0u64; 4];
        for (i, spec) in slots.iter().enumerate().take(slot_count) {
            let ab_handle = 0x0000_0262_7000_0000_u64 + (i as u64) * 8;
            let ab_addr = 0x0000_0262_7100_0000_u64 + (i as u64) * 0x1000;
            if i < 4 {
                ability_addrs[i] = ab_addr;
            }
            mem.write_u64(abilities_vec_ptr + (i as u64) * 8, ab_handle);
            mem.write_u64(ab_handle, ab_addr);
            mem.write_u64(ab_addr, base + o.vt_power_suit_ability_rva);
            mem.write_u8(ab_addr + o.ability_active_off, spec.active);
            mem.write_u8(ab_addr + o.ability_channeled_off, spec.channeled);
            mem.write_f32(ab_addr + o.ability_cooldown_off, spec.cooldown_s);

            mem.write_u8(ready_vec_ptr + i as u64, spec.ready);
            mem.write_u8(blocked_vec_ptr + i as u64, spec.blocked);
            mem.write_sso_inline(disp_vec_ptr + (i as u64) * 16, spec.disp_text);
            mem.write_sso_inline(lua_vec_ptr + (i as u64) * 16, spec.lua_text);

            if spec.cpp_timers.is_empty() {
                mem.write_vec_hdr(cpp_vec_ptr + (i as u64) * 16, 0, 0);
            } else {
                let t_ptr = 0x0000_0262_7200_0000_u64 + (i as u64) * 0x200;
                mem.write_vec_hdr(
                    cpp_vec_ptr + (i as u64) * 16,
                    t_ptr,
                    (spec.cpp_timers.len() * 16) as u32,
                );
                for (j, &t) in spec.cpp_timers.iter().enumerate() {
                    mem.write_f32(t_ptr + (j as u64) * 16 + 8, t);
                }
            }
        }

        (
            mem,
            FixtureAddrs {
                base,
                avatar,
                hud,
                abilities_vec_ptr,
                ready_vec_ptr,
                disp_vec_ptr,
                ability_addrs,
            },
        )
    }

    fn mk_obj(hierarchy: &[&str], categories: &[&str]) -> Object {
        Object {
            address: 0,
            handle: 0,
            pos: [0.0; 3],
            kind: hierarchy[0].to_owned(),
            hierarchy: hierarchy.iter().map(|s| (*s).to_owned()).collect(),
            categories: categories.iter().map(|s| (*s).to_owned()).collect(),
            projected: None,
            distance: 0.0,
            rarity: Rarity::Unknown,
            head: None,
            bounds: None,
            weakpoints: Vec::new(),
            service: false,
        }
    }

    #[test]
    fn default_offsets_are_verified_and_zero_offsets_fail_closed() {
        assert!(DEFAULT_OFFSETS.is_verified());
        let zero = AbilityOffsets::default();
        assert!(!zero.is_verified());
        let specs = [
            SlotSpec { active: 0, channeled: 0, cooldown_s: 0.0, ready: 1, blocked: 0, cpp_timers: &[], lua_text: "91", disp_text: "91" },
            SlotSpec { active: 0, channeled: 0, cooldown_s: 0.0, ready: 1, blocked: 0, cpp_timers: &[], lua_text: "", disp_text: "" },
            SlotSpec { active: 0, channeled: 0, cooldown_s: 0.0, ready: 1, blocked: 0, cpp_timers: &[], lua_text: "", disp_text: "" },
            SlotSpec { active: 1, channeled: 1, cooldown_s: 0.0, ready: 1, blocked: 0, cpp_timers: &[], lua_text: "", disp_text: "" },
        ];
        let (mem, addrs) = build_hud_fixture(false, 200.0, 4, &specs);
        let suit_h = vec!["SarynPrimePowerSuit".to_owned(), "PowerSuit".to_owned()];
        let snap = read_ability_bar_with_offsets(
            &mem,
            addrs.base,
            addrs.avatar,
            AvatarForm::Warframe,
            &suit_h,
            &zero,
        );
        assert_eq!(snap.energy, Some(200.0));
        assert_eq!(snap.slots, [AbilitySlotTelemetry::Unavailable; 4]);
    }

    #[test]
    fn decodes_lua_sso_cpp_timers_cooldowns_and_channeled_slots() {
        let specs = [
            // Slot 1: Lua-scripted duration buff (like Cyte-09 Seek), fractional <10s timer
            SlotSpec { active: 0, channeled: 0, cooldown_s: 0.0, ready: 1, blocked: 0, cpp_timers: &[], lua_text: "1.366", disp_text: "1.366" },
            // Slot 2: C++ duration timer vector with multiple instances (max wins = 12.5s), blocked by nullifier
            SlotSpec { active: 1, channeled: 0, cooldown_s: 0.0, ready: 1, blocked: 1, cpp_timers: &[4.0, 12.5], lua_text: "", disp_text: "13" },
            // Slot 3: Pure cooldown (e.g. Cyte-09 Evade): disp_text shows "42" from cooldown, NOT buff remaining_s!
            SlotSpec { active: 0, channeled: 0, cooldown_s: 42.25, ready: 0, blocked: 0, cpp_timers: &[], lua_text: "", disp_text: "42" },
            // Slot 4: Channeled exalted toggle (e.g. Cyte-09 Neutralize): mActive=1, mToggle=1, no timer
            SlotSpec { active: 1, channeled: 1, cooldown_s: 0.0, ready: 1, blocked: 0, cpp_timers: &[], lua_text: "", disp_text: "" },
        ];
        let (mem, addrs) = build_hud_fixture(false, 112.5, 4, &specs);
        let suit_h = vec!["TitaniaPrimePowerSuit".to_owned(), "PowerSuit".to_owned()];
        let snap = read_ability_bar(&mem, addrs.base, addrs.avatar, AvatarForm::Warframe, &suit_h);
        assert_eq!(snap.form, AvatarForm::Warframe);
        assert_eq!(snap.suit_class.as_deref(), Some("titania"));
        assert!(snap.in_combat_zone);
        assert_eq!(snap.energy, Some(112.5));
        assert_eq!(
            snap.slots,
            [
                AbilitySlotTelemetry::Ready {
                    active: true,
                    remaining_s: 1.366,
                    cooldown_s: 0.0,
                    channeled: false,
                    usable: true,
                },
                AbilitySlotTelemetry::Ready {
                    active: true,
                    remaining_s: 12.5,
                    cooldown_s: 0.0,
                    channeled: false,
                    usable: false,
                },
                AbilitySlotTelemetry::Ready {
                    active: false,
                    remaining_s: 0.0,
                    cooldown_s: 42.25,
                    channeled: false,
                    usable: false,
                },
                AbilitySlotTelemetry::Ready {
                    active: true,
                    remaining_s: 0.0,
                    cooldown_s: 0.0,
                    channeled: true,
                    usable: true,
                },
            ]
        );
    }

    #[test]
    fn decodes_heap_sso_timer_and_mm_ss_format() {
        let specs = [
            SlotSpec { active: 0, channeled: 0, cooldown_s: 0.0, ready: 1, blocked: 0, cpp_timers: &[], lua_text: "", disp_text: "" },
            SlotSpec { active: 0, channeled: 0, cooldown_s: 0.0, ready: 1, blocked: 0, cpp_timers: &[], lua_text: "1:30", disp_text: "1:30" },
            SlotSpec { active: 0, channeled: 0, cooldown_s: 0.0, ready: 1, blocked: 0, cpp_timers: &[], lua_text: "", disp_text: "" },
            SlotSpec { active: 0, channeled: 0, cooldown_s: 0.0, ready: 1, blocked: 0, cpp_timers: &[], lua_text: "", disp_text: "" },
        ];
        let (mut mem, addrs) = build_hud_fixture(false, 150.0, 4, &specs);
        // Overwrite slot 0 displayed SSO string with a heap-allocated string (>15 bytes padded)
        mem.write_sso_heap(addrs.disp_vec_ptr, 0x0000_0262_8000_0000, "   18.75000000000  ");
        let suit_h = vec!["VoltPowerSuit".to_owned(), "PowerSuit".to_owned()];
        let snap = read_ability_bar(&mem, addrs.base, addrs.avatar, AvatarForm::Warframe, &suit_h);
        assert_eq!(
            snap.slots[0],
            AbilitySlotTelemetry::Ready {
                active: true,
                remaining_s: 18.75,
                cooldown_s: 0.0,
                channeled: false,
                usable: true,
            }
        );
        assert_eq!(
            snap.slots[1],
            AbilitySlotTelemetry::Ready {
                active: true,
                remaining_s: 90.0,
                cooldown_s: 0.0,
                channeled: false,
                usable: true,
            }
        );
    }

    #[test]
    fn fails_closed_on_bad_vtable_nan_negative_absurd_time_or_bad_bool() {
        let specs = [
            SlotSpec { active: 1, channeled: 0, cooldown_s: 0.0, ready: 1, blocked: 0, cpp_timers: &[10.0], lua_text: "", disp_text: "10" },
            SlotSpec { active: 0, channeled: 0, cooldown_s: 0.0, ready: 1, blocked: 0, cpp_timers: &[], lua_text: "", disp_text: "" },
            SlotSpec { active: 0, channeled: 0, cooldown_s: 0.0, ready: 1, blocked: 0, cpp_timers: &[], lua_text: "", disp_text: "" },
            SlotSpec { active: 0, channeled: 1, cooldown_s: 0.0, ready: 1, blocked: 0, cpp_timers: &[], lua_text: "", disp_text: "" },
        ];
        let suit_h = vec!["VoltPowerSuit".to_owned(), "PowerSuit".to_owned()];

        // Corrupted LotusHudRedux vtable
        let (mut mem, addrs) = build_hud_fixture(false, 100.0, 4, &specs);
        mem.write_u64(addrs.hud, addrs.base + 0x111_1111);
        let snap = read_ability_bar(&mem, addrs.base, addrs.avatar, AvatarForm::Warframe, &suit_h);
        assert_eq!(snap.slots, [AbilitySlotTelemetry::Unavailable; 4]);

        // Corrupted PowerSuitAbility vtable on slot 2
        let (mut mem, addrs) = build_hud_fixture(false, 100.0, 4, &specs);
        mem.write_u64(addrs.ability_addrs[2], addrs.base + 0x999_9999);
        let snap = read_ability_bar(&mem, addrs.base, addrs.avatar, AvatarForm::Warframe, &suit_h);
        assert_eq!(snap.slots, [AbilitySlotTelemetry::Unavailable; 4]);

        // NaN cooldown_s
        let (mut mem, addrs) = build_hud_fixture(false, 100.0, 4, &specs);
        mem.write_f32(addrs.ability_addrs[1] + DEFAULT_OFFSETS.ability_cooldown_off, f32::NAN);
        let snap = read_ability_bar(&mem, addrs.base, addrs.avatar, AvatarForm::Warframe, &suit_h);
        assert_eq!(snap.slots, [AbilitySlotTelemetry::Unavailable; 4]);

        // Negative cooldown_s
        let (mut mem, addrs) = build_hud_fixture(false, 100.0, 4, &specs);
        mem.write_f32(addrs.ability_addrs[2] + DEFAULT_OFFSETS.ability_cooldown_off, -0.5);
        let snap = read_ability_bar(&mem, addrs.base, addrs.avatar, AvatarForm::Warframe, &suit_h);
        assert_eq!(snap.slots, [AbilitySlotTelemetry::Unavailable; 4]);

        // Absurd duration > 3600 s in SSO timer
        let (mut mem, addrs) = build_hud_fixture(false, 100.0, 4, &specs);
        mem.write_sso_inline(addrs.disp_vec_ptr, "4000.5");
        let snap = read_ability_bar(&mem, addrs.base, addrs.avatar, AvatarForm::Warframe, &suit_h);
        assert_eq!(snap.slots, [AbilitySlotTelemetry::Unavailable; 4]);

        // Invalid boolean byte (> 1) in HUD ready flag
        let (mut mem, addrs) = build_hud_fixture(false, 100.0, 4, &specs);
        mem.write_u8(addrs.ready_vec_ptr + 3, 2);
        let snap = read_ability_bar(&mem, addrs.base, addrs.avatar, AvatarForm::Warframe, &suit_h);
        assert_eq!(snap.slots, [AbilitySlotTelemetry::Unavailable; 4]);

        // Null ability handle entry
        let (mut mem, addrs) = build_hud_fixture(false, 100.0, 4, &specs);
        mem.write_u64(addrs.abilities_vec_ptr + 8, 0);
        let snap = read_ability_bar(&mem, addrs.base, addrs.avatar, AvatarForm::Warframe, &suit_h);
        assert_eq!(snap.slots, [AbilitySlotTelemetry::Unavailable; 4]);
    }

    #[test]
    fn decodes_necramech_archwing_and_two_slot_operator_forms() {
        let specs = [
            SlotSpec { active: 1, channeled: 0, cooldown_s: 0.0, ready: 1, blocked: 0, cpp_timers: &[22.0], lua_text: "", disp_text: "22" },
            SlotSpec { active: 1, channeled: 1, cooldown_s: 0.0, ready: 1, blocked: 0, cpp_timers: &[], lua_text: "", disp_text: "" },
            SlotSpec { active: 0, channeled: 0, cooldown_s: 3.0, ready: 0, blocked: 0, cpp_timers: &[], lua_text: "", disp_text: "3" },
            SlotSpec { active: 1, channeled: 1, cooldown_s: 0.0, ready: 1, blocked: 0, cpp_timers: &[15.0], lua_text: "", disp_text: "15" },
        ];

        // Necramech
        let (mem, addrs) = build_hud_fixture(true, 240.0, 4, &specs);
        let mech_h = vec!["VoidrigMechAvatar".to_owned(), "LotusMechAvatar".to_owned()];
        let mech_snap = read_ability_bar(&mem, addrs.base, addrs.avatar, AvatarForm::Necramech, &mech_h);
        assert_eq!(mech_snap.form, AvatarForm::Necramech);
        assert_eq!(mech_snap.suit_class.as_deref(), Some("voidrig"));
        assert_eq!(mech_snap.energy, Some(240.0));
        assert!(mech_snap.slots.iter().all(|s| matches!(s, AbilitySlotTelemetry::Ready { .. })));

        // Archwing
        let (mem, addrs) = build_hud_fixture(true, 160.0, 4, &specs);
        let aw_h = vec!["AmeshaFlightJetPack".to_owned(), "FlightJetPack".to_owned()];
        let aw_snap = read_ability_bar(&mem, addrs.base, addrs.avatar, AvatarForm::Archwing, &aw_h);
        assert_eq!(aw_snap.form, AvatarForm::Archwing);
        assert_eq!(aw_snap.suit_class.as_deref(), Some("amesha"));
        assert_eq!(aw_snap.energy, Some(160.0));
        assert!(aw_snap.slots.iter().all(|s| matches!(s, AbilitySlotTelemetry::Ready { .. })));

        // Operator: only slots 0..2 are decoded even if HUD has only 2 entries.
        let (mem, addrs) = build_hud_fixture(true, 100.0, 2, &specs[..2]);
        let op_h = vec!["CombatOperatorAvatar".to_owned(), "TennoAvatar".to_owned()];
        let op_snap = read_ability_bar(&mem, addrs.base, addrs.avatar, AvatarForm::Operator, &op_h);
        assert_eq!(op_snap.form, AvatarForm::Operator);
        assert_eq!(op_snap.suit_class, None);
        assert_eq!(op_snap.energy, Some(100.0));
        assert!(matches!(op_snap.slots[0], AbilitySlotTelemetry::Ready { .. }));
        assert!(matches!(op_snap.slots[1], AbilitySlotTelemetry::Ready { .. }));
        assert_eq!(op_snap.slots[2], AbilitySlotTelemetry::Unavailable);
        assert_eq!(op_snap.slots[3], AbilitySlotTelemetry::Unavailable);
    }

    #[test]
    fn detects_combat_zone_for_missions_and_simulacrum_but_not_orbiter_or_hubs() {
        let suit = vec!["ExcaliburPowerSuit".to_owned(), "PowerSuit".to_owned()];
        let enemy = mk_obj(&["RifleLancerAvatar", "LotusNpcAvatar"], &["enemies"]);
        let objective = mk_obj(&["CaptureTargetObjectiveMarker"], &["objectives"]);
        let liset = mk_obj(&["LisetDecoration", "Decoration"], &[]);
        let hub = mk_obj(&["HubMarkerInfo", "MarkerInfo"], &[]);
        let vendor = mk_obj(&["KonzuConversationAction", "ConversationAction"], &[]);

        assert!(!detect_in_combat_zone(true, &suit, &[enemy.clone()], &[]));
        assert!(!detect_in_combat_zone(false, &suit, &[], &[liset]));
        assert!(!detect_in_combat_zone(false, &["TennoShipAvatar".to_owned()], &[], &[]));
        assert!(!detect_in_combat_zone(false, &suit, &[], &[hub]));
        assert!(!detect_in_combat_zone(false, &suit, &[], &[vendor]));
        assert!(detect_in_combat_zone(false, &suit, &[enemy], &[]));
        assert!(detect_in_combat_zone(false, &suit, &[objective], &[]));
        assert!(detect_in_combat_zone(false, &suit, &[], &[]));
        assert!(!detect_in_combat_zone(false, &[], &[], &[]));
    }

    #[test]
    fn publish_and_latest_abilities_roundtrip() {
        let snap = AbilityBarSnapshot {
            form: AvatarForm::Warframe,
            suit_class: Some("volt".to_owned()),
            in_combat_zone: true,
            energy: Some(180.0),
            slots: [
                AbilitySlotTelemetry::Ready {
                    active: true,
                    remaining_s: 9.0,
                    cooldown_s: 0.0,
                    channeled: false,
                    usable: true,
                },
                AbilitySlotTelemetry::Unavailable,
                AbilitySlotTelemetry::Unavailable,
                AbilitySlotTelemetry::Unavailable,
            ],
        };
        publish_live_abilities(snap.clone());
        assert_eq!(latest_abilities(), snap);
        publish_live_abilities(AbilityBarSnapshot::empty());
        assert_eq!(latest_abilities(), AbilityBarSnapshot::empty());
    }

    #[test]
    fn type_info_name_validation_works_without_vtable_rva_and_rejects_wrong_class() {
        let specs = [
            SlotSpec { active: 0, channeled: 0, cooldown_s: 0.0, ready: 1, blocked: 0, cpp_timers: &[], lua_text: "45.5", disp_text: "46" },
            SlotSpec { active: 0, channeled: 0, cooldown_s: 0.0, ready: 1, blocked: 0, cpp_timers: &[], lua_text: "", disp_text: "" },
            SlotSpec { active: 0, channeled: 0, cooldown_s: 0.0, ready: 1, blocked: 0, cpp_timers: &[], lua_text: "", disp_text: "" },
            SlotSpec { active: 1, channeled: 1, cooldown_s: 0.0, ready: 1, blocked: 0, cpp_timers: &[], lua_text: "", disp_text: "" },
        ];
        let (mut mem, addrs) = build_hud_fixture(false, 120.0, 4, &specs);

        // Wire internTable + TypeInfo descriptors for LotusHudRedux & PowerSuitAbility
        let intern_table_ptr = 0x0000_0262_9000_0000_u64;
        let bucket_ptr = 0x0000_0262_9001_0000_u64;
        let hud_desc = 0x0000_0262_9002_0000_u64;
        let psa_desc = 0x0000_0262_9002_0100_u64;
        mem.write_u64(addrs.base + STATIC_INTERN_TABLE_RVA, intern_table_ptr);
        mem.write_u64(intern_table_ptr + 1 * 16, bucket_ptr);
        // Bucket 1 offset 0 -> "LotusHudRedux\0", offset 0x40 -> "PowerSuitAbility\0"
        let mut s_hud = [0u8; 64];
        s_hud[..13].copy_from_slice(b"LotusHudRedux");
        mem.write_bytes(bucket_ptr, &s_hud);
        let mut s_psa = [0u8; 64];
        s_psa[..16].copy_from_slice(b"PowerSuitAbility");
        mem.write_bytes(bucket_ptr + 0x40, &s_psa);

        mem.write_u32(hud_desc + 0x2C, (0u32 << 16) | 1);
        mem.write_u32(psa_desc + 0x2C, (0x40u32 << 16) | 1);
        mem.write_u64(addrs.hud + 8, hud_desc);
        for &ab in &addrs.ability_addrs {
            mem.write_u64(ab + 8, psa_desc);
        }

        // Zero out vtable RVAs (simulate hotfix vtable shift) -> TypeInfo validates both classes!
        let mut ti_offsets = DEFAULT_OFFSETS;
        ti_offsets.vt_lotus_hud_redux_rva = 0;
        ti_offsets.vt_power_suit_ability_rva = 0;
        assert!(ti_offsets.is_verified());

        let suit_h = vec!["VoltPowerSuit".to_owned(), "PowerSuit".to_owned()];
        let snap = read_ability_bar_with_offsets(
            &mem,
            addrs.base,
            addrs.avatar,
            AvatarForm::Warframe,
            &suit_h,
            &ti_offsets,
        );
        assert_eq!(
            snap.slots[0],
            AbilitySlotTelemetry::Ready {
                active: true,
                remaining_s: 45.5,
                cooldown_s: 0.0,
                channeled: false,
                usable: true,
            }
        );
        assert_eq!(
            snap.slots[3],
            AbilitySlotTelemetry::Ready {
                active: true,
                remaining_s: 0.0,
                cooldown_s: 0.0,
                channeled: true,
                usable: true,
            }
        );

        // Wrong class name in TypeInfo ("LotusHudStatus") fails closed!
        let mut wrong = [0u8; 64];
        wrong[..14].copy_from_slice(b"LotusHudStatus");
        mem.write_bytes(bucket_ptr, &wrong);
        let snap_bad = read_ability_bar_with_offsets(
            &mem,
            addrs.base,
            addrs.avatar,
            AvatarForm::Warframe,
            &suit_h,
            &ti_offsets,
        );
        assert_eq!(snap_bad.slots, [AbilitySlotTelemetry::Unavailable; 4]);
    }

    fn build_synthetic_ability_pe(expected: &AbilityOffsets) -> Vec<u8> {
        let text_va: u64 = 0x1000;
        let rdata_va: u64 = 0x200_0000;
        let mut text = vec![0xCCu8; 0x3000];
        let mut rdata = vec![0u8; 0x2000];

        let mut rdata_cur = 0x10usize;
        let mut add_str = |s: &[u8]| -> u64 {
            let rva = rdata_va + rdata_cur as u64;
            rdata[rdata_cur..rdata_cur + s.len()].copy_from_slice(s);
            rdata[rdata_cur + s.len()] = 0;
            rdata_cur += s.len() + 2;
            rva
        };

        let s_hud_cls = add_str(b"LotusHudRedux");
        let s_psa_cls = add_str(b"PowerSuitAbility");
        let s_panel = add_str(b"AbilityPanel.Ability");
        let s_blocked = add_str(b".Blocked.gotoAndPlay");
        let s_dots = add_str(b"AbilityDots.Ability");
        let s_atc = add_str(b"AbilityTimerComplete");
        let s_uat = add_str(b"UpdateAbilityTimer");
        let s_ebar = add_str(b"AbilityPanel.EnergyBar.gotoAndStop");
        let s_act = add_str(b")   Active: ");
        let s_cd = add_str(b"   Cooldown: ");
        let s_inuse = add_str(b"/Lotus/Language/Game/AbilityInUse");

        let emit_lea = |buf: &mut [u8], pos: usize, rex: u8, modrm: u8, target_rva: u64| {
            let disp = (target_rva as i64 - (text_va + pos as u64 + 7) as i64) as i32;
            buf[pos] = rex;
            buf[pos + 1] = 0x8D;
            buf[pos + 2] = modrm;
            buf[pos + 3..pos + 7].copy_from_slice(&disp.to_le_bytes());
        };

        let hud_parent_ti: u64 = 0x28C_1C30;
        let hud_ti: u64 = 0x29B_4580;
        let psa_ti: u64 = 0x29D_5BA0;
        let hud_ctor_rva: u64 = text_va + 0x200;
        let hud_thunk_rva: u64 = text_va + 0x180;
        let psa_ctor_rva: u64 = text_va + 0x280;
        let psa_thunk_rva: u64 = text_va + 0x1A0;

        // 1. LotusHudRedux registration @ 0x100 + thunk + ctor
        emit_lea(&mut text, 0x100, 0x48, 0x15, s_hud_cls);
        emit_lea(&mut text, 0x110, 0x48, 0x0D, hud_thunk_rva);
        emit_lea(&mut text, 0x120, 0x4C, 0x0D, hud_parent_ti);
        emit_lea(&mut text, 0x130, 0x48, 0x0D, hud_ti);
        text[0x180] = 0xE9;
        let rel = (hud_ctor_rva as i64 - (hud_thunk_rva + 5) as i64) as i32;
        text[0x181..0x185].copy_from_slice(&rel.to_le_bytes());
        emit_lea(&mut text, 0x208, 0x48, 0x05, expected.vt_lotus_hud_redux_rva);
        text[0x212..0x215].copy_from_slice(&[0x48, 0x89, 0x01]);

        // PowerSuitAbility registration @ 0x300 + thunk + ctor
        emit_lea(&mut text, 0x300, 0x48, 0x15, s_psa_cls);
        emit_lea(&mut text, 0x310, 0x48, 0x0D, psa_thunk_rva);
        emit_lea(&mut text, 0x320, 0x4C, 0x0D, 0x28B_F040);
        emit_lea(&mut text, 0x330, 0x48, 0x0D, psa_ti);
        text[0x1A0] = 0xE9;
        let rel = (psa_ctor_rva as i64 - (psa_thunk_rva + 5) as i64) as i32;
        text[0x1A1..0x1A5].copy_from_slice(&rel.to_le_bytes());
        emit_lea(&mut text, 0x288, 0x48, 0x05, expected.vt_power_suit_ability_rva);
        text[0x292..0x295].copy_from_slice(&[0x48, 0x89, 0x03]);

        // 2. GetLotusHudRedux @ 0x400 + caller @ 0x500
        let get_hud_off = 0x400usize;
        text[get_hud_off..get_hud_off + 3].copy_from_slice(&[0x48, 0x8B, 0x81]);
        text[get_hud_off + 3..get_hud_off + 7]
            .copy_from_slice(&(expected.owner_hud_handle_off as i32).to_le_bytes());
        text[get_hud_off + 7..get_hud_off + 11].copy_from_slice(&[0x48, 0x83, 0x38, 0x00]);
        emit_lea(&mut text, get_hud_off + 0x30, 0x4C, 0x0D, hud_parent_ti);

        let caller_off = 0x500usize;
        text[caller_off..caller_off + 3].copy_from_slice(&[0x48, 0x8B, 0x80]);
        text[caller_off + 3..caller_off + 7]
            .copy_from_slice(&(expected.avatar_client_owner_handle_off as i32).to_le_bytes());
        text[caller_off + 7..caller_off + 13].copy_from_slice(&[0x48, 0x8B, 0x08, 0x48, 0x85, 0xC9]);
        text[caller_off + 17] = 0xE8;
        let call_rel = ((text_va + get_hud_off as u64) as i64 - (text_va + caller_off as u64 + 22) as i64) as i32;
        text[caller_off + 18..caller_off + 22].copy_from_slice(&call_rel.to_le_bytes());

        // 3. UpdateAbilityBar @ 0x700..0xB00
        text[0x710..0x713].copy_from_slice(&[0x48, 0x8D, 0xBB]);
        text[0x713..0x717].copy_from_slice(&(expected.hud_abilities_vec_off as i32).to_le_bytes());
        emit_lea(&mut text, 0x720, 0x48, 0x35, s_panel);
        emit_lea(&mut text, 0x880, 0x48, 0x05, s_dots);
        text[0x8A0..0x8A3].copy_from_slice(&[0x48, 0x8B, 0x83]);
        text[0x8A3..0x8A7].copy_from_slice(&(expected.hud_ready_vec_off as i32).to_le_bytes());
        text[0xA00..0xA03].copy_from_slice(&[0x48, 0x8B, 0x83]);
        text[0xA03..0xA07].copy_from_slice(&(expected.hud_blocked_vec_off as i32).to_le_bytes());
        emit_lea(&mut text, 0xA20, 0x4C, 0x05, s_blocked);

        // 4. UpdateAbilityTimers @ 0x1000..0x1600
        let atc_off = 0x1480usize;
        text[0x1040..0x1044].copy_from_slice(&[0x49, 0x8B, 0x84, 0x24]);
        text[0x1044..0x1048].copy_from_slice(&(expected.hud_cpp_timers_vec_off as i32).to_le_bytes());
        text[0x1200..0x1204].copy_from_slice(&[0x49, 0x8B, 0x94, 0x24]);
        text[0x1204..0x1208].copy_from_slice(&(expected.hud_lua_timers_vec_off as i32).to_le_bytes());
        emit_lea(&mut text, atc_off, 0x48, 0x15, s_atc);
        emit_lea(&mut text, atc_off + 0x20, 0x48, 0x15, s_uat);
        text[atc_off + 0x30..atc_off + 0x34].copy_from_slice(&[0x49, 0x8B, 0x84, 0x24]);
        text[atc_off + 0x34..atc_off + 0x38]
            .copy_from_slice(&(expected.hud_disp_timers_vec_off as i32).to_le_bytes());

        // 5. UpdateEnergyBar @ 0x1800..0x1900
        text[0x1810..0x1814].copy_from_slice(&[0xF3, 0x0F, 0x10, 0x81]);
        text[0x1814..0x1818].copy_from_slice(&((expected.hud_energy_off + 4) as i32).to_le_bytes());
        text[0x1820..0x1824].copy_from_slice(&[0xF3, 0x0F, 0x10, 0xB1]);
        text[0x1824..0x1828].copy_from_slice(&(expected.hud_energy_off as i32).to_le_bytes());
        text[0x1830..0x1834].copy_from_slice(&[0xF3, 0x0F, 0x10, 0x91]);
        text[0x1834..0x1838].copy_from_slice(&((expected.hud_energy_off + 8) as i32).to_le_bytes());
        emit_lea(&mut text, 0x18B0, 0x48, 0x15, s_ebar);

        // 6. PowerSuit::DumpDebugInfo @ 0x1A00..0x1B00
        emit_lea(&mut text, 0x1A00, 0x48, 0x15, s_act);
        text[0x1A20..0x1A23].copy_from_slice(&[0x44, 0x38, 0xB2]);
        text[0x1A23..0x1A27].copy_from_slice(&(expected.ability_active_off as i32).to_le_bytes());
        emit_lea(&mut text, 0x1A80, 0x48, 0x15, s_cd);
        text[0x1A90..0x1A94].copy_from_slice(&[0xF3, 0x0F, 0x10, 0x89]);
        text[0x1A94..0x1A98].copy_from_slice(&(expected.ability_cooldown_off as i32).to_le_bytes());

        // 7. PowerSuit::TryActivateAbility @ 0x1C00..0x1E00
        text[0x1C10..0x1C12].copy_from_slice(&[0x80, 0xBA]);
        text[0x1C12..0x1C16].copy_from_slice(&(expected.ability_channeled_off as i32).to_le_bytes());
        text[0x1C16] = 0x00;
        text[0x1C19..0x1C1B].copy_from_slice(&[0x80, 0xBA]);
        text[0x1C1B..0x1C1F].copy_from_slice(&(0x6A5i32).to_le_bytes());
        text[0x1C1F] = 0x00;
        text[0x1C22..0x1C24].copy_from_slice(&[0x80, 0xBA]);
        text[0x1C24..0x1C28].copy_from_slice(&(expected.ability_active_off as i32).to_le_bytes());
        text[0x1C28] = 0x00;
        text[0x1C2B..0x1C2D].copy_from_slice(&[0x80, 0xBA]);
        text[0x1C2D..0x1C31].copy_from_slice(&((expected.ability_active_off + 1) as i32).to_le_bytes());
        text[0x1C31] = 0x00;
        emit_lea(&mut text, 0x1D40, 0x48, 0x15, s_inuse);

        // Assemble minimal PE32+ image
        let hdr_size = 0x400usize;
        let text_ptr = hdr_size;
        let rdata_ptr = text_ptr + text.len();
        let mut pe = vec![0u8; rdata_ptr + rdata.len()];
        pe[0..2].copy_from_slice(b"MZ");
        pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        pe[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
        pe[0x86..0x88].copy_from_slice(&2u16.to_le_bytes());
        pe[0x94..0x96].copy_from_slice(&0xF0u16.to_le_bytes());
        pe[0x98..0x9A].copy_from_slice(&0x020Bu16.to_le_bytes());

        let write_sec = |buf: &mut [u8], off: usize, name: &[u8; 8], va: u32, raw_sz: u32, raw_p: u32| {
            buf[off..off + 8].copy_from_slice(name);
            buf[off + 8..off + 12].copy_from_slice(&raw_sz.to_le_bytes());
            buf[off + 12..off + 16].copy_from_slice(&va.to_le_bytes());
            buf[off + 16..off + 20].copy_from_slice(&raw_sz.to_le_bytes());
            buf[off + 20..off + 24].copy_from_slice(&raw_p.to_le_bytes());
        };
        let sec_tbl = 0x80 + 24 + 0xF0;
        write_sec(&mut pe, sec_tbl, b".text\0\0\0", text_va as u32, text.len() as u32, text_ptr as u32);
        write_sec(&mut pe, sec_tbl + 40, b".rdata\0\0", rdata_va as u32, rdata.len() as u32, rdata_ptr as u32);
        pe[text_ptr..text_ptr + text.len()].copy_from_slice(&text);
        pe[rdata_ptr..rdata_ptr + rdata.len()].copy_from_slice(&rdata);
        pe
    }

    #[test]
    fn sha256_gate_resolves_shifted_pe_offsets_and_invalidates_on_broken_anchor() {
        let shifted = AbilityOffsets {
            avatar_client_owner_handle_off: 0x538,
            owner_hud_handle_off: 0xC0,
            vt_lotus_hud_redux_rva: 0x200_1200,
            vt_power_suit_ability_rva: 0x200_1400,
            intern_table_rva: 0x289_0000,
            hud_abilities_vec_off: 0xE0,
            hud_disp_timers_vec_off: 0x450,
            hud_lua_timers_vec_off: 0x460,
            hud_cpp_timers_vec_off: 0x480,
            hud_ready_vec_off: 0x4C0,
            hud_blocked_vec_off: 0x4D0,
            hud_energy_off: 0x510,
            ability_channeled_off: 0x640,
            ability_cooldown_off: 0x668,
            ability_active_off: 0x680,
        };
        let pe = build_synthetic_ability_pe(&shifted);

        // 1. Mismatched SHA-256 -> resolves all 14 shifted offsets from PE string anchors
        let res = resolve_ability_offsets_for_build(&pe, EXPECTED_ABILITY_EXE_SHA256, 0x289_0000);
        assert_eq!(res.source, AbilityOffsetSource::PeStringAnchorResolved);
        assert_eq!(res.offsets, shifted);
        assert!(res.offsets.is_verified());

        // 2. Matching SHA-256 -> uses DEFAULT_OFFSETS directly (zero scan)
        let exact_sha = res.sha256.clone();
        let res_static = resolve_ability_offsets_for_build(&pe, &exact_sha, 0x289_0000);
        assert_eq!(res_static.source, AbilityOffsetSource::StaticVerifiedSha256);
        assert_eq!(res_static.offsets.hud_energy_off, DEFAULT_OFFSETS.hud_energy_off);
        assert_eq!(res_static.offsets.intern_table_rva, 0x289_0000);

        // 3. Corrupted anchor string on a new build -> strictly invalidates to AbilityOffsets::default()
        let mut broken = pe.clone();
        let needle = b")   Active: ";
        let pos = broken.windows(needle.len()).position(|w| w == needle).unwrap();
        broken[pos..pos + needle.len()].copy_from_slice(b")   Broken: ");
        let res_bad = resolve_ability_offsets_for_build(&broken, EXPECTED_ABILITY_EXE_SHA256, 0x289_0000);
        assert_eq!(res_bad.source, AbilityOffsetSource::InvalidatedUnresolved);
        assert_eq!(res_bad.offsets, AbilityOffsets::default());
        assert!(!res_bad.offsets.is_verified());
    }

    #[test]
    #[ignore]
    fn resolves_all_14_offsets_from_real_warframe_exe() {
        let pe = std::fs::read(r"A:\SteamLibrary\steamapps\common\Warframe\Warframe.x64.exe")
            .expect("Warframe.x64.exe must exist locally");
        let resolved = resolve_ability_offsets_from_pe_bytes(&pe, STATIC_INTERN_TABLE_RVA)
            .expect("all 14 ability offsets should resolve from real Warframe.x64.exe");
        assert_eq!(resolved, DEFAULT_OFFSETS);
    }
}

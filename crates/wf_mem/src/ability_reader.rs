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
use std::sync::RwLock;
use wf_proto::{AbilitySlotTelemetry, AvatarForm};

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
    /// Module-relative vtable RVA of `LotusHudRedux` (`0x232AD58`).
    pub vt_lotus_hud_redux_rva: u64,
    /// Module-relative vtable RVA of `PowerSuitAbility` (`0x2392BA0`).
    pub vt_power_suit_ability_rva: u64,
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
    /// Returns `true` only when required `LotusHudRedux` + `PowerSuitAbility` offsets are populated.
    pub const fn is_verified(&self) -> bool {
        self.avatar_client_owner_handle_off != 0
            && self.owner_hud_handle_off != 0
            && self.vt_lotus_hud_redux_rva != 0
            && self.vt_power_suit_ability_rva != 0
            && self.hud_abilities_vec_off != 0
            && self.hud_ready_vec_off != 0
            && self.hud_blocked_vec_off != 0
            && self.ability_cooldown_off != 0
            && self.ability_active_off != 0
    }
}

/// Verified offsets for `Warframe.x64.exe` (image base `0x140000000`, `LotusHudRedux` + `PowerSuitAbility`).
pub const DEFAULT_OFFSETS: AbilityOffsets = AbilityOffsets {
    avatar_client_owner_handle_off: 0x520,
    owner_hud_handle_off: 0xB0,
    vt_lotus_hud_redux_rva: 0x232_AD58,
    vt_power_suit_ability_rva: 0x239_2BA0,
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
    let expected_vt = module_base.checked_add(offsets.vt_lotus_hud_redux_rva)?;
    let actual_vt = read_u64(mem, hud)?;
    (actual_vt == expected_vt).then_some(hud)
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
    let Some(expected_ab_vt) = module_base.checked_add(offsets.vt_power_suit_ability_rva) else {
        return fail;
    };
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
        if read_u64(mem, ability) != Some(expected_ab_vt) {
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
}

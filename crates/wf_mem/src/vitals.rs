//! Read-only decoders for Warframe player vitals (`TennoAvatar`, `DamageController`, `PowerSuit`)
//! and weapon ammo state (`LotusInventoryController`, `LotusWeapon`).
//!
//! Offsets and XOR/rotate formulas are verified in `docs/Warframe_anticheat_analysis.md` (§2–§4).
//! Strictly read-only via [`crate::geometry::Memory`]; zero Win32 calls, zero writes.
#![allow(dead_code)]

use crate::geometry::Memory;
use serde::{Deserialize, Serialize};

// Confirmed module-relative vtable RVAs (Warframe.x64.exe, image base 0x140000000).
const VT_TENNO_AVATAR: u64 = 0x22F_5230;
const VT_DAMAGE_CTRL: u64 = 0x23D_1880;
const VT_INVENTORY_CTRL: u64 = 0x233_1A78;
const VT_POWER_SUIT: u64 = 0x239_2E10;
const POWER_SUIT_DELEGATION_HANDLE_OFF: u64 = 0x3F18;

// Confirmed LotusWeapon Incarnon & weapon-state offsets (Warframe.x64.exe, image base 0x140000000).
const WEAPON_BEHAVIORS_PTR_OFF: u64 = 0x7D0; // ptr to 0x60-byte behavior records
const WEAPON_BEHAVIORS_LEN_OFF: u64 = 0x7D8; // u32 byte length of behavior array
const WEAPON_ACTIVE_BEHAVIOR_OFF: u64 = 0x8A8; // u64 active behavior index (0 = base, 1+ = Incarnon/alt)
const BEHAVIOR_DATA_USES_CHARGES_OFF: u64 = 0x14B; // u8 bool: behavior consumes weapon charges (0x140A2172D)
const WEAPON_STATE_OFF: u64 = 0xCEA; // u8: 0x07 = RELOAD, 0x11 = HOLSTERED, 0x12 = MODE_SWITCH
pub const WEAPON_STATE_RELOAD: u8 = 0x07;
pub const WEAPON_STATE_MODE_SWITCH: u8 = 0x12;
const WEAPON_INCARNON_ACTIVE_OFF: u64 = 0x1DC8; // u8 bool: IsIncarnonModeActive (Lua binding 0x141B17800)
const WEAPON_INCARNON_UNLOCKED_OFF: u64 = 0x1DCA; // u8 bool: Incarnon evolution/adapter unlocked
const WEAPON_CUR_CHARGES_OFF: u64 = 0x3218; // u64: current charges (WeaponChargesFull 0x1402D348A)
const WEAPON_MAX_CHARGES_OFF: u64 = 0x3220; // u64: mMaxCharges (serializer 0x1403C93CA)
const MAX_SANE_INCARNON_CHARGES: u64 = 100_000;

// Confirmed XOR shadow masks & decode keys.
const SHADOW_I32_MASK: u32 = 0x9C08_4A47;
const KEY_I32: u32 = 0xAC7E_8740;
const SHADOW_F32_MASK: u32 = 0x2C67_B217;
const KEY_F32: u32 = 0x8637_D1B6;
const SHADOW_U16_MASK: u16 = 0xE85E;
const KEY_U16: u16 = 0x810B;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerVitals {
    pub hp: Option<i32>,
    pub base_max_hp: Option<i32>,
    pub shield: Option<i32>,
    pub energy: Option<f32>,
    pub dead: Option<bool>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WeaponSlot {
    #[default]
    Primary,
    Secondary,
    Melee,
    Unknown(u8),
}

impl WeaponSlot {
    pub fn from_slot_index(slot: u8) -> Self {
        match slot {
            0 => Self::Melee,
            1 => Self::Primary,
            2 => Self::Secondary,
            other => Self::Unknown(other),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IncarnonState {
    pub unlocked: bool,
    pub active: bool,
    pub switching: bool,
    pub weapon_state: u8,
    pub charges: u64,
    pub max_charges: u64,
}

impl IncarnonState {
    /// True when the active weapon has Incarnon unlocked, is in base form, is not already
    /// transforming, and the charge gauge is 100% full (`charges >= max_charges > 0`).
    pub fn is_ready(&self) -> bool {
        self.unlocked
            && !self.active
            && !self.switching
            && self.max_charges > 0
            && self.charges >= self.max_charges
    }

    /// True while the weapon is in `MODE_SWITCH` (`0x12`) animation.
    /// Excludes normal reload (`0x07`) so an empty-mag auto-reload right as charge hits 100%
    /// never fools the controller into skipping Alt-Fire (`MMB`).
    pub fn is_transforming_anim(&self) -> bool {
        self.switching
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IncarnonRead {
    /// Avatar / InventoryController memory chain could not be validated.
    #[default]
    Unavailable,
    /// InventoryController validated, but no weapon is currently held in hand (`slot == 0x0E`).
    Holstered,
    /// Active held weapon read via `InventoryController::GetActiveWeapon` (`ic + 0x5CB`).
    Weapon(IncarnonState),
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct WeaponState {
    pub active_slot: WeaponSlot,
    pub clip_size: Option<u16>,
    pub ammo_in_clip: Option<u16>,
    pub reserve_ammo: Option<u16>,
}

/// Decodes an obfuscated `i32` stat (HP, base max HP, shield) after verifying its shadow XOR.
pub fn decode_enc_i32(raw: u32, shadow: u32, field_addr: u64) -> Option<i32> {
    if raw ^ shadow != SHADOW_I32_MASK {
        return None;
    }
    let bits = raw.rotate_left(19) ^ ((field_addr >> 3) as u32) ^ KEY_I32;
    Some(bits as i32)
}

/// Decodes an obfuscated `f32` stat (energy) after verifying its shadow XOR and finiteness.
pub fn decode_enc_f32(raw: u32, shadow: u32, field_addr: u64) -> Option<f32> {
    if raw ^ shadow != SHADOW_F32_MASK {
        return None;
    }
    let bits = raw.rotate_left(17) ^ ((field_addr >> 3) as u32) ^ KEY_F32;
    let val = f32::from_bits(bits);
    val.is_finite().then_some(val)
}

/// Decodes an obfuscated `u16` stat (reserve ammo, encrypted clip ammo) after verifying its shadow XOR.
pub fn decode_enc_u16(raw: u16, shadow: u16, field_addr: u64) -> Option<u16> {
    if raw ^ shadow != SHADOW_U16_MASK {
        return None;
    }
    Some(raw.rotate_left(1) ^ ((field_addr >> 3) as u16) ^ KEY_U16)
}

fn read_u8<M: Memory>(mem: &M, addr: u64) -> Option<u8> {
    let mut buf = [0u8; 1];
    mem.read(addr, &mut buf).then_some(buf[0])
}

fn read_u16<M: Memory>(mem: &M, addr: u64) -> Option<u16> {
    let mut buf = [0u8; 2];
    mem.read(addr, &mut buf).then(|| u16::from_le_bytes(buf))
}

fn read_u32<M: Memory>(mem: &M, addr: u64) -> Option<u32> {
    let mut buf = [0u8; 4];
    mem.read(addr, &mut buf).then(|| u32::from_le_bytes(buf))
}

fn read_u64<M: Memory>(mem: &M, addr: u64) -> Option<u64> {
    let mut buf = [0u8; 8];
    mem.read(addr, &mut buf).then(|| u64::from_le_bytes(buf))
}

/// Double-dereferences an engine handle `**(obj + off)`.
fn deref_handle<M: Memory>(mem: &M, handle_slot_addr: u64) -> Option<u64> {
    let h = read_u64(mem, handle_slot_addr)?;
    if h == 0 {
        return None;
    }
    let ptr = read_u64(mem, h)?;
    (ptr != 0).then_some(ptr)
}

fn read_enc_i32<M: Memory>(mem: &M, field_addr: u64) -> Option<i32> {
    let shadow = read_u32(mem, field_addr.checked_sub(4)?)?;
    let raw = read_u32(mem, field_addr)?;
    decode_enc_i32(raw, shadow, field_addr)
}

fn read_enc_f32<M: Memory>(mem: &M, field_addr: u64) -> Option<f32> {
    let shadow = read_u32(mem, field_addr.checked_sub(4)?)?;
    let raw = read_u32(mem, field_addr)?;
    decode_enc_f32(raw, shadow, field_addr)
}

fn read_enc_u16<M: Memory>(mem: &M, field_addr: u64) -> Option<u16> {
    let shadow = read_u16(mem, field_addr.checked_sub(2)?)?;
    let raw = read_u16(mem, field_addr)?;
    decode_enc_u16(raw, shadow, field_addr)
}

/// Reads confirmed player vitals and weapon state via read-only memory chains.
///
/// Experimental chains (`TennoAvatar+0x518` dead flag, `ic+0x5CB` channel slot,
/// `weapon+0x630/+0x662` `ammo_in_clip`) are only populated when `enable_experimental == true`.
pub fn read_vitals_and_weapon<M: Memory>(
    mem: &M,
    module_base: u64,
    avatar: u64,
    weapon_slot_hint: Option<u8>,
    enable_experimental: bool,
) -> (PlayerVitals, WeaponState) {
    let mut vitals = PlayerVitals::default();
    let mut weapon_state = WeaponState::default();

    if avatar == 0 || read_u64(mem, avatar) != Some(module_base.wrapping_add(VT_TENNO_AVATAR)) {
        return (vitals, weapon_state);
    }

    // Confirmed TennoAvatar fields.
    vitals.hp = read_enc_i32(mem, avatar.wrapping_add(0x50C));
    vitals.base_max_hp = read_enc_i32(mem, avatar.wrapping_add(0x4D4));
    if enable_experimental {
        vitals.dead = read_u8(mem, avatar.wrapping_add(0x518)).map(|b| b != 0);
    }

    // Confirmed DamageController -> shield.
    if let Some(dc) = deref_handle(mem, avatar.wrapping_add(0x8D0)) {
        if read_u64(mem, dc) == Some(module_base.wrapping_add(VT_DAMAGE_CTRL))
            && read_u64(mem, dc.wrapping_add(0x28)) == Some(avatar)
        {
            vitals.shield = read_enc_i32(mem, dc.wrapping_add(0x1E54));
        }
    }

    // Confirmed InventoryController -> PowerSuit (energy) & LotusWeapon (ammo).
    let Some(ic) = deref_handle(mem, avatar.wrapping_add(0x8E8)) else {
        return (vitals, weapon_state);
    };
    if read_u64(mem, ic) != Some(module_base.wrapping_add(VT_INVENTORY_CTRL)) {
        return (vitals, weapon_state);
    }

    vitals.energy = read_suit_energy(mem, module_base, avatar, ic, false);

    // Active weapon slot resolution: explicit hint > experimental channel byte > Primary (slot 1).
    let slot_idx: Option<u8> = if let Some(hint) = weapon_slot_hint.filter(|&s| s < 15) {
        Some(hint)
    } else if enable_experimental {
        read_u8(mem, ic.wrapping_add(0x5CB)).filter(|&s| s < 15 && s != 0x0E)
    } else {
        Some(1)
    };

    let Some(slot) = slot_idx else {
        return (vitals, weapon_state);
    };
    weapon_state.active_slot = WeaponSlot::from_slot_index(slot);

    let Some(weapon) = deref_handle(mem, ic.wrapping_add(0x8E8 + (slot as u64) * 8)) else {
        return (vitals, weapon_state);
    };
    if read_u64(mem, weapon).is_none_or(|vt| vt == 0) {
        return (vitals, weapon_state);
    }

    weapon_state.clip_size = read_u16(mem, weapon.wrapping_add(0x610));

    if enable_experimental {
        weapon_state.ammo_in_clip = read_enc_u16(mem, weapon.wrapping_add(0x662))
            .or_else(|| read_u16(mem, weapon.wrapping_add(0x630)));
    }

    // Confirmed reserve ammo pool chain; skip if delegation flag ic+0x1A4B != 0.
    if read_u8(mem, ic.wrapping_add(0x1A4B)) == Some(0) {
        weapon_state.reserve_ammo = read_reserve_ammo(mem, ic, weapon);
    }

    (vitals, weapon_state)
}

fn read_suit_energy<M: Memory>(
    mem: &M,
    module_base: u64,
    avatar: u64,
    ic: u64,
    allow_delegated_suit: bool,
) -> Option<f32> {
    let suit = deref_handle(mem, ic.wrapping_add(0xD00))?;
    let suit_vt = read_u64(mem, suit)?;
    if suit_vt == 0 {
        return None;
    }
    let vt_ok = allow_delegated_suit || suit_vt == module_base.wrapping_add(VT_POWER_SUIT);
    let owner_ok = deref_handle(mem, suit.wrapping_add(0xF8)) == Some(avatar);
    let deleg_flag = read_u8(mem, suit.wrapping_add(0x3F10));
    // Boundary: skip when delegation flag suit+0x3F10 != 0 unless caller explicitly allows delegated forms.
    let delegation_ok = allow_delegated_suit || deleg_flag == Some(0);
    if !(vt_ok && owner_ok && delegation_ok) {
        return None;
    }
    if allow_delegated_suit && deleg_flag.is_some_and(|b| b != 0) {
        if let Some(deleg_suit) =
            deref_handle(mem, suit.wrapping_add(POWER_SUIT_DELEGATION_HANDLE_OFF))
        {
            if read_u64(mem, deleg_suit).is_some_and(|vt| vt != 0) {
                return read_enc_f32(mem, deleg_suit.wrapping_add(0x39F8)).filter(|&e| e >= 0.0);
            }
        }
    }
    read_enc_f32(mem, suit.wrapping_add(0x39F8)).filter(|&e| e >= 0.0)
}

/// Reads active form energy from `avatar -> InventoryController (+0x8E8) -> PowerSuit (+0xD00) -> +0x39F8`.
///
/// When `allow_delegated_suit` is `false`, enforces strict `TennoAvatar`, `InventoryController`,
/// `PowerSuit` vtables and `suit+0x3F10 == 0` (matching [`read_vitals_and_weapon`]).
/// When `allow_delegated_suit` is `true` (Archwing, Necramech, Operator), allows delegated suits
/// and non-`TennoAvatar` vtables while still validating non-null vtables, suit owner back-pointer
/// (`suit+0xF8 == avatar`), shadow XOR (`SHADOW_F32_MASK`), finiteness, and non-negativity.
pub fn read_active_form_energy<M: Memory>(
    mem: &M,
    module_base: u64,
    avatar: u64,
    allow_delegated_suit: bool,
) -> Option<f32> {
    if avatar == 0 {
        return None;
    }
    let avatar_vt = read_u64(mem, avatar)?;
    if avatar_vt == 0
        || (!allow_delegated_suit && avatar_vt != module_base.wrapping_add(VT_TENNO_AVATAR))
    {
        return None;
    }
    let ic = deref_handle(mem, avatar.wrapping_add(0x8E8))?;
    let ic_vt = read_u64(mem, ic)?;
    if ic_vt == 0
        || (!allow_delegated_suit && ic_vt != module_base.wrapping_add(VT_INVENTORY_CTRL))
    {
        return None;
    }
    read_suit_energy(mem, module_base, avatar, ic, allow_delegated_suit)
}

/// Reads Incarnon charge, active-form, and mode-switch animation state directly from the active
/// `LotusWeapon` held in channel 0 (`InventoryController + 0x5CB` -> `**(ic + 0x8E8 + slot * 8)`).
pub fn read_active_incarnon<M: Memory>(mem: &M, module_base: u64, avatar: u64) -> IncarnonRead {
    if avatar == 0 || read_u64(mem, avatar) != Some(module_base.wrapping_add(VT_TENNO_AVATAR)) {
        return IncarnonRead::Unavailable;
    }
    let Some(ic) = deref_handle(mem, avatar.wrapping_add(0x8E8)) else {
        return IncarnonRead::Unavailable;
    };
    if read_u64(mem, ic) != Some(module_base.wrapping_add(VT_INVENTORY_CTRL)) {
        return IncarnonRead::Unavailable;
    }
    let Some(slot) = read_u8(mem, ic.wrapping_add(0x5CB)) else {
        return IncarnonRead::Unavailable;
    };
    if slot == 0x0E {
        return IncarnonRead::Holstered;
    }
    if slot >= 15 {
        return IncarnonRead::Unavailable;
    }
    let Some(weapon) = deref_handle(mem, ic.wrapping_add(0x8E8 + (slot as u64) * 8)) else {
        return IncarnonRead::Holstered;
    };
    let Some(vt) = read_u64(mem, weapon) else {
        return IncarnonRead::Unavailable;
    };
    if vt == 0 || vt == module_base.wrapping_add(VT_POWER_SUIT) {
        return IncarnonRead::Holstered;
    }
    let (Some(unlocked), Some(raw_active), Some(weapon_state), Some(charges), Some(max_charges)) = (
        read_u8(mem, weapon.wrapping_add(WEAPON_INCARNON_UNLOCKED_OFF)),
        read_u8(mem, weapon.wrapping_add(WEAPON_INCARNON_ACTIVE_OFF)),
        read_u8(mem, weapon.wrapping_add(WEAPON_STATE_OFF)),
        read_u64(mem, weapon.wrapping_add(WEAPON_CUR_CHARGES_OFF)),
        read_u64(mem, weapon.wrapping_add(WEAPON_MAX_CHARGES_OFF)),
    ) else {
        return IncarnonRead::Unavailable;
    };
    if unlocked > 1 || raw_active > 1 || max_charges > MAX_SANE_INCARNON_CHARGES {
        return IncarnonRead::Weapon(IncarnonState::default());
    }
    // Scripted Incarnon weapons (e.g. Torid `InfVomitGunWep`) leave `+0x1DC8 == 0` while active
    // and switch `+0x8A8` to the charge-consuming Incarnon behavior (`beh_data + 0x14B == 1`).
    let active = raw_active != 0 || (unlocked != 0 && active_behavior_uses_charges(mem, weapon));
    IncarnonRead::Weapon(IncarnonState {
        unlocked: unlocked != 0,
        active,
        switching: weapon_state == WEAPON_STATE_MODE_SWITCH,
        weapon_state,
        charges,
        max_charges,
    })
}

fn active_behavior_uses_charges<M: Memory>(mem: &M, weapon: u64) -> bool {
    let Some(beh_idx) = read_u64(mem, weapon.wrapping_add(WEAPON_ACTIVE_BEHAVIOR_OFF)) else {
        return false;
    };
    if beh_idx == 0 {
        return false;
    }
    let (Some(records), Some(records_bytes)) = (
        read_u64(mem, weapon.wrapping_add(WEAPON_BEHAVIORS_PTR_OFF)),
        read_u32(mem, weapon.wrapping_add(WEAPON_BEHAVIORS_LEN_OFF)),
    ) else {
        return false;
    };
    let Some(entry_off) = beh_idx.checked_mul(0x60) else {
        return false;
    };
    if records == 0 || entry_off.saturating_add(0x20) > records_bytes as u64 {
        return false;
    }
    let Some(beh_data) = read_u64(mem, records.wrapping_add(entry_off + 0x18)) else {
        return false;
    };
    beh_data != 0 && read_u8(mem, beh_data.wrapping_add(BEHAVIOR_DATA_USES_CHARGES_OFF)) == Some(1)
}

fn read_reserve_ammo<M: Memory>(mem: &M, ic: u64, weapon: u64) -> Option<u16> {
    let records = read_u64(mem, weapon.wrapping_add(0x7D0))?;
    let records_bytes = read_u32(mem, weapon.wrapping_add(0x7D8))?;
    if records == 0 || records_bytes < 0x60 {
        return None;
    }
    let mode = read_u64(mem, records.wrapping_add(0x18))?;
    if mode == 0 {
        return None;
    }
    let ammo_type = read_u64(mem, mode.wrapping_add(0x38))?;
    if ammo_type == 0 {
        return None;
    }
    let types = read_u64(mem, ic.wrapping_add(0xC40))?;
    let count = (read_u32(mem, ic.wrapping_add(0xC48))? / 0x20).min(256) as u64;
    let pool = read_u64(mem, ic.wrapping_add(0xC50))?;
    if types == 0 || pool == 0 {
        return None;
    }
    for i in 0..count {
        if read_u64(mem, types.wrapping_add(i * 0x20)) == Some(ammo_type) {
            let field = pool.wrapping_add(i * 0x10 + 0x0A);
            return read_enc_u16(mem, field);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct FakeMem {
        bytes: HashMap<u64, u8>,
    }

    impl FakeMem {
        fn new() -> Self {
            Self { bytes: HashMap::new() }
        }
        fn write_bytes(&mut self, addr: u64, data: &[u8]) {
            for (i, &b) in data.iter().enumerate() {
                self.bytes.insert(addr + i as u64, b);
            }
        }
        fn write_u8(&mut self, addr: u64, v: u8) {
            self.write_bytes(addr, &[v]);
        }
        fn write_u16(&mut self, addr: u64, v: u16) {
            self.write_bytes(addr, &v.to_le_bytes());
        }
        fn write_u32(&mut self, addr: u64, v: u32) {
            self.write_bytes(addr, &v.to_le_bytes());
        }
        fn write_u64(&mut self, addr: u64, v: u64) {
            self.write_bytes(addr, &v.to_le_bytes());
        }
        fn write_enc_i32(&mut self, field_addr: u64, val: i32) {
            let raw = ((val as u32) ^ ((field_addr >> 3) as u32) ^ KEY_I32).rotate_right(19);
            let shadow = raw ^ SHADOW_I32_MASK;
            self.write_u32(field_addr - 4, shadow);
            self.write_u32(field_addr, raw);
        }
        fn write_enc_f32(&mut self, field_addr: u64, val: f32) {
            let raw = (val.to_bits() ^ ((field_addr >> 3) as u32) ^ KEY_F32).rotate_right(17);
            let shadow = raw ^ SHADOW_F32_MASK;
            self.write_u32(field_addr - 4, shadow);
            self.write_u32(field_addr, raw);
        }
        fn write_enc_u16(&mut self, field_addr: u64, val: u16) {
            let raw = (val ^ ((field_addr >> 3) as u16) ^ KEY_U16).rotate_right(1);
            let shadow = raw ^ SHADOW_U16_MASK;
            self.write_u16(field_addr - 2, shadow);
            self.write_u16(field_addr, raw);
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

    #[test]
    fn decode_enc_u16_matches_live_paris_probe() {
        let field = 0x282F_0B96_45A_u64;
        assert_eq!(decode_enc_u16(0x56E4, 0xBEBA, field), Some(72));
        assert_eq!(decode_enc_u16(0xD6E3, 0x3EBD, field), Some(71));
        assert_eq!(decode_enc_u16(0x56E4, 0xBEBB, field), None, "shadow mismatch must reject");
    }

    #[test]
    fn decode_enc_i32_and_f32_roundtrip_and_reject_bad_shadow() {
        // Use a realistic 64-bit heap address > 4 GiB to exercise full-address >> 3 shift.
        let hp_addr = 0x0000_0282_4DB3_21AC_u64;
        let raw_hp = ((64u32) ^ ((hp_addr >> 3) as u32) ^ KEY_I32).rotate_right(19);
        assert_eq!(decode_enc_i32(raw_hp, raw_hp ^ SHADOW_I32_MASK, hp_addr), Some(64));
        assert_eq!(decode_enc_i32(raw_hp, raw_hp ^ SHADOW_I32_MASK ^ 1, hp_addr), None);

        let energy_addr = 0x0000_0282_4DB1_1988_u64;
        let raw_e = (85.0_f32.to_bits() ^ ((energy_addr >> 3) as u32) ^ KEY_F32).rotate_right(17);
        assert_eq!(decode_enc_f32(raw_e, raw_e ^ SHADOW_F32_MASK, energy_addr), Some(85.0));
        assert_eq!(decode_enc_f32(raw_e, raw_e ^ SHADOW_F32_MASK ^ 2, energy_addr), None);

        // NaN must be rejected even with a valid shadow.
        let raw_nan = (f32::NAN.to_bits() ^ ((energy_addr >> 3) as u32) ^ KEY_F32).rotate_right(17);
        assert_eq!(decode_enc_f32(raw_nan, raw_nan ^ SHADOW_F32_MASK, energy_addr), None);
    }

    fn build_full_fixture() -> (FakeMem, u64, u64) {
        let mut mem = FakeMem::new();
        let base = 0x0000_7FF7_8EF3_0000_u64;
        let avatar = 0x0000_0282_4DB3_1CA0_u64;
        let dc_h = 0x0000_0282_4000_0010_u64;
        let dc = 0x0000_0282_4DB9_D610_u64;
        let ic_h = 0x0000_0282_4000_0020_u64;
        let ic = 0x0000_0282_4DBA_08A0_u64;
        let suit_h = 0x0000_0282_4000_0030_u64;
        let suit = 0x0000_0282_4DB0_DF90_u64;
        let owner_h = 0x0000_0282_4000_0040_u64;
        let weap_h = 0x0000_0282_4000_0050_u64;
        let weap = 0x0000_0282_FFF7_39D0_u64;
        let records = 0x0000_0282_5000_0100_u64;
        let mode = 0x0000_0282_5000_0200_u64;
        let ammo_type = 0x0000_0282_5000_0300_u64;
        let types = 0x0000_0282_5000_0400_u64;
        let pool = 0x0000_0282_F0B9_6440_u64; // index 1 -> pool + 0x10 + 0x0A = 0x282F0B9645A

        // Avatar
        mem.write_u64(avatar, base + VT_TENNO_AVATAR);
        mem.write_enc_i32(avatar + 0x50C, 64);
        mem.write_enc_i32(avatar + 0x4D4, 270);
        mem.write_u8(avatar + 0x518, 0);
        mem.write_u64(avatar + 0x8D0, dc_h);
        mem.write_u64(dc_h, dc);
        mem.write_u64(avatar + 0x8E8, ic_h);
        mem.write_u64(ic_h, ic);

        // DamageController
        mem.write_u64(dc, base + VT_DAMAGE_CTRL);
        mem.write_u64(dc + 0x28, avatar);
        mem.write_enc_i32(dc + 0x1E54, 300);

        // InventoryController
        mem.write_u64(ic, base + VT_INVENTORY_CTRL);
        mem.write_u64(ic + 0xD00, suit_h);
        mem.write_u64(suit_h, suit);
        mem.write_u8(ic + 0x5CB, 1); // channel 0 -> slot 1 (Primary)
        mem.write_u8(ic + 0x1A4B, 0); // no delegation
        mem.write_u64(ic + 0x8E8 + 8, weap_h); // slot 1 mirror
        mem.write_u64(weap_h, weap);
        mem.write_u64(ic + 0xC40, types);
        mem.write_u32(ic + 0xC48, 0x40); // 2 entries
        mem.write_u64(ic + 0xC50, pool);
        mem.write_u64(types + 0x20, ammo_type); // i = 1
        // Live probe bytes for reserve = 71 at 0x282F0B9645A
        let field = pool + 0x10 + 0x0A;
        mem.write_u16(field - 2, 0x3EBD);
        mem.write_u16(field, 0xD6E3);

        // PowerSuit
        mem.write_u64(suit, base + VT_POWER_SUIT);
        mem.write_u64(suit + 0xF8, owner_h);
        mem.write_u64(owner_h, avatar);
        mem.write_u8(suit + 0x3F10, 0);
        mem.write_enc_f32(suit + 0x39F8, 85.0);

        // Weapon
        mem.write_u64(weap, base + 0x22F_E958);
        mem.write_u16(weap + 0x610, 30);
        mem.write_enc_u16(weap + 0x662, 18);
        mem.write_u64(weap + 0x7D0, records);
        mem.write_u32(weap + 0x7D8, 0x60);
        mem.write_u64(records + 0x18, mode);
        mem.write_u64(mode + 0x38, ammo_type);

        (mem, base, avatar)
    }

    #[test]
    fn read_vitals_and_weapon_confirmed_vs_experimental() {
        let (mem, base, avatar) = build_full_fixture();

        let (v_safe, w_safe) = read_vitals_and_weapon(&mem, base, avatar, Some(1), false);
        assert_eq!(v_safe.hp, Some(64));
        assert_eq!(v_safe.base_max_hp, Some(270));
        assert_eq!(v_safe.shield, Some(300));
        assert_eq!(v_safe.energy, Some(85.0));
        assert_eq!(v_safe.dead, None, "experimental dead flag must be None when disabled");
        assert_eq!(w_safe.active_slot, WeaponSlot::Primary);
        assert_eq!(w_safe.clip_size, Some(30));
        assert_eq!(w_safe.ammo_in_clip, None, "experimental ammo_in_clip must be None when disabled");
        assert_eq!(w_safe.reserve_ammo, Some(71));

        let (v_exp, w_exp) = read_vitals_and_weapon(&mem, base, avatar, None, true);
        assert_eq!(v_exp.dead, Some(false));
        assert_eq!(w_exp.active_slot, WeaponSlot::Primary);
        assert_eq!(w_exp.ammo_in_clip, Some(18));
        assert_eq!(w_exp.reserve_ammo, Some(71));
    }

    #[test]
    fn delegation_flags_and_wrong_vtable_skip_fields_safely() {
        let (mut mem, base, avatar) = build_full_fixture();
        // Set delegation flags on suit (+0x3F10) and ic (+0x1A4B).
        mem.write_u8(0x0000_0282_4DB0_DF90 + 0x3F10, 1);
        mem.write_u8(0x0000_0282_4DBA_08A0 + 0x1A4B, 1);
        let (v, w) = read_vitals_and_weapon(&mem, base, avatar, Some(1), false);
        assert_eq!(v.energy, None, "delegated suit must skip energy");
        assert_eq!(w.reserve_ammo, None, "delegated ic must skip reserve ammo");
        assert_eq!(v.hp, Some(64));

        // Corrupt avatar vtable -> everything defaults to None.
        mem.write_u64(avatar, base + 0xDEAD);
        let (v2, w2) = read_vitals_and_weapon(&mem, base, avatar, Some(1), true);
        assert_eq!(v2, PlayerVitals::default());
        assert_eq!(w2, WeaponState::default());
    }

    #[test]
    fn read_active_form_energy_supports_delegated_suits_and_validates_shadow() {
        let (mut mem, base, avatar) = build_full_fixture();
        let suit = 0x0000_0282_4DB0_DF90_u64;

        // Strict Warframe path works on standard TennoAvatar.
        assert_eq!(read_active_form_energy(&mem, base, avatar, false), Some(85.0));

        // Delegated Archwing/Necramech flag (suit+0x3F10 == 1) and non-TennoAvatar / subclass suit vtables.
        mem.write_u8(suit + 0x3F10, 1);
        mem.write_u64(avatar, base + 0x22F_9990); // e.g. LotusMechAvatar vtable
        mem.write_u64(suit, base + 0x239_9990); // e.g. MechPowerSuit / FlightJetPack vtable
        mem.write_enc_f32(suit + 0x39F8, 142.5);

        assert_eq!(
            read_active_form_energy(&mem, base, avatar, false),
            None,
            "strict mode must reject delegated non-TennoAvatar suit"
        );
        assert_eq!(
            read_active_form_energy(&mem, base, avatar, true),
            Some(142.5),
            "delegated mode must decode energy for Archwing/Necramech"
        );

        // Corrupt shadow XOR must still fail closed in delegated mode.
        let energy_field = suit + 0x39F8;
        let orig_shadow = read_u32(&mem, energy_field - 4).unwrap();
        mem.write_u32(energy_field - 4, orig_shadow ^ 1);
        assert_eq!(read_active_form_energy(&mem, base, avatar, true), None);

        // NaN and negative energy must fail closed even with a valid shadow.
        mem.write_enc_f32(energy_field, f32::NAN);
        assert_eq!(read_active_form_energy(&mem, base, avatar, true), None);
        mem.write_enc_f32(energy_field, -5.0);
        assert_eq!(read_active_form_energy(&mem, base, avatar, true), None);

        // Restore valid energy, then break owner back-pointer -> must reject.
        mem.write_enc_f32(energy_field, 100.0);
        assert_eq!(read_active_form_energy(&mem, base, avatar, true), Some(100.0));
        mem.write_u64(0x0000_0282_4000_0040_u64, avatar + 0x100);
        assert_eq!(read_active_form_energy(&mem, base, avatar, true), None);
    }

    #[test]
    fn read_active_form_energy_follows_delegation_handle_when_delegated() {
        let (mut mem, base, avatar) = build_full_fixture();
        let suit = 0x0000_0282_4DB0_DF90_u64;
        let deleg_h = 0x0000_0282_4000_0090_u64;
        let deleg_suit = 0x0000_0282_6000_1000_u64;

        // Direct suit holds stale energy 10.0 with delegation flag == 1 and **(suit + 0x3F18) -> deleg_suit (140.0).
        mem.write_u8(suit + 0x3F10, 1);
        mem.write_enc_f32(suit + 0x39F8, 10.0);
        mem.write_u64(suit + POWER_SUIT_DELEGATION_HANDLE_OFF, deleg_h);
        mem.write_u64(deleg_h, deleg_suit);
        mem.write_u64(deleg_suit, base + 0x239_8880);
        mem.write_enc_f32(deleg_suit + 0x39F8, 140.0);

        assert_eq!(
            read_active_form_energy(&mem, base, avatar, true),
            Some(140.0),
            "delegated mode must read energy from **(suit + 0x3F18)"
        );
        // Strict read_vitals_and_weapon path remains unchanged (returns None when suit+0x3F10 != 0).
        let (v_strict, _) = read_vitals_and_weapon(&mem, base, avatar, Some(1), false);
        assert_eq!(v_strict.energy, None);

        // Zero vtable on delegated suit falls back to direct suit energy.
        mem.write_u64(deleg_suit, 0);
        assert_eq!(read_active_form_energy(&mem, base, avatar, true), Some(10.0));
    }

    #[test]
    fn read_active_incarnon_decodes_ready_switching_active_and_holstered() {
        let (mut mem, base, avatar) = build_full_fixture();
        let ic = 0x0000_0282_4DBA_08A0_u64;
        let weap = 0x0000_0282_FFF7_39D0_u64;

        // Populate Incarnon fields on active weapon (slot 1 in fixture): unlocked, partial 135/270.
        mem.write_u8(weap + WEAPON_INCARNON_UNLOCKED_OFF, 1);
        mem.write_u8(weap + WEAPON_INCARNON_ACTIVE_OFF, 0);
        mem.write_u8(weap + WEAPON_STATE_OFF, 0);
        mem.write_u64(weap + WEAPON_CUR_CHARGES_OFF, 135);
        mem.write_u64(weap + WEAPON_MAX_CHARGES_OFF, 270);
        let r_partial = read_active_incarnon(&mem, base, avatar);
        assert_eq!(
            r_partial,
            IncarnonRead::Weapon(IncarnonState {
                unlocked: true,
                active: false,
                switching: false,
                weapon_state: 0,
                charges: 135,
                max_charges: 270,
            })
        );
        if let IncarnonRead::Weapon(s) = r_partial {
            assert!(!s.is_ready());
        }

        // Full charge (270/270) -> ready!
        mem.write_u64(weap + WEAPON_CUR_CHARGES_OFF, 270);
        let IncarnonRead::Weapon(s_ready) = read_active_incarnon(&mem, base, avatar) else {
            panic!("expected weapon");
        };
        assert!(s_ready.is_ready());

        // Mid-transform (`weapon + 0xCEA == 0x12` MODE_SWITCH) -> switching, not ready.
        mem.write_u8(weap + WEAPON_STATE_OFF, WEAPON_STATE_MODE_SWITCH);
        let IncarnonRead::Weapon(s_sw) = read_active_incarnon(&mem, base, avatar) else {
            panic!("expected weapon");
        };
        assert!(s_sw.switching && s_sw.is_transforming_anim() && !s_sw.is_ready());

        // Normal reload (`weapon + 0xCEA == 0x07`) is NOT a transform animation and stays ready.
        mem.write_u8(weap + WEAPON_STATE_OFF, WEAPON_STATE_RELOAD);
        let IncarnonRead::Weapon(s_rel) = read_active_incarnon(&mem, base, avatar) else {
            panic!("expected weapon");
        };
        assert!(!s_rel.switching && !s_rel.is_transforming_anim() && s_rel.is_ready());

        // Scripted Incarnon active form (Torid: `+0x1DC8 == 0`, `+0x8A8 == 1`, `beh[1]+0x14B == 1`).
        let records = 0x0000_0282_5000_0100_u64;
        let beh1 = 0x0000_0282_5000_0500_u64;
        mem.write_u8(weap + WEAPON_STATE_OFF, 0);
        mem.write_u32(weap + WEAPON_BEHAVIORS_LEN_OFF, 0xC0); // 2 behaviors
        mem.write_u64(records + 0x60 + 0x18, beh1);
        mem.write_u8(beh1 + BEHAVIOR_DATA_USES_CHARGES_OFF, 1);
        mem.write_u64(weap + WEAPON_ACTIVE_BEHAVIOR_OFF, 1);
        let IncarnonRead::Weapon(s_scripted_act) = read_active_incarnon(&mem, base, avatar) else {
            panic!("expected weapon");
        };
        assert!(s_scripted_act.active && !s_scripted_act.is_ready());
        mem.write_u64(weap + WEAPON_ACTIVE_BEHAVIOR_OFF, 0);

        // Non-scripted active Incarnon form (`weapon + 0x1DC8 == 1`, idle state) -> active, not ready.
        mem.write_u8(weap + WEAPON_STATE_OFF, 0);
        mem.write_u8(weap + WEAPON_INCARNON_ACTIVE_OFF, 1);
        let IncarnonRead::Weapon(s_act) = read_active_incarnon(&mem, base, avatar) else {
            panic!("expected weapon");
        };
        assert!(s_act.active && !s_act.switching && !s_act.is_ready());

        // Holstered (`ic + 0x5CB == 0x0E`) -> Holstered.
        mem.write_u8(ic + 0x5CB, 0x0E);
        assert_eq!(read_active_incarnon(&mem, base, avatar), IncarnonRead::Holstered);

        // Corrupt avatar vtable -> Unavailable.
        mem.write_u64(avatar, base + 0xDEAD);
        assert_eq!(read_active_incarnon(&mem, base, avatar), IncarnonRead::Unavailable);
    }
}

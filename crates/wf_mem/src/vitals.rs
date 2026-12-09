//! Read-only decoders for Warframe player vitals (`TennoAvatar`, `DamageController`, `PowerSuit`)
//! and weapon ammo/Incarnon state (`LotusInventoryController`, `LotusWeapon`).
//!
//! Strictly read-only via [`crate::geometry::Memory`]; zero Win32 calls, zero writes.
//! Follows the 3-tier patch-resilience model:
//! 1. Strict SHA-256 gate: `DEFAULT_VITALS_OFFSETS` is trusted only when `Warframe.x64.exe`
//!    matches [`EXPECTED_VITALS_EXE_SHA256`]; otherwise offsets are resolved from PE `.rdata`/`.text`
//!    or invalidated to [`VitalsOffsets::default`] (`is_verified() == false` -> fail-closed).
//! 2. Zero fragile vtable RVAs: all engine classes (`TennoAvatar`, `DamageController`,
//!    `LotusInventoryController`, `PowerSuit`) are validated via `TypeInfo` (`obj + 0x08 -> internTable`).
//! 3. Auto-resolved `.text`/`.rdata` patterns with strict fail-closed invalidation on any miss.
#![allow(dead_code)]

use crate::geometry::Memory;
use crate::reader::scan_pattern;
use crate::type_info::{
    collect_rip_lea_xrefs, find_pe_section_slice, find_unique_cstr_rva, i32_le,
    resolve_class_typeinfo_from_registration, u32_le, verify_type_exact, verify_type_inherits,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// SHA-256 of the verified `Warframe.x64.exe` build matching [`DEFAULT_VITALS_OFFSETS`].
pub const EXPECTED_VITALS_EXE_SHA256: &str =
    "dae100202115919c89440c9ef320f691113ee8dcaf01205cbd180072c35aabdb";

/// Static `internTable` RVA matching [`EXPECTED_VITALS_EXE_SHA256`].
const STATIC_INTERN_TABLE_RVA: u64 = 0x288_E610;

pub const WEAPON_STATE_RELOAD: u8 = 0x07;
pub const WEAPON_STATE_MODE_SWITCH: u8 = 0x12;
const MAX_SANE_INCARNON_CHARGES: u64 = 100_000;

// Confirmed XOR shadow masks & default decode keys.
const SHADOW_I32_MASK: u32 = 0x9C08_4A47;
const KEY_I32: u32 = 0xAC7E_8740;
const SHADOW_F32_MASK: u32 = 0x2C67_B217;
const KEY_F32: u32 = 0x8637_D1B6;
const SHADOW_U16_MASK: u16 = 0xE85E;
const KEY_U16: u16 = 0x810B;

/// Verified memory layout offsets for `TennoAvatar`, `DamageController`, `LotusInventoryController`,
/// `PowerSuit`, and `LotusWeapon`. Zero vtable RVAs: class identity is verified via `TypeInfo`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VitalsOffsets {
    pub intern_table_rva: u64,
    pub avatar_hp_off: u64,
    pub avatar_base_max_hp_off: u64,
    pub avatar_dead_off: u64,
    pub avatar_faction_off: u64,
    pub avatar_damage_ctrl_handle_off: u64,
    pub avatar_inventory_ctrl_handle_off: u64,
    pub dc_owner_off: u64,
    pub dc_shield_off: u64,
    pub ic_channel_slot_off: u64,
    pub ic_weapons_array_off: u64,
    pub ic_ammo_types_off: u64,
    pub ic_power_suit_handle_off: u64,
    pub ic_delegation_flag_off: u64,
    pub suit_owner_handle_off: u64,
    pub suit_energy_off: u64,
    pub suit_delegation_flag_off: u64,
    pub suit_delegation_handle_off: u64,
    pub weapon_clip_size_off: u64,
    pub weapon_ammo_in_clip_plain_off: u64,
    pub weapon_ammo_in_clip_enc_off: u64,
    pub weapon_behaviors_off: u64,
    pub weapon_active_behavior_off: u64,
    pub behavior_uses_charges_off: u64,
    pub weapon_state_off: u64,
    pub weapon_incarnon_active_off: u64,
    pub weapon_incarnon_unlocked_off: u64,
    pub weapon_cur_charges_off: u64,
    pub weapon_max_charges_off: u64,
    pub key_i32: u32,
    pub key_f32: u32,
    pub key_u16: u16,
}

impl VitalsOffsets {
    /// Returns `true` only when `intern_table_rva` and every required struct field offset & key are populated.
    pub const fn is_verified(&self) -> bool {
        self.intern_table_rva != 0
            && self.avatar_hp_off != 0
            && self.avatar_base_max_hp_off != 0
            && self.avatar_dead_off != 0
            && self.avatar_faction_off != 0
            && self.avatar_damage_ctrl_handle_off != 0
            && self.avatar_inventory_ctrl_handle_off != 0
            && self.dc_owner_off != 0
            && self.dc_shield_off != 0
            && self.ic_channel_slot_off != 0
            && self.ic_weapons_array_off != 0
            && self.ic_ammo_types_off != 0
            && self.ic_power_suit_handle_off != 0
            && self.ic_delegation_flag_off != 0
            && self.suit_owner_handle_off != 0
            && self.suit_energy_off != 0
            && self.suit_delegation_flag_off != 0
            && self.suit_delegation_handle_off != 0
            && self.weapon_clip_size_off != 0
            && self.weapon_ammo_in_clip_plain_off != 0
            && self.weapon_ammo_in_clip_enc_off != 0
            && self.weapon_behaviors_off != 0
            && self.weapon_active_behavior_off != 0
            && self.behavior_uses_charges_off != 0
            && self.weapon_state_off != 0
            && self.weapon_incarnon_active_off != 0
            && self.weapon_incarnon_unlocked_off != 0
            && self.weapon_cur_charges_off != 0
            && self.weapon_max_charges_off != 0
            && self.key_i32 != 0
            && self.key_f32 != 0
            && self.key_u16 != 0
    }
}

/// Verified offsets for `Warframe.x64.exe` (SHA-256 [`EXPECTED_VITALS_EXE_SHA256`]).
pub const DEFAULT_VITALS_OFFSETS: VitalsOffsets = VitalsOffsets {
    intern_table_rva: STATIC_INTERN_TABLE_RVA,
    avatar_hp_off: 0x50C,
    avatar_base_max_hp_off: 0x4D4,
    avatar_dead_off: 0x518,
    avatar_faction_off: 0x688,
    avatar_damage_ctrl_handle_off: 0x8D0,
    avatar_inventory_ctrl_handle_off: 0x8E8,
    dc_owner_off: 0x28,
    dc_shield_off: 0x1E54,
    ic_channel_slot_off: 0x5CB,
    ic_weapons_array_off: 0x8E8,
    ic_ammo_types_off: 0xC40,
    ic_power_suit_handle_off: 0xD00,
    ic_delegation_flag_off: 0x1A4B,
    suit_owner_handle_off: 0xF8,
    suit_energy_off: 0x39F8,
    suit_delegation_flag_off: 0x3F10,
    suit_delegation_handle_off: 0x3F18,
    weapon_clip_size_off: 0x610,
    weapon_ammo_in_clip_plain_off: 0x630,
    weapon_ammo_in_clip_enc_off: 0x662,
    weapon_behaviors_off: 0x7D0,
    weapon_active_behavior_off: 0x8A8,
    behavior_uses_charges_off: 0x14B,
    weapon_state_off: 0xCEA,
    weapon_incarnon_active_off: 0x1DC8,
    weapon_incarnon_unlocked_off: 0x1DCA,
    weapon_cur_charges_off: 0x3218,
    weapon_max_charges_off: 0x3220,
    key_i32: KEY_I32,
    key_f32: KEY_F32,
    key_u16: KEY_U16,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VitalsOffsetSource {
    StaticVerifiedSha256,
    PeAnchorResolved,
    InvalidatedUnresolved,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VitalsOffsetResolution {
    pub sha256: String,
    pub source: VitalsOffsetSource,
    pub offsets: VitalsOffsets,
}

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
    pub fn is_transforming_anim(&self) -> bool {
        self.switching
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IncarnonRead {
    /// Avatar / InventoryController memory chain could not be validated or offsets are unverified.
    #[default]
    Unavailable,
    /// InventoryController validated, but no weapon is currently held in hand (`slot == 0x0E`).
    Holstered,
    /// Active held weapon read via `InventoryController::GetActiveWeapon`.
    Weapon(IncarnonState),
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct WeaponState {
    pub active_slot: WeaponSlot,
    pub clip_size: Option<u16>,
    pub ammo_in_clip: Option<u16>,
    pub reserve_ammo: Option<u16>,
}

/// Decodes an obfuscated `i32` stat (HP, base max HP, shield) with explicit key after verifying shadow XOR.
pub fn decode_enc_i32_with_key(raw: u32, shadow: u32, field_addr: u64, key: u32) -> Option<i32> {
    if raw ^ shadow != SHADOW_I32_MASK {
        return None;
    }
    let bits = raw.rotate_left(19) ^ ((field_addr >> 3) as u32) ^ key;
    Some(bits as i32)
}

/// Decodes an obfuscated `i32` stat using default build key.
pub fn decode_enc_i32(raw: u32, shadow: u32, field_addr: u64) -> Option<i32> {
    decode_enc_i32_with_key(raw, shadow, field_addr, KEY_I32)
}

/// Decodes an obfuscated `f32` stat (energy) with explicit key after verifying shadow XOR and finiteness.
pub fn decode_enc_f32_with_key(raw: u32, shadow: u32, field_addr: u64, key: u32) -> Option<f32> {
    if raw ^ shadow != SHADOW_F32_MASK {
        return None;
    }
    let bits = raw.rotate_left(17) ^ ((field_addr >> 3) as u32) ^ key;
    let val = f32::from_bits(bits);
    val.is_finite().then_some(val)
}

/// Decodes an obfuscated `f32` stat using default build key.
pub fn decode_enc_f32(raw: u32, shadow: u32, field_addr: u64) -> Option<f32> {
    decode_enc_f32_with_key(raw, shadow, field_addr, KEY_F32)
}

/// Decodes an obfuscated `u16` stat (reserve ammo, encrypted clip ammo) with explicit key.
pub fn decode_enc_u16_with_key(raw: u16, shadow: u16, field_addr: u64, key: u16) -> Option<u16> {
    if raw ^ shadow != SHADOW_U16_MASK {
        return None;
    }
    Some(raw.rotate_left(1) ^ ((field_addr >> 3) as u16) ^ key)
}

/// Decodes an obfuscated `u16` stat using default build key.
pub fn decode_enc_u16(raw: u16, shadow: u16, field_addr: u64) -> Option<u16> {
    decode_enc_u16_with_key(raw, shadow, field_addr, KEY_U16)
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

fn read_enc_i32<M: Memory>(mem: &M, field_addr: u64, key: u32) -> Option<i32> {
    let shadow = read_u32(mem, field_addr.checked_sub(4)?)?;
    let raw = read_u32(mem, field_addr)?;
    decode_enc_i32_with_key(raw, shadow, field_addr, key)
}

fn read_enc_f32<M: Memory>(mem: &M, field_addr: u64, key: u32) -> Option<f32> {
    let shadow = read_u32(mem, field_addr.checked_sub(4)?)?;
    let raw = read_u32(mem, field_addr)?;
    decode_enc_f32_with_key(raw, shadow, field_addr, key)
}

fn read_enc_u16<M: Memory>(mem: &M, field_addr: u64, key: u16) -> Option<u16> {
    let shadow = read_u16(mem, field_addr.checked_sub(2)?)?;
    let raw = read_u16(mem, field_addr)?;
    decode_enc_u16_with_key(raw, shadow, field_addr, key)
}

/// Reads confirmed player vitals and weapon state via explicit [`VitalsOffsets`] and vtable-free
/// `TypeInfo` class validation. Fails closed when `!offsets.is_verified()`.
pub fn read_vitals_and_weapon_with_offsets<M: Memory>(
    mem: &M,
    module_base: u64,
    avatar: u64,
    weapon_slot_hint: Option<u8>,
    enable_experimental: bool,
    offsets: &VitalsOffsets,
) -> (PlayerVitals, WeaponState) {
    let mut vitals = PlayerVitals::default();
    let mut weapon_state = WeaponState::default();

    if avatar == 0
        || !offsets.is_verified()
        || !verify_type_exact(mem, module_base, offsets.intern_table_rva, avatar, "TennoAvatar")
    {
        return (vitals, weapon_state);
    }

    vitals.hp = read_enc_i32(mem, avatar.wrapping_add(offsets.avatar_hp_off), offsets.key_i32);
    vitals.base_max_hp = read_enc_i32(
        mem,
        avatar.wrapping_add(offsets.avatar_base_max_hp_off),
        offsets.key_i32,
    );
    if enable_experimental {
        vitals.dead = read_u8(mem, avatar.wrapping_add(offsets.avatar_dead_off)).map(|b| b != 0);
    }

    if let Some(dc) = deref_handle(mem, avatar.wrapping_add(offsets.avatar_damage_ctrl_handle_off)) {
        if verify_type_inherits(mem, module_base, offsets.intern_table_rva, dc, "DamageController")
            && read_u64(mem, dc.wrapping_add(offsets.dc_owner_off)) == Some(avatar)
        {
            vitals.shield = read_enc_i32(mem, dc.wrapping_add(offsets.dc_shield_off), offsets.key_i32);
        }
    }

    let Some(ic) = deref_handle(mem, avatar.wrapping_add(offsets.avatar_inventory_ctrl_handle_off))
    else {
        return (vitals, weapon_state);
    };
    if !verify_type_inherits(
        mem,
        module_base,
        offsets.intern_table_rva,
        ic,
        "LotusInventoryController",
    ) {
        return (vitals, weapon_state);
    }

    vitals.energy = read_suit_energy(mem, module_base, avatar, ic, false, offsets);

    let slot_idx: Option<u8> = if let Some(hint) = weapon_slot_hint.filter(|&s| s < 15) {
        Some(hint)
    } else if enable_experimental {
        read_u8(mem, ic.wrapping_add(offsets.ic_channel_slot_off))
            .filter(|&s| s < 15 && s != 0x0E)
    } else {
        Some(1)
    };

    let Some(slot) = slot_idx else {
        return (vitals, weapon_state);
    };
    weapon_state.active_slot = WeaponSlot::from_slot_index(slot);

    let Some(weapon) = deref_handle(
        mem,
        ic.wrapping_add(offsets.ic_weapons_array_off + (slot as u64) * 8),
    ) else {
        return (vitals, weapon_state);
    };
    if read_u64(mem, weapon).is_none_or(|vt| vt == 0) {
        return (vitals, weapon_state);
    }

    weapon_state.clip_size = read_u16(mem, weapon.wrapping_add(offsets.weapon_clip_size_off));

    if enable_experimental {
        weapon_state.ammo_in_clip = read_enc_u16(
            mem,
            weapon.wrapping_add(offsets.weapon_ammo_in_clip_enc_off),
            offsets.key_u16,
        )
        .or_else(|| read_u16(mem, weapon.wrapping_add(offsets.weapon_ammo_in_clip_plain_off)));
    }

    if read_u8(mem, ic.wrapping_add(offsets.ic_delegation_flag_off)) == Some(0) {
        weapon_state.reserve_ammo = read_reserve_ammo(mem, ic, weapon, offsets);
    }

    (vitals, weapon_state)
}

/// Convenience wrapper using [`DEFAULT_VITALS_OFFSETS`] (prefer [`read_vitals_and_weapon_with_offsets`]).
pub fn read_vitals_and_weapon<M: Memory>(
    mem: &M,
    module_base: u64,
    avatar: u64,
    weapon_slot_hint: Option<u8>,
    enable_experimental: bool,
) -> (PlayerVitals, WeaponState) {
    read_vitals_and_weapon_with_offsets(
        mem,
        module_base,
        avatar,
        weapon_slot_hint,
        enable_experimental,
        &DEFAULT_VITALS_OFFSETS,
    )
}

fn read_suit_energy<M: Memory>(
    mem: &M,
    module_base: u64,
    avatar: u64,
    ic: u64,
    allow_delegated_suit: bool,
    offsets: &VitalsOffsets,
) -> Option<f32> {
    let suit = deref_handle(mem, ic.wrapping_add(offsets.ic_power_suit_handle_off))?;
    if read_u64(mem, suit).is_none_or(|vt| vt == 0) {
        return None;
    }
    let type_ok = allow_delegated_suit
        || verify_type_inherits(mem, module_base, offsets.intern_table_rva, suit, "PowerSuit");
    let owner_ok = deref_handle(mem, suit.wrapping_add(offsets.suit_owner_handle_off)) == Some(avatar);
    let deleg_flag = read_u8(mem, suit.wrapping_add(offsets.suit_delegation_flag_off));
    let delegation_ok = allow_delegated_suit || deleg_flag == Some(0);
    if !(type_ok && owner_ok && delegation_ok) {
        return None;
    }
    if allow_delegated_suit && deleg_flag.is_some_and(|b| b != 0) {
        if let Some(deleg_suit) =
            deref_handle(mem, suit.wrapping_add(offsets.suit_delegation_handle_off))
        {
            if read_u64(mem, deleg_suit).is_some_and(|vt| vt != 0) {
                return read_enc_f32(
                    mem,
                    deleg_suit.wrapping_add(offsets.suit_energy_off),
                    offsets.key_f32,
                )
                .filter(|&e| e >= 0.0);
            }
        }
    }
    read_enc_f32(mem, suit.wrapping_add(offsets.suit_energy_off), offsets.key_f32)
        .filter(|&e| e >= 0.0)
}

/// Reads active form energy via explicit [`VitalsOffsets`] and vtable-free `TypeInfo` validation.
pub fn read_active_form_energy_with_offsets<M: Memory>(
    mem: &M,
    module_base: u64,
    avatar: u64,
    allow_delegated_suit: bool,
    offsets: &VitalsOffsets,
) -> Option<f32> {
    if avatar == 0 || !offsets.is_verified() {
        return None;
    }
    if read_u64(mem, avatar).is_none_or(|vt| vt == 0) {
        return None;
    }
    if !allow_delegated_suit
        && !verify_type_exact(mem, module_base, offsets.intern_table_rva, avatar, "TennoAvatar")
    {
        return None;
    }
    let ic = deref_handle(mem, avatar.wrapping_add(offsets.avatar_inventory_ctrl_handle_off))?;
    if read_u64(mem, ic).is_none_or(|vt| vt == 0) {
        return None;
    }
    if !allow_delegated_suit
        && !verify_type_inherits(
            mem,
            module_base,
            offsets.intern_table_rva,
            ic,
            "LotusInventoryController",
        )
    {
        return None;
    }
    read_suit_energy(mem, module_base, avatar, ic, allow_delegated_suit, offsets)
}

/// Convenience wrapper using [`DEFAULT_VITALS_OFFSETS`].
pub fn read_active_form_energy<M: Memory>(
    mem: &M,
    module_base: u64,
    avatar: u64,
    allow_delegated_suit: bool,
) -> Option<f32> {
    read_active_form_energy_with_offsets(
        mem,
        module_base,
        avatar,
        allow_delegated_suit,
        &DEFAULT_VITALS_OFFSETS,
    )
}

/// Reads Incarnon charge, active-form, and mode-switch animation state via explicit [`VitalsOffsets`]
/// and vtable-free `TypeInfo` validation. Fails closed when `!offsets.is_verified()`.
pub fn read_active_incarnon_with_offsets<M: Memory>(
    mem: &M,
    module_base: u64,
    avatar: u64,
    offsets: &VitalsOffsets,
) -> IncarnonRead {
    if avatar == 0
        || !offsets.is_verified()
        || !verify_type_exact(mem, module_base, offsets.intern_table_rva, avatar, "TennoAvatar")
    {
        return IncarnonRead::Unavailable;
    }
    let Some(ic) = deref_handle(mem, avatar.wrapping_add(offsets.avatar_inventory_ctrl_handle_off))
    else {
        return IncarnonRead::Unavailable;
    };
    if !verify_type_inherits(
        mem,
        module_base,
        offsets.intern_table_rva,
        ic,
        "LotusInventoryController",
    ) {
        return IncarnonRead::Unavailable;
    }
    let Some(slot) = read_u8(mem, ic.wrapping_add(offsets.ic_channel_slot_off)) else {
        return IncarnonRead::Unavailable;
    };
    if slot == 0x0E {
        return IncarnonRead::Holstered;
    }
    if slot >= 15 {
        return IncarnonRead::Unavailable;
    }
    let Some(weapon) = deref_handle(
        mem,
        ic.wrapping_add(offsets.ic_weapons_array_off + (slot as u64) * 8),
    ) else {
        return IncarnonRead::Holstered;
    };
    let Some(vt) = read_u64(mem, weapon) else {
        return IncarnonRead::Unavailable;
    };
    if vt == 0
        || verify_type_inherits(mem, module_base, offsets.intern_table_rva, weapon, "PowerSuit")
    {
        return IncarnonRead::Holstered;
    }
    let (Some(unlocked), Some(raw_active), Some(weapon_state), Some(charges), Some(max_charges)) = (
        read_u8(mem, weapon.wrapping_add(offsets.weapon_incarnon_unlocked_off)),
        read_u8(mem, weapon.wrapping_add(offsets.weapon_incarnon_active_off)),
        read_u8(mem, weapon.wrapping_add(offsets.weapon_state_off)),
        read_u64(mem, weapon.wrapping_add(offsets.weapon_cur_charges_off)),
        read_u64(mem, weapon.wrapping_add(offsets.weapon_max_charges_off)),
    ) else {
        return IncarnonRead::Unavailable;
    };
    if unlocked > 1 || raw_active > 1 || max_charges > MAX_SANE_INCARNON_CHARGES {
        return IncarnonRead::Weapon(IncarnonState::default());
    }
    let active = raw_active != 0 || (unlocked != 0 && active_behavior_uses_charges(mem, weapon, offsets));
    IncarnonRead::Weapon(IncarnonState {
        unlocked: unlocked != 0,
        active,
        switching: weapon_state == WEAPON_STATE_MODE_SWITCH,
        weapon_state,
        charges,
        max_charges,
    })
}

/// Convenience wrapper using [`DEFAULT_VITALS_OFFSETS`].
pub fn read_active_incarnon<M: Memory>(mem: &M, module_base: u64, avatar: u64) -> IncarnonRead {
    read_active_incarnon_with_offsets(mem, module_base, avatar, &DEFAULT_VITALS_OFFSETS)
}

fn active_behavior_uses_charges<M: Memory>(
    mem: &M,
    weapon: u64,
    offsets: &VitalsOffsets,
) -> bool {
    let Some(beh_idx) = read_u64(mem, weapon.wrapping_add(offsets.weapon_active_behavior_off))
    else {
        return false;
    };
    if beh_idx == 0 {
        return false;
    }
    let (Some(records), Some(records_bytes)) = (
        read_u64(mem, weapon.wrapping_add(offsets.weapon_behaviors_off)),
        read_u32(mem, weapon.wrapping_add(offsets.weapon_behaviors_off + 8)),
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
    beh_data != 0
        && read_u8(mem, beh_data.wrapping_add(offsets.behavior_uses_charges_off)) == Some(1)
}

fn read_reserve_ammo<M: Memory>(
    mem: &M,
    ic: u64,
    weapon: u64,
    offsets: &VitalsOffsets,
) -> Option<u16> {
    let records = read_u64(mem, weapon.wrapping_add(offsets.weapon_behaviors_off))?;
    let records_bytes = read_u32(mem, weapon.wrapping_add(offsets.weapon_behaviors_off + 8))?;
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
    let types = read_u64(mem, ic.wrapping_add(offsets.ic_ammo_types_off))?;
    let count = (read_u32(mem, ic.wrapping_add(offsets.ic_ammo_types_off + 8))? / 0x20).min(256) as u64;
    let pool = read_u64(mem, ic.wrapping_add(offsets.ic_ammo_types_off + 0x10))?;
    if types == 0 || pool == 0 {
        return None;
    }
    for i in 0..count {
        if read_u64(mem, types.wrapping_add(i * 0x20)) == Some(ammo_type) {
            let field = pool.wrapping_add(i * 0x10 + 0x0A);
            return read_enc_u16(mem, field, offsets.key_u16);
        }
    }
    None
}

// ---------- PE .rdata / .text auto-resolver + strict SHA-256 gate ----------

fn resolve_avatar_handle_via_typeinfo(
    text: &[u8],
    text_va: u64,
    ti_rva: u64,
) -> Option<u64> {
    let xrefs = collect_rip_lea_xrefs(text, text_va, &[ti_rva]);
    let mut found = None;
    for &x in xrefs.get(&ti_rva)? {
        let win_lo = x.saturating_sub(0x80);
        let win = &text[win_lo..x];
        if win.len() < 16 {
            continue;
        }
        // Look for `mov rax, [reg + disp32]` followed closely by handle deref (`mov r8/rbx, [rax]`)
        // and TypeInfo load (`mov rcx/rdx, [r8/rbx + 0x08]`).
        for k in 0..=win.len() - 16 {
            if win[k] == 0x48 && win[k + 1] == 0x8B && (win[k + 2] & 0xF8) == 0x80 {
                let disp = i32_le(win, k + 3);
                if !(0x400..=0x1800).contains(&disp) {
                    continue;
                }
                let tail = &win[k + 7..(k + 32).min(win.len())];
                let has_deref = tail.windows(3).any(|w| {
                    matches!(w, [0x4C, 0x8B, 0x00] | [0x48, 0x8B, 0x18] | [0x48, 0x8B, 0x08])
                });
                let has_ti_load = tail.windows(4).any(|w| {
                    matches!(w, [0x49, 0x8B, 0x48, 0x08] | [0x48, 0x8B, 0x53, 0x08] | [0x48, 0x8B, 0x49, 0x08])
                });
                if has_deref && has_ti_load {
                    let cand = disp as u64;
                    if found.is_some_and(|prev| prev != cand) {
                        return None;
                    }
                    found = Some(cand);
                }
            }
        }
    }
    found
}

/// Resolves all [`VitalsOffsets`] fields from PE `.rdata`/`.text` anchors without trusting any
/// hardcoded offsets or vtable RVAs. Returns `None` (fail-closed) if any anchor fails.
pub fn resolve_vitals_offsets_from_pe_bytes(
    pe: &[u8],
    intern_table_rva: u64,
) -> Option<VitalsOffsets> {
    if intern_table_rva == 0 {
        return None;
    }
    let (text_va, text) = find_pe_section_slice(pe, b".text")?;
    let (rdata_va, rdata) = find_pe_section_slice(pe, b".rdata")?;

    // 1. PowerSuit::GetEnergy -> suit_delegation_handle, suit_delegation_flag, suit_energy, key_f32
    let h_energy = scan_pattern(
        text,
        "48 8B 81 ? ? 00 00 48 8B 10 48 85 D2 74 ? 80 B9 ? ? 00 00 00 74 ? 48 8B 02 48 8B CA 48 FF A0 ? ? 00 00 48 8D 81 ? ? 00 00 8B 08 C1 C1 11 48 C1 F8 03 33 C8 81 F1 ? ? ? ? 66 0F 6E C1 C3",
    )?;
    let suit_delegation_handle_off = u32_le(text, h_energy + 3) as u64;
    let suit_delegation_flag_off = u32_le(text, h_energy + 17) as u64;
    let suit_energy_off = u32_le(text, h_energy + 40) as u64;
    let key_f32 = u32_le(text, h_energy + 57);

    // 2. Avatar::SetHealth -> avatar_hp_off, avatar_dead_off (hp + 0x0C), key_i32
    let h_hp = scan_pattern(
        text,
        "8B 81 ? ? 00 00 48 8B D9 48 89 74 24 60 48 89 7C 24 78 48 8D B9 ? ? 00 00 48 C1 FF 03 8B F7 C1 C0 13 81 F6 ? ? ? ?",
    )?;
    let avatar_hp_off = u32_le(text, h_hp + 2) as u64;
    if u32_le(text, h_hp + 22) as u64 != avatar_hp_off {
        return None;
    }
    let key_i32 = u32_le(text, h_hp + 37);
    let avatar_dead_off = avatar_hp_off.checked_add(0x0C)?;

    // 3. Avatar::GetMaxHealth -> avatar_base_max_hp_off
    let h_max_hp = scan_pattern(
        text,
        "8B 99 ? ? 00 00 48 8D B1 ? ? 00 00 C1 C3 13 0F B6 EA 48 C1 FE 03 48 8B F9 33 DE 81 F3 ? ? ? ?",
    )?;
    let avatar_base_max_hp_off = u32_le(text, h_max_hp + 2) as u64;
    if u32_le(text, h_max_hp + 9) as u64 != avatar_base_max_hp_off {
        return None;
    }

    // 4. DamageController shield -> dc_shield_off
    let h_shield = scan_pattern(
        text,
        "8B 99 ? ? 00 00 48 8D A9 ? ? 00 00 48 8B 01 48 8B F2 C1 C3 13 45 33 C0 48 C1 FD 03 48 8B F9 33 DD 81 F3 ? ? ? ?",
    )?;
    let dc_shield_off = u32_le(text, h_shield + 2) as u64;
    if u32_le(text, h_shield + 9) as u64 != dc_shield_off {
        return None;
    }

    // 5. Avatar::IsFriendlyTo -> avatar_faction_off
    let h_fac = scan_pattern(
        text,
        "48 83 EC 28 48 85 D2 74 ? 8B 81 ? ? 00 00 85 C0 74 ? 3B 82 ? ? 00 00 74 ?",
    )?;
    let avatar_faction_off = u32_le(text, h_fac + 11) as u64;
    if u32_le(text, h_fac + 21) as u64 != avatar_faction_off {
        return None;
    }

    // 6. Avatar -> DamageController & InventoryController handle offsets via TypeInfo registrations
    let s_dc = find_unique_cstr_rva(rdata, rdata_va, b"DamageController")?;
    let s_lic = find_unique_cstr_rva(rdata, rdata_va, b"LotusInventoryController")?;
    let cls_xrefs = collect_rip_lea_xrefs(text, text_va, &[s_dc, s_lic]);
    let dc_reg = cls_xrefs.get(&s_dc).filter(|v| v.len() == 1)?[0];
    let lic_reg = cls_xrefs.get(&s_lic).filter(|v| v.len() == 1)?[0];
    let (dc_ti, _) = resolve_class_typeinfo_from_registration(text, text_va, dc_reg)?;
    let (_, lic_parent_ti) = resolve_class_typeinfo_from_registration(text, text_va, lic_reg)?;
    let lic_parent_ti = lic_parent_ti?;
    let avatar_damage_ctrl_handle_off = resolve_avatar_handle_via_typeinfo(text, text_va, dc_ti)?;
    let avatar_inventory_ctrl_handle_off =
        resolve_avatar_handle_via_typeinfo(text, text_va, lic_parent_ti)?;

    // 7. InventoryController: channel slot, weapons array, PowerSuit handle, ammo pool + delegation flag
    let h_chan = scan_pattern(
        text,
        "80 FA 04 72 02 CD 2C 0F B6 C2 48 03 C0 0F B6 84 C1 ? ? 00 00 C3",
    )?;
    let ic_channel_slot_off = u32_le(text, h_chan + 17) as u64;

    let h_act_wep = scan_pattern(
        text,
        "40 53 48 83 EC 20 48 8B 01 48 8B D9 FF 90 ? ? 00 00 3C 0E 74 ? 0F B6 C0 48 8B 84 C3 ? ? 00 00 48 8B 00",
    )?;
    let ic_weapons_array_off = u32_le(text, h_act_wep + 29) as u64;

    let h_ps = scan_pattern(
        text,
        "48 8B 81 ? ? 00 00 48 8B F1 49 8B D8 48 8B FA 48 8B 08 48 85 C9 74 ? 48 8B 01 FF 90 F0 0E 00 00",
    )?;
    let ic_power_suit_handle_off = u32_le(text, h_ps + 3) as u64;

    let h_res = scan_pattern(
        text,
        "44 8B 89 ? ? 00 00 45 33 C0 49 C1 E9 05 4D 85 C9 74 ? 4C 8B 12 48 8B 91 ? ? 00 00",
    )?;
    let ic_ammo_types_len_off = u32_le(text, h_res + 3) as u64;
    let ic_ammo_types_off = u32_le(text, h_res + 25) as u64;
    if ic_ammo_types_len_off != ic_ammo_types_off + 8 {
        return None;
    }
    let reserve_fn_rva = text_va + h_res as u64;
    let mut ic_delegation_flag_off: Option<u64> = None;
    if text.len() >= 5 {
        for idx in 0..=text.len() - 5 {
            if matches!(text[idx], 0xE8 | 0xE9) {
                let rel = i32_le(text, idx + 1);
                if (text_va + (idx + 5) as u64).checked_add_signed(rel as i64)
                    == Some(reserve_fn_rva)
                {
                    let win = &text[idx.saturating_sub(0x70)..idx];
                    if win.len() >= 7 {
                        for k in 0..=win.len() - 7 {
                            if win[k] == 0x80 && win[k + 1] == 0xB9 && win[k + 6] == 0x00 {
                                let disp = u32_le(win, k + 2) as u64;
                                if (0x1000..=0x3000).contains(&disp) {
                                    ic_delegation_flag_off = Some(disp);
                                    break;
                                }
                            }
                        }
                    }
                    if ic_delegation_flag_off.is_some() {
                        break;
                    }
                }
            }
        }
    }
    let ic_delegation_flag_off = ic_delegation_flag_off?;

    // 8. LotusWeapon: clip ammo (enc + plain + key_u16), behaviors & active_behavior, state & Incarnon
    let h_clip = scan_pattern(
        text,
        "48 8D 83 ? ? 00 00 0F B7 08 48 C1 F8 03 66 D1 C1 66 33 C8 B8 ? ? 00 00 66 33 C8 0F B7 C1 48 83 C4 20 5B C3 0F B7 83 ? ? 00 00",
    )?;
    let weapon_ammo_in_clip_enc_off = u32_le(text, h_clip + 3) as u64;
    let key_u16 = u16::from_le_bytes(text[h_clip + 21..h_clip + 23].try_into().ok()?);
    let weapon_ammo_in_clip_plain_off = u32_le(text, h_clip + 40) as u64;
    let weapon_clip_size_off = weapon_ammo_in_clip_plain_off.checked_sub(0x20)?;

    let h_beh = scan_pattern(
        text,
        "4C 8B 81 ? ? 00 00 4C 8D 91 ? ? 00 00 8B 89 ? ? 00 00 48 B8 AB AA AA AA AA AA AA AA 48 F7 E1 4F 8D 0C 40 48 C1 EA 06 49 C1 E1 05",
    )?;
    let weapon_active_behavior_off = u32_le(text, h_beh + 3) as u64;
    let weapon_behaviors_off = u32_le(text, h_beh + 10) as u64;
    if u32_le(text, h_beh + 16) as u64 != weapon_behaviors_off + 8 {
        return None;
    }

    let h_state = scan_pattern(
        text,
        "FF 90 ? ? 00 00 3C 01 75 ? 48 8B CE E8 ? ? ? ? 3C 12 75 ? 48 8B 06 48 8B CE FF 90 ? ? 00 00 80 BE ? ? 00 00 00",
    )?;
    let state_call_rel = i32_le(text, h_state + 14);
    let state_fn_off =
        usize::try_from((h_state as i64 + 18).checked_add(state_call_rel as i64)?).ok()?;
    if state_fn_off + 7 > text.len() || &text[state_fn_off..state_fn_off + 3] != [0x0F, 0xB6, 0x81] {
        return None;
    }
    let weapon_state_off = u32_le(text, state_fn_off + 3) as u64;
    let weapon_incarnon_active_off = u32_le(text, h_state + 36) as u64;

    let h_can = scan_pattern(
        text,
        "80 B9 ? ? 00 00 00 48 8B D9 0F 84 ? ? 00 00 E8 ? ? ? ? 48 8D 93 ? ? 00 00 48 8B C8",
    )?;
    let weapon_incarnon_unlocked_off = u32_le(text, h_can + 2) as u64;
    let can_tail = &text[h_can..(h_can + 0xC0).min(text.len())];
    let behavior_uses_charges_off = can_tail
        .windows(7)
        .find(|w| w[0] == 0x80 && w[1] == 0xB8 && w[6] == 0x00)
        .map(|w| u32_le(w, 2) as u64)
        .filter(|&d| (0x80..=0x400).contains(&d))?;

    // Anchor WeaponChargesFull by unique string or unique code sequence
    let s_wcf = find_unique_cstr_rva(rdata, rdata_va, b"WeaponChargesFull")?;
    let wcf_xrefs = collect_rip_lea_xrefs(text, text_va, &[s_wcf]);
    if wcf_xrefs.get(&s_wcf).map_or(0, Vec::len) != 1 {
        return None;
    }
    let h_chg = scan_pattern(
        text,
        "48 8B 83 ? ? 00 00 48 8D 4C 24 20 48 3B 83 ? ? 00 00 48 0F 44 F5",
    )?;
    let weapon_cur_charges_off = u32_le(text, h_chg + 3) as u64;
    let weapon_max_charges_off = u32_le(text, h_chg + 15) as u64;

    let resolved = VitalsOffsets {
        intern_table_rva,
        avatar_hp_off,
        avatar_base_max_hp_off,
        avatar_dead_off,
        avatar_faction_off,
        avatar_damage_ctrl_handle_off,
        avatar_inventory_ctrl_handle_off,
        dc_owner_off: 0x28,
        dc_shield_off,
        ic_channel_slot_off,
        ic_weapons_array_off,
        ic_ammo_types_off,
        ic_power_suit_handle_off,
        ic_delegation_flag_off,
        suit_owner_handle_off: 0xF8,
        suit_energy_off,
        suit_delegation_flag_off,
        suit_delegation_handle_off,
        weapon_clip_size_off,
        weapon_ammo_in_clip_plain_off,
        weapon_ammo_in_clip_enc_off,
        weapon_behaviors_off,
        weapon_active_behavior_off,
        behavior_uses_charges_off,
        weapon_state_off,
        weapon_incarnon_active_off,
        weapon_incarnon_unlocked_off,
        weapon_cur_charges_off,
        weapon_max_charges_off,
        key_i32,
        key_f32,
        key_u16,
    };
    resolved.is_verified().then_some(resolved)
}

/// Strict SHA-256 invalidation gate for [`VitalsOffsets`]:
/// - `sha256 == expected_sha256` -> uses [`DEFAULT_VITALS_OFFSETS`];
/// - `sha256 != expected_sha256` -> resolves from PE `.rdata`/`.text` anchors, or invalidates to
///   [`VitalsOffsets::default`] (`is_verified() == false` -> fail-closed).
pub fn resolve_vitals_offsets_for_build(
    pe_bytes: &[u8],
    expected_sha256: &str,
    intern_table_rva: u64,
) -> VitalsOffsetResolution {
    let mut hasher = Sha256::new();
    hasher.update(pe_bytes);
    let sha256: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if sha256.eq_ignore_ascii_case(expected_sha256) {
        let mut offsets = DEFAULT_VITALS_OFFSETS;
        if intern_table_rva != 0 {
            offsets.intern_table_rva = intern_table_rva;
        }
        return VitalsOffsetResolution {
            sha256,
            source: VitalsOffsetSource::StaticVerifiedSha256,
            offsets,
        };
    }
    match resolve_vitals_offsets_from_pe_bytes(pe_bytes, intern_table_rva) {
        Some(offsets) => VitalsOffsetResolution {
            sha256,
            source: VitalsOffsetSource::PeAnchorResolved,
            offsets,
        },
        None => VitalsOffsetResolution {
            sha256,
            source: VitalsOffsetSource::InvalidatedUnresolved,
            offsets: VitalsOffsets::default(),
        },
    }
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
        fn install_type_info(
            &mut self,
            intern_table: u64,
            bucket_base: u64,
            desc_addr: u64,
            parent_desc: u64,
            str_off: u16,
            class_name: &str,
        ) {
            let mut raw = class_name.as_bytes().to_vec();
            raw.push(0);
            self.write_bytes(bucket_base + str_off as u64, &raw);
            self.write_u64(intern_table + 1 * 16, bucket_base);
            let intern_id = ((str_off as u32) << 16) | 1u32;
            self.write_u64(desc_addr + 0x18, parent_desc);
            self.write_u32(desc_addr + 0x2C, intern_id);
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
        let hp_addr = 0x0000_0282_4DB3_21AC_u64;
        let raw_hp = ((64u32) ^ ((hp_addr >> 3) as u32) ^ KEY_I32).rotate_right(19);
        assert_eq!(decode_enc_i32(raw_hp, raw_hp ^ SHADOW_I32_MASK, hp_addr), Some(64));
        assert_eq!(decode_enc_i32(raw_hp, raw_hp ^ SHADOW_I32_MASK ^ 1, hp_addr), None);

        let energy_addr = 0x0000_0282_4DB1_1988_u64;
        let raw_e = (85.0_f32.to_bits() ^ ((energy_addr >> 3) as u32) ^ KEY_F32).rotate_right(17);
        assert_eq!(decode_enc_f32(raw_e, raw_e ^ SHADOW_F32_MASK, energy_addr), Some(85.0));
        assert_eq!(decode_enc_f32(raw_e, raw_e ^ SHADOW_F32_MASK ^ 2, energy_addr), None);

        let raw_nan = (f32::NAN.to_bits() ^ ((energy_addr >> 3) as u32) ^ KEY_F32).rotate_right(17);
        assert_eq!(decode_enc_f32(raw_nan, raw_nan ^ SHADOW_F32_MASK, energy_addr), None);
    }

    fn build_full_fixture() -> (FakeMem, u64, u64) {
        let mut mem = FakeMem::new();
        let base = 0x0000_7FF7_8EF3_0000_u64;
        let intern_table = 0x0000_0282_3000_0000_u64;
        let bucket_base = 0x0000_0282_3001_0000_u64;
        let ti_tenno = 0x0000_0282_3002_0000_u64;
        let ti_dc_base = 0x0000_0282_3002_0100_u64;
        let ti_dc_tenno = 0x0000_0282_3002_0200_u64;
        let ti_ic = 0x0000_0282_3002_0300_u64;
        let ti_suit = 0x0000_0282_3002_0400_u64;
        let ti_weapon = 0x0000_0282_3002_0500_u64;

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
        let pool = 0x0000_0282_F0B9_6440_u64;

        mem.write_u64(base + STATIC_INTERN_TABLE_RVA, intern_table);
        mem.install_type_info(intern_table, bucket_base, ti_tenno, 0, 0x00, "TennoAvatar");
        mem.install_type_info(intern_table, bucket_base, ti_dc_base, 0, 0x20, "DamageController");
        mem.install_type_info(intern_table, bucket_base, ti_dc_tenno, ti_dc_base, 0x40, "TennoDamageController");
        mem.install_type_info(intern_table, bucket_base, ti_ic, 0, 0x80, "LotusInventoryController");
        mem.install_type_info(intern_table, bucket_base, ti_suit, 0, 0xC0, "PowerSuit");
        mem.install_type_info(intern_table, bucket_base, ti_weapon, 0, 0xE0, "LotusWeapon");

        // Avatar (arbitrary non-zero vtable proves zero vtable-RVA dependency!)
        mem.write_u64(avatar, base + 0x111_1110);
        mem.write_u64(avatar + 0x08, ti_tenno);
        mem.write_enc_i32(avatar + 0x50C, 64);
        mem.write_enc_i32(avatar + 0x4D4, 270);
        mem.write_u8(avatar + 0x518, 0);
        mem.write_u64(avatar + 0x8D0, dc_h);
        mem.write_u64(dc_h, dc);
        mem.write_u64(avatar + 0x8E8, ic_h);
        mem.write_u64(ic_h, ic);

        // TennoDamageController (inherits DamageController)
        mem.write_u64(dc, base + 0x222_2220);
        mem.write_u64(dc + 0x08, ti_dc_tenno);
        mem.write_u64(dc + 0x28, avatar);
        mem.write_enc_i32(dc + 0x1E54, 300);

        // LotusInventoryController
        mem.write_u64(ic, base + 0x333_3330);
        mem.write_u64(ic + 0x08, ti_ic);
        mem.write_u64(ic + 0xD00, suit_h);
        mem.write_u64(suit_h, suit);
        mem.write_u8(ic + 0x5CB, 1);
        mem.write_u8(ic + 0x1A4B, 0);
        mem.write_u64(ic + 0x8E8 + 8, weap_h);
        mem.write_u64(weap_h, weap);
        mem.write_u64(ic + 0xC40, types);
        mem.write_u32(ic + 0xC48, 0x40);
        mem.write_u64(ic + 0xC50, pool);
        mem.write_u64(types + 0x20, ammo_type);
        let field = pool + 0x10 + 0x0A;
        mem.write_u16(field - 2, 0x3EBD);
        mem.write_u16(field, 0xD6E3);

        // PowerSuit
        mem.write_u64(suit, base + 0x444_4440);
        mem.write_u64(suit + 0x08, ti_suit);
        mem.write_u64(suit + 0xF8, owner_h);
        mem.write_u64(owner_h, avatar);
        mem.write_u8(suit + 0x3F10, 0);
        mem.write_enc_f32(suit + 0x39F8, 85.0);

        // LotusWeapon
        mem.write_u64(weap, base + 0x555_5550);
        mem.write_u64(weap + 0x08, ti_weapon);
        mem.write_u16(weap + 0x610, 30);
        mem.write_enc_u16(weap + 0x662, 18);
        mem.write_u64(weap + 0x7D0, records);
        mem.write_u32(weap + 0x7D8, 0x60);
        mem.write_u64(records + 0x18, mode);
        mem.write_u64(mode + 0x38, ammo_type);

        (mem, base, avatar)
    }

    #[test]
    fn read_vitals_and_weapon_confirmed_vs_experimental_without_vtable_rvas() {
        let (mem, base, avatar) = build_full_fixture();

        let (v_safe, w_safe) = read_vitals_and_weapon(&mem, base, avatar, Some(1), false);
        assert_eq!(v_safe.hp, Some(64));
        assert_eq!(v_safe.base_max_hp, Some(270));
        assert_eq!(v_safe.shield, Some(300));
        assert_eq!(v_safe.energy, Some(85.0));
        assert_eq!(v_safe.dead, None);
        assert_eq!(w_safe.active_slot, WeaponSlot::Primary);
        assert_eq!(w_safe.clip_size, Some(30));
        assert_eq!(w_safe.ammo_in_clip, None);
        assert_eq!(w_safe.reserve_ammo, Some(71));

        let (v_exp, w_exp) = read_vitals_and_weapon(&mem, base, avatar, None, true);
        assert_eq!(v_exp.dead, Some(false));
        assert_eq!(w_exp.active_slot, WeaponSlot::Primary);
        assert_eq!(w_exp.ammo_in_clip, Some(18));
        assert_eq!(w_exp.reserve_ammo, Some(71));

        // Unverified (zeroed) VitalsOffsets must fail closed on every API.
        let unverified = VitalsOffsets::default();
        assert!(!unverified.is_verified());
        assert_eq!(
            read_vitals_and_weapon_with_offsets(&mem, base, avatar, Some(1), true, &unverified),
            (PlayerVitals::default(), WeaponState::default())
        );
        assert_eq!(
            read_active_form_energy_with_offsets(&mem, base, avatar, true, &unverified),
            None
        );
        assert_eq!(
            read_active_incarnon_with_offsets(&mem, base, avatar, &unverified),
            IncarnonRead::Unavailable
        );
    }

    #[test]
    fn delegation_flags_and_wrong_typeinfo_skip_fields_safely() {
        let (mut mem, base, avatar) = build_full_fixture();
        mem.write_u8(0x0000_0282_4DB0_DF90 + 0x3F10, 1);
        mem.write_u8(0x0000_0282_4DBA_08A0 + 0x1A4B, 1);
        let (v, w) = read_vitals_and_weapon(&mem, base, avatar, Some(1), false);
        assert_eq!(v.energy, None, "delegated suit must skip energy");
        assert_eq!(w.reserve_ammo, None, "delegated ic must skip reserve ammo");
        assert_eq!(v.hp, Some(64));

        // Corrupt avatar TypeInfo descriptor -> everything defaults to None.
        mem.write_u64(avatar + 0x08, 0xDEAD);
        let (v2, w2) = read_vitals_and_weapon(&mem, base, avatar, Some(1), true);
        assert_eq!(v2, PlayerVitals::default());
        assert_eq!(w2, WeaponState::default());
    }

    #[test]
    fn read_active_form_energy_supports_delegated_suits_and_validates_shadow() {
        let (mut mem, base, avatar) = build_full_fixture();
        let suit = 0x0000_0282_4DB0_DF90_u64;
        let intern_table = 0x0000_0282_3000_0000_u64;
        let bucket_base = 0x0000_0282_3001_0000_u64;
        let ti_mech = 0x0000_0282_3002_0600_u64;
        mem.install_type_info(intern_table, bucket_base, ti_mech, 0, 0x110, "LotusMechAvatar");

        assert_eq!(read_active_form_energy(&mem, base, avatar, false), Some(85.0));

        // Delegated Archwing/Necramech flag (suit+0x3F10 == 1) and non-TennoAvatar TypeInfo.
        mem.write_u8(suit + 0x3F10, 1);
        mem.write_u64(avatar + 0x08, ti_mech);
        mem.write_enc_f32(suit + 0x39F8, 142.5);

        assert_eq!(read_active_form_energy(&mem, base, avatar, false), None);
        assert_eq!(read_active_form_energy(&mem, base, avatar, true), Some(142.5));

        let energy_field = suit + 0x39F8;
        let orig_shadow = read_u32(&mem, energy_field - 4).unwrap();
        mem.write_u32(energy_field - 4, orig_shadow ^ 1);
        assert_eq!(read_active_form_energy(&mem, base, avatar, true), None);

        mem.write_enc_f32(energy_field, f32::NAN);
        assert_eq!(read_active_form_energy(&mem, base, avatar, true), None);
        mem.write_enc_f32(energy_field, -5.0);
        assert_eq!(read_active_form_energy(&mem, base, avatar, true), None);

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

        mem.write_u8(suit + 0x3F10, 1);
        mem.write_enc_f32(suit + 0x39F8, 10.0);
        mem.write_u64(suit + DEFAULT_VITALS_OFFSETS.suit_delegation_handle_off, deleg_h);
        mem.write_u64(deleg_h, deleg_suit);
        mem.write_u64(deleg_suit, base + 0x999_8880);
        mem.write_enc_f32(deleg_suit + 0x39F8, 140.0);

        assert_eq!(read_active_form_energy(&mem, base, avatar, true), Some(140.0));
        let (v_strict, _) = read_vitals_and_weapon(&mem, base, avatar, Some(1), false);
        assert_eq!(v_strict.energy, None);

        mem.write_u64(deleg_suit, 0);
        assert_eq!(read_active_form_energy(&mem, base, avatar, true), Some(10.0));
    }

    #[test]
    fn read_active_incarnon_decodes_ready_switching_active_and_holstered() {
        let (mut mem, base, avatar) = build_full_fixture();
        let ic = 0x0000_0282_4DBA_08A0_u64;
        let weap = 0x0000_0282_FFF7_39D0_u64;
        let o = DEFAULT_VITALS_OFFSETS;

        mem.write_u8(weap + o.weapon_incarnon_unlocked_off, 1);
        mem.write_u8(weap + o.weapon_incarnon_active_off, 0);
        mem.write_u8(weap + o.weapon_state_off, 0);
        mem.write_u64(weap + o.weapon_cur_charges_off, 135);
        mem.write_u64(weap + o.weapon_max_charges_off, 270);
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

        mem.write_u64(weap + o.weapon_cur_charges_off, 270);
        let IncarnonRead::Weapon(s_ready) = read_active_incarnon(&mem, base, avatar) else {
            panic!("expected weapon");
        };
        assert!(s_ready.is_ready());

        mem.write_u8(weap + o.weapon_state_off, WEAPON_STATE_MODE_SWITCH);
        let IncarnonRead::Weapon(s_sw) = read_active_incarnon(&mem, base, avatar) else {
            panic!("expected weapon");
        };
        assert!(s_sw.switching && s_sw.is_transforming_anim() && !s_sw.is_ready());

        mem.write_u8(weap + o.weapon_state_off, WEAPON_STATE_RELOAD);
        let IncarnonRead::Weapon(s_rel) = read_active_incarnon(&mem, base, avatar) else {
            panic!("expected weapon");
        };
        assert!(!s_rel.switching && !s_rel.is_transforming_anim() && s_rel.is_ready());

        let records = 0x0000_0282_5000_0100_u64;
        let beh1 = 0x0000_0282_5000_0500_u64;
        mem.write_u8(weap + o.weapon_state_off, 0);
        mem.write_u32(weap + o.weapon_behaviors_off + 8, 0xC0);
        mem.write_u64(records + 0x60 + 0x18, beh1);
        mem.write_u8(beh1 + o.behavior_uses_charges_off, 1);
        mem.write_u64(weap + o.weapon_active_behavior_off, 1);
        let IncarnonRead::Weapon(s_scripted_act) = read_active_incarnon(&mem, base, avatar) else {
            panic!("expected weapon");
        };
        assert!(s_scripted_act.active && !s_scripted_act.is_ready());
        mem.write_u64(weap + o.weapon_active_behavior_off, 0);

        mem.write_u8(weap + o.weapon_incarnon_active_off, 1);
        let IncarnonRead::Weapon(s_act) = read_active_incarnon(&mem, base, avatar) else {
            panic!("expected weapon");
        };
        assert!(s_act.active && !s_act.switching && !s_act.is_ready());

        // PowerSuit in weapon slot -> Holstered (via TypeInfo, not vtable RVA).
        mem.write_u64(weap + 0x08, 0x0000_0282_3002_0400_u64);
        assert_eq!(read_active_incarnon(&mem, base, avatar), IncarnonRead::Holstered);
        mem.write_u64(weap + 0x08, 0x0000_0282_3002_0500_u64);

        mem.write_u8(ic + o.ic_channel_slot_off, 0x0E);
        assert_eq!(read_active_incarnon(&mem, base, avatar), IncarnonRead::Holstered);

        // Corrupt avatar TypeInfo -> Unavailable.
        mem.write_u64(avatar + 0x08, 0xDEAD);
        assert_eq!(read_active_incarnon(&mem, base, avatar), IncarnonRead::Unavailable);
    }

    #[test]
    #[ignore]
    fn resolves_all_vitals_offsets_from_real_warframe_exe() {
        let pe = std::fs::read(r"A:\SteamLibrary\steamapps\common\Warframe\Warframe.x64.exe")
            .expect("Warframe.x64.exe must exist locally");
        let resolved = resolve_vitals_offsets_from_pe_bytes(&pe, STATIC_INTERN_TABLE_RVA)
            .expect("all vitals offsets should resolve from real Warframe.x64.exe");
        assert_eq!(resolved, DEFAULT_VITALS_OFFSETS);
    }
}

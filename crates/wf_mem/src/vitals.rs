//! Read-only decoders for Warframe player vitals (`TennoAvatar`, `DamageController`, `PowerSuit`)
//! and weapon ammo/Incarnon state (`LotusInventoryController`, `LotusWeapon`).
//!
//! Strictly read-only via [`crate::geometry::Memory`]; zero Win32 calls, zero writes.
//! Follows the 3-tier patch-resilience model:
//! 1. Strict SHA-256 gate: `DEFAULT_VITALS_OFFSETS` is trusted only when `Warframe.x64.exe`
//!    matches [`EXPECTED_VITALS_EXE_SHA256`]; otherwise offsets and obfuscated-stat ciphers are
//!    resolved from PE `.rdata`/`.text` or invalidated to [`VitalsOffsets::default`] (fail-closed).
//! 2. Zero fragile vtable RVAs: all runtime classes (`TennoAvatar`, `DamageController`,
//!    `LotusInventoryController`, `PowerSuit`) are validated via `TypeInfo` (`obj + 0x08 -> internTable`).
//! 3. Auto-resolved `.text`/`.rdata` anchors & dynamic `StatCipher` decoders (survives build-time
//!    cipher randomization of shift/rotate/op/key/shadow across major updates).
#![allow(dead_code)]

use crate::geometry::Memory;
use crate::reader::scan_pattern;
use crate::type_info::{
    collect_rip_lea_xrefs, find_pe_section_slice, find_unique_cstr_rva, i32_le,
    resolve_class_typeinfo_from_registration, resolve_class_vtable_from_registration, u32_le,
    verify_type_exact, verify_type_inherits,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// SHA-256 of the verified `Warframe.x64.exe` build matching [`DEFAULT_VITALS_OFFSETS`].
pub const EXPECTED_VITALS_EXE_SHA256: &str =
    "62ee408fbf604e06d331e0bc54384b89a7c2dc41a047608c48dcf302c69a88eb";

/// Static `internTable` RVA matching [`EXPECTED_VITALS_EXE_SHA256`].
const STATIC_INTERN_TABLE_RVA: u64 = 0x28A_E250;

/// PE image base used for `.rdata` vtable function pointer decoding during static PE resolution.
const PE_DEFAULT_IMAGE_BASE: u64 = 0x1_4000_0000;

pub const WEAPON_STATE_RELOAD: u8 = 0x07;
pub const WEAPON_STATE_MODE_SWITCH: u8 = 0x12;
const MAX_SANE_INCARNON_CHARGES: u64 = 100_000;

/// Arithmetic combining operation used by Warframe's build-randomized `Obfuscated<T>` cipher.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CipherOp {
    /// `rol(raw, r) ^ (addr >> s) ^ key`
    #[default]
    Xor,
    /// `rol(raw, r) + (key - (addr >> s))`
    Add,
    /// `(rol(raw, r) - (addr >> s)) ^ key`
    SubXor,
    /// `(rol(raw, r) ^ (addr >> s)) - key`
    XorSub,
}

/// Shadow-word integrity check between `raw` and `shadow` (`[field - sizeof(T)]`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShadowOp {
    /// `shadow == raw ^ mask`
    #[default]
    Xor,
    /// `shadow == raw.wrapping_add(mask)`
    Add,
    /// `shadow == raw.rotate_right(8)` (mask unused / 0)
    Ror8,
}

/// Dynamic 32-bit obfuscated-stat cipher parameters (extracted from `.text` on new builds).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatCipher32 {
    pub addr_shift: u8,
    pub rot_left: u8,
    pub value_op: CipherOp,
    pub key: u32,
    pub shadow_op: ShadowOp,
    pub shadow_mask: u32,
}

impl StatCipher32 {
    pub const fn is_valid(&self) -> bool {
        self.addr_shift > 0
            && self.addr_shift <= 16
            && self.rot_left < 32
            && self.key != 0
            && (self.shadow_mask != 0 || matches!(self.shadow_op, ShadowOp::Ror8))
    }

    pub const fn shadow_matches(&self, raw: u32, shadow: u32) -> bool {
        match self.shadow_op {
            ShadowOp::Xor => (raw ^ shadow) == self.shadow_mask,
            ShadowOp::Add => raw.wrapping_add(self.shadow_mask) == shadow,
            ShadowOp::Ror8 => raw.rotate_right(8) == shadow,
        }
    }

    pub const fn decode_u32(&self, raw: u32, shadow: u32, field_addr: u64) -> Option<u32> {
        if !self.is_valid() || !self.shadow_matches(raw, shadow) {
            return None;
        }
        let rot = raw.rotate_left(self.rot_left as u32);
        let addr_part = (field_addr >> self.addr_shift) as u32;
        let bits = match self.value_op {
            CipherOp::Xor => rot ^ addr_part ^ self.key,
            CipherOp::Add => rot.wrapping_add(self.key.wrapping_sub(addr_part)),
            CipherOp::SubXor => rot.wrapping_sub(addr_part) ^ self.key,
            CipherOp::XorSub => (rot ^ addr_part).wrapping_sub(self.key),
        };
        Some(bits)
    }

    pub const fn decode_i32(&self, raw: u32, shadow: u32, field_addr: u64) -> Option<i32> {
        match self.decode_u32(raw, shadow, field_addr) {
            Some(bits) => Some(bits as i32),
            None => None,
        }
    }

    pub fn decode_f32(&self, raw: u32, shadow: u32, field_addr: u64) -> Option<f32> {
        let bits = self.decode_u32(raw, shadow, field_addr)?;
        let val = f32::from_bits(bits);
        val.is_finite().then_some(val)
    }

    #[cfg(test)]
    pub const fn encode_u32(&self, plain: u32, field_addr: u64) -> (u32, u32) {
        let addr_part = (field_addr >> self.addr_shift) as u32;
        let pre = match self.value_op {
            CipherOp::Xor => plain ^ addr_part ^ self.key,
            CipherOp::Add => plain.wrapping_sub(self.key.wrapping_sub(addr_part)),
            CipherOp::SubXor => (plain ^ self.key).wrapping_add(addr_part),
            CipherOp::XorSub => plain.wrapping_add(self.key) ^ addr_part,
        };
        let raw = pre.rotate_right(self.rot_left as u32);
        let shadow = match self.shadow_op {
            ShadowOp::Xor => raw ^ self.shadow_mask,
            ShadowOp::Add => raw.wrapping_add(self.shadow_mask),
            ShadowOp::Ror8 => raw.rotate_right(8),
        };
        (raw, shadow)
    }
}

/// Dynamic 16-bit obfuscated-stat cipher parameters (extracted from `.text` on new builds).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatCipher16 {
    pub addr_shift: u8,
    pub rot_left: u8,
    pub value_op: CipherOp,
    pub key: u16,
    pub shadow_op: ShadowOp,
    pub shadow_mask: u16,
}

impl StatCipher16 {
    pub const fn is_valid(&self) -> bool {
        self.addr_shift > 0
            && self.addr_shift <= 16
            && self.rot_left < 16
            && self.key != 0
            && (self.shadow_mask != 0 || matches!(self.shadow_op, ShadowOp::Ror8))
    }

    pub const fn shadow_matches(&self, raw: u16, shadow: u16) -> bool {
        match self.shadow_op {
            ShadowOp::Xor => (raw ^ shadow) == self.shadow_mask,
            ShadowOp::Add => raw.wrapping_add(self.shadow_mask) == shadow,
            ShadowOp::Ror8 => raw.rotate_right(8) == shadow,
        }
    }

    pub const fn decode_u16(&self, raw: u16, shadow: u16, field_addr: u64) -> Option<u16> {
        if !self.is_valid() || !self.shadow_matches(raw, shadow) {
            return None;
        }
        let rot = raw.rotate_left(self.rot_left as u32);
        let addr_part = (field_addr >> self.addr_shift) as u16;
        let val = match self.value_op {
            CipherOp::Xor => rot ^ addr_part ^ self.key,
            CipherOp::Add => rot.wrapping_add(self.key.wrapping_sub(addr_part)),
            CipherOp::SubXor => rot.wrapping_sub(addr_part) ^ self.key,
            CipherOp::XorSub => (rot ^ addr_part).wrapping_sub(self.key),
        };
        Some(val)
    }

    #[cfg(test)]
    pub const fn encode_u16(&self, plain: u16, field_addr: u64) -> (u16, u16) {
        let addr_part = (field_addr >> self.addr_shift) as u16;
        let pre = match self.value_op {
            CipherOp::Xor => plain ^ addr_part ^ self.key,
            CipherOp::Add => plain.wrapping_sub(self.key.wrapping_sub(addr_part)),
            CipherOp::SubXor => (plain ^ self.key).wrapping_add(addr_part),
            CipherOp::XorSub => plain.wrapping_add(self.key) ^ addr_part,
        };
        let raw = pre.rotate_right(self.rot_left as u32);
        let shadow = match self.shadow_op {
            ShadowOp::Xor => raw ^ self.shadow_mask,
            ShadowOp::Add => raw.wrapping_add(self.shadow_mask),
            ShadowOp::Ror8 => raw.rotate_right(8),
        };
        (raw, shadow)
    }
}

/// Verified build ciphers for [`EXPECTED_VITALS_EXE_SHA256`].
pub const DEFAULT_CIPHER_I32: StatCipher32 = StatCipher32 {
    addr_shift: 3,
    rot_left: 3, // ror 29
    value_op: CipherOp::SubXor,
    key: 0x84BA_E772,
    shadow_op: ShadowOp::Add,
    shadow_mask: 0xCF9F_1732,
};
pub const DEFAULT_CIPHER_F32: StatCipher32 = StatCipher32 {
    addr_shift: 5,
    rot_left: 1, // ror 31
    value_op: CipherOp::Add,
    key: 0x8298_A220,
    shadow_op: ShadowOp::Xor,
    shadow_mask: 0x7B4D_E047,
};
pub const DEFAULT_CIPHER_U16: StatCipher16 = StatCipher16 {
    addr_shift: 4,
    rot_left: 12, // ror 4
    value_op: CipherOp::XorSub,
    key: 0x6F0B,
    shadow_op: ShadowOp::Ror8,
    shadow_mask: 0,
};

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
    pub dc_dmg_mult_off: u64,
    pub dc_invulnerable_off: u64,
    pub dc_is_predeath_off: u64,
    pub ic_channel_slot_off: u64,
    pub ic_weapons_array_off: u64,
    /// Unified ammo-pool array `{ ptr: u64, byte_len: u32 }` on `LotusInventoryController`.
    pub ic_ammo_entries_off: u64,
    pub ic_ammo_entry_stride: u64,
    pub ic_ammo_entry_value_off: u64,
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
    pub decoration_hp_off: u64,
    pub decoration_invuln_off: u64,
    pub cipher_i32: StatCipher32,
    pub cipher_f32: StatCipher32,
    pub cipher_u16: StatCipher16,
}

impl VitalsOffsets {
    /// Returns `true` only when `intern_table_rva`, every field offset, and all 3 ciphers are valid.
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
            && self.dc_dmg_mult_off != 0
            && self.dc_invulnerable_off != 0
            && self.dc_is_predeath_off != 0
            && self.ic_channel_slot_off != 0
            && self.ic_weapons_array_off != 0
            && self.ic_ammo_entries_off != 0
            && self.ic_ammo_entry_stride >= 0x10
            && self.ic_ammo_entry_value_off >= 2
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
            && self.decoration_hp_off != 0
            && self.decoration_invuln_off != 0
            && self.cipher_i32.is_valid()
            && self.cipher_f32.is_valid()
            && self.cipher_u16.is_valid()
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
    dc_shield_off: 0x1F94,
    dc_dmg_mult_off: 0xBE8,
    dc_invulnerable_off: 0xC59,
    dc_is_predeath_off: 0x1669,
    ic_channel_slot_off: 0x5CB,
    ic_weapons_array_off: 0x8D8,
    ic_ammo_entries_off: 0xC30,
    ic_ammo_entry_stride: 0x38,
    ic_ammo_entry_value_off: 0x2A,
    ic_power_suit_handle_off: 0xCD0,
    ic_delegation_flag_off: 0x1A1B,
    suit_owner_handle_off: 0xF8,
    suit_energy_off: 0x39C8,
    suit_delegation_flag_off: 0x3EE0,
    suit_delegation_handle_off: 0x3EE8,
    weapon_clip_size_off: 0x620,
    weapon_ammo_in_clip_plain_off: 0x640,
    weapon_ammo_in_clip_enc_off: 0x672,
    weapon_behaviors_off: 0x7E0,
    weapon_active_behavior_off: 0x8B8,
    behavior_uses_charges_off: 0x143,
    weapon_state_off: 0xCFA,
    weapon_incarnon_active_off: 0x1DD8,
    weapon_incarnon_unlocked_off: 0x1DDA,
    weapon_cur_charges_off: 0x31E8,
    weapon_max_charges_off: 0x31F0,
    decoration_hp_off: 0x68C,
    decoration_invuln_off: 0x699,
    cipher_i32: DEFAULT_CIPHER_I32,
    cipher_f32: DEFAULT_CIPHER_F32,
    cipher_u16: DEFAULT_CIPHER_U16,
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
    pub fn is_ready(&self) -> bool {
        self.unlocked
            && !self.active
            && !self.switching
            && self.max_charges > 0
            && self.charges >= self.max_charges
    }

    pub fn is_transforming_anim(&self) -> bool {
        self.switching
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IncarnonRead {
    #[default]
    Unavailable,
    Holstered,
    Weapon(IncarnonState),
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct WeaponState {
    pub active_slot: WeaponSlot,
    pub clip_size: Option<u16>,
    pub ammo_in_clip: Option<u16>,
    pub reserve_ammo: Option<u16>,
}

pub fn decode_enc_i32_with_cipher(
    raw: u32,
    shadow: u32,
    field_addr: u64,
    cipher: StatCipher32,
) -> Option<i32> {
    cipher.decode_i32(raw, shadow, field_addr)
}

pub fn decode_enc_i32(raw: u32, shadow: u32, field_addr: u64) -> Option<i32> {
    DEFAULT_CIPHER_I32.decode_i32(raw, shadow, field_addr)
}

pub fn decode_enc_f32(raw: u32, shadow: u32, field_addr: u64) -> Option<f32> {
    DEFAULT_CIPHER_F32.decode_f32(raw, shadow, field_addr)
}

pub fn decode_enc_u16(raw: u16, shadow: u16, field_addr: u64) -> Option<u16> {
    DEFAULT_CIPHER_U16.decode_u16(raw, shadow, field_addr)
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

fn deref_handle<M: Memory>(mem: &M, handle_slot_addr: u64) -> Option<u64> {
    let h = read_u64(mem, handle_slot_addr)?;
    if h == 0 {
        return None;
    }
    let ptr = read_u64(mem, h)?;
    (ptr != 0).then_some(ptr)
}

fn read_enc_i32<M: Memory>(mem: &M, field_addr: u64, cipher: StatCipher32) -> Option<i32> {
    let shadow = read_u32(mem, field_addr.checked_sub(4)?)?;
    let raw = read_u32(mem, field_addr)?;
    cipher.decode_i32(raw, shadow, field_addr)
}

fn read_enc_f32<M: Memory>(mem: &M, field_addr: u64, cipher: StatCipher32) -> Option<f32> {
    let shadow = read_u32(mem, field_addr.checked_sub(4)?)?;
    let raw = read_u32(mem, field_addr)?;
    cipher.decode_f32(raw, shadow, field_addr)
}

fn read_enc_u16<M: Memory>(mem: &M, field_addr: u64, cipher: StatCipher16) -> Option<u16> {
    let shadow = read_u16(mem, field_addr.checked_sub(2)?)?;
    let raw = read_u16(mem, field_addr)?;
    cipher.decode_u16(raw, shadow, field_addr)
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

    vitals.hp = read_enc_i32(mem, avatar.wrapping_add(offsets.avatar_hp_off), offsets.cipher_i32);
    vitals.base_max_hp = read_enc_i32(
        mem,
        avatar.wrapping_add(offsets.avatar_base_max_hp_off),
        offsets.cipher_i32,
    );
    if enable_experimental {
        vitals.dead = read_u8(mem, avatar.wrapping_add(offsets.avatar_dead_off)).map(|b| b != 0);
    }

    if let Some(dc) = deref_handle(mem, avatar.wrapping_add(offsets.avatar_damage_ctrl_handle_off)) {
        if verify_type_inherits(mem, module_base, offsets.intern_table_rva, dc, "DamageController")
            && read_u64(mem, dc.wrapping_add(offsets.dc_owner_off)) == Some(avatar)
        {
            vitals.shield =
                read_enc_i32(mem, dc.wrapping_add(offsets.dc_shield_off), offsets.cipher_i32);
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
            offsets.cipher_u16,
        )
        .or_else(|| read_u16(mem, weapon.wrapping_add(offsets.weapon_ammo_in_clip_plain_off)));
    }

    if read_u8(mem, ic.wrapping_add(offsets.ic_delegation_flag_off)) == Some(0) {
        weapon_state.reserve_ammo = read_reserve_ammo(mem, ic, weapon, offsets);
    }

    (vitals, weapon_state)
}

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
                    offsets.cipher_f32,
                )
                .filter(|&e| e >= 0.0);
            }
        }
    }
    read_enc_f32(mem, suit.wrapping_add(offsets.suit_energy_off), offsets.cipher_f32)
        .filter(|&e| e >= 0.0)
}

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
    let entries = read_u64(mem, ic.wrapping_add(offsets.ic_ammo_entries_off))?;
    let byte_len = read_u32(mem, ic.wrapping_add(offsets.ic_ammo_entries_off + 8))? as u64;
    if entries == 0 || offsets.ic_ammo_entry_stride == 0 {
        return None;
    }
    let count = (byte_len / offsets.ic_ammo_entry_stride).min(256);
    for i in 0..count {
        let entry = entries.wrapping_add(i * offsets.ic_ammo_entry_stride);
        if read_u64(mem, entry) == Some(ammo_type) {
            let field = entry.wrapping_add(offsets.ic_ammo_entry_value_off);
            return read_enc_u16(mem, field, offsets.cipher_u16);
        }
    }
    None
}

// ---------- Dynamic StatCipher & PE .rdata/.text auto-resolver ----------

fn parse_sar_imm8(win: &[u8]) -> Option<u8> {
    for w in win.windows(4) {
        if matches!(w[0], 0x48 | 0x49)
            && w[1] == 0xC1
            && (0xF8..=0xFF).contains(&w[2])
            && (1..=16).contains(&w[3])
        {
            return Some(w[3]);
        }
    }
    None
}

fn parse_rot32(win: &[u8]) -> Option<u8> {
    for w in win.windows(3) {
        if w[0] == 0xC1 && (0xC0..=0xCF).contains(&w[1]) && w[2] > 0 && w[2] < 32 {
            return Some(if w[1] < 0xC8 { w[2] } else { (32 - w[2]) & 31 });
        }
    }
    // 2-byte rotate by 1 (`rol r32, 1` = `D1 C0..C7`, `ror r32, 1` = `D1 C8..CF`),
    // avoiding `imm32` payloads inside an initial 7-byte `lea`/`add`.
    let body = win.get(7..).unwrap_or(win);
    for w in body.windows(2) {
        if w[0] == 0xD1 && (0xC0..=0xCF).contains(&w[1]) {
            return Some(if w[1] < 0xC8 { 1 } else { 31 });
        }
    }
    None
}

fn parse_rot16(win: &[u8]) -> Option<u8> {
    for i in 0..win.len().saturating_sub(2) {
        if win[i] == 0x66 {
            if win[i + 1] == 0xD1 && (0xC0..=0xCF).contains(&win[i + 2]) {
                return Some(if win[i + 2] < 0xC8 { 1 } else { 15 });
            }
            if i + 3 < win.len()
                && win[i + 1] == 0xC1
                && (0xC0..=0xCF).contains(&win[i + 2])
                && win[i + 3] > 0
                && win[i + 3] < 16
            {
                return Some(if win[i + 2] < 0xC8 { win[i + 3] } else { (16 - win[i + 3]) & 15 });
            }
        }
    }
    None
}

/// Byte length of an x86-64 `mov [mem]/reg, r32` (`[REX] 89 <modrm> [sib] [disp]`) instruction.
fn x64_store32_len(code: &[u8]) -> Option<usize> {
    let p = usize::from(!code.is_empty() && (0x40..=0x4F).contains(&code[0]));
    if code.len() < p + 2 || code[p] != 0x89 {
        return None;
    }
    let modrm = code[p + 1];
    let md = modrm >> 6;
    let rm = modrm & 7;
    let mut len = p + 2;
    match md {
        0 => {
            if rm == 5 {
                len += 4;
            } else if rm == 4 {
                let sib = *code.get(len)?;
                len += 1 + if (sib & 7) == 5 { 4 } else { 0 };
            }
        }
        1 => len += 1 + usize::from(rm == 4),
        2 => len += 4 + usize::from(rm == 4),
        _ => {}
    }
    (len <= code.len()).then_some(len)
}

/// Scans `.text` for an encoder (`key` followed closely by inverse 32-bit rotate + shadow store)
/// to extract `(ShadowOp, shadow_mask)`.
fn find_shadow_op32(text: &[u8], key: u32, decode_rot_left: u8) -> Option<(ShadowOp, u32)> {
    let enc_rol = (32 - decode_rot_left) & 31; // inverse of decode's rot_left is rol (32-r) / ror r
    let key_b = key.to_le_bytes();
    let neg_key_b = key.wrapping_neg().to_le_bytes();
    let mut pos = 0usize;
    while pos + 4 <= text.len() {
        let Some(rel) = text[pos..].windows(4).position(|w| w == key_b || w == neg_key_b) else {
            break;
        };
        let idx = pos + rel;
        let tail = &text[idx..(idx + 0x58).min(text.len())];
        // Find inverse rotate instruction (`C1 C0..C7 enc_rol` / `C1 C8..CF decode_rot_left`,
        // or 2-byte `D1` shift-by-1).
        for k in 0..tail.len().saturating_sub(14) {
            let rot_len = if tail[k] == 0xC1
                && ((matches!(tail[k + 1], 0xC0..=0xC7) && tail[k + 2] == enc_rol)
                    || (matches!(tail[k + 1], 0xC8..=0xCF) && tail[k + 2] == decode_rot_left))
            {
                3
            } else if tail[k] == 0xD1
                && ((matches!(tail[k + 1], 0xC0..=0xC7) && enc_rol == 1)
                    || (matches!(tail[k + 1], 0xC8..=0xCF) && decode_rot_left == 1))
            {
                2
            } else {
                continue;
            };
            let after = &tail[k + rot_len..(k + rot_len + 28).min(tail.len())];
            // Step past the raw `89` store instruction so ModR/M `0x05` (`[rip+disp32]`) is never mistaken for `add eax, imm32`.
            let Some(store_end) = x64_store32_len(after) else {
                continue;
            };
            let rest = &after[store_end..];
            for m in 0..rest.len().saturating_sub(5) {
                let rex_w = m > 0 && (rest[m - 1] & 0xF8) == 0x48;
                if rex_w {
                    continue;
                }
                // `05 imm32` (add eax, imm32)
                if rest[m] == 0x05 && m + 6 <= rest.len() && rest[m + 5..].contains(&0x89) {
                    let mask = u32_le(rest, m + 1);
                    if mask != 0 && mask != key {
                        return Some((ShadowOp::Add, mask));
                    }
                }
                // `81 C0..C7 imm32` (add r32, imm32) or `8D 8x imm32` (lea reg, [reg + imm32])
                if ((rest[m] == 0x81 && (0xC0..=0xC7).contains(&rest[m + 1]))
                    || (rest[m] == 0x8D && (rest[m + 1] & 0xC0) == 0x80))
                    && m + 7 <= rest.len()
                    && rest[m + 6..].contains(&0x89)
                {
                    let mask = u32_le(rest, m + 2);
                    if mask != 0 && mask != key {
                        return Some((ShadowOp::Add, mask));
                    }
                }
                // `35 imm32` (xor eax, imm32) or `81 F0..F7 imm32` (xor r32, imm32)
                if rest[m] == 0x35 && m + 6 <= rest.len() && rest[m + 5..].contains(&0x89) {
                    let mask = u32_le(rest, m + 1);
                    if mask != 0 && mask != key {
                        return Some((ShadowOp::Xor, mask));
                    }
                }
                if rest[m] == 0x81
                    && (0xF0..=0xF7).contains(&rest[m + 1])
                    && m + 7 <= rest.len()
                    && rest[m + 6..].contains(&0x89)
                {
                    let mask = u32_le(rest, m + 2);
                    if mask != 0 && mask != key {
                        return Some((ShadowOp::Xor, mask));
                    }
                }
            }
        }
        pos = idx + 1;
    }
    None
}

fn match_rot16_prefix(code: &[u8], enc_rol: u8, decode_rot_left: u8) -> Option<usize> {
    if code.len() < 3 || code[0] != 0x66 {
        return None;
    }
    let rex = usize::from((0x40..=0x47).contains(&code[1]));
    let op = *code.get(1 + rex)?;
    let modrm = *code.get(2 + rex)?;
    if op == 0xC1 && code.len() >= 4 + rex {
        let imm = code[3 + rex];
        if (matches!(modrm, 0xC0..=0xC7) && imm == enc_rol)
            || (matches!(modrm, 0xC8..=0xCF) && imm == decode_rot_left)
        {
            return Some(4 + rex);
        }
    } else if op == 0xD1
        && ((matches!(modrm, 0xC0..=0xC7) && enc_rol == 1)
            || (matches!(modrm, 0xC8..=0xCF) && decode_rot_left == 1))
    {
        return Some(3 + rex);
    }
    None
}

fn has_16bit_store(slice: &[u8]) -> bool {
    slice.windows(2).any(|w| w == [0x66, 0x89])
        || slice
            .windows(3)
            .any(|w| w[0] == 0x66 && (0x40..=0x4F).contains(&w[1]) && w[2] == 0x89)
}

/// Scans `.text` for a 16-bit encoder (`66 [REX] C1/D1` near `key`) to extract `(ShadowOp, shadow_mask)`.
fn find_shadow_op16(text: &[u8], key: u16, decode_rot_left: u8) -> Option<(ShadowOp, u16)> {
    let enc_rol = (16 - decode_rot_left) & 15;
    let key_b = key.to_le_bytes();
    let mut pos = 0usize;
    while pos + 2 <= text.len() {
        let Some(rel) = text[pos..].windows(2).position(|w| w == key_b) else {
            break;
        };
        let idx = pos + rel;
        let win_lo = idx.saturating_sub(0x30);
        let win = &text[win_lo..(idx + 0x78).min(text.len())];
        for k in 0..win.len().saturating_sub(14) {
            let Some(rot_len) = match_rot16_prefix(&win[k..], enc_rol, decode_rot_left) else {
                continue;
            };
            let pre = &win[k.saturating_sub(18)..k];
            let after = &win[k + rot_len..(k + rot_len + 28).min(win.len())];
            // Pattern A: `mov r32, imm16` (`B8..BF xx xx 00 00`) in `pre`,
            // followed by `66 89` (store raw) + `66 [41] 33` (xor) or `66 [41] 03` (add) + `66 89` (store shadow).
            let has_xor = after.windows(2).any(|w| w == [0x66, 0x33])
                || after.windows(3).any(|w| w == [0x66, 0x41, 0x33]);
            let has_add = after.windows(2).any(|w| w == [0x66, 0x03])
                || after.windows(3).any(|w| w == [0x66, 0x41, 0x03]);
            if has_xor || has_add {
                for m in (0..pre.len().saturating_sub(4)).rev() {
                    if (0xB8..=0xBF).contains(&pre[m]) && pre[m + 3] == 0 && pre[m + 4] == 0 {
                        let mask = u16::from_le_bytes([pre[m + 1], pre[m + 2]]);
                        if mask != 0 && mask != key {
                            let op = if has_xor { ShadowOp::Xor } else { ShadowOp::Add };
                            return Some((op, mask));
                        }
                    }
                }
            }
            // Pattern B: `66 [REX] 89` (store raw) + `66 [40..47] C1 C0..CF 08` (ror r16, 8) + `66 [REX] 89` (store shadow).
            for p in 2..after.len().saturating_sub(5) {
                let Some(ror8_len) = match_rot16_prefix(&after[p..], 8, 8) else {
                    continue;
                };
                if has_16bit_store(&after[..p]) && has_16bit_store(&after[p + ror8_len..]) {
                    return Some((ShadowOp::Ror8, 0));
                }
            }
        }
        pos = idx + 1;
    }
    None
}

/// Checks for a 32-bit reg-to-reg ALU instruction (`op1`/`op2` with `ModRM >= 0xC0`), ignoring
/// REX.W (`0x48`) pointer math and the `imm8` operands of `sar`/`rol`/`ror` (`C1 xx imm8`).
fn has_reg_alu32(slice: &[u8], op1: u8, op2: u8) -> bool {
    let mut i = 0usize;
    while i + 1 < slice.len() {
        if slice[i] == 0xC1 && (0xC0..=0xFF).contains(&slice[i + 1]) && i + 2 < slice.len() {
            i += 3;
            continue;
        }
        let b = slice[i];
        let rex_w = i > 0 && slice[i - 1] == 0x48;
        if !rex_w && (b == op1 || b == op2) && slice[i + 1] >= 0xC0 {
            return true;
        }
        i += 1;
    }
    false
}

/// Extracts `(CipherOp, key)` from a 32-bit obfuscated-stat decoder body (after its field `lea`/`add`).
fn parse_cipher32_value_op(body: &[u8], allow_small_mov_key: bool) -> Option<(CipherOp, u32)> {
    // 1. Immediate `xor reg, key` (`[41] 81 F0..F7 imm32`) -> Xor or SubXor (preceded by reg-reg `sub`).
    if let Some((pos, key)) = body.windows(6).enumerate().find_map(|(i, w)| {
        let rex_w = i > 0 && body[i - 1] == 0x48;
        (!rex_w && w[0] == 0x81 && (0xF0..=0xF7).contains(&w[1])).then(|| (i, u32_le(w, 2)))
    }) {
        let op = if has_reg_alu32(&body[..pos], 0x29, 0x2B) {
            CipherOp::SubXor
        } else {
            CipherOp::Xor
        };
        return Some((op, key));
    }
    // 2. Immediate `sub reg, key` (`[41] 81 E8..EF imm32`) -> XorSub.
    if let Some((_, key)) = body.windows(6).enumerate().find_map(|(i, w)| {
        let rex_w = i > 0 && body[i - 1] == 0x48;
        (!rex_w && w[0] == 0x81 && (0xE8..=0xEF).contains(&w[1])).then(|| (i, u32_le(w, 2)))
    }) {
        return Some((CipherOp::XorSub, key));
    }
    // 3. `mov r32, key` (`[41] B8..BF imm32`) + reg-reg `add` -> Add, or `xor` + `sub` -> XorSub.
    body.windows(5).enumerate().find_map(|(i, w)| {
        let rex_w = i > 0 && body[i - 1] == 0x48;
        if rex_w || !(0xB8..=0xBF).contains(&w[0]) {
            return None;
        }
        let k = u32_le(w, 1);
        if k == 0 || (!allow_small_mov_key && k <= 0xFFFF) {
            return None;
        }
        let tail = &body[i + 5..];
        let head = &body[..i];
        if has_reg_alu32(tail, 0x01, 0x03) || has_reg_alu32(head, 0x01, 0x03) {
            Some((CipherOp::Add, k))
        } else if (has_reg_alu32(tail, 0x31, 0x33) || has_reg_alu32(head, 0x31, 0x33))
            && (has_reg_alu32(tail, 0x29, 0x2B) || has_reg_alu32(head, 0x29, 0x2B))
        {
            Some((CipherOp::XorSub, k))
        } else {
            None
        }
    })
}

/// Checks if `.text` contains `lea r64, [rcx + disp]` (`48/4C 8D modrm disp32`) near `key`.
fn has_lea_rcx_with_key(text: &[u8], disp: u64, key: u32) -> bool {
    let disp_b = (disp as u32).to_le_bytes();
    let key_b = key.to_le_bytes();
    text.windows(7).enumerate().any(|(i, w)| {
        matches!(w[0], 0x48 | 0x4C)
            && w[1] == 0x8D
            && (w[2] & 0xC7) == 0x81
            && w[3..7] == disp_b
            && text[i..(i + 0x28).min(text.len())]
                .windows(4)
                .any(|k| k == key_b)
    })
}

fn resolve_avatar_handle_via_typeinfo(text: &[u8], text_va: u64, ti_rva: u64) -> Option<u64> {
    let xrefs = collect_rip_lea_xrefs(text, text_va, &[ti_rva]);
    let mut found = None;
    for &x in xrefs.get(&ti_rva)? {
        let win_lo = x.saturating_sub(0x80);
        let win = &text[win_lo..x];
        if win.len() < 16 {
            continue;
        }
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
                    matches!(
                        w,
                        [0x49, 0x8B, 0x48, 0x08] | [0x48, 0x8B, 0x53, 0x08] | [0x48, 0x8B, 0x49, 0x08]
                    )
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

/// Resolves all [`VitalsOffsets`] fields and dynamic [`StatCipher32`]/[`StatCipher16`] parameters
/// directly from PE `.rdata`/`.text` anchors without trusting any hardcoded offsets or vtable RVAs.
/// Returns `None` (fail-closed) if any single anchor or cipher cannot be uniquely resolved.
pub fn resolve_vitals_offsets_from_pe_bytes(
    pe: &[u8],
    intern_table_rva: u64,
) -> Option<VitalsOffsets> {
    if intern_table_rva == 0 {
        return None;
    }
    let (text_va, text) = find_pe_section_slice(pe, b".text")?;
    let (rdata_va, rdata) = find_pe_section_slice(pe, b".rdata")?;

    // 1. PowerSuit::GetEnergy -> suit_delegation_handle, suit_delegation_flag, suit_energy, cipher_f32
    let h_energy = scan_pattern(
        text,
        "48 8B 81 ? ? 00 00 48 8B 10 48 85 D2 74 ? 80 B9 ? ? 00 00 00 74 ? 48 8B 02 48 8B CA 48 FF A0 ? ? 00 00",
    )?;
    let suit_delegation_handle_off = u32_le(text, h_energy + 3) as u64;
    let suit_delegation_flag_off = u32_le(text, h_energy + 17) as u64;
    let e_tail = &text[h_energy + 37..(h_energy + 96).min(text.len())];
    let e_lea_ok = e_tail.len() >= 28
        && ((matches!(e_tail[0], 0x48 | 0x4C) && e_tail[1] == 0x8D && (e_tail[2] & 0xC7) == 0x81)
            || e_tail[0..3] == [0x48, 0x81, 0xC1]);
    if !e_lea_ok {
        return None;
    }
    let suit_energy_off = u32_le(e_tail, 3) as u64;
    let f32_addr_shift = parse_sar_imm8(e_tail)?;
    let f32_rot_left = parse_rot32(e_tail)?;
    let (f32_value_op, f32_key) = parse_cipher32_value_op(&e_tail[7..], true)?;
    let (f32_shadow_op, f32_shadow_mask) = find_shadow_op32(text, f32_key, f32_rot_left)?;
    let cipher_f32 = StatCipher32 {
        addr_shift: f32_addr_shift,
        rot_left: f32_rot_left,
        value_op: f32_value_op,
        key: f32_key,
        shadow_op: f32_shadow_op,
        shadow_mask: f32_shadow_mask,
    };

    // 2. Avatar::SetHealth -> avatar_hp_off, avatar_dead_off, cipher_i32
    let h_hp_anchor = scan_pattern(
        text,
        "0F 8F ? ? 00 00 85 D2 0F 8E ? ? 00 00 4C 89 ? 24",
    )?;
    let hp_pre = &text[h_hp_anchor.saturating_sub(0x48)..h_hp_anchor];
    let (hp_lea_idx, avatar_hp_off) = hp_pre
        .windows(7)
        .enumerate()
        .find_map(|(i, w)| {
            if matches!(w[0], 0x48 | 0x4C) && w[1] == 0x8D && (w[2] & 0xC7) == 0x81 {
                let d = u32_le(w, 3) as u64;
                (0x300..=0x900).contains(&d).then_some((i, d))
            } else {
                None
            }
        })?;
    let hp_body = &hp_pre[hp_lea_idx + 7..];
    let i32_addr_shift = parse_sar_imm8(hp_body)?;
    let i32_rot_left = parse_rot32(hp_body)?;
    let (i32_value_op, i32_key) = parse_cipher32_value_op(hp_body, false)?;
    let (i32_shadow_op, i32_shadow_mask) = find_shadow_op32(text, i32_key, i32_rot_left)?;
    let cipher_i32 = StatCipher32 {
        addr_shift: i32_addr_shift,
        rot_left: i32_rot_left,
        value_op: i32_value_op,
        key: i32_key,
        shadow_op: i32_shadow_op,
        shadow_mask: i32_shadow_mask,
    };
    let hp_post = &text[h_hp_anchor..(h_hp_anchor + 0x1A0).min(text.len())];
    let avatar_dead_off = hp_post
        .windows(7)
        .find_map(|w| {
            if w[0] == 0x80 && w[1] == 0xBB && w[6] == 0x00 {
                let d = u32_le(w, 2) as u64;
                (d > avatar_hp_off && d <= avatar_hp_off + 0x20).then_some(d)
            } else {
                None
            }
        })?;

    // 3. Avatar::GetBaseMaxHealth (verified getter at avatar_hp_off - 0x38 with cipher_i32.key)
    let cand_max_hp = avatar_hp_off.checked_sub(0x38)?;
    if !has_lea_rcx_with_key(text, cand_max_hp, i32_key) {
        return None;
    }
    let avatar_base_max_hp_off = cand_max_hp;

    // 4. DamageController::GetMaxShield -> dc_shield_off (mMaxShield - 0x18, verified with cipher_i32.key)
    let mut dc_shield_off: Option<u64> = None;
    let mut search_pos = 0usize;
    while search_pos < text.len() {
        let Some(rel) = scan_pattern(
            &text[search_pos..],
            "48 83 B9 E0 01 00 00 00 74 ? E8 ? ? ? ? 48 8B 08 48 8B",
        ) else {
            break;
        };
        let hit = search_pos + rel;
        let pre = &text[hit.saturating_sub(0x40)..hit];
        // GetMaxShield loads `dc_owner = [rcx + 0x28]` (`48 8B 49 28`) and `mMaxShield` (`4C 8D 81 <disp>`).
        if pre.windows(4).any(|w| w == [0x48, 0x8B, 0x49, 0x28])
            && pre.windows(4).any(|w| w == i32_key.to_le_bytes())
        {
            if let Some(m_max_shield) = pre.windows(7).find_map(|w| {
                if matches!(w[0], 0x48 | 0x4C) && w[1] == 0x8D && (w[2] & 0xC7) == 0x81 {
                    let d = u32_le(w, 3) as u64;
                    (0x1800..=0x2200).contains(&d).then_some(d)
                } else {
                    None
                }
            }) {
                let shield_cand = m_max_shield.checked_sub(0x18)?;
                // Verify shield_cand actually appears in a `GetShield` getter with cipher_i32.key!
                if has_lea_rcx_with_key(text, shield_cand, i32_key) {
                    dc_shield_off = Some(shield_cand);
                    break;
                }
            }
        }
        search_pos = hit + 1;
    }
    let dc_shield_off = dc_shield_off?;

    // 5. Avatar::IsFriendlyTo -> avatar_faction_off
    let h_fac = scan_pattern(
        text,
        "48 83 EC 28 48 85 D2 74 ? 8B 81 ? ? 00 00 85 C0 74 ? 3B 82 ? ? 00 00 74 ?",
    )?;
    let avatar_faction_off = u32_le(text, h_fac + 11) as u64;
    if u32_le(text, h_fac + 21) as u64 != avatar_faction_off {
        return None;
    }

    // 6. Avatar -> DamageController & InventoryController handle offsets + DC::IsInvulnerable / IsInPreDeath + Decoration::GetHealth
    let s_dc = find_unique_cstr_rva(rdata, rdata_va, b"DamageController")?;
    let s_lic = find_unique_cstr_rva(rdata, rdata_va, b"LotusInventoryController")?;
    let s_destr = find_unique_cstr_rva(rdata, rdata_va, b"DestructibleDecoration")?;
    let cls_xrefs = collect_rip_lea_xrefs(text, text_va, &[s_dc, s_lic, s_destr]);
    let dc_reg = cls_xrefs.get(&s_dc).filter(|v| v.len() == 1)?[0];
    let lic_reg = cls_xrefs.get(&s_lic).filter(|v| v.len() == 1)?[0];
    let destr_reg = cls_xrefs.get(&s_destr).filter(|v| v.len() == 1)?[0];
    let destr_vt_rva =
        resolve_class_vtable_from_registration(text, text_va, rdata_va, rdata.len(), destr_reg)?;
    let destr_vt_off = usize::try_from(destr_vt_rva.checked_sub(rdata_va)?).ok()?;
    let read_vtable_fn_off = |slot: usize| -> Option<usize> {
        let p = destr_vt_off.checked_add(slot * 8)?;
        if p + 8 > rdata.len() {
            return None;
        }
        let fn_rva = u64::from_le_bytes(rdata[p..p + 8].try_into().ok()?)
            .checked_sub(PE_DEFAULT_IMAGE_BASE)?;
        let fn_off = usize::try_from(fn_rva.checked_sub(text_va)?).ok()?;
        (fn_off < text.len()).then_some(fn_off)
    };
    let i32_key_b = i32_key.to_le_bytes();
    let mut decoration_hp_off: Option<u64> = None;
    for slot in 0..160usize {
        let Some(fn_off) = read_vtable_fn_off(slot) else {
            break;
        };
        if fn_off + 20 > text.len() {
            break;
        }
        let fn_win = &text[fn_off..(fn_off + 0x24).min(text.len())];
        if !fn_win.contains(&0xC3)
            || parse_sar_imm8(fn_win) != Some(i32_addr_shift)
            || parse_rot32(fn_win) != Some(i32_rot_left)
            || !fn_win.windows(4).any(|w| w == i32_key_b)
        {
            continue;
        }
        let disp = fn_win.windows(7).find_map(|w| {
            let ok = (w[0] == 0x48 && w[1] == 0x81 && w[2] == 0xC1)
                || (matches!(w[0], 0x48 | 0x4C) && w[1] == 0x8D && (w[2] & 0xC7) == 0x81);
            ok.then(|| u32_le(w, 3) as u64)
                .filter(|&d| (0x300..=0x1000).contains(&d))
        });
        if disp.is_some() {
            decoration_hp_off = disp;
            break;
        }
    }
    let decoration_hp_off = decoration_hp_off?;
    let mut decoration_invuln_off: Option<u64> = None;
    for slot in 140..220usize {
        let Some(fn_off) = read_vtable_fn_off(slot) else {
            break;
        };
        let fn_win = &text[fn_off..(fn_off + 0x60).min(text.len())];
        if !fn_win
            .windows(8)
            .any(|w| w == [0x48, 0x83, 0xB9, 0xE0, 0x01, 0x00, 0x00, 0x00])
        {
            continue;
        }
        decoration_invuln_off = fn_win.windows(7).find_map(|w| {
            if w[0] == 0x80 && (0xB8..=0xBF).contains(&w[1]) && w[6] == 0x00 {
                let d = u32_le(w, 2) as u64;
                (d > decoration_hp_off && d <= decoration_hp_off + 0x20).then_some(d)
            } else {
                None
            }
        });
        if decoration_invuln_off.is_some() {
            break;
        }
    }
    let decoration_invuln_off = decoration_invuln_off?;
    let (dc_ti, _) = resolve_class_typeinfo_from_registration(text, text_va, dc_reg)?;
    let (_, lic_parent_ti) = resolve_class_typeinfo_from_registration(text, text_va, lic_reg)?;
    let lic_parent_ti = lic_parent_ti?;
    let avatar_damage_ctrl_handle_off = resolve_avatar_handle_via_typeinfo(text, text_va, dc_ti)?;
    let avatar_inventory_ctrl_handle_off =
        resolve_avatar_handle_via_typeinfo(text, text_va, lic_parent_ti)?;

    // `DamageController::IsInvulnerable`: checks `mInvulnerable`, `mDamageMultiplier == 0`,
    // then `vslot1` (`HasPreDeath`, static flag true on live Ambulas/Bursas) and `vslot2`
    // (`IsInPreDeath`, runtime downed/hackable flag). Follow `vslot2` so live Ambulas/Bursas stay targetable.
    let h_invuln = scan_pattern(
        text,
        "40 53 48 83 EC 20 80 B9 ? ? 00 00 00 48 8B D9 75 ? 0F 57 C0 0F 2E 81 ? ? 00 00 74 ? 48 8B 01 FF 90 ? ? 00 00 84 C0 74 ? 48 8B 03 48 8B CB FF 90 ? ? 00 00 84 C0 74 ?",
    )?;
    let dc_invulnerable_off = u32_le(text, h_invuln + 8) as u64;
    let dc_dmg_mult_off = u32_le(text, h_invuln + 24) as u64;
    let dc_predeath_vslot = u32_le(text, h_invuln + 51) as usize;
    let dc_vt_rva =
        resolve_class_vtable_from_registration(text, text_va, rdata_va, rdata.len(), dc_reg)?;
    let dc_vt_off = usize::try_from(dc_vt_rva.checked_sub(rdata_va)?).ok()?;
    let slot_pos = dc_vt_off.checked_add(dc_predeath_vslot)?;
    if slot_pos + 8 > rdata.len() {
        return None;
    }
    let predeath_va = u64::from_le_bytes(rdata[slot_pos..slot_pos + 8].try_into().ok()?);
    let predeath_rva = predeath_va.checked_sub(PE_DEFAULT_IMAGE_BASE)?;
    let predeath_off = usize::try_from(predeath_rva.checked_sub(text_va)?).ok()?;
    let predeath_win = &text[predeath_off..(predeath_off + 0x30).min(text.len())];
    let dc_is_predeath_off = predeath_win
        .windows(7)
        .find_map(|w| {
            if w[0] == 0x80 && w[1] == 0xB9 && w[6] == 0x00 {
                let d = u32_le(w, 2) as u64;
                (0x1000..=0x2200).contains(&d).then_some(d)
            } else {
                None
            }
        })?;

    // 7. InventoryController: channel slot, weapons array, PowerSuit handle, unified ReserveAmmo + delegation flag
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
        "48 8B 81 ? ? 00 00 48 8B F1 49 8B D8 48 8B FA 48 8B 08 48 85 C9 74 ? 48 8B 01 FF 90 ? ? 00 00",
    )?;
    let ic_power_suit_handle_off = u32_le(text, h_ps + 3) as u64;

    let h_res = scan_pattern(
        text,
        "44 8B 89 ? ? 00 00 48 B8 93 24 49 92 24 49 92 24 4C 8B D2 45 33 C0 49 F7 E1 4C 2B CA 49 D1 E9 4C 03 CA 49 C1 E9 05",
    )?;
    let res_win = &text[h_res..(h_res + 0x80).min(text.len())];
    let ic_ammo_len_off = u32_le(res_win, 3) as u64;
    let ic_ammo_entries_off = res_win
        .windows(7)
        .find_map(|w| {
            if w[0] == 0x4C && w[1] == 0x8B && w[2] == 0x91 {
                Some(u32_le(w, 3) as u64)
            } else {
                None
            }
        })?;
    if ic_ammo_len_off != ic_ammo_entries_off + 8 {
        return None;
    }
    let ic_ammo_entry_stride = res_win
        .windows(4)
        .find_map(|w| (w[0] == 0x48 && w[1] == 0x83 && w[2] == 0xC1).then_some(w[3] as u64))
        .filter(|&s| s >= 0x10 && s <= 0x100)?;
    let ic_ammo_entry_value_off = res_win
        .windows(8)
        .find_map(|w| {
            if w[0] == 0x49
                && w[1] == 0x6B
                && w[2] == 0xC8
                && w[3] as u64 == ic_ammo_entry_stride
                && w[4] == 0x48
                && w[5] == 0x83
                && w[6] == 0xC1
            {
                Some(w[7] as u64)
            } else {
                None
            }
        })?;

    let reserve_fn_rva = text_va + h_res as u64;
    let mut ic_delegation_flag_off: Option<u64> = None;
    if text.len() >= 5 {
        for idx in 0..=text.len() - 5 {
            if matches!(text[idx], 0xE8 | 0xE9) {
                let rel = i32_le(text, idx + 1);
                if (text_va + (idx + 5) as u64).checked_add_signed(rel as i64)
                    == Some(reserve_fn_rva)
                {
                    let win = &text[idx.saturating_sub(0x80)..idx];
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

    // 8. LotusWeapon: clip ammo (enc + plain + cipher_u16), behaviors & active_behavior, state & Incarnon
    let h_clip = scan_pattern(
        text,
        "F6 43 21 07 75 ? 48 85 C0 74 ? 48 8B 08 48 8B 91 ? ? 00 00 48 8B C8 FF D2 84 C0 75 ? F6 43 21 11 74 ?",
    )?;
    let clip_tail = &text[h_clip + 36..(h_clip + 110).min(text.len())];
    if clip_tail.len() < 40 || clip_tail[0] != 0x48 || clip_tail[1] != 0x8D || !matches!(clip_tail[2], 0x83 | 0x8B) {
        return None;
    }
    let weapon_ammo_in_clip_enc_off = u32_le(clip_tail, 3) as u64;
    let u16_addr_shift = parse_sar_imm8(clip_tail)?;
    let u16_rot_left = parse_rot16(clip_tail)?;
    let u16_key = clip_tail[7..].windows(5).find_map(|w| {
        ((0xB8..=0xBF).contains(&w[0]) && w[3] == 0 && w[4] == 0)
            .then(|| u16::from_le_bytes([w[1], w[2]]))
    })?;
    let clip_ops = &clip_tail[7..];
    let pos_op16 = |op1: u8, op2: u8| {
        clip_ops
            .windows(2)
            .position(|w| w[0] == 0x66 && (w[1] == op1 || w[1] == op2))
            .or_else(|| {
                clip_ops
                    .windows(3)
                    .position(|w| w[0] == 0x66 && (0x40..=0x4F).contains(&w[1]) && (w[2] == op1 || w[2] == op2))
            })
    };
    let u16_value_op = if pos_op16(0x01, 0x03).is_some() {
        CipherOp::Add
    } else {
        match (pos_op16(0x31, 0x33), pos_op16(0x29, 0x2B)) {
            (Some(px), Some(ps)) => {
                if px < ps {
                    CipherOp::XorSub
                } else {
                    CipherOp::SubXor
                }
            }
            (Some(_), None) => CipherOp::Xor,
            _ => return None,
        }
    };
    let (u16_shadow_op, u16_shadow_mask) = find_shadow_op16(text, u16_key, u16_rot_left)?;
    let cipher_u16 = StatCipher16 {
        addr_shift: u16_addr_shift,
        rot_left: u16_rot_left,
        value_op: u16_value_op,
        key: u16_key,
        shadow_op: u16_shadow_op,
        shadow_mask: u16_shadow_mask,
    };
    let weapon_ammo_in_clip_plain_off = clip_tail
        .windows(7)
        .find_map(|w| {
            (w[0] == 0x0F && w[1] == 0xB7 && w[2] == 0x83)
                .then(|| u32_le(w, 3) as u64)
                .filter(|&d| (0x400..=0x900).contains(&d))
        })?;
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
    if state_fn_off + 7 > text.len() || &text[state_fn_off..state_fn_off + 3] != [0x0F, 0xB6, 0x81]
    {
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
        dc_dmg_mult_off,
        dc_invulnerable_off,
        dc_is_predeath_off,
        ic_channel_slot_off,
        ic_weapons_array_off,
        ic_ammo_entries_off,
        ic_ammo_entry_stride,
        ic_ammo_entry_value_off,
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
        decoration_hp_off,
        decoration_invuln_off,
        cipher_i32,
        cipher_f32,
        cipher_u16,
    };
    resolved.is_verified().then_some(resolved)
}

/// Strict SHA-256 invalidation gate for [`VitalsOffsets`].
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

/// Resolves the build-randomized `Obfuscated<u32>` cipher (used by `GameRules::mMissionVars`)
/// directly from PE `.rdata`/`.text` anchored on `", but uploaded XP is "`.
pub fn resolve_u32_cipher_from_pe_bytes(pe: &[u8]) -> Option<StatCipher32> {
    let (text_va, text) = find_pe_section_slice(pe, b".text")?;
    let (rdata_va, rdata) = find_pe_section_slice(pe, b".rdata")?;
    let anchor = find_unique_cstr_rva(rdata, rdata_va, b", but uploaded XP is \0")?;
    let xrefs = collect_rip_lea_xrefs(text, text_va, &[anchor]);
    let &x = xrefs.get(&anchor)?.first()?;

    let addr_shift = parse_sar_imm8(&text[x.saturating_sub(0x180)..x])?;
    let dec_win = text.get(x..(x + 0x120).min(text.len()))?;
    // Locate the first 32-bit rotate in the decode block following the log string.
    let (rot_pos, rot_left) = (0..dec_win.len().saturating_sub(12)).find_map(|i| {
        let w = &dec_win[i..];
        if w[0] == 0xC1 && (0xC0..=0xCF).contains(&w[1]) && w[2] > 0 && w[2] < 32 {
            let r = if w[1] < 0xC8 { w[2] } else { (32 - w[2]) & 31 };
            Some((i, r))
        } else if w[0] == 0xD1 && (0xC0..=0xCF).contains(&w[1]) {
            Some((i, if w[1] < 0xC8 { 1 } else { 31 }))
        } else {
            None
        }
    })?;
    let body = &dec_win[rot_pos..(rot_pos + 24).min(dec_win.len())];
    let (value_op, key) = parse_cipher32_value_op(body, false).or_else(|| {
        // Handle short `eax` immediate encodings (`35 imm32` = xor eax, `2D imm32` = sub eax).
        for (i, w) in body.windows(5).enumerate() {
            let rex_w = i > 0 && body[i - 1] == 0x48;
            if rex_w {
                continue;
            }
            if w[0] == 0x35 {
                let op = if has_reg_alu32(&body[..i], 0x29, 0x2B) {
                    CipherOp::SubXor
                } else {
                    CipherOp::Xor
                };
                return Some((op, u32_le(w, 1)));
            }
            if w[0] == 0x2D {
                return Some((CipherOp::XorSub, u32_le(w, 1)));
            }
        }
        None
    })?;
    let (shadow_op, shadow_mask) = find_shadow_op32(text, key, rot_left)?;
    let cipher = StatCipher32 {
        addr_shift,
        rot_left,
        value_op,
        key,
        shadow_op,
        shadow_mask,
    };
    cipher.is_valid().then_some(cipher)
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
            let (raw, shadow) = DEFAULT_CIPHER_I32.encode_u32(val as u32, field_addr);
            self.write_u32(field_addr - 4, shadow);
            self.write_u32(field_addr, raw);
        }
        fn write_enc_f32(&mut self, field_addr: u64, val: f32) {
            let (raw, shadow) = DEFAULT_CIPHER_F32.encode_u32(val.to_bits(), field_addr);
            self.write_u32(field_addr - 4, shadow);
            self.write_u32(field_addr, raw);
        }
        fn write_enc_u16(&mut self, field_addr: u64, val: u16) {
            let (raw, shadow) = DEFAULT_CIPHER_U16.encode_u16(val, field_addr);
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
    fn stat_ciphers_support_both_xor_and_add_encodings_and_reject_bad_shadow() {
        // Legacy XOR/XOR build cipher (previous build dae10020...): Paris probe bytes.
        let legacy_u16 = StatCipher16 {
            addr_shift: 3,
            rot_left: 1,
            value_op: CipherOp::Xor,
            key: 0x810B,
            shadow_op: ShadowOp::Xor,
            shadow_mask: 0xE85E,
        };
        let field = 0x282F_0B96_45A_u64;
        assert_eq!(legacy_u16.decode_u16(0x56E4, 0xBEBA, field), Some(72));
        assert_eq!(legacy_u16.decode_u16(0xD6E3, 0x3EBD, field), Some(71));
        assert_eq!(legacy_u16.decode_u16(0x56E4, 0xBEBB, field), None);

        // Current build Add/Add i32, Xor/Add f32, Add/Xor u16 ciphers.
        let hp_addr = 0x0000_0282_4DB3_21AC_u64;
        let (raw_hp, sh_hp) = DEFAULT_CIPHER_I32.encode_u32(64, hp_addr);
        assert_eq!(decode_enc_i32(raw_hp, sh_hp, hp_addr), Some(64));
        assert_eq!(decode_enc_i32(raw_hp, sh_hp ^ 1, hp_addr), None);

        let energy_addr = 0x0000_0282_4DB1_1988_u64;
        let (raw_e, sh_e) = DEFAULT_CIPHER_F32.encode_u32(85.0_f32.to_bits(), energy_addr);
        assert_eq!(decode_enc_f32(raw_e, sh_e, energy_addr), Some(85.0));
        assert_eq!(decode_enc_f32(raw_e, sh_e ^ 2, energy_addr), None);

        let (raw_nan, sh_nan) = DEFAULT_CIPHER_F32.encode_u32(f32::NAN.to_bits(), energy_addr);
        assert_eq!(decode_enc_f32(raw_nan, sh_nan, energy_addr), None);

        let (raw_u16, sh_u16) = DEFAULT_CIPHER_U16.encode_u16(71, field);
        assert_eq!(decode_enc_u16(raw_u16, sh_u16, field), Some(71));
        assert_eq!(decode_enc_u16(raw_u16, sh_u16 ^ 1, field), None);

        // Regression: `mov [rip+disp32], eax` (`89 05 ...`) must not fool `find_shadow_op32` into reading disp32 as `05 imm32`.
        let mut encoder = Vec::new();
        encoder.extend_from_slice(&DEFAULT_CIPHER_I32.key.wrapping_neg().to_le_bytes());
        encoder.extend_from_slice(&[0xC1, 0xC8, DEFAULT_CIPHER_I32.rot_left]); // ror eax, rot_left
        encoder.extend_from_slice(&[0x89, 0x05, 0x63, 0x8A, 0x8E, 0x02]); // mov [rip+0x028E8A63], eax
        encoder.push(0x05);
        encoder.extend_from_slice(&DEFAULT_CIPHER_I32.shadow_mask.to_le_bytes()); // add eax, shadow_mask
        encoder.extend_from_slice(&[0x89, 0x05, 0x54, 0x8A, 0x8E, 0x02, 0xC3]);
        assert_eq!(
            find_shadow_op32(&encoder, DEFAULT_CIPHER_I32.key, DEFAULT_CIPHER_I32.rot_left),
            Some((ShadowOp::Add, DEFAULT_CIPHER_I32.shadow_mask))
        );

        // Cover SubXor, XorSub, and Ror8 roundtrips + x64 instruction patterns (D1, 81 C0..C7, 41 81 F1, 66 C1 C8 08).
        let sub_xor = StatCipher32 {
            addr_shift: 3,
            rot_left: 3,
            value_op: CipherOp::SubXor,
            key: 0x84BA_E772,
            shadow_op: ShadowOp::Add,
            shadow_mask: 0xCF9F_1732,
        };
        let (raw_sx, sh_sx) = sub_xor.encode_u32(420, hp_addr);
        assert_eq!(sub_xor.decode_i32(raw_sx, sh_sx, hp_addr), Some(420));
        assert_eq!(sub_xor.decode_i32(raw_sx, sh_sx ^ 1, hp_addr), None);

        let xor_sub16 = StatCipher16 {
            addr_shift: 4,
            rot_left: 12,
            value_op: CipherOp::XorSub,
            key: 0x6F0B,
            shadow_op: ShadowOp::Ror8,
            shadow_mask: 0,
        };
        let (raw_xs, sh_xs) = xor_sub16.encode_u16(90, field);
        assert!(xor_sub16.is_valid());
        assert_eq!(xor_sub16.decode_u16(raw_xs, sh_xs, field), Some(90));
        assert_eq!(xor_sub16.decode_u16(raw_xs, sh_xs ^ 1, field), None);

        // `SubXor` decoder: `sar rdi, 3; rol r9d, 3; sub r9d, edi; xor r9d, 0x84BAE772`
        let sub_xor_dec = [
            0x48, 0xC1, 0xFF, 0x03, 0x41, 0xC1, 0xC1, 0x03, 0x44, 0x2B, 0xCF, 0x41, 0x81, 0xF1,
            0x72, 0xE7, 0xBA, 0x84,
        ];
        assert_eq!(parse_rot32(&sub_xor_dec), Some(3));
        assert_eq!(
            parse_cipher32_value_op(&sub_xor_dec, false),
            Some((CipherOp::SubXor, 0x84BA_E772))
        );

        // `D1 C2` (`rol edx, 1`) + `D1 C9` (`ror ecx, 1`) + `35` shadow xor
        let rol1_dec = [
            0x48, 0x81, 0xC1, 0xC8, 0x39, 0x00, 0x00, 0xB8, 0x20, 0xA2, 0x98, 0x82, 0x8B, 0x11,
            0x48, 0xC1, 0xF9, 0x05, 0x2B, 0xC1, 0xD1, 0xC2, 0x03, 0xD0,
        ];
        assert_eq!(parse_rot32(&rol1_dec), Some(1));
        assert_eq!(
            parse_cipher32_value_op(&rol1_dec[7..], true),
            Some((CipherOp::Add, 0x8298_A220))
        );
        let enc_ror1 = [
            0x20, 0xA2, 0x98, 0x82, 0x2B, 0xC8, 0xD1, 0xC9, 0x89, 0x0B, 0x35, 0x47, 0xE0, 0x4D,
            0x7B, 0x89, 0x43, 0xFC, 0xC3, 0x90, 0x90, 0x90,
        ];
        assert_eq!(
            find_shadow_op32(&enc_ror1, 0x8298_A220, 1),
            Some((ShadowOp::Xor, 0x7B4D_E047))
        );

        // `ShadowOp::Ror8` 16-bit encoder: `mov eax, 0x6F0B ... ror ax, 12; mov [rsi], ax; ror ax, 8; mov [rsi-2], ax`
        let enc_ror8_16 = [
            0x0B, 0x6F, 0x66, 0xC1, 0xC8, 0x0C, 0x66, 0x89, 0x06, 0x66, 0xC1, 0xC8, 0x08, 0x66,
            0x89, 0x46, 0xFE,
        ];
        assert_eq!(find_shadow_op16(&enc_ror8_16, 0x6F0B, 12), Some((ShadowOp::Ror8, 0)));
    }

    fn build_full_fixture() -> (FakeMem, u64, u64) {
        let mut mem = FakeMem::new();
        let o = DEFAULT_VITALS_OFFSETS;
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
        let ammo_entries = 0x0000_0282_5000_0400_u64;

        mem.write_u64(base + STATIC_INTERN_TABLE_RVA, intern_table);
        mem.install_type_info(intern_table, bucket_base, ti_tenno, 0, 0x00, "TennoAvatar");
        mem.install_type_info(intern_table, bucket_base, ti_dc_base, 0, 0x20, "DamageController");
        mem.install_type_info(intern_table, bucket_base, ti_dc_tenno, ti_dc_base, 0x40, "TennoDamageController");
        mem.install_type_info(intern_table, bucket_base, ti_ic, 0, 0x80, "LotusInventoryController");
        mem.install_type_info(intern_table, bucket_base, ti_suit, 0, 0xC0, "PowerSuit");
        mem.install_type_info(intern_table, bucket_base, ti_weapon, 0, 0xE0, "LotusWeapon");

        // Avatar
        mem.write_u64(avatar, base + 0x111_1110);
        mem.write_u64(avatar + 0x08, ti_tenno);
        mem.write_enc_i32(avatar + o.avatar_hp_off, 64);
        mem.write_enc_i32(avatar + o.avatar_base_max_hp_off, 270);
        mem.write_u8(avatar + o.avatar_dead_off, 0);
        mem.write_u64(avatar + o.avatar_damage_ctrl_handle_off, dc_h);
        mem.write_u64(dc_h, dc);
        mem.write_u64(avatar + o.avatar_inventory_ctrl_handle_off, ic_h);
        mem.write_u64(ic_h, ic);

        // TennoDamageController (inherits DamageController)
        mem.write_u64(dc, base + 0x222_2220);
        mem.write_u64(dc + 0x08, ti_dc_tenno);
        mem.write_u64(dc + o.dc_owner_off, avatar);
        mem.write_enc_i32(dc + o.dc_shield_off, 300);

        // LotusInventoryController (unified 0x38-byte ammo entries array)
        mem.write_u64(ic, base + 0x333_3330);
        mem.write_u64(ic + 0x08, ti_ic);
        mem.write_u64(ic + o.ic_power_suit_handle_off, suit_h);
        mem.write_u64(suit_h, suit);
        mem.write_u8(ic + o.ic_channel_slot_off, 1);
        mem.write_u8(ic + o.ic_delegation_flag_off, 0);
        mem.write_u64(ic + o.ic_weapons_array_off + 8, weap_h);
        mem.write_u64(weap_h, weap);
        mem.write_u64(ic + o.ic_ammo_entries_off, ammo_entries);
        mem.write_u32(ic + o.ic_ammo_entries_off + 8, (o.ic_ammo_entry_stride * 2) as u32);
        let entry1 = ammo_entries + o.ic_ammo_entry_stride;
        mem.write_u64(entry1, ammo_type);
        mem.write_enc_u16(entry1 + o.ic_ammo_entry_value_off, 71);

        // PowerSuit
        mem.write_u64(suit, base + 0x444_4440);
        mem.write_u64(suit + 0x08, ti_suit);
        mem.write_u64(suit + o.suit_owner_handle_off, owner_h);
        mem.write_u64(owner_h, avatar);
        mem.write_u8(suit + o.suit_delegation_flag_off, 0);
        mem.write_enc_f32(suit + o.suit_energy_off, 85.0);

        // LotusWeapon
        mem.write_u64(weap, base + 0x555_5550);
        mem.write_u64(weap + 0x08, ti_weapon);
        mem.write_u16(weap + o.weapon_clip_size_off, 30);
        mem.write_enc_u16(weap + o.weapon_ammo_in_clip_enc_off, 18);
        mem.write_u64(weap + o.weapon_behaviors_off, records);
        mem.write_u32(weap + o.weapon_behaviors_off + 8, 0x60);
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
        let o = DEFAULT_VITALS_OFFSETS;
        mem.write_u8(0x0000_0282_4DB0_DF90 + o.suit_delegation_flag_off, 1);
        mem.write_u8(0x0000_0282_4DBA_08A0 + o.ic_delegation_flag_off, 1);
        let (v, w) = read_vitals_and_weapon(&mem, base, avatar, Some(1), false);
        assert_eq!(v.energy, None);
        assert_eq!(w.reserve_ammo, None);
        assert_eq!(v.hp, Some(64));

        mem.write_u64(avatar + 0x08, 0xDEAD);
        let (v2, w2) = read_vitals_and_weapon(&mem, base, avatar, Some(1), true);
        assert_eq!(v2, PlayerVitals::default());
        assert_eq!(w2, WeaponState::default());
    }

    #[test]
    fn read_active_form_energy_supports_delegated_suits_and_validates_shadow() {
        let (mut mem, base, avatar) = build_full_fixture();
        let o = DEFAULT_VITALS_OFFSETS;
        let suit = 0x0000_0282_4DB0_DF90_u64;
        let intern_table = 0x0000_0282_3000_0000_u64;
        let bucket_base = 0x0000_0282_3001_0000_u64;
        let ti_mech = 0x0000_0282_3002_0600_u64;
        mem.install_type_info(intern_table, bucket_base, ti_mech, 0, 0x110, "LotusMechAvatar");

        assert_eq!(read_active_form_energy(&mem, base, avatar, false), Some(85.0));

        mem.write_u8(suit + o.suit_delegation_flag_off, 1);
        mem.write_u64(avatar + 0x08, ti_mech);
        mem.write_enc_f32(suit + o.suit_energy_off, 142.5);

        assert_eq!(read_active_form_energy(&mem, base, avatar, false), None);
        assert_eq!(read_active_form_energy(&mem, base, avatar, true), Some(142.5));

        let energy_field = suit + o.suit_energy_off;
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
        let o = DEFAULT_VITALS_OFFSETS;
        let suit = 0x0000_0282_4DB0_DF90_u64;
        let deleg_h = 0x0000_0282_4000_0090_u64;
        let deleg_suit = 0x0000_0282_6000_1000_u64;

        mem.write_u8(suit + o.suit_delegation_flag_off, 1);
        mem.write_enc_f32(suit + o.suit_energy_off, 10.0);
        mem.write_u64(suit + o.suit_delegation_handle_off, deleg_h);
        mem.write_u64(deleg_h, deleg_suit);
        mem.write_u64(deleg_suit, base + 0x999_8880);
        mem.write_enc_f32(deleg_suit + o.suit_energy_off, 140.0);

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

        mem.write_u64(weap + 0x08, 0x0000_0282_3002_0400_u64);
        assert_eq!(read_active_incarnon(&mem, base, avatar), IncarnonRead::Holstered);
        mem.write_u64(weap + 0x08, 0x0000_0282_3002_0500_u64);

        mem.write_u8(ic + o.ic_channel_slot_off, 0x0E);
        assert_eq!(read_active_incarnon(&mem, base, avatar), IncarnonRead::Holstered);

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

//! Read-only memory decoder for the active 4-slot Warframe ability bar (ADR-0031, Ticket #181).
//!
//! Strictly read-only via [`crate::geometry::Memory`] (ADR-0030): zero Win32 calls, zero writes.
//! Fail-closed: whenever [`AbilityOffsets`] are zero/unverified or any pointer/sanity check fails
//! (null pointer, NaN, negative or `> 3600 s` duration/cooldown, invalid bool byte), every slot
//! returns [`AbilitySlotTelemetry::Unavailable`].

use crate::capability_reader::extract_active_suit_class;
use crate::geometry::Memory;
use crate::vitals::read_active_form_energy;
use crate::Object;
use std::sync::RwLock;
use wf_proto::{AbilitySlotTelemetry, AvatarForm};

/// Upper sanity bound (in seconds) for decoded ability remaining duration and cooldown.
pub const MAX_SANE_ABILITY_TIME_S: f32 = 3600.0;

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

/// Memory layout offsets for reading the 4 active ability slots from a suit object.
///
/// Defaults to all zeroes ([`DEFAULT_OFFSETS`]) until Phase 0 live dump (`tools/dumper/ability_probe.py`)
/// populates verified offsets in `generated/offsets/offsets.rs`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AbilityOffsets {
    /// Offset from `avatar` to the `InventoryController` handle slot (e.g. `0x8E8`).
    pub inventory_ctrl_handle_off: u64,
    /// Offset from `InventoryController` to the `PowerSuit` / delegated suit handle slot (e.g. `0xD00`).
    pub power_suit_handle_off: u64,
    /// Offset from the suit object to the pointer to the ability-slots array.
    pub slots_array_off: u64,
    /// `true` when each entry in the array is a pointer to a slot struct; `false` for inline structs.
    pub slots_are_pointers: bool,
    /// Byte stride between consecutive entries in the ability-slots array.
    pub slot_stride: u64,
    /// Offset within a slot struct to `active: u8` (`0` or `1`).
    pub active_off: u64,
    /// Offset within a slot struct to `remaining_s: f32`.
    pub remaining_s_off: u64,
    /// Offset within a slot struct to `cooldown_s: f32`.
    pub cooldown_s_off: u64,
    /// Offset within a slot struct to `channeled: u8` (`0` or `1`).
    pub channeled_off: u64,
    /// Offset within a slot struct to `usable: u8` (`0` or `1`).
    pub usable_off: u64,
}

impl AbilityOffsets {
    /// Returns `true` only when required pointer-chain and slot-layout offsets are populated.
    pub const fn is_verified(&self) -> bool {
        self.inventory_ctrl_handle_off != 0
            && self.power_suit_handle_off != 0
            && self.slots_array_off != 0
            && self.slot_stride != 0
            && (!self.slots_are_pointers || self.slot_stride >= 8)
            && self.remaining_s_off != self.cooldown_s_off
    }
}

/// Zeroed/unverified default offsets until Phase 0 live dump populates `generated/offsets/`.
pub const DEFAULT_OFFSETS: AbilityOffsets = AbilityOffsets {
    inventory_ctrl_handle_off: 0,
    power_suit_handle_off: 0,
    slots_array_off: 0,
    slots_are_pointers: false,
    slot_stride: 0,
    active_off: 0,
    remaining_s_off: 0,
    cooldown_s_off: 0,
    channeled_off: 0,
    usable_off: 0,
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

fn is_sane_time(t: f32) -> bool {
    t.is_finite() && (0.0..=MAX_SANE_ABILITY_TIME_S).contains(&t)
}

fn decode_slot<M: Memory>(
    mem: &M,
    slot_addr: u64,
    offsets: &AbilityOffsets,
) -> Option<AbilitySlotTelemetry> {
    let active = read_u8(mem, slot_addr.checked_add(offsets.active_off)?)?;
    let remaining_s = read_f32(mem, slot_addr.checked_add(offsets.remaining_s_off)?)?;
    let cooldown_s = read_f32(mem, slot_addr.checked_add(offsets.cooldown_s_off)?)?;
    let channeled = read_u8(mem, slot_addr.checked_add(offsets.channeled_off)?)?;
    let usable = read_u8(mem, slot_addr.checked_add(offsets.usable_off)?)?;
    if active > 1 || channeled > 1 || usable > 1 {
        return None;
    }
    if !is_sane_time(remaining_s) || !is_sane_time(cooldown_s) {
        return None;
    }
    Some(AbilitySlotTelemetry::Ready {
        active: active != 0,
        remaining_s,
        cooldown_s,
        channeled: channeled != 0,
        usable: usable != 0,
    })
}

fn read_slots_with_offsets<M: Memory>(
    mem: &M,
    avatar: u64,
    form: AvatarForm,
    offsets: &AbilityOffsets,
) -> [AbilitySlotTelemetry; 4] {
    let fail = [AbilitySlotTelemetry::Unavailable; 4];
    if avatar == 0 || !offsets.is_verified() {
        return fail;
    }
    let Some(ic) = avatar
        .checked_add(offsets.inventory_ctrl_handle_off)
        .and_then(|a| deref_handle(mem, a))
    else {
        return fail;
    };
    let Some(suit) = ic
        .checked_add(offsets.power_suit_handle_off)
        .and_then(|a| deref_handle(mem, a))
    else {
        return fail;
    };
    let Some(array_base) = suit
        .checked_add(offsets.slots_array_off)
        .and_then(|a| read_u64(mem, a))
        .filter(|&p| p != 0)
    else {
        return fail;
    };

    let active_slot_count: usize = if form == AvatarForm::Operator { 2 } else { 4 };
    let mut out = fail;
    for (idx, dst) in out.iter_mut().enumerate().take(active_slot_count) {
        let Some(entry_off) = (idx as u64).checked_mul(offsets.slot_stride) else {
            return fail;
        };
        let Some(entry_addr) = array_base.checked_add(entry_off) else {
            return fail;
        };
        let slot_addr = if offsets.slots_are_pointers {
            let Some(ptr) = read_u64(mem, entry_addr).filter(|&p| p != 0) else {
                return fail;
            };
            ptr
        } else {
            entry_addr
        };
        let Some(telemetry) = decode_slot(mem, slot_addr, offsets) else {
            return fail;
        };
        *dst = telemetry;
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
    let energy = read_active_form_energy(mem, module_base, avatar, allow_delegated);
    let suit_class = extract_active_suit_class(form, suit_hierarchy, &[], [0.0; 3]);
    let in_combat_zone = is_combat_suit_hierarchy(suit_hierarchy);
    let slots = read_slots_with_offsets(mem, avatar, form, offsets);
    AbilityBarSnapshot {
        form,
        suit_class,
        in_combat_zone,
        energy,
        slots,
    }
}

/// Decodes the active ability bar using [`DEFAULT_OFFSETS`] (fail-closed until verified).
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

    fn test_offsets(slots_are_pointers: bool) -> AbilityOffsets {
        AbilityOffsets {
            inventory_ctrl_handle_off: 0x8E8,
            power_suit_handle_off: 0xD00,
            slots_array_off: 0x3A20,
            slots_are_pointers,
            slot_stride: if slots_are_pointers { 8 } else { 0x20 },
            active_off: 0x00,
            remaining_s_off: 0x04,
            cooldown_s_off: 0x08,
            channeled_off: 0x0C,
            usable_off: 0x0D,
        }
    }

    struct FixtureAddrs {
        base: u64,
        avatar: u64,
        suit: u64,
        array_base: u64,
        slot_addrs: [u64; 4],
    }

    fn build_ability_fixture(
        slots_are_pointers: bool,
        delegated: bool,
        energy: f32,
        slot_values: [(u8, f32, f32, u8, u8); 4],
    ) -> (FakeMem, FixtureAddrs, AbilityOffsets) {
        let mut mem = FakeMem::new();
        let offsets = test_offsets(slots_are_pointers);
        let base = 0x0000_7FF7_8EF3_0000_u64;
        let avatar = 0x0000_0282_4DB3_1CA0_u64;
        let ic_h = 0x0000_0282_4000_0020_u64;
        let ic = 0x0000_0282_4DBA_08A0_u64;
        let suit_h = 0x0000_0282_4000_0030_u64;
        let suit = 0x0000_0282_4DB0_DF90_u64;
        let owner_h = 0x0000_0282_4000_0040_u64;
        let array_base = 0x0000_0282_6000_0000_u64;

        mem.write_u64(
            avatar,
            base + if delegated { 0x22F_9990 } else { VT_TENNO_AVATAR },
        );
        mem.write_u64(avatar + 0x8E8, ic_h);
        mem.write_u64(ic_h, ic);

        mem.write_u64(ic, base + VT_INVENTORY_CTRL);
        mem.write_u64(ic + 0xD00, suit_h);
        mem.write_u64(suit_h, suit);

        mem.write_u64(
            suit,
            base + if delegated { 0x239_9990 } else { VT_POWER_SUIT },
        );
        mem.write_u64(suit + 0xF8, owner_h);
        mem.write_u64(owner_h, avatar);
        mem.write_u8(suit + 0x3F10, u8::from(delegated));
        mem.write_enc_f32(suit + 0x39F8, energy);
        mem.write_u64(suit + offsets.slots_array_off, array_base);

        let mut slot_addrs = [0u64; 4];
        for (i, &(active, remaining_s, cooldown_s, channeled, usable)) in
            slot_values.iter().enumerate()
        {
            let slot_addr = if slots_are_pointers {
                let ptr = 0x0000_0282_6001_0000_u64 + (i as u64) * 0x40;
                mem.write_u64(array_base + (i as u64) * offsets.slot_stride, ptr);
                ptr
            } else {
                array_base + (i as u64) * offsets.slot_stride
            };
            slot_addrs[i] = slot_addr;
            mem.write_u8(slot_addr + offsets.active_off, active);
            mem.write_f32(slot_addr + offsets.remaining_s_off, remaining_s);
            mem.write_f32(slot_addr + offsets.cooldown_s_off, cooldown_s);
            mem.write_u8(slot_addr + offsets.channeled_off, channeled);
            mem.write_u8(slot_addr + offsets.usable_off, usable);
        }

        (
            mem,
            FixtureAddrs {
                base,
                avatar,
                suit,
                array_base,
                slot_addrs,
            },
            offsets,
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
    fn default_offsets_fail_closed_unavailable() {
        assert!(!DEFAULT_OFFSETS.is_verified());
        let (mem, addrs, _) = build_ability_fixture(
            true,
            false,
            200.0,
            [
                (1, 14.5, 0.0, 0, 1),
                (0, 0.0, 0.0, 0, 1),
                (1, 8.2, 0.0, 0, 1),
                (1, 0.0, 0.0, 1, 1),
            ],
        );
        let suit_h = vec!["SarynPrimePowerSuit".to_owned(), "PowerSuit".to_owned()];
        let snap = read_ability_bar(&mem, addrs.base, addrs.avatar, AvatarForm::Warframe, &suit_h);
        assert_eq!(snap.form, AvatarForm::Warframe);
        assert_eq!(snap.suit_class.as_deref(), Some("saryn"));
        assert!(snap.in_combat_zone);
        assert_eq!(snap.energy, Some(200.0));
        assert_eq!(snap.slots, [AbilitySlotTelemetry::Unavailable; 4]);
    }

    #[test]
    fn decodes_four_ready_slots_for_pointer_and_inline_layouts() {
        let slot_vals = [
            (1, 12.5, 0.0, 0, 1),
            (0, 0.0, 4.25, 0, 0),
            (1, 1.8, 0.0, 0, 1),
            (1, 0.0, 0.0, 1, 1),
        ];
        for slots_are_pointers in [true, false] {
            let (mem, addrs, offsets) =
                build_ability_fixture(slots_are_pointers, false, 175.0, slot_vals);
            let suit_h = vec![
                "TitaniaPrimePowerSuit".to_owned(),
                "FairyPowerSuit".to_owned(),
                "PowerSuit".to_owned(),
            ];
            let snap = read_ability_bar_with_offsets(
                &mem,
                addrs.base,
                addrs.avatar,
                AvatarForm::Warframe,
                &suit_h,
                &offsets,
            );
            assert_eq!(snap.form, AvatarForm::Warframe);
            assert_eq!(snap.suit_class.as_deref(), Some("titania"));
            assert!(snap.in_combat_zone);
            assert_eq!(snap.energy, Some(175.0));
            assert_eq!(
                snap.slots,
                [
                    AbilitySlotTelemetry::Ready {
                        active: true,
                        remaining_s: 12.5,
                        cooldown_s: 0.0,
                        channeled: false,
                        usable: true,
                    },
                    AbilitySlotTelemetry::Ready {
                        active: false,
                        remaining_s: 0.0,
                        cooldown_s: 4.25,
                        channeled: false,
                        usable: false,
                    },
                    AbilitySlotTelemetry::Ready {
                        active: true,
                        remaining_s: 1.8,
                        cooldown_s: 0.0,
                        channeled: false,
                        usable: true,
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
    }

    #[test]
    fn fails_closed_on_nan_negative_absurd_duration_or_bad_bool() {
        let base_slots = [
            (1, 10.0, 0.0, 0, 1),
            (0, 0.0, 0.0, 0, 1),
            (1, 5.0, 0.0, 0, 1),
            (0, 0.0, 0.0, 1, 1),
        ];
        let suit_h = vec!["VoltPowerSuit".to_owned(), "PowerSuit".to_owned()];

        // NaN remaining_s
        let (mut mem, addrs, offsets) = build_ability_fixture(true, false, 100.0, base_slots);
        mem.write_f32(addrs.slot_addrs[1] + offsets.remaining_s_off, f32::NAN);
        let snap = read_ability_bar_with_offsets(
            &mem,
            addrs.base,
            addrs.avatar,
            AvatarForm::Warframe,
            &suit_h,
            &offsets,
        );
        assert_eq!(snap.slots, [AbilitySlotTelemetry::Unavailable; 4]);

        // Negative cooldown_s
        let (mut mem, addrs, offsets) = build_ability_fixture(true, false, 100.0, base_slots);
        mem.write_f32(addrs.slot_addrs[2] + offsets.cooldown_s_off, -0.1);
        let snap = read_ability_bar_with_offsets(
            &mem,
            addrs.base,
            addrs.avatar,
            AvatarForm::Warframe,
            &suit_h,
            &offsets,
        );
        assert_eq!(snap.slots, [AbilitySlotTelemetry::Unavailable; 4]);

        // Absurd duration > 3600 s
        let (mut mem, addrs, offsets) = build_ability_fixture(true, false, 100.0, base_slots);
        mem.write_f32(addrs.slot_addrs[0] + offsets.remaining_s_off, 3600.5);
        let snap = read_ability_bar_with_offsets(
            &mem,
            addrs.base,
            addrs.avatar,
            AvatarForm::Warframe,
            &suit_h,
            &offsets,
        );
        assert_eq!(snap.slots, [AbilitySlotTelemetry::Unavailable; 4]);

        // Non-boolean flag byte (> 1)
        let (mut mem, addrs, offsets) = build_ability_fixture(true, false, 100.0, base_slots);
        mem.write_u8(addrs.slot_addrs[3] + offsets.active_off, 2);
        let snap = read_ability_bar_with_offsets(
            &mem,
            addrs.base,
            addrs.avatar,
            AvatarForm::Warframe,
            &suit_h,
            &offsets,
        );
        assert_eq!(snap.slots, [AbilitySlotTelemetry::Unavailable; 4]);

        // Null array pointer
        let (mut mem, addrs, offsets) = build_ability_fixture(true, false, 100.0, base_slots);
        mem.write_u64(addrs.suit + offsets.slots_array_off, 0);
        let snap = read_ability_bar_with_offsets(
            &mem,
            addrs.base,
            addrs.avatar,
            AvatarForm::Warframe,
            &suit_h,
            &offsets,
        );
        assert_eq!(snap.slots, [AbilitySlotTelemetry::Unavailable; 4]);
    }

    #[test]
    fn decodes_necramech_archwing_and_two_slot_operator_forms() {
        let slots = [
            (1, 22.0, 0.0, 0, 1),
            (1, 0.0, 0.0, 1, 1),
            (0, 0.0, 3.0, 0, 0),
            (1, 15.0, 0.0, 1, 1),
        ];

        // Necramech (delegated suit + non-TennoAvatar energy)
        let (mem, addrs, offsets) = build_ability_fixture(true, true, 240.0, slots);
        let mech_h = vec!["VoidrigMechAvatar".to_owned(), "LotusMechAvatar".to_owned()];
        let mech_snap = read_ability_bar_with_offsets(
            &mem,
            addrs.base,
            addrs.avatar,
            AvatarForm::Necramech,
            &mech_h,
            &offsets,
        );
        assert_eq!(mech_snap.form, AvatarForm::Necramech);
        assert_eq!(mech_snap.suit_class.as_deref(), Some("voidrig"));
        assert_eq!(mech_snap.energy, Some(240.0));
        assert!(mech_snap
            .slots
            .iter()
            .all(|s| matches!(s, AbilitySlotTelemetry::Ready { .. })));

        // Archwing (delegated suit)
        let (mem, addrs, offsets) = build_ability_fixture(false, true, 160.0, slots);
        let aw_h = vec!["AmeshaFlightJetPack".to_owned(), "FlightJetPack".to_owned()];
        let aw_snap = read_ability_bar_with_offsets(
            &mem,
            addrs.base,
            addrs.avatar,
            AvatarForm::Archwing,
            &aw_h,
            &offsets,
        );
        assert_eq!(aw_snap.form, AvatarForm::Archwing);
        assert_eq!(aw_snap.suit_class.as_deref(), Some("amesha"));
        assert_eq!(aw_snap.energy, Some(160.0));
        assert!(aw_snap
            .slots
            .iter()
            .all(|s| matches!(s, AbilitySlotTelemetry::Ready { .. })));

        // Operator: only slots 0..2 are decoded even if slots 2..4 are null pointers.
        let (mut mem, addrs, offsets) = build_ability_fixture(true, true, 100.0, slots);
        mem.write_u64(addrs.array_base + 2 * offsets.slot_stride, 0);
        mem.write_u64(addrs.array_base + 3 * offsets.slot_stride, 0);
        let op_h = vec!["CombatOperatorAvatar".to_owned(), "TennoAvatar".to_owned()];
        let op_snap = read_ability_bar_with_offsets(
            &mem,
            addrs.base,
            addrs.avatar,
            AvatarForm::Operator,
            &op_h,
            &offsets,
        );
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

        // Partial snapshot is always non-combat.
        assert!(!detect_in_combat_zone(true, &suit, &[enemy.clone()], &[]));
        // Orbiter is non-combat.
        assert!(!detect_in_combat_zone(false, &suit, &[], &[liset]));
        assert!(!detect_in_combat_zone(
            false,
            &["TennoShipAvatar".to_owned()],
            &[],
            &[]
        ));
        // Relay / Cetus hub is non-combat.
        assert!(!detect_in_combat_zone(false, &suit, &[], &[hub]));
        assert!(!detect_in_combat_zone(false, &suit, &[], &[vendor]));
        // Mission with enemies or objectives is combat.
        assert!(detect_in_combat_zone(false, &suit, &[enemy], &[]));
        assert!(detect_in_combat_zone(false, &suit, &[objective], &[]));
        // Simulacrum (combat suit active, no hub/ship/vendor entities) is combat.
        assert!(detect_in_combat_zone(false, &suit, &[], &[]));
        // Empty suit & no mission entities is non-combat.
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

import json
import math
import struct
import tempfile
import unittest
from pathlib import Path

import ability_probe as probe
import entity_dump


def _encode_enc_f32(field_addr: int, val: float) -> tuple[int, int]:
    bits = struct.unpack("<I", struct.pack("<f", val))[0]
    x = (bits ^ ((field_addr >> 3) & 0xFFFFFFFF) ^ probe.KEY_F32) & 0xFFFFFFFF
    raw = ((x >> 17) | ((x << 15) & 0xFFFFFFFF)) & 0xFFFFFFFF
    shadow = raw ^ probe.SHADOW_F32_MASK
    return shadow, raw


def _put_enc_f32(mem: "probe.BufferMem", field_addr: int, val: float) -> None:
    shadow, raw = _encode_enc_f32(field_addr, val)
    mem.put_bytes(field_addr - 4, struct.pack("<II", shadow, raw))


class EntityDumpNecramechCatalogTests(unittest.TestCase):
    def test_export_catalog_includes_vehicle_necramech_alongside_other_vehicles(self):
        snapshot = {
            "objects": [
                {"type_hierarchy": ["TennoAvatar", "LotusAvatar", "Avatar", "Entity", "BaseEntity", "Object"]},
                {"type_hierarchy": ["LotusMechAvatar", "MechAvatar", "Avatar", "Entity", "BaseEntity", "Object"]},
            ],
            "captured_at_utc": "2026-12-08T00:00:00+00:00",
            "executable_sha256": "fixture",
            "complete": True,
            "registry_stable": True,
            "errors": [],
        }
        with tempfile.TemporaryDirectory() as tmp:
            entity_dump.export_catalog(snapshot, tmp)
            out = Path(tmp)
            offsets_rs = (out / "offsets.rs").read_text(encoding="utf-8")
            schema = json.loads((out / "warframe_x64_exe.json").read_text(encoding="utf-8"))

            expected = ["Voidrig", "Bonewidow", "Necramech", "MechAvatar", "LotusMechAvatar"]
            self.assertEqual(schema["entity_catalog"]["slices"]["VEHICLE_NECRAMECH"], expected)
            self.assertIn("pub const VEHICLE_ARCHWING:", offsets_rs)
            self.assertIn("pub const VEHICLE_KDRIVE:", offsets_rs)
            self.assertIn(
                'pub const VEHICLE_NECRAMECH: &[&str] = &["Voidrig", "Bonewidow", "Necramech", "MechAvatar", "LotusMechAvatar"];',
                offsets_rs,
            )
            self.assertLess(offsets_rs.index("VEHICLE_KDRIVE"), offsets_rs.index("VEHICLE_NECRAMECH"))


class SuitEnergyDiagnosticsTests(unittest.TestCase):
    def test_direct_and_delegated_suit_energy_decoding(self):
        mem = probe.BufferMem()
        suit = 0x0000_0282_4DB0_DF90
        target_suit = 0x0000_0282_5000_2000
        deleg_handle = 0x0000_0282_4000_0090

        mem.put_bytes(suit, b"\x00" * 0x4000)
        mem.put_bytes(target_suit, b"\x00" * 0x4000)
        _put_enc_f32(mem, suit + probe.POWER_SUIT_ENERGY_ENCRYPTED_OFF, 85.0)
        mem.put_bytes(suit + probe.POWER_SUIT_ENERGY_DELEGATION_FLAG_OFF, b"\x00")

        direct = probe.probe_suit_energy(mem, suit)
        self.assertFalse(direct["delegated"])
        self.assertAlmostEqual(direct["direct_energy"], 85.0, places=4)
        self.assertAlmostEqual(direct["effective_energy"], 85.0, places=4)
        self.assertIsNone(direct["delegated_energy"])

        # Enable delegation: suit + 0x3F10 = 1, suit + 0x3F18 -> handle -> target_suit
        mem.put_bytes(suit + probe.POWER_SUIT_ENERGY_DELEGATION_FLAG_OFF, b"\x01")
        mem.put_bytes(suit + probe.POWER_SUIT_ENERGY_DELEGATION_HANDLE_OFF, struct.pack("<Q", deleg_handle))
        mem.put_bytes(deleg_handle, struct.pack("<Q", target_suit))
        _put_enc_f32(mem, target_suit + probe.POWER_SUIT_ENERGY_ENCRYPTED_OFF, 142.5)

        deleg = probe.probe_suit_energy(mem, suit)
        self.assertTrue(deleg["delegated"])
        self.assertEqual(deleg["delegated_suit_addr"], hex(target_suit))
        self.assertAlmostEqual(deleg["delegated_energy"], 142.5, places=4)
        self.assertAlmostEqual(deleg["effective_energy"], 142.5, places=4)

    def test_bad_shadow_and_nan_energy_fail_closed(self):
        field_addr = 0x0000_0282_4DB1_1988
        shadow, raw = _encode_enc_f32(field_addr, 75.0)
        self.assertAlmostEqual(probe.decode_enc_f32(raw, shadow, field_addr), 75.0, places=4)
        self.assertIsNone(probe.decode_enc_f32(raw, shadow ^ 1, field_addr))

        nan_shadow, nan_raw = _encode_enc_f32(field_addr, math.nan)
        self.assertIsNone(probe.decode_enc_f32(nan_raw, nan_shadow, field_addr))


def _make_suit_pair_fixture():
    """Build synthetic before/after PowerSuit buffers with a 4-slot ability bar and decoys."""
    suit_addr = 0x2000_0000
    deleg_handle = 0x2001_0000
    deleg_suit = 0x2002_0000
    decoy_static_arr = 0x2800_0000
    decoy_3slot_arr = 0x2900_0000
    ability_arr = 0x3000_0000
    stride = 0x48

    def build(cast: bool) -> probe.BufferMem:
        mem = probe.BufferMem()
        mem.put_bytes(suit_addr, b"\x00" * 0x4200)
        mem.put_bytes(deleg_suit, b"\x00" * 0x4000)

        # Decoy 1: valid 4-slot-sized array that never changes between before and after.
        mem.put_bytes(suit_addr + 0x400, struct.pack("<QI", decoy_static_arr, 4 * 0x40))
        mem.put_bytes(decoy_static_arr, b"\x00" * (4 * 0x40))

        # Decoy 2: array whose byte_len is not divisible into 4 aligned slots (3 * 0x30 = 0x90 -> 0x90/4 = 0x24,
        # put garbage NaN floats so it scores lower or is rejected if unchanged/non-slot).
        mem.put_bytes(suit_addr + 0x600, struct.pack("<QI", decoy_3slot_arr, 0x12))
        mem.put_bytes(decoy_3slot_arr, b"\xFF" * 0x12)

        # Real 4-slot ability bar at PowerSuit + 0x1200 (ptr) and + 0x1208 (byte_len = 4 * 0x48).
        mem.put_bytes(suit_addr + 0x1200, struct.pack("<QI", ability_arr, 4 * stride))
        slots = bytearray(4 * stride)
        # All 4 slots start usable=1 @ +0x24.
        for i in range(4):
            slots[i * stride + 0x24] = 1
        if cast:
            # Slot 0 (ability 1): active=1 @ +0x08, remaining=18.5 @ +0x10, cooldown=1.5 @ +0x14, usable=0 @ +0x24
            s0 = 0 * stride
            slots[s0 + 0x08] = 1
            struct.pack_into("<f", slots, s0 + 0x10, 18.5)
            struct.pack_into("<f", slots, s0 + 0x14, 1.5)
            slots[s0 + 0x24] = 0
            # Slot 2 (ability 3, channeled): active=1 @ +0x08, channeled=1 @ +0x20
            s2 = 2 * stride
            slots[s2 + 0x08] = 1
            slots[s2 + 0x20] = 1
        mem.put_bytes(ability_arr, bytes(slots))

        # Delegated energy: 150.0 before cast -> 100.0 after cast.
        mem.put_bytes(suit_addr + probe.POWER_SUIT_ENERGY_DELEGATION_FLAG_OFF, b"\x01")
        mem.put_bytes(suit_addr + probe.POWER_SUIT_ENERGY_DELEGATION_HANDLE_OFF, struct.pack("<Q", deleg_handle))
        mem.put_bytes(deleg_handle, struct.pack("<Q", deleg_suit))
        _put_enc_f32(mem, deleg_suit + probe.POWER_SUIT_ENERGY_ENCRYPTED_OFF, 100.0 if cast else 150.0)
        return mem

    return suit_addr, build(False), build(True)


class AbilityDiffProbeTests(unittest.TestCase):
    def test_discovers_4_slot_array_stride_and_all_slot_fields_from_before_after_diff(self):
        suit_addr, before, after = _make_suit_pair_fixture()
        report = probe.diff_ability_snapshots(
            before, after, suit_addr, cast_slot=0, channeled_slot=2
        )
        offs = report["resolved_offsets"]
        self.assertEqual(offs["ABILITY_BAR_PTR_OFF"], 0x1200)
        self.assertEqual(offs["ABILITY_BAR_LEN_OFF"], 0x1208)
        self.assertEqual(offs["ABILITY_SLOT_STRIDE"], 0x48)
        self.assertEqual(offs["ABILITY_ACTIVE_OFF"], 0x08)
        self.assertEqual(offs["ABILITY_REMAINING_OFF"], 0x10)
        self.assertEqual(offs["ABILITY_COOLDOWN_OFF"], 0x14)
        self.assertEqual(offs["ABILITY_CHANNELED_OFF"], 0x20)
        self.assertEqual(offs["ABILITY_USABLE_OFF"], 0x24)
        self.assertEqual(report["best_candidate"]["changed_slots"], [0, 2])
        self.assertAlmostEqual(report["energy"]["before"]["effective_energy"], 150.0, places=4)
        self.assertAlmostEqual(report["energy"]["after"]["effective_energy"], 100.0, places=4)
        self.assertAlmostEqual(report["energy"]["delta"], -50.0, places=4)

    def test_expected_duration_and_cooldown_hints_disambiguate_inverted_timers(self):
        suit_addr = 0x2100_0000
        arr_addr = 0x3100_0000
        stride = 0x40
        before = probe.BufferMem()
        after = probe.BufferMem()
        for mem in (before, after):
            mem.put_bytes(suit_addr, b"\x00" * 0x1000)
            mem.put_bytes(suit_addr + 0x240, struct.pack("<QI", arr_addr, 4 * stride))

        b_slots = bytearray(4 * stride)
        # Static channeled capability flag at +0x05 on slot 3 only.
        b_slots[3 * stride + 0x05] = 1
        a_slots = bytearray(b_slots)
        # Cast slot 0: active @ +0x04, remaining=2.0 @ +0x0C, cooldown=12.0 @ +0x18 (cooldown > remaining).
        a_slots[0x04] = 1
        struct.pack_into("<f", a_slots, 0x0C, 2.0)
        struct.pack_into("<f", a_slots, 0x18, 12.0)
        before.put_bytes(arr_addr, bytes(b_slots))
        after.put_bytes(arr_addr, bytes(a_slots))

        report = probe.diff_ability_snapshots(
            before,
            after,
            suit_addr,
            suit_size=0x1000,
            cast_slot=0,
            channeled_slot=3,
            expected_remaining_s=2.0,
            expected_cooldown_s=12.0,
        )
        offs = report["resolved_offsets"]
        self.assertEqual(offs["ABILITY_BAR_PTR_OFF"], 0x240)
        self.assertEqual(offs["ABILITY_SLOT_STRIDE"], 0x40)
        self.assertEqual(offs["ABILITY_ACTIVE_OFF"], 0x04)
        self.assertEqual(offs["ABILITY_REMAINING_OFF"], 0x0C)
        self.assertEqual(offs["ABILITY_COOLDOWN_OFF"], 0x18)
        self.assertEqual(offs["ABILITY_CHANNELED_OFF"], 0x05)

    def test_count_based_array_and_unchanged_snapshot_fails_closed(self):
        suit_addr = 0x2200_0000
        arr_addr = 0x3200_0000
        stride = 0x40
        before = probe.BufferMem()
        after = probe.BufferMem()
        for mem in (before, after):
            mem.put_bytes(suit_addr, b"\x00" * 0x800)
            mem.put_bytes(suit_addr + 0x100, struct.pack("<QI", arr_addr, 4))  # count == 4

        b_slots = bytearray(4 * stride)
        a_slots = bytearray(4 * stride)
        a_slots[1 * stride + 0x00] = 1
        struct.pack_into("<f", a_slots, 1 * stride + 0x08, 25.0)
        before.put_bytes(arr_addr, bytes(b_slots))
        after.put_bytes(arr_addr, bytes(a_slots))

        report = probe.diff_ability_snapshots(before, after, suit_addr, suit_size=0x800, slot_stride_hint=stride)
        offs = report["resolved_offsets"]
        self.assertEqual(offs["ABILITY_BAR_PTR_OFF"], 0x100)
        self.assertEqual(offs["ABILITY_SLOT_STRIDE"], stride)
        self.assertEqual(offs["ABILITY_ACTIVE_OFF"], 0x00)
        self.assertEqual(offs["ABILITY_REMAINING_OFF"], 0x08)

        # Identical snapshots -> fail-closed (all None).
        unchanged = probe.diff_ability_snapshots(before, before, suit_addr, suit_size=0x800)
        self.assertIsNone(unchanged["best_candidate"])
        self.assertTrue(all(v is None for v in unchanged["resolved_offsets"].values()))

    def test_infers_static_usable_byte_when_all_slots_stay_usable(self):
        suit_addr = 0x2300_0000
        arr_addr = 0x3300_0000
        stride = 0x40
        before = probe.BufferMem()
        after = probe.BufferMem()
        for mem in (before, after):
            mem.put_bytes(suit_addr, b"\x00" * 0x800)
            mem.put_bytes(suit_addr + 0x140, struct.pack("<QI", arr_addr, 4 * stride))

        b_slots = bytearray(4 * stride)
        for i in range(4):
            b_slots[i * stride + 0x1E] = 1  # static usable=1 on every slot
        a_slots = bytearray(b_slots)
        a_slots[0x04] = 1
        struct.pack_into("<f", a_slots, 0x08, 12.0)
        before.put_bytes(arr_addr, bytes(b_slots))
        after.put_bytes(arr_addr, bytes(a_slots))

        report = probe.diff_ability_snapshots(before, after, suit_addr, suit_size=0x800, cast_slot=0)
        self.assertEqual(report["resolved_offsets"]["ABILITY_USABLE_OFF"], 0x1E)


class OutputAndCliTests(unittest.TestCase):
    def test_render_json_is_deterministic_and_rust_snippet_has_all_constants(self):
        suit_addr, before, after = _make_suit_pair_fixture()
        report = probe.diff_ability_snapshots(
            before, after, suit_addr, cast_slot=0, channeled_slot=2
        )
        j1 = probe.render_json(report)
        j2 = probe.render_json(report)
        self.assertEqual(j1, j2)
        parsed = json.loads(j1)
        self.assertEqual(parsed["resolved_offsets"]["ABILITY_BAR_PTR_OFF"], 0x1200)

        rs = probe.render_rust_snippet(report)
        for expected_line in (
            "pub const ABILITY_BAR_PTR_OFF: usize = 0x1200;",
            "pub const ABILITY_BAR_LEN_OFF: usize = 0x1208;",
            "pub const ABILITY_BAR_SLOT_COUNT: usize = 4;",
            "pub const ABILITY_SLOT_STRIDE: usize = 0x48;",
            "pub const ABILITY_ACTIVE_OFF: usize = 0x8;",
            "pub const ABILITY_REMAINING_OFF: usize = 0x10;",
            "pub const ABILITY_COOLDOWN_OFF: usize = 0x14;",
            "pub const ABILITY_CHANNELED_OFF: usize = 0x20;",
            "pub const ABILITY_USABLE_OFF: usize = 0x24;",
            "pub const powerSuitEnergyDelegationHandle: usize = 0x3F18;",
            'pub const VEHICLE_NECRAMECH: &[&str] = &["Voidrig", "Bonewidow", "Necramech", "MechAvatar", "LotusMechAvatar"];',
        ):
            self.assertIn(expected_line, rs)

        empty_report = probe.diff_ability_snapshots(before, before, suit_addr)
        empty_rs = probe.render_rust_snippet(empty_report)
        self.assertIn("pub const ABILITY_BAR_PTR_OFF: usize = 0x0; // UNVERIFIED", empty_rs)
        self.assertIn("pub const ABILITY_USABLE_OFF: usize = 0x0; // UNVERIFIED", empty_rs)
        self.assertIn("pub const VEHICLE_NECRAMECH:", empty_rs)

    def test_offline_fixture_roundtrip_and_cli_emits_json_and_rust(self):
        suit_addr, before, after = _make_suit_pair_fixture()
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            before_path = tmp_path / "before.json"
            after_path = tmp_path / "after.json"
            out_json = tmp_path / "report.json"
            out_rust = tmp_path / "ability_offsets.rs"

            probe.save_fixture(before_path, suit_addr, before, suit_size=0x4200)
            probe.save_fixture(after_path, suit_addr, after, suit_size=0x4200)

            rc = probe.main([
                "--before", str(before_path),
                "--after", str(after_path),
                "--slot", "1",
                "--channeled-slot", "3",
                "--output-json", str(out_json),
                "--output-rust", str(out_rust),
            ])
            self.assertEqual(rc, 0)
            data = json.loads(out_json.read_text(encoding="utf-8"))
            self.assertEqual(data["resolved_offsets"]["ABILITY_SLOT_STRIDE"], 0x48)
            self.assertEqual(data["resolved_offsets"]["ABILITY_CHANNELED_OFF"], 0x20)
            rs = out_rust.read_text(encoding="utf-8")
            self.assertIn("pub const ABILITY_REMAINING_OFF: usize = 0x10;", rs)
            self.assertIn("pub const VEHICLE_NECRAMECH:", rs)

    def test_probe_live_snapshot_resolves_powersuit_and_detects_necramech(self):
        mem = probe.BufferMem()
        avatar = 0x1000_0000
        ic_handle = 0x1001_0000
        ic = 0x1002_0000
        suit_handle = 0x1003_0000
        suit = 0x2000_0000
        ability_arr = 0x3000_0000

        mem.put_bytes(avatar, b"\x00" * 0xA00)
        mem.put_bytes(avatar + probe.INVENTORY_CONTROLLER_HANDLE_OFF, struct.pack("<Q", ic_handle))
        mem.put_bytes(ic_handle, struct.pack("<Q", ic))
        mem.put_bytes(ic, b"\x00" * 0xE00)
        mem.put_bytes(ic + probe.POWER_SUIT_HANDLE_OFF, struct.pack("<Q", suit_handle))
        mem.put_bytes(suit_handle, struct.pack("<Q", suit))
        mem.put_bytes(suit, b"\x00" * 0x4200)
        mem.put_bytes(suit + 0x1200, struct.pack("<QI", ability_arr, 4 * 0x48))
        mem.put_bytes(ability_arr, b"\x00" * (4 * 0x48))
        _put_enc_f32(mem, suit + probe.POWER_SUIT_ENERGY_ENCRYPTED_OFF, 200.0)

        snap = {
            "pid": 4242,
            "objects": [
                {
                    "address": hex(avatar),
                    "type": "TennoAvatar",
                    "type_hierarchy": ["TennoAvatar", "LotusAvatar", "Avatar", "Entity"],
                },
                {
                    "address": hex(suit),
                    "type": "VoltPrimePowerSuit",
                    "type_hierarchy": ["VoltPrimePowerSuit", "PowerSuit", "Entity"],
                },
                {
                    "address": hex(0x4000_0000),
                    "type": "VoidrigMechAvatar",
                    "type_hierarchy": ["VoidrigMechAvatar", "LotusMechAvatar", "Avatar", "Entity"],
                },
            ],
        }
        report = probe.probe_live_snapshot(mem, snap)
        self.assertEqual(report["pid"], 4242)
        self.assertEqual(report["suit_addr"], hex(suit))
        self.assertEqual(report["suit_class"], "VoltPrimePowerSuit")
        self.assertAlmostEqual(report["energy"]["effective_energy"], 200.0, places=4)
        self.assertEqual(len(report["necramech_entities"]), 1)
        self.assertEqual(report["necramech_entities"][0]["type"], "VoidrigMechAvatar")
        self.assertTrue(any(c["ptr_off"] == 0x1200 and c["stride"] == 0x48 for c in report["array_candidates"]))

    def test_capture_live_suit_mem_preserves_arrays_and_delegated_energy_and_rejects_bad_slot(self):
        suit_addr, before, after = _make_suit_pair_fixture()
        captured_before = probe.capture_live_suit_mem(before, suit_addr, suit_size=0x4200)
        captured_after = probe.capture_live_suit_mem(after, suit_addr, suit_size=0x4200)
        report = probe.diff_ability_snapshots(
            captured_before, captured_after, suit_addr, suit_size=0x4200, cast_slot=0, channeled_slot=2
        )
        self.assertEqual(report["resolved_offsets"]["ABILITY_BAR_PTR_OFF"], 0x1200)
        self.assertAlmostEqual(report["energy"]["delta"], -50.0, places=4)

        with self.assertRaises(ValueError):
            probe.main(["--before", "a.json", "--after", "b.json", "--slot", "5"])

    def test_probe_hud_ability_bar_decodes_verified_lotus_hud_redux_layout(self):
        mem = probe.BufferMem()
        base = 0x7FF7_2AF9_0000
        avatar = 0x261_C4F9_0270
        owner_h = 0x261_4000_0010
        owner = 0x261_5000_0000
        hud_h = 0x261_4000_0018
        hud = 0x262_B9DE_6A80
        ab_vec = 0x262_6000_0000
        disp_vec = 0x262_6000_1000
        lua_vec = 0x262_6000_2000
        cpp_vec = 0x262_6000_3000
        ready_vec = 0x262_6000_4000
        blk_vec = 0x262_6000_5000

        def put_sso(addr: int, text: str):
            raw = bytearray(16)
            b = text.encode("utf-8")
            raw[: len(b)] = b
            raw[15] = 15 - len(b)
            mem.put_bytes(addr, bytes(raw))

        mem.put_bytes(avatar + probe.AVATAR_CLIENT_OWNER_HANDLE_OFF, struct.pack("<Q", owner_h))
        mem.put_bytes(owner_h, struct.pack("<Q", owner))
        mem.put_bytes(owner + probe.OWNER_HUD_HANDLE_OFF, struct.pack("<Q", hud_h))
        mem.put_bytes(hud_h, struct.pack("<Q", hud))
        mem.put_bytes(hud, struct.pack("<Q", base + probe.VT_LOTUS_HUD_REDUX_RVA))
        mem.put_bytes(hud + probe.HUD_ENERGY_OFF, struct.pack("<fff", 112.5, 0.0, 230.0))
        mem.put_bytes(hud + probe.HUD_ABILITIES_VEC_OFF, struct.pack("<QI", ab_vec, 4 * 8))
        mem.put_bytes(hud + probe.HUD_DISP_TIMERS_VEC_OFF, struct.pack("<QI", disp_vec, 4 * 16))
        mem.put_bytes(hud + probe.HUD_LUA_TIMERS_VEC_OFF, struct.pack("<QI", lua_vec, 4 * 16))
        mem.put_bytes(hud + probe.HUD_CPP_TIMERS_VEC_OFF, struct.pack("<QI", cpp_vec, 4 * 16))
        mem.put_bytes(hud + probe.HUD_READY_VEC_OFF, struct.pack("<QI", ready_vec, 4))
        mem.put_bytes(hud + probe.HUD_BLOCKED_VEC_OFF, struct.pack("<QI", blk_vec, 4))

        specs = [
            (0, 0, 0.0, 1, 0, "1.366", "1.366"),
            (1, 0, 0.0, 1, 1, "13", ""),
            (0, 0, 45.0, 0, 0, "45", ""),
            (1, 1, 0.0, 1, 0, "", ""),
        ]
        for i, (act, ch, cd, rdy, blk, disp_s, lua_s) in enumerate(specs):
            h = 0x262_7000_0000 + i * 8
            ab = 0x262_7100_0000 + i * 0x1000
            mem.put_bytes(ab_vec + i * 8, struct.pack("<Q", h))
            mem.put_bytes(h, struct.pack("<Q", ab))
            mem.put_bytes(ab, struct.pack("<Q", base + probe.VT_POWER_SUIT_ABILITY_RVA))
            mem.put_bytes(ab + probe.ABILITY_ACTIVE_OFF, bytes([act]))
            mem.put_bytes(ab + probe.ABILITY_CHANNELED_OFF, bytes([ch]))
            mem.put_bytes(ab + probe.ABILITY_COOLDOWN_OFF, struct.pack("<f", cd))
            mem.put_bytes(ready_vec + i, bytes([rdy]))
            mem.put_bytes(blk_vec + i, bytes([blk]))
            put_sso(disp_vec + i * 16, disp_s)
            put_sso(lua_vec + i * 16, lua_s)
            if i == 1:
                t_ptr = 0x262_7200_0000
                mem.put_bytes(cpp_vec + i * 16, struct.pack("<QI", t_ptr, 16))
                mem.put_bytes(t_ptr, struct.pack("<Qff", 0, 12.5, 0.0))
            else:
                mem.put_bytes(cpp_vec + i * 16, struct.pack("<QI", 0, 0))

        bar = probe.probe_hud_ability_bar(mem, avatar, base)
        self.assertIsNotNone(bar)
        self.assertAlmostEqual(bar["energy"], 112.5, places=3)
        self.assertAlmostEqual(bar["max_energy"], 230.0, places=3)
        self.assertEqual(len(bar["slots"]), 4)
        self.assertTrue(bar["slots"][0]["active"])
        self.assertAlmostEqual(bar["slots"][0]["remaining_s"], 1.366, places=3)
        self.assertAlmostEqual(bar["slots"][1]["remaining_s"], 12.5, places=3)
        self.assertFalse(bar["slots"][1]["usable"])
        self.assertEqual(bar["slots"][2]["remaining_s"], 0.0)
        self.assertAlmostEqual(bar["slots"][2]["cooldown_s"], 45.0, places=3)
        self.assertTrue(bar["slots"][3]["active"])
        self.assertTrue(bar["slots"][3]["channeled"])

        # Corrupted LotusHudRedux vtable fails closed
        mem.put_bytes(hud, struct.pack("<Q", base + 0x1111))
        self.assertIsNone(probe.probe_hud_ability_bar(mem, avatar, base))

        # TypeInfo fallback validates LotusHudRedux + PowerSuitAbility even when vtable RVAs are 0
        intern_rva = 0x288_E610
        intern_table = 0x262_9000_0000
        bucket = 0x262_9001_0000
        hud_desc = 0x262_9002_0000
        psa_desc = 0x262_9002_0100
        mem.put_bytes(base + intern_rva, struct.pack("<Q", intern_table))
        mem.put_bytes(intern_table + 16, struct.pack("<Q", bucket))
        mem.put_bytes(bucket, b"LotusHudRedux\x00".ljust(64, b"\x00"))
        mem.put_bytes(bucket + 0x40, b"PowerSuitAbility\x00".ljust(64, b"\x00"))
        mem.put_bytes(hud_desc + 0x2C, struct.pack("<I", 1))
        mem.put_bytes(psa_desc + 0x2C, struct.pack("<I", (0x40 << 16) | 1))
        mem.put_bytes(hud + 8, struct.pack("<Q", hud_desc))
        for i in range(4):
            mem.put_bytes((0x262_7100_0000 + i * 0x1000) + 8, struct.pack("<Q", psa_desc))
        ti_offsets = dict(probe.sig_scanner.STATIC_ABILITY_OFFSETS)
        ti_offsets["vt_lotus_hud_redux_rva"] = 0
        ti_offsets["vt_power_suit_ability_rva"] = 0
        bar_ti = probe.probe_hud_ability_bar(mem, avatar, base, offsets=ti_offsets, intern_table_rva=intern_rva)
        self.assertIsNotNone(bar_ti)
        self.assertAlmostEqual(bar_ti["slots"][0]["remaining_s"], 1.366, places=3)

        # Invalidated empty offsets fail closed immediately
        self.assertIsNone(probe.probe_hud_ability_bar(mem, avatar, base, offsets={}, intern_table_rva=intern_rva))


if __name__ == "__main__":
    unittest.main()

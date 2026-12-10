import hashlib
import json
import struct
import tempfile
import unittest
from pathlib import Path

import cs2_export
import entity_dump
import sig_scanner


def _pack_rip_disp32(section_rva: int, insn_offset: int, insn_len: int, target_rva: int) -> bytes:
    disp = target_rva - (section_rva + insn_offset + insn_len)
    return struct.pack("<i", disp)


def _build_synthetic_pe(
    text_buf: bytes,
    text_rva: int = 0x1000,
    rdata_rva: int = 0x2000000,
    rdata_buf: bytes = b"",
) -> bytes:
    """Build a minimal valid x64 PE buffer with .text and .rdata sections for read-only signature tests."""
    dos = bytearray(0x80)
    dos[0:2] = b"MZ"
    struct.pack_into("<I", dos, 0x3C, 0x80)  # e_lfanew

    pe_sig = b"PE\x00\x00"
    num_sections = 2
    opt_size = 0xF0
    coff = struct.pack("<HHIIIHH", 0x8664, num_sections, 0, 0, 0, opt_size, 0x0022)
    opt = bytearray(opt_size)
    struct.pack_into("<H", opt, 0, 0x20B)  # PE32+

    headers_raw = 0x400
    text_raw_ptr = headers_raw
    text_raw_size = ((len(text_buf) + 0x1FF) // 0x200) * 0x200
    rdata_raw_ptr = text_raw_ptr + text_raw_size
    rdata_raw_size = max(0x200, ((len(rdata_buf) + 0x1FF) // 0x200) * 0x200)

    def section_hdr(name: bytes, vsize: int, va: int, raw_size: int, raw_ptr: int, chars: int) -> bytes:
        padded_name = name.ljust(8, b"\x00")[:8]
        return struct.pack("<8sIIIIIIHHI", padded_name, vsize, va, raw_size, raw_ptr, 0, 0, 0, 0, chars)

    sec_text = section_hdr(b".text", len(text_buf), text_rva, text_raw_size, text_raw_ptr, 0x60000020)
    sec_rdata = section_hdr(b".rdata", max(0x1000000, len(rdata_buf)), rdata_rva, rdata_raw_size, rdata_raw_ptr, 0x40000040)

    hdr = dos + pe_sig + coff + opt + sec_text + sec_rdata
    image = bytearray(rdata_raw_ptr + rdata_raw_size)
    image[: len(hdr)] = hdr
    image[text_raw_ptr : text_raw_ptr + len(text_buf)] = text_buf
    if rdata_buf:
        image[rdata_raw_ptr : rdata_raw_ptr + len(rdata_buf)] = rdata_buf
    return bytes(image)


class SigScannerTests(unittest.TestCase):
    SHIFT = 0x1480
    TEXT_RVA = 0x1000
    RDATA_RVA = 0x2000000

    def _shifted_targets(self) -> dict[str, int]:
        return {k: v + self.SHIFT for k, v in sig_scanner.STATIC_RVAS.items()}

    def _emit_hotfix_sections(self, targets: dict[str, int]) -> tuple[bytes, bytes]:
        buf = bytearray(0x8000)
        rdata = bytearray(0x200000)
        # Pad initial bytes with hotfix prologue shift (+0x1480) so offsets and SHA256 differ.
        buf[: self.SHIFT] = b"\x90" * self.SHIFT
        cursor = self.SHIFT

        def place(prefix: bytes, target_rva: int, suffix: bytes) -> None:
            nonlocal cursor
            disp = _pack_rip_disp32(self.TEXT_RVA, cursor, len(prefix) + 4, target_rva)
            blob = prefix + disp + suffix
            buf[cursor : cursor + len(blob)] = blob
            cursor += len(blob) + 0x40

        # 1. contextHandle (verified real signature)
        place(
            bytes.fromhex("48 8B 05"),
            targets["contextHandle"],
            bytes.fromhex("48 8B 08 48 8B 81 90 00 00 00 48 8B 08"),
        )
        # 2. internTable (verified real signature)
        place(
            bytes.fromhex("4C 8B 15"),
            targets["internTable"],
            bytes.fromhex("41 0F B7 C0 48 03 C0 49 C1 E8 10 4D 8B 0C C2 4D 03 C8"),
        )
        # 3. clientRegionArray (singleton store at +0x10 -> resolves -0x10)
        place(
            bytes.fromhex(
                "B9 48 00 00 00 83 05 01 00 00 00 03 E8 00 00 00 00 "
                "B9 30 00 00 00 48 89 00 48 89 40 08 48 89 40 10 66 C7 40 18 01 01 48 89 05"
            ),
            targets["clientRegionArray"] + 0x10,
            bytes.fromhex("33 C0"),
        )

        # 4. Class registrations for ContextImpl, RegionMgrImpl, Camera (-> entityType parent)
        rcur = 0x20
        def add_str(s: bytes) -> int:
            nonlocal rcur
            rva = self.RDATA_RVA + rcur
            rdata[rcur : rcur + len(s)] = s
            rdata[rcur + len(s)] = 0
            rcur += len(s) + 2
            return rva

        def emit_lea(pos: int, rex: int, modrm: int, target_rva: int):
            disp = _pack_rip_disp32(self.TEXT_RVA, pos, 7, target_rva)
            buf[pos : pos + 7] = bytes([rex, 0x8D, modrm]) + disp

        for idx, (cls, vt_key, parent_rva) in enumerate((
            (b"ContextImpl", "contextVtable", 0x28B9080 + self.SHIFT),
            (b"RegionMgrImpl", "regionVtable", 0x28C5D70 + self.SHIFT),
            (b"Camera", "cameraVtable", targets["entityType"]),
        )):
            s_rva = add_str(cls)
            reg_off = 0x200 + idx * 0x100
            ctor_off = 0x600 + idx * 0x100
            emit_lea(reg_off, 0x48, 0x15, s_rva)
            emit_lea(reg_off + 0x10, 0x48, 0x0D, self.TEXT_RVA + ctor_off)
            emit_lea(reg_off + 0x20, 0x4C, 0x0D, parent_rva)
            emit_lea(reg_off + 0x30, 0x48, 0x0D, 0x28D0000 + idx * 0x100)
            emit_lea(ctor_off + 8, 0x48, 0x05, targets[vt_key])
            buf[ctor_off + 0x12 : ctor_off + 0x15] = b"\x48\x89\x01"

        return bytes(buf), bytes(rdata)

    def test_scan_pattern_and_rip_relative_resolution(self):
        buf = bytearray(b"\xCC" * 0x120)
        target_rva = 0x2799CF0
        disp = _pack_rip_disp32(0x1000, 0x40, 7, target_rva)
        buf[0x40:0x4B] = b"\x48\x8B\x05" + disp + b"\x48\x85\xC0\x74"
        hit = sig_scanner.scan_pattern(buf, "48 8B 05 ? ? ? ? 48 85 C0 ??")
        self.assertEqual(hit, 0x40)
        resolved = sig_scanner.resolve_rip_rva(buf, hit, disp_offset=3, insn_len=7, section_rva=0x1000)
        self.assertEqual(resolved, target_rva)

    def test_shifted_pe_resolves_all_rvas_and_exports_valid_offsets_rs(self):
        expected_targets = self._shifted_targets()
        text_buf, rdata_buf = self._emit_hotfix_sections(expected_targets)
        pe_bytes = _build_synthetic_pe(
            text_buf, text_rva=self.TEXT_RVA, rdata_rva=self.RDATA_RVA, rdata_buf=rdata_buf
        )
        digest = hashlib.sha256(pe_bytes).hexdigest()
        self.assertNotEqual(digest, entity_dump.EXPECTED_SHA256)

        got_digest, resolved, matched = entity_dump.resolve_executable_rvas(pe_bytes)
        self.assertEqual(got_digest, digest)
        self.assertEqual(matched, set(sig_scanner.STATIC_RVAS))
        self.assertEqual(resolved, expected_targets)

        snapshot = {
            "objects": [
                {"type_hierarchy": ["TitaniaPowerSuit", "PowerSuit", "Entity", "Object"]},
                {"type_hierarchy": ["FlightJetPack", "Entity", "Object"]},
                {"type_hierarchy": ["LotusVehicleAvatar", "LotusNpcAvatar", "Avatar", "Entity", "Object"]},
                {"type_hierarchy": ["CombatOperatorAvatar", "TennoAvatar", "LotusAvatar", "Avatar", "Entity", "Object"]},
                {"type_hierarchy": ["PickUpAction", "ContextAction", "Trigger", "Entity", "Object"]},
                {"type_hierarchy": ["CipherAction", "ContextAction", "Trigger", "Entity", "Object"]},
                {"type_hierarchy": ["ElevatorUpMarkerInfo", "MarkerInfo", "Entity", "Object"]},
                {"type_hierarchy": ["ConversationAction", "ContextAction", "Trigger", "Entity", "Object"]},
            ],
            "captured_at_utc": "2026-12-01T00:00:00+00:00",
            "executable_sha256": digest,
            "complete": True,
            "registry_stable": True,
            "errors": [],
        }
        with tempfile.TemporaryDirectory() as tmp:
            offsets_map = sig_scanner.to_cs2_offsets(resolved)
            cs2_export.export(snapshot, tmp, offsets=offsets_map, profile="pe_signature_resolved")
            out = Path(tmp)
            offsets_rs = (out / "offsets.rs").read_text(encoding="utf-8")
            self.assertIn(f"pub const contextHandle: usize = 0x{expected_targets['contextHandle']:X};", offsets_rs)
            self.assertIn(f"pub const vtableContextImpl: usize = 0x{expected_targets['contextVtable']:X};", offsets_rs)
            self.assertIn(f"pub const vtableRegionMgrImpl: usize = 0x{expected_targets['regionVtable']:X};", offsets_rs)
            self.assertIn(f"pub const internTable: usize = 0x{expected_targets['internTable']:X};", offsets_rs)
            self.assertIn(f"pub const typeEntity: usize = 0x{expected_targets['entityType']:X};", offsets_rs)
            self.assertIn(f"pub const vtableCamera: usize = 0x{expected_targets['cameraVtable']:X};", offsets_rs)
            for token in (
                "PowerSuit",
                "Titania",
                "Wukong",
                "Volt",
                "Gauss",
                "Nova",
                "Zephyr",
                "FlightJetPack",
                "LotusVehicleAvatar",
                "CombatOperatorAvatar",
                "PickUpAction",
                "PowerCell",
                "DataMass",
                "VoidKey",
                "CipherAction",
                "TacticalHackMarkerInfo",
                "ElevatorUpMarkerInfo",
                "ElevatorDownMarkerInfo",
                "PanicButtonMarkerInfo",
                "ConversationAction",
            ):
                self.assertIn(token, offsets_rs)
            info = json.loads((out / "info.json").read_text(encoding="utf-8"))
            self.assertEqual(info["profile"], "pe_signature_resolved")

    def test_unmatched_patterns_fail_closed_without_stale_static_rvas(self):
        empty_pe = _build_synthetic_pe(b"\x90" * 0x2000, text_rva=self.TEXT_RVA)
        resolved, matched = sig_scanner.scan_rvas(empty_pe)
        self.assertEqual(matched, set())
        self.assertEqual(resolved, {})

    def test_ability_offsets_sha256_gate_resolves_shifted_pe_and_invalidates_on_broken_anchor(self):
        shifted = {
            "avatar_client_owner_handle_off": 0x538,
            "owner_hud_handle_off": 0xC0,
            "owner_hud_fallback_handle_off": 0xB0,
            "hud_abilities_vec_off": 0xE0,
            "hud_disp_timers_vec_off": 0x450,
            "hud_lua_timers_vec_off": 0x460,
            "hud_cpp_timers_vec_off": 0x480,
            "hud_ready_vec_off": 0x4C0,
            "hud_blocked_vec_off": 0x4D0,
            "hud_energy_off": 0x510,
            "ability_channeled_off": 0x640,
            "ability_cooldown_off": 0x668,
            "ability_active_off": 0x680,
        }
        text_va = 0x1000
        rdata_va = 0x2000000
        text = bytearray(b"\xCC" * 0x3000)
        rdata = bytearray(0x2000)
        rcur = 0x10

        def add_str(s: bytes) -> int:
            nonlocal rcur
            rva = rdata_va + rcur
            rdata[rcur : rcur + len(s)] = s
            rdata[rcur + len(s)] = 0
            rcur += len(s) + 2
            return rva

        s_hud_cls = add_str(b"LotusHudRedux")
        s_psa_cls = add_str(b"PowerSuitAbility")
        s_panel = add_str(b"AbilityPanel.Ability")
        s_blocked = add_str(b".Blocked.gotoAndPlay")
        s_dots = add_str(b"AbilityDots.Ability")
        s_atc = add_str(b"AbilityTimerComplete")
        s_uat = add_str(b"UpdateAbilityTimer")
        s_ebar = add_str(b"AbilityPanel.EnergyBar.gotoAndStop")
        s_act = add_str(b")   Active: ")
        s_cd = add_str(b"   Cooldown: ")
        s_inuse = add_str(b"/Lotus/Language/Game/AbilityInUse")

        def emit_lea(pos: int, rex: int, modrm: int, target_rva: int):
            disp = _pack_rip_disp32(text_va, pos, 7, target_rva)
            text[pos : pos + 7] = bytes([rex, 0x8D, modrm]) + disp

        hud_parent_ti = 0x28C1C30
        emit_lea(0x100, 0x48, 0x15, s_hud_cls)
        emit_lea(0x110, 0x48, 0x0D, text_va + 0x180)
        emit_lea(0x120, 0x4C, 0x0D, hud_parent_ti)
        emit_lea(0x130, 0x48, 0x0D, 0x29B4580)

        text[0x400:0x40B] = b"\x48\x8B\x81" + struct.pack("<i", shifted["owner_hud_handle_off"]) + b"\x48\x83\x38\x00"
        text[0x418:0x41F] = b"\x48\x8B\x81" + struct.pack("<i", shifted["owner_hud_fallback_handle_off"])
        emit_lea(0x430, 0x4C, 0x0D, hud_parent_ti)

        text[0x500:0x50D] = b"\x48\x8B\x80" + struct.pack("<i", shifted["avatar_client_owner_handle_off"]) + b"\x48\x8B\x08\x48\x85\xC9"
        text[0x511:0x516] = b"\xE8" + struct.pack("<i", (text_va + 0x400) - (text_va + 0x516))

        text[0x710:0x717] = b"\x48\x8D\xBB" + struct.pack("<i", shifted["hud_abilities_vec_off"])
        emit_lea(0x720, 0x48, 0x35, s_panel)
        emit_lea(0x880, 0x48, 0x05, s_dots)
        text[0x8A0:0x8A7] = b"\x48\x8B\x83" + struct.pack("<i", shifted["hud_ready_vec_off"])
        text[0xA00:0xA07] = b"\x48\x8B\x83" + struct.pack("<i", shifted["hud_blocked_vec_off"])
        emit_lea(0xA20, 0x4C, 0x05, s_blocked)

        text[0x1040:0x1048] = b"\x49\x8B\x84\x24" + struct.pack("<i", shifted["hud_cpp_timers_vec_off"])
        text[0x1200:0x1208] = b"\x49\x8B\x94\x24" + struct.pack("<i", shifted["hud_lua_timers_vec_off"])
        emit_lea(0x1480, 0x48, 0x15, s_atc)
        emit_lea(0x14A0, 0x48, 0x15, s_uat)
        text[0x14B0:0x14B8] = b"\x49\x8B\x84\x24" + struct.pack("<i", shifted["hud_disp_timers_vec_off"])

        text[0x1810:0x1818] = b"\xF3\x0F\x10\x81" + struct.pack("<i", shifted["hud_energy_off"] + 4)
        text[0x1820:0x1828] = b"\xF3\x0F\x10\xB1" + struct.pack("<i", shifted["hud_energy_off"])
        text[0x1830:0x1838] = b"\xF3\x0F\x10\x91" + struct.pack("<i", shifted["hud_energy_off"] + 8)
        emit_lea(0x18B0, 0x48, 0x15, s_ebar)

        emit_lea(0x1A00, 0x48, 0x15, s_act)
        text[0x1A20:0x1A27] = b"\x44\x38\xB2" + struct.pack("<i", shifted["ability_active_off"])
        emit_lea(0x1A80, 0x48, 0x15, s_cd)
        text[0x1A90:0x1A98] = b"\xF3\x0F\x10\x89" + struct.pack("<i", shifted["ability_cooldown_off"])

        text[0x1C10:0x1C17] = b"\x80\xBA" + struct.pack("<i", shifted["ability_channeled_off"]) + b"\x00"
        text[0x1C19:0x1C20] = b"\x80\xBA" + struct.pack("<i", 0x6A5) + b"\x00"
        text[0x1C22:0x1C29] = b"\x80\xBA" + struct.pack("<i", shifted["ability_active_off"]) + b"\x00"
        text[0x1C2B:0x1C32] = b"\x80\xBA" + struct.pack("<i", shifted["ability_active_off"] + 1) + b"\x00"
        emit_lea(0x1D40, 0x48, 0x15, s_inuse)

        # Build PE with both .text and populated .rdata
        dos = bytearray(0x80)
        dos[0:2] = b"MZ"
        struct.pack_into("<I", dos, 0x3C, 0x80)
        coff = struct.pack("<HHIIIHH", 0x8664, 2, 0, 0, 0, 0xF0, 0x0022)
        opt = bytearray(0xF0)
        struct.pack_into("<H", opt, 0, 0x20B)
        sec_text = struct.pack("<8sIIIIIIHHI", b".text\x00\x00\x00", len(text), text_va, len(text), 0x400, 0, 0, 0, 0, 0x60000020)
        sec_rdata = struct.pack("<8sIIIIIIHHI", b".rdata\x00\x00", len(rdata), rdata_va, len(rdata), 0x400 + len(text), 0, 0, 0, 0, 0x40000040)
        pe = bytearray(0x400 + len(text) + len(rdata))
        hdr = dos + b"PE\x00\x00" + coff + opt + sec_text + sec_rdata
        pe[: len(hdr)] = hdr
        pe[0x400 : 0x400 + len(text)] = text
        pe[0x400 + len(text) :] = rdata

        digest, resolved, src = sig_scanner.resolve_ability_offsets_for_build(bytes(pe), entity_dump.EXPECTED_SHA256)
        self.assertEqual(src, "pe_string_anchor_resolved")
        self.assertEqual(resolved, shifted)

        # Matching SHA-256 uses static offsets directly
        _, static_off, src_static = sig_scanner.resolve_ability_offsets_for_build(bytes(pe), digest)
        self.assertEqual(src_static, "static_verified_sha256")
        self.assertEqual(static_off, sig_scanner.STATIC_ABILITY_OFFSETS)

        # Breaking any anchor string strictly invalidates to None
        broken = bytearray(pe)
        idx = broken.find(b")   Active: ")
        broken[idx : idx + 12] = b")   Broken: "
        _, bad_off, src_bad = sig_scanner.resolve_ability_offsets_for_build(bytes(broken), entity_dump.EXPECTED_SHA256)
        self.assertEqual(src_bad, "invalidated_unresolved")
        self.assertIsNone(bad_off)


if __name__ == "__main__":
    unittest.main()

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


def _build_synthetic_pe(text_buf: bytes, text_rva: int = 0x1000, rdata_rva: int = 0x2000000) -> bytes:
    """Build a minimal valid x64 PE buffer with a .text section for read-only signature tests."""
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
    rdata_raw_size = 0x200

    def section_hdr(name: bytes, vsize: int, va: int, raw_size: int, raw_ptr: int, chars: int) -> bytes:
        padded_name = name.ljust(8, b"\x00")[:8]
        return struct.pack("<8sIIIIIIHHI", padded_name, vsize, va, raw_size, raw_ptr, 0, 0, 0, 0, chars)

    sec_text = section_hdr(b".text", len(text_buf), text_rva, text_raw_size, text_raw_ptr, 0x60000020)
    sec_rdata = section_hdr(b".rdata", 0x1000000, rdata_rva, rdata_raw_size, rdata_raw_ptr, 0x40000040)

    hdr = dos + pe_sig + coff + opt + sec_text + sec_rdata
    image = bytearray(rdata_raw_ptr + rdata_raw_size)
    image[: len(hdr)] = hdr
    image[text_raw_ptr : text_raw_ptr + len(text_buf)] = text_buf
    return bytes(image)


class SigScannerTests(unittest.TestCase):
    SHIFT = 0x1480
    TEXT_RVA = 0x1000

    def _shifted_targets(self) -> dict[str, int]:
        return {k: v + self.SHIFT for k, v in sig_scanner.STATIC_RVAS.items()}

    def _emit_hotfix_text(self, targets: dict[str, int]) -> bytes:
        buf = bytearray(0x8000)
        # Pad initial bytes with hotfix prologue shift (+0x1480) so offsets and SHA256 differ.
        buf[: self.SHIFT] = b"\x90" * self.SHIFT
        cursor = self.SHIFT

        def place(prefix: bytes, target_rva: int, suffix: bytes) -> None:
            nonlocal cursor
            insn_len = len(prefix) + 4 + len(suffix)
            # For standard 7-byte mov/lea [rip+disp32] followed by anchor bytes, RIP is after disp32 (len(prefix)+4).
            disp = _pack_rip_disp32(self.TEXT_RVA, cursor, len(prefix) + 4, target_rva)
            blob = prefix + disp + suffix
            buf[cursor : cursor + len(blob)] = blob
            cursor += len(blob) + 0x40

        # 1. contextHandle: mov rax, [rip+disp32]; test rax, rax; jz +0x0C; mov rcx, [rax]; mov rax, [rcx+0x90]
        place(
            bytes.fromhex("48 8B 05"),
            targets["contextHandle"],
            bytes.fromhex("48 85 C0 74 0C 48 8B 08 48 8B 81 90 00 00 00"),
        )
        # 2. contextVtable: lea rax, [rip+disp32]; mov [rcx], rax; mov [rcx+0x90], rdx
        place(
            bytes.fromhex("48 8D 05"),
            targets["contextVtable"],
            bytes.fromhex("48 89 01 48 89 91 90 00 00 00"),
        )
        # 3. regionVtable: lea rax, [rip+disp32]; mov [rcx], rax; mov [rcx+0x200], rdx
        place(
            bytes.fromhex("48 8D 05"),
            targets["regionVtable"],
            bytes.fromhex("48 89 01 48 89 91 00 02 00 00"),
        )
        # 4. internTable: mov rax, [rip+disp32]; mov ecx, [rcx+0x2C]; movzx edx, cx; shl rdx, 4
        place(
            bytes.fromhex("48 8B 05"),
            targets["internTable"],
            bytes.fromhex("8B 49 2C 0F B7 D1 48 C1 E2 04"),
        )
        # 5. entityType: lea rcx, [rip+disp32]; cmp rdx, rcx; jz +0x08; mov rdx, [rdx+0x18]
        place(
            bytes.fromhex("48 8D 0D"),
            targets["entityType"],
            bytes.fromhex("48 3B D1 74 08 48 8B 52 18"),
        )
        # 6. cameraVtable: lea rcx, [rip+disp32]; mov rax, [rax+0x308]; mov rax, [rax]; cmp [rax], rcx
        place(
            bytes.fromhex("48 8D 0D"),
            targets["cameraVtable"],
            bytes.fromhex("48 8B 80 08 03 00 00 48 8B 00 48 39 08"),
        )
        return bytes(buf)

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
        text_buf = self._emit_hotfix_text(expected_targets)
        pe_bytes = _build_synthetic_pe(text_buf, text_rva=self.TEXT_RVA)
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

    def test_unmatched_patterns_fall_back_to_static_rvas(self):
        empty_pe = _build_synthetic_pe(b"\x90" * 0x2000, text_rva=self.TEXT_RVA)
        resolved, matched = sig_scanner.scan_rvas(empty_pe)
        self.assertEqual(matched, set())
        self.assertEqual(resolved, sig_scanner.STATIC_RVAS)


if __name__ == "__main__":
    unittest.main()

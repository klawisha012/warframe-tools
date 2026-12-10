"""Read-only Phase 0 RE probe for Warframe Ability Slots, delegated-suit energy, and Necramech patterns.

Strictly read-only (`PROCESS_QUERY_INFORMATION | PROCESS_VM_READ` via `wfmem.py`; no writes,
no DLL injection). Supports both offline before/after fixture diffing and live process probing.
"""

import argparse
import ctypes
import ctypes.wintypes as wintypes
import json
import math
import struct
import sys
import time
from pathlib import Path

import entity_dump
import sig_scanner
from wfmem import Process

# Confirmed PowerSuit & InventoryController layout offsets (see cs2_export.py & crates/wf_mem/src/vitals.rs).
INVENTORY_CONTROLLER_HANDLE_OFF = 0x8E8
POWER_SUIT_HANDLE_OFF = 0xCD0
SUIT_OWNER_HANDLE_OFF = 0xF8
POWER_SUIT_ENERGY_SHADOW_OFF = 0x39C4
POWER_SUIT_ENERGY_ENCRYPTED_OFF = 0x39C8
POWER_SUIT_ENERGY_DELEGATION_FLAG_OFF = 0x3EE0
POWER_SUIT_ENERGY_DELEGATION_HANDLE_OFF = 0x3EE8
POWER_SUIT_ABILITIES_VEC_OFF = 0x3458

# Verified LotusHudRedux + PowerSuitAbility read-only offsets (zero fragile vtable RVAs).
AVATAR_CLIENT_OWNER_HANDLE_OFF = 0x520
OWNER_HUD_HANDLE_OFF = 0xB0
HUD_ABILITIES_VEC_OFF = 0xD0
HUD_DISP_TIMERS_VEC_OFF = 0x448
HUD_LUA_TIMERS_VEC_OFF = 0x458
HUD_CPP_TIMERS_VEC_OFF = 0x478
HUD_READY_VEC_OFF = 0x4B8
HUD_BLOCKED_VEC_OFF = 0x4C8
HUD_ENERGY_OFF = 0x500
HUD_MAX_ENERGY_OFF = 0x508
ABILITY_CHANNELED_OFF = 0x64C
ABILITY_COOLDOWN_OFF = 0x674
ABILITY_ACTIVE_OFF = 0x688

SHADOW_F32_MASK = 0x1197_D07D
KEY_F32 = 0x8B5D_1835

ABILITY_BAR_SLOT_COUNT = 4
MIN_SLOT_STRIDE = 0x08
MAX_SLOT_STRIDE = 0x400
MAX_TIMER_S = 3600.0
COUNT_ARRAY_DEFAULT_STRIDES = (0x40, 0x48, 0x50, 0x60, 0x80, 0x30, 0x20, 0x100)
MIN_VALID_PTR = 0x10000
MAX_VALID_PTR = 0x7FFF_FFFF_FFFF
DEFAULT_SUIT_SCAN_SIZE = 0x4800
VEHICLE_NECRAMECH = entity_dump.VEHICLE_NECRAMECH


class BufferMem:
    """In-memory read-only memory reader matching `wfmem.Process.read(addr, size)`."""

    def __init__(self, regions: list[tuple[int, bytes]] | None = None):
        self._regions: dict[int, bytearray] = {}
        if regions:
            for base, data in regions:
                self.put_bytes(base, data)

    def put_bytes(self, addr: int, data: bytes) -> None:
        raw = bytes(data)
        # Update existing containing region in place when possible to keep reads fast and contiguous.
        for base, buf in self._regions.items():
            if base <= addr and addr + len(raw) <= base + len(buf):
                off = addr - base
                buf[off : off + len(raw)] = raw
                return
        self._regions[addr] = bytearray(raw)

    def read(self, addr: int, size: int) -> bytes | None:
        if size < 0:
            return None
        if size == 0:
            return b""
        # Fast path: single region covers [addr, addr + size) (prefer most recent write).
        for base, buf in reversed(self._regions.items()):
            if base <= addr and addr + size <= base + len(buf):
                off = addr - base
                return bytes(buf[off : off + size])
        # Fallback: byte-wise assembly across adjacent regions.
        out = bytearray(size)
        for i in range(size):
            a = addr + i
            found = False
            for base, buf in reversed(self._regions.items()):
                if base <= a < base + len(buf):
                    out[i] = buf[a - base]
                    found = True
                    break
            if not found:
                return None
        return bytes(out)

    def to_regions(self) -> list[dict[str, str]]:
        return [
            {"base": hex(base), "hex": bytes(buf).hex()}
            for base, buf in sorted(self._regions.items())
        ]


def _read_u8(mem, addr: int) -> int | None:
    raw = mem.read(addr, 1)
    return raw[0] if raw and len(raw) == 1 else None


def _read_u32(mem, addr: int) -> int | None:
    raw = mem.read(addr, 4)
    return struct.unpack("<I", raw)[0] if raw and len(raw) == 4 else None


def _read_u64(mem, addr: int) -> int | None:
    raw = mem.read(addr, 8)
    return struct.unpack("<Q", raw)[0] if raw and len(raw) == 8 else None


def _is_valid_ptr(addr: int | None) -> bool:
    return addr is not None and MIN_VALID_PTR <= addr <= MAX_VALID_PTR


def _deref_handle(mem, handle_slot_addr: int) -> tuple[int | None, int | None]:
    """Double-deref an engine handle slot: returns (handle_addr, target_obj_addr)."""
    handle = _read_u64(mem, handle_slot_addr)
    if not _is_valid_ptr(handle):
        return (None, None)
    obj = _read_u64(mem, handle)
    if not _is_valid_ptr(obj):
        return (handle, None)
    return (handle, obj)


def decode_enc_f32(raw: int, shadow: int, field_addr: int) -> float | None:
    """Decode Warframe encrypted `f32` stat after verifying shadow ADD and finiteness."""
    if ((raw + SHADOW_F32_MASK) & 0xFFFFFFFF) != (shadow & 0xFFFFFFFF):
        return None
    rot = (((raw << 8) | (raw >> 24)) & 0xFFFFFFFF)
    bits = (rot ^ ((field_addr >> 3) & 0xFFFFFFFF) ^ KEY_F32) & 0xFFFFFFFF
    val = struct.unpack("<f", struct.pack("<I", bits))[0]
    return val if math.isfinite(val) else None


def _read_enc_f32(mem, field_addr: int) -> float | None:
    if field_addr < 4:
        return None
    shadow = _read_u32(mem, field_addr - 4)
    raw = _read_u32(mem, field_addr)
    if shadow is None or raw is None:
        return None
    return decode_enc_f32(raw, shadow, field_addr)


def probe_suit_energy(mem, suit_addr: int) -> dict:
    """Read direct and delegated PowerSuit energy diagnostics (strictly read-only)."""
    direct_energy = _read_enc_f32(mem, suit_addr + POWER_SUIT_ENERGY_ENCRYPTED_OFF)
    deleg_flag = _read_u8(mem, suit_addr + POWER_SUIT_ENERGY_DELEGATION_FLAG_OFF)
    delegated = bool(deleg_flag)
    deleg_handle, deleg_suit = _deref_handle(mem, suit_addr + POWER_SUIT_ENERGY_DELEGATION_HANDLE_OFF)
    deleg_energy = (
        _read_enc_f32(mem, deleg_suit + POWER_SUIT_ENERGY_ENCRYPTED_OFF)
        if deleg_suit is not None
        else None
    )
    effective = deleg_energy if (delegated and deleg_energy is not None) else direct_energy
    return {
        "suit_addr": hex(suit_addr),
        "direct_energy": round(direct_energy, 4) if direct_energy is not None else None,
        "delegation_flag": deleg_flag,
        "delegated": delegated,
        "delegation_handle": hex(deleg_handle) if deleg_handle is not None else None,
        "delegated_suit_addr": hex(deleg_suit) if deleg_suit is not None else None,
        "delegated_energy": round(deleg_energy, 4) if deleg_energy is not None else None,
        "effective_energy": round(effective, 4) if effective is not None else None,
        "offsets": {
            "energyShadow": POWER_SUIT_ENERGY_SHADOW_OFF,
            "energyEncrypted": POWER_SUIT_ENERGY_ENCRYPTED_OFF,
            "energyDelegationFlag": POWER_SUIT_ENERGY_DELEGATION_FLAG_OFF,
            "energyDelegationHandle": POWER_SUIT_ENERGY_DELEGATION_HANDLE_OFF,
        },
    }


def _read_bounded(mem, addr: int, max_size: int) -> bytes:
    """Read up to `max_size` contiguous bytes, stopping cleanly at unreadable page boundaries."""
    direct = mem.read(addr, max_size)
    if direct is not None:
        return direct
    out = bytearray()
    off = 0
    while off < max_size:
        chunk = None
        for step in (256, 64, 16):
            want = min(step, max_size - off)
            if want <= 0:
                continue
            chunk = mem.read(addr + off, want)
            if chunk is not None and len(chunk) == want:
                out.extend(chunk)
                off += want
                break
            chunk = None
        if chunk is None:
            break
    return bytes(out)


def scan_ability_arrays(
    mem,
    suit_addr: int,
    suit_size: int = DEFAULT_SUIT_SCAN_SIZE,
    slot_stride_hint: int | None = None,
) -> list[dict]:
    """Find candidate 4-slot ability bar `{ptr: u64, len: u32}` descriptors on a suit object."""
    suit_bytes = _read_bounded(mem, suit_addr, suit_size)
    candidates: list[dict] = []
    seen: set[tuple[int, int, int]] = set()
    limit = len(suit_bytes) - 12
    for off in range(0, max(0, limit + 1), 8):
        ptr, len_field = struct.unpack_from("<QI", suit_bytes, off)
        if not _is_valid_ptr(ptr) or (ptr % 8) != 0:
            continue
        entries: list[tuple[int, str]] = []
        if (
            MIN_SLOT_STRIDE * ABILITY_BAR_SLOT_COUNT <= len_field <= MAX_SLOT_STRIDE * ABILITY_BAR_SLOT_COUNT
            and len_field % ABILITY_BAR_SLOT_COUNT == 0
        ):
            stride = len_field // ABILITY_BAR_SLOT_COUNT
            if stride % 4 == 0 and (slot_stride_hint is None or stride == slot_stride_hint):
                entries.append((stride, "bytes"))
        elif len_field == ABILITY_BAR_SLOT_COUNT:
            strides = (slot_stride_hint,) if slot_stride_hint is not None else COUNT_ARRAY_DEFAULT_STRIDES
            for stride in strides:
                if MIN_SLOT_STRIDE <= stride <= MAX_SLOT_STRIDE and stride % 4 == 0:
                    entries.append((stride, "count"))

        for stride, len_kind in entries:
            key = (off, ptr, stride)
            if key in seen:
                continue
            if mem.read(ptr, stride * ABILITY_BAR_SLOT_COUNT) is None:
                continue
            seen.add(key)
            candidates.append({
                "ptr_off": off,
                "len_off": off + 8,
                "len_kind": len_kind,
                "array_ptr": ptr,
                "stride": stride,
            })
    return candidates


def _is_sane_timer(val: float) -> bool:
    return math.isfinite(val) and 0.0 <= val <= MAX_TIMER_S


def _analyze_slot_diff(
    before_buf: bytes,
    after_buf: bytes,
    stride: int,
    cast_slot: int | None = None,
    channeled_slot: int | None = None,
    expected_remaining_s: float | None = None,
    expected_cooldown_s: float | None = None,
) -> dict | None:
    b_slots = [before_buf[i * stride : (i + 1) * stride] for i in range(ABILITY_BAR_SLOT_COUNT)]
    a_slots = [after_buf[i * stride : (i + 1) * stride] for i in range(ABILITY_BAR_SLOT_COUNT)]
    changed_slots = [i for i in range(ABILITY_BAR_SLOT_COUNT) if b_slots[i] != a_slots[i]]
    if not changed_slots:
        return None
    if cast_slot is not None and cast_slot not in changed_slots:
        return None

    primary_slot = cast_slot if cast_slot is not None else changed_slots[0]

    # 1. Scan 4-byte aligned f32 timer fields (remaining duration, cooldown).
    f32_candidates: list[dict] = []
    float_byte_mask: set[int] = set()
    for off in range(0, stride - 3, 4):
        b_vals = [struct.unpack_from("<f", s, off)[0] for s in b_slots]
        a_vals = [struct.unpack_from("<f", s, off)[0] for s in a_slots]
        if not (all(_is_sane_timer(v) for v in b_vals) and all(_is_sane_timer(v) for v in a_vals)):
            continue
        deltas = [a_vals[i] - b_vals[i] for i in range(ABILITY_BAR_SLOT_COUNT)]
        if abs(deltas[primary_slot]) < 1e-4:
            continue
        if a_vals[primary_slot] <= 0.0 and b_vals[primary_slot] <= 0.0:
            continue
        float_byte_mask.update(range(off, off + 4))
        f32_candidates.append({
            "offset": off,
            "before": round(b_vals[primary_slot], 4),
            "after": round(a_vals[primary_slot], 4),
            "delta": round(deltas[primary_slot], 4),
        })

    # 2. Scan u8 boolean flag fields (active, channeled, usable), ignoring bytes inside changed f32 timers.
    dynamic_flags: list[dict] = []
    static_channeled_flags: list[int] = []
    static_usable_flags: list[int] = []
    for off in range(stride):
        if off in float_byte_mask:
            continue
        b_bytes = [s[off] for s in b_slots]
        a_bytes = [s[off] for s in a_slots]
        if not (all(v in (0, 1) for v in b_bytes) and all(v in (0, 1) for v in a_bytes)):
            continue
        changed_on = [i for i in range(ABILITY_BAR_SLOT_COUNT) if b_bytes[i] != a_bytes[i]]
        if changed_on:
            dynamic_flags.append({
                "offset": off,
                "before": b_bytes,
                "after": a_bytes,
                "changed_slots": changed_on,
            })
        elif all(v == 1 for v in b_bytes) and all(v == 1 for v in a_bytes):
            static_usable_flags.append(off)
        elif channeled_slot is not None and all(
            a_bytes[i] == (1 if i == channeled_slot else 0) for i in range(ABILITY_BAR_SLOT_COUNT)
        ):
            static_channeled_flags.append(off)

    # 3. Disambiguate active vs channeled vs usable flags.
    active_off: int | None = None
    channeled_off: int | None = None
    usable_off: int | None = None
    cast_rise = [
        f["offset"]
        for f in dynamic_flags
        if f["before"][primary_slot] == 0 and f["after"][primary_slot] == 1
    ]
    if channeled_slot is not None and channeled_slot != primary_slot:
        shared_rise = [
            f["offset"]
            for f in dynamic_flags
            if f["before"][primary_slot] == 0
            and f["after"][primary_slot] == 1
            and f["before"][channeled_slot] == 0
            and f["after"][channeled_slot] == 1
        ]
        if shared_rise:
            active_off = shared_rise[0]
        elif cast_rise:
            active_off = cast_rise[0]

        chan_only_rise = [
            f["offset"]
            for f in dynamic_flags
            if f["offset"] != active_off
            and f["before"][channeled_slot] == 0
            and f["after"][channeled_slot] == 1
            and f["after"][primary_slot] == 0
        ]
        if chan_only_rise:
            channeled_off = chan_only_rise[0]
        elif static_channeled_flags:
            channeled_off = static_channeled_flags[0]
    else:
        if cast_rise:
            active_off = cast_rise[0]
            if len(cast_rise) >= 2:
                channeled_off = cast_rise[1]
        if channeled_off is None and static_channeled_flags:
            channeled_off = static_channeled_flags[0]

    # Prefer a flag that dropped 1 -> 0 on the cast slot (usable -> on-cooldown/active), else static 1 across all slots.
    cast_drop = [
        f["offset"]
        for f in dynamic_flags
        if f["offset"] not in (active_off, channeled_off)
        and f["before"][primary_slot] == 1
        and f["after"][primary_slot] == 0
    ]
    if cast_drop:
        usable_off = cast_drop[0]
    elif static_usable_flags:
        usable_off = static_usable_flags[0]

    # 4. Disambiguate remaining_s vs cooldown_s f32 timers.
    remaining_off: int | None = None
    cooldown_off: int | None = None
    pool = list(f32_candidates)

    if expected_remaining_s is not None and pool:
        best = min(pool, key=lambda c: (abs(c["after"] - expected_remaining_s), c["offset"]))
        remaining_off = best["offset"]
        pool = [c for c in pool if c["offset"] != remaining_off]

    if expected_cooldown_s is not None and pool:
        best = min(pool, key=lambda c: (abs(c["after"] - expected_cooldown_s), c["offset"]))
        cooldown_off = best["offset"]
        pool = [c for c in pool if c["offset"] != cooldown_off]

    if pool:
        # Without explicit hints, buff remaining duration typically exceeds cast cooldown.
        ordered = sorted(pool, key=lambda c: (-c["after"], c["offset"]))
        if remaining_off is None:
            remaining_off = ordered.pop(0)["offset"]
        if cooldown_off is None and ordered:
            cooldown_off = ordered.pop(0)["offset"]

    if (
        active_off is None
        and remaining_off is None
        and cooldown_off is None
        and channeled_off is None
        and usable_off is None
    ):
        return None

    return {
        "changed_slots": changed_slots,
        "primary_slot": primary_slot,
        "active_off": active_off,
        "remaining_off": remaining_off,
        "cooldown_off": cooldown_off,
        "channeled_off": channeled_off,
        "usable_off": usable_off,
        "f32_candidates": f32_candidates,
        "flag_candidates": dynamic_flags,
        "static_channeled_candidates": static_channeled_flags,
        "static_usable_candidates": static_usable_flags,
    }


def diff_ability_snapshots(
    before_mem,
    after_mem,
    suit_addr: int,
    suit_size: int = DEFAULT_SUIT_SCAN_SIZE,
    cast_slot: int | None = None,
    channeled_slot: int | None = None,
    expected_remaining_s: float | None = None,
    expected_cooldown_s: float | None = None,
    slot_stride_hint: int | None = None,
) -> dict:
    """Compare before/after PowerSuit memory snapshots to discover 4-slot ability bar offsets."""
    before_arrays = scan_ability_arrays(before_mem, suit_addr, suit_size, slot_stride_hint)
    after_arrays = {
        (a["ptr_off"], a["array_ptr"], a["stride"]): a
        for a in scan_ability_arrays(after_mem, suit_addr, suit_size, slot_stride_hint)
    }

    candidates: list[dict] = []
    for arr in before_arrays:
        key = (arr["ptr_off"], arr["array_ptr"], arr["stride"])
        if key not in after_arrays:
            continue
        total = arr["stride"] * ABILITY_BAR_SLOT_COUNT
        b_buf = before_mem.read(arr["array_ptr"], total)
        a_buf = after_mem.read(arr["array_ptr"], total)
        if b_buf is None or a_buf is None or len(b_buf) != total or len(a_buf) != total:
            continue
        analysis = _analyze_slot_diff(
            b_buf,
            a_buf,
            arr["stride"],
            cast_slot=cast_slot,
            channeled_slot=channeled_slot,
            expected_remaining_s=expected_remaining_s,
            expected_cooldown_s=expected_cooldown_s,
        )
        if analysis is None:
            continue

        score = (
            (4 if analysis["active_off"] is not None else 0)
            + (4 if analysis["remaining_off"] is not None else 0)
            + (3 if analysis["cooldown_off"] is not None else 0)
            + (3 if analysis["channeled_off"] is not None else 0)
            + (2 if analysis["usable_off"] is not None else 0)
            + (2 if arr["len_kind"] == "bytes" else 0)
            + (2 if len(analysis["changed_slots"]) <= 2 else 0)
        )
        candidates.append({
            "score": score,
            "ptr_off": arr["ptr_off"],
            "len_off": arr["len_off"],
            "len_kind": arr["len_kind"],
            "array_ptr": hex(arr["array_ptr"]),
            "stride": arr["stride"],
            **analysis,
        })

    candidates.sort(key=lambda c: (-c["score"], c["ptr_off"], c["stride"]))
    best = candidates[0] if candidates else None

    energy_before = probe_suit_energy(before_mem, suit_addr)
    energy_after = probe_suit_energy(after_mem, suit_addr)
    e0 = energy_before["effective_energy"]
    e1 = energy_after["effective_energy"]
    energy_delta = round(e1 - e0, 4) if (e0 is not None and e1 is not None) else None

    resolved = {
        "ABILITY_BAR_PTR_OFF": best["ptr_off"] if best else None,
        "ABILITY_BAR_LEN_OFF": best["len_off"] if best else None,
        "ABILITY_SLOT_STRIDE": best["stride"] if best else None,
        "ABILITY_ACTIVE_OFF": best["active_off"] if best else None,
        "ABILITY_REMAINING_OFF": best["remaining_off"] if best else None,
        "ABILITY_COOLDOWN_OFF": best["cooldown_off"] if best else None,
        "ABILITY_CHANNELED_OFF": best["channeled_off"] if best else None,
        "ABILITY_USABLE_OFF": best["usable_off"] if best else None,
    }
    return {
        "suit_addr": hex(suit_addr),
        "slot_count": ABILITY_BAR_SLOT_COUNT,
        "resolved_offsets": resolved,
        "best_candidate": best,
        "candidates": candidates,
        "energy": {
            "before": energy_before,
            "after": energy_after,
            "delta": energy_delta,
        },
        "vehicle_necramech": list(VEHICLE_NECRAMECH),
    }


def is_necramech_hierarchy(type_hierarchy: list[str]) -> bool:
    """Return True if an RTTI hierarchy matches any VEHICLE_NECRAMECH pattern."""
    low_patterns = tuple(p.lower() for p in VEHICLE_NECRAMECH)
    return any(
        pat in name.lower()
        for name in type_hierarchy
        for pat in low_patterns
    )


def _parse_addr(val) -> int:
    return int(val, 16) if isinstance(val, str) else int(val)


def _read_sso_string(mem, entry_addr: int) -> str | None:
    raw = mem.read(entry_addr, 16)
    if not raw or len(raw) != 16:
        return None
    tag = raw[15]
    if tag == 0xFF:
        ptr = struct.unpack_from("<Q", raw, 0)[0]
        blen = struct.unpack_from("<I", raw, 8)[0] & 0x0FFF_FFFF
        if blen == 0:
            return ""
        if not _is_valid_ptr(ptr) or blen > 64:
            return None
        buf = mem.read(ptr, blen)
        return buf.decode("utf-8", errors="replace") if buf is not None else None
    if tag <= 0x0F:
        slen = 15 - tag
        return raw[:slen].decode("utf-8", errors="replace")
    return None


def _parse_timer_text(text: str | None) -> float:
    if not text:
        return 0.0
    s = text.strip().rstrip("\x00").strip()
    if not s:
        return 0.0
    if ":" in s:
        parts = s.split(":", 1)
        try:
            total = float(parts[0].strip()) * 60.0 + float(parts[1].strip())
            return total if math.isfinite(total) and 0.0 <= total <= MAX_TIMER_S else 0.0
        except ValueError:
            return 0.0
    try:
        val = float(s[:-1].strip() if s.endswith("s") else s)
        return val if math.isfinite(val) and 0.0 <= val <= MAX_TIMER_S else 0.0
    except ValueError:
        return 0.0


def _read_type_info_name(mem, module_base: int, intern_table_rva: int, obj_addr: int) -> str | None:
    if not module_base or not intern_table_rva or not _is_valid_ptr(obj_addr):
        return None
    desc = _read_u64(mem, obj_addr + 8)
    if not _is_valid_ptr(desc):
        return None
    intern_id = _read_u32(mem, desc + 0x2C)
    if intern_id is None:
        return None
    table = _read_u64(mem, module_base + intern_table_rva)
    if not _is_valid_ptr(table):
        return None
    bucket = _read_u64(mem, table + (intern_id & 0xFFFF) * 16)
    if not _is_valid_ptr(bucket):
        return None
    raw = mem.read(bucket + (intern_id >> 16), 64)
    if not raw:
        return None
    nul = raw.find(b"\x00")
    if nul <= 0:
        return None
    part = raw[:nul]
    if not all(0x20 <= b < 0x7F for b in part):
        return None
    return part.decode("ascii")


def _verify_object_type(
    mem,
    module_base: int,
    obj_addr: int,
    intern_table_rva: int,
    expected_class_name: str,
) -> bool:
    if not intern_table_rva or not _is_valid_ptr(obj_addr):
        return False
    table_raw = mem.read(module_base + intern_table_rva, 8)
    if not table_raw or len(table_raw) != 8:
        return False
    table = struct.unpack("<Q", table_raw)[0]
    desc_raw = mem.read(obj_addr + 8, 8)
    if not _is_valid_ptr(table) or not desc_raw or len(desc_raw) != 8:
        return False
    cur = struct.unpack("<Q", desc_raw)[0]
    seen: set[int] = set()
    for _ in range(64):
        if not _is_valid_ptr(cur) or cur in seen:
            return False
        seen.add(cur)
        id_raw = mem.read(cur + 0x2C, 4)
        if not id_raw or len(id_raw) != 4:
            return False
        intern_id = struct.unpack("<I", id_raw)[0]
        bucket_raw = mem.read(table + (intern_id & 0xFFFF) * 16, 8)
        if not bucket_raw or len(bucket_raw) != 8:
            return False
        bucket_base = struct.unpack("<Q", bucket_raw)[0]
        if not _is_valid_ptr(bucket_base):
            return False
        s_raw = mem.read(bucket_base + (intern_id >> 16), 64)
        if not s_raw:
            return False
        nul = s_raw.find(b"\x00")
        if nul <= 0:
            return False
        try:
            name = s_raw[:nul].decode("ascii")
        except UnicodeDecodeError:
            return False
        if name == expected_class_name:
            return True
        parent_raw = mem.read(cur + 0x18, 8)
        if not parent_raw or len(parent_raw) != 8:
            return False
        cur = struct.unpack("<Q", parent_raw)[0]
    return False


def probe_hud_ability_bar(
    mem,
    avatar_addr: int,
    module_base: int,
    offsets: dict[str, int] | None = None,
    intern_table_rva: int = 0,
) -> dict | None:
    """Decode the live 4-slot ability bar via verified LotusHudRedux + PowerSuitAbility offsets.

    Validates both classes strictly via `TypeInfo` (`obj + 0x08 -> internTable`, zero vtable RVAs).
    When `offsets` is explicitly `{}` (empty dict, e.g. invalidated after a patch), fails closed (`None`).
    """
    if not _is_valid_ptr(avatar_addr) or not module_base:
        return None
    if offsets is None:
        off = sig_scanner.STATIC_ABILITY_OFFSETS
    else:
        off = offsets
    req = (
        "avatar_client_owner_handle_off",
        "owner_hud_handle_off",
        "hud_abilities_vec_off",
        "hud_disp_timers_vec_off",
        "hud_lua_timers_vec_off",
        "hud_cpp_timers_vec_off",
        "hud_ready_vec_off",
        "hud_blocked_vec_off",
        "hud_energy_off",
        "ability_channeled_off",
        "ability_cooldown_off",
        "ability_active_off",
    )
    if any(not off.get(k) for k in req):
        return None
    effective_intern = intern_table_rva or (
        sig_scanner.STATIC_RVAS["internTable"] if offsets is None else 0
    )
    if not effective_intern:
        return None

    _, owner = _deref_handle(mem, avatar_addr + off["avatar_client_owner_handle_off"])
    if not _is_valid_ptr(owner):
        return None
    hud = 0
    for slot_off in (off["owner_hud_handle_off"], off.get("owner_hud_fallback_handle_off", 0)):
        if not slot_off:
            continue
        _, cand = _deref_handle(mem, owner + slot_off)
        if _is_valid_ptr(cand) and _verify_object_type(mem, module_base, cand, effective_intern, "LotusHudRedux"):
            hud = cand
            break
    if not hud:
        return None

    ab_hdr = mem.read(hud + off["hud_abilities_vec_off"], 12)
    if not ab_hdr or len(ab_hdr) != 12:
        return None
    ab_ptr, ab_len = struct.unpack("<QI", ab_hdr)
    if not _is_valid_ptr(ab_ptr) or ab_len == 0 or (ab_len % 8) != 0:
        return None
    total_slots = ab_len // 8
    if total_slots > 32:
        return None

    def _vec(vec_off: int) -> tuple[int, int]:
        hdr = mem.read(hud + vec_off, 12)
        if not hdr or len(hdr) != 12:
            return (0, 0)
        return struct.unpack("<QI", hdr)

    disp_ptr, disp_len = _vec(off["hud_disp_timers_vec_off"])
    lua_ptr, lua_len = _vec(off["hud_lua_timers_vec_off"])
    cpp_ptr, cpp_len = _vec(off["hud_cpp_timers_vec_off"])
    ready_ptr, ready_len = _vec(off["hud_ready_vec_off"])
    blk_ptr, blk_len = _vec(off["hud_blocked_vec_off"])

    energy_raw = mem.read(hud + off["hud_energy_off"], 12)
    hud_energy = None
    hud_max_energy = None
    if energy_raw and len(energy_raw) == 12:
        e_cur, _, e_max = struct.unpack("<fff", energy_raw)
        if math.isfinite(e_cur) and 0.0 <= e_cur <= 100000.0:
            hud_energy = e_cur
        if math.isfinite(e_max) and 0.0 <= e_max <= 100000.0:
            hud_max_energy = e_max

    slots: list[dict] = []
    for idx in range(min(ABILITY_BAR_SLOT_COUNT, total_slots)):
        _, ab = _deref_handle(mem, ab_ptr + idx * 8)
        if not _is_valid_ptr(ab) or not _verify_object_type(
            mem, module_base, ab, effective_intern, "PowerSuitAbility"
        ):
            return None
        raw_active = _read_u8(mem, ab + off["ability_active_off"])
        raw_channeled = _read_u8(mem, ab + off["ability_channeled_off"])
        cd_raw = mem.read(ab + off["ability_cooldown_off"], 4)
        if raw_active not in (0, 1) or raw_channeled not in (0, 1) or not cd_raw or len(cd_raw) != 4:
            return None
        cooldown_s = struct.unpack("<f", cd_raw)[0]
        if not math.isfinite(cooldown_s) or not (0.0 <= cooldown_s <= MAX_TIMER_S):
            return None

        ready = _read_u8(mem, ready_ptr + idx) if (_is_valid_ptr(ready_ptr) and idx < ready_len) else None
        blocked = _read_u8(mem, blk_ptr + idx) if (_is_valid_ptr(blk_ptr) and idx < blk_len) else None
        if ready not in (0, 1) or blocked not in (0, 1):
            return None

        cpp_t = 0.0
        if _is_valid_ptr(cpp_ptr) and (idx + 1) * 16 <= cpp_len:
            sv = mem.read(cpp_ptr + idx * 16, 12)
            if sv and len(sv) == 12:
                vptr, vlen = struct.unpack("<QI", sv)
                if _is_valid_ptr(vptr) and 0 < vlen <= 16 * 64 and (vlen % 16) == 0:
                    vraw = mem.read(vptr, vlen)
                    if vraw and len(vraw) == vlen:
                        for j in range(vlen // 16):
                            tv = struct.unpack_from("<f", vraw, j * 16 + 8)[0]
                            if math.isfinite(tv) and 0.0 <= tv <= MAX_TIMER_S:
                                cpp_t = max(cpp_t, tv)

        lua_s = _read_sso_string(mem, lua_ptr + idx * 16) if (_is_valid_ptr(lua_ptr) and (idx + 1) * 16 <= lua_len) else ""
        disp_s = _read_sso_string(mem, disp_ptr + idx * 16) if (_is_valid_ptr(disp_ptr) and (idx + 1) * 16 <= disp_len) else ""
        lua_t = _parse_timer_text(lua_s)
        disp_t = _parse_timer_text(disp_s)
        exact_t = max(cpp_t, lua_t)
        remaining_s = exact_t if exact_t > 0.0 else (0.0 if cooldown_s > 0.0 else disp_t)

        slots.append({
            "slot": idx + 1,
            "ability_addr": hex(ab),
            "active": bool(raw_active) or remaining_s > 0.0,
            "remaining_s": round(remaining_s, 3),
            "cooldown_s": round(cooldown_s, 3),
            "channeled": bool(raw_channeled),
            "usable": bool(ready) and not bool(blocked),
            "disp_timer_text": disp_s or "",
            "lua_timer_text": lua_s or "",
        })

    return {
        "hud_addr": hex(hud),
        "total_slots": total_slots,
        "energy": hud_energy,
        "max_energy": hud_max_energy,
        "slots": slots,
    }


def probe_live_snapshot(
    mem,
    snapshot: dict,
    suit_size: int = DEFAULT_SUIT_SCAN_SIZE,
    slot_stride_hint: int | None = None,
    module_base: int | None = None,
    ability_offsets: dict[str, int] | None = None,
    ability_offsets_source: str | None = None,
    intern_table_rva: int = 0,
) -> dict:
    """Inspect a captured entity registry snapshot + live memory for active suit, energy, arrays, and Necramech."""
    objects = snapshot.get("objects", [])
    by_addr: dict[int, dict] = {}
    avatar_addr: int | None = None
    necramech_entities: list[dict] = []

    for obj in objects:
        addr = _parse_addr(obj["address"])
        by_addr[addr] = obj
        hier = obj.get("type_hierarchy", [])
        if avatar_addr is None and "TennoAvatar" in hier:
            avatar_addr = addr
        if is_necramech_hierarchy(hier):
            necramech_entities.append({
                "address": hex(addr),
                "type": obj.get("type", "Unknown"),
                "type_hierarchy": hier,
            })

    ic_addr: int | None = None
    suit_addr: int | None = None
    if avatar_addr is not None:
        _, ic_addr = _deref_handle(mem, avatar_addr + INVENTORY_CONTROLLER_HANDLE_OFF)
        if ic_addr is not None:
            _, suit_addr = _deref_handle(mem, ic_addr + POWER_SUIT_HANDLE_OFF)

    # Fallback: first PowerSuit in registry if avatar -> IC -> PowerSuit handle chain is unavailable.
    if suit_addr is None:
        for obj in objects:
            if "PowerSuit" in obj.get("type_hierarchy", []):
                suit_addr = _parse_addr(obj["address"])
                break

    suit_obj = by_addr.get(suit_addr) if suit_addr is not None else None
    suit_class = suit_obj.get("type") if suit_obj else None
    energy = probe_suit_energy(mem, suit_addr) if suit_addr is not None else None
    arrays = (
        scan_ability_arrays(mem, suit_addr, suit_size=suit_size, slot_stride_hint=slot_stride_hint)
        if suit_addr is not None
        else []
    )
    effective_ab_offsets = (
        {} if ability_offsets_source == "invalidated_unresolved" else ability_offsets
    )
    hud_bar = (
        probe_hud_ability_bar(
            mem,
            avatar_addr,
            module_base,
            offsets=effective_ab_offsets,
            intern_table_rva=intern_table_rva,
        )
        if avatar_addr is not None and module_base
        else None
    )
    return {
        "pid": snapshot.get("pid"),
        "avatar_addr": hex(avatar_addr) if avatar_addr is not None else None,
        "inventory_controller_addr": hex(ic_addr) if ic_addr is not None else None,
        "suit_addr": hex(suit_addr) if suit_addr is not None else None,
        "suit_class": suit_class,
        "energy": energy,
        "ability_offsets_source": ability_offsets_source,
        "hud_ability_offsets": ability_offsets,
        "hud_ability_bar": hud_bar,
        "array_candidates": [
            {
                "ptr_off": a["ptr_off"],
                "len_off": a["len_off"],
                "len_kind": a["len_kind"],
                "array_ptr": hex(a["array_ptr"]),
                "stride": a["stride"],
            }
            for a in arrays
        ],
        "necramech_entities": necramech_entities,
        "resolved_offsets": {
            "ABILITY_BAR_PTR_OFF": None,
            "ABILITY_BAR_LEN_OFF": None,
            "ABILITY_SLOT_STRIDE": None,
            "ABILITY_ACTIVE_OFF": None,
            "ABILITY_REMAINING_OFF": None,
            "ABILITY_COOLDOWN_OFF": None,
            "ABILITY_CHANNELED_OFF": None,
            "ABILITY_USABLE_OFF": None,
        },
        "vehicle_necramech": list(VEHICLE_NECRAMECH),
    }


def capture_live_suit_mem(
    mem,
    suit_addr: int,
    suit_size: int = DEFAULT_SUIT_SCAN_SIZE,
    slot_stride_hint: int | None = None,
) -> BufferMem:
    """Capture PowerSuit bytes, candidate 4-slot array buffers, and delegated suit energy region."""
    snap_mem = BufferMem()
    suit_bytes = _read_bounded(mem, suit_addr, suit_size)
    if suit_bytes:
        snap_mem.put_bytes(suit_addr, suit_bytes)
    for arr in scan_ability_arrays(mem, suit_addr, suit_size=suit_size, slot_stride_hint=slot_stride_hint):
        buf = mem.read(arr["array_ptr"], arr["stride"] * ABILITY_BAR_SLOT_COUNT)
        if buf is not None:
            snap_mem.put_bytes(arr["array_ptr"], buf)
    deleg_handle, deleg_suit = _deref_handle(mem, suit_addr + POWER_SUIT_ENERGY_DELEGATION_HANDLE_OFF)
    if deleg_handle is not None and deleg_suit is not None:
        snap_mem.put_bytes(deleg_handle, struct.pack("<Q", deleg_suit))
        # Capture the shadow+encrypted energy pair on the delegated suit.
        energy_pair = mem.read(deleg_suit + POWER_SUIT_ENERGY_SHADOW_OFF, 8)
        if energy_pair is not None:
            snap_mem.put_bytes(deleg_suit + POWER_SUIT_ENERGY_SHADOW_OFF, energy_pair)
    return snap_mem


def save_fixture(
    path: Path | str,
    suit_addr: int,
    mem: BufferMem,
    suit_size: int = DEFAULT_SUIT_SCAN_SIZE,
    objects: list[dict] | None = None,
) -> None:
    """Persist a deterministic offline memory fixture JSON for diff probing."""
    payload = {
        "suit_addr": hex(suit_addr),
        "suit_size": suit_size,
        "regions": mem.to_regions(),
        "objects": objects or [],
    }
    Path(path).write_text(json.dumps(payload, ensure_ascii=False, indent=2, sort_keys=True) + "\n", encoding="utf-8")


def load_fixture(path: Path | str) -> tuple[int, int, BufferMem, list[dict]]:
    """Load an offline memory fixture JSON into `(suit_addr, suit_size, BufferMem, objects)`."""
    data = json.loads(Path(path).read_text(encoding="utf-8"))
    suit_addr = _parse_addr(data["suit_addr"])
    suit_size = int(data.get("suit_size", DEFAULT_SUIT_SCAN_SIZE))
    mem = BufferMem()
    for reg in data.get("regions", []):
        mem.put_bytes(_parse_addr(reg["base"]), bytes.fromhex(reg["hex"]))
    return suit_addr, suit_size, mem, data.get("objects", [])


def render_json(report: dict) -> str:
    """Emit deterministic formatted JSON for a probe or diff report."""
    return json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True) + "\n"


def render_rust_snippet(report: dict) -> str:
    """Emit a copy-pasteable Rust `offsets.rs` snippet for Ability Slots, delegated energy, and Necramech."""
    resolved = report.get("resolved_offsets", {})

    def _const_line(name: str) -> str:
        val = resolved.get(name)
        if val is None:
            return f"pub const {name}: usize = 0x0; // UNVERIFIED"
        return f"pub const {name}: usize = 0x{val:X};"

    necramech_items = ", ".join(f'"{item}"' for item in VEHICLE_NECRAMECH)
    lines = [
        "// Paste into generated/offsets/offsets.rs -> pub mod layout",
        _const_line("ABILITY_BAR_PTR_OFF"),
        _const_line("ABILITY_BAR_LEN_OFF"),
        f"pub const ABILITY_BAR_SLOT_COUNT: usize = {ABILITY_BAR_SLOT_COUNT};",
        _const_line("ABILITY_SLOT_STRIDE"),
        _const_line("ABILITY_ACTIVE_OFF"),
        _const_line("ABILITY_REMAINING_OFF"),
        _const_line("ABILITY_COOLDOWN_OFF"),
        _const_line("ABILITY_CHANNELED_OFF"),
        _const_line("ABILITY_USABLE_OFF"),
        f"pub const powerSuitEnergyDelegationHandle: usize = 0x{POWER_SUIT_ENERGY_DELEGATION_HANDLE_OFF:X};",
        "",
        "// Paste into generated/offsets/offsets.rs -> pub mod entity_catalog",
        f"pub const VEHICLE_NECRAMECH: &[&str] = &[{necramech_items}];",
    ]
    hud_off = report.get("hud_ability_offsets")
    ab_src = report.get("ability_offsets_source")
    if hud_off is not None or ab_src is not None:
        lines.append("")
        lines.append(f"// LotusHudRedux + PowerSuitAbility (source: {ab_src or 'unknown'})")
        if hud_off:
            lines.append("pub const DEFAULT_OFFSETS: AbilityOffsets = AbilityOffsets {")
            for key in sig_scanner.STATIC_ABILITY_OFFSETS:
                raw_v = hud_off.get(key)
                iv = int(raw_v, 16) if isinstance(raw_v, str) else int(raw_v or 0)
                lines.append(f"    {key}: 0x{iv:X},")
            lines.append("    intern_table_rva: STATIC_INTERN_TABLE_RVA,")
            lines.append("};")
        else:
            lines.append("// INVALIDATED: at least one PE string anchor failed; keep fail-closed default")
            lines.append("pub const DEFAULT_OFFSETS: AbilityOffsets = AbilityOffsets::default();")
    return "\n".join(lines) + "\n"


def _read_live_exe_bytes(p: Process) -> bytes:
    query = ctypes.WinDLL("kernel32", use_last_error=True).QueryFullProcessImageNameW
    query.argtypes = [wintypes.HANDLE, wintypes.DWORD, wintypes.LPWSTR, ctypes.POINTER(wintypes.DWORD)]
    query.restype = wintypes.BOOL
    image = ctypes.create_unicode_buffer(32768)
    length = wintypes.DWORD(len(image))
    if not query(p.h, 0, image, ctypes.byref(length)):
        raise OSError(ctypes.get_last_error(), "cannot determine process image path")
    return Path(image.value).read_bytes()


def _resolve_live_rvas(p: Process) -> tuple[str, dict[str, int], set[str]]:
    return entity_dump.resolve_executable_rvas(_read_live_exe_bytes(p))


def _slot_index(one_based: int | None) -> int | None:
    if one_based is None:
        return None
    if not (1 <= one_based <= ABILITY_BAR_SLOT_COUNT):
        raise ValueError(f"slot must be 1..={ABILITY_BAR_SLOT_COUNT}, got {one_based}")
    return one_based - 1


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pid", nargs="?", type=int, help="Warframe PID for live read-only probing")
    parser.add_argument("--pe", type=Path, help="Offline PE binary (Warframe.x64.exe) for SHA-256 + string-anchor offset resolution")
    parser.add_argument("--before", type=Path, help="Offline before-cast fixture JSON")
    parser.add_argument("--after", type=Path, help="Offline after-cast fixture JSON")
    parser.add_argument("--capture-out", type=Path, help="Save live suit memory snapshot to an offline fixture JSON")
    parser.add_argument("--diff-wait", type=float, help="Live mode: capture before, sleep N seconds, capture after, and diff")
    parser.add_argument("--slot", type=int, help="1-based ability slot cast between before/after (1..4)")
    parser.add_argument("--channeled-slot", type=int, help="1-based channeled ability slot (1..4)")
    parser.add_argument("--expected-remaining", type=float, help="Optional expected remaining duration (s) hint")
    parser.add_argument("--expected-cooldown", type=float, help="Optional expected cooldown (s) hint")
    parser.add_argument("--stride", type=int, help="Optional slot stride (bytes) hint for count-based arrays")
    parser.add_argument("--suit-size", type=int, default=DEFAULT_SUIT_SCAN_SIZE, help="Bytes to scan from PowerSuit base")
    parser.add_argument("--json", action="store_true", help="Print deterministic JSON report to stdout")
    parser.add_argument("--rust", action="store_true", help="Print copy-pasteable Rust offsets.rs snippet to stdout")
    parser.add_argument("--output-json", type=Path, help="Write deterministic JSON report to FILE")
    parser.add_argument("--output-rust", type=Path, help="Write Rust offsets.rs snippet to FILE")
    args = parser.parse_args(argv)

    cast_slot = _slot_index(args.slot)
    channeled_slot = _slot_index(args.channeled_slot)

    if args.pe:
        exe_bytes = args.pe.read_bytes()
        digest, active_rvas, matched = entity_dump.resolve_executable_rvas(exe_bytes)
        _, ab_offsets, ab_source = sig_scanner.resolve_ability_offsets_for_build(
            exe_bytes, entity_dump.EXPECTED_SHA256
        )
        report = {
            "executable_sha256": digest,
            "expected_sha256": entity_dump.EXPECTED_SHA256,
            "matched_rvas": len(matched),
            "engine_rvas": {k: hex(v) for k, v in active_rvas.items()},
            "ability_offsets_source": ab_source,
            "hud_ability_offsets": (
                {k: hex(v) for k, v in ab_offsets.items()} if ab_offsets is not None else None
            ),
            "resolved_offsets": {},
            "vehicle_necramech": list(VEHICLE_NECRAMECH),
        }
    elif args.before or args.after:
        if not (args.before and args.after):
            raise ValueError("offline diff requires both --before and --after fixture paths")
        suit_before, size_before, before_mem, _ = load_fixture(args.before)
        suit_after, size_after, after_mem, _ = load_fixture(args.after)
        if suit_before != suit_after:
            raise ValueError(
                f"before/after fixture suit_addr mismatch: {hex(suit_before)} vs {hex(suit_after)}"
            )
        report = diff_ability_snapshots(
            before_mem,
            after_mem,
            suit_before,
            suit_size=min(size_before, size_after, args.suit_size),
            cast_slot=cast_slot,
            channeled_slot=channeled_slot,
            expected_remaining_s=args.expected_remaining,
            expected_cooldown_s=args.expected_cooldown,
            slot_stride_hint=args.stride,
        )
    else:
        pid = args.pid if args.pid is not None else entity_dump.find_warframe_pid()
        p = Process(pid)
        try:
            exe_bytes = _read_live_exe_bytes(p)
            digest, active_rvas, matched = entity_dump.resolve_executable_rvas(exe_bytes)
            _, ab_offsets, ab_source = sig_scanner.resolve_ability_offsets_for_build(
                exe_bytes, entity_dump.EXPECTED_SHA256
            )
            base, p.module_size = p.module_base()
            snap = entity_dump.capture(p, base, rvas=active_rvas)
            live = probe_live_snapshot(
                p,
                snap,
                suit_size=args.suit_size,
                slot_stride_hint=args.stride,
                module_base=base,
                ability_offsets=ab_offsets,
                ability_offsets_source=ab_source,
                intern_table_rva=active_rvas.get("internTable", 0),
            )
            live["executable_sha256"] = digest
            live["matched_rvas"] = len(matched)
            if args.capture_out:
                if live["suit_addr"] is None:
                    raise entity_dump.ReadError("active PowerSuit not found in registry snapshot")
                suit_addr = _parse_addr(live["suit_addr"])
                captured = capture_live_suit_mem(p, suit_addr, suit_size=args.suit_size, slot_stride_hint=args.stride)
                save_fixture(args.capture_out, suit_addr, captured, suit_size=args.suit_size, objects=snap.get("objects"))
                report = live
            elif args.diff_wait is not None:
                if live["suit_addr"] is None:
                    raise entity_dump.ReadError("active PowerSuit not found in registry snapshot")
                suit_addr = _parse_addr(live["suit_addr"])
                before_mem = capture_live_suit_mem(p, suit_addr, suit_size=args.suit_size, slot_stride_hint=args.stride)
                print(f"Captured before-cast snapshot at {hex(suit_addr)}; cast ability within {args.diff_wait:.1f}s...", file=sys.stderr)
                time.sleep(max(0.0, args.diff_wait))
                after_mem = capture_live_suit_mem(p, suit_addr, suit_size=args.suit_size, slot_stride_hint=args.stride)
                report = diff_ability_snapshots(
                    before_mem,
                    after_mem,
                    suit_addr,
                    suit_size=args.suit_size,
                    cast_slot=cast_slot,
                    channeled_slot=channeled_slot,
                    expected_remaining_s=args.expected_remaining,
                    expected_cooldown_s=args.expected_cooldown,
                    slot_stride_hint=args.stride,
                )
                report["executable_sha256"] = digest
                report["suit_class"] = live["suit_class"]
                report["necramech_entities"] = live["necramech_entities"]
            else:
                report = live
        finally:
            p.close()

    json_text = render_json(report)
    rust_text = render_rust_snippet(report)

    if args.output_json:
        args.output_json.write_text(json_text, encoding="utf-8", newline="\n")
    if args.output_rust:
        args.output_rust.write_text(rust_text, encoding="utf-8", newline="\n")

    if args.rust and not args.json:
        sys.stdout.write(rust_text)
    elif args.json and not args.rust:
        sys.stdout.write(json_text)
    elif args.json and args.rust:
        sys.stdout.write(json_text)
        sys.stdout.write("\n")
        sys.stdout.write(rust_text)
    elif not args.output_json and not args.output_rust:
        offs = report.get("resolved_offsets", {})
        print(
            f"suit={report.get('suit_addr')} candidates={len(report.get('candidates', report.get('array_candidates', [])))} "
            f"bar_ptr={hex(offs['ABILITY_BAR_PTR_OFF']) if offs.get('ABILITY_BAR_PTR_OFF') is not None else 'UNVERIFIED'} "
            f"stride={hex(offs['ABILITY_SLOT_STRIDE']) if offs.get('ABILITY_SLOT_STRIDE') is not None else 'UNVERIFIED'}"
        )
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (entity_dump.ReadError, OSError, ValueError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        sys.exit(1)

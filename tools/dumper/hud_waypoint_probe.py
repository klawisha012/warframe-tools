"""Read-only probe for Warframe HUD doorway / objective / extraction waypoints.

Uses `entity_dump.py`, `sig_scanner.py`, and `wfmem.py` (ReadProcessMemory only,
no writes, no DLL injection).

Verified layout on SHA-256 dae100202115919c89440c9ef320f691113ee8dcaf01205cbd180072c35aabdb:
  - Entity + 0x24: u32 flags (ACTIVE_FLAG = 0x80000)
  - Entity + 0x70: [f32; 3] world position
  - MarkerInfo + 0x640: Handle -> LotusHudStatus (HUD overlay status object)
  - MarkerInfo + 0x7D0: Handle -> linked HUD effect entity (NewObjectiveMarker / NewExtractionMarker / NewAttackMarker)
"""

import argparse
import ctypes
import ctypes.wintypes as wintypes
import json
import math
import struct
import sys
from pathlib import Path

import entity_dump
from wfmem import Process

ACTIVE_FLAG = 0x80000
FLAGS_OFFSET = 0x24
POS_OFFSET = 0x70
MARKER_HUD_STATUS_OFFSET = 0x640
MARKER_EFFECT_OFFSET = 0x7D0
MAX_COORD_ABS = 10_000.0
MIN_ORIGIN_NORM = 1e-3

IGNORED_MARKER_TYPES = {
    "ShipFeatureMarkerInfo",
    "HubMarkerInfo",
    "EnterShipMarkerInfo",
    "CrewShipMarkerInfo",
    "CrewShipExtractionMarkerInfoAlwaysInRange",
}


def is_valid_world_pos(pos) -> bool:
    """Reject None, NaN, inf, [0, 0, 0], or out-of-range coordinates (|c| > 10_000)."""
    if pos is None or len(pos) != 3:
        return False
    x, y, z = pos
    if not (math.isfinite(x) and math.isfinite(y) and math.isfinite(z)):
        return False
    if max(abs(x), abs(y), abs(z)) > MAX_COORD_ABS:
        return False
    if math.sqrt(x * x + y * y + z * z) < MIN_ORIGIN_NORM:
        return False
    return True


def classify_waypoint_kind(type_hierarchy: list[str]) -> str | None:
    """Map an entity RTTI hierarchy to extraction / doorway / objective or None."""
    if not type_hierarchy:
        return None
    if any(t in IGNORED_MARKER_TYPES for t in type_hierarchy):
        return None
    low = [t.lower() for t in type_hierarchy]
    if any(
        t in ("exitmarkerinfo", "newextractionmarker") or "extractionmarker" in t
        for t in low
    ):
        return "extraction"
    if any(
        "doorwaymarker" in t or "doormarker" in t or "portalmarker" in t
        for t in low
    ):
        return "doorway"
    if any(
        t in ("objectivemarkerinfo", "newobjectivemarker", "newattackmarker", "attackmarkerinfo")
        or "objectivemarker" in t
        for t in low
    ):
        return "objective"
    return None


def _read_u32(p, addr: int) -> int | None:
    raw = p.read(addr, 4)
    if raw is None or len(raw) != 4:
        return None
    return struct.unpack("<I", raw)[0]


def _read_u64(p, addr: int) -> int | None:
    raw = p.read(addr, 8)
    if raw is None or len(raw) != 8:
        return None
    return struct.unpack("<Q", raw)[0]


def _read_vec3(p, addr: int) -> list[float] | None:
    raw = p.read(addr, 12)
    if raw is None or len(raw) != 12:
        return None
    return list(struct.unpack("<3f", raw))


def read_linked_effect_pos(p, marker_addr: int) -> list[float] | None:
    """Read-only deref of MarkerInfo + 0x7D0 handle -> effect + 0x70 position."""
    handle = _read_u64(p, marker_addr + MARKER_EFFECT_OFFSET)
    if not handle or handle < 0x10000:
        return None
    effect_addr = _read_u64(p, handle)
    if not effect_addr or effect_addr < 0x10000:
        return None
    pos = _read_vec3(p, effect_addr + POS_OFFSET)
    return pos if is_valid_world_pos(pos) else None


def _dist3(a: list[float], b: list[float]) -> float:
    return math.sqrt((a[0] - b[0]) ** 2 + (a[1] - b[1]) ** 2 + (a[2] - b[2]) ** 2)


def extract_hud_waypoints(p, snapshot: dict) -> dict:
    """Inspect captured registry objects and extract validated HUD doorway/objective/extraction waypoints."""
    objects = snapshot.get("objects", [])
    in_orbiter = any(
        o.get("type") in ("TennoShipAvatar", "ShipFeatureMarkerInfo")
        for o in objects
    )
    player_pos = None
    for o in objects:
        if "TennoAvatar" in o.get("type_hierarchy", []) and is_valid_world_pos(o.get("position")):
            player_pos = o["position"]
            break

    extraction_unlocked = False
    hud_status_addrs: set[str] = set()
    candidates: list[dict] = []

    for o in objects:
        hier = o.get("type_hierarchy", [])
        kind = classify_waypoint_kind(hier)
        if kind is None:
            continue
        addr = int(o["address"], 16) if isinstance(o["address"], str) else int(o["address"])
        flags = _read_u32(p, addr + FLAGS_OFFSET)
        active = bool(flags is not None and (flags & ACTIVE_FLAG) != 0)
        is_marker_info = "MarkerInfo" in hier
        if is_marker_info:
            hud_handle = _read_u64(p, addr + MARKER_HUD_STATUS_OFFSET)
            if hud_handle and hud_handle >= 0x10000:
                hud_obj = _read_u64(p, hud_handle)
                if hud_obj and hud_obj >= 0x10000:
                    hud_status_addrs.add(hex(hud_obj))

        if o.get("type") == "NewExtractionMarker" and active:
            extraction_unlocked = True

        effect_pos = read_linked_effect_pos(p, addr) if is_marker_info else None
        raw_pos = o.get("position")
        # Prefer linked live HUD effect pos when valid; fall back to entity +0x70.
        chosen_pos = effect_pos if effect_pos is not None else raw_pos
        valid = is_valid_world_pos(chosen_pos)
        source = f"{o.get('type', 'Unknown')}+0x7D0" if effect_pos is not None else o.get("type", "Unknown")

        candidates.append({
            "kind": kind,
            "type": o.get("type", "Unknown"),
            "address": hex(addr),
            "flags": hex(flags) if flags is not None else None,
            "active": active,
            "pos": chosen_pos if valid else None,
            "valid": valid,
            "source": source,
            "dist_m": round(_dist3(chosen_pos, player_pos), 2) if (valid and player_pos) else None,
        })

    # Priority: active extraction (or ExitMarkerInfo once extraction_unlocked) > active doorway > active objective.
    def _rank(c: dict) -> tuple[int, float]:
        prio = {"extraction": 0, "doorway": 1, "objective": 2}.get(c["kind"], 3)
        dist = c["dist_m"] if c["dist_m"] is not None else 1e9
        return (prio, dist)

    eligible = [
        c for c in candidates
        if c["valid"] and (
            c["active"]
            or (extraction_unlocked and c["type"] == "ExitMarkerInfo")
        )
    ]
    eligible.sort(key=_rank)
    active_waypoint = eligible[0] if eligible else None

    return {
        "pid": snapshot.get("pid"),
        "in_orbiter": in_orbiter,
        "extraction_unlocked": extraction_unlocked,
        "player_pos": player_pos,
        "hud_status_addrs": sorted(hud_status_addrs),
        "active_waypoint": active_waypoint,
        "candidates": candidates,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pid", nargs="?", type=int, help="Warframe PID (auto-detected if omitted)")
    parser.add_argument("--json", action="store_true", help="Emit JSON output")
    args = parser.parse_args()

    pid = args.pid if args.pid is not None else entity_dump.find_warframe_pid()
    p = Process(pid)
    try:
        query = ctypes.WinDLL("kernel32", use_last_error=True).QueryFullProcessImageNameW
        query.argtypes = [wintypes.HANDLE, wintypes.DWORD, wintypes.LPWSTR, ctypes.POINTER(wintypes.DWORD)]
        query.restype = wintypes.BOOL
        image = ctypes.create_unicode_buffer(32768)
        length = wintypes.DWORD(len(image))
        if not query(p.h, 0, image, ctypes.byref(length)):
            raise OSError(ctypes.get_last_error(), "cannot determine process image path")
        exe_bytes = Path(image.value).read_bytes()
        digest, active_rvas, matched = entity_dump.resolve_executable_rvas(exe_bytes)
        base, p.module_size = p.module_base()
        snap = entity_dump.capture(p, base, rvas=active_rvas)
        report = extract_hud_waypoints(p, snap)
        report["executable_sha256"] = digest
        report["matched_rvas"] = len(matched)
    finally:
        p.close()

    if args.json:
        print(json.dumps(report, ensure_ascii=False, indent=2))
    else:
        wp = report["active_waypoint"]
        print(
            f"PID={report['pid']} in_orbiter={report['in_orbiter']} "
            f"extraction_unlocked={report['extraction_unlocked']} "
            f"hud_status={report['hud_status_addrs']} candidates={len(report['candidates'])}"
        )
        if wp:
            print(
                f"Active HUD waypoint: [{wp['kind']}] pos={wp['pos']} "
                f"dist={wp['dist_m']}m src={wp['source']} flags={wp['flags']}"
            )
        else:
            print("Active HUD waypoint: none")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (entity_dump.ReadError, OSError, ValueError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        sys.exit(1)

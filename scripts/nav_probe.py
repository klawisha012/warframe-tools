"""Capture read-only navigation observations; bounds are unverified candidates."""
import argparse
import json
import math
import struct
from datetime import datetime, timezone
from pathlib import Path

import sys as _sys
_sys.path.append(str(__import__("pathlib").Path(__file__).resolve().parent / "rust_overlay" / "dumper"))  # entity_dump moved there
from entity_dump import ReadError, capture, qword, read, resolve
from token_overlay import game_window, verify_build
from wfmem import Process


TYPES = {"RecastNavVolume", "DynamicNavmeshBridge", "DynamicNavMeshVolume", "MapConnectionSpline"}


def candidate_bounds(process, address, position):
    try:
        node = qword(process, address + 0x128)
        data = read(process, node + 0x20, 0x1c)
        lower = struct.unpack_from("<3f", data, 0)
        upper = struct.unpack_from("<3f", data, 0x10)
        if not all(math.isfinite(v) and abs(v) < 1e6 for v in (*lower, *upper)):
            return None
        if not all(a <= x <= b for a, x, b in zip(lower, position, upper)):
            return None
        return {"min": lower, "max": upper}
    except (ReadError, OSError, struct.error):
        return None


def sample(pid=None):
    _, pid = game_window(pid)
    process = Process(pid)
    try:
        verify_build(process)
        base, process.module_size = process.module_base()
        snap = capture(process, base)
        region = resolve(process, base)[2]
        camera = qword(process, qword(process, region + 0x308))
        if qword(process, camera) != base + 0x20B8E28:
            raise ReadError("camera vtable mismatch")
        camera_obj = next((o for o in snap["objects"] if int(o["address"], 16) == camera and o.get("position")), None)
        players = [o for o in snap["objects"] if "TennoAvatar" in o["type_hierarchy"]
                   and o.get("id", -1) >= 0 and o.get("position")]
        if not camera_obj or not players:
            raise ReadError("active player or camera not found")
        player = min(players, key=lambda o: math.dist(o["position"], camera_obj["position"]))
        objects = []
        for obj in snap["objects"]:
            if obj["type"] not in TYPES or obj.get("position") is None:
                continue
            address = int(obj["address"], 16)
            try:
                alive = qword(process, int(obj["handle"], 16)) == address
            except (ReadError, OSError):
                alive = False
            if not alive:
                continue
            objects.append({"type": obj["type"], "address": obj["address"], "position": obj["position"],
                            "candidate_bounds": candidate_bounds(process, address, obj["position"])})
        return {"time_utc": datetime.now(timezone.utc).isoformat(), "pid": pid,
                "region": hex(region), "stable": snap["registry_stable"], "errors": len(snap["errors"]),
                "player": player["position"], "objects": objects}
    finally:
        process.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pid", type=int)
    parser.add_argument("--output", type=Path, required=True, help="new output file (never overwritten)")
    args = parser.parse_args()
    result = sample(args.pid)
    with args.output.open("x", encoding="utf-8") as output:
        json.dump(result, output, ensure_ascii=False, indent=2, allow_nan=False)
        output.write("\n")
    print(f"Saved {len(result['objects'])} navigation objects to {args.output}")


if __name__ == "__main__":
    main()

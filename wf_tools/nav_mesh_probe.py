"""Read candidate navigation polygons from the current game's LevelInfo objects.

This is an experimental probe, not a route planner. Only the executable hash
verified by token_overlay is supported; all access is read-only.
"""
import argparse
import itertools
import json
import math
import struct
from datetime import datetime, timezone
from pathlib import Path

import sys as _sys
_sys.path.append(str(__import__("pathlib").Path(__file__).resolve().parent / "rust_overlay" / "dumper"))  # entity_dump moved there
from entity_dump import ReadError, capture, qword, read
from token_overlay import game_window, verify_build
from wfmem import Process


MESH_VTABLE_RVA = 0x20F5230
MESH_TYPE_RVA = 0x28C3C50
LEVEL_MESH_HANDLE = 0x4D8
MAX_ARRAY_BYTES = 16 * 1024 * 1024


def transform_point(matrix, vertex):
    x, y, z = vertex
    return tuple(x * matrix[k] + y * matrix[4 + k] + z * matrix[8 + k] + matrix[12 + k]
                 for k in range(3))


def decode_polygons(data, vertex_count):
    if len(data) % 10:
        raise ValueError("polygon array length is not a multiple of 10")
    polygons, rejected = [], 0
    for poly in struct.iter_unpack("<5H", data):
        indices = [index for index in poly if index != 0xFFFF]
        if len(indices) not in (3, 4) or any(index >= vertex_count for index in indices):
            rejected += 1
            continue
        polygons.append(indices)
    return polygons, rejected


def array(process, head, offset, stride):
    pointer, size, capacity = struct.unpack_from("<QII", head, offset)
    if not size or size > capacity or size > MAX_ARRAY_BYTES or size % stride:
        raise ReadError(f"invalid candidate array at +{offset:#x}")
    return read(process, pointer, size)


def extract_level(process, base, obj):
    address = int(obj["address"], 16)
    level_handle = int(obj["handle"], 16)
    if qword(process, level_handle) != address:
        raise ReadError("level handle changed")
    data = read(process, address, LEVEL_MESH_HANDLE + 8)
    mesh_handle = struct.unpack_from("<Q", data, LEVEL_MESH_HANDLE)[0]
    mesh = qword(process, mesh_handle)
    head = read(process, mesh, 0x120)
    vtable, descriptor, self_handle = struct.unpack_from("<QQQ", head)
    if (vtable != base + MESH_VTABLE_RVA or descriptor != base + MESH_TYPE_RVA
            or self_handle != mesh_handle):
        raise ReadError("candidate is not a validated NavMeshRuntime")
    matrix = struct.unpack_from("<16f", data, 0xA0)
    if not all(math.isfinite(x) and abs(x) < 1e6 for x in matrix):
        raise ReadError("invalid level transform")
    raw_vertices = array(process, head, 0x38, 12)
    raw_polygons = array(process, head, 0x48, 10)
    vertices = [transform_point(matrix, xyz) for xyz in struct.iter_unpack("<3f", raw_vertices)]
    if not all(math.isfinite(x) and abs(x) < 1e6 for x in itertools.chain.from_iterable(vertices)):
        raise ReadError("invalid candidate vertex")
    polygons, rejected = decode_polygons(raw_polygons, len(vertices))
    if qword(process, level_handle) != address or qword(process, mesh_handle) != mesh:
        raise ReadError("level or mesh handle changed")
    return {"level_address": obj["address"], "mesh_address": hex(mesh), "position": obj.get("position"),
            "transform": matrix, "vertices_world": vertices, "polygons": polygons,
            "rejected_polygons": rejected, "complete": rejected == 0}


def sample(pid=None):
    _, pid = game_window(pid)
    process = Process(pid)
    try:
        verify_build(process)
        base, process.module_size = process.module_base()
        snap = capture(process, base)
        meshes = []
        for obj in snap["objects"]:
            if "LevelInfo" not in obj["type_hierarchy"]:
                continue
            try:
                meshes.append(extract_level(process, base, obj))
            except (ReadError, OSError, ValueError, struct.error):
                continue
        return {"time_utc": datetime.now(timezone.utc).isoformat(), "pid": pid,
                "registry_stable": snap["registry_stable"], "registry_read_errors": len(snap["errors"]),
                "mesh_count": len(meshes), "meshes": meshes}
    finally:
        process.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pid", type=int)
    parser.add_argument("--output", type=Path, required=True, help="new JSON file; never overwritten")
    args = parser.parse_args()
    result = sample(args.pid)
    with args.output.open("x", encoding="utf-8") as out:
        json.dump(result, out, ensure_ascii=False, separators=(",", ":"), allow_nan=False)
        out.write("\n")
    print(f"Saved {result['mesh_count']} candidate meshes; "
          f"{sum(m['rejected_polygons'] for m in result['meshes'])} invalid polygons omitted")


if __name__ == "__main__":
    main()

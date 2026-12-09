"""Read the current Warframe RegionMgr object registry without modifying the process.

Offsets apply to SHA-256 ddfde1fcc67a8896b81703939438ac2d621e074ecd974b1aed6163a21eebb3fd.
Usage: python entity_dump.py [PID] [--output DIR] [--entities-output FILE] [--samples FILE]
PID is detected automatically; --output defaults to output/ next to this script.
Field observations accumulate across runs (levels) of the same build in --samples (layout_samples.json).
Addresses in the optional entity snapshot are session-local.
"""
import argparse
import ctypes
import ctypes.wintypes as wintypes
import datetime
import hashlib
import json
import math
import struct
import sys
from collections import Counter
from pathlib import Path

import sig_scanner
from wfmem import Process

EXPECTED_SHA256 = "ddfde1fcc67a8896b81703939438ac2d621e074ecd974b1aed6163a21eebb3fd"
CONTEXT_HANDLE_RVA = 0x27B8010
CONTEXT_VTABLE_RVA = 0x21B4BB8
REGION_VTABLE_RVA = 0x21B8958
INTERN_TABLE_RVA = 0x28AF250
ENTITY_TYPE_RVA = 0x28E0960
MAX_BYTES = 64 * 1024 * 1024
VEHICLE_NECRAMECH = ("Voidrig", "Bonewidow", "Necramech", "MechAvatar", "LotusMechAvatar")


def register_entity_catalog(catalog=None):
    """Ensure VEHICLE_NECRAMECH patterns are registered alongside VEHICLE_ARCHWING/VEHICLE_KDRIVE."""
    if catalog is None:
        import cs2_export
        catalog = cs2_export.ENTITY_CATALOG
    slices = catalog.setdefault("slices", {})
    ordered = {}
    inserted = False
    for key, val in slices.items():
        if key == "VEHICLE_NECRAMECH":
            continue
        ordered[key] = val
        if key == "VEHICLE_KDRIVE":
            ordered["VEHICLE_NECRAMECH"] = VEHICLE_NECRAMECH
            inserted = True
    if not inserted:
        ordered["VEHICLE_NECRAMECH"] = VEHICLE_NECRAMECH
    slices.clear()
    slices.update(ordered)
    return catalog


def export_catalog(result, output_dir, offsets=None, profile="verified_static_build_profile"):
    """Export cs2-dumper artifacts with VEHICLE_NECRAMECH registered in the entity catalog."""
    import cs2_export
    register_entity_catalog(cs2_export.ENTITY_CATALOG)
    return cs2_export.export(result, output_dir, offsets=offsets, profile=profile)


def _active_rvas(rvas=None):
    if rvas is not None:
        return rvas
    return {
        "contextHandle": CONTEXT_HANDLE_RVA,
        "contextVtable": CONTEXT_VTABLE_RVA,
        "regionVtable": REGION_VTABLE_RVA,
        "internTable": INTERN_TABLE_RVA,
        "entityType": ENTITY_TYPE_RVA,
        "cameraVtable": sig_scanner.STATIC_RVAS["cameraVtable"],
    }


def resolve_executable_rvas(exe_bytes: bytes) -> tuple[str, dict[str, int], set[str]]:
    """Verify SHA-256 or resolve engine RVAs via PE `.text` byte-pattern signatures."""
    digest = hashlib.sha256(exe_bytes).hexdigest()
    if digest == EXPECTED_SHA256:
        return digest, dict(sig_scanner.STATIC_RVAS), set(sig_scanner.STATIC_RVAS)
    resolved, matched = sig_scanner.scan_rvas(exe_bytes)
    return digest, resolved, matched


class ReadError(Exception):
    pass


class ProcessEntry32W(ctypes.Structure):
    _fields_ = [("dwSize", wintypes.DWORD), ("cntUsage", wintypes.DWORD),
                ("th32ProcessID", wintypes.DWORD), ("th32DefaultHeapID", ctypes.c_size_t),
                ("th32ModuleID", wintypes.DWORD), ("cntThreads", wintypes.DWORD),
                ("th32ParentProcessID", wintypes.DWORD), ("pcPriClassBase", wintypes.LONG),
                ("dwFlags", wintypes.DWORD), ("szExeFile", wintypes.WCHAR * 260)]


def find_warframe_pid():
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.CreateToolhelp32Snapshot.argtypes = [wintypes.DWORD, wintypes.DWORD]
    kernel.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
    kernel.Process32FirstW.argtypes = [wintypes.HANDLE, ctypes.POINTER(ProcessEntry32W)]
    kernel.Process32FirstW.restype = wintypes.BOOL
    kernel.Process32NextW.argtypes = [wintypes.HANDLE, ctypes.POINTER(ProcessEntry32W)]
    kernel.Process32NextW.restype = wintypes.BOOL
    kernel.CloseHandle.argtypes = [wintypes.HANDLE]
    kernel.CloseHandle.restype = wintypes.BOOL
    snapshot = kernel.CreateToolhelp32Snapshot(0x00000002, 0)
    if snapshot == ctypes.c_void_p(-1).value:
        raise OSError(ctypes.get_last_error(), "cannot enumerate processes")
    try:
        entry = ProcessEntry32W()
        entry.dwSize = ctypes.sizeof(entry)
        if not kernel.Process32FirstW(snapshot, ctypes.byref(entry)):
            raise OSError(ctypes.get_last_error(), "cannot read process list")
        matches = []
        while True:
            if entry.szExeFile.lower() == "warframe.x64.exe":
                matches.append(entry.th32ProcessID)
            if not kernel.Process32NextW(snapshot, ctypes.byref(entry)):
                error = ctypes.get_last_error()
                if error != 18:  # ERROR_NO_MORE_FILES
                    raise OSError(error, "cannot enumerate all processes")
                break
    finally:
        kernel.CloseHandle(snapshot)
    if not matches:
        raise ReadError("Warframe.x64.exe is not running")
    if len(matches) != 1:
        raise ReadError(f"Multiple Warframe processes found: {matches}; specify PID explicitly")
    return matches[0]


def read(p, address, size):
    if not address:
        raise ReadError("null pointer")
    data = p.read(address, size)
    if data is None or len(data) != size:
        raise ReadError(f"cannot read {size} bytes at {address:#x}")
    return data


def qword(p, address):
    return struct.unpack("<Q", read(p, address, 8))[0]


def resolve(p, base, rvas=None):
    active = _active_rvas(rvas)
    if not active.get("contextHandle") or not active.get("internTable"):
        raise ReadError("core RVAs (contextHandle / internTable) are unresolved")
    table = qword(p, base + active["internTable"])
    cell = qword(p, base + active["contextHandle"])
    context = qword(p, cell)
    ctx_names, _ = type_info(p, base, table, qword(p, context + 8), {}, active)
    if not ctx_names or ctx_names[0] != "ContextImpl":
        raise ReadError("current context is unavailable or failed ContextImpl TypeInfo check")
    region = qword(p, qword(p, context + 0x90))
    reg_names, _ = type_info(p, base, table, qword(p, region + 8), {}, active)
    if not reg_names or reg_names[0] != "RegionMgrImpl":
        raise ReadError("RegionMgr is unavailable or failed RegionMgrImpl TypeInfo check")
    return cell, context, region


def header(p, region):
    data = read(p, region + 0x200, 12)
    pointer, byte_length = struct.unpack("<QI", data)
    if byte_length % 8 or byte_length > MAX_BYTES:
        raise ReadError(f"invalid registry byte length: {byte_length}")
    if byte_length and not pointer:
        raise ReadError("registry has a null data pointer")
    return pointer, byte_length


def type_info(p, base, table, descriptor, cache, rvas=None):
    if descriptor in cache:
        return cache[descriptor]
    active = _active_rvas(rvas)
    names, seen = [], set()
    current = descriptor
    is_entity = False
    while current:
        if current in seen or len(seen) >= 64:
            raise ReadError("invalid type inheritance chain")
        seen.add(current)
        if active.get("entityType") and current == base + active["entityType"]:
            is_entity = True
        data = read(p, current, 0x30)
        parent = struct.unpack_from("<Q", data, 0x18)[0]
        identifier = struct.unpack_from("<I", data, 0x2C)[0]
        block = qword(p, table + (identifier & 0xFFFF) * 16)
        address = block + (identifier >> 16)
        # A bounded read can cross an unreadable page; shorter reads preserve names near its end.
        raw = None
        for length in (256, 128, 64, 32, 16):
            try:
                raw = read(p, address, length)
                break
            except ReadError:
                continue
        if raw is None or b"\0" not in raw:
            raise ReadError(f"cannot read complete type name at {address:#x}")
        name = raw.split(b"\0", 1)[0].decode("utf-8", errors="replace")
        if name == "Entity":
            is_entity = True
        names.append(name)
        current = parent
    result = (names, is_entity)
    cache[descriptor] = result
    return result


def capture(p, base, wanted=None, rvas=None):
    # wanted(address, type_names) -> bool пропускает ненужные объекты до чтения позиции (меньше вызовов RPM).
    active = _active_rvas(rvas)
    root = resolve(p, base, active)
    region = root[2]
    pointer, byte_length = header(p, region)
    slots = read(p, pointer, byte_length) if byte_length else b""
    table = qword(p, base + active["internTable"])
    objects, errors, type_cache = [], [], {}
    for index, (cell,) in enumerate(struct.iter_unpack("<Q", slots)):
        try:
            obj = qword(p, cell)
            if not obj:
                continue
            head = read(p, obj, 0x28)
            vtable, descriptor, self_cell = struct.unpack_from("<QQQ", head)
            if self_cell != cell:
                raise ReadError("object handle changed during capture")
            names, is_entity = type_info(p, base, table, descriptor, type_cache, active)
            if wanted is not None and not wanted(obj, names):
                continue
            if qword(p, cell) != obj:
                raise ReadError("object handle changed during capture")
            entry = {"slot": index, "address": hex(obj), "handle": hex(cell),
                     "vtable_rva": hex(vtable - base) if base <= vtable < base + p.module_size else None,
                     "type": names[0], "type_hierarchy": names, "is_entity": is_entity}
            if is_entity:
                entry["id"] = struct.unpack_from("<i", head, 0x18)[0]
                pos = struct.unpack("<3f", read(p, obj + 0x70, 12))
                entry["position"] = list(pos) if all(math.isfinite(x) for x in pos) else None
            if qword(p, cell) != obj:
                raise ReadError("object handle changed during capture")
            objects.append(entry)
        except (ReadError, OSError, struct.error) as exc:
            errors.append({"slot": index, "handle": hex(cell), "reason": str(exc)})
    stable = root == resolve(p, base, active) and (pointer, byte_length) == header(p, region)
    stable = stable and slots == (read(p, pointer, byte_length) if byte_length else b"")
    return {"captured_at_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
            "pid": p.pid, "module_base": hex(base), "context": hex(root[1]),
            "region_manager": hex(region), "registry_address": hex(pointer),
            "registry_slots": byte_length // 8, "registry_stable": stable,
            "snapshot_semantics": "best-effort live read; equal registry snapshots do not guarantee an atomic capture",
            "object_count": len(objects), "entity_count": sum(x["is_entity"] for x in objects),
            "types": dict(Counter(x["type"] for x in objects)), "objects": objects, "errors": errors}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pid", nargs="?", type=int, help="Warframe PID (auto-detected if omitted)")
    here = Path(__file__).resolve().parent
    parser.add_argument("--output", type=Path, default=here / "output", metavar="DIR",
                        help="directory for offsets and schemas (default: output/ next to this script)")
    parser.add_argument("--samples", type=Path, default=here / "layout_samples.json", metavar="FILE",
                        help="field observations merged across runs of this build (default: layout_samples.json)")
    parser.add_argument("--entities-output", type=Path, metavar="FILE",
                        help="also save the entity snapshot as a JSON file (overwritten)")
    args = parser.parse_args()
    pid = args.pid if args.pid is not None else find_warframe_pid()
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
        digest, active_rvas, matched = resolve_executable_rvas(exe_bytes)
        profile = "verified_static_build_profile" if digest == EXPECTED_SHA256 else "pe_signature_resolved"
        if digest != EXPECTED_SHA256:
            print(
                f"Hotfix build SHA-256 {digest}: resolved {len(matched)}/{len(active_rvas)} RVAs via PE signatures",
                file=sys.stderr,
            )
        base, p.module_size = p.module_base()
        try:
            for attempt in range(3):
                result = capture(p, base, rvas=active_rvas)
                if result["registry_stable"] and not result["errors"]:
                    break
        except ReadError as exc:
            if digest != EXPECTED_SHA256:
                raise ReadError(
                    f"build SHA-256 {digest} incompatible after PE signature scan (matched={sorted(matched)}): {exc}"
                ) from exc
            raise
        result["attempts"] = attempt + 1
        result["executable_sha256"] = digest
        result["rva_profile"] = profile
        result["complete"] = result["registry_stable"] and not result["errors"]
        import cs2_export
        import layout_infer
        table = qword(p, base + active_rvas["internTable"])
        names_cache = {}

        def names(descriptor):
            try:
                return type_info(p, base, table, descriptor, names_cache, active_rvas)[0]
            except (ReadError, OSError, struct.error):
                return None
        records, runs = layout_infer.analyse(p, base, p.module_size, result, names), 1
        if args.samples.exists():
            saved = json.loads(args.samples.read_text(encoding="utf-8"))
            if saved.get("executable_sha256") == digest:  # other builds' layouts do not apply
                records, runs = layout_infer.merge(saved["classes"], records), saved["runs"] + 1
        temp = args.samples.with_suffix(".tmp")
        temp.write_text(json.dumps({"executable_sha256": digest, "runs": runs, "classes": records}), encoding="utf-8")
        temp.replace(args.samples)
        result["inferred_fields"] = layout_infer.layout(records, cs2_export.FIELDS)
        result["known_hierarchies"] = [r["hierarchy"] for r in records.values()]
        result["inferred_runs"] = runs
        data = json.dumps(result, ensure_ascii=False, indent=2, allow_nan=False)
        if args.entities_output:
            with args.entities_output.open("w", encoding="utf-8") as output:
                output.write(data + "\n")
            print(f"Saved {result['object_count']} objects to {args.entities_output}; complete={result['complete']}", file=sys.stderr)
        class_count, file_count = export_catalog(
            result,
            args.output,
            offsets=sig_scanner.to_cs2_offsets(active_rvas),
            profile=profile,
        )
        print(f"Saved {file_count} files and {class_count} observed/verified classes to {args.output} (PID {pid})", file=sys.stderr)
        if not result["complete"]:
            print(f"Snapshot incomplete: registry_stable={result['registry_stable']}, read_errors={len(result['errors'])}; see info.json", file=sys.stderr)
        return 0 if result["complete"] else 2
    finally:
        p.close()


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (ReadError, OSError, ValueError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        sys.exit(1)

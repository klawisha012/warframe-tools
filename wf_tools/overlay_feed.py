"""Read-only data feed for the Rust overlay. One JSON frame per line on stdout."""
import argparse
import ctypes
import json
import math
import struct
import sys
import threading
import time

import win32gui

import sys as _sys
_sys.path.append(str(__import__("pathlib").Path(__file__).resolve().parent / "rust_overlay" / "dumper"))  # entity_dump moved there
from entity_dump import ReadError, qword, read
from token_overlay import game_window, object_categories, verify_build, watch_registry
from wfmem import Process

POS = struct.Struct("<3f")


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser()
    parser.add_argument("--pid", type=int)
    args = parser.parse_args()
    try:
        ctypes.windll.user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    except (AttributeError, OSError):
        pass
    hwnd, pid = game_window(args.pid)
    process = Process(pid)
    stop = threading.Event()
    worker = None
    try:
        verify_build(process)
        base, process.module_size = process.module_base()
        shared = {"frame": None, "error": None}
        worker = threading.Thread(target=watch_registry, args=(process, base, shared, stop), daemon=True)
        worker.start()
        prepared, prepared_for = [], None
        while win32gui.IsWindow(hwnd):
            started = time.monotonic()
            frame = shared["frame"]
            output = {"error": shared["error"] or "Поиск объектов…"}
            try:
                if frame and time.monotonic() - frame["captured"] <= 5:
                    if (qword(process, frame["camera_handle"]) != frame["camera"] or
                            qword(process, frame["player_handle"]) != frame["player"]):
                        raise ReadError("Camera or player changed; refreshing")
                    x, y, w, h = win32gui.GetClientRect(hwnd)
                    x, y = win32gui.ClientToScreen(hwnd, (x, y))
                    matrix = struct.unpack("<16f", read(process, frame["camera"] + 0x4F0, 64))
                    player = struct.unpack("<3f", read(process, frame["player"] + 0x70, 12))
                    if frame is not prepared_for:  # разбор адресов и категорий один раз на снимок, не на кадр
                        prepared = [(int(o["handle"], 16), int(o["address"], 16), o["type"], o["type_hierarchy"],
                                     sorted(object_categories(o))) for o in frame["objects"]]
                        prepared_for = frame
                    objects = []
                    for handle, address, kind, hierarchy, categories in prepared:
                        try:
                            if qword(process, handle) != address:
                                continue
                            pos = POS.unpack(read(process, address + 0x70, 12))
                            if not all(math.isfinite(v) for v in pos):
                                continue
                            objects.append({"type": kind, "hierarchy": hierarchy,
                                            "position": pos, "categories": categories})
                        except (ReadError, OSError, ValueError, struct.error):
                            continue
                    if not all(math.isfinite(v) for v in (*matrix, *player)):
                        raise ReadError("Invalid camera or player coordinates")
                    output = {"pid": pid, "rect": [x, y, w, h], "matrix": matrix, "player": player,
                              "objects": objects, "names": frame["names_ru"],
                              "partial": frame["partial"] or bool(shared["error"]),
                              "hidden": bool(win32gui.IsIconic(hwnd))}
            except (ReadError, OSError, ValueError, struct.error, win32gui.error) as exc:
                output = {"error": str(exc)}
            print(json.dumps(output, ensure_ascii=False, allow_nan=False), flush=True)
            time.sleep(max(0, 0.05 - (time.monotonic() - started)))
    finally:
        stop.set()
        if worker:
            worker.join(timeout=3)
        process.close()


if __name__ == "__main__":
    try:
        main()
    except (ReadError, OSError, RuntimeError) as exc:
        print(json.dumps({"error": str(exc)}, ensure_ascii=False), flush=True)
        sys.exit(1)

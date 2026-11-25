"""External, read-only Windows overlay with object type selection.

Run: python token_overlay.py [--pid PID]. F8 toggles the panel; End closes.
The game must use a window or borderless window. Off-screen items are not drawn.
"""
import argparse
import ctypes
import ctypes.wintypes as wintypes
import hashlib
import math
import struct
import threading
import time
import tkinter as tk
from tkinter import ttk
from collections import Counter
from pathlib import Path

import win32con
import win32gui
import win32process

import sys as _sys
_sys.path.append(str(__import__("pathlib").Path(__file__).resolve().parent / "rust_overlay" / "dumper"))  # entity_dump moved there
from entity_dump import EXPECTED_SHA256, ReadError, capture, qword, read, resolve
from entity_names_ru import snapshot_mapping, visible_label
from wfmem import Process


def game_window(pid=None):
    found = []

    def collect(hwnd, _):
        if win32gui.IsWindowVisible(hwnd) and win32gui.GetWindowText(hwnd) == "Warframe":
            owner = win32process.GetWindowThreadProcessId(hwnd)[1]
            if pid is None or owner == pid:
                found.append((hwnd, owner))

    win32gui.EnumWindows(collect, None)
    if len(found) != 1:
        raise RuntimeError(f"Expected one Warframe window, found {len(found)}; use --pid")
    return found[0]


def verify_build(p):
    query = ctypes.WinDLL("kernel32", use_last_error=True).QueryFullProcessImageNameW
    query.argtypes = [wintypes.HANDLE, wintypes.DWORD, wintypes.LPWSTR, ctypes.POINTER(wintypes.DWORD)]
    query.restype = wintypes.BOOL
    image = ctypes.create_unicode_buffer(32768)
    length = wintypes.DWORD(len(image))
    if not query(p.h, 0, image, ctypes.byref(length)):
        raise OSError(ctypes.get_last_error(), "Cannot determine process image")
    with Path(image.value).open("rb") as executable:
        digest = hashlib.file_digest(executable, "sha256").hexdigest()
    if digest != EXPECTED_SHA256:
        raise RuntimeError(f"Unsupported game build: {digest}")


def project(matrix, point, width, height):
    x, y, z = point
    clip = [x * matrix[k] + y * matrix[4 + k] + z * matrix[8 + k] + matrix[12 + k]
            for k in range(4)]
    if not all(math.isfinite(v) for v in clip) or clip[3] <= 0.01:
        return None
    nx, ny = clip[0] / clip[3], clip[1] / clip[3]
    if abs(nx) > 0.98 or abs(ny) > 0.98:
        return None
    return (1 + nx) * width / 2, (1 - ny) * height / 2


def matches_selection(obj, exact_types, hierarchy_types):
    return obj["type"] in exact_types or bool(hierarchy_types.intersection(obj["type_hierarchy"]))


INTERACTIVE_BASES = {"PickUp", "LotusPickUp", "WeaponPickUp", "SyndicateObjectPickup",
                     "BaseDogTagPickup", "BaseDogTagPickupScript", "BaseMediumLootCrate"}
INTERACTIVE_TYPES = {"CorpusStorageLocker", "PanicButton", "IntelHackAction",
                     "LoreFragmentScanDeco", "SongFragmentScanDeco"}


def object_categories(obj):
    """Classify observed object models, avoiding separate effect/marker proxies."""
    name = obj["type"]
    hierarchy = set(obj["type_hierarchy"])
    categories = set()
    if name.endswith("StorageLockerCache"):
        categories.update(("caches", "containers"))
    elif "BaseMediumLootCrate" in hierarchy or name.endswith("StorageLocker"):
        categories.add("containers")
    if name in {"LoreFragmentScanDeco", "SongFragmentScanDeco"}:
        categories.add("scan")
    if "SyndicateObjectPickup" in hierarchy:
        categories.add("syndicate")
    elif "PickUp" in hierarchy and "PickUpAction" not in hierarchy:
        categories.add("pickups")
    if name in {"PanicButton", "IntelHackAction"}:
        categories.add("interaction")
    return categories


def is_interactive(obj):
    return bool(object_categories(obj))


def count_types(objects):
    exact, hierarchy = Counter(), Counter()
    for obj in objects:
        exact[obj["type"]] += 1
        hierarchy.update(set(obj["type_hierarchy"]).intersection(INTERACTIVE_BASES | {obj["type"]}))
    return exact, hierarchy


def watch_registry(p, base, shared, stopped):
    interesting = {}  # тип -> нужен ли оверлею; иерархия типа не меняется

    while not stopped.is_set():
        try:
            region = resolve(p, base)[2]
            camera_address = qword(p, qword(p, region + 0x308))
            if qword(p, camera_address) != base + 0x20B8E28:
                raise ReadError("Camera vtable does not match")

            def wanted(address, names):
                if address == camera_address or "TennoAvatar" in names:
                    return True
                hit = interesting.get(names[0])
                if hit is None:
                    hit = interesting[names[0]] = is_interactive({"type": names[0], "type_hierarchy": names})
                return hit

            snap = capture(p, base, wanted)
            cameras = [o for o in snap["objects"] if int(o["address"], 16) == camera_address]
            if len(cameras) != 1 or not cameras[0].get("position"):
                raise ReadError("Current camera was not found in the registry snapshot")
            avatars = [o for o in snap["objects"] if "TennoAvatar" in o["type_hierarchy"]
                       and o.get("id", -1) >= 0 and o.get("position")]
            if not avatars:
                raise ReadError("No active TennoAvatar")
            camera = cameras[0]
            player = min(avatars, key=lambda o: math.dist(camera["position"], o["position"]))
            objects = [o for o in snap["objects"] if o.get("position") and is_interactive(o)]
            counts = count_types(objects)
            names_ru = snapshot_mapping(objects)
            shared["frame"] = {"camera": int(camera["address"], 16),
                               "camera_handle": int(camera["handle"], 16),
                               "player": int(player["address"], 16),
                               "player_handle": int(player["handle"], 16),
                               "objects": objects, "counts": counts, "names_ru": names_ru,
                               "captured": time.monotonic(),
                               "partial": bool(snap["errors"]) or not snap["registry_stable"]}
            shared["error"] = None
        except (ReadError, OSError, ValueError, TypeError) as exc:
            if shared["frame"] and time.monotonic() - shared["frame"]["captured"] > 2:
                shared["frame"] = None
            shared["error"] = str(exc)
        stopped.wait(1.0)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pid", type=int, help="Warframe PID; auto-detected if omitted")
    args = parser.parse_args()
    try:
        ctypes.windll.user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    except (AttributeError, OSError):
        pass
    hwnd, pid = game_window(args.pid)
    p = Process(pid)
    root = None
    stopped = threading.Event()
    worker = None
    try:
        verify_build(p)
        base, p.module_size = p.module_base()
        root = tk.Tk()
        root.title("Warframe token overlay")
        root.overrideredirect(True)
        root.attributes("-topmost", True)
        root.attributes("-transparentcolor", "#000001")
        canvas = tk.Canvas(root, bg="#000001", highlightthickness=0)
        canvas.pack(fill="both", expand=True)
        root.update_idletasks()
        overlay_hwnd = win32gui.GetParent(root.winfo_id()) or root.winfo_id()
        ex = win32gui.GetWindowLong(overlay_hwnd, win32con.GWL_EXSTYLE)
        win32gui.SetWindowLong(overlay_hwnd, win32con.GWL_EXSTYLE,
                               ex | win32con.WS_EX_LAYERED | win32con.WS_EX_TRANSPARENT |
                               win32con.WS_EX_TOOLWINDOW | 0x08000000)
        win32gui.SetWindowPos(overlay_hwnd, win32con.HWND_TOPMOST, 0, 0, 0, 0,
                              win32con.SWP_NOMOVE | win32con.SWP_NOSIZE |
                              win32con.SWP_NOACTIVATE | win32con.SWP_FRAMECHANGED)
        shared = {"frame": None, "error": None}
        worker = threading.Thread(target=watch_registry, args=(p, base, shared, stopped), daemon=True)
        worker.start()
        exact_types, hierarchy_types = set(), {"SyndicateObjectPickup"}
        panel = tk.Toplevel(root)
        panel.title("Warframe — выбор объектов")
        panel.geometry("520x600+80+80")
        panel.minsize(400, 360)
        panel.attributes("-topmost", True)
        panel.configure(bg="#18242d")
        panel.protocol("WM_DELETE_WINDOW", panel.withdraw)
        style = ttk.Style(panel)
        style.theme_use("clam")
        style.configure("Overlay.Treeview", background="#1c2b35", foreground="#e4f4f4",
                        fieldbackground="#1c2b35", rowheight=26, borderwidth=0,
                        font=("Segoe UI", 10))
        style.configure("Overlay.Treeview.Heading", background="#273b47", foreground="#e4f4f4",
                        font=("Segoe UI", 9, "bold"), relief="flat")
        style.map("Overlay.Treeview", background=[("selected", "#355667")])
        outer = tk.Frame(panel, bg="#18242d", padx=16, pady=14)
        outer.pack(fill="both", expand=True)
        tk.Label(outer, text="Отображение объектов", bg="#18242d", fg="#e4f4f4",
                 font=("Segoe UI", 15, "bold")).pack(anchor="w")
        tk.Label(outer, text="Выберите типы и базовые классы. ≈ означает приблизительную категорию.",
                 bg="#18242d", fg="#a6bdc3", font=("Segoe UI", 9), wraplength=480,
                 justify="left").pack(anchor="w", pady=(2, 10))
        query = tk.StringVar()
        search = tk.Entry(outer, textvariable=query, bg="#243640", fg="#f3ffff",
                          insertbackground="#f3ffff", relief="flat", font=("Segoe UI", 11))
        search.pack(fill="x", ipady=6)
        mode = tk.StringVar(value="hierarchy")
        controls = tk.Frame(outer, bg="#18242d")
        controls.pack(fill="x", pady=(9, 4))
        for text, value in (("Иерархия", "hierarchy"), ("Точный тип", "type")):
            tk.Radiobutton(controls, text=text, variable=mode, value=value, bg="#18242d",
                           fg="#e4f4f4", selectcolor="#243640", activebackground="#18242d",
                           activeforeground="#ffffff", font=("Segoe UI", 10)).pack(side="left", padx=(0, 12))
        list_frame = tk.Frame(outer, bg="#18242d")
        list_frame.pack(fill="both", expand=True)
        tree = ttk.Treeview(list_frame, columns=("selected", "name", "count"), show="headings",
                            selectmode="browse", style="Overlay.Treeview")
        tree.heading("selected", text="✓")
        tree.heading("name", text="Класс")
        tree.heading("count", text="Объектов")
        tree.column("selected", width=38, minwidth=38, stretch=False, anchor="center")
        tree.column("name", width=330, minwidth=170, stretch=True)
        tree.column("count", width=78, minwidth=70, stretch=False, anchor="e")
        scrollbar = ttk.Scrollbar(list_frame, orient="vertical", command=tree.yview)
        tree.configure(yscrollcommand=scrollbar.set)
        tree.pack(side="left", fill="both", expand=True)
        scrollbar.pack(side="right", fill="y")
        summary = tk.Label(outer, text="", bg="#18242d", fg="#a6bdc3", font=("Segoe UI", 9), anchor="w")
        summary.pack(fill="x", pady=(8, 5))
        buttons = tk.Frame(outer, bg="#18242d")
        buttons.pack(fill="x")

        def button(text, command):
            return tk.Button(buttons, text=text, command=command, bg="#304b57", fg="#ecffff",
                             activebackground="#426b78", activeforeground="#ffffff", relief="flat",
                             padx=12, pady=5, font=("Segoe UI", 9))

        rows = {}
        state = {"signature": None, "objects": 0, "visible": 0}

        def selected():
            return exact_types if mode.get() == "type" else hierarchy_types

        def refresh_list(force=False):
            frame = shared["frame"]
            index = 0 if mode.get() == "type" else 1
            counts = frame["counts"][index] if frame else Counter()
            names_ru = frame["names_ru"] if frame else {}
            current = selected()
            needle = query.get().strip().casefold()
            def label_for(name):
                info = names_ru.get(name)
                if info:
                    prefix = "" if info["kind"] == "description" else "≈ "
                    return prefix + info["name_ru"]
                return visible_label(name)

            entries = [(name, counts.get(name, 0), label_for(name)) for name in set(counts) | current
                       if needle in f"{name} {label_for(name)}".casefold()]
            entries.sort(key=lambda item: (item[0] not in current, -item[1], item[0].casefold()))
            signature = (mode.get(), needle, tuple(entries), tuple(sorted(current)))
            if force or signature != state["signature"]:
                scroll_position = tree.yview()[0]
                tree.delete(*tree.get_children())
                rows.clear()
                for i, (name, count, label) in enumerate(entries):
                    iid = str(i)
                    rows[iid] = name
                    tree.insert("", "end", iid=iid, values=("☑" if name in current else "☐", f"{label} · {name}", count))
                tree.yview_moveto(scroll_position)
                state["signature"] = signature
            summary.config(text=f"Выбрано типов: {len(exact_types)}  ·  классов: {len(hierarchy_types)}"
                                f"     Совпадений: {state['objects']}  ·  на экране: {state['visible']}")

        def toggle(event=None):
            iid = tree.identify_row(event.y) if event and event.type == tk.EventType.ButtonRelease else (tree.selection() or (None,))[0]
            name = rows.get(iid)
            if name is not None:
                target = selected()
                if name in target:
                    target.remove(name)
                else:
                    target.add(name)
                refresh_list(True)
            return "break"

        def clear():
            exact_types.clear()
            hierarchy_types.clear()
            refresh_list(True)

        def toggle_panel():
            if panel.state() == "withdrawn":
                panel.deiconify()
                panel.lift()
            else:
                panel.withdraw()

        button("Убрать все выделенные", clear).pack(side="left")
        button("Скрыть · F8", panel.withdraw).pack(side="right", padx=(6, 0))
        button("Выход", root.destroy).pack(side="right")
        tree.bind("<ButtonRelease-1>", toggle)
        tree.bind("<space>", toggle)
        query.trace_add("write", lambda *_: refresh_list(True))
        mode.trace_add("write", lambda *_: refresh_list(True))

        def refresh_panel():
            if panel.state() != "withdrawn":
                refresh_list()
                panel_hwnd = win32gui.GetParent(panel.winfo_id()) or panel.winfo_id()
                win32gui.SetWindowPos(panel_hwnd, win32con.HWND_TOPMOST, 0, 0, 0, 0,
                                      win32con.SWP_NOMOVE | win32con.SWP_NOSIZE | win32con.SWP_NOACTIVATE)
            root.after(800, refresh_panel)

        refresh_panel()
        print(f"Overlay started for PID {pid}. F8: panel; End or Ctrl+C: exit.", flush=True)
        last_end = last_f8 = False

        def draw():
            nonlocal last_end, last_f8
            try:
                if not win32gui.IsWindow(hwnd):
                    root.destroy()
                    return
                end = bool(ctypes.windll.user32.GetAsyncKeyState(0x23) & 0x8000)
                f8 = bool(ctypes.windll.user32.GetAsyncKeyState(0x77) & 0x8000)
                if f8 and not last_f8:
                    toggle_panel()
                last_f8 = f8
                if end and not last_end and win32gui.GetForegroundWindow() != (win32gui.GetParent(panel.winfo_id()) or panel.winfo_id()):
                    root.destroy()
                    return
                last_end = end
                if win32gui.IsIconic(hwnd):
                    root.withdraw()
                    root.after(100, draw)
                    return
                left, top, right, bottom = win32gui.GetClientRect(hwnd)
                x0, y0 = win32gui.ClientToScreen(hwnd, (left, top))
                width, height = right - left, bottom - top
                if width <= 0 or height <= 0:
                    root.after(100, draw)
                    return
                if root.state() == "withdrawn":
                    root.deiconify()
                root.geometry(f"{width}x{height}{x0:+d}{y0:+d}")
                canvas.delete("all")
                frame = shared["frame"]
                visible = 0
                status = shared["error"] or "Поиск объектов…"
                if frame and time.monotonic() - frame["captured"] <= 5:
                    cam = frame["camera"]
                    if (struct.unpack("<Q", read(p, frame["camera_handle"], 8))[0] != cam or
                            struct.unpack("<Q", read(p, frame["player_handle"], 8))[0] != frame["player"]):
                        raise ReadError("Camera or player changed; refreshing")
                    matrix = struct.unpack("<16f", read(p, cam + 0x4F0, 64))
                    player = struct.unpack("<3f", read(p, frame["player"] + 0x70, 12))
                    matching = [o for o in frame["objects"] if matches_selection(o, exact_types, hierarchy_types)]
                    for token in matching:
                        try:
                            address = int(token["address"], 16)
                            if qword(p, int(token["handle"], 16)) != address:
                                continue
                            pos = struct.unpack("<3f", read(p, address + 0x70, 12))
                        except (ReadError, OSError, struct.error):
                            continue
                        xy = project(matrix, pos, width, height)
                        if xy is None:
                            continue
                        sx, sy = xy
                        distance = math.dist(player, pos)
                        color = "#ffd783" if "Rare" in token["type"] else "#88e9ed"
                        canvas.create_polygon(sx, sy-8, sx+8, sy, sx, sy+8, sx-8, sy,
                                              fill="#111c26", outline=color, width=2)
                        label = f"{visible_label(token['type'], token['type_hierarchy'])}  {distance:.0f}"
                        canvas.create_text(sx+1, sy-14+1, text=label, fill="#0a1018",
                                           font=("Segoe UI", 10, "bold"), anchor="s")
                        canvas.create_text(sx, sy-14, text=label, fill=color,
                                           font=("Segoe UI", 10, "bold"), anchor="s")
                        visible += 1
                    state["objects"], state["visible"] = len(matching), visible
                    status = f"Объекты: {len(matching)}  ·  на экране: {visible}"
                    if frame["partial"] or shared["error"]:
                        status += "  ·  неполный снимок"
                canvas.create_text(19, 19, text=status + "  |  F8 — панель  ·  End — выход", anchor="nw",
                                   fill="#101820", font=("Segoe UI", 10, "bold"))
                canvas.create_text(18, 18, text=status + "  |  F8 — панель  ·  End — выход", anchor="nw",
                                   fill="#d8f5f5", font=("Segoe UI", 10, "bold"))
            except (ReadError, OSError, win32gui.error, struct.error, ValueError) as exc:
                canvas.delete("all")
                canvas.create_text(18, 18, text=f"Ожидание данных: {exc}", anchor="nw",
                                   fill="#ffd783", font=("Segoe UI", 10, "bold"))
            root.after(50, draw)

        draw()
        root.mainloop()
    finally:
        stopped.set()
        if worker:
            worker.join(timeout=3)
        p.close()
        if root:
            try:
                root.destroy()
            except tk.TclError:
                pass


if __name__ == "__main__":
    try:
        main()
    except (RuntimeError, ReadError, OSError, tk.TclError) as exc:
        print(f"Overlay error: {exc}")

"""Warframe mission resource statistics collector and local web dashboard.

Read-only: tails %LOCALAPPDATA%\\Warframe\\EE.log for mission lifecycle events
and reads Warframe's own OnInventoryResults JSON buffer from process memory
via scripts/wfmem.py (PROCESS_QUERY_INFORMATION | PROCESS_VM_READ only).

Usage:
    python scripts/mission_stats.py [--port 8765] [--open]
"""
from __future__ import annotations

import argparse
import ctypes
import ctypes.wintypes as wt
import http.server
import json
import os
import re
import sys
import threading
import time
import urllib.parse
import webbrowser
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import wfmem  # noqa: E402

DEFAULT_PORT = 8765
DEFAULT_EE_LOG = Path(os.environ.get("LOCALAPPDATA", "")) / "Warframe" / "EE.log"
DEFAULT_DATA_FILE = SCRIPT_DIR.parent / "mission_stats.jsonl"
UI_FILE = SCRIPT_DIR / "mission_stats_ui.html"

TH32CS_SNAPPROCESS = 0x00000002
PAGE_SIZE = 4096
MAX_REGION_BYTES = 64 * 1024 * 1024

# Internal Warframe ItemType suffix -> clean display name for non-obvious codenames.
KNOWN_ITEM_NAMES: dict[str, str] = {
    "Alertium": "Nitain Extract",
    "AlloyPlate": "Alloy Plate",
    "ArgonCrystal": "Argon Crystal",
    "AyatanAmberStar": "Ayatan Amber Star",
    "AyatanCyanStar": "Ayatan Cyan Star",
    "Circuits": "Circuits",
    "ControlModule": "Control Module",
    "Cryotic": "Cryotic",
    "Ferrite": "Ferrite",
    "Gallium": "Gallium",
    "Kuva": "Kuva",
    "Morphics": "Morphics",
    "NanoSpores": "Nano Spores",
    "NeuralSensors": "Neural Sensors",
    "Neurodes": "Neurodes",
    "OrokinCell": "Orokin Cell",
    "Oxium": "Oxium",
    "Plastids": "Plastids",
    "PolymerBundle": "Polymer Bundle",
    "Rubedo": "Rubedo",
    "Salvage": "Salvage",
    "SteelEssence": "Steel Essence",
    "Tellurium": "Tellurium",
    "VitusEssence": "Vitus Essence",
    "VoidTraces": "Void Traces",
    "VoidTearDrop": "Void Traces",
    "Hexenon": "Hexenon",
    "EntratiLanthorn": "Entrati Lanthorn",
    "VoidplumePinion": "Voidplume Pinion",
    "VoidplumeQuill": "Voidplume Quill",
    "VoidplumeCrest": "Voidplume Crest",
    "VoidplumeVane": "Voidplume Vane",
    "VoidplumeDown": "Voidplume Down",
    "Forma": "Forma",
    "FormaBlueprint": "Forma Blueprint",
}

RELIC_TIERS = {"T1": "Lith", "T2": "Meso", "T3": "Neo", "T4": "Axi", "T5": "Requiem"}

COUNTED_LIST_KEYS: tuple[tuple[str, str], ...] = (
    ("MiscItems", "resource"),
    ("RawUpgrades", "mod"),
    ("Recipes", "blueprint"),
    ("FusionTreasures", "ayatan"),
    ("Consumables", "consumable"),
    ("CrewShipRawSalvage", "railjack"),
)


class PROCESSENTRY32W(ctypes.Structure):
    _fields_ = [
        ("dwSize", wt.DWORD),
        ("cntUsage", wt.DWORD),
        ("th32ProcessID", wt.DWORD),
        ("th32DefaultHeapID", ctypes.c_void_p),
        ("th32ModuleID", wt.DWORD),
        ("cntThreads", wt.DWORD),
        ("th32ParentProcessID", wt.DWORD),
        ("pcPriClassBase", wt.LONG),
        ("dwFlags", wt.DWORD),
        ("szExeFile", wt.WCHAR * 260),
    ]


def find_warframe_pid(exe_name: str = "Warframe.x64.exe") -> int | None:
    snap = wfmem.k32.CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)
    if snap == ctypes.c_void_p(-1).value:
        return None
    try:
        pe = PROCESSENTRY32W()
        pe.dwSize = ctypes.sizeof(pe)
        ok = wfmem.k32.Process32FirstW(snap, ctypes.byref(pe))
        target = exe_name.lower()
        while ok:
            if pe.szExeFile.lower() == target:
                return int(pe.th32ProcessID)
            ok = wfmem.k32.Process32NextW(snap, ctypes.byref(pe))
    finally:
        wfmem.k32.CloseHandle(snap)
    return None


def classify_and_format_item(item_type: str, default_category: str = "other") -> tuple[str, str]:
    """Return (display_name, category) for a Warframe /Lotus/... ItemType."""
    tail = item_type.rsplit("/", 1)[-1]

    if "/Projections/" in item_type or "VoidProjection" in tail:
        m = re.match(r"^(T[1-5])VoidProjection([A-Za-z0-9]+?)(Bronze|Silver|Gold|Platinum)?$", tail)
        if m:
            tier = RELIC_TIERS.get(m.group(1), m.group(1))
            code = re.sub(r"(?<=[a-z])(?=[A-Z0-9])|(?<=[A-Z])(?=[A-Z][a-z])", " ", m.group(2))
            return f"{tier} {code} Relic", "relic"
        return _split_camel(tail), "relic"

    if tail in KNOWN_ITEM_NAMES:
        return KNOWN_ITEM_NAMES[tail], default_category

    if "/Upgrades/CosmeticEnhancers/" in item_type:
        return _split_camel(tail), "mod"

    if "/FusionTreasures/" in item_type or "Ayatan" in tail:
        return _split_camel(tail), "ayatan"

    return _split_camel(tail), default_category


def _split_camel(name: str) -> str:
    s = re.sub(r"(?<=[a-z0-9])(?=[A-Z])|(?<=[A-Z])(?=[A-Z][a-z])", " ", name)
    return s.replace("_", " ").strip() or name


@dataclass
class InventorySnapshot:
    ts: float
    credits: int
    endo: int
    platinum: int
    items: dict[str, int]
    categories: dict[str, str]
    source_addr: int = 0

    def signature(self) -> tuple[int, int, int, int]:
        return (self.credits, self.endo, len(self.items), sum(self.items.values()))

    def to_summary(self) -> dict[str, Any]:
        return {
            "ts": self.ts,
            "credits": self.credits,
            "endo": self.endo,
            "platinum": self.platinum,
            "unique_items": len(self.items),
        }


def parse_inventory_payload(obj: dict[str, Any], ts: float | None = None, addr: int = 0) -> InventorySnapshot:
    items: dict[str, int] = {}
    categories: dict[str, str] = {}
    for key, default_cat in COUNTED_LIST_KEYS:
        entries = obj.get(key)
        if not isinstance(entries, list):
            continue
        for entry in entries:
            if not isinstance(entry, dict):
                continue
            item_type = entry.get("ItemType")
            if not isinstance(item_type, str) or not item_type:
                continue
            count = int(entry.get("ItemCount", 1))
            items[item_type] = items.get(item_type, 0) + count
            if item_type not in categories:
                _, cat = classify_and_format_item(item_type, default_cat)
                categories[item_type] = cat
    return InventorySnapshot(
        ts=ts if ts is not None else time.time(),
        credits=int(obj.get("RegularCredits", 0)),
        endo=int(obj.get("FusionPoints", 0)),
        platinum=int(obj.get("PremiumCredits", 0)),
        items=items,
        categories=categories,
        source_addr=addr,
    )


def extract_inventory_json_from_buffer(buf: bytes | bytearray) -> dict[str, Any] | None:
    """Extract Warframe's OnInventoryResults JSON object from a memory window.

    Warframe's in-place JSON buffer replaces the leading '{' with NUL, so the
    slice between NULs starts with '"SubscribedToEmails":...'.
    """
    rc = buf.find(b'"RegularCredits":')
    if rc == -1:
        return None
    misc = buf.find(b'"MiscItems":[')
    if misc == -1:
        return None
    start_nul = buf.rfind(b"\x00", 0, min(rc, misc))
    end_nul = buf.find(b"\x00", max(rc, misc))
    if end_nul == -1:
        end_nul = len(buf)
    raw = bytes(buf[start_nul + 1 : end_nul]).strip()
    if not raw:
        return None
    if raw.startswith(b'"'):
        raw = b"{" + raw
    elif not raw.startswith(b"{"):
        brace = raw.find(b'{"')
        if brace == -1:
            return None
        raw = raw[brace:]
    last_brace = raw.rfind(b"}")
    if last_brace != -1:
        raw = raw[: last_brace + 1]
    try:
        obj = json.loads(raw.decode("utf-8", errors="replace"))
    except json.JSONDecodeError:
        return None
    if isinstance(obj, dict) and "MiscItems" in obj and "RegularCredits" in obj:
        return obj
    return None


def _read_window(proc: wfmem.Process, center_addr: int, back: int = 450_000, fwd: int = 400_000) -> bytearray:
    start = max(0, (center_addr - back) & ~(PAGE_SIZE - 1))
    total = back + fwd
    buf = bytearray(total)
    for off in range(0, total, PAGE_SIZE):
        chunk = proc.read(start + off, PAGE_SIZE)
        if chunk:
            buf[off : off + len(chunk)] = chunk
    return buf


def read_inventory_from_process(
    proc: wfmem.Process,
    cached_addr: int = 0,
    prev_sig: tuple[int, int, int, int] | None = None,
) -> InventorySnapshot | None:
    """Scan Warframe process memory for the latest OnInventoryResults JSON."""
    candidates: list[InventorySnapshot] = []
    ts = time.time()

    if cached_addr:
        buf = _read_window(proc, cached_addr)
        obj = extract_inventory_json_from_buffer(buf)
        if obj is not None:
            snap = parse_inventory_payload(obj, ts=ts, addr=cached_addr)
            if prev_sig is None or snap.signature() != prev_sig:
                return snap
            candidates.append(snap)

    seen_windows: set[int] = set()
    for base, size, _prot in proc.regions():
        if size > MAX_REGION_BYTES:
            continue
        data = proc.read(base, size)
        if not data:
            continue
        idx = data.find(b'"MiscItems":[')
        while idx != -1:
            hit_addr = base + idx
            bucket = hit_addr >> 18  # deduplicate hits within 256KB
            if bucket not in seen_windows:
                seen_windows.add(bucket)
                buf = _read_window(proc, hit_addr)
                obj = extract_inventory_json_from_buffer(buf)
                if obj is not None:
                    candidates.append(parse_inventory_payload(obj, ts=ts, addr=hit_addr))
            idx = data.find(b'"MiscItems":[', idx + 12)

    if not candidates:
        return None
    if prev_sig is not None:
        changed = [c for c in candidates if c.signature() != prev_sig]
        if changed:
            return max(changed, key=lambda c: (c.credits, sum(c.items.values())))
    return max(candidates, key=lambda c: (c.credits, sum(c.items.values())))


def diff_inventories(before: InventorySnapshot, after: InventorySnapshot) -> dict[str, Any]:
    credits_delta = after.credits - before.credits
    endo_delta = after.endo - before.endo
    drops: list[dict[str, Any]] = []
    all_keys = set(before.items.keys()) | set(after.items.keys())
    for item_type in all_keys:
        delta = after.items.get(item_type, 0) - before.items.get(item_type, 0)
        if delta == 0:
            continue
        cat = after.categories.get(item_type) or before.categories.get(item_type) or "other"
        name, cat = classify_and_format_item(item_type, cat)
        drops.append({
            "item_type": item_type,
            "name": name,
            "category": cat,
            "delta": delta,
        })
    drops.sort(key=lambda d: (0 if d["delta"] > 0 else 1, d["category"], -abs(d["delta"]), d["name"]))
    return {
        "credits": credits_delta,
        "endo": endo_delta,
        "items": drops,
    }


RE_LOG_TS = re.compile(r"^(\d+\.\d+)\s+")
RE_HOST_LOADING = re.compile(r'Host loading (\{[^}]+\}) with MissionInfo:')
RE_MISSION_NAME = re.compile(r"MissionIntro\.lua: MissionName:\s*(.+)$")
RE_EOM_RESULT = re.compile(r"EndOfMatch\.lua: Mission (Succeeded|Failed|Aborted)")
RE_REWARD_CREDITS = re.compile(r"NotifyTagMultiple\(MISSION_REWARD_CREDITS\):\s*(\d+)")
RE_SYNDICATE_XP = re.compile(r"SyndicateXP base for mission:\s*(\d+)")
RE_INV_COMPLETED = re.compile(r"OnInventoryResults completed in \d+ms")


@dataclass
class PendingMission:
    name: str = ""
    node: str = ""
    difficulty: int = 0
    start_log_ts: float = 0.0
    started_at: float = 0.0
    end_log_ts: float | None = None
    result: str | None = None
    reward_credits_tag: int = 0
    syndicate_xp: int = 0


class EELogParser:
    """Incremental parser for Warframe's EE.log mission events."""

    def __init__(self) -> None:
        self.current: PendingMission | None = None
        self.awaiting_inv: PendingMission | None = None

    def feed_line(self, line: str) -> tuple[str, PendingMission] | None:
        """Process one EE.log line.

        Returns ('mission_start', mission) or ('mission_complete', mission) when
        a mission starts or finishes its post-mission inventory sync.
        """
        m_ts = RE_LOG_TS.match(line)
        log_ts = float(m_ts.group(1)) if m_ts else 0.0

        if "Host loading " in line and "MissionInfo:" in line:
            m = RE_HOST_LOADING.search(line)
            if m:
                try:
                    info = json.loads(m.group(1))
                except json.JSONDecodeError:
                    info = {}
                self.current = PendingMission(
                    node=str(info.get("name", "")),
                    difficulty=int(info.get("difficulty", 0)),
                    start_log_ts=log_ts,
                    started_at=time.time(),
                )
            return None

        if "MissionIntro.lua: MissionName:" in line:
            m = RE_MISSION_NAME.search(line)
            if m:
                name = m.group(1).strip()
                if self.current is None:
                    self.current = PendingMission(start_log_ts=log_ts, started_at=time.time())
                self.current.name = name
                if self.current.start_log_ts == 0.0:
                    self.current.start_log_ts = log_ts
                return ("mission_start", self.current)
            return None

        if "EndOfMatch.lua: Mission " in line:
            m = RE_EOM_RESULT.search(line)
            if m:
                mission = self.current or PendingMission(start_log_ts=log_ts, started_at=time.time())
                mission.result = m.group(1).lower()
                mission.end_log_ts = log_ts
                self.current = None
                self.awaiting_inv = mission
            return None

        if self.awaiting_inv is not None:
            if "SyndicateXP base for mission:" in line:
                m = RE_SYNDICATE_XP.search(line)
                if m:
                    self.awaiting_inv.syndicate_xp = int(m.group(1))
            elif "MISSION_REWARD_CREDITS" in line:
                m = RE_REWARD_CREDITS.search(line)
                if m:
                    self.awaiting_inv.reward_credits_tag = int(m.group(1))
            elif RE_INV_COMPLETED.search(line):
                finished = self.awaiting_inv
                self.awaiting_inv = None
                return ("mission_complete", finished)

        return None


class MissionStatsStore:
    """Append-only JSONL store for mission records + in-memory index."""

    def __init__(self, path: Path) -> None:
        self.path = path
        self.lock = threading.RLock()
        self.records: list[dict[str, Any]] = []
        self._dedup_keys: set[str] = set()
        self._load()

    def _load(self) -> None:
        if not self.path.exists():
            return
        with self.path.open("r", encoding="utf-8", errors="replace") as f:
            for line in f:
                line = line.strip()
                if not line:
                    continue
                try:
                    rec = json.loads(line)
                except json.JSONDecodeError:
                    continue
                self.records.append(rec)
                dk = rec.get("dedup_key")
                if dk:
                    self._dedup_keys.add(dk)

    def add(self, rec: dict[str, Any]) -> bool:
        with self.lock:
            dk = rec.get("dedup_key")
            if dk and dk in self._dedup_keys:
                return False
            self.records.append(rec)
            if dk:
                self._dedup_keys.add(dk)
            self.path.parent.mkdir(parents=True, exist_ok=True)
            with self.path.open("a", encoding="utf-8") as f:
                f.write(json.dumps(rec, ensure_ascii=False) + "\n")
            return True

    def delete(self, record_id: str) -> bool:
        with self.lock:
            before = len(self.records)
            self.records = [r for r in self.records if r.get("id") != record_id]
            if len(self.records) == before:
                return False
            self._dedup_keys = {r["dedup_key"] for r in self.records if r.get("dedup_key")}
            tmp = self.path.with_suffix(".jsonl.tmp")
            with tmp.open("w", encoding="utf-8") as f:
                for rec in self.records:
                    f.write(json.dumps(rec, ensure_ascii=False) + "\n")
            os.replace(tmp, self.path)
            return True

    def query(
        self,
        mission_filter: str = "",
        time_range: str = "all",
        tracked_only: bool = False,
    ) -> dict[str, Any]:
        with self.lock:
            all_recs = list(self.records)

        now = time.time()
        min_ts = 0.0
        if time_range == "today":
            dt = datetime.now().replace(hour=0, minute=0, second=0, microsecond=0)
            min_ts = dt.timestamp()
        elif time_range == "24h":
            min_ts = now - 86400
        elif time_range == "7d":
            min_ts = now - 7 * 86400

        mission_names = sorted({r.get("mission") or "UNKNOWN" for r in all_recs})
        filtered = [
            r for r in all_recs
            if (not mission_filter or (r.get("mission") or "UNKNOWN") == mission_filter)
            and r.get("ts", 0) >= min_ts
            and (not tracked_only or r.get("resources_tracked", False))
        ]

        total_missions = len(filtered)
        tracked = [r for r in filtered if r.get("resources_tracked", False)]
        tracked_count = len(tracked)
        succeeded = sum(1 for r in filtered if r.get("result") == "succeeded")
        failed = sum(1 for r in filtered if r.get("result") in ("failed", "aborted"))
        total_duration_s = sum(float(r.get("duration_s") or 0.0) for r in filtered)
        tracked_duration_s = sum(float(r.get("duration_s") or 0.0) for r in tracked)

        total_credits = sum(int(r.get("credits") or 0) for r in filtered)
        total_endo = sum(int(r.get("endo") or 0) for r in filtered)

        agg: dict[str, dict[str, Any]] = {}
        total_item_drops = 0
        for rec in tracked:
            for item in rec.get("items") or []:
                delta = int(item.get("delta", 0))
                if delta <= 0:
                    continue
                total_item_drops += delta
                key = item["item_type"]
                entry = agg.get(key)
                if entry is None:
                    entry = {
                        "item_type": key,
                        "name": item.get("name") or key,
                        "category": item.get("category") or "other",
                        "total": 0,
                        "missions_dropped": 0,
                    }
                    agg[key] = entry
                entry["total"] += delta
                entry["missions_dropped"] += 1

        hours_all = total_duration_s / 3600.0 if total_duration_s > 0 else 0.0
        hours_tracked = tracked_duration_s / 3600.0 if tracked_duration_s > 0 else 0.0

        resources = []
        for entry in agg.values():
            entry["per_mission"] = round(entry["total"] / tracked_count, 2) if tracked_count else 0.0
            entry["per_hour"] = round(entry["total"] / hours_tracked, 1) if hours_tracked > 0 else 0.0
            resources.append(entry)
        resources.sort(key=lambda r: (-r["total"], r["name"]))

        filtered_desc = list(reversed(filtered))
        return {
            "summary": {
                "total_missions": total_missions,
                "tracked_missions": tracked_count,
                "succeeded": succeeded,
                "failed": failed,
                "total_duration_s": round(total_duration_s, 1),
                "avg_duration_s": round(total_duration_s / total_missions, 1) if total_missions else 0.0,
                "total_credits": total_credits,
                "credits_per_hour": round(total_credits / hours_all) if hours_all > 0 else 0,
                "total_endo": total_endo,
                "endo_per_hour": round(total_endo / hours_tracked) if hours_tracked > 0 else 0,
                "unique_items": len(resources),
                "total_item_drops": total_item_drops,
            },
            "resources": resources,
            "missions": filtered_desc[:500],
            "mission_names": mission_names,
        }


class MissionTrackerService:
    """Background worker that tails EE.log and reads Warframe inventory diffs."""

    def __init__(self, store: MissionStatsStore, ee_log_path: Path) -> None:
        self.store = store
        self.ee_log_path = ee_log_path
        self.parser = EELogParser()
        self.lock = threading.Lock()
        self.stop_event = threading.Event()

        self.pid: int | None = None
        self._proc: wfmem.Process | None = None
        self._cached_addr: int = 0
        self.last_snapshot: InventorySnapshot | None = None
        self.pre_mission_snapshot: InventorySnapshot | None = None
        self.last_error: str | None = None
        self.ee_log_ok: bool = False
        self._ee_offset: int = 0
        self._ee_session_tag: str = ""
        self._ee_file_ctime: float = 0.0

    def _ensure_process(self) -> wfmem.Process | None:
        pid = find_warframe_pid()
        if pid is None:
            self._close_process()
            self.pid = None
            return None
        if self._proc is not None and self.pid == pid:
            return self._proc
        self._close_process()
        try:
            self._proc = wfmem.Process(pid)
            self.pid = pid
            self._cached_addr = 0
            self.last_error = None
            return self._proc
        except OSError as exc:
            self.last_error = f"OpenProcess({pid}): {exc}"
            self.pid = None
            return None

    def _close_process(self) -> None:
        if self._proc is not None:
            self._proc.close()
            self._proc = None

    def take_snapshot(self, wait_for_change: bool = False, timeout_s: float = 4.0) -> InventorySnapshot | None:
        proc = self._ensure_process()
        if proc is None:
            return None
        prev_sig = self.last_snapshot.signature() if (wait_for_change and self.last_snapshot) else None
        deadline = time.time() + (timeout_s if wait_for_change else 0.0)
        snap = None
        while True:
            snap = read_inventory_from_process(proc, self._cached_addr, prev_sig=prev_sig)
            if snap is not None:
                self._cached_addr = snap.source_addr
                if not wait_for_change or prev_sig is None or snap.signature() != prev_sig:
                    return snap
            if time.time() >= deadline:
                return snap
            time.sleep(0.4)

    def manual_snapshot_diff(self) -> dict[str, Any]:
        with self.lock:
            before = self.last_snapshot
            after = self.take_snapshot(wait_for_change=False)
            if after is None:
                return {"ok": False, "error": self.last_error or "Warframe.x64.exe не найден или инвентарь ещё не загружен"}
            self.last_snapshot = after
            if before is None:
                return {"ok": True, "baseline_set": True, "inventory": after.to_summary()}
            diff = diff_inventories(before, after)
            if diff["credits"] == 0 and diff["endo"] == 0 and not diff["items"]:
                return {"ok": True, "changed": False, "inventory": after.to_summary()}
            rec = {
                "id": f"manual-{int(after.ts * 1000)}",
                "ts": after.ts,
                "iso_time": datetime.fromtimestamp(after.ts, tz=timezone.utc).astimezone().isoformat(timespec="seconds"),
                "mission": (self.parser.current.name if self.parser.current and self.parser.current.name else "MANUAL SNAPSHOT"),
                "node": self.parser.current.node if self.parser.current else "",
                "result": "snapshot",
                "duration_s": round(max(0.0, after.ts - before.ts), 1),
                "credits": diff["credits"],
                "endo": diff["endo"],
                "syndicate_xp": 0,
                "items": diff["items"],
                "resources_tracked": True,
                "source": "manual_snapshot",
            }
            self.store.add(rec)
            return {"ok": True, "changed": True, "record": rec, "inventory": after.to_summary()}

    def _catchup_ee_log(self) -> None:
        if not self.ee_log_path.exists():
            self.ee_log_ok = False
            return
        self.ee_log_ok = True
        st = self.ee_log_path.stat()
        self._ee_file_ctime = st.st_ctime
        self._ee_session_tag = f"{int(st.st_ctime)}"
        with self.ee_log_path.open("r", encoding="utf-8", errors="replace") as f:
            for line in f:
                ev = self.parser.feed_line(line)
                if ev and ev[0] == "mission_complete":
                    self._record_ee_log_only(ev[1], st.st_mtime)
            self._ee_offset = f.tell()

    def _record_ee_log_only(self, m: PendingMission, fallback_mtime: float) -> None:
        dur = max(0.0, (m.end_log_ts or 0.0) - m.start_log_ts) if (m.end_log_ts and m.start_log_ts) else 0.0
        est_ts = self._ee_file_ctime + (m.end_log_ts or 0.0)
        if est_ts > time.time() + 60:
            est_ts = fallback_mtime
        rec = {
            "id": f"ee-{self._ee_session_tag}-{int((m.end_log_ts or 0) * 1000)}",
            "dedup_key": f"ee:{self._ee_session_tag}:{m.end_log_ts:.3f}" if m.end_log_ts else None,
            "ts": est_ts,
            "iso_time": datetime.fromtimestamp(est_ts, tz=timezone.utc).astimezone().isoformat(timespec="seconds"),
            "mission": m.name or m.node or "UNKNOWN",
            "node": m.node,
            "result": m.result or "succeeded",
            "duration_s": round(dur, 1),
            "credits": m.reward_credits_tag,
            "endo": 0,
            "syndicate_xp": m.syndicate_xp,
            "items": [],
            "resources_tracked": False,
            "source": "ee_log_history",
        }
        self.store.add(rec)

    def _handle_live_event(self, kind: str, m: PendingMission) -> None:
        if kind == "mission_start":
            snap = self.take_snapshot(wait_for_change=False)
            if snap is not None:
                self.pre_mission_snapshot = snap
                self.last_snapshot = snap
            return

        if kind == "mission_complete":
            before = self.pre_mission_snapshot or self.last_snapshot
            after = self.take_snapshot(wait_for_change=True, timeout_s=4.5)
            dur = max(0.0, (m.end_log_ts or 0.0) - m.start_log_ts) if (m.end_log_ts and m.start_log_ts) else 0.0
            now = time.time()
            if before is not None and after is not None:
                diff = diff_inventories(before, after)
                self.last_snapshot = after
                self.pre_mission_snapshot = after
                credits = diff["credits"] if diff["credits"] != 0 else m.reward_credits_tag
                endo = diff["endo"]
                items = diff["items"]
                tracked = True
            else:
                if after is not None:
                    self.last_snapshot = after
                credits = m.reward_credits_tag
                endo = 0
                items = []
                tracked = False

            rec = {
                "id": f"run-{int(now * 1000)}",
                "dedup_key": f"ee:{self._ee_session_tag}:{m.end_log_ts:.3f}" if m.end_log_ts else None,
                "ts": now,
                "iso_time": datetime.fromtimestamp(now, tz=timezone.utc).astimezone().isoformat(timespec="seconds"),
                "mission": m.name or m.node or "UNKNOWN",
                "node": m.node,
                "result": m.result or "succeeded",
                "duration_s": round(dur, 1),
                "credits": credits,
                "endo": endo,
                "syndicate_xp": m.syndicate_xp,
                "items": items,
                "resources_tracked": tracked,
                "source": "memory_diff" if tracked else "ee_log",
            }
            self.store.add(rec)

    def _poll_ee_log(self) -> None:
        if not self.ee_log_path.exists():
            self.ee_log_ok = False
            return
        self.ee_log_ok = True
        st = self.ee_log_path.stat()
        if st.st_size < self._ee_offset:
            # Warframe restarted and truncated EE.log.
            self._ee_offset = 0
            self._ee_file_ctime = st.st_ctime
            self._ee_session_tag = f"{int(st.st_ctime)}"
            self.parser = EELogParser()
        if st.st_size == self._ee_offset:
            return
        with self.ee_log_path.open("r", encoding="utf-8", errors="replace") as f:
            f.seek(self._ee_offset)
            for line in f:
                ev = self.parser.feed_line(line)
                if ev:
                    self._handle_live_event(ev[0], ev[1])
            self._ee_offset = f.tell()

    def status(self) -> dict[str, Any]:
        with self.lock:
            cur = self.parser.current
            active = None
            if cur is not None:
                active = {
                    "name": cur.name or cur.node or "Загрузка...",
                    "node": cur.node,
                    "elapsed_s": round(max(0.0, time.time() - cur.started_at), 1) if cur.started_at else 0.0,
                }
            return {
                "attached": self.pid is not None,
                "pid": self.pid,
                "ee_log_ok": self.ee_log_ok,
                "ee_log_path": str(self.ee_log_path),
                "data_file": str(self.store.path),
                "active_mission": active,
                "current_inventory": self.last_snapshot.to_summary() if self.last_snapshot else None,
                "last_error": self.last_error,
            }

    def run_forever(self) -> None:
        with self.lock:
            self._catchup_ee_log()
            snap = self.take_snapshot(wait_for_change=False)
            if snap is not None:
                self.last_snapshot = snap
                if self.parser.current is not None:
                    self.pre_mission_snapshot = snap

        last_proc_check = 0.0
        while not self.stop_event.is_set():
            with self.lock:
                self._poll_ee_log()
                now = time.time()
                if now - last_proc_check >= 5.0:
                    last_proc_check = now
                    if self.pid is None or self.last_snapshot is None:
                        snap = self.take_snapshot(wait_for_change=False)
                        if snap is not None:
                            self.last_snapshot = snap
            self.stop_event.wait(0.5)
        self._close_process()


def make_handler(store: MissionStatsStore, tracker: MissionTrackerService):
    class Handler(http.server.BaseHTTPRequestHandler):
        def log_message(self, fmt: str, *args: Any) -> None:
            return

        def _send_json(self, code: int, payload: Any) -> None:
            body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
            self.send_response(code)
            self.send_header("Content-Type", "application/json; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self) -> None:
            parsed = urllib.parse.urlparse(self.path)
            if parsed.path in ("/", "/index.html"):
                try:
                    html = UI_FILE.read_bytes()
                except OSError as exc:
                    self._send_json(500, {"error": f"UI file missing: {exc}"})
                    return
                self.send_response(200)
                self.send_header("Content-Type", "text/html; charset=utf-8")
                self.send_header("Content-Length", str(len(html)))
                self.end_headers()
                self.wfile.write(html)
                return

            if parsed.path == "/api/stats":
                qs = urllib.parse.parse_qs(parsed.query)
                mission = qs.get("mission", [""])[0]
                time_range = qs.get("range", ["all"])[0]
                tracked_only = qs.get("tracked_only", ["0"])[0] in ("1", "true")
                data = store.query(mission_filter=mission, time_range=time_range, tracked_only=tracked_only)
                data["status"] = tracker.status()
                self._send_json(200, data)
                return

            self._send_json(404, {"error": f"not found: {parsed.path}"})

        def do_POST(self) -> None:
            parsed = urllib.parse.urlparse(self.path)
            if parsed.path == "/api/snapshot":
                res = tracker.manual_snapshot_diff()
                self._send_json(200 if res.get("ok") else 400, res)
                return
            self._send_json(404, {"error": f"not found: {parsed.path}"})

        def do_DELETE(self) -> None:
            parsed = urllib.parse.urlparse(self.path)
            if parsed.path.startswith("/api/missions/"):
                rec_id = urllib.parse.unquote(parsed.path[len("/api/missions/") :])
                ok = store.delete(rec_id)
                self._send_json(200 if ok else 404, {"ok": ok})
                return
            self._send_json(404, {"error": f"not found: {parsed.path}"})

    return Handler


def main() -> None:
    ap = argparse.ArgumentParser(description="Warframe mission resource statistics & web dashboard")
    ap.add_argument("--port", type=int, default=DEFAULT_PORT, help=f"HTTP port (default {DEFAULT_PORT})")
    ap.add_argument("--host", default="127.0.0.1", help="Bind address (default 127.0.0.1)")
    ap.add_argument("--ee-log", type=Path, default=DEFAULT_EE_LOG, help="Path to Warframe EE.log")
    ap.add_argument("--data", type=Path, default=DEFAULT_DATA_FILE, help="Path to mission_stats.jsonl")
    ap.add_argument("--open", action="store_true", help="Open dashboard in default browser")
    args = ap.parse_args()

    store = MissionStatsStore(args.data)
    tracker = MissionTrackerService(store, args.ee_log)
    worker = threading.Thread(target=tracker.run_forever, daemon=True)
    worker.start()

    server = http.server.ThreadingHTTPServer((args.host, args.port), make_handler(store, tracker))
    url = f"http://{args.host}:{args.port}/"
    print(f"Warframe Mission Stats running at {url}")
    print(f"  EE.log: {args.ee_log}")
    print(f"  Store : {args.data}")
    if args.open:
        webbrowser.open(url)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        tracker.stop_event.set()
        server.server_close()


if __name__ == "__main__":
    main()

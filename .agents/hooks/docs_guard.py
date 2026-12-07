#!/usr/bin/env python3
"""Antigravity lifecycle hook enforcing ARCHITECTURE.md, Excalidraw blueprint, and GLOSSARY.md invalidation.

Events handled (stdin JSON, Antigravity camelCase & Cursor snake_case):
  - PostToolUse: tracks code/ADR/config edits per conversationId and clears
    pending invalidation when ARCHITECTURE.md, the Excalidraw blueprint,
    or GLOSSARY.md is updated.
  - Stop: prompts continuation once when tracked changes may have invalidated
    ARCHITECTURE.md, docs/architecture/warframe-tools-architecture.excalidraw,
    or GLOSSARY.md without a corresponding update.

Emergency bypass: set DOCS_GUARD_BYPASS=1 (or GRAPHIFY_GUARD_BYPASS=1).
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
from pathlib import Path
from typing import Any

from graphify_guard import (
    SESSIONS_DIR_REL,
    WRITE_TOOLS,
    emit,
    extract_tool_path,
    is_cursor_payload,
    normalize_payload,
    rel_posix,
    resolve_workspace_root,
)

CODE_ROOTS = ("crates/", "apps/", "tools/dumper/")
ARCH_EXACT_NAMES = frozenset({"Cargo.toml"})
GLOSSARY_EXTS = frozenset({".rs", ".py"})
EXCALIDRAW_PATH = "docs/architecture/warframe-tools-architecture.excalidraw"


def _safe_conv_id(conv_id: str) -> str:
    return re.sub(r"[^A-Za-z0-9._-]", "_", conv_id or "default")[:96]


def _state_path(root: Path, conv_id: str) -> Path:
    return root / SESSIONS_DIR_REL / f"docs-{_safe_conv_id(conv_id)}.json"


def _load_state(root: Path, conv_id: str) -> dict[str, Any]:
    path = _state_path(root, conv_id)
    if path.is_file():
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
            if isinstance(data, dict):
                return data
        except (OSError, ValueError):
            pass
    return {
        "baseline": None,
        "arch_triggers": [],
        "excalidraw_triggers": [],
        "glossary_triggers": [],
        "reminded_sig": "",
    }


def _save_state(root: Path, conv_id: str, state: dict[str, Any]) -> None:
    path = _state_path(root, conv_id)
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(state, indent=2), encoding="utf-8")
    except OSError:
        pass


def _git_porcelain(root: Path) -> dict[str, str]:
    try:
        proc = subprocess.run(
            ["git", "status", "--porcelain=v1", "-uall"],
            cwd=str(root),
            capture_output=True,
            text=True,
            timeout=5,
        )
        if proc.returncode != 0:
            return {}
    except (OSError, subprocess.SubprocessError):
        return {}

    entries: dict[str, str] = {}
    for line in proc.stdout.splitlines():
        if len(line) < 4:
            continue
        status = line[:2]
        raw_path = line[3:].strip()
        if " -> " in raw_path:
            raw_path = raw_path.split(" -> ", 1)[1].strip()
        raw_path = raw_path.strip('"').replace("\\", "/")
        entries[raw_path] = status
    return entries


def _is_test_path(rel: str) -> bool:
    parts = rel.lower().split("/")
    return "tests" in parts or parts[-1].startswith("test_") or parts[-1].endswith("_test.rs")


def classify_path(rel: str, *, structural: bool = False) -> tuple[bool, bool]:
    """Return (invalidates_architecture, invalidates_glossary) for a repo-relative POSIX path."""
    norm = rel.replace("\\", "/").lstrip("./")
    if not norm or _is_test_path(norm):
        return (False, False)

    if norm in ("ARCHITECTURE.md", "GLOSSARY.md"):
        return (False, False)

    in_code = norm.startswith(CODE_ROOTS)
    in_adr = norm.startswith("docs/adr/")
    in_cfg = norm.startswith(("config/", "generated/offsets/"))
    name = norm.rsplit("/", 1)[-1]
    ext = Path(norm).suffix.lower()

    arch = (
        name == "Cargo.toml"
        or in_adr
        or in_cfg
        or (in_code and (name in ARCH_EXACT_NAMES or structural))
    )
    glossary = in_adr or (in_code and ext in GLOSSARY_EXTS)
    return (arch, glossary)


def _record_path(state: dict[str, Any], rel: str, *, structural: bool = False) -> None:
    norm = rel.replace("\\", "/").lstrip("./")
    state.setdefault("excalidraw_triggers", [])
    if norm == "ARCHITECTURE.md":
        state["arch_triggers"] = []
        if norm not in state["excalidraw_triggers"]:
            state["excalidraw_triggers"].append(norm)
        return
    if norm == EXCALIDRAW_PATH:
        state["excalidraw_triggers"] = []
        return
    if norm == "GLOSSARY.md":
        state["glossary_triggers"] = []
        return

    arch, glossary = classify_path(norm, structural=structural)
    if arch:
        if norm not in state["arch_triggers"]:
            state["arch_triggers"].append(norm)
        if norm not in state["excalidraw_triggers"]:
            state["excalidraw_triggers"].append(norm)
    if glossary and norm not in state["glossary_triggers"]:
        state["glossary_triggers"].append(norm)


def handle_post_tool_use(payload: dict[str, Any], root: Path) -> dict[str, Any]:
    if payload.get("error"):
        return {}

    tool_call = payload.get("toolCall") or {}
    tool_name = str(tool_call.get("name") or "").lower()
    args = tool_call.get("args") or {}
    conv_id = str(payload.get("conversationId") or "default")

    state = _load_state(root, conv_id)
    if state.get("baseline") is None:
        state["baseline"] = _git_porcelain(root)

    if tool_name in WRITE_TOOLS:
        raw_path = extract_tool_path(args)
        if raw_path:
            target = Path(raw_path)
            if not target.is_absolute():
                target = root / target
            rel = rel_posix(target, root)
            if rel:
                # Only treat brand-new files (not overwrites of existing files or .cargo/config.toml) as structural.
                is_overwrite = bool(args.get("Overwrite") or args.get("overwrite"))
                is_new = tool_name in ("write_file", "write_to_file") and not is_overwrite
                if not rel.endswith(".cargo/config.toml"):
                    _record_path(state, rel, structural=is_new)
                    _save_state(root, conv_id, state)
        return {}

    if tool_name == "run_command":
        _save_state(root, conv_id, state)
    return {}


def handle_stop(payload: dict[str, Any], root: Path) -> dict[str, Any]:
    if os.environ.get("DOCS_GUARD_BYPASS") == "1" or os.environ.get("GRAPHIFY_GUARD_BYPASS") == "1":
        return {"decision": "allow"}

    term_reason = str(payload.get("terminationReason") or "")
    if term_reason in ("USER_CANCELED", "ERROR", "MAX_INVOCATIONS", "MAX_FORCED_INVOCATIONS"):
        return {"decision": "allow"}
    if str(payload.get("status") or "").lower() in ("aborted", "error"):
        return {"decision": "allow"}

    try:
        cursor_loop_count = int(payload.get("loop_count") or 0)
    except (TypeError, ValueError):
        cursor_loop_count = 0
    if payload.get("continuationActive") or cursor_loop_count > 0:
        return {"decision": "allow"}

    conv_id = str(payload.get("conversationId") or "default")
    state = _load_state(root, conv_id)

    # Also catch file additions/deletions/renames made via shell commands during this session
    baseline = state.get("baseline")
    if isinstance(baseline, dict):
        current = _git_porcelain(root)
        for rel, status in current.items():
            if baseline.get(rel) != status and not rel.endswith(".cargo/config.toml"):
                structural = any(ch in status for ch in ("A", "D", "R", "?"))
                _record_path(state, rel, structural=structural)
        state["baseline"] = current

    arch_triggers: list[str] = list(state.get("arch_triggers") or [])
    excalidraw_triggers: list[str] = list(state.get("excalidraw_triggers") or [])
    glossary_triggers: list[str] = list(state.get("glossary_triggers") or [])
    if not arch_triggers and not excalidraw_triggers and not glossary_triggers:
        _save_state(root, conv_id, state)
        return {"decision": "allow"}

    # Clear pending triggers once reminded so confirming or updating a subset of docs never re-fires
    # for already-acknowledged paths on subsequent turns.
    state["arch_triggers"] = []
    state["excalidraw_triggers"] = []
    state["glossary_triggers"] = []
    state["reminded_sig"] = ""
    _save_state(root, conv_id, state)

    parts: list[str] = []
    if arch_triggers:
        sample = ", ".join(f"`{p}`" for p in arch_triggers[:6])
        parts.append(f"`ARCHITECTURE.md` (triggered by {sample})")
    if excalidraw_triggers:
        sample = ", ".join(f"`{p}`" for p in excalidraw_triggers[:6])
        parts.append(f"`{EXCALIDRAW_PATH}` (triggered by {sample})")
    if glossary_triggers:
        sample = ", ".join(f"`{p}`" for p in glossary_triggers[:6])
        parts.append(f"`GLOSSARY.md` (triggered by {sample})")

    return {
        "decision": "continue",
        "reason": (
            "DOCS INVALIDATION GATE: Changes in this session may require updating "
            + ", ".join(parts)
            + ". Review and update the affected doc(s)/blueprint if structure, boundaries, ADRs, "
            "or domain terminology changed (or confirm no update is needed before finishing)."
        ),
    }


def main() -> None:
    try:
        raw = sys.stdin.buffer.read().decode("utf-8", errors="replace").strip()
        payload = json.loads(raw) if raw else {}
        if not isinstance(payload, dict):
            payload = {}
    except Exception:
        payload = {}

    cursor_mode = is_cursor_payload(payload)
    payload = normalize_payload(payload)
    event = str(payload.get("hookEventName") or "")
    root = resolve_workspace_root(payload)

    try:
        if event == "PostToolUse":
            emit(handle_post_tool_use(payload, root), cursor_mode=cursor_mode)
        elif event == "Stop":
            emit(handle_stop(payload, root), cursor_mode=cursor_mode)
        else:
            emit({}, cursor_mode=cursor_mode)
    except Exception:
        if event == "Stop":
            emit({"decision": "allow"}, cursor_mode=cursor_mode)
        else:
            emit({}, cursor_mode=cursor_mode)


if __name__ == "__main__":
    main()

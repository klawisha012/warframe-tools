#!/usr/bin/env python3
"""Antigravity lifecycle hook enforcing Graphify read-first and invalidation guarantees.

Events handled (from stdin JSON, camelCase per Antigravity hooks contract):
  - SessionStart: auto-refreshes stale/missing graph and injects graph status.
  - PreToolUse:
      * Auto-refreshes stale graph BEFORE graphify read commands or GRAPH_REPORT reads.
      * Hard-denies raw workspace file reads and raw codebase searches until the
        conversation has verified at least one graph read/query.
  - PostToolUse:
      * Records verified graph read proof per conversationId (unlocks raw reads).
      * Immediately invalidates and rebuilds graphify-out/ after edits or mutating commands.
  - Stop:
      * Verifies zero un-rebuilt drift before turn end; auto-rebuilds or forces
        continuation if manual intervention (e.g. `graphify update . --force`) is needed.

Emergency bypass for humans: set GRAPHIFY_GUARD_BYPASS=1.
"""

from __future__ import annotations

import fnmatch
import json
import os
import re
import shutil
import subprocess
import sys
import time
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

GRAPH_OUT_DIR = "graphify-out"
CACHE_DIR_REL = Path(GRAPH_OUT_DIR) / ".cache"
SESSIONS_DIR_REL = CACHE_DIR_REL / "sessions"
INVALIDATION_FILE_REL = CACHE_DIR_REL / "invalidation.json"
LOCK_FILE_REL = CACHE_DIR_REL / "refresh.lock"
REFRESH_COOLDOWN_SECONDS = float(os.environ.get("GRAPHIFY_GUARD_COOLDOWN_S", "60"))
LOCK_STALE_SECONDS = 120.0

ALWAYS_IGNORED_DIRS = frozenset({
    ".git",
    ".agents",
    ".agent",
    ".claude",
    ".gemini",
    ".cursor",
    ".windsurf",
    "graphify-out",
    "node_modules",
    "dist",
    "build",
    "target",
    ".gradle",
    ".venv",
    "venv",
    "__pycache__",
})

META_EXEMPT_FILES = frozenset({
    "agents.md",
    "claude.md",
    "gemini.md",
    ".gitignore",
    ".graphifyignore",
    ".gitattributes",
    "skills-lock.json",
})

# File extensions indexed by `graphify update .` (AST + structured docs/configs)
TRACKED_EXTENSIONS = frozenset({
    ".py", ".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs",
    ".go", ".rs", ".java", ".groovy", ".gradle", ".kt", ".kts", ".scala",
    ".c", ".h", ".cpp", ".cc", ".cxx", ".hpp", ".cs", ".rb", ".php",
    ".swift", ".lua", ".zig", ".ps1", ".psm1", ".psd1", ".sh", ".bash",
    ".sql", ".json", ".tf", ".tfvars", ".hcl", ".vue", ".svelte", ".astro",
    ".dart", ".ex", ".exs", ".erl", ".hrl", ".r", ".sol",
    ".md", ".mdx", ".txt", ".rst", ".yaml", ".yml", ".pdf",
})

GRAPH_READ_SUBCOMMANDS = frozenset({
    "query", "explain", "path", "affected", "god-nodes", "section", "diagnose",
})
GRAPH_ADMIN_SUBCOMMANDS = frozenset({
    "update", "extract", "cluster-only", "label", "watch", "hook", "install",
    "uninstall", "export", "tree", "check-update", "save-result", "reflect",
    "benchmark", "global", "merge-graphs", "merge-driver", "prs", "provider",
})

RAW_SEARCH_EXECUTABLES = frozenset({
    "rg", "ripgrep", "grep", "egrep", "fgrep", "zgrep", "find", "fd",
    "ack", "ag", "findstr", "select-string", "sls",
})
RAW_READ_EXECUTABLES = frozenset({
    "cat", "type", "get-content", "gc", "head", "tail", "more", "less",
})
COMMAND_WRAPPERS = frozenset({
    "sudo", "command", "exec", "nohup", "time", "nice", "env", "xargs", "timeout",
})

READ_TOOLS = frozenset({"read_file", "view_file"})
WRITE_TOOLS = frozenset({
    "write_file",
    "edit_file",
    "write_to_file",
    "replace_file_content",
    "multi_replace_file_content",
})
SEARCH_TOOLS = frozenset({"grep_search", "find_by_name", "list_dir"})


@dataclass
class DriftReport:
    missing: bool = False
    added: list[str] = field(default_factory=list)
    modified: list[str] = field(default_factory=list)
    deleted: list[str] = field(default_factory=list)
    dirty_flag: bool = False
    needs_update_flag: bool = False
    last_error: str = ""

    @property
    def has_drift(self) -> bool:
        return bool(
            self.missing
            or self.added
            or self.modified
            or self.deleted
            or self.dirty_flag
        )

    def summary(self) -> str:
        parts: list[str] = []
        if self.missing:
            parts.append("graph missing")
        if self.added:
            parts.append(f"+{len(self.added)} added")
        if self.modified:
            parts.append(f"~{len(self.modified)} modified")
        if self.deleted:
            parts.append(f"-{len(self.deleted)} deleted")
        if self.dirty_flag and not parts:
            parts.append("dirty flag set")
        return ", ".join(parts) if parts else "fresh"


CURSOR_TOOL_NAMES = {
    "read": "read_file",
    "grep": "grep_search",
    "glob": "grep_search",
    "shell": "run_command",
    "write": "write_file",
    "strreplace": "edit_file",
    "delete": "edit_file",
    "editnotebook": "edit_file",
}


def is_cursor_payload(payload: dict[str, Any]) -> bool:
    """Detect Cursor snake_case hook payloads so Antigravity receives strict protojson output."""
    return any(
        key in payload
        for key in (
            "hook_event_name",
            "cursor_version",
            "workspace_roots",
            "tool_name",
            "tool_input",
        )
    )


def normalize_payload(payload: dict[str, Any]) -> dict[str, Any]:
    """Accept both Antigravity camelCase and Cursor snake_case hook events."""
    event = str(payload.get("hookEventName") or payload.get("hook_event_name") or "")
    aliases = {
        "sessionstart": "SessionStart",
        "pretooluse": "PreToolUse",
        "posttooluse": "PostToolUse",
        "stop": "Stop",
    }
    if event:
        payload["hookEventName"] = aliases.get(event.lower(), event)
    if not payload.get("workspacePaths"):
        roots = payload.get("workspace_roots") or payload.get("workspaceRoots")
        if isinstance(roots, list) and roots:
            payload["workspacePaths"] = roots
    if not payload.get("conversationId"):
        conv = payload.get("conversation_id") or payload.get("conversationId")
        if conv:
            payload["conversationId"] = conv
    if isinstance(payload.get("toolCall"), dict):
        return payload
    name = str(payload.get("tool_name") or payload.get("toolName") or "")
    args = payload.get("tool_input") or payload.get("toolInput") or {}
    if not isinstance(args, dict):
        args = {}
    else:
        args = dict(args)
    mapped = CURSOR_TOOL_NAMES.get(re.sub(r"[^a-z]", "", name.lower()), name)
    if isinstance(payload.get("command"), str) and "command" not in args:
        args["command"] = payload["command"]
    path = args.get("path") or args.get("file_path") or args.get("filePath")
    if isinstance(path, str) and path.strip():
        args.setdefault("Path", path.strip())
    if name or args:
        payload["toolCall"] = {"name": mapped, "args": args}
    return payload


def emit(payload: dict[str, Any], *, cursor_mode: bool = False) -> None:
    out = dict(payload)
    if cursor_mode:
        decision = str(out.get("decision") or "")
        if decision == "deny":
            out.setdefault("permission", "deny")
            out.setdefault("user_message", out.get("reason", ""))
            out.setdefault("agent_message", out.get("reason", ""))
        elif decision == "allow":
            out.setdefault("permission", "allow")
        elif decision == "continue":
            out.setdefault("followup_message", out.get("reason", ""))
        if "additional_context" not in out:
            steps = out.get("injectSteps")
            if isinstance(steps, list) and steps:
                first = steps[0]
                if isinstance(first, dict):
                    sm = first.get("systemMessage")
                    if isinstance(sm, dict) and isinstance(sm.get("systemMessage"), str):
                        out["additional_context"] = sm["systemMessage"]
    sys.stdout.write(json.dumps(out, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def norm_path_str(p: Path) -> str:
    try:
        resolved = p.resolve()
    except OSError:
        resolved = p
    return os.path.normcase(str(resolved))


def is_within(child: Path, parent: Path) -> bool:
    c = norm_path_str(child)
    p = norm_path_str(parent)
    if c == p:
        return True
    sep = os.sep
    if not p.endswith(sep):
        p += sep
    return c.startswith(p)


def rel_posix(path: Path, root: Path) -> str | None:
    try:
        return path.resolve().relative_to(root.resolve()).as_posix()
    except (ValueError, OSError):
        return None


def resolve_workspace_root(payload: dict[str, Any]) -> Path:
    ws_paths = payload.get("workspacePaths")
    if isinstance(ws_paths, list) and ws_paths:
        cand = Path(str(ws_paths[0]))
        if cand.is_dir():
            return cand.resolve()
    cwd = payload.get("cwd")
    if isinstance(cwd, str) and cwd.strip():
        cand = Path(cwd)
        if cand.is_dir():
            return cand.resolve()
    # Script lives in <root>/.agents/hooks/graphify_guard.py
    return Path(__file__).resolve().parents[2]


def find_graphify_exe() -> str:
    found = shutil.which("graphify")
    if found:
        return found
    home = Path.home()
    candidates = [
        home / ".local" / "bin" / "graphify.exe",
        home / ".local" / "bin" / "graphify",
        home / "AppData" / "Roaming" / "uv" / "tools" / "graphifyy" / "Scripts" / "graphify.exe",
        home / ".local" / "share" / "uv" / "tools" / "graphifyy" / "bin" / "graphify",
    ]
    for cand in candidates:
        if cand.is_file():
            return str(cand)
    return "graphify"


def load_ignore_patterns(root: Path) -> list[str]:
    patterns: list[str] = []
    ignore_file = root / ".graphifyignore"
    if not ignore_file.is_file():
        return patterns
    try:
        for raw in ignore_file.read_text(encoding="utf-8", errors="replace").splitlines():
            line = raw.strip()
            if not line or line.startswith("#"):
                continue
            patterns.append(line.replace("\\", "/"))
    except OSError:
        pass
    return patterns


def is_ignored_rel(rel: str, patterns: list[str]) -> bool:
    rel_clean = rel.replace("\\", "/").lstrip("./")
    parts = rel_clean.split("/")
    if any(part in ALWAYS_IGNORED_DIRS for part in parts[:-1]):
        return True
    if parts and parts[0] in ALWAYS_IGNORED_DIRS:
        return True
    if len(parts) == 1 and parts[0].lower() in META_EXEMPT_FILES:
        return True
    for pat in patterns:
        if pat.endswith("/"):
            dir_pat = pat.rstrip("/")
            if rel_clean == dir_pat or rel_clean.startswith(dir_pat + "/"):
                return True
            if dir_pat in parts[:-1]:
                return True
        else:
            if fnmatch.fnmatch(rel_clean, pat) or fnmatch.fnmatch(parts[-1], pat):
                return True
    return False


def read_json_safe(path: Path) -> dict[str, Any]:
    if not path.is_file():
        return {}
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
        return data if isinstance(data, dict) else {}
    except (OSError, json.JSONDecodeError):
        return {}


def write_json_atomic(path: Path, data: dict[str, Any]) -> None:
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        tmp = path.with_suffix(path.suffix + f".{os.getpid()}.tmp")
        tmp.write_text(json.dumps(data, ensure_ascii=False, indent=2), encoding="utf-8")
        os.replace(tmp, path)
    except OSError:
        pass


def load_invalidation_state(root: Path) -> dict[str, Any]:
    return read_json_safe(root / INVALIDATION_FILE_REL)


def save_invalidation_state(root: Path, state: dict[str, Any]) -> None:
    write_json_atomic(root / INVALIDATION_FILE_REL, state)


def session_state_path(root: Path, conversation_id: str) -> Path:
    safe_id = re.sub(r"[^A-Za-z0-9_.-]", "_", conversation_id or "default")[:96]
    return root / SESSIONS_DIR_REL / f"{safe_id}.json"


def is_session_oriented(root: Path, conversation_id: str) -> bool:
    state = read_json_safe(session_state_path(root, conversation_id))
    return bool(state.get("orientedAt"))


def mark_session_oriented(root: Path, conversation_id: str, evidence: str) -> None:
    path = session_state_path(root, conversation_id)
    state = read_json_safe(path)
    queries = state.get("evidence")
    if not isinstance(queries, list):
        queries = []
    if evidence not in queries:
        queries.append(evidence)
    state["orientedAt"] = time.time()
    state["evidence"] = queries[-20:]
    write_json_atomic(path, state)
    # Best-effort prune of old session files (> 7 days)
    try:
        cutoff = time.time() - 7 * 86400
        for entry in (root / SESSIONS_DIR_REL).iterdir():
            if entry.is_file() and entry.stat().st_mtime < cutoff:
                entry.unlink(missing_ok=True)
    except OSError:
        pass


def detect_drift(root: Path) -> DriftReport:
    report = DriftReport()
    out_dir = root / GRAPH_OUT_DIR
    graph_path = out_dir / "graph.json"
    manifest_path = out_dir / "manifest.json"

    inv = load_invalidation_state(root)
    report.dirty_flag = bool(inv.get("dirty"))
    report.last_error = str(inv.get("lastError") or "")
    report.needs_update_flag = (out_dir / "needs_update").is_file()

    if not graph_path.is_file() or not manifest_path.is_file():
        report.missing = True
        return report

    manifest = read_json_safe(manifest_path)
    patterns = load_ignore_patterns(root)

    # Normalize manifest keys to relative POSIX paths
    norm_manifest: dict[str, dict[str, Any]] = {}
    for raw_key, meta in manifest.items():
        if not isinstance(meta, dict):
            continue
        key_norm = str(raw_key).replace("\\", "/")
        p = Path(key_norm)
        if p.is_absolute():
            rp = rel_posix(p, root)
            if rp is None:
                continue
            key_norm = rp
        norm_manifest[key_norm] = meta

    # 1. Check deleted or modified files recorded in manifest
    for rel, meta in norm_manifest.items():
        if is_ignored_rel(rel, patterns):
            continue
        full = root / rel
        if not full.is_file():
            report.deleted.append(rel)
            continue
        try:
            st_mtime = full.stat().st_mtime
            recorded = float(meta.get("mtime", 0.0))
            if abs(st_mtime - recorded) > 0.05:
                report.modified.append(rel)
        except (OSError, TypeError, ValueError):
            report.modified.append(rel)

    # 2. Check newly added tracked files not yet in manifest
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = [
            d for d in dirnames
            if d not in ALWAYS_IGNORED_DIRS
            and not is_ignored_rel(
                (Path(dirpath) / d).relative_to(root).as_posix() + "/", patterns
            )
        ]
        for fname in filenames:
            full = Path(dirpath) / fname
            if full.suffix.lower() not in TRACKED_EXTENSIONS:
                continue
            rel = full.relative_to(root).as_posix()
            if is_ignored_rel(rel, patterns):
                continue
            if rel not in norm_manifest:
                report.added.append(rel)

    return report


def mark_dirty(root: Path, reason: str, error: str = "") -> None:
    inv = load_invalidation_state(root)
    inv["dirty"] = True
    inv["dirtyReason"] = reason
    inv["invalidatedAt"] = time.time()
    if error:
        inv["lastError"] = error
    save_invalidation_state(root, inv)


def _pid_is_alive(pid: int) -> bool:
    if pid <= 0:
        return False
    if os.name == "nt":
        import ctypes
        kernel32 = ctypes.windll.kernel32
        handle = kernel32.OpenProcess(0x1000, False, pid)  # PROCESS_QUERY_LIMITED_INFORMATION
        if not handle:
            return False
        try:
            code = ctypes.c_ulong()
            if kernel32.GetExitCodeProcess(handle, ctypes.byref(code)):
                return code.value == 259  # STILL_ACTIVE
            return False
        finally:
            kernel32.CloseHandle(handle)
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        return True
    except OSError:
        return False


def _acquire_refresh_lock(root: Path) -> Path | None:
    lock_path = root / LOCK_FILE_REL
    lock_path.parent.mkdir(parents=True, exist_ok=True)
    payload = json.dumps({"pid": os.getpid(), "startedAt": time.time()}).encode("utf-8")

    for attempt in range(2):
        try:
            fd = os.open(str(lock_path), os.O_CREAT | os.O_EXCL | os.O_WRONLY)
            try:
                os.write(fd, payload)
            finally:
                os.close(fd)
            return lock_path
        except FileExistsError:
            meta = read_json_safe(lock_path)
            pid = int(meta.get("pid") or 0)
            started_at = float(meta.get("startedAt") or 0.0)
            age = time.time() - started_at if started_at > 0 else LOCK_STALE_SECONDS
            if age < LOCK_STALE_SECONDS and _pid_is_alive(pid):
                return None
            # Stale lock from a crashed/killed hook; clear and retry once.
            if attempt == 0:
                try:
                    lock_path.unlink(missing_ok=True)
                except OSError:
                    return None
        except OSError:
            return None
    return None


def _release_refresh_lock(lock_path: Path | None) -> None:
    if lock_path is not None:
        try:
            lock_path.unlink(missing_ok=True)
        except OSError:
            pass


def refresh_graph(root: Path, reason: str) -> tuple[bool, str]:
    """Synchronously rebuild graphify-out/ via `graphify update .` (AST + docs, 0 LLM cost)."""
    now = time.time()
    graph_missing = not (root / GRAPH_OUT_DIR / "graph.json").is_file()
    inv = load_invalidation_state(root)
    if not graph_missing and REFRESH_COOLDOWN_SECONDS > 0:
        last_ts = max(
            float(inv.get("lastRebuildAt") or 0.0),
            float(inv.get("lastAttemptAt") or 0.0),
        )
        if last_ts > 0 and (now - last_ts) < REFRESH_COOLDOWN_SECONDS:
            return True, f"skipped: cooldown ({int(REFRESH_COOLDOWN_SECONDS - (now - last_ts))}s left)"

    lock_path = _acquire_refresh_lock(root)
    if lock_path is None:
        return True, "skipped: another graphify update is already running"

    try:
        inv = load_invalidation_state(root)
        inv["lastAttemptAt"] = time.time()
        save_invalidation_state(root, inv)

        exe = find_graphify_exe()
        env = os.environ.copy()
        env["PYTHONHASHSEED"] = "0"
        env.setdefault("GRAPHIFY_MAX_WORKERS", "1")
        try:
            proc = subprocess.run(
                [exe, "update", "."],
                cwd=str(root),
                env=env,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=24,
            )
        except Exception as exc:
            err = f"graphify update failed to execute: {exc}"
            mark_dirty(root, reason, err)
            return False, err

        combined = (proc.stdout or "") + "\n" + (proc.stderr or "")
        if proc.returncode != 0:
            err = combined.strip()[-600:] or f"exit code {proc.returncode}"
            mark_dirty(root, reason, err)
            return False, err

        # Verify shrink guard didn't refuse silently with exit 0
        if "Refusing to overwrite" in combined:
            err = combined.strip()[-600:]
            mark_dirty(root, reason, err)
            return False, err

        inv = load_invalidation_state(root)
        inv["dirty"] = False
        inv["dirtyReason"] = ""
        inv["lastError"] = ""
        inv["lastRebuildAt"] = time.time()
        inv["lastRebuildReason"] = reason
        inv["graphVersion"] = int(inv.get("graphVersion", 0)) + 1
        save_invalidation_state(root, inv)
        return True, combined.strip()
    finally:
        _release_refresh_lock(lock_path)


def graph_stats_summary(root: Path) -> str:
    graph_path = root / GRAPH_OUT_DIR / "graph.json"
    if not graph_path.is_file():
        return "graph.json not present"
    try:
        data = json.loads(graph_path.read_text(encoding="utf-8"))
        nodes = len(data.get("nodes", []))
        links = len(data.get("links", data.get("edges", [])))
        communities = {
            n.get("community") for n in data.get("nodes", [])
            if isinstance(n, dict) and n.get("community") is not None
        }
        return f"{nodes} nodes, {links} edges, {len(communities)} communities"
    except Exception:
        return "graph.json present"


def extract_tool_path(args: dict[str, Any]) -> str:
    for key in (
        "Path", "AbsolutePath", "TargetFile", "file_path", "path",
        "SearchPath", "DirectoryPath", "SearchDirectory",
    ):
        val = args.get(key)
        if isinstance(val, str) and val.strip():
            return val.strip()
    return ""


def extract_command(args: dict[str, Any]) -> str:
    for key in ("CommandLine", "command", "cmd"):
        val = args.get(key)
        if isinstance(val, str) and val.strip():
            return val.strip()
    return ""


def split_command_segments(cmd: str) -> list[list[str]]:
    # Strip quoted strings so prose arguments don't look like executables
    cleaned = re.sub(r"'[^']*'", " ", cmd)
    cleaned = re.sub(r'"[^"]*"', " ", cleaned)
    segments: list[list[str]] = []
    for seg in re.split(r"[|;&\r\n]|\$\(|`|\(|\)|\{|\}", cleaned):
        toks = seg.split()
        if toks:
            segments.append(toks)
    return segments


def first_executable(tokens: list[str]) -> tuple[str, list[str]]:
    i = 0
    while i < len(tokens):
        tok = tokens[i]
        if tok == "&":
            i += 1
            continue
        if "=" in tok.split("/")[-1] and not tok.startswith(("-", "/")):
            i += 1
            continue
        name = tok.replace("\\", "/").rsplit("/", 1)[-1].lower()
        for ext in (".exe", ".ps1", ".cmd", ".bat"):
            if name.endswith(ext):
                name = name[: -len(ext)]
                break
        if name in COMMAND_WRAPPERS:
            i += 1
            while i < len(tokens) and tokens[i].startswith("-"):
                i += 1
            continue
        return name, tokens[i + 1 :]
    return "", []


def classify_shell_command(cmd: str) -> str:
    """Return one of: 'graph_read', 'graph_admin', 'raw_explore', 'other'."""
    saw_graph_read = False
    saw_graph_admin = False
    saw_raw_explore = False
    cmd_lower = cmd.lower().replace("\\", "/")
    targets_graph_out = "graphify-out/" in cmd_lower or "graphify-out" in cmd_lower

    for toks in split_command_segments(cmd):
        exe, rest = first_executable(toks)
        if not exe:
            continue
        if exe == "graphify":
            sub = next((t.lower() for t in rest if not t.startswith("-")), "")
            if sub in GRAPH_READ_SUBCOMMANDS:
                saw_graph_read = True
            else:
                saw_graph_admin = True
            continue
        if exe in RAW_SEARCH_EXECUTABLES:
            saw_raw_explore = True
            continue
        if exe == "git" and any(t.lower() == "grep" for t in rest[:3]):
            saw_raw_explore = True
            continue
        if exe in ("get-childitem", "gci", "dir", "ls") and any(
            t.lower() in ("-recurse", "-r") for t in rest
        ):
            saw_raw_explore = True
            continue
        if exe in RAW_READ_EXECUTABLES and not targets_graph_out:
            saw_raw_explore = True
            continue

    if saw_graph_read:
        return "graph_read"
    if saw_graph_admin:
        return "graph_admin"
    if saw_raw_explore:
        return "raw_explore"
    return "other"


def is_graph_artifact_path(path: Path, root: Path) -> bool:
    rel = rel_posix(path, root)
    if rel is None:
        return False
    low = rel.lower()
    return low == "graphify-out" or low.startswith("graphify-out/")


def is_exempt_workspace_path(path: Path, root: Path) -> bool:
    """Paths that never require graph orientation to read (outside repo, meta configs, graphify-out)."""
    if not is_within(path, root):
        return True
    rel = rel_posix(path, root)
    if rel is None:
        return True
    low = rel.lower()
    if low == "graphify-out" or low.startswith("graphify-out/"):
        return True
    parts = low.split("/")
    if parts[0] in (".agents", ".agent", ".claude", ".cursor", ".gemini", ".git"):
        return True
    if len(parts) == 1 and parts[0] in META_EXEMPT_FILES:
        return True
    return False


def handle_session_start(payload: dict[str, Any], root: Path) -> dict[str, Any]:
    drift = detect_drift(root)
    refresh_note = ""
    if drift.has_drift:
        ok, detail = refresh_graph(root, f"SessionStart ({drift.summary()})")
        if ok and detail.startswith("skipped:"):
            refresh_note = f"Graph refresh deferred ({detail}; drift: {drift.summary()})."
        elif ok:
            refresh_note = f"Auto-refreshed stale graph ({drift.summary()})."
        else:
            refresh_note = (
                f"WARNING: Graph auto-refresh failed ({detail}). "
                "Run `graphify update .` (or `--force` after deletions)."
            )
    else:
        refresh_note = "Graph is fresh and synchronized with workspace files."

    stats = graph_stats_summary(root)
    msg = (
        f"[graphify-guard] Knowledge graph active at `graphify-out/graph.json` ({stats}). "
        f"{refresh_note} "
        "ENFORCED PROTOCOL: Raw reads/searches of project files are blocked by PreToolUse "
        "until you orient via `graphify query \"<question>\"`, `graphify explain \"<symbol>\"`, "
        "`graphify path \"<A>\" \"<B>\"`, `graphify section \"<heading>\"`, `graphify god-nodes`, "
        "or reading `graphify-out/GRAPH_REPORT.md`. File edits automatically invalidate and "
        "rebuild the graph."
    )
    return {
        "injectSteps": [
            {"systemMessage": {"systemMessage": msg}}
        ]
    }


def handle_pre_tool_use(payload: dict[str, Any], root: Path) -> dict[str, Any]:
    if os.environ.get("GRAPHIFY_GUARD_BYPASS") == "1":
        return {"decision": "allow"}

    tool_call = payload.get("toolCall") or {}
    tool_name = str(tool_call.get("name") or "").lower()
    args = tool_call.get("args") or {}
    conv_id = str(payload.get("conversationId") or "default")

    # 1. Shell commands
    if tool_name == "run_command":
        cmd = extract_command(args)
        kind = classify_shell_command(cmd)
        if kind == "graph_read":
            # Guarantee freshness BEFORE every graph read
            drift = detect_drift(root)
            if drift.has_drift:
                refresh_graph(root, f"PreToolUse graph read ({drift.summary()})")
            return {"decision": "allow"}
        if kind == "graph_admin":
            return {"decision": "allow"}
        if kind == "raw_explore":
            drift = detect_drift(root)
            if drift.missing:
                refresh_graph(root, "PreToolUse auto-bootstrap")
            if (root / GRAPH_OUT_DIR / "graph.json").is_file() and not is_session_oriented(root, conv_id):
                return {
                    "decision": "deny",
                    "reason": (
                        "GRAPHIFY READ GUARD: Raw codebase search/read via shell is blocked "
                        "until you consult the knowledge graph in this session. Run "
                        "`graphify query \"<question>\"` (or `graphify explain` / `graphify path` "
                        "/ `graphify section` / `graphify god-nodes`) or read "
                        "`graphify-out/GRAPH_REPORT.md` first."
                    ),
                }
        return {"decision": "allow"}

    # 2. Direct file reads
    if tool_name in READ_TOOLS:
        raw_path = extract_tool_path(args)
        if not raw_path:
            return {"decision": "allow"}
        target = Path(raw_path)
        if not target.is_absolute():
            target = root / target

        if is_graph_artifact_path(target, root):
            # Guarantee freshness BEFORE reading GRAPH_REPORT.md / graph.json / wiki
            drift = detect_drift(root)
            if drift.has_drift:
                refresh_graph(root, f"PreToolUse graph artifact read ({drift.summary()})")
            return {"decision": "allow"}

        if is_exempt_workspace_path(target, root):
            return {"decision": "allow"}

        drift = detect_drift(root)
        if drift.missing:
            refresh_graph(root, "PreToolUse auto-bootstrap")

        if (root / GRAPH_OUT_DIR / "graph.json").is_file() and not is_session_oriented(root, conv_id):
            return {
                "decision": "deny",
                "reason": (
                    "GRAPHIFY READ GUARD: Direct read of project file "
                    f"`{rel_posix(target, root) or raw_path}` is blocked until you consult "
                    "the knowledge graph in this session. First run "
                    "`graphify query \"<question>\"` (or `graphify explain \"<symbol>\"` / "
                    "`graphify path \"<A>\" \"<B>\"` / `graphify section \"<heading>\"`) "
                    "or read `graphify-out/GRAPH_REPORT.md`. After one graph read, raw file "
                    "reads are unlocked for this session."
                ),
            }
        return {"decision": "allow"}

    # 3. Dedicated search / directory listing tools
    if tool_name in SEARCH_TOOLS:
        raw_path = extract_tool_path(args)
        if raw_path:
            target = Path(raw_path)
            if not target.is_absolute():
                target = root / target
            if is_exempt_workspace_path(target, root):
                return {"decision": "allow"}
        if (root / GRAPH_OUT_DIR / "graph.json").is_file() and not is_session_oriented(root, conv_id):
            return {
                "decision": "deny",
                "reason": (
                    f"GRAPHIFY READ GUARD: `{tool_name}` is blocked until you consult the "
                    "knowledge graph in this session. Run `graphify query \"<question>\"` "
                    "or read `graphify-out/GRAPH_REPORT.md` first."
                ),
            }
        return {"decision": "allow"}

    return {"decision": "allow"}


def handle_post_tool_use(payload: dict[str, Any], root: Path) -> dict[str, Any]:
    if payload.get("error"):
        return {}

    tool_call = payload.get("toolCall") or {}
    tool_name = str(tool_call.get("name") or "").lower()
    args = tool_call.get("args") or {}
    conv_id = str(payload.get("conversationId") or "default")

    # 1. Record verified graph read proof
    if tool_name in READ_TOOLS:
        raw_path = extract_tool_path(args)
        if raw_path:
            target = Path(raw_path)
            if not target.is_absolute():
                target = root / target
            if is_graph_artifact_path(target, root):
                rel = rel_posix(target, root) or raw_path
                mark_session_oriented(root, conv_id, f"read:{rel}")
        return {}

    if tool_name == "call_mcp_tool":
        server = str(args.get("ServerName") or "").lower()
        if server == "graphify":
            mark_session_oriented(root, conv_id, f"mcp:{args.get('ToolName', 'query')}")
        return {}

    if tool_name == "run_command":
        cmd = extract_command(args)
        kind = classify_shell_command(cmd)
        if kind == "graph_read":
            mark_session_oriented(root, conv_id, f"cli:{cmd[:120]}")
            return {}
        if kind == "graph_admin":
            # If user/agent manually ran `graphify update` or `extract`, clear dirty flag when fresh
            if not detect_drift(root).has_drift:
                inv = load_invalidation_state(root)
                if inv.get("dirty"):
                    inv["dirty"] = False
                    inv["lastError"] = ""
                    save_invalidation_state(root, inv)
            return {}
        # Any other command might have modified/created/deleted tracked files or switched branches
        drift = detect_drift(root)
        if drift.has_drift:
            mark_dirty(root, f"PostToolUse run_command ({drift.summary()})")
            refresh_graph(root, f"PostToolUse run_command ({drift.summary()})")
        return {}

    # 2. Write / edit tools -> immediate write-through invalidation & rebuild
    if tool_name in WRITE_TOOLS:
        raw_path = extract_tool_path(args)
        if raw_path:
            target = Path(raw_path)
            if not target.is_absolute():
                target = root / target
            if is_exempt_workspace_path(target, root):
                return {}
        drift = detect_drift(root)
        if drift.has_drift:
            mark_dirty(root, f"PostToolUse {tool_name} ({drift.summary()})")
            refresh_graph(root, f"PostToolUse {tool_name} ({drift.summary()})")
        return {}

    return {}


def handle_stop(payload: dict[str, Any], root: Path) -> dict[str, Any]:
    if os.environ.get("GRAPHIFY_GUARD_BYPASS") == "1":
        return {"decision": "allow"}

    term_reason = str(payload.get("terminationReason") or "")
    if term_reason in ("USER_CANCELED", "ERROR", "MAX_INVOCATIONS", "MAX_FORCED_INVOCATIONS"):
        return {"decision": "allow"}
    if str(payload.get("status") or "").lower() in ("aborted", "error"):
        return {"decision": "allow"}

    drift = detect_drift(root)
    if not drift.has_drift:
        return {"decision": "allow"}

    ok, detail = refresh_graph(root, f"Stop gate ({drift.summary()})")
    if ok:
        return {"decision": "allow"}

    try:
        cursor_loop_count = int(payload.get("loop_count") or 0)
    except (TypeError, ValueError):
        cursor_loop_count = 0
    if payload.get("continuationActive") or cursor_loop_count > 0:
        # Avoid infinite continuation loops
        return {"decision": "allow"}

    return {
        "decision": "continue",
        "reason": (
            f"GRAPHIFY INVALIDATION GATE: Workspace has un-rebuilt graph drift ({drift.summary()}) "
            f"and automatic `graphify update .` failed:\n{detail}\n"
            "Run `graphify update .` (or `graphify update . --force` if code/files were intentionally "
            "deleted) to bring `graphify-out/graph.json` back in sync before stopping."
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
        if event == "SessionStart":
            emit(handle_session_start(payload, root), cursor_mode=cursor_mode)
        elif event == "PreToolUse":
            emit(handle_pre_tool_use(payload, root), cursor_mode=cursor_mode)
        elif event == "PostToolUse":
            emit(handle_post_tool_use(payload, root), cursor_mode=cursor_mode)
        elif event == "Stop":
            emit(handle_stop(payload, root), cursor_mode=cursor_mode)
        else:
            emit({}, cursor_mode=cursor_mode)
    except Exception as exc:
        # Fail-safe so an unexpected bug in hook code never deadlocks the IDE
        if event == "PreToolUse":
            emit(
                {"decision": "allow", "reason": f"graphify-guard fallback: {exc}"},
                cursor_mode=cursor_mode,
            )
        elif event == "Stop":
            emit({"decision": "allow"}, cursor_mode=cursor_mode)
        else:
            emit({}, cursor_mode=cursor_mode)


if __name__ == "__main__":
    main()

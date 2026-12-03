# AGENTS.md

Repository guide for AI coding agents working on **warframe-tools**.

## Knowledge Graph (Mandatory First Step)

This repository indexes code and Markdown docs in `graphify-out/` (`graph.json`, `GRAPH_REPORT.md`, `manifest.json`).

1. **Orient via graph before raw reads or searches.** Run one of:
   - `graphify query "<question>"` — scoped subgraph for architecture or code questions
   - `graphify explain "<symbol>"` — focused node and neighbors
   - `graphify path "<A>" "<B>"` — shortest path between two symbols/concepts
   - `graphify affected "<symbol>"` — impact radius before changing shared code
   - `graphify section "<heading>"` — pull a Markdown section without opening the whole doc
   - Read `graphify-out/GRAPH_REPORT.md` for whole-project hubs and communities
2. **Enforced guarantees.**
   - **Read guard (`.agents/hooks.json` → `.agents/hooks/graphify_guard.py`)**: `SessionStart` syncs stale graph data; `PreToolUse` auto-refreshes before graph queries and blocks raw workspace reads/searches until one graph query or `GRAPH_REPORT.md` read succeeds in the session.
   - **Invalidation guard**: `PostToolUse` rebuilds `graphify-out/` via `graphify update .` after edits/mutations; `Stop` verifies zero drift against `graphify-out/manifest.json` before ending a turn (use `graphify update . --force` after intentional deletions that trigger the shrink guard).
   - **Background & Git invalidation**: Git hooks (`post-commit`, `post-checkout`, `post-merge`, `post-rewrite`, merge driver) are installed via `graphify hook install`. Manage the local file watcher with `.\scripts\graphify-watch.ps1 start|status|stop|run`.
3. **Subagents.** Pass the graph-first rule into every subagent prompt that explores this repository.

Detailed rule reference: `.agents/rules/graphify.md`.

## Live Testing Protocol

- **Daemon lifecycle**: Rebuild and restart `warframe-tas` exclusively through `wf-dev reload --build` so the daemon stays on the user's interactive `WinSta0\Default` desktop. If port `17845` is down, ask the user to launch `target/release/warframe-tas.exe` on their desktop instead of killing or spawning it from an isolated agent shell.
- **Run to completion with 60 s dead-end abort**: Run `wf-dev bench <mission>` with full mission completion (`duration_s = 300` default); abort early only when immobile in one spot (`< 3 m` progress) for `>= 60 s` (`stop_reason == "stuck_timeout"`).
- **Evidence loop**: After every live run, inspect `wf-dev trace summary`, `wf-dev route --audit`, and saved `Run Replays` (`wf-dev replay hotspots` / `wf-replay`) before the next optimization.

## Done Criteria for Code or Doc Changes

Before concluding any task that creates, edits, or deletes tracked files:
- **`ARCHITECTURE.md` & Excalidraw invalidation** (enforced by `.agents/hooks.json` → `.agents/hooks/docs_guard.py`): When a change adds, removes, renames, or moves crates, apps, modules, tools, dependency boundaries, runtime loops, storage paths, or ADRs, update both `ARCHITECTURE.md` and `docs/architecture/warframe-tools-architecture.excalidraw` in the same task so the subsystem map, repo layout, import guard, ADR index, and visual blueprint stay synchronized with the workspace.
- **`GLOSSARY.md` invalidation** (enforced by `.agents/hooks.json` → `.agents/hooks/docs_guard.py`): When a change introduces, renames, redefines, or retires a domain concept, subsystem term, or algorithm name, update `GLOSSARY.md` in the same task so terminology stays synchronized with the codebase.
- `graphify-out/graph.json` and `graphify-out/manifest.json` reflect the final workspace state (`graphify update .` clean, zero drift).
- New exclusions belong in `.graphifyignore`.
- **Commit on task completion**: After verification passes, stage only the files changed for the task (leaving unrelated dirty files untouched) and create a conventional commit before concluding.

## Agent skills

### Issue tracker

GitHub Issues for `klawisha012/warframe-tools` via the `gh` CLI. Read `docs/agents/issue-tracker.md` before creating, listing, triaging, or linking issues.

### Triage labels

Default five-role vocabulary (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`). Read `docs/agents/triage-labels.md` when applying or querying triage labels.

### Domain docs

Single-context layout (`ARCHITECTURE.md` with inline ADR Index and `GLOSSARY.md` at the repo root). Read `docs/agents/domain.md` before exploring domain terms or architecture decisions.

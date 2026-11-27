---
trigger: always_on
description: Enforced graph-first orientation and automatic invalidation protocol for graphify-out/.
---

## Graphify Protocol (Enforced)

This repository maintains a live knowledge graph in `graphify-out/` (`graph.json`, `GRAPH_REPORT.md`, `manifest.json`), enforced mechanically by `.agents/hooks.json` (`graphify_guard.py`) and Git hooks.

### 1. Graph-first orientation (Read Guarantee)
Before reading raw source/doc files or running text searches (`rg`, `grep`, `Select-String`, `Get-ChildItem -Recurse`), orient via the graph:
- `graphify query "<question>"` — BFS/DFS scoped subgraph for architecture or codebase questions.
- `graphify explain "<symbol>"` — focused node neighborhood and relationships.
- `graphify path "<A>" "<B>"` — shortest dependency path between two symbols/concepts.
- `graphify affected "<symbol>"` — reverse impact analysis before editing shared symbols.
- `graphify section "<heading>"` — extract a Markdown section directly without opening the full `.md` file.
- `graphify god-nodes` or read `graphify-out/GRAPH_REPORT.md` — broad architectural overview only when targeted queries are insufficient.

Include this graph-first requirement in every subagent prompt that explores the repository.

`PreToolUse` blocks raw workspace file reads and shell searches until at least one graph query or `graphify-out/GRAPH_REPORT.md` read succeeds in the current session, and automatically refreshes stale graph data before any graph query executes.

### 2. Automatic & verified invalidation (Freshness Guarantee)
- `PostToolUse` invalidates and rebuilds `graphify-out/` immediately after `write_file`, `edit_file`, or mutating shell commands (`graphify update .`, deterministic, 0 LLM cost).
- `Stop` verifies zero manifest drift before ending a turn; if deletions trigger Graphify's shrink guard, resolve explicitly with `graphify update . --force`.
- Outside agent turns, freshness is maintained by Git hooks (`post-commit`, `post-checkout`, `post-merge`, `post-rewrite`, plus `graph.json` merge driver) and the local watcher (`.\scripts\graphify-watch.ps1 start` / `graphify watch .`).
- Dirty `graphify-out/` files after hooks or incremental updates are expected and valid to query.

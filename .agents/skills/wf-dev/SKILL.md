---
name: wf-dev
description: Diagnose, audit, benchmark, and live-tune `warframe-tas` autopilot navigation, `MacroCorridor` / `TerrainSkyRouter` routes, 3D obstacles, `Camera Arbiter`, and saved `Run Replays` via `wf-dev`. Use when debugging live runs, analyzing stuck hotspots in replays, auditing wall-clipping routes, checking missing markers, or running timed mission benchmarks.
---

Inspect and tune `warframe-tas` through `target/release/wf-dev.exe` (connects to `127.0.0.1:17845`, override via `--port` or `WF_TAS_PORT`; run `wf-dev --help` for subcommands and flags).

## Operating Loop (JSON-first)

Follow this order on every debugging or tuning iteration to keep the loop **tight** and protect the vision **budget**:

1. **Verify connection and baseline:** Run `wf-dev ping` and `wf-dev state --json`. Confirm `attached=true`, check `counts` (`nav_tris`, `coll_shapes`, `exits`, `objectives`), `route` (`mode`, `generation`, `rebuild_reason`, `wall_clips`), and `tas` (`cam_vel`, `cam_accel`, `arc_ok`, `bj_reject`, `aim_reject`).
2. **Diagnose from structured data first:**
   - **Wall-clipping or unstable route:** Run `wf-dev route --audit` to verify `mode`, `generation`, `rebuild_reason`, `wall_clips` (target: `0`), 3D `Traversal Portal` coordinates, and `Clearance Field` margins.
   - **3D world & dynamic obstacles:** Run `wf-dev world` to inspect live `Dynamic Obstacle` classifications (`PopUpBarrier`, `TallPillar`, `DoorLeaf`, `MovingPlatform`), `Interactive Barrier`s, per-Tile `Clearance Field` cache status (`warm`/`cold`), and `Camera Arbiter` state.
   - **Missing marker or objective:** Run `wf-dev objects --category objectives --json` to check `on_navmesh`, `reachable`, `path_cost`, and `dy`.
   - **Parkour, speed, or camera regression:** Run `wf-dev trace summary` (`bj_reject`/`aim_reject`/`actions` histograms, `cam_vel`/`cam_accel` p50/p95/max, `route_rebuilds`, `wall_clips_seen`, `door_wait_s`) alongside `wf-dev trace report` and `wf-dev trace events`.
   - **Single obstacle hypothesis:** Run `wf-dev raycast <x0> <y0> <z0> <x1> <y1> <z1> --layer collision`.
3. **Spend vision budget on isolated spatial anomalies:** Open an image with `read_file` once JSON isolates an unexplained spatial anomaly:
   - Run `wf-dev map --radius 35 --size 512` (renders navmesh, PhysX walls, elevation-colored route, `Traversal Portal`s, live `Dynamic Obstacle`s, `Interactive Barrier`s, taboo zones, and breadcrumbs; add `--clearance` for the `Clearance Field` heatmap).
   - For a recorded incident (`stuck`, `wall_hit`, `backtrack_start`, `route_lost`), run `wf-dev trace strip --event <id>` for a 2×2 JPEG contact sheet (`-1.5s / -0.5s / 0s / +0.5s`).
   - For HUD/minimap verification, run `wf-dev screenshot --crop minimap` (or `--crop full --max-w 960`).
4. **Live-tune and compare:** Adjust live parameters with `wf-dev tune set <key=val>...`, run `wf-dev run --duration 15s` or `wf-dev bench <mission>`, and check `wf-dev compare [mission]` against the saved baseline in `runs.jsonl`.
5. **Persist and verify:** Bake winning defaults into workspace crates (`crates/wf_proto`, `crates/wf_spatial`, `crates/wf_autopilot`), run `cargo test --workspace` (0 warnings), and run `wf-dev reload --build` (rebuilds release, restarts minimized, and waits until `attached=true`).

## Offline Replay Analysis

Analyze saved `Run Replays` headless via `wf-dev` (or interactively in `wf-replay`):

1. **Rank time-sinks:** Run `wf-dev replay batch` or `wf-dev replay summary --last 10` for chronic slow tiles and root-cause totals across runs, or `wf-dev replay analyze [last|<id>]` for ranked stuck/oscillation hotspots (`--json` for structured output).
2. **Inspect frames:** Run `wf-dev replay slice [last|<id>]` or `wf-dev replay inspect [last|<id>] --hotspot 1 --window 4s` (or `--t <sec>`) to read tick-level `DecisionFrame` fields (`speed`, `close_block`, `stuck`, `keys`, `action`, `bj_reject`, `camera_owner`).
3. **Render hotspot map:** Run `wf-dev replay map [last|<id>] --hotspot 1 --radius 18` to generate a headless 2D PNG (PhysX walls, Dynamic Obstacles, active route, speed-colored trail) and open it with `read_file`.

## Launching Missions & UI Input

- Run `wf-dev mission launch <name> --wait 60` or `wf-dev bench <name> --runs 2 --duration 300` (`wf-dev mission list` shows recipes in `missions.json`; `abort` auto-revives with `[X]` 2.4 s if downed).
- Record a new mission recipe with `wf-dev input key/click` + `wf-dev screenshot --crop full --max-w 800`, then persist via `wf-dev mission save <name> <steps...>`.

## Safety & Completion

- Run `wf-dev run --duration <sec>` for timed live tests with automatic shutdown on timer expiry or focus loss; run `wf-dev cancel` for immediate stop.
- An iteration is complete when `cargo test --workspace` passes with 0 warnings, `wf-dev route --audit` reports `wall_clips=0`, and `wf-dev trace summary` / `wf-dev compare` confirm target metrics (`duration_s`, `avg_speed`, `wall_hits`, `route_rebuilds <= 25`, `cam_accel_max <= 75 rad/s²`).

---
name: wf-dev
description: Diagnose, audit, benchmark, and live-tune `warframe-tas` pure-3D autopilot navigation (`HUD Waypoint Pipeline`, `Local 3D PhysX Router`, `TerrainSkyRouter`), 3D obstacles, `Camera Arbiter`, and saved `WFR1`/`WFS3` `Run Replays` via `wf-dev`. Use when debugging live runs, analyzing stuck hotspots in replays, auditing 3D wall-clipping routes, checking missing markers, or running timed mission benchmarks.
---

Inspect and tune headless `warframe-tas` through `target/release/wf-dev.exe` (connects to `127.0.0.1:17845`; override via `--port` or `WF_TAS_PORT`; run `wf-dev --help` for the live subcommand list).

## Operating Loop (JSON-first)

Follow this order on every debugging or tuning iteration to keep the loop **tight** and protect the vision **budget**:

1. **Verify connection and baseline:** Run `wf-dev ping` and `wf-dev state --json`. Confirm `attached=true`, check `counts` (`coll_shapes`, `view_shapes`, `exits`, `objectives`), `route` (`mode`, `generation`, `rebuild_reason`, `wall_clips`), `hud_waypoint`, and `walk` (`cam_vel`, `cam_accel`, `arc_ok`, `bj_reject`, `aim_reject`, `tile_id` 3D sector `sec_X_Z`).
2. **Diagnose from structured 3D data first:**
   - **Wall-clipping or unstable route:** Run `wf-dev route --audit` to verify `mode`, `generation`, `rebuild_reason`, 3D PhysX `wall_clips` (target: `0`), and `min_clearance_m` / `avg_clearance_m` against `Static World Collision` and `DynamicObstacle`s.
   - **3D world & dynamic obstacles:** Run `wf-dev world` to inspect live `DynamicObstacle` classifications (`PopUpBarrier`, `TallPillar`, `DoorLeaf`, `MovingPlatform`), `InteractiveBarrier`s, in-session `respawn_pits`, ballistic profile, and `Camera Arbiter` state.
   - **Missing marker or objective:** Run `wf-dev objects --category objectives --json` to inspect world coordinates, categories, distance, and `dy`.
   - **Parkour, speed, or camera regression:** Run `wf-dev trace summary` (`bj_reject`/`aim_reject`/`actions` histograms, `cam_vel`/`cam_accel` p50/p95/max, `route_rebuilds`, `wall_clips_seen`, `door_wait_s`) alongside `wf-dev trace report` and `wf-dev trace events`.
   - **Single obstacle hypothesis:** Run `wf-dev raycast <x0> <y0> <z0> <x1> <y1> <z1> --layer collision`.
3. **Spend vision budget on isolated visual anomalies:** Open an image with `read_file` once JSON isolates an unexplained visual issue:
   - For a recorded incident (`stuck`, `wall_hit`, `backtrack_start`, `route_lost`), run `wf-dev trace strip --event <id>` for a 2×2 JPEG contact sheet (`-1.5s / -0.5s / 0s / +0.5s`).
   - For HUD/minimap verification, run `wf-dev screenshot --crop minimap` (or `--crop full --max-w 960`).
4. **Live-tune and compare:** Adjust live parameters with `wf-dev tune set <key=val>...`, run `wf-dev run --duration 15s` or `wf-dev bench <mission>`, and check `wf-dev compare [mission]` against the saved baseline in `runs.jsonl`.
5. **Persist and verify:** Bake winning defaults into workspace crates (`crates/wf_proto`, `crates/wf_spatial`, `crates/wf_autopilot`), run `cargo test --workspace` (0 warnings), and run `wf-dev reload --build` (rebuilds release, restarts daemon, and waits until `attached=true`).

## Offline 3D Replay Analysis (`WFR1` / `WFS3`)

Analyze saved pure-3D `Run Replays` headless via `wf-dev` (or inspect interactively in the 3D `wf-replay` viewer via `wf-dev replay open [last|<id>]`):

1. **Rank time-sinks:** Run `wf-dev replay batch` for chronic slow 3D sectors (`sec_X_Z`) and root-cause totals across runs, `wf-dev replay report [last|<id>]` for run totals, or `wf-dev replay hotspots [last|<id>]` (`--json` for structured output).
2. **Inspect frames:** Run `wf-dev replay slice [last|<id>] --hotspot 1 --window 4s` (or `--t <sec>`) to read tick-level `DecisionFrame` fields (`speed`, `close_block`, `stuck`, `keys`, `action`, `bj_reject`, `camera_owner`, `tile_id`).
3. **Inspect 3D geometry & clipping:** Open the run in `wf-replay` (`wf-dev replay open [last|<id>]`) for interactive 3D viewport inspection, `Clipping (<0.45m / <0.75m)` overlay, and 3D click-to-inspect colliders.

## Launching Missions & UI Input

- Run `wf-dev mission launch <name> --wait 60` or `wf-dev bench <name> --runs 2 --duration 300` (`wf-dev mission list` shows recipes in `missions.json`; `abort` auto-revives with `[X]` 2.4 s if downed).
- Record a new mission recipe with `wf-dev input key/click` + `wf-dev screenshot --crop full --max-w 800`, then persist via `wf-dev mission save <name> <steps...>`.

## Safety & Completion

- Run `wf-dev run --duration <sec>` for timed live tests with automatic shutdown on timer expiry or focus loss; run `wf-dev cancel` for immediate stop.
- An iteration is complete when `cargo test --workspace` passes with 0 warnings, `wf-dev route --audit` reports `wall_clips=0`, and `wf-dev trace summary` / `wf-dev compare` confirm target metrics (`duration_s`, `avg_speed`, `wall_hits`, `route_rebuilds <= 25`, `cam_accel_max <= 75 rad/s²`).

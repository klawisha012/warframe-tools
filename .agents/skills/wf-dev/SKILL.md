---
name: wf-dev
description: Diagnose, audit, benchmark, and live-tune `wf-bot` pure-3D navigation (`HUD Waypoint Pipeline`, `Indoor NavMesh`, `TerrainSkyRouter`), 3D obstacles, `Camera Arbiter`, and saved `WFR1`/`WFS3` `Run Replays` via `wf-dev`. Use when debugging live runs, running headless `WFS3` geometry audits or offline raycasts, classifying 3D stall root causes in replays, opening the 3D replay viewer, auditing wall-clipping routes, checking missing markers, or running timed mission benchmarks.
---

Inspect and tune `wf-bot` through `target/release/wf-dev.exe` (default `127.0.0.1:17845`; override via `--port` or `WF_DEV_PORT` / `WF_DEBUG_PORT`; run `wf-dev --help` for the live flag list).

## Operating Loop (JSON-first)

Follow this order on every debugging or tuning iteration to keep the loop **tight** and protect the vision **budget**:

1. **Verify connection and baseline:** Run `wf-dev ping` and `wf-dev state --json`. Confirm `attached=true`, inspect `counts`, `route` (`mode`, `generation`, `rebuild_reason`, `wall_clips`), `hud_waypoint`, 3D planner telemetry (`topology`, `mpc_ms`, `eval_branches`, `min_clearance`, `flick_state`, `active_replay_id`), and `walk` (`stop_dist`, `stop_dy`, `cam_vel`, `cam_accel`, `arc_ok`, `bj_reject`, `sector_id`).
2. **Diagnose from structured 3D data first:**
   - **Wall-clipping or unstable route:** Run `wf-dev route --audit` for live 3D PhysX `wall_clips` (target: `0`) and `min_clearance_m` / `avg_clearance_m`.
   - **3D world & dynamic obstacles:** Run `wf-dev world` for live `DynamicObstacle`s, `InteractiveBarrier`s, in-session `respawn_pits`, ballistic profile, and `Camera Arbiter` yaw/pitch velocity.
   - **Missing marker or objective:** Run `wf-dev objects --category objectives --json` for 3D `pos`, `distance`, and `dy`.
   - **Parkour, speed, or camera regression:** Run `wf-dev trace summary` (`bj_rejects`, `rebuild_reasons`, `slow_breakdown`, `wall_clips_seen`, `door_wait_s`, `cam_vel`/`cam_accel` p50/p95/max), `wf-dev trace report`, and targeted `wf-dev trace samples --event <id> --window 4s` (use `wf-dev trace start --keep` to append across stages).
   - **Single obstacle hypothesis:** Run `wf-dev raycast <x0> <y0> <z0> <x1> <y1> <z1> --layer collision|view`.
3. **Spend vision budget on isolated visual anomalies:** Run `wf-dev screenshot --crop minimap` (or `--crop full --max-w 960`) and open the image with `read_file` once structured telemetry isolates an unexplained visual issue.
4. **Live-tune and compare:** Adjust parameters with `wf-dev tune set <key=val>...`, run `wf-dev run --duration 15s` or `wf-dev bench <mission>`, and check `wf-dev compare [mission]` (or `--best`) against `runs.jsonl`.
5. **Persist and verify:** Bake winning defaults into workspace crates, run `cargo test --workspace` (0 warnings), and run `wf-dev reload --build`.

## Offline 3D Replay Analysis (`WFR1` / `WFS3`)

Analyze saved pure-3D `Run Replays` headlessly via `wf-dev` before opening the built-in 3D viewer (`wf-dev view`):

1. **Rank time-sinks & root causes:** Run `wf-dev replay batch` (`WFR1`-only by default; add `--geometry` to aggregate `WFS3` `wall_clips`) for chronic slow `3D Spatial Sector`s (`worst_sectors`) and 10-class root-cause totals (`attach_gap`, `wall_clip`, `door_or_barrier`, `hud_waypoint_lost`, `vertical_stall`, `low_clearance_reject`, `replan_thrash`, `camera_instability`, `combat_aim_stall`, `unknown_stall`).
2. **Inspect single runs with automatic `WFS3` geometry:** Run `wf-dev replay report <last|id>` or `wf-dev replay hotspots <last|id>` (loads `WFS3` automatically for `wall_clip` classification and clearance stats; pass `--no-geometry` for instant `WFR1`-only output) and `wf-dev replay diff <A> <B>` for full 3D deltas.
3. **Audit 3D geometry & raycast offline:** Run `wf-dev replay audit <last|id>` for route `wall_clips`, route/trail `Wall Clearance` (`Clip <0.45m` / `Tight <0.75m` / `Clear`), path deviation, and per-hotspot nearest collider/ceiling; run `wf-dev replay raycast <last|id> <x0> <y0> <z0> <x1> <y1> <z1> [--layer collision|view] [--world N]` to test single rays against saved `WFS3` geometry.
4. **Inspect events & tick-level frames:** Run `wf-dev replay events <last|id> [--kind K]` for timeline transitions merged with `incidents.jsonl`, and `wf-dev replay slice <last|id> --hotspot 1 [--probes] [--candidates]` for tick-level `DecisionFrame` fields (`vy`, `stop_dist`, `bj_clear`, `arc_ok`, `maneuver_phase`, `active_barrier`, `dyn_obs_near`, `camera_reason`, `keys`, `hud_waypoint`).
5. **Visual 3D inspection:** Open the built-in 3D viewer via `wf-dev view [last|id]` (or `wf-dev replay open [last|id]`) when interactive 3D viewport inspection or click-to-inspect colliders are needed.

## Launching Missions & Safety

- Rebuild and restart live `wf-bot` exclusively with `wf-dev reload --build` so it respawns on the user's interactive `WinSta0\Default` desktop; if `127.0.0.1:17845` is unreachable, ask the user to start `target/release/wf-bot.exe` from their desktop rather than launching it from an isolated agent shell.
- Launch or benchmark missions with `wf-dev mission launch <name> --wait 60` or `wf-dev bench <name> --runs 2 --duration 300`; stop immediately with `wf-dev cancel`.
- An iteration is complete when `cargo test --workspace` passes with 0 warnings, `wf-dev route --audit` / `wf-dev replay audit` report `wall_clips=0`, and `wf-dev trace summary` / `wf-dev compare` confirm target metrics (`duration_s`, `avg_speed`, `wall_hits`, `route_rebuilds <= 25`, `cam_accel_max <= 75 rad/s²`).

---
name: wf-dev
description: Diagnose, audit, benchmark, visually inspect, and live-tune Warframe overlay navigation, Static/Dynamic routes, 3D obstacles, Camera Arbiter, and mission scenarios via `wf-dev` and `wf-sim`. Use when debugging live runs, auditing wall-clipping routes, checking missing markers, inspecting Dynamic Obstacles or Clearance Field, or running timed Ukko benchmarks.
---

Inspect and tune `warframe-overlay` through `wf_tools/rust_overlay/target/release/wf-dev.exe` (connects to `127.0.0.1:47291`, override via `--port` or `WF_DEV_PORT`; run `wf-dev --help` for full flags) and offline replay via `wf-sim.exe`.

## Operating Loop (JSON-first)

Follow this order on every debugging or tuning iteration to keep the loop **tight** and protect the vision **budget**:

1. **Verify connection and baseline:** Run `wf-dev ping` and `wf-dev state --json`. Confirm `attached=true`, check `counts` (`nav_tris`, `coll_shapes`, `exits`, `objectives`), `route` (`mode`, `generation`, `rebuild_reason`, `wall_clips`), and `walk` (`cam_vel`, `cam_accel`, `arc_ok`, `bj_reject`, `aim_reject`).
2. **Diagnose from structured data first:**
   - **Wall-clipping or unstable route:** Run `wf-dev route --audit` to verify `mode` (`static`/`dynamic`), `generation`, `rebuild_reason`, `wall_clips` (target: `0`), 3D `Traversal Portal` coordinates, and `Clearance Field` min/avg margins.
   - **3D world & dynamic obstacles:** Run `wf-dev world` to inspect live `Dynamic Obstacle` classifications (`PopUpBarrier`, `TallPillar`, `DoorLeaf`, `MovingPlatform`), `Interactive Barrier`s, per-Tile `Clearance Field` cache status (`warm`/`cold`), `BallisticProfile` EMA (`bj_vh`, `bj_vv`), and `CameraArbiter` state.
   - **Missing marker or objective:** Run `wf-dev objects --category objectives --json` to check `on_navmesh`, `reachable`, `path_cost`, and `dy`.
   - **Parkour, speed, or camera regression:** Run `wf-dev trace summary` (built-in `bj_reject`/`aim_reject`/`actions` histograms, `cam_vel`/`cam_accel` p50/p95/max, `route_rebuilds`, `wall_clips_seen`, `door_wait_s`) alongside `wf-dev trace report` and `wf-dev trace events`.
   - **Single obstacle hypothesis:** Run `wf-dev raycast <x0> <y0> <z0> <x1> <y1> <z1> --layer collision`.
3. **Spend vision budget only on concrete anomalies:** Open an image with `read_file` only after JSON isolates an unexplained spatial anomaly:
   - Prefer `wf-dev map --radius 35 --size 512` (renders navmesh, PhysX walls, elevation-colored route, `Traversal Portal`s, live `Dynamic Obstacle`s, `Interactive Barrier`s, avoid zones, and breadcrumbs; add `--clearance` to overlay the `Clearance Field` heatmap).
   - For a recorded incident (`stuck`, `wall_hit`, `backtrack_start`, `route_lost`), call `wf-dev trace strip --event <id>` for a single 2×2 JPEG contact sheet (`-1.5s / -0.5s / 0s / +0.5s`).
   - For HUD/minimap verification, call `wf-dev screenshot --crop minimap` (or `--crop full --max-w 960`).
4. **Live-tune and compare:** Adjust live parameters with `wf-dev tune set <key=val>...` (`cam_omega`, `cam_max_vel`, `cam_max_accel`, `cam_px_per_rad`, `static_off_corridor_m`, `dyn_target_drift_m`, `dyn_replan_ms`, `arc_max_dist_m`, `air_redirect_delay_ms`, `door_wait_gap_m`, `bj_min`, `roll_min`, `ceil_min_clear`, `avoid_radius`), run `wf-dev run --duration 15s` or `wf-dev bench <mission>`, and check `wf-dev compare [mission]` against the saved baseline in `runs.jsonl`.
5. **Persist and verify:** Bake winning defaults into Rust source (`dev_proto.rs` / `walk_core.rs` / `router.rs` / `nav.rs`), run `cargo test --bins` (0 warnings), `wf-sim audit-route`, and `wf-dev reload --build` (rebuilds release, restarts minimized, and waits until `attached=true`).

## Launching Missions & UI Input

- Use `wf-dev mission launch <name> --wait 60` or `wf-dev bench <name> --runs 2 --duration 95` (`wf-dev mission list` shows recipes in `missions.json`; `abort` auto-revives with `[X]` 2.4 s if downed).
- To record a new mission recipe once, combine `wf-dev input key/click` with `wf-dev screenshot --crop full --max-w 800`, then persist with `wf-dev mission save <name> <steps...>`.

## Safety & Completion

- Prefer `wf-dev run --duration <sec>` over raw `wf-dev ctrl --walk on`: `run` guarantees automatic walk shutdown on timer expiry or focus loss. Use `wf-dev cancel` for immediate stop.
- An iteration is complete when `cargo test --bins` is green (0 warnings), `wf-dev route --audit` reports `wall_clips=0`, and `wf-dev trace summary` / `wf-dev compare` confirm improved metrics (`duration_s`, `avg_speed`, `wall_hits`, `route_rebuilds`, `cam_accel_max <= 75 rad/s²`).

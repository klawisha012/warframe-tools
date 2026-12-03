# Root-Cause Analysis: `route_refreshes`, `Escape Trigger`, `wall_hits` & `wall_clips` in Indoor 3D Navigation (`ukko` Replays)

**Issue:** `#108`  
**Analyzed Replays (`C:\Users\zwarder\AppData\Local\warframe-tools\runs.jsonl`):**
- `tas_1796249648069` (`rev=ff1d73ae`, pre-ADR-0021 granular reasons, `mission_complete`, `76.6 s`, `gameplay_s=77.2 s`)
- `tas_1796256125029` (`rev=f2d90681`, `mission_complete`, `89.1 s`, `gameplay_s=89.6 s`)
- `tas_1796256273449` (`rev=f2d90681`, `mission_complete`, `96.6 s`, `gameplay_s=96.8 s`)
- `tas_1796257178414` (`rev=a671ce2b`, `focus_lost`, `179.9 s`, 51 attach gaps)
- `tas_1796259327854` (`rev=609cf0ef`, `focus_lost`, `27.4 s`, pursuit-only partial run)

---

## Executive Summary

| Metric | Observed (`runs.jsonl` / `WFR1` / `WFS3`) | Dominant Root Cause (Quantified) | Universal Indoor vs Ukko-Specific |
| :--- | :--- | :--- | :--- |
| **`route_refreshes`** | **63–109** per full run (12 in 27 s run); **270** total across 4 post-ADR-0021 runs | `target_shifted` **124/270 (45.9%)** (HUD doorway ping-pong + `PortalPassthrough` 24 m activation step) + `off_path` **86/270 (31.9%)** (high-speed `>12 m/s` 3D arc deviation & attach gaps) | **Universal Indoor** (both `HudWaypointStabilizer`/`PortalPassthrough` and 3D `dist_to_polyline` affect every indoor tileset) |
| **`Escape Trigger` (`backtracks`)** | **2–17** per run (**39** total across 5 runs) | **74.4% (29/39)** low-clearance (`<0.45 m`) jamb/overhang pins; **41.0% (16/39)** chained repeats (`<3.0 s`); **35.9% (14/39)** near dynamic obstacles (`PopUpBarrier`/`TallPillar`/`DoorLeaf`); **25.6% (10/39)** vertical `|wp_dy| > 3 m` | **Mostly Universal Indoor**; Ukko Orokin Void adds dense `PopUpBarrier`/`TallPillar` tiles and low-arch doorway overhangs |
| **`wall_hits`** | **7–22** per full run (**44** total across 5 runs) | Grounded `Sprint`/`GroundRoll` (**72.7%** grounded) into doorway jambs & dynamic obstacles (**50.0%** `dyn_obs_near > 0`); **34.1%** precede an `Escape Trigger` within 2 s; **0.0%** have `cam_accel > 50 rad/s²` | **Mostly Universal Indoor** (`Sprint`/`GroundRoll` into jambs & `PopUpBarrier`s); Ukko Orokin laser/pop-up barriers amplify `dyn_obs_near` |
| **`wall_clips` (`runs.jsonl` `wall_clips_seen`)** | **90–128** per full run (32 in 27 s run; **483** total) | **93.0% (449/483)** are `close_block && !arc_ok` (`plan.min_clearance <= 0.05`) on **airborne (83.0%) high-speed `>=10 m/s` (76.0%)** frames — a **telemetry artifact** from reporting depth-1..3 MPC rollout `min_clearance = 0.0` as current-frame `close_block`/`!arc_ok` | **100% Universal** (pipeline telemetry bug in `mpc.rs` + `engine.rs` + `dev_api.rs`) |
| **`WFS3` route `wall_clips` (`wf-dev replay audit`)** | **0–16** per run (**45** total across 5 runs) | `geometry_audit.rs` raycasts `PopUpBarrier`s (which `plan_local_3d` intentionally vaults) and all segments including `jump == true` + `seg_idx == 0` (**24.4%** `11/45`) | **Universal** (auditor/planner contract mismatch + start-segment snapping) |

---

## Baseline Per-Replay Comparison

| Replay ID | Rev | Stop Reason | Dur (s) | Dist (m) | Avg Speed | `route_refreshes` (`rebuilds`) | `backtracks` (`Escapes`) | `wall_hits` | `wall_clips` (`runs.jsonl`) | `WFS3` route `wall_clips` | Attach Gaps (`>500 ms`) |
| :--- | :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `tas_1796249648069` | `ff1d73ae` | `mission_complete` | 76.6 | 1109 | 14.5 m/s | 88 (87) | 17 (18*) | 7 | 114 | 15 | 4 |
| `tas_1796256125029` | `f2d90681` | `mission_complete` | 89.1 | 1167 | 13.1 m/s | 63 (62) | 2 | 7 | 90 | 6 | 6 |
| `tas_1796256273449` | `f2d90681` | `mission_complete` | 96.6 | 1138 | 11.8 m/s | 89 (88) | 12 | 21 (22*) | 117 | 8 | 3 |
| `tas_1796257178414` | `a671ce2b` | `focus_lost` | 179.9 | 1869 | 10.4 m/s | 109 (109) | 5 | 7 | 128 | 16 | 51 |
| `tas_1796259327854` | `609cf0ef` | `focus_lost` | 27.4 | 245 | 9.0 m/s | 12 (11) | 2 | 1 | 32 | 0 | 0 |

*\*Minor ±1 difference between live `runs.jsonl` and offline `WFR1` replay report comes from frame boundary truncation at run stop.*

---

## 1. Breakdown of `CorridorRebuildReason` (`route_refreshes`: 63–109/run)

`TasPlanner::plan_step_dt_inner` (`crates/wf_autopilot/src/lib.rs:561-602`) rebuilds the indoor `NavigationCorridor` on six ADR-0021 reasons (`Initial`, `TargetShifted`, `OffPath`, `NearPartialEnd`, `DynBlocked`, `PostEscape`). `apps/warframe-tas/src/tas/engine.rs:2703-2733` also logs `phase_switch` when mission phase changes.

### 1.1 Exact Counts Across Post-ADR-0021 Replays (4 runs, `N = 270` rebuilds)

| `CorridorRebuildReason` | `...6125029` | `...6273449` | `...7178414` | `...9327854` | **Total** | **Share** | Phase Breakdown (Pursuit / Capture `[X]` / Extraction) |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| **`target_shifted`** | 36 | 48 | 38 | 2 | **124** | **45.9%** | 47 / 0 / 77 |
| **`off_path`** | 18 | 16 | 49 | 3 | **86** | **31.9%** | 30 / 6 / 50 |
| **`post_escape`** | 2 | 12 | 5 | 2 | **21** | **7.8%** | 6 / 1 / 14 |
| **`near_partial_end`** | 2 | 1 | 10 | 4 | **17** | **6.3%** | 7 / 0 / 10 |
| **`dyn_blocked`** | 2 | 9 | 5 | 0 | **16** | **5.9%** | 0 / 0 / 16 |
| **`phase_switch`** | 2 | 2 | 2 | 0 | **6** | **2.2%** | 0 / 3 / 3 |
| **Total** | **62** | **88** | **109** | **11** | **270** | **100%** | — |

*(In pre-ADR-0021 `tas_1796249648069`, the 87 rebuilds were logged under legacy labels: `hud_local_3d=76`, `hud_local_3d_partial=9`, `phase_switch=2`.)*

### 1.2 Root Causes of `target_shifted` (45.9% of all rebuilds)

Inspecting `hud_waypoint.pos` around every `target_shifted` frame reveals **two compounding defects** that turn ~12–15 real doorways per mission into **36–48 `target_shifted` rebuilds** (median inter-rebuild interval `0.71–0.74 s`, with `20/36` and `33/48` firing `< 1.0 s` apart):

1. **HUD Waypoint Doorway Ping-Pong (`confirm_ticks = 3` too short):**
   - At `crates/wf_autopilot/src/hud_waypoint.rs:36, 140-158`, `HudWaypointStabilizer` accepts both forward doorway transitions (`> 12 m`) and backward flips (`dot < -0.35`) after only **`confirm_ticks = 3`** (~150 ms at 20 Hz).
   - In live Warframe runs, crossing a tile portal causes the native HUD marker (`CaptureTargetObjectiveMarker+0x6A8` / extraction marker) to advance to the next tile (`45–70 m` away), briefly **flip back** to the doorway being crossed (`5.5–7.3 m`), and then flip forward again within `~1.0 s`:
     - `tas_1796256125029`: `t=6.45s` (`45.6 m`) → `t=7.36s` (`5.5 m`) → `t=7.54s` (`46.2 m`) — **3 rebuilds in 1.09 s for 1 doorway**.
     - `tas_1796256273449`: `t=15.61s` (`69.8 m`) → `t=16.01s` (`6.8 m`) → `t=16.79s` (`68.8 m`) — **3 rebuilds in 1.18 s for 1 doorway**.
     - `tas_1796257178414`: `t=33.40s` (`58.6 m`) → `t=34.28s` (`7.3 m`) → `t=35.41s` (`61.2 m`) — **3 rebuilds in 2.01 s for 1 doorway**.
   - Across the 3 full post-ADR-0021 runs, **68/122** `target_shifted` events occurred within 5 frames of a `>= 4.5 m` raw HUD jump (often `44–107 m`), with roughly half being ping-pong double/triple triggers.

2. **`PortalPassthrough` 24 m Activation Step (Zero Raw HUD Movement):**
   - At `crates/wf_autopilot/src/hud_waypoint.rs:289-291`, `PortalPassthrough::project()` returns raw `wp` while `dist_xz > 24.0 || |dy| > 5.0`, and then **suddenly shifts `local_target` forward by `+2.5..6.0 m`** the instant the player crosses `dist_xz <= 24.0 m` (and again if `dwell_s >= 1.5 s` at line 282).
   - Meanwhile `TasPlanner` (`crates/wf_autopilot/src/lib.rs:562-565`) checks `d3(prev, local_target) > (d3(pos, local_target) * 0.25).clamp(4.5, 18.0)`. At `24 m` (`tol = 6.0 m`) or `9 m` (`tol = 4.5 m`), that projection step trips `target_shifted` even though `d(raw_wp, prev_raw_wp) == 0.0 m`:
     - Concrete proof in `tas_1796257178414`: `t=27.96s` (`dist_to_wp=24.0 m`, `Δwp=0.0 m`), `t=31.28s` (`dist_to_wp=24.0 m`, `Δwp=0.0 m`), `t=37.84s` (`dist_to_wp=23.5 m`, `Δwp=0.0 m`).
     - Concrete proof in `tas_1796256125029`: `t=0.88s` (`8.9 m`, `Δwp=0.0 m`), `t=6.15s` (`9.3 m`, `Δwp=0.0 m`), `t=12.66s` (`9.3 m`, `Δwp=0.0 m`).
   - **28 / 122 (23.0%)** of `target_shifted` rebuilds occurred on the **exact same raw HUD waypoint (`< 1 m` from previous rebuild's waypoint)** with `dist_xz <= 26 m` — 100% self-inflicted by `PortalPassthrough`.

### 1.3 Root Causes of `off_path` (31.9% of all rebuilds)

At `crates/wf_autopilot/src/lib.rs:566-570`:
```rust
let off_path_tol = if state.grounded { 5.5 } else { 8.0 };
let off_path = dist_to_polyline(state.pos, &p.pts) > off_path_tol;
```
Breakdown of the **86 `off_path`** rebuilds across the 4 post-ADR-0021 runs:
- **High-speed parkour overshoot (`speed > 12 m/s`)**: **64 / 86 (74.4%)** — `dist_to_polyline` (`lib.rs:142-159`) measures **3D Euclidean distance** to a floor-snapped polyline. During normal `BulletJump` + `AirRoll` / `AimGlide` flight, the Warframe arcs `4–6 m` vertically above the floor polyline while cutting wide room corners by `4–6 m` horizontally, easily exceeding `8.0 m` airborne (or `5.5 m` upon landing on an adjacent walkway/ledge).
- **Airborne at trigger**: **34 / 86 (39.5%)**; Grounded at trigger: **25 / 86 (29.1%)**.
- **Attach gaps (`dt > 0.5 s`)**: **27 / 86 (31.4%)** — heavily concentrated in `tas_1796257178414` (51 attach gaps, `49` `off_path` rebuilds), where 0.5–2.4 s telemetry stalls let the player travel `10–30 m` blind before the next tick.

### 1.4 Secondary Rebuild Reasons (22.2% combined)

- **`post_escape` (21 / 270, 7.8%)**: Mandatory 1:1 follow-up to every `Escape Trigger` (`crates/wf_autopilot/src/lib.rs:780, 817, 885`). Reducing escape triggers eliminates these 1:1.
- **`near_partial_end` (17 / 270, 6.3%)**: Fires when `plan_local_3d` returns `partial = true` (goal outside `max_r = cfg.max_radius_m.clamp(10.0, 80.0)` at `crates/wf_spatial/src/local_3d.rs:362`, note `Local3DConfig::default().max_radius_m = 88.0` is silently clamped to `80.0`, or A* hits `max_expansions = 4200` / closed door) and player reaches `< 10 m` from the partial endpoint (`lib.rs:571-579`).
- **`dyn_blocked` (16 / 270, 5.9%)**: 100% during `Эвакуация`, where `TallPillar` dynamic obstacles shift into the corridor and `dyn_sig` changes (`lib.rs:580-587`).
- **`phase_switch` (6 / 270, 2.2%)**: Unavoidable 2 per full Capture mission.

---

## 2. Breakdown of `Escape Trigger` (`backtracks`: 2–17/run)

`TasPlanner` (`crates/wf_autopilot/src/lib.rs:508-535, 769-840`) tracks `stuck_s` whenever the agent fails to move `>= 1.8 m` horizontally (or land on a new floor `|dy| >= 1.8 m`), and fires `EscapeSolver` at **`ESCAPE_STUCK_THRESHOLD_S = 1.0 s`** (`can_fire_escape = grounded || speed < 2.0 || stuck_s >= 1.6`). Each rising edge of an escape candidate increments `counters.backtracks` (`apps/warframe-tas/src/tas/engine.rs:2753-2765`).

### 2.1 Quantified Breakdown Across All 5 Replays (`N = 39` triggers)

| Category / Factor | Count (`N = 39`) | Share | Key Evidence from Replays & Code |
| :--- | ---: | ---: | :--- |
| **Grounded at trigger** | 37 / 39 | **94.9%** | Almost never fires mid-air (`can_fire_escape` delays airborne to `1.6 s`). |
| **Low-clearance pin (`min_clr < 0.45 m` in prior 1 s)** | 29 / 39 | **74.4%** | Doorway jambs, railings, and low ceiling overhangs where MPC rejects `BulletJump` (`capsule_hit`, `ceiling_overhang`, `wall_clip`) and falls back to stalled `Sprint`/`GroundRoll`. |
| **Chained repeat escapes (`< 3.0 s` after prior escape)** | 16 / 39 | **41.0%** | **10/18** in `ff1d73ae`, **6/12** in `tas_1796256273449` (`t=57.97..62.11s`: 5 escapes in 4.1 s at `sec_1_0` under low overhang + `TallPillar` @ `1.54 m`; `t=65.18..67.93s`: 3 escapes in 2.8 s at `sec_1_1`). |
| **Dynamic obstacle nearby (`dyn_obs_near > 0`)** | 14 / 39 | **35.9%** | `PopUpBarrier` / `TallPillar` / opening `DoorLeaf` stalling horizontal progress past `1.0 s` (e.g., `tas_1796249648069` `t=42.86..44.60s` with `dyn_near=12..13`; `tas_1796256273449` `t=32.62s` `dyn_near=11`). |
| **Vertical target mismatch (`|wp_dy| > 3.0 m`)** | 10 / 39 | **25.6%** | Elevated balcony or drop-down (`wp_dy = +3.0..+9.3 m` or `-6.9..-10.2 m`) where horizontal displacement stays `< 1.8 m` while attempting to climb/find stairs (`tas_1796257178414` `t=2.31s, 7.08s, 14.12s, 72.37s, 159.35s`; `tas_1796259327854` `t=9.91s, 22.86s`). |
| **False triggers near goal / `[X]` / extraction** | 3 / 39 | **7.7%** | `tas_1796256125029` `t=88.30s` (`wp_dist=0.0 m`, extraction pad), `tas_1796249648069` `t=74.49s` (`wp_dist=0.0 m`), `tas_1796256273449` `t=38.83s` (`Захват: захватить цель [X]`, `wp_dist=3.4 m` — outside `near_goal <= 1.35 m` at `lib.rs:508`). |
| **Boxed-in fallback (`stuck_escape_fallback`)** | 1 / 39 | **2.6%** | Only 1 occurrence (`tas_1796249648069` `t=44.40s`, `dyn_near=12`). |

**Chosen Escape Maneuvers (`N = 39`):** `RollDodge` **14 (35.9%)**, `LowBulletJump15` **13 (33.3%)**, `BackstepSlide` **10 (25.6%)**, `HighBulletJump42` **1**, `Sprint` (fallback) **1**.

### 2.2 Why Chained Escapes Happen (`41.0%` of all triggers)

1. **`ESCAPE_STUCK_THRESHOLD_S = 1.0 s` (`lib.rs:769`) is shorter than a closed-door opening cycle (`~1.2–1.5 s`) and shorter than a full climb/detour recovery.**
2. **Escape commitment is only `0.36 s` (`lib.rs:832`)**, and immediately on completion `post_escape_rebuild = true` rebuilds the corridor from a spot still adjacent to the obstacle. If `RollDodge` (`0.36 s`) only moved `1.1–1.5 m` (under the `1.8 m` `stuck_anchor` threshold at `lib.rs:518`), `stuck_s` fires again `1.0 s` later — producing the 5-in-4.1 s burst in `tas_1796256273449` (`t=57.97, 59.02, 60.06, 61.06, 62.11s`).
3. **`near_goal` exemption (`<= 1.35 m` at `lib.rs:508`) is too tight** for `Захват: захватить цель [X]` (interact radius `~3.5 m`) and extraction pads, causing pointless late-run escapes.

---

## 3. Breakdown of `wall_hits` (7–22/run) & `wall_clips` (90–128 vs 0–16/run)

There are **three distinct metrics** in the codebase that are easily conflated. Separating them exposes a major telemetry bug.

### 3.1 `runs.jsonl` `wall_clips` (`wall_clips_seen`: 90–128/run) — **93% Telemetry Artifact**

**Source:** `apps/warframe-tas/src/tas/dev_api.rs:928-933` (written to `runs.jsonl` as `"wall_clips"` via `apps/wf-dev/src/compare.rs:47, 90`):
```rust
let is_wall_clip = (s.close_block && (!s.arc_ok || s.speed < 2.0))
    || s.bj_reject.to_ascii_lowercase().contains("wall");
```
Where `apps/warframe-tas/src/tas/engine.rs:2875, 2889` sets:
- `close_block = plan.min_clearance < 0.45`
- `arc_ok = plan.min_clearance > 0.05`

**Exact Split Across All 5 Replays (`N = 483` rising edges):**
- **`close_block && !arc_ok` (`plan.min_clearance <= 0.05`) ONLY:** **449 / 483 (93.0%)**
- **Combo (`!arc_ok` + `< 2 m/s` or `bj_reject`):** **13 / 483 (2.7%)**
- **`bj_reject` contains `"wall"` ONLY (MPC candidate rejected, not a collision):** **11 / 483 (2.3%)**
- **`close_block && speed < 2.0` ONLY:** **10 / 483 (2.1%)**

**Why `close_block && !arc_ok` fires 471 times:**
- **Airborne:** **391 / 471 (83.0%)** (`grounded == false`)
- **Moving at `>= 10 m/s`:** **358 / 471 (76.0%)**; `2–10 m/s`: **97 (20.6%)**; `< 2 m/s`: **only 16 (3.4%)**!
- **Top actions:** `Sprint` (airborne!) **324 (68.8%)**, `AimGlide` **32**, `LandingCancel` **25**, `AirRoll` **22**, `BulletJump` **18**, `DoubleJump` **15**, `GlideRoll` **11**, `GroundRoll` **11**.

**Root Cause in Code:**
1. `plan_mpc` (`crates/wf_autopilot/src/mpc.rs:728, 825`) computes `best.min_clearance = node.min_clearance.min(res.min_clearance)` across the **entire depth-3 rollout** (`~1.0–1.5 s`, i.e., `15–25 m` ahead).
2. `TasPhysics::step` (`crates/wf_autopilot/src/physics.rs:975-977`) sets `min_clearance = 0.0` whenever **any** rollout step hits a wall (`if hit_wall { min_clearance = 0.0; }`).
3. Therefore, whenever an airborne Warframe flying at `15–20 m/s` has a **depth-2 or depth-3** MPC rollout step graze a wall `15 m` ahead, `plan.min_clearance` collapses to `0.0` on the current tick — tripping `close_block = true`, `arc_ok = false`, and incrementing `wall_clips_seen` (`runs.jsonl` `wall_clips`) even though the player is in open air and never touches a wall!

### 3.2 `wall_hits` (`WFR1` / `runs.jsonl`: 7–22/run, `N = 44` across 5 runs)

**Source:** `crates/wf_replay/src/replay.rs:1316-1320`:
```rust
let is_wall_hit = f.close_block && f.speed < 2.0 && !is_legit_pause_phase(&f.phase);
```

**Exact Breakdown (`N = 44` across 5 runs):**
- **Grounded vs Airborne:** Grounded **32 / 44 (72.7%)**, Airborne **12 / 44 (27.3%)**.
- **Phase:** `Эвакуация` **23 (52.3%)**, `Захват: преследование цели` **21 (47.7%)**.
- **Action at impact:** `Sprint` **23 (52.3%)**, `GroundRoll` **10 (22.7%)**, `BulletJump` **9 (20.5%)**, `WallHop` **1**, `AirRoll` **1**.
- **Dynamic obstacle nearby (`dyn_obs_near > 0`):** **22 / 44 (50.0%)** — `PopUpBarrier`s, `TallPillar`s, and `DoorLeaf` doors opening on approach.
- **Followed by `Escape Trigger` within 2 s:** **15 / 44 (34.1%)** — jamb/overhang/barrier pins where a `wall_hit` stalls the player until `stuck_s >= 1.0 s`.
- **Top `bj_reject` on hit frame:** empty `""` **24 (54.5%)**, `wall_clip` **12 (27.3%)**, `lower_score` **4 (9.1%)**, `capsule_hit` **2 (4.5%)**, `ceiling_overhang` **2 (4.5%)**.
- **Camera lag (`cam_accel > 50 rad/s²`):** **0 / 44 (0.0%)** — camera lag is **not** a primary cause of `wall_hits`.

**Primary Mechanisms Causing Real `wall_hits`:**
1. **Dynamic obstacles (`50.0%`)**: `plan_local_3d` (`crates/wf_spatial/src/local_3d.rs:287`) intentionally ignores `PopUpBarrier` and `DoorLeaf` so `TasMpc` can vault/pass through them, but when `TasMpc` selects `Sprint` or `GroundRoll` (or a `DoorLeaf` hasn't finished opening), the agent decelerates to `< 2 m/s` against the barrier with `min_clearance < 0.45 m`.
2. **Tight doorway jambs & corner-cutting (`~35–40%`)**: `AirField::descent_dir_los` lookahead steers slightly inside doorway corners or along tight `0.36–0.45 m` static clearance segments (`WFS3` `route_clr` has `21–47` `Clip <0.45m` vertices per full run, `min=0.00–0.03 m`), and `TasMpc` `r_eff` shrinks to `base_cap.radius` in tight doorways (`mpc.rs:467`), allowing `Sprint`/`GroundRoll` to graze the jamb.
3. **Horizon `min_clearance = 0.0` leakage (`~10–15%`)**: Because `close_block` uses depth-3 `plan.min_clearance`, any slow start (`speed < 2.0 m/s`, e.g., right after spawn, door pause, or landing) whose depth-2..3 rollout touches a wall is also counted as a `wall_hit` even when live `sample_clearance(state.pos)` is `> 0.45 m`.

### 3.3 `WFS3` Static Route `wall_clips` (`wf-dev replay audit`: 0–16/run, `N = 45` across 5 runs)

**Source:** `crates/wf_replay/src/geometry_audit.rs:311-342`.
- Total across 5 runs: **45** (`15, 6, 8, 16, 0`), with `seg_idx == 0` = **11/45 (24.4%)**, `|dy| > 0.5 m` = **10/45 (22.2%)**, `hit_t` near endpoint (`<0.12` or `>0.88`) = **12/45 (26.7%)**, segment lengths `<3 m: 13`, `3..8 m: 17`, `>=8 m: 15`.
- **Why `wf-dev replay audit` flags segments that passed `plan_local_3d`:**
  1. `geometry_audit.rs:311-314` filters only `DoorLeaf` out of `solid_dyn`, so **`PopUpBarrier`s are flagged as route `wall_clips`** (e.g., `tas_1796249648069` routes `v51..v56` all hit `(25.3, -6.3, -39.5)`), even though `plan_local_3d` (`local_3d.rs:287`) intentionally ignores `PopUpBarrier` for MPC vaulting.
  2. `geometry_audit.rs:319-325` raycasts **every** segment at `CHEST_Y_OFFSET = 0.9` without skipping `jump == true` vertical climbs/drops (unlike `audit_corridor_clips` at `local_3d.rs:254`).
  3. **`seg_idx == 0` (24.4%)**: When `plan_local_3d` snaps `start_pos` onto floor (`local_3d.rs:369-371`) or falls back to `NavigationCorridor::from_pts(vec![state.pos, local_target])` (`lib.rs:732`), the first segment can clip a wall/lip right beside the player.

---

## 4. Universal Indoor 3D-Nav Root Causes vs Ukko-Specific Quirks

| Root Cause | Scope | Affected Metrics | Why |
| :--- | :--- | :--- | :--- |
| **HUD doorway ping-pong (`confirm_ticks = 3`)** | **Universal Indoor** | `route_refreshes` (`target_shifted`) | Every Warframe indoor tileset uses native tile-portal HUD markers that flip back/forth across portal trigger volumes. |
| **`PortalPassthrough` 24 m activation step** | **Universal Indoor** | `route_refreshes` (`target_shifted`) | Fires on every doorway in every indoor mission when crossing `dist_xz <= 24.0 m`. |
| **3D Euclidean `off_path` (`5.5 / 8.0 m`) on floor polyline** | **Universal Indoor** | `route_refreshes` (`off_path`) | Every high-speed `BulletJump` + `AirRoll` arc in any tall room rises 4–6 m above the floor polyline and cuts corners. |
| **Depth-3 MPC `min_clearance` mapped to live `close_block` / `!arc_ok`** | **Universal (All Topologies)** | `wall_clips` (`runs.jsonl`), `wall_hits` | `mpc.rs:728, 825` + `engine.rs:2875, 2889` + `dev_api.rs:928` runs identically on all maps. |
| **1.0 s `ESCAPE_STUCK_THRESHOLD_S` & 0.36 s commitment chaining** | **Universal Indoor** | `Escape Trigger`, `post_escape` rebuilds | Shorter than standard Warframe door opening (~1.2–1.5 s) and too short to clear `1.8 m` `stuck_anchor` in one roll. |
| **`near_goal <= 1.35 m` too tight for `[X]` & extraction** | **Universal Indoor** | `Escape Trigger` | Capture `[X]` (~3.5 m), consoles, and extraction pads stall `stuck_s` outside `1.35 m`. |
| **Auditor/Planner `PopUpBarrier` & `jump` segment mismatch** | **Universal Indoor** | `WFS3` `wall_clips` | `geometry_audit.rs` vs `local_3d.rs` contract divergence. |
| **Orokin Void `PopUpBarrier` / `TallPillar` density & low-arch overhangs** | **Ukko / Orokin Void Specific** | `dyn_blocked` (16/270), `wall_hits` (`dyn>0`), chained `ceiling_overhang` escapes | Orokin Void tilesets have more pop-up floor cover plates (`PopUpBarrier`), rising pillars (`TallPillar`), and low gilded door arches (`sec_1_0` in `tas_1796256273449`). |
| **Capture `[X]` mid-mission target stop + moving target** | **Capture Mission Specific** | Minor `off_path` (6) & `[X]` escape (2) | Specific to Capture missions; negligible impact on total `route_refreshes` compared to doorways. |

---

## 5. Target Realism & Highest-Leverage Fixes

**Proposed Targets:** `route_refreshes <= 25`, `Escape Trigger <= 2`, `wall_hits <= 3` without regressing `Gameplay Time`.

### Realism Assessment
- **`route_refreshes <= 25`: REALISTIC (achievable on 12–15 tile missions like Ukko).**
  - A 12–15 tile mission has a hard physical floor of ~**14–18** legitimate rebuilds (`1 initial` + `12–15` real doorway advances + `2 phase_switch`).
  - Current `63–109` is **3.5–6× above the physical floor** solely due to ping-pong, `PortalPassthrough` step, and airborne `off_path`.
  - Fixing those 3 universal causes brings Ukko from `63–109` down to **`~18–24`** without touching `Gameplay Time` (actually **improving** speed by eliminating 40–80 mid-flight replan hiccups).
- **`Escape Trigger <= 2`: REALISTIC.**
  - `tas_1796256125029` already achieved **2** (and 1 of those 2 was a false trigger on the extraction pad at `t=88.3s`!).
  - Fixing chained escapes (`41%`), door-open tolerance (`1.0 s → 1.4 s` when `dyn_obs_near > 0`), and `[X]`/extraction `near_goal` radius brings typical runs to **`0–2`**.
- **`wall_hits <= 3`: REALISTIC (with telemetry fix + doorway/barrier tuning).**
  - Currently `7–22` per run (`7` on 3 of the 4 full runs).
  - Separating depth-0/live clearance from depth-3 rollout clearance immediately removes false slow-start `wall_hits` AND collapses `runs.jsonl` `wall_clips` from `90–128` to **`< 15`** (true near-contact events).
  - Combining that with `PopUpBarrier` vault bias in `TasMpc` and doorway centering brings true `wall_hits` to **`<= 3`** without slowing `Gameplay Time`.

### Ranked Levers (Biggest Impact First, Zero Speed Regression)

| Priority | Lever (Universal Indoor) | Exact Location | Expected Impact |
| :---: | :--- | :--- | :--- |
| **1** | **Eliminate `PortalPassthrough` `target_shifted` step + doorway ping-pong hysteresis**: (a) project doorway waypoints immediately on first sight (or compare `target_shifted` against raw stabilized `wp` rather than projected `local_target`), and (b) increase back-flip confirmation in `HudWaypointStabilizer` (`confirm_ticks` `3 → 10` = `0.5 s` for `is_back_flip` while keeping forward jumps fast). | `crates/wf_autopilot/src/hud_waypoint.rs:36, 140-158, 289`; `crates/wf_autopilot/src/lib.rs:562-565` | Cuts `target_shifted` from **36–48 → ~14–16** (**-22 to -32 rebuilds/run**). |
| **2** | **Decouple vertical & horizontal `off_path` tolerance**: Replace 3D `dist_to_polyline > 5.5/8.0 m` with `dist_xz > 6.5 m (grounded) / 10.5 m (airborne) || |dy_to_polyline| > 9.0 m` (so normal 5 m `BulletJump` apexes and room corner-cuts don't force mid-air replans). | `crates/wf_autopilot/src/lib.rs:142-159, 566-570` | Cuts `off_path` by **60–75%** (**-10 to -30 rebuilds/run**). |
| **3** | **Fix `min_clearance` telemetry scope (depth-0 vs depth-3)**: Report live/depth-0 clearance in `plan.min_clearance` (or separate `live_clearance` vs `horizon_min_clearance`) so depth-2..3 airborne rollout touches don't trigger `close_block = true` & `arc_ok = false`. | `crates/wf_autopilot/src/mpc.rs:728, 825`; `apps/warframe-tas/src/tas/engine.rs:2875, 2889`; `apps/warframe-tas/src/tas/dev_api.rs:928` | Cuts `runs.jsonl` `wall_clips` by **~90%** (`90–128 → ~8–15`) and removes false slow-start `wall_hits`. |
| **4** | **Prevent chained escapes & false `[X]`/door escapes**: (a) hold `EscapeSolver` commitment to `0.50–0.60 s` (or until `d_xz >= 1.8 m`) and add a `1.5 s` post-escape cooldown before re-triggering; (b) scale `ESCAPE_STUCK_THRESHOLD_S` to `1.5 s` when a `DoorLeaf` is within `3.5 m`; (c) widen `near_goal` exemption during `[X]` / extraction (`<= 3.8 m`). | `crates/wf_autopilot/src/lib.rs:508, 769-838` | Cuts `Escape Trigger` by **50–70%** (eliminates 41% chaining + 8% false goal triggers + door-wait triggers) and removes 1:1 `post_escape` rebuilds. |
| **5** | **Proactive `PopUpBarrier` vault & `geometry_audit.rs` alignment**: (a) penalize grounded `Sprint`/`GroundRoll` when a `PopUpBarrier` sits within `2.5 m` ahead along the corridor so `TasMpc` vaults cleanly; (b) align `geometry_audit.rs:311-325` with `local_3d.rs` (skip `PopUpBarrier` and `jump == true` segments) + sweep-check `seg_idx == 0`. | `crates/wf_autopilot/src/mpc.rs`; `crates/wf_replay/src/geometry_audit.rs:311-325`; `crates/wf_spatial/src/local_3d.rs:369` | Cuts real `wall_hits` (`50%` have `dyn_obs_near > 0`) to **`<= 3`** and brings `WFS3` route `wall_clips` to **`0`**. |

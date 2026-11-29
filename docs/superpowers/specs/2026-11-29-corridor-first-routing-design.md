# Corridor-First Routing Core — Design Spec

Date: 2026-11-29  
Scope: Routing core (`nav.rs`, `router.rs`, `route.rs`) and route-following / recovery layer (`walk_core.rs`, `walk.rs`, plus affected telemetry/sim tests).

---

## 1. Intent & Why

Current navigation suffers from two coupled failures:
1. **Route geometry produces unnecessary turns and wall clips:** `nav.rs` searches raw navmesh edge midpoints with no turn penalty and minimal edge validation, then runs five competing post-processing passes (`funnel` → `smooth_geom` → `simplify_with_clearance` → `center_waypoints` → `guard_corridor_integrity`, plus `settle_first` in `router.rs`). When `guard_corridor_integrity` detects a wall clip, it rolls the segment back to raw zigzag navmesh vertices and inserts ad-hoc lateral detours.
2. **Runtime execution compensates with reactive crutches and backtracking:** Because the published route is not guaranteed 3D-capsule-clear (`wall_clips = 4..14` on live audits) and has micro-bends (`Sprint (turn) = 400+`), `walk_core.rs` and `walk.rs` layer `avoid_obstacles_3d` (which fights `look_pt`), `Breadcrumbs`, `BreadcrumbBacktrack`, `OpenDirEscape (Обход 360°)`, and `avoid_zones` on top — causing backtracks, heading whips, and stalls.

The user wants to **rewrite the routing core and its direct execution dependencies to eliminate all crutches**, optimizing for **long, straight, wall-cleared 3D corridors** suited for high-speed Warframe parkour (`Bullet Jump -> Air Roll`, verified drops, and balcony climbs) with **zero backtracking** and **zero unnecessary turns**.

---

## 2. Goals, Non-Goals, and Anti-Goals

### Goals
- **Capsule-clear routes by construction (`wall_clips == 0`):** Every published walking segment `[pts[i], pts[i+1]]` passes a standing-capsule `corridor_sweep` (`r = 0.45 m`) against `Static World Collision` (`Geometry`) and continuous floor support (`walkable`), without post-hoc fallback to raw navmesh zigzags.
- **Minimum-turn straight corridors (Variant A):** Prefer long straight parkour runways with generous wall clearance (`>= 0.90 m` at corners/doorframes) even if total path length is 5–10% longer than the geometrically shortest path. Every remaining non-jump vertex must be a genuine geometric corner or elevation change.
- **Zero backtracking:** Completely remove `Breadcrumbs`, `BreadcrumbBacktrack`, `OpenDirEscape (Обход 360°)`, and generic `avoid_zones` (keeping only persistent `Respawn Pit` exclusions and short-TTL `banned_links` for failed parkour leaps). Any unexpected external disruption (knockback, moving barrier, dynamic door) is resolved by **forward replanning from the player's current position**, never by reversing along breadcrumbs.
- **Remove competing crutches:** Delete `funnel` + `smooth_geom` + `simplify_with_clearance` + `center_waypoints` + `guard_corridor_integrity` + `settle_first` + 2-pass `exit_portal_y` rerun + reactive `avoid_obstacles` ray-fan steering, replacing them with one unified corridor-first pipeline.
- **Preserve mission reliability & speed:** Keep full support for Capture (pursuit + `[X]` interact), Exterminate, Evacuation, elevators, destructible grates, locked-door consoles, and multi-stop loot chains (`route.rs`, which automatically inherits the new leg optimizer).

### Non-Goals
- Replacing Warframe's game navmesh as the base topological skeleton (no full PhysX-only medial-axis rebuild).
- Changing combat aiming (`aim.rs`), `InputArbiter` (`input_arbiter.rs`), or `CameraArbiter` physics/limits (`cam_accel <= 75 rad/s²`).
- Adding new external crate dependencies.

### Anti-Goals (Failure even if technically working)
- Any fallback that re-injects raw unsmoothed navmesh zigzags into the published route.
- Any recovery loop that spins 360° or walks backward along breadcrumbs (`backtracks > 0` on normal runs).
- Cold-start lag (`> 50 ms` route build) on unseen tilesets.
- Breaking offline `wf-sim` or `cargo test --bins` determinism.

---

## 3. Constraints

- **Performance budget:** Single-target route build `< 2 ms` typical (`< 5 ms` worst-case on large Void tiles); `Static Route` stays 0 Hz when on-corridor; `Dynamic Route` replans at most 1–2 Hz.
- **Existing world data:** Must work with `Nav` (`RawMesh` + `LinkBox` + `TileSurfaceGraph`), `Geometry` (`Static World Collision` with `corridor_sweep`, `capsule_blocked`, `raycast`), `WorldClearance` (`0.45 m` voxel SDF at `+0.55/+1.05/+1.55 m`), and `DynamicObstacle` (`DoorLeaf`, `PopUpBarrier`, `TallPillar`, `MovingPlatform`).
- **Telemetry / Dev API compatibility:** `wf-dev route --audit`, `wf-dev trace summary`, `wf-dev bench`, and `wf-sim` read `Route`, `Telemetry`, and `WalkCounters`. Keep public DTO fields compatible (e.g., `backtracks` counter stays `0` or is kept as `0` in `WalkCounters` if external CLI parses it, rather than breaking JSON schema). *(Agent call: preserve JSON wire compatibility for `wf-dev` CLI.)*

---

## 4. Approaches Considered

### Approach 1: Unified Corridor-First Routing Core over Navmesh + PhysX *(Selected by user)*
Keep Warframe's navmesh + `LinkBox` + `TileSurfaceGraph` as the fast topological skeleton, but rewrite graph construction, search, path optimization, and execution around one invariant: **every walking segment is `corridor_sweep(r = 0.45 m)` clear by construction**.
- **Trade-offs:** `< 2 ms` build time, deletes more legacy code than it adds, preserves game triggers (`Door`/`Hatch`/`Teleport`/`JumpUp`) and `wf-sim` compatibility. Still relies on navmesh + `TileSurfaceGraph` for base connectivity.

### Approach 2: Drop Navmesh — Pure PhysX 3D Medial-Axis Graph *(Rejected)*
Build a dense 3D walkable surface and medial-axis skeleton directly from PhysX per tile.
- **Why rejected:** Multi-second cold-start builds on unseen tiles, loses game-authored `LinkBox` triggers, requires rewriting `cache.rs` and `NavSnap` / `wf-sim` from scratch.

### Approach 3: Convex Corridor Tubes + Minimum-Curvature Splines *(Rejected)*
Decompose the path into safe convex polygons and fit smooth cubic splines inside them.
- **Why rejected:** Conflicts with Variant A — Warframe's `Bullet Jump -> Air Roll` is a straight-line ballistic maneuver; curved trajectories cut `straight_run` length and add QP solver complexity without speed benefit.

---

## 5. Architecture & Design (Approach 1)

### 5.1 Graph Layer (`nav.rs`)

1. **Upfront 3D Edge Validation, `Door`/`Hatch` Exemptions & Precomputed Clearance:**
   - Retain `exempt_boxes: Vec<([f32; 3], [f32; 3])>` (`Door` and `Hatch` `LinkBox` bounds) on `Nav` (and serialize them in `NavSnap`) so that `segment_clear` and `audit_corridor_clips` do not falsely reject valid pass-through doors or destructible grates. *(Agent call: prevents false wall-clip rejections on closed static door/grate meshes.)*
   - During `Nav::build_with_surfaces`, validate stitching links (`LINK_GAP`) and horizontal `Bridge` links using `corridor_sweep(a, b, 0.38)` (exempting `exempt_boxes`) instead of thin 2-ray `static_link_clear`.
   - For every non-jump, non-teleport graph edge `(u, v)`, compute/cache its **corridor clearance cost** from `WorldClearance` (sampling at midpoint and endpoints at `+1.05 m` and `+1.55 m`). Narrow non-exempt edges (`c < 0.45 m`) receive a strong soft penalty (`+14.0 m`) rather than hard upfront pruning, so tight tiles never disconnect; if A\* still selects a clipping edge, the optimizer triggers at most one A\* retry banning that edge before falling back to flagging `wall_clips > 0` only when no clear alternative exists in the tile. *(Agent call: guarantees `wall_clips == 0` whenever a clear corridor exists without disconnecting tight tiles.)*
   - Keep verified `LinkBox` (`Door`, `Hatch`, `JumpAcross`, `JumpDown`, `JumpUp`, `Teleport`), `drop_links` (verified by `clear_vertical`), `win_cands` & `air_bridges` (verified by `Capsule::AIRBORNE`), and `TileSurfaceGraph` patches.

2. **Clearance- & Portal-Aware Markovian A\*:**
   - Keep A\* edge weights strictly Markovian (state-independent, depending only on `(u, v)`) so A\* always matches exact Dijkstra optimality (`astar_matches_dijkstra_cost`); global turn minimization and corner-count reduction are performed in Stage 2 DP (`optimize_path`). *(Agent call: preserves Bellman optimality in A\* while still globally minimizing turns in DP.)*
   - **Preserve per-tile `exit_portal_y` floor protection (ADR-0006):** keep `tile_box`-scoped `JumpDown` elevation penalties and `last_exit_portal` caching in `router.rs` so multi-tile missions (where global `goal_hint` is on a different floor several tiles away) never suffer `2 -> 1 -> 2` floor oscillation. Once `last_exit_portal` is cached for the current tile, A\* runs in a single pass. *(Agent call: preserves `sim_e2e_portal_aware_two_floor_room_avoids_oscillation_and_drops_when_exit_lower` and prevents multi-floor backtracking on Ukko.)*
   - Apply spatial segment penalties against active `BlockedZone` entries (`ForwardBlocked` / `BannedLink`) and persistent `Respawn Pit` locations from `cache.rs`.

### 5.2 Single-Truth Path Optimizer (`nav.rs` — Replaces 5 Competing Passes)

Delete `funnel()`, `smooth_geom()`, `simplify_with_clearance()`, `center_waypoints()`, and `guard_corridor_integrity()`. Replace them with one deterministic 3-stage pipeline `Nav::optimize_path(raw_nodes, geom, clearance) -> Path` that operates independently on each walking run between jump/teleport hops:

1. **Stage 1 — Clearance-Aware Corridor Extraction (Any-Angle String-Pulling):**
   - Start from the A\* edge-midpoint chain `[start, mid_0, mid_1, ..., goal]` (already inside walkable navmesh triangles and biased toward wide corridors).
   - For each interior point `p`, optionally pre-center it within its triangle / `WorldClearance` neighborhood (up to `0.6 m`, staying on `ground()`) so candidate anchors sit near corridor centers rather than triangle corners.
   - Run **Direct Visibility Shortcutting (Theta\*-style)** using one unified predicate `segment_clear(a, b, r = 0.45 m)`:
     - `walkable(a, b)` (continuous navmesh/surface floor, no stair-chord elevation deviation `> 0.50 m`), AND
     - `in_exempt_passage(a, b, &self.exempt_boxes)` OR `geom.corridor_sweep(a, b, 0.45).is_none()` (no static wall/pillar/doorframe clip at `y = +0.35..+1.68 m`).
   - If a raw non-exempt adjacent pair `(p_k, p_{k+1})` clips at `r = 0.45 m`, try `r = 0.36 m` or a single clearance-gradient shift of the endpoint. If it still fails `corridor_sweep(0.36)`, signal the caller (`router.rs`) to run **1 retry A\*** with a temporary spatial ban around `(p_k, p_{k+1})`'s midpoint; if even the retry must use it, emit it and report `wall_clips > 0` in the diagnostic audit.

2. **Stage 2 — Minimum-Turn Dynamic Programming (DP) Straightening:**
   - Given the visibility-pruned vertex list `V[0..m]` of a walking run (typically `m <= 40`), run an `O(m²)` DP where `dp[j]` minimizes:
     `cost(i -> j) = dist_3d(V[i], V[j]) + TURN_PENALTY(V[prev], V[i], V[j]) + CORNER_COUNT_COST + narrow_pen(V[i], V[j])`
     over all `i < j` where `segment_clear(V[i], V[j], 0.45)` is true.
   - **Effect:** Automatically finds the globally minimum-turn, longest-straight-chord polyline through the corridor (e.g., collapsing 5 gentle doorway/hallway bends into 1 straight 25 m `BJ -> AirRoll` runway) while **never** creating a wall clip.
   - Because `m <= 40` per walking run (and we can cap lookback window to `24` vertices), `O(m²)` takes `< 0.3 ms`.

3. **Stage 3 — Invariant-Preserving Corner Apex Centering:**
   - For each remaining interior vertex `V[k]` (which is now guaranteed to be a genuine corner), shift `V[k]` along `WorldClearance::gradient_xz` toward target clearance `>= 0.95 m` (up to 4 small steps), **committing a step only if** `segment_clear(V[k-1], cand, 0.45)` AND `segment_clear(cand, V[k+1], 0.45)` both remain true (falling back to `0.38 m` only in genuinely `< 1.0 m` narrow doorways).
   - After centering, do one final linear pass to drop any vertex that became collinear (`cos >= 0.985`, `< 10°`) while `segment_clear(V[k-1], V[k+1], 0.45)` holds.
   - **Hard invariant:** Every walking segment leaving `optimize_path` is already audited; `wall_clips` is `0` by construction wherever a clear path exists. `audit_corridor_clips` remains strictly as a read-only diagnostic (respecting `exempt_boxes`) for `wf-dev route --audit` and tests.

### 5.3 Route Lifecycle & Shared Ban Channel (`router.rs`, `cache.rs`)

- **Delete `settle_first()`** and its `STICK_M` / `STICK_SCAN` splicing heuristics — `Static Route` (0 Hz frozen) + `Dynamic Route` (`Committed Prefix` + `Dynamic Tail`) already provide full stability without splicing stale geometry.
- **Replace `walk::AVOID_ZONES` with a minimal typed `BlockedZone` store:**
  - `BlockedZone { pos: [f32; 3], radius: f32, until: Instant }` shared between `walk` and `router` (no edge-ID metadata needed on `Route`).
  - Used strictly for two transient events: **`ForwardBlocked`** (`15 s` TTL, `r = 2.0 m` around the blocked segment point so A\* doesn't jump onto an adjacent triangle `0.5 m` beside the same blocked doorway) and **`BannedLink`** (`30 s` TTL, `r = 2.0 m` around the failed parkour link midpoint).
  - In `cache.rs`, filter `persistent_world_avoid_zones()` strictly to `last_reason == "respawn_pit"` and stop persisting transient `"backtrack"` or `"parkour_link_ban"` incidents to disk. *(Agent call: keeps disk cache strictly for physical respawn pits, never poisoning future runs with stale transient bans.)*
- **Clean invalidation triggers (`RouteInvalidation`):**
  - Remove `AvoidZone` invalidation.
  - Keep `BannedLink`, `OffCorridor` (player drifted `> static_off_corridor_m` or `> 4.5 m` vertically), and `WallSeparated` (wall between player and closest route projection).
  - Add **`ForwardBlocked`**: when `walk_core` detects immobile progress loss (`> 1.0 s` not caused by a `DoorLeaf`, capture `[X]`, combat, or elevator), record a `15 s` `BlockedZone` and request immediate forward replanning from `LIVE_PLAYER`.
- **Multi-stop chains (`full = true` in `router.rs` + `route.rs`):** Keep `route::plan` (NN + 2-opt) and `uncross`, running `Nav::optimize_path` on each leg so loot-farming routes also get zero-clip, minimum-turn legs. *(Agent call: keeps `route.rs` simple and intact while upgrading every leg.)*

### 5.4 Zero-Backtrack Execution (`walk_core.rs` + `walk.rs`)

- **Delete completely:**
  - `Breadcrumbs`, `CRUMBS_SNAP`, `RecoveryPhase::{BreadcrumbBacktrack, OpenDirEscape}`, `tick_recovery()`, `is_dead_end()`, `best_open_dir()`, `deadend_attempts`, `last_deadend_pos`, `BACKTRACK_DISTS`, `BACKTRACK_MAX_MS`, `BACKTRACK_STUCK_MS`, `ESCAPE_DUR_MS`, `reset_for_backtrack()`.
  - `avoid_obstacles()` (the 7-ray steering fan that deflected away from the route and fought `look_pt`).
  - `avoid_zones` / `active_avoid_zones` / `record_avoid_zone` (keep only `Respawn Pit` from `cache.rs` and `banned_links`).
  - The `inp.stuck_for_ms >= 900` `±65°` random lateral steering hack in `walk_core.rs:1858`.
- **Replace steering with Pure-Corridor Following + Minimal `t=0` Contact Guard:**
  - Follow `goal = ahead(route_pts, route_jumps, s, t, la)` clamped to `end = route_pts[s+1]` whenever `corridor_sweep(player, goal, 0.42)` hits a corner (so the bot tracks the centered corner apex cleanly, then turns once onto the next straight runway).
  - Replace `avoid_obstacles_3d()` with a tiny **`depentrate_if_touching()`** helper: only if `WorldClearance < 0.42 m` or `corridor_sweep(0.25 m)` hits at `t <= 0.01` (e.g., enemy knockback into a wall), blend a smooth push away from the wall normal/gradient without overriding `look_pt` or oscillating `prev_steer`.
  - Keep dynamic obstacle handling (`DoorLeaf` wait + console `[X]`, `PopUpBarrier` vault/sidestep, `TallPillar` sidestep, `MovingPlatform` elevator, `DestructibleGrate` melee `[E]`, `ForceHazard` sidestep).
  - Keep `Pit Escape` (single vertical BJ out of a pit below navmesh) and `Parkour Link` retry/ban (`1` retry with `+10°` pitch, then ban edge for `30 s` + instant `BannedLink` replan).
  - **Stuck handling without backtracking:** If `no_progress` persists for `>= 1.0 s` (and not waiting on door / capture / combat / elevator):
    1. If grounded with a low ledge/barrier ahead (`< 1.4 m`), fire a single forward `Jump` / vault.
    2. Otherwise trigger `RouteInvalidation::ForwardBlocked` (banning the current blocked segment's graph edge for `15 s`) so `router.rs` immediately computes an alternate clean path from the player's current position — **zero backward walking, zero 360° spin**.
    3. If `route` is empty (off-navmesh island for `>= 1.0 s`), snap to the nearest reachable navmesh floor via `router.rs` (`pcomp -> tcomp` / `frontier_goal`) and walk straight toward it.

---

## 6. Verification & Acceptance Criteria

1. **Unit & Offline Tests (`cargo test --bins`):**
   - Synthetic corridor tests: L-turn, S-corridor, narrow doorframe, pillar-in-hallway, stairs, balcony climb, and U-turn around thin wall all produce **`wall_clips == 0`** and **minimum corner count** (e.g., straight hallway with 10 triangles -> 2 vertices, L-corridor -> 3 vertices with corner clearance `>= 0.85 m`).
   - DP straightening test: verifies a slightly longer straight wide corridor is preferred over a narrow zigzag.
   - Zero-backtrack tests: verifies `WalkEngine` never enters a backtrack state and emits `ForwardBlocked` replan request when physically blocked.
2. **Offline 3D Sim (`wf-sim`):** Existing recorded tile dumps pass with `wall_clips == 0` and fewer total turns than baseline.
3. **Live Benchmark (`wf-dev bench ukko --runs 3 --duration 300`):**
   - `wall_clips == 0` in `wf-dev route --audit`
   - `backtracks == 0` across all runs
   - `wall_hits == 0`, `cam_accel_max <= 75 rad/s²`
   - Reduction in `Sprint (turn)` and `unaligned` ticks compared to `H11.15`–`H11.18` baseline.

---

## 7. Left to the Builder

- Exact numeric tuning of `TURN_WEIGHT` (starting point: `1.8 m` per 90°), DP `CORNER_COUNT_COST` (starting point: `1.5 m` per interior vertex), and `ForwardBlocked` edge-ban TTL (`15 s`).
- Exact `NavSnap` binary serialization version bump (if edge clearance is stored in `NavSnap`, or computed lazily on load from `WorldClearance` to keep `WFN1` compatible).
- Cleaning up unused fields/constants in `TuneParams` (`backtrack_after_ms`, `wall_strafe_gain`) while keeping `wf-dev` JSON deserialization backward-compatible (`#[serde(default)]`).

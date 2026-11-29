# Route-Bound Full-Flight Ballistic Arc Checks with Yaw×Pitch Fan

Status: accepted

**Ballistic Arc Check** in **Movement Core** is upgraded from a short `4.0 m` single-ray wall sweep (`straight_dir` only) to a full-flight ballistic trajectory check (`~0.55–0.75 s` / `10–14 m`, terminating on floor contact) over a compact `yaw × pitch` fan (`yaw_offset ∈ [0°, ±7°, ±14°]`). A candidate arc is accepted only when all three invariants hold: (1) its 3D capsule sweep (`r = 0.36 m, h = 1.05 m`) is clear of **Static World Collision** and **Dynamic Obstacles**, (2) control and landing points advance forward along the active route polyline while staying within the route corridor (`cross_track_m <= 2.2 m`), preventing 90°-turn overshoots and off-route launches, and (3) a downward probe (`<= 4.0 m`) confirms solid floor below landing outside **Respawn Pits**. Among feasible arcs, **Movement Core** selects the one with maximum forward route progress and adjusts `look_pt` only when a Bullet Jump is actually committed (never mutating camera pitch during normal Sprint). In `wf-replay`, arc probes are visually distinguished by kind and failure mode (`bj` green clear / orange off-route / red collision, `roll` thin cyan, `ceiling` thin muted vertical line).

## Considered Options

- **Keep 4 m single-direction `ballistic_arc_check` and only tune `bj_min`**: misses walls and 90° turns at `6–12 m`, causing off-corridor overshoots (`invalidation_off_corridor = 37`) and frequent `bj_clear` rejections when a doorframe clips `straight_dir` by 10 cm.
- **Full 3D MPC trajectory search on every tick**: higher accuracy, but heavier CPU cost and harder to debug than a deterministic `yaw × pitch` ballistic fan tied directly to the active route polyline.

## Consequences

- `bj_reject_reason` separates `arc_blocked` and `arc_off_route` from `ceil_low` for unambiguous trace diagnostics.
- `ArcProbe` carries distinct visual semantics in `wf-replay` 3D so off-route trajectories stand out immediately in orange.

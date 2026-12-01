# Per-Node 3D Wall Clearance Instead of Voxel Clearance Field

Status: accepted

Supersedes the per-Tile sparse 3D `Clearance Field` portion of ADR-0003. With A\* and the Corridor-First optimizer (`corridor_sweep` + corner repulsion) as the primary planner, a disk-cached sparse voxel grid (`WFC1`) adds background-build races and room-center coverage holes while isotropic 3D `point_distance` is capped by the floor beneath the player (`~1.05 m`). Instead, `Navigation Mesh` nodes precompute horizontal **Wall Clearance** in parallel once during `Nav::build` using full 3D **Static World Collision** within the standing body band (`[y + 0.45 .. y + 1.70 m]`), ignoring horizontal floor/ceiling surfaces so doorways, windows, and vents stay open; `MPC`, path corner nudging, and wall depenetration query `Geometry` directly.

## Considered Options

- **Fix and keep the per-Tile 3D voxel `Clearance Field`**: removes floor bias and coverage holes, but keeps `WFC1` cache maintenance, background rebuild epochs, and divergence between live runs and offline `wf_sim` rollouts.
- **Drop all precomputed clearance and rely only on `Navigation Mesh` polygon widths**: zero build cost, but Warframe's `Navigation Mesh` edges can sit flush against PhysX props, pillars, and doorframes not carved out of the floor triangulation.
- **Horizontal ray fan (8–12 rays per height)**: naturally ignores floors and ceilings, but can miss thin pillars or doorjambs between rays and costs 16–24 raycasts per node instead of a single BVH query.

## Consequences

- `WorldClearance`, `ClearanceField`, `WFC1` disk/RAM cache, `CLEARANCE_EPOCH`, and `ClearanceTileStatusDto` can be deleted.
- Live runs and offline `wf_sim` / `Mission Benchmark Rollout` share identical O(1) `Wall Clearance` costs in A\* and `LocalFlowField`.
- The `wf_replay` overlay layer renders the actual 3D `Wall Clearance` rather than floor-biased centroid `point_distance`.

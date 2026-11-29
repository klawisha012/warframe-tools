# Modular Navigation DLL (`wf_nav`) with HPA*, Lazy Theta*, and Local Flow Fields

Status: accepted (extends ADR-0001, ADR-0003, ADR-0005, and ADR-0006)

Navigation, collision, and kinematic planning are extracted from `warframe-overlay` into a dedicated Cargo workspace library crate (`wf_nav`) compiled as both `rlib` (zero-overhead direct linking for `warframe-overlay`, `wf-dev`, and `wf-sim`) and `cdylib` (`.dll` + C header `wf_nav.h` with opaque-handle C-ABI for external callers). The library organizes seven domain modules—`physx` (including `Static World Collision`, `Dynamic Obstacle`, `Clearance Field`, and `PhysX Surface Graph`), `navmesh`, `off_mesh`, `hpa`, `theta_star`, `flow_field`, and `mpc`—plus `corridor` (`Corridor Integrity Guard`) and `ffi`, while process-reading and game-specific glue (`reader.rs`, `router.rs`, `walk.rs`, `walk_core.rs`) remain in `warframe-overlay`.

Routing replaces flat full-map A* with a three-tier stack targeting both lower **Gameplay time** (fewer wall-clips, smoother corners) and `< 1–2 ms` replanning latency:

- **HPA\*** builds a macro graph over **Tile** clusters and **Tile Portals**, with incremental single-Tile re-baking (`< 0.2 ms`) when a **PhysX Surface Graph** hot-swaps or an edge is banned (`avoid`).
- **Lazy Theta\*** replaces A* on walkable surfaces inside the active and next 1–2 Tiles, using a two-stage line-of-sight gate (fast **Clearance Field** + floor/**Respawn Pit** rejection, followed by cached `Capsule::STANDING` sweep against **Static World Collision**), hard barriers at **Off-Mesh Link** boundaries, and automatic `h = 0` fallback when teleports exist.
- **Flow Field** computes a local steering and cost-to-go vector field over the active/target **Tile** (blending navigation distance with **Clearance Field** repulsion) to provide `O(1)` steering and progress scoring for `Movement Core` and `MPC` in both **Static Route** and **Dynamic Route** modes, yielding strictly to the **Traversal Portal** ahead of any **Off-Mesh Link**.

## Considered Options

- **Dynamic DLL hot-reload inside `warframe-overlay` (`libloading`)**: adds ABI marshalling overhead on 50–250 Hz loops and complicates crash/memory safety without an active requirement for live binary swapping.
- **Classic (eager) Theta\* without Clearance Field pre-filtering**: checks full 3D PhysX capsule sweeps on every neighbor relaxation, multiplying PhysX BVH queries by 5–10× and threatening the `< 1–2 ms` latency budget.
- **Whole-map 3D Flow Field**: wastes memory and CPU across distant Tiles that the player has not entered and cannot cheaply adapt to per-Tile `PhysX Surface Graph` hot-swaps.

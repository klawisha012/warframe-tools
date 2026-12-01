# Per-Tile 3D Clearance Field and Capsule-Swept Ballistic Arcs

Status: partially superseded by ADR-0014 (Clearance Field replaced by per-node Wall Clearance; Ballistic Arc Checks and drop-down Parkour Links remain active)

Collision avoidance and parkour planning combine a disk-cached per-Tile sparse 3D Clearance Field with live 3D capsule sweeps against PhysX BVHs instead of point-ray whiskers. The Clearance Field provides O(1) wall/ceiling distance and smooth medial-axis centering in corridors and doorways without high-speed jitter, while capsule-swept Ballistic Arc Checks validate exact body volume through windows, over railings/pop-up barriers, and under lintels before committing to a maneuver. Drop-down Parkour Links are generated across all elevation gaps—including within the same connected Navigation Mesh component—so the planner prefers vertical drops over stair detours.

## Considered Options

- **Multi-ray whiskers and online-only sweeps**: lower cache footprint, but misses narrow doorframe corners and lintels between rays and provides no smooth gradient for corridor centering.
- **Keep connected-component restriction (`cb != ca`) for drop links**: simpler graph, but forces stair detours whenever two floors are joined by a staircase or ramp.

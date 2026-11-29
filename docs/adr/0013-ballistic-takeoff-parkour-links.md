# Ballistically Validated Takeoff Points Replacing Traversal Portals

Status: accepted

Supersedes the **Traversal Portal** mechanism in ADR-0003 and ADR-0006. Every **Parkour Link** (balcony climb, drop-down, window pass-through, horizontal air-bridge, and game `LinkBox` jumps) is unified into a single ballistically validated edge from a walkable **Takeoff Point** (`from_node`) to a landing node (`to_node`), eliminating `Traversal Portal` pass-through cubes from `Nav`, `NavSnap`, **Movement Core**, and `wf-replay`.

During `Nav::build`, instead of pairing balcony lips only with nearby lower nodes (`h <= 2.6 m`, frequently tucked beneath overhangs) and checking two straight line segments, candidate **Takeoff Points** are searched in open-sky walkable space (`2.0–6.5 m` from the ledge, pre-filtered for overhead clearance, max 1–2 best links per 5 m sector). Each candidate is validated with `PhysicsModel` and `Capsule::AIRBORNE` across five maneuver chains in fastest-first order—`Drop`, `BulletJump`, `BulletJump + AirRoll`, `BulletJump + DoubleJump`, and `BulletJump + DoubleJump + AirRoll`—plus lateral `±yaw` (`±12°..±25°`) launch offsets with mid-air redirect onto `to_node`. The fastest collision-free plan (`maneuver`, `launch_yaw`, `launch_pitch`, `redirect_t`, `flight_time_s`) is stored on the edge and weighted in **A\* + Funnel** by true maneuver time plus a small risk margin, so open-sky shortcuts remain available wherever faster than stairs while overhang-blocked balconies are pruned at build time.

In **Movement Core**, aggressive corridor parkour remains enabled along the **A\* + Funnel** route, but within `~5–6 m` of an upcoming **Parkour Link**'s **Takeoff Point**, opportunistic corridor Bullet Jumps are suppressed so the bot never overshoots under an overhang. Upon entering the validated **Takeoff Point** zone (`~1.0–1.5 m`, or earlier if a live **Ballistic Arc Check** from current position to `to_node` is clear), the bot executes a rolling launch along the stored maneuver plan without braking. If a live maneuver still fails (enemy body-block, **Dynamic Obstacle**, or lag), **Movement Core** walks back to the **Takeoff Point** for one retry before banning the edge for `30 s` and triggering an **A\*** reroute.

## Considered Options

- **Remove all Parkour Links inside connected components (stairs-only)**: eliminates overhang bonks immediately, but sacrifices legitimate open-sky vertical shortcuts and leaves jump-only disconnected rooms needing a separate mechanism.
- **Keep `Traversal Portal` and only add step-back heuristics in `Movement Core`**: preserves the broken abstraction where the graph commits to an overhang-blocked edge and forces runtime recovery to guess where to back up.
- **Cache validated Parkour Links per-Tile on disk from day one**: adds a new disk cache schema before proving `Nav::build` exceeds the `< 3–5 ms` budget; deferred until profiling demands it.

## Consequences

- `Traversal Portal` is removed from `GLOSSARY.md`, `Nav`/`NavSnap`, `Movement Core`, and `wf-replay` (3D rendering draws the actual validated ballistic parabola `takeoff → landing` instead of wireframe portal cubes).
- Overhang-blocked balconies cannot enter the `A*` graph, eliminating the "too close under balcony, bonking ceiling" failure mode by construction while preserving fast multi-maneuver parkour (`BJ`, `DJ`, `AirRoll`, lateral redirect).
- Existing `NavSnap` / `WFS2` replay compatibility for `portal_links` should be migrated cleanly (or serialized as ballistic link arcs) without legacy portal geometry.

# Two-Mode Route Lifecycle and Corridor Integrity Guard

Status: accepted

Routes are split into two explicit lifecycle modes instead of full 10 Hz timer-driven recomputation:

- **Static Route** (extraction, fixed objectives, pickups/containers/medallions): computed once in world coordinates over the Navigation Mesh, Static World Collision, and Clearance Field, and never rebuilt on a timer. Rebuilds occur strictly on explicit invalidation events (new avoid zone or banned Parkour Link intersecting the remaining corridor, player deviating beyond `static_off_corridor_m` or changing floor/component, phase or goal change, or completed stop).
- **Dynamic Route** (moving capture target, live enemies): divided into an immutable **Committed Prefix** (~20 m ahead of the player while the target remains forward) and a lazily re-stitched **Dynamic Tail** (at most 1–2 Hz when target drift exceeds `dyn_target_drift_m` or crosses a Tile; immediate splice from current projection if target reverses behind the player or enters close < 18 m chase).

Before any route is published, **Corridor Integrity Guard** verifies every walking segment with a 3D `Capsule::STANDING` sweep against Static World Collision (falling back to the unsmoothed navmesh spine for any segment whose smoothed chord clips a wall). Neither `router.rs` nor `walk.rs` may blindly overwrite `pts[0] = player` or `pts.last = goal` without passing standing-capsule clearance; instead, `Movement Core` and the 60+ Hz rotating minimap (`draw_minimap`) project the player continuously onto the immutable world-space corridor.

## Considered Options

- **Lowering the existing 10 Hz timer to 1–2 Hz without splitting Static/Dynamic modes**: reduces rebuild frequency, but still causes unprovoked corner-smoothing shifts on static extraction routes and leaves blind `pts[0] = player` / `nv.visible` wall-cutting bugs intact.
- **Purely event-driven router with no periodic dirty-check**: eliminates polling entirely, but risks missing slow target drift or gradual off-corridor deviation without an extra watcher; pairing event-driven wakes with a cheap 2 Hz dirty-check (0 Dijkstra when clean) achieves zero idle recomputations safely.

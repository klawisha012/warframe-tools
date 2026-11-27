# Per-Tile PhysX Surface Graph, Static Edge Pruning, and Portal-Aware Floor Routing

Status: accepted (extends ADR-0001 and refines ADR-0003)

Pathfinding elevates **Static World Collision** (PhysX) from a passive clearance filter to a primary per-Tile 3D connectivity source while preserving `< 150 ms` cold mission start and zero respawn-pit regressions across all tilesets:

- **Per-Tile PhysX Surface Graph**: For each `Tile`, a compact binary walkable-surface and horizontal air-bridge graph (`~15–40 KB/tile`) is extracted in local coordinates from `Static World Collision` (`ny > 0.75`, vertical clearance `>= 1.8 m`, `1.2–16 m` capsule-verified horizontal parkour bridges across navmesh gaps/channels/railings). Surfaces below `nav_min_y - 1.5 m` (respawn pit bottoms), above `nav_max_y + 4.0 m` (exterior roofs), or disconnected from room portals are pruned, keeping `Navigation Mesh` as an in-bounds semantic mask. Unseen Tiles start immediately on the pruned `Navigation Mesh`, build their `PhysX Surface Graph` asynchronously in the background, persist it to disk under `CACHE_CAP_BYTES`, and hot-swap ahead of the active `Committed Prefix` without jolting movement underfoot.
- **PhysX Static Edge Validation**: All static graph edges (`LINK_GAP` stitches, `LinkBox` connections, internal walking edges `> 0.6 m`, `JumpDown` drops, and window links) are validated with 3D `corridor_sweep` / `Capsule::AIRBORNE` against `Static World Collision`, removing phantom through-wall or railing-clipping navmesh links while sparing passable `Dynamic Obstacle` doors and `Interactive Barrier` destructible grates.
- **Portal-Aware Floor Selection**: Replaces `ADR-0003`'s flat drop discount (`0.9 * d`, which caused `2 floor -> 1 floor -> 2 floor` oscillations). Horizontal air bridges stay slightly above flat walking (`1.05 * d + 1.2`), and `JumpDown` loses its per-meter discount (`1.0 * d + 2.5` base). When routing across multi-story Tiles, the planner evaluates the elevation of the active exit **Tile Portal** (or in-room destination): drops toward a lower exit portal incur near-zero penalty (`+0.5`), whereas drops away from a same-floor or higher exit portal incur a strong penalty (`+12 m`).
- **Automatic Respawn Pit Learning**: Unexpected single-tick player teleports (`> 8 m` without an active `Teleport` link) are recorded as persistent `Respawn Pit` exclusion zones in `knowledge/<tile_id>.json`.

## Considered Options

- **Full pure-PhysX voxelization without Navigation Mesh bounds**: maximum geometric freedom, but multi-second cold start on 40k+ shapes and fragile heuristics against exterior roofs and fade-to-black reset pits.
- **Gap-only PhysX patches without per-Tile surface extraction**: smaller cache (`~5 KB/tile`), but leaves valid PhysX catwalks, beams, and non-AI platforms invisible to the router.
- **Fixed global floor-change penalty ignoring exit Tile Portal elevation**: prevents `2 floor -> 1 floor -> 2 floor` loops, but needlessly forces stair detours even when the exit into the next Tile is directly below.

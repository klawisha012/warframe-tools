# Warframe Tools — Navigation & Movement

Domain language for location sensing, 3D pathfinding, and Warframe movement automation.

## World Model

**Tile**:
A reusable room template instantiated at a specific world transform inside a procedural mission layout.
_Avoid_: Level, room chunk, map piece

**Navigation Mesh**:
The game's static walkable floor triangulation defining valid standing surfaces and excluding out-of-bounds voids.
_Avoid_: Nav, floor mesh, path grid

**Static World Collision**:
Immovable PhysX level geometry (walls, ceilings, ledges, pillars, railings, window frames) used for spatial clearance and parkour traversal.
_Avoid_: GEOM, world mesh, static actors

**Dynamic Obstacle**:
A movable or state-changing PhysX collider near the player—such as doors, pop-up cover pillars, elevators, destructible grates, or crates—that can temporarily block a corridor or require vaulting or routing around.
_Avoid_: Dynamic actor, moving prop

**Sight Geometry**:
The subset of static PhysX geometry that blocks line-of-sight checks for target visibility and aiming.
_Avoid_: GEOM, view collision

**Clearance Field**:
A per-tile sparse 3D distance map storing distance from navigable space to the nearest Static World Collision surface, used for corridor centering and smooth corner repulsion.
_Avoid_: SDF, voxel map, grid

**PhysX Surface Graph**:
A compact per-Tile 3D walkable surface and air-bridge graph extracted from Static World Collision within Navigation Mesh elevation and room bounds, cached on disk and built asynchronously for unseen Tiles.
_Avoid_: Voxel navmesh, PhysX mesh, custom nav

**Tile Portal**:
A doorway or threshold connecting two adjacent Tiles whose elevation determines whether changing floors inside a multi-story Tile moves toward or away from the next room.
_Avoid_: Room exit, tile doorway, transition node

**Respawn Pit**:
An out-of-bounds drop volume that triggers Warframe's fade-to-black teleport reset, detected automatically from unexpected position jumps and persisted per Tile as an exclusion zone.
_Avoid_: Kill volume, void hole, reset trap

## Traversal & Control

**Parkour Link**:
A synthetic 3D traversal edge connecting two walkable surfaces via a Warframe maneuver (drop-down, balcony climb, window pass-through, or pit escape) where no standard walking edge exists.
_Avoid_: Jump edge, drop link, shortcut

**Traversal Portal**:
A 3D pass-through point—such as a window center, balcony lip, or door frame—that a maneuver aims through rather than aiming at the floor behind it.
_Avoid_: Opening, gap point, doorway waypoint

**Ballistic Arc Check**:
A forward 3D capsule sweep along a predicted maneuver trajectory against Static World Collision and Dynamic Obstacles before committing to a jump or roll.
_Avoid_: Corridor raycast, jump check

**Interactive Barrier**:
A passable obstruction on the route cleared by an action rather than a detour—such as a destructible vent grate (`Hatch`) broken by melee or fire, or a locked door or elevator triggered by an `[X]` console.
_Avoid_: Unblock target, breakable prop

**Camera Arbiter**:
The single controller owning mouse steering across navigation and combat aiming, applying angular smoothing, slew-rate limits, and blended handoff.
_Avoid_: Mouse mover, turn controller

**Movement Core**:
The single pure decision engine governing path following, obstacle avoidance, parkour execution, and camera steering, shared identically between live gameplay and offline simulation.
_Avoid_: Walk loop, tick logic, bot controller

**Maneuver Planner**:
The two-stage selector inside Movement Core that filters candidate Warframe maneuvers against physical clearance and upcoming turns, then picks the highest route-progress rate (`Δs / Δt`) among feasible options.
_Avoid_: Parkour ladder, action picker, maneuver scorer

**Maneuver Commitment**:
The explicit phase lock (`Grounded` → `Launching` → `Airborne` → `Recovery`) ensuring a chosen maneuver completes cleanly unless interrupted by a phase switch, unexpected Dynamic Obstacle, or combat aiming takeover.
_Avoid_: Action lock, parkour cooldown, timer latch

**Landing Slide**:
A timed crouch-slide triggered before or upon touchdown after a high drop to cancel Warframe's heavy-landing stagger while preserving forward momentum and steering freedom.
_Avoid_: Hard landing roll, drop crouch, fall cancel

## Route Lifecycle

**Static Route**:
An immutable world-space route built once to a fixed destination (extraction, console, container, medallion) that never rebuilds on a timer and recomputes only on explicit invalidation events.
_Avoid_: Cached path, locked route

**Dynamic Route**:
A route to a moving destination (capture target, live enemy) split into an immutable Committed Prefix ahead of the player and a lazily re-stitched Dynamic Tail.
_Avoid_: Live path, 10 Hz route

**Committed Prefix**:
The frozen leading corridor of a Dynamic Route through the player's current and immediate next room that does not shift under the player's feet while the destination remains ahead.
_Avoid_: Locked leg, sticky head

**Dynamic Tail**:
The trailing portion of a Dynamic Route that re-plans only when a moving destination drifts beyond a threshold or changes Tile, splicing onto an anchor waypoint ahead of the player.
_Avoid_: Tail path, target suffix

**Corridor Integrity Guard**:
The publication invariant verifying that every walking segment of a route passes 3D standing-capsule clearance against Static World Collision before the route is handed to Movement Core or drawn on the minimap.
_Avoid_: Wall check, visibility filter

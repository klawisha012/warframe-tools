# Warframe Tools — Navigation & Movement

Domain language for location sensing, 3D pathfinding, and Warframe movement automation.

## Mission timing

**Gameplay time** covers the interval from regaining control after landing to the start of the extraction cinematic in a successfully completed mission. It includes pursuit, interaction with the capture target, and travel to extraction.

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

**Visual Static Geometry**:
Non-trigger static PhysX level geometry outside Static World Collision and Sight Geometry—such as decorative props and query-only covers—kept in a separate visual layer so level rendering matches the in-game room without affecting navigation or aiming.
_Avoid_: Extra static, render mesh, decorative collision

**Wall Clearance**:
Horizontal distance from a walkable position to the nearest lateral **Static World Collision** surface within standing body height, ignoring floors and ceilings while preserving 3D openings such as doorways, windows, and vents.
_Avoid_: Clearance Field, SDF, voxel map, wall grid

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

**Off-Mesh Link**:
Any non-walking traversal connection between two walkable surfaces—including a **Parkour Link**, teleport, elevator, or **Interactive Barrier** passage—that cannot be shortcut by straight-line walking.
_Avoid_: Special edge, jump connection, link hack

**Parkour Link**:
A synthetic 3D **Off-Mesh Link** connecting a **Takeoff Point** to a landing surface via a ballistically verified Warframe maneuver chain (drop, Bullet Jump, Double Jump, Air Roll, or lateral-offset redirect) whose full flight trajectory clears **Static World Collision**.
_Avoid_: Jump edge, drop link, shortcut, portal link

**Takeoff Point**:
A walkable **Navigation Mesh** position—typically stepped back into open overhead clearance away from overhangs—from which a **Parkour Link** launches along a verified parabolic maneuver to its landing surface.
_Avoid_: Portal, launch box, jump trigger

**Ballistic Arc Check**:
A full-flight 3D capsule sweep along a predicted maneuver parabola (evaluating a yaw-by-pitch fan) that verifies physical clearance against Static World Collision and Dynamic Obstacles, forward progress within the route corridor (`cross_track_m`), and walkable floor below the landing point before committing to a Bullet Jump or roll.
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

**Locomotion Medium**:
The physical movement domain currently governing the player—Ground, Air, Water (Sharkwing), 3D Flight, or Operator—which selects the dedicated planner responsible for generating and gating candidate maneuvers.
_Avoid_: State bucket, movement mode switch, planner tab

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

**Hierarchical Pathfinding (HPA*)**:
Two-level macro routing over a **Tile** cluster graph connected by **Tile Portals**, producing a room-level corridor before local refinement.
_Avoid_: Macro graph, room A*, cluster cache

**Any-Angle Path (Lazy Theta*)**:
A continuous-heading surface route whose segments connect non-adjacent walkable points whenever line-of-sight clearance holds, stopping at **Off-Mesh Link** boundaries.
_Avoid_: Smoothed A*, string-pulled path, raw theta

**Flow Field**:
A local 3D steering and cost-to-go vector field over a **Tile** or bounded neighborhood combining navigation distance with **Wall Clearance** repulsion for constant-time direction queries.
_Avoid_: Potential field, heat map, steering grid

## Combat & Loadout

**Weapon Slot**:
One of the Warframe's three discrete weapon slots read from game state—Primary, Secondary, or Melee—determining which weapon profile and input action apply.
_Avoid_: Gun type, hand slot, equip index

**Loadout Policy**:
The user-configured set of allowed Weapon Slots and weapon presets governing which weapons the bot may fire, auto-swap to, or melee with in combat, with an emergency fallback when all allowed firearms are completely out of ammo and an explicit carve-out for breaking Interactive Barriers (`DestructibleGrate`) on the route.
_Avoid_: Weapon filter, slot lock, gear config

## Replay & Diagnostics

**Run Replay**:
A self-contained archive of a single autonomous bot run combining level geometry, route history, and the sequence of **Decision Frames** for frame-by-frame inspection and offline comparison.
_Avoid_: Recording, trace dump, log

**Decision Frame**:
A single **Movement Core** tick record capturing player state, chosen action, **Maneuver Planner** candidate evaluations and rejection reasons, **Camera Arbiter** ownership, combat or **Interactive Barrier** context, and the active route version.
_Avoid_: Tick log, trace sample, snapshot

**Counterfactual Rollout**:
An offline simulation of the current **Movement Core** over a **Run Replay**'s saved geometry starting from a chosen **Decision Frame**, overlaid against the recorded trajectory to compare past and current decisions.
_Avoid_: Ghost sim, re-sim, replay sim

**Mission Benchmark Rollout**:
An end-to-end multi-phase offline simulation of a **Run Replay** (`Start` → capture location → extraction, plus recorded capture/combat overhead) that re-plans routes with the current routing algorithm to evaluate total **Gameplay time** before live testing.
_Avoid_: Full sim, replay bench, offline run

**Sim-to-Real Gate**:
A baseline calibration check verifying that a **Mission Benchmark Rollout** on unmodified code matches the recorded **Run Replay**'s live **Gameplay time** within tolerance before offline optimization begins.
_Avoid_: Sim check, calibration check

**Stall Hotspot**:
A continuous non-kneeling, non-cutscene interval during a run where the player makes negligible forward progress, attributed to a specific **Tile** and dominant cause.
_Avoid_: Stuck window, slow spot, time hole

**Attach Gap**:
A temporary loss of game-process snapshot continuity during a **Run Replay** that recovers within the same mission without splitting the run into separate archives.
_Avoid_: Detach split, frame drop, reconnect pause

# Hybrid World Model (Navigation Mesh + Two-Layer PhysX)

Status: accepted

Location sensing combines the game's Navigation Mesh with a two-layer PhysX world representation instead of relying on Navigation Mesh heuristics alone or replacing it with pure PhysX voxelization. The Navigation Mesh provides fast, authoritative semantics for valid walkable floors (excluding out-of-bounds voids and reset pits), while Static World Collision from PhysX drives 3D clearance, obstacle avoidance, and synthetic Parkour Links (drops within the same connected component, balconies, windows, pit escapes) cached per Tile. A separate lightweight local Dynamic Obstacle layer around the player tracks movable colliders (doors, pop-up cover pillars, elevators, destructible grates, crates) without invalidating static tile caches.

## Considered Options

- **Pure PhysX 3D voxelization without Navigation Mesh**: maximum geometric freedom, but high cold-start cost across 40k+ shapes and fragile heuristics to distinguish valid floors from decorative trims or out-of-bounds reset volumes.
- **Incremental patches on the existing Navigation Mesh**: low upfront effort, but fundamentally blind to windows, unflagged balconies, dynamic pop-up obstacles, and volumetric body clearance.

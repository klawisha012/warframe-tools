# Single TAS-Only Core, Per-Medium Planners, and 20 Hz Maneuver Commitment

Status: accepted

The repository consolidates onto a single **Movement Core** (`wf_tas_core`) and four binaries (`warframe-tas`, `wf-dev`, `wf-replay`, `wf-tas-sim`), removing the legacy `warframe-overlay` and `wf-sim` binaries along with their `walk_core` / `walk` / `combat_core` / `input_arbiter` / `router` / `aim` / `dev_api` / `replay_analyze` modules. `wf-dev` targets `warframe-tas` (`127.0.0.1:17845`) directly, and `wf-replay` **Counterfactual Rollout** runs on `wf_tas_core::TasPlanner`.

To eliminate 60 Hz parkour chatter while keeping sub-frame responsiveness, `TasInputArbiter` remains at 250 Hz while `TasPlanner` runs at **20 Hz** (`50 ms`) with an explicit **Maneuver Commitment** state machine (`BulletJump` `0.38 s`, `GroundRoll` `0.42 s`, `AirRoll`/`GlideRoll` `0.35 s`, `Slide` `0.25 s`, `VoidSling` `0.30 s`, `Sprint` `0.12 s` debounce), interrupted only on **Locomotion Medium** change, clearance drop `< 0.25 m` / new **Dynamic Obstacle**, mission phase/goal change, or `stuck_escape`. Candidate generation and stability gates are split by **Locomotion Medium** under `wf_tas_core/src/planners/` (`ground.rs`, `air.rs`, `water_flight.rs`, `operator.rs`) sharing the single MPC trajectory evaluator, prioritizing collision-free corridors (`BulletJump` gated by 2-tick ground confirmation, `>= 0.45 m` clearance, `>= 6.5 m` forward arc, `< 45°` turn; `AirPlanner` prioritizing `LandingCancel` on `vy < -6.5 m/s` and blocking wall-directed `AirRoll`).

## Considered Options

- **Slow down the entire loop to 5–10 Hz without Maneuver Commitment**: reduces flicker, but degrades wall/door reaction latency and camera/combat tracking.
- **Keep both `warframe-overlay` and `warframe-tas` side-by-side**: preserves legacy tests, but doubles maintenance across `dev_api`, `rollout`, `wf-dev`, and documentation for a deprecated movement engine.
- **Separate independent evaluators per medium**: maximal decoupling, but duplicates physics simulation, clearance checking, and `AirField` cost-to-go scoring already unified in `plan_mpc`.

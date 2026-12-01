# Sim-First Mission Optimization via Mission Benchmark Rollouts

Status: superseded by ADR-0016

Performance optimization targeting `< 70 s` **Gameplay time** on Ukko runs as a two-loop workflow over recorded **Run Replays** before live game tuning. First, a headless **Mission Benchmark Rollout** (`wf-sim replay-bench`) simulates the full mission (`Start` → recorded capture location + recorded combat/kneel overhead → extraction) over the replay's saved `world.wfs` using the calibrated `PhysicsModel` and **Dynamic Obstacles**, defaulting to re-planning routes with the current routing algorithm (with an option to lock the recorded route to isolate **Movement Core** changes). Before accepting offline optimizations, a **Sim-to-Real Gate** checks baseline agreement between simulated and recorded **Gameplay time** on unmodified code. Each iteration saves a compact rollout artifact under `<replay_dir>/rollouts/<name>.json` containing re-planned routes, route metrics (`length`, `jumps`, `wall_clips`), simulated trajectory, and **Decision Frames** so `wf-replay` can render recorded vs. simulated routes and trajectories side by side in 2D and 3D. Every accepted iteration must pass the Optimization Gate (`wall_clips == 0`, `cam_accel_max <= 75 rad/s²`, `wf-sim regress` 100% pass, zero `stuck_timeout`), followed by live validation (`wf-dev bench ukko`) targeting median `< 70 s` across `>= 2/3` consecutive runs and `>= 22.5 m/s` net speed.

## Considered Options

- **Parameter-only `TuneParams` sweep without code changes**: fast to automate, but cannot double net speed (`12 m/s` → `~22.5 m/s`) while `39–51 s` per run are lost to `slow(<4 m/s)` and `stuck` episodes in routing and **Movement Core** logic.
- **Optimize exclusively on single-tile `.wfscene` dumps**: catches local geometry bugs, but misses macro route choices across rooms and cannot directly measure full-mission **Gameplay time** against the `< 70 s` bar.
- **Re-simulate only along the recorded `RouteSnapshot`**: isolates **Movement Core**, but hides how routing algorithm changes reshape the corridor and shorten total distance.

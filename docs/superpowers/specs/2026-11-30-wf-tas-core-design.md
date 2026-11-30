# Clean-Sheet 3D TAS Core Architecture (`wf_tas_core` + `warframe-tas`)

- **Date:** 2026-11-30
- **Status:** Revised after builder-check and ponytail-review (ready for ticketing & implementation)
- **Scope:** Clean-sheet rewrite of the navigation, movement, parkour, ability, and combat-execution core as a separate crate (`crates/wf_tas_core`) and standalone release binary (`warframe-tas.exe`), reusing the existing `egui` GUI design, transparent HUD overlay, read-only memory readers, `wf_nav` geometry/HPA primitives, scenarios, and `WFS2` `wf-replay` recording while leaving `warframe-overlay.exe` untouched.

---

## 1. Intent & Why

The existing bot in `warframe-tools` already reads nearly complete 3D world state from Warframe memory: static PhysX collision (`~19.4k` simulation shapes), `Sight Geometry`, `NavMesh`, procedural `TilePlacement` transforms (`tile_id`), `DynamicObstacle`s (doors, pop-up barriers, tall pillars, moving platforms), player position and camera matrix at 200+ Hz, vitals/energy/weapon state, and entity lists with head positions.

Despite having full 3D geometry, the current architecture hits a structural ceiling:
1. **2.5D floor path vs 3D aerial gameplay:** Global routing runs `A* + Funnel` on the walkable floor `NavMesh` (`navmesh.rs`, ~2.8k LOC) with isolated `ParkourLink` edges. Fast Warframe traversal happens predominantly in 3D air (cutting over pits, through upper windows, bouncing off pillars, Void Slinging across shafts, flying). Any true 3D shortcut violates the walking corridor (`arc_off_route`, `invalidation_off_corridor`, frequent route rebuilds).
2. **Heuristic explosion:** `walk_core.rs` (~4.5k LOC) layers dozens of interacting rule gates and recovery stages on top of the floor polyline. Adding full parkour chaining (`WallHop` charge resets, `GlideRoll`, `MeleeSlam`), Operator `Void Sling`, speed-frame abilities, and combat-while-moving causes combinatorial fragility.
3. **Serialized camera ownership:** Human-smoothed camera slewing (`<= 75 rad/s²`) forces movement and shooting to compete for the camera, stalling parkour during pursuit/aiming.

**Why rewrite from scratch:** Instead of patching `walk_core.rs`, we design for the maximum achievable speed and stability with full 3D geometry and honest external input: two-level 3D air planning (`HpaGraph` + local-tile 3D `AirField`), multi-mode kinodynamic MPC verified by exact PhysX `capsule_sweep`, game-frame-synchronized TAS camera multiplexing between movement impulses and shooting, and an optional second-stage per-tile RRT* shortcut cache.

---

## 2. Goals, Non-Goals, and Anti-Goals

### Goals
- **Maximum traversal speed:** Support the full Warframe movement arsenal — all universal parkour techniques, Operator `Void Sling`, speed-frame mobility abilities (`Titania`, `Wukong`, `Volt`, `Gauss`, `Nova`), and true 3D room shortcuts (upper vents, windows, shafts, wall-hop chains, portal lines).
- **Zero-slowdown integrated combat:** Fire weapons, break `DestructibleGrate` barriers, and melee targets mid-flight without braking or sacrificing parkour launch vectors.
- **Mathematical stability:** Zero wall-hits, zero thin-wall tunneling, zero stuck loops, zero heuristic recovery cascades; dynamic obstacles (closed doors, pop-up barriers, elevators, hazards, knockbacks, transport lag) handled smoothly by closed-loop 3D replanning.
- **Standalone release with familiar UI & `wf-replay`:** Ship as a separate release binary (`warframe-tas.exe`) copying the existing `egui` GUI design, transparent overlay, and `WFS2` `wf-replay` recording, keeping `warframe-overlay.exe` 100% intact.
- **Lean reuse & phased delivery:** Reuse proven `wf_nav` primitives (`Geometry`, `WorldClearance`, `HpaGraph`, `PhysicsModel`) and shared `replay.rs` without duplication; deliver Milestone 1 (core) end-to-end before layering Milestone 2 (5 frame ability wrappers + per-tile RRT* cache).

### Non-Goals
- **Human-like camera stealth / anti-spectator camouflage:** TAS-level 1-frame camera snaps and frame-tight timings are explicitly desired; `<= 75 rad/s²` camera acceleration limits do not apply to `warframe-tas`.
- **Memory writes or engine hooks:** Strictly read-only memory inspection + external Win32 `SendInput`. No teleports, speedhacks, or injected input hooks.
- **Rewriting memory readers, scenarios, `WorldClearance`, `HpaGraph`, or GUI from scratch:** Reuse the proven read-only readers (`reader.rs`, `vitals.rs`, `geometry.rs`, `names.rs`, `presets.rs`, `scenarios/`) and existing `wf_nav` spatial structures.
- **Legacy `HumanAssist` and `TuneParams` parity:** Drop manual-play `HumanAssist` aim mode and legacy `walk_core` tuning sliders from `warframe-tas.exe`.

### Anti-Goals (Failure even if technically working)
- **Importing `walk_core.rs` heuristics into the new core:** The new core must not degrade into a giant `if/else` ladder of tile-specific hacks.
- **Breaking or regressing `warframe-overlay.exe`:** Existing release binary and tests must continue to compile and pass untouched.
- **Unrecoverable blind spots on unseen tiles:** Relying solely on precomputed tile caches so an unseen tile stalls or falls back to walking.

---

## 3. Real-World Constraints

1. **Read-only memory + external `SendInput` only:** All actions execute through Win32 hardware AT Set 1 keyboard scan codes and relative mouse deltas (`SendInput`).
2. **Warframe input poll & game-frame handshake:**
   - **Keyboard poll floor (`>= 1.5–2` game frames):** Live 100 Hz telemetry (`input_arbiter.rs`) proved Warframe drops key edges shorter than one game frame (`Ctrl` 16 ms before `Space` failed 25% of Bullet Jumps; 12 ms `Shift` release dropped 43% of rolls). Keyboard phase overlaps must hold `clamp(1.6 * frame_dt_ms, 18 ms, 42 ms)` (auto-scaled from live `LIVE` camera matrix update cadence).
   - **Mouse frame-sync:** Relative mouse deltas apply on the next rendered game frame (8–16 ms at 60–120 FPS). Sending a flick and snap-back within the same game frame cancels both deltas. Therefore Free-Frame combat flicks must synchronize on observed `LIVE` camera matrix updates (`SendMouse(target)` → confirm `LIVE` updated & `err < 2°` → `Fire` 1 frame → `SendMouse(restore)` → confirm return).
3. **Transport / actuation lag (`~24–35 ms`):** Compensated via predictive forward state propagation (`state_now → state_at_actuation`) and velocity-scaled capsule clearance inflation (Tube-MPC margin).
4. **Available vs unmapped memory signals:**
   - *Available today (confirmed):* `player` & camera `matrix` at 200+ Hz (`LIVE`/`LIVE_PLAYER`), `in_operator: bool`, `hp`, `base_max_hp`, `shield`, `energy`, `dead` (derived via `hp <= 0`), `active_slot`, `clip_size`, `ammo_in_clip`, `reserve_ammo`, `objects` (with `head`), `catalog`, `PhysX` static/sight/dynamic shapes, `NavMesh`, `TilePlacement` (`tile_id`, `matrix`, `inv_matrix`).
   - *Not yet mapped in memory:* Operator Void Sling energy pool, active toggle/duration ability state (`Titania [4]`, `Wukong [2]`, `Volt [2]`, `Gauss [1]`), Warframe archetype ID.
   - *Design rule:* Track Operator energy and ability state via **internal state modeling + physical desync observer** verified against live `in_operator`, `energy`, and `vel.y` deltas, with explicit `MovementProfile` selection and optional build parameters in GUI.
5. **Respawn pits and unskippable animations:** Keep automatic teleport-jump `RespawnPit` detection persisted per `tile_id`. Capture `[X]` kneel (~6.4 s), revive hold (`2.2 s`), and Liset extraction cutscene are handled cleanly without false stuck triggers.

---

## 4. Approaches Considered

| Approach | Summary | Trade-offs | Verdict |
|---|---|---|---|
| **1. Real-Time 3D AirField + Hybrid Kinodynamic MPC** | Macro `HpaGraph` + local-tile 3D `AirField` `V(x)` + real-time 50–100 Hz beam-search MPC verified by exact PhysX `capsule_sweep` + game-frame-synced TAS camera multiplexer. | Works on any unseen tile on frame 1; naturally handles dynamic obstacles, lag, and knockbacks; 100% deterministic & debuggable. Limited by 1.5–2.5 s lookahead — can miss clever room-wide multi-bounce shortcuts. | **Core foundation (Milestone 1)** |
| **2. Per-Tile Offline Kinodynamic Roadmap + Live Tracking MPC** | Exploit reusable `Tile` templates (`tile_id`): offline/background Kinodynamic RRT* solves globally optimal `Portal → Portal` TAS trajectories per `(tile_id, profile)` and caches them on disk; live tracker follows cached 3D tubes. | Highest absolute room-scale speed ceiling + minimal live CPU. Cannot handle unseen tiles or dynamically blocked shortcuts without a real-time fallback; cache invalidation adds complexity. | **Second layer (Milestone 2)** |
| **3. Offline-Trained RL Policy (TD-MPC2 / PPO) + Safety Shield** | Train a neural policy on `WFS2` PhysX scenes + `PhysicsModel`, gated by a deterministic capsule-sweep shield. | Fast inference (`< 0.3 ms`), but brittle sim-to-real gap, poor debuggability, and retraining cost per frame/mod setup. | **Rejected** |

### Selected Approach: **Phased Hybrid (Milestone 1: Approach 1 Core → Milestone 2: Frame Wrappers + Approach 2 Per-Tile Cache)**
- **Milestone 1** proves the entire clean-sheet stack end-to-end on real Ukko runs (`HpaGraph` + local-tile 3D `AirField` + Kinodynamic MPC for `UniversalParkour`, `OperatorParkour`, and generic `Flight3D` + game-frame-synced TAS Combat Multiplexer + GUI + `wf-replay`).
- **Milestone 2** adds the 5 speed-frame ability wrappers (`TitaniaFlight`, `WukongCloud`, `VoltSpeed`, `GaussRush`, `NovaPortal`) with physical desync recovery and the Layer 3 Per-`tile_hash` RRT* Shortcut Cache on top of the verified Milestone 1 core.

---

## 5. System Architecture

```text
┌────────────────────────────────────────────────────────────────────────────┐
│ Read-Only Memory & World Feed (reused from rust_overlay + wf_nav)          │
│ LIVE player+matrix (200+ Hz) | PhysX BVH + WorldClearance + HPA | Vitals   │
└───────────────────┬────────────────────────────────────┬───────────────────┘
                    ▼                                    ▼
┌─────────────────────────────────────┐  ┌───────────────────────────────────┐
│ Layer 1: Two-Level 3D Cost-to-Go    │◄─┤ Layer 3 (M2): Per-Tile RRT* Cache │
│ • Macro: wf_nav::hpa::HpaGraph      │  │ • Auto .tilegeom capture on live  │
│ • Local: Current-Tile 3D AirField   │  │ • Offline/BG RRT* Portal→Portal   │
│ • Exact PhysX capsule_sweep + Dyn   │  │ • Disk cache: (tile_id, profile)  │
└───────────────────┬─────────────────┘  └───────────────┬───────────────────┘
                    ▼                                    ▼
┌────────────────────────────────────────────────────────────────────────────┐
│ Layer 2: Multi-Mode Physics + Real-Time Hybrid Kinodynamic MPC (50–100 Hz) │
│ • Unified AgentState (Parkour | OperatorSling | Flight3D | Speed | Portal) │
│ • Bounded EMA speed_scale calibrator + Physical Desync Observer            │
│ • Receding-Horizon Beam Search (1.5–2.5 s, < 2 ms, Tube-MPC lag margin)    │
└───────────────────┬────────────────────────────────────────────────────────┘
                    ▼
┌────────────────────────────────────────────────────────────────────────────┐
│ Layer 4: 250 Hz Game-Frame-Synced TAS Camera & Combat Multiplexer          │
│ • Impulse Frames (BJ/Sling/WallHop/Slam/Wormhole) -> Movement owns camera  │
│ • Free Frames (>90% ticks) -> LIVE-synced 1-frame snap to Target / Grate   │
│ • Online px_per_rad calibrator + Frame-safe Keyboard Sequencer             │
└────────────────────────────────────────────────────────────────────────────┘
```

### 5.1 Workspace, Shared Prefactor & Release Packaging
- **Zero-duplication prefactor (touching ~40 lines, zero behavior change in `warframe-overlay`):**
  - Extract the 3 plain POD telemetry structs `ArcProbe`, `ManeuverCandidate`, and `InteractiveBarrier` out of `walk_core.rs` into `wf_nav` (and re-export them in `walk_core.rs`). This decouples `replay.rs` (`WFS2` Run Replay writer/reader) from `walk_core.rs` so both `warframe-overlay.exe` and `warframe-tas.exe` share `replay.rs` directly with zero copy-paste.
- **New library crate:** `wf_tools/rust_overlay/crates/wf_tas_core` — zero dependencies on `walk_core.rs`, `router.rs`, `walk.rs`, `aim.rs`, or `combat_core.rs`. Reuses `wf_nav::physx::{Geometry, WorldClearance, DynamicObstacle, Capsule}`, `wf_nav::hpa::HpaGraph`, `wf_nav::physics::PhysicsModel`, and `wf_nav::TilePlacement`.
- **New standalone binary:** `warframe-tas` (`[[bin]] name = "warframe-tas"` in `wf_tools/rust_overlay/Cargo.toml`, built via `cargo build --release --bin warframe-tas` → `warframe-tas.exe`).
  - Copies the existing `eframe`/`egui` GUI layout, tabs (`Объекты`, `Маршрут`, `Автоход`, `Прицел`, `Снаряжение`), transparent click-through HUD overlay, hotkeys (`F8`/`End`), and Lua object drawing.
  - **Clean thin shell:** Drops `HumanAssist` and legacy `TuneParams`. Exposes only the minimal `wf-dev bench` HTTP subset (`ping`, `state`, `input`, `run`, `trace/summary`, `ctrl`, `cancel`) on a configurable port (with optional `--port` / `--profile` flags in `wf-dev`).
  - **`wf-replay` (`WFS2`) integration:** Records `wf-replay`-compatible `WFS2` `Run Replay` archives on every live run, mapping the winning MPC 3D trajectory, active `MoveMode`, `Camera Owner`, and candidate probes into `DecisionFrame` / `ArcProbe`.
- **Offline benchmark & baker CLI (`wf-tas-sim`):**
  - `wf-tas-sim bench <replays_dir>` (M1): Runs Layer 1+2 directly on existing `WFS2` replays (`start → stop`, traversal-only with synthetic regenerating energy for `OperatorParkour` and `Flight3D`).
  - `wf-tas-sim bake <tiles_dir>` (M2): Runs Layer 3 offline Kinodynamic RRT* against `.tilegeom` tile-local snapshots captured by `warframe-tas.exe` during live runs.

### 5.2 Layer 1 — Two-Level 3D Cost-to-Go & Exact PhysX Collision

1. **Collision & Clearance (Zero New Voxel Format — Zero Tunneling):**
   - **Soft clearance & rough pre-filter:** Reuses existing per-tile `wf_nav::physx::WorldClearance` (`O(1)` wall-distance lookup for soft repulsion scoring and pruning obviously blocked branches).
   - **Exact collision & surface normals:** Every candidate trajectory step (and every `WallHop` / `VoidSling` / `Nova Wormhole` ray) is verified with exact **`Geometry::capsule_sweep`** and **`Geometry::raycast_normal`** on the existing iterative PhysX BVH, plus analytical checks against live `DynamicObstacle`s. This completely eliminates thin-wall/railing/doorframe tunneling even at `30+ m/s` (`1.5 m` steps).
   - *(Note: benchmark `capsule_sweep` throughput on 150–250 branches in release during M1 spike; use `WorldClearance` sphere-skip when `clearance > step_len + r_eff` so open-air segments skip BVH sweeps entirely!)*

2. **Two-Level 3D Cost-to-Go `V(x)` (Sub-Millisecond Even on 1,800 m Missions):**
   - **Level 1 — Macro Tile Routing (`wf_nav::hpa::HpaGraph`, `< 0.2 ms`):** Finds the room-to-room `TilePortal` sequence from the player's current `Tile` to the goal's `Tile` (reusing existing HPA* + portal connectivity).
   - **Level 2 — Local-Tile 3D `AirField` (`< 1.0 ms`):** Flood-fills a bounded 3D open-air grid **only inside the current `Tile` (+ next portal margin, ~35–45 m box, `1.5 m` cell step → ~10k cells)** backwards from the next `TilePortal` (or active target when in the same tile).
   - **Profile-aware edge cost:**
     - Open 3D air: scaled by profile air speed (`~18 m/s` parkour, `~30 m/s` Operator Sling, `~35 m/s` Flight3D).
     - Upward climb without wall/flight: higher penalty under `UniversalParkour` unless within BJ/DJ/WallHop reach or near a climbable wall; cheap under `OperatorSling` / `Flight3D` / `NovaPortal`.
     - Tight openings (vents, upper windows, railings): traversable whenever `capsule_sweep` clears — automatically beating longer floor stairs.
   - **Dynamic & Semantic Overlay:**
     - `DoorLeaf`: traversable with expected open delay (`~0.6 s`); sustained closed state (`< 2.5 m` for `> 1.8 s`) flips to solid + console seek.
     - `PopUpBarrier` / `TallPillar`: exact OBB/capsule analytical check; low barriers (`<= 2.2 m`) naturally allow 3D air overflight.
     - `DestructibleGrate`: `0.05 s` passable cost in `AirField`; Layer 4 auto-breaks on approach within `15 m` with `Sight Geometry` LOS.
     - `MovingPlatform`, `ForceHazard`, `RespawnPit`: shaft gate / high-penalty / hard exclusion AABBs persisted per `tile_id`.

### 5.3 Layer 2 — Unified Multi-Mode Physics, EMA Calibrator & Hybrid Kinodynamic MPC

1. **Unified Agent State (`AgentState`):**
   ```text
   AgentState {
       pos: [f32; 3],
       vel: [f32; 3],
       mode: MoveMode,          // ParkourGround | ParkourAir | WallLatch | OperatorSling | Flight3D | SpeedSprint
       grounded: bool,
       air_jumps: u8,           // 1 in air; reset to 1 on ground OR WallHop contact
       air_roll_ok: bool,       // true; reset on ground OR WallHop contact
       wall_hop_cd_s: f32,
       sling_energy: f32,       // 0.0..100.0 (internal model + regen, synced on live sling)
       frame_energy: f32,       // synced directly from LIVE_VITALS.energy
       buff_remaining_s: f32,   // tracked for Volt/Gauss/Wukong/Titania
       transference_cd_s: f32,  // cooldown between [5] toggles
       action_lock_s: f32,      // remaining uninterruptible cast/roll window
   }
   ```

2. **Movement Profiles (`MovementProfile` — Phased Delivery):**
   - **Milestone 1 (Core Profiles):**
     - `UniversalParkour`: Full Warframe parkour only (zero energy/ability assumptions).
     - `OperatorParkour`: Full parkour + Transference `[5]` + `VoidSling` chains (verified via `in_operator` in memory).
     - `Flight3D` (generic 6-DOF flight mode, ready for Titania/Wukong wrapping in M2 and benchmarkable in `wf-tas-sim` immediately).
   - **Milestone 2 (Frame-Specific Ability Wrappers — optional per-profile GUI build params with defaults):**
     - `TitaniaFlight` (`[4]` Razorwing, `titania_energy_min = 35.0`, smaller flight capsule).
     - `WukongCloud` (`[2]` Cloud Walker, `cloud_duration_s = 2.0`, ghost flight ignoring lasers/barriers, auto-recast).
     - `VoltSpeed` (`[2]` Speed, `speed_duration_s = 10.0`, scaled ground/slide/roll + parkour/Sling).
     - `GaussRush` (`[1]` Mach Rush, `gauss_hold_rush = true`, straight-corridor sprint burst + parkour/Sling).
     - `NovaPortal` (`[3]` Wormhole, `wormhole_range_m = 50.0`, long 3D LOS `raycast_normal` portal teleports).

3. **Physical Desync Observer (Hard Recovery Invariant for Unmapped Toggle Abilities):**
   - `in_operator` and `energy` are read from memory, but toggle states (`Titania [4]`, `Wukong [2]`) are not.
   - **Flight desync guard:** If `mode == Flight3D` and gravity pulls `vel.y < -3.0 m/s` for `> 150 ms` while `Space` is held (or `frame_energy` stops draining in Razorwing), immediately reset `mode = ParkourAir` and allow normal parkour/recast.
   - **Interact `[X]` guard:** Before interacting with a downed Capture target or console, force `!in_operator` (press `[5]` if needed) and confirm `grounded`; if `TitaniaFlight` is hovering (`!grounded && |vel.y| < 0.5`), toggle `[4]` and wait for `grounded` before pressing `[X]`.

4. **Atomic Motion Primitives (Extending `wf_nav::physics::PhysicsModel`):**
   - **Universal Parkour:** `Sprint(dir)`, `Slide(dir)` / `LandingSlideCancel`, `GroundRoll(dir)`, `BulletJump(yaw, pitch)`, `GlideRoll(yaw)`, `AirRoll(yaw)`, `DoubleJump(dir)`, `BrakeDoubleJump`, `AimGlide(dir)`, `WallHop(surface_normal, exit_yaw)` (resets `air_jumps` & `air_roll_ok`!), `MeleeSlam(dir)`.
   - **Operator:** `TransferenceToggle [5]`, `VoidSling(yaw, pitch, charge_s)`.
   - **Speed-Frame:** `FlightThrust3D(vel_dir, boost)`, `AbilityCast(slot)`, `WormholeAimCast(target_3d)`.

5. **Simple Bounded EMA `speed_scale` Calibrator (~15 lines, replacing RLS):**
   - Tracks a single bounded multiplier `speed_scale ∈ [0.7, 2.5]` updated via exponential moving average (`α = 0.08`) **only** during confirmed collision-free straight flight/sprint segments (`clearance > 1.2 m`, `> 200 ms` after impulse, no door/wall contact). Adapts cleanly to Parkour Velocity mods and squad buffs with zero risk of fitting wall-hits or diverging.

6. **Real-Time Hybrid Kinodynamic MPC (50–100 Hz background worker):**
   - Propagates `(pos, vel)` forward by `τ_lag` (~28–32 ms) before branching.
   - Beam Search (`depth = 3–4`, `horizon = 1.5–2.5 s`, `K = 16–24`, ~150–250 trajectories, `< 2 ms` budget).
   - Tube-MPC safety radius `r_eff = r_capsule + clamp(|v| * τ_lag, 0.05, 0.35)`. Uses `WorldClearance` sphere-skip for open-air fast paths and exact `Geometry::capsule_sweep` whenever `clearance <= step_len + r_eff`.
   - Minimizes `J = t_horizon + V_local(x_end) + w_clear * ∫ max(0, r_comfort - clearance(x)) dt + w_energy * Δenergy + w_switch * mode_switch_penalty` with first-step hysteresis.
   - Zero-heuristic recovery: displacement/knockback/dynamic block simply replans from current state on the next tick. Lightweight state gates handle only non-locomotion game rules: dead revive (`hp <= 0` → hold `[X]` 2.2 s), Capture `[X]` interact, locked door/elevator `[X]` console, and extraction cutscene idle.

### 5.4 Layer 3 (Milestone 2) — Persistent Per-`tile_hash` Kinodynamic Shortcut Cache

- **Key:** `(tile_id: String, profile_family: ProfileFamily)` (`Parkour`, `OperatorSling`, `Flight3D`, `NovaPortal`).
- **Capture & Baking:**
  1. `warframe-tas.exe` automatically saves tile-local static geometry + `TilePortal` anchors for unseen `tile_id`s to `%LOCALAPPDATA%\warframe-tas\tiles\<tile_id>.tilegeom`.
  2. Offline `wf-tas-sim bake <tiles_dir>` (and low-priority live background jobs) run Kinodynamic RRT* / SST verified by exact PhysX `capsule_sweep` to discover multi-bounce `WallHop` chains, ceiling-vent `VoidSling` threads, and `Nova Wormhole` pairs, persisted to `%LOCALAPPDATA%\warframe-tas\shortcuts\`.
- **Runtime Integration:** Cached shortcuts inject as virtual fast edges into the local tile's `AirField` `V(x)` and appear as a privileged candidate branch in MPC; any dynamic obstruction or tube exit falls back instantly to pure Layer 2 MPC.

### 5.5 Layer 4 — 250 Hz Game-Frame-Synced TAS Camera & Combat Multiplexer (`TasInputArbiter`)

1. **Impulse-Frame vs Free-Frame Camera Ownership (with `LIVE` Frame Handshake):**
   - **Impulse Frames** (Movement owns camera): launch window (`~1–2` game frames before + during trigger) of `BulletJump`, `VoidSling`, `WallHop`, `MeleeSlam`, `WormholeCast`, or tight `Flight3D` turns.
   - **Free Frames** (>90% of ticks): Combat may take the camera **only** when the next Impulse Frame is `>= 2` game frames away and target angular offset `<= 120°`.
   - **Game-frame handshake (prevents same-frame delta cancellation):**
     1. Emit `SendInput` relative mouse delta `(dx, dy)` to target (`Capture` target, hostile enemy `head`, or `DestructibleGrate` within 15 m).
     2. Wait for the next observed **`LIVE` camera matrix update** confirming angular error `< 2.0°` (timeout after 2 game frames → abort shot).
     3. Fire 1 game frame (`HitscanSemi` / `Auto` / `Burst` / `Charge`) or `Melee [E]` if `< 2.6 m`.
     4. Emit `SendInput` restore delta back to movement vector and confirm on `LIVE` before any Impulse Frame fires.
   - **Ground WASD basis rotation:** Whenever aiming off-route on the ground, project desired world velocity onto the actual current camera basis `(cam_forward, cam_right)` so `WASD` keeps moving straight along the route.

2. **Online `px_per_rad` Calibration & Frame-Safe Keyboard Sequencer:**
   - Self-calibrates `px_per_rad_x / px_per_rad_y` from observed `(sent_dx, sent_dy) → actual Δ(yaw, pitch)` in `LIVE` camera matrix (bounded sanity clamp).
   - Tracks `frame_dt_ms` from `LIVE` matrix update timestamps (clamped `[6 ms, 25 ms]`) and enforces `phase_ms = clamp(1.6 * frame_dt_ms, 18 ms, 42 ms)` for multi-key combos (`Ctrl→Space`, `RMB→Ctrl+Shift`, `[5]`, `1..4`).

3. **Integrated Combat Evaluator (`TasCombat`):**
   - Raycasts `Sight Geometry` at 50–100 Hz against `Loadout Policy` (reusing GUI weapon config):
     - Priority 1: `DestructibleGrate` blocking the next 15 m of trajectory.
     - Priority 2: Alive `Capture` target in weapon range + LOS.
     - Priority 3: `Exterminate` / hostile targets in weapon range + LOS (lead by `vel * dist / proj_speed`, prefer `head`).
   - **Non-weapon mode rule (`Operator` / `WukongCloud`):** Ignore non-objective trash mobs to preserve speed; drop back to Warframe weapons only for mission targets (`Capture` / `Exterminate`) and `DestructibleGrate` obstacles.
   - Handles `[R]` reload during Free Frames / between rooms and `[F]` swap on empty clip+reserve.

### 5.6 GUI & Telemetry (`warframe-tas.exe`)
- Copies existing `egui` layout & tabs (`Объекты`, `Маршрут`, `Автоход`, `Прицел`, `Снаряжение`), transparent click-through HUD overlay, hotkeys (`F8`/`End`), and Lua object drawing.
- Adds in `Автоход` / `Маршрут`: `MovementProfile` selector + optional per-profile build params (M2), `Use Per-Tile Shortcut Cache` toggle (M2), live telemetry (`MoveMode`, `MPC ms` / branches, `speed_scale`, `px_per_rad`, `Camera Owner`, `cur/avg/max m/s`), and 3D HUD overlay of the winning MPC trajectory + active combat snap flash.

---

## 6. Design Calls & What Is Left to the Builder

### Decided by User
- Clean-sheet maximum-possible rewrite (`crates/wf_tas_core` + separate release binary `warframe-tas.exe`), keeping `warframe-overlay.exe` untouched.
- Read-only memory + honest external input at TAS level (1-frame camera snaps, 1-tick timings).
- Full arsenal: all 7 `MovementProfile`s + integrated mid-flight shooting.
- Hybrid architecture (Real-Time 3D MPC core + Per-`tile_hash` Shortcut Cache second layer), phased cleanly via Milestone 1 → Milestone 2.
- Copy existing GUI design + integrate `wf-replay` (`WFS2`) recording; drop `HumanAssist` and legacy `TuneParams`.

### Engineering Calls Applied (from Builder-Check + Ponytail-Review)
- **Reuse `WorldClearance` + exact `Geometry::capsule_sweep` / `raycast_normal`** instead of building a new `Sparse 8³ ESDF` (zero thin-wall tunneling, ~1,500 LOC saved).
- **Two-level `HpaGraph` + Local-Tile 3D `AirField` (`~35–45 m` box, `1.5 m` step)** instead of mission-wide 3D voxel flood (`< 1 ms` replan on moving targets).
- **`LIVE`-matrix-synchronized TAS combat flicks** (prevents same-frame `SendInput` delta cancellation).
- **Phased delivery:** Milestone 1 ships full core (`UniversalParkour` + `OperatorParkour` + generic `Flight3D` + TAS combat + GUI + `wf-replay` + `wf-tas-sim bench`); Milestone 2 adds 5 frame wrappers + physical desync observer + Layer 3 RRT* tile cache.
- **POD extraction prefactor:** Move `ArcProbe`, `ManeuverCandidate`, `InteractiveBarrier` (~40 lines) into `wf_nav` so `replay.rs` is shared without touching `warframe-overlay` behavior or duplicating 1.4k lines.
- **Bounded EMA `speed_scale` (~15 lines)** instead of multi-parameter RLS.
- **Non-weapon mode combat rule:** In `Operator` / `WukongCloud`, drop to Warframe weapons only for mission objectives (`Capture` / `Exterminate`) and `DestructibleGrate`.

### Left to the Builder
- Exact binary serialization format for `.tilegeom` and `.shortcuts` cache files (M2).
- Exact MPC objective weights (`w_clear`, `w_energy`, `w_switch`, hysteresis) tuned on `wf-tas-sim bench`.
- Exact internal module layout inside `crates/wf_tas_core` and thin shared-lib extraction between `warframe-overlay` and `warframe-tas`.

---

## 7. Verification & Acceptance Criteria

1. **Zero regression on legacy bot:** `cargo test --workspace` and `cargo build --release --bin warframe-overlay` pass cleanly.
2. **Standalone release builds cleanly:** `cargo build --release --bin warframe-tas` compiles with zero warnings and launches with familiar GUI + transparent HUD + `WFS2` `wf-replay` recording.
3. **Unit & physics verification (`crates/wf_tas_core`):**
   - `capsule_sweep` + `WorldClearance` sphere-skip equivalence test + `< 2 ms` release benchmark on 150–250 MPC branches.
   - Local-tile 3D `AirField` `< 1 ms` benchmark & 3D shortcut test (upper window / balcony beats floor stairs).
   - Multi-mode physics tests (`WallHop` charge reset, `GlideRoll`, `VoidSling`, `Flight3D`, physical desync observer, EMA `speed_scale` ignores wall-hits).
   - `TasInputArbiter` tests (`LIVE`-matrix handshake prevents same-frame flick cancellation, Impulse-Frame preemption, ground WASD basis rotation, frame-safe key phase overlap).
4. **Offline `WFS2` Benchmark (`wf-tas-sim bench`):** Zero crashes, zero stuck timeouts, zero wall-hits across saved Ukko `WFS2` replays for `UniversalParkour`, `OperatorParkour`, and `Flight3D`.
5. **Live Verification (`wf-dev bench ukko`):** Consecutive live mission completions on `warframe-tas.exe` with `wall_hits == 0`, `stuck_timeout == 0`, working mid-flight shooting + Capture `[X]`, and `WFS2` replays opening cleanly in `wf-replay`.

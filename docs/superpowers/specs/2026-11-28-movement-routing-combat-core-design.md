# Design: Unified Zero-Collision Movement, Routing, Parkour & Combat Core

Date: 2026-11-28  
Status: Ready for User Approval (builder check completed)  
Scope: `wf_tools/rust_overlay` (`nav.rs`, `router.rs`, `walk_core.rs`, `walk.rs`, `aim.rs`, `reader.rs`, `geometry.rs`, `wf_sim.rs`)

---

## 1. Intent & Why Now

The current overlay already has strong foundations (ADR-0001 through ADR-0007): a hybrid `Navigation Mesh` + two-layer PhysX world model, per-tile disk-cached `Clearance Field` (`WFC1`) and `PhysX Surface Graph` (`WFS2`), `Camera Arbiter`, `Static`/`Dynamic` route lifecycle, and `wf-sim` offline simulation. On clean Ukko seeds, net gameplay already reaches `69.6 s`.

However, multi-run consecutive tests (`hypotheses.md` §10) reveal a ceiling: across 4–5 consecutive Void layouts, runs still produce `85–229 s`, `stuck_timeout`, up to `67` backtracks, `2–7` route wall clips, key-combo misfires, and combat-vs-navigation camera fights. Code inspection identifies **four structural root causes**:

1. **Split-brain control (`walk.rs` vs `walk_core.rs`):** Despite ADR-0002, `walk.rs` (1,890 lines) still owns `LockedLeg`, `stuck`/`no_progress`, `dead_end`, `Backtrack`, `Breadcrumbs`, `UnblockTarget`, revive, and blocking `thread::sleep` calls (`35–2200 ms`). None of that failure-recovery loop runs in `wf-sim`.
2. **Post-hoc wall patching instead of clearance-by-construction:** `Clearance Field` is already computed per tile, yet `nav.rs` does not factor clearance into graph edge weights, `funnel()` pulls paths tight onto sharp wall vertices, and `WalkEngine::tick` does not receive `WorldClearance` at all. `avoid_obstacles` uses planar 2D rays at a single height (`+1.0 m`), missing sloped ceilings, overhangs, knees, and `t=0` wall contacts.
3. **Competing route locks, competing camera arbiters, and 50 Hz input jitter:** Route retention is duplicated across `router.rs` (`State.cached_route` + `settle_first`) and `walk.rs` (`LockedLeg`). Camera steering runs two separate `CameraArbiter` instances in `aim.rs` (100 Hz) and `walk.rs` (50 Hz), which fight during combat handoffs (`H8.8`). `KeyPulseQueue` is quantized to 20 ms ticks (50 Hz + Windows timer jitter) and stalls during blocking sleeps.
4. **Screen-bound reactive aiming without prediction or vitals:** `aim.rs` rejects any enemy outside the current screen (`behind_cam` / `off_screen`), aims at stale 20 Hz positions with zero velocity lead, uses a fixed `30 px` fire radius regardless of distance, uses a blocking `25 ms` sleep pulse for LMB, and hard-cancels parkour (`AirRoll` / `BJ`) whenever aiming activates. Meanwhile, confirmed read-only memory chains in `docs/Warframe_anticheat_analysis.md` (HP, shield, energy, reserve ammo) are not wired into `reader.rs`, and the remaining chains (`ammo_in_clip`, active weapon channel, `TennoAvatar+0x518`) have not been live-verified on the player avatar.

The user's goal is a unified, production-grade core where the bot:
- **never collides with anything** (zero static/dynamic wall hits, zero clip segments, deterministic recovery),
- **executes Warframe key combinations cleanly** (full parkour grammar, zero dropped/stuck keys, zero blocking sleeps), and
- **shoots accurately across weapon types** (universal smooth profile: Primary/Secondary profiles + `[F]` swap when dry, off-screen target acquisition in autonomous runs, preserved manual `F7` aim-assist when playing by hand, parkour-integrated combat, human-smooth camera limits).

---

## 2. Goals, Non-Goals & Anti-Goals

### Goals (Verifiable Success Criteria)
- **Zero-collision routing & movement:**
  - `wf-dev route --audit` reports `0` walking-segment clips across normal tiles (including departure from the player's current position).
  - Live benchmark acceptance: 5 consecutive Ukko runs complete (`stop_reason == "mission_complete"`, `stuck_timeout == 0`) with `wall_hits == 0` and `backtracks <= 1` per run; full recovery/backtrack behavior is reproducible and regression-tested inside `wf-sim`.
- **Precision key combinations & full parkour grammar:**
  - Zero `thread::sleep` calls on any control, combat, or input thread.
  - Key pulses (`Ctrl+Space`, `Shift`/Roll, `Slide`, `Aim Glide`, `Wall Hop`, `Double Jump`, `Melee [E]`, `Interact [X]`, `Reload [R]`, `Weapon Swap [F]`, `Revive hold`) dispatched from a single 250 Hz (`4 ms`) `InputArbiter` with zero dropped/stuck keys and no `Shift` sprint stutter on roll.
  - Parkour maneuvers validate both the 3D capsule arc and the post-landing clearance before launch.
- **Universal smooth combat & preserved manual aim-assist:**
  - Supports separate `Primary` and `Secondary` `WeaponProfile`s (`Auto`, `Semi`, `Burst`, `Beam`, `Charge`, `AoE`) with distance-scaled angular fire gates, target velocity tracking, projectile travel-time lead, safe `muzzle_clear` / AoE blast clearance, auto-reload `[R]`, and auto-swap `[F]` when the active weapon is completely dry (falling back to melee `[E]` if both are dry).
  - **Two explicit combat modes:**
    - `HumanAssist` (`F7` Aim ON, `F6` Walk OFF): strictly on-screen visible targets, smooth mouse assist coexisting with human input, zero unsolicited 360° flips, `RMB` Aim Glide, `[R]`, `[F]`, or `[E]`.
    - `Autonomous` (`F6` Walk ON, `F7` Aim ON): full 360° priority target acquisition, `AimGlide` mid-air shooting, auto-reload/swap/melee, while ignoring hallway mobs during Capture transit for speed.
- **Unified smooth camera:**
  - Exactly one `CameraArbiter` instance owns all mouse movement, maintaining `cam_accel_max <= 75 rad/s²` (soft target `<= 66 rad/s²`) across navigation, critical parkour, and combat transitions.
- **Verified read-only vitals & safe fallback:**
  - Wire already-confirmed chains (`HP`, `shield`, `energy`, `reserve_ammo`) immediately in Stage 3A; run an explicit short read-only verification probe for `ammo_in_clip` (`0x140DB40F0`), active weapon `channel` (`0x140BFBC30`), and `TennoAvatar+0x518` before gating automatic `[R]` / `[F]` / instant revive on them, preserving clean fallbacks when unverified or delegated.

### Non-Goals
- Memory writes, DLL injection, hooking, or calling in-game functions.
- Warframe ability macros (`1`–`4` casting logic) or build-specific combat scripting (energy telemetry is read and exposed, but ability usage is out of scope).
- Orbiter navigation, Star Chart mission relaunching, or cinematic skipping (`dev_api/cinematics.rs` is separate).
- Replacing `Navigation Mesh` with pure PhysX voxelization.
- Reverse-engineering per-weapon internal projectile-speed tables from game archives (weapon ballistics come from declarative Primary/Secondary `WeaponProfile` presets + live slot/ammo telemetry).

### Anti-Goals (Failure Even If Technically Working)
- Robotic/snappy aimbot camera flicks exceeding `75 rad/s²` or discontinuous mouse jumps.
- Hijacking human controls (mouse flips, unsolicited `RMB`/`[R]`/`[F]`/`[E]`) when `Walk` (`F6`) is OFF and only `Aim` (`F7`) is ON.
- Shipping unverified clip/slot offsets that cause `[R]` reload spam (e.g., `0`-clip bows) or premature revive holds during bleedout.
- Degrading cold mission start beyond `150 ms` or breaking existing `WFC1`/`WFS2` cache compatibility without clean versioning.
- Leaving recovery, backtrack, or combat decision logic untestable outside a live Warframe process.

---

## 3. Hard Constraints

- **Read-only memory & Win32 input only:** `OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ)` with SHA-256 build verification (`reader.rs`); all actuation via Win32 `SendInput`, strictly gated on `game_focused(pid)`.
- **Preserve accepted ADRs:** Build on ADR-0001 through ADR-0007 (`Hybrid World Model`, `Unified Movement Core`, `Clearance Field`, `Camera Arbiter`, `Two-Mode Route Lifecycle`, `PhysX Surface Graph`, `Maneuver Planner`). Supersede only the implementation gaps where `walk.rs` / `aim.rs` diverged from those ADRs.
- **Graceful offset degradation:** Every memory chain in `reader.rs` must verify vtable, owner pointer, and XOR shadow check; if unavailable, unverified, or delegated (`ic+0x1A4B != 0`, `suit+0x3F10 != 0`), degrade cleanly to `Option::None` and fallback heuristics without crashing or spamming inputs.
- **Observability parity:** Preserve `wf-dev` HTTP API (`dev_proto.rs`, `dev_api.rs`), `TuneParams` live tuning, and black-box trace telemetry (`wf-dev trace summary|report`, `wf-dev route --audit`).
- **Low CPU overhead on Windows:** Use existing `timeBeginPeriod(1)` (`main.rs`) with sleep-based 250 Hz scheduling (no 100% CPU busy-spin loop).

---

## 4. Approaches Considered

### Approach 1 (Selected): Unified Modular Core + Clearance-First Routing + 250 Hz Input/Camera Arbiter
Evolve the existing hybrid world model and `wf-sim` stack cleanly into three coupled pillars:
1. Clearance-aware graph search (`A*` when admissible + `Clearance Field` edge weights + capsule-inset `funnel()` + single route lock in `router.rs`).
2. Full movement + 3D steering + recovery/backtrack FSM inside pure `walk_core` (100% testable in `wf-sim`), with 2-step arc+landing validation and complete parkour grammar (`Slide`, `Slide→BJ`, `BJ→AirRoll`, `Aim Glide`, `Wall Hop`, `Landing Slide`).
3. Pure `combat_core` (`HumanAssist` + `Autonomous` modes, velocity tracker, Primary/Secondary `WeaponProfile` + `[F]` swap, distance-scaled angular gate, 360° autonomous acquisition, `Aim Glide` shooting) + a single 250 Hz `InputArbiter` owning the sole `CameraArbiter` and non-blocking `SendInput` scheduler.

- *Trade-off:* Parkour looks 1–2 maneuvers ahead (arc + landing clearance) rather than globally optimizing 3–4 jumps across an entire hall; in exchange, it remains robust to arbitrary speed buffs, reuses `WFC1`/`WFS2` caches and `wf-sim`, and delivers incrementally in 3 testable stages.

### Approach 2 (Rejected): Multi-Step Receding-Horizon Kinodynamic Planner (MPC)
Simulate a tree of 2–3 chained maneuvers (`BJ → AimGlide → WallHop → AirRoll → Slide`) `1.5–2.5 s` ahead per tick over PhysX + `Clearance Field`.
- *Why rejected:* High sensitivity to physics model drift across Warframes, mods, and squad buffs (a 10–15% velocity error invalidates the entire 2 s chain), high CPU cost at 50 Hz, and disproportionate debugging complexity. Only its highest-ROI idea (2-step arc + landing clearance check) is adopted into Approach 1.

### Approach 3 (Rejected): Drop Game NavMesh for Pure 3D PhysX Medial-Axis Graph
Build all navigation purely from 3D static PhysX collision skeletons.
- *Why rejected:* Contradicts ADR-0001 and ADR-0006; suffers multi-second cold starts on unseen tiles and lacks semantic boundaries between legal floors, exterior roofs, and fade-to-black `Respawn Pit` volumes.

---

## 5. Architecture & Design

### 5.1 System Topology

```mermaid
flowchart LR
    R["reader.rs\n(500 Hz LIVE pos/cam,\n20 Hz entities + vitals/ammo)"]
    G["World State\n(Nav + Static PhysX +\nClearanceField + DynObstacles)"]
    RT["router.rs\n(Single Route Owner:\nA* + Clearance + Inset Funnel)"]
    MC["walk_core (50–100 Hz)\nPerception -> 3D Steering ->\nParkour FSM + Recovery FSM"]
    CC["combat_core (100 Hz)\nHumanAssist / Autonomous:\nVelocity Tracker -> Lead -> Primary/Secondary"]
    IA["InputArbiter (250 Hz)\nSole CameraArbiter +\nNon-Blocking Key/Mouse Timeline"]
    OS["Win32 SendInput\n(Warframe Window)"]
    SIM["wf-sim\n(Offline 3D Sim:\nRuns exact MC + CC + CameraArbiter)"]

    R --> G
    R --> MC
    R --> CC
    G --> RT
    G --> MC
    G --> CC
    RT --> MC
    MC -- "NavIntent\n(WASD, maneuvers,\nnav look, priority)" --> IA
    CC -- "CombatIntent\n(aim target, fire/reload/swap,\nAimGlide/standoff hint)" --> IA
    CC -. "AimGlide / standoff /\nmelee coordination" .-> MC
    MC -. "RouteInvalidationEvent\n(avoid, ban, wall-sep)" .-> RT
    IA --> OS
    MC -. "identical pure code" .-> SIM
    CC -. "identical pure code" .-> SIM
```

### 5.2 Stage 1 — Zero-Collision Routing & Unified Movement Core

#### 1A. Clearance-First Routing (`nav.rs`, `router.rs`)
1. **Clearance-weighted graph search:**
   - During search, each walking edge `(u, v)` adds a smooth clearance cost derived from `WorldClearance` sampled at torso/head heights (`+1.05 m` and `+1.55 m` — avoiding floor-distance clamping that occurs at `dy = +0.55 m`, **agent call**):
     - `clearance >= 1.2 m` → `0` penalty
     - `0.45 m <= clearance < 1.2 m` → smooth penalty (e.g., `((1.2 - c) / 0.75)^2 * 2.5`)
     - `clearance < 0.45 m` (narrower than standing body) → strong penalty or pruned unless exempt (`Door` / `Hatch` passage).
   - Effect: paths naturally stay near corridor centerlines and prefer wide doors over narrow corner squeezes *before* smoothing.
2. **Capsule-inset Funnel (`nav.rs`):**
   - Before running `funnel(start, goal, &portals)`, inset each portal segment `(left, right)` inward from both endpoints by `inset = min(0.55 m, 0.40 * portal_width)` along the portal edge (skipping zero-width degenerate edges).
   - Effect: the funnel string wraps around corners with a built-in body-radius buffer instead of kissing wall vertices. `center_waypoints` remains as a light refinement pass using `ClearanceField`, not a heavy rescue pass.
3. **Admissible A\* with Portal Awareness (`nav.rs`, `router.rs`):**
   - Replace the current two full-level Dijkstra calls per single-target rebuild (`router.rs:665` and `725`) with A\* using Euclidean 3D distance as the heuristic **when `self.tele_edges.is_empty()`**, automatically falling back to `h = 0` (Dijkstra) when zero-cost `Teleport` links exist (**agent call** to preserve optimality/admissibility).
   - Cache the active tile's exit portal Y when known; only fall back to a second search if the resulting path exits the current tile at a different floor than predicted.
4. **Single Route Owner (Remove `LockedLeg` from `walk.rs`):**
   - Delete `LockedLeg` from `walk.rs`. `router.rs` is the sole owner of route commitment (`Static Route`, `Dynamic Route` with `Committed Prefix` + `Dynamic Tail`).
   - `walk_core` consumes the active `Route` leg directly and emits typed `RouteInvalidation` requests (`AvoidZone(pos)`, `BannedLink(mid)`, `WallSeparated`, `OffCorridor`) to `router.rs` via `notify_dirty()`.
   - `Corridor Integrity Guard` checks every walking segment including player departure and inserts a `ClearanceField`-guided lateral detour around interior clips (generalizing `H10.6`), targeting `wall_clips == 0`.

#### 1B. Pure Unified Movement Core (`walk_core`)
1. **Complete move of decision & recovery logic out of `walk.rs`:**
   - `walk.rs` shrinks to a thin snapshot/lifecycle runner (`< 350` lines) that feeds `TickInput` into `WalkEngine::tick` and forwards `NavIntent` to `InputArbiter`.
   - Move `stuck` / `no_progress` detection, `dead_end` classification, `Breadcrumbs`, `Backtrack` FSM, `UnblockTarget` (`[X]` consoles/doors), `capture_interact`, and `revive` into pure `walk_core`.
   - `TickInput` gains:
     - `clearance: Option<&'a WorldClearance>`
     - `vitals: Option<PlayerVitals>` (`hp`, `max_hp`, `shield`, `energy`, `dead: Option<bool>`)
     - `combat_hint: CombatMovementHint` (`want_aim_glide`, `hold_standoff_from: Option<([f32; 3], f32)>`, `close_melee_target: Option<[f32; 3]>`, `engaged_firing`)
2. **Modular internal structure (replacing the 925-line `tick()` monolith):**
   - **Perception:** grounded check, ceiling/lintel clearance, `DynamicObstacle` & `InteractiveBarrier` classification, `ClearanceField` sampling at torso/head heights (`+1.05 m`, `+1.55 m`), `t=0` wall-contact detection.
   - **3D Volume-Aware Steering:**
     - Replace single-height `y+1.0` ray whiskers in `avoid_obstacles` with `ClearanceField` 3D repulsion gradient sampled at torso/head heights (`+1.05 m`, `+1.55 m`) plus capsule sweeps against static PhysX and `DynamicObstacle`s.
     - When starting in wall contact (`sweep t <= 0.01`, `H10.4` / `H10.9`), push out along the contact normal / `ClearanceField` gradient before steering forward.
     - Upgrade `best_open_dir` (now inside `walk_core`) to check full standing capsule + multi-height rays (`0.35, 0.85, 1.35, 1.75 m`, fixing `H9.2a` sloped staircase overhangs).
     - Honor `combat_hint.hold_standoff_from` during active `AoE`/`Charge` firing windows so the bot holds `>= safe_min_dist_m` instead of walking inside its own blast radius (**agent call**).
   - **Maneuver Planner & Commitment FSM:** (detailed in Stage 2).
   - **Recovery FSM (`Normal` → `LocalSidestep` → `UnblockConsole` → `BreadcrumbBacktrack` → `OpenDirEscape` / `PitEscape`):**
     - Triggers non-blocking `ReviveHold(2200ms)` immediately when `vitals.dead == Some(true)` (only after live verification in Stage 3A), with safe fallback to `corpse_immobile` whenever `vitals.dead.is_none()`.
     - Tracks failed local escapes per region so repeated underpass snags escalate to `Breadcrumbs` deterministically instead of looping (`H10.4`, `H10.11`).
3. **End-to-End `wf-sim` Parity:**
   - Extend `wf-sim` to construct/load `WorldClearance`, simulate `AvoidZone` feedback + `Backtrack` recovery, and verify live incident `.wfscene` dumps with `wall_hits == 0` and `stuck_s < 2.0 s`.

---

### 5.3 Stage 2 — High-Precision Input Arbiter & Complete Parkour Grammar

#### 2A. Single 250 Hz `InputArbiter`
- Dedicated OS thread with `timeBeginPeriod(1)` running on a `4 ms` (`250 Hz`) cadence — **agent call** (4 ms eliminates Windows 15.6 ms jitter on 20 ms `Ctrl→Space` overlaps without 100% CPU spin).
- **Exclusive hardware ownership:** The *only* module in the binary allowed to call Win32 `SendInput` (mouse move, LMB, RMB, keyboard scan codes). All `thread::sleep` calls in `walk.rs` and `aim.rs` are removed.
- **Non-blocking Timeline Tracks:**
  - `movement_keys`: `W/A/S/D` + sprint state (active only when `Walk` is ON; completely untouched in `HumanAssist` mode).
  - `action_pulses`: timestamped key events (`Ctrl`, `Space`, `Shift`/Roll, `E`, `X`, `R`, `F`, `RMB`) with deterministic overlap windows and cooldowns (e.g., `BJ`: `Ctrl down @ 0ms`, `Space down @ +16ms`, `Space up @ +44ms`, `Ctrl up @ +48ms`; `Slide`: `Ctrl hold` while under low ceiling; `Revive`: `X down` for `2200ms` without freezing the loop; `WeaponSwap`: `F` tap + swap settle window).
  - `fire_track`: LMB timeline driven by `CombatIntent` (`Hold` for Auto/Beam, timed `Tap` for Semi/Burst, `Hold-and-Release` for Charge) with zero sleeps.
  - **Clean Roll vs Sprint (`Shift`):** Supports either an optional dedicated Roll keybind (if configured by user in Warframe) or a clean minimum-gap `Shift` tap (`12 ms` release → `20 ms` press → `12 ms` release → resume sprint) without stalling `WASD` or other keys.
  - **Safety:** Immediately releases all keys/mouse buttons owned by the arbiter on focus loss, toggle off, or process exit.

#### 2B. Complete Parkour Grammar & 2-Step Validation
Expand `ManeuverPlanner` (`walk_core`) to the full Warframe movement vocabulary:
1. **`CrouchSlide` (`Ctrl` hold):** Automatically engages under low ceilings/arches/vents (`1.05 m <= clearance_y < 1.65 m`) instead of getting snagged or dropping to slow walk; also used for brief `Slide → BJ` momentum entry on flat sprints.
2. **`BulletJump` / `BJ → AirRoll` / `BJ → DoubleJump`:**
   - **2-Step Arc + Landing Validation:** Before committing to `BJ` or `BJ → AirRoll`, validate:
     1. Capsule-swept ballistic arc (`Capsule::AIRBORNE`) against Static PhysX + `DynamicObstacle`s (with pitch search `pick_clear_pitch`), AND
     2. Predicted landing point clearance + `2.5 m` post-landing runway along the *next* route segment (if the landing falls just before a 90° wall, downgrade `BJ → AirRoll` to plain `BJ` or `GroundRoll` instead of slamming into the corner).
3. **`AimGlide` (`RMB` hold in air):**
   - Triggered in two cases:
     - **Traversal:** crossing wide horizontal `Air Bridge` / chasm links where plain `BJ` drops short of the landing ledge.
     - **Autonomous combat-in-motion:** requested by `CombatCore` when firing mid-air — slows fall rate, preserves forward momentum, and stabilizes aim without cancelling the jump.
4. **`WallHop` (`Space` near vertical wall while airborne):**
   - When airborne on a climb or sharp aerial turn and a side/front wall is within `0.85 m` with open space upward/forward (`ClearanceField` + capsule check), tap `Space` to reset vertical impulse and rebound cleanly toward the target portal.
5. **`GroundRoll` & `LandingSlide`:** Kept and refined (`LandingSlide` cancels heavy landing stun on drops `> 4.5 m`; `GroundRoll` covers short corridors, `ForceHazard` exits, and low-ceiling speed boosts).
6. **EMA Ballistic Self-Calibration:** Continuously updates `bj_vh`, `bj_vv`, and `roll_speed` from 500 Hz `LIVE_PLAYER` velocity deltas so speed buffs/mods never desync the 2-step landing check.

---

### 5.4 Stage 3 — Predictive Combat Core, Vitals Reader & Unified Camera

#### 3A. Read-Only Vitals & Weapon State (`reader.rs`) + Verification Gate
- **Immediately wired (already confirmed in `docs/Warframe_anticheat_analysis.md`):**
  - `PlayerVitals`: `hp` (`avatar+0x50C`), `base_max_hp` (`+0x4D4`), `shield` (`dc+0x1E54`), `energy` (`suit+0x39F8`).
  - `WeaponState`: `clip_size` (`weapon+0x610`), `reserve_ammo` (ammo pool chain via `ic+0xC40`/`0xC50`).
- **Explicit Stage 3A read-only verification spike (agent call — prerequisite before enabling automated `[R]`/`[F]`/instant-revive):**
  1. Confirm the `ammo_in_clip` selector flag in getter `0x140DB40F0` (`+0x662` encrypted vs `+0x630` plain) on both magazine guns and 1-shot/bow weapons so `clip == 0` never false-triggers `[R]` spam.
  2. Confirm which `channel` (`0..3`) in `ic+0x5CB+channel*0x10` (`0x140BFBC30`) tracks the active `Primary` vs `Secondary` weapon slot and how it updates after quick-melee `[E]`.
  3. Live-verify `TennoAvatar+0x518` on player downed/bleedout vs awaiting-`[X]`-revive (solo vs squad).
- Until a specific field passes runtime vtable/owner/XOR validation, it reports `Option::None` and `CombatCore`/`WalkEngine` cleanly use safe fallbacks (`corpse_immobile` revive, active preset without auto-`[R]`/`[F]` spam).

#### 3B. Pure `CombatCore` (`combat_core.rs`)
Decoupled pure decision module (unit- and sim-testable, no Win32 calls) operating in two explicit modes:

1. **Operating Modes (User Decision):**
   - **`CombatMode::HumanAssist` (`F7` Aim ON, `F6` Walk OFF):**
     - Targets **only** enemies already visible inside the current screen (`visible_only` / screen bounds).
     - Emits smooth `CameraArbiter` aim tracking (and optional autofire if enabled) that yields smoothly to human mouse input.
     - **Never** triggers 360° off-screen camera turns, `RMB` Aim Glide, `[R]` reload, `[F]` weapon swap, or `[E]` melee.
   - **`CombatMode::Autonomous` (`F6` Walk ON, `F7` Aim ON):**
     - Full 360° priority target acquisition (no longer rejects `behind_cam` / `off_screen` when LOS + `muzzle_clear` pass).
     - Full integration with `AimGlide`, auto-reload `[R]`, Primary/Secondary `[F]` swap, standoff positioning, and close melee `[E]`.

2. **Target Velocity Tracker:**
   - Tracks enemies across 20 Hz snapshots by entity ID (or nearest-neighbor match `< 2.5 m` if ID unavailable) using an alpha-beta damped velocity estimator; discards spikes `> 35 m/s` (teleports/ragdolls).
   - Compensates snapshot latency (`snapshot_age_s`) + projectile travel time (`dist / projectile_speed`), iterating lead twice for moving targets.

3. **Multi-Weapon `Primary` / `Secondary` Profile System (User Decision):**
   - Two independent `WeaponProfile` slots in config/UI/CLI: `primary` and `secondary` — selected automatically from live active weapon slot (`WeaponState.active_slot`), with manual fallback to `primary` if slot telemetry is unavailable.
   - Each `WeaponProfile` specifies:
     - `fire_mode`: `Auto`, `Semi { min_interval_ms }`, `Burst { shots, gap_ms }`, `Beam`, `Charge { charge_ms, release_ms }`, `AoE { blast_radius_m, safe_min_dist_m }`.
     - `projectile_speed`: `Option<f32>` (`None` = hitscan).
     - `aim_point`: `Head` (precision), `CenterMass` (fast moving/spread), `FeetSurface` (explosive AoE splash).
     - Built-in presets (`Hitscan Auto`, `Hitscan Semi`, `Projectile Auto`, `AoE Launcher`, `Beam`, `Bow / Charge`).
   - **Reload & Dry-Ammo Weapon Swap (`Autonomous` mode):**
     - When `ammo_in_clip == Some(0)` and `reserve_ammo > Some(0)` (and `clip_size > 1`), requests non-blocking `[R]` reload via `InputArbiter`.
     - When `ammo_in_clip == Some(0) && reserve_ammo == Some(0)` on the active gun and the alternate slot (`Primary` ↔ `Secondary`) has not been observed dry, requests a non-blocking `[F]` swap timeline + settle cooldown (`~450 ms`) and switches to the other slot's `WeaponProfile`.
     - When both `Primary` and `Secondary` are dry, switches to melee-only closing (`[E]`).
     - Tracks quick-melee `[E]` stance so firing LMB cleanly resumes the last active gun slot without confusing slot telemetry.

4. **Mission-Phase Engagement & Priority Rules (User Decision):**
   - **Evacuation & Capture `[X]` interaction:** Suppress distraction shooting completely.
   - **Capture transit (`CaptureTargetObjectiveMarker` active, target beyond engagement range):** Strictly **ignore regular hallway mobs** to preserve maximum parkour speed (matching current `far_cap` behavior). Engage only the Capture target once within range (`<= 20 m` airborne, `<= 12 m` grounded).
   - **Exterminate / combat phases:** Engage nearest threatening/visible enemies with 360° acquisition.

5. **Distance-Scaled Angular Fire Gate & Standoff:**
   - Replaces fixed `FIRE_ON_PX = 30 px` with physical angular error: fire when `ang_err <= atan2(target_radius_m, dist_m).clamp(min_rad, max_rad)` (with hysteresis), `los_clear`, `muzzle_clear` (capsule/multi-ray from shoulder muzzle along aim ray), and `dist >= safe_min_dist_m` for AoE weapons.
   - **Standoff vs. melee closing (agent call):**
     - For `AoE` (`safe_min_dist_m > 0`) and `Charge` profiles, while actively firing/charging at a live target, `CombatCore` emits `hold_standoff_from = Some((target_pos, safe_min_dist_m))` so `Movement Core` maintains safe range instead of walking into self-stagger blast radius.
     - For standard `Auto`/`Semi`/`Burst`/`Beam` profiles (or when both guns are dry), `Movement Core` continues closing along the route and hands off cleanly to melee `[E]` within `< 2.6 m` without firing LMB over melee combos.

#### 3C. Single Unified `CameraArbiter`
- One `CameraArbiter` instance inside the 250 Hz `InputArbiter` thread (eliminating the dual-arbiter fight from `H8.8`).
- Runs continuously at 250 Hz on fresh 500 Hz `LIVE` camera matrices with real measured `dt` (clamped `[0.002, 0.02] s`), preserving continuous angular velocity `(vel_yaw, vel_pitch)` across target switches.
- **Three priority tiers with smooth blended handoff (in `Autonomous` mode):**
  1. `CriticalParkour` (balcony climb, window portal, pit escape — short `<= 420 ms` window).
  2. `CombatAim` (active target lock from `CombatCore`).
  3. `Navigation` (route lookahead / corner pre-rotation from `Movement Core`).
- In `HumanAssist` mode (`Walk` OFF), only `CombatAim` (on-screen bounded) drives `CameraArbiter`; when no target is locked, `CameraArbiter` decays velocity smoothly to zero without fighting the user's mouse.
- Enforces universal smoothness invariant: joint 2D angular acceleration `<= 66 rad/s²` (telemetry ceiling `<= 75 rad/s²`) and smooth deadzone/sub-pixel accumulation.

---

## 6. Phased Delivery Plan

1. **Stage 1 — Zero-Collision Route & Unified Movement Core:** Clearance-weighted admissible A\* (with Dijkstra fallback on teleporters), capsule-inset `funnel()`, remove `LockedLeg`, move recovery/backtrack/unblock into pure `walk_core`, wire `WorldClearance` (torso/head heights) into 3D steering & `best_open_dir`, achieve full `wf-sim` E2E parity.
2. **Stage 2 — 250 Hz `InputArbiter` & Complete Parkour Grammar:** Extract single `InputArbiter` owning `SendInput` + `CameraArbiter`, delete all `thread::sleep` calls, add `CrouchSlide`, `AimGlide`, `WallHop`, 2-step arc+landing validation, and EMA ballistic calibration.
3. **Stage 3 — Predictive `CombatCore`, Vitals/Slot Reader & Unified Combat-Parkour:**
   - **3A:** Wire confirmed vitals/reserve-ammo chains in `reader.rs` + run short read-only verification spike for `ammo_in_clip`, active weapon `channel`, and `TennoAvatar+0x518`.
   - **3B:** Build pure `combat_core` (`HumanAssist` + `Autonomous` modes, velocity tracker, Primary/Secondary `WeaponProfile` + `[F]` swap, distance-scaled angular fire gate, Capture transit suppression, AoE/Charge standoff, `[R]` reload), integrate `AimGlide` combat and unified 3-tier camera arbitration.

---

## 7. Decisions Log & What Is Left to the Builder

### Explicitly Decided by the User
- **Three core requirements:** zero collisions, ideal key combinations, ideal shooting.
- **Operating profile:** Universal smooth (**Variant A**) — all weapon types, off-screen acquisition (autonomous), parkour-integrated shooting, human-smooth camera/input limits, strictly read-only memory + `SendInput`.
- **Selected architecture:** **Approach 1** (Unified Modular Core + Clearance-First Routing + 250 Hz Input/Camera Arbiter + 2-step arc/landing validation).
- **Manual Aim mode (`F7` ON, `F6` OFF):** Preserve `HumanAssist` (on-screen only, no unsolicited 360° turns / `RMB` / `[R]` / `[F]` / `[E]`).
- **Capture transit:** Ignore regular hallway mobs while far from the Capture target to preserve run speed.
- **Multi-weapon handling:** Separate `Primary` and `Secondary` `WeaponProfile`s with automatic `[F]` swap when the active weapon runs out of ammo (melee `[E]` fallback if both are dry).

### Agent Design Calls (Check While Reading)
- **Three-stage incremental rollout** (Route/Movement → Input/Parkour → Vitals/Combat) so the bot stays runnable and benchmarkable after every stage.
- **Stage 3A read-only offset verification gate:** Wire already-confirmed chains (`HP`, `shield`, `energy`, `reserve_ammo`) immediately, and verify `0x140DB40F0` (`ammo_in_clip`), `0x140BFBC30` (active gun `channel`), and `TennoAvatar+0x518` via a short live read-only probe before activating auto-`[R]` / auto-`[F]` / instant revive; degrade cleanly to fallbacks if unavailable.
- **AoE / Charge standoff policy:** Hold `>= safe_min_dist_m` during active AoE/Charge shot windows to prevent self-stagger, while standard weapons keep closing along the route into `< 2.6 m` melee `[E]`.
- **250 Hz (`4 ms`) `InputArbiter` cadence** with `timeBeginPeriod(1)` rather than 1000 Hz busy-wait.
- **Universal smoothness invariant** (`cam_accel <= 75 rad/s²`, soft cap `66 rad/s²`) across both combat and navigation.
- **A\* admissibility guard:** Enable Euclidean A\* when `tele_edges.is_empty()` and fall back to `h = 0` (Dijkstra) on tilesets with teleporters.
- **`ClearanceField` sampling height:** Sample wall/ceiling clearance at `+1.05 m` / `+1.55 m` for edge weights and 3D steering so floor distance at `+0.55 m` does not artificially clamp open corridors.

### Left to the Builder
- Exact file/submodule layout inside `wf_tools/rust_overlay/src/` (e.g., `walk_core/` submodules vs single files, `input_arbiter.rs`, `combat_core.rs`).
- Exact numerical tuning defaults (clearance weight curve, alpha-beta filter gains, preset weapon constants, Wall Hop cooldowns, swap settle timing) calibrated via `wf-sim` and `wf-dev bench`.
- Exact `egui` controls in `main.rs` for Primary/Secondary `WeaponProfile` selection and extended `dev_proto.rs` telemetry DTOs.
- Optional dedicated Roll keybind setting (in addition to default `Shift` tap).
- Backward-compatible `SceneDump` extensions for offline combat/clearance testing.

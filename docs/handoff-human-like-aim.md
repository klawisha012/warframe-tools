# Handoff: human-like aiming mode (`aim_human`) with detailed UI configuration

**Date:** 15 Dec 2026. **Base:** `origin/main` `cb4fae6`, branch `feat/human-like-aim`.
**For:** the agent implementing this from zero context. Read §0 and §5 first; everything needed is in this file plus the repo docs it links.
**Algorithm source of truth:** research notes (outside the repo) at `/home/gudov/Games/warframe-rea/rea-notes/2026-12-08-humanlike-aim-research/`: `report_detailed.md` §4 (seven-layer pipeline, constants, parameter provenance table), `verification/generators.py` (reference harness, seeded, DT = 1/240 s), `assets/metrics.csv` (measured values). Where the research pseudo-code and this file disagree, **this file wins** (§1.3 lists the corrections).
**Repo rules:** `AGENTS.md` (graphify-first exploration, Live Testing Protocol, done criteria: `ARCHITECTURE.md` + Excalidraw + `GLOSSARY.md` sync, `graphify update .` zero drift, conventional commit per lane). Use the knowledge graph before grepping: `graphify query "<question>"`, `graphify explain "<symbol>"`, `graphify def NAME`, `graphify callers NAME`, `graphify outline FILE`.

## 0. Scope, decisions, status

### 0.1 Goal

Add an opt-in "human-like" combat aiming mode to `wf-bot`: reaction delay → ballistic pulse → optional corrective sub-movements → noisy servo tracking. Every parameter is configurable in the UI (26 tune keys), persisted to `config/tas.toml`, with 3 built-in profiles.

### 0.2 Non-negotiable properties

- Disabled (the default) behaves exactly as today: all existing tests pass unchanged.
- Applies to the `CombatAim` input owner only. Locomotion turns keep the S-curve.
- Never emits a mouse event outside the existing `can_send_mouse` gate.
- Honors the existing kinematic ceilings (`URGENT_CAM_VEL_RAD_S`, `URGENT_CAM_ACCEL_RAD_S2`).
- No new dependencies, no new HTTP routes, no new UI library.
- Deterministic for a fixed `aim_seed` in tests.

### 0.3 Decisions already made (do not re-ask)

| # | Decision | Why |
|---|---|---|
| D1 | New file `crates/wf_autopilot/src/aim_human.rs` | one subsystem per file is the house layout |
| D2 | The generator replaces the closed loop in the combat branch (third path). It is not a wrapper around `step_error`. | The S-curve braking envelope fights an overshoot-by-design profile; the research prescribes phase-based feed-forward |
| D3 | `CombatAim` only | it is an *aiming* mode; locomotion turns would otherwise gain ~220 ms delays at every corner |
| D4 | Flick vs tracking is detected by an error jump (`aim_flick_deg`). No target-id plumbing. | no target identity reaches the arbiter today; the heuristic needs zero plumbing |
| D5 | Config is stored in **degrees / milliseconds / pixels** (what the UI shows), converted once on ingest | readable TOML, zero UI conversion code |
| D6 | Keys, bounds and defaults live once in `wf_autopilot::aim_human` (`AimHumanConfig`); `config.rs` gains ~25 lines | single source of truth instead of ~90 hand-written lines repeated across 3 sites |
| D7 | `aim_*` keys travel over `POST /tune` (not `/ctrl`) and persist through `full_persisted_entries()` | numeric tuning is the TuneTab idiom; upstream already has the persistence registry |
| D8 | Engine delivery: `CONFIG` snapshot per tick in the arbiter loop | one edit site; does not grow the lock-free `PlannerDirective` slot payload |
| D9 | UI lives in `CombatTab` (`TabViews.tsx`) using native `<details>` groups and number inputs | no new tab, no new controls; main window is 1240×800 |
| D10 | 3 built-in profiles (Медленный / Обычный / Быстрый), re-based on 15 Dec 2026 on the owner's live-tuned setup (§3.10) | requested; their values are starting points, not calibrations |
| D11 | RNG = SplitMix64 promoted from the test helper + Box–Muller | zero dependencies; already in the repo |
| D12 | Human state is **not** reset on owner switch or `flush_all()` | re-reacting on every CombatAim↔Locomotion flip would starve aiming |
| D13 | Out of scope: event-tempo/ISI layer, Bezier paths, delta-lognormal, ABCurves, recoil compensation, locomotion turns | unconfirmed or not needed for v1 (§10) |

### 0.4 Status

| Lane | State |
|---|---|
| A — generator (`wf_autopilot`) | ☑ implemented, reviewed, tests green |
| B — config + engine (`wf-bot`) | ☑ implemented, reviewed, tests green |
| C — UI (`wf-bot/ui`) | ☑ implemented, reviewed, tests green |
| D — live validation | ☐ not run (needs the game and the owner's consent) |

Implementation notes (15 Dec 2026) — defects of the first draft, fixed in place and annotated where they occur: feed-forward sign (§3.2); hard accel clamp (§3.2 step 4); 26 keys, not 28 (§0.1, §3.6, §3.9, §4, §6); profiles post 12 keys (§3.9, §3.10); `apply_field` parses by the stored type (§3.8); `AimVal` has no `Eq` and `step` returns four values (§3.6); `wf-bot` has no lib target (§5). Lane A also initialised the tremor frequency inside its band at the first movement, and T3 / T8 lower `aim_flick_deg` to 1 so that a 2° error pulses at all. The first live test showed the aim buzzing by one mouse count near the target: the Track feed-forward credited the generator's continuous delta instead of the count the quantizer emitted, so it read every rounding error as target motion; `step` now takes the emitted delta (§3.2). Later the same day the profile ladder was re-based on the owner's live-tuned setup: `Медленный` / `Обычный` / `Быстрый`, 12 keys (§3.10); the engine defaults stayed, so neither a fresh config nor the section reset presses a profile.

## 1. Research basis → what the generator must reproduce

### 1.1 The seven layers and where they land

| Layer | Research | Here |
|---|---|---|
| 1 Reaction | ex-Gaussian delay, μ ≈ 0.22 s [S19][S35] (high confidence) | `React` phase; `aim_react_*` |
| 2 Ballistics | pulse covering 92–97 % of the distance [S11] (single source); duration from Fitts | `Pulse` phase: min-jerk quintic + time warp; `aim_fitts_*`, `aim_pulse_depth_*`, `aim_peak_warp` |
| 3 Correction | overshoot p 0.15–0.2 on far moves, 1.02–1.08× [S11]; 0–2 corrections [S15] | optional overshoot at planning time + up to 2 corrective pulses |
| 4 Tracking | critically damped spring [S33] | `Track` phase; `aim_spring_*` |
| 5 Noise | OU drift + speed-proportional noise k ≈ 0.04 + tremor 8–12 Hz, 0.15–0.55 px, suppressed when fast [S11][S17] | per-tick noise added to the emitted delta |
| 6 Event tempo | gamma ISI ≈ 7.8 ms, **unconfirmed** | cut: the game-frame gate (~14 ms) already yields an irregular cadence |
| 7 Camera units | px → deg via sensitivity | n/a: the arbiter works in radians; px-unit noise params convert through the live `px_per_rad` |

### 1.2 Why phases instead of one curve (for reviewers)

A pure Bezier or servo profile is identifiable from kinematics alone: velocity peak at 50 % of the move, no reaction pause, sterile path, constant event step. Plausibility comes from phase structure + noise + irregular timing; speed comes from a short ballistic pulse. Parameters marked "ss" (single source) in §4 are starting calibrations, which is exactly why they are exposed in the UI.

### 1.3 Corrections to the research pseudo-code

| # | Research skeleton | Implement instead |
|---|---|---|
| 1 | tremor frequency re-sampled per sample (that is white noise) | frequency wanders slowly and continuously; amplitude sampled once per movement (§3.2) |
| 2 | SDN added as an absolute position offset `k·v` | multiplicative on the tick delta: `Δ·(1 + k·N(0,1))` |
| 3 | OU drift `0.995·d + N(0, 0.05)` per sample (assumes 14 ms) | `d·e^(−dt/θ) + σ·√(1 − e^(−2dt/θ))·N(0,1)` with θ = `aim_drift_theta_ms`, σ = `aim_drift_sigma_px / px_per_rad` |
| 4 | the 3–8 % residual after the pulse is left unhandled (1-D toy) | closed by the Track servo (the long deceleration tail); corrective pulses only for overshoot or target motion |
| 5 | Fitts constants 50/150 ms fit only the log form (1.05 s @ 600 px) | root form with Meyer's A = 13 ms, B = 108 ms (0.78 s @ 600 px, inside the 0.75–0.85 s human band) |
| 6 | overshoot threshold 500 px ≈ 68° | combat flicks are capped at `MAX_COMBAT_FLICK_RAD` = 50° (`tas_arbiter.rs:36`); default `aim_overshoot_min_deg` = 15 |
| 7 | time warp 0.7 puts the velocity peak at 31 % | default `aim_peak_warp` = **0.75** → peak at 35 % of MT (0.8 → 38.6 %) |
| 8 | additive noise layers applied as raw values | every additive layer is a **position** process; the emitted delta is its tick-to-tick difference, otherwise noise random-walks |

## 2. Current code (verified at `cb4fae6`)

| Fact | Where |
|---|---|
| Combat branch of `PredictiveInputArbiter::step` (`FlatInputOwner::CombatAim`). `can_send_mouse` = new camera frame ∧ ≥ `min_mouse_interval_ms` (14 ms). Aim math runs only on those ticks. | `crates/wf_autopilot/src/nav_v2/arbiter.rs:260`, `:284-322` |
| Existing aim paths: `combat_aim_smoothness <= 0.01` → `snap_camera`; else `slew_camera` (S-curve with vel 22→1.2 rad/s, accel 75→6 rad/s², deadzone 0.003) | `arbiter.rs:290-317`; `snap_camera :741`; `slew_camera :697` |
| `slew_camera` internals: 60 ms without a slew → `reset_3d_state()`; dt = elapsed clamped to `[0.002, 0.018]` s (0.004 on first call); bookkeeping of `last_slew_ms`, `last_mouse_seq`, `last_mouse_ms`, `pending_base_basis`, `pending_sent_ms`, `pending_dx/dy` | `arbiter.rs:709-735` |
| Setters: `set_min_mouse_interval_ms :157`, `set_combat_aim_smoothness :163`, `set_px_per_rad :193`, `set_allow_operator :208` | `arbiter.rs` |
| Kinematic constants (private to the module): `URGENT_CAM_VEL_RAD_S = 7.8`, `URGENT_CAM_ACCEL_RAD_S2 = 44.0`, `HARD_CAM_ACCEL_RAD_S2 = 75.0`; live `px_per_rad` range 280..600 | `arbiter.rs:21-33` |
| `SCurveStepOutput { dyaw_rad, dpitch_rad, omega_yaw, omega_pitch, alpha_yaw, alpha_pitch, omega_mag, alpha_mag, mouse_dx, mouse_dy }`. `quantize_subpixel(dyaw, dpitch) -> (i32, i32)` is **pub**; `+dyaw` turns right, `+dpitch` maps to `-dy` | `crates/wf_autopilot/src/arbiter_scurve.rs:38-50`, `:412-422` |
| `TasInputFrame.mouse_dx/dy` are integer mouse counts | `crates/wf_autopilot/src/tas_arbiter.rs:621-637` |
| Fire gate (unchanged by this work): `combat_fire && camera_err_rad <= 0.14` | `arbiter.rs:318-320` |
| No RNG in the workspace. A SplitMix64 helper exists only in a test file | `crates/wf_autopilot/tests/minigames_tests.rs:15-38` |
| Crate tests are integration tests in `crates/wf_autopilot/tests/*.rs`: in-process, synthetic `now_ms`, no backend mock needed | e.g. `scurve_arbiter_tests.rs`, `tas_arbiter_combat_tests.rs` |
| `wf_autopilot` deps: `wf_proto`, `wf_spatial`, `rayon`, `serde`. No `rand`, no `serde_json`. Import guard: the crate may not use `std::fs` / `std::net` (`std::time` is allowed) | `crates/wf_autopilot/Cargo.toml`, `ARCHITECTURE.md` import guard |
| Config: flat `UnifiedTasConfig`, `default_const()`, `apply_field` (one flat `match key`), `to_tune_json` (22 keys; omits combat keys), `full_persisted_entries()` = the persistence registry, `ConfigVal` accessors (`as_bool`, `as_f32`, `as_u64_lenient`, `as_str`) | `apps/wf-bot/src/tas/config.rs:33-56`, `:59-100`, `:271-453`, `:135-168`, `:192-240`, `:566-605` |
| `POST /tune` → `apply_tune_patch`: all-or-nothing (unknown key → 400, nothing applied); saves exactly the applied keys, but only those listed in `full_persisted_entries()` | `apps/wf-bot/src/tas/dev_api.rs:576-579`, `:2816-2836`; `engine.rs:196-201` |
| `POST /tune/reset` resets only abilities + locomotion | `dev_api.rs:580-591` |
| Startup loads `config/tas.toml` via `apply_toml_str` (every key `apply_field` knows) | `engine.rs:204-219` |
| Arbiter thread: `start_arbiter_thread :2089`, `PredictiveInputArbiter::new() :2093`, per-tick setters `:2209-2212`, `arbiter.step()` `:2457`, `:2519`; `pub static CONFIG :229` | `apps/wf-bot/src/tas/engine.rs` |
| UI: SolidJS 1.9 + Tailwind v4 + Vitest 3; no component/state/i18n libraries; Russian labels hardcoded; main window 1240×800 | `apps/wf-bot/ui/package.json`, `apps/wf-bot/tauri.conf.json` |
| `CombatTab` props `{ connected, snapshot, tune, onCtrl, onTune }`; "Плавность наводки" raw `<input type="range">`; toggle idioms (big `aria-pressed` button, `wf-checkbox`) | `apps/wf-bot/ui/src/components/TabViews.tsx:500-506`, `:517-705`, `:578-592`, `:545-556`, `:676-692` |
| `NumericTuneField` + `commitField` (module-private, inside `TuneTab`); user-named preset save/load UI | `TabViews.tsx:1067-1074`, `:1102-1112`, `:1122-1211` |
| `TuneState`, `TunePatch`, `defaultTuneState()`; `normalizeTuneResponse` (`{...defaults, ...raw}` + per-key `finiteNumber`); `postTune` discards the response; `applyLocalTune`; `handleTune` | `apps/wf-bot/ui/src/types.ts:730-764`, `:1027-1057`; `api.ts:355-393`, `:430-439`; `App.tsx:160-197`, `:204-218` |
| Docs: `ARCHITECTURE.md` rows `wf_autopilot :61`, `wf-bot :64`, ADR index `:85-107`; latest ADR is 0032; `GLOSSARY.md` Camera Arbiter `:183-184`, combat/aim entry `:198` | |
| CI: `cargo test --workspace --locked --release`; `cargo build --release --locked --bin wf-bot --bin wf-dev`; UI `pnpm test`, `pnpm build` | `.github/workflows/release.yml` |

## 3. Design

### 3.1 Integration: third path in the combat branch

```rust
// crates/wf_autopilot/src/nav_v2/arbiter.rs

// struct PredictiveInputArbiter (near :106-125): two new fields
aim_human: AimHumanParams,   // clamped, unit-converted copy of AimHumanConfig (rad, s); keeps enabled + seed
human: HumanAimState,        // phase machine + RNG + noise state

// near the setters (:163)
pub fn set_aim_human(&mut self, cfg: AimHumanConfig) {
    let cfg = cfg.clamped();
    if cfg.enabled != self.aim_human.enabled { self.human.reset(); }
    if cfg.seed != self.aim_human.seed { self.human.reseed(cfg.seed); }
    self.aim_human = AimHumanParams::from_config(cfg);
}

// combat branch, :290-317 — human path first, existing paths unchanged
if can_send_mouse {
    if self.aim_human.enabled {
        camera_step = self.human_camera(&mut frame, b, ey, ep, inp.now_ms, inp.matrix_seq);
    } else if self.combat_aim_smoothness <= 0.01 {
        camera_step = self.snap_camera(/* unchanged */);
    } else {
        camera_step = self.slew_camera(/* unchanged */);
    }
}
```

`human_camera` (place next to `snap_camera`, `:741`) mirrors the existing bookkeeping exactly, with two differences: it **does not** call `reset_3d_state()` per tick (the sub-pixel remainder must carry tremor), and it quantizes through the already-`pub` `scurve.quantize_subpixel`:

```rust
#[allow(clippy::too_many_arguments)]
fn human_camera(&mut self, frame: &mut TasInputFrame, basis: CameraBasis,
                err_yaw: f32, err_pitch: f32, now_ms: u64, matrix_seq: u64) -> SCurveStepOutput {
    let elapsed_ms = self.last_slew_ms.map(|prev| now_ms.saturating_sub(prev));
    if elapsed_ms.is_some_and(|ms| ms >= 60) {
        self.scurve.reset_3d_state();      // same as :710-712
        self.human.reset();
    }
    let dt = elapsed_ms.map_or(0.004, |ms| (ms as f32 / 1000.0).clamp(0.002, 0.018)); // same as :713
    self.last_slew_ms = Some(now_ms);
    self.scurve.set_px_per_rad(self.calibrator.px_per_rad_x, self.calibrator.px_per_rad_y);
    let (dyaw, dpitch, om, al) = self.human.step(
        err_yaw, err_pitch, now_ms, dt, &self.aim_human,
        URGENT_CAM_VEL_RAD_S, URGENT_CAM_ACCEL_RAD_S2,
        self.calibrator.px_per_rad_x, self.calibrator.px_per_rad_y,
        self.human_applied,
    );
    let (dx, dy) = self.scurve.quantize_subpixel(dyaw, dpitch);
    self.human_applied = (dx as f32 / px_x, -(dy as f32) / px_y); // what the camera really got; fed back next tick
    frame.mouse_dx = dx;
    frame.mouse_dy = dy;
    self.record_mouse_output(frame, basis, now_ms, matrix_seq, dx, dy); // extracted from :726-735
    SCurveStepOutput {
        dyaw_rad: dyaw, dpitch_rad: dpitch,
        omega_yaw: om.0, omega_pitch: om.1, alpha_yaw: al.0, alpha_pitch: al.1,
        omega_mag: om.0.hypot(om.1), alpha_mag: al.0.hypot(al.1),
        mouse_dx: dx, mouse_dy: dy,
    }
}
```

`snap_camera` (`:741`) and `slew_camera` (`:697`) already contain two copies of the `:726-735` bookkeeping. Extract it once into `record_mouse_output(&mut self, frame, basis, now_ms, matrix_seq, dx, dy)` and call it from all three (pure move; `scurve_arbiter_tests.rs`, `nav_v2_pipeline_tests.rs` and the smoothness test at `engine.rs:4973-4992` guard it). If the extraction turns out to touch more than those lines, copy the block instead and leave the existing functions alone.

`self.human.step` returns `((omega_yaw, omega_pitch), (alpha_yaw, alpha_pitch))` for telemetry continuity: `omega = Δ/dt`, `alpha = (omega − prev_omega)/dt`.

### 3.2 Phase machine and math (`aim_human.rs`)

```rust
pub struct HumanAimState {
    phase: Phase,
    rng: Rng,
    spring_vel: (f32, f32),      // rad/s, Track servo
    target_vel: (f32, f32),      // EMA of target motion not explained by our own deltas (feed-forward), rad/s
    prev_err: Option<(f32, f32)>,
    drift: (f32, f32),           // OU position per axis, rad
    tremor: [(f32 /*phase rad*/, f32 /*hz*/, f32 /*amp rad*/); 2],
    prev_noise_pos: (f32, f32),  // drift + tremor position emitted last tick
    prev_omega: (f32, f32),
}

enum Phase {
    Track,
    React { until_ms: u64 },
    Pulse { t0_ms: u64, mt_s: f32, total: (f32, f32), frac_prev: f32, sub: u8, d0: f32 },
}
```

`step(err_yaw, err_pitch, now_ms, dt, p: &AimHumanParams, v_cap, a_cap, px_per_rad_x, px_per_rad_y) -> (dyaw, dpitch, omega, alpha)`:

```
err = (err_yaw, err_pitch); d = |err|

-- 1. acquisition -------------------------------------------------------------------------
if phase is Track        && d > p.flick_rad                  => start_react(now)
if phase is Pulse        && d > p.flick_rad
                        && dot(unit(err), unit(total)) < 0.5   => start_react(now)   // target changed direction > 60°

start_react(now):  until = now + max(20 ms, N(mu, sigma) + Exp(tau)); phase = React{until}
                   sample tremor amp per axis = U(amp_px_min, amp_px_max) / px_per_rad_axis
                   first movement only: tremor hz = U(hz_min, hz_max)   // from 0 Hz the lerp needs ~2 s to reach the band

-- 2. motion per phase --------------------------------------------------------------------
React  (now < until):  motion = 0
React  (now >= until): plan_pulse(err, sub = 0); motion = 0 for this tick
Pulse:  s   = min((now - t0_ms) / 1000 / mt, 1)
        u   = s^peak_warp
        f   = u^3 * (10 - 15u + 6u^2)                  // min-jerk quintic
        motion = total * (f - frac_prev); frac_prev = f
        if s >= 1: post-pulse decision (below)
Track:  if |err| > deadzone (0.003 rad):  a = omega^2 * err - 2*zeta*omega*spring_vel
                                             spring_vel += a * dt
        else:                               spring_vel = 0
        target_vel = lerp(target_vel, (err - prev_err + applied_prev) / dt, alpha = 0.3)
            // feed-forward: target motion our own delta did not cause (err -= delta). applied_prev = the delta
            // the previous tick really emitted, after the quantizer rounded it to mouse counts (passed in by
            // the arbiter). Crediting the generator's continuous delta reads the rounding error as target motion
            // and buzzes the aim by one count almost every tick (47 emissions/s in the first live test).
        motion = (spring_vel + target_vel) * dt

plan_pulse(err, sub):
        depth = U(pulse_depth_min, pulse_depth_max)
        far   = d > overshoot_min_rad
        amp   = if far && bernoulli(overshoot_prob) { d * U(os_mag_min, os_mag_max) } else { d * depth }
        mt    = fitts_a + fitts_b * sqrt(d / W)                  // W = 1.6 deg, constant
        mt    = max(mt, 2.0 * amp / v_cap, sqrt(6.5 * amp / a_cap))   // never exceed the per-owner caps
        phase = Pulse{ t0 = now, mt, total = unit(err) * amp, frac_prev = 0, sub, d0 = d }

post-pulse decision (err = error now):
        residual = |err|
        if sub < 2 && residual > correction_frac * d0 && residual > 2 * deadzone:
                plan_pulse(err, sub + 1) with mt from fitts(residual, W * 4)   // full-depth corrective pulse
        else:   phase = Track                                     // min-jerk ends at zero velocity

-- 3. noise (position processes; emit the tick-to-tick difference) ---------------------------
drift_i  = drift_i * e^(-dt/theta) + sigma_i * sqrt(1 - e^(-2dt/theta)) * N(0,1)
           sigma_i = drift_sigma_px / px_per_rad_axis,  theta = drift_theta_ms / 1000
tremor_i.phase += 2pi * tremor_i.hz * dt
tremor_i.hz     = lerp(tremor_i.hz, U(hz_min, hz_max), 0.01)       // slow continuous wander, no clicks
tremor_pos_i    = (|motion| / dt < speed_gate_px_s / px_per_rad_axis) ? amp_i * sin(phase_i) : held
noise_pos  = drift + tremor_pos
delta      = motion + (noise_pos - prev_noise_pos)
delta_i   *= 1 + sdn_k * N(0,1)        (per axis, only when delta_i != 0)

-- 4. caps + bookkeeping -------------------------------------------------------------------
clamp each axis: |delta_i| <= v_cap * dt;  |delta_i - prev_omega_i * dt| <= a_cap * dt²
         (position increments: this bounds |omega - prev_omega| <= a_cap * dt even when dt changes between ticks)
omega = delta / dt;  alpha = (omega - prev_omega) / dt
prev_err = err; prev_noise_pos = noise_pos; prev_omega = omega
return (delta.0, delta.1, omega, alpha)
```

Notes for the implementer:

- The pulse is planned in **error space** and executed open-loop. Target motion during the pulse becomes the residual, handled by the corrective pulse or the Track servo (Meyer's secondary sub-movement).
- `s` is computed from `now_ms - t0_ms`, not from accumulated `dt`, so the pulse position stays correct when `dt` is clamped (18 ms) across a longer gap.
- With defaults, combat flicks (≤ 50°) never trigger the `mt` stretch (Appendix A); the stretch matters for aggressive `aim_fitts_b_ms`.
- The accel clamp in step 4 is the hard guarantee of the 44 rad/s² ceiling. The `mt` stretch keeps its 6.5 factor, but the true peak of the warped quintic is 9.2·amp/mt² at warp 0.75 and diverges as warp → 2/3, so the stretch alone cannot honor the cap for every allowed `aim_peak_warp` (T8 fails without the clamp). The clamp is written in position increments (`a_cap·dt²`, centred on the previous velocity): live `dt` varies between 14 and 18 ms, and a window around the previous delta let `|alpha|` reach 98 rad/s² (T8b).
- `Track` starts with `spring_vel = 0` and a 3–8 % residual; the spring produces one small secondary velocity bump (~70 ms), which is the expected "1–2 velocity peaks per movement".

`shortcut: reaction delay is not scaled by distance; a 6° re-flick waits the same ~220 ms as a 40° one. Expose or scale if live traces show it.`
`shortcut: event tempo is the existing game-frame gate (~14 ms, irregular); the research ISI layer is unconfirmed and not modelled.`

### 3.3 RNG

Promote the SplitMix64 helper from `tests/minigames_tests.rs:15-38` into `aim_human.rs` (leave the test helper in place): `Rng::new(seed: u64)`, `next_u64`, `f32_01`, plus `uniform(lo, hi)`, `gauss()` (Box–Muller: `sqrt(-2 ln u1) · cos(2π u2)`, guard `u1 > 0`), `expovariate(tau)` (`-ln(1 - u) · tau`), `bernoulli(p)`. No new dependency.

Seeding: `reseed(0)` = clock (`std::time::SystemTime` nanos; allowed by the import guard), `reseed(n)` = SplitMix64 with `n`. Tests always pass a fixed seed. `reset()` never touches the RNG.

### 3.4 Units

`AimHumanConfig` stores degrees, milliseconds and pixels. `AimHumanParams::from_config` converts once: deg → rad (`× π/180`), ms → s (`/ 1000`). Pixel-valued parameters (`tremor_amp_px_*`, `speed_gate_px_s`, `drift_sigma_px`) stay in pixels and are divided by the live `px_per_rad` axis value at step time.

### 3.5 Resets

| Trigger | Action |
|---|---|
| 60 ms without a human step (same branch as `slew_camera :710-712`) | `scurve.reset_3d_state()` + `human.reset()` |
| `aim_human` toggled (in `set_aim_human`) | `human.reset()` |
| `aim_seed` changed | `human.reseed(seed)` |
| owner switch / `flush_all()` | **nothing** (D12). The phase clock is `now_ms`-based, so a pulse resumes correctly when `CombatAim` returns. |

`reset()`: phase = Track, spring_vel = 0, target_vel = 0, prev_err = None, drift = 0, prev_noise_pos = 0, prev_omega = 0.

### 3.6 Config surface (Rust API contract — lanes A and B code against this)

```rust
// crates/wf_autopilot/src/aim_human.rs   (lib.rs: `pub mod aim_human;` + re-exports; sorts before `arbiter_scurve`)

#[derive(Clone, Copy, Debug, PartialEq)]        // no Eq: holds f32
pub enum AimVal { Bool(bool), U32(u32), F32(f32) }

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AimHumanConfig {
    pub enabled: bool,               // "aim_human"
    pub flick_deg: f32,              // "aim_flick_deg"
    pub react_mu_ms: f32,  pub react_sigma_ms: f32,  pub react_tau_ms: f32,
    pub fitts_a_ms: f32,  pub fitts_b_ms: f32,
    pub peak_warp: f32,
    pub pulse_depth_min: f32,  pub pulse_depth_max: f32,
    pub overshoot_min_deg: f32,  pub overshoot_prob: f32,
    pub overshoot_mag_min: f32,  pub overshoot_mag_max: f32,
    pub correction_frac: f32,
    pub tremor_hz_min: f32,  pub tremor_hz_max: f32,
    pub tremor_amp_px_min: f32,  pub tremor_amp_px_max: f32,
    pub speed_gate_px_s: f32,
    pub sdn_k: f32,  pub drift_sigma_px: f32,  pub drift_theta_ms: f32,
    pub spring_omega: f32,  pub spring_zeta: f32,
    pub seed: u32,                   // "aim_seed", 0 = clock
}

impl AimHumanConfig {
    pub const fn default_const() -> Self;
    /// Per-field clamp to the §4 ranges; the four min/max pairs are ordered (swap if min > max).
    pub fn clamped(self) -> Self;
    pub fn is_key(key: &str) -> bool;                       // true for exactly the 26 wire keys
    pub fn keys() -> &'static [&'static str];               // 26 keys, §4 order
    pub fn get(&self, key: &str) -> Option<AimVal>;
    /// Clamps and writes; false on unknown key or type mismatch (F32 is accepted for U32 when integral and >= 0).
    pub fn apply(&mut self, key: &str, v: AimVal) -> bool;
    /// (key, value) pairs formatted exactly like `locomotion_entries()` in config.rs:171-189 (bare bools/numbers).
    pub fn toml_entries(&self) -> Vec<(&'static str, String)>;
}

/// rad / s view used by the generator; keeps `enabled` and `seed`.
pub struct AimHumanParams { /* ... */ }
impl AimHumanParams { pub fn from_config(cfg: AimHumanConfig) -> Self; }

pub struct HumanAimState { /* ... */ }
impl HumanAimState {
    pub fn new() -> Self;                                   // clock seed
    pub fn reset(&mut self);
    pub fn reseed(&mut self, seed: u32);
    pub fn phase(&self) -> Phase;                             // `pub enum Phase { Track, React{..}, Pulse{..} }`
    pub fn step(&mut self, err_yaw: f32, err_pitch: f32, now_ms: u64, dt_s: f32,
                p: &AimHumanParams, v_cap: f32, a_cap: f32, px_per_rad_x: f32, px_per_rad_y: f32,
                applied_prev: (f32, f32))   // delta really emitted last tick, rad (after quantization)
        -> (f32, f32, (f32, f32), (f32, f32)); // dyaw, dpitch, omega, alpha -- see §3.1
}
pub struct Rng { /* ... */ }
```

Hand-written `match` arms (house style), all inside `aim_human.rs`. `wf_autopilot` has no `serde_json`, which is why the key/value surface is the small `AimVal` enum and the JSON/TOML projections are built in `wf-bot`.

### 3.7 Engine delivery (`apps/wf-bot/src/tas/engine.rs`)

```rust
// after PredictiveInputArbiter::new() (:2093) and in the per-tick setter block (:2209-2212, next to set_combat_aim_smoothness)
arbiter.set_aim_human(CONFIG.lock().unwrap().aim_human);   // use the file's prevailing lock style
```

`AimHumanConfig` is `Copy`; the guard drops at the end of the statement. Chosen over the `PlannerDirective` passthrough used by `aim_smoothness` (three populate sites at `:1854`, `:3461`, `:4337` plus the lock-free slot payload) because it is one site.

### 3.8 Config plumbing (`apps/wf-bot/src/tas/config.rs`, ≈ 25 lines)

| Site | Edit |
|---|---|
| imports | `use wf_autopilot::aim_human::{AimHumanConfig, AimVal};` |
| struct `:33-56` | `pub aim_human: AimHumanConfig,` after `aim_fov_deg` |
| `default_const` `:59-100` | `aim_human: AimHumanConfig::default_const(),` |
| `apply_field` `:271-453` | one arm right before `_ => return false`: `k if AimHumanConfig::is_key(k) => val.as_bool().map(AimVal::Bool).or_else(\|\| val.as_f32().map(AimVal::F32)).is_some_and(\|v\| self.aim_human.apply(k, v)),` — `is_key` is order-independent, so `aim_smoothness` / `aim_fov_deg` are untouched. **Implemented differently:** the literal arm does not type-check in the `()`-typed `match`, and its bool-first parse silently drops persisted `0` / `1` (`ConfigVal::Toml::as_bool` is lenient); the real arm parses by the stored `AimVal` variant and `return false` on rejection — see `apply_field` |
| `to_tune_json` `:135-168` | bind the `json!` literal to a variable, then for every key in `AimHumanConfig::keys()` insert `AimVal` → `serde_json::Value` (Bool/U32/F32, 3-arm match) |
| `full_persisted_entries` `:202-230` | `out.extend(self.aim_human.toml_entries());` — **this single line makes `POST /tune` persist the keys** |
| tests `:689-756`, `:891-975` | add one `aim_*` key to each (§6 C1–C2) |

No change in `dev_api.rs`, `wf-dev` (`live.rs:149-157` generic `key=val` fallthrough already covers `aim_*`), `POST /tune/reset` (section reset is UI-side, §3.9).

### 3.9 UI requirements (`apps/wf-bot/ui`) — layout and visuals are the designer's call

Host: a new card in `CombatTab` after the "Плавность наводки" block (`TabViews.tsx:571-598`).

| Element | Behaviour | `data-testid` |
|---|---|---|
| Enable toggle | `onTune({ aim_human: !tune.aim_human })`; reads `props.tune.aim_human` | `aim-human-toggle` |
| 3 profile buttons (segmented, `aria-pressed`) | `onTune({...profilePatch})` for the 12 varying keys (§3.10) | `aim-profile-slow` / `-normal` / `-fast` |
| Native `<details><summary>Подробная настройка</summary>` | 6 groups of numeric fields: Реакция, Баллистика, Перелёт и коррекция, Шум, Сопровождение, Прочее | `aim-input-${key}` per field |
| Section reset | `onTune({...AIM_DEFAULTS})` for the 25 numeric keys (does not touch `aim_human`) | `aim-reset-btn` |
| Smoothness slider `:578-592` | `disabled` when `tune.aim_human`; one-line hint that the human mode drives the camera | keep `slider-aim-smoothness` |

- Numeric fields: `<input type="number">` with `min/max/step/unit` is mandatory (steps range from 0.01 to 500); a `type="range"` alongside is optional (idiom at `:578-592`). Lift `NumericTuneField` and `commitField` (`:1067-1074`, `:1102-1112`) to module scope and reuse; declare `AIM_FIELDS` as 6 arrays next to them.
- Data: extend `TuneState` (`types.ts:730-762`) with the 26 keys; add an exported `AIM_DEFAULTS` (26 entries) consumed by `defaultTuneState()` (`:1027-1057`); `normalizeTuneResponse` (`api.ts:355-393`) coerces every `aim_*` key (`Boolean` for `aim_human`, `finiteNumber(raw[k], AIM_DEFAULTS[k])` otherwise); make sure `applyLocalTune` (`App.tsx:160-197`) writes `aim_*` keys into the tune store (loop over the key list if it enumerates keys).
- Labels in Russian, hardcoded like the rest of the app. Call the three buttons "профили", not "пресеты" (`TuneTab :1122-1211` already uses "пресеты" for user-named tune snapshots). Suggested labels: Appendix B.
- Bounds are hand-mirrored in TS and Rust (existing gap, no parity test); keep them identical to §4.
- Existing exact-body tests (`App.test.tsx:103`, `:153-167`; `api.test.ts:165`) must keep passing: new tests must not click existing controls.

### 3.10 Profiles (starting values, not calibrated)

Re-based on 15 Dec 2026. `Медленный` is the owner's live-tuned setup (`config/tas.toml`), copied verbatim for every key that differs from the defaults; `Обычный` = ×0.75 and `Быстрый` = ×0.5 of it per key, rounded half-up to the field step (overshoot magnitudes: the part above 1.0). They replace the first draft's Быстрый / Сбалансированный / Выразительный.

| Key | Медленный (= owner's setup) | Обычный | Быстрый |
|---|---|---|---|
| `aim_react_mu_ms` | 80 | 60 | 40 |
| `aim_react_sigma_ms` | 20 | 15 | 10 |
| `aim_react_tau_ms` | 60 | 45 | 30 |
| `aim_fitts_b_ms` | 85 | 64 | 43 |
| `aim_overshoot_prob` | 0.08 | 0.06 | 0.04 |
| `aim_overshoot_mag_min` / `_max` | 1.01 / 1.04 | 1.01 / 1.03 | 1.01 / 1.02 |
| `aim_tremor_amp_px_min` / `_max` | 0 / 0.05 | 0 / 0.05 | 0 / 0.05 |
| `aim_drift_sigma_px` | 0.25 | 0.2 | 0.15 |
| `aim_drift_theta_ms` | 500 | 400 | 250 |
| `aim_correction_frac` | 0.06 | 0.05 | 0.03 |

A profile posts exactly these 12 keys. Everything else keeps the user's values. The engine defaults (§4: 220 ms reaction) are unchanged and match no profile, so a fresh config or the section reset presses no button. Since `POST /tune` is all-or-nothing, an older daemon rejects the whole profile with a 400 (shown in the error banner). At 40 ms `Быстрый` sits far below the researched human mean (μ ≈ 0.22 s, §1.1): fast, but no longer plausibly human.

## 4. Parameters (26 keys; units are what the UI shows)

| Group | Key | Type | Default | Range | Controls | Basis |
|---|---|---|---|---|---|---|
| On | `aim_human` | bool | `false` | — | enable (CombatAim only) | — |
| Прочее | `aim_flick_deg` | f32 | 5.0 | 1–60 | error jump that starts a new acquisition | engineering |
| Реакция | `aim_react_mu_ms` | f32 | 220 | 20–1000 | reaction core (ex-Gaussian μ) | high [S19][S35] |
| Реакция | `aim_react_sigma_ms` | f32 | 50 | 0–300 | reaction spread (σ) | to be fitted on a corpus [S20] |
| Реакция | `aim_react_tau_ms` | f32 | 150 | 0–500 | reaction tail (τ) | to be fitted on a corpus |
| Баллистика | `aim_fitts_a_ms` | f32 | 13 | 0–200 | Fitts intercept (root form) | extrapolated [S15] |
| Баллистика | `aim_fitts_b_ms` | f32 | 108 | 10–500 | Fitts slope | extrapolated [S15] |
| Баллистика | `aim_peak_warp` | f32 | 0.75 | 0.5–1.0 | time warp; 0.75 → velocity peak at 35 % of MT, 1.0 → symmetric | qual. [S16], 0.35 ss [S11] |
| Баллистика | `aim_pulse_depth_min` | f32 | 0.92 | 0.5–1.0 | pulse covers min…max of the error | ss [S11] |
| Баллистика | `aim_pulse_depth_max` | f32 | 0.97 | 0.5–1.0 | | ss [S11] |
| Перелёт | `aim_overshoot_min_deg` | f32 | 15 | 0–180 | "far" threshold for overshoot eligibility | rescaled from 500 px [S9] |
| Перелёт | `aim_overshoot_prob` | f32 | 0.18 | 0–1 | overshoot probability on far moves | ss [S11] |
| Перелёт | `aim_overshoot_mag_min` | f32 | 1.02 | 1.0–1.3 | overshoot magnitude range | ss [S11] |
| Перелёт | `aim_overshoot_mag_max` | f32 | 1.08 | 1.0–1.3 | | ss [S11] |
| Перелёт | `aim_correction_frac` | f32 | 0.10 | 0.01–1 | residual above frac × original distance triggers a corrective pulse | engineering |
| Шум | `aim_tremor_hz_min` | f32 | 8 | 0–30 | tremor frequency band | [S17] |
| Шум | `aim_tremor_hz_max` | f32 | 12 | 0–30 | | [S17] |
| Шум | `aim_tremor_amp_px_min` | f32 | 0.15 | 0–5 | tremor amplitude band | ss [S11] |
| Шум | `aim_tremor_amp_px_max` | f32 | 0.55 | 0–5 | | ss [S11] |
| Шум | `aim_speed_gate_px_s` | f32 | 300 | 0–5000 | tremor suppressed above this speed | [S17] qualitative, gate engineering |
| Шум | `aim_sdn_k` | f32 | 0.04 | 0–1 | speed-proportional noise on each delta | ss [S11] |
| Шум | `aim_drift_sigma_px` | f32 | 0.5 | 0–10 | OU drift stationary std | derived from the skeleton constants |
| Шум | `aim_drift_theta_ms` | f32 | 2800 | 50–5000 | OU drift return time | derived |
| Сопровождение | `aim_spring_omega` | f32 | 14 | 2–60 | Track servo stiffness (rad/s) | engineering [S33] |
| Сопровождение | `aim_spring_zeta` | f32 | 1.0 | 0.3–1.5 | Track damping | [S33] |
| Прочее | `aim_seed` | u32 | 0 | 0–4294967295 | 0 = clock; fixed = repeatable draws | — |

Fixed constants (not keys): target width `W = 1.6°` (12 px at 420 px/rad), at most 2 corrective sub-movements, Track deadzone 0.003 rad (combat's existing deadzone), feed-forward EMA α = 0.3, minimum reaction 20 ms.

## 5. Work plan

Branch: `feat/human-like-aim` (from `cb4fae6`). Lanes A, B and C have disjoint write scopes and run in parallel; B compiles once A's `aim_human.rs` lands; C depends only on §3.6 key names and §4 ranges. D runs after A + B are merged.

| Lane | Owner | Write scope | Validation |
|---|---|---|---|
| **A — generator** | fixer | NEW `crates/wf_autopilot/src/aim_human.rs`; `crates/wf_autopilot/src/lib.rs` (`pub mod aim_human;` + re-exports); `crates/wf_autopilot/src/nav_v2/arbiter.rs` (§3.1); NEW `crates/wf_autopilot/tests/aim_human_tests.rs` (§6 T1–T9); docs: `ARCHITECTURE.md:61` + Excalidraw node, `GLOSSARY.md` (near `:198`), ADR-0033 + index row | reviewer reads the module and tests; `cargo test -p wf_autopilot` |
| **B — config + engine** | fixer | `apps/wf-bot/src/tas/config.rs` (§3.8 sites + tests C1–C3); `apps/wf-bot/src/tas/engine.rs` (§3.7: `:2093`, `:2209-2212`, optional E1) | reviewer reads the diff; `cargo test -p wf-bot --bin wf-bot tas::config` (`wf-bot` has no lib target) |
| **C — UI** | designer | `apps/wf-bot/ui/src/types.ts`, `api.ts`, `App.tsx`, `components/TabViews.tsx`; NEW `__tests__/AimHuman.test.tsx` (§6 U1–U5) | designer runs `pnpm test && pnpm build` in `apps/wf-bot/ui`; reviewer checks user-facing copy |
| **D — live validation** | owner + reviewer | no code | §8 |

Any new dev_api HTTP test must take `TEST_LOCK` first (`dev_api.rs:2863`).

Commits (one per lane, conventional): `feat(autopilot): add human-like aim generator`, `feat(wf-bot): persist and deliver aim_human tune keys`, `feat(wf-bot-ui): human-like aim panel with profiles`, docs folded into lane A's commit or `docs(architecture): human-like aim`.

## 6. Tests

### 6.1 Generator (`crates/wf_autopilot/tests/aim_human_tests.rs`)

Harness: drive `HumanAimState::step` at 14 ms steps with `px_per_rad = 420`, caps 7.8 / 44, fixed seed. *Open-loop* = the error is held constant; *closed-loop* = `err -= delta` after each tick (emitting `+dyaw` reduces the error). Noise is disabled per test by zeroing tremor amplitude, drift σ and `sdn_k`.

| # | Test | Asserts |
|---|---|---|
| T1 | `reaction_precedes_movement` | closed-loop, 30° jump from Track, σ = τ = 0, noise off: cumulative delta = 0 before 220 ms; first non-zero delta on the first tick ≥ 220 ms |
| T2 | `pulse_peak_at_35_pct_without_overshoot` | open-loop, 30°, `overshoot_prob = 0`, warp 0.75: argmax of `|Δ|/dt` at `t/mt ∈ [0.30, 0.42]`; cumulative yaw ≤ amp + 1e-4 |
| T3 | `fitts_root_law` | open-loop: measured pulse duration (first to last non-zero tick) within ±1 tick of Appendix A for 2°, 10°, 30°, 50° (with `aim_flick_deg = 1`: 2° is below the default 5° flick threshold) |
| T4 | `overshoot_rate_and_magnitude` | open-loop, 30°, 200 seeds, p = 0.18: overshoot rate ∈ [0.10, 0.26]; overshooting runs peak within [1.02, 1.08] × d |
| T5 | `correction_lands_inside_deadzone` | closed-loop, 30°, default noise, 3 s: final error < 0.003 rad; at most 2 corrective pulses |
| T6 | `noise_bounded` | Track hold (err = 0), 10 s: with drift only (20 seeds pooled) sample std of the cumulative drift ≈ `0.5/420` rad within ±35 %; with tremor only, zero-crossing rate of the cumulative position ∈ [14, 27] per second |
| T7 | `track_follows_mover_without_lag` | closed-loop, target drifting at 0.4 rad/s, noise off: after 1 s the error < 0.5° |
| T8 | `respects_kinematic_limits` | for 2°, 10°, 30°, 50° with defaults **and** with `fitts_b_ms = 20`: max `|Δ|/dt` ≤ 7.8, max `|alpha|` ≤ 44 (`aim_flick_deg = 1`, as T3) |
| T8b | `accel_ceiling_holds_when_dt_changes_between_ticks` | `dt` alternating 18 / 14 ms, 30°, `fitts_b_ms = 20`: max `|alpha|` ≤ 44; the same schedule without the clamp exceeds 88, so the clamp is exercised |
| — | `track_does_not_buzz_through_the_mouse_quantizer` | closed-loop through the arbiter's count quantizer, 30° flick, drift σ = 0.25 px, tremor ≤ 0.05 px: fewer than 10 single-count emissions per second once settled (47/s before the feed-forward credited the emitted count) |
| T9 | `fixed_seed_is_reproducible` | two states, seed 7, noise on, 500 ticks with a moving target: identical `(dyaw, dpitch)` sequences |

Regression guard: `cargo test -p wf_autopilot` stays green with no edits to existing tests (the branch is inert while `enabled` is false).

### 6.2 Config (`apps/wf-bot/src/tas/config.rs` tests)

| # | Test | Asserts |
|---|---|---|
| C1 | extend `clamping_bounds_are_identical_between_toml_and_json` (`:689-756`) | `aim_react_mu_ms = 5000` → 1000 via both TOML and JSON; `aim_peak_warp` clamp identical both ways; a negative `aim_seed` is rejected (arm returns false) |
| C2 | extend `save_all_atomic_persists_all_runtime_combat_loadout_and_esp_settings` (`:891-975`) | `save_selected_keys_atomic(path, ["aim_react_mu_ms"])` writes the line; `apply_toml_str` restores the value; the TOML value format matches `locomotion_entries()` |
| C3 | new `to_tune_json_contains_all_aim_keys` | all 26 keys present with JSON types bool / number |

### 6.3 Engine (optional, `apps/wf-bot/src/tas/engine.rs`, mirrors `:4973-4992`)

E1: with `set_aim_human(enabled)` and a 30° error, the first eligible tick emits no movement; with `aim_smoothness = 0` and human mode off it snaps on the first tick.

### 6.4 UI (`apps/wf-bot/ui/src/__tests__/AimHuman.test.tsx`, fetch-spy pattern of `App.test.tsx:11-51`)

| # | Test | Asserts |
|---|---|---|
| U1 | toggle | clicking `aim-human-toggle` posts exactly `{ aim_human: true }` to `/tune` |
| U2 | clamp | entering 5000 in `aim-input-aim_react_mu_ms` posts `1000` |
| U3 | profile | clicking `aim-profile-fast` posts exactly the 11-key fast patch |
| U4 | reset | clicking `aim-reset-btn` posts the 25 numeric defaults (no `aim_human`) |
| U5 | interplay | with `tune.aim_human = true`, `slider-aim-smoothness` is disabled |

Final gate before merging each lane: `cargo test --workspace --locked --release`, `cargo build --release --locked --bin wf-bot --bin wf-dev`, and in `apps/wf-bot/ui` `pnpm test && pnpm build`.

## 7. Docs and done criteria (hook-enforced)

- `ARCHITECTURE.md:61`: add `aim_human` to the `wf_autopilot` file list; `docs/architecture/warframe-tools-architecture.excalidraw`: node next to `arbiter_scurve`; ADR index (`ARCHITECTURE.md:85-107`): new row.
- ADR-0033 `docs/adr/0033-selectable-camera-motion-law.md`: the camera motion law is selectable per owner; closed-loop S-curve / instant snap by default, phase-based human-like generator opt-in for `CombatAim`; why not wrap `step_error`.
- `GLOSSARY.md` (next to the aim entry at `:198`): **Human-Like Camera** (`aim_human.rs`), **Reaction Phase**, **Ballistic Pulse**, **Corrective Sub-movement**, **Track Servo**, **Aim Profile**. `_Avoid_`: "humanizer", "smooth aim", bare "aim" as a subsystem name (existing rule).
- `graphify update .` clean, zero drift; then commit per lane (§5).

## 8. Live validation (lane D)

Follow `AGENTS.md` "Live Testing Protocol" and the Linux hazards in `docs/handoff-linux-wayland-kde.md` §2.1 (`wf-dev bench` is unsafe in the Orbiter while a HUD marker exists; use `wf-dev mission launch <node>`).

1. `wf-dev reload --build`; `wf-dev tune set aim_human=true` (generic `key=val` works); pick a profile in the UI.
2. `wf-dev bench <mission>` to completion; abort only on `stuck_timeout` (60 s immobile).
3. Compare against the same mission with `aim_human=false`: mission completes, `stuck_timeout = 0`; record time-to-kill / mission duration delta (human mode is slower by construction; the owner sets the budget).
4. `wf-dev trace summary`, `wf-dev view`: from the replay's `camera_step.omega` per acquisition check: peak-time ratio 0.30–0.45, 1–2 velocity peaks, never `|ω| > 7.8 rad/s`, overshoot rate near the configured 0.18 on far flicks.
5. Check the fire gate: autofire cadence with a noisier `camera_err_rad` (bursty on edge-of-cone targets is expected; trigger spam on semi-auto weapons is not).
6. Check owner flapping: CombatAim↔Locomotion switches must not restart the reaction phase (D12).

## 9. Risks and limitations

1. **Slower by construction**: every acquisition adds ≥ 220 ms + Fitts MT. Benchmarks will regress versus the robotic path; measure, then budget.
2. **Fire gate interplay** (§8 step 5). Not changed in v1.
3. **Not a detection guarantee**: the research's five-step self-verification (KS fits on reaction times, 8-direction speed histograms, Fitts regression, RF-detector gate at AUC ≈ 0.5) was never executed. v1 is research-calibrated, not validated-indistinguishable.
4. **Non-deterministic by design** (live runs already are; replays are observational, not re-simulated). `aim_seed` fixes the draws, not timing.
5. **Owner flapping** (D12) must be confirmed in live traces.
6. **Version skew**: an older daemon rejects any `aim_*` patch (all-or-nothing 400).
7. **Single-source constants**: overshoot rate/depth, noise k, tremor amplitude, peak position come from one research cluster; treat defaults as starting points.

## 10. Non-goals and upgrade paths

| Cut | Upgrade when / how |
|---|---|
| Event-tempo (ISI) layer | detector analysis flags event regularity; add per-tick emit gating inside the existing `can_send_mouse` gate |
| Target identity | pass `CombatAction::Shoot.target_id` through `PredictiveArbiterInput`; replaces the `aim_flick_deg` heuristic |
| Locomotion turns | gate change in the combat branch only |
| Distance-scaled reaction | see the `shortcut:` in §3.2 |
| Replay metric extraction (`t_peak_ratio`, `overshoot_rate`, velocity peaks from `camera_step.omega`) | a `wf-dev replay` subcommand; mirrors `assets/metrics.csv` of the research |
| Research self-verification recipe | separate task; needs a mouse-dynamics corpus (Balabit, SapiMouse, AimNet) |
| Delta-lognormal / ABCurves generators | only if the min-jerk + warp profile proves identifiable |

## Appendix A — expected numbers (defaults, W = 1.6°, caps 7.8 rad/s and 44 rad/s²)

`mt = 13 ms + 108 ms · sqrt(d / 1.6°)`; `amp ≈ 0.945 · d` (mid depth); peak velocity ≈ `1.80 · amp / mt` (warp 0.75); peak accel ≈ `9.2 · amp / mt²` (peak at 4 % of MT).

| d | mt | ticks @ 14 ms | peak ω (rad/s) | peak α (rad/s²) | stretch needed |
|---|---|---|---|---|---|
| 2° | 134 ms | ~10 | 0.44 | ~17 | no |
| 10° | 283 ms | ~20 | 1.05 | ~19 | no |
| 30° | 481 ms | ~34 | 1.85 | ~20 | no |
| 50° | 617 ms | ~44 | 2.41 | ~20 | no |

Reaction with defaults: mean ≈ 270 ms (220 + τ 150), floor 20 ms. Overshoot test band (n = 200, p = 0.18): 20…52 overshoots.

## Appendix B — suggested Russian labels (designer finalizes)

| Key | Label |
|---|---|
| `aim_human` | Человекоподобное прицеливание |
| `aim_flick_deg` | Порог нового рывка, ° |
| `aim_react_mu_ms` / `_sigma_ms` / `_tau_ms` | Реакция: среднее / разброс / хвост, мс |
| `aim_fitts_a_ms` / `_b_ms` | Рывок: постоянная / наклон, мс |
| `aim_peak_warp` | Пик скорости (0.75 = на 35 % времени, 1 = симметрично) |
| `aim_pulse_depth_min` / `_max` | Глубина рывка: мин / макс |
| `aim_overshoot_min_deg` | Перелёт: от угла, ° |
| `aim_overshoot_prob` | Перелёт: вероятность |
| `aim_overshoot_mag_min` / `_max` | Перелёт: величина мин / макс |
| `aim_correction_frac` | Коррекция: порог остатка |
| `aim_tremor_hz_min` / `_max` | Тремор: частота мин / макс, Гц |
| `aim_tremor_amp_px_min` / `_max` | Тремор: амплитуда мин / макс, px |
| `aim_speed_gate_px_s` | Тремор: порог скорости, px/с |
| `aim_sdn_k` | Шум скорости, k |
| `aim_drift_sigma_px` / `aim_drift_theta_ms` | Дрейф: размах, px / возврат, мс |
| `aim_spring_omega` / `aim_spring_zeta` | Сопровождение: жёсткость, рад/с / демпфирование |
| `aim_seed` | Seed (0 = случайный) |

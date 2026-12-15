//! Human-like camera generator tests (handoff `docs/handoff-human-like-aim.md` §6.1, T1–T9).
//!
//! Harness: 14 ms ticks, `px_per_rad = 420`, caps 7.8 rad/s and 44 rad/s², fixed seeds.
//! *Open-loop* holds the error constant; *closed-loop* subtracts each emitted delta from it.

use std::f32::consts::TAU;

use wf_autopilot::aim_human::{AimHumanConfig, AimHumanParams, AimVal, HumanAimState, Phase};
use wf_autopilot::nav_v2::{FlatInputOwner, PredictiveArbiterInput, PredictiveInputArbiter};

const STEP_MS: u64 = 14;
const DT: f32 = STEP_MS as f32 / 1000.0;
const V_CAP: f32 = 7.8;
const A_CAP: f32 = 44.0;
const PX_PER_RAD: f32 = 420.0;

struct Sample {
    /// Error fed into the tick (rad).
    err: (f32, f32),
    delta: (f32, f32),
    omega: (f32, f32),
    alpha: (f32, f32),
    phase_before: Phase,
    phase_after: Phase,
}

/// Noise off: no tremor, drift, or speed-proportional noise.
fn quiet() -> AimHumanConfig {
    AimHumanConfig {
        tremor_amp_px_min: 0.0,
        tremor_amp_px_max: 0.0,
        drift_sigma_px: 0.0,
        sdn_k: 0.0,
        ..AimHumanConfig::default_const()
    }
}

fn seeded(cfg: AimHumanConfig) -> (HumanAimState, AimHumanParams) {
    let mut state = HumanAimState::new();
    state.reseed(cfg.seed);
    (state, AimHumanParams::from_config(cfg))
}

fn tick_ms(tick: usize) -> f32 {
    tick as f32 * STEP_MS as f32
}

/// Drives the generator for `ticks` ticks against `target(t_s)` (aim error in radians).
fn drive(
    state: &mut HumanAimState,
    p: &AimHumanParams,
    closed_loop: bool,
    ticks: usize,
    target: &dyn Fn(f32) -> (f32, f32),
) -> Vec<Sample> {
    let mut moved = (0.0f32, 0.0f32);
    // Without a quantizer the emitted delta is the generator's own.
    let mut applied = (0.0f32, 0.0f32);
    let mut out = Vec::with_capacity(ticks);
    for tick in 0..ticks {
        let tgt = target(tick_ms(tick) / 1000.0);
        let err = if closed_loop {
            (tgt.0 - moved.0, tgt.1 - moved.1)
        } else {
            tgt
        };
        let phase_before = state.phase();
        let (dyaw, dpitch, omega, alpha) = state.step(
            err.0,
            err.1,
            tick as u64 * STEP_MS,
            DT,
            p,
            V_CAP,
            A_CAP,
            PX_PER_RAD,
            PX_PER_RAD,
            applied,
        );
        applied = (dyaw, dpitch);
        if closed_loop {
            moved = (moved.0 + dyaw, moved.1 + dpitch);
        }
        out.push(Sample {
            err,
            delta: (dyaw, dpitch),
            omega,
            alpha,
            phase_before,
            phase_after: state.phase(),
        });
    }
    out
}

fn in_pulse(s: &Sample, sub: u8) -> bool {
    matches!(s.phase_before, Phase::Pulse { sub: s0, .. } if s0 == sub)
}

/// Tick range `first..last` of the first primary pulse (open-loop runs repeat acquisitions,
/// because the held error never shrinks).
fn first_pulse(run: &[Sample]) -> (usize, usize) {
    let first = run
        .iter()
        .position(|s| in_pulse(s, 0))
        .expect("no primary pulse");
    let len = run[first..].iter().take_while(|s| in_pulse(s, 0)).count();
    let last = first + len;
    assert!(
        last < run.len(),
        "primary pulse did not finish inside the run"
    );
    (first, last)
}

fn first_pulse_yaw(run: &[Sample]) -> f32 {
    let (first, last) = first_pulse(run);
    run[first..last].iter().map(|s| s.delta.0).sum()
}

#[test]
fn t1_reaction_precedes_movement() {
    let d = 30.0_f32.to_radians();
    let (mut state, p) = seeded(AimHumanConfig {
        react_sigma_ms: 0.0,
        react_tau_ms: 0.0,
        seed: 1,
        ..quiet()
    });
    let run = drive(&mut state, &p, true, 40, &|_| (d, 0.0));

    let mut cumulative = 0.0f32;
    for (tick, s) in run.iter().enumerate() {
        cumulative += s.delta.0;
        if tick_ms(tick) < 220.0 {
            assert_eq!(s.delta, (0.0, 0.0), "moved before 220 ms at tick {tick}");
        }
        assert_eq!(
            cumulative, 0.0,
            "cumulative delta before 220 ms: {cumulative}"
        );
        if tick_ms(tick) >= 220.0 {
            break;
        }
    }
    // The first tick >= 220 ms plans the pulse and emits zero motion; the next tick moves.
    assert!(
        matches!(run[16].phase_before, Phase::React { .. }),
        "210 ms"
    );
    assert!(
        matches!(run[16].phase_after, Phase::Pulse { sub: 0, .. }),
        "224 ms plans"
    );
    assert_eq!(run[16].delta, (0.0, 0.0));
    let first = run.iter().position(|s| s.delta.0 != 0.0).unwrap();
    assert_eq!(tick_ms(first), 238.0, "first non-zero delta");
}

#[test]
fn t2_pulse_peak_at_35_pct_without_overshoot() {
    let d = 30.0_f32.to_radians();
    let (mut state, p) = seeded(AimHumanConfig {
        overshoot_prob: 0.0,
        seed: 1,
        ..quiet()
    });
    let run = drive(&mut state, &p, false, 200, &|_| (d, 0.0));

    let (first, last) = first_pulse(&run);
    let t0 = first - 1; // the tick that planned the pulse
    let Phase::Pulse { mt_s, .. } = run[t0].phase_after else {
        unreachable!()
    };
    let peak_tick = (first..last)
        .max_by(|&a, &b| run[a].delta.0.abs().total_cmp(&run[b].delta.0.abs()))
        .unwrap();
    let ratio = tick_ms(peak_tick - t0) / (mt_s * 1000.0);
    assert!(
        (0.30..=0.42).contains(&ratio),
        "velocity peak at t/mt = {ratio:.3} (tick {peak_tick}, t0 {t0}, mt {} ms)",
        mt_s * 1000.0
    );

    // Without overshoot the pulse covers U(0.92, 0.97) of the distance: never past amp.
    let cumulative = first_pulse_yaw(&run);
    assert!(
        (0.92..=0.97).contains(&(cumulative / d)),
        "cumulative yaw {cumulative:.5} = {:.4} × d",
        cumulative / d
    );
}

#[test]
fn t3_fitts_root_law() {
    // Appendix A: mt = 13 ms + 108 ms · sqrt(d / 1.6°).
    for (deg, mt_ms) in [
        (2.0f32, 134.0f32),
        (10.0, 283.0),
        (30.0, 481.0),
        (50.0, 617.0),
    ] {
        let d = deg.to_radians();
        // 2° is below the default 5° flick threshold; lower it so every distance pulses.
        let (mut state, p) = seeded(AimHumanConfig {
            flick_deg: 1.0,
            overshoot_prob: 0.0,
            seed: 1,
            ..quiet()
        });
        let run = drive(&mut state, &p, false, 200, &|_| (d, 0.0));

        let (first, last) = first_pulse(&run);
        let Phase::Pulse { mt_s, .. } = run[first - 1].phase_after else {
            unreachable!()
        };
        assert!(
            (mt_s * 1000.0 - mt_ms).abs() < 1.0,
            "{deg}°: planned mt {} ms",
            mt_s * 1000.0
        );
        assert!(
            run[..first - 1].iter().all(|s| s.delta == (0.0, 0.0)),
            "{deg}°: reaction moved"
        );
        // Every tick but the tail carries motion; the tail emits the remaining fraction.
        assert!(
            run[first..last - 1].iter().all(|s| s.delta.0 > 0.0),
            "{deg}°: zero-motion tick inside the pulse"
        );
        let measured_ms = tick_ms(last - 1 - first);
        assert!(
            (measured_ms - mt_ms).abs() <= STEP_MS as f32 + 1e-3,
            "{deg}°: pulse duration {measured_ms} ms vs Appendix A {mt_ms} ms"
        );
    }
}

#[test]
fn t4_overshoot_rate_and_magnitude() {
    let d = 30.0_f32.to_radians();
    let mut overshoots = 0usize;
    for seed in 1..=200u32 {
        let (mut state, p) = seeded(AimHumanConfig { seed, ..quiet() });
        let run = drive(&mut state, &p, false, 200, &|_| (d, 0.0));
        let peak = first_pulse_yaw(&run);
        assert!(peak > 0.0, "seed {seed}: no pulse");
        if peak > d {
            overshoots += 1;
            assert!(
                ((1.02 * d - 1e-4)..=(1.08 * d + 1e-4)).contains(&peak),
                "seed {seed}: overshoot {:.4} × d",
                peak / d
            );
        } else {
            assert!(
                peak >= 0.92 * d - 1e-4,
                "seed {seed}: short pulse {:.4} × d",
                peak / d
            );
        }
    }
    let rate = overshoots as f32 / 200.0;
    assert!(
        (0.10..=0.26).contains(&rate),
        "overshoot rate {rate:.3} ({overshoots}/200)"
    );
}

#[test]
fn t5_correction_lands_inside_deadzone() {
    let d = 30.0_f32.to_radians();
    // Deterministic reaction (220 ms) puts a 400 ms target jump in the middle of the pulse.
    let on_time = AimHumanConfig {
        react_sigma_ms: 0.0,
        react_tau_ms: 0.0,
        ..AimHumanConfig::default_const()
    };
    let settle = |cfg: AimHumanConfig, target: &dyn Fn(f32) -> (f32, f32)| {
        let (mut state, p) = seeded(AimHumanConfig { seed: 1, ..cfg });
        let run = drive(&mut state, &p, true, 215, target);
        let last = run.last().unwrap();
        // Sub-movement index of every planned pulse (the tick that starts a new pulse).
        let pulses: Vec<u8> = run
            .iter()
            .filter_map(|s| match s.phase_after {
                Phase::Pulse { t0_ms, sub, .. }
                    if !matches!(s.phase_before, Phase::Pulse { t0_ms: t, .. } if t == t0_ms) =>
                {
                    Some(sub)
                }
                _ => None,
            })
            .collect();
        let reacted = run
            .iter()
            .filter(|s| matches!(s.phase_after, Phase::React { .. }))
            .count();
        (last.err.0.hypot(last.err.1), pulses, reacted)
    };

    let (err, pulses, _) = settle(AimHumanConfig::default_const(), &|_| (d, 0.0));
    assert!(err < 0.003, "static target: final error {err:.5} rad");
    assert_eq!(pulses, vec![0], "static target needs no corrective pulse");

    // The target slides 10° further mid-pulse: one corrective sub-movement closes the residual.
    let (err, pulses, _) = settle(on_time, &|t| (if t < 0.4 { d } else { d + 0.1745 }, 0.0));
    assert!(err < 0.003, "sliding target: final error {err:.5} rad");
    assert_eq!(pulses, vec![0, 1], "expected one corrective pulse");

    // The target flips to the opposite side mid-pulse: a new acquisition (reaction + pulse).
    let (err, pulses, reacted) = settle(on_time, &|t| (if t < 0.4 { d } else { -d }, 0.0));
    assert!(err < 0.003, "flipping target: final error {err:.5} rad");
    assert_eq!(pulses, vec![0, 0], "expected a second primary pulse");
    assert!(
        reacted >= 30,
        "expected two reaction phases, saw {reacted} reaction ticks"
    );
}

#[test]
fn t6_noise_bounded() {
    const TICKS: usize = 715; // 10 s
                              // Track hold = closed loop on a target the camera already points at, so the error is only
                              // the accumulated noise. Drift only: the position is the OU process, stationary std
                              // = sigma_px / px_per_rad.
    let (mut state, p) = seeded(AimHumanConfig {
        tremor_amp_px_min: 0.0,
        tremor_amp_px_max: 0.0,
        drift_sigma_px: 0.5,
        sdn_k: 0.0,
        ..AimHumanConfig::default_const()
    });
    let mut samples = Vec::new();
    for seed in 1..=20u32 {
        state.reseed(seed);
        state.reset();
        let mut cumulative = [0.0f32; 2];
        let run = drive(&mut state, &p, true, TICKS, &|_| (0.0, 0.0));
        for s in &run {
            cumulative[0] += s.delta.0;
            cumulative[1] += s.delta.1;
            samples.extend_from_slice(&cumulative);
        }
    }
    let mean = samples.iter().sum::<f32>() / samples.len() as f32;
    let std = (samples.iter().map(|x| (x - mean) * (x - mean)).sum::<f32>() / samples.len() as f32)
        .sqrt();
    let want = 0.5 / PX_PER_RAD;
    assert!(
        (std / want - 1.0).abs() <= 0.35,
        "drift std {std:.6} rad vs {want:.6}"
    );

    // Tremor only: a real 10° flick samples the amplitude once, then the settled aim wobbles.
    let (mut state, p) = seeded(AimHumanConfig {
        seed: 1,
        tremor_amp_px_min: 0.15,
        tremor_amp_px_max: 0.55,
        drift_sigma_px: 0.0,
        sdn_k: 0.0,
        ..AimHumanConfig::default_const()
    });
    let run = drive(&mut state, &p, true, TICKS, &|_| (0.1745, 0.0));
    let mut cumulative = Vec::with_capacity(TICKS);
    let mut pitch = 0.0f32;
    for s in &run {
        pitch += s.delta.1;
        cumulative.push(pitch);
    }
    // Acquisition + settle take the first 2 s; afterwards the wobble is the tremor around the
    // aim point, so crossings are counted against the window mean.
    let window = &cumulative[143..];
    let mean = window.iter().sum::<f32>() / window.len() as f32;
    let (mut crossings, mut sign, mut peak) = (0usize, 0.0f32, 0.0f32);
    for &v in window {
        let v = v - mean;
        peak = peak.max(v.abs());
        if sign != 0.0 && v * sign < 0.0 {
            crossings += 1;
        }
        if v != 0.0 {
            sign = v;
        }
    }
    let rate = crossings as f32 / (window.len() as f32 * DT);
    assert!(
        (14.0..=27.0).contains(&rate),
        "tremor zero-crossing rate {rate:.2}/s"
    );
    // Upper bound tolerates the servo's deadzone-adjust tail (0.55 px tremor + ≤ 0.1 px).
    assert!(
        (0.15..=0.65).contains(&(peak * PX_PER_RAD)),
        "tremor amplitude {:.3} px outside [0.15, 0.65]",
        peak * PX_PER_RAD
    );
}

#[test]
fn t7_track_follows_mover_without_lag() {
    let (mut state, p) = seeded(AimHumanConfig { seed: 1, ..quiet() });
    let run = drive(&mut state, &p, true, 215, &|t| (0.4 * t, 0.0));
    for (tick, s) in run.iter().enumerate() {
        if tick_ms(tick) >= 1000.0 {
            let err = s.err.0.hypot(s.err.1);
            assert!(err < 0.5_f32.to_radians(), "tick {tick}: lag {err:.5} rad");
        }
    }
}

#[test]
fn t8_respects_kinematic_limits() {
    for fitts_b_ms in [108.0, 20.0] {
        for deg in [2.0f32, 10.0, 30.0, 50.0] {
            let d = deg.to_radians();
            for seed in 1..=8u32 {
                // flick_deg 1 (not the default 5) makes the 2° case a pulse instead of Track only.
                let (mut state, p) = seeded(AimHumanConfig {
                    flick_deg: 1.0,
                    fitts_b_ms,
                    seed,
                    ..AimHumanConfig::default_const()
                });
                let run = drive(&mut state, &p, true, 150, &|_| (d, 0.0));
                for (tick, s) in run.iter().enumerate() {
                    assert!(
                        s.omega.0.abs() <= V_CAP + 1e-4 && s.omega.1.abs() <= V_CAP + 1e-4,
                        "fitts_b {fitts_b_ms} {deg}° seed {seed} tick {tick}: omega {:?}",
                        s.omega
                    );
                    assert!(
                        s.alpha.0.abs() <= A_CAP + 1e-3 && s.alpha.1.abs() <= A_CAP + 1e-3,
                        "fitts_b {fitts_b_ms} {deg}° seed {seed} tick {tick}: alpha {:?}",
                        s.alpha
                    );
                }
            }
        }
    }
}

#[test]
fn t8b_accel_ceiling_holds_when_dt_changes_between_ticks() {
    // Live ticks are gated at >= 14 ms and clamped at 18 ms, so neighbouring ticks differ.
    let d = 30.0_f32.to_radians();
    let run = |a_cap: f32| {
        let (mut state, p) = seeded(AimHumanConfig {
            flick_deg: 1.0,
            fitts_b_ms: 20.0,
            seed: 1,
            ..quiet()
        });
        let (mut now_ms, mut moved, mut worst, mut applied) =
            (0u64, 0.0f32, 0.0f32, (0.0f32, 0.0f32));
        for tick in 0..150usize {
            let dt_ms: u64 = if tick % 2 == 0 { 18 } else { 14 };
            let (dyaw, _, _, alpha) = state.step(
                d - moved,
                0.0,
                now_ms,
                dt_ms as f32 / 1000.0,
                &p,
                V_CAP,
                a_cap,
                PX_PER_RAD,
                PX_PER_RAD,
                applied,
            );
            applied = (dyaw, 0.0);
            moved += dyaw;
            now_ms += dt_ms;
            worst = worst.max(alpha.0.abs());
        }
        (worst, moved)
    };
    let (clamped, _) = run(A_CAP);
    assert!(clamped <= A_CAP + 1e-3, "max |alpha| {clamped:.1}");
    // The schedule must exercise the clamp, or the line above proves nothing.
    let (unclamped, _) = run(f32::INFINITY);
    assert!(
        unclamped > 2.0 * A_CAP,
        "max |alpha| without the clamp {unclamped:.1}"
    );
}

#[test]
fn track_does_not_buzz_through_the_mouse_quantizer() {
    // Mouse motion is integer counts, so the camera only moves by what the quantizer emits.
    // Near a resting target the aim must stay put: a handful of one-count twitches per second
    // at most (the feed-forward crediting a delta the camera never moved buzzes ~44 per second).
    let d = 30.0_f32.to_radians();
    let (mut state, p) = seeded(AimHumanConfig {
        tremor_amp_px_min: 0.0,
        tremor_amp_px_max: 0.05,
        drift_sigma_px: 0.25,
        drift_theta_ms: 500.0,
        seed: 3,
        ..AimHumanConfig::default_const()
    });
    let mut aim = (0.0f32, 0.0f32);
    let (mut rem_x, mut rem_y) = (0.0f32, 0.0f32);
    let mut applied = (0.0f32, 0.0f32);
    let (mut emissions, mut flips, mut last_sign, mut worst) = (0u32, 0u32, 0, 0.0f32);
    for tick in 0..358usize {
        let err = (d - aim.0, -aim.1);
        let (dyaw, dpitch, _, _) = state.step(
            err.0,
            err.1,
            tick as u64 * STEP_MS,
            DT,
            &p,
            V_CAP,
            A_CAP,
            PX_PER_RAD,
            PX_PER_RAD,
            applied,
        );
        // The arbiter's `quantize_subpixel`: round to counts, keep the remainder.
        rem_x += dyaw * PX_PER_RAD;
        rem_y += -dpitch * PX_PER_RAD;
        let (dx, dy) = (rem_x.round() as i32, rem_y.round() as i32);
        rem_x -= dx as f32;
        rem_y -= dy as f32;
        aim = (
            aim.0 + dx as f32 / PX_PER_RAD,
            aim.1 - dy as f32 / PX_PER_RAD,
        );
        applied = (dx as f32 / PX_PER_RAD, -(dy as f32) / PX_PER_RAD);
        if tick_ms(tick) < 1500.0 {
            continue;
        }
        worst = worst.max(err.0.hypot(err.1));
        if (dx, dy) != (0, 0) {
            emissions += 1;
        }
        let sign = dx.signum() as i32;
        if sign != 0 {
            if last_sign != 0 && sign != last_sign {
                flips += 1;
            }
            last_sign = sign;
        }
    }
    let seconds = (358.0 - 1500.0 / STEP_MS as f32) * DT;
    assert!(
        (emissions as f32 / seconds) < 10.0,
        "{emissions} emissions in {seconds:.1} s, {flips} direction flips"
    );
    assert!(worst < 0.01, "error wandered to {worst:.4} rad");
}

#[test]
fn t9_fixed_seed_is_reproducible() {
    let target = |t: f32| (0.2 * (TAU * 0.8 * t).sin(), 0.1 * (TAU * 0.5 * t).cos());
    let run = |seed| {
        let (mut state, p) = seeded(AimHumanConfig {
            seed,
            ..AimHumanConfig::default_const()
        });
        drive(&mut state, &p, true, 500, &target)
    };
    let a = run(7);
    let b = run(7);
    assert_eq!(a.len(), 500);
    for (x, y) in a.iter().zip(&b) {
        assert_eq!(x.delta, y.delta);
        assert_eq!(x.omega, y.omega);
        assert_eq!(x.alpha, y.alpha);
    }
    // A different seed draws different noise.
    let c = run(8);
    assert!(a.iter().zip(&c).any(|(x, y)| x.delta != y.delta));
}

#[test]
fn config_surface_clamps_and_round_trips() {
    let keys = AimHumanConfig::keys();
    assert_eq!(keys.len(), 26);
    let mut c = AimHumanConfig::default_const();
    for k in keys {
        assert!(AimHumanConfig::is_key(k) && c.get(k).is_some(), "{k}");
    }
    assert!(!AimHumanConfig::is_key("aim_smoothness"));
    assert!(!AimHumanConfig::is_key("aim_fov_deg"));
    assert!(c.get("nope").is_none());

    assert!(c.apply("aim_react_mu_ms", AimVal::F32(5000.0)) && c.react_mu_ms == 1000.0);
    assert!(c.apply("aim_peak_warp", AimVal::F32(2.0)) && c.peak_warp == 1.0);
    assert!(c.apply("aim_peak_warp", AimVal::U32(0)) && c.peak_warp == 0.5);
    assert!(c.apply("aim_pulse_depth_min", AimVal::F32(1.0)));
    assert!(c.apply("aim_pulse_depth_max", AimVal::F32(0.5)));
    // Ordering happens on every apply: the 1.0 had already been swapped into max.
    assert_eq!((c.pulse_depth_min, c.pulse_depth_max), (0.5, 0.97));
    assert!(!c.apply("aim_seed", AimVal::F32(-1.0)));
    assert!(!c.apply("aim_seed", AimVal::F32(1.5)));
    assert!(c.apply("aim_seed", AimVal::F32(4294967295.0)) && c.seed == u32::MAX);
    assert!(c.apply("aim_seed", AimVal::U32(7)) && c.get("aim_seed") == Some(AimVal::U32(7)));
    assert!(!c.apply("aim_human", AimVal::F32(1.0)));
    assert!(!c.apply("aim_flick_deg", AimVal::Bool(true)));
    assert!(!c.apply("aim_flick_deg", AimVal::F32(f32::NAN)));
    assert!(!c.apply("aim_humanx", AimVal::Bool(true)));
    assert_eq!(
        AimHumanConfig {
            peak_warp: f32::NAN,
            spring_omega: f32::INFINITY,
            ..AimHumanConfig::default_const()
        }
        .clamped(),
        AimHumanConfig {
            peak_warp: 0.5,
            spring_omega: 60.0,
            ..AimHumanConfig::default_const()
        }
    );

    // Entries are bare values; parsed back they restore the config exactly.
    let defaults = AimHumanConfig::default_const();
    let entries = defaults.toml_entries();
    assert_eq!(entries.len(), keys.len());
    assert_eq!(entries[0], ("aim_human", "false".to_string()));
    assert_eq!(entries[1], ("aim_flick_deg", "5".to_string()));
    assert_eq!(entries[2], ("aim_react_mu_ms", "220".to_string()));
    assert_eq!(entries[25], ("aim_seed", "0".to_string()));
    let mut restored = AimHumanConfig {
        enabled: true,
        seed: 99,
        react_mu_ms: 20.0,
        ..AimHumanConfig::default_const()
    };
    for (k, v) in &entries {
        let val = match v.as_str() {
            "true" => AimVal::Bool(true),
            "false" => AimVal::Bool(false),
            s if s.parse::<u32>().is_ok() => AimVal::U32(s.parse().unwrap()),
            s => AimVal::F32(s.parse().unwrap()),
        };
        assert!(restored.apply(k, val), "{k}={v}");
    }
    assert_eq!(restored, defaults);
}

#[test]
fn arbiter_human_path_waits_out_the_reaction_inside_the_mouse_gate() {
    let inp = |now_ms: u64, seq: u64, owner| PredictiveArbiterInput {
        now_ms,
        matrix_seq: seq,
        owner,
        combat_aim_dir: Some([0.5, 0.0, 0.866_025]),
        ..PredictiveArbiterInput::default()
    };
    let human = AimHumanConfig {
        enabled: true,
        react_sigma_ms: 0.0,
        react_tau_ms: 0.0,
        seed: 3,
        ..quiet()
    };
    // Disabled (the default): the snap path fires on the first eligible tick, as today.
    let mut arb = PredictiveInputArbiter::new();
    arb.set_combat_aim_smoothness(0.0);
    assert_ne!(
        arb.step(&inp(0, 1, FlatInputOwner::CombatAim))
            .frame
            .mouse_dx,
        0
    );

    // Enabled: silent through the reaction, first pulse tick at 238 ms (224 ms plans).
    let mut arb = PredictiveInputArbiter::new();
    arb.set_combat_aim_smoothness(0.0);
    arb.set_aim_human(human);
    let first = (0usize..40)
        .find(|&tick| {
            let t = tick as u64 * STEP_MS;
            arb.step(&inp(t, tick as u64 + 1, FlatInputOwner::CombatAim))
                .frame
                .mouse_dx
                != 0
        })
        .unwrap();
    assert_eq!(tick_ms(first), 238.0);

    // The per-camera-frame gate still holds: one frame gets at most one mouse event.
    let mut arb = PredictiveInputArbiter::new();
    arb.set_aim_human(human);
    let emissions = (0usize..60)
        .filter(|&tick| {
            let t = tick as u64 * STEP_MS;
            let f = arb.step(&inp(t, 7, FlatInputOwner::CombatAim)).frame;
            f.mouse_dx != 0 || f.mouse_dy != 0
        })
        .count();
    assert_eq!(emissions, 1);

    // D12: the phase clock survives an owner switch; a pending reaction is not restarted.
    let mut arb = PredictiveInputArbiter::new();
    arb.set_aim_human(AimHumanConfig {
        react_mu_ms: 1000.0,
        ..human
    });
    let mut first = None;
    for tick in 0..120usize {
        let owner = if (7..=71).contains(&tick) {
            FlatInputOwner::Locomotion
        } else {
            FlatInputOwner::CombatAim
        };
        let t = tick as u64 * STEP_MS;
        if arb.step(&inp(t, tick as u64 + 1, owner)).frame.mouse_dx != 0 && first.is_none() {
            first = Some(tick);
        }
    }
    // 1008 ms: back on CombatAim (release frame); 1022 ms: plans; 1036 ms: moves.
    assert_eq!(first, Some(74));
}

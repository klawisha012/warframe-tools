//! Human-like camera aiming generator (ADR-0033): reaction delay → ballistic pulse →
//! corrective sub-movements → noisy Track servo. Opt-in for `FlatInputOwner::CombatAim` through
//! [`AimHumanConfig::enabled`]; the S-curve and snap camera paths stay the default.
//!
//! shortcut: event tempo is the existing game-frame gate (~14 ms, irregular); the research ISI layer is unconfirmed and not modelled.

use std::f32::consts::{PI, TAU};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Fitts target width `W = 1.6°` (12 px at 420 px/rad).
const TARGET_W_RAD: f32 = 1.6 * PI / 180.0;
/// Track servo deadzone (combat's existing deadzone).
const TRACK_DEADZONE_RAD: f32 = 0.003;
/// EMA weight of the target-velocity feed-forward.
const TARGET_VEL_ALPHA: f32 = 0.3;
/// Corrective sub-movements allowed after the primary pulse.
const MAX_CORRECTIONS: u8 = 2;
const MIN_REACTION_S: f32 = 0.020;

/// Wire value of one `aim_*` tune key (this crate has no `serde_json`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AimVal {
    Bool(bool),
    U32(u32),
    F32(f32),
}

const KEYS: [&str; 26] = [
    "aim_human",
    "aim_flick_deg",
    "aim_react_mu_ms",
    "aim_react_sigma_ms",
    "aim_react_tau_ms",
    "aim_fitts_a_ms",
    "aim_fitts_b_ms",
    "aim_peak_warp",
    "aim_pulse_depth_min",
    "aim_pulse_depth_max",
    "aim_overshoot_min_deg",
    "aim_overshoot_prob",
    "aim_overshoot_mag_min",
    "aim_overshoot_mag_max",
    "aim_correction_frac",
    "aim_tremor_hz_min",
    "aim_tremor_hz_max",
    "aim_tremor_amp_px_min",
    "aim_tremor_amp_px_max",
    "aim_speed_gate_px_s",
    "aim_sdn_k",
    "aim_drift_sigma_px",
    "aim_drift_theta_ms",
    "aim_spring_omega",
    "aim_spring_zeta",
    "aim_seed",
];

/// Opt-in human-like aiming parameters in the units the UI shows: degrees, milliseconds, pixels.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AimHumanConfig {
    /// `aim_human`
    pub enabled: bool,
    /// `aim_flick_deg`: error jump that starts a new acquisition.
    pub flick_deg: f32,
    /// `aim_react_mu_ms`: reaction core (ex-Gaussian μ).
    pub react_mu_ms: f32,
    /// `aim_react_sigma_ms`: reaction spread (σ).
    pub react_sigma_ms: f32,
    /// `aim_react_tau_ms`: reaction tail (τ).
    pub react_tau_ms: f32,
    /// `aim_fitts_a_ms`: Fitts intercept (root form).
    pub fitts_a_ms: f32,
    /// `aim_fitts_b_ms`: Fitts slope.
    pub fitts_b_ms: f32,
    /// `aim_peak_warp`: time warp; 0.75 → velocity peak at 35 % of MT, 1.0 → symmetric.
    pub peak_warp: f32,
    /// `aim_pulse_depth_min`: the pulse covers min…max of the error.
    pub pulse_depth_min: f32,
    /// `aim_pulse_depth_max`
    pub pulse_depth_max: f32,
    /// `aim_overshoot_min_deg`: "far" threshold for overshoot eligibility.
    pub overshoot_min_deg: f32,
    /// `aim_overshoot_prob`: overshoot probability on far moves.
    pub overshoot_prob: f32,
    /// `aim_overshoot_mag_min`: overshoot magnitude range.
    pub overshoot_mag_min: f32,
    /// `aim_overshoot_mag_max`
    pub overshoot_mag_max: f32,
    /// `aim_correction_frac`: residual above frac × original distance triggers a corrective pulse.
    pub correction_frac: f32,
    /// `aim_tremor_hz_min`: tremor frequency band.
    pub tremor_hz_min: f32,
    /// `aim_tremor_hz_max`
    pub tremor_hz_max: f32,
    /// `aim_tremor_amp_px_min`: tremor amplitude band.
    pub tremor_amp_px_min: f32,
    /// `aim_tremor_amp_px_max`
    pub tremor_amp_px_max: f32,
    /// `aim_speed_gate_px_s`: tremor is suppressed above this speed.
    pub speed_gate_px_s: f32,
    /// `aim_sdn_k`: speed-proportional noise on each delta.
    pub sdn_k: f32,
    /// `aim_drift_sigma_px`: OU drift stationary std.
    pub drift_sigma_px: f32,
    /// `aim_drift_theta_ms`: OU drift return time.
    pub drift_theta_ms: f32,
    /// `aim_spring_omega`: Track servo stiffness (rad/s).
    pub spring_omega: f32,
    /// `aim_spring_zeta`: Track damping.
    pub spring_zeta: f32,
    /// `aim_seed`: 0 = clock; fixed = repeatable draws.
    pub seed: u32,
}

impl AimHumanConfig {
    pub const fn default_const() -> Self {
        Self {
            enabled: false,
            flick_deg: 5.0,
            react_mu_ms: 220.0,
            react_sigma_ms: 50.0,
            react_tau_ms: 150.0,
            fitts_a_ms: 13.0,
            fitts_b_ms: 108.0,
            peak_warp: 0.75,
            pulse_depth_min: 0.92,
            pulse_depth_max: 0.97,
            overshoot_min_deg: 15.0,
            overshoot_prob: 0.18,
            overshoot_mag_min: 1.02,
            overshoot_mag_max: 1.08,
            correction_frac: 0.10,
            tremor_hz_min: 8.0,
            tremor_hz_max: 12.0,
            tremor_amp_px_min: 0.15,
            tremor_amp_px_max: 0.55,
            speed_gate_px_s: 300.0,
            sdn_k: 0.04,
            drift_sigma_px: 0.5,
            drift_theta_ms: 2800.0,
            spring_omega: 14.0,
            spring_zeta: 1.0,
            seed: 0,
        }
    }

    /// Per-field clamp to the §4 ranges; the four min/max pairs are ordered (swap if min > max).
    pub fn clamped(mut self) -> Self {
        // A non-finite value can only arrive through a struct literal; NaN falls back to the range minimum.
        fn fin(v: f32, lo: f32, hi: f32) -> f32 {
            if v.is_nan() {
                lo
            } else {
                v.clamp(lo, hi)
            }
        }
        self.flick_deg = fin(self.flick_deg, 1.0, 60.0);
        self.react_mu_ms = fin(self.react_mu_ms, 20.0, 1000.0);
        self.react_sigma_ms = fin(self.react_sigma_ms, 0.0, 300.0);
        self.react_tau_ms = fin(self.react_tau_ms, 0.0, 500.0);
        self.fitts_a_ms = fin(self.fitts_a_ms, 0.0, 200.0);
        self.fitts_b_ms = fin(self.fitts_b_ms, 10.0, 500.0);
        self.peak_warp = fin(self.peak_warp, 0.5, 1.0);
        self.pulse_depth_min = fin(self.pulse_depth_min, 0.5, 1.0);
        self.pulse_depth_max = fin(self.pulse_depth_max, 0.5, 1.0);
        (self.pulse_depth_min, self.pulse_depth_max) = (
            self.pulse_depth_min.min(self.pulse_depth_max),
            self.pulse_depth_min.max(self.pulse_depth_max),
        );
        self.overshoot_min_deg = fin(self.overshoot_min_deg, 0.0, 180.0);
        self.overshoot_prob = fin(self.overshoot_prob, 0.0, 1.0);
        self.overshoot_mag_min = fin(self.overshoot_mag_min, 1.0, 1.3);
        self.overshoot_mag_max = fin(self.overshoot_mag_max, 1.0, 1.3);
        (self.overshoot_mag_min, self.overshoot_mag_max) = (
            self.overshoot_mag_min.min(self.overshoot_mag_max),
            self.overshoot_mag_min.max(self.overshoot_mag_max),
        );
        self.correction_frac = fin(self.correction_frac, 0.01, 1.0);
        self.tremor_hz_min = fin(self.tremor_hz_min, 0.0, 30.0);
        self.tremor_hz_max = fin(self.tremor_hz_max, 0.0, 30.0);
        (self.tremor_hz_min, self.tremor_hz_max) = (
            self.tremor_hz_min.min(self.tremor_hz_max),
            self.tremor_hz_min.max(self.tremor_hz_max),
        );
        self.tremor_amp_px_min = fin(self.tremor_amp_px_min, 0.0, 5.0);
        self.tremor_amp_px_max = fin(self.tremor_amp_px_max, 0.0, 5.0);
        (self.tremor_amp_px_min, self.tremor_amp_px_max) = (
            self.tremor_amp_px_min.min(self.tremor_amp_px_max),
            self.tremor_amp_px_min.max(self.tremor_amp_px_max),
        );
        self.speed_gate_px_s = fin(self.speed_gate_px_s, 0.0, 5000.0);
        self.sdn_k = fin(self.sdn_k, 0.0, 1.0);
        self.drift_sigma_px = fin(self.drift_sigma_px, 0.0, 10.0);
        self.drift_theta_ms = fin(self.drift_theta_ms, 50.0, 5000.0);
        self.spring_omega = fin(self.spring_omega, 2.0, 60.0);
        self.spring_zeta = fin(self.spring_zeta, 0.3, 1.5);
        self
    }

    /// `true` for exactly the `aim_*` wire keys.
    pub fn is_key(key: &str) -> bool {
        KEYS.contains(&key)
    }

    /// The wire keys in §4 order.
    pub fn keys() -> &'static [&'static str] {
        &KEYS
    }

    pub fn get(&self, key: &str) -> Option<AimVal> {
        Some(match key {
            "aim_human" => AimVal::Bool(self.enabled),
            "aim_seed" => AimVal::U32(self.seed),
            "aim_flick_deg" => AimVal::F32(self.flick_deg),
            "aim_react_mu_ms" => AimVal::F32(self.react_mu_ms),
            "aim_react_sigma_ms" => AimVal::F32(self.react_sigma_ms),
            "aim_react_tau_ms" => AimVal::F32(self.react_tau_ms),
            "aim_fitts_a_ms" => AimVal::F32(self.fitts_a_ms),
            "aim_fitts_b_ms" => AimVal::F32(self.fitts_b_ms),
            "aim_peak_warp" => AimVal::F32(self.peak_warp),
            "aim_pulse_depth_min" => AimVal::F32(self.pulse_depth_min),
            "aim_pulse_depth_max" => AimVal::F32(self.pulse_depth_max),
            "aim_overshoot_min_deg" => AimVal::F32(self.overshoot_min_deg),
            "aim_overshoot_prob" => AimVal::F32(self.overshoot_prob),
            "aim_overshoot_mag_min" => AimVal::F32(self.overshoot_mag_min),
            "aim_overshoot_mag_max" => AimVal::F32(self.overshoot_mag_max),
            "aim_correction_frac" => AimVal::F32(self.correction_frac),
            "aim_tremor_hz_min" => AimVal::F32(self.tremor_hz_min),
            "aim_tremor_hz_max" => AimVal::F32(self.tremor_hz_max),
            "aim_tremor_amp_px_min" => AimVal::F32(self.tremor_amp_px_min),
            "aim_tremor_amp_px_max" => AimVal::F32(self.tremor_amp_px_max),
            "aim_speed_gate_px_s" => AimVal::F32(self.speed_gate_px_s),
            "aim_sdn_k" => AimVal::F32(self.sdn_k),
            "aim_drift_sigma_px" => AimVal::F32(self.drift_sigma_px),
            "aim_drift_theta_ms" => AimVal::F32(self.drift_theta_ms),
            "aim_spring_omega" => AimVal::F32(self.spring_omega),
            "aim_spring_zeta" => AimVal::F32(self.spring_zeta),
            _ => return None,
        })
    }

    /// Clamps and writes; `false` on unknown key or type mismatch (`F32` is accepted for `U32`
    /// when integral and `>= 0`).
    pub fn apply(&mut self, key: &str, v: AimVal) -> bool {
        let x = match v {
            AimVal::Bool(b) if key == "aim_human" => {
                self.enabled = b;
                return true;
            }
            AimVal::Bool(_) => return false,
            AimVal::U32(n) => n as f32,
            AimVal::F32(x) if x.is_finite() => x,
            AimVal::F32(_) => return false,
        };
        match key {
            "aim_seed" => {
                if x < 0.0 || x.fract() != 0.0 {
                    return false;
                }
                self.seed = x as u32;
            }
            "aim_flick_deg" => self.flick_deg = x,
            "aim_react_mu_ms" => self.react_mu_ms = x,
            "aim_react_sigma_ms" => self.react_sigma_ms = x,
            "aim_react_tau_ms" => self.react_tau_ms = x,
            "aim_fitts_a_ms" => self.fitts_a_ms = x,
            "aim_fitts_b_ms" => self.fitts_b_ms = x,
            "aim_peak_warp" => self.peak_warp = x,
            "aim_pulse_depth_min" => self.pulse_depth_min = x,
            "aim_pulse_depth_max" => self.pulse_depth_max = x,
            "aim_overshoot_min_deg" => self.overshoot_min_deg = x,
            "aim_overshoot_prob" => self.overshoot_prob = x,
            "aim_overshoot_mag_min" => self.overshoot_mag_min = x,
            "aim_overshoot_mag_max" => self.overshoot_mag_max = x,
            "aim_correction_frac" => self.correction_frac = x,
            "aim_tremor_hz_min" => self.tremor_hz_min = x,
            "aim_tremor_hz_max" => self.tremor_hz_max = x,
            "aim_tremor_amp_px_min" => self.tremor_amp_px_min = x,
            "aim_tremor_amp_px_max" => self.tremor_amp_px_max = x,
            "aim_speed_gate_px_s" => self.speed_gate_px_s = x,
            "aim_sdn_k" => self.sdn_k = x,
            "aim_drift_sigma_px" => self.drift_sigma_px = x,
            "aim_drift_theta_ms" => self.drift_theta_ms = x,
            "aim_spring_omega" => self.spring_omega = x,
            "aim_spring_zeta" => self.spring_zeta = x,
            _ => return false,
        }
        *self = self.clamped();
        true
    }

    /// `(key, value)` pairs formatted like `locomotion_entries()`: bare bools and numbers.
    pub fn toml_entries(&self) -> Vec<(&'static str, String)> {
        Self::keys()
            .iter()
            .filter_map(|k| {
                let v = match self.get(k)? {
                    AimVal::Bool(b) => b.to_string(),
                    AimVal::U32(n) => n.to_string(),
                    AimVal::F32(x) => x.to_string(),
                };
                Some((*k, v))
            })
            .collect()
    }
}

/// rad / s view used by the generator; keeps `enabled` and `seed`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AimHumanParams {
    pub enabled: bool,
    pub seed: u32,
    flick_rad: f32,
    react_mu_s: f32,
    react_sigma_s: f32,
    react_tau_s: f32,
    fitts_a_s: f32,
    fitts_b_s: f32,
    peak_warp: f32,
    pulse_depth_min: f32,
    pulse_depth_max: f32,
    overshoot_min_rad: f32,
    overshoot_prob: f32,
    overshoot_mag_min: f32,
    overshoot_mag_max: f32,
    correction_frac: f32,
    tremor_hz_min: f32,
    tremor_hz_max: f32,
    tremor_amp_px_min: f32,
    tremor_amp_px_max: f32,
    speed_gate_px_s: f32,
    sdn_k: f32,
    drift_sigma_px: f32,
    drift_theta_s: f32,
    spring_omega: f32,
    spring_zeta: f32,
}

impl AimHumanParams {
    pub fn from_config(c: AimHumanConfig) -> Self {
        const MS: f32 = 0.001;
        Self {
            enabled: c.enabled,
            seed: c.seed,
            flick_rad: c.flick_deg.to_radians(),
            react_mu_s: c.react_mu_ms * MS,
            react_sigma_s: c.react_sigma_ms * MS,
            react_tau_s: c.react_tau_ms * MS,
            fitts_a_s: c.fitts_a_ms * MS,
            fitts_b_s: c.fitts_b_ms * MS,
            peak_warp: c.peak_warp,
            pulse_depth_min: c.pulse_depth_min,
            pulse_depth_max: c.pulse_depth_max,
            overshoot_min_rad: c.overshoot_min_deg.to_radians(),
            overshoot_prob: c.overshoot_prob,
            overshoot_mag_min: c.overshoot_mag_min,
            overshoot_mag_max: c.overshoot_mag_max,
            correction_frac: c.correction_frac,
            tremor_hz_min: c.tremor_hz_min,
            tremor_hz_max: c.tremor_hz_max,
            tremor_amp_px_min: c.tremor_amp_px_min,
            tremor_amp_px_max: c.tremor_amp_px_max,
            speed_gate_px_s: c.speed_gate_px_s,
            sdn_k: c.sdn_k,
            drift_sigma_px: c.drift_sigma_px,
            drift_theta_s: c.drift_theta_ms * MS,
            spring_omega: c.spring_omega,
            spring_zeta: c.spring_zeta,
        }
    }
}

/// Deterministic SplitMix64 generator (no external dependency).
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `[0, 1)` with 24-bit resolution.
    pub fn f32_01(&mut self) -> f32 {
        ((self.next_u64() >> 40) as u32 as f32) / (1u32 << 24) as f32
    }

    pub fn uniform(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f32_01()
    }

    /// Box–Muller standard normal.
    pub fn gauss(&mut self) -> f32 {
        let u1 = self.f32_01().max(1.0 / (1u32 << 24) as f32);
        (-2.0 * u1.ln()).sqrt() * (TAU * self.f32_01()).cos()
    }

    /// Exponential draw with mean `tau`.
    pub fn expovariate(&mut self, tau: f32) -> f32 {
        -(1.0 - self.f32_01()).ln() * tau
    }

    pub fn bernoulli(&mut self, p: f32) -> bool {
        self.f32_01() < p
    }
}

/// Current acquisition phase of [`HumanAimState`] (observable for tests and telemetry).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Track,
    React {
        until_ms: u64,
    },
    Pulse {
        t0_ms: u64,
        mt_s: f32,
        total: [f32; 2],
        frac_prev: f32,
        sub: u8,
        d0: f32,
    },
}

#[derive(Clone, Copy, Debug)]
struct Tremor {
    phase: f32,
    hz: f32,
    amp: f32,
    /// Last emitted tremor position; held while the hand is faster than the speed gate.
    pos: f32,
}

/// Phase machine + RNG + noise state of the human-like camera. One instance per arbiter.
#[derive(Clone, Debug)]
pub struct HumanAimState {
    phase: Phase,
    rng: Rng,
    /// Track servo velocity (rad/s).
    spring_vel: [f32; 2],
    /// EMA of the target motion our own deltas did not cause (feed-forward, rad/s).
    target_vel: [f32; 2],
    prev_err: Option<[f32; 2]>,
    /// OU position drift per axis (rad).
    drift: [f32; 2],
    tremor: [Tremor; 2],
    prev_noise_pos: [f32; 2],
    prev_omega: [f32; 2],
}

impl Default for HumanAimState {
    fn default() -> Self {
        Self::new()
    }
}

impl HumanAimState {
    /// Clock-seeded state; tests call [`Self::reseed`] with a fixed seed.
    pub fn new() -> Self {
        Self {
            phase: Phase::Track,
            rng: Rng::new(clock_seed()),
            spring_vel: [0.0; 2],
            target_vel: [0.0; 2],
            prev_err: None,
            drift: [0.0; 2],
            tremor: [Tremor {
                phase: 0.0,
                hz: 0.0,
                amp: 0.0,
                pos: 0.0,
            }; 2],
            prev_noise_pos: [0.0; 2],
            prev_omega: [0.0; 2],
        }
    }

    /// Back to `Track` with a resting servo; never touches the RNG or the tremor oscillators.
    pub fn reset(&mut self) {
        self.phase = Phase::Track;
        self.spring_vel = [0.0; 2];
        self.target_vel = [0.0; 2];
        self.prev_err = None;
        self.drift = [0.0; 2];
        self.prev_noise_pos = [0.0; 2];
        self.prev_omega = [0.0; 2];
    }

    /// `0` = clock seed.
    pub fn reseed(&mut self, seed: u32) {
        self.rng = Rng::new(if seed == 0 { clock_seed() } else { seed as u64 });
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// One camera tick: returns `(dyaw, dpitch, (omega_yaw, omega_pitch), (alpha_yaw, alpha_pitch))`
    /// in radians, rad/s and rad/s². `applied` is the delta the previous tick really emitted
    /// (after the quantizer rounded it to mouse counts): crediting the continuous delta instead
    /// reads the rounding error as target motion and buzzes the aim by one count every tick.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        err_yaw: f32,
        err_pitch: f32,
        now_ms: u64,
        dt: f32,
        p: &AimHumanParams,
        v_cap: f32,
        a_cap: f32,
        px_per_rad_x: f32,
        px_per_rad_y: f32,
        applied: (f32, f32),
    ) -> (f32, f32, (f32, f32), (f32, f32)) {
        let px = [px_per_rad_x, px_per_rad_y];
        let err = [err_yaw, err_pitch];
        let applied = [applied.0, applied.1];
        let d = err[0].hypot(err[1]);

        // 1. Acquisition: an error jump from Track, or a target that turned > 60° away mid-pulse.
        let new_target = match self.phase {
            Phase::Track => d > p.flick_rad,
            Phase::Pulse { total, .. } => {
                let tn = total[0].hypot(total[1]);
                d > p.flick_rad
                    && tn > 0.0
                    && (err[0] * total[0] + err[1] * total[1]) / (d * tn) < 0.5
            }
            Phase::React { .. } => false,
        };
        if new_target {
            self.start_react(now_ms, p, px);
        }

        // 2. Motion per phase. The pulse is planned in error space and runs open-loop.
        let mut motion = [0.0f32; 2];
        match self.phase {
            Phase::React { until_ms } => {
                if now_ms >= until_ms {
                    self.plan_pulse(err, d, now_ms, 0, p, v_cap, a_cap);
                }
            }
            Phase::Pulse {
                t0_ms,
                mt_s,
                total,
                frac_prev,
                sub,
                d0,
            } => {
                let s = (now_ms.saturating_sub(t0_ms) as f32 / 1000.0 / mt_s).min(1.0);
                let u = s.powf(p.peak_warp);
                let f = u * u * u * (10.0 - 15.0 * u + 6.0 * u * u);
                motion = [total[0] * (f - frac_prev), total[1] * (f - frac_prev)];
                if s < 1.0 {
                    self.phase = Phase::Pulse {
                        t0_ms,
                        mt_s,
                        total,
                        frac_prev: f,
                        sub,
                        d0,
                    };
                } else if sub < MAX_CORRECTIONS
                    && d > p.correction_frac * d0
                    && d > 2.0 * TRACK_DEADZONE_RAD
                {
                    self.plan_pulse(err, d, now_ms, sub + 1, p, v_cap, a_cap);
                } else {
                    self.phase = Phase::Track;
                }
            }
            Phase::Track => {
                let w = p.spring_omega;
                if d > TRACK_DEADZONE_RAD {
                    for a in 0..2 {
                        self.spring_vel[a] +=
                            (w * w * err[a] - 2.0 * p.spring_zeta * w * self.spring_vel[a]) * dt;
                    }
                } else {
                    self.spring_vel = [0.0; 2];
                }
                if let Some(pe) = self.prev_err {
                    for a in 0..2 {
                        let target_step = (err[a] - pe[a] + applied[a]) / dt;
                        self.target_vel[a] += TARGET_VEL_ALPHA * (target_step - self.target_vel[a]);
                    }
                }
                for a in 0..2 {
                    motion[a] = (self.spring_vel[a] + self.target_vel[a]) * dt;
                }
            }
        }

        // 3. Noise as position processes; only the tick-to-tick difference is emitted.
        let decay = (-dt / p.drift_theta_s).exp();
        let kick = p.drift_sigma_px * (1.0 - decay * decay).sqrt();
        let speed = motion[0].hypot(motion[1]) / dt;
        let mut noise_pos = [0.0f32; 2];
        for a in 0..2 {
            self.drift[a] = self.drift[a] * decay + kick / px[a] * self.rng.gauss();
            let t = &mut self.tremor[a];
            t.phase += TAU * t.hz * dt;
            t.hz += 0.01 * (self.rng.uniform(p.tremor_hz_min, p.tremor_hz_max) - t.hz);
            if speed * px[a] < p.speed_gate_px_s {
                t.pos = t.amp * t.phase.sin();
            }
            noise_pos[a] = self.drift[a] + t.pos;
        }

        // 4. Caps + bookkeeping.
        let (v_lim, a_lim) = (v_cap * dt, a_cap * dt * dt);
        let (mut delta, mut omega, mut alpha) = ([0.0f32; 2], [0.0f32; 2], [0.0f32; 2]);
        for a in 0..2 {
            let mut x = motion[a] + noise_pos[a] - self.prev_noise_pos[a];
            if x != 0.0 {
                x *= 1.0 + p.sdn_k * self.rng.gauss();
            }
            // Centred on the previous velocity carried over this tick: dt changes between live
            // ticks (14..18 ms), and a window around the previous delta would let alpha overshoot.
            let carried = self.prev_omega[a] * dt;
            x = x
                .clamp(-v_lim, v_lim)
                .clamp(carried - a_lim, carried + a_lim);
            delta[a] = x;
            omega[a] = x / dt;
            alpha[a] = (omega[a] - self.prev_omega[a]) / dt;
        }
        self.prev_err = Some(err);
        self.prev_noise_pos = noise_pos;
        self.prev_omega = omega;
        (
            delta[0],
            delta[1],
            (omega[0], omega[1]),
            (alpha[0], alpha[1]),
        )
    }

    fn start_react(&mut self, now_ms: u64, p: &AimHumanParams, px: [f32; 2]) {
        // shortcut: reaction delay is not scaled by distance; a 6° re-flick waits the same ~220 ms as a 40° one. Expose or scale if live traces show it.
        let delay =
            p.react_mu_s + p.react_sigma_s * self.rng.gauss() + self.rng.expovariate(p.react_tau_s);
        self.phase = Phase::React {
            until_ms: now_ms + (delay.max(MIN_REACTION_S) * 1000.0).round() as u64,
        };
        self.spring_vel = [0.0; 2];
        for a in 0..2 {
            // The first movement starts the oscillator inside its band; from 0 Hz it would ramp in
            // over ~2 s and then sit at the band mean regardless of the band.
            if self.tremor[a].hz == 0.0 {
                self.tremor[a].hz = self.rng.uniform(p.tremor_hz_min, p.tremor_hz_max);
            }
            self.tremor[a].amp = self.rng.uniform(p.tremor_amp_px_min, p.tremor_amp_px_max) / px[a];
        }
    }

    /// The primary pulse covers a sampled depth of the error, or overshoots on far targets; a
    /// corrective sub-movement is a full-depth, faster (W × 4) flick over the residual.
    fn plan_pulse(
        &mut self,
        err: [f32; 2],
        d: f32,
        now_ms: u64,
        sub: u8,
        p: &AimHumanParams,
        v_cap: f32,
        a_cap: f32,
    ) {
        let (amp, width) = if sub > 0 {
            (d, 4.0 * TARGET_W_RAD)
        } else {
            let depth = self.rng.uniform(p.pulse_depth_min, p.pulse_depth_max);
            let amp = if d > p.overshoot_min_rad && self.rng.bernoulli(p.overshoot_prob) {
                d * self.rng.uniform(p.overshoot_mag_min, p.overshoot_mag_max)
            } else {
                d * depth
            };
            (amp, TARGET_W_RAD)
        };
        let mt = (p.fitts_a_s + p.fitts_b_s * (d / width).sqrt())
            .max(2.0 * amp / v_cap)
            .max((6.5 * amp / a_cap).sqrt())
            .max(0.001);
        let unit = if d > 0.0 {
            [err[0] / d, err[1] / d]
        } else {
            [0.0; 2]
        };
        self.phase = Phase::Pulse {
            t0_ms: now_ms,
            mt_s: mt,
            total: [unit[0] * amp, unit[1] * amp],
            frac_prev: 0.0,
            sub,
            d0: d,
        };
    }
}

fn clock_seed() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64)
}

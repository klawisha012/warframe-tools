//! Online parkour impulse calibration, closed-form ballistic pitch solver,
//! parabolic 3D capsule tube sweep, and analytical landing prediction (`#171`).

use wf_spatial::physics::PhysicsModel;
use wf_spatial::physx::{DynamicObstacle, Geometry};

use crate::nav_v2::ahead::sweep_corridor_forward;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImpulseKind {
    BulletJump,
    AirRoll,
    DoubleJump,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImpulseObservation {
    pub kind: ImpulseKind,
    pub pitch_rad: f32,
    pub elapsed_s: f32,
    pub measured_vh: f32,
    pub measured_vy: f32,
    pub clearance_m: f32,
    pub wall_contact: bool,
    pub in_updraft: bool,
}

const OBS_ELAPSED_MIN_S: f32 = 0.06;
const OBS_ELAPSED_MAX_S: f32 = 0.22;
const OBS_MIN_CLEARANCE_M: f32 = 0.75;

const BJ_VH_MIN: f32 = 12.0;
const BJ_VH_MAX: f32 = 46.0;
const BJ_VV_MIN: f32 = 3.0;
const BJ_VV_MAX: f32 = 18.0;
const BJ_PITCH_VV_MIN: f32 = 4.0;
const BJ_PITCH_VV_MAX: f32 = 22.0;
const AIR_ROLL_BOOST_MIN: f32 = 2.0;
const AIR_ROLL_BOOST_MAX: f32 = 18.0;
const DOUBLE_JUMP_VV_MIN: f32 = 4.5;
const DOUBLE_JUMP_VV_MAX: f32 = 16.0;

const RLS_LAMBDA: f32 = 0.75;
const RLS_P_INIT: f32 = 6.0;
const RLS_P_MIN: f32 = 0.25;
const RLS_P_MAX: f32 = 6.0;

#[derive(Clone, Debug)]
pub struct ImpulseCalibrator {
    model: PhysicsModel,
    samples: u32,
    p_vh: f32,
    /// Symmetric 2x2 RLS covariance `[p00, p01, p11]` for `[bj_vv, bj_pitch_vv]`.
    p_vy: [f32; 3],
    p_roll: f32,
    p_dj: f32,
}

impl ImpulseCalibrator {
    pub fn new(base: PhysicsModel) -> Self {
        Self {
            model: base,
            samples: 0,
            p_vh: RLS_P_INIT,
            p_vy: [RLS_P_INIT, 0.0, RLS_P_INIT],
            p_roll: RLS_P_INIT,
            p_dj: RLS_P_INIT,
        }
    }

    pub fn reset(&mut self, base: PhysicsModel) {
        *self = Self::new(base);
    }

    /// Incorporates one clean unobstructed impulse observation into the calibrated [`PhysicsModel`].
    /// Returns `true` when accepted and applied, or `false` when filtered out.
    pub fn observe(&mut self, obs: ImpulseObservation) -> bool {
        if obs.wall_contact
            || obs.in_updraft
            || !obs.elapsed_s.is_finite()
            || !(OBS_ELAPSED_MIN_S..=OBS_ELAPSED_MAX_S).contains(&obs.elapsed_s)
            || !obs.clearance_m.is_finite()
            || obs.clearance_m < OBS_MIN_CLEARANCE_M
            || !obs.pitch_rad.is_finite()
            || !obs.measured_vh.is_finite()
            || !obs.measured_vy.is_finite()
            || obs.measured_vh < 0.0
        {
            return false;
        }

        let g = self.model.gravity.max(0.0);
        let drag = self.model.air_drag.max(0.0);
        let vh0 = obs.measured_vh * (drag * obs.elapsed_s).exp();
        let vy0 = obs.measured_vy + g * obs.elapsed_s;

        match obs.kind {
            ImpulseKind::BulletJump => {
                if obs.measured_vh < 2.0 {
                    return false;
                }
                let cos_p = obs.pitch_rad.cos();
                if cos_p >= 0.35 {
                    let target_vh = (vh0 / cos_p.max(0.28)).clamp(BJ_VH_MIN, BJ_VH_MAX);
                    self.model.bj_vh =
                        rls_1d_update(self.model.bj_vh, target_vh, &mut self.p_vh, BJ_VH_MIN, BJ_VH_MAX);
                }

                // 2-parameter bounded RLS on `vy0 = bj_vv + sin(pitch) * bj_pitch_vv`.
                let s = obs.pitch_rad.sin();
                let [p00, p01, p11] = self.p_vy;
                let px0 = p00 + p01 * s;
                let px1 = p01 + p11 * s;
                let denom = (RLS_LAMBDA + px0 + s * px1).max(1e-4);
                let k0 = px0 / denom;
                let k1 = px1 / denom;
                let clamped_vy0 = vy0.clamp(BJ_VV_MIN, BJ_VV_MAX + BJ_PITCH_VV_MAX);
                let err = clamped_vy0 - (self.model.bj_vv + s * self.model.bj_pitch_vv);

                self.model.bj_vv = (self.model.bj_vv + k0 * err).clamp(BJ_VV_MIN, BJ_VV_MAX);
                self.model.bj_pitch_vv =
                    (self.model.bj_pitch_vv + k1 * err).clamp(BJ_PITCH_VV_MIN, BJ_PITCH_VV_MAX);

                let np00 = ((p00 - k0 * px0) / RLS_LAMBDA).clamp(RLS_P_MIN, RLS_P_MAX);
                let np11 = ((p11 - k1 * px1) / RLS_LAMBDA).clamp(RLS_P_MIN, RLS_P_MAX);
                let max_off = 0.90 * (np00 * np11).sqrt();
                let np01 = ((p01 - k0 * px1) / RLS_LAMBDA).clamp(-max_off, max_off);
                self.p_vy = [np00, np01, np11];
            }
            ImpulseKind::AirRoll => {
                if vh0 <= self.model.bj_vh + 0.5 {
                    return false;
                }
                let est_boost = (vh0 - self.model.bj_vh).clamp(AIR_ROLL_BOOST_MIN, AIR_ROLL_BOOST_MAX);
                self.model.air_roll_boost = rls_1d_update(
                    self.model.air_roll_boost,
                    est_boost,
                    &mut self.p_roll,
                    AIR_ROLL_BOOST_MIN,
                    AIR_ROLL_BOOST_MAX,
                );
            }
            ImpulseKind::DoubleJump => {
                let target_dj = vy0.clamp(DOUBLE_JUMP_VV_MIN, DOUBLE_JUMP_VV_MAX);
                self.model.double_jump_vv = rls_1d_update(
                    self.model.double_jump_vv,
                    target_dj,
                    &mut self.p_dj,
                    DOUBLE_JUMP_VV_MIN,
                    DOUBLE_JUMP_VV_MAX,
                );
            }
        }

        self.samples = self.samples.saturating_add(1);
        true
    }

    pub fn calibrated_model(&self) -> PhysicsModel {
        self.model
    }

    pub fn sample_count(&self) -> u32 {
        self.samples
    }
}

#[inline]
fn rls_1d_update(cur: f32, target: f32, p: &mut f32, lo: f32, hi: f32) -> f32 {
    let k = *p / (RLS_LAMBDA + *p);
    let next = (cur + k * (target - cur)).clamp(lo, hi);
    *p = ((*p * (1.0 - k)) / RLS_LAMBDA).clamp(RLS_P_MIN, RLS_P_MAX);
    next
}

pub const DEFAULT_CAPSULE_HEAD_MARGIN_M: f32 = 1.25;

const BJ_MIN_VY: f32 = 2.2;
const PITCH_MIN_RAD: f32 = -1.25;
const PITCH_MAX_RAD: f32 = 1.25;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LintelConstraint {
    pub dist_xz_m: f32,
    pub lintel_h_m: f32,
    pub capsule_head_margin_m: f32,
}

/// Closed-form inverse ballistics for `PhysicsModel::bj_launch`: finds the lowest valid launch
/// pitch `theta*` (rad) that reaches `(dxz, dy)` while staying strictly below `max_ceil_h` and
/// clearing any optional `LintelConstraint`. Returns `None` when physically infeasible.
pub fn solve_ballistic_pitch(
    dxz: f32,
    dy: f32,
    max_ceil_h: f32,
    lintel: Option<LintelConstraint>,
    model: &PhysicsModel,
) -> Option<f32> {
    if !dxz.is_finite()
        || dxz <= 1e-3
        || !dy.is_finite()
        || !max_ceil_h.is_finite()
        || !model.bj_vh.is_finite()
        || model.bj_vh <= 1e-3
        || !model.bj_vv.is_finite()
        || !model.bj_pitch_vv.is_finite()
        || !model.gravity.is_finite()
        || model.gravity <= 1e-3
    {
        return None;
    }
    if let Some(l) = lintel {
        if !l.dist_xz_m.is_finite()
            || !l.lintel_h_m.is_finite()
            || !l.capsule_head_margin_m.is_finite()
            || l.capsule_head_margin_m < 0.0
        {
            return None;
        }
    }

    let g = model.gravity;
    let v0 = model.bj_vh;
    let head_margin = lintel.map_or(DEFAULT_CAPSULE_HEAD_MARGIN_M, |l| l.capsule_head_margin_m);
    if max_ceil_h <= head_margin {
        return None;
    }
    let max_vy_ceil = (2.0 * g * (max_ceil_h - head_margin)).sqrt();
    if BJ_MIN_VY >= max_vy_ceil {
        return None;
    }

    // Closed-form ceiling cap on pitch from `bj_vv + bj_pitch_vv * sin(theta) < max_vy_ceil`.
    let pitch_hi = if model.bj_pitch_vv > 1e-4 {
        let sin_cap = (max_vy_ceil - model.bj_vv) / model.bj_pitch_vv;
        if sin_cap <= PITCH_MIN_RAD.sin() {
            return None;
        }
        if sin_cap >= PITCH_MAX_RAD.sin() {
            PITCH_MAX_RAD
        } else {
            sin_cap.clamp(-1.0, 1.0).asin().min(PITCH_MAX_RAD)
        }
    } else if model.bj_vv.max(BJ_MIN_VY) >= max_vy_ceil {
        return None;
    } else {
        PITCH_MAX_RAD
    };

    // Split [PITCH_MIN_RAD, pitch_hi] at the `bj_launch` `vy = 2.2` floor boundary.
    let theta_floor = if model.bj_pitch_vv > 1e-4 {
        let s_floor = (BJ_MIN_VY - model.bj_vv) / model.bj_pitch_vv;
        if s_floor <= PITCH_MIN_RAD.sin() {
            PITCH_MIN_RAD
        } else if s_floor >= pitch_hi.sin() {
            pitch_hi
        } else {
            s_floor.asin()
        }
    } else if model.bj_vv <= BJ_MIN_VY {
        pitch_hi
    } else {
        PITCH_MIN_RAD
    };

    let mut candidates = [0.0f32; 8];
    let mut n_cand = 0usize;
    let mut push_cand = |th: f32| {
        if th.is_finite() && n_cand < candidates.len() {
            candidates[n_cand] = th;
            n_cand += 1;
        }
    };

    let k = 0.5 * g * dxz * dxz / (v0 * v0);

    // Region 1: vy == BJ_MIN_VY constant => exact closed-form quadratic in sec(theta) = 1 / cos(theta).
    if theta_floor > PITCH_MIN_RAD + 1e-6 {
        let b_floor = BJ_MIN_VY * dxz / v0;
        let disc = b_floor * b_floor - 4.0 * k * dy;
        if disc >= 0.0 {
            let sqrt_d = disc.sqrt();
            let max_sec = 1.0 / PITCH_MIN_RAD.cos();
            for sec in [(b_floor - sqrt_d) / (2.0 * k), (b_floor + sqrt_d) / (2.0 * k)] {
                if sec >= 1.0 - 1e-6 && sec <= max_sec + 1e-6 {
                    let abs_th = (1.0 / sec.max(1.0)).clamp(-1.0, 1.0).acos();
                    if -abs_th >= PITCH_MIN_RAD - 1e-5 && -abs_th <= theta_floor + 1e-5 {
                        push_cand((-abs_th).clamp(PITCH_MIN_RAD, theta_floor));
                    }
                    if abs_th > 1e-5 && abs_th <= theta_floor + 1e-5 {
                        push_cand(abs_th.clamp(PITCH_MIN_RAD, theta_floor));
                    }
                }
            }
        }
    }

    // Region 2: active `vy = bj_vv + bj_pitch_vv * sin(theta)` on `[theta_floor, pitch_hi]`.
    if pitch_hi > theta_floor + 1e-6 {
        let a = model.bj_pitch_vv * dxz / v0;
        let b = model.bj_vv * dxz / v0;

        let f_val = |th: f32| -> f32 {
            let (s, c) = th.sin_cos();
            let inv_c = 1.0 / c;
            (b + a * s) * inv_c - k * inv_c * inv_c - dy
        };
        // Exact derivative numerator: F'(theta) = g_num(theta) / cos^2(theta).
        let g_num = |th: f32| -> f32 {
            let (s, c) = th.sin_cos();
            let inv_c = 1.0 / c;
            a + b * s - 2.0 * k * s * inv_c * inv_c
        };
        let f_prime = |th: f32| -> f32 {
            let c = th.cos();
            g_num(th) / (c * c)
        };

        // Partition [theta_floor, pitch_hi] at analytical extrema of F (where g_num == 0).
        let mut knots = [0.0f32; 6];
        let mut n_knots = 0usize;
        let mut push_knot = |th: f32| {
            if n_knots < knots.len() {
                knots[n_knots] = th;
                n_knots += 1;
            }
        };
        push_knot(theta_floor);

        // On (-pi/2, 0], g_num is strictly convex with closed-form minimum from quadratic in sin^2(theta).
        if theta_floor < 0.0 && b > 1e-6 {
            let r = 2.0 * k / b;
            if r < 1.0 {
                let w = 0.5 * ((2.0 + r) - (r * r + 8.0 * r).sqrt());
                let th_crit = -(w.clamp(0.0, 1.0).sqrt()).asin();
                let upper_neg = pitch_hi.min(0.0);
                if th_crit > theta_floor && th_crit < upper_neg && g_num(th_crit) < 0.0 {
                    if g_num(theta_floor) > 0.0 {
                        push_knot(bisect_zero(g_num, theta_floor, th_crit));
                    }
                    if g_num(upper_neg) > 0.0 {
                        push_knot(bisect_zero(g_num, th_crit, upper_neg));
                    }
                }
            }
        }

        // On [0, pitch_hi], g_num crosses zero at most once at the maximum-range/height peak.
        let pos_lo = theta_floor.max(0.0);
        if pitch_hi > pos_lo + 1e-6 && g_num(pos_lo) > 0.0 && g_num(pitch_hi) < 0.0 {
            push_knot(bisect_zero(g_num, pos_lo, pitch_hi));
        }
        push_knot(pitch_hi);

        let knots = &mut knots[..n_knots];
        knots.sort_unstable_by(|x, y| x.total_cmp(y));

        for pair in knots.windows(2) {
            let lo = pair[0];
            let hi = pair[1];
            if hi - lo < 1e-6 {
                continue;
            }
            let flo = f_val(lo);
            let fhi = f_val(hi);
            if flo.abs() < 1e-5 {
                push_cand(lo);
            } else if fhi.abs() < 1e-5 {
                push_cand(hi);
            } else if flo * fhi < 0.0 {
                push_cand(solve_monotone_newton(f_val, f_prime, lo, hi, flo));
            }
        }
    }

    let cands = &mut candidates[..n_cand];
    cands.sort_unstable_by(|x, y| x.total_cmp(y));

    for &theta in cands.iter() {
        if !(PITCH_MIN_RAD..=pitch_hi).contains(&theta) {
            continue;
        }
        let launch = model.bj_launch([0.0, 1.0], theta);
        let vh = launch[2];
        let vy = launch[1];
        if vh <= 1e-3 {
            continue;
        }
        let t_end = dxz / vh;
        let y_end = vy * t_end - 0.5 * g * t_end * t_end;
        if (y_end - dy).abs() > 1e-2 {
            continue;
        }
        let apex = vy * vy / (2.0 * g);
        if apex + head_margin >= max_ceil_h {
            continue;
        }
        if let Some(l) = lintel {
            if l.dist_xz_m > 1e-4 {
                let t_door = l.dist_xz_m / vh;
                let y_door = vy * t_door - 0.5 * g * t_door * t_door;
                if y_door + l.capsule_head_margin_m > l.lintel_h_m + 1e-4 {
                    continue;
                }
            }
        }
        return Some(theta);
    }

    None
}

#[inline]
fn bisect_zero<F: Fn(f32) -> f32>(f: F, mut lo: f32, mut hi: f32) -> f32 {
    let mut flo = f(lo);
    for _ in 0..18 {
        let mid = 0.5 * (lo + hi);
        let fm = f(mid);
        if fm.abs() < 1e-6 || (hi - lo) < 1e-6 {
            return mid;
        }
        if flo * fm <= 0.0 {
            hi = mid;
        } else {
            lo = mid;
            flo = fm;
        }
    }
    0.5 * (lo + hi)
}

#[inline]
fn solve_monotone_newton<F: Fn(f32) -> f32, D: Fn(f32) -> f32>(
    f: F,
    df: D,
    mut lo: f32,
    mut hi: f32,
    mut flo: f32,
) -> f32 {
    let mut x = 0.5 * (lo + hi);
    for _ in 0..16 {
        let fx = f(x);
        if fx.abs() < 1e-6 || (hi - lo) < 1e-6 {
            return x;
        }
        if flo * fx <= 0.0 {
            hi = x;
        } else {
            lo = x;
            flo = fx;
        }
        let dfx = df(x);
        let next = if dfx.abs() > 1e-5 { x - fx / dfx } else { 0.5 * (lo + hi) };
        x = if next > lo && next < hi {
            next
        } else {
            0.5 * (lo + hi)
        };
    }
    x
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParabolicTubeOutcome {
    pub clear: bool,
    pub clear_dist_xz_m: f32,
    pub apex_y_m: f32,
    pub hit_t_s: Option<f32>,
}

/// Verifies a 4-chord 3D parabolic capsule tube along `p(t) = start + v0 * t - 0.5 * g * t^2 * y_hat`
/// against static `Geometry` and blocking `DynamicObstacle`s (`TallPillar`, `PopUpBarrier`;
/// `DoorLeaf` passable). Pins knot 2 to the exact parabolic apex when inside `(0.15, 0.85) * t_max_s`.
pub fn sweep_parabolic_tube(
    start: [f32; 3],
    yaw: f32,
    pitch: f32,
    model: &PhysicsModel,
    t_max_s: f32,
    geom: Option<&Geometry>,
    dynamics: &[DynamicObstacle],
) -> ParabolicTubeOutcome {
    if !start.iter().all(|v| v.is_finite())
        || !yaw.is_finite()
        || !pitch.is_finite()
        || !t_max_s.is_finite()
        || !model.bj_vh.is_finite()
        || !model.bj_vv.is_finite()
        || !model.bj_pitch_vv.is_finite()
        || !model.gravity.is_finite()
    {
        return ParabolicTubeOutcome {
            clear: false,
            clear_dist_xz_m: 0.0,
            apex_y_m: if start[1].is_finite() { start[1] } else { 0.0 },
            hit_t_s: Some(0.0),
        };
    }
    if t_max_s <= 0.0 {
        return ParabolicTubeOutcome {
            clear: true,
            clear_dist_xz_m: 0.0,
            apex_y_m: start[1],
            hit_t_s: None,
        };
    }

    let dir_xz = [yaw.sin(), yaw.cos()];
    let v0 = model.bj_launch(dir_xz, pitch);
    let g = model.gravity.max(0.0);
    let vh = v0[0].hypot(v0[2]);

    let pos_at = |t: f32| -> [f32; 3] {
        [
            start[0] + v0[0] * t,
            start[1] + v0[1] * t - 0.5 * g * t * t,
            start[2] + v0[2] * t,
        ]
    };
    let apex_up_to = |t_end: f32| -> f32 {
        let t_peak = if g > 1e-6 {
            (v0[1] / g).clamp(0.0, t_end)
        } else if v0[1] >= 0.0 {
            t_end
        } else {
            0.0
        };
        start[1] + v0[1] * t_peak - 0.5 * g * t_peak * t_peak
    };

    // 4 chords (5 time knots); pin the middle knot onto the exact apex when interior to [0, t_max_s]
    // so thin overhead cornices/lintels right at peak height are never missed by chord sagitta.
    let t_apex = if g > 1e-6 { v0[1] / g } else { -1.0 };
    let knots = if t_apex > 0.15 * t_max_s && t_apex < 0.85 * t_max_s {
        [0.0, 0.5 * t_apex, t_apex, 0.5 * (t_apex + t_max_s), t_max_s]
    } else {
        [0.0, 0.25 * t_max_s, 0.5 * t_max_s, 0.75 * t_max_s, t_max_s]
    };

    let mut prev_t = knots[0];
    let mut prev_p = pos_at(prev_t);
    for &next_t in &knots[1..] {
        let next_p = pos_at(next_t);
        if let Some(frac) = sweep_corridor_forward(prev_p, next_p, geom, dynamics) {
            let hit_t = prev_t + frac.clamp(0.0, 1.0) * (next_t - prev_t);
            return ParabolicTubeOutcome {
                clear: false,
                clear_dist_xz_m: (vh * hit_t).max(0.0),
                apex_y_m: apex_up_to(hit_t),
                hit_t_s: Some(hit_t),
            };
        }
        prev_t = next_t;
        prev_p = next_p;
    }

    ParabolicTubeOutcome {
        clear: true,
        clear_dist_xz_m: (vh * t_max_s).max(0.0),
        apex_y_m: apex_up_to(t_max_s),
        hit_t_s: None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImpactPrediction {
    pub time_to_y_s: f32,
    pub landing_xz: [f32; 2],
}

/// Analytical downward landing prediction onto `y = target_y` under constant gravity `gravity > 0`.
/// Returns `None` when inputs are non-finite, `gravity <= 0`, or the downward branch never crosses
/// `target_y` at `t >= 0`.
pub fn predict_impact_point(
    pos: [f32; 3],
    vel: [f32; 3],
    target_y: f32,
    gravity: f32,
) -> Option<ImpactPrediction> {
    if !pos.iter().all(|v| v.is_finite())
        || !vel.iter().all(|v| v.is_finite())
        || !target_y.is_finite()
        || !gravity.is_finite()
        || gravity <= 1e-6
    {
        return None;
    }

    // Solve y0 + vy * t - 0.5 * g * t^2 = target_y for the downward branch (t >= 0).
    let dy = target_y - pos[1];
    let vy = vel[1];
    let disc = vy * vy - 2.0 * gravity * dy;
    if disc < 0.0 {
        return None;
    }
    let sqrt_d = disc.sqrt();
    let t = if vy >= 0.0 {
        (vy + sqrt_d) / gravity
    } else {
        // Rationalized form avoids catastrophic cancellation when vy < 0 and |2*g*dy| << vy^2.
        let denom = -vy + sqrt_d;
        if denom <= 1e-9 {
            return None;
        }
        (-2.0 * dy) / denom
    };
    if !t.is_finite() || t < 0.0 {
        return None;
    }

    Some(ImpactPrediction {
        time_to_y_s: t,
        landing_xz: [pos[0] + vel[0] * t, pos[2] + vel[2] * t],
    })
}

//! Pure-Rust port of the frozen ABCurves B2-23 Continuous Planner
//! (`MovementRuntime` + `Planner` + physical kernels + Padé9 `NativeMotor` + exact `NativeHeads` + MT19937 `RandomStream`).

use std::collections::VecDeque;
use std::sync::OnceLock;

pub const COMMON_RADIANS_PER_COUNT: f64 = 0.0003509487083280618;
pub const SAMPLE_US: i64 = 1000;
pub const COMMIT_SAMPLES: usize = 32;
pub const HISTORY_SAMPLES: usize = 640;
pub const WARM_HISTORY_SAMPLES: usize = 160;

const VELOCITY_SCALE: f64 = 1.1982087601807259;
const POSITION_SCALE: f64 = 81.73350722609987;

const WEIGHTS_BYTES: &[u8] = include_bytes!("../../vendor/abcurves/models/continuous_b223.bin");

const EVENT_SCALES: [f64; 22] = [
    10.0, 0.1, 0.1, 0.1, 1.0, 0.1, 0.1, 0.1, 0.1, 0.1, 0.01, 10.0, 128.0, 1.0, 1.0, 1.0, 128.0,
    10.0, 10.0, 0.1, 1.0, 10.0,
];

const COARSE_INDICES: [usize; 70] = [
    15, 31, 47, 63, 79, 95, 111, 127, 143, 159, 175, 191, 207, 223, 239, 255, 271, 287, 303, 319,
    335, 351, 367, 383, 399, 415, 431, 447, 463, 479, 483, 487, 491, 495, 499, 503, 507, 511, 515,
    519, 523, 527, 531, 535, 539, 543, 547, 551, 555, 559, 563, 567, 571, 575, 579, 583, 587, 591,
    595, 599, 603, 607, 611, 615, 619, 623, 627, 631, 635, 639,
];

/// Causal W5 `[1, 2, 3, 2, 1] / 9` history filter matching `abcurves.prepare_history`.
pub fn prepare_history(raw_164: &[[f64; 2]; 164]) -> [[f64; 2]; WARM_HISTORY_SAMPLES] {
    const W: [f64; 5] = [1.0 / 9.0, 2.0 / 9.0, 3.0 / 9.0, 2.0 / 9.0, 1.0 / 9.0];
    let mut out = [[0.0f64; 2]; WARM_HISTORY_SAMPLES];
    for i in 0..WARM_HISTORY_SAMPLES {
        let mut sx = 0.0;
        let mut sy = 0.0;
        for (k, &w) in W.iter().enumerate() {
            sx += w * raw_164[i + k][0];
            sy += w * raw_164[i + k][1];
        }
        out[i] = [sx, sy];
    }
    out
}

// ---------------------------------------------------------------------------
// Frozen B2-23 weights (parsed once into `OnceLock`)
// ---------------------------------------------------------------------------

struct B223Weights {
    velocity_basis: Vec<f64>,   // [128 * 21]
    carry_velocity: Vec<f64>,   // [128]
    mean_basis: [[f64; 21]; 16],
    mean_carry: [f64; 16],

    input_w: Vec<f32>,          // [96 * 9]
    input_b: [f32; 96],
    enc_ih_w: Vec<f32>,         // [288 * 96]
    enc_ih_b: [f32; 288],
    enc_hh_w_t: Vec<f32>,       // [96 * 288] transposed for vectorized recurrence
    enc_hh_b: [f32; 288],
    trunk_w: Vec<f32>,          // [96 * 158]
    trunk_b: [f32; 96],
    output_w: Vec<f32>,         // [672 * 96]
    output_b: Vec<f32>,         // [672]

    unary_latent_w: Vec<f32>,   // [64 * 96]
    unary_geom_w: Vec<f32>,     // [64 * 16]
    unary_0_b: [f32; 64],
    unary_2_w: [f32; 64],
    unary_2_b: f32,
    ctx_0_w: Vec<f32>,          // [16 * 96]
    ctx_0_b: [f32; 16],
    pair_ctx_w: Vec<f32>,       // [32 * 16]
    pair_geom_w: Vec<f32>,      // [32 * 20]
    pair_0_b: [f32; 32],
    pair_2_w: [f32; 32],
    pair_2_b: f32,

    ev_enc_0_w: Vec<f32>,       // [96 * 32]
    ev_enc_0_b: [f32; 96],
    ev_enc_2_w: Vec<f32>,       // [96 * 96]
    ev_enc_2_b: [f32; 96],
    ev_brake_w: Vec<f32>,       // [176 * 96]
    ev_brake_b: [f32; 176],
    ev_freq_w: Vec<f32>,        // [16 * 96]
    ev_freq_b: [f32; 16],
    ev_haz_0_w: Vec<f32>,       // [64 * 32]
    ev_haz_0_b: [f32; 64],
    ev_haz_2_w: Vec<f32>,       // [32 * 64]
    ev_haz_2_b: [f32; 32],
    ev_haz_4_w: Vec<f32>,       // [2 * 32]
    ev_haz_4_b: [f32; 2],
}

fn weights() -> &'static B223Weights {
    static WEIGHTS: OnceLock<B223Weights> = OnceLock::new();
    WEIGHTS.get_or_init(|| {
        assert!(WEIGHTS_BYTES.len() >= 8 && &WEIGHTS_BYTES[..8] == b"ABCB223\0");
        let mut off = 8usize;
        let velocity_basis = {
            let mut v = Vec::with_capacity(128 * 21);
            for _ in 0..(128 * 21) {
                let bytes: [u8; 8] = WEIGHTS_BYTES[off..off + 8].try_into().unwrap();
                off += 8;
                v.push(f64::from_le_bytes(bytes));
            }
            v
        };
        let carry_velocity = {
            let mut v = Vec::with_capacity(128);
            for _ in 0..128 {
                let bytes: [u8; 8] = WEIGHTS_BYTES[off..off + 8].try_into().unwrap();
                off += 8;
                v.push(f64::from_le_bytes(bytes));
            }
            v
        };
        let mut take_f32 = |n: usize| -> Vec<f32> {
            let mut v = Vec::with_capacity(n);
            for _ in 0..n {
                let bytes: [u8; 4] = WEIGHTS_BYTES[off..off + 4].try_into().unwrap();
                off += 4;
                v.push(f32::from_le_bytes(bytes));
            }
            v
        };
        let to_arr = |v: Vec<f32>| -> Vec<f32> { v };
        let mut mean_basis = [[0.0f64; 21]; 16];
        let mut mean_carry = [0.0f64; 16];
        for blk in 0..16 {
            for k in 0..21 {
                let mut s = 0.0;
                for sub in 0..4 {
                    s += velocity_basis[(blk * 4 + sub) * 21 + k];
                }
                mean_basis[blk][k] = s * 0.25;
            }
            let mut sc = 0.0;
            for sub in 0..4 {
                sc += carry_velocity[blk * 4 + sub];
            }
            mean_carry[blk] = sc * 0.25;
        }

        let input_w = to_arr(take_f32(96 * 9));
        let input_b: [f32; 96] = take_f32(96).try_into().unwrap();
        let enc_ih_w = to_arr(take_f32(288 * 96));
        let enc_ih_b: [f32; 288] = take_f32(288).try_into().unwrap();
        let enc_hh_w = take_f32(288 * 96);
        let mut enc_hh_w_t = vec![0.0f32; 96 * 288];
        for r in 0..288 {
            for c in 0..96 {
                enc_hh_w_t[c * 288 + r] = enc_hh_w[r * 96 + c];
            }
        }
        let enc_hh_b: [f32; 288] = take_f32(288).try_into().unwrap();
        let trunk_w = to_arr(take_f32(96 * 158));
        let trunk_b: [f32; 96] = take_f32(96).try_into().unwrap();
        let output_w = to_arr(take_f32(672 * 96));
        let output_b = to_arr(take_f32(672));

        let unary_0_w = take_f32(64 * 112);
        let mut unary_latent_w = Vec::with_capacity(64 * 96);
        let mut unary_geom_w = Vec::with_capacity(64 * 16);
        for r in 0..64 {
            unary_latent_w.extend_from_slice(&unary_0_w[r * 112..r * 112 + 96]);
            unary_geom_w.extend_from_slice(&unary_0_w[r * 112 + 96..r * 112 + 112]);
        }
        let unary_0_b: [f32; 64] = take_f32(64).try_into().unwrap();
        let unary_2_w: [f32; 64] = take_f32(64).try_into().unwrap();
        let unary_2_b = take_f32(1)[0];

        let ctx_0_w = take_f32(16 * 96);
        let ctx_0_b: [f32; 16] = take_f32(16).try_into().unwrap();

        let pair_0_w = take_f32(32 * 36);
        let mut pair_geom_w = Vec::with_capacity(32 * 20);
        let mut pair_ctx_w = Vec::with_capacity(32 * 16);
        for r in 0..32 {
            pair_geom_w.extend_from_slice(&pair_0_w[r * 36..r * 36 + 20]);
            pair_ctx_w.extend_from_slice(&pair_0_w[r * 36 + 20..r * 36 + 36]);
        }
        let pair_0_b: [f32; 32] = take_f32(32).try_into().unwrap();
        let pair_2_w: [f32; 32] = take_f32(32).try_into().unwrap();
        let pair_2_b = take_f32(1)[0];

        let ev_enc_0_w = take_f32(96 * 32);
        let ev_enc_0_b: [f32; 96] = take_f32(96).try_into().unwrap();
        let ev_enc_2_w = take_f32(96 * 96);
        let ev_enc_2_b: [f32; 96] = take_f32(96).try_into().unwrap();
        let ev_brake_w = take_f32(176 * 96);
        let ev_brake_b: [f32; 176] = take_f32(176).try_into().unwrap();
        let ev_freq_w = take_f32(16 * 96);
        let ev_freq_b: [f32; 16] = take_f32(16).try_into().unwrap();
        let ev_haz_0_w = take_f32(64 * 32);
        let ev_haz_0_b: [f32; 64] = take_f32(64).try_into().unwrap();
        let ev_haz_2_w = take_f32(32 * 64);
        let ev_haz_2_b: [f32; 32] = take_f32(32).try_into().unwrap();
        let ev_haz_4_w = take_f32(2 * 32);
        let ev_haz_4_b: [f32; 2] = take_f32(2).try_into().unwrap();

        assert_eq!(off, WEIGHTS_BYTES.len(), "continuous_b223.bin trailing bytes");

        B223Weights {
            velocity_basis,
            carry_velocity,
            mean_basis,
            mean_carry,
            input_w,
            input_b,
            enc_ih_w,
            enc_ih_b,
            enc_hh_w_t,
            enc_hh_b,
            trunk_w,
            trunk_b,
            output_w,
            output_b,
            unary_latent_w,
            unary_geom_w,
            unary_0_b,
            unary_2_w,
            unary_2_b,
            ctx_0_w,
            ctx_0_b,
            pair_ctx_w,
            pair_geom_w,
            pair_0_b,
            pair_2_w,
            pair_2_b,
            ev_enc_0_w,
            ev_enc_0_b,
            ev_enc_2_w,
            ev_enc_2_b,
            ev_brake_w,
            ev_brake_b,
            ev_freq_w,
            ev_freq_b,
            ev_haz_0_w,
            ev_haz_0_b,
            ev_haz_2_w,
            ev_haz_2_b,
            ev_haz_4_w,
            ev_haz_4_b,
        }
    })
}

// ---------------------------------------------------------------------------
// MT19937 RandomStream (bit-identical to NumPy RandomState + ABCurves rng.py)
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct RandomStream {
    seed: u64,
    mt: [u32; 624],
    index: usize,
}

impl std::fmt::Debug for RandomStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RandomStream")
            .field("seed", &self.seed)
            .finish()
    }
}

impl RandomStream {
    fn new(seed: u64) -> Self {
        let mut mt = [0u32; 624];
        mt[0] = (seed & 0xffff_ffff) as u32;
        for i in 1..624 {
            let prev = mt[i - 1];
            mt[i] = 1_812_433_253u32
                .wrapping_mul(prev ^ (prev >> 30))
                .wrapping_add(i as u32);
        }
        Self {
            seed,
            mt,
            index: 624,
        }
    }

    #[inline]
    fn next_u32(&mut self) -> u32 {
        if self.index >= 624 {
            self.twist();
        }
        let mut y = self.mt[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        y
    }

    fn twist(&mut self) {
        const N: usize = 624;
        const M: usize = 397;
        const MATRIX_A: u32 = 0x9908_b0df;
        const UPPER_MASK: u32 = 0x8000_0000;
        const LOWER_MASK: u32 = 0x7fff_ffff;
        for i in 0..N {
            let y = (self.mt[i] & UPPER_MASK) | (self.mt[(i + 1) % N] & LOWER_MASK);
            self.mt[i] = self.mt[(i + M) % N] ^ (y >> 1);
            if (y & 1) != 0 {
                self.mt[i] ^= MATRIX_A;
            }
        }
        self.index = 0;
    }

    #[inline]
    fn uniform_f32(&mut self) -> f32 {
        ((self.next_u32() & 0x00ff_ffff) as f32) * (1.0f32 / 16_777_216.0f32)
    }

    #[inline]
    fn exponential_f32(&mut self) -> f32 {
        let hi = self.next_u32() as u64;
        let lo = self.next_u32() as u64;
        let bits = (hi << 32) | lo;
        let u = ((bits & ((1u64 << 53) - 1)) as f64) * (1.0f64 / 9_007_199_254_740_992.0f64);
        (-(-u).ln_1p()) as f32
    }

    fn categorical(&mut self, probs: &[f32; 16]) -> usize {
        let mut best_idx = 0usize;
        let mut best_val = f32::NEG_INFINITY;
        for (i, &p) in probs.iter().enumerate() {
            let e = self.exponential_f32();
            let score = p / e;
            if score > best_val {
                best_val = score;
                best_idx = i;
            }
        }
        best_idx
    }

    fn discard_categorical(&mut self, size: usize) {
        for _ in 0..(2 * size) {
            let _ = self.next_u32();
        }
    }
}

// ---------------------------------------------------------------------------
// Activations & small dense ops
// ---------------------------------------------------------------------------

#[inline]
fn tanh_pade9(value: f32) -> f32 {
    let x = value.clamp(-7.0, 7.0);
    let z = x * x;
    let num = x * (34_459_425.0 + z * (4_729_725.0 + z * (135_135.0 + z * (990.0 + z))));
    let den =
        34_459_425.0 + z * (16_216_200.0 + z * (945_945.0 + z * (13_860.0 + 45.0 * z)));
    (num / den).clamp(-1.0, 1.0)
}

#[inline]
fn sigmoid_pade9(value: f32) -> f32 {
    0.5 + 0.5 * tanh_pade9(0.5 * value)
}

#[inline]
fn sigmoid_exact(value: f32) -> f32 {
    let z = (-value.abs()).exp();
    let den = 1.0 + z;
    if value >= 0.0 {
        1.0 / den
    } else {
        z / den
    }
}

#[inline]
fn silu_exact(value: f32) -> f32 {
    value * sigmoid_exact(value)
}

#[inline]
fn dot_f32(a: &[f32], b: &[f32]) -> f32 {
    let mut sum = 0.0f32;
    for (&x, &y) in a.iter().zip(b.iter()) {
        sum += x * y;
    }
    sum
}

fn softmax16(logits: &[f32; 16]) -> Result<[f32; 16], &'static str> {
    let mut max_v = f32::NEG_INFINITY;
    for &x in logits {
        if x > max_v {
            max_v = x;
        }
    }
    let mut out = [0.0f32; 16];
    let mut total = 0.0f32;
    for (i, &x) in logits.iter().enumerate() {
        let e = (x - max_v).exp();
        out[i] = e;
        total += e;
    }
    if !total.is_finite() || total <= 0.0 {
        return Err("Invalid categorical probabilities");
    }
    for v in &mut out {
        *v /= total;
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Neural forward passes (exact match to `neural_native.py`)
// ---------------------------------------------------------------------------

fn run_motor(
    w: &B223Weights,
    coarse: &[[f32; 9]; 70],
    fine: &[f32; 54],
    dynamics: &[f32; 8],
) -> ([f32; 96], [f32; 672]) {
    let mut tokens = [[0.0f32; 96]; 70];
    for r in 0..70 {
        for c in 0..96 {
            let v = dot_f32(&coarse[r], &w.input_w[c * 9..c * 9 + 9]) + w.input_b[c];
            tokens[r][c] = v * sigmoid_pade9(v);
        }
    }
    let mut projected = [[0.0f32; 288]; 70];
    for r in 0..70 {
        for c in 0..288 {
            projected[r][c] =
                dot_f32(&tokens[r], &w.enc_ih_w[c * 96..c * 96 + 96]) + w.enc_ih_b[c];
        }
    }
    let mut hidden = [0.0f32; 96];
    let mut recurrent = [0.0f32; 288];
    for proj_row in &projected {
        recurrent.copy_from_slice(&w.enc_hh_b);
        for (k, &hk) in hidden.iter().enumerate() {
            let row = &w.enc_hh_w_t[k * 288..k * 288 + 288];
            for (rec, &weight) in recurrent.iter_mut().zip(row.iter()) {
                *rec += hk * weight;
            }
        }
        for c in 0..96 {
            let reset = sigmoid_pade9(proj_row[c] + recurrent[c]);
            let update = sigmoid_pade9(proj_row[96 + c] + recurrent[96 + c]);
            let candidate = tanh_pade9(proj_row[192 + c] + reset * recurrent[192 + c]);
            hidden[c] = candidate + (hidden[c] - candidate) * update;
        }
    }
    let mut combined = [0.0f32; 158];
    combined[..96].copy_from_slice(&hidden);
    combined[96..150].copy_from_slice(fine);
    combined[150..158].copy_from_slice(dynamics);

    let mut encoded = [0.0f32; 96];
    for c in 0..96 {
        let v = dot_f32(&combined, &w.trunk_w[c * 158..c * 158 + 158]) + w.trunk_b[c];
        encoded[c] = v * sigmoid_pade9(v);
    }
    let mut coeffs = [0.0f32; 672];
    for c in 0..672 {
        coeffs[c] = dot_f32(&encoded, &w.output_w[c * 96..c * 96 + 96]) + w.output_b[c];
    }
    (encoded, coeffs)
}

fn run_choice(
    w: &B223Weights,
    encoded: &[f32; 96],
    unary_geom: &[[f32; 16]; 16],
    pairs: &[[f32; 20]; 16],
    previous_valid: bool,
) -> [f32; 16] {
    let mut shared = [0.0f32; 64];
    for c in 0..64 {
        shared[c] = dot_f32(encoded, &w.unary_latent_w[c * 96..c * 96 + 96]) + w.unary_0_b[c];
    }
    let mut logits = [0.0f32; 16];
    for h in 0..16 {
        let mut acc = w.unary_2_b;
        for c in 0..64 {
            let v = shared[c] + dot_f32(&unary_geom[h], &w.unary_geom_w[c * 16..c * 16 + 16]);
            acc += silu_exact(v) * w.unary_2_w[c];
        }
        logits[h] = acc;
    }
    if previous_valid {
        let mut ctx = [0.0f32; 16];
        for c in 0..16 {
            let v = dot_f32(encoded, &w.ctx_0_w[c * 96..c * 96 + 96]) + w.ctx_0_b[c];
            ctx[c] = silu_exact(v);
        }
        let mut shared_pair = [0.0f32; 32];
        for c in 0..32 {
            shared_pair[c] = dot_f32(&ctx, &w.pair_ctx_w[c * 16..c * 16 + 16]) + w.pair_0_b[c];
        }
        for h in 0..16 {
            let mut acc = w.pair_2_b;
            for c in 0..32 {
                let v =
                    shared_pair[c] + dot_f32(&pairs[h], &w.pair_geom_w[c * 20..c * 20 + 20]);
                acc += silu_exact(v) * w.pair_2_w[c];
            }
            logits[h] += acc;
        }
    }
    logits
}

fn run_hazard(w: &B223Weights, context: &[f32; 32]) -> [f32; 2] {
    let mut first = [0.0f32; 64];
    for c in 0..64 {
        let v = dot_f32(context, &w.ev_haz_0_w[c * 32..c * 32 + 32]) + w.ev_haz_0_b[c];
        first[c] = silu_exact(v);
    }
    let mut second = [0.0f32; 32];
    for c in 0..32 {
        let v = dot_f32(&first, &w.ev_haz_2_w[c * 64..c * 64 + 64]) + w.ev_haz_2_b[c];
        second[c] = silu_exact(v);
    }
    [
        dot_f32(&second, &w.ev_haz_4_w[0..32]) + w.ev_haz_4_b[0],
        dot_f32(&second, &w.ev_haz_4_w[32..64]) + w.ev_haz_4_b[1],
    ]
}

fn run_brake(w: &B223Weights, context: &[f32; 32]) -> ([f32; 16], [[[f32; 2]; 5]; 16], [f32; 16]) {
    let mut first = [0.0f32; 96];
    for c in 0..96 {
        let v = dot_f32(context, &w.ev_enc_0_w[c * 32..c * 32 + 32]) + w.ev_enc_0_b[c];
        first[c] = silu_exact(v);
    }
    let mut encoded = [0.0f32; 96];
    for c in 0..96 {
        let v = dot_f32(&first, &w.ev_enc_2_w[c * 96..c * 96 + 96]) + w.ev_enc_2_b[c];
        encoded[c] = silu_exact(v);
    }
    let mut duration = [0.0f32; 16];
    let mut coeffs = [[[0.0f32; 2]; 5]; 16];
    for h in 0..16 {
        let base = 11 * h;
        let log_dur = (dot_f32(&encoded, &w.ev_brake_w[base * 96..(base + 1) * 96])
            + w.ev_brake_b[base])
            .clamp(1.386_294_4, 5.257_495_4);
        duration[h] = log_dur.exp();
        for k in 0..5 {
            for a in 0..2 {
                let row = base + 1 + 2 * k + a;
                coeffs[h][k][a] = 64.0
                    * (dot_f32(&encoded, &w.ev_brake_w[row * 96..(row + 1) * 96])
                        + w.ev_brake_b[row]);
            }
        }
    }
    let mut freq = [0.0f32; 16];
    for h in 0..16 {
        freq[h] = dot_f32(&encoded, &w.ev_freq_w[h * 96..(h + 1) * 96]) + w.ev_freq_b[h];
    }
    (duration, coeffs, freq)
}

// ---------------------------------------------------------------------------
// Physical kernels (`kernels.py`)
// ---------------------------------------------------------------------------

fn motor_features(
    history: &[[f64; 2]],
    position: [f64; 2],
    target: &[[f64; 2]],
    available: &[i64],
    valid: &[bool],
    motion_known: &[bool],
    cut_us: i64,
) -> ([[f32; 9]; 70], [f32; 54], [f32; 8]) {
    let mut known = [false; HISTORY_SAMPLES];
    let mut motion = [[0.0f64; 2]; HISTORY_SAMPLES];
    let mut goal = [[0.0f64; 2]; HISTORY_SAMPLES];
    let mut sum_m = [0.0f64; 2];

    for i in 0..HISTORY_SAMPLES {
        let offset_us = (i as i64 - 639) * 1000;
        known[i] = valid[i] && available[i] <= cut_us + offset_us;
        if motion_known[i] {
            motion[i] = history[i];
            sum_m[0] += motion[i][0];
            sum_m[1] += motion[i][1];
        }
        if known[i] {
            goal[i] = target[i];
        }
    }

    let mut tv = [[0.0f64; 2]; HISTORY_SAMPLES];
    for i in 32..HISTORY_SAMPLES {
        if known[i] && known[i - 32] {
            tv[i][0] = (goal[i][0] - goal[i - 32][0]) / 32.0;
            tv[i][1] = (goal[i][1] - goal[i - 32][1]) / 32.0;
        }
    }

    let mut rel = [[0.0f64; 2]; HISTORY_SAMPLES];
    let mut cum = [0.0f64; 2];
    for i in 0..HISTORY_SAMPLES {
        cum[0] += motion[i][0];
        cum[1] += motion[i][1];
        if known[i] && motion_known[i] {
            let px = position[0] + cum[0] - sum_m[0];
            let py = position[1] + cum[1] - sum_m[1];
            rel[i][0] = ((goal[i][0] - px) / POSITION_SCALE).asinh();
            rel[i][1] = ((goal[i][1] - py) / POSITION_SCALE).asinh();
        }
    }

    let mut c = [[0.0f32; 9]; 70];
    for b in 0..30 {
        let mut mx = 0.0;
        let mut my = 0.0;
        let mut mk = 0.0;
        for j in 0..16 {
            let idx = b * 16 + j;
            mx += motion[idx][0];
            my += motion[idx][1];
            if motion_known[idx] {
                mk += 1.0;
            }
        }
        c[b][0] = ((mx / 16.0) / VELOCITY_SCALE) as f32;
        c[b][1] = ((my / 16.0) / VELOCITY_SCALE) as f32;
        c[b][7] = (mk / 16.0) as f32;
        c[b][8] = 1.0;
    }
    for b in 0..40 {
        let mut mx = 0.0;
        let mut my = 0.0;
        let mut mk = 0.0;
        for j in 0..4 {
            let idx = 480 + b * 4 + j;
            mx += motion[idx][0];
            my += motion[idx][1];
            if motion_known[idx] {
                mk += 1.0;
            }
        }
        let slot = 30 + b;
        c[slot][0] = ((mx / 4.0) / VELOCITY_SCALE) as f32;
        c[slot][1] = ((my / 4.0) / VELOCITY_SCALE) as f32;
        c[slot][7] = (mk / 4.0) as f32;
        c[slot][8] = 0.25;
    }
    for (slot, &idx) in COARSE_INDICES.iter().enumerate() {
        c[slot][2] = rel[idx][0] as f32;
        c[slot][3] = rel[idx][1] as f32;
        c[slot][4] = (tv[idx][0] / VELOCITY_SCALE) as f32;
        c[slot][5] = (tv[idx][1] / VELOCITY_SCALE) as f32;
        c[slot][6] = if known[idx] { 1.0 } else { 0.0 };
    }

    let mut f = [0.0f32; 54];
    for j in 0..16 {
        let idx = HISTORY_SAMPLES - 16 + j;
        f[2 * j] = (motion[idx][0] / VELOCITY_SCALE) as f32;
        f[2 * j + 1] = (motion[idx][1] / VELOCITY_SCALE) as f32;
        f[32 + j] = if motion_known[idx] { 1.0 } else { 0.0 };
    }
    if known[HISTORY_SAMPLES - 1] {
        f[48] = ((goal[HISTORY_SAMPLES - 1][0] - position[0]) / POSITION_SCALE).asinh() as f32;
        f[49] = ((goal[HISTORY_SAMPLES - 1][1] - position[1]) / POSITION_SCALE).asinh() as f32;
    }
    f[50] = (tv[HISTORY_SAMPLES - 1][0] / VELOCITY_SCALE) as f32;
    f[51] = (tv[HISTORY_SAMPLES - 1][1] / VELOCITY_SCALE) as f32;
    f[52] = if known[HISTORY_SAMPLES - 1] { 1.0 } else { 0.0 };
    let mk_count = motion_known.iter().filter(|&&b| b).count();
    f[53] = (mk_count as f64 / HISTORY_SAMPLES as f64) as f32;

    // motor_dynamics(f)
    let cur = [f[30], f[31]];
    let mut m_recent = [0.0f32; 2];
    let mut m_prev = [0.0f32; 2];
    for j in 0..4 {
        m_recent[0] += f[2 * (12 + j)];
        m_recent[1] += f[2 * (12 + j) + 1];
        m_prev[0] += f[2 * (8 + j)];
        m_prev[1] += f[2 * (8 + j) + 1];
    }
    let mut acc = [
        (m_recent[0] * 0.25 - m_prev[0] * 0.25) * (VELOCITY_SCALE as f32) / 4.0,
        (m_recent[1] * 0.25 - m_prev[1] * 0.25) * (VELOCITY_SCALE as f32) / 4.0,
    ];
    if !f[40..48].iter().all(|&v| v > 0.5) {
        acc = [0.0, 0.0];
    }
    acc[0] /= 0.25;
    acc[1] /= 0.25;

    let err_x = (f[48] as f64).sinh() * POSITION_SCALE;
    let err_y = (f[49] as f64).sinh() * POSITION_SCALE;
    let denom = (err_x * err_x + err_y * err_y + 100.0).sqrt();
    let mut dir = [(err_x / denom) as f32, (err_y / denom) as f32];
    if f[52] <= 0.5 {
        dir = [0.0, 0.0];
    }
    let normal = [-dir[1], dir[0]];
    let rel_v = [cur[0] - f[50], cur[1] - f[51]];
    let dyn8 = [
        cur[0],
        cur[1],
        acc[0],
        acc[1],
        rel_v[0] * dir[0] + rel_v[1] * dir[1],
        rel_v[0] * normal[0] + rel_v[1] * normal[1],
        acc[0] * dir[0] + acc[1] * dir[1],
        acc[0] * normal[0] + acc[1] * normal[1],
    ];

    (c, f, dyn8)
}

fn decode_geometry(
    coeffs: &[f32; 672],
    incoming: [f64; 2],
    mean_basis: &[[f64; 21]; 16],
    mean_carry: &[f64; 16],
) -> [[[f32; 2]; 16]; 16] {
    let mut heads = [[[0.0f32; 2]; 16]; 16];
    for h in 0..16 {
        let base = h * 42;
        for t in 0..16 {
            let mut sx = mean_carry[t] * incoming[0];
            let mut sy = mean_carry[t] * incoming[1];
            for k in 0..21 {
                let b = mean_basis[t][k];
                sx += b * (coeffs[base + 2 * k] as f64);
                sy += b * (coeffs[base + 2 * k + 1] as f64);
            }
            heads[h][t] = [sx as f32, sy as f32];
        }
    }
    heads
}

fn decode_selected(
    coeffs: &[f32; 672],
    chosen: usize,
    incoming: [f64; 2],
    velocity_basis: &[f64],
    carry_velocity: &[f64],
) -> [[f64; 2]; COMMIT_SAMPLES] {
    let base = chosen * 42;
    let mut out = [[0.0f64; 2]; COMMIT_SAMPLES];
    for t in 0..COMMIT_SAMPLES {
        let mut sx = carry_velocity[t] * incoming[0];
        let mut sy = carry_velocity[t] * incoming[1];
        let row = &velocity_basis[t * 21..t * 21 + 21];
        for k in 0..21 {
            sx += row[k] * (coeffs[base + 2 * k] as f64);
            sy += row[k] * (coeffs[base + 2 * k + 1] as f64);
        }
        out[t] = [sx, sy];
    }
    out
}

fn selector_inputs(
    heads: &[[[f32; 2]; 16]; 16],
    previous: Option<&[[f32; 2]; 16]>,
    actual_step: [f64; 2],
) -> ([[f32; 16]; 16], [[f32; 20]; 16]) {
    let mut unary_geom = [[0.0f32; 16]; 16];
    for h in 0..16 {
        for t in 0..8 {
            unary_geom[h][2 * t] = heads[h][t][0].asinh();
            unary_geom[h][2 * t + 1] = heads[h][t][1].asinh();
        }
    }
    let mut pairs = [[0.0f32; 20]; 16];
    if let Some(prev) = previous {
        let actual = [actual_step[0] as f32, actual_step[1] as f32];
        let mut prev_all = [0.0f32; 2];
        let mut prev_first8 = [0.0f32; 2];
        for t in 0..16 {
            prev_all[0] += prev[t][0];
            prev_all[1] += prev[t][1];
            if t < 8 {
                prev_first8[0] += prev[t][0];
                prev_first8[1] += prev[t][1];
            }
        }
        let p18 = ((prev_first8[0] * 4.0 - actual[0]) / 32.0).asinh();
        let p19 = ((prev_first8[1] * 4.0 - actual[1]) / 32.0).asinh();
        for h in 0..16 {
            let mut h_first8 = [0.0f32; 2];
            for t in 0..8 {
                pairs[h][2 * t] = (prev[8 + t][0] - heads[h][t][0]).asinh();
                pairs[h][2 * t + 1] = (prev[8 + t][1] - heads[h][t][1]).asinh();
                h_first8[0] += heads[h][t][0];
                h_first8[1] += heads[h][t][1];
            }
            pairs[h][16] =
                (((prev_all[0] * 4.0 - actual[0]) - h_first8[0] * 4.0) / 32.0).asinh();
            pairs[h][17] =
                (((prev_all[1] * 4.0 - actual[1]) - h_first8[1] * 4.0) / 32.0).asinh();
            pairs[h][18] = p18;
            pairs[h][19] = p19;
        }
    }
    (unary_geom, pairs)
}

#[allow(clippy::too_many_arguments)]
fn event_features(
    history: &[[f64; 2]],
    position: [f64; 2],
    target: &[[f64; 2]],
    available: &[i64],
    valid: &[bool],
    motion_known: &[bool],
    cut_us: i64,
    hold_age: f64,
    hold_target: [f64; 2],
    hold_position: [f64; 2],
    initial_error: f64,
    innovation_age: f64,
    mode: u8,
) -> ([f32; 22], [f32; 32], [[f64; 2]; 2]) {
    let mut known_context = [false; HISTORY_SAMPLES];
    let mut known = [false; HISTORY_SAMPLES];
    for i in 0..HISTORY_SAMPLES {
        let offset_us = (i as i64 - 639) * 1000;
        let kc = valid[i] && available[i] <= cut_us + offset_us;
        known_context[i] = kc;
        known[i] = kc && target[i][0].is_finite() && target[i][1].is_finite();
    }
    let last = HISTORY_SAMPLES - 1;
    let latest = known[last];
    let goal = if latest { target[last] } else { position };
    let error = [goal[0] - position[0], goal[1] - position[1]];
    let distance = error[0].hypot(error[1]);
    let d_denom = distance.max(1e-8);
    let axis = [error[0] / d_denom, error[1] / d_denom];

    let v1 = history[last];
    let mean_range = |start: usize, end: usize| -> [f64; 2] {
        let n = (end - start) as f64;
        let mut s = [0.0f64; 2];
        for h in &history[start..end] {
            s[0] += h[0];
            s[1] += h[1];
        }
        [s[0] / n, s[1] / n]
    };
    let v8 = mean_range(HISTORY_SAMPLES - 8, HISTORY_SAMPLES);
    let v32 = mean_range(HISTORY_SAMPLES - 32, HISTORY_SAMPLES);
    let s1 = v1[0].hypot(v1[1]);
    let s8 = v8[0].hypot(v8[1]);
    let s32 = v32[0].hypot(v32[1]);

    let tv_k = |k: usize| -> [f64; 2] {
        if latest && known[last - k] {
            [
                (goal[0] - target[last - k][0]) / k as f64,
                (goal[1] - target[last - k][1]) / k as f64,
            ]
        } else {
            [0.0, 0.0]
        }
    };
    let tv8 = tv_k(8);
    let tv32 = tv_k(32);
    let tv128 = tv_k(128);
    let ts8 = tv8[0].hypot(tv8[1]);
    let ts32 = tv32[0].hypot(tv32[1]);
    let ts128 = tv128[0].hypot(tv128[1]);

    let mut sum32 = [0.0f64; 2];
    for h in &history[HISTORY_SAMPLES - 32..HISTORY_SAMPLES] {
        sum32[0] += h[0];
        sum32[1] += h[1];
    }
    let prev_pos = [position[0] - sum32[0], position[1] - sum32[1]];
    let growth = if latest && known[HISTORY_SAMPLES - 33] {
        let prev_d = (target[HISTORY_SAMPLES - 33][0] - prev_pos[0])
            .hypot(target[HISTORY_SAMPLES - 33][1] - prev_pos[1]);
        (distance - prev_d) / 32.0
    } else {
        0.0
    };
    let prev_v8 = mean_range(HISTORY_SAMPLES - 16, HISTORY_SAMPLES - 8);
    let acceleration = [(v8[0] - prev_v8[0]) / 8.0, (v8[1] - prev_v8[1]) / 8.0];

    let mut last_change_idx: Option<usize> = None;
    let mut excursion = 0.0f64;
    let mut known128 = 0usize;
    for j in 0..128 {
        let idx = HISTORY_SAMPLES - 128 + j;
        let exc = (target[idx][0] - goal[0]).hypot(target[idx][1] - goal[1]);
        if known[idx] {
            known128 += 1;
            if exc > excursion {
                excursion = exc;
            }
        }
        if exc > 1e-8 || !known[idx] {
            last_change_idx = Some(j);
        }
    }
    let age = match last_change_idx {
        Some(idx) => (127 - idx) as f64,
        None => 128.0,
    };
    let mk_mean = motion_known.iter().filter(|&&b| b).count() as f64 / HISTORY_SAMPLES as f64;

    let mut raw = [
        distance as f32,
        s1 as f32,
        s8 as f32,
        s32 as f32,
        (s8 / s32.max(0.005)) as f32,
        ts32 as f32,
        ts128 as f32,
        (v8[0] * axis[0] + v8[1] * axis[1]) as f32,
        (v8[0] * axis[1] - v8[1] * axis[0]).abs() as f32,
        growth as f32,
        (-(acceleration[0] * v8[0] + acceleration[1] * v8[1]) / s8.max(0.005)) as f32,
        excursion as f32,
        age as f32,
        (known128 as f64 / 128.0) as f32,
        if latest { 1.0 } else { 0.0 },
        mk_mean as f32,
        hold_age.min(4096.0) as f32,
        (goal[0] - hold_target[0]).hypot(goal[1] - hold_target[1]) as f32,
        (position[0] - hold_position[0]).hypot(position[1] - hold_position[1]) as f32,
        ts8 as f32,
        ((v8[0] * tv32[0] + v8[1] * tv32[1]) / (s8 * ts32).max(1e-8)) as f32,
        initial_error as f32,
    ];
    if mode == 0 {
        raw[17] = 0.0;
        raw[18] = 0.0;
        raw[21] = 0.0;
    }

    let mut context_raw = raw;
    context_raw[16] = context_raw[16].min(256.0);

    let ctx_goal = if known_context[last] {
        target[last]
    } else {
        position
    };
    let ctx_err = [ctx_goal[0] - position[0], ctx_goal[1] - position[1]];
    let ctx_dist = ctx_err[0].hypot(ctx_err[1]);
    let dir = if ctx_dist > 1e-6 {
        let d = ctx_dist.max(1e-9);
        [ctx_err[0] / d, ctx_err[1] / d]
    } else if s8 > 1e-6 {
        let d = s8.max(1e-9);
        [v8[0] / d, v8[1] / d]
    } else {
        [1.0, 0.0]
    };
    let basis = [[dir[0], -dir[1]], [dir[1], dir[0]]];
    let proj = |v: [f64; 2]| -> [f64; 2] {
        [
            v[0] * basis[0][0] + v[1] * basis[1][0],
            v[0] * basis[0][1] + v[1] * basis[1][1],
        ]
    };
    let ctx_tv = |k: usize| -> [f64; 2] {
        if known_context[last] && known_context[last - k] {
            [
                (ctx_goal[0] - target[last - k][0]) / k as f64,
                (ctx_goal[1] - target[last - k][1]) / k as f64,
            ]
        } else {
            [0.0, 0.0]
        }
    };
    let p_v1 = proj(v1);
    let p_acc = proj(acceleration);
    let p_tv32 = proj(ctx_tv(32));
    let p_tv128 = proj(ctx_tv(128));
    let p_v8 = proj(v8);

    let extra = [
        p_v1[0],
        p_v1[1],
        p_acc[0] * 8.0,
        p_acc[1] * 8.0,
        p_tv32[0],
        p_tv32[1],
        p_tv128[0],
        p_tv128[1],
        p_v8[1],
        innovation_age.min(2048.0) / 128.0,
    ];

    let mut x = [0.0f32; 32];
    for i in 0..22 {
        x[i] = ((context_raw[i] as f64) / EVENT_SCALES[i]).asinh() as f32;
    }
    for i in 0..10 {
        x[22 + i] = extra[i].asinh() as f32;
    }
    (raw, x, basis)
}

fn c2_path_deltas(
    velocity: [f64; 2],
    acceleration: [f64; 2],
    duration: f64,
    coeff: &[[f64; 2]; 5],
    age: f64,
) -> [[f64; 2]; COMMIT_SAMPLES] {
    let mut pts = [[0.0f64; 2]; COMMIT_SAMPLES + 1];
    for (i, pt) in pts.iter_mut().enumerate() {
        let s = ((age + i as f64) / duration).clamp(0.0, 1.0);
        let z = 2.0 * s - 1.0;
        let s2 = s * s;
        let s3 = s2 * s;
        let s4 = s3 * s;
        let s5 = s4 * s;
        let oms = 1.0 - s;
        let oms3 = oms * oms * oms;
        let env = 64.0 * s3 * oms3;
        let r0 = env;
        let r1 = env * z;
        let r2 = env * (3.0 * z * z - 1.0) * 0.5;
        let r3 = env * (5.0 * z * z * z - 3.0 * z) * 0.5;
        let carry = s - 6.0 * s3 + 8.0 * s4 - 3.0 * s5;
        let acc = 0.5 * s2 * oms3;
        let goal = 10.0 * s3 - 15.0 * s4 + 6.0 * s5;
        for a in 0..2 {
            pt[a] = carry * duration * velocity[a]
                + acc * duration * duration * acceleration[a]
                + goal * coeff[0][a]
                + r0 * coeff[1][a]
                + r1 * coeff[2][a]
                + r2 * coeff[3][a]
                + r3 * coeff[4][a];
        }
    }
    let mut deltas = [[0.0f64; 2]; COMMIT_SAMPLES];
    for i in 0..COMMIT_SAMPLES {
        deltas[i] = [pts[i + 1][0] - pts[i][0], pts[i + 1][1] - pts[i][1]];
    }
    deltas
}

// ---------------------------------------------------------------------------
// Stateful B2-23 Planner + MovementRuntime
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct PolicyState {
    motor_rng: RandomStream,
    selector_rng: RandomStream,
    brake_rng: RandomStream,
    mode: Option<u8>,
    previous: Option<[[f32; 2]; 16]>,
    origin: Option<[f64; 2]>,
    previous_valid: bool,
    age: f64,
    duration: f64,
    brake_v: [f64; 2],
    brake_a: [f64; 2],
    coeff: [[f64; 2]; 5],
    hold_goal: [f64; 2],
    hold_position: [f64; 2],
    hold_error: f64,
    changed: bool,
    innov_at: f64,
    resume_integral: f64,
    stop_integral: f64,
    resume_budget: f32,
    stop_budget: f32,
}

impl PolicyState {
    fn new(seed: u64) -> Self {
        let motor_rng = RandomStream::new(seed);
        let selector_rng = RandomStream::new(seed ^ 0x5397A1);
        let brake_rng = RandomStream::new(seed ^ 0x1763B4);
        Self {
            motor_rng,
            selector_rng,
            brake_rng,
            mode: None,
            previous: None,
            origin: None,
            previous_valid: false,
            age: 160.0,
            duration: 64.0,
            brake_v: [0.0; 2],
            brake_a: [0.0; 2],
            coeff: [[0.0; 2]; 5],
            hold_goal: [0.0; 2],
            hold_position: [0.0; 2],
            hold_error: 0.0,
            changed: false,
            innov_at: f64::NAN,
            resume_integral: 0.0,
            stop_integral: 0.0,
            resume_budget: 0.0,
            stop_budget: 0.0,
        }
    }

    fn initialize(&mut self, history: &[[f64; 2]], position: [f64; 2], goal: [f64; 2], now_us: i64) {
        let max_recent = history[HISTORY_SAMPLES - 32..]
            .iter()
            .fold(0.0f64, |m, v| m.max(v[0].abs()).max(v[1].abs()));
        self.mode = Some(if max_recent <= 1e-12 { 2 } else { 0 });
        self.age = 160.0;
        self.duration = 64.0;
        self.brake_v = [0.0; 2];
        self.brake_a = [0.0; 2];
        self.coeff = [[0.0; 2]; 5];
        self.hold_goal = goal;
        self.hold_position = position;
        self.hold_error = (goal[0] - position[0]).hypot(goal[1] - position[1]);
        self.changed = self.hold_error > 1e-7;
        self.innov_at = if self.changed {
            now_us as f64 / 1000.0
        } else {
            f64::NAN
        };
        self.resume_integral = 0.0;
        self.stop_integral = 0.0;
        self.resume_budget = -(self.selector_rng.uniform_f32().max(1e-8)).ln();
        self.stop_budget = -(self.brake_rng.uniform_f32().max(1e-8)).ln();
    }

    fn run_motor_step(
        &mut self,
        w: &B223Weights,
        history: &[[f64; 2]],
        position: [f64; 2],
        target: &[[f64; 2]],
        available: &[i64],
        valid: &[bool],
        motion_known: &[bool],
        now_us: i64,
    ) -> Result<[[f64; 2]; COMMIT_SAMPLES], &'static str> {
        let (coarse, fine, dynamics) =
            motor_features(history, position, target, available, valid, motion_known, now_us);
        let (encoded, coeffs) = run_motor(w, &coarse, &fine, &dynamics);
        let incoming = history[HISTORY_SAMPLES - 1];
        let heads = decode_geometry(&coeffs, incoming, &w.mean_basis, &w.mean_carry);
        let prev_ref = if self.previous_valid {
            self.previous.as_ref()
        } else {
            None
        };
        let actual_step = match self.origin {
            Some(o) => [position[0] - o[0], position[1] - o[1]],
            None => [0.0, 0.0],
        };
        let (unary_geom, pairs) = selector_inputs(&heads, prev_ref, actual_step);
        let logits = run_choice(w, &encoded, &unary_geom, &pairs, self.previous_valid);
        let probs = softmax16(&logits)?;
        let chosen = self.motor_rng.categorical(&probs);
        self.previous = Some(heads[chosen]);
        self.origin = Some(position);
        self.previous_valid = true;
        Ok(decode_selected(
            &coeffs,
            chosen,
            incoming,
            &w.velocity_basis,
            &w.carry_velocity,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn plan(
        &mut self,
        history: &[[f64; 2]],
        position: [f64; 2],
        target: &[[f64; 2]],
        available: &[i64],
        valid: &[bool],
        motion_known: &[bool],
        now_us: i64,
    ) -> Result<[[f64; 2]; COMMIT_SAMPLES], &'static str> {
        let w = weights();
        let last = HISTORY_SAMPLES - 1;
        let known = valid[last] && available[last] <= now_us;
        let goal = if known { target[last] } else { position };
        if self.mode.is_none() {
            self.initialize(history, position, goal, now_us);
        }
        let old = self.mode.unwrap();
        if old != 0 {
            self.previous_valid = false;
            for j in 0..32 {
                let idx = HISTORY_SAMPLES - 32 + j;
                let off_us = (j as i64 - 31) * 1000;
                if valid[idx] && available[idx] <= now_us + off_us {
                    let diff = (target[idx][0] - self.hold_goal[0])
                        .hypot(target[idx][1] - self.hold_goal[1]);
                    if diff > 1e-7 {
                        self.changed = true;
                        if self.innov_at.is_nan() {
                            self.innov_at = (now_us as f64 / 1000.0) - 31.0 + j as f64;
                        }
                        break;
                    }
                }
            }
        }
        let innovation_age = if self.innov_at.is_nan() {
            0.0
        } else {
            (now_us as f64 / 1000.0 - self.innov_at).max(0.0)
        };
        let (raw, context, basis) = event_features(
            history,
            position,
            target,
            available,
            valid,
            motion_known,
            now_us,
            self.age,
            self.hold_goal,
            self.hold_position,
            self.hold_error,
            innovation_age,
            old,
        );
        let innovation = old == 2
            && (self.changed
                || (position[0] - self.hold_position[0]).hypot(position[1] - self.hold_position[1])
                    > 1e-5
                || raw[0] > 10.0);
        let need_hazard = old == 0 || innovation;
        let probs = if need_hazard {
            let h = run_hazard(w, &context);
            [
                1.0f32 / (1.0f32 + (-h[0].clamp(-40.0, 40.0)).exp()),
                1.0f32 / (1.0f32 + (-h[1].clamp(-40.0, 40.0)).exp()),
            ]
        } else {
            [0.0f32, 0.0f32]
        };
        if !probs[0].is_finite() || !probs[1].is_finite() {
            return Err("Nonfinite event probabilities");
        }
        let draw0 = self.selector_rng.uniform_f32();
        let draw1 = self.selector_rng.uniform_f32();
        let mut brake_sampled = false;

        if old == 0 {
            if known {
                self.stop_integral += -((1.0 - probs[0] as f64).max(1e-8)).ln();
            }
            if self.stop_integral >= self.stop_budget as f64 && known {
                let (dur, coeffs, freq) = run_brake(w, &context);
                let brake_head = self.brake_rng.categorical(&softmax16(&freq)?);
                brake_sampled = true;
                self.mode = Some(1);
                self.age = 0.0;
                self.brake_v = history[last];
                let mut m1 = [0.0f64; 2];
                let mut m0 = [0.0f64; 2];
                for j in 0..8 {
                    m1[0] += history[HISTORY_SAMPLES - 8 + j][0];
                    m1[1] += history[HISTORY_SAMPLES - 8 + j][1];
                    m0[0] += history[HISTORY_SAMPLES - 16 + j][0];
                    m0[1] += history[HISTORY_SAMPLES - 16 + j][1];
                }
                self.brake_a = [(m1[0] - m0[0]) / 64.0, (m1[1] - m0[1]) / 64.0];
                self.duration = dur[brake_head] as f64;
                // coeff = coefficients[brake_head] @ basis.T
                for k in 0..5 {
                    let c0 = coeffs[brake_head][k][0] as f64;
                    let c1 = coeffs[brake_head][k][1] as f64;
                    self.coeff[k] = [
                        c0 * basis[0][0] + c1 * basis[0][1],
                        c0 * basis[1][0] + c1 * basis[1][1],
                    ];
                }
                self.hold_goal = goal;
                self.hold_error = raw[0] as f64;
                self.changed = false;
                self.innov_at = f64::NAN;
            }
        } else if old == 2 {
            if innovation && known {
                self.resume_integral += -((1.0 - probs[1] as f64).max(1e-8)).ln();
            }
            if innovation && self.resume_integral >= self.resume_budget as f64 && known {
                self.mode = Some(0);
                self.age = 0.0;
                self.changed = false;
                self.innov_at = f64::NAN;
                self.stop_integral = 0.0;
                self.stop_budget = (-((draw0 as f64).max(1e-8)).ln()) as f32;
            }
        }

        if !brake_sampled {
            self.brake_rng.discard_categorical(16);
        }

        let cur_mode = self.mode.unwrap();
        let latent = if cur_mode == 0 {
            Some(self.run_motor_step(
                w,
                history,
                position,
                target,
                available,
                valid,
                motion_known,
                now_us,
            )?)
        } else {
            self.motor_rng.discard_categorical(16);
            None
        };

        let actual = if cur_mode == 1 {
            let deltas =
                c2_path_deltas(self.brake_v, self.brake_a, self.duration, &self.coeff, self.age);
            self.age += 32.0;
            if self.age >= self.duration {
                self.mode = Some(2);
                self.age = (self.age - self.duration).max(0.0);
                let mut sum = [0.0f64; 2];
                for d in &deltas {
                    sum[0] += d[0];
                    sum[1] += d[1];
                }
                self.hold_position = [position[0] + sum[0], position[1] + sum[1]];
                self.hold_goal = goal;
                self.hold_error = (goal[0] - self.hold_position[0])
                    .hypot(goal[1] - self.hold_position[1]);
                self.changed = false;
                self.innov_at = f64::NAN;
                self.resume_integral = 0.0;
                self.resume_budget = (-((draw1 as f64).max(1e-8)).ln()) as f32;
            }
            deltas
        } else if cur_mode == 2 {
            self.age += 32.0;
            [[0.0; 2]; COMMIT_SAMPLES]
        } else {
            self.age += 32.0;
            latent.unwrap()
        };

        if self.mode != Some(0) {
            self.previous_valid = false;
        }
        for d in &actual {
            if !d[0].is_finite()
                || !d[1].is_finite()
                || d[0].abs() > 1e5
                || d[1].abs() > 1e5
            {
                return Err("Invalid finite primitive");
            }
        }
        Ok(actual)
    }
}

/// Causal 1 kHz ABCurves Continuous Planner stream (`MovementRuntime` in Rust).
#[derive(Clone, Debug)]
pub struct ContinuousStream {
    policy: PolicyState,
    now_us: i64,
    last_receipt_us: i64,
    receipt_us: i64,
    events: VecDeque<(i64, [f64; 2])>,
    target: Option<[f64; 2]>,
    position: [f64; 2],
    cursor: usize,
    // Mirrored 2*640 rings so `[cursor..cursor+640]` is always a contiguous chronological slice.
    history: Vec<[f64; 2]>,
    target_history: Vec<[f64; 2]>,
    available: Vec<i64>,
    valid: Vec<bool>,
    motion_known: Vec<bool>,
    actions: [[f64; 2]; COMMIT_SAMPLES],
    action_points: [[f64; 2]; COMMIT_SAMPLES],
    pending_index: usize,
    observed: bool,
    failed: bool,
}

impl ContinuousStream {
    pub fn new(
        seed: u64,
        initial_xy: [f64; 2],
        warm_history: Option<&[[f64; 2]; WARM_HISTORY_SAMPLES]>,
    ) -> Self {
        let mut s = Self {
            policy: PolicyState::new(seed),
            now_us: 0,
            last_receipt_us: -1,
            receipt_us: 0,
            events: VecDeque::new(),
            target: None,
            position: initial_xy,
            cursor: 0,
            history: vec![[0.0; 2]; 2 * HISTORY_SAMPLES],
            target_history: vec![[0.0; 2]; 2 * HISTORY_SAMPLES],
            available: vec![0; 2 * HISTORY_SAMPLES],
            valid: vec![false; 2 * HISTORY_SAMPLES],
            motion_known: vec![false; 2 * HISTORY_SAMPLES],
            actions: [[0.0; 2]; COMMIT_SAMPLES],
            action_points: [[0.0; 2]; COMMIT_SAMPLES],
            pending_index: COMMIT_SAMPLES,
            observed: false,
            failed: false,
        };
        s.reset(seed, initial_xy, warm_history);
        s
    }

    pub fn reset(
        &mut self,
        seed: u64,
        initial_xy: [f64; 2],
        warm_history: Option<&[[f64; 2]; WARM_HISTORY_SAMPLES]>,
    ) {
        self.policy = PolicyState::new(seed);
        self.now_us = 0;
        self.last_receipt_us = -1;
        self.receipt_us = 0;
        self.events.clear();
        self.target = None;
        self.position = initial_xy;
        self.cursor = 0;
        self.history.fill([0.0; 2]);
        if let Some(warm) = warm_history {
            let start = HISTORY_SAMPLES - WARM_HISTORY_SAMPLES;
            self.history[start..HISTORY_SAMPLES].copy_from_slice(warm);
            self.history[HISTORY_SAMPLES + start..2 * HISTORY_SAMPLES].copy_from_slice(warm);
        }
        self.target_history.fill([0.0; 2]);
        self.available.fill(0);
        self.valid.fill(false);
        self.motion_known.fill(false);
        let mk_start = HISTORY_SAMPLES - WARM_HISTORY_SAMPLES;
        self.motion_known[mk_start..HISTORY_SAMPLES].fill(true);
        self.motion_known[HISTORY_SAMPLES + mk_start..2 * HISTORY_SAMPLES].fill(true);
        self.pending_index = COMMIT_SAMPLES;
        self.observed = false;
        self.failed = false;
    }

    pub fn now_us(&self) -> i64 {
        self.now_us
    }

    pub fn current_xy(&self) -> [f64; 2] {
        self.position
    }

    pub fn is_failed(&self) -> bool {
        self.failed
    }

    pub fn update_target(&mut self, xy: [f64; 2], timestamp_us: i64) {
        if self.failed || !xy[0].is_finite() || !xy[1].is_finite() {
            return;
        }
        let at = timestamp_us.max(self.now_us).max(self.last_receipt_us);
        self.events.push_back((at, xy));
        self.last_receipt_us = at;
    }

    fn arrive(&mut self) {
        if self.events.front().is_none_or(|(t, _)| *t > self.now_us) {
            return;
        }
        while let Some(&(t, xy)) = self.events.front() {
            if t > self.now_us {
                break;
            }
            self.events.pop_front();
            self.receipt_us = t;
            self.target = Some(xy);
        }
        if let Some(tgt) = self.target {
            let at = (self.cursor + HISTORY_SAMPLES - 1) % HISTORY_SAMPLES;
            self.target_history[at] = tgt;
            self.target_history[at + HISTORY_SAMPLES] = tgt;
            self.available[at] = self.receipt_us;
            self.available[at + HISTORY_SAMPLES] = self.receipt_us;
            self.valid[at] = true;
            self.valid[at + HISTORY_SAMPLES] = true;
        }
    }

    fn append(&mut self, delta: [f64; 2]) {
        let at = self.cursor;
        let mirror = at + HISTORY_SAMPLES;
        self.history[at] = delta;
        self.history[mirror] = delta;
        if let Some(tgt) = self.target {
            self.target_history[at] = tgt;
            self.target_history[mirror] = tgt;
            self.available[at] = self.receipt_us;
            self.available[mirror] = self.receipt_us;
            self.valid[at] = true;
            self.valid[mirror] = true;
        } else {
            self.target_history[at] = [0.0; 2];
            self.target_history[mirror] = [0.0; 2];
            self.available[at] = 0;
            self.available[mirror] = 0;
            self.valid[at] = false;
            self.valid[mirror] = false;
        }
        self.motion_known[at] = true;
        self.motion_known[mirror] = true;
        self.cursor = (at + 1) % HISTORY_SAMPLES;
    }

    fn initialize_observation(&mut self) {
        for j in 0..(HISTORY_SAMPLES - WARM_HISTORY_SAMPLES) {
            let idx = (self.cursor + j) % HISTORY_SAMPLES;
            let m = idx + HISTORY_SAMPLES;
            self.history[idx] = [0.0; 2];
            self.history[m] = [0.0; 2];
            self.target_history[idx] = [0.0; 2];
            self.target_history[m] = [0.0; 2];
            self.available[idx] = 0;
            self.available[m] = 0;
            self.valid[idx] = false;
            self.valid[m] = false;
            self.motion_known[idx] = false;
            self.motion_known[m] = false;
        }
        self.observed = true;
    }

    fn plan_block(&mut self) -> Result<(), &'static str> {
        if !self.observed {
            self.initialize_observation();
        }
        let start = self.cursor;
        let end = start + HISTORY_SAMPLES;
        let action = self.policy.plan(
            &self.history[start..end],
            self.position,
            &self.target_history[start..end],
            &self.available[start..end],
            &self.valid[start..end],
            &self.motion_known[start..end],
            self.now_us,
        )?;
        self.actions = action;
        let mut origin = self.position;
        for chunk in 0..(COMMIT_SAMPLES / 8) {
            let base = chunk * 8;
            let mut acc = [0.0f64; 2];
            for k in 0..8 {
                acc[0] += self.actions[base + k][0];
                acc[1] += self.actions[base + k][1];
                let pt = [origin[0] + acc[0], origin[1] + acc[1]];
                if !pt[0].is_finite() || !pt[1].is_finite() {
                    return Err("Nonfinite absolute action path");
                }
                self.action_points[base + k] = pt;
            }
            origin = self.action_points[base + 7];
        }
        self.pending_index = 0;
        Ok(())
    }

    /// Advances the stream by `count_ms` 1 ms steps, pushing each 1 ms common-count
    /// displacement into `out_deltas`.
    pub fn advance_ms(
        &mut self,
        count_ms: usize,
        out_deltas: &mut Vec<[f64; 2]>,
    ) -> Result<(), &'static str> {
        if self.failed {
            return Err("ContinuousStream failed");
        }
        out_deltas.clear();
        out_deltas.reserve(count_ms);
        self.arrive();
        for _ in 0..count_ms {
            if self.pending_index == COMMIT_SAMPLES {
                if self.target.is_none() {
                    self.append([0.0, 0.0]);
                    self.now_us += SAMPLE_US;
                    self.arrive();
                    out_deltas.push([0.0, 0.0]);
                    continue;
                }
                if let Err(err) = self.plan_block() {
                    self.failed = true;
                    return Err(err);
                }
            }
            let at = self.pending_index;
            let prev = self.position;
            self.position = self.action_points[at];
            let delta = [self.position[0] - prev[0], self.position[1] - prev[1]];
            self.append(self.actions[at]);
            self.pending_index += 1;
            self.now_us += SAMPLE_US;
            self.arrive();
            out_deltas.push(delta);
        }
        Ok(())
    }
}

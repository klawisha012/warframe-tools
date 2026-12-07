//! 250 Hz `LIVE`-synced TAS Camera & Input Multiplexer (`TasInputArbiter`).
//!
//! Pure deterministic Rust with zero Win32 calls: emits an abstract [`TasInputFrame`]
//! (AT Set 1 hardware scan codes, relative mouse `(dx, dy)`, `lmb`, `rmb`, and telemetry)
//! so `warframe-tas.exe` can dispatch via `SendInput` cleanly and tests run deterministically.

use serde::{Deserialize, Serialize};

use crate::arbiter_scurve::DEFAULT_MAX_ACCEL_RAD_S2;
pub use crate::arbiter_scurve::{
    CursorModeStepOutput, DirectionalImpulse, PreAlignDecision, PreAlignGate, PreAlignState,
    SCurveCameraArbiter, SCurveConfig, SCurveStepOutput, TransitionGate, TransitionKind,
    TransitionStatus, TransitionStepOutput, DEFAULT_PRE_ALIGN_CONE_RAD, HARD_MAX_ACCEL_RAD_S2,
    NARROW_CORRIDOR_CLEARANCE_M, NARROW_PRE_ALIGN_CONE_RAD,
};
use crate::state::TasAction;
use crate::tas_combat::{CombatAction, CombatDirective, FireMode, EYE_HEIGHT_M};

/// Ergonomic alias for [`TasInputArbiter`].
pub type TasArbiter = TasInputArbiter;

// Hardware AT Set 1 scan codes (Warframe reads hardware scan codes).
pub const SCAN_1: u16 = 0x02;
pub const SCAN_2: u16 = 0x03;
pub const SCAN_3: u16 = 0x04;
pub const SCAN_4: u16 = 0x05;
pub const SCAN_5: u16 = 0x06;
pub const SCAN_W: u16 = 0x11;
pub const SCAN_E: u16 = 0x12;
pub const SCAN_R: u16 = 0x13;
pub const SCAN_CTRL: u16 = 0x1D;
pub const SCAN_A: u16 = 0x1E;
pub const SCAN_S: u16 = 0x1F;
pub const SCAN_D: u16 = 0x20;
pub const SCAN_F: u16 = 0x21;
pub const SCAN_SHIFT: u16 = 0x2A;
pub const SCAN_X: u16 = 0x2D;
pub const SCAN_SPACE: u16 = 0x39;

/// Maximum angular error (`2.0°`) required on `LIVE` confirmation before firing.
pub const FLICK_CONFIRM_ERR_RAD: f32 = 2.0 * std::f32::consts::PI / 180.0;
/// Maximum angular offset (`50°`) allowed for a Free-Frame combat flick (prevents 180° camera whipping).
pub const MAX_COMBAT_FLICK_RAD: f32 = 50.0 * std::f32::consts::PI / 180.0;
/// Movement-idle camera deadzone (`3.5°`) so tiny MPC direction jitter never twitches the camera.
const MOVE_IDLE_DEADZONE_RAD: f32 = 3.5 * std::f32::consts::PI / 180.0;
/// Calm horizontal pitch clamp (`±11°`) for idle ground/parkour camera tracking (never stares at floor/ceiling).
const MOVE_IDLE_MAX_PITCH_RAD: f32 = 0.19;
/// Minimum wall-clock interval (ms) between non-zero mouse sends so 144–240 FPS games don't stack
/// multiple mouse deltas inside Windows/Warframe's ~25 ms input transport pipeline.
const MIN_MOUSE_SEND_INTERVAL_MS: u64 = 14;
/// Minimum settle time (ms) before feeding a sent mouse delta into `PxPerRadCalibrator`
/// (prevents 200 FPS 5 ms reads from dividing by zero/bob noise and blowing up `px_per_rad`).
const CALIB_SETTLE_MS: u64 = 48;
/// Safe live `px_per_rad` bounds inside `TasInputArbiter` (Warframe 1080p calibrated ~420 px/rad).
const LIVE_MIN_PX_PER_RAD: f32 = 280.0;
const LIVE_MAX_PX_PER_RAD: f32 = 600.0;
/// Critically-damped / S-curve camera limits (`<= 75 rad/s²`, proven ringing-free under 25–40 ms transport lag).
const IDLE_MAX_VEL_YAW: f32 = 9.8;
const IDLE_MAX_VEL_PITCH: f32 = 6.2;
const IDLE_MAX_ACCEL: f32 = 60.0;
const IMPULSE_MAX_VEL: f32 = 13.5;
const IMPULSE_MAX_ACCEL: f32 = 74.0;
const COMBAT_TRACK_MAX_VEL: f32 = 13.5;
const COMBAT_TRACK_MAX_ACCEL: f32 = 75.0;
/// Minimum pause (ms) between consecutive Free-Frame combat flick cycles to stop camera chatter.
const COMBAT_REFLICK_COOLDOWN_MS: u64 = 200;
/// Semi-auto fire pulse timing (ms) for sustained mission-target engagement (`CaptureTarget` / `Grate`).
const SEMI_FIRE_HOLD_MS: u64 = 30;
const SEMI_FIRE_CYCLE_MS: u64 = 68;
/// Tight `Flight3D` turn threshold (`25°`) that claims MovementImpulse camera ownership.
const FLIGHT_TIGHT_TURN_RAD: f32 = 25.0 * std::f32::consts::PI / 180.0;
/// Revive hold duration for downed state (`hp <= 0`).
pub const REVIVE_HOLD_MS: u64 = 2200;

/// Current owner of the camera on this tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CameraOwner {
    #[default]
    Idle,
    MovementImpulse,
    CombatFreeFrame,
}

/// Game-frame `LIVE` handshake state machine preventing same-frame `+dx / -dx` cancellation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum FlickState {
    #[default]
    Idle,
    AimingTarget {
        target: [f32; 3],
        sent_at_ms: u64,
        matrix_seq: u64,
        fire_mode: FireMode,
        frames_waited: u8,
    },
    Firing {
        target: [f32; 3],
        matrix_seq: u64,
        fire_mode: FireMode,
    },
    Restoring {
        move_dir: [f32; 3],
        matrix_seq: u64,
        frames_waited: u8,
    },
}

/// Non-locomotion `[X]` interaction gate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InteractGate {
    #[default]
    None,
    /// Downed state (`hp <= 0`): hold `[X]` for `2200 ms`.
    ReviveDowned,
    /// Downed Capture target: stop movement, exit Operator if needed, confirm grounded, tap `[X]`.
    CaptureTarget,
    /// Locked door console or elevator switch: stop movement, confirm grounded, tap `[X]`.
    ConsoleOrElevator,
    /// `TitaniaFlight` hovering near an interact stop: toggle `[4]` and block `[X]` until grounded.
    ExitFlightForInteract,
    /// Hold still without pressing movement or `[X]` (e.g. riding a moving vertical elevator cabin).
    HoldPosition,
}

/// Extracted orthonormal camera basis from Warframe's `LIVE` `[f32; 16]` camera matrix.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraBasis {
    pub fwd3: [f32; 3],
    pub fwd_xz: [f32; 2],
    pub right_xz: [f32; 2],
    pub pitch_rad: f32,
}

/// Extracts `(fwd3, fwd_xz, right_xz, pitch)` from Warframe's `LIVE` `[f32; 16]` camera matrix.
pub fn camera_basis_from_matrix(m: &[f32; 16]) -> Option<CameraBasis> {
    let f3_raw = [m[3], m[7], m[11]];
    let f3_len = (f3_raw[0] * f3_raw[0] + f3_raw[1] * f3_raw[1] + f3_raw[2] * f3_raw[2]).sqrt();
    let r_len = m[0].hypot(m[8]);
    let f_len = m[3].hypot(m[11]);
    if !f3_len.is_finite() || f3_len < 1e-4 || !r_len.is_finite() || r_len < 1e-4 || !f_len.is_finite() || f_len < 1e-4 {
        return None;
    }
    let fwd3 = [f3_raw[0] / f3_len, f3_raw[1] / f3_len, f3_raw[2] / f3_len];
    let fwd_xz = [m[3] / f_len, m[11] / f_len];
    let right_xz = [m[0] / r_len, m[8] / r_len];
    let pitch_rad = fwd3[1].clamp(-0.999, 0.999).asin();
    Some(CameraBasis { fwd3, fwd_xz, right_xz, pitch_rad })
}

/// Constructs a synthetic Warframe `LIVE` camera matrix from `(yaw_rad, pitch_rad)` where
/// `yaw = 0` looks along `+Z`, `+yaw` turns right toward `+X`, and `+pitch` looks up (`+Y`).
pub fn matrix_from_yaw_pitch(yaw: f32, pitch: f32) -> [f32; 16] {
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.clamp(-1.45, 1.45).sin_cos();
    let mut m = [0.0f32; 16];
    // right_xz = [cos(yaw), -sin(yaw)]
    m[0] = cy;
    m[8] = -sy;
    // fwd3 = [sin(yaw)*cos(pitch), sin(pitch), cos(yaw)*cos(pitch)]
    m[3] = sy * cp;
    m[7] = sp;
    m[11] = cy * cp;
    m[5] = cp;
    m[15] = 1.0;
    m
}

/// Angular error `(err_yaw, err_pitch)` in radians from `basis` to world direction `dir`.
/// `err_yaw > 0` turns right (`+dx`), `err_pitch > 0` looks up (`-dy`).
pub fn angular_error_to_dir(basis: &CameraBasis, dir: [f32; 3]) -> (f32, f32) {
    let dist3 = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    if dist3 < 1e-4 {
        return (0.0, 0.0);
    }
    let hlen = dir[0].hypot(dir[2]);
    let err_yaw = if hlen > 1e-4 {
        let dx = dir[0] / hlen;
        let dz = dir[2] / hlen;
        let side = dx * basis.right_xz[0] + dz * basis.right_xz[1];
        let fwd = dx * basis.fwd_xz[0] + dz * basis.fwd_xz[1];
        side.atan2(fwd)
    } else {
        0.0
    };
    let tgt_pitch = (dir[1] / dist3).clamp(-0.999, 0.999).asin();
    let err_pitch = (tgt_pitch - basis.pitch_rad).clamp(-1.45, 1.45);
    (err_yaw, err_pitch)
}

/// Projects desired world XZ travel direction onto the current `LIVE` camera basis
/// `(cam_fwd_xz, cam_right_xz)`, returning `[W, A, S, D]` so ground movement stays straight
/// even while aiming 90°–180° sideways.
pub fn compute_ground_wasd(
    desired_dir_xz: [f32; 2],
    cam_fwd_xz: [f32; 2],
    cam_right_xz: [f32; 2],
) -> [bool; 4] {
    let dlen = desired_dir_xz[0].hypot(desired_dir_xz[1]);
    let flen = cam_fwd_xz[0].hypot(cam_fwd_xz[1]);
    let rlen = cam_right_xz[0].hypot(cam_right_xz[1]);
    if dlen < 1e-4 || flen < 1e-4 || rlen < 1e-4 {
        return [false; 4];
    }
    let d = [desired_dir_xz[0] / dlen, desired_dir_xz[1] / dlen];
    let f = [cam_fwd_xz[0] / flen, cam_fwd_xz[1] / flen];
    let r = [cam_right_xz[0] / rlen, cam_right_xz[1] / rlen];

    let fwd_dot = d[0] * f[0] + d[1] * f[1];
    let right_dot = d[0] * r[0] + d[1] * r[1];
    const THRESH: f32 = 0.38; // ~cos(67.5°) for clean 8-way WASD quantization
    [
        fwd_dot > THRESH,   // W
        right_dot < -THRESH, // A
        fwd_dot < -THRESH,  // S
        right_dot > THRESH, // D
    ]
}

/// Online bounded EMA self-calibrator for `(px_per_rad_x, px_per_rad_y)`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PxPerRadCalibrator {
    pub px_per_rad_x: f32,
    pub px_per_rad_y: f32,
    pub alpha: f32,
    pub samples_x: u32,
    pub samples_y: u32,
}

impl Default for PxPerRadCalibrator {
    fn default() -> Self {
        Self {
            px_per_rad_x: 420.0,
            px_per_rad_y: 420.0,
            alpha: 0.18,
            samples_x: 0,
            samples_y: 0,
        }
    }
}

impl PxPerRadCalibrator {
    pub const MIN_PX_PER_RAD: f32 = 120.0;
    pub const MAX_PX_PER_RAD: f32 = 2500.0;
    const MIN_SENT_PX: i32 = 12;
    const MIN_OBS_RAD: f32 = 0.025;
    const MAX_OBS_RAD: f32 = 2.2;

    /// Updates `(px_per_rad_x, px_per_rad_y)` from one `LIVE`-confirmed `(sent_dx, sent_dy) -> (Δyaw, Δpitch)`.
    /// Rejects wrong-sign observations, tiny noise, and extreme spikes (>2.5× after warmup).
    pub fn observe_delta(
        &mut self,
        sent_dx: i32,
        sent_dy: i32,
        actual_dyaw: f32,
        actual_dpitch: f32,
    ) -> (bool, bool) {
        let updated_x = Self::update_axis(
            sent_dx as f32,
            actual_dyaw,
            &mut self.px_per_rad_x,
            &mut self.samples_x,
            self.alpha,
        );
        // Windows mouse: negative `dy` pitches up (`+dpitch`).
        let updated_y = Self::update_axis(
            -(sent_dy as f32),
            actual_dpitch,
            &mut self.px_per_rad_y,
            &mut self.samples_y,
            self.alpha,
        );
        (updated_x, updated_y)
    }

    fn update_axis(
        sent_px: f32,
        actual_rad: f32,
        est: &mut f32,
        samples: &mut u32,
        alpha: f32,
    ) -> bool {
        if !actual_rad.is_finite()
            || sent_px.abs() < Self::MIN_SENT_PX as f32
            || actual_rad.abs() < Self::MIN_OBS_RAD
            || actual_rad.abs() > Self::MAX_OBS_RAD
            || sent_px * actual_rad <= 0.0
        {
            return false;
        }
        let raw = sent_px / actual_rad;
        if !raw.is_finite() {
            return false;
        }
        // Reject single-frame teleport/manual-mouse spikes after initial warmup.
        if *samples >= 3 {
            let ratio = raw / *est;
            if !(0.4..=2.5).contains(&ratio) {
                return false;
            }
        }
        let clamped = raw.clamp(Self::MIN_PX_PER_RAD, Self::MAX_PX_PER_RAD);
        *est = (*est * (1.0 - alpha) + clamped * alpha).clamp(Self::MIN_PX_PER_RAD, Self::MAX_PX_PER_RAD);
        *samples = samples.saturating_add(1);
        true
    }
}

/// Timed key or mouse-button pulse inside [`KeySequencer`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct KeyPhase {
    scan: u16,
    is_rmb: bool,
    start_ms: u64,
    end_ms: u64,
}

/// Frame-adaptive keyboard combo sequencer (`phase_ms = clamp(1.6 * frame_dt_ms, 18, 42)`).
#[derive(Clone, Debug)]
pub struct KeySequencer {
    pub frame_dt_ms: f32,
    last_matrix_seq: Option<u64>,
    last_matrix_ms: Option<u64>,
    phases: Vec<KeyPhase>,
    /// Independent expiry timestamps per combo tag (`0..24`) so movement and combat/reload taps
    /// never overwrite each other's cooldowns or duplicate phases at 250 Hz.
    tag_until_ms: [u64; 24],
    /// Brief settle window after pressing `[5]` so overlapping `Space`/`Ctrl` pulses never
    /// cancel or collide with Warframe's Transference transition.
    transference_settle_until_ms: u64,
}

impl Default for KeySequencer {
    fn default() -> Self {
        Self {
            frame_dt_ms: 16.0,
            last_matrix_seq: None,
            last_matrix_ms: None,
            phases: Vec::new(),
            tag_until_ms: [0; 24],
            transference_settle_until_ms: 0,
        }
    }
}

impl KeySequencer {
    pub const MIN_FRAME_DT_MS: f32 = 6.0;
    pub const MAX_FRAME_DT_MS: f32 = 25.0;
    pub const MIN_PHASE_MS: f32 = 18.0;
    pub const MAX_PHASE_MS: f32 = 42.0;

    /// Updates `frame_dt_ms` whenever `LIVE` camera `matrix_seq` advances.
    pub fn observe_live_frame(&mut self, matrix_seq: u64, now_ms: u64) -> bool {
        let changed = self.last_matrix_seq.is_some_and(|prev| prev != matrix_seq);
        if changed {
            if let Some(prev_ms) = self.last_matrix_ms {
                let raw = now_ms.saturating_sub(prev_ms) as f32;
                if raw >= 1.0 && raw <= 100.0 {
                    let clamped = raw.clamp(Self::MIN_FRAME_DT_MS, Self::MAX_FRAME_DT_MS);
                    self.frame_dt_ms =
                        (self.frame_dt_ms * 0.75 + clamped * 0.25).clamp(Self::MIN_FRAME_DT_MS, Self::MAX_FRAME_DT_MS);
                }
            }
            self.last_matrix_seq = Some(matrix_seq);
            self.last_matrix_ms = Some(now_ms);
        } else if self.last_matrix_seq.is_none() {
            self.last_matrix_seq = Some(matrix_seq);
            self.last_matrix_ms = Some(now_ms);
        }
        changed
    }

    /// Adaptive key-phase hold duration: `clamp(1.6 * frame_dt_ms, 18.0, 42.0)`.
    pub fn phase_ms(&self) -> f32 {
        (1.6 * self.frame_dt_ms).clamp(Self::MIN_PHASE_MS, Self::MAX_PHASE_MS)
    }

    fn phase_u64(&self) -> u64 {
        self.phase_ms().round() as u64
    }

    pub fn is_combo_active(&self, tag: u8, now_ms: u64) -> bool {
        self.tag_until_ms.get(tag as usize).is_some_and(|&until| now_ms < until)
    }

    fn mark_combo(&mut self, tag: u8, until_ms: u64) {
        if let Some(slot) = self.tag_until_ms.get_mut(tag as usize) {
            *slot = until_ms;
        }
    }

    pub fn clear(&mut self) {
        self.phases.clear();
        self.tag_until_ms = [0; 24];
        self.transference_settle_until_ms = 0;
    }

    pub fn in_transference_settle(&self, now_ms: u64) -> bool {
        now_ms < self.transference_settle_until_ms
    }

    /// Ends the post-`[5]` settle window immediately once `LIVE` confirms the avatar swap,
    /// dropping any stale jump/crouch/rmb phases so Warframe jumps never leak into Operator
    /// spawn as an unaimed Void Sling.
    pub fn finish_transference_settle(&mut self) {
        self.transference_settle_until_ms = 0;
        self.tag_until_ms[8] = 0;
        self.phases.retain(|ph| {
            !ph.is_rmb && !matches!(ph.scan, SCAN_CTRL | SCAN_SPACE)
        });
    }

    pub fn has_pending_transference(&self, now_ms: u64) -> bool {
        self.phases.iter().any(|ph| !ph.is_rmb && ph.scan == SCAN_5 && now_ms < ph.end_ms)
    }

    fn cancel_transference(&mut self) {
        self.phases.retain(|ph| ph.is_rmb || ph.scan != SCAN_5);
        self.transference_settle_until_ms = 0;
    }

    /// Schedules a `Ctrl -> Space` Bullet Jump with strict `phase_ms` overlap and a `110 ms`
    /// post-launch lockout so 200 FPS ticks never fire a second `Space` that burns `DoubleJump`.
    pub fn schedule_bullet_jump(&mut self, now_ms: u64) {
        const TAG: u8 = 1;
        if self.is_combo_active(TAG, now_ms) {
            return;
        }
        let p = self.phase_u64();
        self.push_key(SCAN_CTRL, now_ms, now_ms + 2 * p);
        self.push_key(SCAN_SPACE, now_ms + p, now_ms + 2 * p);
        self.mark_combo(TAG, now_ms + 2 * p + 75);
    }

    /// Schedules a `RMB -> Ctrl+Shift` GlideRoll with strict `phase_ms` overlap
    /// (the initial `phase_ms` RMB hold also acts as a clean `Shift` release gap before rolling).
    pub fn schedule_glide_roll(&mut self, now_ms: u64) {
        const TAG: u8 = 2;
        if self.is_combo_active(TAG, now_ms) {
            return;
        }
        let p = self.phase_u64();
        let shift_start = now_ms + p;
        let rmb_end = shift_start + p;
        self.push_rmb(now_ms, rmb_end);
        self.push_key(SCAN_CTRL, shift_start, rmb_end);
        self.push_key(SCAN_SHIFT, shift_start, rmb_end);
        self.mark_combo(TAG, rmb_end + 80);
    }

    /// Schedules a `Shift` roll tap, inserting a crisp `>= 48 ms` release gap first when `Shift`
    /// was held by Sprint, a `>= 36 ms` tap pulse, and a `65 ms` post-release guard so Warframe
    /// reliably detects the short-tap `DoDodgeRoll` edge instead of swallowing it as Sprint hold.
    pub fn schedule_roll_tap(&mut self, now_ms: u64, release_gap: bool) {
        const TAG: u8 = 3;
        if self.is_combo_active(TAG, now_ms) {
            return;
        }
        let p = self.phase_u64();
        let gap = p.max(48);
        let tap = p.max(36);
        let start = if release_gap { now_ms + gap } else { now_ms };
        self.push_key(SCAN_SHIFT, start, start + tap);
        self.mark_combo(TAG, start + tap + 65);
    }

    /// Schedules a crisp `180 ms` `Ctrl` slide burst with `340 ms` cadence so corner/recovery
    /// slides keep high momentum and never decay into `2.8 m/s` crouch-walk.
    pub fn schedule_slide_burst(&mut self, now_ms: u64) {
        const TAG: u8 = 4;
        if self.is_combo_active(TAG, now_ms) {
            return;
        }
        let hold = self.phase_u64().max(180);
        self.push_key(SCAN_CTRL, now_ms, now_ms + hold);
        self.mark_combo(TAG, now_ms + hold + 160);
    }

    /// Schedules a `240 ms` `Ctrl` hold across touchdown so a 1-frame transition to Sprint never
    /// releases slide before impact and leaks Warframe's `1.0 s` heavy-landing stagger.
    pub fn schedule_landing_cancel(&mut self, now_ms: u64) {
        const TAG: u8 = 4;
        if self.is_combo_active(TAG, now_ms) {
            return;
        }
        let hold = self.phase_u64().max(240);
        self.push_key(SCAN_CTRL, now_ms, now_ms + hold);
        self.mark_combo(TAG, now_ms + 120);
    }

    /// Schedules a single-key tap of duration `phase_ms` (or custom `hold_ms`).
    pub fn schedule_tap(&mut self, scan: u16, tag: u8, now_ms: u64, hold_ms: Option<u64>) {
        if self.is_combo_active(tag, now_ms) {
            return;
        }
        let dur = hold_ms.unwrap_or_else(|| self.phase_u64()).max(self.phase_u64());
        self.push_key(scan, now_ms, now_ms + dur);
        self.mark_combo(tag, now_ms + dur);
    }

    /// Schedules a `2200 ms` `[X]` downed-revive hold with a `350 ms` release gap before re-triggering.
    pub fn schedule_revive_hold(&mut self, now_ms: u64) {
        const TAG: u8 = 20;
        if self.is_combo_active(TAG, now_ms) {
            return;
        }
        self.push_key(SCAN_X, now_ms, now_ms + REVIVE_HOLD_MS);
        self.mark_combo(TAG, now_ms + REVIVE_HOLD_MS + 350);
    }

    /// Schedules a Transference `[5]` toggle with a shared cooldown across movement, combat, and
    /// interact callers so Warframe's transition animation is never double-toggled.
    pub fn schedule_transference(&mut self, now_ms: u64) {
        self.schedule_transference_cd(now_ms, 750);
    }

    /// Urgent Transference `[5]` toggle (e.g. exiting Operator for CaptureTarget combat or [X]).
    pub fn schedule_transference_urgent(&mut self, now_ms: u64) {
        self.schedule_transference_cd(now_ms, 650);
    }

    fn schedule_transference_cd(&mut self, now_ms: u64, cooldown_ms: u64) {
        const TAG: u8 = 7;
        if self.is_combo_active(TAG, now_ms) {
            return;
        }
        // Drop overlapping movement combos (`Ctrl`/`Space`/`Shift`/`RMB`); if any were active,
        // insert a 16 ms neutral gap before `[5]` so Warframe never drops it mid-AimGlide/Roll.
        let had_conflict = self.phases.iter().any(|ph| {
            now_ms < ph.end_ms && (ph.is_rmb || matches!(ph.scan, SCAN_CTRL | SCAN_SPACE | SCAN_SHIFT))
        });
        self.phases.retain(|ph| {
            !ph.is_rmb && !matches!(ph.scan, SCAN_CTRL | SCAN_SPACE | SCAN_SHIFT)
        });
        let lead = if had_conflict { 16 } else { 0 };
        let hold = self.phase_u64().max(55);
        self.push_key(SCAN_5, now_ms + lead, now_ms + lead + hold);
        self.mark_combo(TAG, now_ms + cooldown_ms);
        // Cover Warframe's full ~260-300 ms avatar swap so BulletJump/DoubleJump never leak
        // Space or pitch the camera up before Operator spawns; cleared immediately on swap!
        self.transference_settle_until_ms = now_ms + lead + 340;
    }

    /// Schedules an Operator Void Sling:
    /// - Grounded: enters Void Mode (`Ctrl`) for `45 ms` first, then presses & releases a single
    ///   `Space` charge (`110..205 ms`) while `Ctrl` is latched — `EE.log` verified 100%
    ///   `GhostThrowRMI` activation at `>= 110 ms` hold vs 0% on `< 65 ms` taps.
    /// - Airborne: direct `Space` charge (`75..200 ms`) with a `110 ms` post-release dash window
    ///   so chained slings always press `Space` in the mid-air float window instead of mid-dash.
    pub fn schedule_void_sling(&mut self, now_ms: u64, charge_ms: u64, grounded: bool) -> Option<u64> {
        const TAG: u8 = 8;
        if self.is_combo_active(TAG, now_ms) {
            return None;
        }
        if grounded {
            let crouch_lead = 40u64;
            let hold = (110 + (charge_ms.min(350) * 75) / 350).clamp(110, 185);
            let release_ms = now_ms + crouch_lead + hold;
            self.push_key(SCAN_CTRL, now_ms, release_ms + 15);
            self.push_key(SCAN_SPACE, now_ms + crouch_lead, release_ms);
            self.mark_combo(TAG, release_ms + 85);
            Some(release_ms)
        } else {
            let hold = (75 + (charge_ms.min(350) * 100) / 350).clamp(75, 175);
            let release_ms = now_ms + hold;
            self.push_key(SCAN_SPACE, now_ms, release_ms);
            self.mark_combo(TAG, release_ms + 80);
            Some(release_ms)
        }
    }

    /// Schedules a reload `[R]` tap with a `900 ms` re-trigger guard.
    pub fn schedule_reload(&mut self, now_ms: u64) {
        const TAG: u8 = 16;
        if self.is_combo_active(TAG, now_ms) {
            return;
        }
        let p = self.phase_u64();
        self.push_key(SCAN_R, now_ms, now_ms + p);
        self.mark_combo(TAG, now_ms + 900);
    }

    /// Schedules an `[X]` interact tap (`75 ms` hold with `240 ms` cadence so Warframe cleanly
    /// registers the edge without 50 Hz key spam).
    pub fn schedule_interact_tap(&mut self, now_ms: u64) {
        const TAG: u8 = 21;
        if self.is_combo_active(TAG, now_ms) {
            return;
        }
        let hold = self.phase_u64().max(75);
        self.push_key(SCAN_X, now_ms, now_ms + hold);
        self.mark_combo(TAG, now_ms + 240);
    }

    fn push_key(&mut self, scan: u16, start_ms: u64, end_ms: u64) {
        self.phases.push(KeyPhase { scan, is_rmb: false, start_ms, end_ms });
    }

    fn push_rmb(&mut self, start_ms: u64, end_ms: u64) {
        self.phases.push(KeyPhase { scan: 0, is_rmb: true, start_ms, end_ms });
    }

    /// Samples all active keys and `rmb` at `now_ms`, pruning expired phases.
    pub fn sample(&mut self, now_ms: u64, keys_out: &mut Vec<u16>, rmb_out: &mut bool) {
        self.phases.retain(|ph| now_ms < ph.end_ms);
        for ph in &self.phases {
            if now_ms >= ph.start_ms && now_ms < ph.end_ms {
                if ph.is_rmb {
                    *rmb_out = true;
                } else if !keys_out.contains(&ph.scan) {
                    keys_out.push(ph.scan);
                }
            }
        }
    }
}

/// Live per-tick telemetry emitted alongside [`TasInputFrame`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ArbiterTelemetry {
    pub camera_owner: CameraOwner,
    pub flick_state: FlickState,
    pub frame_dt_ms: f32,
    pub phase_ms: f32,
    pub px_per_rad_x: f32,
    pub px_per_rad_y: f32,
    pub interact_gate: InteractGate,
    pub flick_suppressed_by_impulse: bool,
    pub flick_timed_out: bool,
}

/// Abstract hardware-input frame emitted at 250 Hz (zero Win32 calls).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TasInputFrame {
    /// Currently held AT Set 1 hardware scan codes (sorted, deduplicated).
    pub keys_down: Vec<u16>,
    pub mouse_dx: i32,
    pub mouse_dy: i32,
    pub lmb: bool,
    pub rmb: bool,
    pub telemetry: ArbiterTelemetry,
}

impl TasInputFrame {
    pub fn is_down(&self, scan: u16) -> bool {
        self.keys_down.contains(&scan)
    }
}

/// Per-tick input snapshot passed into [`TasInputArbiter::step`].
pub struct ArbiterTickInput {
    pub now_ms: u64,
    /// Monotonic counter incremented every time `LIVE` camera matrix updates from game memory.
    pub matrix_seq: u64,
    pub camera_matrix: [f32; 16],
    pub player_pos: [f32; 3],
    pub grounded: bool,
    pub in_operator: bool,
    pub hp: f32,
    /// Winning MPC action for this tick (if active).
    pub action: Option<TasAction>,
    /// Desired world-space movement direction (used for camera restore and ground WASD).
    pub move_dir: [f32; 3],
    /// Milliseconds until the next camera-requiring Impulse Frame (`0.0` if current tick is an impulse).
    pub next_impulse_in_ms: f32,
    /// Combat directive from [`crate::tas_combat::TasCombat`].
    pub combat: CombatDirective,
    /// Active non-locomotion `[X]` gate (revive / capture / console).
    pub interact_gate: InteractGate,
}

/// 250 Hz `LIVE`-synced TAS camera and input multiplexer.
#[derive(Clone, Debug, Default)]
pub struct TasInputArbiter {
    pub calibrator: PxPerRadCalibrator,
    pub sequencer: KeySequencer,
    pub flick_state: FlickState,
    pub scurve: SCurveCameraArbiter,
    pub pre_align_gate: PreAlignGate,
    pub transition_gate: TransitionGate,
    /// Optional continuously held ability scan code (e.g., Gauss Mach Rush `[1]`).
    pub hold_ability_scan: Option<u16>,
    /// `matrix_seq` and timestamp on which the last non-zero mouse delta was emitted; enforces
    /// at most ONE mouse send per observed `LIVE` game frame AND `>= MIN_MOUSE_SEND_INTERVAL_MS`
    /// so 144–240 FPS frames never stack deltas inside the mouse transport pipeline.
    last_mouse_seq: Option<u64>,
    last_mouse_ms: Option<u64>,
    last_slew_ms: Option<u64>,
    flick_cooldown_until_ms: u64,
    firing_started_ms: u64,
    prev_shift_down: bool,
    pending_dx: i32,
    pending_dy: i32,
    pending_sent_ms: u64,
    pending_base_basis: Option<CameraBasis>,
    /// Locked `(aim_dir, release_ms)` while a vertical Operator Void Sling is charging `Space` so
    /// brief intervening `Sprint` frames never pull vertical shaft pitch back down to horizontal.
    active_sling_aim: Option<([f32; 3], u64)>,
    prev_in_operator: bool,
    /// Timestamp when `PreAlignGate` began holding `Ctrl`; capped at `220 ms` so the Warframe
    /// never stalls in a crouch if camera alignment takes longer or target shifts mid-turn.
    pre_align_crouch_since_ms: Option<u64>,
    /// Whether Operator Transference (`SCAN_5`) is permitted by `LocomotionPolicy` (defaults to `false`).
    allow_operator: bool,
    /// Tightens flat `BulletJump` pre-align yaw cone from `±9°` to `±6°` when `local_clearance_m < 1.1 m`.
    pre_align_narrow_corridor: bool,
    /// When `true` during `PreAligning`, releases both `WASD` and `Shift` together to avoid sprinting into a close wall.
    pre_align_close_wall_ahead: bool,
}

impl TasInputArbiter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Updates whether Operator Transference (`SCAN_5`) is permitted by `LocomotionPolicy`.
    /// Defaults to `false`. When `false`, `step` and `apply_transition_gate` MUST NEVER emit `SCAN_5`.
    pub fn set_allow_operator(&mut self, allow: bool) {
        self.allow_operator = allow;
        if !allow {
            self.sequencer.cancel_transference();
        }
    }

    pub fn allow_operator(&self) -> bool {
        self.allow_operator
    }

    /// Updates corridor clearance and close-wall context for `PreAlignGate` and `PreAligning` motion.
    pub fn set_pre_align_context(&mut self, local_clearance_m: f32, close_wall_ahead: bool) {
        let narrow = local_clearance_m.is_finite() && local_clearance_m < NARROW_CORRIDOR_CLEARANCE_M;
        self.pre_align_narrow_corridor = narrow;
        self.pre_align_close_wall_ahead = close_wall_ahead;
        self.pre_align_gate.set_cone_rad(if narrow {
            NARROW_PRE_ALIGN_CONE_RAD
        } else {
            DEFAULT_PRE_ALIGN_CONE_RAD
        });
    }

    /// Resets S-curve camera velocity, acceleration & sub-pixel accumulators (e.g. on pause/UI handoff).
    pub fn reset_camera_state(&mut self) {
        self.scurve.reset_3d_state();
        self.pre_align_gate = PreAlignGate::default();
        self.transition_gate.reset();
        self.hold_ability_scan = None;
        self.last_slew_ms = None;
        self.last_mouse_seq = None;
        self.last_mouse_ms = None;
        self.pending_dx = 0;
        self.pending_dy = 0;
        self.pending_base_basis = None;
        self.active_sling_aim = None;
        self.pre_align_crouch_since_ms = None;
        self.pre_align_narrow_corridor = false;
        self.pre_align_close_wall_ahead = false;
    }

    /// Executes one tick of [`TransitionGate`] against live [`wf_proto::FastPose`] confirmation,
    /// injecting the transition key into `frame` when pressing and suppressing conflicting
    /// keys while the transition key is actively held.
    pub fn apply_transition_gate(
        &mut self,
        request: Option<TransitionKind>,
        pose: &wf_proto::FastPose,
        external_confirmed: bool,
        now_ms: u64,
        frame: &mut TasInputFrame,
    ) -> TransitionStepOutput {
        let effective_request = if !self.allow_operator
            && matches!(request, Some(TransitionKind::Transference { .. }))
        {
            None
        } else {
            request
        };
        let out = self
            .transition_gate
            .step(effective_request, pose, external_confirmed, now_ms);
        if let Some(scan) = out.key_down {
            if scan == SCAN_5 && !self.allow_operator {
                return TransitionStepOutput {
                    status: TransitionStatus::Idle,
                    key_down: None,
                    attempts: 0,
                };
            }
            if let Some(held) = self.hold_ability_scan {
                if held != scan {
                    frame.keys_down.retain(|&k| k != held);
                }
            }
            if scan == SCAN_5 {
                frame.keys_down.retain(|&k| !matches!(k, SCAN_CTRL | SCAN_SPACE));
                frame.rmb = false;
            }
            if !frame.keys_down.contains(&scan) {
                frame.keys_down.push(scan);
                frame.keys_down.sort_unstable();
            }
        }
        out
    }

    /// Steps [`TasInputArbiter::step`] and applies [`TasInputArbiter::apply_transition_gate`]
    /// in a single tick.
    pub fn step_with_transition(
        &mut self,
        inp: &ArbiterTickInput,
        transition: Option<TransitionKind>,
        pose: &wf_proto::FastPose,
        external_confirmed: bool,
    ) -> (TasInputFrame, TransitionStepOutput) {
        let mut frame = self.step(inp);
        let out = self.apply_transition_gate(
            transition,
            pose,
            external_confirmed,
            inp.now_ms,
            &mut frame,
        );
        (frame, out)
    }

    /// Steps the multiplexer with explicit [`wf_proto::CursorMode`] (`Relative3DCamera` vs `AbsoluteUiCursor`).
    pub fn step_cursor_mode(
        &mut self,
        inp: &ArbiterTickInput,
        cursor_mode: wf_proto::CursorMode,
    ) -> (TasInputFrame, CursorModeStepOutput) {
        let dt = self
            .last_slew_ms
            .map_or(0.004, |prev| (inp.now_ms.saturating_sub(prev) as f32 / 1000.0).clamp(0.001, 0.05));
        match cursor_mode {
            wf_proto::CursorMode::AbsoluteUiCursor { .. } => {
                self.last_slew_ms = Some(inp.now_ms);
                self.sequencer.clear();
                self.hold_ability_scan = None;
                self.flick_state = FlickState::Idle;
                let ui = self.scurve.step_cursor_mode(cursor_mode, 0.0, 0.0, dt);
                let mut frame = TasInputFrame {
                    lmb: ui.ui_click_left,
                    rmb: ui.ui_click_right,
                    ..TasInputFrame::default()
                };
                frame.telemetry = self.build_telemetry(CameraOwner::Idle, inp.interact_gate, false, false);
                (frame, ui)
            }
            wf_proto::CursorMode::Relative3DCamera => {
                self.scurve.leave_ui_cursor_if_active();
                let frame = self.step(inp);
                let ui = CursorModeStepOutput {
                    mode: cursor_mode,
                    camera: SCurveStepOutput::default(),
                    ui_norm_pos: None,
                    ui_click_left: false,
                    ui_click_right: false,
                };
                (frame, ui)
            }
        }
    }

    /// Advances the 250 Hz multiplexer by one tick and returns the abstract [`TasInputFrame`].
    pub fn step(&mut self, inp: &ArbiterTickInput) -> TasInputFrame {
        let matrix_updated = self.sequencer.observe_live_frame(inp.matrix_seq, inp.now_ms);
        let basis = camera_basis_from_matrix(&inp.camera_matrix);

        // Online `px_per_rad` self-calibration only after mouse transport lag settles (>= 48 ms)
        // so 200 FPS 5 ms frames never divide by camera-bob noise and inflate sensitivity.
        if matrix_updated && inp.now_ms.saturating_sub(self.pending_sent_ms) >= CALIB_SETTLE_MS {
            if let (Some(cur), Some(prev)) = (basis, self.pending_base_basis) {
                if self.pending_dx != 0 || self.pending_dy != 0 {
                    let side = cur.fwd_xz[0] * prev.right_xz[0] + cur.fwd_xz[1] * prev.right_xz[1];
                    let fwd = cur.fwd_xz[0] * prev.fwd_xz[0] + cur.fwd_xz[1] * prev.fwd_xz[1];
                    let actual_dyaw = side.atan2(fwd);
                    let actual_dpitch = cur.pitch_rad - prev.pitch_rad;
                    self.calibrator.observe_delta(
                        self.pending_dx,
                        self.pending_dy,
                        actual_dyaw,
                        actual_dpitch,
                    );
                    self.calibrator.px_per_rad_x = self.calibrator.px_per_rad_x.clamp(LIVE_MIN_PX_PER_RAD, LIVE_MAX_PX_PER_RAD);
                    self.calibrator.px_per_rad_y = self.calibrator.px_per_rad_y.clamp(LIVE_MIN_PX_PER_RAD, LIVE_MAX_PX_PER_RAD);
                    self.pending_dx = 0;
                    self.pending_dy = 0;
                    self.pending_base_basis = None;
                }
            }
        }

        let mut frame = TasInputFrame::default();
        let eye = [inp.player_pos[0], inp.player_pos[1] + EYE_HEIGHT_M, inp.player_pos[2]];

        // 1. Non-locomotion `[X]` gates (downed revive takes highest priority).
        let effective_gate = if inp.hp <= 0.0 {
            InteractGate::ReviveDowned
        } else {
            inp.interact_gate
        };

        if effective_gate != InteractGate::None {
            self.flick_state = FlickState::Idle;
            self.scurve.reset_3d_state();
            match effective_gate {
                InteractGate::ReviveDowned => {
                    self.sequencer.schedule_revive_hold(inp.now_ms);
                }
                InteractGate::CaptureTarget | InteractGate::ConsoleOrElevator => {
                    if inp.in_operator && self.allow_operator {
                        self.sequencer.schedule_transference_urgent(inp.now_ms);
                    } else if inp.grounded {
                        self.sequencer.schedule_interact_tap(inp.now_ms);
                    }
                }
                InteractGate::ExitFlightForInteract => {
                    // Toggle Razorwing [4] off and block [X] until grounded == true.
                    self.sequencer.schedule_tap(SCAN_4, 13, inp.now_ms, None);
                }
                InteractGate::None | InteractGate::HoldPosition => {}
            }
            self.sequencer.sample(inp.now_ms, &mut frame.keys_down, &mut frame.rmb);
            frame.keys_down.sort_unstable();
            frame.keys_down.dedup();
            self.prev_shift_down = frame.is_down(SCAN_SHIFT);
            frame.telemetry = self.build_telemetry(CameraOwner::Idle, effective_gate, false, false);
            return frame;
        }

        // 2. Determine whether this tick is an Impulse Frame (Movement owns camera).
        let is_priority_shoot = matches!(
            inp.combat.action,
            CombatAction::Shoot {
                kind: crate::tas_combat::TargetKind::CaptureTarget
                    | crate::tas_combat::TargetKind::DestructibleGrate
                    | crate::tas_combat::TargetKind::HostileEnemy { is_objective: true },
                ..
            }
        );
        let close_priority_combat = match inp.combat.action {
            CombatAction::Shoot {
                kind: crate::tas_combat::TargetKind::CaptureTarget
                    | crate::tas_combat::TargetKind::DestructibleGrate
                    | crate::tas_combat::TargetKind::HostileEnemy { is_objective: true },
                aim_point,
                ..
            } => {
                let d = ((aim_point[0] - eye[0]).powi(2)
                    + (aim_point[1] - eye[1]).powi(2)
                    + (aim_point[2] - eye[2]).powi(2))
                .sqrt();
                d <= 12.0
            }
            _ => false,
        };
        if inp.in_operator != self.prev_in_operator {
            self.sequencer.finish_transference_settle();
            self.active_sling_aim = None;
            self.prev_in_operator = inp.in_operator;
        }
        if !inp.in_operator
            || self.active_sling_aim.is_some_and(|(_, until)| inp.now_ms >= until)
        {
            self.active_sling_aim = None;
        }
        let in_tf_settle = self.sequencer.in_transference_settle(inp.now_ms);
        let held_sling_dir = self.active_sling_aim.map(|(d, _)| d);
        // Active charging vertical VoidSling owns the camera vector until Space releases so next-tick
        // MPC jitter can NEVER yank a vertical climb sling back down to flat pitch mid-charge.
        // While waiting for Warframe's `[5]` Transference swap (`in_tf_settle`), suppress BulletJump
        // camera impulses so the camera stays level along `move_dir` instead of pitching upward.
        let impulse_dir = if in_tf_settle {
            None
        } else {
            held_sling_dir.or_else(|| inp.action.and_then(|a| impulse_direction(a, inp.player_pos)))
        };
        let is_impulse_now = !close_priority_combat
            && !in_tf_settle
            && (held_sling_dir.is_some()
                || inp.next_impulse_in_ms <= 0.0
                || inp.action.is_some_and(|a| {
                    a.needs_camera_impulse()
                        || matches!(a, TasAction::FlightThrust3D { dir, .. }
                            if basis.is_some_and(|b| {
                                let (ey, ep) = angular_error_to_dir(&b, dir);
                                ey.hypot(ep) > FLIGHT_TIGHT_TURN_RAD
                            }))
                }));

        // Pre-Align Gate (`<= 9°` / `0.157 rad` cone; `<= 6°` in narrow corridors `< 1.1 m`) for
        // directional launch impulses (`BulletJump`, `VoidSling`, `WormholeCast`). Holds preparatory
        // crouch/charge while slewing camera into the launch cone, suppressing the jump/cast pulse until aligned.
        let (impulse_aligned, pre_align_crouch, pre_align_charge, is_pre_aligning) = if close_priority_combat
            && matches!(inp.action, Some(TasAction::BulletJump { .. } | TasAction::VoidSling { .. }))
        {
            self.pre_align_crouch_since_ms = None;
            (false, false, false, false)
        } else {
            let dir_imp = if in_tf_settle {
                None
            } else {
                inp.action.and_then(|a| DirectionalImpulse::from_tas_action(a, inp.player_pos))
            };
            let dec = self.pre_align_gate.evaluate_matrix(dir_imp, &inp.camera_matrix);
            let sling_cone = match inp.action {
                Some(TasAction::VoidSling { pitch, .. }) if pitch <= 0.30 => Some(0.36),
                Some(TasAction::VoidSling { .. }) => Some(0.26),
                _ => None,
            };
            let flat_bj_yaw_cone = if self.pre_align_narrow_corridor {
                NARROW_PRE_ALIGN_CONE_RAD
            } else {
                DEFAULT_PRE_ALIGN_CONE_RAD
            };
            let bj_ok = match (inp.action, basis) {
                (Some(TasAction::BulletJump { yaw, pitch }), Some(b)) if pitch <= 0.15 => {
                    // Flat corridor BulletJump: allow ±9 deg yaw (±6 deg in narrow corridors < 1.1 m),
                    // <= +8 deg above target pitch (lintel safety) and up to -16 deg below target pitch
                    // (`ep > 0`: looking slightly down still launches flat forward in Warframe without
                    // waiting for pitch slew).
                    let (sy, cy) = yaw.sin_cos();
                    let (sp, cp) = pitch.clamp(-1.45, 1.45).sin_cos();
                    let (ey, ep) = angular_error_to_dir(&b, [sy * cp, sp, cy * cp]);
                    ey.abs() <= flat_bj_yaw_cone && ep >= -0.14 && ep <= 0.28
                }
                (Some(TasAction::BulletJump { .. }), _) => dec.angular_error_rad <= 0.24,
                _ => false,
            };
            let allow_fire = match inp.action {
                Some(TasAction::BulletJump { pitch, .. }) if pitch <= 0.15 => bj_ok,
                _ => {
                    dec.allow_fire
                        || sling_cone.is_some_and(|c| dec.angular_error_rad <= c)
                        || bj_ok
                }
            };
            // Only hold preparatory crouch right before entering the launch cone (`~5°` lead) for
            // BulletJump — NEVER for VoidSling, where premature `Ctrl` activates Void Mode for 60 ms,
            // drains Operator energy, and drops `Ctrl` right before `schedule_void_sling` fires.
            let crouch_lead_rad = match inp.action {
                Some(TasAction::BulletJump { pitch, .. }) if pitch <= 0.15 => flat_bj_yaw_cone + 0.09,
                _ => 0.35,
            };
            let mut hold_crouch = !allow_fire
                && dec.hold_crouch
                && dec.angular_error_rad <= crouch_lead_rad
                && !matches!(inp.action, Some(TasAction::VoidSling { .. }));
            if hold_crouch {
                let since = *self.pre_align_crouch_since_ms.get_or_insert(inp.now_ms);
                if inp.now_ms.saturating_sub(since) >= 60 {
                    hold_crouch = false;
                }
            } else {
                self.pre_align_crouch_since_ms = None;
            }
            // Never hold Space (`pre_align_charge`) while unaligned for VoidSling: premature Space
            // starts charging an orb in the wrong direction and locks out `schedule_void_sling`.
            (allow_fire, hold_crouch, false, dir_imp.is_some() && !allow_fire)
        };

        // 3. Schedule movement keyboard combos and non-weapon drop-back / reload / swap.
        if let Some(action) = inp.action {
            let suppress_slide = close_priority_combat && matches!(action, TasAction::Slide { .. });
            let in_tf_settle = self.sequencer.in_transference_settle(inp.now_ms)
                && !matches!(action, TasAction::TransferenceToggle);
            if impulse_aligned && !suppress_slide && !in_tf_settle {
                self.schedule_movement_keys(action, inp.now_ms, inp.grounded);
            }
        }
        if inp.combat.need_warframe_weapons {
            if inp.in_operator {
                if self.allow_operator {
                    self.sequencer.schedule_transference_urgent(inp.now_ms);
                }
            } else {
                // Non-operator non-weapon mode (Wukong Cloud Walker): cancel via [2] to shoot objectives/grates.
                self.sequencer.schedule_tap(SCAN_2, 17, inp.now_ms, None);
            }
        }
        if let CombatAction::Melee { .. } = inp.combat.action {
            self.sequencer.schedule_tap(SCAN_E, 14, inp.now_ms, None);
        }
        if inp.combat.request_weapon_swap {
            self.sequencer.schedule_tap(SCAN_F, 15, inp.now_ms, None);
        } else if inp.combat.request_reload
            && !is_impulse_now
            && !matches!(self.flick_state, FlickState::AimingTarget { .. })
        {
            self.sequencer.schedule_reload(inp.now_ms);
        }

        // 4. Camera ownership & LIVE-synced combat flick state machine.
        // CRITICAL: Emit mouse movement at most once per LIVE `matrix_seq` AND at most once per
        // `MIN_MOUSE_SEND_INTERVAL_MS` (~70 Hz) so 144–240 FPS games never stack deltas across
        // Warframe's ~25 ms mouse transport lag.
        let interval_ok = self
            .last_mouse_ms
            .is_none_or(|t| inp.now_ms.saturating_sub(t) >= MIN_MOUSE_SEND_INTERVAL_MS);
        let can_send_mouse = self.last_mouse_seq != Some(inp.matrix_seq) && interval_ok;
        let mut camera_owner = CameraOwner::Idle;
        let mut flick_suppressed = false;
        let mut flick_timed_out = false;
        let min_free_window_ms = 2.0 * self.sequencer.frame_dt_ms;

        if is_impulse_now {
            // Preempt any in-flight combat flick immediately when an Impulse Frame arrives.
            if !matches!(self.flick_state, FlickState::Idle) {
                self.flick_state = FlickState::Idle;
            }
            if matches!(inp.combat.action, CombatAction::Shoot { .. }) {
                flick_suppressed = true;
            }
            camera_owner = CameraOwner::MovementImpulse;
            if can_send_mouse {
                if let (Some(b), Some(dir)) = (basis, impulse_dir.or(nonzero_dir(inp.move_dir))) {
                    self.steer_slew(
                        &mut frame,
                        b,
                        dir,
                        inp.now_ms,
                        inp.matrix_seq,
                        IMPULSE_MAX_VEL,
                        IMPULSE_MAX_VEL,
                        IMPULSE_MAX_ACCEL,
                        FLICK_CONFIRM_ERR_RAD,
                    );
                }
            }
        } else if let Some(b) = basis {
            if is_priority_shoot {
                // Smooth sustained slew-rate tracking & pulsing fire for mission targets
                // (`CaptureTarget`, `DestructibleGrate`): eliminates 200 FPS flick timeouts,
                // eliminates snap-whipping back and forth, and kills CaptureTarget in ~1 s.
                if let CombatAction::Shoot { aim_point, fire_mode, .. } = inp.combat.action {
                    let to_tgt = [aim_point[0] - eye[0], aim_point[1] - eye[1], aim_point[2] - eye[2]];
                    let dist = (to_tgt[0] * to_tgt[0] + to_tgt[1] * to_tgt[1] + to_tgt[2] * to_tgt[2]).sqrt();
                    let (ey, ep) = angular_error_to_dir(&b, to_tgt);
                    let ang_err = ey.hypot(ep);
                    let allow_angle = if close_priority_combat { std::f32::consts::PI } else { MAX_COMBAT_FLICK_RAD };
                    if ang_err <= allow_angle && (close_priority_combat || inp.next_impulse_in_ms >= min_free_window_ms) {
                        camera_owner = CameraOwner::CombatFreeFrame;
                        if can_send_mouse {
                            self.steer_slew(
                                &mut frame,
                                b,
                                to_tgt,
                                inp.now_ms,
                                inp.matrix_seq,
                                COMBAT_TRACK_MAX_VEL,
                                COMBAT_TRACK_MAX_VEL * 0.85,
                                COMBAT_TRACK_MAX_ACCEL,
                                0.018,
                            );
                        }
                        let fire_cone = if dist < 5.5 {
                            0.36
                        } else if dist < 10.0 {
                            0.24
                        } else if dist < 18.0 {
                            0.14
                        } else {
                            0.085
                        };
                        if ang_err <= fire_cone {
                            frame.lmb = match fire_mode {
                                FireMode::Auto => true,
                                FireMode::Semi | FireMode::Burst | FireMode::Charge => {
                                    (inp.now_ms % SEMI_FIRE_CYCLE_MS) < SEMI_FIRE_HOLD_MS
                                }
                            };
                            self.flick_state = FlickState::Firing {
                                target: aim_point,
                                matrix_seq: inp.matrix_seq,
                                fire_mode,
                            };
                        } else {
                            self.flick_state = FlickState::AimingTarget {
                                target: aim_point,
                                sent_at_ms: inp.now_ms,
                                matrix_seq: inp.matrix_seq,
                                fire_mode,
                                frames_waited: 0,
                            };
                        }
                    } else {
                        self.flick_state = FlickState::Idle;
                        if can_send_mouse {
                            self.steer_idle_move(&mut frame, b, inp.move_dir, inp.now_ms, inp.matrix_seq);
                        }
                    }
                }
            } else {
                match self.flick_state {
                    FlickState::Idle => {
                        let on_cooldown = inp.now_ms < self.flick_cooldown_until_ms;
                        if let CombatAction::Shoot { aim_point, fire_mode, .. } = inp.combat.action {
                            let to_tgt = [aim_point[0] - eye[0], aim_point[1] - eye[1], aim_point[2] - eye[2]];
                            let (ey, ep) = angular_error_to_dir(&b, to_tgt);
                            let ang_err = ey.hypot(ep);

                            if inp.next_impulse_in_ms < min_free_window_ms || ang_err > MAX_COMBAT_FLICK_RAD || on_cooldown {
                                flick_suppressed = !on_cooldown;
                                if can_send_mouse {
                                    self.steer_idle_move(&mut frame, b, inp.move_dir, inp.now_ms, inp.matrix_seq);
                                }
                            } else {
                                camera_owner = CameraOwner::CombatFreeFrame;
                                if ang_err < FLICK_CONFIRM_ERR_RAD {
                                    // Already on target: fire immediately.
                                    self.scurve.reset_3d_state();
                                    self.firing_started_ms = inp.now_ms;
                                    self.flick_state = FlickState::Firing {
                                        target: aim_point,
                                        matrix_seq: inp.matrix_seq,
                                        fire_mode,
                                    };
                                    frame.lmb = true;
                                } else if can_send_mouse {
                                    self.steer_slew(
                                        &mut frame,
                                        b,
                                        to_tgt,
                                        inp.now_ms,
                                        inp.matrix_seq,
                                        COMBAT_TRACK_MAX_VEL,
                                        COMBAT_TRACK_MAX_VEL * 0.85,
                                        COMBAT_TRACK_MAX_ACCEL,
                                        FLICK_CONFIRM_ERR_RAD,
                                    );
                                    self.flick_state = FlickState::AimingTarget {
                                        target: aim_point,
                                        sent_at_ms: inp.now_ms,
                                        matrix_seq: inp.matrix_seq,
                                        fire_mode,
                                        frames_waited: 0,
                                    };
                                }
                            }
                        } else if can_send_mouse {
                            self.steer_idle_move(&mut frame, b, inp.move_dir, inp.now_ms, inp.matrix_seq);
                        }
                    }
                    FlickState::AimingTarget {
                        target,
                        sent_at_ms,
                        matrix_seq,
                        fire_mode,
                        frames_waited,
                    } => {
                        camera_owner = CameraOwner::CombatFreeFrame;
                        if inp.matrix_seq != matrix_seq {
                            let to_tgt = [target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]];
                            let (ey, ep) = angular_error_to_dir(&b, to_tgt);
                            let err = ey.hypot(ep);
                            if err < FLICK_CONFIRM_ERR_RAD {
                                self.scurve.reset_3d_state();
                                self.firing_started_ms = inp.now_ms;
                                self.flick_state = FlickState::Firing {
                                    target,
                                    matrix_seq: inp.matrix_seq,
                                    fire_mode,
                                };
                                frame.lmb = true;
                            } else if interval_ok {
                                if frames_waited + 1 >= 4 {
                                    flick_timed_out = true;
                                    self.flick_cooldown_until_ms = inp.now_ms.saturating_add(COMBAT_REFLICK_COOLDOWN_MS);
                                    let restore_dir = calm_move_dir(inp.move_dir).unwrap_or(b.fwd3);
                                    self.steer_slew(
                                        &mut frame,
                                        b,
                                        restore_dir,
                                        inp.now_ms,
                                        inp.matrix_seq,
                                        IDLE_MAX_VEL_YAW,
                                        IDLE_MAX_VEL_PITCH,
                                        IDLE_MAX_ACCEL,
                                        MOVE_IDLE_DEADZONE_RAD,
                                    );
                                    self.flick_state = FlickState::Restoring {
                                        move_dir: restore_dir,
                                        matrix_seq: inp.matrix_seq,
                                        frames_waited: 0,
                                    };
                                } else {
                                    self.steer_slew(
                                        &mut frame,
                                        b,
                                        to_tgt,
                                        inp.now_ms,
                                        inp.matrix_seq,
                                        COMBAT_TRACK_MAX_VEL,
                                        COMBAT_TRACK_MAX_VEL * 0.85,
                                        COMBAT_TRACK_MAX_ACCEL,
                                        FLICK_CONFIRM_ERR_RAD,
                                    );
                                    self.flick_state = FlickState::AimingTarget {
                                        target,
                                        sent_at_ms,
                                        matrix_seq: inp.matrix_seq,
                                        fire_mode,
                                        frames_waited: frames_waited + 1,
                                    };
                                }
                            }
                        }
                    }
                    FlickState::Firing { matrix_seq, .. } => {
                        camera_owner = CameraOwner::CombatFreeFrame;
                        if inp.matrix_seq == matrix_seq || inp.now_ms.saturating_sub(self.firing_started_ms) < 15 {
                            frame.lmb = true;
                        } else {
                            frame.lmb = false;
                            self.flick_cooldown_until_ms = inp.now_ms.saturating_add(COMBAT_REFLICK_COOLDOWN_MS);
                            let restore_dir = calm_move_dir(inp.move_dir).unwrap_or(b.fwd3);
                            let (my, mp) = angular_error_to_dir(&b, restore_dir);
                            if my.hypot(mp) < FLICK_CONFIRM_ERR_RAD {
                                self.flick_state = FlickState::Idle;
                            } else {
                                self.steer_slew(
                                    &mut frame,
                                    b,
                                    restore_dir,
                                    inp.now_ms,
                                    inp.matrix_seq,
                                    IDLE_MAX_VEL_YAW,
                                    IDLE_MAX_VEL_PITCH,
                                    IDLE_MAX_ACCEL,
                                    MOVE_IDLE_DEADZONE_RAD,
                                );
                                self.flick_state = FlickState::Restoring {
                                    move_dir: restore_dir,
                                    matrix_seq: inp.matrix_seq,
                                    frames_waited: 0,
                                };
                            }
                        }
                    }
                    FlickState::Restoring {
                        move_dir,
                        matrix_seq,
                        frames_waited,
                    } => {
                        camera_owner = CameraOwner::CombatFreeFrame;
                        if inp.matrix_seq != matrix_seq {
                            let (my, mp) = angular_error_to_dir(&b, move_dir);
                            if my.hypot(mp) < MOVE_IDLE_DEADZONE_RAD || (interval_ok && frames_waited + 1 >= 4) {
                                self.flick_state = FlickState::Idle;
                            } else if interval_ok {
                                self.steer_slew(
                                    &mut frame,
                                    b,
                                    move_dir,
                                    inp.now_ms,
                                    inp.matrix_seq,
                                    IDLE_MAX_VEL_YAW,
                                    IDLE_MAX_VEL_PITCH,
                                    IDLE_MAX_ACCEL,
                                    MOVE_IDLE_DEADZONE_RAD,
                                );
                                self.flick_state = FlickState::Restoring {
                                    move_dir,
                                    matrix_seq: inp.matrix_seq,
                                    frames_waited: frames_waited + 1,
                                };
                            }
                        }
                    }
                }
            }
        }

        // 5. Ground/air WASD basis rotation using actual current LIVE camera forward/right.
        let roll_combo_active = self.sequencer.is_combo_active(2, inp.now_ms)
            || self.sequencer.is_combo_active(3, inp.now_ms);
        let sling_combo_active = self.sequencer.is_combo_active(8, inp.now_ms);
        if let Some(b) = basis {
            let pause_for_vertical_sling = !impulse_aligned
                && held_sling_dir.is_none()
                && !sling_combo_active
                && matches!(inp.action, Some(TasAction::VoidSling { pitch, .. }) if pitch > 0.40);
            let pause_for_close_wall = is_pre_aligning
                && self.pre_align_close_wall_ahead
                && held_sling_dir.is_none()
                && !sling_combo_active;
            if sling_combo_active {
                // Warframe's directional Void Sling steers by held WASD relative to camera; while
                // a VoidSling Space combo is in flight, hold pure W (never A/S/D) so the orb
                // always launches straight along the camera crosshair.
                frame.keys_down.push(SCAN_W);
                if !roll_combo_active {
                    frame.keys_down.push(SCAN_SHIFT);
                }
            } else {
                let desired_xz = if pause_for_vertical_sling || pause_for_close_wall {
                    None
                } else {
                    action_ground_dir_xz(inp.action, inp.move_dir)
                };
                if let Some(dir_xz) = desired_xz {
                    let [w, a, s, d] = compute_ground_wasd(dir_xz, b.fwd_xz, b.right_xz);
                    if w { frame.keys_down.push(SCAN_W); }
                    if a { frame.keys_down.push(SCAN_A); }
                    if s { frame.keys_down.push(SCAN_S); }
                    if d { frame.keys_down.push(SCAN_D); }
                    // Keep Shift held continuously across Sprint/BulletJump/DoubleJump/AimGlide/Transference
                    // so short (<200 ms) Shift drops NEVER trigger Warframe's accidental `DoDodgeRoll`
                    // (`PM_DODGE=true` for 0.90 s, which blocks `[5]` Transference!).
                    let want_sprint = !matches!(
                        inp.action,
                        Some(
                            TasAction::GroundRoll { .. }
                                | TasAction::AirRoll { .. }
                                | TasAction::GlideRoll { .. }
                                | TasAction::FlightThrust3D { boost: false, .. }
                        )
                    );
                    if !roll_combo_active && want_sprint {
                        frame.keys_down.push(SCAN_SHIFT);
                    }
                }
            }
            if matches!(inp.action, Some(TasAction::AimGlide { .. })) {
                frame.rmb = true;
            }
            // Hold Ctrl continuously during LandingCancel or BulletJump pre-alignment.
            if pre_align_crouch || matches!(inp.action, Some(TasAction::LandingCancel { .. })) {
                frame.keys_down.push(SCAN_CTRL);
            }
            if pre_align_charge {
                frame.keys_down.push(SCAN_SPACE);
            }
            if let Some(TasAction::FlightThrust3D { dir, .. }) = inp.action {
                if dir[1] > 0.20 {
                    frame.keys_down.push(SCAN_SPACE);
                } else if dir[1] < -0.20 {
                    frame.keys_down.push(SCAN_CTRL);
                }
            }
        }

        // 6. Sample active key-sequencer phases into `frame`.
        self.sequencer.sample(inp.now_ms, &mut frame.keys_down, &mut frame.rmb);
        if let Some(scan) = self.hold_ability_scan {
            if !frame.is_down(SCAN_5)
                && !self.sequencer.has_pending_transference(inp.now_ms)
                && !in_tf_settle
            {
                frame.keys_down.push(scan);
            }
        }
        if frame.is_down(SCAN_5) || self.sequencer.has_pending_transference(inp.now_ms) {
            // Keep `[5]` Transference clean of Ctrl/Space/RMB (do NOT drop continuous Shift, which
            // would look like a <200 ms Shift tap -> DoDodgeRoll -> PM_DODGE!).
            frame.keys_down.retain(|&k| !matches!(k, SCAN_CTRL | SCAN_SPACE));
            frame.rmb = false;
        }
        frame.keys_down.sort_unstable();
        frame.keys_down.dedup();
        self.prev_shift_down = frame.is_down(SCAN_SHIFT);
        frame.telemetry = self.build_telemetry(camera_owner, effective_gate, flick_suppressed, flick_timed_out);
        frame
    }

    fn schedule_movement_keys(&mut self, action: TasAction, now_ms: u64, grounded: bool) {
        match action {
            TasAction::BulletJump { .. } => self.sequencer.schedule_bullet_jump(now_ms),
            TasAction::GlideRoll { .. } => self.sequencer.schedule_glide_roll(now_ms),
            TasAction::GroundRoll { .. } | TasAction::AirRoll { .. } => {
                self.sequencer.schedule_roll_tap(now_ms, self.prev_shift_down);
            }
            TasAction::Slide { .. } => {
                // Crisp 180 ms Slide burst with 340 ms cadence so holding Slide never decays into
                // 2.8 m/s crouch-walk while still sliding cleanly under low overhangs.
                const TAG: u8 = 4;
                if !self.sequencer.is_combo_active(TAG, now_ms) {
                    let hold = self.sequencer.phase_u64().max(180);
                    self.sequencer.push_key(SCAN_CTRL, now_ms, now_ms + hold);
                    self.sequencer.mark_combo(TAG, now_ms + hold + 160);
                }
            }
            TasAction::LandingCancel { .. } => {
                // Hold Ctrl for 240 ms across touchdown so a 1-frame early transition to Sprint
                // never releases slide before impact and leaks a 1.0 s heavy-landing stagger.
                const TAG: u8 = 4;
                if !self.sequencer.is_combo_active(TAG, now_ms) {
                    let hold = self.sequencer.phase_u64().max(240);
                    self.sequencer.push_key(SCAN_CTRL, now_ms, now_ms + hold);
                    self.sequencer.mark_combo(TAG, now_ms + 120);
                }
            }
            TasAction::DoubleJump { .. } | TasAction::BrakeDoubleJump | TasAction::WallHop { .. } => {
                self.sequencer.schedule_tap(SCAN_SPACE, 5, now_ms, None);
            }
            TasAction::MeleeSlam { .. } => {
                self.sequencer.schedule_tap(SCAN_E, 6, now_ms, None);
            }
            TasAction::TransferenceToggle => {
                if self.allow_operator {
                    self.sequencer.schedule_transference(now_ms);
                }
            }
            TasAction::VoidSling { yaw, pitch, charge_s } => {
                let hold = (charge_s.max(0.0) * 1000.0).round() as u64;
                if let Some(release_ms) = self.sequencer.schedule_void_sling(now_ms, hold, grounded) {
                    // Only lock `active_sling_aim` on vertical climb slings (`pitch > 0.30`) so
                    // flat/balcony slings stay free to follow live MPC corrections during charge.
                    if pitch > 0.30 {
                        let cp = pitch.cos();
                        self.active_sling_aim =
                            Some(([yaw.sin() * cp, pitch.sin(), yaw.cos() * cp], release_ms + 35));
                    }
                }
            }
            TasAction::AbilityCast(slot) => {
                if let Some(scan) = ability_scan(slot) {
                    self.sequencer.schedule_tap(scan, 9, now_ms, None);
                }
            }
            TasAction::WormholeCast { .. } => {
                self.sequencer.schedule_tap(SCAN_3, 10, now_ms, None);
            }
            TasAction::Sprint { .. } | TasAction::AimGlide { .. } | TasAction::FlightThrust3D { .. } => {}
        }
    }

    fn steer_idle_move(&mut self, frame: &mut TasInputFrame, b: CameraBasis, raw_move_dir: [f32; 3], now_ms: u64, matrix_seq: u64) {
        let Some(dir) = calm_move_dir(raw_move_dir) else {
            let (vy, vp) = self.scurve.omega();
            if vy.hypot(vp) > 0.05 {
                let elapsed_ms = self.last_slew_ms.map(|prev| now_ms.saturating_sub(prev));
                if elapsed_ms.is_some_and(|ms| ms >= 50) {
                    self.scurve.reset_3d_state();
                    self.last_slew_ms = Some(now_ms);
                    return;
                }
                let dt = elapsed_ms.map_or(0.016, |ms| (ms as f32 / 1000.0).clamp(0.004, 0.020));
                self.last_slew_ms = Some(now_ms);
                self.scurve.set_px_per_rad(self.calibrator.px_per_rad_x, self.calibrator.px_per_rad_y);
                self.scurve.set_limits(IDLE_MAX_VEL_YAW, IDLE_MAX_ACCEL, MOVE_IDLE_DEADZONE_RAD);
                let out = self.scurve.step_error(0.0, 0.0, dt);
                self.record_mouse_delta(frame, out.mouse_dx, out.mouse_dy, b, now_ms, matrix_seq);
            }
            return;
        };
        self.steer_slew(
            frame,
            b,
            dir,
            now_ms,
            matrix_seq,
            IDLE_MAX_VEL_YAW,
            IDLE_MAX_VEL_PITCH,
            IDLE_MAX_ACCEL,
            MOVE_IDLE_DEADZONE_RAD,
        );
    }

    /// Jerk-limited S-curve angular controller (`<= 75 rad/s²` bounded via [`SCurveCameraArbiter`]).
    #[allow(clippy::too_many_arguments)]
    fn steer_slew(
        &mut self,
        frame: &mut TasInputFrame,
        b: CameraBasis,
        target_dir: [f32; 3],
        now_ms: u64,
        matrix_seq: u64,
        max_vel_yaw: f32,
        max_vel_pitch: f32,
        max_accel: f32,
        deadzone: f32,
    ) {
        let (ey, ep) = angular_error_to_dir(&b, target_dir);
        let elapsed_ms = self.last_slew_ms.map(|prev| now_ms.saturating_sub(prev));
        // If no mouse delta was emitted for >= 50 ms (frame hitch / deadzone / stall), the real
        // camera already stopped; reset stale S-curve velocity and cap per-send dt to 20 ms so a
        // single discrete `SendInput` packet never dumps a multi-frame angular backlog.
        if elapsed_ms.is_some_and(|ms| ms >= 50) {
            self.scurve.reset_3d_state();
        }
        let dt = elapsed_ms.map_or(0.016, |ms| (ms as f32 / 1000.0).clamp(0.004, 0.020));
        self.last_slew_ms = Some(now_ms);

        let pitch_scale = if max_vel_yaw > 1e-3 {
            (max_vel_pitch / max_vel_yaw).clamp(0.25, 1.0)
        } else {
            1.0
        };
        self.scurve.set_px_per_rad(self.calibrator.px_per_rad_x, self.calibrator.px_per_rad_y);
        self.scurve.set_limits(
            max_vel_yaw,
            max_accel.min(DEFAULT_MAX_ACCEL_RAD_S2),
            deadzone,
        );
        let out = self.scurve.step_error(ey, ep * pitch_scale, dt);
        self.record_mouse_delta(frame, out.mouse_dx, out.mouse_dy, b, now_ms, matrix_seq);
    }

    fn record_mouse_delta(&mut self, frame: &mut TasInputFrame, dx: i32, dy: i32, base: CameraBasis, now_ms: u64, matrix_seq: u64) {
        frame.mouse_dx = dx;
        frame.mouse_dy = dy;
        if dx != 0 || dy != 0 {
            self.last_mouse_seq = Some(matrix_seq);
            self.last_mouse_ms = Some(now_ms);
            if self.pending_base_basis.is_none() {
                self.pending_base_basis = Some(base);
                self.pending_sent_ms = now_ms;
            }
            self.pending_dx = self.pending_dx.saturating_add(dx);
            self.pending_dy = self.pending_dy.saturating_add(dy);
        }
    }

    fn build_telemetry(
        &self,
        camera_owner: CameraOwner,
        interact_gate: InteractGate,
        flick_suppressed_by_impulse: bool,
        flick_timed_out: bool,
    ) -> ArbiterTelemetry {
        ArbiterTelemetry {
            camera_owner,
            flick_state: self.flick_state,
            frame_dt_ms: self.sequencer.frame_dt_ms,
            phase_ms: self.sequencer.phase_ms(),
            px_per_rad_x: self.calibrator.px_per_rad_x,
            px_per_rad_y: self.calibrator.px_per_rad_y,
            interact_gate,
            flick_suppressed_by_impulse,
            flick_timed_out,
        }
    }
}

fn ability_scan(slot: u8) -> Option<u16> {
    match slot {
        1 => Some(SCAN_1),
        2 => Some(SCAN_2),
        3 => Some(SCAN_3),
        4 => Some(SCAN_4),
        _ => None,
    }
}

fn impulse_direction(action: TasAction, player_pos: [f32; 3]) -> Option<[f32; 3]> {
    match action {
        TasAction::BulletJump { yaw, pitch } | TasAction::VoidSling { yaw, pitch, .. } => {
            let (sy, cy) = yaw.sin_cos();
            let (sp, cp) = pitch.clamp(-1.45, 1.45).sin_cos();
            Some([sy * cp, sp, cy * cp])
        }
        TasAction::WallHop { exit_yaw, .. } => Some([exit_yaw.sin(), 0.25, exit_yaw.cos()]),
        TasAction::MeleeSlam { dir } => Some([dir[0], -0.9, dir[1]]),
        TasAction::WormholeCast { target } => {
            nonzero_dir([target[0] - player_pos[0], target[1] - (player_pos[1] + EYE_HEIGHT_M), target[2] - player_pos[2]])
        }
        TasAction::FlightThrust3D { dir, .. } => nonzero_dir(dir),
        _ => None,
    }
}

fn action_ground_dir_xz(action: Option<TasAction>, fallback_move_dir: [f32; 3]) -> Option<[f32; 2]> {
    match action {
        Some(
            TasAction::Sprint { dir }
            | TasAction::Slide { dir }
            | TasAction::LandingCancel { dir }
            | TasAction::GroundRoll { dir }
            | TasAction::DoubleJump { dir }
            | TasAction::AimGlide { dir }
            | TasAction::MeleeSlam { dir },
        ) => Some(dir),
        Some(
            TasAction::GlideRoll { yaw }
            | TasAction::AirRoll { yaw }
            | TasAction::WallHop { exit_yaw: yaw, .. }
            | TasAction::BulletJump { yaw, .. }
            | TasAction::VoidSling { yaw, .. },
        ) => Some([yaw.sin(), yaw.cos()]),
        Some(TasAction::FlightThrust3D { dir, .. }) => Some([dir[0], dir[2]]),
        Some(TasAction::BrakeDoubleJump) => None,
        _ => {
            if fallback_move_dir[0].hypot(fallback_move_dir[2]) > 1e-3 {
                Some([fallback_move_dir[0], fallback_move_dir[2]])
            } else {
                None
            }
        }
    }
}

fn nonzero_dir(v: [f32; 3]) -> Option<[f32; 3]> {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if n > 1e-3 && n.is_finite() {
        Some([v[0] / n, v[1] / n, v[2] / n])
    } else {
        None
    }
}

/// Normalizes a movement direction and clamps vertical pitch to `±MOVE_IDLE_MAX_PITCH_RAD`
/// so normal traversal / combat restore never points the camera straight into the floor or ceiling.
fn calm_move_dir(v: [f32; 3]) -> Option<[f32; 3]> {
    let h = v[0].hypot(v[2]);
    if h <= 1e-3 || !h.is_finite() {
        return None;
    }
    let pitch = (v[1] / h).atan().clamp(-MOVE_IDLE_MAX_PITCH_RAD, MOVE_IDLE_MAX_PITCH_RAD);
    let (sp, cp) = pitch.sin_cos();
    Some([(v[0] / h) * cp, sp, (v[2] / h) * cp])
}

#[cfg(test)]
mod tests {
    use super::*;
    use wf_proto::FastPose;

    fn base_tick(now_ms: u64, matrix_seq: u64) -> ArbiterTickInput {
        ArbiterTickInput {
            now_ms,
            matrix_seq,
            camera_matrix: matrix_from_yaw_pitch(0.0, 0.0),
            player_pos: [0.0, 0.0, 0.0],
            grounded: true,
            in_operator: false,
            hp: 300.0,
            action: Some(TasAction::Sprint { dir: [0.0, 1.0] }),
            move_dir: [0.0, 0.0, 1.0],
            next_impulse_in_ms: 200.0,
            combat: CombatDirective::default(),
            interact_gate: InteractGate::None,
        }
    }

    #[test]
    fn hold_ability_scan_keeps_gauss_mach_rush_held_and_releases_on_clear_or_gate() {
        let mut arb = TasInputArbiter::new();
        arb.hold_ability_scan = Some(SCAN_1);

        let f1 = arb.step(&base_tick(100, 1));
        assert!(f1.is_down(SCAN_1), "Gauss [1] must be held on tick 1");

        let f2 = arb.step(&base_tick(116, 2));
        assert!(f2.is_down(SCAN_1), "Gauss [1] must stay held across ticks");

        // Interact gate suppresses held ability key.
        let mut gate_inp = base_tick(132, 3);
        gate_inp.interact_gate = InteractGate::ReviveDowned;
        let f_gate = arb.step(&gate_inp);
        assert!(!f_gate.is_down(SCAN_1), "InteractGate must suppress held ability");

        // Clearing hold_ability_scan releases [1] immediately.
        arb.hold_ability_scan = None;
        let f_rel = arb.step(&base_tick(148, 4));
        assert!(!f_rel.is_down(SCAN_1), "Clearing hold_ability_scan must release [1]");
    }

    #[test]
    fn step_with_transition_presses_confirms_and_suppresses_conflicting_keys() {
        let mut arb = TasInputArbiter::new();
        arb.set_allow_operator(true);
        arb.hold_ability_scan = Some(SCAN_1);

        let mut pose = FastPose::default();
        pose.in_operator = false;

        // Tick 1: PressingKey emits [5] and suppresses conflicting held ability / Ctrl / Space / RMB.
        let mut inp1 = base_tick(100, 1);
        inp1.action = Some(TasAction::AimGlide { dir: [0.0, 1.0] });
        let (f1, t1) = arb.step_with_transition(
            &inp1,
            Some(TransitionKind::Transference { target_in_operator: true }),
            &pose,
            false,
        );
        assert_eq!(t1.status, TransitionStatus::PressingKey);
        assert_eq!(t1.key_down, Some(SCAN_5));
        assert!(f1.is_down(SCAN_5));
        assert!(!f1.is_down(SCAN_1));
        assert!(!f1.rmb);

        // Tick 2 (after tap_hold_ms=60, before retry_timeout_ms=750): AwaitingConfirmation, no [5] spam.
        let (f2, t2) = arb.step_with_transition(
            &base_tick(180, 2),
            Some(TransitionKind::Transference { target_in_operator: true }),
            &pose,
            false,
        );
        assert_eq!(t2.status, TransitionStatus::AwaitingConfirmation);
        assert_eq!(t2.key_down, None);
        assert!(!f2.is_down(SCAN_5));

        // Tick 3: LIVE pose confirms Operator -> Confirmed, no extra [5].
        pose.in_operator = true;
        let (f3, t3) = arb.step_with_transition(
            &base_tick(220, 3),
            Some(TransitionKind::Transference { target_in_operator: true }),
            &pose,
            false,
        );
        assert_eq!(t3.status, TransitionStatus::Confirmed);
        assert_eq!(t3.key_down, None);
        assert!(!f3.is_down(SCAN_5));
    }

    #[test]
    fn allow_operator_defaults_false_and_toggles() {
        let mut arb = TasInputArbiter::default();
        assert!(!arb.allow_operator(), "allow_operator must default to false");
        arb.set_allow_operator(true);
        assert!(arb.allow_operator());
        arb.set_allow_operator(false);
        assert!(!arb.allow_operator());
    }

    #[test]
    fn disallow_operator_blocks_scan_5_on_interact_gates_and_taps_x_when_grounded() {
        for gate in [InteractGate::CaptureTarget, InteractGate::ConsoleOrElevator] {
            // Disallowed + grounded + false-positive in_operator -> direct [X], zero [5].
            let mut arb = TasInputArbiter::new();
            let mut inp = base_tick(100, 1);
            inp.in_operator = true;
            inp.grounded = true;
            inp.interact_gate = gate;
            let frame = arb.step(&inp);
            assert!(!frame.is_down(SCAN_5), "must never emit SCAN_5 on {gate:?} when !allow_operator");
            assert!(frame.is_down(SCAN_X), "must proceed directly to SCAN_X on grounded {gate:?}");

            // Disallowed + airborne + false-positive in_operator -> zero [5], zero [X].
            let mut arb_air = TasInputArbiter::new();
            let mut inp_air = base_tick(100, 1);
            inp_air.in_operator = true;
            inp_air.grounded = false;
            inp_air.interact_gate = gate;
            let frame_air = arb_air.step(&inp_air);
            assert!(!frame_air.is_down(SCAN_5));
            assert!(!frame_air.is_down(SCAN_X));

            // Allowed + in_operator -> preserves existing [5] exit behavior.
            let mut arb_allow = TasInputArbiter::new();
            arb_allow.set_allow_operator(true);
            let frame_allow = arb_allow.step(&inp);
            assert!(frame_allow.is_down(SCAN_5), "allow_operator=true must preserve SCAN_5 on {gate:?}");
        }
    }

    #[test]
    fn disallow_operator_blocks_scan_5_on_combat_need_warframe_weapons() {
        let mut arb = TasInputArbiter::new();
        let mut inp = base_tick(100, 1);
        inp.in_operator = true;
        inp.combat.need_warframe_weapons = true;
        let frame = arb.step(&inp);
        assert!(!frame.is_down(SCAN_5), "must never emit SCAN_5 on need_warframe_weapons when !allow_operator");
        assert!(!frame.is_down(SCAN_2), "must not misroute false-positive in_operator to Cloud Walker SCAN_2");

        let mut arb_allow = TasInputArbiter::new();
        arb_allow.set_allow_operator(true);
        let frame_allow = arb_allow.step(&inp);
        assert!(frame_allow.is_down(SCAN_5), "allow_operator=true must preserve SCAN_5 on need_warframe_weapons");
    }

    #[test]
    fn disallow_operator_blocks_scan_5_on_transference_toggle_action() {
        for in_op in [false, true] {
            let mut arb = TasInputArbiter::new();
            let mut inp = base_tick(100, 1);
            inp.in_operator = in_op;
            inp.action = Some(TasAction::TransferenceToggle);
            let frame = arb.step(&inp);
            assert!(!frame.is_down(SCAN_5), "must never emit SCAN_5 on TransferenceToggle when !allow_operator");
        }

        let mut arb_allow = TasInputArbiter::new();
        arb_allow.set_allow_operator(true);
        let mut inp = base_tick(100, 1);
        inp.action = Some(TasAction::TransferenceToggle);
        let frame = arb_allow.step(&inp);
        assert!(frame.is_down(SCAN_5), "allow_operator=true must preserve SCAN_5 on TransferenceToggle");
    }

    #[test]
    fn disallow_operator_blocks_scan_5_in_apply_transition_gate() {
        let mut arb = TasInputArbiter::new();
        arb.hold_ability_scan = Some(SCAN_1);
        let mut pose = FastPose::default();
        pose.in_operator = false;

        for target_in_operator in [true, false] {
            pose.in_operator = !target_in_operator;
            let mut frame = TasInputFrame {
                keys_down: vec![SCAN_1],
                rmb: true,
                ..TasInputFrame::default()
            };
            let out = arb.apply_transition_gate(
                Some(TransitionKind::Transference { target_in_operator }),
                &pose,
                false,
                100,
                &mut frame,
            );
            assert_eq!(out.status, TransitionStatus::Idle);
            assert_eq!(out.key_down, None);
            assert!(!frame.is_down(SCAN_5), "apply_transition_gate must never emit SCAN_5 when !allow_operator");
            assert!(frame.is_down(SCAN_1), "blocked Transference must not suppress held ability");
            assert!(frame.rmb, "blocked Transference must not clear rmb");
        }
    }

    #[test]
    fn idle_slew_after_gap_does_not_inject_single_frame_backlog_spike() {
        let mut arb = TasInputArbiter::new();
        let mut yaw = 0.0f32;
        let mut now_ms = 100u64;
        let mut seq = 1u64;

        // Ramp Idle slew up to cruise speed (`~9.8 rad/s`) by keeping target 90° ahead.
        for _ in 0..16 {
            let mut inp = base_tick(now_ms, seq);
            inp.camera_matrix = matrix_from_yaw_pitch(yaw, 0.0);
            let target_yaw = yaw + 1.5;
            inp.move_dir = [target_yaw.sin(), 0.0, target_yaw.cos()];
            let frame = arb.step(&inp);
            yaw += frame.mouse_dx as f32 / arb.calibrator.px_per_rad_x;
            now_ms += 16;
            seq += 1;
        }
        assert!(
            arb.scurve.omega().0.abs() > 7.0,
            "expected idle slew to reach high velocity before gap, got {:?}",
            arb.scurve.omega()
        );

        // Simulate a 60 ms frame hitch where no mouse deltas were emitted (real camera stopped).
        now_ms += 60;
        seq += 1;
        let mut inp = base_tick(now_ms, seq);
        inp.camera_matrix = matrix_from_yaw_pitch(yaw, 0.0);
        let target_yaw = yaw + 1.5;
        inp.move_dir = [target_yaw.sin(), 0.0, target_yaw.cos()];
        let frame = arb.step(&inp);
        let step_rad = (frame.mouse_dx as f32 / arb.calibrator.px_per_rad_x).abs();
        assert!(
            step_rad <= 0.12,
            "idle slew after 60 ms gap must not dump stale-velocity backlog in 1 frame; emitted {:.3} rad ({} px)",
            step_rad,
            frame.mouse_dx
        );
    }
}

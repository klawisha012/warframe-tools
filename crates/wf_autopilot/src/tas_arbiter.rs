//! Shared 250 Hz hardware input primitives consumed by `PredictiveInputArbiter` (ADR-0028).
//!
//! Pure deterministic Rust with zero Win32 calls: defines AT Set 1 hardware scan codes,
//! `CameraBasis` math, `PxPerRadCalibrator`, frame-adaptive `KeySequencer`, `InteractGate`,
//! `ArbiterTelemetry`, and abstract [`TasInputFrame`].

use serde::{Deserialize, Serialize};

pub use crate::arbiter_scurve::{
    CursorModeStepOutput, DirectionalImpulse, PreAlignDecision, PreAlignGate, PreAlignState,
    SCurveCameraArbiter, SCurveConfig, SCurveStepOutput, TransitionGate, TransitionKind,
    TransitionStatus, TransitionStepOutput, DEFAULT_PRE_ALIGN_CONE_RAD, HARD_MAX_ACCEL_RAD_S2,
    NARROW_CORRIDOR_CLEARANCE_M, NARROW_PRE_ALIGN_CONE_RAD,
};
use crate::tas_combat::FireMode;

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
    if !f3_len.is_finite()
        || f3_len < 1e-4
        || !r_len.is_finite()
        || r_len < 1e-4
        || !f_len.is_finite()
        || f_len < 1e-4
    {
        return None;
    }
    let fwd3 = [f3_raw[0] / f3_len, f3_raw[1] / f3_len, f3_raw[2] / f3_len];
    let fwd_xz = [m[3] / f_len, m[11] / f_len];
    let right_xz = [m[0] / r_len, m[8] / r_len];
    let pitch_rad = fwd3[1].clamp(-0.999, 0.999).asin();
    Some(CameraBasis {
        fwd3,
        fwd_xz,
        right_xz,
        pitch_rad,
    })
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
        fwd_dot > THRESH,    // W
        right_dot < -THRESH, // A
        fwd_dot < -THRESH,   // S
        right_dot > THRESH,  // D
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
        *est = (*est * (1.0 - alpha) + clamped * alpha)
            .clamp(Self::MIN_PX_PER_RAD, Self::MAX_PX_PER_RAD);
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
                if (1.0..=100.0).contains(&raw) {
                    let clamped = raw.clamp(Self::MIN_FRAME_DT_MS, Self::MAX_FRAME_DT_MS);
                    self.frame_dt_ms = (self.frame_dt_ms * 0.75 + clamped * 0.25)
                        .clamp(Self::MIN_FRAME_DT_MS, Self::MAX_FRAME_DT_MS);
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
        self.phases
            .retain(|ph| !ph.is_rmb && !matches!(ph.scan, SCAN_CTRL | SCAN_SPACE));
    }

    pub fn has_pending_transference(&self, now_ms: u64) -> bool {
        self.phases
            .iter()
            .any(|ph| !ph.is_rmb && ph.scan == SCAN_5 && now_ms < ph.end_ms)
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
            now_ms < ph.end_ms
                && (ph.is_rmb || matches!(ph.scan, SCAN_CTRL | SCAN_SPACE | SCAN_SHIFT))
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
    /// - Grounded: enters Void Mode (`Ctrl`) for `40 ms` first, then presses & releases a single
    ///   `Space` charge (`110..185 ms`) while `Ctrl` is latched — `EE.log` verified 100%
    ///   `GhostThrowRMI` activation at `>= 110 ms` hold vs 0% on `< 65 ms` taps.
    /// - Airborne: direct `Space` charge (`75..175 ms`) with an `80 ms` post-release dash window
    ///   so chained slings always press `Space` in the mid-air float window instead of mid-dash.
    pub fn schedule_void_sling(
        &mut self,
        now_ms: u64,
        charge_ms: u64,
        grounded: bool,
    ) -> Option<u64> {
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
        self.phases.push(KeyPhase {
            scan,
            is_rmb: false,
            start_ms,
            end_ms,
        });
    }

    fn push_rmb(&mut self, start_ms: u64, end_ms: u64) {
        self.phases.push(KeyPhase {
            scan: 0,
            is_rmb: true,
            start_ms,
            end_ms,
        });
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

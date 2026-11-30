//! 250 Hz `LIVE`-synced TAS Camera & Input Multiplexer (`TasInputArbiter`).
//!
//! Pure deterministic Rust with zero Win32 calls: emits an abstract [`TasInputFrame`]
//! (AT Set 1 hardware scan codes, relative mouse `(dx, dy)`, `lmb`, `rmb`, and telemetry)
//! so `warframe-tas.exe` can dispatch via `SendInput` cleanly and tests run deterministically.

use serde::{Deserialize, Serialize};

use crate::state::TasAction;
use crate::tas_combat::{CombatAction, CombatDirective, FireMode, EYE_HEIGHT_M};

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
/// Maximum angular offset (`120°`) allowed for a Free-Frame combat flick.
pub const MAX_COMBAT_FLICK_RAD: f32 = 120.0 * std::f32::consts::PI / 180.0;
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
    active_combo_tag: u8,
    combo_until_ms: u64,
}

impl Default for KeySequencer {
    fn default() -> Self {
        Self {
            frame_dt_ms: 16.0,
            last_matrix_seq: None,
            last_matrix_ms: None,
            phases: Vec::new(),
            active_combo_tag: 0,
            combo_until_ms: 0,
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
        self.active_combo_tag == tag && now_ms < self.combo_until_ms
    }

    pub fn clear(&mut self) {
        self.phases.clear();
        self.active_combo_tag = 0;
        self.combo_until_ms = 0;
    }

    /// Schedules a `Ctrl -> Space` Bullet Jump with strict `phase_ms` overlap.
    pub fn schedule_bullet_jump(&mut self, now_ms: u64) {
        const TAG: u8 = 1;
        if self.is_combo_active(TAG, now_ms) {
            return;
        }
        let p = self.phase_u64();
        self.push_key(SCAN_CTRL, now_ms, now_ms + 2 * p);
        self.push_key(SCAN_SPACE, now_ms + p, now_ms + 2 * p);
        self.active_combo_tag = TAG;
        self.combo_until_ms = now_ms + 2 * p;
    }

    /// Schedules a `RMB -> Ctrl+Shift` GlideRoll with strict `phase_ms` overlap.
    pub fn schedule_glide_roll(&mut self, now_ms: u64) {
        const TAG: u8 = 2;
        if self.is_combo_active(TAG, now_ms) {
            return;
        }
        let p = self.phase_u64();
        self.push_rmb(now_ms, now_ms + 2 * p);
        self.push_key(SCAN_CTRL, now_ms + p, now_ms + 2 * p);
        self.push_key(SCAN_SHIFT, now_ms + p, now_ms + 2 * p);
        self.active_combo_tag = TAG;
        self.combo_until_ms = now_ms + 2 * p;
    }

    /// Schedules a single-key tap of duration `phase_ms` (or custom `hold_ms`).
    pub fn schedule_tap(&mut self, scan: u16, tag: u8, now_ms: u64, hold_ms: Option<u64>) {
        if self.is_combo_active(tag, now_ms) {
            return;
        }
        let dur = hold_ms.unwrap_or_else(|| self.phase_u64()).max(self.phase_u64());
        self.push_key(scan, now_ms, now_ms + dur);
        self.active_combo_tag = tag;
        self.combo_until_ms = now_ms + dur;
    }

    /// Schedules a `2200 ms` `[X]` downed-revive hold.
    pub fn schedule_revive_hold(&mut self, now_ms: u64) {
        const TAG: u8 = 20;
        if self.is_combo_active(TAG, now_ms) {
            return;
        }
        self.push_key(SCAN_X, now_ms, now_ms + REVIVE_HOLD_MS);
        self.active_combo_tag = TAG;
        self.combo_until_ms = now_ms + REVIVE_HOLD_MS;
    }

    /// Schedules an `[X]` interact tap.
    pub fn schedule_interact_tap(&mut self, now_ms: u64) {
        self.schedule_tap(SCAN_X, 21, now_ms, None);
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
    last_basis: Option<CameraBasis>,
    pending_dx: i32,
    pending_dy: i32,
    pending_base_basis: Option<CameraBasis>,
}

impl TasInputArbiter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Advances the 250 Hz multiplexer by one tick and returns the abstract [`TasInputFrame`].
    pub fn step(&mut self, inp: &ArbiterTickInput) -> TasInputFrame {
        let matrix_updated = self.sequencer.observe_live_frame(inp.matrix_seq, inp.now_ms);
        let basis = camera_basis_from_matrix(&inp.camera_matrix);

        // Online `px_per_rad` self-calibration whenever `LIVE` camera matrix advances.
        if matrix_updated {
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
                    self.pending_dx = 0;
                    self.pending_dy = 0;
                    self.pending_base_basis = None;
                }
            }
        }
        if let Some(b) = basis {
            self.last_basis = Some(b);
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
            match effective_gate {
                InteractGate::ReviveDowned => {
                    self.sequencer.schedule_revive_hold(inp.now_ms);
                }
                InteractGate::CaptureTarget | InteractGate::ConsoleOrElevator => {
                    if inp.in_operator {
                        self.sequencer.schedule_tap(SCAN_5, 12, inp.now_ms, None);
                    } else if inp.grounded {
                        self.sequencer.schedule_interact_tap(inp.now_ms);
                    }
                }
                InteractGate::ExitFlightForInteract => {
                    // Toggle Razorwing [4] off and block [X] until grounded == true.
                    self.sequencer.schedule_tap(SCAN_4, 13, inp.now_ms, None);
                }
                InteractGate::None => {}
            }
            self.sequencer.sample(inp.now_ms, &mut frame.keys_down, &mut frame.rmb);
            frame.keys_down.sort_unstable();
            frame.keys_down.dedup();
            frame.telemetry = self.build_telemetry(CameraOwner::Idle, effective_gate, false, false);
            return frame;
        }

        // 2. Determine whether this tick is an Impulse Frame (Movement owns camera).
        let impulse_dir = inp.action.and_then(|a| impulse_direction(a, inp.player_pos));
        let is_impulse_now = inp.next_impulse_in_ms <= 0.0
            || inp.action.is_some_and(|a| {
                a.needs_camera_impulse()
                    || matches!(a, TasAction::FlightThrust3D { dir, .. }
                        if basis.is_some_and(|b| {
                            let (ey, ep) = angular_error_to_dir(&b, dir);
                            ey.hypot(ep) > FLIGHT_TIGHT_TURN_RAD
                        }))
            });

        // 3. Schedule movement keyboard combos and non-weapon drop-back / reload / swap.
        if let Some(action) = inp.action {
            self.schedule_movement_keys(action, inp.now_ms);
        }
        if inp.combat.need_warframe_weapons {
            if inp.in_operator {
                self.sequencer.schedule_tap(SCAN_5, 12, inp.now_ms, None);
            } else {
                // Non-operator non-weapon mode (Wukong Cloud Walker): cancel via [2] to shoot objectives/grates.
                self.sequencer.schedule_tap(SCAN_2, 13, inp.now_ms, None);
            }
        }
        if let CombatAction::Melee { .. } = inp.combat.action {
            self.sequencer.schedule_tap(SCAN_E, 14, inp.now_ms, None);
        }
        if inp.combat.request_weapon_swap {
            self.sequencer.schedule_tap(SCAN_F, 15, inp.now_ms, None);
        } else if inp.combat.request_reload && !is_impulse_now && matches!(self.flick_state, FlickState::Idle) {
            self.sequencer.schedule_tap(SCAN_R, 16, inp.now_ms, None);
        }

        // 4. Camera ownership & LIVE-synced combat flick state machine.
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
            if let (Some(b), Some(dir)) = (basis, impulse_dir.or(nonzero_dir(inp.move_dir))) {
                let (ey, ep) = angular_error_to_dir(&b, dir);
                let (dx, dy) = self.rad_to_px(ey, ep);
                self.record_mouse_delta(&mut frame, dx, dy, b);
            }
        } else if let Some(b) = basis {
            match self.flick_state {
                FlickState::Idle => {
                    if let CombatAction::Shoot { aim_point, fire_mode, .. } = inp.combat.action {
                        let to_tgt = [aim_point[0] - eye[0], aim_point[1] - eye[1], aim_point[2] - eye[2]];
                        let (ey, ep) = angular_error_to_dir(&b, to_tgt);
                        let ang_err = ey.hypot(ep);

                        if inp.next_impulse_in_ms < min_free_window_ms || ang_err > MAX_COMBAT_FLICK_RAD {
                            flick_suppressed = true;
                            // Keep camera aligned to movement direction on idle ticks.
                            if let Some(dir) = nonzero_dir(inp.move_dir) {
                                let (my, mp) = angular_error_to_dir(&b, dir);
                                if my.hypot(mp) > FLICK_CONFIRM_ERR_RAD {
                                    let (dx, dy) = self.rad_to_px(my, mp);
                                    self.record_mouse_delta(&mut frame, dx, dy, b);
                                }
                            }
                        } else {
                            camera_owner = CameraOwner::CombatFreeFrame;
                            if ang_err < FLICK_CONFIRM_ERR_RAD {
                                // Already on target: fire for 1 game frame immediately.
                                self.flick_state = FlickState::Firing {
                                    target: aim_point,
                                    matrix_seq: inp.matrix_seq,
                                    fire_mode,
                                };
                                frame.lmb = true;
                            } else {
                                let (dx, dy) = self.rad_to_px(ey, ep);
                                self.record_mouse_delta(&mut frame, dx, dy, b);
                                self.flick_state = FlickState::AimingTarget {
                                    target: aim_point,
                                    sent_at_ms: inp.now_ms,
                                    matrix_seq: inp.matrix_seq,
                                    fire_mode,
                                    frames_waited: 0,
                                };
                            }
                        }
                    } else if let Some(dir) = nonzero_dir(inp.move_dir) {
                        let (my, mp) = angular_error_to_dir(&b, dir);
                        if my.hypot(mp) > FLICK_CONFIRM_ERR_RAD {
                            let (dx, dy) = self.rad_to_px(my, mp);
                            self.record_mouse_delta(&mut frame, dx, dy, b);
                        }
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
                    // CRITICAL: Do nothing until `LIVE` matrix_seq increments (prevents same-frame cancellation).
                    if inp.matrix_seq != matrix_seq {
                        let to_tgt = [target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]];
                        let (ey, ep) = angular_error_to_dir(&b, to_tgt);
                        let err = ey.hypot(ep);
                        if err < FLICK_CONFIRM_ERR_RAD {
                            self.flick_state = FlickState::Firing {
                                target,
                                matrix_seq: inp.matrix_seq,
                                fire_mode,
                            };
                            frame.lmb = true;
                        } else if frames_waited + 1 >= 2 {
                            // Abort shot after 2 game frames without convergence -> restore camera.
                            flick_timed_out = true;
                            let restore_dir = nonzero_dir(inp.move_dir).unwrap_or(b.fwd3);
                            let (my, mp) = angular_error_to_dir(&b, restore_dir);
                            let (dx, dy) = self.rad_to_px(my, mp);
                            self.record_mouse_delta(&mut frame, dx, dy, b);
                            self.flick_state = FlickState::Restoring {
                                move_dir: restore_dir,
                                matrix_seq: inp.matrix_seq,
                                frames_waited: 0,
                            };
                        } else {
                            // 1 corrective delta on the second frame.
                            let (dx, dy) = self.rad_to_px(ey, ep);
                            self.record_mouse_delta(&mut frame, dx, dy, b);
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
                FlickState::Firing { matrix_seq, .. } => {
                    camera_owner = CameraOwner::CombatFreeFrame;
                    if inp.matrix_seq == matrix_seq {
                        // Hold LMB for the remainder of the 1 confirmed firing game frame.
                        frame.lmb = true;
                    } else {
                        // Next game frame after firing: release LMB and emit restore delta back to move_dir.
                        frame.lmb = false;
                        let restore_dir = nonzero_dir(inp.move_dir).unwrap_or(b.fwd3);
                        let (my, mp) = angular_error_to_dir(&b, restore_dir);
                        if my.hypot(mp) < FLICK_CONFIRM_ERR_RAD {
                            self.flick_state = FlickState::Idle;
                        } else {
                            let (dx, dy) = self.rad_to_px(my, mp);
                            self.record_mouse_delta(&mut frame, dx, dy, b);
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
                        if my.hypot(mp) < FLICK_CONFIRM_ERR_RAD || frames_waited + 1 >= 2 {
                            self.flick_state = FlickState::Idle;
                        } else {
                            let (dx, dy) = self.rad_to_px(my, mp);
                            self.record_mouse_delta(&mut frame, dx, dy, b);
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

        // 5. Ground/air WASD basis rotation using actual current LIVE camera forward/right.
        if let Some(b) = basis {
            let desired_xz = action_ground_dir_xz(inp.action, inp.move_dir);
            if let Some(dir_xz) = desired_xz {
                let [w, a, s, d] = compute_ground_wasd(dir_xz, b.fwd_xz, b.right_xz);
                if w { frame.keys_down.push(SCAN_W); }
                if a { frame.keys_down.push(SCAN_A); }
                if s { frame.keys_down.push(SCAN_S); }
                if d { frame.keys_down.push(SCAN_D); }
                if matches!(inp.action, Some(TasAction::Sprint { .. } | TasAction::FlightThrust3D { boost: true, .. })) {
                    frame.keys_down.push(SCAN_SHIFT);
                }
            }
            if matches!(inp.action, Some(TasAction::AimGlide { .. })) {
                frame.rmb = true;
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
        frame.keys_down.sort_unstable();
        frame.keys_down.dedup();
        frame.telemetry = self.build_telemetry(camera_owner, effective_gate, flick_suppressed, flick_timed_out);
        frame
    }

    fn schedule_movement_keys(&mut self, action: TasAction, now_ms: u64) {
        match action {
            TasAction::BulletJump { .. } => self.sequencer.schedule_bullet_jump(now_ms),
            TasAction::GlideRoll { .. } => self.sequencer.schedule_glide_roll(now_ms),
            TasAction::GroundRoll { .. } | TasAction::AirRoll { .. } => {
                self.sequencer.schedule_tap(SCAN_SHIFT, 3, now_ms, None);
            }
            TasAction::Slide { .. } | TasAction::LandingCancel { .. } => {
                self.sequencer.schedule_tap(SCAN_CTRL, 4, now_ms, None);
            }
            TasAction::DoubleJump { .. } | TasAction::BrakeDoubleJump | TasAction::WallHop { .. } => {
                self.sequencer.schedule_tap(SCAN_SPACE, 5, now_ms, None);
            }
            TasAction::MeleeSlam { .. } => {
                self.sequencer.schedule_tap(SCAN_E, 6, now_ms, None);
            }
            TasAction::TransferenceToggle => {
                self.sequencer.schedule_tap(SCAN_5, 7, now_ms, None);
            }
            TasAction::VoidSling { charge_s, .. } => {
                let hold = (charge_s.max(0.0) * 1000.0).round() as u64;
                self.sequencer.schedule_tap(SCAN_SPACE, 8, now_ms, Some(hold));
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

    fn rad_to_px(&self, err_yaw: f32, err_pitch: f32) -> (i32, i32) {
        let dx = (err_yaw * self.calibrator.px_per_rad_x).round() as i32;
        let dy = (-err_pitch * self.calibrator.px_per_rad_y).round() as i32;
        (dx, dy)
    }

    fn record_mouse_delta(&mut self, frame: &mut TasInputFrame, dx: i32, dy: i32, base: CameraBasis) {
        frame.mouse_dx = dx;
        frame.mouse_dy = dy;
        if dx != 0 || dy != 0 {
            if self.pending_base_basis.is_none() {
                self.pending_base_basis = Some(base);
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
        Some(TasAction::GlideRoll { yaw } | TasAction::AirRoll { yaw } | TasAction::WallHop { exit_yaw: yaw, .. }) => {
            Some([yaw.sin(), yaw.cos()])
        }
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

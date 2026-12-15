//! 250 Hz `PredictiveInputArbiter` & single-owner `FlatInputOwner` (`#161`).
//!
//! Reuses [`SCurveCameraArbiter`], [`compute_ground_wasd`], [`KeySequencer`], and
//! [`PxPerRadCalibrator`] directly with zero Win32 calls.

use serde::{Deserialize, Serialize};

use crate::aim_human::{AimHumanConfig, AimHumanParams, HumanAimState};
use crate::arbiter_scurve::{
    CursorModeStepOutput, SCurveCameraArbiter, SCurveConfig, SCurveStepOutput,
    DEFAULT_PRE_ALIGN_CONE_RAD, HARD_MAX_ACCEL_RAD_S2,
};
use crate::nav_v2::executor::{SkillDirective, SkillState};
use crate::state::TasAction;
use crate::tas_arbiter::{
    angular_error_to_dir, camera_basis_from_matrix, compute_ground_wasd, matrix_from_yaw_pitch,
    ArbiterTelemetry, CameraBasis, CameraOwner, FlickState, InteractGate, KeySequencer,
    PxPerRadCalibrator, TasInputFrame, SCAN_1, SCAN_2, SCAN_3, SCAN_4, SCAN_A, SCAN_CTRL, SCAN_D,
    SCAN_E, SCAN_S, SCAN_SHIFT, SCAN_SPACE, SCAN_W,
};

/// Nominal smooth S-curve angular acceleration (`rad/s^2`) for corridor & predictive pre-turn.
pub const NOMINAL_CAM_ACCEL_RAD_S2: f32 = 34.0;
/// Hard physical S-curve angular acceleration ceiling (`rad/s^2`).
pub const HARD_CAM_ACCEL_RAD_S2: f32 = HARD_MAX_ACCEL_RAD_S2;

const NOMINAL_CAM_VEL_RAD_S: f32 = 7.5;
const URGENT_CAM_VEL_RAD_S: f32 = 7.8;
const URGENT_CAM_ACCEL_RAD_S2: f32 = 44.0;
const PRE_TURN_DEADZONE_RAD: f32 = 0.012;
const IDLE_DEADZONE_RAD: f32 = 0.035;
const CALIB_SETTLE_MS: u64 = 48;
const LIVE_MIN_PX_PER_RAD: f32 = 280.0;
const LIVE_MAX_PX_PER_RAD: f32 = 600.0;

/// Strict single input owner in priority order (`UiModal` highest -> `Locomotion` lowest).
/// Any owner transition or Focus Guard loss atomically releases ALL held keys and mouse buttons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum FlatInputOwner {
    UiModal,
    Minigame,
    Interact,
    CombatAim,
    #[default]
    Locomotion,
}

#[derive(Clone, Copy, Debug)]
pub struct PredictiveArbiterInput<'a> {
    pub now_ms: u64,
    pub matrix_seq: u64,
    pub camera_matrix: [f32; 16],
    /// Focus Guard: `false` when the game window is unfocused or paused.
    pub focused: bool,
    /// Single active flat input owner for this tick.
    pub owner: FlatInputOwner,
    /// Active 60 Hz skill directive (consumed when `owner == FlatInputOwner::Locomotion`).
    pub directive: Option<SkillDirective>,
    /// Optional 3D combat aim vector (consumed when `owner == FlatInputOwner::CombatAim`).
    pub combat_aim_dir: Option<[f32; 3]>,
    pub combat_fire: bool,
    /// Optional custom interact scan code (defaults to `[X]` when `owner == FlatInputOwner::Interact`).
    pub interact_scan: Option<u16>,
    pub grounded: bool,
    /// Explicit keys for `UiModal` / `Minigame` / `CombatAim` owner passthrough.
    pub owner_keys: &'a [u16],
}

impl Default for PredictiveArbiterInput<'static> {
    fn default() -> Self {
        Self {
            now_ms: 0,
            matrix_seq: 0,
            camera_matrix: matrix_from_yaw_pitch(0.0, 0.0),
            focused: true,
            owner: FlatInputOwner::Locomotion,
            directive: None,
            combat_aim_dir: None,
            combat_fire: false,
            interact_scan: None,
            grounded: true,
            owner_keys: &[],
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PredictiveArbiterOutput {
    pub frame: TasInputFrame,
    pub active_owner: FlatInputOwner,
    /// True on the exact tick when an owner handoff or Focus Guard drop atomically flushed all keys.
    pub atomic_release: bool,
    pub camera_step: SCurveStepOutput,
    pub camera_err_rad: f32,
    pub impulse_fired: bool,
    pub pre_align_waiting: bool,
}

/// Simplified 250 Hz S-curve Camera & Input Arbiter with predictive corner pre-turn on WASD
/// and atomic key release on [`FlatInputOwner`] transition or Focus Guard.
#[derive(Clone, Debug)]
pub struct PredictiveInputArbiter {
    scurve: SCurveCameraArbiter,
    sequencer: KeySequencer,
    calibrator: PxPerRadCalibrator,
    active_owner: Option<FlatInputOwner>,
    was_focused: bool,
    had_held_input: bool,
    allow_operator: bool,
    combat_aim_smoothness: f32,
    /// Clamped, unit-converted copy of the `aim_*` tune keys (rad, s); keeps `enabled` + seed.
    aim_human: AimHumanParams,
    /// Phase machine + RNG + noise of the opt-in human-like camera.
    human: HumanAimState,
    /// Delta the human path emitted last tick (rad); its feed-forward credits what was sent.
    human_applied: (f32, f32),
    min_mouse_interval_ms: u64,
    last_slew_ms: Option<u64>,
    last_mouse_seq: Option<u64>,
    last_mouse_ms: Option<u64>,
    prev_shift_down: bool,
    pending_dx: i32,
    pending_dy: i32,
    pending_sent_ms: u64,
    pending_base_basis: Option<CameraBasis>,
}

impl Default for PredictiveInputArbiter {
    fn default() -> Self {
        Self::new()
    }
}

impl PredictiveInputArbiter {
    pub fn new() -> Self {
        let cfg = SCurveConfig {
            max_vel_rad_s: NOMINAL_CAM_VEL_RAD_S,
            max_accel_rad_s2: NOMINAL_CAM_ACCEL_RAD_S2,
            ..SCurveConfig::default()
        };
        Self {
            scurve: SCurveCameraArbiter::new(cfg),
            sequencer: KeySequencer::default(),
            calibrator: PxPerRadCalibrator::default(),
            active_owner: None,
            was_focused: true,
            had_held_input: false,
            allow_operator: false,
            combat_aim_smoothness: 0.25,
            aim_human: AimHumanParams::from_config(AimHumanConfig::default_const()),
            human: HumanAimState::new(),
            human_applied: (0.0, 0.0),
            min_mouse_interval_ms: 0,
            last_slew_ms: None,
            last_mouse_seq: None,
            last_mouse_ms: None,
            prev_shift_down: false,
            pending_dx: 0,
            pending_dy: 0,
            pending_sent_ms: 0,
            pending_base_basis: None,
        }
    }

    /// Sets the minimum wall-clock interval (ms) between non-zero mouse deltas (e.g. `14 ms` live
    /// so 144–240 FPS frames never stack deltas inside Warframe's ~25 ms mouse transport lag).
    pub fn set_min_mouse_interval_ms(&mut self, ms: u64) {
        self.min_mouse_interval_ms = ms;
    }

    /// Sets combat aiming smoothness in `[0.0, 1.0]`: `0.0` = instant 1-frame snap,
    /// `0.25` = fast, `0.5` = medium, `1.0` = very smooth tracking.
    pub fn set_combat_aim_smoothness(&mut self, smoothness: f32) {
        self.combat_aim_smoothness = if smoothness.is_finite() {
            smoothness.clamp(0.0, 1.0)
        } else {
            0.25
        };
    }

    /// Delivers the human-like aiming mode (`CombatAim` only). Disabled by default; toggling it
    /// resets the phase machine, a changed seed reseeds the draws.
    pub fn set_aim_human(&mut self, cfg: AimHumanConfig) {
        let cfg = cfg.clamped();
        if cfg.enabled != self.aim_human.enabled {
            self.human.reset();
        }
        if cfg.seed != self.aim_human.seed {
            self.human.reseed(cfg.seed);
        }
        self.aim_human = AimHumanParams::from_config(cfg);
    }

    pub fn reset(&mut self) {
        self.flush_all();
        self.active_owner = None;
        self.was_focused = true;
    }

    pub fn active_owner(&self) -> Option<FlatInputOwner> {
        self.active_owner
    }

    pub fn scurve(&self) -> &SCurveCameraArbiter {
        &self.scurve
    }

    pub fn sequencer(&self) -> &KeySequencer {
        &self.sequencer
    }

    pub fn px_per_rad(&self) -> (f32, f32) {
        (self.calibrator.px_per_rad_x, self.calibrator.px_per_rad_y)
    }

    pub fn set_px_per_rad(&mut self, px_x: f32, px_y: f32) {
        if px_x.is_finite() && px_x > 1.0 {
            self.calibrator.px_per_rad_x = px_x;
        }
        if px_y.is_finite() && px_y > 1.0 {
            self.calibrator.px_per_rad_y = px_y;
        }
        self.scurve
            .set_px_per_rad(self.calibrator.px_per_rad_x, self.calibrator.px_per_rad_y);
    }

    pub fn allow_operator(&self) -> bool {
        self.allow_operator
    }

    pub fn set_allow_operator(&mut self, allow: bool) {
        self.allow_operator = allow;
    }

    /// Advances the 250 Hz arbiter by one tick, enforcing strict single [`FlatInputOwner`]
    /// ownership and atomic key release on owner switch or Focus Guard drop.
    pub fn step(&mut self, inp: &PredictiveArbiterInput<'_>) -> PredictiveArbiterOutput {
        // 1. Focus Guard: immediately flush all keys, buttons, and S-curve velocity.
        if !inp.focused {
            let triggered = self.was_focused || self.had_held_input;
            self.flush_all();
            self.was_focused = false;
            return PredictiveArbiterOutput {
                frame: self.empty_frame(CameraOwner::Idle, InteractGate::None),
                active_owner: self.active_owner.unwrap_or(inp.owner),
                atomic_release: triggered,
                camera_step: SCurveStepOutput::default(),
                camera_err_rad: 0.0,
                impulse_fired: false,
                pre_align_waiting: false,
            };
        }
        self.was_focused = true;

        // 2. Strict single-owner transition: emit one clean all-released frame before new owner acts.
        if self.active_owner.is_some_and(|prev| prev != inp.owner) {
            self.flush_all();
            self.active_owner = Some(inp.owner);
            return PredictiveArbiterOutput {
                frame: self.empty_frame(CameraOwner::Idle, InteractGate::None),
                active_owner: inp.owner,
                atomic_release: true,
                camera_step: SCurveStepOutput::default(),
                camera_err_rad: 0.0,
                impulse_fired: false,
                pre_align_waiting: false,
            };
        }
        self.active_owner = Some(inp.owner);

        // 3. Observe live camera frame and update settled px_per_rad self-calibration.
        if inp.owner != FlatInputOwner::UiModal {
            self.scurve.leave_ui_cursor_if_active();
        }
        let matrix_updated = self.sequencer.observe_live_frame(inp.matrix_seq, inp.now_ms);
        let basis = camera_basis_from_matrix(&inp.camera_matrix);
        self.update_calibration(matrix_updated, basis, inp.now_ms);

        let interval_ok = self.min_mouse_interval_ms == 0
            || self
                .last_mouse_ms
                .is_none_or(|t| inp.now_ms.saturating_sub(t) >= self.min_mouse_interval_ms);
        let can_send_mouse = self.last_mouse_seq != Some(inp.matrix_seq) && interval_ok;

        let mut frame = TasInputFrame::default();
        let mut camera_step = SCurveStepOutput::default();
        let mut camera_err_rad = 0.0f32;
        let mut impulse_fired = false;
        let mut pre_align_waiting = false;
        let mut camera_owner = CameraOwner::Idle;
        let mut interact_gate = InteractGate::None;

        match inp.owner {
            FlatInputOwner::UiModal | FlatInputOwner::Minigame => {
                frame.keys_down.extend_from_slice(inp.owner_keys);
            }
            FlatInputOwner::Interact => {
                interact_gate = InteractGate::ConsoleOrElevator;
                if let Some(scan) = inp.interact_scan {
                    self.sequencer.schedule_tap(scan, 21, inp.now_ms, Some(75));
                } else {
                    self.sequencer.schedule_interact_tap(inp.now_ms);
                }
                self.sequencer
                    .sample(inp.now_ms, &mut frame.keys_down, &mut frame.rmb);
            }
            FlatInputOwner::CombatAim => {
                camera_owner = CameraOwner::CombatFreeFrame;
                frame.keys_down.extend_from_slice(inp.owner_keys);
                if let (Some(b), Some(aim)) = (basis, inp.combat_aim_dir.and_then(nonzero_dir3)) {
                    let (ey, ep) = angular_error_to_dir(&b, aim);
                    camera_err_rad = ey.hypot(ep);
                    if can_send_mouse {
                        if self.aim_human.enabled {
                            camera_step = self.human_camera(
                                &mut frame,
                                b,
                                ey,
                                ep,
                                inp.now_ms,
                                inp.matrix_seq,
                            );
                        } else if self.combat_aim_smoothness <= 0.01 {
                            camera_step = self.snap_camera(
                                &mut frame,
                                b,
                                ey,
                                ep,
                                inp.now_ms,
                                inp.matrix_seq,
                                0.003,
                            );
                        } else {
                            let t = self.combat_aim_smoothness.clamp(0.0, 1.0);
                            let vel = 22.0 * (1.2_f32 / 22.0).powf(t);
                            let accel = 75.0 * (6.0_f32 / 75.0).powf(t);
                            camera_step = self.slew_camera(
                                &mut frame,
                                b,
                                ey,
                                ep,
                                inp.now_ms,
                                inp.matrix_seq,
                                vel,
                                accel.min(HARD_CAM_ACCEL_RAD_S2),
                                0.003,
                            );
                        }
                    }
                    if inp.combat_fire && camera_err_rad <= 0.14 {
                        frame.lmb = true;
                    }
                }
            }
            FlatInputOwner::Locomotion => {
                if let Some(dir) = inp.directive {
                    let target_dir = nonzero_dir3(dir.look_dir)
                        .or_else(|| nonzero_dir3([dir.move_dir_xz[0], 0.0, dir.move_dir_xz[1]]));
                    let is_dir_impulse = matches!(
                        dir.action,
                        TasAction::BulletJump { .. }
                            | TasAction::VoidSling { .. }
                            | TasAction::WormholeCast { .. }
                    );

                    if let (Some(b), Some(look)) = (basis, target_dir) {
                        let (ey, ep) = angular_error_to_dir(&b, look);
                        camera_err_rad = ey.hypot(ep);

                        if is_dir_impulse {
                            camera_owner = CameraOwner::MovementImpulse;
                            let aligned = is_impulse_aligned(dir.action, ey, ep, camera_err_rad);
                            if aligned {
                                impulse_fired = true;
                                pre_align_waiting = false;
                            } else {
                                impulse_fired = false;
                                pre_align_waiting = true;
                            }
                        }

                        if can_send_mouse {
                            let (max_vel, max_accel, deadzone) = if pre_align_waiting {
                                (
                                    URGENT_CAM_VEL_RAD_S,
                                    URGENT_CAM_ACCEL_RAD_S2.min(HARD_CAM_ACCEL_RAD_S2),
                                    PRE_TURN_DEADZONE_RAD,
                                )
                            } else if dir.pre_turn_camera {
                                (
                                    NOMINAL_CAM_VEL_RAD_S,
                                    NOMINAL_CAM_ACCEL_RAD_S2,
                                    PRE_TURN_DEADZONE_RAD,
                                )
                            } else {
                                (
                                    NOMINAL_CAM_VEL_RAD_S,
                                    NOMINAL_CAM_ACCEL_RAD_S2,
                                    IDLE_DEADZONE_RAD,
                                )
                            };
                            camera_step = self.slew_camera(
                                &mut frame,
                                b,
                                ey,
                                ep,
                                inp.now_ms,
                                inp.matrix_seq,
                                max_vel,
                                max_accel,
                                deadzone,
                            );
                        }

                        // Camera-relative WASD tracks `move_dir_xz` cleanly even while the camera
                        // smoothly pre-turns toward `post_corner_dir_xz`. Hold the launch pad during
                        // steep vertical climb pre-align so we don't sprint past the wall lip.
                        let suppress_prealign_wasd = pre_align_waiting
                            && (matches!(dir.action, TasAction::VoidSling { pitch, .. } if pitch > 0.40)
                                || matches!(dir.action, TasAction::BulletJump { pitch, .. } if pitch > 0.35));
                        if !suppress_prealign_wasd {
                            let [w, a, s, d] =
                                compute_ground_wasd(dir.move_dir_xz, b.fwd_xz, b.right_xz);
                            if w {
                                frame.keys_down.push(SCAN_W);
                            }
                            if a {
                                frame.keys_down.push(SCAN_A);
                            }
                            if s {
                                frame.keys_down.push(SCAN_S);
                            }
                            if d {
                                frame.keys_down.push(SCAN_D);
                            }
                            let roll_combo_active = self.sequencer.is_combo_active(2, inp.now_ms)
                                || self.sequencer.is_combo_active(3, inp.now_ms);
                            // Omit Shift during PrecisionArrival to prevent accidental short-tap
                            // dodge rolls when braking/settling beside [X] targets or extraction.
                            let want_sprint = (w || a || s || d)
                                && dir.state != SkillState::PrecisionArrival
                                && !matches!(
                                    dir.action,
                                    TasAction::GroundRoll { .. }
                                        | TasAction::AirRoll { .. }
                                        | TasAction::GlideRoll { .. }
                                        | TasAction::FlightThrust3D { boost: false, .. }
                                );
                            if !roll_combo_active && want_sprint {
                                frame.keys_down.push(SCAN_SHIFT);
                            }
                        }
                    }

                    if !pre_align_waiting {
                        self.apply_locomotion_action(
                            dir.action,
                            dir.reason,
                            inp.now_ms,
                            inp.grounded,
                            &mut frame,
                        );
                    }
                    self.sequencer
                        .sample(inp.now_ms, &mut frame.keys_down, &mut frame.rmb);
                    if dir.state == SkillState::PrecisionArrival {
                        frame.keys_down.retain(|&k| k != SCAN_SHIFT);
                    }
                }
            }
        }

        frame.keys_down.sort_unstable();
        frame.keys_down.dedup();
        self.prev_shift_down = frame.is_down(SCAN_SHIFT);
        self.had_held_input = !frame.keys_down.is_empty()
            || frame.lmb
            || frame.rmb
            || frame.mouse_dx != 0
            || frame.mouse_dy != 0;
        frame.telemetry = self.build_telemetry(camera_owner, interact_gate);

        PredictiveArbiterOutput {
            frame,
            active_owner: inp.owner,
            atomic_release: false,
            camera_step,
            camera_err_rad,
            impulse_fired,
            pre_align_waiting,
        }
    }

    /// Steps a 2D `CursorMode::AbsoluteUiCursor` modal (`EndlessVote`, `HubBountyBoard`,
    /// `ConsoleHack`) under `FlatInputOwner::UiModal` with atomic release on handoff or Focus Guard.
    pub fn step_ui_cursor(
        &mut self,
        cursor_mode: wf_proto::CursorMode,
        now_ms: u64,
        focused: bool,
        owner_keys: &[u16],
    ) -> (PredictiveArbiterOutput, CursorModeStepOutput) {
        let empty_ui = CursorModeStepOutput {
            mode: cursor_mode,
            camera: SCurveStepOutput::default(),
            ui_norm_pos: None,
            ui_click_left: false,
            ui_click_right: false,
        };
        if !focused {
            let triggered = self.was_focused || self.had_held_input;
            self.flush_all();
            self.was_focused = false;
            return (
                PredictiveArbiterOutput {
                    frame: self.empty_frame(CameraOwner::Idle, InteractGate::None),
                    active_owner: self.active_owner.unwrap_or(FlatInputOwner::UiModal),
                    atomic_release: triggered,
                    camera_step: SCurveStepOutput::default(),
                    camera_err_rad: 0.0,
                    impulse_fired: false,
                    pre_align_waiting: false,
                },
                empty_ui,
            );
        }
        self.was_focused = true;
        if self.active_owner.is_some_and(|prev| prev != FlatInputOwner::UiModal) {
            self.flush_all();
            self.active_owner = Some(FlatInputOwner::UiModal);
            return (
                PredictiveArbiterOutput {
                    frame: self.empty_frame(CameraOwner::Idle, InteractGate::None),
                    active_owner: FlatInputOwner::UiModal,
                    atomic_release: true,
                    camera_step: SCurveStepOutput::default(),
                    camera_err_rad: 0.0,
                    impulse_fired: false,
                    pre_align_waiting: false,
                },
                empty_ui,
            );
        }
        self.active_owner = Some(FlatInputOwner::UiModal);

        let dt = self
            .last_slew_ms
            .map_or(0.004, |prev| (now_ms.saturating_sub(prev) as f32 / 1000.0).clamp(0.001, 0.05));
        self.last_slew_ms = Some(now_ms);
        let ui = self.scurve.step_cursor_mode(cursor_mode, 0.0, 0.0, dt);
        let mut frame = TasInputFrame {
            lmb: ui.ui_click_left,
            rmb: ui.ui_click_right,
            ..TasInputFrame::default()
        };
        frame.keys_down.extend_from_slice(owner_keys);
        frame.keys_down.sort_unstable();
        frame.keys_down.dedup();
        self.prev_shift_down = frame.is_down(SCAN_SHIFT);
        self.had_held_input = !frame.keys_down.is_empty() || frame.lmb || frame.rmb;
        frame.telemetry = self.build_telemetry(CameraOwner::Idle, InteractGate::None);
        (
            PredictiveArbiterOutput {
                frame,
                active_owner: FlatInputOwner::UiModal,
                atomic_release: false,
                camera_step: SCurveStepOutput::default(),
                camera_err_rad: 0.0,
                impulse_fired: false,
                pre_align_waiting: false,
            },
            ui,
        )
    }

    /// Steps all [`InteractGate`] variants (`CaptureTarget`, `ConsoleOrElevator`, `ReviveDowned`
    /// 2200 ms hold, `HoldPosition`, `ExitFlightForInteract`) under `FlatInputOwner::Interact`
    /// with atomic key release on owner transition or Focus Guard loss.
    pub fn step_interact_gate(
        &mut self,
        inp: &PredictiveArbiterInput<'_>,
        gate: InteractGate,
        in_operator: bool,
    ) -> PredictiveArbiterOutput {
        if !inp.focused {
            let triggered = self.was_focused || self.had_held_input;
            self.flush_all();
            self.was_focused = false;
            return PredictiveArbiterOutput {
                frame: self.empty_frame(CameraOwner::Idle, InteractGate::None),
                active_owner: self.active_owner.unwrap_or(FlatInputOwner::Interact),
                atomic_release: triggered,
                camera_step: SCurveStepOutput::default(),
                camera_err_rad: 0.0,
                impulse_fired: false,
                pre_align_waiting: false,
            };
        }
        self.was_focused = true;
        if self.active_owner.is_some_and(|prev| prev != FlatInputOwner::Interact) {
            self.flush_all();
            self.active_owner = Some(FlatInputOwner::Interact);
            return PredictiveArbiterOutput {
                frame: self.empty_frame(CameraOwner::Idle, gate),
                active_owner: FlatInputOwner::Interact,
                atomic_release: true,
                camera_step: SCurveStepOutput::default(),
                camera_err_rad: 0.0,
                impulse_fired: false,
                pre_align_waiting: false,
            };
        }
        self.active_owner = Some(FlatInputOwner::Interact);
        self.scurve.leave_ui_cursor_if_active();
        let _ = self.sequencer.observe_live_frame(inp.matrix_seq, inp.now_ms);

        let mut frame = TasInputFrame::default();
        match gate {
            InteractGate::ReviveDowned => {
                self.sequencer.schedule_revive_hold(inp.now_ms);
            }
            InteractGate::CaptureTarget | InteractGate::ConsoleOrElevator => {
                if in_operator && self.allow_operator {
                    self.sequencer.schedule_transference_urgent(inp.now_ms);
                } else if inp.grounded {
                    if let Some(scan) = inp.interact_scan {
                        self.sequencer.schedule_tap(scan, 21, inp.now_ms, Some(75));
                    } else {
                        self.sequencer.schedule_interact_tap(inp.now_ms);
                    }
                }
            }
            InteractGate::ExitFlightForInteract => {
                self.sequencer.schedule_tap(SCAN_4, 13, inp.now_ms, None);
            }
            InteractGate::None | InteractGate::HoldPosition => {}
        }
        self.sequencer
            .sample(inp.now_ms, &mut frame.keys_down, &mut frame.rmb);
        frame.keys_down.sort_unstable();
        frame.keys_down.dedup();
        self.prev_shift_down = frame.is_down(SCAN_SHIFT);
        self.had_held_input = !frame.keys_down.is_empty() || frame.lmb || frame.rmb;
        frame.telemetry = self.build_telemetry(CameraOwner::Idle, gate);
        PredictiveArbiterOutput {
            frame,
            active_owner: FlatInputOwner::Interact,
            atomic_release: false,
            camera_step: SCurveStepOutput::default(),
            camera_err_rad: 0.0,
            impulse_fired: false,
            pre_align_waiting: false,
        }
    }

    fn apply_locomotion_action(
        &mut self,
        action: TasAction,
        reason: &str,
        now_ms: u64,
        grounded: bool,
        frame: &mut TasInputFrame,
    ) {
        match action {
            TasAction::BulletJump { .. } => self.sequencer.schedule_bullet_jump(now_ms),
            TasAction::GlideRoll { .. } => self.sequencer.schedule_glide_roll(now_ms),
            TasAction::GroundRoll { .. } | TasAction::AirRoll { .. } => {
                self.sequencer.schedule_roll_tap(now_ms, self.prev_shift_down);
            }
            TasAction::Slide { .. } => {
                if reason == "low_vent_slide" {
                    // Hold Ctrl continuously inside low vents until live ceiling clears >= 2.0 m.
                    frame.keys_down.push(SCAN_CTRL);
                } else {
                    self.sequencer.schedule_slide_burst(now_ms);
                }
            }
            TasAction::LandingCancel { .. } => {
                frame.keys_down.push(SCAN_CTRL);
                self.sequencer.schedule_landing_cancel(now_ms);
            }
            TasAction::DoubleJump { .. }
            | TasAction::BrakeDoubleJump
            | TasAction::WallHop { .. } => {
                self.sequencer.schedule_tap(SCAN_SPACE, 5, now_ms, None);
            }
            TasAction::AimGlide { .. } => {
                frame.rmb = true;
            }
            TasAction::MeleeSlam { .. } => {
                self.sequencer.schedule_tap(SCAN_E, 6, now_ms, None);
            }
            TasAction::TransferenceToggle => {
                if self.allow_operator {
                    self.sequencer.schedule_transference(now_ms);
                }
            }
            TasAction::VoidSling { charge_s, .. } => {
                let hold_ms = (charge_s.max(0.0) * 1000.0).round() as u64;
                let _ = self.sequencer.schedule_void_sling(now_ms, hold_ms, grounded);
            }
            TasAction::FlightThrust3D { dir, .. } => {
                if dir[1] > 0.20 {
                    frame.keys_down.push(SCAN_SPACE);
                } else if dir[1] < -0.20 {
                    frame.keys_down.push(SCAN_CTRL);
                }
            }
            TasAction::AbilityCast(slot) => {
                let scan = match slot {
                    1 => Some(SCAN_1),
                    2 => Some(SCAN_2),
                    3 => Some(SCAN_3),
                    4 => Some(SCAN_4),
                    _ => None,
                };
                if let Some(s) = scan {
                    self.sequencer.schedule_tap(s, 9, now_ms, None);
                }
            }
            TasAction::WormholeCast { .. } => {
                self.sequencer.schedule_tap(SCAN_3, 10, now_ms, None);
            }
            TasAction::Sprint { .. } => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn slew_camera(
        &mut self,
        frame: &mut TasInputFrame,
        basis: CameraBasis,
        err_yaw: f32,
        err_pitch: f32,
        now_ms: u64,
        matrix_seq: u64,
        max_vel: f32,
        max_accel: f32,
        deadzone: f32,
    ) -> SCurveStepOutput {
        let elapsed_ms = self.last_slew_ms.map(|prev| now_ms.saturating_sub(prev));
        if elapsed_ms.is_some_and(|ms| ms >= 60) {
            self.scurve.reset_3d_state();
        }
        let dt = elapsed_ms.map_or(0.004, |ms| (ms as f32 / 1000.0).clamp(0.002, 0.018));
        self.last_slew_ms = Some(now_ms);

        self.scurve
            .set_px_per_rad(self.calibrator.px_per_rad_x, self.calibrator.px_per_rad_y);
        self.scurve.set_limits(
            max_vel,
            max_accel.clamp(1.0, HARD_CAM_ACCEL_RAD_S2),
            deadzone,
        );
        let out = self.scurve.step_error(err_yaw, err_pitch, dt);
        frame.mouse_dx = out.mouse_dx;
        frame.mouse_dy = out.mouse_dy;
        self.record_mouse_output(basis, now_ms, matrix_seq, out.mouse_dx, out.mouse_dy);
        out
    }

    /// Human-like camera: reaction delay → ballistic pulse → corrective sub-movements → noisy
    /// Track servo (`aim_human.rs`). Mirrors `slew_camera`'s bookkeeping, but never resets the
    /// S-curve remainder per tick (it must carry the sub-pixel tremor).
    #[allow(clippy::too_many_arguments)]
    fn human_camera(
        &mut self,
        frame: &mut TasInputFrame,
        basis: CameraBasis,
        err_yaw: f32,
        err_pitch: f32,
        now_ms: u64,
        matrix_seq: u64,
    ) -> SCurveStepOutput {
        let elapsed_ms = self.last_slew_ms.map(|prev| now_ms.saturating_sub(prev));
        if elapsed_ms.is_some_and(|ms| ms >= 60) {
            self.scurve.reset_3d_state();
            self.human.reset();
        }
        let dt = elapsed_ms.map_or(0.004, |ms| (ms as f32 / 1000.0).clamp(0.002, 0.018));
        self.last_slew_ms = Some(now_ms);
        self.scurve
            .set_px_per_rad(self.calibrator.px_per_rad_x, self.calibrator.px_per_rad_y);
        let (dyaw, dpitch, omega, alpha) = self.human.step(
            err_yaw,
            err_pitch,
            now_ms,
            dt,
            &self.aim_human,
            URGENT_CAM_VEL_RAD_S,
            URGENT_CAM_ACCEL_RAD_S2,
            self.calibrator.px_per_rad_x,
            self.calibrator.px_per_rad_y,
            self.human_applied,
        );
        let (dx, dy) = self.scurve.quantize_subpixel(dyaw, dpitch);
        self.human_applied = (
            dx as f32 / self.calibrator.px_per_rad_x,
            -(dy as f32) / self.calibrator.px_per_rad_y,
        );
        frame.mouse_dx = dx;
        frame.mouse_dy = dy;
        self.record_mouse_output(basis, now_ms, matrix_seq, dx, dy);
        SCurveStepOutput {
            dyaw_rad: dyaw,
            dpitch_rad: dpitch,
            omega_yaw: omega.0,
            omega_pitch: omega.1,
            alpha_yaw: alpha.0,
            alpha_pitch: alpha.1,
            omega_mag: omega.0.hypot(omega.1),
            alpha_mag: alpha.0.hypot(alpha.1),
            mouse_dx: dx,
            mouse_dy: dy,
        }
    }

    /// Shared bookkeeping of every non-zero mouse emission (rate gate + px/rad self-calibration).
    fn record_mouse_output(
        &mut self,
        basis: CameraBasis,
        now_ms: u64,
        matrix_seq: u64,
        dx: i32,
        dy: i32,
    ) {
        if dx != 0 || dy != 0 {
            self.last_mouse_seq = Some(matrix_seq);
            self.last_mouse_ms = Some(now_ms);
            if self.pending_base_basis.is_none() {
                self.pending_base_basis = Some(basis);
                self.pending_sent_ms = now_ms;
            }
            self.pending_dx = self.pending_dx.saturating_add(dx);
            self.pending_dy = self.pending_dy.saturating_add(dy);
        }
    }

    /// Direct 1-tick snap for `combat_aim_smoothness == 0.0` (instant aiming).
    #[allow(clippy::too_many_arguments)]
    fn snap_camera(
        &mut self,
        frame: &mut TasInputFrame,
        basis: CameraBasis,
        err_yaw: f32,
        err_pitch: f32,
        now_ms: u64,
        matrix_seq: u64,
        deadzone: f32,
    ) -> SCurveStepOutput {
        self.last_slew_ms = Some(now_ms);
        self.scurve.reset_3d_state();
        if err_yaw.hypot(err_pitch) <= deadzone {
            return SCurveStepOutput::default();
        }
        let dx = (err_yaw * self.calibrator.px_per_rad_x)
            .round()
            .clamp(-1800.0, 1800.0) as i32;
        let dy = (-err_pitch * self.calibrator.px_per_rad_y)
            .round()
            .clamp(-1800.0, 1800.0) as i32;
        frame.mouse_dx = dx;
        frame.mouse_dy = dy;
        self.record_mouse_output(basis, now_ms, matrix_seq, dx, dy);
        SCurveStepOutput {
            dyaw_rad: err_yaw,
            dpitch_rad: err_pitch,
            mouse_dx: dx,
            mouse_dy: dy,
            ..SCurveStepOutput::default()
        }
    }

    fn update_calibration(&mut self, matrix_updated: bool, basis: Option<CameraBasis>, now_ms: u64) {
        if matrix_updated && now_ms.saturating_sub(self.pending_sent_ms) >= CALIB_SETTLE_MS {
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
                    self.calibrator.px_per_rad_x = self
                        .calibrator
                        .px_per_rad_x
                        .clamp(LIVE_MIN_PX_PER_RAD, LIVE_MAX_PX_PER_RAD);
                    self.calibrator.px_per_rad_y = self
                        .calibrator
                        .px_per_rad_y
                        .clamp(LIVE_MIN_PX_PER_RAD, LIVE_MAX_PX_PER_RAD);
                    self.pending_dx = 0;
                    self.pending_dy = 0;
                    self.pending_base_basis = None;
                }
            }
        }
    }

    fn flush_all(&mut self) {
        self.sequencer.clear();
        self.scurve.reset_3d_state();
        self.last_slew_ms = None;
        self.last_mouse_seq = None;
        self.last_mouse_ms = None;
        self.prev_shift_down = false;
        self.pending_dx = 0;
        self.pending_dy = 0;
        self.pending_base_basis = None;
        self.had_held_input = false;
    }

    fn empty_frame(&self, camera_owner: CameraOwner, interact_gate: InteractGate) -> TasInputFrame {
        TasInputFrame {
            telemetry: self.build_telemetry(camera_owner, interact_gate),
            ..TasInputFrame::default()
        }
    }

    fn build_telemetry(
        &self,
        camera_owner: CameraOwner,
        interact_gate: InteractGate,
    ) -> ArbiterTelemetry {
        ArbiterTelemetry {
            camera_owner,
            flick_state: FlickState::Idle,
            frame_dt_ms: self.sequencer.frame_dt_ms,
            phase_ms: self.sequencer.phase_ms(),
            px_per_rad_x: self.calibrator.px_per_rad_x,
            px_per_rad_y: self.calibrator.px_per_rad_y,
            interact_gate,
            flick_suppressed_by_impulse: false,
            flick_timed_out: false,
        }
    }
}

fn is_impulse_aligned(action: TasAction, err_yaw: f32, err_pitch: f32, total_err: f32) -> bool {
    match action {
        TasAction::BulletJump { pitch, .. } if pitch <= 0.15 => {
            err_yaw.abs() <= 0.22 && (-0.14..=0.28).contains(&err_pitch)
        }
        TasAction::BulletJump { .. } => total_err <= 0.24,
        TasAction::VoidSling { pitch, .. } => {
            let cone = if pitch <= 0.30 { 0.36 } else { 0.26 };
            total_err <= cone
        }
        TasAction::WormholeCast { .. } => total_err <= DEFAULT_PRE_ALIGN_CONE_RAD,
        _ => true,
    }
}

fn nonzero_dir3(v: [f32; 3]) -> Option<[f32; 3]> {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if n.is_finite() && n > 1e-3 {
        Some([v[0] / n, v[1] / n, v[2] / n])
    } else {
        None
    }
}

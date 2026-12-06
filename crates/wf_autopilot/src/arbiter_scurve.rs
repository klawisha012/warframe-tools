//! S-Curve `Camera Arbiter` (`<= 75 rad/s²`), Pre-Align Gate & 2D `AbsoluteUiCursor` seam (Ticket #61).

use serde::{Deserialize, Serialize};
use wf_proto::{CursorMode, FastPose};

use crate::state::TasAction;
use crate::tas_arbiter::{angular_error_to_dir, camera_basis_from_matrix, CameraBasis, SCAN_5};
use crate::tas_combat::EYE_HEIGHT_M;

/// Hard physical angular acceleration ceiling (`rad/s²`) enforced across all 3D steering ticks.
pub const HARD_MAX_ACCEL_RAD_S2: f32 = 75.0;
/// Default operating angular acceleration limit (`rad/s²`), leaving safety margin under `75.0`.
pub const DEFAULT_MAX_ACCEL_RAD_S2: f32 = 72.0;
/// Default pre-alignment cone (`9°` in radians, `<= 0.157 rad`) before firing directional impulses.
pub const DEFAULT_PRE_ALIGN_CONE_RAD: f32 = 9.0 * std::f32::consts::PI / 180.0;
/// Tightened pre-alignment cone (`6°` in radians, `<= 0.105 rad`) in narrow corridors (`< 1.1 m`).
pub const NARROW_PRE_ALIGN_CONE_RAD: f32 = 6.0 * std::f32::consts::PI / 180.0;
/// Corridor local clearance threshold (`m`) below which `PreAlignGate` uses [`NARROW_PRE_ALIGN_CONE_RAD`].
pub const NARROW_CORRIDOR_CLEARANCE_M: f32 = 1.1;

/// Kinematic configuration for [`SCurveCameraArbiter`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SCurveConfig {
    pub max_vel_rad_s: f32,
    pub max_accel_rad_s2: f32,
    pub max_jerk_rad_s3: f32,
    pub deadzone_rad: f32,
    pub px_per_rad_x: f32,
    pub px_per_rad_y: f32,
}

impl Default for SCurveConfig {
    fn default() -> Self {
        Self {
            max_vel_rad_s: 16.5,
            max_accel_rad_s2: DEFAULT_MAX_ACCEL_RAD_S2,
            max_jerk_rad_s3: 2400.0,
            deadzone_rad: 0.0008,
            px_per_rad_x: 420.0,
            px_per_rad_y: 420.0,
        }
    }
}

/// Per-tick kinematic & quantized mouse output from [`SCurveCameraArbiter`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SCurveStepOutput {
    pub dyaw_rad: f32,
    pub dpitch_rad: f32,
    pub omega_yaw: f32,
    pub omega_pitch: f32,
    pub alpha_yaw: f32,
    pub alpha_pitch: f32,
    pub omega_mag: f32,
    pub alpha_mag: f32,
    pub mouse_dx: i32,
    pub mouse_dy: i32,
}

/// Combined 3D relative camera + 2D normalized modal cursor output for [`CursorMode`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CursorModeStepOutput {
    pub mode: CursorMode,
    pub camera: SCurveStepOutput,
    pub ui_norm_pos: Option<[f32; 2]>,
    pub ui_click_left: bool,
    pub ui_click_right: bool,
}

/// Continuous jerk-limited S-curve angular profiler (`|alpha| <= 75 rad/s²`), sub-pixel
/// remainder accumulator, and `Relative3DCamera <-> AbsoluteUiCursor` handoff controller.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SCurveCameraArbiter {
    cfg: SCurveConfig,
    vel_yaw: f32,
    vel_pitch: f32,
    accel_yaw: f32,
    accel_pitch: f32,
    rem_x: f32,
    rem_y: f32,
    in_ui_cursor: bool,
    ui_pos: [f32; 2],
    ui_vel: [f32; 2],
    latched_left_target: Option<[f32; 2]>,
    latched_right_target: Option<[f32; 2]>,
}

impl Default for SCurveCameraArbiter {
    fn default() -> Self {
        Self::new(SCurveConfig::default())
    }
}

impl SCurveCameraArbiter {
    pub fn new(mut cfg: SCurveConfig) -> Self {
        cfg.max_accel_rad_s2 = cfg.max_accel_rad_s2.clamp(1.0, HARD_MAX_ACCEL_RAD_S2);
        Self {
            cfg,
            vel_yaw: 0.0,
            vel_pitch: 0.0,
            accel_yaw: 0.0,
            accel_pitch: 0.0,
            rem_x: 0.0,
            rem_y: 0.0,
            in_ui_cursor: false,
            ui_pos: [0.5, 0.5],
            ui_vel: [0.0, 0.0],
            latched_left_target: None,
            latched_right_target: None,
        }
    }

    pub fn config(&self) -> &SCurveConfig {
        &self.cfg
    }

    pub fn set_px_per_rad(&mut self, px_per_rad_x: f32, px_per_rad_y: f32) {
        if px_per_rad_x.is_finite() && px_per_rad_x > 1.0 {
            self.cfg.px_per_rad_x = px_per_rad_x;
        }
        if px_per_rad_y.is_finite() && px_per_rad_y > 1.0 {
            self.cfg.px_per_rad_y = px_per_rad_y;
        }
    }

    pub fn set_limits(&mut self, max_vel_rad_s: f32, max_accel_rad_s2: f32, deadzone_rad: f32) {
        self.cfg.max_vel_rad_s = max_vel_rad_s.max(0.5);
        self.cfg.max_accel_rad_s2 = max_accel_rad_s2.clamp(1.0, HARD_MAX_ACCEL_RAD_S2);
        self.cfg.deadzone_rad = deadzone_rad.max(0.0);
    }

    pub fn omega(&self) -> (f32, f32) {
        (self.vel_yaw, self.vel_pitch)
    }

    pub fn alpha(&self) -> (f32, f32) {
        (self.accel_yaw, self.accel_pitch)
    }

    pub fn remainders(&self) -> (f32, f32) {
        (self.rem_x, self.rem_y)
    }

    /// Zeroes 3D angular velocity, acceleration, and sub-pixel remainders (used on UI/pause handoff).
    pub fn reset_3d_state(&mut self) {
        self.vel_yaw = 0.0;
        self.vel_pitch = 0.0;
        self.accel_yaw = 0.0;
        self.accel_pitch = 0.0;
        self.rem_x = 0.0;
        self.rem_y = 0.0;
    }

    /// Advances 3D S-curve camera control given `(err_yaw, err_pitch)` in radians over `dt_s`.
    pub fn step_error(&mut self, err_yaw: f32, err_pitch: f32, dt_s: f32) -> SCurveStepOutput {
        let dt = if dt_s.is_finite() { dt_s.clamp(1e-4, 0.1) } else { 0.004 };
        let ey = if err_yaw.is_finite() { err_yaw } else { 0.0 };
        let ep = if err_pitch.is_finite() { err_pitch } else { 0.0 };

        let a_max = self.cfg.max_accel_rad_s2.clamp(1.0, HARD_MAX_ACCEL_RAD_S2);
        let v_max = self.cfg.max_vel_rad_s.max(0.5);
        let j_max = self.cfg.max_jerk_rad_s3.max(a_max * 10.0);

        let prev_vy = if self.vel_yaw.is_finite() { self.vel_yaw } else { 0.0 };
        let prev_vp = if self.vel_pitch.is_finite() { self.vel_pitch } else { 0.0 };
        let prev_ay = if self.accel_yaw.is_finite() { self.accel_yaw } else { 0.0 };
        let prev_ap = if self.accel_pitch.is_finite() { self.accel_pitch } else { 0.0 };

        let dist = ey.hypot(ep);

        // Clean zero-settle inside deadzone once velocity can stop within half an accel step.
        if dist <= self.cfg.deadzone_rad && prev_vy.hypot(prev_vp) <= 0.5 * a_max * dt {
            let ay = -prev_vy / dt;
            let ap = -prev_vp / dt;
            self.vel_yaw = 0.0;
            self.vel_pitch = 0.0;
            self.accel_yaw = ay;
            self.accel_pitch = ap;
            return SCurveStepOutput {
                dyaw_rad: 0.0,
                dpitch_rad: 0.0,
                omega_yaw: 0.0,
                omega_pitch: 0.0,
                alpha_yaw: ay,
                alpha_pitch: ap,
                omega_mag: 0.0,
                alpha_mag: ay.hypot(ap),
                mouse_dx: 0,
                mouse_dy: 0,
            };
        }

        let (vx_des, vy_des, urgent_brake) = if dist <= self.cfg.deadzone_rad {
            (0.0, 0.0, true)
        } else {
            let ux = ey / dist;
            let uy = ep / dist;
            let v_par = prev_vy * ux + prev_vp * uy;
            let a_par = prev_ay * ux + prev_ap * uy;

            // Account for jerk-limited acceleration turnover distance before deceleration begins.
            let d_turn = if a_par > 0.0 && v_par > 0.0 {
                let t_z = a_par / j_max;
                v_par * (t_z + 0.5 * dt) + (a_par * a_par * a_par) / (6.0 * j_max * j_max)
            } else if v_par > 0.0 {
                v_par * 0.5 * dt
            } else {
                0.0
            };
            let d_eff = (dist - d_turn).max(0.0);

            // Smooth C^inf S-curve braking velocity envelope:
            // d = v^2 / (2 * a_b) + v * tau_b / 2  =>  v_ref(0) = 0, v_ref'(0) = 2 / tau_b.
            let a_b = 0.85 * a_max;
            let tau_b = (a_b / j_max).max(0.036);
            let v_ref = (0.5 * a_b * ((tau_b * tau_b + 8.0 * d_eff / a_b).sqrt() - tau_b)).min(v_max);
            let v_hard = (2.0 * (0.90 * a_max) * dist).sqrt();
            (ux * v_ref, uy * v_ref, v_par > v_hard)
        };

        let tau_v = (1.25 * dt).max(0.0045);
        let mut ax_cmd = (vx_des - prev_vy) / tau_v;
        let mut ay_cmd = (vy_des - prev_vp) / tau_v;
        let cmd_norm = ax_cmd.hypot(ay_cmd);
        if cmd_norm > a_max {
            let s = a_max / cmd_norm;
            ax_cmd *= s;
            ay_cmd *= s;
        }

        // Apply jerk limit on acceleration (allowing 2.5x braking jerk if external target jump puts
        // velocity above hard stopping envelope, while still strictly obeying |a| <= a_max!).
        let eff_jerk = if urgent_brake { j_max * 2.5 } else { j_max };
        let max_da = eff_jerk * dt;
        let dax = ax_cmd - prev_ay;
        let day = ay_cmd - prev_ap;
        let da_norm = dax.hypot(day);
        let (mut ax_next, mut ay_next) = if da_norm > max_da && da_norm > 1e-8 {
            let k = max_da / da_norm;
            (prev_ay + dax * k, prev_ap + day * k)
        } else {
            (ax_cmd, ay_cmd)
        };

        // Unconditional 2D Euclidean acceleration ceiling: |(ax, ay)| <= a_max <= 75.0 rad/s^2.
        let a_norm = ax_next.hypot(ay_next);
        if a_norm > a_max {
            let k = a_max / a_norm;
            ax_next *= k;
            ay_next *= k;
        }

        // Integrate velocity and project onto convex speed ball ||v|| <= v_max, then enforce
        // ||v_next - prev_v|| <= a_max * dt so lowering `v_max` between modes (e.g. Impulse -> Idle)
        // decelerates smoothly within `<= 75 rad/s²` instead of snapping instantaneously.
        let mut next_vy = prev_vy + ax_next * dt;
        let mut next_vp = prev_vp + ay_next * dt;
        let v_norm = next_vy.hypot(next_vp);
        if v_norm > v_max {
            let k = v_max / v_norm;
            next_vy *= k;
            next_vp *= k;
        }
        let dvx = next_vy - prev_vy;
        let dvy = next_vp - prev_vp;
        let dv_norm = dvx.hypot(dvy);
        let max_dv = a_max * dt;
        if dv_norm > max_dv && dv_norm > 1e-8 {
            let k = max_dv / dv_norm;
            next_vy = prev_vy + dvx * k;
            next_vp = prev_vp + dvy * k;
        }

        let applied_ay = (next_vy - prev_vy) / dt;
        let applied_ap = (next_vp - prev_vp) / dt;
        self.vel_yaw = next_vy;
        self.vel_pitch = next_vp;
        self.accel_yaw = applied_ay;
        self.accel_pitch = applied_ap;

        let dyaw_rad = next_vy * dt;
        let dpitch_rad = next_vp * dt;
        let (mouse_dx, mouse_dy) = self.quantize_subpixel(dyaw_rad, dpitch_rad);

        SCurveStepOutput {
            dyaw_rad,
            dpitch_rad,
            omega_yaw: next_vy,
            omega_pitch: next_vp,
            alpha_yaw: applied_ay,
            alpha_pitch: applied_ap,
            omega_mag: next_vy.hypot(next_vp),
            alpha_mag: applied_ay.hypot(applied_ap),
            mouse_dx,
            mouse_dy,
        }
    }

    /// Steers toward a 3D world-space direction vector using live [`FastPose`] camera matrix.
    pub fn step_toward_dir(&mut self, pose: &FastPose, target_dir: [f32; 3], dt_s: f32) -> SCurveStepOutput {
        let Some(basis) = pose_basis_from_matrix(&pose.camera_matrix) else {
            return self.step_error(0.0, 0.0, dt_s);
        };
        let (ey, ep) = angular_error_to_dir(&basis, target_dir);
        self.step_error(ey, ep, dt_s)
    }

    /// Exits `AbsoluteUiCursor` mode cleanly without stepping 3D S-curve state with zero error.
    pub fn leave_ui_cursor_if_active(&mut self) {
        if self.in_ui_cursor {
            self.in_ui_cursor = false;
            self.ui_vel = [0.0, 0.0];
            self.latched_left_target = None;
            self.latched_right_target = None;
            self.reset_3d_state();
        }
    }

    /// Executes seamless handoff between `Relative3DCamera` and `AbsoluteUiCursor`.
    /// Returning from `AbsoluteUiCursor` zeroes 3D velocity, acceleration, and fractional remainders.
    pub fn step_cursor_mode(
        &mut self,
        mode: CursorMode,
        err_yaw: f32,
        err_pitch: f32,
        dt_s: f32,
    ) -> CursorModeStepOutput {
        let dt = if dt_s.is_finite() { dt_s.clamp(1e-4, 0.1) } else { 0.004 };
        match mode {
            CursorMode::Relative3DCamera => {
                if self.in_ui_cursor {
                    self.in_ui_cursor = false;
                    self.ui_vel = [0.0, 0.0];
                    self.latched_left_target = None;
                    self.latched_right_target = None;
                    self.reset_3d_state();
                }
                let camera = self.step_error(err_yaw, err_pitch, dt);
                CursorModeStepOutput {
                    mode,
                    camera,
                    ui_norm_pos: None,
                    ui_click_left: false,
                    ui_click_right: false,
                }
            }
            CursorMode::AbsoluteUiCursor {
                norm_x,
                norm_y,
                click_left,
                click_right,
            } => {
                if !self.in_ui_cursor {
                    self.in_ui_cursor = true;
                    self.ui_vel = [0.0, 0.0];
                    self.latched_left_target = None;
                    self.latched_right_target = None;
                    self.reset_3d_state();
                }
                let tx = if norm_x.is_finite() { norm_x.clamp(0.0, 1.0) } else { 0.5 };
                let ty = if norm_y.is_finite() { norm_y.clamp(0.0, 1.0) } else { 0.5 };
                let ex = tx - self.ui_pos[0];
                let ey = ty - self.ui_pos[1];
                let dist = ex.hypot(ey);

                // Smooth critically-damped 2D cursor glide in normalized [0..1]^2 space.
                const MAX_UI_VEL: f32 = 4.5;
                const MAX_UI_ACCEL: f32 = 38.0;
                let (vx_des, vy_des) = if dist < 1e-4 {
                    (0.0, 0.0)
                } else {
                    let v_b = (2.0 * (0.80 * MAX_UI_ACCEL) * dist).sqrt().min(MAX_UI_VEL);
                    let v_cmd = (22.0 * dist).min(v_b);
                    ((ex / dist) * v_cmd, (ey / dist) * v_cmd)
                };
                let mut dvx = vx_des - self.ui_vel[0];
                let mut dvy = vy_des - self.ui_vel[1];
                let dv_norm = dvx.hypot(dvy);
                let max_dv = MAX_UI_ACCEL * dt;
                if dv_norm > max_dv && dv_norm > 1e-8 {
                    let k = max_dv / dv_norm;
                    dvx *= k;
                    dvy *= k;
                }
                self.ui_vel[0] += dvx;
                self.ui_vel[1] += dvy;
                self.ui_pos[0] = (self.ui_pos[0] + self.ui_vel[0] * dt).clamp(0.0, 1.0);
                self.ui_pos[1] = (self.ui_pos[1] + self.ui_vel[1] * dt).clamp(0.0, 1.0);

                let post_dist = (tx - self.ui_pos[0]).hypot(ty - self.ui_pos[1]);
                let on_target = post_dist <= 0.012;

                if !click_left {
                    self.latched_left_target = None;
                }
                if !click_right {
                    self.latched_right_target = None;
                }

                let fire_left = click_left
                    && on_target
                    && self
                        .latched_left_target
                        .is_none_or(|prev| (prev[0] - tx).hypot(prev[1] - ty) > 0.015);
                if fire_left {
                    self.latched_left_target = Some([tx, ty]);
                }

                let fire_right = click_right
                    && on_target
                    && self
                        .latched_right_target
                        .is_none_or(|prev| (prev[0] - tx).hypot(prev[1] - ty) > 0.015);
                if fire_right {
                    self.latched_right_target = Some([tx, ty]);
                }

                CursorModeStepOutput {
                    mode,
                    camera: SCurveStepOutput::default(),
                    ui_norm_pos: Some(self.ui_pos),
                    ui_click_left: fire_left,
                    ui_click_right: fire_right,
                }
            }
        }
    }

    /// Converts `(dyaw_rad, dpitch_rad)` into integer `(dx, dy)` mouse counts while preserving
    /// fractional sub-pixel remainders (`+dpitch` maps to `-dy` per Windows mouse coordinates).
    pub fn quantize_subpixel(&mut self, dyaw_rad: f32, dpitch_rad: f32) -> (i32, i32) {
        self.rem_x += dyaw_rad * self.cfg.px_per_rad_x;
        self.rem_y += -dpitch_rad * self.cfg.px_per_rad_y;
        let dx = self.rem_x.round() as i32;
        let dy = self.rem_y.round() as i32;
        self.rem_x -= dx as f32;
        self.rem_y -= dy as f32;
        (dx, dy)
    }
}

// ── Pre-Align Gate ───────────────────────────────────────────────────────────────────────────────

/// Directional impulse maneuvers gated by [`PreAlignGate`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DirectionalImpulse {
    BulletJump { dir: [f32; 3] },
    VoidSling { dir: [f32; 3] },
    Wormhole { dir: [f32; 3] },
    Blink { dir: [f32; 3] },
}

impl DirectionalImpulse {
    pub fn bullet_jump(yaw: f32, pitch: f32) -> Self {
        Self::BulletJump { dir: dir_from_yaw_pitch(yaw, pitch) }
    }

    pub fn void_sling(yaw: f32, pitch: f32) -> Self {
        Self::VoidSling { dir: dir_from_yaw_pitch(yaw, pitch) }
    }

    pub fn wormhole(dir: [f32; 3]) -> Self {
        Self::Wormhole { dir: normalize3_or_z(dir) }
    }

    pub fn blink(dir: [f32; 3]) -> Self {
        Self::Blink { dir: normalize3_or_z(dir) }
    }

    pub fn from_tas_action(action: TasAction, player_pos: [f32; 3]) -> Option<Self> {
        match action {
            TasAction::BulletJump { yaw, pitch } => Some(Self::bullet_jump(yaw, pitch)),
            TasAction::VoidSling { yaw, pitch, .. } => Some(Self::void_sling(yaw, pitch)),
            TasAction::WormholeCast { target } => Some(Self::wormhole([
                target[0] - player_pos[0],
                target[1] - (player_pos[1] + EYE_HEIGHT_M),
                target[2] - player_pos[2],
            ])),
            _ => None,
        }
    }

    pub fn direction(self) -> [f32; 3] {
        match self {
            Self::BulletJump { dir }
            | Self::VoidSling { dir }
            | Self::Wormhole { dir }
            | Self::Blink { dir } => dir,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PreAlignState {
    #[default]
    Idle,
    PreAligning,
    Aligned,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreAlignDecision {
    pub state: PreAlignState,
    pub angular_error_rad: f32,
    pub allow_fire: bool,
    pub hold_crouch: bool,
    pub hold_charge: bool,
}

/// Holds directional launch actions in `PreAligning` until live [`FastPose`] camera forward enters
/// `pre_align_cone_rad` (`<= 0.157 rad` / `9°` by default).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PreAlignGate {
    pre_align_cone_rad: f32,
    state: PreAlignState,
}

impl Default for PreAlignGate {
    fn default() -> Self {
        Self::new(DEFAULT_PRE_ALIGN_CONE_RAD)
    }
}

impl PreAlignGate {
    pub fn new(pre_align_cone_rad: f32) -> Self {
        Self {
            pre_align_cone_rad: pre_align_cone_rad.clamp(0.01, 0.5),
            state: PreAlignState::Idle,
        }
    }

    pub fn cone_rad(&self) -> f32 {
        self.pre_align_cone_rad
    }

    pub fn set_cone_rad(&mut self, cone_rad: f32) {
        self.pre_align_cone_rad = cone_rad.clamp(0.01, 0.5);
    }

    pub fn state(&self) -> PreAlignState {
        self.state
    }

    pub fn evaluate(&mut self, impulse: Option<DirectionalImpulse>, pose: &FastPose) -> PreAlignDecision {
        self.evaluate_matrix(impulse, &pose.camera_matrix)
    }

    pub fn evaluate_matrix(
        &mut self,
        impulse: Option<DirectionalImpulse>,
        camera_matrix: &[f32; 16],
    ) -> PreAlignDecision {
        let Some(imp) = impulse else {
            self.state = PreAlignState::Idle;
            return PreAlignDecision {
                state: PreAlignState::Idle,
                angular_error_rad: 0.0,
                allow_fire: true,
                hold_crouch: false,
                hold_charge: false,
            };
        };

        let Some(basis) = pose_basis_from_matrix(camera_matrix) else {
            self.state = PreAlignState::PreAligning;
            return PreAlignDecision {
                state: PreAlignState::PreAligning,
                angular_error_rad: std::f32::consts::PI,
                allow_fire: false,
                hold_crouch: matches!(imp, DirectionalImpulse::BulletJump { .. }),
                hold_charge: matches!(imp, DirectionalImpulse::VoidSling { .. }),
            };
        };

        let u = normalize3_or_z(imp.direction());
        let f = basis.fwd3;
        let dot = (f[0] * u[0] + f[1] * u[1] + f[2] * u[2]).clamp(-1.0, 1.0);
        let cx = f[1] * u[2] - f[2] * u[1];
        let cy = f[2] * u[0] - f[0] * u[2];
        let cz = f[0] * u[1] - f[1] * u[0];
        let err = (cx * cx + cy * cy + cz * cz).sqrt().atan2(dot);

        let effective_cone = match imp {
            DirectionalImpulse::VoidSling { .. } | DirectionalImpulse::Wormhole { .. } => {
                self.pre_align_cone_rad.min(9.0_f32.to_radians())
            }
            DirectionalImpulse::BulletJump { .. } | DirectionalImpulse::Blink { .. } => {
                self.pre_align_cone_rad
            }
        };

        if err <= effective_cone {
            self.state = PreAlignState::Aligned;
            PreAlignDecision {
                state: PreAlignState::Aligned,
                angular_error_rad: err,
                allow_fire: true,
                hold_crouch: false,
                hold_charge: false,
            }
        } else {
            self.state = PreAlignState::PreAligning;
            PreAlignDecision {
                state: PreAlignState::PreAligning,
                angular_error_rad: err,
                allow_fire: false,
                hold_crouch: matches!(imp, DirectionalImpulse::BulletJump { .. }),
                hold_charge: matches!(imp, DirectionalImpulse::VoidSling { .. }),
            }
        }
    }
}

// ── State-Confirmed Discrete Transition Gate ─────────────────────────────────────────────────────

/// State-confirmed discrete avatar or interaction transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransitionKind {
    Transference { target_in_operator: bool },
    Archwing { target_in_archwing: bool },
    Vehicle { target_in_vehicle: bool },
    Interact { scan_code: u16 },
}

impl TransitionKind {
    fn scan_code(self, default_key: Option<u16>) -> u16 {
        match self {
            Self::Transference { .. } => default_key.unwrap_or(SCAN_5),
            Self::Archwing { .. } => default_key.unwrap_or(0x43), // F9 AT Set 1
            Self::Vehicle { .. } => default_key.unwrap_or(0x44),  // F10 AT Set 1
            Self::Interact { scan_code } => scan_code,
        }
    }

    fn is_confirmed(self, pose: &FastPose, external_confirmed: bool) -> bool {
        match self {
            Self::Transference { target_in_operator } => pose.in_operator == target_in_operator,
            Self::Archwing { target_in_archwing } => pose.in_archwing == target_in_archwing,
            Self::Vehicle { target_in_vehicle } => pose.in_vehicle == target_in_vehicle,
            Self::Interact { .. } => external_confirmed,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransitionStatus {
    #[default]
    Idle,
    PressingKey,
    AwaitingConfirmation,
    Confirmed,
    TimedOut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransitionStepOutput {
    pub status: TransitionStatus,
    pub key_down: Option<u16>,
    pub attempts: u8,
}

/// Replaces blind fixed sleeps on `[5]` / `[X]` / vehicle keys with live [`FastPose`] confirmation
/// plus a bounded retry/timeout window so lag spikes never cause double-toggles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransitionGate {
    tap_hold_ms: u64,
    retry_timeout_ms: u64,
    max_attempts: u8,
    active: Option<TransitionKind>,
    attempt_started_ms: u64,
    attempts: u8,
    timed_out: bool,
}

impl Default for TransitionGate {
    fn default() -> Self {
        Self::new(60, 750, 3)
    }
}

impl TransitionGate {
    pub fn new(tap_hold_ms: u64, retry_timeout_ms: u64, max_attempts: u8) -> Self {
        let hold = tap_hold_ms.max(16);
        Self {
            tap_hold_ms: hold,
            retry_timeout_ms: retry_timeout_ms.max(hold + 50),
            max_attempts: max_attempts.max(1),
            active: None,
            attempt_started_ms: 0,
            attempts: 0,
            timed_out: false,
        }
    }

    pub fn reset(&mut self) {
        self.active = None;
        self.attempt_started_ms = 0;
        self.attempts = 0;
        self.timed_out = false;
    }

    pub fn step(
        &mut self,
        request: Option<TransitionKind>,
        pose: &FastPose,
        external_confirmed: bool,
        now_ms: u64,
    ) -> TransitionStepOutput {
        let Some(kind) = request else {
            self.reset();
            return TransitionStepOutput {
                status: TransitionStatus::Idle,
                key_down: None,
                attempts: 0,
            };
        };

        if kind.is_confirmed(pose, external_confirmed) {
            let attempts = self.attempts.max(if self.active == Some(kind) { 1 } else { 0 });
            self.timed_out = false;
            return TransitionStepOutput {
                status: TransitionStatus::Confirmed,
                key_down: None,
                attempts,
            };
        }

        if self.active != Some(kind) {
            self.active = Some(kind);
            self.attempt_started_ms = now_ms;
            self.attempts = 1;
            self.timed_out = false;
            return TransitionStepOutput {
                status: TransitionStatus::PressingKey,
                key_down: Some(kind.scan_code(None)),
                attempts: 1,
            };
        }

        if self.timed_out {
            return TransitionStepOutput {
                status: TransitionStatus::TimedOut,
                key_down: None,
                attempts: self.attempts,
            };
        }

        let elapsed = now_ms.saturating_sub(self.attempt_started_ms);
        if elapsed < self.tap_hold_ms {
            TransitionStepOutput {
                status: TransitionStatus::PressingKey,
                key_down: Some(kind.scan_code(None)),
                attempts: self.attempts,
            }
        } else if elapsed < self.retry_timeout_ms {
            TransitionStepOutput {
                status: TransitionStatus::AwaitingConfirmation,
                key_down: None,
                attempts: self.attempts,
            }
        } else if self.attempts < self.max_attempts {
            self.attempts += 1;
            self.attempt_started_ms = now_ms;
            TransitionStepOutput {
                status: TransitionStatus::PressingKey,
                key_down: Some(kind.scan_code(None)),
                attempts: self.attempts,
            }
        } else {
            self.timed_out = true;
            TransitionStepOutput {
                status: TransitionStatus::TimedOut,
                key_down: None,
                attempts: self.attempts,
            }
        }
    }
}

/// Extracts `CameraBasis` from Warframe's `LIVE` camera matrix, or falls back to standard 4x4
/// orthonormal basis (`FastPose::default()` identity -> looking `+Z`) when column 3 is zero.
fn pose_basis_from_matrix(m: &[f32; 16]) -> Option<CameraBasis> {
    if let Some(b) = camera_basis_from_matrix(m) {
        return Some(b);
    }
    if m[3].abs() < 1e-5 && m[7].abs() < 1e-5 && m[11].abs() < 1e-5 {
        let f_raw = [m[8], m[9], m[10]];
        let f3_len = (f_raw[0] * f_raw[0] + f_raw[1] * f_raw[1] + f_raw[2] * f_raw[2]).sqrt();
        let f_xz_len = f_raw[0].hypot(f_raw[2]);
        let r_xz_len = m[0].hypot(m[2]);
        if f3_len > 1e-4 && f_xz_len > 1e-4 && r_xz_len > 1e-4 {
            let fwd3 = [f_raw[0] / f3_len, f_raw[1] / f3_len, f_raw[2] / f3_len];
            return Some(CameraBasis {
                fwd3,
                fwd_xz: [f_raw[0] / f_xz_len, f_raw[2] / f_xz_len],
                right_xz: [m[0] / r_xz_len, m[2] / r_xz_len],
                pitch_rad: fwd3[1].clamp(-0.999, 0.999).asin(),
            });
        }
    }
    None
}

fn dir_from_yaw_pitch(yaw: f32, pitch: f32) -> [f32; 3] {
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.clamp(-1.45, 1.45).sin_cos();
    [sy * cp, sp, cy * cp]
}

fn normalize3_or_z(v: [f32; 3]) -> [f32; 3] {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if n > 1e-4 && n.is_finite() {
        [v[0] / n, v[1] / n, v[2] / n]
    } else {
        [0.0, 0.0, 1.0]
    }
}

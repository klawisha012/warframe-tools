//! PrecisionArrival PD braking controller & Combat System standoff decoupling (`#163`).

use serde::{Deserialize, Serialize};
use wf_spatial::physx::{DynamicObstacle, DynamicObstacleKind, Geometry};

use crate::physics::seg_aabb_hit;
use crate::nav_v2::ahead::norm_xz;
use crate::nav_v2::executor::{SkillContext, SkillDirective, SkillState};
use crate::state::TasAction;

/// Same-floor precision-arrival activation distance in XZ (m).
pub const ARRIVAL_ENGAGE_DIST_XZ_M: f32 = 10.0;
/// Maximum vertical offset `|dy|` (m) treated as same-floor for precision arrival.
pub const ARRIVAL_MAX_DY_M: f32 = 2.2;
/// Default `[X]` interact radius (m) for Capture targets, consoles, and pressure plates.
pub const INTERACT_RADIUS_DEFAULT_M: f32 = 1.6;
/// Default extraction pad settle radius (m).
pub const EXTRACTION_PAD_RADIUS_M: f32 = 0.65;
/// Stationary hold duration (s) on an extraction pad before starting the monotonic spiral sweep.
const EXTRACT_SWEEP_DELAY_S: f32 = 1.5;
/// Initial and maximum spiral sweep radius (m) around the extraction marker.
const EXTRACT_SWEEP_MIN_R_M: f32 = 0.85;
const EXTRACT_SWEEP_MAX_R_M: f32 = 2.5;
/// Distance (m) from the extraction marker beyond which an active sweep resets.
const EXTRACT_SWEEP_KEEP_DIST_M: f32 = 4.5;
/// Duration (s) per 90 deg spiral quadrant and radial expansion rate (m/s).
const EXTRACT_SWEEP_QUADRANT_S: f32 = 0.65;
const EXTRACT_SWEEP_RADIAL_RATE_M_S: f32 = 0.45;
/// Speed threshold (m/s) inside `interact_radius_m` above which counter-WASD braking stays active.
pub const HOLD_STOP_SPEED_M_S: f32 = 2.0;
/// Airborne horizontal speed threshold (m/s) within `10 m` triggering `AimGlide` counter-braking.
pub const AIR_HOT_SPEED_M_S: f32 = 5.0;
/// Vertical descent speed (m/s) below which airborne arrival keeps `AimGlide` active to prevent heavy-landing stagger.
const AIR_HARD_LANDING_VY_M_S: f32 = -6.0;
/// Outer radius (m) for the linear PD approach-speed cap (`speed_toward > 2.5 * dist_xz`).
pub const PD_BRAKE_ZONE_M: f32 = 4.5;
/// Proportional approach-speed gain (`1/s`): target closing speed `v_des = 2.5 * dist_xz`.
pub const PD_SPEED_GAIN: f32 = 2.5;
/// Hysteresis release gain (`1/s`) keeping counter-WASD engaged until speed drops cleanly below
/// the envelope, avoiding rapid W/S chatter and Shift-tap roll triggers.
const PD_BRAKE_RELEASE_GAIN: f32 = 1.6;
/// Minimum speed (m/s) for hysteresis hold-on braking so a 60 Hz brake tick never reverses velocity.
const PD_HYST_MIN_SPEED_M_S: f32 = 2.2;
/// Conservative grounded braking deceleration (`m/s^2`) for stopping-distance guard `v^2 / (2 * a)`.
pub const BRAKE_DECEL_M_S2: f32 = 20.0;

/// Live Combat System standoff activation bounds (m).
pub const COMBAT_STANDOFF_MAX_DIST_XZ_M: f32 = 14.0;
pub const COMBAT_STANDOFF_MAX_DY_M: f32 = 3.5;
/// Preferred WASD-only standoff ring bounds (m) while Combat System owns the camera.
pub const COMBAT_STANDOFF_MIN_M: f32 = 5.0;
pub const COMBAT_STANDOFF_MAX_M: f32 = 8.0;
const COMBAT_STANDOFF_BACKSTEP_RELEASE_M: f32 = 5.5;
const COMBAT_STANDOFF_ADVANCE_RELEASE_M: f32 = 7.5;
const COMBAT_WALL_PROBE_STRAFE_M: f32 = 1.8;
const COMBAT_WALL_PROBE_BACK_M: f32 = 1.2;

/// Curb/railing knee-ray auto-hop gates during low-speed final approach.
const CURB_HOP_MAX_SPEED_M_S: f32 = 4.0;
const CURB_HOP_MIN_DIST_M: f32 = 1.8;
const CURB_HOP_COOLDOWN_S: f32 = 0.45;
const CURB_HOP_MIN_CEIL_H_M: f32 = 2.0;

/// Kind of precision-arrival target selecting default settle radius.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ArrivalTargetKind {
    #[default]
    InteractX,
    Console,
    PressurePlate,
    ExtractionPad,
}

impl ArrivalTargetKind {
    /// Default settle radius (m) when [`ArrivalInput::interact_radius_m`] is non-positive.
    pub const fn default_interact_radius_m(self) -> f32 {
        match self {
            Self::InteractX | Self::Console => INTERACT_RADIUS_DEFAULT_M,
            Self::PressurePlate => 0.45,
            Self::ExtractionPad => EXTRACTION_PAD_RADIUS_M,
        }
    }
}

/// Per-tick inputs for [`PrecisionArrivalController`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArrivalInput {
    pub stop_goal: Option<[f32; 3]>,
    pub target_kind: ArrivalTargetKind,
    pub interact_radius_m: f32,
    pub combat_target: Option<[f32; 3]>,
    pub combat_owns_camera: bool,
}

impl Default for ArrivalInput {
    fn default() -> Self {
        Self {
            stop_goal: None,
            target_kind: ArrivalTargetKind::InteractX,
            interact_radius_m: INTERACT_RADIUS_DEFAULT_M,
            combat_target: None,
            combat_owns_camera: false,
        }
    }
}

/// Precision arrival or combat standoff decision emitted by [`PrecisionArrivalController`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArrivalDecision {
    pub directive: SkillDirective,
    pub hold_keys_released: bool,
    pub ready_to_interact: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum StandoffBand {
    #[default]
    Neutral,
    Backstep,
    Advance,
}

/// Dedicated same-floor PD braking & live Combat System standoff controller (`#163`).
#[derive(Clone, Debug)]
pub struct PrecisionArrivalController {
    braking_active: bool,
    hop_cd_s: f32,
    extract_hold_s: f32,
    extract_sweep_active: bool,
    extract_sweep_s: f32,
    extract_anchor: Option<[f32; 3]>,
    standoff_band: StandoffBand,
    strafe_sign: f32,
    last_decision: Option<ArrivalDecision>,
}

impl Default for PrecisionArrivalController {
    fn default() -> Self {
        Self::new()
    }
}

impl PrecisionArrivalController {
    pub fn new() -> Self {
        Self {
            braking_active: false,
            hop_cd_s: 0.0,
            extract_hold_s: 0.0,
            extract_sweep_active: false,
            extract_sweep_s: 0.0,
            extract_anchor: None,
            standoff_band: StandoffBand::Neutral,
            strafe_sign: 1.0,
            last_decision: None,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub fn last_decision(&self) -> Option<ArrivalDecision> {
        self.last_decision
    }

    /// Evaluates live Combat System standoff decoupling and same-floor precision arrival.
    /// Returns `None` outside the active zones so core parkour / vertical recovery retains ownership.
    pub fn evaluate(
        &mut self,
        ctx: &SkillContext<'_>,
        inp: &ArrivalInput,
    ) -> Option<ArrivalDecision> {
        let dt = sanitize_dt(ctx.input.dt_s);
        self.hop_cd_s = (self.hop_cd_s - dt).max(0.0);

        let st = ctx.input.state;
        if !finite3(st.pos) || !finite3(st.vel) {
            self.clear_active_state();
            return None;
        }

        // 1. Live Combat System standoff decoupling (5..=8 m WASD-only ring; never fights camera).
        if inp.combat_owns_camera {
            if let Some(target) = inp.combat_target.filter(|&t| finite3(t)) {
                let dx = target[0] - st.pos[0];
                let dy = target[1] - st.pos[1];
                let dz = target[2] - st.pos[2];
                let dist_xz = dx.hypot(dz);
                if dist_xz <= COMBAT_STANDOFF_MAX_DIST_XZ_M
                    && dy.abs() <= COMBAT_STANDOFF_MAX_DY_M
                {
                    self.braking_active = false;
                    let dec = self.eval_combat_standoff(ctx, dx, dy, dz, dist_xz);
                    self.last_decision = Some(dec);
                    return Some(dec);
                }
            }
        }
        self.standoff_band = StandoffBand::Neutral;

        // 2. Same-floor precision arrival within 10 m and |dy| <= 2.2 m.
        let Some(goal) = inp.stop_goal.filter(|&g| finite3(g)) else {
            self.clear_active_state();
            return None;
        };

        let dx = goal[0] - st.pos[0];
        let dy = goal[1] - st.pos[1];
        let dz = goal[2] - st.pos[2];
        let dist_xz = dx.hypot(dz);
        if dist_xz > ARRIVAL_ENGAGE_DIST_XZ_M || dy.abs() > ARRIVAL_MAX_DY_M {
            self.clear_active_state();
            return None;
        }

        let interact_r = effective_interact_radius(inp);
        let to_goal = norm_xz([dx, dz]);
        let look_dir = to_goal.map_or([0.0, 0.0, 0.0], |d| [d[0], 0.0, d[1]]);
        let vel_xz = [st.vel[0], st.vel[2]];
        let speed_xz = vel_xz[0].hypot(vel_xz[1]);

        let decision = if st.grounded {
            self.eval_grounded_arrival(
                ctx,
                goal,
                inp.target_kind,
                dt,
                dist_xz,
                interact_r,
                to_goal,
                look_dir,
                vel_xz,
                speed_xz,
            )
        } else {
            if !self.extract_sweep_active {
                self.extract_hold_s = 0.0;
            }
            self.eval_airborne_arrival(
                ctx,
                dist_xz,
                interact_r,
                to_goal,
                look_dir,
                vel_xz,
                speed_xz,
                st.vel[1],
            )
        };

        self.last_decision = Some(decision);
        Some(decision)
    }

    /// Helper matching [`crate::nav_v2::SkillExtension::try_precision_arrival`].
    pub fn try_precision_arrival(
        &mut self,
        ctx: &SkillContext<'_>,
        inp: &ArrivalInput,
    ) -> Option<SkillDirective> {
        self.evaluate(ctx, inp).map(|d| d.directive)
    }

    fn eval_combat_standoff(
        &mut self,
        ctx: &SkillContext<'_>,
        dx: f32,
        dy: f32,
        dz: f32,
        dist_xz: f32,
    ) -> ArrivalDecision {
        let pos = ctx.input.state.pos;
        let geom = ctx.input.geom;
        let dynamics = ctx.input.dynamics;
        let to_target = norm_xz([dx, dz]).unwrap_or(ctx.ahead.chord_dir_xz);
        let look_dir = norm3_or([dx, dy, dz], [to_target[0], 0.0, to_target[1]]);

        // Update radial hysteresis band around 5.0..=8.0 m so boundary crossings never dither.
        if dist_xz < COMBAT_STANDOFF_MIN_M {
            self.standoff_band = StandoffBand::Backstep;
        } else if dist_xz > COMBAT_STANDOFF_MAX_M {
            self.standoff_band = StandoffBand::Advance;
        } else if self.standoff_band == StandoffBand::Backstep
            && dist_xz >= COMBAT_STANDOFF_BACKSTEP_RELEASE_M
        {
            self.standoff_band = StandoffBand::Neutral;
        } else if self.standoff_band == StandoffBand::Advance
            && dist_xz <= COMBAT_STANDOFF_ADVANCE_RELEASE_M
        {
            self.standoff_band = StandoffBand::Neutral;
        }

        let (move_dir_xz, reason) = match self.standoff_band {
            StandoffBand::Backstep => {
                let back = [-to_target[0], -to_target[1]];
                if !horizontal_wall_blocked(pos, back, COMBAT_WALL_PROBE_BACK_M, geom, dynamics) {
                    (back, "combat_standoff_backstep")
                } else {
                    self.choose_clear_strafe(pos, to_target, geom, dynamics)
                }
            }
            StandoffBand::Advance => (to_target, "combat_standoff_advance"),
            StandoffBand::Neutral => self.choose_clear_strafe(pos, to_target, geom, dynamics),
        };

        let hold_keys_released = move_dir_xz[0] == 0.0 && move_dir_xz[1] == 0.0;
        ArrivalDecision {
            directive: SkillDirective {
                state: SkillState::PrecisionArrival,
                action: TasAction::Sprint { dir: move_dir_xz },
                move_dir_xz,
                look_dir,
                pre_turn_camera: false,
                reason,
            },
            hold_keys_released,
            ready_to_interact: false,
        }
    }

    fn choose_clear_strafe(
        &mut self,
        pos: [f32; 3],
        to_target: [f32; 2],
        geom: Option<&Geometry>,
        dynamics: &[DynamicObstacle],
    ) -> ([f32; 2], &'static str) {
        let right = [to_target[1], -to_target[0]];
        let primary = [right[0] * self.strafe_sign, right[1] * self.strafe_sign];
        if !horizontal_wall_blocked(pos, primary, COMBAT_WALL_PROBE_STRAFE_M, geom, dynamics) {
            return (primary, "combat_standoff_strafe");
        }
        let alternate = [-primary[0], -primary[1]];
        if !horizontal_wall_blocked(pos, alternate, COMBAT_WALL_PROBE_STRAFE_M, geom, dynamics) {
            self.strafe_sign = -self.strafe_sign;
            return (alternate, "combat_standoff_strafe_flip");
        }
        ([0.0, 0.0], "combat_standoff_hold")
    }

    #[allow(clippy::too_many_arguments)]
    fn eval_grounded_arrival(
        &mut self,
        ctx: &SkillContext<'_>,
        goal: [f32; 3],
        target_kind: ArrivalTargetKind,
        dt_s: f32,
        dist_xz: f32,
        interact_r: f32,
        to_goal: Option<[f32; 2]>,
        look_dir: [f32; 3],
        vel_xz: [f32; 2],
        speed_xz: f32,
    ) -> ArrivalDecision {
        // Keep extraction sweep state monotonic across minor radius crossings (0.65 m -> 2.5 m);
        // only reset when leaving the extraction pad envelope or switching targets.
        let anchor_shifted = self.extract_anchor.is_some_and(|a| {
            (a[0] - goal[0]).hypot(a[2] - goal[2]) > 2.0 || (a[1] - goal[1]).abs() > 2.0
        });
        if target_kind != ArrivalTargetKind::ExtractionPad
            || dist_xz > EXTRACT_SWEEP_KEEP_DIST_M
            || anchor_shifted
        {
            self.reset_extraction_sweep();
        } else if self.extract_sweep_active {
            self.braking_active = false;
            return self.eval_extraction_spiral_sweep(ctx, goal, dt_s, look_dir);
        }

        // 1. Inside interact radius: brake residual high speed, else release keys cleanly.
        if dist_xz <= interact_r {
            if speed_xz > HOLD_STOP_SPEED_M_S {
                self.braking_active = true;
                self.extract_hold_s = 0.0;
                let brake_dir = norm_xz([-vel_xz[0], -vel_xz[1]]).unwrap_or([0.0, 0.0]);
                return ArrivalDecision {
                    directive: SkillDirective {
                        state: SkillState::PrecisionArrival,
                        action: TasAction::Sprint { dir: brake_dir },
                        move_dir_xz: brake_dir,
                        look_dir,
                        pre_turn_camera: false,
                        reason: "precision_interact_brake",
                    },
                    hold_keys_released: false,
                    ready_to_interact: false,
                };
            }
            self.braking_active = false;
            if target_kind == ArrivalTargetKind::ExtractionPad {
                self.extract_anchor.get_or_insert(goal);
                self.extract_hold_s += dt_s;
                // Extraction markers can float offset from the physical trigger pad:
                // after 1.5 s motionless without completing, start a monotonic expanding spiral
                // up to ±2.5 m without resetting when stepping past 0.65 m.
                if self.extract_hold_s >= EXTRACT_SWEEP_DELAY_S {
                    self.extract_sweep_active = true;
                    self.extract_sweep_s = 0.0;
                    return self.eval_extraction_spiral_sweep(ctx, goal, dt_s, look_dir);
                }
            } else {
                self.reset_extraction_sweep();
            }
            return ArrivalDecision {
                directive: SkillDirective {
                    state: SkillState::PrecisionArrival,
                    action: TasAction::Sprint { dir: [0.0, 0.0] },
                    move_dir_xz: [0.0, 0.0],
                    look_dir,
                    pre_turn_camera: false,
                    reason: "precision_interact_hold",
                },
                hold_keys_released: true,
                ready_to_interact: true,
            };
        }
        if dist_xz > interact_r + 0.5 {
            self.extract_hold_s = 0.0;
        }

        let goal_dir = to_goal.unwrap_or(ctx.ahead.chord_dir_xz);
        let speed_toward = vel_xz[0] * goal_dir[0] + vel_xz[1] * goal_dir[1];
        let closing_speed = speed_toward.max(0.0);
        let lateral_speed = (speed_xz * speed_xz - speed_toward * speed_toward).max(0.0).sqrt();
        let stopping_dist = (closing_speed * closing_speed) / (2.0 * BRAKE_DECEL_M_S2);

        let over_pd_speed = dist_xz <= PD_BRAKE_ZONE_M
            && (closing_speed > PD_SPEED_GAIN * dist_xz || lateral_speed > PD_SPEED_GAIN * dist_xz);
        let over_stopping_dist = stopping_dist > dist_xz;
        let hold_hysteresis_brake = self.braking_active
            && dist_xz <= PD_BRAKE_ZONE_M
            && closing_speed > (PD_BRAKE_RELEASE_GAIN * dist_xz).max(PD_HYST_MIN_SPEED_M_S);

        // 2. Active PD counter-WASD braking when approaching too fast for remaining distance.
        if (over_pd_speed || over_stopping_dist || hold_hysteresis_brake)
            && speed_xz > HOLD_STOP_SPEED_M_S
        {
            self.braking_active = true;
            let brake_dir = norm_xz([-vel_xz[0], -vel_xz[1]]).unwrap_or([-goal_dir[0], -goal_dir[1]]);
            return ArrivalDecision {
                directive: SkillDirective {
                    state: SkillState::PrecisionArrival,
                    action: TasAction::Sprint { dir: brake_dir },
                    move_dir_xz: brake_dir,
                    look_dir,
                    pre_turn_camera: false,
                    reason: "precision_pd_brake",
                },
                hold_keys_released: false,
                ready_to_interact: false,
            };
        }
        self.braking_active = false;

        // 3. Low railing/curb knee-ray (+0.40 m) single hop when slow & blocked directly before target.
        if speed_xz < CURB_HOP_MAX_SPEED_M_S
            && dist_xz > CURB_HOP_MIN_DIST_M
            && ctx.live_ceil_h >= CURB_HOP_MIN_CEIL_H_M
            && self.hop_cd_s <= 0.0
            && detect_approach_curb(
                ctx.input.state.pos,
                goal_dir,
                dist_xz,
                ctx.input.geom,
                ctx.input.dynamics,
            )
        {
            self.hop_cd_s = CURB_HOP_COOLDOWN_S;
            return ArrivalDecision {
                directive: SkillDirective {
                    state: SkillState::PrecisionArrival,
                    action: TasAction::DoubleJump { dir: goal_dir },
                    move_dir_xz: goal_dir,
                    look_dir,
                    pre_turn_camera: false,
                    reason: "precision_curb_hop",
                },
                hold_keys_released: false,
                ready_to_interact: false,
            };
        }

        // 4. Safe-speed direct Sprint toward stop_goal (zero ballistic impulses).
        ArrivalDecision {
            directive: SkillDirective {
                state: SkillState::PrecisionArrival,
                action: TasAction::Sprint { dir: goal_dir },
                move_dir_xz: goal_dir,
                look_dir,
                pre_turn_camera: false,
                reason: "precision_sprint_approach",
            },
            hold_keys_released: false,
            ready_to_interact: false,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn eval_airborne_arrival(
        &mut self,
        ctx: &SkillContext<'_>,
        dist_xz: f32,
        interact_r: f32,
        to_goal: Option<[f32; 2]>,
        look_dir: [f32; 3],
        vel_xz: [f32; 2],
        speed_xz: f32,
        vel_y: f32,
    ) -> ArrivalDecision {
        // Approaching hot in air (> 5 m/s within 10 m): AimGlide + counter-WASD brake.
        if speed_xz > AIR_HOT_SPEED_M_S {
            self.braking_active = true;
            let brake_dir = norm_xz([-vel_xz[0], -vel_xz[1]]).unwrap_or([0.0, 0.0]);
            return ArrivalDecision {
                directive: SkillDirective {
                    state: SkillState::PrecisionArrival,
                    action: TasAction::AimGlide { dir: brake_dir },
                    move_dir_xz: brake_dir,
                    look_dir,
                    pre_turn_camera: false,
                    reason: "precision_air_brake",
                },
                hold_keys_released: false,
                ready_to_interact: false,
            };
        }

        let need_glide = vel_y < AIR_HARD_LANDING_VY_M_S;
        let air_action = |dir: [f32; 2]| {
            if need_glide {
                TasAction::AimGlide { dir }
            } else {
                TasAction::Sprint { dir }
            }
        };

        if dist_xz <= interact_r {
            if speed_xz > HOLD_STOP_SPEED_M_S {
                let brake_dir = norm_xz([-vel_xz[0], -vel_xz[1]]).unwrap_or([0.0, 0.0]);
                return ArrivalDecision {
                    directive: SkillDirective {
                        state: SkillState::PrecisionArrival,
                        action: air_action(brake_dir),
                        move_dir_xz: brake_dir,
                        look_dir,
                        pre_turn_camera: false,
                        reason: "precision_air_interact_brake",
                    },
                    hold_keys_released: false,
                    ready_to_interact: false,
                };
            }
            self.braking_active = false;
            return ArrivalDecision {
                directive: SkillDirective {
                    state: SkillState::PrecisionArrival,
                    action: air_action([0.0, 0.0]),
                    move_dir_xz: [0.0, 0.0],
                    look_dir,
                    pre_turn_camera: false,
                    reason: "precision_air_drop_hold",
                },
                hold_keys_released: true,
                ready_to_interact: false,
            };
        }

        let goal_dir = to_goal.unwrap_or(ctx.ahead.chord_dir_xz);
        let closing_speed = (vel_xz[0] * goal_dir[0] + vel_xz[1] * goal_dir[1]).max(0.0);
        if dist_xz <= PD_BRAKE_ZONE_M && closing_speed > PD_SPEED_GAIN * dist_xz {
            let brake_dir = norm_xz([-vel_xz[0], -vel_xz[1]]).unwrap_or([-goal_dir[0], -goal_dir[1]]);
            return ArrivalDecision {
                directive: SkillDirective {
                    state: SkillState::PrecisionArrival,
                    action: air_action(brake_dir),
                    move_dir_xz: brake_dir,
                    look_dir,
                    pre_turn_camera: false,
                    reason: "precision_air_pd_brake",
                },
                hold_keys_released: false,
                ready_to_interact: false,
            };
        }

        self.braking_active = false;
        ArrivalDecision {
            directive: SkillDirective {
                state: SkillState::PrecisionArrival,
                action: air_action(goal_dir),
                move_dir_xz: goal_dir,
                look_dir,
                pre_turn_camera: false,
                reason: "precision_air_settle",
            },
            hold_keys_released: false,
            ready_to_interact: false,
        }
    }

    fn eval_extraction_spiral_sweep(
        &mut self,
        ctx: &SkillContext<'_>,
        goal: [f32; 3],
        dt_s: f32,
        fallback_look: [f32; 3],
    ) -> ArrivalDecision {
        let anchor = *self.extract_anchor.get_or_insert(goal);
        let theta = self.extract_sweep_s * (std::f32::consts::FRAC_PI_2 / EXTRACT_SWEEP_QUADRANT_S);
        let radius = (EXTRACT_SWEEP_MIN_R_M + EXTRACT_SWEEP_RADIAL_RATE_M_S * self.extract_sweep_s)
            .min(EXTRACT_SWEEP_MAX_R_M);
        self.extract_sweep_s += dt_s;

        let spiral_pt = [
            anchor[0] + radius * theta.cos(),
            anchor[1],
            anchor[2] + radius * theta.sin(),
        ];
        let pos = ctx.input.state.pos;
        let primary = norm_xz([spiral_pt[0] - pos[0], spiral_pt[2] - pos[2]])
            .unwrap_or([-theta.sin(), theta.cos()]);
        let candidates = [
            primary,
            [primary[1], -primary[0]],
            [-primary[1], primary[0]],
            [-primary[0], -primary[1]],
        ];

        for dir in candidates {
            if !horizontal_wall_blocked(pos, dir, 0.9, ctx.input.geom, ctx.input.dynamics) {
                return ArrivalDecision {
                    directive: SkillDirective {
                        state: SkillState::PrecisionArrival,
                        action: TasAction::Sprint { dir },
                        move_dir_xz: dir,
                        look_dir: [dir[0], 0.0, dir[1]],
                        pre_turn_camera: false,
                        reason: "precision_extraction_sweep",
                    },
                    hold_keys_released: false,
                    ready_to_interact: true,
                };
            }
        }

        ArrivalDecision {
            directive: SkillDirective {
                state: SkillState::PrecisionArrival,
                action: TasAction::Sprint { dir: [0.0, 0.0] },
                move_dir_xz: [0.0, 0.0],
                look_dir: fallback_look,
                pre_turn_camera: false,
                reason: "precision_interact_hold",
            },
            hold_keys_released: true,
            ready_to_interact: true,
        }
    }

    fn reset_extraction_sweep(&mut self) {
        self.extract_hold_s = 0.0;
        self.extract_sweep_active = false;
        self.extract_sweep_s = 0.0;
        self.extract_anchor = None;
    }

    fn clear_active_state(&mut self) {
        self.braking_active = false;
        self.reset_extraction_sweep();
        self.standoff_band = StandoffBand::Neutral;
        self.last_decision = None;
    }
}

fn horizontal_wall_blocked(
    pos: [f32; 3],
    dir_xz: [f32; 2],
    reach_m: f32,
    geom: Option<&Geometry>,
    dynamics: &[DynamicObstacle],
) -> bool {
    if geom.is_none() && dynamics.is_empty() {
        return false;
    }
    for y_off in [0.65f32, 1.30f32] {
        let a = [pos[0], pos[1] + y_off, pos[2]];
        let b = [
            pos[0] + dir_xz[0] * reach_m,
            pos[1] + y_off,
            pos[2] + dir_xz[1] * reach_m,
        ];
        if ray_blocked(a, b, geom, dynamics) {
            return true;
        }
    }
    false
}

fn detect_approach_curb(
    pos: [f32; 3],
    dir_xz: [f32; 2],
    dist_xz: f32,
    geom: Option<&Geometry>,
    dynamics: &[DynamicObstacle],
) -> bool {
    let knee_reach = (dist_xz - 0.30).clamp(0.4, 1.2);
    let chest_reach = dist_xz.clamp(0.6, 1.5);
    let knee_a = [pos[0], pos[1] + 0.40, pos[2]];
    let knee_b = [
        pos[0] + dir_xz[0] * knee_reach,
        pos[1] + 0.40,
        pos[2] + dir_xz[1] * knee_reach,
    ];
    let chest_a = [pos[0], pos[1] + 1.35, pos[2]];
    let chest_b = [
        pos[0] + dir_xz[0] * chest_reach,
        pos[1] + 1.35,
        pos[2] + dir_xz[1] * chest_reach,
    ];

    ray_blocked(knee_a, knee_b, geom, dynamics) && !ray_blocked(chest_a, chest_b, geom, dynamics)
}

fn ray_blocked(
    a: [f32; 3],
    b: [f32; 3],
    geom: Option<&Geometry>,
    dynamics: &[DynamicObstacle],
) -> bool {
    if geom.is_some_and(|g| g.raycast(a, b).is_some()) {
        return true;
    }
    dynamics.iter().any(|obs| {
        obs.has_valid_bounds()
            && matches!(
                obs.kind,
                DynamicObstacleKind::TallPillar | DynamicObstacleKind::PopUpBarrier
            )
            && seg_aabb_hit(a, b, obs.lo, obs.hi).is_some()
    })
}

#[inline]
fn effective_interact_radius(inp: &ArrivalInput) -> f32 {
    if inp.interact_radius_m.is_finite() && inp.interact_radius_m > 0.1 {
        inp.interact_radius_m
    } else {
        inp.target_kind.default_interact_radius_m()
    }
}

#[inline]
fn sanitize_dt(dt_s: f32) -> f32 {
    if dt_s.is_finite() {
        dt_s.clamp(0.001, 0.25)
    } else {
        1.0 / 60.0
    }
}

#[inline]
fn finite3(v: [f32; 3]) -> bool {
    v[0].is_finite() && v[1].is_finite() && v[2].is_finite()
}

#[inline]
fn norm3_or(v: [f32; 3], fallback: [f32; 3]) -> [f32; 3] {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if n.is_finite() && n > 1e-4 {
        [v[0] / n, v[1] / n, v[2] / n]
    } else {
        fallback
    }
}

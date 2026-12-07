//! 60 Hz corridor-driven `TacticalSkillExecutor` (`#161`).

use serde::{Deserialize, Serialize};
use wf_spatial::d3;
use wf_spatial::local_3d::Local3DPath;
use wf_spatial::physx::{DynamicObstacle, DynamicObstacleKind, Geometry};

use crate::physics::seg_aabb_hit;
use crate::nav_v2::ahead::{
    angle_between_xz, norm_xz, norm_xz_or, sweep_corridor_forward, AheadWindow, CorridorEvent,
    LOW_VENT_CEIL_H_M, STRAIGHT_MIN_CEIL_H_M,
};
use crate::physics::{TasPhysics, TasWorldRef};
use crate::state::{AgentState, MoveMode, MovementProfile, TasAction};

/// Minimum unbroken straight clearance (m) required for standard `ParkourLaunch` `BulletJump`.
pub const BJ_MIN_STRAIGHT_M: f32 = 7.5;
/// Reduced straight clearance (m) when launching cleanly through an open doorway exit.
pub const BJ_DOORWAY_EXIT_STRAIGHT_M: f32 = 5.5;
/// StopGoal distance (m) below which `ParkourLaunch` suppresses `BulletJump` (a low-pitch BJ covers ~14–16 m).
pub const BJ_STOP_GOAL_GUARD_M: f32 = 14.5;
/// Low-pitch `BulletJump` elevation bounds (`rad`), clearing `2.4 m` doorway lintels.
pub const BJ_PITCH_MIN_RAD: f32 = 0.02;
pub const BJ_PITCH_MAX_RAD: f32 = 0.08;

/// Airborne time threshold (s) before chaining `AirRoll` after launch.
pub const AIR_ROLL_MIN_T_AIR_S: f32 = 0.21;
/// Minimum straight clearance (m) required to chain mid-air `AirRoll`.
pub const AIR_ROLL_MIN_STRAIGHT_M: f32 = 8.5;
/// Turn angle (`30 deg`) triggering mid-air `DoubleJump` redirection.
pub const AIR_DJ_TURN_RAD: f32 = 30.0 * std::f32::consts::PI / 180.0;
/// Lateral drift threshold (m) triggering mid-air `DoubleJump` correction when not already converging.
pub const AIR_DJ_LATERAL_ERR_M: f32 = 1.2;
/// Velocity lookahead horizon (s) for imminent airborne wall-collision braking.
pub const AIR_BRAKE_HORIZON_S: f32 = 0.30;
/// Fast descent vertical speed (m/s) and floor height (m) for `LandingCancel` (`Ctrl`).
pub const LANDING_CANCEL_VY_M_S: f32 = -6.0;
pub const LANDING_CANCEL_FLOOR_M: f32 = 1.8;

/// Live ceiling height (m) required before releasing a latched low-vent `Slide`.
pub const VENT_STAND_CLEAR_CEIL_M: f32 = 2.0;
/// Grounded low-speed stall duration (s) before curb/step knee-ray auto-hop reflex fires.
pub const CURB_HOP_STALL_S: f32 = 0.25;
pub const CURB_HOP_MAX_SPEED_M_S: f32 = 2.5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SkillState {
    ParkourLaunch,
    AirChain,
    #[default]
    CornerSlideRoll,
    GuidedClimb,
    GuidedDrop,
    PrecisionArrival,
    HazardRecovery,
    FlightFollow,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkillDirective {
    pub state: SkillState,
    pub action: TasAction,
    pub move_dir_xz: [f32; 2],
    pub look_dir: [f32; 3],
    pub pre_turn_camera: bool,
    pub reason: &'static str,
}

#[derive(Clone, Copy)]
pub struct SkillTickInput<'a> {
    pub state: &'a AgentState,
    pub path: &'a Local3DPath,
    pub geom: Option<&'a Geometry>,
    pub dynamics: &'a [DynamicObstacle],
    pub profile: MovementProfile,
    /// Optional precision arrival / interact target (`CaptureTarget`, console, extraction).
    pub stop_goal: Option<[f32; 3]>,
    /// Elapsed time since previous tick in seconds (`1/60` nominal).
    pub dt_s: f32,
    /// Optional precomputed `AheadWindow` override (computed automatically when `None`).
    pub ahead: Option<AheadWindow>,
}

/// Read-only tick snapshot handed to Wave 3 [`SkillExtension`] hooks (`#162`, `#163`, `#164`).
pub struct SkillContext<'a> {
    pub input: &'a SkillTickInput<'a>,
    pub ahead: &'a AheadWindow,
    pub live_ceil_h: f32,
    pub live_clr: f32,
    pub t_air_s: f32,
    pub low_speed_s: f32,
    pub crouch_latched: bool,
}

/// Extension seam allowing Wave 3 skills (`#162` climb/drop/hazard, `#163` precision arrival,
/// `#164` 3D flight) to plug into [`TacticalSkillExecutor`] without rewriting core parkour logic.
pub trait SkillExtension {
    fn try_hazard_recovery(&mut self, _ctx: &SkillContext<'_>) -> Option<SkillDirective> {
        None
    }
    fn try_flight_follow(&mut self, _ctx: &SkillContext<'_>) -> Option<SkillDirective> {
        None
    }
    fn try_precision_arrival(&mut self, _ctx: &SkillContext<'_>) -> Option<SkillDirective> {
        None
    }
    fn try_parkour_edge(&mut self, _ctx: &SkillContext<'_>) -> Option<SkillDirective> {
        None
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopSkillExtension;

impl SkillExtension for NoopSkillExtension {}

/// Clean 60 Hz corridor-driven tactical skill state machine.
#[derive(Clone, Debug)]
pub struct TacticalSkillExecutor {
    state: SkillState,
    t_air_s: f32,
    low_speed_s: f32,
    curb_hop_cd_s: f32,
    crouch_latched: bool,
    last_move_dir_xz: [f32; 2],
    last_seg_idx: Option<usize>,
    last_ahead: Option<AheadWindow>,
}

impl Default for TacticalSkillExecutor {
    fn default() -> Self {
        Self::new()
    }
}

impl TacticalSkillExecutor {
    pub fn new() -> Self {
        Self {
            state: SkillState::CornerSlideRoll,
            t_air_s: 0.0,
            low_speed_s: 0.0,
            curb_hop_cd_s: 0.0,
            crouch_latched: false,
            last_move_dir_xz: [0.0, 1.0],
            last_seg_idx: None,
            last_ahead: None,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub fn state(&self) -> SkillState {
        self.state
    }

    pub fn t_air_s(&self) -> f32 {
        self.t_air_s
    }

    pub fn low_speed_s(&self) -> f32 {
        self.low_speed_s
    }

    pub fn crouch_latched(&self) -> bool {
        self.crouch_latched
    }

    pub fn last_ahead(&self) -> Option<AheadWindow> {
        self.last_ahead
    }

    /// Evaluates one 60 Hz tick using the 3 core parkour states (`ParkourLaunch`, `AirChain`,
    /// `CornerSlideRoll`).
    pub fn tick(&mut self, input: &SkillTickInput<'_>) -> SkillDirective {
        self.tick_with_extension(input, &mut NoopSkillExtension)
    }

    /// Evaluates one 60 Hz tick with an optional Wave 3 [`SkillExtension`] checked in strict
    /// priority order (`HazardRecovery` -> `FlightFollow` -> `PrecisionArrival` -> `ParkourEdge`)
    /// before core ground/air parkour.
    pub fn tick_with_extension(
        &mut self,
        input: &SkillTickInput<'_>,
        ext: &mut dyn SkillExtension,
    ) -> SkillDirective {
        let dt = if input.dt_s.is_finite() {
            input.dt_s.clamp(0.001, 0.25)
        } else {
            1.0 / 60.0
        };
        let st = input.state;
        let speed_xz = st.speed_xz();
        let lookahead_m = (speed_xz * 0.30).clamp(2.2, 5.5);

        let ahead = input.ahead.unwrap_or_else(|| {
            AheadWindow::compute(
                st.pos,
                input.path,
                input.stop_goal,
                lookahead_m,
                input.geom,
                input.dynamics,
            )
        });
        self.last_ahead = Some(ahead);

        let world = TasWorldRef {
            geom: input.geom,
            dynamics: input.dynamics,
            pits: &[],
        };
        let live_ceil_h = probe_live_ceiling_h(st.pos, input.geom, ahead.min_ceil_h);
        let live_clr = TasPhysics::sample_clearance(st.pos, &world);
        let stop_goal_dist = resolve_stop_goal_dist(st.pos, input.stop_goal, &ahead);

        // Update timers & low-vent crouch latch.
        self.curb_hop_cd_s = (self.curb_hop_cd_s - dt).max(0.0);
        if st.grounded {
            self.t_air_s = 0.0;
            let at_stop = stop_goal_dist.is_some_and(|d| d < 1.5);
            if speed_xz < CURB_HOP_MAX_SPEED_M_S && !self.crouch_latched && !at_stop {
                self.low_speed_s += dt;
            } else {
                self.low_speed_s = 0.0;
            }
        } else {
            self.t_air_s += dt;
            self.low_speed_s = 0.0;
        }

        if ahead.min_ceil_h < LOW_VENT_CEIL_H_M
            || (live_ceil_h < LOW_VENT_CEIL_H_M && (self.crouch_latched || speed_xz >= 2.0))
        {
            self.crouch_latched = true;
        }
        if self.crouch_latched
            && ((live_ceil_h >= VENT_STAND_CLEAR_CEIL_M && ahead.min_ceil_h >= LOW_VENT_CEIL_H_M)
                || (self.low_speed_s >= 0.75 && ahead.min_ceil_h >= LOW_VENT_CEIL_H_M))
        {
            self.crouch_latched = false;
        }

        // Wave 3 extension priority dispatch (#162, #163, #164).
        let ctx = SkillContext {
            input,
            ahead: &ahead,
            live_ceil_h,
            live_clr,
            t_air_s: self.t_air_s,
            low_speed_s: self.low_speed_s,
            crouch_latched: self.crouch_latched,
        };
        if let Some(d) = ext
            .try_hazard_recovery(&ctx)
            .or_else(|| ext.try_flight_follow(&ctx))
            .or_else(|| ext.try_precision_arrival(&ctx))
            .or_else(|| ext.try_parkour_edge(&ctx))
        {
            self.state = d.state;
            return d;
        }

        // Safe minimal fallback if already in 3D flight without a FlightFollow extension.
        if st.mode == MoveMode::Flight3D {
            let dir3 = norm3_or(
                [
                    ahead.lookahead_pt[0] - st.pos[0],
                    ahead.lookahead_pt[1] - st.pos[1],
                    ahead.lookahead_pt[2] - st.pos[2],
                ],
                [ahead.chord_dir_xz[0], 0.0, ahead.chord_dir_xz[1]],
            );
            self.state = SkillState::FlightFollow;
            return SkillDirective {
                state: SkillState::FlightFollow,
                action: TasAction::FlightThrust3D {
                    dir: dir3,
                    boost: ahead.straight_clear_m >= 10.0,
                },
                move_dir_xz: norm_xz_or([dir3[0], dir3[2]], ahead.chord_dir_xz),
                look_dir: dir3,
                pre_turn_camera: false,
                reason: "flight_follow_fallback",
            };
        }

        // Core 3-state parkour executor.
        let directive = if !st.grounded {
            self.eval_air_chain(input, &ahead, stop_goal_dist)
        } else if let Some(launch) =
            self.try_parkour_launch(st, &ahead, live_ceil_h, stop_goal_dist)
        {
            launch
        } else {
            self.eval_corner_slide_roll(input, &ahead, live_ceil_h, live_clr, stop_goal_dist)
        };

        self.state = directive.state;
        directive
    }

    fn try_parkour_launch(
        &mut self,
        st: &AgentState,
        ahead: &AheadWindow,
        live_ceil_h: f32,
        stop_goal_dist: Option<f32>,
    ) -> Option<SkillDirective> {
        if self.crouch_latched || st.action_lock_s > 0.60 {
            return None;
        }
        if ahead.min_ceil_h < STRAIGHT_MIN_CEIL_H_M || live_ceil_h < STRAIGHT_MIN_CEIL_H_M {
            return None;
        }
        if stop_goal_dist.is_some_and(|d| d < BJ_STOP_GOAL_GUARD_M) {
            return None;
        }
        let min_straight = if ahead.open_doorway_exit {
            BJ_DOORWAY_EXIT_STRAIGHT_M
        } else {
            BJ_MIN_STRAIGHT_M
        };
        if ahead.straight_clear_m < min_straight {
            return None;
        }
        // Approaching a low doorway lintel (0.9..=5.5 m ahead, lintel < 3.4 m): a BulletJump peaks
        // ~2.8-3.4 m head height right into the doorframe header — let GroundRoll thread underneath
        // at ~16 m/s instead, then launch out once inside/past the doorway (`dist_m < 0.9 m`).
        if let CorridorEvent::Doorway { dist_m, lintel_h_m } = ahead.next_event {
            if (0.9..=5.5).contains(&dist_m) && lintel_h_m < 3.4 {
                return None;
            }
        }

        // Gently pull off-center launches back toward the corridor centerline (~10 m ahead)
        // so BulletJump threads cleanly through doorway openings instead of grazing jambs.
        let mut dir_xz = ahead.chord_dir_xz;
        if ahead.lateral_err_m.abs() > 0.25 {
            let aim_dist = ahead.straight_clear_m.clamp(6.0, 10.0);
            let aim_x = ahead.projected_pt[0] + ahead.chord_dir_xz[0] * aim_dist - st.pos[0];
            let aim_z = ahead.projected_pt[2] + ahead.chord_dir_xz[1] * aim_dist - st.pos[2];
            if let Some(centered) = norm_xz([aim_x, aim_z]) {
                if angle_between_xz(centered, ahead.chord_dir_xz) <= 12.0_f32.to_radians() {
                    dir_xz = centered;
                }
            }
        }
        let yaw = yaw_from_xz(dir_xz);
        // Low flat pitch (0.02..=0.08 rad) stays below 2.4 m doorway lintels.
        let ceil_margin = ((ahead.min_ceil_h.min(live_ceil_h) - STRAIGHT_MIN_CEIL_H_M) / 2.0)
            .clamp(0.0, 1.0);
        let mut pitch = (BJ_PITCH_MIN_RAD + ceil_margin * (BJ_PITCH_MAX_RAD - BJ_PITCH_MIN_RAD))
            .clamp(BJ_PITCH_MIN_RAD, BJ_PITCH_MAX_RAD);
        if ahead.doorway_ahead || ahead.open_doorway_exit {
            pitch = pitch.min(0.04);
        }

        self.last_move_dir_xz = dir_xz;
        self.last_seg_idx = Some(ahead.active_seg_idx);

        let reason = if ahead.open_doorway_exit && ahead.straight_clear_m < BJ_MIN_STRAIGHT_M {
            "doorway_exit_bullet_jump"
        } else {
            "corridor_bullet_jump"
        };
        Some(SkillDirective {
            state: SkillState::ParkourLaunch,
            action: TasAction::BulletJump { yaw, pitch },
            move_dir_xz: dir_xz,
            look_dir: dir3_from_xz_pitch(dir_xz, pitch),
            pre_turn_camera: false,
            reason,
        })
    }

    fn eval_air_chain(
        &mut self,
        input: &SkillTickInput<'_>,
        ahead: &AheadWindow,
        stop_goal_dist: Option<f32>,
    ) -> SkillDirective {
        let st = input.state;
        let speed_xz = st.speed_xz();
        let vel_dir = norm_xz([st.vel[0], st.vel[2]]);
        let pursuit_dir = self.compute_pursuit_dir_xz(st.pos, ahead);
        let (look_dir, pre_turn) = compute_look_and_preturn(ahead, pursuit_dir);

        // 1. Fast descent -> LandingCancel (Ctrl) to convert landing into slide without stagger.
        if st.vel[1] < LANDING_CANCEL_VY_M_S {
            let floor_dist = floor_distance_below(st.pos, input.geom, ahead.projected_pt[1]);
            if floor_dist < LANDING_CANCEL_FLOOR_M {
                return SkillDirective {
                    state: SkillState::AirChain,
                    action: TasAction::LandingCancel { dir: pursuit_dir },
                    move_dir_xz: pursuit_dir,
                    look_dir,
                    pre_turn_camera: pre_turn,
                    reason: "air_landing_cancel",
                };
            }
        }

        // 2. Mid-air DoubleJump redirection for imminent corners (> 30 deg) or sharp velocity turns.
        if st.air_jumps > 0 {
            let vel_turn = vel_dir.map_or(0.0, |vd| angle_between_xz(vd, ahead.chord_dir_xz));
            let corner_trigger_m = (speed_xz * 0.28).clamp(3.2, 8.5);
            let imminent_corner = match ahead.next_event {
                CorridorEvent::Corner { angle_rad, dist_m }
                    if angle_rad > AIR_DJ_TURN_RAD && dist_m <= corner_trigger_m =>
                {
                    let post = ahead.post_corner_dir_xz;
                    // Verify lateral entry into post-corner leg is clear before snapping 90 deg.
                    let probe_a = [st.pos[0], st.pos[1] + 0.15, st.pos[2]];
                    let probe_b = [
                        st.pos[0] + post[0] * 2.4,
                        st.pos[1] + 0.15,
                        st.pos[2] + post[1] * 2.4,
                    ];
                    let clear_post = dist_m <= 1.2
                        || sweep_corridor_forward(probe_a, probe_b, input.geom, input.dynamics)
                            .is_none();
                    clear_post.then_some(post)
                }
                _ => None,
            };

            if let Some(post_dir) = imminent_corner {
                let dj_dir = compensate_dj_momentum(post_dir, [st.vel[0], st.vel[2]]);
                return SkillDirective {
                    state: SkillState::AirChain,
                    action: TasAction::DoubleJump { dir: dj_dir },
                    move_dir_xz: dj_dir,
                    look_dir: dir3_from_xz_pitch(post_dir, 0.03),
                    pre_turn_camera: true,
                    reason: "air_dj_corner_redirect",
                };
            }
            // Avoid double-jumping upward while still rising briskly (`vy > 3.0`) after grazing
            // a lintel/wall, which otherwise rockets onto upper doorframe overhangs.
            if speed_xz > 2.5 && vel_turn > AIR_DJ_TURN_RAD && st.vel[1] <= 3.0 {
                let dj_dir = compensate_dj_momentum(ahead.chord_dir_xz, [st.vel[0], st.vel[2]]);
                return SkillDirective {
                    state: SkillState::AirChain,
                    action: TasAction::DoubleJump { dir: dj_dir },
                    move_dir_xz: dj_dir,
                    look_dir,
                    pre_turn_camera: pre_turn,
                    reason: "air_dj_vel_turn",
                };
            }
        }

        // 3. Mid-air AirRoll boost at t_air >= 0.21 s on clear >= 6.5 m straightaways (defer
        //    briefly while rising steeply into a doorway arch so we stay flat below lintels).
        let aligned_with_chord =
            vel_dir.is_none_or(|vd| angle_between_xz(vd, ahead.chord_dir_xz) <= 40.0_f32.to_radians());
        let doorway_rise_guard = ahead.doorway_ahead && st.vel[1] > 5.0;
        if self.t_air_s >= AIR_ROLL_MIN_T_AIR_S
            && ahead.straight_clear_m >= AIR_ROLL_MIN_STRAIGHT_M
            && st.air_roll_ok
            && aligned_with_chord
            && !doorway_rise_guard
            && stop_goal_dist.is_none_or(|d| d >= BJ_STOP_GOAL_GUARD_M)
        {
            let mut roll_dir = ahead.chord_dir_xz;
            if ahead.lateral_err_m.abs() > 0.35 {
                let aim_dist = ahead.straight_clear_m.clamp(5.0, 9.0);
                let ax = ahead.projected_pt[0] + ahead.chord_dir_xz[0] * aim_dist - st.pos[0];
                let az = ahead.projected_pt[2] + ahead.chord_dir_xz[1] * aim_dist - st.pos[2];
                if let Some(centered) = norm_xz([ax, az]) {
                    if angle_between_xz(centered, ahead.chord_dir_xz) <= 18.0_f32.to_radians() {
                        roll_dir = centered;
                    }
                }
            }
            let yaw = yaw_from_xz(roll_dir);
            return SkillDirective {
                state: SkillState::AirChain,
                action: TasAction::AirRoll { yaw },
                move_dir_xz: roll_dir,
                look_dir: dir3_from_xz_pitch(roll_dir, 0.03),
                pre_turn_camera: false,
                reason: "air_roll_straight",
            };
        }

        // 4. Lateral drift correction via DoubleJump (> 1.2 m off centerline) only when NOT
        //    already converging back to the centerline at high AirRoll cruise speed.
        let right_xz = [ahead.chord_dir_xz[1], -ahead.chord_dir_xz[0]];
        let lat_vel = st.vel[0] * right_xz[0] + st.vel[2] * right_xz[1];
        let converging_to_center = ahead.lateral_err_m * lat_vel < -1.5;
        if st.air_jumps > 0
            && ahead.lateral_err_m.abs() > AIR_DJ_LATERAL_ERR_M
            && !converging_to_center
            && st.vel[1] <= 2.0
            && speed_xz >= 3.0
            && speed_xz < 22.0
        {
            return SkillDirective {
                state: SkillState::AirChain,
                action: TasAction::DoubleJump { dir: pursuit_dir },
                move_dir_xz: pursuit_dir,
                look_dir,
                pre_turn_camera: pre_turn,
                reason: "air_dj_lateral_correct",
            };
        }

        // 5. Imminent dead-end wall hit (no DoubleJump left OR approaching a sharp > 60 deg
        //    corner wall <= 5 m at high speed) or fast StopGoal < 10 m -> AimGlide brake.
        let fast_stop_approach =
            stop_goal_dist.is_some_and(|d| d < 10.0) && speed_xz > 8.0;
        let sharp_corner_wall = matches!(
            ahead.next_event,
            CorridorEvent::Corner { angle_rad, dist_m }
                if angle_rad > 60.0_f32.to_radians() && dist_m <= 5.0
        );
        let vel_diverges_hard = vel_dir
            .is_some_and(|vd| angle_between_xz(vd, ahead.chord_dir_xz) > 45.0_f32.to_radians());
        let high_speed_wall_slam = speed_xz > 18.0 && ahead.straight_clear_m < 3.5;
        let vel_wall_hit = (st.air_jumps == 0 || sharp_corner_wall || high_speed_wall_slam)
            && st.vel[1] <= 3.0
            && speed_xz > 12.0
            && (ahead.straight_clear_m < 4.5 || vel_diverges_hard)
            && predicts_air_wall_hit(st, ahead.projected_pt[1], input.geom, input.dynamics);
        if vel_wall_hit || fast_stop_approach {
            let brake_dir = vel_dir
                .map(|vd| [-vd[0], -vd[1]])
                .unwrap_or([-pursuit_dir[0], -pursuit_dir[1]]);
            return SkillDirective {
                state: SkillState::AirChain,
                action: TasAction::AimGlide { dir: brake_dir },
                move_dir_xz: brake_dir,
                look_dir,
                pre_turn_camera: pre_turn,
                reason: if fast_stop_approach {
                    "air_stop_goal_brake"
                } else {
                    "air_wall_brake"
                },
            };
        }

        // 6. Clean momentum-preserving air cruise (no RMB drag).
        SkillDirective {
            state: SkillState::AirChain,
            action: TasAction::Sprint { dir: pursuit_dir },
            move_dir_xz: pursuit_dir,
            look_dir,
            pre_turn_camera: pre_turn,
            reason: "air_cruise",
        }
    }

    fn eval_corner_slide_roll(
        &mut self,
        input: &SkillTickInput<'_>,
        ahead: &AheadWindow,
        live_ceil_h: f32,
        live_clr: f32,
        stop_goal_dist: Option<f32>,
    ) -> SkillDirective {
        let st = input.state;
        let speed_xz = st.speed_xz();
        let move_dir_xz = self.compute_pursuit_dir_xz(st.pos, ahead);
        let (look_dir, pre_turn) = compute_look_and_preturn(ahead, move_dir_xz);

        // 1. Low-vent Slide latch: hold crouch continuously until live_ceil_h >= 2.0 m.
        if self.crouch_latched {
            return SkillDirective {
                state: SkillState::CornerSlideRoll,
                action: TasAction::Slide { dir: move_dir_xz },
                move_dir_xz,
                look_dir,
                pre_turn_camera: pre_turn,
                reason: "low_vent_slide",
            };
        }

        // 2. 0.25 s curb/step auto-hop reflex (knee +0.40 m hits < 1.2 m, chest +1.35 m clear).
        if self.low_speed_s >= CURB_HOP_STALL_S
            && self.curb_hop_cd_s <= 0.0
            && live_ceil_h >= VENT_STAND_CLEAR_CEIL_M
            && detect_curb_step(st.pos, move_dir_xz, input.geom, input.dynamics)
        {
            self.low_speed_s = 0.0;
            self.curb_hop_cd_s = 0.35;
            return SkillDirective {
                state: SkillState::CornerSlideRoll,
                action: TasAction::DoubleJump { dir: move_dir_xz },
                move_dir_xz,
                look_dir,
                pre_turn_camera: pre_turn,
                reason: "curb_step_auto_hop",
            };
        }

        // 3. GroundRoll on aligned moderate clear runs (>= 4.5 m, ceil >= 1.5 m, live clearance >= 0.40 m).
        //    Threads cleanly under low doorway lintels at ~16 m/s without upward bounce, while
        //    centerline alignment prevents sideways ping-pong across narrow corridors.
        let aligned_for_roll = ahead.lateral_err_m.abs() <= 1.5
            && angle_between_xz(move_dir_xz, ahead.chord_dir_xz) <= 38.0_f32.to_radians();
        if ahead.straight_clear_m >= 4.5
            && ahead.min_ceil_h >= 1.5
            && live_ceil_h >= 1.5
            && live_clr >= 0.40
            && aligned_for_roll
            && stop_goal_dist.is_none_or(|d| d >= 6.5)
        {
            return SkillDirective {
                state: SkillState::CornerSlideRoll,
                action: TasAction::GroundRoll { dir: move_dir_xz },
                move_dir_xz,
                look_dir,
                pre_turn_camera: pre_turn,
                reason: "corridor_ground_roll",
            };
        }

        // 4. Fast corner entry Slide.
        let fast_corner = matches!(ahead.next_event, CorridorEvent::Corner { dist_m, .. } if dist_m < 4.5)
            && speed_xz >= 10.5
            && live_clr >= 0.55;
        if fast_corner {
            return SkillDirective {
                state: SkillState::CornerSlideRoll,
                action: TasAction::Slide { dir: move_dir_xz },
                move_dir_xz,
                look_dir,
                pre_turn_camera: pre_turn,
                reason: "corner_entry_slide",
            };
        }

        // 5. Strictly forward Pure-Pursuit Sprint with predictive camera pre-turn.
        SkillDirective {
            state: SkillState::CornerSlideRoll,
            action: TasAction::Sprint { dir: move_dir_xz },
            move_dir_xz,
            look_dir,
            pre_turn_camera: pre_turn,
            reason: "corner_pure_pursuit_sprint",
        }
    }

    /// Computes strictly forward Pure-Pursuit direction along the corridor centerline, preventing
    /// any 180-degree Sprint oscillation against corners, doorways, or curbs.
    fn compute_pursuit_dir_xz(&mut self, pos: [f32; 3], ahead: &AheadWindow) -> [f32; 2] {
        let mut dir = norm_xz_or(
            [ahead.lookahead_pt[0] - pos[0], ahead.lookahead_pt[2] - pos[2]],
            ahead.chord_dir_xz,
        );

        if ahead.dist_to_goal_m > 1.5 {
            let dot_chord = dot2(dir, ahead.chord_dir_xz);
            let dot_post = dot2(dir, ahead.post_corner_dir_xz);
            if dot_chord < 0.0 && dot_post <= 0.1 {
                dir = ahead.chord_dir_xz;
            }
            if self.last_seg_idx == Some(ahead.active_seg_idx)
                && dot2(dir, self.last_move_dir_xz) < -0.5
            {
                dir = ahead.chord_dir_xz;
            }
        }

        self.last_move_dir_xz = dir;
        self.last_seg_idx = Some(ahead.active_seg_idx);
        dir
    }
}

/// Probes live overhead ceiling clearance directly above `pos` via one upward raycast.
pub fn probe_live_ceiling_h(pos: [f32; 3], geom: Option<&Geometry>, fallback: f32) -> f32 {
    let Some(g) = geom else {
        return fallback;
    };
    let start = [pos[0], pos[1] + 0.35, pos[2]];
    let top = [pos[0], pos[1] + 8.0, pos[2]];
    match g.raycast(start, top) {
        Some(t) if t > 1e-3 => 0.35 + (8.0 - 0.35) * t,
        _ => 8.0,
    }
}

fn floor_distance_below(pos: [f32; 3], geom: Option<&Geometry>, corridor_y: f32) -> f32 {
    if let Some(fy) = TasPhysics::find_floor_below(pos, geom, 0.30, 4.0) {
        (pos[1] - fy).max(0.0)
    } else if geom.is_none() {
        (pos[1] - corridor_y).max(0.0)
    } else {
        f32::INFINITY
    }
}

fn predicts_air_wall_hit(
    st: &AgentState,
    corridor_y: f32,
    geom: Option<&Geometry>,
    dynamics: &[DynamicObstacle],
) -> bool {
    if geom.is_none() && dynamics.is_empty() {
        return false;
    }
    // Ballistic 0.35 s forward capsule check under Warframe gravity (`19.6 m/s^2`): avoids
    // linear-tangent false positives against 2.4 m doorway lintels while rising, and clamps
    // slightly above floor so descending cleanly toward open ground never counts as a wall hit.
    const GRAVITY_M_S2: f32 = 19.6;
    const MAX_AIR_BRAKE_PROBE_M: f32 = 8.0;
    let speed_xz = st.vel[0].hypot(st.vel[2]);
    let dt_probe = if speed_xz > 1e-3 {
        AIR_BRAKE_HORIZON_S.min(MAX_AIR_BRAKE_PROBE_M / speed_xz)
    } else {
        AIR_BRAKE_HORIZON_S
    };
    let start_y = st.pos[1].max(corridor_y + 0.50);
    let a = [st.pos[0], start_y, st.pos[2]];
    let dy = (st.vel[1] * dt_probe - 0.5 * GRAVITY_M_S2 * dt_probe * dt_probe).min(0.35);
    let end_y = (start_y + dy).max(corridor_y + 0.50);
    let b = [
        st.pos[0] + st.vel[0] * dt_probe,
        end_y,
        st.pos[2] + st.vel[2] * dt_probe,
    ];
    sweep_corridor_forward(a, b, geom, dynamics).is_some()
}

fn detect_curb_step(
    pos: [f32; 3],
    dir_xz: [f32; 2],
    geom: Option<&Geometry>,
    dynamics: &[DynamicObstacle],
) -> bool {
    let knee_a = [pos[0], pos[1] + 0.40, pos[2]];
    let knee_b = [pos[0] + dir_xz[0] * 1.2, pos[1] + 0.40, pos[2] + dir_xz[1] * 1.2];
    let chest_a = [pos[0], pos[1] + 1.35, pos[2]];
    let chest_b = [pos[0] + dir_xz[0] * 1.5, pos[1] + 1.35, pos[2] + dir_xz[1] * 1.5];

    let hit_ray = |a: [f32; 3], b: [f32; 3]| -> bool {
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
    };

    hit_ray(knee_a, knee_b) && !hit_ray(chest_a, chest_b)
}

fn resolve_stop_goal_dist(
    pos: [f32; 3],
    stop_goal: Option<[f32; 3]>,
    ahead: &AheadWindow,
) -> Option<f32> {
    if let CorridorEvent::StopGoal { dist_m, .. } = ahead.next_event {
        return Some(dist_m);
    }
    stop_goal.map(|sg| d3(pos, sg))
}

fn compute_look_and_preturn(ahead: &AheadWindow, fallback_xz: [f32; 2]) -> ([f32; 3], bool) {
    let corner_turn = angle_between_xz(ahead.chord_dir_xz, ahead.post_corner_dir_xz);
    let corner_dist = match ahead.next_event {
        CorridorEvent::Corner { dist_m, .. } => Some(dist_m),
        _ => None,
    };
    let pre_turn = corner_turn > 20.0_f32.to_radians()
        && corner_dist.map_or(ahead.straight_clear_m <= 13.0, |d| d <= 13.0);
    let target_xz = if pre_turn {
        ahead.post_corner_dir_xz
    } else {
        norm_xz_or(ahead.chord_dir_xz, fallback_xz)
    };
    (dir3_from_xz_pitch(target_xz, 0.03), pre_turn)
}

/// Warframe's DoubleJump preserves ~20% of pre-jump horizontal velocity (`0.20 * vel + 0.80 * v * dir`);
/// cancel the lateral carryover component so 90-deg corner redirects track the post-corner centerline
/// without drifting into the outer hallway wall.
fn compensate_dj_momentum(target_dir: [f32; 2], vel_xz: [f32; 2]) -> [f32; 2] {
    let Some(vd) = norm_xz(vel_xz) else {
        return target_dir;
    };
    let right = [target_dir[1], -target_dir[0]];
    let lat = (vd[0] * right[0] + vd[1] * right[1]).clamp(-1.0, 1.0);
    let cancel = (-0.25 * lat).clamp(-0.35, 0.35);
    norm_xz_or(
        [target_dir[0] + right[0] * cancel, target_dir[1] + right[1] * cancel],
        target_dir,
    )
}

#[inline]
fn yaw_from_xz(dir: [f32; 2]) -> f32 {
    dir[0].atan2(dir[1])
}

#[inline]
fn dir3_from_xz_pitch(dir_xz: [f32; 2], pitch: f32) -> [f32; 3] {
    let d = norm_xz_or(dir_xz, [0.0, 1.0]);
    let (sp, cp) = pitch.clamp(-1.45, 1.45).sin_cos();
    [d[0] * cp, sp, d[1] * cp]
}

#[inline]
fn dot2(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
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

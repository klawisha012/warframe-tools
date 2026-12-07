//! `GuidedClimb`, `GuidedDrop`, and deterministic `HazardRecovery` (`#162`).
//!
//! Implements [`SkillExtension`] semantics (`try_hazard_recovery` + `try_parkour_edge`) so Wave 4
//! composes [`VerticalAndRecoveryController`] directly into [`TacticalSkillExecutor::tick_with_extension`].

use std::collections::{HashMap, HashSet};

use wf_spatial::navmesh::{
    CorridorEdgeKind, IndoorNavMesh, NavMeshQueryBackend, ParkourLinkKind, ParkourLinkSpec,
};
use wf_spatial::physx::{DynamicObstacle, DynamicObstacleKind, Geometry};
use wf_spatial::reachability::ReachabilityTable;
use wf_spatial::{d3, dxz};

use crate::physics::seg_aabb_hit;
use crate::nav_v2::ahead::{norm_xz, norm_xz_or, CorridorEvent};
use crate::nav_v2::executor::{SkillContext, SkillDirective, SkillExtension, SkillState};
use crate::physics::TasPhysics;
use crate::session_hazards::{
    FailureEscalation, FailureReason, HazardDetector, SessionHazard, SessionHazardKind,
    SpatialFailureMemory,
};
use crate::state::TasAction;

/// Horizontal launch-pad tolerance (m) before firing a `GuidedClimb` impulse.
pub const CLIMB_LAUNCH_PAD_TOL_M: f32 = 1.2;
/// Minimum ceiling height (m) for a `Vault` `BulletJump`; lower ceilings fall back to `DoubleJump`.
pub const VAULT_BJ_MIN_CEIL_M: f32 = 2.6;
/// `Vault` `BulletJump` pitch clamp bounds (rad).
pub const VAULT_PITCH_MIN_RAD: f32 = 0.24;
pub const VAULT_PITCH_MAX_RAD: f32 = 0.45;
/// Missed climb attempts before penalizing the off-mesh link in `IndoorNavMesh`.
pub const CLIMB_MAX_MISSES: u8 = 2;
/// Cost multiplier written to `IndoorNavMesh::penalize_link` after 2 misses or pit-blocked drops.
pub const LINK_PENALTY_COST_MULT: f32 = 100.0;

/// Monotonic corridor progress threshold (m) and stall duration (s) for static-pin recovery.
pub const STATIC_PIN_MIN_PROGRESS_M: f32 = 1.5;
pub const STATIC_PIN_STALL_S: f32 = 1.2;
/// Post-recovery cooldown (s) preventing chained recovery bursts.
pub const STATIC_RECOVERY_COOLDOWN_S: f32 = 1.5;
/// Target single-step separation distance (m) for deterministic static-pin recovery.
pub const STATIC_RECOVERY_STEP_M: f32 = 2.0;

const CLIMB_ENGAGE_DIST_M: f32 = 3.0;
const VAULT_ENGAGE_DIST_M: f32 = 2.8;
const CLIMB_APPROACH_TIMEOUT_S: f32 = 2.0;
const GRAVITY_M_S2: f32 = 19.6;
const CLIMB_OVERSHOOT_BRAKE_M: f32 = 1.5;
const CLIMB_SHORT_ASSIST_M: f32 = 0.6;

/// Read-only world context handed alongside [`SkillContext`] on each 60 Hz tick.
#[derive(Clone, Copy, Default)]
pub struct VerticalRecoveryContext<'a> {
    /// Current monotonic mission time (s) for hazard expiry and cooldown tracking.
    pub now_s: f32,
    /// Optional baked `IndoorNavMesh` for `link_meta(uid)` lookup and 2-miss `penalize_link`.
    pub navmesh: Option<&'a IndoorNavMesh>,
    /// Optional online `HazardDetector` (`contains_updraft`, `to_pit_aabbs`, `active_hazards`).
    pub hazards: Option<&'a HazardDetector>,
    /// Optional `ReachabilityTable` (defaults to `ReachabilityTable::default_calibrated()`).
    pub reach: Option<&'a ReachabilityTable>,
    /// True while `[X]` interact / console hack is active (exempts static-pin timer).
    pub interact_active: bool,
    /// True while waiting `< 1.2 s` for a sliding door to open (exempts static-pin timer).
    pub waiting_for_opening_door: bool,
}

/// Latched control signals surfaced to the Wave 4 coordinator (`GoalRouter` / `MissionDirector`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VerticalRecoverySignals {
    /// Request `GoalRouter` to re-query the corridor from the current/open position.
    pub request_replan: bool,
    /// Request escalation to a nearby console/pressure plate or alternate door for a `LockedDoor`.
    pub needs_door_console_escalation: bool,
    /// Center of the nearby blocking `LockedDoor`, when `needs_door_console_escalation` is set.
    pub locked_door_center: Option<[f32; 3]>,
    /// Off-mesh link ID penalized via `IndoorNavMesh::penalize_link`.
    pub penalized_link_id: Option<u32>,
    /// Consecutive local failure cluster hit count (`1` = suppress parkour, `>= 2` = detour box).
    pub failure_hit_count: u8,
}

#[derive(Clone, Copy, Debug)]
struct ActiveClimb {
    spec: ParkourLinkSpec,
    launched: bool,
    left_ground: bool,
    started_grounded: bool,
    local_misses: u8,
    approach_s: f32,
    air_s: f32,
}

#[derive(Clone, Copy, Debug)]
struct ActiveDrop {
    spec: ParkourLinkSpec,
    lower_exit_dir_xz: [f32; 2],
    elapsed_s: f32,
}

#[derive(Clone, Copy, Debug)]
struct ActiveStaticRecovery {
    origin: [f32; 3],
    dir_xz: [f32; 2],
    elapsed_s: f32,
    use_slide: bool,
    failure_hit_count: u8,
}

/// Stateful controller owning `GuidedClimb`, `GuidedDrop`, and deterministic `HazardRecovery`.
#[derive(Clone, Debug, Default)]
pub struct VerticalAndRecoveryController {
    signals: VerticalRecoverySignals,
    internal_now_s: f32,
    active_climb: Option<ActiveClimb>,
    active_drop: Option<ActiveDrop>,
    last_completed_link: Option<(u32, f32)>,
    active_updraft_exit: Option<(u32, [f32; 2])>,
    active_static_recovery: Option<ActiveStaticRecovery>,
    pin_anchor: Option<([f32; 3], f32)>,
    pin_elapsed_s: f32,
    door_wait_s: f32,
    climb_misses: HashMap<u32, u8>,
    penalized_links: HashSet<u32>,
    recovery_cooldown_s: f32,
    static_recovery_count: u32,
    failure_memory: SpatialFailureMemory,
}

/// Per-tick [`SkillExtension`] adapter binding [`VerticalAndRecoveryController`] to
/// [`VerticalRecoveryContext`] for [`crate::nav_v2::TacticalSkillExecutor::tick_with_extension`].
pub struct VerticalRecoveryExtension<'a> {
    pub controller: &'a mut VerticalAndRecoveryController,
    pub env: VerticalRecoveryContext<'a>,
}

impl SkillExtension for VerticalRecoveryExtension<'_> {
    fn try_hazard_recovery(&mut self, ctx: &SkillContext<'_>) -> Option<SkillDirective> {
        self.controller.try_hazard_recovery(ctx, &self.env)
    }

    fn try_parkour_edge(&mut self, ctx: &SkillContext<'_>) -> Option<SkillDirective> {
        self.controller.try_parkour_edge(ctx, &self.env)
    }
}

impl SkillExtension for VerticalAndRecoveryController {
    fn try_hazard_recovery(&mut self, ctx: &SkillContext<'_>) -> Option<SkillDirective> {
        let dt = sanitize_dt(ctx.input.dt_s);
        self.internal_now_s += dt;
        let env = VerticalRecoveryContext {
            now_s: self.internal_now_s,
            ..VerticalRecoveryContext::default()
        };
        VerticalAndRecoveryController::try_hazard_recovery(self, ctx, &env)
    }

    fn try_parkour_edge(&mut self, ctx: &SkillContext<'_>) -> Option<SkillDirective> {
        let env = VerticalRecoveryContext {
            now_s: self.internal_now_s,
            ..VerticalRecoveryContext::default()
        };
        VerticalAndRecoveryController::try_parkour_edge(self, ctx, &env)
    }
}

impl VerticalAndRecoveryController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Drops any latched climb/drop when the corridor is rebuilt so we never backtrack toward
    /// a launch pad belonging to an obsolete route.
    pub fn clear_active_parkour(&mut self) {
        self.active_climb = None;
        self.active_drop = None;
    }

    /// Binds this controller with per-tick world context for `TacticalSkillExecutor::tick_with_extension`.
    pub fn as_extension<'a>(
        &'a mut self,
        env: VerticalRecoveryContext<'a>,
    ) -> VerticalRecoveryExtension<'a> {
        VerticalRecoveryExtension {
            controller: self,
            env,
        }
    }

    pub fn signals(&self) -> VerticalRecoverySignals {
        self.signals
    }

    pub fn take_signals(&mut self) -> VerticalRecoverySignals {
        std::mem::take(&mut self.signals)
    }

    pub fn clear_signals(&mut self) {
        self.signals = VerticalRecoverySignals::default();
    }

    pub fn request_replan(&self) -> bool {
        self.signals.request_replan
    }

    pub fn needs_door_console_escalation(&self) -> bool {
        self.signals.needs_door_console_escalation
    }

    pub fn active_climb_link_id(&self) -> Option<u32> {
        self.active_climb.map(|c| c.spec.user_id)
    }

    pub fn climb_miss_count(&self, link_user_id: u32) -> u8 {
        self.climb_misses.get(&link_user_id).copied().unwrap_or(0)
    }

    pub fn is_link_penalized(&self, link_user_id: u32) -> bool {
        self.penalized_links.contains(&link_user_id)
    }

    pub fn recovery_cooldown_remaining_s(&self) -> f32 {
        self.recovery_cooldown_s
    }

    pub fn static_recovery_count(&self) -> u32 {
        self.static_recovery_count
    }

    pub fn failure_memory(&self) -> &SpatialFailureMemory {
        &self.failure_memory
    }

    pub fn failure_memory_mut(&mut self) -> &mut SpatialFailureMemory {
        &mut self.failure_memory
    }

    pub fn try_hazard_recovery(
        &mut self,
        ctx: &SkillContext<'_>,
        env: &VerticalRecoveryContext<'_>,
    ) -> Option<SkillDirective> {
        let st = ctx.input.state;
        let dt = sanitize_dt(ctx.input.dt_s);
        self.recovery_cooldown_s = (self.recovery_cooldown_s - dt).max(0.0);

        // 1. Updraft column exit: single lateral AirRoll (if available) or lateral air-steer
        //    outside `h.radius_m + 1.0`, zero vertical oscillation. Only engage while actually
        //    airborne and lifted (`!st.grounded && st.vel[1] > 1.5`) so walking on solid floor
        //    never ping-pongs against a nearby shaft boundary.
        if !st.grounded && st.vel[1] > 1.5 {
            if let Some(updraft) = env
                .hazards
                .and_then(|hd| hd.contains_updraft(st.pos, env.now_s))
            {
                self.active_climb = None;
                self.active_drop = None;
                self.active_static_recovery = None;
                self.reset_pin_tracker();
                let goal_dir = norm_xz_or(
                    [
                        ctx.ahead.lookahead_pt[0] - st.pos[0],
                        ctx.ahead.lookahead_pt[2] - st.pos[2],
                    ],
                    ctx.ahead.chord_dir_xz,
                );
                let exit_dir = self.resolve_updraft_exit_dir(
                    updraft,
                    st.pos,
                    goal_dir,
                    ctx.input.geom,
                    ctx.input.dynamics,
                );
                if st.air_roll_ok {
                    return Some(SkillDirective {
                        state: SkillState::HazardRecovery,
                        action: TasAction::AirRoll {
                            yaw: yaw_from_xz(exit_dir),
                        },
                        move_dir_xz: exit_dir,
                        look_dir: dir3_from_xz_pitch(exit_dir, 0.0),
                        pre_turn_camera: false,
                        reason: "hazard_updraft_air_roll_exit",
                    });
                }
                return Some(SkillDirective {
                    state: SkillState::HazardRecovery,
                    action: TasAction::Sprint { dir: exit_dir },
                    move_dir_xz: exit_dir,
                    look_dir: dir3_from_xz_pitch(exit_dir, 0.0),
                    pre_turn_camera: false,
                    reason: "hazard_updraft_lateral_steer",
                });
            }
        }
        self.active_updraft_exit = None;

        // 2. Nearby blocking LockedDoor: flag replan + console escalation instead of wall-banging.
        if let Some(door) = find_blocking_locked_door(ctx, env) {
            self.active_static_recovery = None;
            self.reset_pin_tracker();
            self.signals.request_replan = true;
            self.signals.needs_door_console_escalation = true;
            self.signals.locked_door_center = Some(door.center);
            let away = norm_xz_or(
                [st.pos[0] - door.center[0], st.pos[2] - door.center[2]],
                [-ctx.ahead.chord_dir_xz[0], -ctx.ahead.chord_dir_xz[1]],
            );
            let move_dir = if dxz(st.pos, door.center) < 1.8 {
                away
            } else {
                [0.0, 0.0]
            };
            return Some(SkillDirective {
                state: SkillState::HazardRecovery,
                action: TasAction::Sprint { dir: move_dir },
                move_dir_xz: move_dir,
                look_dir: dir3_from_xz_pitch(away, 0.0),
                pre_turn_camera: false,
                reason: "hazard_locked_door_escalate",
            });
        }

        // 3. Continue an active single-step static-pin recovery until ~2.0 m separation or 0.35 s,
        //    then enforce 1.5 s post-recovery cooldown and flag `request_replan = true`.
        if let Some(mut rec) = self.active_static_recovery {
            rec.elapsed_s += dt;
            if dxz(st.pos, rec.origin) >= STATIC_RECOVERY_STEP_M - 0.15 || rec.elapsed_s >= 0.35 {
                self.active_static_recovery = None;
                self.recovery_cooldown_s = STATIC_RECOVERY_COOLDOWN_S;
                self.reset_pin_tracker();
                self.static_recovery_count = self.static_recovery_count.saturating_add(1);
                self.signals.request_replan = true;
                self.signals.failure_hit_count =
                    self.signals.failure_hit_count.max(rec.failure_hit_count);
                return None;
            }
            self.active_static_recovery = Some(rec);
            return Some(static_recovery_directive(st, &rec));
        }

        // 4. Deterministic static-pin detection (< 1.5 m monotonic corridor progress for >= 1.2 s),
        //    exempt during cooldown, [X] interact, StopGoal proximity, or opening door < 1.2 s.
        let near_door = door_leaf_ahead(st.pos, ctx.ahead.chord_dir_xz, ctx.input.dynamics);
        if near_door {
            self.door_wait_s += dt;
        } else {
            self.door_wait_s = 0.0;
        }
        let at_stop_goal = ctx.input.stop_goal.is_some_and(|sg| d3(st.pos, sg) <= 2.5)
            || matches!(ctx.ahead.next_event, CorridorEvent::StopGoal { dist_m, .. } if dist_m <= 2.5);
        let opening_door_exempt =
            env.waiting_for_opening_door || (near_door && self.door_wait_s < STATIC_PIN_STALL_S);

        // Only exempt horizontal high-speed flight; never reset StaticPin on vertical hops in place
        // (`curb_step_auto_hop` / `air_dj_lateral_correct` bouncing at speed_xz ~ 0 against a wall).
        let active_air_motion = !st.grounded && st.speed_xz() >= 8.0;
        if self.recovery_cooldown_s > 0.0
            || env.interact_active
            || at_stop_goal
            || opening_door_exempt
            || active_air_motion
        {
            self.reset_pin_tracker();
            return None;
        }

        if let Some((anchor_pos, mut anchor_goal_dist)) = self.pin_anchor {
            let moved_3d = d3(st.pos, anchor_pos);
            if (ctx.ahead.dist_to_goal_m - anchor_goal_dist).abs() > 8.0
                && moved_3d < STATIC_PIN_MIN_PROGRESS_M
            {
                anchor_goal_dist = ctx.ahead.dist_to_goal_m;
                self.pin_anchor = Some((anchor_pos, anchor_goal_dist));
            }
            let goal_progress = anchor_goal_dist - ctx.ahead.dist_to_goal_m;
            let made_progress = if ctx.ahead.dist_to_goal_m > STATIC_PIN_MIN_PROGRESS_M {
                goal_progress >= STATIC_PIN_MIN_PROGRESS_M
            } else {
                moved_3d >= STATIC_PIN_MIN_PROGRESS_M
            };
            if made_progress {
                self.pin_anchor = Some((st.pos, ctx.ahead.dist_to_goal_m));
                self.pin_elapsed_s = 0.0;
            } else {
                self.pin_elapsed_s += dt;
            }
        } else {
            self.pin_anchor = Some((st.pos, ctx.ahead.dist_to_goal_m));
            self.pin_elapsed_s = dt;
        }

        if self.pin_elapsed_s + 1e-4 >= STATIC_PIN_STALL_S {
            let failure_hit_count = match self.failure_memory.record_failure(
                st.pos,
                FailureReason::StaticPin,
                env.now_s,
            ) {
                FailureEscalation::SuppressParkour { .. } => 1,
                FailureEscalation::StampDetourBox { hit_count, .. } => hit_count,
            };
            self.signals.failure_hit_count = self.signals.failure_hit_count.max(failure_hit_count);
            let dir_xz = compute_wall_separation_dir_xz(
                st.pos,
                ctx.live_ceil_h,
                ctx.ahead.chord_dir_xz,
                ctx.input.geom,
                ctx.input.dynamics,
                env.hazards,
            );
            let rec = ActiveStaticRecovery {
                origin: st.pos,
                dir_xz,
                elapsed_s: 0.0,
                use_slide: ctx.crouch_latched || ctx.live_ceil_h < 1.85,
                failure_hit_count,
            };
            self.active_climb = None;
            self.active_drop = None;
            self.active_static_recovery = Some(rec);
            self.reset_pin_tracker();
            return Some(static_recovery_directive(st, &rec));
        }

        None
    }

    fn reset_pin_tracker(&mut self) {
        self.pin_anchor = None;
        self.pin_elapsed_s = 0.0;
    }

    fn resolve_updraft_exit_dir(
        &mut self,
        h: &SessionHazard,
        pos: [f32; 3],
        goal_dir: [f32; 2],
        geom: Option<&Geometry>,
        dynamics: &[DynamicObstacle],
    ) -> [f32; 2] {
        let exit_r = h.radius_m + 1.0;
        let is_new_entry = self.active_updraft_exit.is_none_or(|(id, _)| id != h.id);
        if is_new_entry {
            self.signals.request_replan = true;
        }

        // Keep latched lateral direction while it remains clear outside `h.radius_m + 1.0`.
        if let Some((id, latched)) = self.active_updraft_exit {
            if id == h.id {
                let t_out = ray_exit_dist_xz(pos, h.center, exit_r, latched);
                let clear = horizontal_ray_clear_m(pos, latched, t_out + 1.0, geom, dynamics);
                if clear >= t_out {
                    return latched;
                }
            }
        }

        let mut best_dir = goal_dir;
        let mut best_score = f32::NEG_INFINITY;
        for k in 0..8 {
            let ang = k as f32 * std::f32::consts::FRAC_PI_4;
            let (s, c) = ang.sin_cos();
            let d = norm_xz_or(
                [goal_dir[0] * c - goal_dir[1] * s, goal_dir[0] * s + goal_dir[1] * c],
                goal_dir,
            );
            let t_out = ray_exit_dist_xz(pos, h.center, exit_r, d);
            let probe_len = (t_out + 1.5).max(6.0);
            let clear_m = horizontal_ray_clear_m(pos, d, probe_len, geom, dynamics);
            let exits_column = clear_m >= t_out;
            let goal_dot = d[0] * goal_dir[0] + d[1] * goal_dir[1];
            let step = clear_m.min(t_out);
            let away_r = ((pos[0] + d[0] * step) - h.center[0])
                .hypot((pos[2] + d[1] * step) - h.center[2]);
            let score = if exits_column { 100.0 } else { 0.0 }
                + clear_m.min(probe_len) * 2.0
                + goal_dot * 4.0
                - t_out * 0.5
                + away_r * 0.5;
            if score > best_score {
                best_score = score;
                best_dir = d;
            }
        }
        self.active_updraft_exit = Some((h.id, best_dir));
        best_dir
    }

    pub fn try_parkour_edge(
        &mut self,
        ctx: &SkillContext<'_>,
        env: &VerticalRecoveryContext<'_>,
    ) -> Option<SkillDirective> {
        let st = ctx.input.state;
        let dt = sanitize_dt(ctx.input.dt_s);

        // Maintain, complete, or penalize any latched climb link first.
        if let Some(mut active) = self.active_climb {
            if !st.grounded {
                active.air_s += dt;
                if active.launched || !active.started_grounded {
                    active.left_ground = true;
                }
                let link_dir = norm_xz_or(
                    [
                        active.spec.end[0] - active.spec.start[0],
                        active.spec.end[2] - active.spec.start[2],
                    ],
                    ctx.ahead.chord_dir_xz,
                );
                let along = (st.pos[0] - active.spec.start[0]) * link_dir[0]
                    + (st.pos[2] - active.spec.start[2]) * link_dir[1];
                // Already cleared past the far landing pad while airborne at/above landing height:
                // hand back to AirChain immediately so high-speed parkour never stalls in climb steer.
                let cleared_airborne = (!active.launched && along >= active.spec.dxz + 1.0)
                    || (along >= active.spec.dxz + 4.0 && ctx.ahead.dist_to_goal_m > 6.0);
                if active.left_ground && cleared_airborne && st.pos[1] >= active.spec.end[1] - 0.5
                {
                    if active.spec.user_id != 0 {
                        self.last_completed_link = Some((active.spec.user_id, env.now_s));
                    }
                    self.active_climb = None;
                    return None;
                }
                let max_air_s = if is_wall_hop_climb(&active.spec) {
                    6.5
                } else {
                    2.6
                };
                if active.air_s >= max_air_s {
                    self.active_climb = None;
                    return None;
                }
            }
            if is_climb_complete(st.pos, st.grounded, &active) {
                if active.spec.user_id != 0 {
                    self.last_completed_link = Some((active.spec.user_id, env.now_s));
                }
                self.active_climb = None;
                return None;
            }
            if st.grounded && active.left_ground && is_climb_missed(st.pos, &active) {
                let uid = active.spec.user_id;
                let misses = if uid != 0 {
                    let entry = self.climb_misses.entry(uid).or_insert(0);
                    *entry = entry.saturating_add(1);
                    *entry
                } else {
                    active.local_misses = active.local_misses.saturating_add(1);
                    active.local_misses
                };
                active.launched = false;
                active.left_ground = false;
                active.started_grounded = true;
                active.approach_s = 0.0;
                active.air_s = 0.0;
                if misses >= CLIMB_MAX_MISSES {
                    if uid != 0 {
                        if let Some(nav) = env.navmesh {
                            nav.penalize_link(uid, LINK_PENALTY_COST_MULT);
                        }
                        self.penalized_links.insert(uid);
                        self.signals.penalized_link_id = Some(uid);
                    }
                    self.signals.request_replan = true;
                    self.active_climb = None;
                    return None;
                }
                self.active_climb = Some(active);
                let to_start = norm_xz_or(
                    [active.spec.start[0] - st.pos[0], active.spec.start[2] - st.pos[2]],
                    ctx.ahead.chord_dir_xz,
                );
                let to_end = norm_xz_or(
                    [active.spec.end[0] - st.pos[0], active.spec.end[2] - st.pos[2]],
                    ctx.ahead.chord_dir_xz,
                );
                return Some(SkillDirective {
                    state: SkillState::GuidedClimb,
                    action: TasAction::Sprint { dir: to_start },
                    move_dir_xz: to_start,
                    look_dir: dir3_from_xz_pitch(to_end, 0.35),
                    pre_turn_camera: true,
                    reason: "guided_climb_miss_retry_reset",
                });
            }
            if st.grounded {
                active.approach_s += dt;
                active.air_s = 0.0;
                let end_still_on_path = ctx
                    .input
                    .path
                    .pts
                    .iter()
                    .skip(ctx.ahead.active_seg_idx)
                    .any(|&p| d3(p, active.spec.end) <= 4.5);
                if (!end_still_on_path && active.spec.user_id != 0)
                    || active.approach_s >= CLIMB_APPROACH_TIMEOUT_S
                    || (dxz(st.pos, active.spec.start) > 6.5 && dxz(st.pos, active.spec.end) > 6.5)
                {
                    if active.approach_s >= CLIMB_APPROACH_TIMEOUT_S && active.spec.user_id != 0 {
                        let entry = self.climb_misses.entry(active.spec.user_id).or_insert(0);
                        *entry = entry.saturating_add(1);
                        if *entry >= CLIMB_MAX_MISSES {
                            if let Some(nav) = env.navmesh {
                                nav.penalize_link(active.spec.user_id, LINK_PENALTY_COST_MULT);
                            }
                            self.penalized_links.insert(active.spec.user_id);
                            self.signals.penalized_link_id = Some(active.spec.user_id);
                            self.signals.request_replan = true;
                        }
                    }
                    self.active_climb = None;
                } else {
                    self.active_climb = Some(active);
                }
            } else {
                active.approach_s = 0.0;
                self.active_climb = Some(active);
            }
        }

        // Maintain or finish any latched GuidedDrop first if active.
        if let Some(mut drop) = self.active_drop {
            drop.elapsed_s += dt;
            if st.grounded && st.pos[1] <= drop.spec.end[1] + 0.8 {
                if drop.spec.user_id != 0 {
                    self.last_completed_link = Some((drop.spec.user_id, env.now_s));
                }
                self.active_drop = None;
                return None;
            }
            let drop_end_on_path = ctx
                .input
                .path
                .pts
                .iter()
                .skip(ctx.ahead.active_seg_idx)
                .any(|&p| d3(p, drop.spec.end) <= 5.5);
            if (st.grounded && drop.elapsed_s >= 2.2)
                || (!st.grounded && drop.elapsed_s >= 3.2)
                || (drop.spec.user_id != 0
                    && !drop_end_on_path
                    && dxz(st.pos, drop.spec.start) > 4.5)
            {
                self.active_drop = None;
                return None;
            }
            if st.grounded && landing_hits_respawn_pit(drop.spec.start, drop.spec.end, env.hazards) {
                return Some(self.abort_drop_into_pit(drop.spec, st.pos, ctx.ahead.chord_dir_xz, env));
            }
            self.active_drop = Some(drop);
            return Some(step_guided_drop(ctx, &drop));
        }

        if self.active_climb.is_none() {
            if let Some((spec, seg_idx)) = self.detect_parkour_edge(ctx, env) {
                let recently_completed = spec.user_id != 0
                    && self
                        .last_completed_link
                        .is_some_and(|(id, t)| id == spec.user_id && (env.now_s - t).abs() < 1.5);
                if recently_completed {
                    return None;
                }
                // Never latch a ParkourEdge when far off its launch floor (e.g. after overshooting
                // onto a decorative catwalk +13 m above `spec.start`): let normal locomotion drop
                // back to the corridor instead of walking into a railing trying to reach `start`.
                if dxz(st.pos, spec.start) > 5.0 || (st.pos[1] - spec.start[1]).abs() > 3.5 {
                    return None;
                }
                if spec.kind == ParkourLinkKind::Drop {
                    // Never hijack a rising high-speed BulletJump+AirRoll arc before reaching the drop lip.
                    if !st.grounded && st.speed_xz() >= 18.0 && st.vel[1] > 2.0 {
                        return None;
                    }
                    if landing_hits_respawn_pit(spec.start, spec.end, env.hazards) {
                        return Some(self.abort_drop_into_pit(
                            spec,
                            st.pos,
                            ctx.ahead.chord_dir_xz,
                            env,
                        ));
                    }
                    let lower_exit_dir_xz = resolve_lower_exit_dir(ctx, &spec, seg_idx);
                    let drop = ActiveDrop {
                        spec,
                        lower_exit_dir_xz,
                        elapsed_s: 0.0,
                    };
                    self.active_drop = Some(drop);
                    return Some(step_guided_drop(ctx, &drop));
                }
                // Already flying fast over a flat Vault/GapLeap at/above landing height -> stay in AirChain.
                let already_flying_over = !st.grounded
                    && st.speed_xz() >= 10.0
                    && spec.dy <= 1.2
                    && st.pos[1] >= spec.end[1] - 0.3
                    && matches!(spec.kind, ParkourLinkKind::Vault | ParkourLinkKind::GapLeap);
                // Already standing on the landing pad of a synthesized/completed link.
                let already_on_landing = st.grounded
                    && st.pos[1] >= spec.end[1] - 0.5
                    && dxz(st.pos, spec.end) <= 2.2
                    && dxz(st.pos, spec.end) < dxz(st.pos, spec.start);
                if already_flying_over || already_on_landing {
                    return None;
                }
                self.active_climb = Some(ActiveClimb {
                    spec,
                    launched: false,
                    left_ground: !st.grounded,
                    started_grounded: st.grounded,
                    local_misses: 0,
                    approach_s: 0.0,
                    air_s: 0.0,
                });
            }
        }

        if let Some(mut active) = self.active_climb {
            let reach = env
                .reach
                .unwrap_or_else(|| ReachabilityTable::default_calibrated());
            let dir = step_guided_climb(ctx, &mut active, reach);
            self.active_climb = Some(active);
            return Some(dir);
        }

        None
    }

    fn is_penalized(&self, uid: u32, env: &VerticalRecoveryContext<'_>) -> bool {
        uid != 0
            && (self.penalized_links.contains(&uid)
                || env.navmesh.is_some_and(|n| n.link_penalty(uid) >= 50.0))
    }

    fn abort_drop_into_pit(
        &mut self,
        spec: ParkourLinkSpec,
        pos: [f32; 3],
        chord_xz: [f32; 2],
        env: &VerticalRecoveryContext<'_>,
    ) -> SkillDirective {
        self.active_drop = None;
        if spec.user_id != 0 {
            if let Some(nav) = env.navmesh {
                nav.penalize_link(spec.user_id, LINK_PENALTY_COST_MULT);
            }
            self.penalized_links.insert(spec.user_id);
            self.signals.penalized_link_id = Some(spec.user_id);
        }
        self.signals.request_replan = true;
        let away = norm_xz_or(
            [pos[0] - spec.end[0], pos[2] - spec.end[2]],
            [-chord_xz[0], -chord_xz[1]],
        );
        SkillDirective {
            state: SkillState::GuidedDrop,
            action: TasAction::Sprint { dir: [0.0, 0.0] },
            move_dir_xz: [0.0, 0.0],
            look_dir: dir3_from_xz_pitch(away, 0.0),
            pre_turn_camera: false,
            reason: "guided_drop_pit_abort",
        }
    }

    fn detect_parkour_edge(
        &self,
        ctx: &SkillContext<'_>,
        env: &VerticalRecoveryContext<'_>,
    ) -> Option<(ParkourLinkSpec, Option<usize>)> {
        let st = ctx.input.state;
        let reach = env
            .reach
            .unwrap_or_else(|| ReachabilityTable::default_calibrated());

        // 1. Corridor-annotated ParkourEdge from AheadWindow / active segment.
        if let Some((kind, uid, seg_idx)) = find_upcoming_parkour_segment(ctx) {
            if let Some(u) = uid {
                if self.is_penalized(u, env) {
                    return None;
                }
                if let Some(spec) = env.navmesh.and_then(|n| n.link_meta(u)) {
                    return Some((spec, Some(seg_idx)));
                }
            }
            return synthesize_link_from_segment(ctx, seg_idx, kind, uid.unwrap_or(0), reach)
                .map(|s| (s, Some(seg_idx)));
        }

        // 2. Live PopUpBarrier directly blocking a grounded Walk segment (< 2.5 m ahead).
        if st.grounded {
            if let Some(spec) = detect_popup_barrier_vault(
                st.pos,
                ctx.ahead.chord_dir_xz,
                ctx.live_ceil_h,
                ctx.input.dynamics,
            ) {
                return Some((spec, None));
            }
        }

        None
    }
}

fn find_upcoming_parkour_segment(
    ctx: &SkillContext<'_>,
) -> Option<(ParkourLinkKind, Option<u32>, usize)> {
    let path = ctx.input.path;
    let active_seg = ctx.ahead.active_seg_idx;

    if let Some(seg) = path.segments.get(active_seg) {
        if let CorridorEdgeKind::Parkour(kind) = seg.edge_kind {
            return Some((kind, seg.link_user_id.or(ctx.ahead.active_link_id), active_seg));
        }
    }

    if let CorridorEvent::ParkourEdge {
        kind,
        dist_m,
        link_user_id,
    } = ctx.ahead.next_event
    {
        let engage_m = match kind {
            ParkourLinkKind::Vault | ParkourLinkKind::Drop => VAULT_ENGAGE_DIST_M,
            _ => CLIMB_ENGAGE_DIST_M,
        };
        if dist_m <= engage_m {
            let seg_idx = (active_seg..path.pts.len().saturating_sub(1))
                .find(|&i| {
                    path.segments.get(i).is_some_and(|s| {
                        matches!(s.edge_kind, CorridorEdgeKind::Parkour(k) if k == kind)
                            && (link_user_id.is_none() || s.link_user_id == link_user_id)
                    })
                })
                .unwrap_or(active_seg);
            return Some((kind, link_user_id, seg_idx));
        }
    }

    None
}

fn synthesize_link_from_segment(
    ctx: &SkillContext<'_>,
    seg_idx: usize,
    kind: ParkourLinkKind,
    user_id: u32,
    reach: &ReachabilityTable,
) -> Option<ParkourLinkSpec> {
    let path = ctx.input.path;
    if seg_idx + 1 >= path.pts.len() {
        return None;
    }
    let start = path.pts[seg_idx];
    let end = path.pts[seg_idx + 1];
    let dy = end[1] - start[1];
    let horiz = dxz(start, end);
    let ceil_h = path
        .segments
        .get(seg_idx)
        .map_or(ctx.live_ceil_h, |s| s.ceiling_h_m);
    let apex_y_m = if kind == ParkourLinkKind::Vault {
        dy.max(0.0) + 1.85
    } else {
        dy.max(0.0) + 0.55
    };
    let launch_pitch_rad = if kind == ParkourLinkKind::Vault {
        let vy_needed = (2.0 * 19.6 * apex_y_m.max(0.8)).sqrt();
        let min_ballistic = ((vy_needed - 5.2) / 9.0).clamp(0.0, 1.0).asin();
        reach
            .best_pitch_for(dy, horiz, (apex_y_m - dy).max(0.45))
            .unwrap_or(min_ballistic)
            .max(min_ballistic)
            .clamp(VAULT_PITCH_MIN_RAD, VAULT_PITCH_MAX_RAD)
    } else {
        reach
            .best_pitch_for(dy, horiz, (apex_y_m - dy).max(0.45))
            .or_else(|| reach.best_pitch_for(dy, horiz, 0.0))
            .unwrap_or_else(|| dy.max(0.5).atan2(horiz.max(0.5)).clamp(0.24, 1.45))
    };
    Some(ParkourLinkSpec {
        start,
        end,
        dy,
        dxz: horiz,
        kind,
        bidirectional: false,
        user_id,
        apex_y_m,
        ceiling_h_m: ceil_h,
        launch_pitch_rad,
        wall_pos: None,
        wall_normal_xz: None,
    })
}

fn detect_popup_barrier_vault(
    pos: [f32; 3],
    chord_xz: [f32; 2],
    live_ceil_h: f32,
    dynamics: &[DynamicObstacle],
) -> Option<ParkourLinkSpec> {
    let ray_a = [pos[0], pos[1] + 0.45, pos[2]];
    let ray_b = [pos[0] + chord_xz[0] * 2.5, pos[1] + 0.45, pos[2] + chord_xz[1] * 2.5];

    let mut best: Option<(f32, &DynamicObstacle)> = None;
    for obs in dynamics {
        if obs.kind != DynamicObstacleKind::PopUpBarrier || !obs.has_valid_bounds() {
            continue;
        }
        let h = obs.hi[1] - pos[1];
        if !(0.45..=2.5).contains(&h) {
            continue;
        }
        let lo = [obs.lo[0] - 0.35, obs.lo[1], obs.lo[2] - 0.35];
        let hi = [obs.hi[0] + 0.35, obs.hi[1], obs.hi[2] + 0.35];
        if let Some(t) = seg_aabb_hit(ray_a, ray_b, lo, hi) {
            if best.is_none_or(|(bt, _)| t < bt) {
                best = Some((t, obs));
            }
        }
    }

    let (t_hit, obs) = best?;
    let hit_dist = t_hit * 2.5;
    let thickness = ((obs.hi[0] - obs.lo[0]).abs() * chord_xz[0].abs()
        + (obs.hi[2] - obs.lo[2]).abs() * chord_xz[1].abs())
    .clamp(0.4, 2.0);
    let cross_dist = hit_dist + thickness + 1.2;
    let end = [
        pos[0] + chord_xz[0] * cross_dist,
        pos[1],
        pos[2] + chord_xz[1] * cross_dist,
    ];
    let bar_h = (obs.hi[1] - pos[1]).max(0.8);
    Some(ParkourLinkSpec {
        start: pos,
        end,
        dy: 0.0,
        dxz: cross_dist,
        kind: ParkourLinkKind::Vault,
        bidirectional: false,
        user_id: 0,
        apex_y_m: bar_h + 0.45,
        ceiling_h_m: live_ceil_h,
        launch_pitch_rad: (0.24 + bar_h * 0.12).clamp(VAULT_PITCH_MIN_RAD, VAULT_PITCH_MAX_RAD),
        wall_pos: None,
        wall_normal_xz: None,
    })
}

fn is_climb_complete(pos: [f32; 3], grounded: bool, active: &ActiveClimb) -> bool {
    if !grounded {
        return false;
    }
    let spec = &active.spec;
    let dir = norm_xz_or(
        [spec.end[0] - spec.start[0], spec.end[2] - spec.start[2]],
        [0.0, 1.0],
    );
    let along = (pos[0] - spec.start[0]) * dir[0] + (pos[2] - spec.start[2]) * dir[1];
    let past_landing = along >= (spec.dxz - 0.5).max(1.0) && dxz(pos, spec.end) <= 12.0;
    match spec.kind {
        ParkourLinkKind::Vault | ParkourLinkKind::GapLeap => {
            if !active.left_ground {
                return false;
            }
            pos[1] >= spec.end[1] - 0.8 && (dxz(pos, spec.end) <= 2.5 || past_landing)
        }
        _ => {
            let needs_air = spec.dy <= 1.2;
            (!needs_air || active.left_ground)
                && pos[1] >= spec.end[1] - 0.8
                && (dxz(pos, spec.end) <= 3.5 || past_landing)
        }
    }
}

fn is_climb_missed(pos: [f32; 3], active: &ActiveClimb) -> bool {
    let spec = &active.spec;
    if spec.dy > 1.2 {
        pos[1] < spec.start[1] + 1.0 && pos[1] < spec.end[1] - 0.8
    } else {
        pos[1] < spec.end[1] - 0.8
            || (dxz(pos, spec.start) < dxz(pos, spec.end) && dxz(pos, spec.end) > 1.8)
    }
}

fn step_guided_climb(
    ctx: &SkillContext<'_>,
    active: &mut ActiveClimb,
    reach: &ReachabilityTable,
) -> SkillDirective {
    let st = ctx.input.state;
    let spec = &active.spec;
    let to_end_xz = norm_xz_or(
        [spec.end[0] - st.pos[0], spec.end[2] - st.pos[2]],
        ctx.ahead.chord_dir_xz,
    );

    if st.grounded {
        let dist_to_launch = dxz(st.pos, spec.start);
        let link_dir = norm_xz_or(
            [spec.end[0] - spec.start[0], spec.end[2] - spec.start[2]],
            ctx.ahead.chord_dir_xz,
        );
        let along =
            (st.pos[0] - spec.start[0]) * link_dir[0] + (st.pos[2] - spec.start[2]) * link_dir[1];
        let launch_tol = if spec.kind == ParkourLinkKind::GapLeap && spec.dy <= 1.0 {
            2.2
        } else {
            CLIMB_LAUNCH_PAD_TOL_M
        };
        let in_between_flat = spec.dy <= 1.5
            && along > 0.0
            && along < spec.dxz
            && dist_to_launch <= 3.0;
        if dist_to_launch > launch_tol && !in_between_flat {
            let to_start_xz = norm_xz_or(
                [spec.start[0] - st.pos[0], spec.start[2] - st.pos[2]],
                to_end_xz,
            );
            let pre_pitch = resolve_climb_pitch(spec, reach).clamp(VAULT_PITCH_MIN_RAD, 1.40);
            return SkillDirective {
                state: SkillState::GuidedClimb,
                action: TasAction::Sprint { dir: to_start_xz },
                move_dir_xz: to_start_xz,
                look_dir: dir3_from_xz_pitch(to_end_xz, pre_pitch),
                pre_turn_camera: true,
                reason: "guided_climb_approach_launch_pad",
            };
        }

        // At verified launch pad (`< 1.2 m` XZ).
        active.launched = true;
        if spec.kind == ParkourLinkKind::Vault {
            let eff_ceil = effective_ceiling_h(ctx.live_ceil_h, spec.ceiling_h_m);
            if eff_ceil < VAULT_BJ_MIN_CEIL_M {
                return SkillDirective {
                    state: SkillState::GuidedClimb,
                    action: TasAction::DoubleJump { dir: to_end_xz },
                    move_dir_xz: to_end_xz,
                    look_dir: dir3_from_xz_pitch(to_end_xz, 0.15),
                    pre_turn_camera: false,
                    reason: "guided_vault_low_ceil_hop",
                };
            }
            let pitch = spec
                .launch_pitch_rad
                .clamp(VAULT_PITCH_MIN_RAD, VAULT_PITCH_MAX_RAD);
            return SkillDirective {
                state: SkillState::GuidedClimb,
                action: TasAction::BulletJump {
                    yaw: yaw_from_xz(to_end_xz),
                    pitch,
                },
                move_dir_xz: to_end_xz,
                look_dir: dir3_from_xz_pitch(to_end_xz, pitch),
                pre_turn_camera: false,
                reason: "guided_vault_bullet_jump",
            };
        }

        if is_wall_hop_climb(spec) {
            let wall_target = spec.wall_pos.unwrap_or(spec.end);
            let launch_dir = norm_xz_or(
                [wall_target[0] - st.pos[0], wall_target[2] - st.pos[2]],
                to_end_xz,
            );
            let pitch = resolve_climb_pitch(spec, reach).clamp(0.85, 1.45);
            return SkillDirective {
                state: SkillState::GuidedClimb,
                action: TasAction::BulletJump {
                    yaw: yaw_from_xz(launch_dir),
                    pitch,
                },
                move_dir_xz: launch_dir,
                look_dir: dir3_from_xz_pitch(launch_dir, pitch),
                pre_turn_camera: false,
                reason: "guided_wall_hop_shaft_launch",
            };
        }

        // Climb / GapLeap / HighClimbOrFlight: reachability-pitched BulletJump.
        let mut pitch = resolve_climb_pitch(spec, reach);
        if spec.dy > 2.5 && front_wall_blocks_climb(st.pos, to_end_xz, spec.dy, ctx.input.geom) {
            // Solid balcony face below the landing pad: scale steep floor with `spec.dy` so
            // 3-4.5 m ledges clear cleanly without rocketing +13 m, while >= 4.5 m solid walls
            // rise steeply clear of the face before crossing horizontally over the lip.
            if spec.dy <= 4.5 {
                pitch = pitch.max(0.75).min(1.05);
            } else {
                pitch = pitch.max(1.25).min(1.42);
            }
        }
        return SkillDirective {
            state: SkillState::GuidedClimb,
            action: TasAction::BulletJump {
                yaw: yaw_from_xz(to_end_xz),
                pitch,
            },
            move_dir_xz: to_end_xz,
            look_dir: dir3_from_xz_pitch(to_end_xz, pitch),
            pre_turn_camera: false,
            reason: "guided_climb_bullet_jump",
        };
    }

    // Airborne Vault continuation: never reverse 180 deg back over the barrier once past `spec.end`.
    if spec.kind == ParkourLinkKind::Vault {
        let link_dir = norm_xz_or(
            [spec.end[0] - spec.start[0], spec.end[2] - spec.start[2]],
            ctx.ahead.chord_dir_xz,
        );
        let along =
            (st.pos[0] - spec.start[0]) * link_dir[0] + (st.pos[2] - spec.start[2]) * link_dir[1];
        let air_dir = if along >= spec.dxz - 0.3 {
            ctx.ahead.chord_dir_xz
        } else {
            to_end_xz
        };
        let target_apex = spec.start[1] + spec.apex_y_m;
        if along < spec.dxz - 0.3
            && st.vel[1] <= 1.5
            && st.pos[1] < target_apex - 0.15
            && st.air_jumps > 0
            && dxz(st.pos, spec.end) > 0.8
        {
            return SkillDirective {
                state: SkillState::GuidedClimb,
                action: TasAction::DoubleJump { dir: air_dir },
                move_dir_xz: air_dir,
                look_dir: dir3_from_xz_pitch(air_dir, 0.08),
                pre_turn_camera: false,
                reason: "guided_vault_apex_dj",
            };
        }

        return SkillDirective {
            state: SkillState::GuidedClimb,
            action: TasAction::Sprint { dir: air_dir },
            move_dir_xz: air_dir,
            look_dir: dir3_from_xz_pitch(air_dir, 0.03),
            pre_turn_camera: false,
            reason: "guided_vault_air_steer",
        };
    }

    // Airborne WallHopShaft (`+7..+22 m`): repeat WallHop against shaft wall -> mantle onto `spec.end`.
    if is_wall_hop_climb(spec) {
        return step_wall_hop_shaft_air(ctx, spec, to_end_xz);
    }

    // Airborne Climb / GapLeap: closed-loop landing prediction (`p_land = p_xz + v_xz * t_fall`)
    // brakes when overshooting and fires DoubleJump / AirRoll cleanly when falling short.
    let dist_end_xz = dxz(st.pos, spec.end);
    let link_dir = norm_xz_or(
        [spec.end[0] - spec.start[0], spec.end[2] - spec.start[2]],
        ctx.ahead.chord_dir_xz,
    );
    let along =
        (st.pos[0] - spec.start[0]) * link_dir[0] + (st.pos[2] - spec.start[2]) * link_dir[1];
    let along_end = (spec.end[0] - spec.start[0]) * link_dir[0]
        + (spec.end[2] - spec.start[2]) * link_dir[1];
    let land_dir = if along >= spec.dxz - 0.4 {
        ctx.ahead.chord_dir_xz
    } else {
        to_end_xz
    };

    let v_along = st.vel[0] * link_dir[0] + st.vel[2] * link_dir[1];
    let overshoot_m = predict_climb_landing_xz(st.pos, st.vel, spec.end[1]).map(|(_, p_land)| {
        let along_land = (p_land[0] - spec.start[0]) * link_dir[0]
            + (p_land[1] - spec.start[2]) * link_dir[1];
        along_land - along_end
    });
    // Also predict landing after an AirRoll level-off (`vy` clamped to `air_roll_vy = 1.5`),
    // which cuts hang time dramatically on steep low-forward-speed climbs without overshooting.
    let air_roll_overshoot_m = if st.air_roll_ok && st.pos[1] >= spec.end[1] - 0.3 {
        let h_spd = st.speed_xz();
        let roll_thrust = h_spd * 0.65 + 9.0;
        let roll_vel = [
            st.vel[0] * 0.35 + land_dir[0] * roll_thrust,
            st.vel[1].min(1.5),
            st.vel[2] * 0.35 + land_dir[1] * roll_thrust,
        ];
        predict_climb_landing_xz(st.pos, roll_vel, spec.end[1]).map(|(_, p_land)| {
            let along_land = (p_land[0] - spec.start[0]) * link_dir[0]
                + (p_land[1] - spec.start[2]) * link_dir[1];
            along_land - along_end
        })
    } else {
        None
    };
    let level_off_roll_lands_on_pad = st.vel[1] > 1.5
        && air_roll_overshoot_m.is_some_and(|roll_over| {
            roll_over <= 2.5 && overshoot_m.is_none_or(|coast_over| roll_over < coast_over)
        });
    let predicted_overshoot = overshoot_m.is_some_and(|over| over > CLIMB_OVERSHOOT_BRAKE_M)
        && v_along > 2.5
        && !level_off_roll_lands_on_pad;
    let predicted_short = overshoot_m.is_none_or(|over| -over > CLIMB_SHORT_ASSIST_M);
    let allow_level_off_roll =
        !predicted_overshoot && (predicted_short || level_off_roll_lands_on_pad);

    if predicted_overshoot {
        if st.pos[1] >= spec.end[1] - 0.3 && st.vel[1] < -5.0 && dist_end_xz <= 2.2 {
            return SkillDirective {
                state: SkillState::GuidedClimb,
                action: TasAction::LandingCancel { dir: land_dir },
                move_dir_xz: land_dir,
                look_dir: dir3_from_xz_pitch(land_dir, 0.0),
                pre_turn_camera: false,
                reason: "guided_climb_landing_cancel",
            };
        }
        let brake_dir = norm_xz_or(
            [-st.vel[0], -st.vel[2]],
            [-link_dir[0], -link_dir[1]],
        );
        return SkillDirective {
            state: SkillState::GuidedClimb,
            action: TasAction::Sprint { dir: brake_dir },
            move_dir_xz: brake_dir,
            look_dir: dir3_from_xz_pitch(land_dir, 0.0),
            pre_turn_camera: false,
            reason: "guided_climb_overshoot_brake",
        };
    }

    // Flat GapLeap (`dy <= 1.2 m`): only spend DoubleJump / AirRoll when predicted to fall short
    // of the far lip and descending (prevents stacking a 35 m/s AirRoll on tick 1 and overshooting).
    if spec.kind == ParkourLinkKind::GapLeap && spec.dy <= 1.2 {
        let short_of_far_lip = predicted_short && along < spec.dxz - 2.0 && dist_end_xz > 2.5;
        if short_of_far_lip && st.air_jumps > 0 && st.vel[1] <= 0.5 && st.pos[1] < spec.end[1] + 0.5
        {
            return SkillDirective {
                state: SkillState::GuidedClimb,
                action: TasAction::DoubleJump { dir: land_dir },
                move_dir_xz: land_dir,
                look_dir: dir3_from_xz_pitch(land_dir, 0.08),
                pre_turn_camera: false,
                reason: "guided_gap_leap_apex_dj",
            };
        }
        if short_of_far_lip && st.air_roll_ok && st.vel[1] <= 0.0 && st.pos[1] >= spec.end[1] - 0.3
        {
            return SkillDirective {
                state: SkillState::GuidedClimb,
                action: TasAction::AirRoll {
                    yaw: yaw_from_xz(land_dir),
                },
                move_dir_xz: land_dir,
                look_dir: dir3_from_xz_pitch(land_dir, 0.02),
                pre_turn_camera: false,
                reason: "guided_gap_leap_air_roll",
            };
        }
        return SkillDirective {
            state: SkillState::GuidedClimb,
            action: TasAction::Sprint { dir: land_dir },
            move_dir_xz: land_dir,
            look_dir: dir3_from_xz_pitch(land_dir, 0.02),
            pre_turn_camera: false,
            reason: "guided_gap_leap_air_steer",
        };
    }

    // Already cleared the target landing pad height while still rising strongly without overshooting:
    // cancel excess upward flight with an AirRoll onto the target ledge.
    if allow_level_off_roll
        && spec.dy <= 6.5
        && st.pos[1] >= spec.end[1] + 0.6
        && st.vel[1] > 1.5
        && st.air_roll_ok
    {
        return SkillDirective {
            state: SkillState::GuidedClimb,
            action: TasAction::AirRoll {
                yaw: yaw_from_xz(land_dir),
            },
            move_dir_xz: land_dir,
            look_dir: dir3_from_xz_pitch(land_dir, 0.02),
            pre_turn_camera: false,
            reason: "guided_climb_level_off_air_roll",
        };
    }

    if predicted_short && st.air_jumps > 0 && st.vel[1] <= 2.0 && st.pos[1] < spec.end[1] + 0.5 {
        return SkillDirective {
            state: SkillState::GuidedClimb,
            action: TasAction::DoubleJump { dir: land_dir },
            move_dir_xz: land_dir,
            look_dir: dir3_from_xz_pitch(land_dir, 0.12),
            pre_turn_camera: false,
            reason: "guided_climb_apex_dj",
        };
    }

    // Fire AirRoll once safely above the ledge (or near apex at lip height) when predicted short
    // or leveling off from a steep climb to snap onto `spec.end`.
    if allow_level_off_roll
        && st.pos[1] >= spec.end[1] - 0.3
        && st.air_roll_ok
        && (st.pos[1] >= spec.end[1] + 0.05 || st.vel[1] <= 2.0)
    {
        return SkillDirective {
            state: SkillState::GuidedClimb,
            action: TasAction::AirRoll {
                yaw: yaw_from_xz(land_dir),
            },
            move_dir_xz: land_dir,
            look_dir: dir3_from_xz_pitch(land_dir, 0.02),
            pre_turn_camera: false,
            reason: "guided_climb_ledge_air_roll",
        };
    }

    if st.pos[1] >= spec.end[1] - 0.3 && st.vel[1] < -5.0 && dist_end_xz <= 2.2 {
        return SkillDirective {
            state: SkillState::GuidedClimb,
            action: TasAction::LandingCancel { dir: land_dir },
            move_dir_xz: land_dir,
            look_dir: dir3_from_xz_pitch(land_dir, 0.0),
            pre_turn_camera: false,
            reason: "guided_climb_landing_cancel",
        };
    }

    // While still rising below a solid balcony face, hold back horizontal drift so we don't slam
    // into the wall underneath the ledge before clearing `spec.end[1]`.
    let steer_dir = if spec.dy > 2.5
        && st.pos[1] < spec.end[1] - 0.3
        && ray_hits_wall_xz(st.pos, to_end_xz, 4.0, ctx.input.geom)
    {
        [-to_end_xz[0], -to_end_xz[1]]
    } else {
        land_dir
    };

    SkillDirective {
        state: SkillState::GuidedClimb,
        action: TasAction::Sprint { dir: steer_dir },
        move_dir_xz: steer_dir,
        look_dir: dir3_from_xz_pitch(land_dir, 0.10),
        pre_turn_camera: false,
        reason: "guided_climb_air_steer",
    }
}

fn is_wall_hop_climb(spec: &ParkourLinkSpec) -> bool {
    spec.kind == ParkourLinkKind::WallHopShaft
        || (spec.kind == ParkourLinkKind::HighClimbOrFlight
            && spec.wall_pos.is_some()
            && spec.wall_normal_xz.is_some())
}

fn step_wall_hop_shaft_air(
    ctx: &SkillContext<'_>,
    spec: &ParkourLinkSpec,
    to_end_xz: [f32; 2],
) -> SkillDirective {
    let st = ctx.input.state;

    // Top mantle phase once we reach `spec.end[1] - 0.3`.
    if st.pos[1] >= spec.end[1] - 0.3 {
        if st.pos[1] < spec.end[1] + 0.15 && st.vel[1] <= 2.0 && st.air_jumps > 0 {
            return SkillDirective {
                state: SkillState::GuidedClimb,
                action: TasAction::DoubleJump { dir: to_end_xz },
                move_dir_xz: to_end_xz,
                look_dir: dir3_from_xz_pitch(to_end_xz, 0.12),
                pre_turn_camera: false,
                reason: "guided_wall_hop_top_dj",
            };
        }
        if st.air_roll_ok && (st.pos[1] >= spec.end[1] + 0.15 || st.vel[1] <= 2.0) {
            return SkillDirective {
                state: SkillState::GuidedClimb,
                action: TasAction::AirRoll {
                    yaw: yaw_from_xz(to_end_xz),
                },
                move_dir_xz: to_end_xz,
                look_dir: dir3_from_xz_pitch(to_end_xz, 0.02),
                pre_turn_camera: false,
                reason: "guided_wall_hop_mantle_air_roll",
            };
        }
        return SkillDirective {
            state: SkillState::GuidedClimb,
            action: TasAction::Sprint { dir: to_end_xz },
            move_dir_xz: to_end_xz,
            look_dir: dir3_from_xz_pitch(to_end_xz, 0.05),
            pre_turn_camera: false,
            reason: "guided_wall_hop_mantle_steer",
        };
    }

    let live_wall_n = TasPhysics::find_wall_hop_normal(st.pos, ctx.input.geom, 1.45);
    let spec_wn = spec.wall_normal_xz.and_then(norm_xz);
    let live_wn = live_wall_n.and_then(|n| norm_xz([n[0], n[2]]));
    let wp = spec.wall_pos.unwrap_or(spec.end);
    let spec_wall_dist = spec_wn.map_or(f32::INFINITY, |w| {
        (st.pos[0] - wp[0]) * w[0] + (st.pos[2] - wp[2]) * w[1]
    });
    let wn = if spec_wall_dist <= 1.35 {
        spec_wn.or(live_wn)
    } else {
        live_wn.or(spec_wn)
    }
    .unwrap_or([-to_end_xz[0], -to_end_xz[1]]);
    let into_wall = [-wn[0], -wn[1]];
    let wall_dist = spec_wall_dist;

    // Hold tangent alignment strictly on the verified open shaft column (`spec.wall_pos`) while
    // climbing so we never drift underneath an upper-deck overhang before reaching `spec.end[1]`.
    let mut tang_axis = [-wn[1], wn[0]];
    if tang_axis[0] * to_end_xz[0] + tang_axis[1] * to_end_xz[1] < 0.0 {
        tang_axis = [-tang_axis[0], -tang_axis[1]];
    }
    let tang_err = (wp[0] - st.pos[0]) * tang_axis[0] + (wp[2] - st.pos[2]) * tang_axis[1];
    let tang_bias = (tang_err * 0.9).clamp(-0.9, 0.9);
    let hop_dir = norm_xz_or(
        [
            into_wall[0] + tang_axis[0] * tang_bias,
            into_wall[1] + tang_axis[1] * tang_bias,
        ],
        into_wall,
    );

    let in_wall_range = wall_dist <= 1.35 || live_wall_n.is_some();
    if in_wall_range && st.wall_hop_cd_s <= 0.0 && st.vel[1] <= 4.5 {
        let exit_dir = constrain_to_forward_halfplane(hop_dir, to_end_xz);
        return SkillDirective {
            state: SkillState::GuidedClimb,
            action: TasAction::WallHop {
                normal: [wn[0], 0.0, wn[1]],
                exit_yaw: yaw_from_xz(exit_dir),
            },
            move_dir_xz: exit_dir,
            look_dir: dir3_from_xz_pitch(exit_dir, 0.55),
            pre_turn_camera: false,
            reason: "guided_wall_hop_ladder",
        };
    }

    // Re-attach cleanly to the shaft wall using the DoubleJump charge refreshed by every WallHop.
    if !in_wall_range && st.air_jumps > 0 && st.vel[1] <= 4.0 {
        return SkillDirective {
            state: SkillState::GuidedClimb,
            action: TasAction::DoubleJump { dir: hop_dir },
            move_dir_xz: hop_dir,
            look_dir: dir3_from_xz_pitch(hop_dir, 0.45),
            pre_turn_camera: false,
            reason: "guided_wall_hop_reattach_dj",
        };
    }

    SkillDirective {
        state: SkillState::GuidedClimb,
        action: TasAction::Sprint { dir: hop_dir },
        move_dir_xz: hop_dir,
        look_dir: dir3_from_xz_pitch(hop_dir, 0.45),
        pre_turn_camera: false,
        reason: "guided_wall_hop_air_steer",
    }
}

fn landing_hits_respawn_pit(
    start: [f32; 3],
    end: [f32; 3],
    hazards: Option<&HazardDetector>,
) -> bool {
    let Some(hd) = hazards else {
        return false;
    };
    let pits = hd.to_pit_aabbs();
    if pits.is_empty() {
        return false;
    }
    let drop_top = [end[0], start[1], end[2]];
    pits.iter().any(|&(lo, hi)| {
        let pad_lo = [lo[0] - 0.5, lo[1] - 0.5, lo[2] - 0.5];
        let pad_hi = [hi[0] + 0.5, hi[1] + 0.5, hi[2] + 0.5];
        let in_box = end[0] >= pad_lo[0]
            && end[0] <= pad_hi[0]
            && end[1] >= pad_lo[1]
            && end[1] <= pad_hi[1]
            && end[2] >= pad_lo[2]
            && end[2] <= pad_hi[2];
        in_box || seg_aabb_hit(drop_top, end, pad_lo, pad_hi).is_some()
    })
}

fn resolve_lower_exit_dir(
    ctx: &SkillContext<'_>,
    spec: &ParkourLinkSpec,
    seg_idx: Option<usize>,
) -> [f32; 2] {
    let pts = &ctx.input.path.pts;
    if let Some(i) = seg_idx {
        if i + 2 < pts.len() {
            if let Some(d) = norm_xz([pts[i + 2][0] - pts[i + 1][0], pts[i + 2][2] - pts[i + 1][2]])
            {
                return d;
            }
        }
    }
    norm_xz_or(
        [spec.end[0] - spec.start[0], spec.end[2] - spec.start[2]],
        ctx.ahead.post_corner_dir_xz,
    )
}

fn step_guided_drop(ctx: &SkillContext<'_>, drop: &ActiveDrop) -> SkillDirective {
    let st = ctx.input.state;
    let spec = &drop.spec;
    let lower_dir = drop.lower_exit_dir_xz;
    let drop_dir_xz = norm_xz_or(
        [spec.end[0] - st.pos[0], spec.end[2] - st.pos[2]],
        ctx.ahead.chord_dir_xz,
    );

    if st.grounded {
        if dxz(st.pos, spec.start) > 1.5 {
            let to_start = norm_xz_or(
                [spec.start[0] - st.pos[0], spec.start[2] - st.pos[2]],
                drop_dir_xz,
            );
            return SkillDirective {
                state: SkillState::GuidedDrop,
                action: TasAction::Sprint { dir: to_start },
                move_dir_xz: to_start,
                look_dir: dir3_from_xz_pitch(drop_dir_xz, -0.10),
                pre_turn_camera: true,
                reason: "guided_drop_approach",
            };
        }

        if detect_drop_railing(st.pos, drop_dir_xz, ctx.input.geom, ctx.input.dynamics) {
            return SkillDirective {
                state: SkillState::GuidedDrop,
                action: TasAction::DoubleJump { dir: drop_dir_xz },
                move_dir_xz: drop_dir_xz,
                look_dir: dir3_from_xz_pitch(lower_dir, -0.05),
                pre_turn_camera: true,
                reason: "guided_drop_railing_hop",
            };
        }

        return SkillDirective {
            state: SkillState::GuidedDrop,
            action: TasAction::Sprint { dir: drop_dir_xz },
            move_dir_xz: drop_dir_xz,
            look_dir: dir3_from_xz_pitch(lower_dir, -0.05),
            pre_turn_camera: true,
            reason: "guided_drop_runoff",
        };
    }

    // Airborne drop: orient toward lower exit and trigger LandingCancel (Ctrl) before touchdown.
    let floor_dist = floor_distance_below(st.pos, ctx.input.geom, spec.end[1]);
    if st.vel[1] < -4.5 && floor_dist <= 3.0 {
        return SkillDirective {
            state: SkillState::GuidedDrop,
            action: TasAction::LandingCancel { dir: lower_dir },
            move_dir_xz: lower_dir,
            look_dir: dir3_from_xz_pitch(lower_dir, 0.02),
            pre_turn_camera: true,
            reason: "guided_drop_landing_cancel",
        };
    }

    let air_steer = if dxz(st.pos, spec.end) <= 1.2 {
        lower_dir
    } else {
        drop_dir_xz
    };
    SkillDirective {
        state: SkillState::GuidedDrop,
        action: TasAction::Sprint { dir: air_steer },
        move_dir_xz: air_steer,
        look_dir: dir3_from_xz_pitch(lower_dir, -0.05),
        pre_turn_camera: true,
        reason: "guided_drop_air_orient",
    }
}

fn detect_drop_railing(
    pos: [f32; 3],
    dir_xz: [f32; 2],
    geom: Option<&Geometry>,
    dynamics: &[DynamicObstacle],
) -> bool {
    let knee_a = [pos[0], pos[1] + 0.40, pos[2]];
    let knee_b = [pos[0] + dir_xz[0] * 1.6, pos[1] + 0.40, pos[2] + dir_xz[1] * 1.6];
    let head_a = [pos[0], pos[1] + 1.65, pos[2]];
    let head_b = [pos[0] + dir_xz[0] * 1.8, pos[1] + 1.65, pos[2] + dir_xz[1] * 1.8];
    let hits = |a: [f32; 3], b: [f32; 3]| -> bool {
        if geom.is_some_and(|g| g.raycast(a, b).is_some()) {
            return true;
        }
        dynamics.iter().any(|obs| {
            obs.has_valid_bounds()
                && matches!(
                    obs.kind,
                    DynamicObstacleKind::PopUpBarrier | DynamicObstacleKind::TallPillar
                )
                && seg_aabb_hit(a, b, obs.lo, obs.hi).is_some()
        })
    };
    hits(knee_a, knee_b) && !hits(head_a, head_b)
}

fn ray_exit_dist_xz(pos: [f32; 3], center: [f32; 3], exit_r: f32, dir_xz: [f32; 2]) -> f32 {
    let rx = pos[0] - center[0];
    let rz = pos[2] - center[2];
    let b = rx * dir_xz[0] + rz * dir_xz[1];
    let c = rx * rx + rz * rz - exit_r * exit_r;
    let disc = (b * b - c).max(0.0);
    (-b + disc.sqrt()).max(1.5)
}

fn horizontal_ray_clear_m(
    pos: [f32; 3],
    dir_xz: [f32; 2],
    max_dist: f32,
    geom: Option<&Geometry>,
    dynamics: &[DynamicObstacle],
) -> f32 {
    let a = [pos[0], pos[1] + 0.90, pos[2]];
    let b = [
        pos[0] + dir_xz[0] * max_dist,
        pos[1] + 0.90,
        pos[2] + dir_xz[1] * max_dist,
    ];
    let mut best = max_dist;
    if let Some(g) = geom {
        if let Some(t) = g.raycast(a, b) {
            best = best.min(t * max_dist);
        }
    }
    for obs in dynamics {
        if !obs.has_valid_bounds()
            || !matches!(
                obs.kind,
                DynamicObstacleKind::TallPillar | DynamicObstacleKind::PopUpBarrier
            )
        {
            continue;
        }
        let lo = [obs.lo[0] - 0.35, obs.lo[1], obs.lo[2] - 0.35];
        let hi = [obs.hi[0] + 0.35, obs.hi[1], obs.hi[2] + 0.35];
        if let Some(t) = seg_aabb_hit(a, b, lo, hi) {
            best = best.min(t * max_dist);
        }
    }
    best
}

fn static_recovery_directive(
    st: &crate::state::AgentState,
    rec: &ActiveStaticRecovery,
) -> SkillDirective {
    let dir = rec.dir_xz;
    if !st.grounded && st.air_roll_ok {
        return SkillDirective {
            state: SkillState::HazardRecovery,
            action: TasAction::AirRoll {
                yaw: yaw_from_xz(dir),
            },
            move_dir_xz: dir,
            look_dir: dir3_from_xz_pitch(dir, 0.0),
            pre_turn_camera: false,
            reason: "hazard_static_pin_air_roll",
        };
    }
    if rec.use_slide {
        return SkillDirective {
            state: SkillState::HazardRecovery,
            action: TasAction::Slide { dir },
            move_dir_xz: dir,
            look_dir: dir3_from_xz_pitch(dir, 0.0),
            pre_turn_camera: false,
            reason: "hazard_static_pin_slide",
        };
    }
    SkillDirective {
        state: SkillState::HazardRecovery,
        action: TasAction::GroundRoll { dir },
        move_dir_xz: dir,
        look_dir: dir3_from_xz_pitch(dir, 0.0),
        pre_turn_camera: false,
        reason: "hazard_static_pin_ground_roll",
    }
}

fn door_leaf_ahead(pos: [f32; 3], chord_xz: [f32; 2], dynamics: &[DynamicObstacle]) -> bool {
    let ray_a = [pos[0], pos[1] + 1.0, pos[2]];
    let ray_b = [pos[0] + chord_xz[0] * 1.8, pos[1] + 1.0, pos[2] + chord_xz[1] * 1.8];
    dynamics.iter().any(|d| {
        if d.kind != DynamicObstacleKind::DoorLeaf || !d.has_valid_bounds() {
            return false;
        }
        if d.hi[1] < pos[1] - 0.25 || d.lo[1] > pos[1] + 1.85 {
            return false;
        }
        let lo = [d.lo[0] - 0.35, d.lo[1] - 0.25, d.lo[2] - 0.35];
        let hi = [d.hi[0] + 0.35, d.hi[1] + 0.25, d.hi[2] + 0.35];
        seg_aabb_hit(ray_a, ray_b, lo, hi).is_some()
    })
}

const ESCAPE_FLOOR_PROBES_M: [f32; 2] = [1.5, 2.5];
const ESCAPE_FLOOR_MAX_DROP_M: f32 = 3.0;
const ESCAPE_WALKABLE_NY_MIN: f32 = 0.55;

fn escape_dir_hits_pit(
    pos: [f32; 3],
    dir_xz: [f32; 2],
    pits: &[([f32; 3], [f32; 3])],
) -> bool {
    if pits.is_empty() {
        return false;
    }
    let horiz_a = [pos[0] + dir_xz[0] * 0.5, pos[1] + 0.5, pos[2] + dir_xz[1] * 0.5];
    let horiz_b = [pos[0] + dir_xz[0] * 2.5, pos[1] + 0.5, pos[2] + dir_xz[1] * 2.5];
    for &(lo, hi) in pits {
        if seg_aabb_hit(horiz_a, horiz_b, lo, hi).is_some() {
            return true;
        }
        for d in ESCAPE_FLOOR_PROBES_M {
            let top = [pos[0] + dir_xz[0] * d, pos[1] + 0.5, pos[2] + dir_xz[1] * d];
            let bot = [
                top[0],
                pos[1] - ESCAPE_FLOOR_MAX_DROP_M,
                top[2],
            ];
            if seg_aabb_hit(top, bot, lo, hi).is_some() {
                return true;
            }
        }
    }
    false
}

fn is_escape_dir_floor_safe(
    pos: [f32; 3],
    dir_xz: [f32; 2],
    geom: Option<&Geometry>,
    pits: &[([f32; 3], [f32; 3])],
) -> bool {
    if escape_dir_hits_pit(pos, dir_xz, pits) {
        return false;
    }
    let Some(g) = geom else {
        return true;
    };
    for d in ESCAPE_FLOOR_PROBES_M {
        let top = [pos[0] + dir_xz[0] * d, pos[1] + 0.5, pos[2] + dir_xz[1] * d];
        let bot = [top[0], pos[1] - ESCAPE_FLOOR_MAX_DROP_M, top[2]];
        match g.raycast_normal(top, bot) {
            Some((_, n)) if n[1] >= ESCAPE_WALKABLE_NY_MIN => {}
            _ => return false,
        }
    }
    true
}

fn compute_wall_separation_dir_xz(
    pos: [f32; 3],
    live_ceil_h: f32,
    chord_xz: [f32; 2],
    geom: Option<&Geometry>,
    dynamics: &[DynamicObstacle],
    hazards: Option<&HazardDetector>,
) -> [f32; 2] {
    let pits = hazards.map_or_else(Vec::new, HazardDetector::to_pit_aabbs);
    let mut grad_dir: Option<[f32; 2]> = None;

    // 1. Primary: exact wall-separation normal via `Geometry::clearance_gradient_xz`, floor-verified.
    if let Some(g) = geom {
        let probe_h = (live_ceil_h * 0.5).clamp(0.50, 1.15);
        let grad = g.clearance_gradient_xz([pos[0], pos[1] + probe_h, pos[2]], 3.0);
        if grad[0].hypot(grad[1]) > 0.05 {
            if let Some(gdir) = norm_xz(grad) {
                grad_dir = Some(gdir);
                if horizontal_ray_clear_m(pos, gdir, 2.2, geom, dynamics) >= 1.0
                    && is_escape_dir_floor_safe(pos, gdir, geom, &pits)
                {
                    return gdir;
                }
            }
        }
    }

    // 2. Fallback: step away from any adjacent blocking dynamic pillar/barrier, floor-verified.
    for obs in dynamics {
        if !obs.has_valid_bounds()
            || !matches!(
                obs.kind,
                DynamicObstacleKind::TallPillar | DynamicObstacleKind::PopUpBarrier
            )
        {
            continue;
        }
        let cx = 0.5 * (obs.lo[0] + obs.hi[0]);
        let cz = 0.5 * (obs.lo[2] + obs.hi[2]);
        let dist = (pos[0] - cx).hypot(pos[2] - cz);
        if dist < 2.2 {
            if let Some(away) = norm_xz([pos[0] - cx, pos[2] - cz]) {
                if horizontal_ray_clear_m(pos, away, 2.2, geom, dynamics) >= 1.0
                    && is_escape_dir_floor_safe(pos, away, geom, &pits)
                {
                    return away;
                }
            }
        }
    }

    // 3. Fallback: floor-verified clearest horizontal ray among 8 compass directions + wall tangents.
    let mut candidates = Vec::with_capacity(10);
    if let Some(gdir) = grad_dir {
        candidates.push([-gdir[1], gdir[0]]);
        candidates.push([gdir[1], -gdir[0]]);
    }
    for k in 0..8 {
        let ang = k as f32 * std::f32::consts::FRAC_PI_4;
        let (s, c) = ang.sin_cos();
        candidates.push([c, s]);
    }

    let mut best_safe: Option<(f32, [f32; 2])> = None;
    let mut best_no_pit: Option<(f32, [f32; 2])> = None;
    let mut best_any: Option<(f32, [f32; 2])> = None;

    for d in candidates {
        let clear = horizontal_ray_clear_m(pos, d, 3.0, geom, dynamics);
        let score = clear + (d[0] * chord_xz[0] + d[1] * chord_xz[1]) * 0.25;
        if best_any.is_none_or(|(bs, _)| score > bs) {
            best_any = Some((score, d));
        }
        if !escape_dir_hits_pit(pos, d, &pits) {
            if best_no_pit.is_none_or(|(bs, _)| score > bs) {
                best_no_pit = Some((score, d));
            }
            if is_escape_dir_floor_safe(pos, d, geom, &pits)
                && best_safe.is_none_or(|(bs, _)| score > bs)
            {
                best_safe = Some((score, d));
            }
        }
    }

    let chosen = best_safe
        .or(best_no_pit)
        .or(best_any)
        .map_or([-chord_xz[0], -chord_xz[1]], |(_, d)| d);
    norm_xz_or(chosen, [1.0, 0.0])
}

fn find_blocking_locked_door(
    ctx: &SkillContext<'_>,
    env: &VerticalRecoveryContext<'_>,
) -> Option<SessionHazard> {
    let hd = env.hazards?;
    let pos = ctx.input.state.pos;
    let pts = &ctx.input.path.pts;
    let start_idx = ctx.ahead.active_seg_idx.min(pts.len().saturating_sub(1));
    let rem_pts = &pts[start_idx..];

    let mut best: Option<(f32, SessionHazard)> = None;
    for h in hd.active_hazards(env.now_s) {
        if h.kind != SessionHazardKind::LockedDoor {
            continue;
        }
        let dist = d3(pos, h.center);
        if dist > 4.5 {
            continue;
        }
        let blocks_corridor = if rem_pts.len() >= 2 {
            rem_pts.windows(2).any(|w| {
                seg_aabb_hit(w[0], w[1], h.lo, h.hi).is_some()
                    || seg_aabb_hit(
                        [w[0][0], w[0][1] + 0.85, w[0][2]],
                        [w[1][0], w[1][1] + 0.85, w[1][2]],
                        h.lo,
                        h.hi,
                    )
                    .is_some()
            })
        } else {
            let to_door = norm_xz_or([h.center[0] - pos[0], h.center[2] - pos[2]], [0.0, 0.0]);
            to_door[0] * ctx.ahead.chord_dir_xz[0] + to_door[1] * ctx.ahead.chord_dir_xz[1] > 0.25
        };
        if blocks_corridor && best.is_none_or(|(bd, _)| dist < bd) {
            best = Some((dist, h));
        }
    }
    best.map(|(_, h)| h)
}

fn floor_distance_below(
    pos: [f32; 3],
    geom: Option<&Geometry>,
    fallback_y: f32,
) -> f32 {
    if let Some(fy) = TasPhysics::find_floor_below(pos, geom, 0.30, 6.0) {
        (pos[1] - fy).max(0.0)
    } else {
        (pos[1] - fallback_y).max(0.0)
    }
}

fn front_wall_blocks_climb(
    pos: [f32; 3],
    dir_xz: [f32; 2],
    dy: f32,
    geom: Option<&Geometry>,
) -> bool {
    let Some(g) = geom else {
        return false;
    };
    let probe_y = pos[1] + (dy * 0.45).clamp(1.0, 3.0);
    let a = [pos[0], probe_y, pos[2]];
    let b = [pos[0] + dir_xz[0] * 5.0, probe_y, pos[2] + dir_xz[1] * 5.0];
    g.raycast(a, b).is_some()
}

fn ray_hits_wall_xz(
    pos: [f32; 3],
    dir_xz: [f32; 2],
    dist_m: f32,
    geom: Option<&Geometry>,
) -> bool {
    let Some(g) = geom else {
        return false;
    };
    let a = [pos[0], pos[1] + 0.75, pos[2]];
    let b = [pos[0] + dir_xz[0] * dist_m, pos[1] + 0.75, pos[2] + dir_xz[1] * dist_m];
    g.raycast(a, b).is_some()
}

fn resolve_climb_pitch(spec: &ParkourLinkSpec, reach: &ReachabilityTable) -> f32 {
    if spec.launch_pitch_rad.is_finite() && spec.launch_pitch_rad > 0.05 {
        return spec.launch_pitch_rad.clamp(0.10, 1.45);
    }
    reach
        .best_pitch_for(spec.dy, spec.dxz, (spec.apex_y_m - spec.dy).max(0.45))
        .or_else(|| reach.best_pitch_for(spec.dy, spec.dxz, 0.0))
        .unwrap_or_else(|| spec.dy.max(0.5).atan2(spec.dxz.max(0.5)).clamp(0.15, 1.45))
}

#[inline]
fn effective_ceiling_h(live_ceil_h: f32, spec_ceil_h: f32) -> f32 {
    if spec_ceil_h.is_finite() && spec_ceil_h > 0.1 {
        live_ceil_h.min(spec_ceil_h)
    } else {
        live_ceil_h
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

/// Analytical ballistic time-to-impact `t_fall >= 0` and landing XZ `p_land = p_xz + v_xz * t_fall`
/// when descending through `target_y`. Returns `None` if the arc cannot reach `target_y`.
fn predict_climb_landing_xz(pos: [f32; 3], vel: [f32; 3], target_y: f32) -> Option<(f32, [f32; 2])> {
    let dh = pos[1] - target_y;
    let vy = vel[1];
    if dh < 0.0 && vy <= 0.0 {
        return None;
    }
    let disc = vy * vy + 2.0 * GRAVITY_M_S2 * dh;
    if disc < 0.0 {
        return None;
    }
    let t_fall = (vy + disc.sqrt()) / GRAVITY_M_S2;
    if !t_fall.is_finite() || t_fall < 0.0 {
        return None;
    }
    Some((t_fall, [pos[0] + vel[0] * t_fall, pos[2] + vel[2] * t_fall]))
}

/// Constrains an XZ direction into the forward half-plane (`dot(dir, forward) >= 0`).
fn constrain_to_forward_halfplane(dir_xz: [f32; 2], forward_xz: [f32; 2]) -> [f32; 2] {
    let dot = dir_xz[0] * forward_xz[0] + dir_xz[1] * forward_xz[1];
    if dot >= 0.0 {
        return dir_xz;
    }
    let proj = [
        dir_xz[0] - dot * forward_xz[0],
        dir_xz[1] - dot * forward_xz[1],
    ];
    norm_xz_or(
        [proj[0] + forward_xz[0] * 1e-3, proj[1] + forward_xz[1] * 1e-3],
        forward_xz,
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

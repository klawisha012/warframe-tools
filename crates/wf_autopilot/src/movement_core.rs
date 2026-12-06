//! Deep deterministic movement orchestrator (`MovementCore`, Spec #136).
//!
//! Owns [`TasPlanner`], [`LocomotionCoordinator`], [`GuardOrchestrator`],
//! `LocomotionPolicy` enforcement, `600 ms` horizontal post-escape settle, and
//! `350 ms` post-combat settle behind a single [`MovementCore::tick`] seam.

use wf_proto::{CapabilitySnapshot, FastPose, FrameKind, LocomotionPolicy, VehicleKind, WorldTopology};
use wf_spatial::d3;
use wf_spatial::navmesh::IndoorNavMesh;

use crate::guards::{GuardContext, GuardOrchestrator, GuardOverrideAction, GuardVerdict};
use crate::locomotion::{LocomotionCoordinator, LocomotionCtx, NavDirectionSource};
use crate::mpc::TasMpcPlan;
use crate::physics::{norm3, TasPhysics, TasWorldRef};
use crate::state::{AgentState, MoveMode, MovementProfile, TasAction};
use crate::tas_arbiter::SCAN_5;
use crate::TasPlanner;

const POST_ESCAPE_SUPPRESS_MS: u64 = 600;
const POST_COMBAT_SETTLE_MS: u64 = 350;

/// Per-tick immutable inputs to [`MovementCore::tick`].
pub struct MovementTickInput<'a> {
    pub now_ms: u64,
    pub dt_s: f32,
    pub pose: FastPose,
    pub policy: LocomotionPolicy,
    pub world: TasWorldRef<'a>,
    pub navmesh: Option<&'a IndoorNavMesh>,
    pub goal: [f32; 3],
    pub interact_stop: Option<[f32; 3]>,
    pub combat_stop: Option<[f32; 3]>,
    pub close_combat_active: bool,
    pub focused: bool,
    pub attached: bool,
    pub downed: bool,
    pub in_cinematic: bool,
}

/// Complete movement directive emitted by [`MovementCore::tick`].
#[derive(Clone, Debug)]
pub struct MovementTickDirective {
    pub active: bool,
    pub allow_operator: bool,
    pub action: Option<TasAction>,
    pub move_dir: [f32; 3],
    pub next_impulse_in_ms: f32,
    pub one_shot_scan: Option<u16>,
    pub hold_ability_scan: Option<u16>,
    pub plan: TasMpcPlan,
    pub guard_verdict: GuardVerdict,
}

/// Deep movement core unifying planning, locomotion coordination, safety/navigation
/// guards, policy enforcement, and post-escape/post-combat impulse settle windows.
pub struct MovementCore {
    planner: TasPlanner,
    coordinator: LocomotionCoordinator,
    guards: GuardOrchestrator,
    agent: AgentState,
    prev_pos: Option<[f32; 3]>,
    prev_directive_kind: Option<u8>,
    still_ticks: u32,
    zero_speed_s: f32,
    last_horiz_escape_ms: Option<u64>,
    last_close_combat_ms: Option<u64>,
}

impl MovementCore {
    pub fn new(profile: MovementProfile, physics: TasPhysics) -> Self {
        Self {
            planner: TasPlanner::new(profile, physics),
            coordinator: LocomotionCoordinator::new(),
            guards: GuardOrchestrator::with_default_guards(),
            agent: AgentState::default(),
            prev_pos: None,
            prev_directive_kind: None,
            still_ticks: 0,
            zero_speed_s: 0.0,
            last_horiz_escape_ms: None,
            last_close_combat_ms: None,
        }
    }

    /// Evaluates one deterministic movement tick under `inp.policy` and `GuardOrchestrator`.
    pub fn tick(&mut self, inp: MovementTickInput<'_>) -> MovementTickDirective {
        let dt = inp.dt_s.clamp(1e-3, 0.25);

        // 1. Mask heuristic `in_operator` whenever `policy.allow_operator == false`.
        let effective_in_operator = inp.pose.in_operator && inp.policy.allow_operator;
        let pose = FastPose {
            in_operator: effective_in_operator,
            ..inp.pose
        };

        // 2. Propagate kinematics, grounding, and persistent agent charges/cooldowns.
        let vel = match self.prev_pos {
            Some(prev) if inp.dt_s > 1e-4 => [
                (pose.player_pos[0] - prev[0]) / dt,
                (pose.player_pos[1] - prev[1]) / dt,
                (pose.player_pos[2] - prev[2]) / dt,
            ],
            _ => [0.0; 3],
        };
        self.prev_pos = Some(pose.player_pos);
        let speed = (vel[0] * vel[0] + vel[1] * vel[1] + vel[2] * vel[2]).sqrt();
        if vel[1].abs() < 0.25 {
            self.still_ticks = self.still_ticks.saturating_add(1);
        } else {
            self.still_ticks = 0;
        }
        let grounded = detect_grounded(pose.player_pos, vel, speed, self.still_ticks, &inp.world);

        self.agent.pos = pose.player_pos;
        self.agent.vel = vel;
        self.agent.grounded = grounded;
        self.agent.frame_energy = pose.energy;
        self.agent.wall_hop_cd_s = (self.agent.wall_hop_cd_s - dt).max(0.0);
        self.agent.transference_cd_s = (self.agent.transference_cd_s - dt).max(0.0);
        self.agent.action_lock_s = (self.agent.action_lock_s - dt).max(0.0);
        self.agent.buff_remaining_s = (self.agent.buff_remaining_s - dt).max(0.0);
        if grounded {
            self.agent.grounded_ticks = self.agent.grounded_ticks.saturating_add(1);
            self.agent.air_jumps = 1;
            self.agent.air_roll_ok = true;
        } else {
            self.agent.grounded_ticks = 0;
        }
        self.agent.mode = if effective_in_operator {
            MoveMode::OperatorSling
        } else if pose.in_archwing {
            MoveMode::Flight3D
        } else if grounded {
            MoveMode::ParkourGround
        } else {
            MoveMode::ParkourAir
        };

        // 3. Apply LocomotionPolicy & settle windows into TasPlanner MPC config.
        let active_vehicle = if pose.in_archwing {
            VehicleKind::Archwing
        } else if pose.in_vehicle {
            VehicleKind::KDrive
        } else if effective_in_operator {
            VehicleKind::Operator
        } else {
            VehicleKind::None
        };
        if inp.close_combat_active {
            self.last_close_combat_ms = Some(inp.now_ms);
        }

        self.planner.mpc_cfg.allow_operator = inp.policy.allow_operator;
        self.planner.mpc_cfg.allow_titania = inp.policy.frame_ability_enabled(FrameKind::Titania);
        self.planner.mpc_cfg.allow_wukong = inp.policy.frame_ability_enabled(FrameKind::Wukong);
        self.planner.mpc_cfg.allow_volt = inp.policy.frame_ability_enabled(FrameKind::Volt);
        self.planner.mpc_cfg.allow_gauss = inp.policy.frame_ability_enabled(FrameKind::Gauss);
        self.planner.mpc_cfg.allow_nova = inp.policy.frame_ability_enabled(FrameKind::Nova);
        self.planner.mpc_cfg.allow_zephyr = inp.policy.frame_ability_enabled(FrameKind::Zephyr);
        self.planner.mpc_cfg.interact_stop = inp.interact_stop;
        self.planner.mpc_cfg.combat_stop = inp.combat_stop;
        self.planner.mpc_cfg.active_vehicle = active_vehicle;
        self.planner.mpc_cfg.suppress_ballistic_impulse = Self::should_suppress_ballistic_impulse(
            inp.close_combat_active,
            self.last_close_combat_ms,
            self.last_horiz_escape_ms,
            inp.now_ms,
        );

        // 4. Plan receding-horizon MPC / EscapeSolver step.
        let mut plan = self
            .planner
            .plan_step_dt_with_navmesh(&self.agent, inp.goal, dt, &inp.world, inp.navmesh);

        let move_dir = self
            .planner
            .air_field()
            .map(|af| af.descent_dir_los(pose.player_pos, inp.world.geom))
            .unwrap_or_else(|| {
                norm3([
                    inp.goal[0] - pose.player_pos[0],
                    inp.goal[1] - pose.player_pos[1],
                    inp.goal[2] - pose.player_pos[2],
                ])
            });

        // 5. Evaluate 2-tier GuardOrchestrator (SafetySession -> Transition -> ActionNavigation).
        if inp.focused && inp.attached && speed < 0.5 {
            self.zero_speed_s = (self.zero_speed_s + dt).min(60.0);
        } else {
            self.zero_speed_s = 0.0;
        }
        let plan_is_escape = is_escape_plan(&plan);
        let plan_is_flat_ballistic = matches!(
            plan.action,
            TasAction::BulletJump { pitch, .. } if pitch <= 0.15
        ) || matches!(plan.action, TasAction::VoidSling { .. });
        let plan_arc_blocked = !plan_is_escape
            && plan_is_flat_ballistic
            && plan.candidates.first().is_some_and(|c| !c.feasible)
            && plan.candidates.iter().any(|c| c.feasible);

        let guard_ctx = GuardContext {
            window_focused: inp.focused,
            process_attached: inp.attached,
            is_downed: inp.downed,
            in_cinematic: inp.in_cinematic,
            in_nullifier_bubble: false,
            mode_desynced: false,
            arc_blocked: plan_arc_blocked,
            landing_has_support: !plan_arc_blocked,
            proposed_landing: plan.trajectory.last().copied(),
            respawn_pits: inp.world.pits.to_vec(),
            requires_pre_align: plan.action.needs_camera_impulse(),
            camera_angular_error_rad: 0.0,
            stuck_duration_s: self.zero_speed_s,
            hold_zone_exempt_stuck: false,
            near_goal: d3(pose.player_pos, inp.goal) <= 4.0,
        };
        let guard_verdict = self.guards.evaluate(&guard_ctx);

        let mut guard_release_all = false;
        let mut guard_suppress_abilities = false;
        let mut guard_clear_hold = false;
        let mut guard_sprint_only = false;

        match &guard_verdict {
            GuardVerdict::Allow => {}
            GuardVerdict::Constrain {
                allow_abilities,
                sprint_only,
                ..
            } => {
                if !allow_abilities {
                    guard_suppress_abilities = true;
                }
                if *sprint_only {
                    guard_sprint_only = true;
                }
            }
            GuardVerdict::Deny { .. } => {
                guard_suppress_abilities = true;
                guard_sprint_only = true;
            }
            GuardVerdict::Override { action, .. } => match action {
                GuardOverrideAction::ReleaseAll => {
                    guard_release_all = true;
                    guard_suppress_abilities = true;
                    guard_clear_hold = true;
                }
                GuardOverrideAction::ExitFlightOrOperator => {
                    guard_clear_hold = true;
                }
                GuardOverrideAction::TriggerEscape => {
                    if !is_escape_plan(&plan) {
                        let af = self.planner.air_field().cloned();
                        self.planner.escape_solver.allow_operator = inp.policy.allow_operator;
                        if let Some(sol) = self.planner.escape_solver.solve_with_field(
                            &self.agent,
                            move_dir,
                            inp.goal,
                            af.as_ref(),
                            self.planner.profile,
                            &self.planner.physics,
                            &inp.world,
                        ) {
                            plan = TasMpcPlan {
                                action: sol.action,
                                trajectory: sol.trajectory,
                                compute_us: 120,
                                eval_branches: sol.evaluated_count,
                                min_clearance: sol.min_clearance,
                                mode: self.agent.mode,
                                best_cost: plan.best_cost,
                                candidates: sol.candidates,
                            };
                        }
                    }
                }
                GuardOverrideAction::HoldRevive | GuardOverrideAction::SkipCinematic => {}
            },
        }

        // Record horizontal EscapeSolver activation for the 600 ms post-escape settle window
        // (explicitly excluding vertical pit/shaft escapes).
        if is_horizontal_escape(&plan) {
            self.last_horiz_escape_ms = Some(inp.now_ms);
        }

        // 6. Step LocomotionCoordinator with sanitized pose + policy.
        let dist_to_goal_m = d3(pose.player_pos, inp.goal);
        let nav_source = if self.planner.active_topology() == WorldTopology::Landscape {
            NavDirectionSource::LandscapeSky {
                dir: move_dir,
                local_goal: inp.goal,
                sky_clear_m: dist_to_goal_m,
                ceiling_clearance_m: 8.0,
            }
        } else {
            NavDirectionSource::IndoorCorridor {
                dir: move_dir,
                local_goal: self
                    .planner
                    .air_field()
                    .map_or(inp.goal, |af| af.local_goal()),
                corridor_straight_m: dist_to_goal_m,
                ceiling_clearance_m: 8.0,
            }
        };
        let snapshot = CapabilitySnapshot {
            vehicle: active_vehicle,
            operator_available: inp.policy.allow_operator,
            frame_energy: pose.energy,
            operator_energy: self.agent.sling_energy,
            speed_buff_remaining_s: self.agent.buff_remaining_s,
            ..CapabilitySnapshot::default()
        };
        let loco_ctx = LocomotionCtx {
            state: self.agent,
            pose,
            snapshot,
            policy: inp.policy,
            nav: nav_source,
            params: self.planner.physics.abilities,
            dist_to_goal_m,
            upcoming_turn_deg: 0.0,
            los_clear_m: dist_to_goal_m,
            valid_landing_floor: true,
            approaching_cave_or_interact: inp.interact_stop.is_some(),
            cave_or_interact_dist_m: inp
                .interact_stop
                .map(|s| d3(pose.player_pos, s)),
            small_obstacle_ahead: plan.min_clearance < 0.65,
            now_ms: inp.now_ms,
            dt_s: dt,
        };
        let coord_out = self.coordinator.tick(&loco_ctx);

        // 7. Enforce guard overrides & policy on final directive outputs.
        let directive_action = Self::enforce_action_policy(
            plan.action,
            move_dir,
            guard_release_all,
            guard_sprint_only,
            inp.policy.allow_operator,
        );

        if !guard_release_all {
            match directive_action {
                Some(TasAction::DoubleJump { .. } | TasAction::BrakeDoubleJump) => {
                    self.agent.air_jumps = self.agent.air_jumps.saturating_sub(1);
                }
                Some(TasAction::AirRoll { .. } | TasAction::GlideRoll { .. }) => {
                    self.agent.air_roll_ok = false;
                }
                Some(act @ TasAction::GroundRoll { .. }) => {
                    if self.prev_directive_kind != Some(act.kind_id()) {
                        self.agent.action_lock_s = self.agent.action_lock_s.max(0.24);
                    }
                }
                _ => {}
            }
            self.prev_directive_kind = directive_action.map(TasAction::kind_id);
        } else {
            self.prev_directive_kind = None;
        }

        let one_shot_scan = Self::filter_one_shot_scan(
            guard_release_all,
            guard_suppress_abilities,
            None,
            coord_out.transition_key_down,
        );
        let hold_ability_scan = (!guard_release_all
            && !guard_suppress_abilities
            && !guard_clear_hold)
            .then_some(coord_out.hold_scan_code)
            .flatten();

        let next_impulse_in_ms = if directive_action.is_some_and(TasAction::needs_camera_impulse) {
            0.0
        } else {
            180.0
        };

        MovementTickDirective {
            active: !guard_release_all,
            allow_operator: inp.policy.allow_operator,
            action: directive_action,
            move_dir,
            next_impulse_in_ms,
            one_shot_scan,
            hold_ability_scan,
            plan,
            guard_verdict,
        }
    }

    /// Returns whether `[5]` Transference may be requested under `LocomotionPolicy`.
    #[inline]
    pub fn allow_transference_toggle(
        allow_operator: bool,
        in_operator: bool,
        require_in_operator: bool,
    ) -> bool {
        allow_operator && (!require_in_operator || in_operator)
    }

    /// Returns whether ballistic parkour impulses must be suppressed during close combat,
    /// the `350 ms` post-combat settle window, or the `600 ms` post-escape settle window.
    #[inline]
    pub fn should_suppress_ballistic_impulse(
        close_combat_active: bool,
        last_close_combat_ms: Option<u64>,
        last_horiz_escape_ms: Option<u64>,
        now_ms: u64,
    ) -> bool {
        let post_combat_settle = last_close_combat_ms
            .is_some_and(|t| now_ms.saturating_sub(t) < POST_COMBAT_SETTLE_MS);
        let post_escape_settle = last_horiz_escape_ms
            .is_some_and(|t| now_ms.saturating_sub(t) < POST_ESCAPE_SUPPRESS_MS);
        close_combat_active || post_combat_settle || post_escape_settle
    }

    /// Applies guard overrides (`ReleaseAll`, `sprint_only`) and `allow_operator` policy to an action.
    pub fn enforce_action_policy(
        action: TasAction,
        move_dir: [f32; 3],
        guard_release_all: bool,
        guard_sprint_only: bool,
        allow_operator: bool,
    ) -> Option<TasAction> {
        if guard_release_all
            || (matches!(action, TasAction::TransferenceToggle) && !allow_operator)
        {
            return None;
        }
        if guard_sprint_only
            && matches!(
                action,
                TasAction::BulletJump { .. }
                    | TasAction::GroundRoll { .. }
                    | TasAction::AirRoll { .. }
                    | TasAction::GlideRoll { .. }
                    | TasAction::Slide { .. }
                    | TasAction::VoidSling { .. }
            )
        {
            let len = move_dir[0].hypot(move_dir[2]);
            let dir = if len > 1e-4 {
                [move_dir[0] / len, move_dir[2] / len]
            } else {
                [0.0, 1.0]
            };
            return Some(TasAction::Sprint { dir });
        }
        Some(action)
    }

    /// Filters one-shot ability/transition scan taps under guard suppression and strips `SCAN_5`
    /// so `LocomotionCoordinator` never double-toggles `[5]` Transference.
    #[inline]
    pub fn filter_one_shot_scan(
        guard_release_all: bool,
        guard_suppress_abilities: bool,
        vehicle_scan_tap: Option<u16>,
        transition_key_down: Option<u16>,
    ) -> Option<u16> {
        if guard_release_all || guard_suppress_abilities {
            None
        } else {
            vehicle_scan_tap.or(transition_key_down.filter(|&sc| sc != SCAN_5))
        }
    }
}

fn detect_grounded(
    pos: [f32; 3],
    vel: [f32; 3],
    speed: f32,
    still_ticks: u32,
    world: &TasWorldRef<'_>,
) -> bool {
    if (still_ticks >= 2 && speed < 0.35) || still_ticks >= 6 {
        return true;
    }
    world.geom.map_or(vel[1].abs() < 0.8, |g| {
        if vel[1].abs() >= 2.5 {
            return false;
        }
        const OFFSETS: [[f32; 2]; 5] = [
            [0.0, 0.0],
            [0.28, 0.0],
            [-0.28, 0.0],
            [0.0, 0.28],
            [0.0, -0.28],
        ];
        OFFSETS.iter().any(|&[ox, oz]| {
            let a = [pos[0] + ox, pos[1] + 0.45, pos[2] + oz];
            let b = [pos[0] + ox, pos[1] - 0.55, pos[2] + oz];
            g.raycast(a, b).is_some()
        })
    })
}

fn is_escape_plan(plan: &TasMpcPlan) -> bool {
    plan.candidates.iter().any(|c| {
        c.chosen
            && (c.reject_reason == "stuck_escape"
                || c.reject_reason == "vertical_pit_escape"
                || c.reject_reason == "crouch_overhang_escape"
                || c.reject_reason == "shaft_lip_exit"
                || c.name.contains('@'))
    })
}

fn is_horizontal_escape(plan: &TasMpcPlan) -> bool {
    plan.candidates.iter().any(|c| {
        c.chosen
            && !matches!(
                c.reject_reason.as_str(),
                "vertical_pit_escape" | "shaft_lip_exit"
            )
            && (c.reject_reason == "stuck_escape"
                || c.reject_reason == "crouch_overhang_escape"
                || c.name.contains('@'))
    })
}

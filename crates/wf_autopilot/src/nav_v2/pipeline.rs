//! Unified deterministic Nav v2 coordinator (`#165`) composing all clean-slate navigation layers:
//! - `HazardDetector` (`#160`) + `IndoorNavMesh` O(1) area marking & `DynamicCostBox` avoidance
//! - `GoalRouter` (`#160`, indoor full-mission corridor + `HUD Waypoint` branch bias) and
//!   `LandscapeTopologyBridge` (`#164`, outdoor `TerrainSkyRouter` + cave handoff)
//! - `TacticalSkillExecutor` (`#161`) with `CompositeNavV2Extension`:
//!   1. `HazardRecovery` (`#162`)
//!   2. `FlightFollow` + `K-Drive` (`#164`)
//!   3. `PrecisionArrival` + Combat Standoff (`#163`)
//!   4. `GuidedClimb` / `GuidedDrop` / `Vault` / `WallHopShaft` (`#162`)
//!   5. Core `ParkourLaunch` / `AirChain` / `CornerSlideRoll` (`#161`)
//! - `PolicyAdapter` (`#164`) strict `LocomotionPolicy` sanitization (`allow_operator == false`
//!   never emits `[5]` / `TransferenceToggle` / `VoidSling`)
//! - `TelemetrySanitizer` (`#160`) for true torso-height `live_clearance_m`, signed `goal_angle_deg`,
//!   and `dt`-filtered camera kinematics.

use std::time::Instant;

use wf_proto::{CapabilitySnapshot, FrameKind, LocomotionPolicy, WorldTopology};
use wf_spatial::d3;
use wf_spatial::landscape::{detect_world_topology, LandscapeConfig};
use wf_spatial::local_3d::Local3DPath;
use wf_spatial::navmesh::{IndoorNavMesh, AREA_HAZARD};
use wf_spatial::physics::PhysicsModel;
use wf_spatial::physx::{DynamicObstacle, Geometry};
use wf_spatial::reachability::{ReachabilityCapabilities, ReachabilityTable};

use crate::abilities::AbilityBuildParams;
use crate::goal_router::{
    CorridorRebuildEvent, GoalRouteInput, GoalRouter, TelemetrySanitizer, GOAL_CHANGED_DIST_M,
};
use crate::nav_v2::adapters::{
    AbilityTrigger, LandscapeTopologyBridge, PolicyAdapter, PolicyAdapterInput,
    SCAN_ARCHWING_LAUNCHER, SCAN_KDRIVE_LAUNCHER,
};
use crate::nav_v2::ahead::AheadWindow;
use crate::nav_v2::arrival::{
    ArrivalDecision, ArrivalInput, ArrivalTargetKind, PrecisionArrivalController,
};
use crate::nav_v2::executor::{
    SkillContext, SkillDirective, SkillExtension, SkillState, SkillTickInput,
    TacticalSkillExecutor,
};
use crate::nav_v2::vertical_recovery::{
    VerticalAndRecoveryController, VerticalRecoveryContext,
};
use crate::physics::TasPhysics;
use crate::session_hazards::{HazardDetector, HazardTickInput, SessionHazard, SessionHazardKind};
use crate::state::{AgentState, MoveMode, MovementProfile, TasAction};
use crate::tas_arbiter::camera_basis_from_matrix;

const GRAVITY_M_S2: f32 = 19.6;
const LANDSCAPE_OFF_CORRIDOR_XZ_M: f32 = 15.0;

/// Per-tick immutable inputs handed into [`NavV2Pipeline::tick`].
#[derive(Clone, Copy)]
pub struct NavV2TickInput<'a> {
    pub state: &'a AgentState,
    pub mission_goal: [f32; 3],
    pub hud_waypoint: Option<[f32; 3]>,
    pub stop_goal: Option<[f32; 3]>,
    pub arrival_target_kind: ArrivalTargetKind,
    pub interact_radius_m: f32,
    pub combat_target: Option<[f32; 3]>,
    pub combat_owns_camera: bool,
    pub camera_matrix: [f32; 16],
    pub now_s: f32,
    pub dt_s: f32,
    pub geom: Option<&'a Geometry>,
    pub navmesh: Option<&'a IndoorNavMesh>,
    pub dynamics: &'a [DynamicObstacle],
    pub pits: &'a [([f32; 3], [f32; 3])],
    pub policy: &'a LocomotionPolicy,
    pub capabilities: &'a CapabilitySnapshot,
    pub profile: MovementProfile,
    pub ability_params: AbilityBuildParams,
    pub speed_scale: f32,
    pub interact_active: bool,
    pub waiting_for_opening_door: bool,
    pub suppress_teleport: bool,
    pub suppress_cam_kinematics: bool,
    pub gauss_rush_active: bool,
    pub in_operator: bool,
    pub in_archwing: bool,
    pub in_kdrive: bool,
}

/// Complete deterministic per-tick output of [`NavV2Pipeline::tick`].
#[derive(Clone, Debug)]
pub struct NavV2TickOutput {
    pub directive: SkillDirective,
    pub active_path: Local3DPath,
    pub route_rebuilt: Option<CorridorRebuildEvent>,
    pub route_generation: u64,
    pub ahead: AheadWindow,
    pub live_clearance_m: f32,
    pub goal_angle_deg: f32,
    pub cam_vel: f32,
    pub cam_accel: f32,
    pub cam_vel_yaw: f32,
    pub cam_vel_pitch: f32,
    pub hold_keys_released: bool,
    pub ready_to_interact: bool,
    pub ability_trigger: Option<AbilityTrigger>,
    pub active_hazards: Vec<SessionHazard>,
    pub recovery_active: bool,
    pub needs_door_console_escalation: bool,
    pub locked_door_center: Option<[f32; 3]>,
    pub topology: WorldTopology,
    pub should_dismount_vehicle: bool,
    pub compute_us: u64,
}

/// Priority-ordered composite [`SkillExtension`] wiring all Wave 3 skills into
/// [`TacticalSkillExecutor::tick_with_extension`]:
/// 1. `HazardRecovery` -> [`VerticalAndRecoveryController`]
/// 2. `FlightFollow` / `K-Drive` -> [`PolicyAdapter`]
/// 3. `PrecisionArrival` / Combat standoff -> [`PrecisionArrivalController`]
/// 4. `GuidedClimb` / `GuidedDrop` / `Vault` / `WallHopShaft` -> [`VerticalAndRecoveryController`]
pub struct CompositeNavV2Extension<'a, 'b> {
    vertical_recovery: &'a mut VerticalAndRecoveryController,
    vertical_env: VerticalRecoveryContext<'b>,
    policy_adapter: &'a mut PolicyAdapter,
    policy_ctx: PolicyAdapterInput<'b>,
    arrival: &'a mut PrecisionArrivalController,
    arrival_inp: ArrivalInput,
    arrival_decision: Option<ArrivalDecision>,
    ability_trigger: Option<AbilityTrigger>,
    vehicle_trigger: Option<AbilityTrigger>,
}

impl<'a, 'b> CompositeNavV2Extension<'a, 'b> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        vertical_recovery: &'a mut VerticalAndRecoveryController,
        vertical_env: VerticalRecoveryContext<'b>,
        policy_adapter: &'a mut PolicyAdapter,
        policy_ctx: PolicyAdapterInput<'b>,
        arrival: &'a mut PrecisionArrivalController,
        arrival_inp: ArrivalInput,
    ) -> Self {
        Self {
            vertical_recovery,
            vertical_env,
            policy_adapter,
            policy_ctx,
            arrival,
            arrival_inp,
            arrival_decision: None,
            ability_trigger: None,
            vehicle_trigger: None,
        }
    }

    pub fn arrival_decision(&self) -> Option<ArrivalDecision> {
        self.arrival_decision
    }

    pub fn ability_trigger(&self) -> Option<AbilityTrigger> {
        self.ability_trigger
    }

    pub fn vehicle_trigger(&self) -> Option<AbilityTrigger> {
        self.vehicle_trigger
    }
}

impl SkillExtension for CompositeNavV2Extension<'_, '_> {
    fn try_hazard_recovery(&mut self, ctx: &SkillContext<'_>) -> Option<SkillDirective> {
        self.vertical_recovery
            .try_hazard_recovery(ctx, &self.vertical_env)
    }

    fn try_flight_follow(&mut self, ctx: &SkillContext<'_>) -> Option<SkillDirective> {
        self.ability_trigger = self
            .policy_adapter
            .evaluate_ability_modifier(ctx, &self.policy_ctx);
        self.vehicle_trigger = self
            .policy_adapter
            .try_vehicle_launch(ctx, &self.policy_ctx);
        self.policy_adapter
            .try_flight_follow(ctx, &self.policy_ctx)
            .or_else(|| self.policy_adapter.try_kdrive_steer(ctx, &self.policy_ctx))
    }

    fn try_precision_arrival(&mut self, ctx: &SkillContext<'_>) -> Option<SkillDirective> {
        let dec = self.arrival.evaluate(ctx, &self.arrival_inp)?;
        self.arrival_decision = Some(dec);
        // Suppress offensive/mobility abilities during precision braking, keeping only Razorwing exit.
        if self
            .ability_trigger
            .is_some_and(|t| t.reason != "titania_razorwing_exit")
        {
            self.ability_trigger = None;
        }
        self.vehicle_trigger = None;
        Some(dec.directive)
    }

    fn try_parkour_edge(&mut self, ctx: &SkillContext<'_>) -> Option<SkillDirective> {
        let dir = self
            .vertical_recovery
            .try_parkour_edge(ctx, &self.vertical_env)?;
        if self.ability_trigger.is_some_and(|t| !t.non_blocking) {
            self.ability_trigger = None;
        }
        // In open-world Landscape, SkyCorridor launch segments are tagged HighClimbOrFlight:
        // keep Archwing/K-Drive vehicle launcher active so the player deploys into flight!
        if self.policy_ctx.topology != WorldTopology::Landscape {
            self.vehicle_trigger = None;
        }
        Some(dir)
    }
}

/// Clean-slate single-pipeline Nav v2 coordinator owning all routing, skill execution,
/// hazard detection, policy enforcement, and telemetry sanitization state.
pub struct NavV2Pipeline {
    hazards: HazardDetector,
    goal_router: GoalRouter,
    telemetry_sanitizer: TelemetrySanitizer,
    landscape_bridge: Option<LandscapeTopologyBridge>,
    executor: TacticalSkillExecutor,
    vertical_recovery: VerticalAndRecoveryController,
    arrival: PrecisionArrivalController,
    policy_adapter: PolicyAdapter,
    reachability: ReachabilityTable,
    physics_model: PhysicsModel,
    last_geom_ptr: usize,
    base_topology: WorldTopology,
    active_topology: WorldTopology,
    landscape_corridor: Option<Local3DPath>,
    landscape_goal: [f32; 3],
    landscape_rebuilds: u64,
    model_vy: f32,
    jump_expected_grace_s: f32,
    last_move_dir_xz: [f32; 2],
    last_navmesh_baked_tiles: usize,
    last_navmesh_link_count: usize,
    last_locked_door_replan_center: Option<[f32; 3]>,
    prev_cam_yaw_pitch: Option<(f32, f32)>,
}

impl Default for NavV2Pipeline {
    fn default() -> Self {
        Self::new()
    }
}

impl NavV2Pipeline {
    pub fn new() -> Self {
        let physics_model = TasPhysics::default().model;
        Self {
            hazards: HazardDetector::new(),
            goal_router: GoalRouter::new(),
            telemetry_sanitizer: TelemetrySanitizer::new(),
            landscape_bridge: None,
            executor: TacticalSkillExecutor::new(),
            vertical_recovery: VerticalAndRecoveryController::new(),
            arrival: PrecisionArrivalController::new(),
            policy_adapter: PolicyAdapter::default(),
            reachability: ReachabilityTable::default_calibrated().clone(),
            physics_model,
            last_geom_ptr: 0,
            base_topology: WorldTopology::Indoor,
            active_topology: WorldTopology::Indoor,
            landscape_corridor: None,
            landscape_goal: [f32::NAN; 3],
            landscape_rebuilds: 0,
            model_vy: 0.0,
            jump_expected_grace_s: 0.0,
            last_move_dir_xz: [0.0, 0.0],
            last_navmesh_baked_tiles: 0,
            last_navmesh_link_count: 0,
            last_locked_door_replan_center: None,
            prev_cam_yaw_pitch: None,
        }
    }

    /// Resets all mission-scoped routing, hazard, recovery, arrival, and camera telemetry state
    /// (call when a new mission / world geometry loads or a run restarts).
    pub fn reset(&mut self) {
        self.hazards.reset();
        self.goal_router.reset();
        self.telemetry_sanitizer.reset();
        if let Some(b) = &mut self.landscape_bridge {
            b.reset();
        }
        self.executor.reset();
        self.vertical_recovery.reset();
        self.arrival.reset();
        self.landscape_corridor = None;
        self.landscape_goal = [f32::NAN; 3];
        self.landscape_rebuilds = 0;
        self.model_vy = 0.0;
        self.jump_expected_grace_s = 0.0;
        self.last_move_dir_xz = [0.0, 0.0];
        self.last_navmesh_baked_tiles = 0;
        self.last_navmesh_link_count = 0;
        self.last_locked_door_replan_center = None;
        self.prev_cam_yaw_pitch = None;
    }

    /// Clears temporary `LockedDoor` hazards after a console hack or pressure plate completes.
    pub fn clear_door_hazards(&mut self) {
        self.hazards.clear_door_hazards();
        self.last_locked_door_replan_center = None;
    }

    /// Resets camera finite-difference history (e.g. during pause or focus loss).
    pub fn reset_cam_telemetry(&mut self) {
        self.telemetry_sanitizer.reset();
        self.prev_cam_yaw_pitch = None;
    }

    pub fn hazards(&self) -> &HazardDetector {
        &self.hazards
    }

    pub fn hazards_mut(&mut self) -> &mut HazardDetector {
        &mut self.hazards
    }

    pub fn goal_router(&self) -> &GoalRouter {
        &self.goal_router
    }

    pub fn executor(&self) -> &TacticalSkillExecutor {
        &self.executor
    }

    pub fn vertical_recovery(&self) -> &VerticalAndRecoveryController {
        &self.vertical_recovery
    }

    pub fn arrival(&self) -> &PrecisionArrivalController {
        &self.arrival
    }

    pub fn reachability(&self) -> &ReachabilityTable {
        &self.reachability
    }

    pub fn active_topology(&self) -> WorldTopology {
        self.active_topology
    }

    pub fn route_generation(&self) -> u64 {
        self.goal_router.rebuild_count() + self.landscape_rebuilds
    }

    /// Executes one deterministic Nav v2 planning tick (`< 0.2 ms` steady state).
    pub fn tick(&mut self, inp: &NavV2TickInput<'_>) -> NavV2TickOutput {
        let t0 = Instant::now();
        let dt = if inp.dt_s.is_finite() {
            inp.dt_s.clamp(0.001, 0.25)
        } else {
            1.0 / 60.0
        };
        let st = inp.state;

        // 1. Update physics-residual HazardDetector and stamp permanent session hazards onto IndoorNavMesh.
        let expected_vy = self.advance_expected_vy(st.grounded, dt);
        let newly_stamped = self.hazards.update(&HazardTickInput {
            now_s: inp.now_s,
            dt_s: dt,
            pos: st.pos,
            vel: st.vel,
            grounded: st.grounded,
            expected_vy,
            desired_dir_xz: self.last_move_dir_xz,
            suppress_teleport: inp.suppress_teleport,
            dynamics: inp.dynamics,
        });
        self.sync_hazards_to_navmesh(inp.navmesh, &newly_stamped, inp.now_s);

        // 2. Refresh world topology & LandscapeTopologyBridge on geometry pointer change.
        let geom_ptr = inp.geom.map_or(0, |g| g as *const Geometry as usize);
        if geom_ptr != self.last_geom_ptr {
            self.last_geom_ptr = geom_ptr;
            self.base_topology = inp
                .geom
                .map_or(WorldTopology::Indoor, detect_world_topology);
            self.landscape_bridge = if self.base_topology == WorldTopology::Landscape {
                inp.geom
                    .and_then(|g| LandscapeTopologyBridge::from_geometry(g, LandscapeConfig::default(), 6.0))
            } else {
                None
            };
            self.landscape_corridor = None;
            self.landscape_goal = [f32::NAN; 3];
            self.last_navmesh_baked_tiles = 0;
            self.last_navmesh_link_count = 0;
            self.last_locked_door_replan_center = None;
        }

        let (effective_topology, should_dismount_vehicle) =
            if self.base_topology == WorldTopology::Landscape {
                if let (Some(bridge), Some(g)) = (&mut self.landscape_bridge, inp.geom) {
                    let upd = bridge.update(g, st.pos, Some(inp.mission_goal));
                    (upd.topology, upd.should_dismount_vehicle)
                } else {
                    (WorldTopology::Landscape, false)
                }
            } else {
                (WorldTopology::Indoor, false)
            };
        self.active_topology = effective_topology;

        // 3. Lazily rebuild Kinodynamic ReachabilityTable on speed_scale / capability changes.
        let eff_frame = inp.policy.effective_frame(inp.capabilities.frame);
        let near_interact = inp.stop_goal.is_some_and(|g| d3(st.pos, g) < 10.0)
            || should_dismount_vehicle;
        let policy_probe = PolicyAdapterInput {
            policy: inp.policy,
            capabilities: inp.capabilities,
            topology: effective_topology,
            near_interact,
            in_operator: inp.in_operator && inp.policy.allow_operator,
            in_archwing: inp.in_archwing,
            in_kdrive: inp.in_kdrive,
            small_obstacle_ahead: false,
            gauss_rush_active: inp.gauss_rush_active,
            params: inp.ability_params,
        };
        let allow_flight_3d = st.mode == MoveMode::Flight3D
            || st.in_water
            || PolicyAdapter::resolve_active_flight_kind(st, &policy_probe).is_some()
            || matches!(
                inp.profile,
                MovementProfile::Flight3D
                    | MovementProfile::TitaniaFlight
                    | MovementProfile::WukongCloud
            );
        let reach_caps = ReachabilityCapabilities {
            speed_scale: if inp.speed_scale.is_finite() {
                inp.speed_scale.clamp(0.5, 2.5)
            } else {
                1.0
            },
            allow_void_sling: inp.policy.allow_operator && inp.capabilities.operator_available,
            allow_flight_3d,
            flight_speed_m_s: if eff_frame == FrameKind::Wukong {
                22.0
            } else {
                20.0
            },
            sling_range_m: 20.0,
        };
        if self.reachability.needs_rebuild(reach_caps) {
            self.reachability = ReachabilityTable::build(&self.physics_model, reach_caps);
        }

        // 4. Route corridor: LandscapeTopologyBridge outdoors, GoalRouter indoors.
        let (mut active_path, mut route_rebuilt) = if effective_topology == WorldTopology::Landscape
            && self.landscape_bridge.is_some()
        {
            self.update_landscape_corridor(inp)
        } else {
            self.goal_router.set_grounded(st.grounded);
            let upd = self.goal_router.update(&GoalRouteInput {
                pos: st.pos,
                mission_goal: inp.mission_goal,
                hud_waypoint: inp.hud_waypoint,
                now_s: inp.now_s,
                geom: inp.geom,
                navmesh: inp.navmesh,
                dynamics: inp.dynamics,
                pits: inp.pits,
                hazards: &self.hazards,
                reach: &self.reachability,
                allow_flight_los: allow_flight_3d,
            });
            (upd.path.clone(), upd.rebuilt)
        };
        if route_rebuilt.is_some() {
            // Drop any climb/drop latched to the previous corridor so we never sprint backwards
            // toward an obsolete launch pad after GoalChanged / OffCorridor rebuilds.
            self.vertical_recovery.clear_active_parkour();
        }

        // 5. Measure live torso-height Wall Clearance and 30 m AheadWindow.
        let live_clearance_m = TelemetrySanitizer::live_clearance(st.pos, inp.geom);
        let lookahead_m = (st.speed_xz() * 0.30).clamp(2.2, 5.5);
        let mut ahead = AheadWindow::compute(
            st.pos,
            &active_path,
            inp.stop_goal,
            lookahead_m,
            inp.geom,
            inp.dynamics,
        );

        // 6. Execute TacticalSkillExecutor with strict-priority CompositeNavV2Extension.
        let policy_ctx = PolicyAdapterInput {
            small_obstacle_ahead: live_clearance_m < 0.65,
            ..policy_probe
        };
        let vertical_env = VerticalRecoveryContext {
            now_s: inp.now_s,
            navmesh: inp.navmesh,
            hazards: Some(&self.hazards),
            reach: Some(&self.reachability),
            interact_active: inp.interact_active,
            waiting_for_opening_door: inp.waiting_for_opening_door,
        };
        let arrival_inp = ArrivalInput {
            stop_goal: inp.stop_goal,
            target_kind: inp.arrival_target_kind,
            interact_radius_m: inp.interact_radius_m,
            combat_target: inp.combat_target,
            combat_owns_camera: inp.combat_owns_camera,
        };
        let skill_inp = SkillTickInput {
            state: st,
            path: &active_path,
            geom: inp.geom,
            dynamics: inp.dynamics,
            profile: inp.profile,
            stop_goal: inp.stop_goal,
            dt_s: dt,
            ahead: Some(ahead),
        };

        let mut ext = CompositeNavV2Extension::new(
            &mut self.vertical_recovery,
            vertical_env,
            &mut self.policy_adapter,
            policy_ctx,
            &mut self.arrival,
            arrival_inp,
        );
        let mut directive = self.executor.tick_with_extension(&skill_inp, &mut ext);
        let arrival_dec = ext.arrival_decision();
        let raw_ability_trigger = ext.ability_trigger().or_else(|| ext.vehicle_trigger());
        drop(ext);

        // 7. Drain VerticalAndRecoveryController signals (immediate replan & locked-door escalation).
        let signals = self.vertical_recovery.take_signals();
        if signals.request_replan {
            let duplicate_door_replan = signals.needs_door_console_escalation
                && signals.locked_door_center.is_some_and(|c| {
                    self.last_locked_door_replan_center
                        .is_some_and(|prev| d3(prev, c) < 2.0)
                });
            let near_updraft = self.hazards.active_hazards(inp.now_s).iter().any(|h| {
                h.kind == SessionHazardKind::UpdraftCylinder
                    && d3(st.pos, h.center) <= h.radius_m + 3.0
            });
            // A completed StaticPin step-out when still squarely on a valid full-mission corridor
            // does not need to throw away and rebuild the entire route.
            let redundant_static_pin_replan = !signals.needs_door_console_escalation
                && signals.penalized_link_id.is_none()
                && !near_updraft
                && !active_path.partial
                && !self.goal_router.using_hud_fallback()
                && ahead.lateral_err_m.abs() <= 5.5
                && (st.pos[1] - ahead.projected_pt[1]).abs() <= 4.5;
            if !duplicate_door_replan && !redundant_static_pin_replan {
                if signals.needs_door_console_escalation {
                    self.last_locked_door_replan_center = signals.locked_door_center;
                }
                self.goal_router.request_replan();
                if route_rebuilt.is_none() && effective_topology == WorldTopology::Indoor {
                    let upd = self.goal_router.update(&GoalRouteInput {
                        pos: st.pos,
                        mission_goal: inp.mission_goal,
                        hud_waypoint: inp.hud_waypoint,
                        now_s: inp.now_s,
                        geom: inp.geom,
                        navmesh: inp.navmesh,
                        dynamics: inp.dynamics,
                        pits: inp.pits,
                        hazards: &self.hazards,
                        reach: &self.reachability,
                        allow_flight_los: allow_flight_3d,
                    });
                    active_path = upd.path.clone();
                    route_rebuilt = upd.rebuilt;
                    if route_rebuilt.is_some() {
                        self.vertical_recovery.clear_active_parkour();
                    }
                    ahead = AheadWindow::compute(
                        st.pos,
                        &active_path,
                        inp.stop_goal,
                        lookahead_m,
                        inp.geom,
                        inp.dynamics,
                    );
                }
            }
        }

        // 8. Sanitize AbilityTrigger & SkillDirective unconditionally through PolicyAdapter.
        let ability_trigger = raw_ability_trigger
            .filter(|t| {
                !(matches!(t.action, TasAction::TransferenceToggle) && st.transference_cd_s > 0.0)
            })
            .and_then(|t| sanitize_trigger(t, inp.policy));

        if let Some(trig) = ability_trigger {
            let is_vehicle_launcher = matches!(
                trig.scan_code,
                Some(SCAN_ARCHWING_LAUNCHER | SCAN_KDRIVE_LAUNCHER)
            );
            if !trig.non_blocking
                && !is_vehicle_launcher
                && directive.state != SkillState::HazardRecovery
            {
                directive.action = trig.action;
                directive.reason = trig.reason;
                if let TasAction::WormholeCast { target } = trig.action {
                    let d = [target[0] - st.pos[0], target[1] - st.pos[1], target[2] - st.pos[2]];
                    let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                    if n > 1e-3 {
                        directive.look_dir = [d[0] / n, d[1] / n, d[2] / n];
                    }
                } else if let TasAction::VoidSling { yaw, pitch, .. } = trig.action {
                    let (sy, cy) = yaw.sin_cos();
                    let (sp, cp) = pitch.clamp(-1.45, 1.45).sin_cos();
                    directive.look_dir = [sy * cp, sp, cy * cp];
                }
            }
        }

        if PolicyAdapter::sanitize_action(directive.action, inp.policy).is_none() {
            directive.action = TasAction::Sprint {
                dir: directive.move_dir_xz,
            };
        }

        // 9. Advance expected vertical kinematics & desired direction for next tick's HazardDetector.
        self.record_commanded_action(directive.action, st.grounded);
        self.last_move_dir_xz = directive.move_dir_xz;

        // 10. Compute sanitized telemetry via TelemetrySanitizer.
        let basis = camera_basis_from_matrix(&inp.camera_matrix);
        let goal_angle_deg = basis.map_or(0.0, |b| {
            TelemetrySanitizer::goal_angle_deg(b.fwd_xz, ahead.chord_dir_xz)
        });
        let (cam_vel, cam_accel, cam_vel_yaw, cam_vel_pitch) =
            self.sample_camera_telemetry(basis, dt, inp.suppress_cam_kinematics);

        let hold_keys_released = arrival_dec.is_some_and(|d| d.hold_keys_released);
        let ready_to_interact = arrival_dec.is_some_and(|d| d.ready_to_interact);
        let recovery_active = directive.state == SkillState::HazardRecovery;
        let active_hazards = self.hazards.active_hazards(inp.now_s);
        let route_generation = self.route_generation();

        NavV2TickOutput {
            directive,
            active_path,
            route_rebuilt,
            route_generation,
            ahead,
            live_clearance_m,
            goal_angle_deg,
            cam_vel,
            cam_accel,
            cam_vel_yaw,
            cam_vel_pitch,
            hold_keys_released,
            ready_to_interact,
            ability_trigger,
            active_hazards,
            recovery_active,
            needs_door_console_escalation: signals.needs_door_console_escalation,
            locked_door_center: signals.locked_door_center,
            topology: effective_topology,
            should_dismount_vehicle,
            compute_us: t0.elapsed().as_micros() as u64,
        }
    }

    fn advance_expected_vy(&mut self, grounded: bool, dt: f32) -> f32 {
        self.jump_expected_grace_s = (self.jump_expected_grace_s - dt).max(0.0);
        if grounded {
            // Preserve commanded BulletJump/WallHop expected_vy across KeySequencer's ~150 ms
            // launch latency so our own steep climb BulletJump never false-stamps an Updraft.
            if self.jump_expected_grace_s > 0.0 {
                return self.model_vy;
            }
            self.model_vy = 0.0;
            return 0.0;
        }
        let expected = self.model_vy;
        if self.jump_expected_grace_s <= 0.25 {
            self.model_vy = (self.model_vy - GRAVITY_M_S2 * dt).max(-40.0);
        }
        expected
    }

    fn record_commanded_action(&mut self, action: TasAction, grounded: bool) {
        match action {
            TasAction::BulletJump { pitch, .. } if grounded => {
                let vy = 10.5 + 9.0 * pitch.clamp(0.0, 1.45).sin();
                self.model_vy = self.model_vy.max(vy);
                self.jump_expected_grace_s = 0.45;
            }
            TasAction::DoubleJump { .. }
            | TasAction::BrakeDoubleJump
            | TasAction::WallHop { .. } => {
                self.model_vy = self.model_vy.max(11.5);
                self.jump_expected_grace_s = self.jump_expected_grace_s.max(0.35);
            }
            TasAction::VoidSling { pitch, .. } => {
                let vy = (24.0 * pitch.clamp(-0.5, 1.45).sin()).max(6.0);
                self.model_vy = self.model_vy.max(vy);
                self.jump_expected_grace_s = self.jump_expected_grace_s.max(0.40);
            }
            TasAction::FlightThrust3D { dir, .. } => {
                self.model_vy = self.model_vy.max((dir[1] * 22.0).max(4.0));
                self.jump_expected_grace_s = self.jump_expected_grace_s.max(0.25);
            }
            _ => {}
        }
    }

    fn sync_hazards_to_navmesh(
        &mut self,
        navmesh: Option<&IndoorNavMesh>,
        newly_stamped: &[SessionHazard],
        now_s: f32,
    ) {
        let Some(nav) = navmesh else {
            return;
        };
        let baked_tiles = nav.baked_tile_count();
        let link_count = nav.link_count();
        let mesh_grew =
            baked_tiles > self.last_navmesh_baked_tiles || link_count > self.last_navmesh_link_count;
        let mesh_changed =
            baked_tiles != self.last_navmesh_baked_tiles || link_count != self.last_navmesh_link_count;

        if mesh_changed {
            // Re-apply permanent session hazards whenever Stage 1/2/3 mounts or replaces tiles.
            nav.mark_pits(&self.hazards.to_pit_aabbs());
            for h in self.hazards.active_hazards(now_s) {
                if h.kind == SessionHazardKind::UpdraftCylinder {
                    nav.mark_box_area_shared(h.lo, h.hi, AREA_HAZARD);
                }
            }
            if mesh_grew
                && (self.goal_router.using_hud_fallback()
                    || self.goal_router.active_path().is_some_and(|p| p.partial))
            {
                self.goal_router.request_replan();
            }
            self.last_navmesh_baked_tiles = baked_tiles;
            self.last_navmesh_link_count = link_count;
        }

        for h in newly_stamped {
            match h.kind {
                SessionHazardKind::RespawnPit => nav.mark_pits(&[(h.lo, h.hi)]),
                SessionHazardKind::UpdraftCylinder => {
                    nav.mark_box_area_shared(h.lo, h.hi, AREA_HAZARD);
                }
                // LockedDoor stays in HazardDetector::to_dynamic_cost_boxes(now_s) so 10 s expiry
                // and clear_door_hazards() lift the penalty without mutating underlying tile areas.
                SessionHazardKind::LockedDoor => {}
            }
        }
    }

    fn update_landscape_corridor(
        &mut self,
        inp: &NavV2TickInput<'_>,
    ) -> (Local3DPath, Option<CorridorRebuildEvent>) {
        let event = match &self.landscape_corridor {
            None => Some(CorridorRebuildEvent::Initial),
            Some(path) => {
                if d3(inp.mission_goal, self.landscape_goal) > GOAL_CHANGED_DIST_M {
                    Some(CorridorRebuildEvent::GoalChanged)
                } else if min_dist_xz_to_polyline(inp.state.pos, &path.pts)
                    > LANDSCAPE_OFF_CORRIDOR_XZ_M
                {
                    Some(CorridorRebuildEvent::OffCorridor)
                } else {
                    None
                }
            }
        };

        if let Some(ev) = event {
            let planned = self
                .landscape_bridge
                .as_ref()
                .and_then(|b| {
                    b.plan_corridor(
                        inp.geom,
                        inp.state.pos,
                        inp.mission_goal,
                        inp.policy,
                        inp.capabilities,
                    )
                })
                .unwrap_or_else(|| Local3DPath {
                    pts: vec![inp.state.pos, inp.mission_goal],
                    jumps: vec![false],
                    segments: Vec::new(),
                    reached_goal: false,
                    partial: true,
                    expanded_nodes: 0,
                    compute_us: 0,
                });
            self.landscape_corridor = Some(planned);
            self.landscape_goal = inp.mission_goal;
            self.landscape_rebuilds = self.landscape_rebuilds.saturating_add(1);
            (
                self.landscape_corridor.clone().unwrap(),
                Some(ev),
            )
        } else {
            (self.landscape_corridor.clone().unwrap(), None)
        }
    }

    fn sample_camera_telemetry(
        &mut self,
        basis: Option<crate::tas_arbiter::CameraBasis>,
        dt: f32,
        suppress: bool,
    ) -> (f32, f32, f32, f32) {
        let Some(b) = basis else {
            self.telemetry_sanitizer.reset();
            self.prev_cam_yaw_pitch = None;
            return (0.0, 0.0, 0.0, 0.0);
        };
        let yaw = b.fwd_xz[0].atan2(b.fwd_xz[1]);
        let pitch = b.pitch_rad;
        let (cam_vel, cam_accel) =
            self.telemetry_sanitizer
                .sample_cam_accel(yaw, pitch, dt, suppress);
        if suppress
            || !dt.is_finite()
            || dt < TelemetrySanitizer::MIN_CAM_DT_S
            || dt > TelemetrySanitizer::MAX_CAM_DT_S
        {
            self.prev_cam_yaw_pitch = (!suppress).then_some((yaw, pitch));
            return (cam_vel, cam_accel, 0.0, 0.0);
        }
        let (vel_yaw, vel_pitch) = if let Some((py, pp)) = self.prev_cam_yaw_pitch {
            let mut dyaw = yaw - py;
            if dyaw > std::f32::consts::PI {
                dyaw -= std::f32::consts::TAU;
            } else if dyaw < -std::f32::consts::PI {
                dyaw += std::f32::consts::TAU;
            }
            (dyaw / dt, (pitch - pp) / dt)
        } else {
            (0.0, 0.0)
        };
        self.prev_cam_yaw_pitch = Some((yaw, pitch));
        (cam_vel, cam_accel, vel_yaw, vel_pitch)
    }
}

fn sanitize_trigger(trig: AbilityTrigger, policy: &LocomotionPolicy) -> Option<AbilityTrigger> {
    PolicyAdapter::sanitize_action(trig.action, policy)?;
    if let Some(sc) = trig.scan_code {
        PolicyAdapter::sanitize_scan_code(sc, policy)?;
    }
    Some(trig)
}

fn min_dist_xz_to_polyline(p: [f32; 3], pts: &[[f32; 3]]) -> f32 {
    if pts.is_empty() {
        return f32::MAX;
    }
    if pts.len() == 1 {
        return (p[0] - pts[0][0]).hypot(p[2] - pts[0][2]);
    }
    let mut best = f32::MAX;
    for w in pts.windows(2) {
        let dx = w[1][0] - w[0][0];
        let dz = w[1][2] - w[0][2];
        let l2 = dx * dx + dz * dz;
        let t = if l2 > 1e-6 {
            (((p[0] - w[0][0]) * dx + (p[2] - w[0][2]) * dz) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let qx = w[0][0] + dx * t;
        let qz = w[0][2] + dz * t;
        best = best.min((p[0] - qx).hypot(p[2] - qz));
    }
    best
}

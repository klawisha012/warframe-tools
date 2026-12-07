//! `wf_autopilot`: Pure 3D PhysX TAS movement core.
//!
//! - Layer 1 (`air_field`, `hud_waypoint`): Indoor `HUD Waypoint Pipeline` + `Local 3D PhysX Router`
//!   (`plan_local_3d` -> `AirField`), and Open-World `TerrainSkyRouter` + `CaveTransitionDetector` + `SkyRayField`.
//! - Layer 2 (`state`, `physics`, `mpc`, `escape`): Unified multi-mode `AgentState`, `TasPhysics`
//!   wrapping `wf_spatial::physics::PhysicsModel` over 3D `Static World Collision` (`Geometry`),
//!   bounded EMA `SpeedCalibrator`, receding-horizon Beam Search Kinodynamic MPC, and capsule-swept `EscapeSolver`.

pub mod abilities;
pub mod air_field;
pub mod goal_router;
pub mod guards;
pub mod hud_waypoint;
pub mod movement_core;
pub mod mpc;
pub mod nav_v2;
pub mod physics;
pub mod planners;
pub mod session_hazards;
pub mod state;
pub mod tas_arbiter;
pub mod tas_combat;

pub use air_field::{AirField, NavigationCorridor, RespawnPit};
pub use hud_waypoint::{
    HudWaypointConfig, HudWaypointStabilizer, PortalPassthrough, StabilizedWaypoint,
};
pub use movement_core::{MovementCore, MovementTickDirective, MovementTickInput};
pub use mpc::{plan_mpc, TasMpcConfig, TasMpcPlan};
pub use physics::{StepResult, TasPhysics, TasWorldRef};
pub use planners::{detect_medium, LocomotionMedium};
pub use state::{AgentState, MoveMode, MovementProfile, SpeedCalibrator, TasAction};
pub use tas_arbiter::{
    compute_ground_wasd, matrix_from_yaw_pitch, ArbiterTelemetry, ArbiterTickInput, CameraBasis,
    CameraOwner, FlickState, InteractGate, KeySequencer, PxPerRadCalibrator, TasInputArbiter,
    TasInputFrame,
};
pub use tas_combat::{
    CombatAction, CombatCandidate, CombatDirective, CombatEvalInput, FireMode, LoadoutPolicy,
    TargetKind, TasCombat, WeaponSlot, WeaponSpec, WeaponState,
};

use serde::{Deserialize, Serialize};
use wf_spatial::d3;
use wf_spatial::physx::{DynamicObstacle, Geometry};

/// Reason why [`TasPlanner`] rebuilt the active indoor `NavigationCorridor` (ADR-0021).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CorridorRebuildReason {
    Initial,
    TargetShifted,
    OffPath,
    NearPartialEnd,
    DynBlocked,
    PostEscape,
    NoGeom,
}

impl CorridorRebuildReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Initial => "initial",
            Self::TargetShifted => "target_shifted",
            Self::OffPath => "off_path",
            Self::NearPartialEnd => "near_partial_end",
            Self::DynBlocked => "dyn_blocked",
            Self::PostEscape => "post_escape",
            Self::NoGeom => "no_geom",
        }
    }
}

/// High-level indoor navigation mode for [`TasPlanner`].
/// `WorldTopology::Landscape` always uses `TerrainSkyRouter` + `SkyRayField` regardless of this setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NavigationMode {
    /// Pure `Static World Collision` local 3D PhysX router (`~50 m`) + `HudWaypointStabilizer`.
    #[default]
    HudWaypointLocal3D,
}

/// Active **Maneuver Commitment** state held across 20 Hz planner ticks (ADR-0016).
#[derive(Clone, Debug)]
pub struct CommitmentState {
    pub action: TasAction,
    pub medium: LocomotionMedium,
    pub remaining_s: f32,
    pub origin_pos: [f32; 3],
    pub goal_snapshot: [f32; 3],
    pub interact_stop: Option<[f32; 3]>,
    pub dynamics_sig: u64,
    pub is_escape: bool,
    pub plan_cache: TasMpcPlan,
}

/// Default **Maneuver Commitment** duration (seconds) per action (ADR-0016).
#[inline]
pub fn commitment_duration_s(act: TasAction) -> f32 {
    match act {
        TasAction::BulletJump { .. } => 0.38,
        TasAction::GroundRoll { .. } => 0.42,
        TasAction::AirRoll { .. } | TasAction::GlideRoll { .. } => 0.35,
        TasAction::Slide { .. } => 0.25,
        TasAction::VoidSling { .. } => 0.30,
        TasAction::Sprint { .. } => 0.12,
        TasAction::DoubleJump { .. } | TasAction::BrakeDoubleJump | TasAction::WallHop { .. } => 0.20,
        TasAction::LandingCancel { .. } => 0.18,
        TasAction::TransferenceToggle | TasAction::AbilityCast(_) | TasAction::WormholeCast { .. } => 0.22,
        TasAction::AimGlide { .. } | TasAction::FlightThrust3D { .. } | TasAction::MeleeSlam { .. } => 0.08,
    }
}

/// Ballistic parkour actions eligible for short **Maneuver Commitment** (ADR-0025).
#[inline]
fn is_committable_ballistic(act: TasAction) -> bool {
    matches!(
        act,
        TasAction::BulletJump { .. }
            | TasAction::GroundRoll { .. }
            | TasAction::AirRoll { .. }
            | TasAction::GlideRoll { .. }
    )
}

const CLOSE_BLOCK_CLEARANCE_M: f32 = 0.45;
const COMMIT_WALL_HIT_LOOKAHEAD_M: f32 = 1.5;

#[inline]
fn ballistic_action_dir_xz(act: TasAction) -> Option<[f32; 2]> {
    match act {
        TasAction::BulletJump { yaw, .. }
        | TasAction::AirRoll { yaw }
        | TasAction::GlideRoll { yaw } => Some([yaw.sin(), yaw.cos()]),
        TasAction::GroundRoll { dir } | TasAction::Slide { dir } => {
            let len = dir[0].hypot(dir[1]);
            (len > 1e-4).then_some([dir[0] / len, dir[1] / len])
        }
        _ => None,
    }
}

#[inline]
fn ballistic_wall_hit(
    act: TasAction,
    state: &AgentState,
    profile: MovementProfile,
    titania_radius: f32,
    world: &TasWorldRef<'_>,
) -> bool {
    ballistic_action_dir_xz(act).is_some_and(|[ux, uz]| {
        let cap = profile.capsule_for(state.grounded, state.mode, titania_radius);
        let end = [
            state.pos[0] + ux * COMMIT_WALL_HIT_LOOKAHEAD_M,
            state.pos[1],
            state.pos[2] + uz * COMMIT_WALL_HIT_LOOKAHEAD_M,
        ];
        TasPhysics::sweep_segment(state.pos, end, cap.radius, cap.height, state.grounded, world)
            .is_some()
    })
}

#[inline]
fn ballistic_grounded_mismatch(act: TasAction, grounded: bool) -> bool {
    match act {
        TasAction::BulletJump { .. } | TasAction::GroundRoll { .. } | TasAction::Slide { .. } => {
            !grounded
        }
        TasAction::AirRoll { .. } | TasAction::GlideRoll { .. } => grounded,
        _ => false,
    }
}

/// High-level facade owning cached 3D `AirField`, `TerrainSkyRouter`, `CaveTransitionDetector`,
/// `EscapeSolver`, `CapabilityModel`, `TasPhysics`, `SpeedCalibrator`, and **Maneuver Commitment**.
pub struct TasPlanner {
    pub profile: MovementProfile,
    pub physics: TasPhysics,
    pub calibrator: SpeedCalibrator,
    pub mpc_cfg: TasMpcConfig,
    pub escape_solver: escape::EscapeSolver,
    pub cave_detector: wf_spatial::landscape::CaveTransitionDetector,
    pub capability_model: capabilities::CapabilityModel,
    pub nav_mode: NavigationMode,
    pub hud_waypoint: HudWaypointStabilizer,
    pub local_3d_cfg: wf_spatial::local_3d::Local3DConfig,
    /// A/B feature flag (ADR-0024): route `Indoor` corridors via `IndoorNavMesh` when ready.
    pub use_indoor_navmesh: bool,
    indoor_navmesh: Option<std::sync::Arc<wf_spatial::navmesh::IndoorNavMesh>>,
    reachability: wf_spatial::reachability::ReachabilityTable,
    last_local_3d_path: Option<wf_spatial::local_3d::Local3DPath>,
    last_local_3d_target: Option<[f32; 3]>,
    air_field: Option<AirField>,
    sky_field: Option<air_field::SkyRayField>,
    landscape_router: Option<wf_spatial::landscape::TerrainSkyRouter>,
    landscape_geom_ptr: usize,
    active_topology: wf_proto::WorldTopology,
    last_arc_probes: Vec<wf_spatial::telemetry::ArcProbe>,
    air_field_gen: u64,
    last_rebuild_reason: CorridorRebuildReason,
    post_escape_rebuild: bool,
    last_build_pos: [f32; 3],
    last_goal: [f32; 3],
    last_dynamics_sig: u64,
    last_action: Option<TasAction>,
    commitment: Option<CommitmentState>,
    /// Progress-based stuck escape state (seconds without >= 1.8 m progress).
    stuck_anchor: Option<[f32; 3]>,
    /// Wider anchor (`3.5 m`) so sliding sideways along a 1 m railing doesn't reset `EscapeSolver` retry memory.
    escape_anchor: Option<[f32; 3]>,
    stuck_s: f32,
    /// Post-escape cooldown (seconds) suppressing chained `Escape Trigger` re-fires.
    escape_cooldown_s: f32,
    /// Cooldown (seconds) preventing rapid-fire `NearPartialEnd` rebuilds at high speed.
    partial_rebuild_cooldown_s: f32,
    /// Cooldown (seconds) suppressing rapid-fire `TargetShifted` HUD ping-pong bursts.
    target_shifted_cooldown_s: f32,
    /// Cooldown (seconds) suppressing rapid-fire `DynBlocked` rebuild bursts.
    dyn_blocked_cooldown_s: f32,
    /// Consecutive boxed-in fallback escape attempts at the same `escape_anchor` so retries
    /// rotate azimuths instead of pushing into the same ledge/wall lip 4 times in a row.
    fallback_escape_attempts: u8,
    /// Oscillation / zero-net-progress detector: catches back-and-forth pacing along a trench or
    /// railing where 1.8 m horizontal swings keep resetting `stuck_s` without advancing toward goal.
    stall_best_goal_dist: f32,
    stall_best_goal: Option<[f32; 3]>,
    stall_best_y: f32,
    stall_no_progress_s: f32,
    /// Tracks repeated arrivals at the same unreachable `partial` corridor dead-end (e.g. closed
    /// elevator wall on a 2nd-floor balcony) and commits a verified drop-off detour when available.
    partial_dead_end: Option<([f32; 3], u8)>,
    drop_detour: Option<([f32; 3], [f32; 3], f32, f32)>,
    /// Updraft / vertical airflow detection & lateral air-escape state.
    prev_vel_y: f32,
    self_jump_grace_s: f32,
    updraft_consec_ticks: u8,
    updraft_escape_s: f32,
    updraft_escape_dir: [f32; 2],
    session_updrafts: Vec<RespawnPit>,
}

fn polyline_xz_dy(p: [f32; 3], pts: &[[f32; 3]]) -> (f32, f32) {
    if pts.len() < 2 {
        return pts.first().map_or((f32::MAX, f32::MAX), |&q| {
            ((p[0] - q[0]).hypot(p[2] - q[2]), (p[1] - q[1]).abs())
        });
    }
    let mut best_d3 = f32::MAX;
    let mut best = (f32::MAX, f32::MAX);
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let len2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
        let q = if len2 <= 1e-6 {
            a
        } else {
            let ap = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
            let t = ((ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2]) / len2).clamp(0.0, 1.0);
            [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t]
        };
        let d = d3(p, q);
        if d < best_d3 {
            best_d3 = d;
            best = ((p[0] - q[0]).hypot(p[2] - q[2]), (p[1] - q[1]).abs());
        }
    }
    best
}

fn dist_to_polyline(p: [f32; 3], pts: &[[f32; 3]]) -> f32 {
    let (dxz, dy) = polyline_xz_dy(p, pts);
    if dxz == f32::MAX { f32::MAX } else { dxz.hypot(dy) }
}

fn polyline_length(pts: &[[f32; 3]]) -> f32 {
    pts.windows(2).map(|w| d3(w[0], w[1])).sum()
}

fn polyline_hits_blocking_dynamic(
    pts: &[[f32; 3]],
    player_pos: [f32; 3],
    dynamics: &[wf_spatial::physx::DynamicObstacle],
    radius: f32,
) -> bool {
    if pts.len() < 2 || dynamics.is_empty() {
        return false;
    }
    // Find the player's closest segment along `pts` so moving pillars BEHIND the player never
    // trigger spurious `dyn_blocked` rebuilds.
    let mut start_seg = 0usize;
    let mut best_d2 = f32::INFINITY;
    for (idx, w) in pts.windows(2).enumerate() {
        let mid = [
            0.5 * (w[0][0] + w[1][0]),
            0.5 * (w[0][1] + w[1][1]),
            0.5 * (w[0][2] + w[1][2]),
        ];
        let dx = mid[0] - player_pos[0];
        let dy = mid[1] - player_pos[1];
        let dz = mid[2] - player_pos[2];
        let d2 = dx * dx + dy * dy + dz * dz;
        if d2 < best_d2 {
            best_d2 = d2;
            start_seg = idx;
        }
    }
    for obs in dynamics {
        // Match `plan_local_3d::seg_hits_blocking_dynamic`: only `TallPillar` hard-blocks corridors
        // (`PopUpBarrier` is vaulted by MPC and `DoorLeaf` opens on approach). Ignore pillars far
        // from the player (`> 18 m`) so distant dynamic cycling doesn't cause spurious rebuilds.
        if obs.kind != wf_spatial::physx::DynamicObstacleKind::TallPillar {
            continue;
        }
        let cx = 0.5 * (obs.lo[0] + obs.hi[0]);
        let cz = 0.5 * (obs.lo[2] + obs.hi[2]);
        if (cx - player_pos[0]).hypot(cz - player_pos[2]) > 18.0 {
            continue;
        }
        let lo = [obs.lo[0] - radius, obs.lo[1] - 0.65, obs.lo[2] - radius];
        let hi = [obs.hi[0] + radius, obs.hi[1] + 0.65, obs.hi[2] + radius];
        for w in pts[start_seg..].windows(2) {
            let a = [w[0][0], w[0][1] + 0.95, w[0][2]];
            let b = [w[1][0], w[1][1] + 0.95, w[1][2]];
            if crate::air_field::seg_aabb_hit(a, b, lo, hi).is_some() {
                return true;
            }
        }
    }
    false
}

fn dynamics_signature(dynamics: &[DynamicObstacle], pos: [f32; 3]) -> u64 {
    // Only hash nearby `TallPillar` obstacles (the only dynamic kind consumed by `plan_local_3d`),
    // using coarse 4 m quantization on the player query origin so normal running/jumping never
    // flips `dyn_sig` every 50 ms and triggers route-rebuild storms.
    let mut h: u64 = 0x517C_C1B7_2722_0A95;
    let qpx = (pos[0] / 4.0).round() * 4.0;
    let qpy = (pos[1] / 4.0).round() * 4.0;
    let qpz = (pos[2] / 4.0).round() * 4.0;
    for obs in dynamics {
        if obs.kind != wf_spatial::physx::DynamicObstacleKind::TallPillar {
            continue;
        }
        if obs.hi[1] < qpy - 3.5 || obs.lo[1] > qpy + 5.5 {
            continue;
        }
        let cx = 0.5 * (obs.lo[0] + obs.hi[0]);
        let cz = 0.5 * (obs.lo[2] + obs.hi[2]);
        if (cx - qpx).hypot(cz - qpz) > 50.0 {
            continue;
        }
        let q = |v: [f32; 3]| -> u64 {
            let x = v[0].round() as i32 as u32 as u64;
            let y = v[1].round() as i32 as u32 as u64;
            let z = v[2].round() as i32 as u32 as u64;
            x ^ y.rotate_left(21) ^ z.rotate_left(42)
        };
        h = h.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ q(obs.lo) ^ q(obs.hi).rotate_left(7) ^ (obs.kind as u64);
    }
    h
}

impl TasPlanner {
    pub fn new(profile: MovementProfile, physics: TasPhysics) -> Self {
        let abilities = physics.abilities;
        Self {
            profile,
            physics,
            calibrator: SpeedCalibrator::default(),
            mpc_cfg: TasMpcConfig::default(),
            escape_solver: escape::EscapeSolver::new(),
            cave_detector: wf_spatial::landscape::CaveTransitionDetector::default(),
            capability_model: capabilities::CapabilityModel::with_params(
                capabilities::CapabilityModel::new(),
                abilities,
            ),
            nav_mode: NavigationMode::HudWaypointLocal3D,
            hud_waypoint: HudWaypointStabilizer::default(),
            local_3d_cfg: wf_spatial::local_3d::Local3DConfig::default(),
            use_indoor_navmesh: false,
            indoor_navmesh: None,
            reachability: wf_spatial::reachability::ReachabilityTable::build(
                &physics.model,
                wf_spatial::reachability::ReachabilityCapabilities {
                    speed_scale: physics.speed_scale,
                    ..wf_spatial::reachability::ReachabilityCapabilities::default()
                },
            ),
            last_local_3d_path: None,
            last_local_3d_target: None,
            air_field: None,
            sky_field: None,
            landscape_router: None,
            landscape_geom_ptr: 0,
            active_topology: wf_proto::WorldTopology::Indoor,
            last_arc_probes: Vec::new(),
            air_field_gen: 0,
            last_rebuild_reason: CorridorRebuildReason::Initial,
            post_escape_rebuild: false,
            last_build_pos: [f32::NAN; 3],
            last_goal: [f32::NAN; 3],
            last_dynamics_sig: 0,
            last_action: None,
            commitment: None,
            stuck_anchor: None,
            escape_anchor: None,
            stuck_s: 0.0,
            escape_cooldown_s: 0.0,
            partial_rebuild_cooldown_s: 0.0,
            target_shifted_cooldown_s: 0.0,
            dyn_blocked_cooldown_s: 0.0,
            fallback_escape_attempts: 0,
            stall_best_goal_dist: f32::INFINITY,
            stall_best_goal: None,
            stall_best_y: 0.0,
            stall_no_progress_s: 0.0,
            partial_dead_end: None,
            drop_detour: None,
            prev_vel_y: 0.0,
            self_jump_grace_s: 0.0,
            updraft_consec_ticks: 0,
            updraft_escape_s: 0.0,
            updraft_escape_dir: [0.0, 1.0],
            session_updrafts: Vec::new(),
        }
    }

    /// Injects the latest background-baked `IndoorNavMesh` snapshot (ADR-0024).
    pub fn set_indoor_navmesh(
        &mut self,
        nav: Option<std::sync::Arc<wf_spatial::navmesh::IndoorNavMesh>>,
    ) {
        self.indoor_navmesh = nav;
    }

    /// Forces the local `AirField` to rebuild on the next tick (e.g. after profile or topology change).
    pub fn invalidate_air_field(&mut self) {
        self.air_field = None;
        self.sky_field = None;
        self.last_local_3d_path = None;
        self.last_local_3d_target = None;
        self.last_rebuild_reason = CorridorRebuildReason::Initial;
        self.post_escape_rebuild = false;
        self.last_action = None;
        self.commitment = None;
        self.stuck_anchor = None;
        self.escape_anchor = None;
        self.prev_vel_y = 0.0;
        self.self_jump_grace_s = 0.0;
        self.updraft_consec_ticks = 0;
        self.updraft_escape_s = 0.0;
        self.session_updrafts.clear();
        self.stuck_s = 0.0;
        self.escape_cooldown_s = 0.0;
        self.partial_rebuild_cooldown_s = 0.0;
        self.target_shifted_cooldown_s = 0.0;
        self.dyn_blocked_cooldown_s = 0.0;
        self.stall_best_goal_dist = f32::INFINITY;
        self.stall_best_goal = None;
        self.stall_no_progress_s = 0.0;
        self.partial_dead_end = None;
        self.drop_detour = None;
        self.escape_solver.reset();
    }

    /// Resets live progress-based stuck tracking (call while intentionally stopped for `[X]` or combat).
    pub fn reset_stuck_timer(&mut self) {
        self.stuck_anchor = None;
        self.escape_anchor = None;
        self.prev_vel_y = 0.0;
        self.self_jump_grace_s = 0.0;
        self.updraft_consec_ticks = 0;
        self.updraft_escape_s = 0.0;
        self.session_updrafts.clear();
        self.stuck_s = 0.0;
        self.escape_cooldown_s = 0.0;
        self.commitment = None;
        self.stall_best_goal_dist = f32::INFINITY;
        self.stall_best_goal = None;
        self.stall_no_progress_s = 0.0;
        self.partial_dead_end = None;
        self.drop_detour = None;
        self.escape_solver.reset();
    }

    pub fn active_topology(&self) -> wf_proto::WorldTopology {
        self.active_topology
    }

    pub fn sky_field(&self) -> Option<&air_field::SkyRayField> {
        self.sky_field.as_ref()
    }

    pub fn last_arc_probes(&self) -> &[wf_spatial::telemetry::ArcProbe] {
        &self.last_arc_probes
    }

    /// Last pure-collision local 3D path computed in [`NavigationMode::HudWaypointLocal3D`].
    pub fn last_local_3d_path(&self) -> Option<&wf_spatial::local_3d::Local3DPath> {
        self.last_local_3d_path.as_ref()
    }

    /// Runs one planning step from a live optional HUD doorway waypoint (`None` during HUD dropout/flicker),
    /// feeding [`HudWaypointStabilizer`] and the pure-collision local 3D router.
    pub fn plan_step_hud_dt(
        &mut self,
        state: &AgentState,
        raw_hud_waypoint: Option<[f32; 3]>,
        dt_s: f32,
        world: &TasWorldRef<'_>,
    ) -> TasMpcPlan {
        let dt = dt_s.clamp(0.005, 0.25);
        // Exact `[X]` interact targets (downed CaptureTarget / console) bypass doorway back-flip
        // hysteresis so the corridor snaps immediately instead of holding a pre-kill waypoint.
        if let (Some(_), Some(wp)) = (self.mpc_cfg.interact_stop, raw_hud_waypoint) {
            self.hud_waypoint.reset();
            return self.plan_step_dt_inner(state, wp, dt, world, None);
        }
        if let Some(stab) = self.hud_waypoint.update(raw_hud_waypoint, state.pos, dt) {
            let mut plan = self.plan_step_dt_inner(state, stab.pos, dt, world, None);
            if stab.holding_inertia {
                if let Some(first) = plan.candidates.first_mut() {
                    if first.reject_reason.is_empty() {
                        first.reject_reason = "hud_inertia".into();
                    }
                }
            }
            plan
        } else {
            self.last_local_3d_path = None;
            let local_clr = TasPhysics::sample_clearance(state.pos, world);
            let act = TasAction::Sprint { dir: [0.0, 0.0] };
            TasMpcPlan {
                action: act,
                trajectory: vec![state.pos, state.pos],
                compute_us: 0,
                eval_branches: 0,
                min_clearance: local_clr,
                mode: state.mode,
                best_cost: 0.0,
                candidates: vec![wf_spatial::telemetry::ManeuverCandidate {
                    name: "Hold".into(),
                    feasible: true,
                    reject_reason: "hud_waypoint_expired".into(),
                    progress_rate: 0.0,
                    chosen: true,
                }],
            }
        }
    }

    /// Remaining **Maneuver Commitment** time in seconds (`0.0` if uncommitted).
    pub fn commitment_remaining_s(&self) -> f32 {
        self.commitment.as_ref().map_or(0.0, |c| c.remaining_s.max(0.0))
    }

    /// Exact reason recorded for the most recent indoor corridor rebuild (ADR-0021).
    pub fn last_rebuild_reason(&self) -> &'static str {
        self.last_rebuild_reason.as_str()
    }

    /// Runs one full Layer 1 + Layer 2 planning step at the default 20 Hz (`0.05 s`) cadence.
    pub fn plan_step(
        &mut self,
        state: &AgentState,
        goal: [f32; 3],
        world: &TasWorldRef<'_>,
    ) -> TasMpcPlan {
        self.plan_step_dt(state, goal, 0.05, world)
    }

    /// Runs one Layer 1 + Layer 2 planning step with explicit elapsed time `dt_s` (ADR-0016 / ADR-0021).
    ///
    /// Rebuilds the indoor corridor strictly on ADR-0021 events (`Initial`, `TargetShifted`,
    /// `OffPath`, `NearPartialEnd`, `DynBlocked`, `PostEscape`) or `NoGeom` fallback, holds any
    /// active `EscapeSolver` commitment (`0.55 s` or until `d_xz >= 1.8 m`) until completion or
    /// interrupt, enforces a `1.5 s` post-escape cooldown, and fires `EscapeSolver` only after
    /// sustained stall (`>= 1.0 s`, or `>= 1.5 s` within `3.5 m` of a closed `DoorLeaf`).
    pub fn plan_step_dt(
        &mut self,
        state: &AgentState,
        goal: [f32; 3],
        dt_s: f32,
        world: &TasWorldRef<'_>,
    ) -> TasMpcPlan {
        self.plan_step_dt_with_navmesh(state, goal, dt_s, world, None)
    }

    /// Runs one Layer 1 + Layer 2 planning step with an optional borrowed `IndoorNavMesh` override.
    pub fn plan_step_dt_with_navmesh(
        &mut self,
        state: &AgentState,
        goal: [f32; 3],
        dt_s: f32,
        world: &TasWorldRef<'_>,
        navmesh: Option<&wf_spatial::navmesh::IndoorNavMesh>,
    ) -> TasMpcPlan {
        let dt = dt_s.clamp(0.005, 0.25);
        let pre_stab = self.hud_waypoint.update(Some(goal), state.pos, dt);
        let eff_goal = pre_stab.map_or(goal, |s| s.pos);
        self.plan_step_dt_inner(state, eff_goal, dt, world, navmesh)
    }

    fn plan_step_dt_inner(
        &mut self,
        state: &AgentState,
        goal: [f32; 3],
        dt: f32,
        world: &TasWorldRef<'_>,
        navmesh_override: Option<&wf_spatial::navmesh::IndoorNavMesh>,
    ) -> TasMpcPlan {
        self.last_arc_probes.clear();
        self.physics.speed_scale = self.calibrator.speed_scale;
        let allow_flight_3d = matches!(
            self.profile,
            MovementProfile::Flight3D | MovementProfile::TitaniaFlight | MovementProfile::WukongCloud
        ) || state.mode == MoveMode::Flight3D;
        let reach_caps = wf_spatial::reachability::ReachabilityCapabilities {
            speed_scale: self.physics.speed_scale,
            allow_void_sling: self.mpc_cfg.allow_operator
                && planners::allows_operator_profile(self.profile),
            allow_flight_3d,
            flight_speed_m_s: if self.profile == MovementProfile::WukongCloud { 22.0 } else { 20.0 },
            sling_range_m: 20.0,
        };
        if self.reachability.needs_rebuild(reach_caps) {
            self.reachability =
                wf_spatial::reachability::ReachabilityTable::build(&self.physics.model, reach_caps);
        }

        let local_clr = TasPhysics::sample_clearance(state.pos, world);
        let topology = world
            .geom
            .map_or(wf_proto::WorldTopology::Indoor, wf_spatial::landscape::detect_world_topology);
        self.active_topology = topology;

        // Open-World `Landscape` branch (`PxHeightField` `TerrainSkyRouter` + `< 2 ms` `SkyRayField`
        // with seamless `CaveTransitionDetector` handoff to indoor `AirField` at cave mouths).
        if topology == wf_proto::WorldTopology::Landscape {
            if let Some(g) = world.geom {
                let g_ptr = g as *const Geometry as usize;
                if self.landscape_geom_ptr != g_ptr {
                    self.landscape_router = wf_spatial::landscape::TerrainSkyRouter::from_geometry(
                        g,
                        wf_spatial::landscape::LandscapeConfig::default(),
                    );
                    self.landscape_geom_ptr = g_ptr;
                }
                let zone = self.cave_detector.update(
                    g,
                    self.landscape_router.as_ref().map(|r| r.grid()),
                    state.pos,
                    Some(goal),
                );
                if air_field::should_use_sky_field(topology, zone, state.pos, goal, Some(g)) {
                    let sky_mode = if state.mode == MoveMode::Flight3D
                        || self.profile.can_climb_free()
                        || self.mpc_cfg.active_vehicle == wf_proto::VehicleKind::Archwing
                    {
                        wf_spatial::landscape::LandscapeLocomotion::SkyFlight
                    } else {
                        wf_spatial::landscape::LandscapeLocomotion::SurfaceTrack
                    };
                    let local_sky_goal = self
                        .landscape_router
                        .as_ref()
                        .and_then(|r| r.plan_route(Some(g), state.pos, goal, sky_mode))
                        .map(|rt| match rt {
                            wf_spatial::landscape::MacroLandscapeRoute::Sky(sc) => {
                                sc.lookahead_target(state.pos, 65.0)
                            }
                            wf_spatial::landscape::MacroLandscapeRoute::Ground(gt) => {
                                gt.lookahead_target(state.pos, 48.0)
                            }
                        })
                        .unwrap_or(goal);
                    let rem_s = d3(state.pos, goal) / self.profile.air_speed_m_s().max(18.0);
                    let sf = air_field::SkyRayField::evaluate(
                        state.pos,
                        local_sky_goal,
                        rem_s,
                        self.profile,
                        Some(g),
                        self.landscape_router.as_ref().map(|r| r.grid()),
                        world.dynamics,
                    );
                    let dir3 = sf.sample_sky_direction(state.pos);
                    let act = if state.mode == MoveMode::Flight3D
                        || self.profile.can_climb_free()
                        || self.mpc_cfg.active_vehicle == wf_proto::VehicleKind::Archwing
                        || state.in_water
                    {
                        TasAction::FlightThrust3D { dir: dir3, boost: true }
                    } else {
                        let yaw = dir3[0].atan2(dir3[2]);
                        if state.grounded {
                            TasAction::BulletJump { yaw, pitch: dir3[1].clamp(0.18, 0.55) }
                        } else if state.air_roll_ok {
                            TasAction::GlideRoll { yaw }
                        } else {
                            TasAction::AimGlide { dir: [dir3[0], dir3[2]] }
                        }
                    };
                    let end_pt = [
                        state.pos[0] + dir3[0] * 14.0,
                        state.pos[1] + dir3[1] * 14.0,
                        state.pos[2] + dir3[2] * 14.0,
                    ];
                    let eval_us = sf.eval_us();
                    let best_cost = sf.cost_to_go(end_pt);
                    self.sky_field = Some(sf);
                    self.last_action = Some(act);
                    return TasMpcPlan {
                        action: act,
                        trajectory: vec![state.pos, end_pt],
                        compute_us: eval_us,
                        eval_branches: air_field::SkyRayField::RAY_COUNT,
                        min_clearance: local_clr,
                        mode: if matches!(act, TasAction::FlightThrust3D { .. }) {
                            MoveMode::Flight3D
                        } else {
                            state.mode
                        },
                        best_cost,
                        candidates: vec![wf_spatial::telemetry::ManeuverCandidate {
                            name: act.short_name().to_owned(),
                            feasible: true,
                            reject_reason: "sky_ray_field".into(),
                            progress_rate: self.profile.air_speed_m_s(),
                            chosen: true,
                        }],
                    };
                }
            }
        }
        self.sky_field = None;

        // Adversarial updraft / vertical airflow detection (e.g. Orokin Void fan vents that launch
        // the Warframe at vy up to +30 m/s into the ceiling): detect uncommanded upward surges,
        // steer laterally out of the shaft toward the clearest horizontal exit, and record an
        // in-session exclusion column so Local3D routes around it instead of re-entering.
        let prev_vy = self.prev_vel_y;
        self.prev_vel_y = state.vel[1];
        if self.updraft_escape_s > 0.0 {
            self.updraft_escape_s = (self.updraft_escape_s - dt).max(0.0);
        }
        if matches!(
            self.last_action,
            Some(
                TasAction::BulletJump { .. }
                    | TasAction::DoubleJump { .. }
                    | TasAction::WallHop { .. }
                    | TasAction::VoidSling { .. }
                    | TasAction::FlightThrust3D { .. }
            )
        ) {
            self.self_jump_grace_s = 0.45;
        } else if self.self_jump_grace_s > 0.0 {
            self.self_jump_grace_s = (self.self_jump_grace_s - dt).max(0.0);
        }
        let ay = (state.vel[1] - prev_vy) / dt.max(0.02);
        if !state.grounded && state.vel[1] > 8.0 && state.vel[1] <= 38.0 && ay > 25.0 && self.self_jump_grace_s <= 0.0 {
            self.updraft_consec_ticks = self.updraft_consec_ticks.saturating_add(1);
        } else {
            self.updraft_consec_ticks = 0;
        }
        let in_recorded_updraft = self.session_updrafts.iter().any(|u| u.contains(state.pos));
        let updraft_surge = !state.grounded
            && state.vel[1] <= 38.0
            && (self.updraft_consec_ticks >= 2
                || (state.vel[1] > 22.5 && self.self_jump_grace_s <= 0.0));
        let low_ceiling = world.geom.is_some_and(|g| {
            g.raycast(
                [state.pos[0], state.pos[1] + 0.9, state.pos[2]],
                [state.pos[0], state.pos[1] + 3.8, state.pos[2]],
            )
            .is_some()
        });
        let adversarial_updraft = goal[1] <= state.pos[1] + 3.0 || low_ceiling;
        if (updraft_surge || (in_recorded_updraft && !state.grounded && state.vel[1] > 1.0))
            && adversarial_updraft
            && self.mpc_cfg.interact_stop.is_none()
        {
            if updraft_surge {
                let dup = self.session_updrafts.iter().any(|u| {
                    let cx = 0.5 * (u.lo[0] + u.hi[0]);
                    let cz = 0.5 * (u.lo[2] + u.hi[2]);
                    (cx - state.pos[0]).hypot(cz - state.pos[2]) < 4.5
                });
                if !dup && self.session_updrafts.len() < 16 {
                    let r = 3.2f32;
                    self.session_updrafts.push(RespawnPit {
                        lo: [state.pos[0] - r, state.pos[1] - 6.0, state.pos[2] - r],
                        hi: [state.pos[0] + r, state.pos[1] + 12.0, state.pos[2] + r],
                    });
                    self.air_field = None;
                    self.last_local_3d_path = None;
                }
            }
            self.updraft_escape_s = 0.85;
        }
        if self.updraft_escape_s > 0.0 && (!state.grounded || in_recorded_updraft) {
            if let Some(g) = world.geom {
                self.commitment = None;
                let gdx = goal[0] - state.pos[0];
                let gdz = goal[2] - state.pos[2];
                let gl = gdx.hypot(gdz).max(1e-4);
                let g_ux = gdx / gl;
                let g_uz = gdz / gl;
                let mut best_dir = self.updraft_escape_dir;
                let mut best_clear = 0.0f32;
                let mut best_score = f32::NEG_INFINITY;
                for i in 0..16 {
                    let ang = (i as f32) * std::f32::consts::TAU / 16.0;
                    let (dx, dz) = (ang.sin(), ang.cos());
                    let max_d = 12.0f32;
                    let mut clear = max_d;
                    for dy in [0.45f32, 0.95] {
                        let o = [state.pos[0], state.pos[1] + dy, state.pos[2]];
                        let e = [o[0] + dx * max_d, o[1], o[2] + dz * max_d];
                        if let Some(t) = g.raycast(o, e) {
                            clear = clear.min(t * max_d);
                        }
                    }
                    let probe = [
                        state.pos[0] + dx * clear.min(4.5),
                        state.pos[1],
                        state.pos[2] + dz * clear.min(4.5),
                    ];
                    let exits_updraft = !self.session_updrafts.iter().any(|u| u.contains(probe));
                    let goal_align = dx * g_ux + dz * g_uz;
                    let sc = clear
                        + if exits_updraft { 6.0 } else { 0.0 }
                        + goal_align * 1.5;
                    if sc > best_score {
                        best_score = sc;
                        best_clear = clear;
                        best_dir = [dx, dz];
                    }
                }
                self.updraft_escape_dir = best_dir;
                let yaw = best_dir[0].atan2(best_dir[1]);
                let act = if !state.grounded && state.air_roll_ok && best_clear >= 3.5 {
                    TasAction::AirRoll { yaw }
                } else {
                    TasAction::Sprint { dir: best_dir }
                };
                self.last_action = Some(act);
                let end_pt = [
                    state.pos[0] + best_dir[0] * best_clear.min(4.0),
                    state.pos[1],
                    state.pos[2] + best_dir[1] * best_clear.min(4.0),
                ];
                return TasMpcPlan {
                    action: act,
                    trajectory: vec![state.pos, end_pt],
                    compute_us: 0,
                    eval_branches: 16,
                    min_clearance: local_clr,
                    mode: state.mode,
                    best_cost: 0.0,
                    candidates: vec![wf_spatial::telemetry::ManeuverCandidate {
                        name: act.short_name().to_owned(),
                        feasible: true,
                        reject_reason: "updraft_escape".into(),
                        progress_rate: 12.0,
                        chosen: true,
                    }],
                };
            }
        }

        let dyn_sig = dynamics_signature(world.dynamics, state.pos);
        let medium = detect_medium(state, self.profile);

        // Progress-based stuck timer (horizontal XZ progress or landed vertical floor change >= 1.8 m).
        // Evaluated before commitment so in-place vertical jumps never reset `stuck_s`.
        // Exempt within 3.8 m (same floor `|dy| <= 2.2 m`) of `[X]` interact targets or extraction/final goals.
        const NEAR_GOAL_EXEMPT_M: f32 = 3.8;
        const NEAR_GOAL_EXEMPT_Y_M: f32 = 2.2;
        let near_goal = (d3(state.pos, goal) <= NEAR_GOAL_EXEMPT_M
            && (goal[1] - state.pos[1]).abs() <= NEAR_GOAL_EXEMPT_Y_M)
            || self.mpc_cfg.interact_stop.is_some_and(|stop| {
                d3(state.pos, stop) <= NEAR_GOAL_EXEMPT_M
                    && (stop[1] - state.pos[1]).abs() <= NEAR_GOAL_EXEMPT_Y_M
            });
        if near_goal {
            self.stuck_anchor = Some(state.pos);
            self.escape_anchor = Some(state.pos);
            self.stuck_s = 0.0;
            self.stall_best_goal_dist = f32::INFINITY;
            self.stall_best_goal = None;
            self.stall_no_progress_s = 0.0;
            self.escape_solver.reset_retry_memory();
            self.fallback_escape_attempts = 0;
        } else {
            let made_progress = self.stuck_anchor.is_some_and(|anchor| {
                let d_xz = (state.pos[0] - anchor[0]).hypot(state.pos[2] - anchor[2]);
                let landed_new_floor = state.grounded && (state.pos[1] - anchor[1]).abs() >= 1.8;
                d_xz >= 1.8 || landed_new_floor
            });
            let cleared_obstacle = self.escape_anchor.is_some_and(|anchor| {
                let d_xz = (state.pos[0] - anchor[0]).hypot(state.pos[2] - anchor[2]);
                let landed_new_floor = state.grounded && (state.pos[1] - anchor[1]).abs() >= 1.8;
                d_xz >= 3.5 || landed_new_floor
            });
            if self.stuck_anchor.is_none() || made_progress {
                self.stuck_anchor = Some(state.pos);
                self.stuck_s = 0.0;
            } else {
                self.stuck_s += dt;
            }
            if self.escape_anchor.is_none() || cleared_obstacle {
                self.escape_anchor = Some(state.pos);
                self.escape_solver.reset_retry_memory();
                self.fallback_escape_attempts = 0;
            }
            // Catch trench/railing pacing loops where 1.8 m horizontal swings keep resetting
            // `stuck_s` without reducing distance to `goal` over 4.0 s.
            let near_combat_or_interact = self
                .mpc_cfg
                .combat_stop
                .is_some_and(|s| d3(state.pos, s) <= 14.0)
                || self
                    .mpc_cfg
                    .interact_stop
                    .is_some_and(|s| d3(state.pos, s) <= 6.0);
            let cur_goal_dist = d3(state.pos, goal);
            let goal_changed = self
                .stall_best_goal
                .is_none_or(|g| d3(g, goal) > 12.0);
            if near_combat_or_interact
                || goal_changed
                || cur_goal_dist + 2.5 <= self.stall_best_goal_dist
                || (state.pos[1] - self.stall_best_y).abs() >= 3.0
            {
                self.stall_best_goal_dist = cur_goal_dist;
                self.stall_best_goal = Some(goal);
                self.stall_best_y = state.pos[1];
                self.stall_no_progress_s = 0.0;
            } else {
                self.stall_no_progress_s += dt;
                if self.stall_no_progress_s >= 4.0 {
                    self.stuck_s = self.stuck_s.max(1.05);
                    self.post_escape_rebuild = true;
                    self.stall_no_progress_s = 2.0;
                }
            }
        }

        // Honor an active escape commitment (`0.55 s` or until `d_xz >= 1.8 m`) BEFORE corridor
        // rebuilds so `PostEscape` replanning runs immediately on the tick escape completes, and
        // arm the `1.5 s` post-escape cooldown when it finishes.
        const ESCAPE_COMMITMENT_S: f32 = 0.55;
        const POST_ESCAPE_COOLDOWN_S: f32 = 1.5;
        let close_block = local_clr < CLOSE_BLOCK_CLEARANCE_M;
        if self.commitment.as_ref().is_some_and(|c| c.is_escape) {
            let mut c = self.commitment.take().unwrap();
            c.remaining_s -= dt;
            let goal_interrupt_tol = (d3(state.pos, goal) * 0.22).clamp(3.5, 18.0);
            let escaped_dist = (state.grounded || c.remaining_s <= 0.15)
                && (state.pos[0] - c.origin_pos[0]).hypot(state.pos[2] - c.origin_pos[2]) >= 1.8;
            let interrupted = escaped_dist
                || c.medium != medium
                || c.dynamics_sig != dyn_sig
                || d3(goal, c.goal_snapshot) > goal_interrupt_tol
                || c.interact_stop != self.mpc_cfg.interact_stop;
            if !interrupted && c.remaining_s > 0.0 {
                let mut held = c.plan_cache.clone();
                held.compute_us = 0;
                held.eval_branches = 0;
                held.min_clearance = local_clr;
                self.commitment = Some(c);
                return held;
            }
            self.escape_cooldown_s = POST_ESCAPE_COOLDOWN_S;
        } else if self.escape_cooldown_s > 0.0 {
            self.escape_cooldown_s = (self.escape_cooldown_s - dt).max(0.0);
        }
        let gen_before_layer1 = self.air_field_gen;

/// Probes `Static World Collision` radially from `pos` for a verified safe drop-off ledge
/// (`3.5..24.0 m` vertical drop onto a solid lower floor outside all `RespawnPit`s).
/// Used when a `partial` corridor stalls at a dead-end (e.g. closed 2nd-floor elevator wall)
/// so the bot drops directly to the lower floor instead of ping-ponging back and forth.
fn find_safe_drop_ledge(
    geom: &Geometry,
    pos: [f32; 3],
    goal: [f32; 3],
    pits: &[RespawnPit],
) -> Option<[f32; 3]> {
    let gdx = goal[0] - pos[0];
    let gdz = goal[2] - pos[2];
    let glen = gdx.hypot(gdz).max(1e-3);
    let gux = gdx / glen;
    let guz = gdz / glen;

    let mut best: Option<(f32, [f32; 3])> = None;
    const RAYS: usize = 16;
    for r_idx in 0..RAYS {
        let ang = (r_idx as f32) * std::f32::consts::TAU / (RAYS as f32);
        let dx = ang.cos();
        let dz = ang.sin();
        // Probe at +1.65 m so 1.1 m balcony railings don't hide genuine multi-floor drop-offs
        // while solid walls and low ceilings still block the ray.
        let mut prev_pt = [pos[0], pos[1] + 1.65, pos[2]];
        for step in 2..=18 {
            let dist = step as f32 * 2.0;
            let px = pos[0] + dx * dist;
            let pz = pos[2] + dz * dist;
            let eye = [px, pos[1] + 1.65, pz];
            if geom.raycast(prev_pt, eye).is_some() {
                break;
            }
            prev_pt = eye;

            // Check floor height beneath `(px, pz)`.
            let top = [px, pos[1] + 1.20, pz];
            let bot = [px, pos[1] - 24.0, pz];
            if let Some(t) = geom.raycast(top, bot) {
                let floor_y = top[1] + (bot[1] - top[1]) * t;
                let drop_dy = pos[1] - floor_y;
                if (4.5..=23.5).contains(&drop_dy) {
                    let landing = [px, floor_y, pz];
                    if pits.iter().any(|pit| pit.contains(landing)) {
                        break;
                    }
                    // Step 2.5 m past the ledge lip so the corridor pulls cleanly over any railing.
                    let target = [px + dx * 2.5, floor_y, pz + dz * 2.5];
                    let dot_goal = dx * gux + dz * guz;
                    let score = dist - 1.2 * drop_dy - 6.0 * dot_goal;
                    if best.is_none_or(|(bs, _)| score < bs) {
                        best = Some((score, target));
                    }
                    break;
                }
            } else {
                // Bottomless chasm — do not drop here.
                break;
            }
        }
    }
    best.map(|(_, pt)| pt)
}

        // Pure 3D `Static World Collision` local PhysX router (`plan_local_3d`) -> polyline `NavigationCorridor`.
        // Rebuilds strictly on ADR-0021 events (`Initial`, `TargetShifted`, `OffPath`,
        // `NearPartialEnd`, `DynBlocked`, `PostEscape`) or `NoGeom` fallback.
        if let Some((detour_pt, orig_goal, start_y, mut ttl_s)) = self.drop_detour {
            ttl_s -= dt;
            let done = self.mpc_cfg.interact_stop.is_some()
                || state.pos[1] <= start_y - 3.5
                || d3(goal, orig_goal) > 10.0
                || ttl_s <= 0.0;
            if done {
                self.drop_detour = None;
                self.partial_dead_end = None;
                self.air_field = None;
                self.last_local_3d_path = None;
            } else {
                self.drop_detour = Some((detour_pt, orig_goal, start_y, ttl_s));
            }
        }
        if self.drop_detour.is_none() && self.mpc_cfg.interact_stop.is_none() {
            if let (Some(g), Some(p)) = (world.geom, self.last_local_3d_path.as_ref()) {
                if p.partial {
                    if let Some(&end_pt) = p.pts.last() {
                        let end_far_from_goal = d3(end_pt, goal) > 1.0;
                        let at_dead_end = (state.pos[0] - end_pt[0]).hypot(state.pos[2] - end_pt[2]) <= 8.0
                            && (state.pos[1] - end_pt[1]).abs() <= 3.5;
                        if end_far_from_goal && at_dead_end {
                            let visits = match self.partial_dead_end {
                                Some((prev_end, n))
                                    if (prev_end[0] - end_pt[0]).hypot(prev_end[2] - end_pt[2]) <= 8.0 =>
                                {
                                    n.saturating_add(1)
                                }
                                _ => 1,
                            };
                            self.partial_dead_end = Some((end_pt, visits));
                            // After lingering or overshooting past the same unreachable `partial`
                            // dead-end (`>= 4` ticks / ~0.2 s), immediately commit a verified safe
                            // drop-off ledge if one exists instead of ping-ponging at a closed elevator.
                            if visits >= 4 {
                                if let Some(drop_pt) =
                                    find_safe_drop_ledge(g, state.pos, goal, world.pits)
                                {
                                    self.drop_detour = Some((drop_pt, goal, state.pos[1], 6.0));
                                    self.partial_dead_end = None;
                                    self.air_field = None;
                                    self.last_local_3d_path = None;
                                }
                            }
                        }
                    }
                }
            }
        }
        let local_target = self.drop_detour.map_or(goal, |(pt, _, _, _)| pt);
        let locked_goal = if let Some(g) = world.geom {
            if self.target_shifted_cooldown_s > 0.0 {
                self.target_shifted_cooldown_s = (self.target_shifted_cooldown_s - dt).max(0.0);
            }
            let goal_shift_tol = if self.mpc_cfg.interact_stop.is_some() {
                (d3(state.pos, local_target) * 0.25).clamp(2.0, 12.0)
            } else {
                (d3(state.pos, local_target) * 0.42).clamp(10.0, 32.0)
            };
            let target_shifted = self.target_shifted_cooldown_s <= 0.0
                && self.last_local_3d_target.is_none_or(|prev| {
                    if d3(prev, local_target) <= goal_shift_tol {
                        return false;
                    }
                    // Collinear forward waypoint jumps (`<= 28 deg`, `|dy| <= 4 m`) while still
                    // `> 16 m` from the current non-partial corridor target do not require an
                    // immediate rebuild — the active corridor already leads straight through `prev`.
                    let has_full_path = self.last_local_3d_path.as_ref().is_some_and(|p| !p.partial);
                    if has_full_path
                        && d3(state.pos, prev) > 16.0
                        && (local_target[1] - prev[1]).abs() <= 4.0
                    {
                        let px = prev[0] - state.pos[0];
                        let pz = prev[2] - state.pos[2];
                        let nx = local_target[0] - state.pos[0];
                        let nz = local_target[2] - state.pos[2];
                        let pl = px.hypot(pz);
                        let nl = nx.hypot(nz);
                        if pl > 1.0 && nl > 1.0 && (px * nx + pz * nz) / (pl * nl) >= 0.88 {
                            return false;
                        }
                    }
                    true
                });
            let off_path_xz_tol = if state.grounded { 8.0 } else { 13.5 };
            const OFF_PATH_Y_TOL: f32 = 9.0;
            let is_off_path = |pts: &[[f32; 3]]| {
                let (dxz, dy) = polyline_xz_dy(state.pos, pts);
                dxz > off_path_xz_tol || dy > OFF_PATH_Y_TOL
            };
            let off_path = self.last_local_3d_path.as_ref().map_or_else(
                || self.air_field.as_ref().is_none_or(|af| is_off_path(af.pts())),
                |p| is_off_path(&p.pts),
            );
            if self.partial_rebuild_cooldown_s > 0.0 {
                self.partial_rebuild_cooldown_s = (self.partial_rebuild_cooldown_s - dt).max(0.0);
            }
            let near_partial_end = self.partial_rebuild_cooldown_s <= 0.0
                && self.last_local_3d_path.as_ref().is_some_and(|p| {
                    p.partial
                        && p.pts.last().is_some_and(|&end| {
                            d3(state.pos, end) < 10.0
                                && d3(end, local_target) > 3.0
                                && (d3(self.last_build_pos, end) >= 10.0
                                    || d3(state.pos, self.last_build_pos) > 4.0)
                        })
                });
            if self.dyn_blocked_cooldown_s > 0.0 {
                self.dyn_blocked_cooldown_s = (self.dyn_blocked_cooldown_s - dt).max(0.0);
            }
            let old_hits_dyn = self.dyn_blocked_cooldown_s <= 0.0
                && self.last_local_3d_path.as_ref().is_some_and(|p| {
                    polyline_hits_blocking_dynamic(
                        &p.pts,
                        state.pos,
                        world.dynamics,
                        self.local_3d_cfg.capsule_radius_m,
                    )
                });
            let dyn_blocked = old_hits_dyn && dyn_sig != self.last_dynamics_sig;
            let rebuild_reason = if self.post_escape_rebuild {
                Some(CorridorRebuildReason::PostEscape)
            } else if self.air_field.is_none() || self.last_local_3d_path.is_none() {
                Some(CorridorRebuildReason::Initial)
            } else if target_shifted {
                Some(CorridorRebuildReason::TargetShifted)
            } else if off_path {
                Some(CorridorRebuildReason::OffPath)
            } else if near_partial_end {
                Some(CorridorRebuildReason::NearPartialEnd)
            } else if dyn_blocked {
                Some(CorridorRebuildReason::DynBlocked)
            } else {
                None
            };
            if let Some(reason) = rebuild_reason {
                if reason == CorridorRebuildReason::TargetShifted {
                    self.target_shifted_cooldown_s = 1.15;
                }
                if reason == CorridorRebuildReason::DynBlocked {
                    self.dyn_blocked_cooldown_s = 2.0;
                }
                if reason == CorridorRebuildReason::NearPartialEnd
                    && self.profile != MovementProfile::Flight3D
                    && state.mode != MoveMode::Flight3D
                {
                    self.partial_rebuild_cooldown_s = 0.85;
                }
                let post_escape = reason == CorridorRebuildReason::PostEscape;
                let mut pit_aabbs: Vec<([f32; 3], [f32; 3])> =
                    world.pits.iter().map(|p| (p.lo, p.hi)).collect();
                for u in &self.session_updrafts {
                    if !u.contains(local_target) {
                        pit_aabbs.push((u.lo, u.hi));
                    }
                }
                let can_fly_3d = matches!(
                    self.profile,
                    MovementProfile::Flight3D
                        | MovementProfile::TitaniaFlight
                        | MovementProfile::WukongCloud
                        | MovementProfile::NovaPortal
                ) || state.mode == MoveMode::Flight3D;
                let active_navmesh = navmesh_override.or_else(|| {
                    self.use_indoor_navmesh
                        .then(|| self.indoor_navmesh.as_deref())
                        .flatten()
                });
                let path = wf_spatial::navmesh::plan_indoor_corridor_with_cfg(
                    &wf_spatial::navmesh::IndoorCorridorQuery {
                        geom: g,
                        navmesh: active_navmesh,
                        start: state.pos,
                        goal: local_target,
                        dynamics: world.dynamics,
                        pits: &pit_aabbs,
                        reach: &self.reachability,
                        allow_flight_los: can_fly_3d,
                        sheer_climb_max_dy: self.local_3d_cfg.max_parkour_up_m.max(14.0),
                    },
                    self.local_3d_cfg,
                );
                // Anti-detour & anti-reversal stability guard: when we already have an unobstructed
                // route within 3.0 m for the same target and are not post-escape/stuck, never
                // overwrite it with a `partial` path, a >=1.45x+12 m backwards detour, OR a 180-deg
                // symmetric-corridor flip-flop (`dot < -0.26`).
                let keep_prev_short_route = !post_escape
                    && !target_shifted
                    && !off_path
                    && !old_hits_dyn
                    && self.stuck_s < 1.0
                    && self.air_field.is_some()
                    && self.last_local_3d_path.as_ref().is_some_and(|old| {
                        old.pts.len() >= 2
                            && dist_to_polyline(state.pos, &old.pts) <= 3.0
                            && match &path {
                                None => true,
                                Some(new_p) if !old.partial && new_p.partial => true,
                                Some(new_p) => {
                                    let old_af = self.air_field.as_ref().unwrap();
                                    let old_rem = old_af.cost_to_go(state.pos)
                                        * self.profile.air_speed_m_s().max(12.0);
                                    let detour = !old.partial
                                        && polyline_length(&new_p.pts) > old_rem * 1.45 + 12.0;
                                    let reversal = old_rem > 6.0
                                        && new_p.pts.len() >= 2
                                        && {
                                            let od = old_af.descent_dir_los(state.pos, world.geom);
                                            let ol = od[0].hypot(od[2]);
                                            let new_af = NavigationCorridor::from_local_3d(
                                                new_p,
                                                local_target,
                                                self.profile,
                                            );
                                            let nd = new_af.descent_dir_los(state.pos, world.geom);
                                            let nl = nd[0].hypot(nd[2]);
                                            ol > 0.25
                                                && nl > 0.25
                                                && ((od[0] * nd[0] + od[2] * nd[2]) / (ol * nl))
                                                    < -0.26
                                        };
                                    detour || reversal
                                }
                            }
                    });
                if keep_prev_short_route {
                    self.last_build_pos = state.pos;
                    self.last_dynamics_sig = dyn_sig;
                } else {
                    let af = match &path {
                        Some(p) if p.pts.len() >= 2 => {
                            let d_xz_t = (local_target[0] - state.pos[0]).hypot(local_target[2] - state.pos[2]);
                            let last_y = p.pts.last().map_or(state.pos[1], |q| q[1]);
                            if p.partial
                                && d_xz_t <= 12.0
                                && (local_target[1] - state.pos[1]) > 6.0
                                && last_y < local_target[1] - 4.0
                            {
                                // Overhead vertical wind-tunnel / shaft where `plan_local_3d` stopped
                                // partial on the bottom floor: append `local_target` so `climbing_entry`
                                // triggers Operator vertical VoidSling straight up the shaft.
                                let mut pts = p.pts.clone();
                                pts.push(local_target);
                                NavigationCorridor::from_pts(pts, local_target, self.profile, p.compute_us)
                            } else {
                                NavigationCorridor::from_local_3d(p, local_target, self.profile)
                            }
                        }
                        _ => NavigationCorridor::from_pts(vec![state.pos, local_target], local_target, self.profile, 0),
                    };
                    self.last_local_3d_path = path;
                    self.last_local_3d_target = Some(local_target);
                    self.air_field = Some(af);
                    self.air_field_gen += 1;
                    self.last_rebuild_reason = reason;
                    self.post_escape_rebuild = false;
                    self.last_build_pos = state.pos;
                    self.last_goal = local_target;
                    self.last_dynamics_sig = dyn_sig;
                }
            }
            self.air_field.as_ref().unwrap().local_goal()
        } else {
            self.last_local_3d_path = None;
            self.last_local_3d_target = None;
            let goal_shift_tol = (d3(state.pos, local_target) * 0.22).clamp(3.0, 18.0);
            let need_rebuild = self.air_field.is_none()
                || self.post_escape_rebuild
                || d3(local_target, self.last_goal) > goal_shift_tol;
            if need_rebuild {
                let af = NavigationCorridor::from_pts(vec![state.pos, local_target], local_target, self.profile, 0);
                self.air_field = Some(af);
                self.air_field_gen += 1;
                self.last_rebuild_reason = CorridorRebuildReason::NoGeom;
                self.post_escape_rebuild = false;
                self.last_build_pos = state.pos;
                self.last_goal = local_target;
                self.last_dynamics_sig = dyn_sig;
            }
            local_target
        };
        let af = self.air_field.as_ref().unwrap();

        // Single flat late `EscapeSolver` (ADR-0021): fires only after `stuck_s >= 1.0 s`
        // (extended to `1.65 s` when a sliding `DoorLeaf` sits in an open static doorway ahead)
        // and `escape_cooldown_s <= 0.0`, preserves `failed_picks` rotation, and forces a
        // `PostEscape` corridor rebuild on completion.
        const ESCAPE_STUCK_THRESHOLD_S: f32 = 1.0;
        const DOOR_WAIT_STUCK_THRESHOLD_S: f32 = 1.65;
        let desc_now = af.descent_dir_los(state.pos, world.geom);
        let door_opening_ahead = {
            let dl = desc_now[0].hypot(desc_now[2]);
            let (ux, uz) = if dl > 1e-3 { (desc_now[0] / dl, desc_now[2] / dl) } else { (1.0, 0.0) };
            let ray_a = [state.pos[0], state.pos[1] + 1.0, state.pos[2]];
            let ray_b = [state.pos[0] + ux * 3.5, state.pos[1] + 1.0, state.pos[2] + uz * 3.5];
            let has_door = world.dynamics.iter().any(|d| {
                if d.kind != wf_spatial::physx::DynamicObstacleKind::DoorLeaf
                    || (d.hi[1] - d.lo[1]) < 1.2
                {
                    return false;
                }
                let lo = [d.lo[0] - 0.25, d.lo[1] - 0.15, d.lo[2] - 0.25];
                let hi = [d.hi[0] + 0.25, d.hi[1] + 0.15, d.hi[2] + 0.25];
                crate::air_field::seg_aabb_hit(ray_a, ray_b, lo, hi).is_some()
            });
            has_door && world.geom.map_or(true, |g| g.raycast(ray_a, ray_b).is_none())
        };
        let escape_stuck_thresh = if door_opening_ahead {
            DOOR_WAIT_STUCK_THRESHOLD_S
        } else {
            ESCAPE_STUCK_THRESHOLD_S
        };
        let can_fire_escape = (state.grounded || state.speed_3d() < 2.0 || self.stuck_s >= 1.6)
            && !(state.mode == MoveMode::OperatorSling && state.transference_cd_s > 0.0);
        if self.escape_cooldown_s <= 1e-4
            && self.stuck_s + 1e-4 >= escape_stuck_thresh
            && can_fire_escape
        {
            self.commitment = None;
            let desc = af.descent_dir_los(state.pos, world.geom);
            let base_yaw = desc[0].atan2(desc[2]);

            if state.mode == MoveMode::OperatorSling && state.transference_cd_s <= 0.0 {
                let act = TasAction::TransferenceToggle;
                self.last_action = Some(act);
                self.stuck_s = 0.0;
                self.escape_cooldown_s = POST_ESCAPE_COOLDOWN_S;
                self.post_escape_rebuild = true;
                return TasMpcPlan {
                    action: act,
                    trajectory: vec![state.pos, state.pos],
                    compute_us: 10,
                    eval_branches: 0,
                    min_clearance: local_clr,
                    mode: state.mode,
                    best_cost: af.cost_to_go(state.pos),
                    candidates: vec![wf_spatial::telemetry::ManeuverCandidate {
                        name: act.short_name().to_owned(),
                        feasible: true,
                        reject_reason: "stuck_escape".to_owned(),
                        progress_rate: 0.0,
                        chosen: true,
                    }],
                };
            }

            // Capsule-swept 3D PhysX `EscapeSolver`:
            // Evaluates 16 azimuths x 4 maneuvers against `Static World Collision` (`>= 0.35 m`
            // clearance) + self-contained `validate_landing_zone` (`RespawnPit` / floorless guard),
            // rotating away from repeated `failed_picks` at the same `escape_anchor`.
            self.escape_solver.allow_operator = self.mpc_cfg.allow_operator;
            self.escape_solver.suppress_bullet_jump = self.mpc_cfg.interact_stop.is_some_and(|s| {
                d3(state.pos, s) <= 14.0 && (s[1] - state.pos[1]).abs() <= 2.5
            });
            if let Some(sol) = self.escape_solver.solve_with_field(
                state,
                desc,
                locked_goal,
                Some(af),
                self.profile,
                &self.physics,
                world,
            ) {
                self.last_arc_probes = sol.arc_probes;
                self.last_action = Some(sol.action);
                self.escape_solver.record_failed_escape(sol.azimuth_idx, sol.maneuver);
                self.stuck_s = 0.0;
                self.post_escape_rebuild = true;
                let best_cost = af.cost_to_go(sol.landing_pos);
                let escape_plan = TasMpcPlan {
                    action: sol.action,
                    trajectory: sol.trajectory,
                    compute_us: 120,
                    eval_branches: sol.evaluated_count,
                    min_clearance: sol.min_clearance,
                    mode: state.mode,
                    best_cost,
                    candidates: sol.candidates,
                };
                self.commitment = Some(CommitmentState {
                    action: sol.action,
                    medium,
                    remaining_s: ESCAPE_COMMITMENT_S,
                    origin_pos: state.pos,
                    goal_snapshot: goal,
                    interact_stop: self.mpc_cfg.interact_stop,
                    dynamics_sig: dyn_sig,
                    is_escape: true,
                    plan_cache: escape_plan.clone(),
                });
                return escape_plan;
            }

            // Flat boxed-in fallback when all 64 capsule sweeps + crouch + pit escapes fail.
            let to_goal = [goal[0] - state.pos[0], goal[2] - state.pos[2]];
            let to_goal_len = to_goal[0].hypot(to_goal[1]);
            let airborne_goal_clear = !state.grounded
                && to_goal_len > 1.0
                && goal[1] <= state.pos[1] + 2.5
                && world.geom.map_or(true, |g| {
                    let probe = to_goal_len.min(3.5);
                    let ux = to_goal[0] / to_goal_len;
                    let uz = to_goal[1] / to_goal_len;
                    g.raycast(
                        [state.pos[0], state.pos[1] + 0.80, state.pos[2]],
                        [state.pos[0] + ux * probe, state.pos[1] + 0.80, state.pos[2] + uz * probe],
                    )
                    .is_none()
                });
            let raw_dir_xz = if airborne_goal_clear {
                [to_goal[0] / to_goal_len, to_goal[1] / to_goal_len]
            } else if let Some(grad) = world
                .geom
                .map(|g| g.clearance_gradient_xz([state.pos[0], state.pos[1] + 0.9, state.pos[2]], 2.5))
                .filter(|g| g[0].hypot(g[1]) > 0.15)
            {
                let gl = grad[0].hypot(grad[1]);
                [grad[0] / gl, grad[1] / gl]
            } else {
                let y = base_yaw + std::f32::consts::PI;
                [y.sin(), y.cos()]
            };
            // On elevated balconies when the goal is NOT below us, avoid walking straight off a
            // drop when a floor-supported lateral sidestep exists within ±90° of fallback dir.
            let base_dir_xz = if state.grounded && world.geom.is_some() && goal[1] >= state.pos[1] - 2.0 {
                let has_floor = |d: [f32; 2]| {
                    let probe = [state.pos[0] + d[0] * 1.2, state.pos[1], state.pos[2] + d[1] * 1.2];
                    TasPhysics::find_floor_below(probe, world.geom, 0.8, 2.0).is_some()
                };
                if has_floor(raw_dir_xz) {
                    raw_dir_xz
                } else {
                    let y0 = raw_dir_xz[0].atan2(raw_dir_xz[1]);
                    [0.78f32, -0.78, 1.57, -1.57]
                        .into_iter()
                        .map(|dy| [(y0 + dy).sin(), (y0 + dy).cos()])
                        .find(|&d| has_floor(d))
                        .unwrap_or(raw_dir_xz)
                }
            } else {
                raw_dir_xz
            };
            const FALLBACK_YAW_OFFSETS: [f32; 6] = [0.0, 1.57, -1.57, std::f32::consts::PI, 0.78, -0.78];
            let rot = FALLBACK_YAW_OFFSETS[(self.fallback_escape_attempts as usize) % FALLBACK_YAW_OFFSETS.len()];
            self.fallback_escape_attempts = self.fallback_escape_attempts.saturating_add(1);
            let y_rot = base_dir_xz[0].atan2(base_dir_xz[1]) + rot;
            let dir_xz = [y_rot.sin(), y_rot.cos()];
            let act = if airborne_goal_clear && state.air_roll_ok {
                TasAction::AirRoll { yaw: y_rot }
            } else if state.grounded
                && self.fallback_escape_attempts >= 3
                && goal[1] > state.pos[1] + 2.0
                && !self.escape_solver.suppress_bullet_jump
            {
                // Boxed inside a sunken trench/well below the goal where capsule sweeps clip the lip:
                // launch a steep upward BulletJump to vault clear onto the upper floor or updraft.
                TasAction::BulletJump { yaw: y_rot, pitch: 0.95 }
            } else if state.grounded && self.fallback_escape_attempts >= 2 {
                // On retry, roll off narrow elevated lintel lips where Sprint hangs at 0 m/s.
                TasAction::GroundRoll { dir: dir_xz }
            } else {
                TasAction::Sprint { dir: dir_xz }
            };
            let end_pt = [state.pos[0] + dir_xz[0] * 2.0, state.pos[1], state.pos[2] + dir_xz[1] * 2.0];
            self.last_arc_probes.push(wf_spatial::telemetry::ArcProbe {
                kind: "escape_fallback".to_owned(),
                points: vec![state.pos, end_pt],
                clear: false,
                hit_pos: None,
            });
            self.last_action = Some(act);
            self.stuck_s = 0.0;
            self.post_escape_rebuild = true;
            let fallback_plan = TasMpcPlan {
                action: act,
                trajectory: vec![state.pos, end_pt],
                compute_us: 15,
                eval_branches: 0,
                min_clearance: local_clr,
                mode: state.mode,
                best_cost: af.cost_to_go(state.pos),
                candidates: vec![wf_spatial::telemetry::ManeuverCandidate {
                    name: act.short_name().to_owned(),
                    feasible: true,
                    reject_reason: "stuck_escape_fallback".to_owned(),
                    progress_rate: 0.0,
                    chosen: true,
                }],
            };
            self.commitment = Some(CommitmentState {
                action: act,
                medium,
                remaining_s: ESCAPE_COMMITMENT_S,
                origin_pos: state.pos,
                goal_snapshot: goal,
                interact_stop: self.mpc_cfg.interact_stop,
                dynamics_sig: dyn_sig,
                is_escape: true,
                plan_cache: fallback_plan.clone(),
            });
            return fallback_plan;
        }

        // Honor an active normal ballistic parkour commitment (ADR-0025) after Layer 1 corridor
        // maintenance and EscapeSolver checks, aborting immediately on any safety or state shift.
        let corridor_rebuilt = self.air_field_gen != gen_before_layer1;
        if let Some(mut c) = self.commitment.take() {
            c.remaining_s -= dt;
            let goal_interrupt_tol = (d3(state.pos, goal) * 0.22).clamp(3.5, 18.0);
            let interrupted = corridor_rebuilt
                || close_block
                || ballistic_grounded_mismatch(c.action, state.grounded)
                || ballistic_wall_hit(
                    c.action,
                    state,
                    self.profile,
                    self.physics.abilities.titania_capsule_radius,
                    world,
                )
                || self.mpc_cfg.suppress_ballistic_impulse
                || near_goal
                || c.medium != medium
                || c.dynamics_sig != dyn_sig
                || d3(goal, c.goal_snapshot) > goal_interrupt_tol
                || c.interact_stop != self.mpc_cfg.interact_stop;
            if !interrupted && c.remaining_s > 0.0 {
                let mut held = c.plan_cache.clone();
                held.compute_us = 0;
                held.eval_branches = 0;
                held.min_clearance = local_clr;
                self.commitment = Some(c);
                return held;
            }
        }

        let plan = mpc::plan_mpc_with_reachability(
            state,
            self.profile,
            &self.physics,
            af,
            world,
            self.last_action,
            &self.mpc_cfg,
            &self.reachability,
        );
        self.last_action = Some(plan.action);
        let commit_s = commitment_duration_s(plan.action) * self.mpc_cfg.commit_scale;
        if is_committable_ballistic(plan.action)
            && commit_s > 0.0
            && !self.mpc_cfg.suppress_ballistic_impulse
            && !near_goal
            && !close_block
            && plan.min_clearance >= CLOSE_BLOCK_CLEARANCE_M
            && !ballistic_wall_hit(
                plan.action,
                state,
                self.profile,
                self.physics.abilities.titania_capsule_radius,
                world,
            )
        {
            self.commitment = Some(CommitmentState {
                action: plan.action,
                medium,
                remaining_s: commit_s,
                origin_pos: state.pos,
                goal_snapshot: goal,
                interact_stop: self.mpc_cfg.interact_stop,
                dynamics_sig: dyn_sig,
                is_escape: false,
                plan_cache: plan.clone(),
            });
        }
        plan
    }

    pub fn air_field(&self) -> Option<&AirField> {
        self.air_field.as_ref()
    }

    pub fn air_field_gen(&self) -> u64 {
        self.air_field_gen
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wf_spatial::physx::{DynamicObstacle, DynamicObstacleKind};

    #[test]
    fn air_field_does_not_thrash_near_local_goal() {
        let mut planner = TasPlanner::new(MovementProfile::OperatorParkour, TasPhysics::default());
        let world = TasWorldRef { geom: None, dynamics: &[], pits: &[] };
        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let goal = [50.0, 0.0, 0.0];
        let _ = planner.plan_step(&st, goal, &world);
        let g1 = planner.air_field_gen();
        for _ in 0..10 {
            let _ = planner.plan_step(&st, goal, &world);
        }
        assert_eq!(planner.air_field_gen(), g1, "stationary agent near local_goal must not rebuild AirField every tick");
    }

    #[test]
    fn closed_door_leaf_does_not_emit_legacy_door_wait_intercept() {
        let mut planner = TasPlanner::new(MovementProfile::OperatorParkour, TasPhysics::default());
        let door = DynamicObstacle {
            lo: [1.8, 0.0, -1.5],
            hi: [2.2, 3.0, 1.5],
            kind: DynamicObstacleKind::DoorLeaf,
            pose: None,
            shape: None,
        };
        let dynamics = [door];
        let world = TasWorldRef { geom: None, dynamics: &dynamics, pits: &[] };
        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        for _ in 0..15 {
            let plan = planner.plan_step(&st, [20.0, 0.0, 0.0], &world);
            assert_ne!(
                plan.candidates.first().map(|c| c.reject_reason.as_str()),
                Some("door_wait"),
                "legacy door_wait intercept must be removed"
            );
            assert_eq!(planner.commitment_remaining_s(), 0.0, "EscapeSolver must not fire before 1.0 s");
        }
    }

    #[test]
    fn movement_feature_toggles_disable_operator_and_frame_abilities() {
        let world = TasWorldRef { geom: None, dynamics: &[], pits: &[] };
        let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        st.sling_energy = 100.0;
        st.frame_energy = 150.0;

        // 1. Operator disabled on OperatorParkour -> never emits TransferenceToggle.
        let mut op_planner = TasPlanner::new(MovementProfile::OperatorParkour, TasPhysics::default());
        op_planner.mpc_cfg.allow_operator = false;
        let p_op = op_planner.plan_step(&st, [30.0, 0.0, 0.0], &world);
        assert!(!matches!(p_op.action, TasAction::TransferenceToggle | TasAction::VoidSling { .. }));

        // 2. Gauss disabled on GaussRush -> never emits AbilityCast(1).
        let mut g_planner = TasPlanner::new(MovementProfile::GaussRush, TasPhysics::default());
        g_planner.mpc_cfg.allow_gauss = false;
        g_planner.mpc_cfg.allow_operator = false;
        let p_g = g_planner.plan_step(&st, [30.0, 0.0, 0.0], &world);
        assert!(!matches!(p_g.action, TasAction::AbilityCast(1)));

        // 3. Titania disabled on TitaniaFlight -> never emits AbilityCast(4) from ground.
        let mut t_planner = TasPlanner::new(MovementProfile::TitaniaFlight, TasPhysics::default());
        t_planner.mpc_cfg.allow_titania = false;
        let p_t = t_planner.plan_step(&st, [30.0, 0.0, 0.0], &world);
        assert!(!matches!(p_t.action, TasAction::AbilityCast(4)));
    }

    #[test]
    fn ballistic_mpc_commits_while_sprint_re_evaluates_each_tick() {
        let world = TasWorldRef { geom: None, dynamics: &[], pits: &[] };
        let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let goal = [40.0, 0.0, 0.0];

        // 1. Ballistic parkour action commits for `commitment_duration_s * commit_scale` (ADR-0025).
        let p1 = planner.plan_step_dt(&st, goal, 0.05, &world);
        assert!(p1.eval_branches > 0);
        assert!(is_committable_ballistic(p1.action));
        assert!(planner.commitment_remaining_s() > 0.0);

        st.pos[0] = 2.0;
        let p2 = planner.plan_step_dt(&st, goal, 0.05, &world);
        assert_eq!(p2.action, p1.action, "committed ballistic action must hold across 50 ms tick");
        assert_eq!(p2.eval_branches, 0);

        // 2. Non-ballistic Sprint (e.g. during ballistic suppression) re-evaluates fresh each tick.
        let mut sprint_planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        sprint_planner.mpc_cfg.suppress_ballistic_impulse = true;
        let s1 = sprint_planner.plan_step_dt(&st, goal, 0.05, &world);
        assert!(s1.eval_branches > 0);
        assert_eq!(sprint_planner.commitment_remaining_s(), 0.0);
        st.pos[0] = 4.0;
        let s2 = sprint_planner.plan_step_dt(&st, goal, 0.05, &world);
        assert!(s2.eval_branches > 0, "non-ballistic Sprint must evaluate fresh each tick");
    }

    #[test]
    fn water_medium_dispatches_to_6dof_flight_thrust() {
        let world = TasWorldRef { geom: None, dynamics: &[], pits: &[] };
        let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        st.in_water = true;
        st.grounded = false;
        assert_eq!(detect_medium(&st, planner.profile), LocomotionMedium::Water);
        let plan = planner.plan_step_dt(&st, [25.0, 8.0, 0.0], 0.05, &world);
        assert!(
            matches!(plan.action, TasAction::FlightThrust3D { .. }),
            "Water medium must dispatch to 6-DOF FlightThrust3D, got {:?}",
            plan.action
        );
    }

    #[test]
    fn distant_moving_target_does_not_thrash_air_field_or_commitment() {
        let world = TasWorldRef { geom: None, dynamics: &[], pits: &[] };
        let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let p1 = planner.plan_step_dt(&st, [80.0, 0.0, 0.0], 0.05, &world);
        let g1 = planner.air_field_gen();
        assert!(p1.eval_branches > 0);
        // CaptureTarget runs 5 m further away at 85 m distance: must NOT rebuild Navigation Corridor or thrash commitment.
        let p2 = planner.plan_step_dt(&st, [85.0, 0.0, 0.0], 0.05, &world);
        assert_eq!(planner.air_field_gen(), g1, "distant moving goal must not trigger AirField rebuild storm");
        assert_eq!(p2.action, p1.action, "distant moving goal must preserve active ballistic commitment");
        assert!(planner.commitment_remaining_s() > 0.0);
    }

    #[test]
    fn smoothed_long_segment_midpoint_is_on_path_and_does_not_thrash() {
        let poly = [[0.0, 0.0, 0.0], [24.0, 0.0, 0.0]];
        assert!(dist_to_polyline([12.0, 0.0, 0.0], &poly) < 1e-4);
        assert!((dist_to_polyline([12.0, 0.0, 3.0], &poly) - 3.0).abs() < 1e-4);
        assert!((dist_to_polyline([30.0, 0.0, 0.0], &poly) - 6.0).abs() < 1e-4);
    }

    #[test]
    fn vertical_in_place_jump_does_not_reset_stuck_timer() {
        let world = TasWorldRef { geom: None, dynamics: &[], pits: &[] };
        let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let goal = [30.0, 0.0, 0.0];
        for _ in 0..10 {
            let _ = planner.plan_step_dt(&st, goal, 0.05, &world);
        }
        assert!(planner.stuck_s >= 0.40);
        // Jump straight up +4.5 m in place (same x, z, airborne): must NOT reset stuck_s!
        st.pos[1] = 4.5;
        st.grounded = false;
        st.mode = MoveMode::ParkourAir;
        let _ = planner.plan_step_dt(&st, goal, 0.05, &world);
        assert!(
            planner.stuck_s >= 0.45,
            "airborne vertical jump in place must not reset stuck_s (got {})",
            planner.stuck_s
        );
        // Landing on a genuinely higher floor (+3.0 m, grounded) DOES reset stuck_s.
        st.pos[1] = 3.0;
        st.grounded = true;
        st.mode = MoveMode::ParkourGround;
        let _ = planner.plan_step_dt(&st, goal, 0.05, &world);
        assert!(planner.stuck_s < 0.01, "landing on a higher floor must reset stuck_s");
    }

    #[test]
    fn heavy_landing_staggers_sprint_but_landing_cancel_preserves_momentum() {
        let geom = Geometry::from_tris(vec![
            [[-20.0, 0.0, -20.0], [20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
            [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, 20.0]],
        ]);
        let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
        let phys = TasPhysics::default();
        let falling = AgentState {
            pos: [0.0, 0.4, 0.0],
            vel: [12.0, -11.0, 0.0],
            mode: MoveMode::ParkourAir,
            grounded: false,
            ..AgentState::default()
        };
        let hard = phys.step_action(&falling, TasAction::Sprint { dir: [1.0, 0.0] }, 0.35, 0.42, MovementProfile::UniversalParkour, &world, false);
        assert!(hard.state.grounded && hard.state.action_lock_s > 0.5, "un-cancelled hard fall must apply stagger lock");
        assert!(hard.state.speed_xz() < 1.0, "hard landing stagger must zero horizontal speed, got {}", hard.state.speed_xz());

        let clean = phys.step_action(&falling, TasAction::LandingCancel { dir: [1.0, 0.0] }, 0.35, 0.42, MovementProfile::UniversalParkour, &world, false);
        assert!(clean.state.grounded && clean.state.action_lock_s == 0.0, "LandingCancel must prevent heavy-landing stagger");
        assert!(clean.state.speed_xz() > 8.0, "LandingCancel must keep horizontal speed, got {}", clean.state.speed_xz());
    }

    #[test]
    fn tas_planner_uses_capsule_escape_under_overhang_and_routes_open_landscape() {
        // 1. Indoor overhang stall (`Tile f0866f6527ca` pattern): solid floor at y=0, low overhang at y=1.8 m,
        //    front wall at x=1.2 m, open escape corridor behind/sideways.
        let mut lb = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        lb.add_static_box([-15.0, -0.5, -15.0], [15.0, 0.0, 15.0]);
        lb.add_static_box([-2.5, 1.75, -2.5], [2.5, 2.25, 2.5]);
        lb.add_static_box([1.1, 0.0, -3.0], [1.6, 4.0, 3.0]);
        let indoor_geom = lb.build();
        let world = TasWorldRef {
            geom: Some(&indoor_geom),
            dynamics: &[],
            pits: &[],
        };
        let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let mut escape_plan = None;
        for _ in 0..25 {
            let p = planner.plan_step_dt(&st, [20.0, 4.0, 0.0], 0.05, &world);
            if !planner.last_arc_probes().is_empty() && planner.commitment_remaining_s() > 0.0 {
                escape_plan = Some(p);
                break;
            }
        }
        let ep = escape_plan.expect("EscapeSolver must engage and commit safe 3D PhysX escape");
        assert!(
            !matches!(ep.action, TasAction::BulletJump { pitch, .. } if pitch > 0.35),
            "EscapeSolver must never launch an upward BulletJump into a 1.8 m overhang, got {:?}",
            ep.action
        );
        assert!(!planner.last_arc_probes().is_empty(), "EscapeSolver probes must be exported");

        // 2. Open-World `PxHeightField` landscape (`1000 x 1000 m`): must dispatch to `SkyRayField`!
        let mut ow = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        ow.add_heightfield([0.0, 0.0, 0.0], 11, 11, 100.0, 100.0, vec![0.0; 121], Vec::new());
        let ow_geom = ow.build();
        let ow_world = TasWorldRef {
            geom: Some(&ow_geom),
            dynamics: &[],
            pits: &[],
        };
        let mut ow_planner = TasPlanner::new(MovementProfile::TitaniaFlight, TasPhysics::default());
        let mut flyer = AgentState::new_grounded([120.0, 22.0, 120.0]);
        flyer.grounded = false;
        flyer.mode = MoveMode::Flight3D;
        let sky_plan = ow_planner.plan_step_dt(&flyer, [820.0, 25.0, 820.0], 0.05, &ow_world);
        assert_eq!(ow_planner.active_topology(), wf_proto::WorldTopology::Landscape);
        assert!(ow_planner.sky_field().is_some(), "Open-World must steer via SkyRayField without indoor voxel grid");
        assert!(matches!(sky_plan.action, TasAction::FlightThrust3D { .. }));
    }

    #[test]
    fn portal_passthrough_does_not_trigger_target_shifted_rebuild_at_24m() {
        let mut lb = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        lb.add_static_box([-10.0, -0.5, -10.0], [10.0, 0.0, 90.0]);
        let geom = lb.build();
        let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };

        let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        let mut pp = PortalPassthrough::new();
        let wp = [0.0, 0.0, 40.0];
        let final_goal = [0.0, 0.0, 120.0];

        let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let eff0 = pp.project(st.pos, wp, final_goal, 0.05, Some(&geom));
        assert!(eff0[2] > wp[2] + 3.0, "must project doorway immediately on first sight: {eff0:?}");
        let _ = planner.plan_step_hud_dt(&st, Some(eff0), 0.05, &world);
        let gen0 = planner.air_field_gen();
        assert_eq!(planner.last_rebuild_reason(), "initial");

        // Approach across 24 m threshold (`30 m -> 23 m -> 15 m -> 5 m`): zero TargetShifted rebuilds.
        for &z in &[10.0f32, 17.0, 25.0, 35.0] {
            st.pos = [0.0, 0.0, z];
            let eff = pp.project(st.pos, wp, final_goal, 0.05, Some(&geom));
            assert_eq!(eff, eff0, "projected doorway target must not step at z={z}");
            let _ = planner.plan_step_hud_dt(&st, Some(eff), 0.05, &world);
            assert_eq!(
                planner.air_field_gen(),
                gen0,
                "crossing 24 m doorway distance must not trigger {} rebuild at z={z}",
                planner.last_rebuild_reason()
            );
        }
    }

    #[test]
    fn off_path_decouples_horizontal_and_vertical_tolerance() {
        let mut lb = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        lb.add_static_box([-5.0, -0.5, -18.0], [40.0, 0.0, 18.0]);
        let geom = lb.build();
        let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
        let goal = [30.0, 0.0, 0.0];

        // 1. Airborne 5 m vertical arc + 7 m XZ deviation (3D = 8.6 m > old 8.0 m) must NOT trigger OffPath.
        let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        let grounded_start = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let _ = planner.plan_step_dt(&grounded_start, goal, 0.05, &world);
        let gen0 = planner.air_field_gen();

        let mut air = AgentState::new_grounded([12.0, 5.0, 7.0]);
        air.grounded = false;
        air.mode = MoveMode::ParkourAir;
        let _ = planner.plan_step_dt(&air, goal, 0.05, &world);
        assert_eq!(
            planner.air_field_gen(),
            gen0,
            "airborne 5 m Y + 7 m XZ arc must not trigger OffPath (got {})",
            planner.last_rebuild_reason()
        );

        // 2. Airborne > 13.5 m XZ MUST trigger OffPath.
        air.pos = [12.0, 5.0, 14.0];
        let _ = planner.plan_step_dt(&air, goal, 0.05, &world);
        assert!(planner.air_field_gen() > gen0, "airborne XZ=14.0 m > 13.5 m must trigger OffPath");
        assert_eq!(planner.last_rebuild_reason(), "off_path");

        // 3. Airborne |dy| > 9.0 m MUST trigger OffPath even at XZ = 0.
        let mut planner_y = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        let _ = planner_y.plan_step_dt(&grounded_start, goal, 0.05, &world);
        let gen_y0 = planner_y.air_field_gen();
        air.pos = [12.0, 9.5, 0.0];
        let _ = planner_y.plan_step_dt(&air, goal, 0.05, &world);
        assert!(planner_y.air_field_gen() > gen_y0, "airborne |dy|=9.5 m > 9.0 m must trigger OffPath");
        assert_eq!(planner_y.last_rebuild_reason(), "off_path");

        // 4. Grounded XZ = 7.5 m (<= 8.0 m) must NOT trigger OffPath, while XZ = 8.5 m (> 8.0 m) MUST.
        let mut planner_g = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        let _ = planner_g.plan_step_dt(&grounded_start, goal, 0.05, &world);
        let gen_g0 = planner_g.air_field_gen();
        let g_ok = AgentState::new_grounded([12.0, 0.0, 7.5]);
        let _ = planner_g.plan_step_dt(&g_ok, goal, 0.05, &world);
        assert_eq!(
            planner_g.air_field_gen(),
            gen_g0,
            "grounded XZ=7.5 m <= 8.0 m must not trigger OffPath (got {})",
            planner_g.last_rebuild_reason()
        );
        let g_far = AgentState::new_grounded([12.0, 0.0, 8.5]);
        let _ = planner_g.plan_step_dt(&g_far, goal, 0.05, &world);
        assert!(planner_g.air_field_gen() > gen_g0, "grounded XZ=8.5 m > 8.0 m must trigger OffPath");
        assert_eq!(planner_g.last_rebuild_reason(), "off_path");
    }

    #[test]
    fn escape_commitment_holds_550ms_exits_early_at_1_8m_and_enforces_1_5s_cooldown() {
        let mut lb = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        lb.add_static_box([-15.0, -0.5, -15.0], [15.0, 0.0, 15.0]);
        lb.add_static_box([-2.5, 1.75, -2.5], [2.5, 2.25, 2.5]);
        lb.add_static_box([1.1, 0.0, -3.0], [1.6, 4.0, 3.0]);
        let geom = lb.build();
        let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
        let goal = [20.0, 0.0, 0.0];

        // Part A: hold commitment 0.50..0.60 s and enforce 1.5 s post-escape cooldown.
        let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        for _ in 0..21 {
            let _ = planner.plan_step_dt(&st, goal, 0.05, &world);
            if planner.commitment_remaining_s() > 0.0 {
                break;
            }
        }
        let rem0 = planner.commitment_remaining_s();
        assert!(
            (0.50..=0.60).contains(&rem0),
            "EscapeSolver commitment must be 0.50..0.60 s, got {rem0}"
        );

        // Stay pinned: must remain committed for at least 0.50 s (10 ticks of 0.05 s).
        for tick in 1..=10 {
            let _ = planner.plan_step_dt(&st, goal, 0.05, &world);
            assert!(
                planner.commitment_remaining_s() > 0.0,
                "escape commitment ended too early at tick {tick} ({} s)",
                tick as f32 * 0.05
            );
        }
        // Completing commitment (within 0.60 s) triggers post_escape rebuild.
        let mut completed = false;
        for _ in 0..3 {
            let _ = planner.plan_step_dt(&st, goal, 0.05, &world);
            if planner.commitment_remaining_s() == 0.0 {
                completed = true;
                break;
            }
        }
        assert!(completed, "escape commitment must finish by 0.60 s");
        assert_eq!(planner.last_rebuild_reason(), "post_escape");

        // Post-escape cooldown: must NOT re-trigger for 1.45 s after completion.
        for tick in 1..=29 {
            let _ = planner.plan_step_dt(&st, goal, 0.05, &world);
            assert_eq!(
                planner.commitment_remaining_s(),
                0.0,
                "post-escape cooldown must suppress re-trigger at {:.2} s",
                tick as f32 * 0.05
            );
        }
        // Once 1.5 s cooldown elapses while still stuck, EscapeSolver may fire again.
        let mut refired = false;
        for _ in 0..4 {
            let _ = planner.plan_step_dt(&st, goal, 0.05, &world);
            if planner.commitment_remaining_s() > 0.0 {
                refired = true;
                break;
            }
        }
        assert!(refired, "EscapeSolver must be allowed to re-fire after 1.5 s cooldown");

        // Part B: moving d_xz >= 1.8 m during escape commitment exits commitment early.
        let mut planner_b = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        for _ in 0..21 {
            let _ = planner_b.plan_step_dt(&st, goal, 0.05, &world);
            if planner_b.commitment_remaining_s() > 0.0 {
                break;
            }
        }
        assert!(planner_b.commitment_remaining_s() >= 0.50);
        let moved = AgentState::new_grounded([-1.85, 0.0, 0.0]);
        let _ = planner_b.plan_step_dt(&moved, goal, 0.05, &world);
        assert_eq!(
            planner_b.commitment_remaining_s(),
            0.0,
            "escape commitment must exit early once d_xz >= 1.8 m"
        );
        assert_eq!(planner_b.last_rebuild_reason(), "post_escape");
    }

    #[test]
    fn near_goal_within_3_8m_suppresses_escape_trigger() {
        let mut lb = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        lb.add_static_box([-15.0, -0.5, -15.0], [15.0, 0.0, 15.0]);
        let geom = lb.build();
        let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);

        // 1. Extraction / goal at 3.4 m (<= 3.8 m): never triggers EscapeSolver.
        let mut ext_planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        for tick in 0..40 {
            let _ = ext_planner.plan_step_dt(&st, [3.4, 0.0, 0.0], 0.05, &world);
            assert_eq!(
                ext_planner.commitment_remaining_s(),
                0.0,
                "goal within 3.8 m must suppress Escape Trigger (tick {tick})"
            );
            assert!(ext_planner.last_arc_probes().is_empty());
        }

        // 2. [X] interact_stop at 3.6 m (<= 3.8 m) suppresses EscapeSolver even if goal is farther.
        let mut interact_planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        interact_planner.mpc_cfg.interact_stop = Some([3.6, 0.0, 0.0]);
        for tick in 0..40 {
            let _ = interact_planner.plan_step_dt(&st, [10.0, 0.0, 0.0], 0.05, &world);
            assert_eq!(
                interact_planner.commitment_remaining_s(),
                0.0,
                "interact_stop within 3.8 m must suppress Escape Trigger (tick {tick})"
            );
        }

        // 3. Goal at 4.5 m (> 3.8 m) with no interact_stop still triggers EscapeSolver at 1.0 s.
        let mut far_planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        for _ in 0..21 {
            let _ = far_planner.plan_step_dt(&st, [4.5, 0.0, 0.0], 0.05, &world);
        }
        assert!(
            far_planner.commitment_remaining_s() > 0.0,
            "goal > 3.8 m away must still allow EscapeSolver"
        );
    }

    #[test]
    fn updraft_column_triggers_lateral_escape_and_avoids_ceiling_pin() {
        // Synthetic Orokin Void updraft shaft: goal is behind the -Z shaft wall (`z = -16`),
        // while the open exit out of the shaft is in +Z (`z > 2.5`) wrapping around a side
        // hallway back to -Z (matches `tas_1796595341193` t=53..68s).
        let mut b = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        b.add_static_box([-4.0, -0.5, -20.0], [12.0, 0.0, 10.0]); // floor
        b.add_static_box([-4.0, 10.0, -20.0], [12.0, 10.5, 10.0]); // ceiling
        b.add_static_box([-3.0, 0.0, -4.0], [-2.5, 10.5, 10.0]); // -X wall
        b.add_static_box([2.5, 0.0, -20.0], [3.0, 10.5, 3.0]); // inner divider wall (+X of shaft)
        b.add_static_box([-3.0, 0.0, -3.0], [3.0, 10.5, -2.5]); // -Z wall blocking direct path to goal
        b.add_static_box([11.5, 0.0, -20.0], [12.0, 10.5, 10.0]); // outer +X wall
        b.add_static_box([-4.0, 0.0, 9.5], [12.0, 10.5, 10.0]); // outer +Z wall
        let geom = b.build();

        let world = TasWorldRef {
            geom: Some(&geom),
            dynamics: &[],
            pits: &[],
        };
        let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        planner.mpc_cfg.allow_operator = false;
        let phys = TasPhysics::default();
        let goal = [7.0, 0.0, -14.0];
        let mut st = AgentState::new_grounded([0.0, 2.0, 0.0]);
        st.grounded = false;
        st.vel = [0.0, -2.0, 0.0];
        let dt = 0.05f32;
        let mut escaped = false;
        let mut ceiling_ticks = 0usize;
        for _ in 0..160 {
            if st.pos[2] >= 4.0 || st.pos[0] >= 4.0 {
                escaped = true;
                break;
            }
            let plan = planner.plan_step_dt(&st, goal, dt, &world);
            let mut res = phys.step_action(&st, plan.action, dt, 0.36, planner.profile, &world, false);
            // Active updraft column inside x in [-2.2, 2.2], z in [-2.2, 2.2].
            if res.state.pos[0].abs() <= 2.2 && res.state.pos[2].abs() <= 2.2 {
                res.state.vel[1] = (res.state.vel[1] + 105.0 * dt).min(30.0);
                res.state.grounded = false;
            }
            if res.state.pos[1] > 8.0 {
                ceiling_ticks += 1;
            }
            if res.state.grounded {
                res.state.grounded_ticks = st.grounded_ticks.saturating_add(1);
                res.state.air_jumps = 1;
                res.state.air_roll_ok = true;
            } else {
                res.state.grounded_ticks = 0;
            }
            st = res.state;
        }
        assert!(
            escaped && ceiling_ticks <= 25,
            "planner must escape adversarial updraft column laterally instead of pinning to ceiling (escaped={escaped}, ceiling_ticks={ceiling_ticks}, end_pos={:?})",
            st.pos
        );
    }
}

// Isolated parallel workstream seams (#61, #62, #65, #66, #67):
pub mod arbiter_scurve;
pub mod capabilities;
pub mod director;
pub mod escape;
pub mod locomotion;
pub mod minigames;

/// Unified control directive emitted by the 20 Hz brain for the 250 Hz hardware executor (#59).
#[derive(Clone, Debug)]
pub struct ControlDirective {
    pub active: bool,
    pub action: Option<TasAction>,
    pub move_dir: [f32; 3],
    pub pre_align_cone_rad: f32,
    pub next_impulse_in_ms: f32,
    pub combat: CombatDirective,
    pub interact_gate: InteractGate,
    pub cursor_mode: wf_proto::CursorMode,
}

impl Default for ControlDirective {
    fn default() -> Self {
        Self {
            active: false,
            action: None,
            move_dir: [0.0; 3],
            pre_align_cone_rad: 0.17,
            next_impulse_in_ms: 1000.0,
            combat: CombatDirective {
                action: CombatAction::None,
                request_reload: false,
                request_weapon_swap: false,
                need_warframe_weapons: false,
            },
            interact_gate: InteractGate::None,
            cursor_mode: wf_proto::CursorMode::Relative3DCamera,
        }
    }
}

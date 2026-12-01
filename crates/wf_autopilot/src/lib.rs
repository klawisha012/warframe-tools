//! `wf_tas_core`: Clean-sheet 3D TAS movement core.
//!
//! - Layer 1 (`air_field`): Macro `HpaGraph` portal selection + local-tile 3D `AirField`
//!   verified by `WorldClearance` sphere-skip and exact `Geometry::capsule_sweep`.
//! - Layer 2 (`state`, `physics`, `mpc`): Unified multi-mode `AgentState`, `TasPhysics`
//!   wrapping `wf_spatial::physics::PhysicsModel`, bounded EMA `SpeedCalibrator`, and
//!   receding-horizon Beam Search Kinodynamic MPC with Tube-MPC lag margin.

pub mod abilities;
pub mod air_field;
pub mod mpc;
pub mod physics;
pub mod planners;
pub mod state;
pub mod tas_arbiter;
pub mod tas_combat;

pub use air_field::{select_macro_target, AirField, MacroTarget, RespawnPit};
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

use wf_spatial::d3;
use wf_spatial::hpa::HpaGraph;
use wf_spatial::navmesh::Nav;
use wf_spatial::physx::{DynamicObstacle, Geometry, WorldClearance};
use wf_spatial::TilePlacement;

/// Active **Maneuver Commitment** state held across 20 Hz planner ticks (ADR-0016).
#[derive(Clone, Debug)]
pub struct CommitmentState {
    pub action: TasAction,
    pub medium: LocomotionMedium,
    pub remaining_s: f32,
    pub goal_snapshot: [f32; 3],
    pub interact_stop: Option<[f32; 3]>,
    pub dynamics_sig: u64,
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

/// High-level facade owning cached `AirField`, `TasPhysics`, `SpeedCalibrator`, and **Maneuver Commitment**.
pub struct TasPlanner {
    pub profile: MovementProfile,
    pub physics: TasPhysics,
    pub calibrator: SpeedCalibrator,
    pub mpc_cfg: TasMpcConfig,
    air_field: Option<AirField>,
    air_field_gen: u64,
    last_build_pos: [f32; 3],
    last_goal: [f32; 3],
    last_dynamics_sig: u64,
    last_grounded_pos: Option<[f32; 3]>,
    last_action: Option<TasAction>,
    commitment: Option<CommitmentState>,
    finite_miss_cd: u8,
    /// Progress-based stuck escape state (seconds without >= 1.8 m progress).
    stuck_anchor: Option<[f32; 3]>,
    stuck_s: f32,
}

fn dynamics_signature(dynamics: &[DynamicObstacle], pos: [f32; 3]) -> u64 {
    // Only hash nearby blocking obstacles overlapping our vertical corridor (`±18 m` XZ,
    // `[pos.y - 2.5, pos.y + 4.5]`) quantized to 1 m so rotating ceiling chandeliers / distant
    // pillars (`y = pos.y + 7 m` in `ace383b0`) never trigger 60 Hz AirField rebuild storms.
    let mut h: u64 = 0x517C_C1B7_2722_0A95;
    for obs in dynamics {
        if !matches!(
            obs.kind,
            wf_spatial::physx::DynamicObstacleKind::PopUpBarrier
                | wf_spatial::physx::DynamicObstacleKind::TallPillar
        ) || crate::air_field::is_passable_void_mechanism(obs)
        {
            continue;
        }
        if obs.hi[1] < pos[1] - 2.5 || obs.lo[1] > pos[1] + 4.5 {
            continue;
        }
        let cx = 0.5 * (obs.lo[0] + obs.hi[0]);
        let cz = 0.5 * (obs.lo[2] + obs.hi[2]);
        if (cx - pos[0]).hypot(cz - pos[2]) > 18.0 {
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
        Self {
            profile,
            physics,
            calibrator: SpeedCalibrator::default(),
            mpc_cfg: TasMpcConfig::default(),
            air_field: None,
            air_field_gen: 0,
            last_build_pos: [f32::NAN; 3],
            last_goal: [f32::NAN; 3],
            last_dynamics_sig: 0,
            last_grounded_pos: None,
            last_action: None,
            commitment: None,
            finite_miss_cd: 0,
            stuck_anchor: None,
            stuck_s: 0.0,
        }
    }

    /// Forces the local `AirField` to rebuild on the next tick (e.g. after profile or shortcut-cache change).
    pub fn invalidate_air_field(&mut self) {
        self.air_field = None;
        self.last_action = None;
        self.commitment = None;
        self.last_grounded_pos = None;
        self.finite_miss_cd = 0;
        self.stuck_anchor = None;
        self.stuck_s = 0.0;
    }

    /// Resets live progress-based stuck tracking (call while intentionally stopped for `[X]` or combat).
    pub fn reset_stuck_timer(&mut self) {
        self.stuck_anchor = None;
        self.stuck_s = 0.0;
        self.commitment = None;
    }

    /// Remaining **Maneuver Commitment** time in seconds (`0.0` if uncommitted).
    pub fn commitment_remaining_s(&self) -> f32 {
        self.commitment.as_ref().map_or(0.0, |c| c.remaining_s.max(0.0))
    }

    /// Rebuilds the local `AirField` when the agent moves `> 7 m` from its build center,
    /// drifts off finite grid cells, nears the active `local_goal`, dynamics change, or goal shifts `> 3 m`.
    #[allow(clippy::too_many_arguments)]
    pub fn ensure_air_field(
        &mut self,
        pos: [f32; 3],
        goal: [f32; 3],
        geom: Option<&Geometry>,
        clearance: Option<&WorldClearance>,
        nav: Option<&Nav>,
        hpa: Option<&HpaGraph>,
        tiles: &[TilePlacement],
        dynamics: &[DynamicObstacle],
        pits: &[RespawnPit],
    ) -> &AirField {
        self.ensure_air_field_anchored(pos, pos, false, goal, geom, clearance, nav, hpa, tiles, dynamics, pits)
    }

    #[allow(clippy::too_many_arguments)]
    fn ensure_air_field_anchored(
        &mut self,
        pos: [f32; 3],
        macro_anchor: [f32; 3],
        airborne_over_gap: bool,
        goal: [f32; 3],
        geom: Option<&Geometry>,
        clearance: Option<&WorldClearance>,
        nav: Option<&Nav>,
        hpa: Option<&HpaGraph>,
        tiles: &[TilePlacement],
        dynamics: &[DynamicObstacle],
        pits: &[RespawnPit],
    ) -> &AirField {
        let dyn_sig = dynamics_signature(dynamics, pos);
        self.finite_miss_cd = self.finite_miss_cd.saturating_sub(1);
        let finite_miss = self.air_field.as_ref().is_some_and(|af| af.finite_cost(pos).is_none())
            && self.finite_miss_cd == 0;
        // Scale goal-shift rebuild tolerance with distance so a fleeing CaptureTarget 80 m away
        // doesn't trigger 4 Hz AirField rebuild storms while keeping tight 3 m precision up close.
        let goal_shift_tol = (d3(pos, goal) * 0.22).clamp(3.0, 18.0);
        let need_rebuild = match &self.air_field {
            None => true,
            Some(af) => {
                d3(pos, self.last_build_pos) > 13.0
                    || d3(goal, self.last_goal) > goal_shift_tol
                    || dyn_sig != self.last_dynamics_sig
                    || finite_miss
                    || (d3(pos, af.local_goal()) < 8.0
                        && d3(af.local_goal(), goal) > 2.5
                        && d3(pos, self.last_build_pos) > 10.0)
            }
        };
        if need_rebuild {
            let af = AirField::build_with_macro_anchor(
                pos,
                macro_anchor,
                goal,
                self.profile,
                geom,
                clearance,
                nav,
                hpa,
                tiles,
                dynamics,
                pits,
            );
            // Monotonic cost-to-go guard ONLY while genuinely airborne over an open drop gap
            // (prevents mid-air atrium jumps snapping down to a basement in `bdead49a`, without
            // EVER locking grounded corner transitions onto a stale backwards AirField!).
            let reject_regression = airborne_over_gap
                && self.air_field.as_ref().is_some_and(|old_af| {
                    d3(goal, self.last_goal) <= 3.0
                        && dyn_sig == self.last_dynamics_sig
                        && d3(pos, old_af.local_goal()) > 4.5
                        && old_af
                            .finite_cost(pos)
                            .is_some_and(|old_c| af.finite_cost(pos).is_none_or(|new_c| new_c > old_c + 1.2))
                });
            if reject_regression {
                self.last_build_pos = pos;
            } else {
                if af.finite_cost(pos).is_none() {
                    // Avoid rebuilding every 16 ms while brushing an unvisited wall voxel.
                    self.finite_miss_cd = 15;
                }
                self.air_field = Some(af);
                self.air_field_gen += 1;
                self.last_build_pos = pos;
                self.last_goal = goal;
                self.last_dynamics_sig = dyn_sig;
            }
        }
        self.air_field.as_ref().unwrap()
    }

    /// Runs one full Layer 1 + Layer 2 planning step at the default 20 Hz (`0.05 s`) cadence.
    #[allow(clippy::too_many_arguments)]
    pub fn plan_step(
        &mut self,
        state: &AgentState,
        goal: [f32; 3],
        world: &TasWorldRef<'_>,
        hpa: Option<&HpaGraph>,
        tiles: &[TilePlacement],
    ) -> TasMpcPlan {
        self.plan_step_dt(state, goal, 0.05, world, hpa, tiles)
    }

    /// Runs one Layer 1 + Layer 2 planning step with explicit elapsed time `dt_s` (ADR-0016).
    ///
    /// Holds the active **Maneuver Commitment** until `remaining_s` expires unless one of the
    /// 4 hard interrupts triggers:
    /// 1. **Locomotion Medium** changed (`Ground <-> Air <-> Water <-> Flight3D <-> Operator`),
    /// 2. Local clearance `< 0.25 m` or nearby **Dynamic Obstacle** signature changed,
    /// 3. Mission goal shifted `> 3.5 m` or `interact_stop` changed,
    /// 4. Progress-based `stuck_escape` triggered (or closed `DoorLeaf` ahead).
    #[allow(clippy::too_many_arguments)]
    pub fn plan_step_dt(
        &mut self,
        state: &AgentState,
        goal: [f32; 3],
        dt_s: f32,
        world: &TasWorldRef<'_>,
        hpa: Option<&HpaGraph>,
        tiles: &[TilePlacement],
    ) -> TasMpcPlan {
        let dt = dt_s.clamp(0.005, 0.25);
        self.physics.speed_scale = self.calibrator.speed_scale;
        let on_mesh_now = world
            .nav
            .is_some_and(|n| n.locate_floor_below(state.pos, 0.85, 2.2, 4.0).is_some());
        if state.grounded || on_mesh_now {
            self.last_grounded_pos = Some(state.pos);
        }
        let airborne_over_gap = !state.grounded && !on_mesh_now;
        let macro_anchor = if airborne_over_gap {
            self.last_grounded_pos
                .filter(|&p| d3(p, state.pos) <= 22.0)
                .unwrap_or(state.pos)
        } else {
            state.pos
        };
        let _ = self.ensure_air_field_anchored(
            state.pos,
            macro_anchor,
            airborne_over_gap,
            goal,
            world.geom,
            world.clearance,
            world.nav,
            hpa,
            tiles,
            world.dynamics,
            world.pits,
        );
        let af = self.air_field.as_ref().unwrap();
        let dyn_sig = dynamics_signature(world.dynamics, state.pos);
        let local_clr = TasPhysics::sample_clearance(state.pos, world);
        let medium = detect_medium(state, self.profile);

        // Live progress-based multi-stage stuck escape (time-based so 20 Hz and 60 Hz behave identically).
        // Use horizontal XZ progress (or a landed vertical floor change) so an in-place vertical
        // BulletJump that falls back to the same (x, z) spot NEVER resets `stuck_s` to stage 0!
        let near_goal = d3(state.pos, goal) <= 1.35;
        if near_goal || state.mode == MoveMode::Flight3D {
            self.stuck_anchor = Some(state.pos);
            self.stuck_s = 0.0;
        } else {
            let made_progress = self.stuck_anchor.is_some_and(|anchor| {
                let d_xz = (state.pos[0] - anchor[0]).hypot(state.pos[2] - anchor[2]);
                let landed_new_floor = state.grounded && (state.pos[1] - anchor[1]).abs() >= 1.8;
                d_xz >= 1.8 || landed_new_floor
            });
            if self.stuck_anchor.is_none() || made_progress {
                self.stuck_anchor = Some(state.pos);
                self.stuck_s = 0.0;
            } else {
                self.stuck_s += dt;
            }
        }

        // DoorLeaf ground-approach guard (strictly bounded to < 0.70 s so it can NEVER
        // block stuck_escape if the obstacle is not an opening door).
        if self.stuck_s < 0.70 && state.mode != MoveMode::Flight3D {
            let desc = af.descent_dir(state.pos);
            let fwd_len = desc[0].hypot(desc[2]);
            if fwd_len > 1e-3 {
                let fx = desc[0] / fwd_len;
                let fz = desc[2] / fwd_len;
                let door_ahead = world.dynamics.iter().find(|d| {
                    if d.kind != wf_spatial::physx::DynamicObstacleKind::DoorLeaf {
                        return false;
                    }
                    if d.hi[1] < state.pos[1] - 0.5 || d.lo[1] > state.pos[1] + 2.8 {
                        return false;
                    }
                    let cx = (d.lo[0] + d.hi[0]) * 0.5;
                    let cz = (d.lo[2] + d.hi[2]) * 0.5;
                    let dx = cx - state.pos[0];
                    let dz = cz - state.pos[2];
                    let along = dx * fx + dz * fz;
                    let lat = (dx * fz - dz * fx).abs();
                    along > 0.1 && along <= 2.8 && lat <= 1.6
                });
                if let Some(door) = door_ahead {
                    let cx = (door.lo[0] + door.hi[0]) * 0.5;
                    let cz = (door.lo[2] + door.hi[2]) * 0.5;
                    let dx = cx - state.pos[0];
                    let dz = cz - state.pos[2];
                    let dist_xz = dx.hypot(dz).max(1e-3);
                    let dir = [dx / dist_xz, dz / dist_xz];
                    let act = TasAction::Sprint { dir };
                    let end_pt = [state.pos[0] + dir[0] * 1.5, state.pos[1], state.pos[2] + dir[1] * 1.5];
                    self.last_action = Some(act);
                    self.commitment = None;
                    return TasMpcPlan {
                        action: act,
                        trajectory: vec![state.pos, end_pt],
                        compute_us: 10,
                        eval_branches: 0,
                        min_clearance: local_clr,
                        mode: MoveMode::ParkourGround,
                        best_cost: af.cost_to_go(state.pos),
                        candidates: vec![wf_spatial::telemetry::ManeuverCandidate {
                            name: "Sprint".into(),
                            feasible: true,
                            reject_reason: "door_wait".into(),
                            progress_rate: 0.0,
                            chosen: true,
                        }],
                    };
                }
            }
        }
        let perched_above_floor = self.stuck_s >= 0.28
            && world.nav.is_some_and(|n| {
                n.locate_floor_below(state.pos, 0.25, 6.0, 2.5)
                    .and_then(|t| n.tri_center(t))
                    .is_some_and(|c| state.pos[1] - c[1] > 2.0)
            });
        let stuck_threshold_s = if self.mpc_cfg.interact_stop.is_some() {
            0.50
        } else if perched_above_floor && (af.local_goal()[1] - state.pos[1]) <= 1.5 {
            0.30
        } else {
            0.75
        };
        if self.stuck_s >= stuck_threshold_s {
            self.commitment = None;
            let desc = af.descent_dir(state.pos);
            let base_yaw = desc[0].atan2(desc[2]);
            let dy_local = af.local_goal()[1] - state.pos[1];
            let descending = desc[1] < -0.18 || dy_local < -2.0 || perched_above_floor;
            let interact_flat = self.mpc_cfg.interact_stop.is_some_and(|stop| (stop[1] - state.pos[1]) <= 2.0);
            let climbing = !descending && !interact_flat && dy_local > 2.2;
            let elapsed_stuck_s = (self.stuck_s - stuck_threshold_s).max(0.0);
            let stage_s = if interact_flat || (!descending && !climbing) { 0.25 } else { 0.30 };
            let stage = ((elapsed_stuck_s / stage_s) as u32) % 5;
            if state.mode == MoveMode::OperatorSling && stage == 0 && elapsed_stuck_s < 0.06 && state.transference_cd_s <= 0.0 {
                let act = TasAction::TransferenceToggle;
                self.last_action = Some(act);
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
            let sprint_offset = |off: f32| {
                let y = base_yaw + off;
                let d = [y.sin(), y.cos()];
                (TasAction::Sprint { dir: d }, d)
            };
            let (act, dir_xz) = if interact_flat {
                // Near a same-floor [X] Capture target / console: NEVER BulletJump (avoids +11 m
                // launches onto upper floors!). If direct chest LOS to `stop` is clear within 4.5 m,
                // walk straight in (+0° / ±35°) instead of orbiting away at ±90°/180°!
                let stop = self.mpc_cfg.interact_stop.unwrap();
                let need_curb_hop = stop[1] > state.pos[1] + 0.45;
                let direct_clear = d3(state.pos, stop) <= 4.5 && world.geom.map_or(true, |g| {
                    g.raycast(
                        [state.pos[0], state.pos[1] + 1.15, state.pos[2]],
                        [stop[0], stop[1] + 1.15, stop[2]],
                    )
                    .is_none()
                });
                if direct_clear {
                    let direct_yaw = (stop[0] - state.pos[0]).atan2(stop[2] - state.pos[2]);
                    let off = match stage {
                        0 => 0.0,
                        1 => 0.60,
                        2 => -0.60,
                        3 => 1.30,
                        _ => -1.30,
                    };
                    let y = direct_yaw + off;
                    let d = [y.sin(), y.cos()];
                    // Use a clean vertical `Space` hop (`DoubleJump`) over 0.5..1.5 m floor curbs/steps
                    // (never BulletJump, which overshoots 18 m or launches onto the 2nd floor!).
                    if need_curb_hop && stage == 0 {
                        (TasAction::DoubleJump { dir: d }, d)
                    } else {
                        (TasAction::Sprint { dir: d }, d)
                    }
                } else {
                    match stage {
                        0 if need_curb_hop => {
                            let d = [base_yaw.sin(), base_yaw.cos()];
                            (TasAction::DoubleJump { dir: d }, d)
                        }
                        0 => sprint_offset(std::f32::consts::FRAC_PI_2),
                        1 if need_curb_hop => sprint_offset(std::f32::consts::FRAC_PI_2),
                        1 => {
                            let d = [base_yaw.sin(), base_yaw.cos()];
                            (TasAction::DoubleJump { dir: d }, d)
                        }
                        2 => sprint_offset(-std::f32::consts::FRAC_PI_2),
                        3 => sprint_offset(std::f32::consts::PI),
                        _ => sprint_offset(std::f32::consts::FRAC_PI_4),
                    }
                }
            } else if descending {
                // Perched on a door lintel / cornice above a lower floor: backstep 180° off the ledge first.
                match stage {
                    0 => sprint_offset(std::f32::consts::PI),
                    1 => sprint_offset(std::f32::consts::FRAC_PI_2),
                    2 => (TasAction::BulletJump { yaw: base_yaw, pitch: 0.68 }, [base_yaw.sin(), base_yaw.cos()]),
                    3 => sprint_offset(-std::f32::consts::FRAC_PI_2),
                    _ => (TasAction::BulletJump { yaw: base_yaw, pitch: 0.88 }, [base_yaw.sin(), base_yaw.cos()]),
                }
            } else if climbing {
                // Step back 180° FIRST to clear overhanging ledges/railings before launching a climb BJ.
                match stage {
                    0 => sprint_offset(std::f32::consts::PI),
                    1 => (TasAction::BulletJump { yaw: base_yaw, pitch: 0.72 }, [base_yaw.sin(), base_yaw.cos()]),
                    2 => sprint_offset(std::f32::consts::FRAC_PI_2),
                    3 => sprint_offset(-std::f32::consts::FRAC_PI_2),
                    _ => (TasAction::BulletJump { yaw: base_yaw, pitch: 0.92 }, [base_yaw.sin(), base_yaw.cos()]),
                }
            } else {
                // Flat corridor / doorway jamb bump: sidestep around the frame FIRST (0.28 s)
                // instead of BulletJumping +8 m onto upper doorway cornices; escalate to BJ only at stage 3+.
                match stage {
                    0 => sprint_offset(std::f32::consts::FRAC_PI_2),
                    1 => sprint_offset(-std::f32::consts::FRAC_PI_2),
                    2 => sprint_offset(std::f32::consts::PI),
                    3 => (TasAction::BulletJump { yaw: base_yaw, pitch: 0.56 }, [base_yaw.sin(), base_yaw.cos()]),
                    _ => (TasAction::BulletJump { yaw: base_yaw, pitch: 0.85 }, [base_yaw.sin(), base_yaw.cos()]),
                }
            };
            let end_pt = [state.pos[0] + dir_xz[0] * 3.0, state.pos[1] + 0.8, state.pos[2] + dir_xz[1] * 3.0];
            self.last_action = Some(act);
            return TasMpcPlan {
                action: act,
                trajectory: vec![state.pos, end_pt],
                compute_us: 10,
                eval_branches: 0,
                min_clearance: TasPhysics::sample_clearance(state.pos, world),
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

        // Maneuver Commitment (ADR-0016): hold the active maneuver across 20 Hz ticks until
        // `remaining_s` expires unless one of the 4 hard interrupts fires:
        // (1) Locomotion Medium changed, (2) clearance < 0.25 m or Dynamic Obstacle changed,
        // (3) goal shifted beyond distance-scaled tolerance or interact_stop changed,
        // (4) stuck_escape (handled above).
        if let Some(mut c) = self.commitment.take() {
            c.remaining_s -= dt;
            let goal_interrupt_tol = (d3(state.pos, goal) * 0.22).clamp(3.5, 18.0);
            let interrupted = c.medium != medium
                || local_clr < 0.25
                || c.dynamics_sig != dyn_sig
                || d3(goal, c.goal_snapshot) > goal_interrupt_tol
                || c.interact_stop != self.mpc_cfg.interact_stop;
            if !interrupted && c.remaining_s > 0.0 {
                let mut held = c.plan_cache.clone();
                held.compute_us = 0;
                held.eval_branches = 0;
                held.min_clearance = local_clr;
                if let Some(first) = held.candidates.first_mut() {
                    first.reject_reason = "committed".to_owned();
                }
                self.commitment = Some(c);
                return held;
            }
        }

        let plan = plan_mpc(state, self.profile, &self.physics, af, world, self.last_action, &self.mpc_cfg);
        self.last_action = Some(plan.action);
        self.commitment = Some(CommitmentState {
            action: plan.action,
            medium,
            remaining_s: commitment_duration_s(plan.action) * self.mpc_cfg.commit_scale.clamp(0.0, 2.5),
            goal_snapshot: goal,
            interact_stop: self.mpc_cfg.interact_stop,
            dynamics_sig: dyn_sig,
            plan_cache: plan.clone(),
        });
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
        let world = TasWorldRef { geom: None, clearance: None, nav: None, dynamics: &[], pits: &[] };
        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let goal = [50.0, 0.0, 0.0];
        let _ = planner.plan_step(&st, goal, &world, None, &[]);
        let g1 = planner.air_field_gen();
        for _ in 0..10 {
            let _ = planner.plan_step(&st, goal, &world, None, &[]);
        }
        assert_eq!(planner.air_field_gen(), g1, "stationary agent near local_goal must not rebuild AirField every tick");
    }

    #[test]
    fn door_leaf_ahead_suppresses_lintel_bullet_jump() {
        let mut planner = TasPlanner::new(MovementProfile::OperatorParkour, TasPhysics::default());
        let door = DynamicObstacle {
            lo: [1.8, 0.0, -1.5],
            hi: [2.2, 3.0, 1.5],
            kind: DynamicObstacleKind::DoorLeaf,
            pose: None,
            shape: None,
        };
        let dynamics = [door];
        let world = TasWorldRef { geom: None, clearance: None, nav: None, dynamics: &dynamics, pits: &[] };
        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let plan = planner.plan_step(&st, [20.0, 0.0, 0.0], &world, None, &[]);
        assert!(matches!(plan.action, TasAction::Sprint { .. }), "expected grounded Sprint at closed DoorLeaf, got {:?}", plan.action);
        assert_eq!(plan.candidates.first().map(|c| c.reject_reason.as_str()), Some("door_wait"));
        // After 45 stationary ticks, DoorLeaf guard MUST yield to stuck_escape (never infinite stall).
        let mut last_plan = plan;
        for _ in 0..46 {
            last_plan = planner.plan_step(&st, [20.0, 0.0, 0.0], &world, None, &[]);
        }
        assert_ne!(
            last_plan.candidates.first().map(|c| c.reject_reason.as_str()),
            Some("door_wait"),
            "DoorLeaf guard must yield to stuck_escape after timeout"
        );
    }

    #[test]
    fn movement_feature_toggles_disable_operator_and_frame_abilities() {
        let world = TasWorldRef { geom: None, clearance: None, nav: None, dynamics: &[], pits: &[] };
        let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        st.sling_energy = 100.0;
        st.frame_energy = 150.0;

        // 1. Operator disabled on OperatorParkour -> never emits TransferenceToggle.
        let mut op_planner = TasPlanner::new(MovementProfile::OperatorParkour, TasPhysics::default());
        op_planner.mpc_cfg.allow_operator = false;
        let p_op = op_planner.plan_step(&st, [30.0, 0.0, 0.0], &world, None, &[]);
        assert!(!matches!(p_op.action, TasAction::TransferenceToggle | TasAction::VoidSling { .. }));

        // 2. Gauss disabled on GaussRush -> never emits AbilityCast(1).
        let mut g_planner = TasPlanner::new(MovementProfile::GaussRush, TasPhysics::default());
        g_planner.mpc_cfg.allow_gauss = false;
        g_planner.mpc_cfg.allow_operator = false;
        let p_g = g_planner.plan_step(&st, [30.0, 0.0, 0.0], &world, None, &[]);
        assert!(!matches!(p_g.action, TasAction::AbilityCast(1)));

        // 3. Titania disabled on TitaniaFlight -> never emits AbilityCast(4) from ground.
        let mut t_planner = TasPlanner::new(MovementProfile::TitaniaFlight, TasPhysics::default());
        t_planner.mpc_cfg.allow_titania = false;
        let p_t = t_planner.plan_step(&st, [30.0, 0.0, 0.0], &world, None, &[]);
        assert!(!matches!(p_t.action, TasAction::AbilityCast(4)));
    }

    #[test]
    fn commitment_holds_action_across_20hz_ticks_and_interrupts_on_medium_change() {
        let world = TasWorldRef { geom: None, clearance: None, nav: None, dynamics: &[], pits: &[] };
        let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let goal = [40.0, 0.0, 0.0];

        // Tick 1: fresh MPC plan establishes commitment (> 0.05 s).
        let p1 = planner.plan_step_dt(&st, goal, 0.05, &world, None, &[]);
        assert!(p1.eval_branches > 0);
        assert!(planner.commitment_remaining_s() > 0.05);

        // Tick 2 (same Ground medium, +50 ms): must hold committed maneuver without re-running MPC.
        st.pos[0] = 2.0;
        let p2 = planner.plan_step_dt(&st, goal, 0.05, &world, None, &[]);
        assert_eq!(p2.eval_branches, 0, "committed tick must skip MPC re-solve");
        assert_eq!(p2.action.kind_id(), p1.action.kind_id());
        assert_eq!(p2.candidates.first().map(|c| c.reject_reason.as_str()), Some("committed"));

        // Tick 3 (Locomotion Medium changes Ground -> Air): must interrupt immediately!
        st.grounded = false;
        st.mode = MoveMode::ParkourAir;
        st.vel = [14.0, 4.0, 0.0];
        let p3 = planner.plan_step_dt(&st, goal, 0.05, &world, None, &[]);
        assert!(p3.eval_branches > 0, "medium transition Ground -> Air must interrupt commitment immediately");
    }

    #[test]
    fn water_medium_dispatches_to_6dof_flight_thrust() {
        let world = TasWorldRef { geom: None, clearance: None, nav: None, dynamics: &[], pits: &[] };
        let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        st.in_water = true;
        st.grounded = false;
        assert_eq!(detect_medium(&st, planner.profile), LocomotionMedium::Water);
        let plan = planner.plan_step_dt(&st, [25.0, 8.0, 0.0], 0.05, &world, None, &[]);
        assert!(
            matches!(plan.action, TasAction::FlightThrust3D { .. }),
            "Water medium must dispatch to 6-DOF FlightThrust3D, got {:?}",
            plan.action
        );
    }

    #[test]
    fn distant_moving_target_does_not_thrash_air_field_or_commitment() {
        let world = TasWorldRef { geom: None, clearance: None, nav: None, dynamics: &[], pits: &[] };
        let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let p1 = planner.plan_step_dt(&st, [80.0, 0.0, 0.0], 0.05, &world, None, &[]);
        let g1 = planner.air_field_gen();
        assert!(p1.eval_branches > 0);
        // CaptureTarget runs 5 m further away at 85 m distance: must NOT rebuild AirField or drop commitment.
        let p2 = planner.plan_step_dt(&st, [85.0, 0.0, 0.0], 0.05, &world, None, &[]);
        assert_eq!(planner.air_field_gen(), g1, "distant moving goal must not trigger AirField rebuild storm");
        assert_eq!(p2.eval_branches, 0, "distant moving goal must not break active Maneuver Commitment");
    }

    #[test]
    fn vertical_in_place_jump_does_not_reset_stuck_timer() {
        let world = TasWorldRef { geom: None, clearance: None, nav: None, dynamics: &[], pits: &[] };
        let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let goal = [30.0, 0.0, 0.0];
        for _ in 0..10 {
            let _ = planner.plan_step_dt(&st, goal, 0.05, &world, None, &[]);
        }
        assert!(planner.stuck_s >= 0.40);
        // Jump straight up +4.5 m in place (same x, z, airborne): must NOT reset stuck_s!
        st.pos[1] = 4.5;
        st.grounded = false;
        st.mode = MoveMode::ParkourAir;
        let _ = planner.plan_step_dt(&st, goal, 0.05, &world, None, &[]);
        assert!(
            planner.stuck_s >= 0.45,
            "airborne vertical jump in place must not reset stuck_s (got {})",
            planner.stuck_s
        );
        // Landing on a genuinely higher floor (+3.0 m, grounded) DOES reset stuck_s.
        st.pos[1] = 3.0;
        st.grounded = true;
        st.mode = MoveMode::ParkourGround;
        let _ = planner.plan_step_dt(&st, goal, 0.05, &world, None, &[]);
        assert!(planner.stuck_s < 0.01, "landing on a higher floor must reset stuck_s");
    }

    #[test]
    fn heavy_landing_staggers_sprint_but_landing_cancel_preserves_momentum() {
        let geom = Geometry::from_tris(vec![
            [[-20.0, 0.0, -20.0], [20.0, 0.0, 20.0], [20.0, 0.0, -20.0]],
            [[-20.0, 0.0, -20.0], [-20.0, 0.0, 20.0], [20.0, 0.0, 20.0]],
        ]);
        let world = TasWorldRef { geom: Some(&geom), clearance: None, nav: None, dynamics: &[], pits: &[] };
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
}

// Isolated parallel workstream seams (#61, #62, #65, #66, #67):
pub mod arbiter_scurve;
pub mod capabilities;
pub mod director;
pub mod escape;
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

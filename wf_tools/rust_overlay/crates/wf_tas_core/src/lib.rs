//! `wf_tas_core`: Clean-sheet 3D TAS movement core.
//!
//! - Layer 1 (`air_field`): Macro `HpaGraph` portal selection + local-tile 3D `AirField`
//!   verified by `WorldClearance` sphere-skip and exact `Geometry::capsule_sweep`.
//! - Layer 2 (`state`, `physics`, `mpc`): Unified multi-mode `AgentState`, `TasPhysics`
//!   wrapping `wf_nav::physics::PhysicsModel`, bounded EMA `SpeedCalibrator`, and
//!   receding-horizon Beam Search Kinodynamic MPC with Tube-MPC lag margin.

pub mod abilities;
pub mod air_field;
pub mod mpc;
pub mod physics;
pub mod shortcut_cache;
pub mod state;
pub mod tas_arbiter;
pub mod tas_combat;

pub use air_field::{select_macro_target, AirField, MacroTarget, RespawnPit};
pub use mpc::{plan_mpc, TasMpcConfig, TasMpcPlan};
pub use physics::{StepResult, TasPhysics, TasWorldRef};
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

use wf_nav::d3;
use wf_nav::hpa::HpaGraph;
use wf_nav::navmesh::Nav;
use wf_nav::physx::{DynamicObstacle, Geometry, WorldClearance};
use wf_nav::TilePlacement;

/// High-level facade owning cached `AirField`, `TasPhysics`, `SpeedCalibrator`, and MPC hysteresis.
pub struct TasPlanner {
    pub profile: MovementProfile,
    pub physics: TasPhysics,
    pub calibrator: SpeedCalibrator,
    pub mpc_cfg: TasMpcConfig,
    pub active_shortcuts: Vec<shortcut_cache::WorldShortcut>,
    air_field: Option<AirField>,
    air_field_gen: u64,
    last_build_pos: [f32; 3],
    last_goal: [f32; 3],
    last_action: Option<TasAction>,
}

impl TasPlanner {
    pub fn new(profile: MovementProfile, physics: TasPhysics) -> Self {
        Self {
            profile,
            physics,
            calibrator: SpeedCalibrator::default(),
            mpc_cfg: TasMpcConfig::default(),
            active_shortcuts: Vec::new(),
            air_field: None,
            air_field_gen: 0,
            last_build_pos: [f32::NAN; 3],
            last_goal: [f32::NAN; 3],
            last_action: None,
        }
    }

    /// Rebuilds the local `AirField` when the agent moves `> 10 m` from its build center,
    /// nears the active `local_goal`, or when the mission goal shifts `> 3 m`.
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
        let need_rebuild = match &self.air_field {
            None => true,
            Some(af) => {
                d3(pos, self.last_build_pos) > 10.0
                    || d3(goal, self.last_goal) > 3.0
                    || (d3(pos, af.local_goal()) < 4.5 && d3(af.local_goal(), goal) > 4.5)
            }
        };
        if need_rebuild {
            let mut af = AirField::build(pos, goal, self.profile, geom, clearance, nav, hpa, tiles, dynamics, pits);
            if !self.active_shortcuts.is_empty() {
                let cap = self.profile.capsule_for(false, MoveMode::ParkourAir, self.physics.abilities.titania_capsule_radius);
                let _ = af.inject_shortcuts(&self.active_shortcuts, dynamics, cap, geom);
            }
            self.air_field = Some(af);
            self.air_field_gen += 1;
            self.last_build_pos = pos;
            self.last_goal = goal;
        }
        self.air_field.as_ref().unwrap()
    }

    /// Runs one full Layer 1 + Layer 2 planning step and returns the winning `TasMpcPlan`.
    #[allow(clippy::too_many_arguments)]
    pub fn plan_step(
        &mut self,
        state: &AgentState,
        goal: [f32; 3],
        world: &TasWorldRef<'_>,
        hpa: Option<&HpaGraph>,
        tiles: &[TilePlacement],
    ) -> TasMpcPlan {
        self.physics.speed_scale = self.calibrator.speed_scale;
        let _ = self.ensure_air_field(
            state.pos,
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
        let plan = plan_mpc(state, self.profile, &self.physics, af, world, self.last_action, &self.mpc_cfg);
        self.last_action = Some(plan.action);
        plan
    }

    pub fn air_field(&self) -> Option<&AirField> {
        self.air_field.as_ref()
    }

    pub fn air_field_gen(&self) -> u64 {
        self.air_field_gen
    }
}

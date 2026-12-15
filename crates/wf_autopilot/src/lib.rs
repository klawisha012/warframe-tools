//! `wf_autopilot`: Clean-slate 4-layer Warframe TAS navigation & mission runtime (ADR-0028).
//!
//! - Layer 1 (`session_hazards`, `wf_spatial::navmesh`): Full-mission `Indoor NavMesh` with
//!   `Parkour Off-Mesh Links` + in-session `HazardDetector` (`UpdraftCylinder`, `RespawnPit`,
//!   `LockedDoor`).
//! - Layer 2 (`goal_router`, `nav_v2::adapters`): Direct full-mission `GoalRouter` (with
//!   optional `HUD Waypoint` branch tie-breaker and strict 3-event invalidation),
//!   `TelemetrySanitizer`, and open-world `LandscapeTopologyBridge`.
//! - Layer 3 (`nav_v2::{ahead, executor, vertical_recovery, arrival, adapters, pipeline}`,
//!   `physics`, `state`, `abilities`): `AheadWindow`, `TacticalSkillExecutor`,
//!   `VerticalAndRecoveryController`, `PrecisionArrivalController`, and `PolicyAdapter`.
//! - Layer 4 (`nav_v2::arbiter`, `arbiter_scurve`, `tas_arbiter`, `tas_combat`):
//!   `PredictiveInputArbiter` with `FlatInputOwner` (`UiModal > Minigame > Interact > CombatAim > Locomotion`),
//!   `SCurveCameraArbiter`, `KeySequencer`, `PxPerRadCalibrator`, and `TasCombat`.
//! - Mission & Safety (`director`, `guards`, `minigames`): 8-atom `MissionDirector`,
//!   `GuardOrchestrator`, and console hack minigame solvers.

pub mod abilities;
pub mod ability_controller;
pub mod aim_human;
pub mod arbiter_scurve;
pub mod director;
pub mod goal_router;
pub mod guards;
pub mod minigames;
pub mod nav_v2;
pub mod physics;
pub mod portau;
pub mod session_hazards;
pub mod state;
pub mod tas_arbiter;
pub mod tas_combat;

pub use aim_human::{AimHumanConfig, AimHumanParams, AimVal, HumanAimState};
pub use physics::{seg_aabb_hit, RespawnPit, StepResult, TasPhysics, TasWorldRef};
pub use state::{AgentState, MoveMode, MovementProfile, SpeedCalibrator, TasAction};
pub use tas_arbiter::{
    compute_ground_wasd, matrix_from_yaw_pitch, ArbiterTelemetry, CameraBasis, CameraOwner,
    FlickState, InteractGate, KeySequencer, PxPerRadCalibrator, TasInputFrame,
};
pub use tas_combat::{
    CombatAction, CombatCandidate, CombatDirective, CombatEvalInput, FireMode, LoadoutPolicy,
    TargetKind, TasCombat, WeaponSlot, WeaponSpec, WeaponState,
};

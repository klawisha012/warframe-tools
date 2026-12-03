//! Isolated Group A Locomotion Workers & `LocomotionCoordinator` (ADR-0022, Spec #114).
//!
//! Pure deterministic domain workers (0 OS threads):
//! - 7 standalone form workers: `Parkour`, `Operator`, `Archwing`, `Sharkwing`, `KDrive`, `Titania`, `Wukong`
//! - 4 parkour modifier workers: `Volt`, `Gauss` (held `[1]`), `Nova`, `Zephyr` (TailWind dash)
//! - Unified `NavDirectionSource` so `Indoor` and `Landscape` run through the exact same pipeline.

pub mod coordinator;
pub mod flight_6dof;
pub mod gauss;
pub mod nova;
pub mod operator;
pub mod parkour;
pub mod surface_vehicle;
pub mod titania;
pub mod volt;
pub mod wukong;
pub mod zephyr;

pub use coordinator::{CoordinatorTickOutput, LocomotionCoordinator};
pub use flight_6dof::{ArchwingWorker, SharkwingWorker};
pub use gauss::GaussWorker;
pub use nova::NovaWorker;
pub use operator::OperatorWorker;
pub use parkour::ParkourWorker;
pub use surface_vehicle::KDriveWorker;
pub use titania::TitaniaWorker;
pub use volt::VoltWorker;
pub use wukong::WukongWorker;
pub use zephyr::{step_tailwind_dash, ZephyrWorker};

use serde::{Deserialize, Serialize};
use wf_proto::{CapabilitySnapshot, FastPose, FrameKind, LocomotionPolicy, WorldTopology};

use crate::abilities::AbilityBuildParams;
use crate::physics::{norm2, norm3, TasWorldRef};
use crate::state::{AgentState, TasAction};
use crate::tas_arbiter::{SCAN_1, SCAN_2, SCAN_3, SCAN_4, SCAN_5, SCAN_E};

// Integration Wiring: replace with wf_proto::workers::*
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkerId {
    Parkour,
    Operator,
    Titania,
    Wukong,
    Archwing,
    KDrive,
    Sharkwing,
    Volt,
    Gauss,
    Nova,
    Zephyr,
    ConsoleCipher,
    ConsoleGrineer,
    ConsoleCorpus,
    ConsoleNarmer,
    ModalStarChart,
    ModalVariantPicker,
    ModalEndlessVote,
    ModalHubBounty,
    ModalCinematicSkip,
    ModalRevive,
    WorldBarrier,
}

// Integration Wiring: replace with wf_proto::workers::*
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TransitionPhase {
    #[default]
    Idle,
    Requested,
    WaitingConfirm,
    Confirmed,
    Backoff,
}

/// Logical hotkey used to trigger a standalone locomotion form transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AbilityHotkey {
    AbilitySlot(u8),
    Transference,
    ArchwingLauncher,
    KDriveLauncher,
    MeleeDismount,
}

impl AbilityHotkey {
    /// Default AT Set 1 hardware scan code for this transition hotkey.
    #[inline]
    pub const fn scan_code(self) -> u16 {
        match self {
            Self::AbilitySlot(1) => SCAN_1,
            Self::AbilitySlot(2) => SCAN_2,
            Self::AbilitySlot(3) => SCAN_3,
            Self::AbilitySlot(_) => SCAN_4,
            Self::Transference => SCAN_5,
            Self::ArchwingLauncher => 0x43, // F9 AT Set 1
            Self::KDriveLauncher => 0x44,   // F10 AT Set 1
            Self::MeleeDismount => SCAN_E,
        }
    }
}

/// Unified navigation direction source for both `Indoor` (`NavigationCorridor` / `AirField`)
/// and `Landscape` (`TerrainSkyRouter` / `SkyRayField`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum NavDirectionSource {
    IndoorCorridor {
        dir: [f32; 3],
        local_goal: [f32; 3],
        corridor_straight_m: f32,
        ceiling_clearance_m: f32,
    },
    LandscapeSky {
        dir: [f32; 3],
        local_goal: [f32; 3],
        sky_clear_m: f32,
        ceiling_clearance_m: f32,
    },
}

impl Default for NavDirectionSource {
    fn default() -> Self {
        Self::IndoorCorridor {
            dir: [0.0, 0.0, 1.0],
            local_goal: [0.0, 0.0, 40.0],
            corridor_straight_m: 40.0,
            ceiling_clearance_m: 8.0,
        }
    }
}

impl NavDirectionSource {
    #[inline]
    pub const fn topology(self) -> WorldTopology {
        match self {
            Self::IndoorCorridor { .. } => WorldTopology::Indoor,
            Self::LandscapeSky { .. } => WorldTopology::Landscape,
        }
    }

    #[inline]
    pub fn wish_dir(self) -> [f32; 3] {
        let raw = match self {
            Self::IndoorCorridor { dir, .. } | Self::LandscapeSky { dir, .. } => dir,
        };
        norm3(raw)
    }

    #[inline]
    pub fn wish_dir_xz(self) -> [f32; 2] {
        let d = self.wish_dir();
        norm2([d[0], d[2]])
    }

    #[inline]
    pub const fn local_goal(self) -> [f32; 3] {
        match self {
            Self::IndoorCorridor { local_goal, .. } | Self::LandscapeSky { local_goal, .. } => {
                local_goal
            }
        }
    }

    #[inline]
    pub const fn straight_clearance_m(self) -> f32 {
        match self {
            Self::IndoorCorridor { corridor_straight_m, .. } => corridor_straight_m,
            Self::LandscapeSky { sky_clear_m, .. } => sky_clear_m,
        }
    }

    #[inline]
    pub const fn ceiling_clearance_m(self) -> f32 {
        match self {
            Self::IndoorCorridor { ceiling_clearance_m, .. }
            | Self::LandscapeSky { ceiling_clearance_m, .. } => ceiling_clearance_m,
        }
    }
}

/// Candidate or selected locomotion action emitted by a worker.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkerAction {
    pub worker: WorkerId,
    pub tas_action: TasAction,
    pub priority: i32,
    pub hold_scan_code: Option<u16>,
    pub bypass_laser_barriers: bool,
    pub pre_turn_cancelled: bool,
    pub block_interact_until_grounded: bool,
    pub archwing_blink: bool,
    pub kdrive_jump: bool,
    pub tailwind_dash: bool,
    pub speed_multiplier: f32,
}

impl WorkerAction {
    pub const fn new(worker: WorkerId, tas_action: TasAction, priority: i32) -> Self {
        Self {
            worker,
            tas_action,
            priority,
            hold_scan_code: None,
            bypass_laser_barriers: false,
            pre_turn_cancelled: false,
            block_interact_until_grounded: false,
            archwing_blink: false,
            kdrive_jump: false,
            tailwind_dash: false,
            speed_multiplier: 1.0,
        }
    }
}

/// Per-tick deterministic context passed to `LocomotionCoordinator` and all Group A workers.
#[derive(Clone, Debug)]
pub struct LocomotionCtx {
    pub state: AgentState,
    pub pose: FastPose,
    pub snapshot: CapabilitySnapshot,
    pub policy: LocomotionPolicy,
    pub nav: NavDirectionSource,
    pub params: AbilityBuildParams,
    pub dist_to_goal_m: f32,
    pub upcoming_turn_deg: f32,
    pub los_clear_m: f32,
    pub valid_landing_floor: bool,
    pub approaching_cave_or_interact: bool,
    pub cave_or_interact_dist_m: Option<f32>,
    pub small_obstacle_ahead: bool,
    pub now_ms: u64,
    pub dt_s: f32,
}

impl Default for LocomotionCtx {
    fn default() -> Self {
        Self {
            state: AgentState::default(),
            pose: FastPose::default(),
            snapshot: CapabilitySnapshot::default(),
            policy: LocomotionPolicy::default(),
            nav: NavDirectionSource::default(),
            params: AbilityBuildParams::default(),
            dist_to_goal_m: 40.0,
            upcoming_turn_deg: 0.0,
            los_clear_m: 40.0,
            valid_landing_floor: true,
            approaching_cave_or_interact: false,
            cave_or_interact_dist_m: None,
            small_obstacle_ahead: false,
            now_ms: 0,
            dt_s: 0.05,
        }
    }
}

impl LocomotionCtx {
    #[inline]
    pub const fn effective_frame(&self) -> FrameKind {
        self.policy.effective_frame(self.snapshot.frame)
    }

    #[inline]
    pub const fn frame_ability_ok(&self, frame: FrameKind) -> bool {
        !self.snapshot.nullified
            && self.effective_frame() as u8 == frame as u8
            && self.policy.frame_ability_enabled(frame)
    }

    #[inline]
    pub fn in_vehicle_dismount_zone(&self) -> bool {
        let dist_close = match self.cave_or_interact_dist_m {
            Some(d) => d <= self.params.vehicle_dismount_dist_m,
            None => self.approaching_cave_or_interact,
        };
        dist_close || self.nav.topology() == WorldTopology::Indoor || self.snapshot.carrying_item
    }

    #[inline]
    pub fn yaw(&self) -> f32 {
        let xz = self.nav.wish_dir_xz();
        xz[0].atan2(xz[1])
    }

    #[inline]
    pub fn pitch(&self) -> f32 {
        self.nav.wish_dir()[1].clamp(-0.999, 0.999).asin()
    }
}

/// Standalone locomotion form worker contract (Spec #114).
pub trait LocomotionWorker: Send + Sync {
    fn id(&self) -> WorkerId;
    fn can_enter(&self, ctx: &LocomotionCtx) -> bool;
    fn should_exit(&self, ctx: &LocomotionCtx) -> bool;
    fn generate_candidates(&self, ctx: &LocomotionCtx, out: &mut Vec<WorkerAction>);
    fn step_physics(
        &self,
        state: &AgentState,
        action: &WorkerAction,
        dt: f32,
        world: &TasWorldRef,
    ) -> AgentState;
    fn transition_hotkey(&self) -> Option<AbilityHotkey>;
}

/// Parkour modifier worker contract layered over `ParkourWorker` (Spec #114).
pub trait ParkourModifierWorker: Send + Sync {
    fn id(&self) -> WorkerId;
    fn augment_candidates(&self, ctx: &LocomotionCtx, out: &mut Vec<WorkerAction>);
    fn hold_key(&self, state: &AgentState, active: &WorkerAction) -> Option<u16>;
}

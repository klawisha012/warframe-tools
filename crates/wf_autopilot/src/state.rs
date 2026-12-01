//! Unified movement state, profiles, atomic actions, and bounded EMA speed calibrator.

use serde::{Deserialize, Serialize};
use wf_spatial::physx::Capsule;

/// Active locomotion mode of the agent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MoveMode {
    #[default]
    ParkourGround,
    ParkourAir,
    WallLatch,
    OperatorSling,
    Flight3D,
    SpeedSprint,
}

/// Movement profile selecting available primitives and 3D cost-to-go speeds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MovementProfile {
    #[default]
    UniversalParkour,
    OperatorParkour,
    Flight3D,
    // Milestone 2 frame-specific ability wrappers:
    TitaniaFlight,
    WukongCloud,
    VoltSpeed,
    GaussRush,
    NovaPortal,
}

impl MovementProfile {
    /// Nominal 3D air traversal speed (m/s) used by `AirField` edge weighting.
    pub fn air_speed_m_s(self) -> f32 {
        match self {
            Self::UniversalParkour => 18.0,
            Self::OperatorParkour => 28.0,
            Self::Flight3D | Self::TitaniaFlight | Self::WukongCloud => 34.0,
            Self::VoltSpeed | Self::GaussRush => 24.0,
            Self::NovaPortal => 22.0,
        }
    }

    /// True when the profile can ascend steeply in open air without wall hops.
    pub fn can_climb_free(self) -> bool {
        matches!(
            self,
            Self::OperatorParkour
                | Self::Flight3D
                | Self::TitaniaFlight
                | Self::WukongCloud
                | Self::NovaPortal
        )
    }

    /// Collision capsule for the profile and stance.
    pub fn capsule(self, grounded: bool) -> Capsule {
        match self {
            Self::TitaniaFlight => Capsule { radius: 0.26, height: 0.65 },
            _ if grounded => Capsule::STANDING,
            _ => Capsule::AIRBORNE,
        }
    }

    /// Collision capsule accounting for active `MoveMode` and custom Titania Razorwing radius.
    pub fn capsule_for(self, grounded: bool, mode: MoveMode, titania_radius: f32) -> Capsule {
        if self == Self::TitaniaFlight && mode == MoveMode::Flight3D {
            Capsule { radius: titania_radius.clamp(0.18, 0.40), height: 0.65 }
        } else if grounded {
            Capsule::STANDING
        } else {
            Capsule::AIRBORNE
        }
    }
}

/// Complete kinodynamic state propagated by `TasPhysics` and `TasMpc`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentState {
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub mode: MoveMode,
    pub grounded: bool,
    /// Double-jump charge (`1` available; resets on ground or `WallHop`).
    pub air_jumps: u8,
    /// Air roll / glide roll charge (`true` available; resets on ground or `WallHop`).
    pub air_roll_ok: bool,
    pub wall_hop_cd_s: f32,
    /// Operator Void Sling energy pool (`0.0..=100.0`).
    pub sling_energy: f32,
    /// Warframe energy pool (synced from `LIVE_VITALS.energy` in live mode).
    pub frame_energy: f32,
    pub buff_remaining_s: f32,
    pub transference_cd_s: f32,
    pub action_lock_s: f32,
    /// True when submerged in Sharkwing / Archwing water volume (ADR-0016).
    #[serde(default)]
    pub in_water: bool,
    /// Consecutive grounded ticks (used by `GroundPlanner` 2-tick BulletJump stability gate).
    #[serde(default)]
    pub grounded_ticks: u32,
}

impl Default for AgentState {
    fn default() -> Self {
        Self {
            pos: [0.0; 3],
            vel: [0.0; 3],
            mode: MoveMode::ParkourGround,
            grounded: true,
            air_jumps: 1,
            air_roll_ok: true,
            wall_hop_cd_s: 0.0,
            sling_energy: 100.0,
            frame_energy: 150.0,
            buff_remaining_s: 0.0,
            transference_cd_s: 0.0,
            action_lock_s: 0.0,
            in_water: false,
            grounded_ticks: 2,
        }
    }
}

impl AgentState {
    pub fn new_grounded(pos: [f32; 3]) -> Self {
        Self { pos, ..Self::default() }
    }

    pub fn speed_3d(&self) -> f32 {
        (self.vel[0] * self.vel[0] + self.vel[1] * self.vel[1] + self.vel[2] * self.vel[2]).sqrt()
    }

    pub fn speed_xz(&self) -> f32 {
        self.vel[0].hypot(self.vel[2])
    }
}

/// Atomic kinodynamic motion primitives evaluated by `TasPhysics` and `TasMpc`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum TasAction {
    Sprint { dir: [f32; 2] },
    Slide { dir: [f32; 2] },
    LandingCancel { dir: [f32; 2] },
    GroundRoll { dir: [f32; 2] },
    BulletJump { yaw: f32, pitch: f32 },
    GlideRoll { yaw: f32 },
    AirRoll { yaw: f32 },
    DoubleJump { dir: [f32; 2] },
    BrakeDoubleJump,
    AimGlide { dir: [f32; 2] },
    WallHop { normal: [f32; 3], exit_yaw: f32 },
    MeleeSlam { dir: [f32; 2] },
    TransferenceToggle,
    VoidSling { yaw: f32, pitch: f32, charge_s: f32 },
    FlightThrust3D { dir: [f32; 3], boost: bool },
    AbilityCast(u8),
    WormholeCast { target: [f32; 3] },
}

impl TasAction {
    /// Coarse action family ID for first-step hysteresis and mode-switch scoring.
    pub fn kind_id(self) -> u8 {
        match self {
            Self::Sprint { .. } => 0,
            Self::Slide { .. } => 1,
            Self::LandingCancel { .. } => 2,
            Self::GroundRoll { .. } => 3,
            Self::BulletJump { .. } => 4,
            Self::GlideRoll { .. } => 5,
            Self::AirRoll { .. } => 6,
            Self::DoubleJump { .. } => 7,
            Self::BrakeDoubleJump => 8,
            Self::AimGlide { .. } => 9,
            Self::WallHop { .. } => 10,
            Self::MeleeSlam { .. } => 11,
            Self::TransferenceToggle => 12,
            Self::VoidSling { .. } => 13,
            Self::FlightThrust3D { .. } => 14,
            Self::AbilityCast(_) => 15,
            Self::WormholeCast { .. } => 16,
        }
    }

    /// True if this action requires Movement to own the camera during its launch window.
    pub fn needs_camera_impulse(self) -> bool {
        matches!(
            self,
            Self::BulletJump { .. }
                | Self::WallHop { .. }
                | Self::MeleeSlam { .. }
                | Self::VoidSling { .. }
                | Self::WormholeCast { .. }
        )
    }

    pub fn short_name(self) -> &'static str {
        match self {
            Self::Sprint { .. } => "Sprint",
            Self::Slide { .. } => "Slide",
            Self::LandingCancel { .. } => "LandingCancel",
            Self::GroundRoll { .. } => "GroundRoll",
            Self::BulletJump { .. } => "BulletJump",
            Self::GlideRoll { .. } => "GlideRoll",
            Self::AirRoll { .. } => "AirRoll",
            Self::DoubleJump { .. } => "DoubleJump",
            Self::BrakeDoubleJump => "BrakeDJ",
            Self::AimGlide { .. } => "AimGlide",
            Self::WallHop { .. } => "WallHop",
            Self::MeleeSlam { .. } => "MeleeSlam",
            Self::TransferenceToggle => "Transference",
            Self::VoidSling { .. } => "VoidSling",
            Self::FlightThrust3D { boost: true, .. } => "FlightBoost",
            Self::FlightThrust3D { boost: false, .. } => "Flight3D",
            Self::AbilityCast(_) => "AbilityCast",
            Self::WormholeCast { .. } => "WormholeCast",
        }
    }
}

/// Bounded exponential moving average calibrator for `speed_scale ∈ [0.7, 2.5]`.
///
/// Updates ONLY during confirmed collision-free motion (`clearance > 1.2 m`,
/// `> 200 ms` since impulse, no wall contact) so wall hits never bias speed estimates.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeedCalibrator {
    pub speed_scale: f32,
    pub alpha: f32,
    pub samples: u32,
}

impl Default for SpeedCalibrator {
    fn default() -> Self {
        Self { speed_scale: 1.0, alpha: 0.08, samples: 0 }
    }
}

impl SpeedCalibrator {
    pub const MIN_SCALE: f32 = 0.7;
    pub const MAX_SCALE: f32 = 2.5;
    pub const MIN_CLEARANCE_M: f32 = 1.2;
    pub const MIN_SINCE_IMPULSE_MS: u32 = 200;

    /// Incorporates one speed observation if all cleanliness gates pass.
    pub fn update(
        &mut self,
        measured_speed: f32,
        expected_speed: f32,
        clearance_m: f32,
        since_impulse_ms: u32,
        wall_contact: bool,
    ) -> bool {
        if wall_contact
            || clearance_m <= Self::MIN_CLEARANCE_M
            || since_impulse_ms <= Self::MIN_SINCE_IMPULSE_MS
            || !measured_speed.is_finite()
            || !expected_speed.is_finite()
            || expected_speed < 2.0
            || measured_speed < 1.0
        {
            return false;
        }
        let ratio = (measured_speed / expected_speed).clamp(Self::MIN_SCALE, Self::MAX_SCALE);
        self.speed_scale =
            (self.speed_scale * (1.0 - self.alpha) + ratio * self.alpha).clamp(Self::MIN_SCALE, Self::MAX_SCALE);
        self.samples = self.samples.saturating_add(1);
        true
    }
}

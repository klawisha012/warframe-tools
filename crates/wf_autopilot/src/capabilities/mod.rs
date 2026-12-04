//! `CapabilityModel`: auto-adapted Warframe abilities & Open-World vehicle locomotion seam (Ticket #65).
//!
//! Dynamically selects locomotion families and synthesizes execution directives from live
//! [`CapabilitySnapshot`], [`WorldTopology`], corridor/sky geometry, and [`KeybindsConfig`]
//! without manual profile switching, degrading instantaneously to universal Warframe parkour
//! (`BulletJump -> DoubleJump -> Roll -> Slide`) whenever energy, geometry, carried items, or
//! Nullifier bubbles forbid a specialized mode.

use serde::{Deserialize, Serialize};
use wf_proto::{
    CapabilitySnapshot, FrameKind, KeybindsConfig, LocomotionPolicy, VehicleKind, WorldTopology,
};
use wf_spatial::d3;

use crate::abilities::{clear_los_range_m, should_cancel_gauss_rush, AbilityBuildParams};
use crate::air_field::AirField;
use crate::mpc::TasMpcConfig;
use crate::physics::{norm2, norm3, TasWorldRef};
use crate::state::{AgentState, MovementProfile, TasAction};

/// Locomotion mode family selected by [`CapabilityModel`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LocomotionFamily {
    #[default]
    UniversalParkour,
    TitaniaRazorwing,
    WukongCloudWalker,
    VoltSpeed,
    GaussMachRush,
    NovaWormhole,
    ZephyrTailWind,
    SarynMolt,
    OperatorVoidSling,
    Archwing,
    KDrive,
}

/// Open-World gear-wheel summon or melee dismount command.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum VehicleCommand {
    #[default]
    None,
    SummonArchwing { hotkey: String },
    SummonKDrive { hotkey: String },
    Dismount { hotkey: String },
}

/// Phase in the universal Warframe parkour chain (`BulletJump -> DoubleJump -> Roll -> Slide`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ParkourStep {
    #[default]
    BulletJump,
    DoubleJump,
    Roll,
    Slide,
}

impl ParkourStep {
    #[inline]
    pub const fn next(self) -> Self {
        match self {
            Self::BulletJump => Self::DoubleJump,
            Self::DoubleJump => Self::Roll,
            Self::Roll => Self::Slide,
            Self::Slide => Self::BulletJump,
        }
    }
}

/// Per-tick environmental & capability input to [`CapabilityModel`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CapabilityQuery {
    pub snapshot: CapabilitySnapshot,
    pub topology: WorldTopology,
    pub dist_to_goal_m: f32,
    pub corridor_straight_m: f32,
    pub ceiling_clearance_m: f32,
    pub approaching_cave_or_interact: bool,
    pub cave_or_interact_dist_m: Option<f32>,
    pub upcoming_turn_deg: f32,
    pub current_speed_m_s: f32,
    pub los_clear_m: Option<f32>,
    pub valid_landing_floor: bool,
    pub small_obstacle_ahead: bool,
    pub origin_pos: [f32; 3],
    pub move_dir: [f32; 3],
}

impl CapabilityQuery {
    pub const fn new(
        snapshot: CapabilitySnapshot,
        topology: WorldTopology,
        dist_to_goal_m: f32,
        corridor_straight_m: f32,
        ceiling_clearance_m: f32,
        approaching_cave_or_interact: bool,
    ) -> Self {
        Self {
            snapshot,
            topology,
            dist_to_goal_m,
            corridor_straight_m,
            ceiling_clearance_m,
            approaching_cave_or_interact,
            cave_or_interact_dist_m: None,
            upcoming_turn_deg: 0.0,
            current_speed_m_s: 0.0,
            los_clear_m: None,
            valid_landing_floor: true,
            small_obstacle_ahead: false,
            origin_pos: [0.0; 3],
            move_dir: [0.0, 0.0, 1.0],
        }
    }

    pub const fn with_turn_deg(mut self, deg: f32) -> Self {
        self.upcoming_turn_deg = deg;
        self
    }

    pub const fn with_speed(mut self, speed_m_s: f32) -> Self {
        self.current_speed_m_s = speed_m_s;
        self
    }

    pub const fn with_los(mut self, los_m: f32, valid_landing_floor: bool) -> Self {
        self.los_clear_m = Some(los_m);
        self.valid_landing_floor = valid_landing_floor;
        self
    }

    pub const fn with_cave_dist(mut self, dist_m: f32) -> Self {
        self.cave_or_interact_dist_m = Some(dist_m);
        self
    }

    pub const fn with_small_obstacle(mut self, obstacle: bool) -> Self {
        self.small_obstacle_ahead = obstacle;
        self
    }

    pub const fn with_move_dir(mut self, dir: [f32; 3]) -> Self {
        self.move_dir = dir;
        self
    }

    #[inline]
    pub fn effective_los_m(&self) -> f32 {
        self.los_clear_m.unwrap_or(self.corridor_straight_m)
    }

    /// Probes 3D `Geometry` and `AirField` directly to construct a `CapabilityQuery` with exact
    /// straight-corridor distance, upcoming corner bend angle, ceiling clearance, and 3D LOS.
    pub fn from_world(
        snapshot: CapabilitySnapshot,
        topology: WorldTopology,
        state: &AgentState,
        goal: [f32; 3],
        air_field: &AirField,
        world: &TasWorldRef<'_>,
        approaching_cave_or_interact: bool,
    ) -> Self {
        let pos = state.pos;
        let dist_to_goal_m = d3(pos, goal);
        let desc = air_field.descent_dir(pos);
        let spd_xz = state.speed_xz();
        let fwd_xz = if spd_xz > 3.0 {
            norm2([state.vel[0], state.vel[2]])
        } else {
            norm2([desc[0], desc[2]])
        };

        let chest = [pos[0], pos[1] + 1.15, pos[2]];
        let max_corridor_probe = 80.0;
        let fwd_end = [
            chest[0] + fwd_xz[0] * max_corridor_probe,
            chest[1],
            chest[2] + fwd_xz[1] * max_corridor_probe,
        ];
        let corridor_straight_m = world
            .geom
            .and_then(|g| g.raycast_normal(chest, fwd_end).map(|(t, _)| t * max_corridor_probe))
            .unwrap_or(max_corridor_probe);

        let ceil_end = [pos[0], pos[1] + 80.0, pos[2]];
        let ceiling_clearance_m = world
            .geom
            .and_then(|g| g.raycast_normal(chest, ceil_end).map(|(t, _)| 1.15 + t * 78.85))
            .unwrap_or(80.0);

        let goal_xz = norm2([goal[0] - pos[0], goal[2] - pos[2]]);
        let desc_xz = norm2([desc[0], desc[2]]);
        let dot_goal = (fwd_xz[0] * goal_xz[0] + fwd_xz[1] * goal_xz[1]).clamp(-1.0, 1.0);
        let dot_desc = (fwd_xz[0] * desc_xz[0] + fwd_xz[1] * desc_xz[1]).clamp(-1.0, 1.0);
        let upcoming_turn_deg = dot_goal.min(dot_desc).acos().to_degrees();

        let goal_dir3 = norm3([goal[0] - pos[0], goal[1] - pos[1], goal[2] - pos[2]]);
        let los_m = clear_los_range_m(pos, goal_dir3, 120.0, 0.42, world);
        let portal_dist = los_m.clamp(25.0, 50.0).min(dist_to_goal_m);
        let portal_pt = [
            pos[0] + goal_dir3[0] * portal_dist,
            pos[1] + goal_dir3[1] * portal_dist,
            pos[2] + goal_dir3[2] * portal_dist,
        ];
        let valid_landing_floor = world.geom.map_or(true, |g| {
            g.raycast(
                [portal_pt[0], portal_pt[1] + 1.0, portal_pt[2]],
                [portal_pt[0], portal_pt[1] - 8.0, portal_pt[2]],
            )
            .is_some()
        }) && !world.pits.iter().any(|p| p.contains(portal_pt));

        let knee = [pos[0], pos[1] + 0.45, pos[2]];
        let small_obstacle_ahead = world.geom.is_some_and(|g| {
            let k_end = [knee[0] + fwd_xz[0] * 2.2, knee[1], knee[2] + fwd_xz[1] * 2.2];
            let c_end = [chest[0] + fwd_xz[0] * 2.5, chest[1], chest[2] + fwd_xz[1] * 2.5];
            g.raycast(knee, k_end).is_some() && g.raycast(chest, c_end).is_none()
        });

        Self {
            snapshot,
            topology,
            dist_to_goal_m,
            corridor_straight_m,
            ceiling_clearance_m,
            approaching_cave_or_interact,
            cave_or_interact_dist_m: None,
            upcoming_turn_deg,
            current_speed_m_s: spd_xz,
            los_clear_m: Some(los_m),
            valid_landing_floor,
            small_obstacle_ahead,
            origin_pos: pos,
            move_dir: desc,
        }
    }
}

/// Synthesized locomotion plan emitted by [`CapabilityModel`] for one tick.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LocomotionPlan {
    pub family: LocomotionFamily,
    pub profile: MovementProfile,
    pub action: TasAction,
    pub ability_cast: Option<u8>,
    pub non_blocking_cast: bool,
    pub hold_ability: bool,
    pub vehicle_cmd: VehicleCommand,
    pub hotkey: Option<String>,
    pub sprint_boost: bool,
    pub archwing_blink: bool,
    pub kdrive_jump: bool,
    pub bypass_laser_barriers: bool,
    pub pre_turn_cancelled: bool,
    pub block_interact_until_grounded: bool,
    pub speed_multiplier: f32,
    pub parkour_step: Option<ParkourStep>,
}

/// Auto-adapted Warframe ability & Open-World vehicle selector and command synthesizer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CapabilityModel {
    pub params: AbilityBuildParams,
    #[serde(default)]
    pub policy: LocomotionPolicy,
    razorwing_active: bool,
    cloud_remaining_s: f32,
    mach_rush_active: bool,
    archwing_blink_cd_s: f32,
    next_parkour_step: ParkourStep,
}

impl Default for CapabilityModel {
    fn default() -> Self {
        Self::new()
    }
}

impl CapabilityModel {
    pub const TITANIA_MIN_ENERGY: f32 = 25.0;
    pub const WUKONG_MIN_ENERGY: f32 = 25.0;
    pub const VOLT_MIN_ENERGY: f32 = 25.0;
    pub const VOLT_REFRESH_THRESHOLD_S: f32 = 0.4;
    pub const VOLT_SPEED_MULTIPLIER: f32 = 1.6;
    pub const SARYN_MIN_ENERGY: f32 = 50.0;
    pub const SARYN_REFRESH_THRESHOLD_S: f32 = 0.4;
    pub const SARYN_SPEED_MULTIPLIER: f32 = 1.5;
    pub const GAUSS_MIN_STRAIGHT_M: f32 = 16.0;
    pub const NOVA_MIN_PORTAL_M: f32 = 18.0;
    pub const NOVA_MAX_PORTAL_M: f32 = 50.0;
    pub const NOVA_MIN_ENERGY: f32 = 35.0;
    pub const OPERATOR_MIN_SPAN_M: f32 = 28.0;
    pub const OPERATOR_MIN_ENERGY: f32 = 35.0;
    pub const ARCHWING_SUMMON_MIN_DIST_M: f32 = 80.0;
    pub const KDRIVE_SUMMON_MIN_DIST_M: f32 = 80.0;

    pub const fn new() -> Self {
        Self {
            params: AbilityBuildParams::default_const(),
            policy: LocomotionPolicy::default_const(),
            razorwing_active: false,
            cloud_remaining_s: 0.0,
            mach_rush_active: false,
            archwing_blink_cd_s: 0.0,
            next_parkour_step: ParkourStep::BulletJump,
        }
    }

    pub const fn with_params(mut self, params: AbilityBuildParams) -> Self {
        self.params = params;
        self
    }

    pub const fn with_policy(mut self, policy: LocomotionPolicy) -> Self {
        self.policy = policy;
        self
    }

    pub fn set_policy(&mut self, policy: LocomotionPolicy) {
        self.policy = policy;
    }

    /// Convenience 7-argument selector matching the canonical `(CapabilitySnapshot, WorldTopology, ...)` contract.
    #[allow(clippy::too_many_arguments)]
    pub fn select(
        &mut self,
        snapshot: CapabilitySnapshot,
        topology: WorldTopology,
        dist_to_goal_m: f32,
        corridor_straight_m: f32,
        ceiling_clearance_m: f32,
        approaching_cave_or_interact: bool,
        keybinds: &KeybindsConfig,
    ) -> LocomotionPlan {
        let q = CapabilityQuery::new(
            snapshot,
            topology,
            dist_to_goal_m,
            corridor_straight_m,
            ceiling_clearance_m,
            approaching_cave_or_interact,
        );
        self.evaluate(&q, keybinds, 0.05)
    }

    /// Synchronizes `TasMpcConfig` vehicle/ability flags with the intersection of the live
    /// [`CapabilitySnapshot`] and [`LocomotionPolicy`].
    pub fn configure_mpc(&self, snapshot: &CapabilitySnapshot, mpc_cfg: &mut TasMpcConfig) {
        mpc_cfg.active_vehicle = snapshot.vehicle;
        mpc_cfg.archwing_blink_ready = snapshot.vehicle == VehicleKind::Archwing
            && self.policy.allow_archwing
            && self.archwing_blink_cd_s <= 0.0;
        mpc_cfg.allow_operator = !snapshot.nullified
            && snapshot.operator_available
            && !snapshot.carrying_item
            && self.policy.allow_operator;
        mpc_cfg.allow_titania = !snapshot.nullified
            && !snapshot.carrying_item
            && self.policy.frame_ability_enabled(FrameKind::Titania);
        mpc_cfg.allow_wukong = !snapshot.nullified
            && !snapshot.carrying_item
            && self.policy.frame_ability_enabled(FrameKind::Wukong);
        mpc_cfg.allow_volt =
            !snapshot.nullified && self.policy.frame_ability_enabled(FrameKind::Volt);
        mpc_cfg.allow_gauss =
            !snapshot.nullified && self.policy.frame_ability_enabled(FrameKind::Gauss);
        mpc_cfg.allow_nova =
            !snapshot.nullified && self.policy.frame_ability_enabled(FrameKind::Nova);
        mpc_cfg.allow_zephyr =
            !snapshot.nullified && self.policy.frame_ability_enabled(FrameKind::Zephyr);
    }

    /// Evaluates one planner tick (`dt_s`) and synthesizes a complete [`LocomotionPlan`].
    pub fn evaluate(
        &mut self,
        query: &CapabilityQuery,
        keybinds: &KeybindsConfig,
        dt_s: f32,
    ) -> LocomotionPlan {
        let dt = dt_s.max(0.0);
        self.cloud_remaining_s = (self.cloud_remaining_s - dt).max(0.0);
        self.archwing_blink_cd_s = (self.archwing_blink_cd_s - dt).max(0.0);

        let snap = &query.snapshot;
        let effective_frame = self.policy.effective_frame(snap.frame);
        let frame_ability_ok = self.policy.frame_ability_enabled(effective_frame);
        let dir3 = norm3(query.move_dir);
        let dir_xz = norm2([dir3[0], dir3[2]]);
        let yaw = dir_xz[0].atan2(dir_xz[1]);
        let pitch = dir3[1].clamp(-0.999, 0.999).asin();

        // Reset incompatible frame states if effective Warframe switched, ability disabled, or entered a Nullifier bubble.
        if effective_frame != FrameKind::Titania
            || !self.policy.frame_ability_enabled(FrameKind::Titania)
            || snap.nullified
        {
            self.razorwing_active = false;
        }
        if effective_frame != FrameKind::Wukong
            || !self.policy.frame_ability_enabled(FrameKind::Wukong)
            || snap.nullified
        {
            self.cloud_remaining_s = 0.0;
        }
        if effective_frame != FrameKind::Gauss
            || !self.policy.frame_ability_enabled(FrameKind::Gauss)
            || snap.nullified
        {
            self.mach_rush_active = false;
        }

        // Instant Nullifier fallback invariant: strip active buffs/abilities immediately with 0 cast spam.
        if snap.nullified {
            return self.parkour_fallback(dir_xz, yaw);
        }

        let dismount_dist = self.params.vehicle_dismount_dist_m;
        let in_vehicle_dismount_zone = match query.cave_or_interact_dist_m {
            Some(d) => d <= dismount_dist,
            None => query.approaching_cave_or_interact,
        } || query.topology == WorldTopology::Indoor
            || snap.carrying_item;

        // 1. Active Open-World Vehicles (`Archwing` / `KDrive`).
        match snap.vehicle {
            VehicleKind::Archwing => {
                if in_vehicle_dismount_zone || !self.policy.allow_archwing {
                    self.archwing_blink_cd_s = 0.0;
                    return Self::vehicle_dismount_plan(dir_xz);
                }
                let los = query.effective_los_m();
                let blink = self.archwing_blink_cd_s <= 0.0
                    && los >= self.params.archwing_blink_min_los_m
                    && query.dist_to_goal_m >= self.params.archwing_blink_min_los_m;
                if blink {
                    self.archwing_blink_cd_s = self.params.archwing_blink_cooldown_s;
                }
                return LocomotionPlan {
                    family: LocomotionFamily::Archwing,
                    profile: MovementProfile::Flight3D,
                    action: TasAction::FlightThrust3D {
                        dir: dir3,
                        boost: true,
                    },
                    ability_cast: None,
                    non_blocking_cast: false,
                    hold_ability: false,
                    vehicle_cmd: VehicleCommand::None,
                    hotkey: blink.then(|| "Space".to_owned()),
                    sprint_boost: true,
                    archwing_blink: blink,
                    kdrive_jump: false,
                    bypass_laser_barriers: false,
                    pre_turn_cancelled: false,
                    block_interact_until_grounded: false,
                    speed_multiplier: 1.0,
                    parkour_step: None,
                };
            }
            VehicleKind::KDrive => {
                if in_vehicle_dismount_zone || !self.policy.allow_kdrive {
                    return Self::vehicle_dismount_plan(dir_xz);
                }
                let jump = query.small_obstacle_ahead;
                let action = if jump {
                    TasAction::DoubleJump { dir: dir_xz }
                } else {
                    TasAction::Sprint { dir: dir_xz }
                };
                return LocomotionPlan {
                    family: LocomotionFamily::KDrive,
                    profile: MovementProfile::UniversalParkour,
                    action,
                    ability_cast: None,
                    non_blocking_cast: false,
                    hold_ability: false,
                    vehicle_cmd: VehicleCommand::None,
                    hotkey: jump.then(|| "Space".to_owned()),
                    sprint_boost: query.upcoming_turn_deg <= 45.0,
                    archwing_blink: false,
                    kdrive_jump: jump,
                    bypass_laser_barriers: false,
                    pre_turn_cancelled: false,
                    block_interact_until_grounded: false,
                    speed_multiplier: 1.0,
                    parkour_step: None,
                };
            }
            VehicleKind::Operator => {
                let must_exit_op = !self.policy.allow_operator
                    || !snap.operator_available
                    || snap.carrying_item
                    || snap.operator_energy < 25.0
                    || query.approaching_cave_or_interact
                    || query.cave_or_interact_dist_m.is_some_and(|d| d <= 8.0)
                    || query.dist_to_goal_m < 10.0
                    || query.corridor_straight_m < 5.0;
                if must_exit_op {
                    return LocomotionPlan {
                        family: LocomotionFamily::UniversalParkour,
                        profile: MovementProfile::UniversalParkour,
                        action: TasAction::TransferenceToggle,
                        ability_cast: None,
                        non_blocking_cast: false,
                        hold_ability: false,
                        vehicle_cmd: VehicleCommand::None,
                        hotkey: Some(keybinds.transference_key.clone()),
                        sprint_boost: false,
                        archwing_blink: false,
                        kdrive_jump: false,
                        bypass_laser_barriers: false,
                        pre_turn_cancelled: false,
                        block_interact_until_grounded: false,
                        speed_multiplier: 1.0,
                        parkour_step: None,
                    };
                }
                return LocomotionPlan {
                    family: LocomotionFamily::OperatorVoidSling,
                    profile: MovementProfile::OperatorParkour,
                    action: TasAction::VoidSling {
                        yaw,
                        pitch,
                        charge_s: 0.30,
                    },
                    ability_cast: None,
                    non_blocking_cast: false,
                    hold_ability: false,
                    vehicle_cmd: VehicleCommand::None,
                    hotkey: Some("Ctrl+Space".to_owned()),
                    sprint_boost: false,
                    archwing_blink: false,
                    kdrive_jump: false,
                    bypass_laser_barriers: false,
                    pre_turn_cancelled: false,
                    block_interact_until_grounded: false,
                    speed_multiplier: 1.0,
                    parkour_step: None,
                };
            }
            VehicleKind::None => {}
        }

        // 2. Open-World `Landscape` Vehicle Summon (`Archwing` -> `K-Drive` before frame abilities, Spec #92 Contract C).
        let can_summon_open_world = query.topology == WorldTopology::Landscape
            && !snap.carrying_item
            && !query.approaching_cave_or_interact
            && query.cave_or_interact_dist_m.map_or(true, |d| d > dismount_dist)
            && query.ceiling_clearance_m >= 8.0;
        if can_summon_open_world {
            let archwing_ok = self.policy.allow_archwing && snap.archwing_gear_ready;
            let kdrive_ok = self.policy.allow_kdrive && snap.kdrive_gear_ready;
            if archwing_ok && query.dist_to_goal_m >= Self::ARCHWING_SUMMON_MIN_DIST_M {
                self.razorwing_active = false;
                let hk = keybinds.archwing_launcher.clone();
                return LocomotionPlan {
                    family: LocomotionFamily::Archwing,
                    profile: MovementProfile::UniversalParkour,
                    action: TasAction::Sprint { dir: dir_xz },
                    ability_cast: None,
                    non_blocking_cast: false,
                    hold_ability: false,
                    vehicle_cmd: VehicleCommand::SummonArchwing { hotkey: hk.clone() },
                    hotkey: Some(hk),
                    sprint_boost: true,
                    archwing_blink: false,
                    kdrive_jump: false,
                    bypass_laser_barriers: false,
                    pre_turn_cancelled: false,
                    block_interact_until_grounded: false,
                    speed_multiplier: 1.0,
                    parkour_step: None,
                };
            }
            if !archwing_ok
                && kdrive_ok
                && query.dist_to_goal_m >= Self::KDRIVE_SUMMON_MIN_DIST_M
            {
                self.razorwing_active = false;
                let hk = keybinds.kdrive_launcher.clone();
                return LocomotionPlan {
                    family: LocomotionFamily::KDrive,
                    profile: MovementProfile::UniversalParkour,
                    action: TasAction::Sprint { dir: dir_xz },
                    ability_cast: None,
                    non_blocking_cast: false,
                    hold_ability: false,
                    vehicle_cmd: VehicleCommand::SummonKDrive { hotkey: hk.clone() },
                    hotkey: Some(hk),
                    sprint_boost: true,
                    archwing_blink: false,
                    kdrive_jump: false,
                    bypass_laser_barriers: false,
                    pre_turn_cancelled: false,
                    block_interact_until_grounded: false,
                    speed_multiplier: 1.0,
                    parkour_step: None,
                };
            }
        }

        // 3. Titania Razorwing (`[4]`): auto-exits before `[X]` console/capture interact or `carrying_item` ground pickup.
        if effective_frame == FrameKind::Titania && frame_ability_ok {
            let need_ground_exit = snap.carrying_item
                || query.approaching_cave_or_interact
                || query.cave_or_interact_dist_m.is_some_and(|d| d <= 6.5);
            if self.razorwing_active && need_ground_exit {
                self.razorwing_active = false;
                return LocomotionPlan {
                    family: LocomotionFamily::TitaniaRazorwing,
                    profile: MovementProfile::TitaniaFlight,
                    action: TasAction::AbilityCast(4),
                    ability_cast: Some(4),
                    non_blocking_cast: false,
                    hold_ability: false,
                    vehicle_cmd: VehicleCommand::None,
                    hotkey: Some("4".to_owned()),
                    sprint_boost: false,
                    archwing_blink: false,
                    kdrive_jump: false,
                    bypass_laser_barriers: false,
                    pre_turn_cancelled: false,
                    block_interact_until_grounded: true,
                    speed_multiplier: 1.0,
                    parkour_step: None,
                };
            }
            if self.razorwing_active && snap.frame_energy < 5.0 {
                self.razorwing_active = false;
                return self.parkour_fallback(dir_xz, yaw);
            }
            if !need_ground_exit {
                if !self.razorwing_active && snap.frame_energy >= Self::TITANIA_MIN_ENERGY {
                    self.razorwing_active = true;
                    return LocomotionPlan {
                        family: LocomotionFamily::TitaniaRazorwing,
                        profile: MovementProfile::TitaniaFlight,
                        action: TasAction::AbilityCast(4),
                        ability_cast: Some(4),
                        non_blocking_cast: false,
                        hold_ability: false,
                        vehicle_cmd: VehicleCommand::None,
                        hotkey: Some("4".to_owned()),
                        sprint_boost: true,
                        archwing_blink: false,
                        kdrive_jump: false,
                        bypass_laser_barriers: false,
                        pre_turn_cancelled: false,
                        block_interact_until_grounded: false,
                        speed_multiplier: 1.0,
                        parkour_step: None,
                    };
                }
                if self.razorwing_active {
                    return LocomotionPlan {
                        family: LocomotionFamily::TitaniaRazorwing,
                        profile: MovementProfile::TitaniaFlight,
                        action: TasAction::FlightThrust3D {
                            dir: dir3,
                            boost: true,
                        },
                        ability_cast: None,
                        non_blocking_cast: false,
                        hold_ability: false,
                        vehicle_cmd: VehicleCommand::None,
                        hotkey: None,
                        sprint_boost: true,
                        archwing_blink: false,
                        kdrive_jump: false,
                        bypass_laser_barriers: false,
                        pre_turn_cancelled: false,
                        block_interact_until_grounded: false,
                        speed_multiplier: 1.0,
                        parkour_step: None,
                    };
                }
            }
            return self.parkour_fallback(dir_xz, yaw);
        }

        // 4. Frame-specific abilities (`Wukong`, `Volt`, `Gauss`, `Nova`, `Zephyr`) & `Operator VoidSling`.
        match if frame_ability_ok {
            effective_frame
        } else {
            FrameKind::Generic
        } {
            FrameKind::Wukong => {
                if snap.carrying_item || query.approaching_cave_or_interact {
                    self.cloud_remaining_s = 0.0;
                    return self.parkour_fallback(dir_xz, yaw);
                }
                if self.cloud_remaining_s > 0.0 {
                    return LocomotionPlan {
                        family: LocomotionFamily::WukongCloudWalker,
                        profile: MovementProfile::WukongCloud,
                        action: TasAction::FlightThrust3D {
                            dir: dir3,
                            boost: true,
                        },
                        ability_cast: None,
                        non_blocking_cast: false,
                        hold_ability: false,
                        vehicle_cmd: VehicleCommand::None,
                        hotkey: None,
                        sprint_boost: true,
                        archwing_blink: false,
                        kdrive_jump: false,
                        bypass_laser_barriers: true,
                        pre_turn_cancelled: false,
                        block_interact_until_grounded: false,
                        speed_multiplier: 1.0,
                        parkour_step: None,
                    };
                }
                if snap.frame_energy >= Self::WUKONG_MIN_ENERGY {
                    self.cloud_remaining_s = self.params.cloud_duration_s;
                    return LocomotionPlan {
                        family: LocomotionFamily::WukongCloudWalker,
                        profile: MovementProfile::WukongCloud,
                        action: TasAction::AbilityCast(2),
                        ability_cast: Some(2),
                        non_blocking_cast: false,
                        hold_ability: false,
                        vehicle_cmd: VehicleCommand::None,
                        hotkey: Some("2".to_owned()),
                        sprint_boost: true,
                        archwing_blink: false,
                        kdrive_jump: false,
                        bypass_laser_barriers: true,
                        pre_turn_cancelled: false,
                        block_interact_until_grounded: false,
                        speed_multiplier: 1.0,
                        parkour_step: None,
                    };
                }
                self.parkour_fallback(dir_xz, yaw)
            }
            FrameKind::Saryn => {
                // Saryn [2] Molt: one-handed zero-animation instant +50%+ speed buff (5 s base).
                // Casts non-blockingly in parallel with UniversalParkour so parkour never pauses.
                let needs_refresh = snap.speed_buff_remaining_s <= Self::SARYN_REFRESH_THRESHOLD_S;
                let can_cast = !query.approaching_cave_or_interact
                    && snap.frame_energy >= Self::SARYN_MIN_ENERGY;
                if !needs_refresh || can_cast {
                    let cast_now = needs_refresh && can_cast;
                    let (_, parkour_act) = self.advance_parkour_action(dir_xz, yaw);
                    return LocomotionPlan {
                        family: LocomotionFamily::SarynMolt,
                        profile: if self.policy.allow_operator {
                            MovementProfile::OperatorParkour
                        } else {
                            MovementProfile::UniversalParkour
                        },
                        action: parkour_act,
                        ability_cast: cast_now.then_some(2),
                        non_blocking_cast: cast_now,
                        hold_ability: false,
                        vehicle_cmd: VehicleCommand::None,
                        hotkey: cast_now.then(|| "2".to_owned()),
                        sprint_boost: true,
                        archwing_blink: false,
                        kdrive_jump: false,
                        bypass_laser_barriers: false,
                        pre_turn_cancelled: false,
                        block_interact_until_grounded: false,
                        speed_multiplier: Self::SARYN_SPEED_MULTIPLIER,
                        parkour_step: None,
                    };
                }
                let mut fb = self.parkour_fallback(dir_xz, yaw);
                if self.policy.allow_operator && snap.operator_available && !snap.carrying_item {
                    fb.profile = MovementProfile::OperatorParkour;
                }
                fb
            }
            FrameKind::Volt => {
                let needs_refresh = snap.speed_buff_remaining_s <= Self::VOLT_REFRESH_THRESHOLD_S;
                let can_cast = !query.approaching_cave_or_interact
                    && snap.frame_energy >= Self::VOLT_MIN_ENERGY;
                if !needs_refresh || can_cast {
                    let cast_now = needs_refresh && can_cast;
                    let (_, parkour_act) = self.advance_parkour_action(dir_xz, yaw);
                    return LocomotionPlan {
                        family: LocomotionFamily::VoltSpeed,
                        profile: MovementProfile::VoltSpeed,
                        action: parkour_act,
                        ability_cast: cast_now.then_some(2),
                        non_blocking_cast: cast_now,
                        hold_ability: false,
                        vehicle_cmd: VehicleCommand::None,
                        hotkey: cast_now.then(|| "2".to_owned()),
                        sprint_boost: true,
                        archwing_blink: false,
                        kdrive_jump: false,
                        bypass_laser_barriers: false,
                        pre_turn_cancelled: false,
                        block_interact_until_grounded: false,
                        speed_multiplier: Self::VOLT_SPEED_MULTIPLIER,
                        parkour_step: None,
                    };
                }
                self.parkour_fallback(dir_xz, yaw)
            }
            FrameKind::Gauss => {
                let eff_spd = if self.mach_rush_active {
                    query.current_speed_m_s.max(self.params.gauss_rush_speed)
                } else {
                    query.current_speed_m_s
                };
                let pre_turn_cancel = should_cancel_gauss_rush(
                    query.corridor_straight_m,
                    query.upcoming_turn_deg,
                    eff_spd,
                    &self.params,
                );
                if self.mach_rush_active
                    && (pre_turn_cancel
                        || query.approaching_cave_or_interact
                        || snap.frame_energy <= 0.0)
                {
                    self.mach_rush_active = false;
                    if pre_turn_cancel {
                        return LocomotionPlan {
                            family: LocomotionFamily::UniversalParkour,
                            profile: MovementProfile::UniversalParkour,
                            action: TasAction::Slide { dir: dir_xz },
                            ability_cast: None,
                            non_blocking_cast: false,
                            hold_ability: false,
                            vehicle_cmd: VehicleCommand::None,
                            hotkey: None,
                            sprint_boost: false,
                            archwing_blink: false,
                            kdrive_jump: false,
                            bypass_laser_barriers: false,
                            pre_turn_cancelled: true,
                            block_interact_until_grounded: false,
                            speed_multiplier: 1.0,
                            parkour_step: Some(ParkourStep::Slide),
                        };
                    }
                    return self.parkour_fallback(dir_xz, yaw);
                }

                if self.mach_rush_active && snap.frame_energy > 0.0 {
                    return LocomotionPlan {
                        family: LocomotionFamily::GaussMachRush,
                        profile: MovementProfile::GaussRush,
                        action: TasAction::Sprint { dir: dir_xz },
                        ability_cast: None,
                        non_blocking_cast: true,
                        hold_ability: true,
                        vehicle_cmd: VehicleCommand::None,
                        hotkey: None,
                        sprint_boost: true,
                        archwing_blink: false,
                        kdrive_jump: false,
                        bypass_laser_barriers: false,
                        pre_turn_cancelled: false,
                        block_interact_until_grounded: false,
                        speed_multiplier: 1.0,
                        parkour_step: None,
                    };
                }

                if !pre_turn_cancel
                    && !query.approaching_cave_or_interact
                    && query.corridor_straight_m >= Self::GAUSS_MIN_STRAIGHT_M
                    && snap.frame_energy >= self.params.gauss_energy_cost
                {
                    self.mach_rush_active = true;
                    return LocomotionPlan {
                        family: LocomotionFamily::GaussMachRush,
                        profile: MovementProfile::GaussRush,
                        action: TasAction::AbilityCast(1),
                        ability_cast: Some(1),
                        non_blocking_cast: false,
                        hold_ability: true,
                        vehicle_cmd: VehicleCommand::None,
                        hotkey: Some("1".to_owned()),
                        sprint_boost: true,
                        archwing_blink: false,
                        kdrive_jump: false,
                        bypass_laser_barriers: false,
                        pre_turn_cancelled: false,
                        block_interact_until_grounded: false,
                        speed_multiplier: 1.0,
                        parkour_step: None,
                    };
                }
                self.parkour_fallback(dir_xz, yaw)
            }
            FrameKind::Nova => {
                let reach_m = query
                    .effective_los_m()
                    .min(Self::NOVA_MAX_PORTAL_M)
                    .min(query.dist_to_goal_m);
                if !query.approaching_cave_or_interact
                    && query.valid_landing_floor
                    && reach_m >= Self::NOVA_MIN_PORTAL_M
                    && snap.frame_energy >= self.params.wormhole_energy_cost.max(Self::NOVA_MIN_ENERGY)
                {
                    let target = [
                        query.origin_pos[0] + dir3[0] * reach_m,
                        query.origin_pos[1] + dir3[1] * reach_m,
                        query.origin_pos[2] + dir3[2] * reach_m,
                    ];
                    return LocomotionPlan {
                        family: LocomotionFamily::NovaWormhole,
                        profile: MovementProfile::NovaPortal,
                        action: TasAction::WormholeCast { target },
                        ability_cast: Some(3),
                        non_blocking_cast: false,
                        hold_ability: false,
                        vehicle_cmd: VehicleCommand::None,
                        hotkey: Some("3".to_owned()),
                        sprint_boost: false,
                        archwing_blink: false,
                        kdrive_jump: false,
                        bypass_laser_barriers: false,
                        pre_turn_cancelled: false,
                        block_interact_until_grounded: false,
                        speed_multiplier: 1.0,
                        parkour_step: None,
                    };
                }
                self.parkour_fallback(dir_xz, yaw)
            }
            FrameKind::Zephyr => {
                if !query.approaching_cave_or_interact
                    && query.ceiling_clearance_m >= self.params.zephyr_min_ceiling_m
                    && query.corridor_straight_m >= 16.0
                    && query.dist_to_goal_m >= 16.0
                    && snap.frame_energy >= self.params.zephyr_tailwind_energy_cost
                {
                    return LocomotionPlan {
                        family: LocomotionFamily::ZephyrTailWind,
                        profile: MovementProfile::UniversalParkour,
                        action: TasAction::AbilityCast(1),
                        ability_cast: Some(1),
                        non_blocking_cast: false,
                        hold_ability: false,
                        vehicle_cmd: VehicleCommand::None,
                        hotkey: Some("1".to_owned()),
                        sprint_boost: true,
                        archwing_blink: false,
                        kdrive_jump: false,
                        bypass_laser_barriers: false,
                        pre_turn_cancelled: false,
                        block_interact_until_grounded: false,
                        speed_multiplier: 1.0,
                        parkour_step: None,
                    };
                }
                self.parkour_fallback(dir_xz, yaw)
            }
            FrameKind::Generic => {
                if self.policy.allow_operator
                    && snap.operator_available
                    && !snap.carrying_item
                    && !query.approaching_cave_or_interact
                    && snap.operator_energy >= Self::OPERATOR_MIN_ENERGY
                    && query.corridor_straight_m >= Self::OPERATOR_MIN_SPAN_M
                    && query.dist_to_goal_m >= Self::OPERATOR_MIN_SPAN_M
                {
                    return LocomotionPlan {
                        family: LocomotionFamily::OperatorVoidSling,
                        profile: MovementProfile::OperatorParkour,
                        action: TasAction::TransferenceToggle,
                        ability_cast: None,
                        non_blocking_cast: false,
                        hold_ability: false,
                        vehicle_cmd: VehicleCommand::None,
                        hotkey: Some(keybinds.transference_key.clone()),
                        sprint_boost: false,
                        archwing_blink: false,
                        kdrive_jump: false,
                        bypass_laser_barriers: false,
                        pre_turn_cancelled: false,
                        block_interact_until_grounded: false,
                        speed_multiplier: 1.0,
                        parkour_step: None,
                    };
                }
                self.parkour_fallback(dir_xz, yaw)
            }
            FrameKind::Titania => self.parkour_fallback(dir_xz, yaw),
        }
    }

    fn advance_parkour_action(&mut self, dir_xz: [f32; 2], yaw: f32) -> (ParkourStep, TasAction) {
        let step = self.next_parkour_step;
        self.next_parkour_step = step.next();
        let action = match step {
            ParkourStep::BulletJump => TasAction::BulletJump { yaw, pitch: 0.08 },
            ParkourStep::DoubleJump => TasAction::DoubleJump { dir: dir_xz },
            ParkourStep::Roll => TasAction::AirRoll { yaw },
            ParkourStep::Slide => TasAction::Slide { dir: dir_xz },
        };
        (step, action)
    }

    fn parkour_fallback(&mut self, dir_xz: [f32; 2], yaw: f32) -> LocomotionPlan {
        let (step, action) = self.advance_parkour_action(dir_xz, yaw);
        LocomotionPlan {
            family: LocomotionFamily::UniversalParkour,
            profile: MovementProfile::UniversalParkour,
            action,
            ability_cast: None,
            non_blocking_cast: false,
            hold_ability: false,
            vehicle_cmd: VehicleCommand::None,
            hotkey: None,
            sprint_boost: true,
            archwing_blink: false,
            kdrive_jump: false,
            bypass_laser_barriers: false,
            pre_turn_cancelled: false,
            block_interact_until_grounded: false,
            speed_multiplier: 1.0,
            parkour_step: Some(step),
        }
    }

    fn vehicle_dismount_plan(dir_xz: [f32; 2]) -> LocomotionPlan {
        LocomotionPlan {
            family: LocomotionFamily::UniversalParkour,
            profile: MovementProfile::UniversalParkour,
            action: TasAction::Sprint { dir: dir_xz },
            ability_cast: None,
            non_blocking_cast: false,
            hold_ability: false,
            vehicle_cmd: VehicleCommand::Dismount {
                hotkey: "E".to_owned(),
            },
            hotkey: Some("E".to_owned()),
            sprint_boost: false,
            archwing_blink: false,
            kdrive_jump: false,
            bypass_laser_barriers: false,
            pre_turn_cancelled: false,
            block_interact_until_grounded: true,
            speed_multiplier: 1.0,
            parkour_step: None,
        }
    }
}

//! Общий JSON-протокол между локальным API в `warframe-overlay` и агентным CLI `wf-dev`.
#![allow(dead_code)]

use serde::{Deserialize, Serialize};

use crate::abilities::AbilitySystemStateDto;
use crate::contracts::{FrameKind, LocomotionPolicy, VehicleKind};

pub const DEFAULT_PORT: u16 = 47291;

/// Параметры паркура, `Camera Arbiter`, стабильности маршрута и баллистики, изменяемые на лету.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TuneParams {
    pub lookahead_min: f32,
    pub lookahead_max: f32,
    pub bj_min: f32,
    pub bj_double: f32,
    pub bj_roll: f32,
    pub roll_min: f32,
    pub bj_stop: f32,
    pub roll_stop: f32,
    pub look_up_flat: f32,
    pub look_up_climb: f32,
    pub bj_shoulder: f32,
    pub ceil_min_clear: f32,
    pub backtrack_after_ms: u64,
    pub bj_every_ms: u64,
    pub roll_every_ms: u64,
    pub air_roll_after_ms: u64,
    pub double_after_ms: u64,
    pub wall_strafe_gain: f32,
    pub muzzle_clear_m: f32,
    pub route_lock_drift: f32,
    pub route_lock_off_path: f32,
    // Актуальные ручки нового ядра (`Camera Arbiter`, двухрежимный маршрут, баллистика).
    pub cam_omega: f32,
    pub cam_max_vel: f32,
    pub cam_max_accel: f32,
    pub cam_px_per_rad: f32,
    pub static_off_corridor_m: f32,
    pub dyn_target_drift_m: f32,
    pub dyn_replan_ms: u64,
    pub arc_max_dist_m: f32,
    pub air_redirect_delay_ms: u64,
}

impl Default for TuneParams {
    fn default() -> Self {
        Self {
            lookahead_min: 2.5,
            lookahead_max: 8.6,
            bj_min: 6.0,
            bj_double: 15.0,
            bj_roll: 4.0,
            roll_min: 4.5,
            bj_stop: 4.0,
            roll_stop: 2.5,
            look_up_flat: -0.34,
            look_up_climb: 1.35,
            bj_shoulder: 0.25,
            ceil_min_clear: 1.20,
            backtrack_after_ms: 700,
            bj_every_ms: 100,
            roll_every_ms: 115,
            air_roll_after_ms: 90,
            double_after_ms: 140,
            wall_strafe_gain: 1.20,
            muzzle_clear_m: 4.5,
            route_lock_drift: 8.0,
            route_lock_off_path: 9.0,
            cam_omega: 26.0,
            cam_max_vel: 14.5,
            cam_max_accel: 68.0,
            cam_px_per_rad: 420.0,
            static_off_corridor_m: 14.0,
            dyn_target_drift_m: 7.5,
            dyn_replan_ms: 900,
            arc_max_dist_m: 4.0,
            air_redirect_delay_ms: 280,
        }
    }
}

/// Монотонные счётчики действий автохода/паркура для точной аналитики прогона.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WalkCounters {
    pub bullet_jumps: u64,
    pub double_jumps: u64,
    pub air_rolls: u64,
    pub ground_rolls: u64,
    pub air_redirects: u64,
    pub jumps: u64,
    pub stuck_events: u64,
    pub backtracks: u64,
    pub wall_hits: u64,
    pub route_refreshes: u64,
    pub speed_buffs: u64,
    pub void_slings: u64,
}

impl WalkCounters {
    pub fn delta(self, prev: Self) -> Self {
        Self {
            bullet_jumps: self.bullet_jumps.saturating_sub(prev.bullet_jumps),
            double_jumps: self.double_jumps.saturating_sub(prev.double_jumps),
            air_rolls: self.air_rolls.saturating_sub(prev.air_rolls),
            ground_rolls: self.ground_rolls.saturating_sub(prev.ground_rolls),
            air_redirects: self.air_redirects.saturating_sub(prev.air_redirects),
            jumps: self.jumps.saturating_sub(prev.jumps),
            stuck_events: self.stuck_events.saturating_sub(prev.stuck_events),
            backtracks: self.backtracks.saturating_sub(prev.backtracks),
            wall_hits: self.wall_hits.saturating_sub(prev.wall_hits),
            route_refreshes: self.route_refreshes.saturating_sub(prev.route_refreshes),
            speed_buffs: self.speed_buffs.saturating_sub(prev.speed_buffs),
            void_slings: self.void_slings.saturating_sub(prev.void_slings),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PingResponse {
    pub ok: bool,
    pub version: String,
    pub port: u16,
    #[serde(default)]
    pub pid: u32,
    pub attached: bool,
    pub error: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScenarioInfo {
    pub mode: String,
    pub active: Option<String>,
    pub switched_from: Option<String>,
    pub phase: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WalkInfo {
    pub on: bool,
    pub sprint: bool,
    pub parkour: bool,
    pub action: String,
    pub status: String,
    pub backtracking: bool,
    pub deadend_attempts: u8,
    pub stuck_ms: u64,
    pub bj_clear: f32,
    pub roll_clear: f32,
    pub ceil_ok: bool,
    pub ceil_above: bool,
    pub wall_ahead_air: bool,
    pub close_block: bool,
    pub aligned: bool,
    pub aiming: bool,
    pub stop_dist: f32,
    pub stop_dy: f32,
    pub keys: [bool; 5],
    #[serde(default)]
    pub bj_reject: String,
    #[serde(default)]
    pub aim_reject: String,
    #[serde(default, alias = "tile_id")]
    pub sector_id: String,
    #[serde(default)]
    pub goal_angle_deg: f32,
    #[serde(default)]
    pub leg_idx: usize,
    #[serde(default)]
    pub arc_ok: bool,
    #[serde(default)]
    pub cam_vel: f32,
    #[serde(default)]
    pub cam_accel: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RouteSummary {
    pub stops: usize,
    pub unreachable: usize,
    pub total_m: f32,
    pub first_m: f32,
    pub jumps: usize,
    pub objective: bool,
    pub mark_visited: bool,
    pub label: Option<String>,
    pub mode: String,
    pub generation: u64,
    pub rebuild_reason: String,
    pub wall_clips: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoadoutPolicyDto {
    pub primary: bool,
    pub secondary: bool,
    pub melee: bool,
}

impl Default for LoadoutPolicyDto {
    fn default() -> Self {
        Self { primary: true, secondary: true, melee: true }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HudWaypointKind {
    Objective,
    Extraction,
    Doorway,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HudWaypointTelemetry {
    pub pos: [f32; 3],
    pub kind: HudWaypointKind,
    pub age_ms: u64,
    pub valid: bool,
    pub source: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocomotionStateDto {
    pub policy: LocomotionPolicy,
    pub detected_frame: FrameKind,
    pub effective_frame: FrameKind,
    pub active_vehicle: VehicleKind,
    pub active_family: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AbCurvesConfigDto {
    pub enabled: bool,
    pub renderer: bool,
    pub human_start: bool,
    pub time_scale: f32,
    pub rad_per_count: f32,
    pub seed: u64,
    pub renderer_seed: u64,
    pub reanchor_ms: u32,
}

impl Default for AbCurvesConfigDto {
    fn default() -> Self {
        Self {
            enabled: false,
            renderer: true,
            human_start: true,
            time_scale: 1.0,
            rad_per_count: 0.0,
            seed: 2026,
            renderer_seed: 101,
            reanchor_ms: 250,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StateResponse {
    pub attached: bool,
    pub error: String,
    pub pid: u32,
    pub focused: bool,
    pub hidden: bool,
    pub rect: [i32; 4],
    pub player: [f32; 3],
    pub speed: f32,
    pub vy: f32,
    pub grounded: bool,
    pub cam_forward: Option<[f32; 2]>,
    pub cam_right: Option<[f32; 2]>,
    pub radar_on: bool,
    pub aim_on: bool,
    #[serde(default = "default_true")]
    pub auto_aim_on: bool,
    #[serde(default)]
    pub weakpoint_only: bool,
    #[serde(default = "default_true")]
    pub visible_only: bool,
    #[serde(default = "default_aim_smoothness")]
    pub aim_smoothness: f32,
    #[serde(default = "default_aim_fov_deg")]
    pub aim_fov_deg: f32,
    #[serde(default = "default_combat_range_m")]
    pub combat_range_m: f32,
    #[serde(default = "default_true")]
    pub auto_incarnon: bool,
    #[serde(default)]
    pub auto_ads: bool,
    #[serde(default)]
    pub autofire_on: bool,
    #[serde(default)]
    pub loadout: LoadoutPolicyDto,
    #[serde(default)]
    pub abcurves: AbCurvesConfigDto,
    pub scenario: ScenarioInfo,
    pub walk: WalkInfo,
    pub route: RouteSummary,
    pub counters: WalkCounters,
    pub counts: WorldCounts,
    pub trace_recording: bool,
    pub trace_events: usize,
    #[serde(default)]
    pub hud_waypoint: Option<HudWaypointTelemetry>,
    #[serde(default)]
    pub mpc_ms: f32,
    #[serde(default)]
    pub eval_branches: usize,
    #[serde(default)]
    pub topology: String,
    #[serde(default)]
    pub min_clearance: f32,
    #[serde(default)]
    pub flick_state: String,
    #[serde(default)]
    pub active_replay_id: Option<String>,
    #[serde(default)]
    pub locomotion: LocomotionStateDto,
    #[serde(default)]
    pub active_worker: Option<crate::workers::WorkerId>,
    #[serde(default)]
    pub input_lease: crate::workers::InputLeaseOwner,
    #[serde(default)]
    pub guard_verdict: Option<String>,
    #[serde(default)]
    pub transition_state: crate::workers::TransitionPhase,
    #[serde(default)]
    pub abilities: AbilitySystemStateDto,
    #[serde(default)]
    pub completed_waves: u32,
    #[serde(default)]
    pub endless_prompt_open: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WorldCounts {
    pub objects: usize,
    pub enemies: usize,
    pub objectives: usize,
    pub exits: usize,
    pub coll_shapes: usize,
    pub view_shapes: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RouteWallClip {
    pub seg_idx: usize,
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub hit_t: f32,
    pub hit_pos: [f32; 3],
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RouteAuditDto {
    pub checked_segments: usize,
    pub wall_clips: Vec<RouteWallClip>,
    pub min_clearance_m: Option<f32>,
    pub avg_clearance_m: Option<f32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RouteResponse {
    pub summary: RouteSummary,
    pub stops: Vec<[f32; 3]>,
    pub first_leg_pts: Vec<[f32; 3]>,
    pub first_leg_jumps: Vec<bool>,
    #[serde(default)]
    pub audit: Option<RouteAuditDto>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DynamicObstacleDto {
    pub kind: String,
    pub lo: [f32; 3],
    pub hi: [f32; 3],
    pub dist_m: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct InteractiveBarrierDto {
    pub kind: String,
    pub pos: [f32; 3],
    pub dist_m: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BallisticProfileDto {
    pub bj_vh: f32,
    pub bj_vv: f32,
    pub gravity: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CameraArbiterDto {
    pub vel_yaw: f32,
    pub vel_pitch: f32,
    pub critical_active: bool,
    pub handoff_active: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WorldSnapshotResponse {
    pub player: [f32; 3],
    pub route_mode: String,
    pub route_gen: u64,
    pub dynamic_obstacles: Vec<DynamicObstacleDto>,
    pub interactive_barriers: Vec<InteractiveBarrierDto>,
    pub ballistic: BallisticProfileDto,
    pub camera: CameraArbiterDto,
    pub respawn_pits: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ObjectEntry {
    pub kind: String,
    #[serde(default)]
    pub label: String,
    pub distance: f32,
    pub pos: [f32; 3],
    pub dy: f32,
    pub categories: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ObjectsResponse {
    pub total_matched: usize,
    pub items: Vec<ObjectEntry>,
}

fn default_esp_max_dist_m() -> f32 {
    250.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EspConfigDto {
    pub enabled: bool,
    pub categories: Vec<String>,
    pub exact: Vec<String>,
    #[serde(default = "default_esp_max_dist_m")]
    pub max_dist_m: f32,
}

impl Default for EspConfigDto {
    fn default() -> Self {
        Self {
            enabled: false,
            categories: Vec::new(),
            exact: Vec::new(),
            max_dist_m: default_esp_max_dist_m(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EspItemDto {
    pub kind: String,
    pub label: String,
    pub x: f32,
    pub y: f32,
    pub dist: f32,
    pub rarity: String,
    pub categories: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SpyConsoleEspDto {
    pub vault: String,
    pub label: String,
    pub step: u8,
    pub is_next: bool,
    pub x: f32,
    pub y: f32,
    pub dist: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EspFrameResponse {
    pub enabled: bool,
    pub hidden: bool,
    pub rect: [i32; 4],
    pub items: Vec<EspItemDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portau_hint: Option<crate::portau::PortauEspHintDto>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spy_consoles: Vec<SpyConsoleEspDto>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PresetsListResponse {
    pub active: Option<String>,
    pub presets: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PresetNameRequest {
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MiningStateDto {
    pub enabled: bool,
    pub status: String,
    pub releases: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_target_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_diff: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

impl Default for MiningStateDto {
    fn default() -> Self {
        Self {
            enabled: false,
            status: "Выключено".to_owned(),
            releases: 0,
            last_target_kind: None,
            last_diff: None,
            last_error: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MiningToggleRequest {
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatStateDto {
    pub enabled: bool,
    pub message: String,
    pub interval_s: u32,
    pub open_key: String,
    pub close_after_send: bool,
    pub status: String,
    pub sent_count: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_send_in_s: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_sent_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

impl Default for ChatStateDto {
    fn default() -> Self {
        Self {
            enabled: false,
            message: String::new(),
            interval_s: 120,
            open_key: "t".to_owned(),
            close_after_send: true,
            status: "Выключено".to_owned(),
            sent_count: 0,
            next_send_in_s: None,
            last_sent_ms: None,
            last_error: None,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ChatConfigRequest {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub interval_s: Option<u32>,
    #[serde(default)]
    pub open_key: Option<String>,
    #[serde(default)]
    pub close_after_send: Option<bool>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ChatSendRequest {
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub open_key: Option<String>,
    #[serde(default)]
    pub close_after_send: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessageDto {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender: Option<String>,
    pub timestamp: String,
    pub text: String,
    pub message_type: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatChannelDto {
    pub id: String,
    pub name: String,
    pub channel_type: i32,
    pub active: bool,
    pub messages: Vec<ChatMessageDto>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatFeedDto {
    pub attached: bool,
    pub connected: bool,
    pub user: String,
    pub active_channel: String,
    pub channels: Vec<ChatChannelDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RaycastRequest {
    pub from: [f32; 3],
    pub to: [f32; 3],
    #[serde(default = "default_layer")]
    pub layer: String,
}

fn default_layer() -> String { "collision".into() }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RaycastResponse {
    pub layer: String,
    pub hit: bool,
    pub t: Option<f32>,
    pub dist_m: f32,
    pub hit_pos: Option<[f32; 3]>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CtrlRequest {
    pub walk: Option<bool>,
    pub parkour: Option<bool>,
    pub sprint: Option<bool>,
    pub aim: Option<bool>,
    #[serde(default)]
    pub auto_aim: Option<bool>,
    #[serde(default)]
    pub weakpoint_only: Option<bool>,
    #[serde(default)]
    pub visible_only: Option<bool>,
    #[serde(default)]
    pub aim_smoothness: Option<f32>,
    #[serde(default)]
    pub aim_fov_deg: Option<f32>,
    #[serde(default)]
    pub combat_range_m: Option<f32>,
    #[serde(default)]
    pub auto_incarnon: Option<bool>,
    #[serde(default)]
    pub auto_ads: Option<bool>,
    pub autofire: Option<bool>,
    #[serde(default)]
    pub allow_primary: Option<bool>,
    #[serde(default)]
    pub allow_secondary: Option<bool>,
    #[serde(default)]
    pub allow_melee: Option<bool>,
    #[serde(default)]
    pub abcurves_aim: Option<bool>,
    #[serde(default)]
    pub abcurves_renderer: Option<bool>,
    #[serde(default)]
    pub abcurves_human_start: Option<bool>,
    #[serde(default)]
    pub abcurves_time_scale: Option<f32>,
    #[serde(default)]
    pub abcurves_rad_per_count: Option<f32>,
    #[serde(default)]
    pub abcurves_seed: Option<u64>,
    #[serde(default)]
    pub abcurves_renderer_seed: Option<u64>,
    #[serde(default)]
    pub abcurves_reanchor_ms: Option<u32>,
    pub radar: Option<bool>,
    pub scenario: Option<String>,
    #[serde(default)]
    pub profile: Option<String>,
    pub clear_visited: Option<bool>,
    #[serde(default)]
    pub abilities: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScreenshotResponse {
    pub path: String,
    pub crop: String,
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
    pub player: [f32; 3],
    pub action: String,
    pub phase: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TraceEvent {
    pub id: u64,
    pub ts_ms: u64,
    pub kind: String,
    pub player: [f32; 3],
    pub speed: f32,
    pub action: String,
    pub phase: String,
    pub detail: String,
    pub has_frames: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PhaseSummary {
    pub phase: String,
    pub duration_s: f32,
    pub distance_m: f32,
    pub avg_speed: f32,
    pub wall_hits: u64,
    pub backtracks: u64,
    pub stuck_events: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TimeLossBreakdown {
    pub aiming_s: f32,
    pub close_block_s: f32,
    pub backtrack_s: f32,
    pub no_route_s: f32,
    pub slow_s: f32,
    pub route_refreshes: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Hotspot {
    pub pos: [f32; 3],
    pub lost_s: f32,
    pub dominant_reason: String,
    pub ts_start_ms: u64,
    pub ts_end_ms: u64,
    pub t_start_s: f32,
    pub t_end_s: f32,
    #[serde(default, alias = "tile_id")]
    pub sector_id: String,
    pub phase: String,
    pub top_action: String,
    pub top_reject: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TraceSample {
    pub ts_ms: u64,
    pub t_s: f32,
    pub player: [f32; 3],
    pub speed: f32,
    pub grounded: bool,
    pub has_route: bool,
    pub stuck: bool,
    pub backtracking: bool,
    pub close_block: bool,
    pub aiming: bool,
    pub bj_clear: f32,
    pub roll_clear: f32,
    pub stop_dist: f32,
    pub keys: [bool; 5],
    pub action: String,
    pub phase: String,
    #[serde(default)]
    pub bj_reject: String,
    #[serde(default)]
    pub aim_reject: String,
    #[serde(default, alias = "tile_id")]
    pub sector_id: String,
    #[serde(default)]
    pub goal_angle_deg: f32,
    #[serde(default)]
    pub leg_idx: usize,
    #[serde(default)]
    pub ceil_ok: bool,
    #[serde(default)]
    pub arc_ok: bool,
    #[serde(default)]
    pub route_mode: String,
    #[serde(default)]
    pub route_gen: u64,
    #[serde(default)]
    pub cam_vel: f32,
    #[serde(default)]
    pub cam_accel: f32,
    #[serde(default)]
    pub dyn_obs_near: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TraceSummaryResponse {
    pub samples: usize,
    pub duration_s: f32,
    pub avg_speed: f32,
    pub slow_pct: f32,
    pub bj_rejects: Vec<(String, usize)>,
    pub aim_rejects: Vec<(String, usize)>,
    pub actions: Vec<(String, usize)>,
    pub rebuild_reasons: Vec<(String, usize)>,
    pub slow_breakdown: Vec<(String, f32)>,
    pub speed_buckets_s: [f32; 5],
    pub cam_vel_p50: f32,
    pub cam_vel_p95: f32,
    pub cam_accel_p50: f32,
    pub cam_accel_p95: f32,
    pub cam_accel_max: f32,
    pub route_rebuilds: usize,
    pub wall_clips_seen: usize,
    pub aiming_s: f32,
    pub close_block_s: f32,
    #[serde(default)]
    pub hud_waypoint: Option<HudWaypointTelemetry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TraceSamplesResponse {
    pub total_samples: usize,
    pub center_ts_ms: Option<u64>,
    pub items: Vec<TraceSample>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TraceReport {
    pub recording: bool,
    pub duration_s: f32,
    pub samples: usize,
    pub distance_m: f32,
    pub avg_speed: f32,
    pub max_speed: f32,
    pub grounded_pct: f32,
    pub no_route_pct: f32,
    pub stuck_s: f32,
    pub backtrack_s: f32,
    pub counters: WalkCounters,
    pub phases: Vec<PhaseSummary>,
    pub time_loss: TimeLossBreakdown,
    pub hotspots: Vec<Hotspot>,
    pub events_by_kind: std::collections::BTreeMap<String, usize>,
    pub recent_events: Vec<TraceEvent>,
    /// Дистанция / (время − кнелинг Capture `[X]` − катсцена эвакуации): метрика, не зависящая от длины карты.
    pub net_speed: f32,
    pub kneel_s: f32,
    pub cutscene_s: f32,
    /// Чистая скорость по 3D-секторам (`sec_X_Z`) в порядке прохождения.
    #[serde(default, alias = "tiles")]
    pub sectors: Vec<SectorSpeed>,
    #[serde(default)]
    pub hud_waypoint: Option<HudWaypointTelemetry>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SectorSpeed {
    #[serde(default, alias = "tile_id")]
    pub sector_id: String,
    pub duration_s: f32,
    pub distance_m: f32,
    pub avg_speed: f32,
    pub grounded_pct: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ReloadRequest {
    #[serde(default)]
    pub build: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReloadResponse {
    pub ok: bool,
    pub detail: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DumpRequest {
    pub name: String,
    #[serde(default)]
    pub tile_only: bool,
    #[serde(default)]
    pub pin: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DumpResponse {
    pub ok: bool,
    pub path: String,
    pub bytes: usize,
    pub coll_shapes: usize,
    pub trace_samples: usize,
    #[serde(default, alias = "tile_id")]
    pub sector_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StripResponse {
    pub event_id: u64,
    pub kind: String,
    pub path: String,
    pub frames: usize,
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
}

fn default_true() -> bool { true }
fn default_aim_smoothness() -> f32 { 0.25 }
fn default_aim_fov_deg() -> f32 { 100.0 }
fn default_combat_range_m() -> f32 { 45.0 }

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RunRequest {
    pub duration_s: f32,
    pub parkour: Option<bool>,
    pub sprint: Option<bool>,
    pub aim: Option<bool>,
    #[serde(default)]
    pub auto_aim: Option<bool>,
    #[serde(default)]
    pub weakpoint_only: Option<bool>,
    #[serde(default)]
    pub visible_only: Option<bool>,
    #[serde(default)]
    pub aim_smoothness: Option<f32>,
    #[serde(default)]
    pub aim_fov_deg: Option<f32>,
    #[serde(default)]
    pub combat_range_m: Option<f32>,
    #[serde(default)]
    pub auto_incarnon: Option<bool>,
    #[serde(default)]
    pub auto_ads: Option<bool>,
    pub autofire: Option<bool>,
    #[serde(default)]
    pub allow_primary: Option<bool>,
    #[serde(default)]
    pub allow_secondary: Option<bool>,
    #[serde(default)]
    pub allow_melee: Option<bool>,
    #[serde(default)]
    pub abcurves_aim: Option<bool>,
    #[serde(default)]
    pub abcurves_renderer: Option<bool>,
    #[serde(default)]
    pub abcurves_human_start: Option<bool>,
    #[serde(default)]
    pub abcurves_time_scale: Option<f32>,
    #[serde(default)]
    pub abcurves_rad_per_count: Option<f32>,
    #[serde(default)]
    pub abcurves_seed: Option<u64>,
    #[serde(default)]
    pub abcurves_renderer_seed: Option<u64>,
    #[serde(default)]
    pub abcurves_reanchor_ms: Option<u32>,
    pub scenario: Option<String>,
    #[serde(default)]
    pub profile: Option<String>,
    #[serde(default = "default_true")]
    pub auto_dump: bool,
    #[serde(default)]
    pub require_mission_success: bool,
    #[serde(default)]
    pub mission: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunResponse {
    pub stop_reason: String,
    pub report: TraceReport,
    #[serde(default)]
    pub gameplay_s: Option<f64>,
    #[serde(default)]
    pub elapsed_s: f64,
    #[serde(default)]
    pub replay_id: Option<String>,
}

/// Запрос на эмуляцию ввода в окне игры (только когда Warframe в фокусе).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InputRequest {
    Key { key: String, #[serde(default)] hold_ms: u64 },
    Click { nx: f32, ny: f32, #[serde(default)] right: bool, #[serde(default)] double: bool },
    Move { nx: f32, ny: f32 },
    /// Относительное перемещение мыши (пиксели) — зонд усиления камеры без автопилота: `count` событий
    /// с паузой `interval_ms` внутри демона, чтобы повторить поток арбитра (250 Гц).
    MoveRel { dx: i32, dy: i32, count: u32, interval_ms: u64 },
    Type { text: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InputResponse {
    pub ok: bool,
    pub detail: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hud_waypoint_telemetry_backwards_compat_and_roundtrip() {
        let old_report: TraceReport = serde_json::from_str("{}").unwrap();
        assert!(old_report.hud_waypoint.is_none());

        let old_summary: TraceSummaryResponse = serde_json::from_str("{}").unwrap();
        assert!(old_summary.hud_waypoint.is_none());

        let wp = HudWaypointTelemetry {
            pos: [108.65, 1.95, 27.24],
            kind: HudWaypointKind::Objective,
            age_ms: 15,
            valid: true,
            source: "CaptureTargetObjectiveMarker".into(),
        };
        let encoded = serde_json::to_string(&wp).unwrap();
        let decoded: HudWaypointTelemetry = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, wp);
    }

    #[test]
    fn cleaned_3d_dtos_omit_obsolete_tile_navmesh_and_avoid_fields() {
        let world = WorldSnapshotResponse {
            player: [1.0, 2.0, 3.0],
            route_mode: "HudWaypointLocal3D".into(),
            route_gen: 7,
            dynamic_obstacles: vec![DynamicObstacleDto {
                kind: "DoorLeaf".into(),
                lo: [0.0; 3],
                hi: [1.0, 2.0, 1.0],
                dist_m: 4.5,
            }],
            interactive_barriers: vec![InteractiveBarrierDto {
                kind: "Laser".into(),
                pos: [5.0, 1.0, 0.0],
                dist_m: 5.0,
            }],
            ballistic: BallisticProfileDto { bj_vh: 15.0, bj_vv: 10.5, gravity: 21.0 },
            camera: CameraArbiterDto {
                vel_yaw: 0.2,
                vel_pitch: -0.1,
                critical_active: false,
                handoff_active: true,
            },
            respawn_pits: 2,
        };
        let world_val = serde_json::to_value(&world).unwrap();
        let world_obj = world_val.as_object().unwrap();
        for kept in [
            "player",
            "route_mode",
            "route_gen",
            "dynamic_obstacles",
            "interactive_barriers",
            "ballistic",
            "camera",
            "respawn_pits",
        ] {
            assert!(world_obj.contains_key(kept), "missing key '{kept}'");
        }
        for removed in [
            "clearance_tiles",
            "surface_tiles_cached",
            "surface_tiles_building",
            "surface_tiles_total",
            "air_bridges",
            "physx_surfaces",
        ] {
            assert!(!world_obj.contains_key(removed), "obsolete key '{removed}' present");
        }
        let world_rt: WorldSnapshotResponse = serde_json::from_value(world_val).unwrap();
        assert_eq!(world_rt.respawn_pits, 2);
        assert_eq!(world_rt.route_gen, 7);

        let walk = WalkInfo {
            on: true,
            sprint: true,
            parkour: true,
            action: "BulletJump".into(),
            status: "ok".into(),
            backtracking: false,
            deadend_attempts: 0,
            stuck_ms: 0,
            bj_clear: 3.0,
            roll_clear: 2.5,
            ceil_ok: true,
            ceil_above: false,
            wall_ahead_air: false,
            close_block: false,
            aligned: true,
            aiming: false,
            stop_dist: 12.0,
            stop_dy: 0.5,
            keys: [true, false, false, false, true],
            bj_reject: String::new(),
            aim_reject: String::new(),
            sector_id: "sec_0_0".into(),
            goal_angle_deg: 0.0,
            leg_idx: 0,
            arc_ok: true,
            cam_vel: 1.0,
            cam_accel: 2.0,
        };
        let walk_val = serde_json::to_value(&walk).unwrap();
        assert!(!walk_val.as_object().unwrap().contains_key("avoid_zones"));

        let state = StateResponse {
            attached: true,
            error: String::new(),
            pid: 1234,
            focused: true,
            hidden: false,
            rect: [0, 0, 1920, 1080],
            player: [1.0, 2.0, 3.0],
            speed: 14.0,
            vy: 0.0,
            grounded: true,
            cam_forward: Some([1.0, 0.0]),
            cam_right: Some([0.0, 1.0]),
            radar_on: true,
            aim_on: false,
            auto_aim_on: true,
            weakpoint_only: false,
            visible_only: true,
            aim_smoothness: 0.25,
            aim_fov_deg: 100.0,
            combat_range_m: 45.0,
            auto_incarnon: true,
            auto_ads: false,
            autofire_on: false,
            loadout: LoadoutPolicyDto::default(),
            abcurves: AbCurvesConfigDto::default(),
            scenario: ScenarioInfo {
                mode: "MissionDirector".into(),
                active: Some("capture".into()),
                switched_from: None,
                phase: "capture".into(),
            },
            walk,
            route: RouteSummary {
                stops: 1,
                total_m: 12.0,
                first_m: 12.0,
                mode: "HudWaypointLocal3D".into(),
                generation: 7,
                ..RouteSummary::default()
            },
            counters: WalkCounters::default(),
            counts: WorldCounts {
                objects: 5,
                enemies: 2,
                objectives: 1,
                exits: 1,
                coll_shapes: 42,
                view_shapes: 42,
            },
            trace_recording: false,
            trace_events: 0,
            hud_waypoint: None,
            mpc_ms: 0.0,
            eval_branches: 0,
            topology: "Indoor".into(),
            min_clearance: 1.5,
            flick_state: String::new(),
            active_replay_id: None,
            locomotion: LocomotionStateDto::default(),
            active_worker: None,
            input_lease: crate::workers::InputLeaseOwner::None,
            guard_verdict: None,
            transition_state: crate::workers::TransitionPhase::Idle,
            abilities: AbilitySystemStateDto::default(),
            completed_waves: 0,
            endless_prompt_open: false,
        };
        let state_val = serde_json::to_value(&state).unwrap();
        assert!(!state_val["walk"].as_object().unwrap().contains_key("avoid_zones"));
        assert!(!state_val["route"].as_object().unwrap().contains_key("navmesh"));
        assert!(!state_val["route"].as_object().unwrap().contains_key("player_off_mesh"));
        assert!(!state_val["counts"].as_object().unwrap().contains_key("nav_tris"));
        let state_rt: StateResponse = serde_json::from_value(state_val).unwrap();
        assert_eq!(state_rt.counts.coll_shapes, 42);
        assert_eq!(state_rt.route.generation, 7);

        let audit_val = serde_json::to_value(RouteAuditDto::default()).unwrap();
        assert!(!audit_val.as_object().unwrap().contains_key("pruned_edges"));
        assert!(!audit_val.as_object().unwrap().contains_key("exit_portal_y"));

        let obj_val = serde_json::to_value(ObjectEntry {
            kind: "CaptureTarget".into(),
            label: String::new(),
            distance: 10.0,
            pos: [10.0, 0.0, 0.0],
            dy: 0.0,
            categories: vec!["objectives".into()],
        })
        .unwrap();
        let obj_map = obj_val.as_object().unwrap();
        for removed in ["on_navmesh", "reachable", "path_cost"] {
            assert!(!obj_map.contains_key(removed), "obsolete ObjectEntry key '{removed}'");
        }

        let ctrl_val = serde_json::to_value(CtrlRequest::default()).unwrap();
        assert!(!ctrl_val.as_object().unwrap().contains_key("clear_avoid"));

        let tune_val = serde_json::to_value(TuneParams::default()).unwrap();
        let tune_map = tune_val.as_object().unwrap();
        assert!(!tune_map.contains_key("avoid_radius"));
        assert!(!tune_map.contains_key("avoid_penalty"));
    }

    #[test]
    fn state_response_locomotion_backwards_compat_and_roundtrip() {
        let mut legacy = serde_json::to_value(StateResponse {
            attached: true,
            error: String::new(),
            pid: 42,
            focused: true,
            hidden: false,
            rect: [0, 0, 1920, 1080],
            player: [0.0; 3],
            speed: 0.0,
            vy: 0.0,
            grounded: true,
            cam_forward: None,
            cam_right: None,
            radar_on: false,
            aim_on: false,
            auto_aim_on: true,
            weakpoint_only: false,
            visible_only: true,
            aim_smoothness: 0.25,
            aim_fov_deg: 100.0,
            combat_range_m: 45.0,
            auto_incarnon: true,
            auto_ads: false,
            autofire_on: false,
            loadout: LoadoutPolicyDto::default(),
            abcurves: AbCurvesConfigDto::default(),
            scenario: ScenarioInfo {
                mode: "MissionDirector".into(),
                active: None,
                switched_from: None,
                phase: String::new(),
            },
            walk: WalkInfo {
                on: false,
                sprint: true,
                parkour: true,
                action: String::new(),
                status: String::new(),
                backtracking: false,
                deadend_attempts: 0,
                stuck_ms: 0,
                bj_clear: 0.0,
                roll_clear: 0.0,
                ceil_ok: true,
                ceil_above: false,
                wall_ahead_air: false,
                close_block: false,
                aligned: false,
                aiming: false,
                stop_dist: 0.0,
                stop_dy: 0.0,
                keys: [false; 5],
                bj_reject: String::new(),
                aim_reject: String::new(),
                sector_id: String::new(),
                goal_angle_deg: 0.0,
                leg_idx: 0,
                arc_ok: false,
                cam_vel: 0.0,
                cam_accel: 0.0,
            },
            route: RouteSummary::default(),
            counters: WalkCounters::default(),
            counts: WorldCounts::default(),
            trace_recording: false,
            trace_events: 0,
            hud_waypoint: None,
            mpc_ms: 0.0,
            eval_branches: 0,
            topology: "Indoor".into(),
            min_clearance: 0.0,
            flick_state: String::new(),
            active_replay_id: None,
            locomotion: LocomotionStateDto {
                policy: LocomotionPolicy {
                    allow_operator: true,
                    allow_archwing: false,
                    allow_kdrive: true,
                    frame_source: crate::contracts::FrameSourceMode::Manual(FrameKind::Wukong),
                    frames: crate::contracts::FrameAbilityToggles {
                        volt: false,
                        ..crate::contracts::FrameAbilityToggles::default()
                    },
                },
                detected_frame: FrameKind::Titania,
                effective_frame: FrameKind::Wukong,
                active_vehicle: VehicleKind::Archwing,
                active_family: "WukongCloud".into(),
            },
            active_worker: None,
            input_lease: crate::workers::InputLeaseOwner::None,
            guard_verdict: None,
            transition_state: crate::workers::TransitionPhase::Idle,
            abilities: AbilitySystemStateDto::default(),
            completed_waves: 0,
            endless_prompt_open: false,
        })
        .unwrap();

        let roundtrip: StateResponse = serde_json::from_value(legacy.clone()).unwrap();
        assert_eq!(roundtrip.locomotion.detected_frame, FrameKind::Titania);
        assert_eq!(roundtrip.locomotion.effective_frame, FrameKind::Wukong);
        assert_eq!(roundtrip.locomotion.active_vehicle, VehicleKind::Archwing);
        assert_eq!(roundtrip.locomotion.active_family, "WukongCloud");
        assert!(roundtrip.locomotion.policy.allow_operator);
        assert!(!roundtrip.locomotion.policy.allow_archwing);
        assert!(!roundtrip.locomotion.policy.frames.volt);

        // Old StateResponse payloads without `locomotion` must deserialize cleanly.
        legacy.as_object_mut().unwrap().remove("locomotion");
        let decoded_legacy: StateResponse = serde_json::from_value(legacy).unwrap();
        assert_eq!(decoded_legacy.locomotion, LocomotionStateDto::default());
        assert!(!decoded_legacy.locomotion.policy.allow_operator);
    }

    #[test]
    fn state_response_worker_guard_telemetry_backwards_compat_and_roundtrip() {
        let mut payload: serde_json::Value = serde_json::from_str(
            r#"{
                "attached": true,
                "error": "",
                "pid": 42,
                "focused": true,
                "hidden": false,
                "rect": [0, 0, 1920, 1080],
                "player": [1.0, 2.0, 3.0],
                "speed": 10.0,
                "vy": 0.0,
                "grounded": true,
                "cam_forward": null,
                "cam_right": null,
                "radar_on": false,
                "aim_on": false,
                "scenario": { "mode": "MissionDirector", "active": null, "switched_from": null, "phase": "" },
                "walk": {
                    "on": false, "sprint": true, "parkour": true, "action": "", "status": "",
                    "backtracking": false, "deadend_attempts": 0, "stuck_ms": 0,
                    "bj_clear": 0.0, "roll_clear": 0.0, "ceil_ok": true, "ceil_above": false,
                    "wall_ahead_air": false, "close_block": false, "aligned": false, "aiming": false,
                    "stop_dist": 0.0, "stop_dy": 0.0, "keys": [false, false, false, false, false],
                    "bj_reject": "", "aim_reject": "", "sector_id": "", "goal_angle_deg": 0.0,
                    "leg_idx": 0, "arc_ok": false, "cam_vel": 0.0, "cam_accel": 0.0
                },
                "route": {
                    "stops": 0, "total_dist": 0.0, "current_stop": 0, "current_stop_dist": 0.0,
                    "first_leg_pts": 0, "world_version": 0, "route_version": 0,
                    "generation": 0, "mode": "", "rebuild_reason": "", "committed_prefix_len": 0
                },
                "counters": {
                    "steps": 0, "bj": 0, "rolls": 0, "jumps": 0, "double_jumps": 0,
                    "aim_glides": 0, "wall_hops": 0, "strafes": 0, "deadend_backs": 0
                },
                "counts": {
                    "objects": 0, "enemies": 0, "objectives": 0, "exits": 0,
                    "coll_shapes": 0, "view_shapes": 0
                },
                "trace_recording": false,
                "trace_events": 0
            }"#,
        )
        .expect("parse legacy StateResponse fixture");

        // Legacy payload without worker/guard/lease/transition fields must deserialize to defaults.
        let legacy_decoded: StateResponse =
            serde_json::from_value(payload.clone()).expect("legacy StateResponse");
        assert_eq!(legacy_decoded.active_worker, None);
        assert_eq!(legacy_decoded.input_lease, crate::workers::InputLeaseOwner::None);
        assert_eq!(legacy_decoded.guard_verdict, None);
        assert_eq!(legacy_decoded.transition_state, crate::workers::TransitionPhase::Idle);

        // Populated fields must roundtrip cleanly.
        let obj = payload.as_object_mut().unwrap();
        obj.insert("active_worker".into(), serde_json::json!("Gauss"));
        obj.insert("input_lease".into(), serde_json::json!("Gameplay"));
        obj.insert("guard_verdict".into(), serde_json::json!("Constrain(LowCeilingGuard)"));
        obj.insert("transition_state".into(), serde_json::json!("WaitingConfirm"));

        let populated: StateResponse =
            serde_json::from_value(payload).expect("populated StateResponse");
        let rt: StateResponse =
            serde_json::from_str(&serde_json::to_string(&populated).unwrap()).unwrap();
        assert_eq!(rt.active_worker, Some(crate::workers::WorkerId::Gauss));
        assert_eq!(rt.input_lease, crate::workers::InputLeaseOwner::Gameplay);
        assert_eq!(rt.guard_verdict.as_deref(), Some("Constrain(LowCeilingGuard)"));
        assert_eq!(rt.transition_state, crate::workers::TransitionPhase::WaitingConfirm);
        assert_eq!(rt.abilities, AbilitySystemStateDto::default());
    }

    #[test]
    fn state_response_and_ctrl_request_abilities_backwards_compat_and_roundtrip() {
        let ctrl_empty: CtrlRequest = serde_json::from_str("{}").unwrap();
        assert_eq!(ctrl_empty.abilities, None);

        let ctrl_on: CtrlRequest = serde_json::from_str(r#"{"abilities":true}"#).unwrap();
        assert_eq!(ctrl_on.abilities, Some(true));
        let ctrl_rt: CtrlRequest =
            serde_json::from_str(&serde_json::to_string(&ctrl_on).unwrap()).unwrap();
        assert_eq!(ctrl_rt.abilities, Some(true));

        let mut payload: serde_json::Value = serde_json::from_str(
            r#"{
                "attached": true,
                "error": "",
                "pid": 42,
                "focused": true,
                "hidden": false,
                "rect": [0, 0, 1920, 1080],
                "player": [0.0, 0.0, 0.0],
                "speed": 0.0,
                "vy": 0.0,
                "grounded": true,
                "cam_forward": null,
                "cam_right": null,
                "radar_on": false,
                "aim_on": false,
                "scenario": { "mode": "MissionDirector", "active": null, "switched_from": null, "phase": "" },
                "walk": {
                    "on": false, "sprint": true, "parkour": true, "action": "", "status": "",
                    "backtracking": false, "deadend_attempts": 0, "stuck_ms": 0,
                    "bj_clear": 0.0, "roll_clear": 0.0, "ceil_ok": true, "ceil_above": false,
                    "wall_ahead_air": false, "close_block": false, "aligned": false, "aiming": false,
                    "stop_dist": 0.0, "stop_dy": 0.0, "keys": [false, false, false, false, false],
                    "bj_reject": "", "aim_reject": "", "sector_id": "", "goal_angle_deg": 0.0,
                    "leg_idx": 0, "arc_ok": false, "cam_vel": 0.0, "cam_accel": 0.0
                },
                "route": {},
                "counters": {},
                "counts": {
                    "objects": 0, "enemies": 0, "objectives": 0, "exits": 0,
                    "coll_shapes": 0, "view_shapes": 0
                },
                "trace_recording": false,
                "trace_events": 0
            }"#,
        )
        .unwrap();

        let legacy: StateResponse = serde_json::from_value(payload.clone()).unwrap();
        assert_eq!(legacy.abilities, AbilitySystemStateDto::default());

        payload.as_object_mut().unwrap().insert(
            "abilities".into(),
            serde_json::json!({
                "enabled": true,
                "form": "necramech",
                "suit_class": "VoidrigNecramechAvatar",
                "active_profile_key": "necramech:voidrig",
                "in_combat_zone": true,
                "guard_reason": null
            }),
        );
        let populated: StateResponse = serde_json::from_value(payload).unwrap();
        let rt: StateResponse =
            serde_json::from_str(&serde_json::to_string(&populated).unwrap()).unwrap();
        assert!(rt.abilities.enabled);
        assert_eq!(rt.abilities.form, crate::abilities::AvatarForm::Necramech);
        assert_eq!(rt.abilities.suit_class.as_deref(), Some("VoidrigNecramechAvatar"));
        assert_eq!(rt.abilities.active_profile_key, "necramech:voidrig");
        assert!(rt.abilities.in_combat_zone);
    }

    #[test]
    fn input_request_move_rel_exact_wire_json() {
        let wire = r#"{"kind":"move_rel","dx":12,"dy":-7,"count":250,"interval_ms":4}"#;
        let req: InputRequest = serde_json::from_str(wire).unwrap();
        assert_eq!(serde_json::to_string(&req).unwrap(), wire);
    }

    #[test]
    fn chat_state_and_requests_roundtrip() {
        let mut st = ChatStateDto::default();
        st.enabled = true;
        st.message = "WTB Prime Junk 10p".into();
        st.interval_s = 120;
        st.sent_count = 3;
        st.next_send_in_s = Some(45);
        let decoded: ChatStateDto =
            serde_json::from_str(&serde_json::to_string(&st).unwrap()).unwrap();
        assert_eq!(decoded, st);

        let cfg: ChatConfigRequest =
            serde_json::from_str(r#"{"enabled":true,"interval_s":60}"#).unwrap();
        assert_eq!(cfg.enabled, Some(true));
        assert_eq!(cfg.interval_s, Some(60));
        assert!(cfg.message.is_none());

        let send: ChatSendRequest = serde_json::from_str(r#"{"message":"/w Tenno hi"}"#).unwrap();
        assert_eq!(send.message.as_deref(), Some("/w Tenno hi"));
    }
}


//! Общий JSON-протокол между локальным API в `warframe-overlay` и агентным CLI `wf-dev`.
#![allow(dead_code)]

use serde::{Deserialize, Serialize};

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
    pub avoid_radius: f32,
    pub avoid_penalty: f32,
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
    pub door_wait_gap_m: f32,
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
            avoid_radius: 2.4,
            avoid_penalty: 220.0,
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
            door_wait_gap_m: 2.05,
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
    pub avoid_zones: Vec<[f32; 3]>,
    #[serde(default)]
    pub bj_reject: String,
    #[serde(default)]
    pub aim_reject: String,
    #[serde(default)]
    pub tile_id: String,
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
    pub navmesh: bool,
    pub player_off_mesh: bool,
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
    #[serde(default)]
    pub autofire_on: bool,
    #[serde(default)]
    pub loadout: LoadoutPolicyDto,
    pub scenario: ScenarioInfo,
    pub walk: WalkInfo,
    pub route: RouteSummary,
    pub counters: WalkCounters,
    pub counts: WorldCounts,
    pub trace_recording: bool,
    pub trace_events: usize,
    #[serde(default)]
    pub hud_waypoint: Option<HudWaypointTelemetry>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WorldCounts {
    pub objects: usize,
    pub enemies: usize,
    pub objectives: usize,
    pub exits: usize,
    pub nav_tris: usize,
    pub coll_shapes: usize,
    pub view_shapes: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RouteWallClip {
    pub seg_idx: usize,
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub hit_t: f32,
    pub hit_pos: [f32; 3],
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RouteBallisticLinkDto {
    pub seg_idx: usize,
    pub takeoff: [f32; 3],
    pub landing: [f32; 3],
    pub maneuver: String,
    pub launch_pitch_deg: f32,
    pub flight_time_s: f32,
    pub dy: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RouteAuditDto {
    pub checked_segments: usize,
    pub wall_clips: Vec<RouteWallClip>,
    pub ballistic_links: Vec<RouteBallisticLinkDto>,
    pub min_clearance_m: Option<f32>,
    pub avg_clearance_m: Option<f32>,
    pub pruned_edges: usize,
    pub exit_portal_y: Option<f32>,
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
pub struct ClearanceTileStatusDto {
    pub tile_id: String,
    pub warm: bool,
    pub voxels: usize,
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
    pub clearance_tiles: Vec<ClearanceTileStatusDto>,
    pub ballistic: BallisticProfileDto,
    pub camera: CameraArbiterDto,
    pub surface_tiles_cached: usize,
    pub surface_tiles_building: usize,
    pub surface_tiles_total: usize,
    pub air_bridges: usize,
    pub physx_surfaces: usize,
    pub respawn_pits: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ObjectEntry {
    pub kind: String,
    pub distance: f32,
    pub pos: [f32; 3],
    pub dy: f32,
    pub categories: Vec<String>,
    pub on_navmesh: bool,
    pub reachable: bool,
    pub path_cost: Option<f32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ObjectsResponse {
    pub total_matched: usize,
    pub items: Vec<ObjectEntry>,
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
    pub autofire: Option<bool>,
    #[serde(default)]
    pub allow_primary: Option<bool>,
    #[serde(default)]
    pub allow_secondary: Option<bool>,
    #[serde(default)]
    pub allow_melee: Option<bool>,
    pub radar: Option<bool>,
    pub scenario: Option<String>,
    #[serde(default)]
    pub profile: Option<String>,
    pub clear_avoid: Option<bool>,
    pub clear_visited: Option<bool>,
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
pub struct MapResponse {
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub radius_m: f32,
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
    pub tile_id: String,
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
    #[serde(default)]
    pub tile_id: String,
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
    pub door_wait_s: f32,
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
    /// Чистая скорость по тайлам в порядке прохождения.
    pub tiles: Vec<TileSpeed>,
    #[serde(default)]
    pub hud_waypoint: Option<HudWaypointTelemetry>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TileSpeed {
    pub tile_id: String,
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
    pub nav_tris: usize,
    pub coll_shapes: usize,
    pub trace_samples: usize,
    #[serde(default)]
    pub tile_id: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TileAvoidDto {
    pub local_pos: [f32; 3],
    pub radius: f32,
    pub hits: u32,
    pub manual: bool,
    pub active: bool,
    pub last_reason: String,
    pub last_ts_ms: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TileEntryDto {
    pub tile_id: String,
    pub active_in_level: bool,
    pub visits: u32,
    pub avg_speed: f32,
    pub best_time_s: f32,
    pub worst_time_s: f32,
    pub incidents: u32,
    pub active_avoids: usize,
    pub total_avoids: usize,
    pub avoid_spots: Vec<TileAvoidDto>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CacheStatsDto {
    pub root: String,
    pub mesh_files: usize,
    pub tile_files: usize,
    pub knowledge_files: usize,
    pub last_run_files: usize,
    pub pinned_files: usize,
    pub total_mb: f32,
    pub cap_mb: f32,
    pub mesh_disk_hits: u64,
    pub mesh_disk_misses: u64,
    pub tile_disk_hits: u64,
    pub tile_disk_misses: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TilesListResponse {
    pub current_tile: Option<String>,
    pub active_count: usize,
    pub tiles: Vec<TileEntryDto>,
    pub cache: CacheStatsDto,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TileMarkAvoidRequest {
    pub tile_id: Option<String>,
    pub local_pos: Option<[f32; 3]>,
    pub radius: Option<f32>,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TileClearAvoidRequest {
    pub tile_id: Option<String>,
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

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RunRequest {
    pub duration_s: f32,
    pub parkour: Option<bool>,
    pub sprint: Option<bool>,
    pub aim: Option<bool>,
    pub autofire: Option<bool>,
    #[serde(default)]
    pub allow_primary: Option<bool>,
    #[serde(default)]
    pub allow_secondary: Option<bool>,
    #[serde(default)]
    pub allow_melee: Option<bool>,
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
}


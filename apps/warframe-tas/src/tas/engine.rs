//! Live TAS runtime engine for `warframe-tas.exe`:
//! - 60 Hz planner thread: reads world statics + `MissionDirector`, steps `TasPlanner` + `TasCombat`,
//!   records `WFS3` `Run Replay` archives via `AsyncReplayWriter`, and publishes directives.
//! - 250 Hz arbiter thread: tracks `LIVE` matrix sequence counter, steps `TasInputArbiter`, and
//!   dispatches minimal AT Set 1 scan codes + mouse deltas via Win32 `SendInput`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use wf_spatial::d3;
use wf_spatial::telemetry::ArcProbe;
use wf_autopilot::abilities::{AbilityBuildParams, DesyncCorrection, DesyncObserver};
use wf_autopilot::{
    AgentState, ArbiterTelemetry, ArbiterTickInput, CameraOwner, CombatAction, CombatCandidate,
    CombatDirective, CombatEvalInput, FireMode, FlickState, InteractGate, LoadoutPolicy, MoveMode,
    MovementProfile, TargetKind, TasAction, TasCombat, TasInputArbiter, TasMpcPlan,
    TasPhysics, TasPlanner, TasWorldRef, WeaponSlot, WeaponSpec, WeaponState,
};

use crate::dev_proto::{TraceSample, WalkCounters};
use crate::replay::{self, DecisionFrame, RouteSnapshot};
use crate::runtime::arc_slot::ArcSlot;
use crate::runtime::input_lease::{global_input_lease, InputLeaseOwner};
use crate::scene::SceneDump;
use crate::ui::modal_worker::{ModalVisionWorker, DEFAULT_POLL_HZ};
use crate::{aim, router, vitals, Object, Shared, LIVE, LIVE_PLAYER, LIVE_VITALS, LIVE_WEAPON};
use wf_autopilot::director::{
    CarryItemKind, DirectorConfig, DirectorObservation, MissionDirector, SensedEntity,
    TypedMissionFlags,
};
use wf_autopilot::guards::{GuardContext, GuardOrchestrator, GuardOverrideAction, GuardVerdict};
use wf_autopilot::locomotion::{LocomotionCoordinator, LocomotionCtx, NavDirectionSource};
use wf_autopilot::minigames::{ConsoleHackingWorker, MinigameObservation, ModalObservation};
use wf_proto::workers::{TransitionPhase, WorkerId};
use wf_replay::async_writer::{AsyncReplayWriter, IncidentRecord, ReplayEvent};

// ── Profile helpers ──────────────────────────────────────────────────────────────────────────────

pub const ALL_PROFILES: [MovementProfile; 8] = [
    MovementProfile::UniversalParkour,
    MovementProfile::OperatorParkour,
    MovementProfile::Flight3D,
    MovementProfile::TitaniaFlight,
    MovementProfile::WukongCloud,
    MovementProfile::VoltSpeed,
    MovementProfile::GaussRush,
    MovementProfile::NovaPortal,
];

pub fn profile_label(p: MovementProfile) -> &'static str {
    match p {
        MovementProfile::UniversalParkour => "UniversalParkour",
        MovementProfile::OperatorParkour => "OperatorParkour",
        MovementProfile::Flight3D => "Flight3D",
        MovementProfile::TitaniaFlight => "TitaniaFlight",
        MovementProfile::WukongCloud => "WukongCloud",
        MovementProfile::VoltSpeed => "VoltSpeed",
        MovementProfile::GaussRush => "GaussRush",
        MovementProfile::NovaPortal => "NovaPortal",
    }
}

pub fn parse_profile(s: &str) -> Option<MovementProfile> {
    match s.trim().to_ascii_lowercase().as_str() {
        "universal" | "universalparkour" | "parkour" => Some(MovementProfile::UniversalParkour),
        "operator" | "operatorparkour" | "sling" => Some(MovementProfile::OperatorParkour),
        "flight" | "flight3d" => Some(MovementProfile::Flight3D),
        "titania" | "titaniaflight" => Some(MovementProfile::TitaniaFlight),
        "wukong" | "wukongcloud" => Some(MovementProfile::WukongCloud),
        "volt" | "voltspeed" => Some(MovementProfile::VoltSpeed),
        "gauss" | "gaussrush" => Some(MovementProfile::GaussRush),
        "nova" | "novaportal" => Some(MovementProfile::NovaPortal),
        _ => None,
    }
}

// ── Shared config & telemetry ────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct TasConfig {
    pub on: bool,
    pub hotkey: u32,
    pub profile: MovementProfile,
    pub abilities: AbilityBuildParams,
    pub mpc_cfg: wf_autopilot::TasMpcConfig,
    pub locomotion: wf_proto::LocomotionPolicy,
    pub combat_on: bool,
    pub auto_aim: bool,
    pub autofire: bool,
    pub loadout: LoadoutPolicy,
    pub record_replay: bool,
    pub director_enabled: bool,
    pub director_cfg: DirectorConfig,
    pub auto_capabilities: bool,
    pub nav_mode: wf_autopilot::NavigationMode,
    /// A/B toggle (ADR-0024): enable background `Indoor NavMesh` (Recast/Detour) routing for `Indoor`.
    pub use_indoor_navmesh: bool,
}

pub const fn default_live_mpc_cfg() -> wf_autopilot::TasMpcConfig {
    let mut cfg = wf_autopilot::TasMpcConfig::default_const();
    cfg.allow_operator = false;
    cfg.allow_melee_slam = false;
    cfg
}

pub const fn default_director_cfg() -> DirectorConfig {
    DirectorConfig {
        target_rotations: 1,
        hack_mode: wf_proto::HackMode::CipherOnly,
        bounty_tier: 1,
        auto_accept_hub_bounty: true,
        bounty_repeat: true,
    }
}

pub fn parse_hack_mode(s: &str) -> Option<wf_proto::HackMode> {
    match s.trim().to_ascii_lowercase().as_str() {
        "auto" | "autocipherwithfallback" => Some(wf_proto::HackMode::AutoCipherWithFallback),
        "cipher" | "cipheronly" => Some(wf_proto::HackMode::CipherOnly),
        "manual" | "manualsolveronly" | "solver" => Some(wf_proto::HackMode::ManualSolverOnly),
        _ => None,
    }
}

pub fn parse_nav_mode(s: &str) -> Option<wf_autopilot::NavigationMode> {
    match s.trim().to_ascii_lowercase().as_str() {
        "hud" | "hud_waypoint" | "hud_waypoint_local_3d" | "hudwaypointlocal3d" | "local3d" => {
            Some(wf_autopilot::NavigationMode::HudWaypointLocal3D)
        }
        _ => None,
    }
}

pub fn parse_vk_code(name: &str) -> Option<u32> {
    let s = name.trim().to_ascii_uppercase();
    if let Some(rest) = s.strip_prefix('F') {
        if let Ok(n) = rest.parse::<u32>() {
            if (1..=12).contains(&n) {
                return Some(0x6F + n);
            }
        }
    }
    match s.as_str() {
        "END" => Some(0x23),
        "HOME" => Some(0x24),
        "INSERT" => Some(0x2D),
        "DELETE" | "DEL" => Some(0x2E),
        "SPACE" => Some(0x20),
        "TAB" => Some(0x09),
        "ESC" | "ESCAPE" => Some(0x1B),
        _ => {
            let b = s.as_bytes();
            if b.len() == 1 && (b[0].is_ascii_uppercase() || b[0].is_ascii_digit()) {
                Some(b[0] as u32)
            } else {
                None
            }
        }
    }
}

impl TasConfig {
    /// Applies flat `key = value` TOML overrides (comments `# ...` ignored, unknown keys skipped).
    pub fn apply_toml_subset(&mut self, src: &str) {
        let parse_bool = |v: &str| match v.to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Some(true),
            "false" | "0" | "no" => Some(false),
            _ => None,
        };
        for raw in src.lines() {
            let line = raw.split('#').next().unwrap_or("").trim();
            let Some((k, v)) = line.split_once('=') else { continue };
            let val = v.trim().trim_matches('"').trim_matches('\'');
            if val.is_empty() {
                continue;
            }
            match k.trim() {
                "toggle_autopilot" | "hotkey" => {
                    if let Some(vk) = parse_vk_code(val) {
                        self.hotkey = vk;
                    }
                }
                "profile" => {
                    if let Some(p) = parse_profile(val) {
                        self.profile = p;
                    }
                }
                "use_indoor_navmesh" => {
                    if let Some(b) = parse_bool(val) {
                        self.use_indoor_navmesh = b;
                    }
                }
                "hack_mode" => {
                    if let Some(hm) = parse_hack_mode(val) {
                        self.director_cfg.hack_mode = hm;
                    }
                }
                "target_rotations" => {
                    if let Ok(n) = val.parse::<u32>() {
                        self.director_cfg.target_rotations = n.clamp(1, 20);
                    }
                }
                "bounty_tier" => {
                    if let Ok(n) = val.parse::<u8>() {
                        self.director_cfg.bounty_tier = n.clamp(1, 5);
                    }
                }
                "auto_accept_hub_bounty" => {
                    if let Some(b) = parse_bool(val) {
                        self.director_cfg.auto_accept_hub_bounty = b;
                    }
                }
                "bounty_repeat" | "repeat_bounties" => {
                    if let Some(b) = parse_bool(val) {
                        self.director_cfg.bounty_repeat = b;
                    }
                }
                "combat_on" => {
                    if let Some(b) = parse_bool(val) {
                        self.combat_on = b;
                    }
                }
                "auto_aim" => {
                    if let Some(b) = parse_bool(val) {
                        self.auto_aim = b;
                    }
                }
                "autofire" => {
                    if let Some(b) = parse_bool(val) {
                        self.autofire = b;
                    }
                }
                "record_replay" => {
                    if let Some(b) = parse_bool(val) {
                        self.record_replay = b;
                    }
                }
                "director_enabled" => {
                    if let Some(b) = parse_bool(val) {
                        self.director_enabled = b;
                    }
                }
                "auto_capabilities" => {
                    if let Some(b) = parse_bool(val) {
                        self.auto_capabilities = b;
                    }
                }
                "nav_mode" => {
                    if let Some(nm) = parse_nav_mode(val) {
                        self.nav_mode = nm;
                    }
                }
                "allow_operator" => {
                    if let Some(b) = parse_bool(val) {
                        self.locomotion.allow_operator = b;
                        self.mpc_cfg.allow_operator = b;
                    }
                }
                "allow_archwing" => {
                    if let Some(b) = parse_bool(val) {
                        self.locomotion.allow_archwing = b;
                    }
                }
                "allow_kdrive" => {
                    if let Some(b) = parse_bool(val) {
                        self.locomotion.allow_kdrive = b;
                    }
                }
                "frame_source" => {
                    if let Some(mode) = wf_proto::LocomotionPolicy::parse_frame_source(val) {
                        self.locomotion.frame_source = mode;
                    }
                }
                "allow_titania" => {
                    if let Some(b) = parse_bool(val) {
                        self.locomotion.frames.titania = b;
                        self.mpc_cfg.allow_titania = b;
                    }
                }
                "allow_wukong" => {
                    if let Some(b) = parse_bool(val) {
                        self.locomotion.frames.wukong = b;
                        self.mpc_cfg.allow_wukong = b;
                    }
                }
                "allow_nova" => {
                    if let Some(b) = parse_bool(val) {
                        self.locomotion.frames.nova = b;
                        self.mpc_cfg.allow_nova = b;
                    }
                }
                "allow_volt" => {
                    if let Some(b) = parse_bool(val) {
                        self.locomotion.frames.volt = b;
                        self.mpc_cfg.allow_volt = b;
                    }
                }
                "allow_gauss" => {
                    if let Some(b) = parse_bool(val) {
                        self.locomotion.frames.gauss = b;
                        self.mpc_cfg.allow_gauss = b;
                    }
                }
                "allow_zephyr" => {
                    if let Some(b) = parse_bool(val) {
                        self.locomotion.frames.zephyr = b;
                        self.mpc_cfg.allow_zephyr = b;
                    }
                }
                "allow_saryn" => {
                    if let Some(b) = parse_bool(val) {
                        self.locomotion.frames.saryn = b;
                    }
                }
                _ => {}
            }
        }
    }
}

static TOML_TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
static TAS_TOML_OVERRIDE: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

#[cfg(test)]
pub(crate) fn set_tas_toml_path_override(path: Option<std::path::PathBuf>) {
    *TAS_TOML_OVERRIDE.lock().unwrap_or_else(|e| e.into_inner()) = path;
}

pub fn tas_toml_path() -> std::path::PathBuf {
    if let Some(p) = TAS_TOML_OVERRIDE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
    {
        return p;
    }
    if let Some(p) = std::env::var_os("WF_TAS_CONFIG") {
        return std::path::PathBuf::from(p);
    }
    #[cfg(test)]
    {
        return std::env::temp_dir().join(format!("warframe_tas_test_{}.toml", std::process::id()));
    }
    #[cfg(not(test))]
    std::path::PathBuf::from("config/tas.toml")
}

/// Atomically writes `LocomotionPolicy` flat keys into `path` (temp file + rename),
/// preserving all non-locomotion keys, comments, and blank lines.
pub fn save_locomotion_to_toml(
    path: &std::path::Path,
    policy: &wf_proto::LocomotionPolicy,
) -> Result<(), String> {
    let entries: [(&str, String); 11] = [
        ("allow_operator", policy.allow_operator.to_string()),
        ("allow_archwing", policy.allow_archwing.to_string()),
        ("allow_kdrive", policy.allow_kdrive.to_string()),
        (
            "frame_source",
            format!(
                "\"{}\"",
                wf_proto::LocomotionPolicy::format_frame_source(policy.frame_source)
            ),
        ),
        ("allow_titania", policy.frames.titania.to_string()),
        ("allow_wukong", policy.frames.wukong.to_string()),
        ("allow_nova", policy.frames.nova.to_string()),
        ("allow_volt", policy.frames.volt.to_string()),
        ("allow_gauss", policy.frames.gauss.to_string()),
        ("allow_zephyr", policy.frames.zephyr.to_string()),
        ("allow_saryn", policy.frames.saryn.to_string()),
    ];

    let existing = std::fs::read_to_string(path).unwrap_or_default();
    let mut written = [false; 11];
    let mut out_lines: Vec<String> = Vec::new();
    for raw in existing.lines() {
        let code = raw.split('#').next().unwrap_or("").trim();
        if let Some((k, _)) = code.split_once('=') {
            let key = k.trim();
            if let Some(idx) = entries.iter().position(|(ek, _)| *ek == key) {
                if !written[idx] {
                    out_lines.push(format!("{} = {}", entries[idx].0, entries[idx].1));
                    written[idx] = true;
                }
                continue;
            }
        }
        out_lines.push(raw.to_owned());
    }
    for (idx, (k, v)) in entries.iter().enumerate() {
        if !written[idx] {
            out_lines.push(format!("{k} = {v}"));
        }
    }
    let mut content = out_lines.join("\n");
    content.push('\n');

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("create_dir_all {}: {e}", parent.display()))?;
        }
    }
    let seq = TOML_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("tas.toml");
    let tmp_path = path.with_file_name(format!("{file_name}.tmp.{}.{seq}", std::process::id()));
    std::fs::write(&tmp_path, content)
        .map_err(|e| format!("write {}: {e}", tmp_path.display()))?;
    std::fs::rename(&tmp_path, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp_path);
        format!("rename {} -> {}: {e}", tmp_path.display(), path.display())
    })
}

pub fn save_default_tas_toml(policy: &wf_proto::LocomotionPolicy) -> Result<(), String> {
    save_locomotion_to_toml(&tas_toml_path(), policy)
}

/// Loads `config/keybinds.toml`, optional `tas_toml_path()`, and optional `--config <path>` into `CONFIG`.
pub fn load_config_toml(extra_path: Option<&str>) {
    let mut cfg = CONFIG.lock().unwrap();
    if let Ok(src) = std::fs::read_to_string("config/keybinds.toml") {
        cfg.apply_toml_subset(&src);
    }
    if let Ok(src) = std::fs::read_to_string(tas_toml_path()) {
        cfg.apply_toml_subset(&src);
    }
    if let Some(path) = extra_path {
        if let Ok(src) = std::fs::read_to_string(path) {
            cfg.apply_toml_subset(&src);
        }
    }
}

impl Default for TasConfig {
    fn default() -> Self {
        Self {
            on: false,
            hotkey: 0x75, // F6
            profile: MovementProfile::UniversalParkour,
            abilities: AbilityBuildParams::default_const(),
            mpc_cfg: default_live_mpc_cfg(),
            locomotion: wf_proto::LocomotionPolicy::default_const(),
            combat_on: true,
            auto_aim: true,
            autofire: true,
            loadout: LoadoutPolicy {
                allow_primary: true,
                allow_secondary: true,
                allow_melee: false,
                primary: WeaponSpec {
                    fire_mode: FireMode::Semi,
                    proj_speed_m_s: 110.0,
                    range_m: 45.0,
                },
                secondary: WeaponSpec {
                    fire_mode: FireMode::Auto,
                    proj_speed_m_s: 0.0,
                    range_m: 35.0,
                },
                melee_range_m: 2.6,
                grate_range_m: 15.0,
            },
            record_replay: true,
            director_enabled: true,
            director_cfg: default_director_cfg(),
            auto_capabilities: true,
            nav_mode: wf_autopilot::NavigationMode::HudWaypointLocal3D,
            use_indoor_navmesh: false,
        }
    }
}

pub static CONFIG: Mutex<TasConfig> = Mutex::new(TasConfig {
    on: false,
    hotkey: 0x75,
    profile: MovementProfile::UniversalParkour,
    abilities: AbilityBuildParams::default_const(),
    mpc_cfg: default_live_mpc_cfg(),
    locomotion: wf_proto::LocomotionPolicy::default_const(),
    combat_on: true,
    auto_aim: true,
    autofire: true,
    loadout: LoadoutPolicy {
        allow_primary: true,
        allow_secondary: true,
        allow_melee: false,
        primary: WeaponSpec { fire_mode: FireMode::Semi, proj_speed_m_s: 110.0, range_m: 45.0 },
        secondary: WeaponSpec { fire_mode: FireMode::Auto, proj_speed_m_s: 0.0, range_m: 35.0 },
        melee_range_m: 2.6,
        grate_range_m: 15.0,
    },
    record_replay: true,
    director_enabled: true,
    director_cfg: default_director_cfg(),
    auto_capabilities: true,
    nav_mode: wf_autopilot::NavigationMode::HudWaypointLocal3D,
    use_indoor_navmesh: false,
});

#[derive(Clone, Debug, Default)]
pub struct TasTelemetry {
    pub mode: MoveMode,
    pub action_name: String,
    pub mpc_ms: f32,
    pub eval_branches: usize,
    pub min_clearance: f32,
    pub speed_scale: f32,
    pub px_per_rad_x: f32,
    pub px_per_rad_y: f32,
    pub frame_dt_ms: f32,
    pub camera_owner: CameraOwner,
    pub flick_state: FlickState,
    pub cur_speed: f32,
    pub avg_speed: f32,
    pub max_speed: f32,
    pub vy: f32,
    pub grounded: bool,
    pub trajectory: Vec<[f32; 3]>,
    pub combat_snap_line: Option<([f32; 3], [f32; 3])>,
    pub goal: Option<[f32; 3]>,
    pub stop_dist: f32,
    pub phase: String,
    pub status: String,
    pub tile_id: String,
    pub keys_wasd_shift: [bool; 5],
    pub counters: WalkCounters,
    pub last_replay_path: Option<String>,
    pub active_replay_id: Option<String>,
    pub last_replay_id: Option<String>,
    pub cam_vel: f32,
    pub cam_accel: f32,
    pub cam_vel_yaw: f32,
    pub cam_vel_pitch: f32,
    pub active_barrier: Option<wf_spatial::telemetry::InteractiveBarrier>,
    pub macro_route: Vec<[f32; 3]>,
    pub route_gen: u64,
    pub route_rebuild_reason: String,
    pub last_bj_reject: String,
    pub completed_rotations: u32,
    pub topology: wf_proto::WorldTopology,
    pub active_frame: wf_proto::FrameKind,
    pub detected_frame: wf_proto::FrameKind,
    pub effective_frame: wf_proto::FrameKind,
    pub active_vehicle: wf_proto::VehicleKind,
    pub active_family: String,
    pub respawn_pits: usize,
    pub active_worker: Option<WorkerId>,
    pub input_lease: InputLeaseOwner,
    pub guard_verdict: Option<String>,
    pub transition_state: TransitionPhase,
    pub hold_zone_exempt_stuck: bool,
}

pub static TELEMETRY: RwLock<TasTelemetry> = RwLock::new(TasTelemetry {
    mode: MoveMode::ParkourGround,
    action_name: String::new(),
    mpc_ms: 0.0,
    eval_branches: 0,
    min_clearance: 0.0,
    speed_scale: 1.0,
    px_per_rad_x: 420.0,
    px_per_rad_y: 420.0,
    frame_dt_ms: 16.0,
    camera_owner: CameraOwner::Idle,
    flick_state: FlickState::Idle,
    cur_speed: 0.0,
    avg_speed: 0.0,
    max_speed: 0.0,
    vy: 0.0,
    grounded: true,
    trajectory: Vec::new(),
    combat_snap_line: None,
    goal: None,
    stop_dist: 0.0,
    phase: String::new(),
    status: String::new(),
    tile_id: String::new(),
    keys_wasd_shift: [false; 5],
    counters: WalkCounters {
        bullet_jumps: 0,
        double_jumps: 0,
        air_rolls: 0,
        ground_rolls: 0,
        air_redirects: 0,
        jumps: 0,
        stuck_events: 0,
        backtracks: 0,
        wall_hits: 0,
        route_refreshes: 0,
        speed_buffs: 0,
        void_slings: 0,
    },
    last_replay_path: None,
    active_replay_id: None,
    last_replay_id: None,
    cam_vel: 0.0,
    cam_accel: 0.0,
    cam_vel_yaw: 0.0,
    cam_vel_pitch: 0.0,
    active_barrier: None,
    macro_route: Vec::new(),
    route_gen: 0,
    route_rebuild_reason: String::new(),
    last_bj_reject: String::new(),
    completed_rotations: 0,
    topology: wf_proto::WorldTopology::Indoor,
    active_frame: wf_proto::FrameKind::Generic,
    detected_frame: wf_proto::FrameKind::Generic,
    effective_frame: wf_proto::FrameKind::Generic,
    active_vehicle: wf_proto::VehicleKind::None,
    active_family: String::new(),
    respawn_pits: 0,
    active_worker: None,
    input_lease: InputLeaseOwner::None,
    guard_verdict: None,
    transition_state: TransitionPhase::Idle,
    hold_zone_exempt_stuck: false,
});

/// Deterministic, stateless 32 m quantized 3D XZ sector label (`sec_X_Z`) replacing legacy Tile IDs.
pub fn sector_id_for_pos(pos: [f32; 3]) -> String {
    format!(
        "sec_{}_{}",
        (pos[0] / 32.0).floor() as i32,
        (pos[2] / 32.0).floor() as i32
    )
}

/// Optional run mission name passed from `POST /run` so `ReplayMeta.mission` is populated.
pub static RUN_MISSION: Mutex<Option<String>> = Mutex::new(None);

pub fn set_run_mission(mission: Option<String>) {
    *RUN_MISSION.lock().unwrap() = mission;
}

pub fn current_or_last_replay_id() -> Option<String> {
    let t = TELEMETRY.read().unwrap();
    t.active_replay_id.clone().or_else(|| t.last_replay_id.clone())
}

/// Ring buffer of recent `TraceSample`s for `wf-dev trace summary` and `POST /run`.
pub static TRACE_SAMPLES: Mutex<Vec<TraceSample>> = Mutex::new(Vec::new());
pub static TRACE_RECORDING: AtomicBool = AtomicBool::new(false);
const MAX_TRACE_SAMPLES: usize = 36_000;
/// Minimum plan clearance (m) below which telemetry flags `close_block`.
const CLOSE_BLOCK_CLEARANCE_M: f32 = 0.45;

/// Latest planner directive consumed lock-free by the 250 Hz `TasInputArbiter` thread.
#[derive(Clone, Debug, Default)]
struct PlannerDirective {
    active: bool,
    action: Option<TasAction>,
    move_dir: [f32; 3],
    next_impulse_in_ms: f32,
    combat: CombatDirective,
    allow_combat_aim: bool,
    allow_combat_fire: bool,
    allow_operator: bool,
    interact_gate: InteractGate,
    cursor_mode: wf_proto::CursorMode,
    one_shot_scan: Option<u16>,
    hold_ability_scan: Option<u16>,
    tap_id: u64,
}

fn directive_slot() -> &'static ArcSlot<PlannerDirective> {
    static SLOT: std::sync::OnceLock<ArcSlot<PlannerDirective>> = std::sync::OnceLock::new();
    SLOT.get_or_init(ArcSlot::default)
}

static ARBITER_TEL: RwLock<ArbiterTelemetry> = RwLock::new(ArbiterTelemetry {
    camera_owner: CameraOwner::Idle,
    flick_state: FlickState::Idle,
    frame_dt_ms: 16.0,
    phase_ms: 26.0,
    px_per_rad_x: 420.0,
    px_per_rad_y: 420.0,
    interact_gate: InteractGate::None,
    flick_suppressed_by_impulse: false,
    flick_timed_out: false,
});

static RELEASE_REQUESTED: AtomicBool = AtomicBool::new(false);
static HOLDING_ASCEND: AtomicBool = AtomicBool::new(false);
static PENDING_TRANSFERENCE: AtomicBool = AtomicBool::new(false);
static SHUTDOWN: AtomicBool = AtomicBool::new(false);

pub fn is_active() -> bool {
    CONFIG.lock().unwrap().on
}

pub fn toggle_active() -> bool {
    let on = {
        let mut g = CONFIG.lock().unwrap();
        g.on = !g.on;
        g.on
    };
    if !on {
        release_all();
    }
    on
}

pub fn request_shutdown() {
    SHUTDOWN.store(true, Ordering::Release);
    set_enabled(false);
}

pub fn shutdown_requested() -> bool {
    SHUTDOWN.load(Ordering::Acquire)
}

pub fn clear_trace() {
    TRACE_SAMPLES.lock().unwrap().clear();
}

pub fn set_enabled(on: bool) {
    CONFIG.lock().unwrap().on = on;
    if !on {
        release_all();
    }
}

pub fn release_all() {
    RELEASE_REQUESTED.store(true, Ordering::Release);
    directive_slot().store(PlannerDirective::default());
    release_all_hardware_immediate();
}

// ── Win32 foreground handle + unified InputLease release (ADR-0022) ──────────────────────────────

#[link(name = "user32")]
extern "system" {
    fn GetForegroundWindow() -> isize;
}

fn release_all_hardware_immediate() {
    if let Ok(mut lease) = global_input_lease().lock() {
        lease.release_all();
    }
}

// ── WFS3 Run Replay frame mapping (pure & unit-tested) ───────────────────────────────────────────

fn resolve_route_rebuild_reason(
    last_route_gen: u64,
    corridor_gen: u64,
    last_route_phase: &str,
    phase: &str,
    planner_reason: &'static str,
) -> Option<&'static str> {
    if last_route_gen == u64::MAX {
        Some("initial")
    } else if last_route_phase != phase {
        Some("phase_switch")
    } else if corridor_gen != last_route_gen {
        Some(planner_reason)
    } else {
        None
    }
}

/// Maps a `TasMpcPlan` + `ArbiterTelemetry` into `wf-replay` (`WFS3`) `RouteSnapshot` and `DecisionFrame`.
#[allow(clippy::too_many_arguments)]
pub fn build_replay_records(
    t_ms: u32,
    ts_ms: u64,
    world_version: u32,
    route_version: u32,
    player: [f32; 3],
    vel: [f32; 3],
    matrix: &[f32; 16],
    grounded: bool,
    keys: [bool; 5],
    phase: &str,
    tile_id: &str,
    stop: Option<[f32; 3]>,
    weapon_slot: WeaponSlot,
    plan: &TasMpcPlan,
    arbiter: &ArbiterTelemetry,
    combat_target: Option<[f32; 3]>,
    dynamics: Vec<crate::geometry::DynamicObstacle>,
    cam_vel: f32,
    cam_accel: f32,
    macro_route: &[[f32; 3]],
    macro_jumps: &[bool],
    rebuild_reason: &str,
    active_barrier: Option<wf_spatial::telemetry::InteractiveBarrier>,
    topology: wf_proto::WorldTopology,
    interact_gate: InteractGate,
) -> (RouteSnapshot, DecisionFrame) {
    let (yaw, pitch) = replay::yaw_pitch_from_matrix(matrix);
    let speed = (vel[0] * vel[0] + vel[1] * vel[1] + vel[2] * vel[2]).sqrt();
    let stop_dist = stop.map_or(0.0, |g| d3(player, g));

    let (route_pts, route_jumps) = if macro_route.len() >= 2 {
        let mut j = macro_jumps.to_vec();
        j.resize(macro_route.len().saturating_sub(1), false);
        (macro_route.to_vec(), j)
    } else if let Some(g) = stop {
        (vec![player, g], vec![false])
    } else {
        let pts = plan.trajectory.clone();
        let j = vec![false; pts.len().saturating_sub(1)];
        (pts, j)
    };

    let route = RouteSnapshot {
        version: route_version,
        generation: route_version as u64,
        mode: format!("{:?}", plan.mode),
        rebuild_reason: rebuild_reason.to_owned(),
        committed_prefix_len: route_pts.len(),
        jumps: route_jumps,
        pts: route_pts,
        stop,
    };

    let arc_probes = if plan.trajectory.len() >= 2 {
        vec![ArcProbe {
            kind: plan.action.short_name().to_owned(),
            points: plan.trajectory.clone(),
            clear: plan.min_clearance > 0.05,
            hit_pos: None,
        }]
    } else {
        Vec::new()
    };

    let bj_reject = plan
        .candidates
        .iter()
        .find(|c| !c.chosen && !c.reject_reason.is_empty())
        .map(|c| c.reject_reason.clone())
        .unwrap_or_default();

    let is_kneel = interact_gate != InteractGate::None;
    let frame = DecisionFrame {
        idx: 0,
        t_ms,
        ts_ms,
        world_version,
        route_version,
        player,
        vel,
        eye: [player[0], player[1] + 1.45, player[2]],
        yaw,
        pitch,
        speed,
        grounded,
        keys,
        action: format!("{:?}", plan.action),
        phase: phase.to_owned(),
        sector_id: tile_id.to_owned(),
        maneuver_phase: format!("{:?}", plan.mode),
        candidates: plan.candidates.clone(),
        camera_owner: format!("{:?}", arbiter.camera_owner),
        camera_reason: format!("{:?}", arbiter.flick_state),
        cam_vel,
        cam_accel,
        combat_target,
        weapon_slot: format!("{:?}", weapon_slot),
        active_barrier,
        arc_probes,
        dynamic_obstacles: dynamics,
        dynamic_obstacles_delta: false,
        dynamic_targets: Vec::new(),
        dynamic_targets_delta: false,
        stuck: speed < 0.5 && !is_kneel,
        backtracking: false,
        close_block: plan.min_clearance < CLOSE_BLOCK_CLEARANCE_M,
        aiming: arbiter.camera_owner == CameraOwner::CombatFreeFrame,
        ceil_ok: true,
        arc_ok: plan.min_clearance > 0.05,
        bj_clear: plan.min_clearance,
        roll_clear: plan.min_clearance,
        stop_dist,
        goal_angle_deg: 0.0,
        leg_idx: 0,
        bj_reject,
        aim_reject: String::new(),
        hud_waypoint: wf_mem::latest_hud_waypoint_telemetry(),
        mpc_ms: plan.compute_us as f32 / 1000.0,
        eval_branches: plan.eval_branches,
        topology: format!("{:?}", topology),
        active_worker: None,
        input_lease: InputLeaseOwner::None,
        guard_verdict: None,
        transition_state: TransitionPhase::Idle,
    };

    (route, frame)
}

// ── Live MissionDirector & combat candidate extraction ──────────────────────────────────────────

fn infer_carry_kind(objects: &[Object], player: [f32; 3], carrying_item: bool) -> Option<CarryItemKind> {
    if !carrying_item {
        return None;
    }
    let near = objects
        .iter()
        .filter(|o| d3(player, o.pos) <= 4.0)
        .find_map(|o| {
            let k = o.kind.to_ascii_lowercase();
            if k.contains("datamass") || k.contains("payload") {
                Some(CarryItemKind::DataMass)
            } else if k.contains("powercell") || k.contains("energycell") || k.contains("cell") {
                Some(CarryItemKind::PowerCell)
            } else if k.contains("voidkey") {
                Some(CarryItemKind::VoidKey)
            } else if k.contains("coolant") || k.contains("canister") {
                Some(CarryItemKind::CoolantCanister)
            } else if k.contains("amphora") || k.contains("crucible") {
                Some(CarryItemKind::Amphora)
            } else {
                None
            }
        });
    Some(near.unwrap_or(CarryItemKind::DataMass))
}

struct LiveMissionEval {
    goal: Option<[f32; 3]>,
    phase: String,
    atom: wf_proto::TaskAtomKind,
    interact_gate: InteractGate,
    cursor_mode: wf_proto::CursorMode,
    ui_modal: wf_proto::UiModalState,
    interact_stop: Option<[f32; 3]>,
    combat_stop: Option<[f32; 3]>,
    flags: TypedMissionFlags,
    reset_local_stop_gates: bool,
}

impl Default for LiveMissionEval {
    fn default() -> Self {
        Self {
            goal: None,
            phase: String::new(),
            atom: wf_proto::TaskAtomKind::default(),
            interact_gate: InteractGate::None,
            cursor_mode: wf_proto::CursorMode::Relative3DCamera,
            ui_modal: wf_proto::UiModalState::None,
            interact_stop: None,
            combat_stop: None,
            flags: TypedMissionFlags::default(),
            reset_local_stop_gates: false,
        }
    }
}

struct ExportWorldJob {
    player: [f32; 3],
    matrix: [f32; 16],
    phase: String,
    tile_id: Option<String>,
    stop: Option<[f32; 3]>,
}

#[allow(clippy::too_many_arguments)]
fn evaluate_live_mission(
    snap: &crate::Snapshot,
    player: [f32; 3],
    director: &mut MissionDirector,
    cfg: &TasConfig,
    world_id: usize,
    now_s: f64,
    topology: wf_proto::WorldTopology,
    cap_snap: &wf_proto::CapabilitySnapshot,
    ee_state: &crate::runtime::eelog::EeLogState,
    modal_interact_latched: bool,
) -> LiveMissionEval {
    if cfg.director_enabled {
        // Gate `ConsoleHack` and `HubBountyBoard` behind `<= 1.5 m` + `[X]` interact latch so the bot
        // walks up to `<= 1.5 m` and presses `[X]` BEFORE entering 2D `P0 UiModalAndMinigame`!
        let near_cipher = modal_interact_latched
            .then(|| {
                snap.objects
                    .iter()
                    .filter(|o| {
                        (o.kind.contains("Cipher")
                            || o.hierarchy.iter().any(|h| h.contains("CipherAction")))
                            && d3(player, o.pos) <= 1.65
                    })
                    .min_by(|a, b| d3(player, a.pos).total_cmp(&d3(player, b.pos)))
            })
            .flatten();

        let in_hub = snap.objects.iter().any(|o| {
            o.kind.contains("BountyBoard")
                || o.kind.contains("HubGate")
                || o.hierarchy.iter().any(|h| h.contains("ConversationAction"))
        }) && !snap
            .objects
            .iter()
            .any(|o| o.categories.iter().any(|c| c == "enemies"));

        let near_hub_npc = in_hub
            && modal_interact_latched
            && snap.objects.iter().any(|o| {
                (o.kind.contains("BountyBoard")
                    || o.hierarchy.iter().any(|h| h.contains("ConversationAction")))
                    && d3(player, o.pos) <= 2.2
            });

        let ui_modal = if ee_state.endless_prompt_open {
            wf_proto::UiModalState::EndlessVote {
                completed_rotations: ee_state.completed_rotations,
            }
        } else if let Some(co) = near_cipher {
            let faction = wf_mem::capability_reader::classify_hack_faction(&co.hierarchy);
            wf_proto::UiModalState::ConsoleHack {
                faction,
                ciphers_blocked: faction == wf_proto::HackFaction::Narmer,
            }
        } else if near_hub_npc && cfg.director_cfg.auto_accept_hub_bounty {
            wf_proto::UiModalState::HubBountyBoard {
                bounty_tier: cfg.director_cfg.bounty_tier,
            }
        } else {
            wf_proto::UiModalState::None
        };

        let hud_wp_live = wf_mem::latest_hud_waypoint();
        let extraction_unlocked = hud_wp_live
            .as_ref()
            .is_some_and(|w| w.kind == wf_proto::HudWaypointKind::Extraction)
            || snap.objects.iter().any(|o| {
                o.kind == "NewExtractionMarker"
                    || o.categories.iter().any(|c| c == "extraction_unlocked")
                    || (o.categories.iter().any(|c| c == "objectives")
                        && (o.kind == "ExitMarkerInfo" || o.categories.iter().any(|c| c == "exit_pad")))
            });

        let entities: Vec<SensedEntity> = snap
            .objects
            .iter()
            .map(|o| SensedEntity {
                pos: o.pos,
                kind: o.kind.clone(),
                hierarchy: o.hierarchy.clone(),
                categories: o.categories.clone(),
            })
            .collect();

        let obs = DirectorObservation {
            level_id: world_id as u64,
            now_s,
            player_pos: player,
            topology,
            in_hub,
            ui_modal,
            carrying: infer_carry_kind(&snap.objects, player, cap_snap.carrying_item),
            carrying_item: cap_snap.carrying_item,
            completed_rotations: ee_state.completed_rotations,
            life_support_pct: None,
            bounty_stage: ee_state.bounty_stage as u8,
            bounty_stages_total: ee_state.bounty_total_stages.unwrap_or(5) as u8,
            bounty_completed: ee_state
                .bounty_total_stages
                .is_some_and(|tot| tot > 0 && ee_state.bounty_stage >= tot),
            extraction_unlocked,
            lotus_plan_changed_to_exterminate: false,
            cipher_charges_available: true,
            hud_waypoint: wf_mem::latest_hud_waypoint().map(|w| w.pos),
            entities,
        };

        let dec = director.evaluate(&obs, &cfg.director_cfg);
        if dec.directive.goal_pos.is_some()
            || dec.directive.atom == wf_proto::TaskAtomKind::UiModalAndMinigame
        {
            // Only engage `[X]` `interact_gate` when actually within `interact_radius_m` and same floor;
            // outside that radius keep `InteractGate::None` so the bot sprints/parkours at full speed
            // to downed Capture targets / consoles instead of halting 30 m away!
            let active_gate = match (dec.interact_gate, dec.directive.goal_pos, dec.directive.interact_radius_m) {
                (InteractGate::None, _, _) => InteractGate::None,
                (gate, Some(gp), Some(r)) => {
                    let dxz_m = (player[0] - gp[0]).hypot(player[2] - gp[2]);
                    let dy_m = (player[1] - gp[1]).abs();
                    if dxz_m <= r && dy_m <= 2.2 {
                        gate
                    } else {
                        InteractGate::None
                    }
                }
                (gate, _, _) => gate,
            };
            return LiveMissionEval {
                goal: dec.directive.goal_pos,
                phase: dec.directive.phase_label,
                atom: dec.directive.atom,
                interact_gate: active_gate,
                cursor_mode: dec.cursor_mode,
                ui_modal: dec.directive.ui_modal,
                interact_stop: dec.interact_stop,
                combat_stop: dec.combat_stop,
                flags: dec.flags,
                reset_local_stop_gates: dec.reset_local_stop_gates,
            };
        }
    }

    LiveMissionEval::default()
}

fn collect_combat_candidates(
    objects: &[Object],
    cap_vel: [f32; 3],
    atom: wf_proto::TaskAtomKind,
    flags: &TypedMissionFlags,
    interact_gate: InteractGate,
) -> Vec<CombatCandidate> {
    let suppress_combat = atom == wf_proto::TaskAtomKind::Extract
        || atom == wf_proto::TaskAtomKind::InteractObjective
        || interact_gate == InteractGate::CaptureTarget;
    let is_exterminate = flags.objective_exterminate;
    let is_capture_chase =
        atom == wf_proto::TaskAtomKind::ChaseKill && flags.suppress_side_combat;
    let suppress_side_combat = flags.suppress_side_combat;

    // Match the live CaptureTarget NPC near `CaptureTargetObjectiveMarker` for accurate head aiming.
    let cap_marker = (!suppress_combat)
        .then(|| objects.iter().find(|o| o.kind == "CaptureTargetObjectiveMarker"))
        .flatten();
    let matched_cap_idx = cap_marker.and_then(|cm| {
        objects
            .iter()
            .enumerate()
            .filter(|(_, o)| o.categories.iter().any(|c| c == "enemies"))
            .filter(|(_, o)| d3(o.pos, cm.pos) < 4.5)
            .min_by(|(_, a), (_, b)| d3(a.pos, cm.pos).total_cmp(&d3(b.pos, cm.pos)))
            .map(|(idx, _)| idx)
    });

    let mut out = Vec::new();
    for (idx, o) in objects.iter().enumerate() {
        let kind = if o.kind.contains("Grate") || o.kind.contains("Hatch") {
            TargetKind::DestructibleGrate
        } else if suppress_combat {
            continue;
        } else if matched_cap_idx == Some(idx) {
            TargetKind::CaptureTarget
        } else if o.kind.contains("CaptureTarget")
            || o.hierarchy.iter().any(|h| h.contains("CaptureTarget"))
        {
            if matched_cap_idx.is_some()
                || o.kind == "CaptureTargetObjectiveNoKillMarker"
                || o.hierarchy.iter().any(|h| h == "CaptureTargetObjectiveNoKillMarker")
            {
                continue;
            }
            TargetKind::CaptureTarget
        } else if o.categories.iter().any(|c| c == "enemies") {
            // During Capture chase or `suppress_side_combat`, never waste camera flicks on trash mobs.
            if is_capture_chase || (suppress_side_combat && !is_exterminate) {
                continue;
            }
            TargetKind::HostileEnemy { is_objective: is_exterminate }
        } else {
            continue;
        };
        out.push(CombatCandidate {
            id: idx as u64,
            kind,
            pos: o.pos,
            head: o.head,
            vel: if kind == TargetKind::CaptureTarget { cap_vel } else { [0.0; 3] },
            alive: true,
        });
    }
    out
}

/// Собирает живые динамические цели кадра (`LotusNpcAvatar`, враги, цели захвата, маркеры, решётки) для `wf-replay`.
fn collect_dynamic_targets(objects: &[Object], player: [f32; 3]) -> Vec<replay::DynamicTarget> {
    use replay::{DynamicTarget, DynamicTargetKind};

    let cap_marker = objects.iter().find(|o| o.kind == "CaptureTargetObjectiveMarker");
    let matched_cap_idx = cap_marker.and_then(|cm| {
        objects
            .iter()
            .enumerate()
            .filter(|(_, o)| o.categories.iter().any(|c| c == "enemies"))
            .filter(|(_, o)| d3(o.pos, cm.pos) < 4.5)
            .min_by(|(_, a), (_, b)| d3(a.pos, cm.pos).total_cmp(&d3(b.pos, cm.pos)))
            .map(|(idx, _)| idx)
    });

    let mut items: Vec<(f32, DynamicTarget)> = Vec::new();
    for (idx, o) in objects.iter().enumerate() {
        let is_lotus_npc = o.hierarchy.iter().any(|h| h == "LotusNpcAvatar");
        let is_companion = o.hierarchy.iter().any(|h| {
            matches!(
                h.as_str(),
                "PetAvatar" | "LotusSentinelAvatar" | "LotusRoboPetAvatar" | "MotorcycleAvatar" | "Orbiter"
            )
        });
        let kind = if matched_cap_idx == Some(idx)
            || o.kind.contains("CaptureTarget")
            || o.hierarchy.iter().any(|h| h.contains("CaptureTarget"))
        {
            DynamicTargetKind::CaptureTarget
        } else if o.categories.iter().any(|c| c == "enemies") {
            DynamicTargetKind::Enemy
        } else if is_lotus_npc && !is_companion {
            DynamicTargetKind::Npc
        } else if o.categories.iter().any(|c| c == "objectives") && o.kind != "ExitMarkerInfo" {
            DynamicTargetKind::Objective
        } else if o.kind.contains("Grate") || o.kind.contains("Hatch") {
            DynamicTargetKind::Destructible
        } else {
            continue;
        };
        items.push((
            d3(player, o.pos),
            DynamicTarget {
                pos: o.pos,
                head: o.head,
                kind,
                name: o.kind.clone(),
            },
        ));
    }
    items.sort_by(|a, b| a.0.total_cmp(&b.0));
    items.into_iter().take(64).map(|(_, t)| t).collect()
}

fn map_weapon_state(w: vitals::WeaponState) -> WeaponState {
    let active_slot = match w.active_slot {
        vitals::WeaponSlot::Primary | vitals::WeaponSlot::Unknown(_) => WeaponSlot::Primary,
        vitals::WeaponSlot::Secondary => WeaponSlot::Secondary,
        vitals::WeaponSlot::Melee => WeaponSlot::Melee,
    };
    WeaponState {
        active_slot,
        ammo_in_clip: w.ammo_in_clip.map_or(30, u32::from),
        clip_size: w.clip_size.map_or(30, u32::from),
        reserve_ammo: w.reserve_ammo.map_or(120, u32::from),
    }
}

fn build_scene_dump(
    player: [f32; 3],
    matrix: [f32; 16],
    phase: &str,
    tile_id: Option<String>,
    stop: Option<[f32; 3]>,
    route_pts: Vec<[f32; 3]>,
) -> Option<SceneDump> {
    let coll = router::COLLISION.read().unwrap().clone()?;
    let view = router::GEOM.read().unwrap().clone();
    let visual = router::VISUAL_STATIC.read().unwrap().clone();
    let dynamics = router::DYNAMIC_OBSTACLES.read().unwrap().clone();
    Some(SceneDump {
        name: "warframe-tas".to_owned(),
        sector_id: tile_id,
        incident_kind: None,
        ts_ms: replay::now_unix_ms(),
        player,
        matrix,
        phase: phase.to_owned(),
        collision: Some(coll.export_snap()),
        view: view.as_deref().map(|g| g.export_snap()),
        visual: visual.as_deref().cloned(),
        route_pts: route_pts.clone(),
        route_jumps: vec![false; route_pts.len()],
        stop,
        trace_samples: Vec::new(),
        dynamic_obstacles: dynamics,
        interactive_barriers: Vec::new(),
    })
}

const POST_ESCAPE_SUPPRESS_WINDOW: Duration = Duration::from_millis(600);

#[inline]
fn allow_transference_queue(
    allow_operator: bool,
    in_operator: bool,
    require_in_operator: bool,
) -> bool {
    allow_operator && (!require_in_operator || in_operator)
}

#[inline]
fn should_suppress_ballistic_impulse(
    close_capture_combat: bool,
    last_close_combat_at: Option<Instant>,
    last_escape_at: Option<Instant>,
    now: Instant,
) -> bool {
    let post_combat_settle = last_close_combat_at
        .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(350));
    let post_escape_settle = last_escape_at
        .is_some_and(|t| now.saturating_duration_since(t) < POST_ESCAPE_SUPPRESS_WINDOW);
    close_capture_combat || post_combat_settle || post_escape_settle
}

fn apply_guard_action_policy(
    action: TasAction,
    move_dir: [f32; 3],
    guard_release_all: bool,
    guard_sprint_only: bool,
    _in_operator: bool,
    allow_operator: bool,
) -> Option<TasAction> {
    if guard_release_all
        || (matches!(action, TasAction::TransferenceToggle) && !allow_operator)
    {
        return None;
    }
    if guard_sprint_only
        && matches!(
            action,
            TasAction::BulletJump { .. }
                | TasAction::GroundRoll { .. }
                | TasAction::AirRoll { .. }
                | TasAction::GlideRoll { .. }
                | TasAction::Slide { .. }
        )
    {
        let len = move_dir[0].hypot(move_dir[2]);
        let dir = if len > 1e-4 {
            [move_dir[0] / len, move_dir[2] / len]
        } else {
            [0.0, 1.0]
        };
        return Some(TasAction::Sprint { dir });
    }
    Some(action)
}

fn update_action_counters(c: &mut WalkCounters, prev: Option<u8>, act: TasAction) {
    let k = act.kind_id();
    if prev == Some(k) {
        return;
    }
    match act {
        TasAction::BulletJump { .. } => c.bullet_jumps += 1,
        TasAction::DoubleJump { .. } | TasAction::BrakeDoubleJump => c.double_jumps += 1,
        TasAction::AirRoll { .. } | TasAction::GlideRoll { .. } => c.air_rolls += 1,
        TasAction::GroundRoll { .. } => c.ground_rolls += 1,
        TasAction::WallHop { .. } => c.jumps += 1,
        TasAction::VoidSling { .. } => c.void_slings += 1,
        TasAction::AbilityCast(_) => c.speed_buffs += 1,
        _ => {}
    }
}

// ── Thread startup ───────────────────────────────────────────────────────────────────────────────

pub struct EngineHandles {
    arbiter: std::thread::JoinHandle<()>,
    planner: std::thread::JoinHandle<()>,
}

impl EngineHandles {
    pub fn join(self) {
        let _ = self.planner.join();
        let _ = self.arbiter.join();
    }
}

pub fn start(shared: Arc<RwLock<Shared>>) -> EngineHandles {
    SHUTDOWN.store(false, Ordering::Release);
    let arbiter = start_arbiter_thread(shared.clone());
    let planner = start_planner_thread(shared);
    EngineHandles { arbiter, planner }
}

fn start_arbiter_thread(shared: Arc<RwLock<Shared>>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut arbiter = TasInputArbiter::new();
        let mut last_matrix_bits: Option<[u32; 16]> = None;
        let mut matrix_seq: u64 = 0;
        let mut last_tap_id: u64 = 0;
        let mut active_tap: Option<(u16, Instant)> = None;
        let mut last_lease_owner = InputLeaseOwner::None;
        let mut modal_lease_started: Option<Instant> = None;
        const MAX_MODAL_LEASE: Duration = Duration::from_millis(15_000);
        let t0 = Instant::now();

        loop {
            if SHUTDOWN.load(Ordering::Acquire) {
                arbiter.sequencer.clear();
                arbiter.flick_state = FlickState::Idle;
                arbiter.reset_camera_state();
                if let Ok(mut lease) = global_input_lease().lock() {
                    lease.release(last_lease_owner);
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(4));

            if RELEASE_REQUESTED.swap(false, Ordering::AcqRel) {
                PENDING_TRANSFERENCE.store(false, Ordering::Release);
                arbiter.sequencer.clear();
                arbiter.flick_state = FlickState::Idle;
                arbiter.reset_camera_state();
                if let Ok(mut lease) = global_input_lease().lock() {
                    lease.release(last_lease_owner);
                }
                last_lease_owner = InputLeaseOwner::None;
                modal_lease_started = None;
            }

            let snap = shared.read().unwrap().snapshot.clone();
            let dir = directive_slot().load();

            let Some(snap) = snap else {
                arbiter.reset_camera_state();
                if last_lease_owner != InputLeaseOwner::None {
                    if let Ok(mut lease) = global_input_lease().lock() {
                        lease.release(last_lease_owner);
                    }
                    last_lease_owner = InputLeaseOwner::None;
                }
                modal_lease_started = None;
                continue;
            };
            if !dir.active {
                arbiter.reset_camera_state();
                if last_lease_owner != InputLeaseOwner::None {
                    if let Ok(mut lease) = global_input_lease().lock() {
                        lease.release(last_lease_owner);
                    }
                    last_lease_owner = InputLeaseOwner::None;
                }
                modal_lease_started = None;
                continue;
            }
            if snap.hidden || !aim::game_focused(snap.pid) {
                arbiter.reset_camera_state();
                if let Ok(mut lease) = global_input_lease().lock() {
                    lease.abort_focus_guard(Duration::from_millis(250));
                }
                last_lease_owner = InputLeaseOwner::None;
                modal_lease_started = None;
                continue;
            }

            let matrix = LIVE.read().unwrap().unwrap_or(snap.matrix);
            let bits = matrix.map(f32::to_bits);
            if last_matrix_bits != Some(bits) {
                last_matrix_bits = Some(bits);
                matrix_seq = matrix_seq.wrapping_add(1);
            }

            let player_pos = LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
            let vit = *LIVE_VITALS.read().unwrap();
            let hp = if vit.dead == Some(true) {
                0.0
            } else {
                vit.hp.map_or(100.0, |h| h as f32)
            };
            let grounded = TELEMETRY.read().unwrap().grounded;

            let allow_operator = dir.allow_operator;
            arbiter.set_allow_operator(allow_operator);
            let action_for_tick = if dir.interact_gate == InteractGate::None
                && PENDING_TRANSFERENCE.swap(false, Ordering::AcqRel)
                && allow_operator
            {
                Some(TasAction::TransferenceToggle)
            } else {
                dir.action
            };
            let tick_in = ArbiterTickInput {
                now_ms: t0.elapsed().as_millis() as u64,
                matrix_seq,
                camera_matrix: matrix,
                player_pos,
                grounded,
                in_operator: snap.in_operator && allow_operator,
                hp,
                action: action_for_tick,
                move_dir: dir.move_dir,
                next_impulse_in_ms: dir.next_impulse_in_ms,
                combat: dir.combat,
                interact_gate: dir.interact_gate,
            };

            arbiter.hold_ability_scan = dir.hold_ability_scan;
            let lease_owner = if dir.cursor_mode != wf_proto::CursorMode::Relative3DCamera {
                InputLeaseOwner::UiModalOrConsole
            } else if dir.interact_gate == InteractGate::ReviveDowned {
                InputLeaseOwner::Revive
            } else {
                InputLeaseOwner::Gameplay
            };

            let (mut frame, ui_step) = arbiter.step_cursor_mode(&tick_in, dir.cursor_mode);
            if dir.cursor_mode == wf_proto::CursorMode::Relative3DCamera
                && frame.telemetry.camera_owner == CameraOwner::CombatFreeFrame
            {
                if !dir.allow_combat_aim {
                    frame.mouse_dx = 0;
                    frame.mouse_dy = 0;
                }
                if !dir.allow_combat_fire {
                    frame.lmb = false;
                }
            }
            if dir.tap_id != 0 && dir.tap_id != last_tap_id {
                last_tap_id = dir.tap_id;
                if let Some(scan) = dir.one_shot_scan {
                    active_tap = Some((scan, Instant::now() + Duration::from_millis(65)));
                }
            }
            if let Some((scan, until)) = active_tap {
                if Instant::now() < until {
                    if !frame.keys_down.contains(&scan) {
                        frame.keys_down.push(scan);
                    }
                } else {
                    active_tap = None;
                }
            }
            *ARBITER_TEL.write().unwrap() = frame.telemetry;
            HOLDING_ASCEND.store(
                frame.is_down(wf_autopilot::tas_arbiter::SCAN_SPACE),
                Ordering::Relaxed,
            );

            let modal_timed_out = if lease_owner == InputLeaseOwner::UiModalOrConsole {
                let started = *modal_lease_started.get_or_insert_with(Instant::now);
                started.elapsed() >= MAX_MODAL_LEASE
            } else {
                modal_lease_started = None;
                false
            };

            let current_lease = if let Ok(mut lease) = global_input_lease().lock() {
                if modal_timed_out {
                    if last_lease_owner == InputLeaseOwner::UiModalOrConsole {
                        lease.release(InputLeaseOwner::UiModalOrConsole);
                        last_lease_owner = InputLeaseOwner::None;
                    }
                } else {
                    if last_lease_owner != InputLeaseOwner::None && last_lease_owner != lease_owner {
                        lease.release(last_lease_owner);
                    }
                    if lease.acquire(lease_owner, Duration::from_millis(250)) {
                        last_lease_owner = lease_owner;
                        if let Some([nx, ny]) = ui_step.ui_norm_pos {
                            let w = (snap.rect[2] - snap.rect[0]).max(1) as f32;
                            let h = (snap.rect[3] - snap.rect[1]).max(1) as f32;
                            let sx = snap.rect[0] + (nx.clamp(0.0, 1.0) * w).round() as i32;
                            let sy = snap.rect[1] + (ny.clamp(0.0, 1.0) * h).round() as i32;
                            let _ = lease.set_cursor_pos(lease_owner, sx, sy);
                        }
                        let _ = lease.apply_frame(
                            lease_owner,
                            &frame.keys_down,
                            frame.mouse_dx,
                            frame.mouse_dy,
                            frame.lmb,
                            frame.rmb,
                        );
                    }
                }
                lease.current_owner()
            } else {
                InputLeaseOwner::None
            };

            // Update WASD+Shift indicator for GUI/state.
            let wasd_shift = [
                frame.is_down(wf_autopilot::tas_arbiter::SCAN_W),
                frame.is_down(wf_autopilot::tas_arbiter::SCAN_A),
                frame.is_down(wf_autopilot::tas_arbiter::SCAN_S),
                frame.is_down(wf_autopilot::tas_arbiter::SCAN_D),
                frame.is_down(wf_autopilot::tas_arbiter::SCAN_SHIFT),
            ];
            if let Ok(mut t) = TELEMETRY.write() {
                t.keys_wasd_shift = wasd_shift;
                t.camera_owner = frame.telemetry.camera_owner;
                t.flick_state = frame.telemetry.flick_state;
                t.px_per_rad_x = frame.telemetry.px_per_rad_x;
                t.px_per_rad_y = frame.telemetry.px_per_rad_y;
                t.frame_dt_ms = frame.telemetry.frame_dt_ms;
                t.input_lease = current_lease;
            }
        }
    })
}

fn start_planner_thread(shared: Arc<RwLock<Shared>>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        // Require 1.2 s (24 ticks @ 20 Hz) to accept a 180 deg HUD waypoint back-flip during live
        // runs so Orokin two-door rooms never ping-pong the bot back and forth across the midline.
        planner.hud_waypoint.cfg.back_flip_confirm_ticks = 24;
        let mut portal_passthrough = wf_autopilot::PortalPassthrough::new();
        let mut director = MissionDirector::default();
        let mut hack_ctrl = ConsoleHackingWorker::new();
        let guards = GuardOrchestrator::with_default_guards();
        let mut loco_coord = LocomotionCoordinator::new();
        let mut modal_worker = ModalVisionWorker::start_live(DEFAULT_POLL_HZ);
        let mut navmesh_worker: Option<crate::runtime::NavMeshWorker<crate::runtime::IndoorNavMeshDriver>> = None;
        let mut last_navmesh_geom_ptr: usize = 0;
        let mut last_close_combat_at: Option<Instant> = None;
        let mut last_escape_at: Option<Instant> = None;
        let mut modal_incident_logged = false;
        let keybinds = std::fs::read_to_string("config/keybinds.toml")
            .map(|s| wf_proto::KeybindsConfig::parse_toml_subset(&s))
            .unwrap_or_default();

        let mut prev_escape_active = false;

        // Dedicated non-blocking SPSC/MPSC `AsyncReplayWriter` (#60): 0 filesystem I/O in control loop!
        let async_replay = AsyncReplayWriter::new(replay::replays_root());
        let replay_tx = async_replay.sender();
        let mut active_run_id: Option<(String, String)> = None;

        // Background worker for `SceneDump` (`export_snap`): guarantees 0 mesh clones and 0 `std::fs`
        // calls inside the 20 Hz planner loop!
        let (world_io_tx, world_io_rx) = std::sync::mpsc::sync_channel::<ExportWorldJob>(16);
        {
            let replay_tx_bg = replay_tx.clone();
            std::thread::spawn(move || {
                while let Ok(job) = world_io_rx.recv() {
                    if let Some(dump) = build_scene_dump(
                        job.player,
                        job.matrix,
                        &job.phase,
                        job.tile_id,
                        job.stop,
                        Vec::new(),
                    ) {
                        let _ = replay_tx_bg.push_world(dump);
                    }
                }
            });
        }

        let mut prev_pos: Option<[f32; 3]> = None;
        let mut prev_t = Instant::now();
        let mut prev_action_kind: Option<u8> = None;
        let mut last_cfg_profile = MovementProfile::UniversalParkour;

        let mut run_started: Option<Instant> = None;
        let mut speed_sum = 0.0f64;
        let mut speed_cnt = 0u64;
        let mut max_speed = 0.0f32;
        let mut last_world_coll_ptr: usize = 0;
        let mut modal_interact_until: Option<Instant> = None;
        let mut cached_topology = wf_proto::WorldTopology::Indoor;
        let mut cached_topology_coll_ptr: usize = 0;
        let mut next_tap_id: u64 = 1;
        let mut last_one_shot_key: Option<String> = None;
        let mut one_shot_cd_s: f32 = 0.0;
        let mut desync_observer = DesyncObserver::default();
        let mut tracked_mode = MoveMode::ParkourGround;
        let mut buff_remaining_s = 0.0f32;
        let mut persisted_agent = AgentState::default();
        let mut last_impulse_at = Instant::now();
        let mut last_bj_plan_at: Option<Instant> = None;
        let mut last_air_roll_cmd_at: Option<Instant> = None;
        let mut last_void_sling_cmd_at: Option<Instant> = None;
        let mut air_roll_retried: bool = false;
        let mut prev_directive_kind: Option<u8> = None;
        let mut airborne_since_s: f32 = 0.0;
        let mut last_upward_cmd_at = Instant::now();
        let mut updraft_sustained_s = 0.0f32;
        let mut updraft_blocks: Vec<(wf_spatial::physx::DynamicObstacle, Instant)> = Vec::new();
        let mut still_ticks: u32 = 0;
        let mut zero_speed_s: f32 = 0.0;
        let mut smoothed_move_dir: Option<[f32; 3]> = None;
        let mut prev_cam_fwd: Option<[f32; 3]> = None;
        let mut prev_cam_vel: f32 = 0.0;
        let mut prev_cap_pos: Option<[f32; 3]> = None;
        let mut cap_vel_ema: [f32; 3] = [0.0; 3];
        let mut cap_interact_s: f32 = 0.0;
        let mut op_dry_sling_s: f32 = 0.0;
        let mut op_no_burst_s: f32 = 0.0;
        let mut op_elapsed_s: f32 = 0.0;
        let mut op_in_burst: bool = false;
        let mut since_sling_s: f32 = 5.0;
        let mut prev_urgent_exit_op: bool = false;
        let mut prev_in_operator: bool = false;
        let mut hud_missing_s: f32 = 0.0;
        let planner_t0 = Instant::now();
        let mut detached_since: Option<Instant> = None;
        let mut last_route_gen: u64 = u64::MAX;
        let mut last_route_phase: String = String::new();
        let mut prev_eval_atom: Option<wf_proto::TaskAtomKind> = None;
        let mut seen_phases: Vec<String> = Vec::new();
        let mut cached_macro_route: Vec<[f32; 3]> = Vec::new();
        let mut cached_macro_jumps: Vec<bool> = Vec::new();
        let mut last_drop_pos: Option<[f32; 3]> = None;
        let mut next_tick_at = Instant::now();

        loop {
            if SHUTDOWN.load(Ordering::Acquire) {
                if let Some((id, path_str)) = active_run_id.take() {
                    let mission = RUN_MISSION.lock().unwrap().clone();
                    let phase_refs: Vec<&str> = seen_phases.iter().map(|s| s.as_str()).collect();
                    let avg_spd = (speed_sum / speed_cnt.max(1) as f64) as f32;
                    let anom = replay::is_anomaly_run("shutdown", &phase_refs);
                    let _ = replay_tx.try_send(ReplayEvent::FinishRun {
                        stop_reason: "shutdown".to_owned(),
                        ctx: replay::FinishContext {
                            mission,
                            anomaly: Some(anom),
                            avg_speed: avg_spd,
                            ..Default::default()
                        },
                    });
                    if let Ok(mut t) = TELEMETRY.write() {
                        t.last_replay_path = Some(path_str);
                        t.last_replay_id = Some(id);
                        t.active_replay_id = None;
                    }
                }
                directive_slot().store(PlannerDirective::default());
                modal_worker.stop();
                let _ = async_replay.shutdown();
                break;
            }
            // True 20 Hz (50 ms) Movement Core planner cadence (ADR-0016); TasInputArbiter stays at 250 Hz.
            let now_pace = Instant::now();
            if next_tick_at > now_pace {
                std::thread::sleep(next_tick_at - now_pace);
                next_tick_at += Duration::from_millis(50);
            } else {
                next_tick_at = now_pace + Duration::from_millis(50);
            }

            let cfg = CONFIG.lock().unwrap().clone();

            if last_cfg_profile != cfg.profile {
                last_cfg_profile = cfg.profile;
                planner.profile = cfg.profile;
                planner.invalidate_air_field();
                desync_observer.reset();
                tracked_mode = MoveMode::ParkourGround;
                persisted_agent.mode = MoveMode::ParkourGround;
                buff_remaining_s = 0.0;
                smoothed_move_dir = None;
            }
            planner.physics.abilities = cfg.abilities;
            planner.capability_model.set_policy(cfg.locomotion);
            // Sync live-tuned MPC hyperparameters while preserving per-tick dynamic gates.
            let prev_interact_stop = planner.mpc_cfg.interact_stop;
            let prev_combat_stop = planner.mpc_cfg.combat_stop;
            let prev_suppress_impulse = planner.mpc_cfg.suppress_ballistic_impulse;
            planner.mpc_cfg = cfg.mpc_cfg;
            planner.mpc_cfg.interact_stop = prev_interact_stop;
            planner.mpc_cfg.combat_stop = prev_combat_stop;
            planner.mpc_cfg.suppress_ballistic_impulse = prev_suppress_impulse;
            planner.mpc_cfg.allow_melee_slam = cfg.loadout.allow_melee || cfg.mpc_cfg.allow_melee_slam;

            let snap = shared.read().unwrap().snapshot.clone();
            let Some(mut snap) = snap else {
                // If run was explicitly stopped (`!cfg.on`, e.g. mission_complete extraction cutscene),
                // finalize immediately even while `snap` is None; otherwise keep a 10 s Attach Gap grace window.
                if active_run_id.is_some() {
                    let since = *detached_since.get_or_insert_with(Instant::now);
                    if !cfg.on || since.elapsed() >= Duration::from_secs(10) {
                        if let Some((id, path_str)) = active_run_id.take() {
                            let mission = RUN_MISSION.lock().unwrap().clone();
                            let reason = if !cfg.on { "stopped" } else { "detached" };
                            let phase_refs: Vec<&str> = seen_phases.iter().map(|s| s.as_str()).collect();
                            let avg_spd = (speed_sum / speed_cnt.max(1) as f64) as f32;
                            let anom = replay::is_anomaly_run(reason, &phase_refs);
                            let _ = replay_tx.try_send(ReplayEvent::FinishRun {
                                stop_reason: reason.to_owned(),
                                ctx: replay::FinishContext {
                                    mission,
                                    anomaly: Some(anom),
                                    avg_speed: avg_spd,
                                    ..Default::default()
                                },
                            });
                            if let Ok(mut t) = TELEMETRY.write() {
                                t.last_replay_path = Some(path_str);
                                t.last_replay_id = Some(id);
                                t.active_replay_id = None;
                            }
                        }
                        if !cfg.on {
                            seen_phases.clear();
                            last_route_gen = u64::MAX;
                            last_route_phase.clear();
                            cached_macro_route.clear();
                            director.barriers_mut().clear_session_pits();
                            last_drop_pos = None;
                            still_ticks = 0;
                            zero_speed_s = 0.0;
                            run_started = None;
                            speed_sum = 0.0;
                            speed_cnt = 0;
                            max_speed = 0.0;
                        }
                        detached_since = None;
                    }
                }
                directive_slot().store(PlannerDirective::default());
                continue;
            };
            detached_since = None;
            // When Operator is disabled by Locomotion Policy, ignore heuristic `in_operator`
            // flickers from `wf_mem` so the planner never enters `MoveMode::OperatorSling` or
            // stalls in a blocked `TasAction::TransferenceToggle` loop.
            if !cfg.locomotion.allow_operator {
                snap.in_operator = false;
            }

            let now = Instant::now();
            let dt = now.duration_since(prev_t).as_secs_f32().clamp(0.004, 0.2);
            prev_t = now;
            one_shot_cd_s = (one_shot_cd_s - dt).max(0.0);

            let player = LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
            let matrix = LIVE.read().unwrap().unwrap_or(snap.matrix);
            let prev_player_pos = prev_pos;
            let vel = if snap.in_operator != prev_in_operator {
                // Avatar swap (Warframe <-> Operator) shifts root height by ~1.5 m in 1 tick;
                // zero derived velocity so it never triggers a fake `-30 m/s` LandingCancel.
                [0.0; 3]
            } else if let Some(pp) = prev_pos {
                let raw = [(player[0] - pp[0]) / dt, (player[1] - pp[1]) / dt, (player[2] - pp[2]) / dt];
                if raw[0].hypot(raw[2]) < 120.0 && raw[1].abs() < 120.0 {
                    raw
                } else {
                    [0.0; 3]
                }
            } else {
                [0.0; 3]
            };
            prev_pos = Some(player);
            let cur_speed = (vel[0] * vel[0] + vel[1] * vel[1] + vel[2] * vel[2]).sqrt();

            let coll = router::COLLISION.read().unwrap().clone();
            let sight = router::GEOM.read().unwrap().clone();
            let mut dynamics = router::DYNAMIC_OBSTACLES.read().unwrap().clone();

            if vel[1].abs() < 0.25 && tracked_mode != MoveMode::Flight3D {
                still_ticks = still_ticks.saturating_add(1);
            } else {
                still_ticks = 0;
            }
            // Sustained near-zero vertical velocity (`|vy| < 0.25 m/s` for >= 6 ticks / 300 ms,
            // or stationary for >= 2 ticks) is physically impossible in free-fall under 19.6 m/s^2
            // gravity — treat grates, railings, elevators, and wind-cushion vents as grounded so
            // `BulletJump` / `air_jumps` unlock instead of trapping the agent in `airborne_no_bj`.
            let grounded = if (still_ticks >= 2 && cur_speed < 0.35) || still_ticks >= 6 {
                true
            } else {
                coll.as_deref().map_or(vel[1].abs() < 0.8, |g| {
                    if vel[1].abs() >= 2.5 {
                        return false;
                    }
                    const OFFSETS: [[f32; 2]; 5] = [[0.0, 0.0], [0.28, 0.0], [-0.28, 0.0], [0.0, 0.28], [0.0, -0.28]];
                    OFFSETS.iter().any(|&[ox, oz]| {
                        let a = [player[0] + ox, player[1] + 0.45, player[2] + oz];
                        let b = [player[0] + ox, player[1] - 0.55, player[2] + oz];
                        g.raycast(a, b).is_some()
                    })
                })
            };

            let tile_id = sector_id_for_pos(player);
            let vit = *LIVE_VITALS.read().unwrap();
            let frame_energy = vit.energy.unwrap_or(150.0);
            // Read live `PowerSuit` & vehicle capabilities sensed by `wf_mem::reader` (#64)!
            let mut cap_snap = wf_mem::capability_reader::latest_capabilities();
            let obj_cap = wf_mem::capability_reader::sense_capabilities_from_snapshot(&snap, frame_energy);
            if cap_snap.frame == wf_proto::FrameKind::Generic && obj_cap.frame != wf_proto::FrameKind::Generic {
                cap_snap.frame = obj_cap.frame;
            }
            if snap.in_operator {
                cap_snap.vehicle = wf_proto::VehicleKind::Operator;
            } else if cap_snap.vehicle == wf_proto::VehicleKind::Operator {
                cap_snap.vehicle = if obj_cap.vehicle == wf_proto::VehicleKind::Operator {
                    wf_proto::VehicleKind::None
                } else {
                    obj_cap.vehicle
                };
            }
            cap_snap.carrying_item |= obj_cap.carrying_item;
            cap_snap.nullified |= obj_cap.nullified;
            cap_snap.frame_energy = frame_energy;
            cap_snap.operator_energy = persisted_agent.sling_energy;
            cap_snap.speed_buff_remaining_s = buff_remaining_s;

            let coll_ptr = coll.as_ref().map_or(0, |a| Arc::as_ptr(a) as usize);
            if coll_ptr != cached_topology_coll_ptr {
                cached_topology = coll.as_deref().map_or(
                    wf_proto::WorldTopology::Indoor,
                    wf_spatial::landscape::detect_world_topology,
                );
                cached_topology_coll_ptr = coll_ptr;
                updraft_blocks.clear();
                director.barriers_mut().clear_session_pits();
                last_drop_pos = None;
                planner.invalidate_air_field();
            }
            let topology = cached_topology;
            let ee_state = crate::runtime::eelog::latest_state();
            let modal_latched = modal_interact_until.is_some_and(|until| now < until);
            let eval = evaluate_live_mission(
                &snap,
                player,
                &mut director,
                &cfg,
                coll_ptr,
                planner_t0.elapsed().as_secs_f64(),
                topology,
                &cap_snap,
                &ee_state,
                modal_latched,
            );
            let goal = eval.goal;
            let phase = eval.phase.as_str();
            let eval_atom = eval.atom;
            let eval_flags = eval.flags;
            let interact_gate = eval.interact_gate;
            let dir_cursor_mode = eval.cursor_mode;
            let ui_modal = eval.ui_modal;
            let dir_interact_stop = eval.interact_stop;
            let dir_combat_stop = eval.combat_stop;
            if interact_gate != InteractGate::None {
                modal_interact_until = Some(now + Duration::from_secs(6));
            }
            if eval.reset_local_stop_gates {
                planner.reset_stuck_timer();
            }

            if !cfg.on {
                planner.reset_stuck_timer();
                portal_passthrough.reset();
                hack_ctrl.reset();
                modal_worker.set_modal(wf_proto::UiModalState::None, 0);
                modal_interact_until = None;
                if let Some((id, path_str)) = active_run_id.take() {
                    let mission = RUN_MISSION.lock().unwrap().clone();
                    let phase_refs: Vec<&str> = seen_phases.iter().map(|s| s.as_str()).collect();
                    let avg_spd = (speed_sum / speed_cnt.max(1) as f64) as f32;
                    let anom = replay::is_anomaly_run("stopped", &phase_refs);
                    let _ = replay_tx.try_send(ReplayEvent::FinishRun {
                        stop_reason: "stopped".to_owned(),
                        ctx: replay::FinishContext {
                            mission,
                            anomaly: Some(anom),
                            avg_speed: avg_spd,
                            ..Default::default()
                        },
                    });
                    if let Ok(mut t) = TELEMETRY.write() {
                        t.last_replay_path = Some(path_str);
                        t.last_replay_id = Some(id);
                        t.active_replay_id = None;
                    }
                }
                seen_phases.clear();
                last_route_gen = u64::MAX;
                last_route_phase.clear();
                cached_macro_route.clear();
                director.barriers_mut().clear_session_pits();
                last_drop_pos = None;
                still_ticks = 0;
                zero_speed_s = 0.0;
                run_started = None;
                speed_sum = 0.0;
                speed_cnt = 0;
                max_speed = 0.0;
                persisted_agent.sling_energy = 100.0;
                persisted_agent.transference_cd_s = 0.0;
                op_dry_sling_s = 0.0;
                op_no_burst_s = 0.0;
                op_elapsed_s = 0.0;
                op_in_burst = false;
                since_sling_s = 5.0;
                prev_urgent_exit_op = false;
                prev_in_operator = false;
                hud_missing_s = 0.0;
                updraft_sustained_s = 0.0;
                updraft_blocks.clear();
                directive_slot().store(PlannerDirective::default());
                if let Ok(mut t) = TELEMETRY.write() {
                    t.cur_speed = cur_speed;
                    t.vy = vel[1];
                    t.grounded = grounded;
                    t.goal = goal;
                    t.stop_dist = goal.map_or(0.0, |g| d3(player, g));
                    t.phase = phase.to_owned();
                    t.tile_id = tile_id;
                    t.status = "остановлен".to_owned();
                    t.combat_snap_line = None;
                    t.completed_rotations = ee_state.completed_rotations;
                    t.topology = topology;
                    let eff = cfg.locomotion.effective_frame(cap_snap.frame);
                    t.active_frame = eff;
                    t.detected_frame = cap_snap.frame;
                    t.effective_frame = eff;
                    t.active_vehicle = cap_snap.vehicle;
                    t.active_family = "UniversalParkour".to_owned();
                    t.respawn_pits = 0;
                    t.active_worker = None;
                    t.guard_verdict = None;
                    t.transition_state = TransitionPhase::Idle;
                    t.hold_zone_exempt_stuck = eval_flags.hold_zone_exempt_stuck;
                }
                continue;
            }

            // P0: Active 2D UI Modal (`EndlessVote` «Battle / Extract», `HubBountyBoard`, or `ConsoleHack` minigame).
            // Driven by on-demand 60-120 Hz `ModalVisionWorker` (0% CPU when `UiModalState::None`).
            if ui_modal != wf_proto::UiModalState::None {
                planner.reset_stuck_timer();
                let hwnd = unsafe { GetForegroundWindow() };
                modal_worker.set_modal(ui_modal, hwnd);
                let latest_vis = modal_worker.latest();
                if !modal_incident_logged {
                    if let Some(msg) = latest_vis.as_ref().and_then(|s| s.incident.as_deref()) {
                        modal_incident_logged = true;
                        if active_run_id.is_some() {
                            let _ = replay_tx.push_incident(IncidentRecord {
                                kind: "modal_vision_fallback".to_owned(),
                                detail: msg.to_owned(),
                                t_ms: run_started.map_or(0, |t0| t0.elapsed().as_millis() as u32),
                                player,
                                scene: None,
                            });
                        }
                    }
                }
                let (modal_cursor, modal_scan, modal_worker_id) = match ui_modal {
                    wf_proto::UiModalState::ConsoleHack { .. } => {
                        let mg_obs = match latest_vis.as_ref().map(|s| &s.result) {
                            Some(crate::ui_vision::ModalVisionResult::Grineer(g)) => {
                                MinigameObservation::Grineer(g.clone())
                            }
                            Some(crate::ui_vision::ModalVisionResult::Corpus(c)) => {
                                MinigameObservation::Corpus {
                                    masks: c.masks,
                                    centers: c.centers,
                                }
                            }
                            Some(crate::ui_vision::ModalVisionResult::Narmer(n)) => {
                                MinigameObservation::Narmer(n.clone())
                            }
                            _ => MinigameObservation::None,
                        };
                        let modal_obs = ModalObservation {
                            modal: ui_modal,
                            mode: cfg.director_cfg.hack_mode,
                            cipher_hotkey: keybinds.cipher_hotkey.clone(),
                            minigame: mg_obs,
                            solver_failed: false,
                        };
                        let ho = hack_ctrl.step(&modal_obs, planner_t0.elapsed().as_secs_f64());
                        let wid = hack_ctrl.active_worker().unwrap_or(WorkerId::ConsoleCipher);
                        (ho.cursor_mode, ho.scan_code, Some(wid))
                    }
                    wf_proto::UiModalState::EndlessVote { completed_rotations } => {
                        hack_ctrl.reset();
                        let cursor = match latest_vis.as_ref().map(|s| &s.result) {
                            Some(crate::ui_vision::ModalVisionResult::EndlessVote(btns)) => {
                                let target = if completed_rotations >= cfg.director_cfg.target_rotations {
                                    btns.extract_norm
                                } else {
                                    btns.continue_norm
                                };
                                wf_proto::CursorMode::AbsoluteUiCursor {
                                    norm_x: target[0],
                                    norm_y: target[1],
                                    click_left: true,
                                    click_right: false,
                                }
                            }
                            _ => dir_cursor_mode,
                        };
                        (cursor, None, Some(WorkerId::ModalEndlessVote))
                    }
                    wf_proto::UiModalState::HubBountyBoard { .. } => {
                        hack_ctrl.reset();
                        (dir_cursor_mode, None, Some(WorkerId::ModalHubBounty))
                    }
                    wf_proto::UiModalState::None => (dir_cursor_mode, None, None),
                };
                let tap_id = if modal_scan.is_some() {
                    let id = next_tap_id;
                    next_tap_id = next_tap_id.wrapping_add(1);
                    id
                } else {
                    0
                };
                directive_slot().store(PlannerDirective {
                    active: true,
                    action: None,
                    move_dir: [0.0; 3],
                    next_impulse_in_ms: 1000.0,
                    combat: CombatDirective::default(),
                    allow_combat_aim: false,
                    allow_combat_fire: false,
                    allow_operator: false,
                    interact_gate: InteractGate::None,
                    cursor_mode: modal_cursor,
                    one_shot_scan: modal_scan,
                    hold_ability_scan: None,
                    tap_id,
                });
                if let Ok(mut t) = TELEMETRY.write() {
                    t.phase = phase.to_owned();
                    t.status = format!("UI-модал: {phase}");
                    t.completed_rotations = ee_state.completed_rotations;
                    t.topology = topology;
                    let eff = cfg.locomotion.effective_frame(cap_snap.frame);
                    t.active_frame = eff;
                    t.detected_frame = cap_snap.frame;
                    t.effective_frame = eff;
                    t.active_vehicle = cap_snap.vehicle;
                    t.active_worker = modal_worker_id;
                    t.guard_verdict = None;
                    t.transition_state = TransitionPhase::Idle;
                    t.hold_zone_exempt_stuck = eval_flags.hold_zone_exempt_stuck;
                }
                continue;
            }
            modal_worker.set_modal(wf_proto::UiModalState::None, 0);
            modal_incident_logged = false;
            hack_ctrl.reset();

            // Start run metrics; only create WFS3 replay once an active mission goal exists
            // (prevents empty 0-frame `tas_*` replays while toggled in the Orbiter).
            let Some(goal_pos) = goal else {
                directive_slot().store(PlannerDirective::default());
                if let Ok(mut t) = TELEMETRY.write() {
                    t.cur_speed = cur_speed;
                    t.vy = vel[1];
                    t.grounded = grounded;
                    t.phase = phase.to_owned();
                    t.tile_id = tile_id;
                    t.status = "нет цели".to_owned();
                    t.trajectory.clear();
                    t.combat_snap_line = None;
                    t.completed_rotations = ee_state.completed_rotations;
                    t.topology = topology;
                    let eff = cfg.locomotion.effective_frame(cap_snap.frame);
                    t.active_frame = eff;
                    t.detected_frame = cap_snap.frame;
                    t.effective_frame = eff;
                    t.active_vehicle = cap_snap.vehicle;
                    t.active_family = "UniversalParkour".to_owned();
                    t.respawn_pits = director.barriers().session_pits().len();
                }
                continue;
            };

            let run_t0 = *run_started.get_or_insert(now);
            speed_sum += cur_speed as f64;
            speed_cnt += 1;
            max_speed = max_speed.max(cur_speed);
            let avg_speed = (speed_sum / speed_cnt.max(1) as f64) as f32;

            if cfg.record_replay && active_run_id.is_none() {
                let id = format!("tas_{}", replay::now_unix_ms());
                let label = format!("TAS {:?}", planner.profile);
                let path_str = replay::replays_root().join(&id).display().to_string();
                if replay_tx.start_run(&id, &label, "tas") {
                    if coll_ptr != 0
                        && world_io_tx
                            .try_send(ExportWorldJob {
                                player,
                                matrix,
                                phase: phase.to_owned(),
                                tile_id: Some(tile_id.clone()),
                                stop: goal,
                            })
                            .is_ok()
                    {
                        last_world_coll_ptr = coll_ptr;
                    }
                    TELEMETRY.write().unwrap().active_replay_id = Some(id.clone());
                    active_run_id = Some((id, path_str));
                }
            } else if active_run_id.is_some()
                && coll_ptr != 0
                && coll_ptr != last_world_coll_ptr
                && world_io_tx
                    .try_send(ExportWorldJob {
                        player,
                        matrix,
                        phase: phase.to_owned(),
                        tile_id: Some(tile_id.clone()),
                        stop: goal,
                    })
                    .is_ok()
            {
                last_world_coll_ptr = coll_ptr;
            }

            let live_profile = planner.profile;
            buff_remaining_s = (buff_remaining_s - dt).max(0.0);
            if buff_remaining_s <= 0.0
                && matches!(
                    live_profile,
                    MovementProfile::WukongCloud | MovementProfile::VoltSpeed | MovementProfile::GaussRush
                )
            {
                tracked_mode = if grounded { MoveMode::ParkourGround } else { MoveMode::ParkourAir };
            }

            let mut current_mode = if snap.in_operator {
                MoveMode::OperatorSling
            } else if live_profile == MovementProfile::Flight3D {
                MoveMode::Flight3D
            } else if matches!(tracked_mode, MoveMode::Flight3D | MoveMode::SpeedSprint) {
                tracked_mode
            } else if grounded {
                MoveMode::ParkourGround
            } else {
                MoveMode::ParkourAir
            };

            let interact_requested = interact_gate != InteractGate::None;
            let desync = desync_observer.observe(
                planner_t0.elapsed().as_millis() as u64,
                live_profile,
                current_mode,
                vel,
                grounded,
                frame_energy,
                HOLDING_ASCEND.load(Ordering::Relaxed),
                interact_requested,
            );
            let mut effective_interact_gate = interact_gate;
            if effective_interact_gate == InteractGate::CaptureTarget {
                cap_interact_s += dt;
                // If `[X]` hasn't initiated kneeling after 0.65 s and we're still > 0.85 m away,
                // briefly step closer (350 ms every 1.00 s) so railings/distance never stall Capture.
                if cap_interact_s > 0.65 && d3(player, goal_pos) > 0.85 && (cap_interact_s % 1.00) > 0.65 {
                    effective_interact_gate = InteractGate::None;
                }
            } else {
                cap_interact_s = 0.0;
            }
            match desync {
                DesyncCorrection::ResetToParkourAir => {
                    current_mode = MoveMode::ParkourAir;
                    tracked_mode = MoveMode::ParkourAir;
                    buff_remaining_s = 0.0;
                }
                DesyncCorrection::ExitFlightForInteract => {
                    effective_interact_gate = InteractGate::ExitFlightForInteract;
                    tracked_mode = MoveMode::ParkourAir;
                }
                DesyncCorrection::None => {}
            }

            // Persist internal AgentState across live ticks (energy, charges, cooldowns).
            persisted_agent.pos = player;
            persisted_agent.vel = vel;
            persisted_agent.mode = current_mode;
            persisted_agent.grounded = grounded;
            if grounded {
                persisted_agent.grounded_ticks = persisted_agent.grounded_ticks.saturating_add(1);
                airborne_since_s = 0.0;
            } else {
                persisted_agent.grounded_ticks = 0;
                airborne_since_s = (airborne_since_s + dt).min(10.0);
            }
            persisted_agent.frame_energy = frame_energy;
            persisted_agent.buff_remaining_s = buff_remaining_s;
            persisted_agent.wall_hop_cd_s = (persisted_agent.wall_hop_cd_s - dt).max(0.0);
            persisted_agent.transference_cd_s = (persisted_agent.transference_cd_s - dt).max(0.0);
            persisted_agent.action_lock_s = (persisted_agent.action_lock_s - dt).max(0.0);
            if grounded {
                persisted_agent.air_jumps = 1;
                persisted_agent.air_roll_ok = true;
                last_air_roll_cmd_at = None;
                air_roll_retried = false;
            } else if !persisted_agent.air_roll_ok
                && !air_roll_retried
                && last_air_roll_cmd_at
                    .is_some_and(|t| t.elapsed() >= Duration::from_millis(200))
                && vel[1] > 2.0
                && cur_speed < 25.0
            {
                // An accepted Warframe AirRoll clamps upward vy <= 1.0 and boosts horizontal speed;
                // if we are still climbing > 2 m/s at < 25 m/s 200 ms later, Warframe swallowed the
                // Shift tap during BulletJump startup — grant 1 retry before touchdown.
                persisted_agent.air_roll_ok = true;
                air_roll_retried = true;
            }
            since_sling_s = (since_sling_s + dt).min(10.0);
            // The instant Warframe confirms an avatar swap (Warframe <-> Operator), clear any
            // latched `[5]` pulse and drop the retry timeout down to a 250 ms settle guard so we
            // NEVER bounce back AND never stay trapped in slow Operator walk for 0.65 s after 1 sling.
            if snap.in_operator != prev_in_operator {
                PENDING_TRANSFERENCE.store(false, Ordering::Release);
                // Release action_lock immediately once Warframe confirms the avatar swap so
                // Warframe can launch BulletJump on frame 1 out of Operator (no 250 ms slow walk).
                persisted_agent.action_lock_s = 0.0;
                // When exiting back to Warframe, hold a 0.75 s settle before allowing re-entry so
                // a corner/wall exit with 50 leftover energy never bounces right back into [5] 150 ms later.
                persisted_agent.transference_cd_s = if snap.in_operator { 0.18 } else { 0.75 };
                prev_in_operator = snap.in_operator;
            }
            let holding_space = HOLDING_ASCEND.load(Ordering::Relaxed);
            if snap.in_operator {
                op_elapsed_s += dt;
                // Detect real live Void Sling bursts (`cur_speed >= 22 m/s`, ignoring the first 120 ms
                // avatar-swap position spike): each real sling burns 25 Operator energy (4 slings = 100
                // -> 75 -> 50 -> 25 -> 0.0, triggering immediate exit after Sling #4 with zero dry Sling #5).
                if op_elapsed_s > 0.12 && cur_speed >= 22.0 {
                    if !op_in_burst {
                        op_in_burst = true;
                        let burst_cost = 25.0;
                        persisted_agent.sling_energy = (persisted_agent.sling_energy - burst_cost).max(0.0);
                    }
                    since_sling_s = 0.0;
                    op_dry_sling_s = 0.0;
                    op_no_burst_s = 0.0;
                } else {
                    if cur_speed < 16.0 || (holding_space && cur_speed < 22.0) {
                        op_in_burst = false;
                    }
                    // Advance `op_no_burst_s` only when settled (`op_elapsed_s >= 0.22`), NOT
                    // actively holding Space to charge the next orb, and not waiting on a DoorLeaf.
                    let near_door_leaf = dynamics.iter().any(|d| {
                        d.kind == wf_spatial::physx::DynamicObstacleKind::DoorLeaf
                            && (d.hi[1] - d.lo[1]) >= 1.2
                            && {
                                let cx = player[0].clamp(d.lo[0], d.hi[0]);
                                let cy = (player[1] + 0.9).clamp(d.lo[1], d.hi[1]);
                                let cz = player[2].clamp(d.lo[2], d.hi[2]);
                                d3([player[0], player[1] + 0.9, player[2]], [cx, cy, cz]) <= 3.8
                            }
                    });
                    if op_elapsed_s >= 0.22 && !near_door_leaf && !holding_space {
                        op_no_burst_s += dt;
                    }
                    if since_sling_s >= 1.1 && !holding_space {
                        persisted_agent.sling_energy = (persisted_agent.sling_energy + 25.0 * dt).min(100.0);
                    }
                }
                if (!holding_space && (op_no_burst_s >= 0.36 || op_dry_sling_s >= 0.34))
                    || op_no_burst_s >= 0.55
                {
                    persisted_agent.sling_energy = 0.0;
                }
            } else {
                op_dry_sling_s = 0.0;
                op_no_burst_s = 0.0;
                op_elapsed_s = 0.0;
                op_in_burst = false;
                // EE.log-calibrated live Operator energy regeneration (~26.0/s while in Warframe:
                // 3.0 s -> 3 slings = 78 energy, 3.8 s -> 4 slings = 100 energy, zero dry-sling stalls).
                persisted_agent.sling_energy = (persisted_agent.sling_energy + 26.0 * dt).min(100.0);
            }

            let is_capture_interact_phase =
                interact_gate == InteractGate::CaptureTarget || dir_interact_stop.is_some();
            planner.mpc_cfg.interact_stop = dir_interact_stop
                .or_else(|| interact_requested.then_some(goal_pos));
            let combat_stop = dir_combat_stop;
            planner.mpc_cfg.combat_stop = combat_stop;
            let close_capture_combat = combat_stop.is_some_and(|c| d3(player, c) <= 12.0);
            let now_suppress = Instant::now();
            if close_capture_combat {
                last_close_combat_at = Some(now_suppress);
            }
            planner.mpc_cfg.suppress_ballistic_impulse = should_suppress_ballistic_impulse(
                close_capture_combat,
                last_close_combat_at,
                last_escape_at,
                now_suppress,
            );
            let same_floor_goal = (goal_pos[1] - player[1]).abs() <= 3.5;
            let near_combat_live = wf_autopilot::mpc::is_near_combat(player, combat_stop, coll.as_deref());
            // Warframe drops `[5]` Transference exit when pressed mid-VoidSling Ctrl-lead/charge/dash;
            // guard the pre-launch Ctrl+Space lead (`< 240 ms` before burst fires) and active burst,
            // then release `[5]` within 50 ms once the final sling finishes (saves ~250-350 ms/exit).
            let sling_ctrl_lead = since_sling_s > 0.25
                && last_void_sling_cmd_at
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(240));
            let mid_sling_flight = snap.in_operator
                && (op_in_burst || holding_space || sling_ctrl_lead || since_sling_s < 0.05);
            let combat_or_interact_exit = interact_requested
                || (is_capture_interact_phase && same_floor_goal && d3(player, goal_pos) <= 12.5)
                || near_combat_live;
            if mid_sling_flight && !combat_or_interact_exit {
                persisted_agent.transference_cd_s = persisted_agent.transference_cd_s.max(0.06);
            }
            let urgent_exit_op = snap.in_operator
                && op_elapsed_s >= 0.18
                && (combat_or_interact_exit
                    || (!mid_sling_flight && persisted_agent.sling_energy < 25.0));
            if urgent_exit_op && !prev_urgent_exit_op {
                persisted_agent.transference_cd_s = 0.0;
            }
            prev_urgent_exit_op = urgent_exit_op;

            // Detect genuine invisible Void wind-tunnel updrafts (e.g. `bdead49a` central shaft):
            // ONLY trigger when `vy > 9.0 m/s` is SUSTAINED continuously for >= 0.55 s while
            // airborne in Warframe (physically impossible from BulletJump/WallHop/ramps under
            // gravity, which decay below 9 m/s in < 0.25 s!), and inject a tight 1.8 m exclusion
            // core (never 6.4 m wide, which would seal normal 4 m doorways!).
            updraft_blocks.retain(|(_, exp)| now < *exp);
            if !grounded && vel[1] > 9.0 && !snap.in_operator && last_upward_cmd_at.elapsed().as_secs_f32() > 0.45 {
                updraft_sustained_s += dt;
            } else {
                updraft_sustained_s = 0.0;
            }
            if updraft_sustained_s >= 0.55 && goal_pos[1] < player[1] - 2.0 {
                let already = updraft_blocks.iter().any(|(obs, _)| {
                    let cx = 0.5 * (obs.lo[0] + obs.hi[0]);
                    let cz = 0.5 * (obs.lo[2] + obs.hi[2]);
                    (player[0] - cx).hypot(player[2] - cz) < 3.5
                });
                if !already {
                    if updraft_blocks.len() >= 2 {
                        updraft_blocks.remove(0);
                    }
                    updraft_blocks.push((
                        wf_spatial::physx::DynamicObstacle {
                            lo: [player[0] - 1.8, player[1] - 10.0, player[2] - 1.8],
                            hi: [player[0] + 1.8, player[1] + 14.0, player[2] + 1.8],
                            kind: wf_spatial::physx::DynamicObstacleKind::TallPillar,
                            pose: None,
                            shape: None,
                        },
                        now + Duration::from_secs(10),
                    ));
                }
            }
            if !updraft_blocks.is_empty() && goal_pos[1] < player[1] - 1.5 {
                for (obs, _) in &updraft_blocks {
                    dynamics.push(obs.clone());
                }
            }

            let is_downed = vit.dead == Some(true) || vit.hp.is_some_and(|h| h <= 0);
            let atom_changed = prev_eval_atom.is_some_and(|prev| prev != eval_atom);
            prev_eval_atom = Some(eval_atom);
            if effective_interact_gate != InteractGate::None || is_downed || atom_changed {
                planner.reset_stuck_timer();
            }

            // Detect Warframe fade-to-black Respawn Pit teleports (RAM-only for current run).
            // Only track `last_drop_pos` while genuinely falling (`vy < -4.0 m/s`), never while
            // riding upward wind-tunnels or normal BulletJumps, and clear once back on solid ground.
            if !grounded && vel[1] < -4.0 {
                last_drop_pos = Some(player);
            } else if grounded {
                last_drop_pos = None;
            }
            if director.barriers_mut().track_respawn_pit(
                prev_player_pos,
                player,
                goal_pos,
                last_drop_pos,
                snap.in_operator,
                prev_in_operator,
            ) {
                planner.invalidate_air_field();
            }

            let world_ref = TasWorldRef {
                geom: coll.as_deref(),
                dynamics: &dynamics,
                pits: director.barriers().session_pits(),
            };
            planner.use_indoor_navmesh = cfg.use_indoor_navmesh;
            if cfg.use_indoor_navmesh {
                let tile_size_m = crate::runtime::IndoorNavMeshDriver::default().tile_size_m();
                let worker = navmesh_worker.get_or_insert_with(|| {
                    crate::runtime::NavMeshWorker::spawn(crate::runtime::IndoorNavMeshDriver::default())
                });
                if let Some(ref g_arc) = coll {
                    let g_ptr = Arc::as_ptr(g_arc) as usize;
                    if g_ptr != last_navmesh_geom_ptr {
                        last_navmesh_geom_ptr = g_ptr;
                        if let Some((lo, _)) = wf_spatial::navmesh::level_bounds(g_arc) {
                            worker.set_world(Arc::clone(g_arc), lo, tile_size_m);
                        }
                    }
                }
                worker.set_focus(player, Some(goal_pos));
                planner.set_indoor_navmesh(worker.snapshot());
            } else if navmesh_worker.is_some() {
                navmesh_worker = None;
                planner.set_indoor_navmesh(None);
            }

            // Update bounded EMA speed calibrator only during steady-state collision-free locomotion
            // (never during transient ballistic `ParkourAir` arcs where drag varies speed 8..24 m/s).
            let local_clr = TasPhysics::sample_clearance(player, &world_ref);
            let since_impulse_ms = last_impulse_at.elapsed().as_millis().min(u32::MAX as u128) as u32;
            let wall_contact = local_clr < 0.55;
            if matches!(current_mode, MoveMode::ParkourGround | MoveMode::SpeedSprint | MoveMode::Flight3D) {
                let expected_speed = match current_mode {
                    MoveMode::ParkourGround => planner.physics.model.sprint_speed,
                    MoveMode::SpeedSprint => planner.physics.model.sprint_speed * cfg.abilities.speed_multiplier.clamp(1.0, 2.5),
                    _ => planner.profile.air_speed_m_s(),
                };
                planner.calibrator.update(cur_speed, expected_speed, local_clr, since_impulse_ms, wall_contact);
            }

            // Auto-adapt locomotion profile, abilities, and Open-World vehicles via `CapabilityModel` (#65, #92).
            let mut vehicle_scan_tap: Option<u16> = None;
            let mut non_blocking_buff_cast = false;
            let effective_frame = cfg.locomotion.effective_frame(cap_snap.frame);
            let mut active_family_name = "UniversalParkour".to_owned();
            let approaching_cave_or_interact = planner.mpc_cfg.interact_stop.is_some()
                || matches!(
                    planner.cave_detector.current_zone(),
                    wf_spatial::landscape::LandscapeZone::CaveEntrance { .. }
                        | wf_spatial::landscape::LandscapeZone::SubterraneanIndoor
                );
            let ceiling_clr = coll
                .as_deref()
                .and_then(|g| {
                    g.raycast(
                        [player[0], player[1] + 1.0, player[2]],
                        [player[0] + 0.02, player[1] + 16.0, player[2]],
                    )
                    .map(|t| t * 15.0 + 1.0)
                })
                .unwrap_or(20.0);
            let straight_m = coll
                .as_deref()
                .and_then(|g| {
                    let to_g = planner
                        .air_field()
                        .map(|af| {
                            let d = af.descent_dir_los(player, Some(g));
                            [d[0], d[2]]
                        })
                        .filter(|d| d[0].hypot(d[1]) > 1e-3)
                        .unwrap_or([goal_pos[0] - player[0], goal_pos[2] - player[2]]);
                    let l = to_g[0].hypot(to_g[1]).max(1e-3);
                    g.raycast(
                        [player[0], player[1] + 1.1, player[2]],
                        [
                            player[0] + (to_g[0] / l) * 60.0,
                            player[1] + 1.1,
                            player[2] + (to_g[1] / l) * 60.0,
                        ],
                    )
                    .map(|t| t * 60.0)
                })
                .unwrap_or(60.0);
            if cfg.auto_capabilities {
                planner.capability_model.set_policy(cfg.locomotion);
                planner.capability_model.params = cfg.abilities;
                planner.capability_model.configure_mpc(&cap_snap, &mut planner.mpc_cfg);
                let cap_plan = planner.capability_model.select(
                    cap_snap,
                    topology,
                    d3(player, goal_pos),
                    straight_m,
                    ceiling_clr,
                    approaching_cave_or_interact,
                    &keybinds,
                );
                active_family_name = format!("{:?}", cap_plan.family);
                let base_profile = if effective_frame != wf_proto::FrameKind::Generic
                    || cap_snap.vehicle != wf_proto::VehicleKind::None
                    || topology == wf_proto::WorldTopology::Landscape
                    || cfg.locomotion.frame_source != wf_proto::FrameSourceMode::Auto
                {
                    cap_plan.profile
                } else {
                    cfg.profile
                };
                // Keep `OperatorParkour` active whenever `allow_operator` is enabled and no higher
                // frame-specific flight/speed profile is active (e.g. when Saryn is low on Warframe
                // energy or when a 1-ray `straight_m < 5 m` check in `CapabilityModel` falls back
                // to `UniversalParkour` — 3D MPC `planners/operator.rs` owns Operator entry/exit).
                planner.profile = if base_profile == wf_autopilot::MovementProfile::UniversalParkour
                    && cfg.locomotion.allow_operator
                    && cap_snap.operator_available
                    && !cap_snap.carrying_item
                    && topology != wf_proto::WorldTopology::Landscape
                {
                    wf_autopilot::MovementProfile::OperatorParkour
                } else {
                    base_profile
                };
                if cap_plan.action == TasAction::TransferenceToggle {
                    // Only force-exit Operator via CapabilityModel when Operator is allowed and
                    // carrying an item or approaching an interact/cave; when `allow_operator == false`,
                    // never queue `[5]` (a false `in_operator` heuristic tick would ENTER Operator).
                    let force_exit_op = allow_transference_queue(
                        cfg.locomotion.allow_operator,
                        snap.in_operator,
                        true,
                    ) && (cap_snap.carrying_item || approaching_cave_or_interact);
                    if force_exit_op && persisted_agent.transference_cd_s <= 0.0 {
                        PENDING_TRANSFERENCE.store(true, Ordering::Release);
                        persisted_agent.transference_cd_s = 0.62;
                        persisted_agent.action_lock_s = 0.25;
                    }
                } else if let Some(ref hk) = cap_plan.hotkey {
                    let block_frame_buff = cap_plan.non_blocking_cast
                        && (snap.in_operator || PENDING_TRANSFERENCE.load(Ordering::Relaxed));
                    if cfg.on
                        && !block_frame_buff
                        && (one_shot_cd_s <= 0.0 || last_one_shot_key.as_deref() != Some(hk.as_str()))
                    {
                        vehicle_scan_tap = wf_autopilot::minigames::scancode_for_key_name(hk);
                        last_one_shot_key = Some(hk.clone());
                        one_shot_cd_s = 0.85;
                        if cap_plan.non_blocking_cast && cap_plan.ability_cast == Some(2) {
                            buff_remaining_s = if effective_frame == wf_proto::FrameKind::Saryn {
                                5.2
                            } else {
                                cfg.abilities.speed_duration_s
                            };
                            persisted_agent.buff_remaining_s = buff_remaining_s;
                            non_blocking_buff_cast = true;
                        }
                    }
                }
            }

            planner.nav_mode = wf_autopilot::NavigationMode::HudWaypointLocal3D;
            let use_hud_local_3d = topology != wf_proto::WorldTopology::Landscape;
            // Defer AirRoll for the first ~180 ms after a BulletJump takeoff so Warframe finishes
            // the Ctrl+Space startup spin and stacks full ~36 m/s AirRoll momentum instead of
            // swallowing the Shift tap and burning `air_roll_ok` early.
            let mut plan_agent = persisted_agent;
            let defer_post_bj_roll = !grounded
                && airborne_since_s < 0.18
                && last_bj_plan_at.is_some_and(|t| t.elapsed() < Duration::from_millis(500));
            if defer_post_bj_roll {
                plan_agent.air_roll_ok = false;
            }
            let plan = if use_hud_local_3d {
                // Inside the final room (`<= 14 m` to objective/extraction pad) or kneeling `[X]`,
                // steer directly to the exact entity `goal_pos`; across rooms, follow Warframe's
                // live `+0x6A8` HUD doorway waypoint matching the active mission phase, projecting
                // intermediate doorway portals cleanly past the threshold so we never orbit a door.
                let is_extraction_phase = eval_atom == wf_proto::TaskAtomKind::Extract;
                let is_exterminate_phase = eval_flags.objective_exterminate;
                let close_interact_goal = is_capture_interact_phase
                    && d3(player, goal_pos) <= 18.0
                    && (goal_pos[1] - player[1]).abs() <= 4.0;
                let close_direct_dist = if is_exterminate_phase { 22.0 } else { 14.0 };
                let raw_hud = if dir_interact_stop.is_some()
                    || close_interact_goal
                    || d3(player, goal_pos) <= close_direct_dist
                {
                    hud_missing_s = 0.0;
                    portal_passthrough.reset();
                    Some(goal_pos)
                } else if let Some(w) = wf_mem::latest_hud_waypoint().filter(|w| {
                    if is_extraction_phase {
                        w.kind == wf_proto::HudWaypointKind::Extraction
                    } else {
                        w.kind != wf_proto::HudWaypointKind::Extraction
                    }
                }) {
                    hud_missing_s = 0.0;
                    Some(portal_passthrough.project(player, w.pos, goal_pos, dt, coll.as_deref()))
                } else {
                    hud_missing_s = (hud_missing_s + dt).min(10.0);
                    let cur_opt = planner.hud_waypoint.current();
                    // Hold inertia ONLY across brief (< 0.45 s) dropouts of an intermediate
                    // doorway waypoint; once already on `goal_pos`, arrived at the held doorway,
                    // or missing for >= 0.45 s (e.g. inside the final Extraction hall where +0x6A8
                    // clears), steer continuously to `goal_pos` instead of cycling 2.5 s Hold stops.
                    let already_fallback = cur_opt.is_none_or(|c| d3(c, goal_pos) <= 2.5 || d3(player, c) <= 4.0);
                    if already_fallback || hud_missing_s >= 0.45 {
                        portal_passthrough.reset();
                        Some(goal_pos)
                    } else {
                        None
                    }
                };
                planner.plan_step_hud_dt(&plan_agent, raw_hud, dt, &world_ref)
            } else {
                portal_passthrough.reset();
                planner.plan_step_dt(&plan_agent, goal_pos, dt, &world_ref)
            };

            // Update persistent charges/cooldowns from committed action (air charges applied
            // after GuardOrchestrator so guarded downgrades never burn AirRoll/DoubleJump).
            if plan.action.needs_camera_impulse() {
                last_impulse_at = Instant::now();
            }
            match plan.action {
                TasAction::BulletJump { .. } => {
                    last_upward_cmd_at = Instant::now();
                    last_bj_plan_at = Some(Instant::now());
                    persisted_agent.transference_cd_s = persisted_agent.transference_cd_s.max(0.14);
                }
                TasAction::DoubleJump { .. } | TasAction::BrakeDoubleJump => {
                    last_upward_cmd_at = Instant::now();
                }
                TasAction::AirRoll { .. } | TasAction::GlideRoll { .. } => {
                    // EE.log verified: Warframe DoDodgeRoll sets PM_DODGE=true for ~0.88 s, blocking [5].
                    persisted_agent.transference_cd_s = persisted_agent.transference_cd_s.max(0.88);
                }
                TasAction::GroundRoll { .. } => {
                    persisted_agent.transference_cd_s = persisted_agent.transference_cd_s.max(0.88);
                }
                TasAction::WallHop { .. } => {
                    last_upward_cmd_at = Instant::now();
                    persisted_agent.air_jumps = 1;
                    persisted_agent.air_roll_ok = true;
                    persisted_agent.wall_hop_cd_s = 0.25;
                }
                TasAction::VoidSling { .. } => {
                    last_upward_cmd_at = Instant::now();
                    last_void_sling_cmd_at = Some(Instant::now());
                    // Only count dry-sling time once Operator has finished spawn + Ctrl lead
                    // (`op_elapsed_s >= 0.34`), is aligned (`prev_cam_vel <= 4.5 rad/s`), and is
                    // NOT actively holding Space to charge — otherwise Sling #1 gets aborted early.
                    if snap.in_operator
                        && op_elapsed_s >= 0.34
                        && cur_speed < 22.0
                        && !holding_space
                        && prev_cam_vel <= 4.5
                    {
                        op_dry_sling_s += dt;
                    }
                }
                TasAction::FlightThrust3D { .. } => {
                    last_upward_cmd_at = Instant::now();
                }
                TasAction::TransferenceToggle => {
                    if allow_transference_queue(
                        cfg.locomotion.allow_operator,
                        snap.in_operator,
                        false,
                    ) {
                        PENDING_TRANSFERENCE.store(true, Ordering::Release);
                        // EE.log verified: Operator->Warframe swap + AvatarTracker confirmation takes
                        // ~500-700 ms; use 0.85 s retry guard so a slow exit NEVER double-toggles [5]
                        // back into Operator (swap confirmation immediately unlocks Warframe at L2253).
                        persisted_agent.transference_cd_s = if snap.in_operator { 0.85 } else { 0.90 };
                        persisted_agent.action_lock_s = 0.20;
                    }
                }
                _ => {}
            }

            // Track modeled speed-frame toggle/duration ability state across live ticks.
            if let TasAction::AbilityCast(slot) = plan.action {
                match (planner.profile, slot) {
                    (MovementProfile::TitaniaFlight, 4) => {
                        tracked_mode = if current_mode == MoveMode::Flight3D {
                            MoveMode::ParkourAir
                        } else {
                            MoveMode::Flight3D
                        };
                    }
                    (MovementProfile::WukongCloud, 2) => {
                        tracked_mode = MoveMode::Flight3D;
                        buff_remaining_s = cfg.abilities.cloud_duration_s;
                    }
                    (MovementProfile::VoltSpeed, 2) => {
                        tracked_mode = MoveMode::SpeedSprint;
                        buff_remaining_s = cfg.abilities.speed_duration_s;
                    }
                    (MovementProfile::GaussRush, 1) => {
                        tracked_mode = MoveMode::SpeedSprint;
                        buff_remaining_s = 1.5;
                    }
                    _ => {}
                }
            }

            // Measure live camera angular velocity (rad/s) and acceleration (rad/s²) for trace telemetry.
            // Reset finite-diff state during `[X]` interact animations (e.g. Capture kneeling) or
            // Transference swaps so Warframe's scripted camera snap isn't attributed to Camera Arbiter.
            let (cam_vel_now, cam_accel_now, cam_vel_yaw_now, cam_vel_pitch_now) =
                if effective_interact_gate != InteractGate::None
                    || persisted_agent.transference_cd_s > 0.18
                {
                    prev_cam_fwd = None;
                    prev_cam_vel = 0.0;
                    (0.0, 0.0, 0.0, 0.0)
                } else if let Some(basis) = wf_autopilot::tas_arbiter::camera_basis_from_matrix(&matrix) {
                    let (v, vyaw, vpitch) = if let Some(pf) = prev_cam_fwd {
                        let dot = (pf[0] * basis.fwd3[0] + pf[1] * basis.fwd3[1] + pf[2] * basis.fwd3[2])
                            .clamp(-1.0, 1.0);
                        let prev_pitch = pf[1].clamp(-1.0, 1.0).asin();
                        let cur_pitch = basis.fwd3[1].clamp(-1.0, 1.0).asin();
                        let prev_yaw = pf[0].atan2(pf[2]);
                        let cur_yaw = basis.fwd3[0].atan2(basis.fwd3[2]);
                        let mut dyaw = cur_yaw - prev_yaw;
                        if dyaw > std::f32::consts::PI {
                            dyaw -= std::f32::consts::TAU;
                        } else if dyaw < -std::f32::consts::PI {
                            dyaw += std::f32::consts::TAU;
                        }
                        (dot.acos() / dt, dyaw / dt, (cur_pitch - prev_pitch) / dt)
                    } else {
                        (0.0, 0.0, 0.0)
                    };
                    let a = ((v - prev_cam_vel) / dt).abs();
                    prev_cam_fwd = Some(basis.fwd3);
                    prev_cam_vel = v;
                    (v, a, vyaw, vpitch)
                } else {
                    (0.0, 0.0, 0.0, 0.0)
                };

            // Corridor-stable forward camera look direction:
            // Derive from AirField gradient + local_goal instead of transient 1-tick trajectory bounces,
            // and freeze camera look during close wall-contact sidesteps (WASD already strafes/backpedals
            // in camera coordinates without spinning the camera 180° backwards!).
            // While flying mid-air (`!grounded && cur_speed > 8 m/s`), pre-aim down the 13.5 m LOS
            // corridor ahead so touchdown lands already inside BulletJump's PreAlignGate cone (0 ms wait).
            let corridor_dir = if let Some(af) = planner.air_field() {
                let d0 = if !grounded && cur_speed > 8.0 {
                    af.descent_dir_los_range(player, coll.as_deref(), 13.5)
                } else {
                    af.descent_dir_los(player, coll.as_deref())
                };
                let lg = af.local_goal();
                let to_lg = [lg[0] - player[0], lg[1] - player[1], lg[2] - player[2]];
                let lgn = (to_lg[0] * to_lg[0] + to_lg[1] * to_lg[1] + to_lg[2] * to_lg[2]).sqrt();
                if lgn > 2.0 {
                    let ul = [to_lg[0] / lgn, to_lg[1] / lgn, to_lg[2] / lgn];
                    // If local_goal is broadly forward of descent_dir, blend gently to smooth 1.5 m grid steps.
                    if d0[0] * ul[0] + d0[2] * ul[2] > 0.25 {
                        [d0[0] * 0.7 + ul[0] * 0.3, d0[1] * 0.7 + ul[1] * 0.3, d0[2] * 0.7 + ul[2] * 0.3]
                    } else {
                        d0
                    }
                } else {
                    d0
                }
            } else {
                [goal_pos[0] - player[0], goal_pos[1] - player[1], goal_pos[2] - player[2]]
            };
            let hold_cam_on_sidestep = plan.min_clearance < 0.25 && cur_speed < 3.0 && smoothed_move_dir.is_some();
            let raw_norm = (corridor_dir[0] * corridor_dir[0]
                + corridor_dir[1] * corridor_dir[1]
                + corridor_dir[2] * corridor_dir[2])
            .sqrt();
            let move_dir = if hold_cam_on_sidestep {
                smoothed_move_dir.unwrap()
            } else if raw_norm > 1e-3 {
                let unit = [corridor_dir[0] / raw_norm, corridor_dir[1] / raw_norm, corridor_dir[2] / raw_norm];
                let sm = match smoothed_move_dir {
                    Some(prev) => {
                        let a = if !grounded && cur_speed > 8.0 { 0.52f32 } else { 0.35f32 };
                        let blend = [
                            prev[0] * (1.0 - a) + unit[0] * a,
                            prev[1] * (1.0 - a) + unit[1] * a,
                            prev[2] * (1.0 - a) + unit[2] * a,
                        ];
                        let bn = (blend[0] * blend[0] + blend[1] * blend[1] + blend[2] * blend[2]).sqrt();
                        if bn > 1e-3 { [blend[0] / bn, blend[1] / bn, blend[2] / bn] } else { unit }
                    }
                    None => unit,
                };
                smoothed_move_dir = Some(sm);
                sm
            } else {
                smoothed_move_dir.unwrap_or(corridor_dir)
            };

            // Track EMA velocity of the live CaptureTarget for projectile lead.
            if eval_atom == wf_proto::TaskAtomKind::ChaseKill
                && !eval_flags.objective_exterminate
            {
                if let Some(prev_cp) = prev_cap_pos {
                    let rv = [
                        (goal_pos[0] - prev_cp[0]) / dt,
                        (goal_pos[1] - prev_cp[1]) / dt,
                        (goal_pos[2] - prev_cp[2]) / dt,
                    ];
                    if rv[0].hypot(rv[2]) < 20.0 && rv[1].abs() < 20.0 {
                        for ax in 0..3 {
                            cap_vel_ema[ax] = cap_vel_ema[ax] * 0.7 + rv[ax] * 0.3;
                        }
                    } else {
                        cap_vel_ema = [0.0; 3];
                    }
                }
                prev_cap_pos = Some(goal_pos);
            } else {
                prev_cap_pos = None;
                cap_vel_ema = [0.0; 3];
            }

            // Mid-flight integrated combat evaluation (using CURRENT mode, never horizon-end mode).
            // `suppress_side_combat` suppresses trash mobs inside `collect_combat_candidates` while
            // keeping primary objective targets (`CaptureTarget`) and `DestructibleGrate` active!
            let in_wukong_cloud = planner.profile == MovementProfile::WukongCloud
                && tracked_mode == MoveMode::Flight3D
                && buff_remaining_s > 0.0;
            let weapon_state = map_weapon_state(*LIVE_WEAPON.read().unwrap());
            let mut combat_dir = if cfg.combat_on && (cfg.auto_aim || cfg.autofire) {
                let candidates = collect_combat_candidates(
                    &snap.objects,
                    cap_vel_ema,
                    eval_atom,
                    &eval_flags,
                    effective_interact_gate,
                );
                let combat_eval = TasCombat::new(cfg.loadout);
                let mut evaluated = combat_eval.evaluate(&CombatEvalInput {
                    player_pos: player,
                    player_vel: vel,
                    move_dir,
                    mode: current_mode,
                    in_wukong_cloud,
                    sight_geom: sight.as_deref(),
                    weapon: weapon_state,
                    candidates: &candidates,
                    allow_idle_reload: !plan.action.needs_camera_impulse(),
                });
                if !cfg.autofire && matches!(evaluated.action, CombatAction::Melee { .. }) {
                    evaluated.action = CombatAction::None;
                }
                evaluated
            } else {
                CombatDirective::default()
            };
            if combat_dir.need_warframe_weapons {
                if in_wukong_cloud {
                    tracked_mode = MoveMode::ParkourAir;
                    buff_remaining_s = 0.0;
                } else if !snap.in_operator {
                    // Never emit spurious [2] cancel taps on non-Wukong frames.
                    combat_dir.need_warframe_weapons = false;
                }
            }

            if matches!(
                combat_dir.action,
                CombatAction::Shoot {
                    kind: TargetKind::CaptureTarget
                        | TargetKind::DestructibleGrate
                        | TargetKind::HostileEnemy { is_objective: true },
                    ..
                }
            ) {
                planner.reset_stuck_timer();
            }

            let combat_target = match combat_dir.action {
                CombatAction::Shoot { aim_point, .. } | CombatAction::Melee { aim_point, .. } => {
                    Some(aim_point)
                }
                CombatAction::None => None,
            };

            let next_impulse_in_ms = if plan.action.needs_camera_impulse() { 0.0 } else { 180.0 };
            // Evaluate deterministic 2-tier GuardOrchestrator (SafetySession -> Transition -> ActionNavigation).
            // Only flag `arc_blocked` when a non-escape ballistic launch was itself infeasible in 3D PhysX,
            // never merely because standing torso clearance next to a barrier/railing is <= 0.05 m.
            let window_focused = !snap.hidden && aim::game_focused(snap.pid);
            let plan_is_escape = plan
                .candidates
                .first()
                .is_some_and(|c| c.reject_reason.starts_with("stuck_escape"));
            let plan_is_flat_ballistic = matches!(
                plan.action,
                TasAction::BulletJump { pitch, .. } if pitch <= 0.15
            ) || matches!(plan.action, TasAction::VoidSling { .. });
            let plan_arc_blocked = !plan_is_escape
                && plan_is_flat_ballistic
                && plan.candidates.first().is_some_and(|c| !c.feasible)
                && plan.candidates.iter().any(|c| c.feasible);
            if !cfg.on {
                zero_speed_s = 0.0;
            } else if cur_speed < 0.5 && !eval_flags.hold_zone_exempt_stuck {
                zero_speed_s = (zero_speed_s + dt).min(60.0);
            } else {
                zero_speed_s = 0.0;
            }
            let guard_ctx = GuardContext {
                window_focused,
                process_attached: true,
                is_downed,
                in_cinematic: ee_state.pending_skip_key.is_some(),
                in_nullifier_bubble: cap_snap.nullified,
                mode_desynced: desync != DesyncCorrection::None,
                arc_blocked: plan_arc_blocked,
                landing_has_support: !plan_arc_blocked,
                proposed_landing: plan.trajectory.last().copied(),
                respawn_pits: director.barriers().session_pits().to_vec(),
                requires_pre_align: plan.action.needs_camera_impulse(),
                camera_angular_error_rad: 0.0,
                stuck_duration_s: zero_speed_s,
                hold_zone_exempt_stuck: eval_flags.hold_zone_exempt_stuck,
                near_goal: d3(player, goal_pos) <= 4.0,
            };
            let guard_verdict = guards.evaluate(&guard_ctx);
            let guard_verdict_str = match &guard_verdict {
                GuardVerdict::Allow => None,
                other => Some(format!("{other:?}")),
            };
            let mut guard_release_all = false;
            let mut guard_suppress_abilities = false;
            let mut guard_clear_hold = false;
            let mut guard_sprint_only = false;
            match &guard_verdict {
                GuardVerdict::Allow => {}
                GuardVerdict::Constrain { allow_abilities, sprint_only, .. } => {
                    if !allow_abilities {
                        guard_suppress_abilities = true;
                    }
                    if *sprint_only {
                        guard_sprint_only = true;
                    }
                }
                GuardVerdict::Deny { .. } => {
                    guard_suppress_abilities = true;
                    guard_sprint_only = true;
                }
                GuardVerdict::Override { action, .. } => match action {
                    GuardOverrideAction::ReleaseAll => {
                        guard_release_all = true;
                        guard_suppress_abilities = true;
                        guard_clear_hold = true;
                        if let Ok(mut lease) = global_input_lease().lock() {
                            lease.abort_focus_guard(Duration::from_millis(250));
                        }
                    }
                    GuardOverrideAction::HoldRevive => {
                        effective_interact_gate = InteractGate::ReviveDowned;
                    }
                    GuardOverrideAction::ExitFlightOrOperator => {
                        guard_clear_hold = true;
                        if allow_transference_queue(
                            cfg.locomotion.allow_operator,
                            snap.in_operator,
                            true,
                        ) {
                            PENDING_TRANSFERENCE.store(true, Ordering::Release);
                        } else if !snap.in_operator {
                            effective_interact_gate = InteractGate::ExitFlightForInteract;
                        }
                    }
                    GuardOverrideAction::SkipCinematic | GuardOverrideAction::TriggerEscape => {}
                },
            }

            // Evaluate LocomotionCoordinator (unified Indoor/Landscape Group A workers + TransitionGate).
            let nav_source = if topology == wf_proto::WorldTopology::Landscape {
                NavDirectionSource::LandscapeSky {
                    dir: move_dir,
                    local_goal: goal_pos,
                    sky_clear_m: straight_m,
                    ceiling_clearance_m: ceiling_clr,
                }
            } else {
                NavDirectionSource::IndoorCorridor {
                    dir: move_dir,
                    local_goal: planner.air_field().map_or(goal_pos, |af| af.local_goal()),
                    corridor_straight_m: straight_m,
                    ceiling_clearance_m: ceiling_clr,
                }
            };
            let fast_pose = wf_proto::FastPose {
                seq: 0,
                timestamp_ms: planner_t0.elapsed().as_millis() as u64,
                camera_matrix: matrix,
                player_pos: player,
                avatar_addr: 0,
                in_operator: snap.in_operator,
                in_archwing: cap_snap.vehicle == wf_proto::VehicleKind::Archwing,
                in_vehicle: cap_snap.vehicle != wf_proto::VehicleKind::None,
                hp: vit.hp.map_or(100.0, |h| h as f32),
                shield: vit.shield.map_or(100.0, |s| s as f32),
                energy: frame_energy,
            };
            let loco_ctx = LocomotionCtx {
                state: persisted_agent,
                pose: fast_pose,
                snapshot: cap_snap,
                policy: cfg.locomotion,
                nav: nav_source,
                params: cfg.abilities,
                dist_to_goal_m: d3(player, goal_pos),
                upcoming_turn_deg: 0.0,
                los_clear_m: straight_m,
                valid_landing_floor: true,
                approaching_cave_or_interact,
                cave_or_interact_dist_m: approaching_cave_or_interact
                    .then(|| d3(player, goal_pos)),
                small_obstacle_ahead: plan.min_clearance < 0.65,
                now_ms: planner_t0.elapsed().as_millis() as u64,
                dt_s: dt,
            };
            let coord_out = loco_coord.tick(&loco_ctx);
            let active_worker_id = if eval_flags.active_barrier.is_some() {
                Some(WorkerId::WorldBarrier)
            } else {
                Some(coord_out.active_worker)
            };
            let transition_state = coord_out.transition_phase;
            let hold_ability_scan = coord_out.hold_scan_code;
            let lease_owner_now = global_input_lease()
                .lock()
                .map(|mut l| l.current_owner())
                .unwrap_or(InputLeaseOwner::None);

            let directive_action = apply_guard_action_policy(
                plan.action,
                move_dir,
                guard_release_all,
                guard_sprint_only,
                snap.in_operator,
                cfg.locomotion.allow_operator,
            );
            if !guard_release_all {
                match directive_action {
                    Some(TasAction::DoubleJump { .. } | TasAction::BrakeDoubleJump) => {
                        persisted_agent.air_jumps = persisted_agent.air_jumps.saturating_sub(1);
                    }
                    Some(TasAction::AirRoll { .. } | TasAction::GlideRoll { .. }) => {
                        persisted_agent.air_roll_ok = false;
                        last_air_roll_cmd_at = Some(Instant::now());
                    }
                    Some(act @ TasAction::GroundRoll { .. }) => {
                        // Track GroundRoll's brief BJ lockout on the rising edge ONLY so
                        // consecutive GroundRoll ticks never keep extending the lock for 600+ ms.
                        if prev_directive_kind != Some(act.kind_id()) {
                            persisted_agent.action_lock_s = persisted_agent.action_lock_s.max(0.24);
                        }
                    }
                    _ => {}
                }
                prev_directive_kind = directive_action.map(TasAction::kind_id);
            } else {
                prev_directive_kind = None;
            }

            let one_shot_scan = if guard_release_all || guard_suppress_abilities {
                None
            } else {
                // `TasMpc` + `PENDING_TRANSFERENCE` exclusively owns `[5]` Transference; filter
                // `SCAN_5` out of `coord_out.transition_key_down` so `LocomotionCoordinator` and
                // MPC never double-press `[5]` and ping-pong out of Operator mid-chain.
                vehicle_scan_tap.or(
                    coord_out
                        .transition_key_down
                        .filter(|&sc| sc != wf_autopilot::tas_arbiter::SCAN_5),
                )
            };
            let tap_id = if one_shot_scan.is_some() {
                let id = next_tap_id;
                next_tap_id = next_tap_id.wrapping_add(1);
                id
            } else {
                0
            };

            directive_slot().store(PlannerDirective {
                active: !guard_release_all,
                action: directive_action,
                move_dir,
                next_impulse_in_ms,
                combat: combat_dir,
                allow_combat_aim: cfg.auto_aim,
                allow_combat_fire: cfg.autofire,
                allow_operator: cfg.locomotion.allow_operator,
                interact_gate: effective_interact_gate,
                cursor_mode: wf_proto::CursorMode::Relative3DCamera,
                one_shot_scan,
                hold_ability_scan: (!guard_release_all
                    && !guard_suppress_abilities
                    && !guard_clear_hold)
                    .then_some(hold_ability_scan)
                    .flatten(),
                tap_id,
            });

            let arb = *ARBITER_TEL.read().unwrap();
            let snap_line = match arb.flick_state {
                FlickState::AimingTarget { target, .. } | FlickState::Firing { target, .. } => {
                    Some(([player[0], player[1] + 1.45, player[2]], target))
                }
                _ => None,
            };

            if !phase.is_empty() && seen_phases.last().map(String::as_str) != Some(phase) {
                seen_phases.push(phase.to_owned());
            }

            // Single source of truth for route telemetry & replay: the exact `Local3DPath` / `AirField`
            // polyline that `TasMpc` is steering along (zero NavMesh / AirField divergence!).
            let corridor_gen = planner.air_field_gen();
            let route_rebuild_reason = resolve_route_rebuild_reason(
                last_route_gen,
                corridor_gen,
                &last_route_phase,
                phase,
                planner.last_rebuild_reason(),
            );
            if let Some(reason) = route_rebuild_reason {
                if let Some(local) = planner.last_local_3d_path() {
                    if local.pts.len() >= 2 {
                        cached_macro_route = local.pts.clone();
                        cached_macro_jumps = local.jumps.clone();
                    }
                } else if let Some(af) = planner.air_field() {
                    if af.pts().len() >= 2 {
                        cached_macro_route = af.pts().to_vec();
                        cached_macro_jumps = vec![false; cached_macro_route.len().saturating_sub(1)];
                    }
                } else {
                    cached_macro_route = vec![player, goal_pos];
                    cached_macro_jumps = vec![false];
                }
                last_route_gen = corridor_gen;
                last_route_phase = phase.to_owned();
                if let Ok(mut t) = TELEMETRY.write() {
                    t.macro_route = cached_macro_route.clone();
                    t.route_gen = corridor_gen;
                    t.route_rebuild_reason = reason.to_owned();
                    t.counters.route_refreshes = t.counters.route_refreshes.saturating_add(1);
                }
            }

            let active_barrier = match combat_dir.action {
                CombatAction::Shoot { kind: TargetKind::DestructibleGrate, aim_point, .. }
                | CombatAction::Melee { kind: TargetKind::DestructibleGrate, aim_point, .. } => {
                    Some(wf_spatial::telemetry::InteractiveBarrier {
                        pos: aim_point,
                        kind: wf_spatial::telemetry::InteractiveBarrierKind::DestructibleGrate,
                    })
                }
                _ => eval_flags.active_barrier,
            };

            let bj_reject_now = plan
                .candidates
                .iter()
                .find(|c| !c.chosen && !c.reject_reason.is_empty())
                .map(|c| c.reject_reason.clone())
                .unwrap_or_default();

            let escape_active = plan.candidates.iter().any(|c| {
                c.chosen
                    && (c.reject_reason == "stuck_escape"
                        || c.reject_reason == "vertical_pit_escape"
                        || c.reject_reason == "crouch_overhang_escape"
                        || c.reject_reason == "shaft_lip_exit"
                        || c.name.contains('@'))
            });
            let horiz_escape_active = plan.candidates.iter().any(|c| {
                c.chosen
                    && (c.reject_reason == "stuck_escape"
                        || c.reject_reason == "crouch_overhang_escape"
                        || c.name.contains('@'))
            });
            if horiz_escape_active {
                last_escape_at = Some(Instant::now());
            }
            // Update telemetry & counters.
            let keys_wasd = {
                let mut t = TELEMETRY.write().unwrap();
                update_action_counters(&mut t.counters, prev_action_kind, plan.action);
                if non_blocking_buff_cast {
                    t.counters.speed_buffs = t.counters.speed_buffs.saturating_add(1);
                }
                if escape_active && !prev_escape_active {
                    t.counters.backtracks = t.counters.backtracks.saturating_add(1);
                }
                prev_escape_active = escape_active;
                prev_action_kind = Some(plan.action.kind_id());
                t.mode = plan.mode;
                t.action_name = plan.action.short_name().to_owned();
                t.mpc_ms = plan.compute_us as f32 / 1000.0;
                t.eval_branches = plan.eval_branches;
                t.min_clearance = plan.min_clearance;
                t.speed_scale = planner.calibrator.speed_scale;
                t.cur_speed = cur_speed;
                t.avg_speed = avg_speed;
                t.max_speed = max_speed;
                t.vy = vel[1];
                t.grounded = grounded;
                t.trajectory = plan.trajectory.clone();
                t.combat_snap_line = snap_line;
                t.goal = Some(goal_pos);
                t.stop_dist = d3(player, goal_pos);
                t.phase = phase.to_owned();
                t.tile_id = tile_id.clone();
                t.cam_vel = cam_vel_now;
                t.cam_accel = cam_accel_now;
                t.cam_vel_yaw = cam_vel_yaw_now;
                t.cam_vel_pitch = cam_vel_pitch_now;
                t.active_barrier = active_barrier;
                t.last_bj_reject = bj_reject_now.clone();
                t.completed_rotations = ee_state.completed_rotations;
                t.topology = topology;
                t.active_frame = effective_frame;
                t.detected_frame = cap_snap.frame;
                t.effective_frame = effective_frame;
                t.active_vehicle = cap_snap.vehicle;
                t.active_family = active_family_name;
                t.respawn_pits = director.barriers().session_pits().len();
                t.active_worker = active_worker_id;
                t.input_lease = lease_owner_now;
                t.guard_verdict = guard_verdict_str.clone();
                t.transition_state = transition_state;
                t.hold_zone_exempt_stuck = eval_flags.hold_zone_exempt_stuck;
                t.status = format!(
                    "{:?} · {} · {:.1} м/с",
                    plan.mode,
                    plan.action.short_name(),
                    cur_speed
                );
                t.keys_wasd_shift
            };

            let t_ms = run_t0.elapsed().as_millis() as u32;
            let ts_ms = replay::now_unix_ms();
            let dyn_obs_near = dynamics
                .iter()
                .filter(|d| {
                    let mid = [
                        (d.lo[0] + d.hi[0]) * 0.5,
                        (d.lo[1] + d.hi[1]) * 0.5,
                        (d.lo[2] + d.hi[2]) * 0.5,
                    ];
                    d3(player, mid) <= 5.0
                })
                .count();

            // Stream into WFS3 Run Replay via non-blocking `AsyncReplayWriter` (`0` FS I/O in control loop!).
            if active_run_id.is_some() {
                let world_ver = replay_tx.current_world_version();
                let route_ver = replay_tx.current_route_version();
                let (route_snap, mut dec_frame) = build_replay_records(
                    t_ms,
                    ts_ms,
                    world_ver,
                    route_ver,
                    player,
                    vel,
                    &matrix,
                    grounded,
                    keys_wasd,
                    phase,
                    &tile_id,
                    Some(goal_pos),
                    weapon_state.active_slot,
                    &plan,
                    &arb,
                    combat_target,
                    dynamics,
                    cam_vel_now,
                    cam_accel_now,
                    &cached_macro_route,
                    &cached_macro_jumps,
                    route_rebuild_reason.unwrap_or(""),
                    active_barrier,
                    topology,
                    effective_interact_gate,
                );
                dec_frame.dynamic_targets = collect_dynamic_targets(&snap.objects, player);
                dec_frame.active_worker = active_worker_id;
                dec_frame.input_lease = lease_owner_now;
                dec_frame.guard_verdict = guard_verdict_str;
                dec_frame.transition_state = transition_state;
                if route_rebuild_reason.is_some() {
                    if let Some(new_ver) = replay_tx.push_route(route_snap) {
                        dec_frame.route_version = new_ver;
                    }
                }
                let _ = replay_tx.try_send(ReplayEvent::DecisionTick(dec_frame));
            }

            // Record TraceSample for `wf-dev trace summary` and `POST /run`.
            if TRACE_RECORDING.load(Ordering::Relaxed) {
                let mut samples = TRACE_SAMPLES.lock().unwrap();
                if samples.len() >= MAX_TRACE_SAMPLES {
                    samples.remove(0);
                }
                samples.push(TraceSample {
                    ts_ms,
                    t_s: t_ms as f32 / 1000.0,
                    player,
                    speed: cur_speed,
                    grounded,
                    has_route: !plan.trajectory.is_empty(),
                    stuck: cur_speed < 0.5
                        && effective_interact_gate == InteractGate::None
                        && !eval_flags.hold_zone_exempt_stuck,
                    backtracking: false,
                    close_block: plan.min_clearance < CLOSE_BLOCK_CLEARANCE_M,
                    aiming: arb.camera_owner == CameraOwner::CombatFreeFrame,
                    bj_clear: plan.min_clearance,
                    roll_clear: plan.min_clearance,
                    stop_dist: d3(player, goal_pos),
                    keys: keys_wasd,
                    action: plan.action.short_name().to_owned(),
                    phase: phase.to_owned(),
                    bj_reject: bj_reject_now,
                    aim_reject: String::new(),
                    sector_id: tile_id,
                    goal_angle_deg: 0.0,
                    leg_idx: 0,
                    ceil_ok: true,
                    arc_ok: plan.min_clearance > 0.05,
                    route_mode: format!("{:?}", plan.mode),
                    route_gen: corridor_gen,
                    cam_vel: cam_vel_now,
                    cam_accel: cam_accel_now,
                    dyn_obs_near,
                });
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay::{ReplayStore, ReplayWriter};

    #[test]
    fn wfs3_replay_round_trip_from_tas_plan() {
        let tmp = std::env::temp_dir().join(format!(
            "wf_tas_wfs3_test_{}_{}",
            std::process::id(),
            replay::now_unix_ms()
        ));
        let _ = std::fs::remove_dir_all(&tmp);

        let mut writer = ReplayWriter::create(&tmp, "tas_unit_01", "TAS Test", "tas")
            .expect("create ReplayWriter");

        let plan = TasMpcPlan {
            action: TasAction::BulletJump { yaw: 0.35, pitch: 0.42 },
            trajectory: vec![[0.0, 0.0, 0.0], [2.5, 1.2, 4.0], [5.5, 1.8, 8.5]],
            compute_us: 640,
            eval_branches: 128,
            min_clearance: 1.35,
            mode: MoveMode::ParkourAir,
            best_cost: 2.1,
            candidates: vec![wf_spatial::telemetry::ManeuverCandidate {
                name: "BulletJump".into(),
                feasible: true,
                reject_reason: String::new(),
                progress_rate: 18.0,
                chosen: true,
            }],
        };
        let arb = ArbiterTelemetry {
            camera_owner: CameraOwner::MovementImpulse,
            flick_state: FlickState::Idle,
            frame_dt_ms: 11.5,
            phase_ms: 18.4,
            px_per_rad_x: 430.0,
            px_per_rad_y: 425.0,
            interact_gate: InteractGate::None,
            flick_suppressed_by_impulse: false,
            flick_timed_out: false,
        };
        let matrix = wf_autopilot::matrix_from_yaw_pitch(0.35, 0.20);
        let macro_pts = vec![[0.0, 0.0, 0.0], [20.0, 1.0, 30.0]];
        let sector = sector_id_for_pos([0.0, 0.0, 0.0]);
        let prev_hud = wf_mem::latest_hud_waypoint();
        *wf_mem::LIVE_HUD_WAYPOINT.write().unwrap() = Some(wf_mem::HudDoorwayWaypoint {
            pos: [12.0, 1.5, 18.0],
            kind: wf_proto::HudWaypointKind::Doorway,
            updated_at: Instant::now(),
            source: "test_hud".to_owned(),
        });
        let (route, frame) = build_replay_records(
            120,
            1_700_000_000_120,
            0,
            0,
            [0.0, 0.0, 0.0],
            [4.0, 5.0, 12.0],
            &matrix,
            false,
            [true, false, false, false, true],
            "Захват",
            &sector,
            Some([20.0, 1.0, 30.0]),
            WeaponSlot::Primary,
            &plan,
            &arb,
            Some([8.0, 1.5, 14.0]),
            Vec::new(),
            3.2,
            12.5,
            &macro_pts,
            &[false],
            "initial",
            None,
            wf_proto::WorldTopology::Landscape,
            InteractGate::None,
        );
        *wf_mem::LIVE_HUD_WAYPOINT.write().unwrap() = prev_hud;

        writer.push_route(route).expect("push_route");
        writer.push_frame(frame).expect("push_frame");
        let dir = writer.dir().to_path_buf();
        writer.finish("test_ok").expect("finish");

        let loaded = ReplayStore::load(&dir).expect("ReplayStore::load");
        assert_eq!(loaded.meta.stop_reason, "test_ok");
        assert_eq!(loaded.routes.len(), 1);
        assert_eq!(loaded.routes[0].pts, macro_pts);
        assert_eq!(loaded.routes[0].rebuild_reason, "initial");
        assert_eq!(loaded.frames.len(), 1);
        let f = &loaded.frames[0];
        assert_eq!(f.sector_id, "sec_0_0");
        assert_eq!(f.action, format!("{:?}", plan.action));
        assert_eq!(f.maneuver_phase, format!("{:?}", plan.mode));
        assert_eq!(f.camera_owner, "MovementImpulse");
        assert_eq!(f.candidates.len(), 1);
        assert!((f.cam_vel - 3.2).abs() < 1e-3);
        assert!((f.cam_accel - 12.5).abs() < 1e-3);
        assert_eq!(f.arc_probes.len(), 1);
        assert_eq!(f.arc_probes[0].points, plan.trajectory);
        assert!(f.arc_probes[0].clear);
        assert!((f.mpc_ms - 0.64).abs() < 1e-3);
        assert_eq!(f.eval_branches, 128);
        assert_eq!(f.topology, "Landscape");
        let wp = f.hud_waypoint.as_ref().expect("hud_waypoint populated");
        assert_eq!(wp.pos, [12.0, 1.5, 18.0]);
        assert_eq!(wp.kind, wf_proto::HudWaypointKind::Doorway);
        assert_eq!(wp.source, "test_hud");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn sector_id_for_pos_quantizes_32m_grid_deterministically() {
        assert_eq!(sector_id_for_pos([0.0, 0.0, 0.0]), "sec_0_0");
        assert_eq!(sector_id_for_pos([31.9, 12.0, 31.9]), "sec_0_0");
        assert_eq!(sector_id_for_pos([32.0, -5.0, 64.5]), "sec_1_2");
        assert_eq!(sector_id_for_pos([-0.1, 0.0, -32.1]), "sec_-1_-2");
    }

    #[test]
    fn track_session_respawn_pit_records_deduped_ram_pits_and_ignores_normal_or_operator_motion() {
        let mut barriers = wf_autopilot::director::WorldBarrierWorker::new();
        let goal = [40.0, 0.0, 0.0];

        // Normal forward step (< 6 m) does not record a pit.
        assert!(!barriers.track_respawn_pit(
            Some([10.0, 0.0, 0.0]),
            [12.0, 0.0, 0.0],
            goal,
            None,
            false,
            false,
        ));
        assert!(barriers.session_pits().is_empty());

        // Operator Void Sling jump (>= 6 m) is ignored.
        assert!(!barriers.track_respawn_pit(
            Some([10.0, -4.0, 0.0]),
            [2.0, 1.0, 0.0],
            goal,
            Some([10.5, -3.5, 0.0]),
            true,
            false,
        ));
        assert!(barriers.session_pits().is_empty());

        // Upward BulletJump / wind-tunnel jump (>= 6 m, moving forward or upward without pit fall)
        // must NEVER be misclassified as a RespawnPit that seals the room!
        assert!(!barriers.track_respawn_pit(
            Some([10.0, -4.0, 0.0]),
            [15.0, 2.0, 0.0],
            goal,
            None,
            false,
            false,
        ));
        assert!(barriers.session_pits().is_empty());

        // Warframe fade-to-black respawn teleport backward & upward records a pit at `last_drop_pos`.
        assert!(barriers.track_respawn_pit(
            Some([14.0, -6.0, 2.0]),
            [4.0, 0.5, 1.0],
            goal,
            Some([13.0, -4.0, 2.0]),
            false,
            false,
        ));
        assert_eq!(barriers.session_pits().len(), 1);
        assert!((barriers.session_pits()[0].lo[0] - 10.2).abs() < 1e-4);
        assert!((barriers.session_pits()[0].hi[0] - 15.8).abs() < 1e-4);

        // Second pit reset within 3 m XZ deduplicates instead of growing `session_pits`.
        assert!(barriers.track_respawn_pit(
            Some([14.5, -5.5, 2.5]),
            [4.0, 0.5, 1.0],
            goal,
            Some([14.0, -4.0, 2.5]),
            false,
            false,
        ));
        assert_eq!(barriers.session_pits().len(), 1);
    }

    #[test]
    fn synthetic_3d_chronic_hotspots_escape_cleanly_and_obey_route_and_camera_slas() {
        // Scene 1: Low-ceiling overhang corridor (former oscillation hotspot).
        let mut overhang_b = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        overhang_b
            .add_static_box([-10.0, -1.0, -8.0], [40.0, 0.0, 8.0]) // floor
            .add_static_box([-10.0, 0.0, -5.0], [40.0, 6.0, -4.0]) // south wall
            .add_static_box([-10.0, 0.0, 4.0], [40.0, 6.0, 5.0]) // north wall
            .add_static_box([6.0, 2.6, -4.0], [12.0, 6.0, 4.0]); // low overhang at y=2.6m
        let overhang_geom = overhang_b.build();

        // Scene 2: Wall-pin chicane with a blocking partition wall + solid dynamic pillar.
        let mut chicane_b = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        chicane_b
            .add_static_box([-6.0, -1.0, -8.0], [36.0, 0.0, 12.0]) // floor
            .add_static_box([-6.0, 0.0, -7.0], [36.0, 6.0, -6.0]) // south wall
            .add_static_box([-6.0, 0.0, 10.0], [36.0, 6.0, 11.0]) // north wall
            .add_static_box([-6.0, 0.0, -7.0], [-5.0, 6.0, 11.0]) // west wall
            .add_static_box([3.5, 0.0, -6.0], [4.5, 6.0, 3.0]); // blocking partition (gap z=3..10)
        let chicane_geom = chicane_b.build();
        let chicane_dynamics = vec![wf_spatial::physx::DynamicObstacle {
            lo: [10.0, 0.0, 5.5],
            hi: [11.2, 3.5, 6.7],
            kind: wf_spatial::physx::DynamicObstacleKind::TallPillar,
            pose: None,
            shape: None,
        }];

        let cases: [(&str, &wf_spatial::physx::Geometry, &[wf_spatial::physx::DynamicObstacle], [f32; 3], [f32; 3]); 2] = [
            ("overhang_corridor", &overhang_geom, &[], [0.0, 0.0, 0.0], [26.0, 0.0, 0.0]),
            ("wall_pin_chicane", &chicane_geom, &chicane_dynamics, [0.0, 0.0, 0.0], [22.0, 0.0, 0.0]),
        ];

        for (name, coll, dynamics, start_pos, goal) in cases {
            let world_ref = TasWorldRef {
                geom: Some(coll),
                dynamics,
                pits: &[],
            };

            let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        // Require 1.2 s (24 ticks @ 20 Hz) to accept a 180 deg HUD waypoint back-flip during live
        // runs so Orokin two-door rooms never ping-pong the bot back and forth across the midline.
        planner.hud_waypoint.cfg.back_flip_confirm_ticks = 24;
            planner.nav_mode = wf_autopilot::NavigationMode::HudWaypointLocal3D;
            let mut arbiter = TasInputArbiter::new();
            let mut st = AgentState::new_grounded(start_pos);
            let origin = st.pos;
            let mut yaw = 0.0f32;
            let mut pitch = 0.0f32;
            let mut prev_cam_fwd: Option<[f32; 3]> = None;
            let mut prev_cam_vel = 0.0f32;
            let mut max_cam_accel = 0.0f32;

            // Simulate 8.0 s (160 planner ticks at 20 Hz, 12 arbiter sub-ticks of 4 ms per 50 ms step).
            for tick in 0..160u64 {
                let plan = planner.plan_step_hud_dt(&st, Some(goal), 0.05, &world_ref);
                let to_next = plan.trajectory.get(1).copied().unwrap_or(goal);
                let move_dir = [to_next[0] - st.pos[0], to_next[1] - st.pos[1], to_next[2] - st.pos[2]];

                for sub in 0..12u64 {
                    let now_ms = tick * 50 + sub * 4;
                    let mat = wf_autopilot::matrix_from_yaw_pitch(yaw, pitch);
                    let matrix_seq = (now_ms / 12) + 1;
                    let inp = ArbiterTickInput {
                        now_ms,
                        matrix_seq,
                        camera_matrix: mat,
                        player_pos: st.pos,
                        grounded: st.grounded,
                        in_operator: false,
                        hp: 100.0,
                        action: Some(plan.action),
                        move_dir,
                        next_impulse_in_ms: if plan.action.needs_camera_impulse() { 0.0 } else { 180.0 },
                        combat: CombatDirective::default(),
                        interact_gate: InteractGate::None,
                    };
                    let (frame, _) = arbiter.step_cursor_mode(&inp, wf_proto::CursorMode::Relative3DCamera);
                    let dyaw = frame.mouse_dx as f32 / 420.0;
                    let dpitch = -(frame.mouse_dy as f32) / 420.0;
                    yaw += dyaw;
                    pitch = (pitch + dpitch).clamp(-1.3, 1.3);
                }

                let mat_after = wf_autopilot::matrix_from_yaw_pitch(yaw, pitch);
                if let Some(basis) = wf_autopilot::tas_arbiter::camera_basis_from_matrix(&mat_after) {
                    if let Some(pf) = prev_cam_fwd {
                        let dot = (pf[0] * basis.fwd3[0] + pf[1] * basis.fwd3[1] + pf[2] * basis.fwd3[2])
                            .clamp(-1.0, 1.0);
                        let v = dot.acos() / 0.05;
                        if tick >= 2 {
                            let a = ((v - prev_cam_vel) / 0.05).abs();
                            max_cam_accel = max_cam_accel.max(a);
                        }
                        prev_cam_vel = v;
                    }
                    prev_cam_fwd = Some(basis.fwd3);
                }

                let phys_act = match plan.action {
                    TasAction::BulletJump { yaw: y, .. } if !st.grounded => {
                        TasAction::Sprint { dir: [y.sin(), y.cos()] }
                    }
                    TasAction::GroundRoll { dir } if !st.grounded => TasAction::Sprint { dir },
                    other => other,
                };
                let stepped = planner.physics.step_action(
                    &st,
                    phys_act,
                    0.05,
                    0.05,
                    planner.profile,
                    &world_ref,
                    false,
                );
                st = stepped.state;
                if st.grounded {
                    st.air_jumps = 1;
                    st.air_roll_ok = true;
                }
            }

            let net_disp = d3(origin, st.pos);
            let rebuilds = planner.air_field_gen();
            assert!(
                net_disp >= 8.0,
                "synthetic scene {name} must advance cleanly (got net_disp={net_disp:.2}m from {origin:?} -> {:?})",
                st.pos
            );
            assert!(
                rebuilds <= 25,
                "synthetic scene {name} air_field rebuilds={rebuilds} exceeded SLA <= 25"
            );
            assert!(
                max_cam_accel <= 75.0 + 1.5,
                "synthetic scene {name} cam_accel_max={max_cam_accel:.2} rad/s^2 exceeded SLA <= 75 rad/s^2"
            );
        }
    }

    #[test]
    fn capture_chase_with_suppress_side_combat_still_targets_capture_npc() {
        let mk = |kind: &str, pos: [f32; 3], cats: &[&str]| Object {
            pos,
            head: Some([pos[0], pos[1] + 1.5, pos[2]]),
            kind: kind.to_owned(),
            hierarchy: vec![kind.to_owned()],
            categories: cats.iter().map(|s| (*s).to_owned()).collect(),
            rarity: wf_mem::Rarity::Common,
            projected: None,
            distance: 10.0,
            service: false,
        };
        let objs = vec![
            mk("CaptureTargetObjectiveMarker", [10.0, 0.0, 0.0], &["objectives"]),
            mk("CorruptedCrewman", [10.4, 0.0, 0.2], &["enemies"]),
            mk("CorruptedLancer", [25.0, 0.0, 0.0], &["enemies"]),
        ];
        let cands = collect_combat_candidates(
            &objs,
            [2.0, 0.0, 0.0],
            wf_proto::TaskAtomKind::ChaseKill,
            &TypedMissionFlags {
                suppress_side_combat: true,
                ..TypedMissionFlags::default()
            },
            InteractGate::None,
        );
        assert_eq!(cands.len(), 1, "only CaptureTarget must remain, got {cands:?}");
        assert_eq!(cands[0].kind, TargetKind::CaptureTarget);
        assert_eq!(cands[0].vel, [2.0, 0.0, 0.0]);
    }

    #[test]
    fn downed_capture_target_during_interact_objective_suppresses_combat() {
        let mk = |kind: &str, pos: [f32; 3], cats: &[&str]| Object {
            pos,
            head: Some([pos[0], pos[1] + 1.5, pos[2]]),
            kind: kind.to_owned(),
            hierarchy: vec![kind.to_owned()],
            categories: cats.iter().map(|s| (*s).to_owned()).collect(),
            rarity: wf_mem::Rarity::Common,
            projected: None,
            distance: 5.8,
            service: false,
        };
        let objs = vec![
            mk("CaptureTargetObjectiveNoKillMarker", [67.1, -0.3, -121.7], &["objectives"]),
            mk("CorpusCaptureTargetAvatar", [66.9, -0.4, -121.8], &["enemies"]),
            mk("OrokinVentGrate", [65.0, -2.0, -122.0], &[]),
        ];
        // Even when > 2.3 m away (`InteractGate::None`), InteractObjective must never shoot an
        // already-downed CaptureTarget (repro `tas_1796320384431`).
        let cands = collect_combat_candidates(
            &objs,
            [0.0; 3],
            wf_proto::TaskAtomKind::InteractObjective,
            &TypedMissionFlags {
                suppress_side_combat: true,
                ..TypedMissionFlags::default()
            },
            InteractGate::None,
        );
        assert_eq!(cands.len(), 1, "only DestructibleGrate may be targeted during InteractObjective");
        assert_eq!(cands[0].kind, TargetKind::DestructibleGrate);
    }

    #[test]
    fn guard_deny_or_sprint_only_downgrades_ballistic_impulse_to_sprint() {
        let bj = TasAction::BulletJump { yaw: 0.0, pitch: 0.72 };
        let downgraded = apply_guard_action_policy(bj, [0.6, 0.0, 0.8], false, true, false, false);
        assert!(
            matches!(downgraded, Some(TasAction::Sprint { dir }) if (dir[0] - 0.6).abs() < 1e-3 && (dir[1] - 0.8).abs() < 1e-3),
            "GuardVerdict::Deny / sprint_only must downgrade BulletJump to Sprint, got {downgraded:?}"
        );
        // Normal Allow keeps BulletJump untouched.
        assert_eq!(
            apply_guard_action_policy(bj, [0.6, 0.0, 0.8], false, false, false, false),
            Some(bj)
        );
        // ReleaseAll always returns None.
        assert_eq!(
            apply_guard_action_policy(bj, [0.6, 0.0, 0.8], true, true, false, false),
            None
        );
    }

    #[test]
    fn default_hack_mode_is_cipher_only() {
        assert_eq!(default_director_cfg().hack_mode, wf_proto::HackMode::CipherOnly);
        assert_eq!(
            TasConfig::default().director_cfg.hack_mode,
            wf_proto::HackMode::CipherOnly
        );
    }

    #[test]
    fn toml_config_overrides_keybinds_hack_mode_and_runtime_fields() {
        let mut cfg = TasConfig::default();
        cfg.apply_toml_subset(
            r#"
            # headless config
            toggle_autopilot = "F8"
            profile = "TitaniaFlight"
            hack_mode = "manual"
            target_rotations = 4
            bounty_tier = 9
            combat_on = false
            autofire = false
            record_replay = false
            auto_accept_hub_bounty = false
            bounty_repeat = false
            unknown_key = "ignored"
            "#,
        );
        assert_eq!(cfg.hotkey, 0x77);
        assert_eq!(cfg.profile, MovementProfile::TitaniaFlight);
        assert_eq!(cfg.director_cfg.hack_mode, wf_proto::HackMode::ManualSolverOnly);
        assert_eq!(cfg.director_cfg.target_rotations, 4);
        assert_eq!(cfg.director_cfg.bounty_tier, 5);
        assert!(!cfg.combat_on);
        assert!(!cfg.autofire);
        assert!(!cfg.record_replay);
        assert!(!cfg.director_cfg.auto_accept_hub_bounty);
        assert!(!cfg.director_cfg.bounty_repeat);
    }

    #[test]
    fn parse_vk_code_handles_function_keys_end_and_letters() {
        assert_eq!(parse_vk_code("F6"), Some(0x75));
        assert_eq!(parse_vk_code("f8"), Some(0x77));
        assert_eq!(parse_vk_code("F12"), Some(0x7B));
        assert_eq!(parse_vk_code("End"), Some(0x23));
        assert_eq!(parse_vk_code("Y"), Some(0x59));
        assert_eq!(parse_vk_code("bad_key"), None);
    }

    #[test]
    fn default_tas_config_disables_operator_and_uses_universal_parkour() {
        let cfg = TasConfig::default();
        assert_eq!(cfg.profile, MovementProfile::UniversalParkour);
        assert!(!cfg.locomotion.allow_operator);
        assert!(!cfg.mpc_cfg.allow_operator);
        assert!(!default_live_mpc_cfg().allow_operator);
        assert!(cfg.locomotion.allow_archwing);
        assert!(cfg.locomotion.allow_kdrive);
        assert_eq!(cfg.locomotion.frame_source, wf_proto::FrameSourceMode::Auto);
    }

    #[test]
    fn locomotion_toml_save_and_load_roundtrip_preserves_other_keys() {
        let dir = std::env::temp_dir().join(format!(
            "warframe_tas_toml_roundtrip_{}",
            std::process::id()
        ));
        let path = dir.join("tas.toml");
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(
            &path,
            "# user comment\ntoggle_autopilot = \"F8\"\nhack_mode = \"manual\"\nallow_operator = true\ncombat_on = false\n",
        )
        .unwrap();

        let mut policy = wf_proto::LocomotionPolicy::default_const();
        policy.allow_operator = false;
        policy.allow_archwing = false;
        policy.allow_kdrive = true;
        policy.frame_source = wf_proto::FrameSourceMode::Manual(wf_proto::FrameKind::Wukong);
        policy.frames.titania = false;
        policy.frames.zephyr = false;

        save_locomotion_to_toml(&path, &policy).expect("atomic save succeeds");

        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("# user comment"));
        assert!(saved.contains("toggle_autopilot = \"F8\""));
        assert!(saved.contains("hack_mode = \"manual\""));
        assert!(saved.contains("combat_on = false"));

        let mut reloaded = TasConfig::default();
        reloaded.apply_toml_subset(&saved);
        assert_eq!(reloaded.hotkey, 0x77);
        assert_eq!(
            reloaded.director_cfg.hack_mode,
            wf_proto::HackMode::ManualSolverOnly
        );
        assert!(!reloaded.combat_on);
        assert_eq!(reloaded.locomotion, policy);
        assert!(!reloaded.mpc_cfg.allow_operator);
        assert!(!reloaded.mpc_cfg.allow_titania);
        assert!(!reloaded.mpc_cfg.allow_zephyr);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn adr0021_wiring_unifies_close_block_threshold_and_forwards_rebuild_reason() {
        assert_eq!(
            resolve_route_rebuild_reason(u64::MAX, 1, "", "Захват", "initial"),
            Some("initial")
        );
        assert_eq!(
            resolve_route_rebuild_reason(1, 1, "Захват", "Эвакуация", "off_path"),
            Some("phase_switch")
        );
        assert_eq!(
            resolve_route_rebuild_reason(1, 2, "Эвакуация", "Эвакуация", "target_shifted"),
            Some("target_shifted")
        );
        assert_eq!(
            resolve_route_rebuild_reason(2, 2, "Эвакуация", "Эвакуация", "target_shifted"),
            None
        );

        let mk_plan = |min_clearance: f32| TasMpcPlan {
            action: TasAction::Sprint { dir: [1.0, 0.0] },
            trajectory: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0]],
            compute_us: 100,
            eval_branches: 8,
            min_clearance,
            mode: MoveMode::ParkourGround,
            best_cost: 1.0,
            candidates: Vec::new(),
        };
        let arb = ArbiterTelemetry::default();
        let mat = wf_autopilot::matrix_from_yaw_pitch(0.0, 0.0);
        let (_, tight) = build_replay_records(
            0, 0, 0, 0, [0.0; 3], [0.0; 3], &mat, true, [false; 5], "Захват", "sec_0_0",
            None, WeaponSlot::Primary, &mk_plan(0.44), &arb, None, Vec::new(), 0.0, 0.0,
            &[], &[], "", None, wf_proto::WorldTopology::Indoor, InteractGate::None,
        );
        let (_, clear) = build_replay_records(
            0, 0, 0, 0, [0.0; 3], [0.0; 3], &mat, true, [false; 5], "Захват", "sec_0_0",
            None, WeaponSlot::Primary, &mk_plan(0.45), &arb, None, Vec::new(), 0.0, 0.0,
            &[], &[], "", None, wf_proto::WorldTopology::Indoor, InteractGate::None,
        );
        assert!(tight.close_block, "min_clearance=0.44 must set close_block (< 0.45)");
        assert!(!clear.close_block, "min_clearance=0.45 must not set close_block");
    }

    #[test]
    fn disallow_operator_blocks_transference_toggle_even_when_in_operator() {
        assert_eq!(
            apply_guard_action_policy(
                TasAction::TransferenceToggle,
                [0.0, 0.0, 1.0],
                false,
                false,
                true,
                false,
            ),
            None,
            "allow_operator=false must block TransferenceToggle even when snap.in_operator=true"
        );
        assert_eq!(
            apply_guard_action_policy(
                TasAction::TransferenceToggle,
                [0.0, 0.0, 1.0],
                false,
                false,
                false,
                false,
            ),
            None
        );
        assert_eq!(
            apply_guard_action_policy(
                TasAction::TransferenceToggle,
                [0.0, 0.0, 1.0],
                false,
                false,
                true,
                true,
            ),
            Some(TasAction::TransferenceToggle)
        );
        assert!(
            !allow_transference_queue(false, true, true),
            "force_exit_op must never queue TransferenceToggle when allow_operator=false"
        );
        assert!(
            !allow_transference_queue(false, true, false),
            "PENDING_TRANSFERENCE must never queue TransferenceToggle when allow_operator=false"
        );
        assert!(allow_transference_queue(true, true, true));
        assert!(allow_transference_queue(true, false, false));
        assert!(!allow_transference_queue(true, false, true));
    }

    #[test]
    fn post_escape_window_suppresses_ballistic_impulse_for_600ms() {
        let t0 = Instant::now();
        assert!(!should_suppress_ballistic_impulse(false, None, None, t0));
        assert!(
            should_suppress_ballistic_impulse(false, None, Some(t0), t0),
            "immediately after EscapeSolver finishes, suppress_ballistic_impulse must be true"
        );
        assert!(
            should_suppress_ballistic_impulse(
                false,
                None,
                Some(t0),
                t0 + Duration::from_millis(599),
            ),
            "within 0.60 s post-escape window, suppress_ballistic_impulse must remain true"
        );
        assert!(
            !should_suppress_ballistic_impulse(
                false,
                None,
                Some(t0),
                t0 + Duration::from_millis(600),
            ),
            "at 0.60 s after EscapeSolver finishes, post-escape suppression must expire"
        );
    }
}

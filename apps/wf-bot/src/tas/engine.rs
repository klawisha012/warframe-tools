//! Live TAS runtime engine for `warframe-tas.exe`:
//! - 60 Hz planner thread: reads world statics + `MissionDirector`, steps `NavV2Pipeline` + `TasCombat`,
//!   records `WFS3` `Run Replay` archives via `AsyncReplayWriter` (throttled ~20 Hz), and publishes directives.
//! - 250 Hz arbiter thread: tracks `LIVE` matrix sequence counter, steps `PredictiveInputArbiter`, and
//!   dispatches minimal AT Set 1 scan codes + mouse deltas via Win32 `SendInput`.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use wf_spatial::d3;
use wf_spatial::telemetry::ArcProbe;
use wf_autopilot::abilities::{DesyncCorrection, DesyncObserver};
use wf_autopilot::goal_router::{CorridorRebuildEvent, TelemetrySanitizer};
use wf_autopilot::nav_v2::{
    ArrivalTargetKind, FlatInputOwner, NavV2Pipeline, NavV2TickInput, NavV2TickOutput,
    PolicyAdapter, PredictiveArbiterInput, PredictiveInputArbiter, SkillDirective, SkillState,
    SCAN_ARCHWING_LAUNCHER, SCAN_KDRIVE_LAUNCHER,
};
use wf_autopilot::session_hazards::{SessionHazard, SessionHazardKind};
use wf_autopilot::tas_arbiter::{
    angular_error_to_dir, camera_basis_from_matrix, compute_ground_wasd, SCAN_1, SCAN_2, SCAN_3,
    SCAN_4, SCAN_5, SCAN_A, SCAN_D, SCAN_E, SCAN_F, SCAN_R, SCAN_S, SCAN_SHIFT, SCAN_SPACE, SCAN_W,
};
use wf_autopilot::tas_combat::{FireMode, EYE_HEIGHT_M};
use wf_autopilot::{
    AgentState, ArbiterTelemetry, CameraOwner, CombatAction, CombatCandidate, CombatDirective,
    CombatEvalInput, FlickState, InteractGate, MoveMode, MovementProfile, SpeedCalibrator,
    TargetKind, TasAction, TasCombat, TasPhysics, WeaponSlot, WeaponState,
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

pub type TasConfig = crate::tas::config::UnifiedTasConfig;

pub const fn default_director_cfg() -> DirectorConfig {
    DirectorConfig {
        target_rotations: 1,
        hack_mode: wf_proto::HackMode::CipherOnly,
        bounty_tier: 1,
        auto_accept_hub_bounty: true,
        bounty_repeat: true,
        endless_vote_mode: wf_proto::EndlessVoteMode::Off,
        endless_min_waves: 5,
    }
}

const ENDLESS_VOTE_SETTLE_MS: u64 = 120;
const ENDLESS_VOTE_CLICK_WINDOW_MS: u64 = 300;
const ENDLESS_VOTE_MEM_POLL_MS: u64 = 80;

pub static LIVE_ENDLESS_PROMPT_OPEN: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EndlessVoteStep {
    Idle,
    Waiting,
    Click { extract: bool },
}

/// One-shot per-prompt state machine so standalone endless voting waits for `DefenseReward.swf`
/// fade-in, clicks the target button once, and releases the cursor during multiplayer countdowns.
#[derive(Default)]
struct EndlessVoteTracker {
    active_seq: u32,
    opened_at: Option<Instant>,
    voted_seq: Option<u32>,
}

impl EndlessVoteTracker {
    fn step(
        &mut self,
        prompt_open: bool,
        prompt_seq: u32,
        choice: Option<bool>,
        now: Instant,
    ) -> EndlessVoteStep {
        if !prompt_open {
            self.opened_at = None;
            return EndlessVoteStep::Idle;
        }
        let Some(extract) = choice else {
            return EndlessVoteStep::Idle;
        };
        if self.voted_seq == Some(prompt_seq) {
            return EndlessVoteStep::Idle;
        }
        if self.opened_at.is_none() || self.active_seq != prompt_seq {
            self.active_seq = prompt_seq;
            self.opened_at = Some(now);
        }
        let elapsed_ms = now
            .saturating_duration_since(self.opened_at.unwrap_or(now))
            .as_millis() as u64;
        if elapsed_ms < ENDLESS_VOTE_SETTLE_MS {
            EndlessVoteStep::Waiting
        } else if elapsed_ms < ENDLESS_VOTE_SETTLE_MS + ENDLESS_VOTE_CLICK_WINDOW_MS {
            EndlessVoteStep::Click { extract }
        } else {
            self.voted_seq = Some(prompt_seq);
            EndlessVoteStep::Idle
        }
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

pub fn parse_vk_code(name: &str) -> Option<u32> {
    let s = name.trim().to_ascii_uppercase();
    if let Some(rest) = s.strip_prefix('F') {
        if let Ok(n) = rest.parse::<u32>() {
            if (1..=12).contains(&n) {
                return Some(0x6F + n);
            }
        }
    }
    if let Some(rest) = s.strip_prefix("NUMPAD").or_else(|| s.strip_prefix("NUM")) {
        if let Ok(n) = rest.parse::<u32>() {
            if n <= 9 {
                return Some(0x60 + n);
            }
        }
    }
    match s.as_str() {
        "BACKSPACE" | "BACK" => Some(0x08),
        "TAB" => Some(0x09),
        "ENTER" | "RETURN" => Some(0x0D),
        "PAUSE" => Some(0x13),
        "CAPSLOCK" | "CAPS" => Some(0x14),
        "ESC" | "ESCAPE" => Some(0x1B),
        "SPACE" => Some(0x20),
        "PAGEUP" | "PGUP" => Some(0x21),
        "PAGEDOWN" | "PGDN" => Some(0x22),
        "END" => Some(0x23),
        "HOME" => Some(0x24),
        "LEFT" => Some(0x25),
        "UP" => Some(0x26),
        "RIGHT" => Some(0x27),
        "DOWN" => Some(0x28),
        "INSERT" | "INS" => Some(0x2D),
        "DELETE" | "DEL" => Some(0x2E),
        ";" => Some(0xBA),
        "=" => Some(0xBB),
        "," => Some(0xBC),
        "-" => Some(0xBD),
        "." => Some(0xBE),
        "/" => Some(0xBF),
        "`" => Some(0xC0),
        "[" => Some(0xDB),
        "\\" => Some(0xDC),
        "]" => Some(0xDD),
        "'" => Some(0xDE),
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

/// Normalizes a valid key name into its canonical display/TOML form.
pub fn normalize_key_name(name: &str) -> Option<String> {
    let s = name.trim().to_ascii_uppercase();
    if let Some(rest) = s.strip_prefix('F') {
        if let Ok(n) = rest.parse::<u32>() {
            if (1..=12).contains(&n) {
                return Some(format!("F{n}"));
            }
        }
    }
    if let Some(rest) = s.strip_prefix("NUMPAD").or_else(|| s.strip_prefix("NUM")) {
        if let Ok(n) = rest.parse::<u32>() {
            if n <= 9 {
                return Some(format!("Numpad{n}"));
            }
        }
    }
    let canon = match s.as_str() {
        "BACKSPACE" | "BACK" => "Backspace",
        "TAB" => "Tab",
        "ENTER" | "RETURN" => "Enter",
        "PAUSE" => "Pause",
        "CAPSLOCK" | "CAPS" => "CapsLock",
        "ESC" | "ESCAPE" => "Escape",
        "SPACE" => "Space",
        "PAGEUP" | "PGUP" => "PageUp",
        "PAGEDOWN" | "PGDN" => "PageDown",
        "END" => "End",
        "HOME" => "Home",
        "LEFT" => "Left",
        "UP" => "Up",
        "RIGHT" => "Right",
        "DOWN" => "Down",
        "INSERT" | "INS" => "Insert",
        "DELETE" | "DEL" => "Delete",
        ";" | "=" | "," | "-" | "." | "/" | "`" | "[" | "\\" | "]" | "'" => return Some(s),
        _ => {
            let b = s.as_bytes();
            if b.len() == 1 && (b[0].is_ascii_uppercase() || b[0].is_ascii_digit()) {
                return Some(s);
            }
            return None;
        }
    };
    Some(canon.to_owned())
}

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
    let mut cfg = TasConfig::default_const();
    cfg.locomotion = *policy;
    cfg.save_locomotion_atomic(path)
        .map_err(|e| format!("save {}: {e}", path.display()))
}

pub fn save_default_tas_toml(policy: &wf_proto::LocomotionPolicy) -> Result<(), String> {
    save_locomotion_to_toml(&tas_toml_path(), policy)
}

/// Atomically writes all persisted `TasConfig` fields (plus optional ESP state) to `path`.
pub fn save_all_to_toml(
    path: &std::path::Path,
    cfg: &TasConfig,
    esp: Option<&wf_proto::EspConfigDto>,
) -> Result<(), String> {
    cfg.save_all_atomic(path, esp)
        .map_err(|e| format!("save {}: {e}", path.display()))
}

pub fn save_all_default_tas_toml(esp: Option<&wf_proto::EspConfigDto>) -> Result<(), String> {
    let cfg = CONFIG.lock().unwrap().clone();
    save_all_to_toml(&tas_toml_path(), &cfg, esp)
}

pub fn save_selected_default_tas_toml(keys: &[String]) -> Result<(), String> {
    let cfg = CONFIG.lock().unwrap().clone();
    let path = tas_toml_path();
    cfg.save_selected_keys_atomic(&path, keys)
        .map_err(|e| format!("save {}: {e}", path.display()))
}

static KEYBINDS: OnceLock<RwLock<wf_proto::KeybindsConfig>> = OnceLock::new();
static KEYBINDS_GEN: AtomicU64 = AtomicU64::new(0);
static HOTKEY_CAPTURE_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
static KEYBINDS_TOML_OVERRIDE: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

fn keybinds_lock() -> &'static RwLock<wf_proto::KeybindsConfig> {
    KEYBINDS.get_or_init(|| RwLock::new(wf_proto::KeybindsConfig::default()))
}

#[cfg(test)]
pub(crate) fn set_keybinds_toml_path_override(path: Option<std::path::PathBuf>) {
    *KEYBINDS_TOML_OVERRIDE.lock().unwrap_or_else(|e| e.into_inner()) = path;
}

pub fn keybinds_toml_path() -> std::path::PathBuf {
    if let Some(p) = KEYBINDS_TOML_OVERRIDE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
    {
        return p;
    }
    if let Some(p) = std::env::var_os("WF_KEYBINDS_CONFIG") {
        return std::path::PathBuf::from(p);
    }
    #[cfg(test)]
    {
        return std::env::temp_dir()
            .join(format!("warframe_keybinds_test_{}.toml", std::process::id()));
    }
    #[cfg(not(test))]
    std::path::PathBuf::from("config/keybinds.toml")
}

pub fn current_keybinds() -> wf_proto::KeybindsConfig {
    keybinds_lock().read().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn keybinds_generation() -> u64 {
    KEYBINDS_GEN.load(Ordering::Acquire)
}

/// Temporarily suppresses global hotkey firing while the GUI records a key press (15 s TTL).
pub fn set_hotkey_capture_active(active: bool) {
    let until = if active {
        replay::now_unix_ms().saturating_add(15_000)
    } else {
        0
    };
    HOTKEY_CAPTURE_UNTIL_MS.store(until, Ordering::Release);
}

pub fn is_hotkey_capture_active() -> bool {
    let until = HOTKEY_CAPTURE_UNTIL_MS.load(Ordering::Acquire);
    until != 0 && replay::now_unix_ms() < until
}

fn parse_optional_hotkey_value(
    field: &str,
    val: &serde_json::Value,
    overlay_shortcut: bool,
) -> Result<Option<String>, String> {
    if val.is_null() {
        return Ok(None);
    }
    let Some(raw) = val.as_str() else {
        return Err(format!("{field} must be a string or null"));
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let canon = normalize_key_name(trimmed)
        .ok_or_else(|| format!("unsupported key '{trimmed}' for {field}"))?;
    if overlay_shortcut && crate::overlay::parse_shortcut_code(&canon).is_none() {
        return Err(format!("unsupported overlay shortcut key '{trimmed}'"));
    }
    Ok(Some(canon))
}

fn parse_ingame_key_value(field: &str, val: &serde_json::Value) -> Result<String, String> {
    let Some(raw) = val.as_str() else {
        return Err(format!("{field} must be a string"));
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("{field} cannot be empty"));
    }
    if wf_autopilot::minigames::scancode_for_key_name(trimmed).is_none() {
        return Err(format!("unsupported in-game key '{trimmed}' for {field}"));
    }
    Ok(normalize_key_name(trimmed).unwrap_or_else(|| trimmed.to_ascii_uppercase()))
}

fn commit_keybinds(next: wf_proto::KeybindsConfig) -> Result<wf_proto::KeybindsConfig, String> {
    let entries = next.toml_entries();
    let path = keybinds_toml_path();
    crate::tas::config::save_toml_entries_atomic(&path, &entries)
        .map_err(|e| format!("save {}: {e}", path.display()))?;

    {
        let mut kb = keybinds_lock().write().unwrap_or_else(|e| e.into_inner());
        *kb = next.clone();
    }
    {
        let mut cfg = CONFIG.lock().unwrap();
        cfg.apply_keybinds(&next);
    }
    HOTKEY_CAPTURE_UNTIL_MS.store(0, Ordering::Release);
    KEYBINDS_GEN.fetch_add(1, Ordering::AcqRel);
    if let Err(e) = crate::overlay::update_toggle_shortcut(next.toggle_overlay.as_deref()) {
        eprintln!("[wf-bot] overlay shortcut update warning: {e}");
    }
    Ok(next)
}

/// Validates, applies live, and persists a partial JSON patch to `KeybindsConfig`.
pub fn apply_keybinds_patch(
    patch: &serde_json::Map<String, serde_json::Value>,
) -> Result<wf_proto::KeybindsConfig, String> {
    let mut next = current_keybinds();
    for (k, v) in patch {
        match k.as_str() {
            "toggle_autopilot" => {
                next.toggle_autopilot = parse_optional_hotkey_value(k, v, false)?.unwrap_or_default();
            }
            "toggle_combat" => next.toggle_combat = parse_optional_hotkey_value(k, v, false)?,
            "toggle_auto_aim" => next.toggle_auto_aim = parse_optional_hotkey_value(k, v, false)?,
            "toggle_autofire" => next.toggle_autofire = parse_optional_hotkey_value(k, v, false)?,
            "toggle_abilities" => next.toggle_abilities = parse_optional_hotkey_value(k, v, false)?,
            "toggle_esp" => next.toggle_esp = parse_optional_hotkey_value(k, v, false)?,
            "cancel_hotkey" => next.cancel_hotkey = parse_optional_hotkey_value(k, v, false)?,
            "shutdown_hotkey" => next.shutdown_hotkey = parse_optional_hotkey_value(k, v, false)?,
            "toggle_overlay" => next.toggle_overlay = parse_optional_hotkey_value(k, v, true)?,
            "archwing_launcher" => next.archwing_launcher = parse_ingame_key_value(k, v)?,
            "kdrive_launcher" => next.kdrive_launcher = parse_ingame_key_value(k, v)?,
            "cipher_hotkey" => next.cipher_hotkey = parse_ingame_key_value(k, v)?,
            "transference_key" => next.transference_key = parse_ingame_key_value(k, v)?,
            "interact_key" => next.interact_key = parse_ingame_key_value(k, v)?,
            "ability_1" => next.ability_1 = parse_ingame_key_value(k, v)?,
            "ability_2" => next.ability_2 = parse_ingame_key_value(k, v)?,
            "ability_3" => next.ability_3 = parse_ingame_key_value(k, v)?,
            "ability_4" => next.ability_4 = parse_ingame_key_value(k, v)?,
            other => return Err(format!("unknown keybind field '{other}'")),
        }
    }
    commit_keybinds(next)
}

/// Resets `KeybindsConfig` to defaults, applies live, and saves `config/keybinds.toml`.
pub fn reset_keybinds() -> Result<wf_proto::KeybindsConfig, String> {
    commit_keybinds(wf_proto::KeybindsConfig::default())
}

/// Loads `config/keybinds.toml`, optional `tas_toml_path()`, and optional `--config <path>` into `CONFIG` and ESP.
pub fn load_config_toml(extra_path: Option<&str>) {
    let mut cfg = CONFIG.lock().unwrap();
    let mut esp = wf_proto::EspConfigDto::default();
    let mut kb = wf_proto::KeybindsConfig::default();
    if let Ok(src) = std::fs::read_to_string(keybinds_toml_path()) {
        kb = wf_proto::KeybindsConfig::parse_toml_subset(&src);
        cfg.apply_toml_str(&src);
        cfg.apply_keybinds(&kb);
        crate::tas::config::parse_esp_toml_str(&src, &mut esp);
    } else {
        cfg.apply_keybinds(&kb);
    }
    if let Ok(src) = std::fs::read_to_string(tas_toml_path()) {
        cfg.apply_toml_str(&src);
        crate::tas::config::parse_esp_toml_str(&src, &mut esp);
    }
    if let Some(path) = extra_path {
        if let Ok(src) = std::fs::read_to_string(path) {
            cfg.apply_toml_str(&src);
            crate::tas::config::parse_esp_toml_str(&src, &mut esp);
        }
    }
    drop(cfg);
    *keybinds_lock().write().unwrap_or_else(|e| e.into_inner()) = kb;
    KEYBINDS_GEN.fetch_add(1, Ordering::AcqRel);
    crate::tas::dev_api::set_esp_config(esp);
}

pub static CONFIG: Mutex<TasConfig> = Mutex::new(TasConfig::default_const());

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
    pub macro_jumps: Vec<bool>,
    pub route_gen: u64,
    pub route_rebuild_reason: String,
    pub last_bj_reject: String,
    pub goal_angle_deg: f32,
    pub leg_idx: usize,
    pub ceil_ok: bool,
    pub backtracking: bool,
    pub skill_state: String,
    pub active_hazards: Vec<SessionHazard>,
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
    macro_jumps: Vec::new(),
    route_gen: 0,
    route_rebuild_reason: String::new(),
    last_bj_reject: String::new(),
    goal_angle_deg: 0.0,
    leg_idx: 0,
    ceil_ok: true,
    backtracking: false,
    skill_state: String::new(),
    active_hazards: Vec::new(),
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
static PLANNER_PANICKED: AtomicBool = AtomicBool::new(false);
static INCARNON_PAUSING: AtomicBool = AtomicBool::new(false);
const MAX_TRACE_SAMPLES: usize = 36_000;
/// Minimum plan clearance (m) below which telemetry flags `close_block`.
const CLOSE_BLOCK_CLEARANCE_M: f32 = 0.45;

pub fn planner_panicked() -> bool {
    PLANNER_PANICKED.load(Ordering::Acquire)
}

/// Ensures an unexpected unwind in `tas-planner` never leaves stale `active_replay_id`,
/// held keys, or a 60 s silent `stuck_timeout` in `dev_api::execute_run`.
struct PlannerPanicGuard {
    replay_tx: wf_replay::async_writer::ReplaySender,
}

impl Drop for PlannerPanicGuard {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            return;
        }
        PLANNER_PANICKED.store(true, Ordering::Release);
        release_all();
        let active_id = TELEMETRY
            .write()
            .ok()
            .and_then(|mut t| {
                let id = t.active_replay_id.take();
                if let Some(ref rid) = id {
                    t.last_replay_id = Some(rid.clone());
                }
                t.status = "ошибка: planner_panic".to_owned();
                id
            });
        if active_id.is_some() {
            let mission = RUN_MISSION.lock().ok().and_then(|g| g.clone());
            let _ = self.replay_tx.try_send(ReplayEvent::FinishRun {
                stop_reason: "planner_panic".to_owned(),
                ctx: replay::FinishContext {
                    mission,
                    anomaly: Some(true),
                    ..Default::default()
                },
            });
        }
    }
}

/// Latest planner directive consumed lock-free by the 250 Hz `PredictiveInputArbiter` thread.
#[derive(Clone, Debug, Default)]
struct PlannerDirective {
    active: bool,
    directive: Option<SkillDirective>,
    combat: CombatDirective,
    allow_combat_aim: bool,
    allow_combat_fire: bool,
    auto_ads: bool,
    weakpoint_only: bool,
    aim_smoothness: f32,
    abcurves: wf_autopilot::AbCurvesConfig,
    aim_fov_deg: f32,
    /// Stable entity address of the locked combat target (for 1 kHz live posture tracking).
    combat_target_addr: u64,
    /// Offset from the target's tracked head to the chosen weakpoint (zero for head targets).
    combat_aim_offset: [f32; 3],
    allow_operator: bool,
    interact_gate: InteractGate,
    interact_scan: Option<u16>,
    cursor_mode: wf_proto::CursorMode,
    one_shot_scan: Option<u16>,
    hold_ability_scan: Option<u16>,
    tap_id: u64,
    allow_auto_incarnon: bool,
    /// True while the autonomous `Ability System` is enabled and permitted by guards.
    allow_abilities: bool,
    /// Monotonic command id for timed `Ability System` Tap/Hold key dispatch (`0` = none).
    ability_cast_id: u64,
    /// Hardware AT Set 1 scan code resolved from `KeybindsConfig::ability_1..ability_4`.
    ability_cast_scan: Option<u16>,
    /// Hold duration in ms (`0` => Tap `65 ms`, `> 0` => Hold for `ability_cast_hold_ms`).
    ability_cast_hold_ms: u32,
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

/// Toggles auto-aim and autofire together: if either is enabled, disables both immediately;
/// if both are disabled, enables both.
pub fn toggle_combat() -> bool {
    let (enabled, walk_on) = {
        let mut g = CONFIG.lock().unwrap();
        let next = !(g.auto_aim || g.autofire);
        g.auto_aim = next;
        g.autofire = next;
        (next, g.on)
    };
    if !enabled && !walk_on {
        release_all();
    }
    enabled
}

pub fn toggle_auto_aim() -> bool {
    let (enabled, walk_on, fire_on) = {
        let mut g = CONFIG.lock().unwrap();
        g.auto_aim = !g.auto_aim;
        (g.auto_aim, g.on, g.autofire)
    };
    if !enabled && !fire_on && !walk_on {
        release_all();
    }
    enabled
}

pub fn toggle_autofire() -> bool {
    let (enabled, walk_on, aim_on) = {
        let mut g = CONFIG.lock().unwrap();
        g.autofire = !g.autofire;
        (g.autofire, g.on, g.auto_aim)
    };
    if !enabled && !aim_on && !walk_on {
        release_all();
    }
    enabled
}

pub fn request_shutdown() {
    SHUTDOWN.store(true, Ordering::Release);
    set_enabled(false);
}

#[cfg(target_os = "linux")]
pub fn signal_shutdown_atomic() {
    SHUTDOWN.store(true, Ordering::Release);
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

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn GetForegroundWindow() -> isize;
    fn GetAsyncKeyState(vkey: i32) -> i16;
}

#[cfg(windows)]
fn key_down(vkey: i32) -> bool {
    (unsafe { GetAsyncKeyState(vkey) }) < 0
}

#[cfg(target_os = "linux")]
fn key_down(vkey: i32) -> bool {
    wf_mem::keys::vk_down(vkey as u32)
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

/// Computes a conservative `bj_reject` diagnostic string from `NavV2TickOutput` without
/// polluting `wf-replay` BJ rejection counters during normal arrival, turning, or airborne chains.
fn nav_v2_bj_reject(nav_out: &NavV2TickOutput, grounded: bool) -> String {
    if !grounded || nav_out.directive.state == SkillState::ParkourLaunch {
        return String::new();
    }
    if nav_out.recovery_active {
        nav_out.directive.reason.to_owned()
    } else if nav_out.ahead.min_ceil_h < 2.3 {
        "low_ceil".to_owned()
    } else if nav_out.live_clearance_m < CLOSE_BLOCK_CLEARANCE_M {
        "narrow_gap".to_owned()
    } else {
        String::new()
    }
}

/// Maps a [`NavV2TickOutput`] + [`ArbiterTelemetry`] into `wf-replay` (`WFS3`) `RouteSnapshot`
/// and `DecisionFrame` with full Nav v2 telemetry parity (`goal_angle_deg`, `leg_idx`, `ceil_ok`,
/// `backtracking`, `SkillState`, exact clearance-biased `active_path`, and sanitized camera kinematics).
#[allow(clippy::too_many_arguments)]
pub fn build_nav_v2_replay_records(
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
    nav_out: &NavV2TickOutput,
    arbiter: &ArbiterTelemetry,
    combat_target: Option<[f32; 3]>,
    dynamics: Vec<crate::geometry::DynamicObstacle>,
    cam_vel: f32,
    cam_accel: f32,
    macro_route: &[[f32; 3]],
    macro_jumps: &[bool],
    rebuild_reason: &str,
    active_barrier: Option<wf_spatial::telemetry::InteractiveBarrier>,
    interact_gate: InteractGate,
    hold_zone_exempt_stuck: bool,
) -> (RouteSnapshot, DecisionFrame) {
    let (yaw, pitch) = replay::yaw_pitch_from_matrix(matrix);
    let speed = (vel[0] * vel[0] + vel[1] * vel[1] + vel[2] * vel[2]).sqrt();
    let stop_dist = stop.map_or(0.0, |g| d3(player, g));

    let (route_pts, route_jumps) = if macro_route.len() >= 2 {
        let mut j = macro_jumps.to_vec();
        j.resize(macro_route.len().saturating_sub(1), false);
        (macro_route.to_vec(), j)
    } else if nav_out.active_path.pts.len() >= 2 {
        let mut j = nav_out.active_path.jumps.clone();
        j.resize(nav_out.active_path.pts.len().saturating_sub(1), false);
        (nav_out.active_path.pts.clone(), j)
    } else if let Some(g) = stop {
        (vec![player, g], vec![false])
    } else {
        (Vec::new(), Vec::new())
    };

    let state_label = format!("{:?}", nav_out.directive.state);
    let route = RouteSnapshot {
        version: route_version,
        generation: nav_out.route_generation,
        mode: state_label.clone(),
        rebuild_reason: rebuild_reason.to_owned(),
        committed_prefix_len: route_pts.len(),
        jumps: route_jumps,
        pts: route_pts,
        stop,
    };

    let arc_probes = if nav_out.active_path.pts.len() >= 2 {
        let start = nav_out
            .ahead
            .active_seg_idx
            .min(nav_out.active_path.pts.len().saturating_sub(2));
        let end = (start + 12).min(nav_out.active_path.pts.len());
        vec![ArcProbe {
            kind: nav_out.directive.action.short_name().to_owned(),
            points: nav_out.active_path.pts[start..end].to_vec(),
            clear: nav_out.live_clearance_m > 0.05,
            hit_pos: None,
        }]
    } else {
        Vec::new()
    };

    let ceil_ok = nav_out.ahead.min_ceil_h >= 2.3;
    let bj_reject = nav_v2_bj_reject(nav_out, grounded);
    let candidates = vec![wf_spatial::telemetry::ManeuverCandidate {
        name: format!("{state_label}:{}", nav_out.directive.action.short_name()),
        feasible: !nav_out.recovery_active && nav_out.live_clearance_m >= CLOSE_BLOCK_CLEARANCE_M,
        reject_reason: nav_out.directive.reason.to_owned(),
        progress_rate: speed,
        chosen: true,
    }];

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
        action: format!("{:?}", nav_out.directive.action),
        phase: phase.to_owned(),
        sector_id: tile_id.to_owned(),
        maneuver_phase: state_label,
        candidates,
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
        stuck: speed < 0.5 && !is_kneel && !hold_zone_exempt_stuck,
        backtracking: nav_out.recovery_active,
        close_block: nav_out.live_clearance_m < CLOSE_BLOCK_CLEARANCE_M,
        aiming: arbiter.camera_owner == CameraOwner::CombatFreeFrame,
        ceil_ok,
        arc_ok: nav_out.live_clearance_m > 0.05,
        bj_clear: nav_out.live_clearance_m,
        roll_clear: nav_out.ahead.straight_clear_m,
        stop_dist,
        goal_angle_deg: nav_out.goal_angle_deg,
        leg_idx: nav_out.ahead.active_seg_idx,
        bj_reject,
        aim_reject: String::new(),
        hud_waypoint: wf_mem::latest_hud_waypoint_telemetry(),
        mpc_ms: nav_out.compute_us as f32 / 1000.0,
        eval_branches: 1,
        topology: format!("{:?}", nav_out.topology),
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
    interact_radius_m: Option<f32>,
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
            interact_radius_m: None,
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
                interact_radius_m: dec.directive.interact_radius_m,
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

/// Returns true when the live memory Incarnon state requires the arbiter to claim input and
/// pause all actions (either ready to transform immediately, or mid `MODE_SWITCH` into Incarnon).
fn incarnon_memory_needs_pause(read: vitals::IncarnonRead) -> bool {
    match read {
        vitals::IncarnonRead::Weapon(s) => s.is_ready() || (s.unlocked && !s.active && s.switching),
        vitals::IncarnonRead::Holstered | vitals::IncarnonRead::Unavailable => false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IncarnonPhase {
    Idle,
    /// All-input release before the first MMB press and between MMB retries while waiting for
    /// `FIRE`/`REFIRE_WAIT` or reload recovery to clear; never unpauses `autofire` mid-retry.
    WaitQuiet { started: Instant, attempt_started: Instant, first: bool },
    /// Holding Alt-Fire (`MMB`) until memory reports `MODE_SWITCH` (`0x12`) or active Incarnon.
    PressMmb { started: Instant, attempt_started: Instant },
    /// `MODE_SWITCH` animation confirmed running; keep all actions paused until it completes.
    Transforming { started: Instant },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct IncarnonStepOutput {
    /// Stop all movement, parkour, combat aim, LMB/RMB, melee, reload, and ability inputs.
    pause_all: bool,
    /// Hold middle mouse button (`Alt-Fire`) on this tick.
    press_mmb: bool,
}

/// 250 Hz memory-driven Incarnon transformation state machine.
///
/// Reads `LotusWeapon` charge (`+0x3218/+0x3220`), active form (`+0x1DC8` or charge-consuming
/// behavior `+0x8A8`), unlocked flag (`+0x1DCA`), and weapon state (`+0xCEA`, `0x12 = MODE_SWITCH`)
/// directly via `wf_mem::LIVE_INCARNON`. Holds `pause_all` continuously across MMB retries so
/// `autofire` can never fire another shot during `REFIRE_WAIT` before the transform starts.
struct IncarnonController {
    phase: IncarnonPhase,
    cooldown_until: Option<Instant>,
}

impl Default for IncarnonController {
    fn default() -> Self {
        Self { phase: IncarnonPhase::Idle, cooldown_until: None }
    }
}

impl IncarnonController {
    const PRE_QUIET_MS: u64 = 30;
    const MMB_HOLD_MS: u64 = 50;
    const RETRY_GAP_MS: u64 = 70;
    const RETRY_BUDGET_MS: u64 = 1_800;
    const TRANSFORM_MAX_MS: u64 = 3_500;
    const RETRY_COOLDOWN_MS: u64 = 250;
    const BAILOUT_COOLDOWN_MS: u64 = 400;

    fn reset(&mut self) {
        self.phase = IncarnonPhase::Idle;
    }

    fn holding_mmb(&self) -> bool {
        matches!(self.phase, IncarnonPhase::PressMmb { .. })
    }

    fn step(
        &mut self,
        now: Instant,
        enabled: bool,
        read: vitals::IncarnonRead,
        manual_mmb_down: bool,
    ) -> IncarnonStepOutput {
        if !enabled {
            self.phase = IncarnonPhase::Idle;
            return IncarnonStepOutput::default();
        }
        let vitals::IncarnonRead::Weapon(s) = read else {
            self.phase = IncarnonPhase::Idle;
            return IncarnonStepOutput::default();
        };
        let in_anim = s.is_transforming_anim();

        match self.phase {
            IncarnonPhase::Idle => {
                if manual_mmb_down {
                    self.cooldown_until = Some(now + Duration::from_millis(Self::RETRY_COOLDOWN_MS));
                    return IncarnonStepOutput::default();
                }
                if s.unlocked && !s.active && in_anim {
                    self.phase = IncarnonPhase::Transforming { started: now };
                    return IncarnonStepOutput { pause_all: true, press_mmb: false };
                }
                if s.is_ready() && self.cooldown_until.is_none_or(|t| now >= t) {
                    self.phase = IncarnonPhase::WaitQuiet {
                        started: now,
                        attempt_started: now,
                        first: true,
                    };
                    return IncarnonStepOutput { pause_all: true, press_mmb: false };
                }
                IncarnonStepOutput::default()
            }
            IncarnonPhase::WaitQuiet { started, attempt_started, first } => {
                if s.active {
                    if in_anim {
                        self.phase = IncarnonPhase::Transforming { started: now };
                        return IncarnonStepOutput { pause_all: true, press_mmb: false };
                    }
                    self.cooldown_until = Some(now + Duration::from_millis(Self::RETRY_COOLDOWN_MS));
                    self.phase = IncarnonPhase::Idle;
                    return IncarnonStepOutput::default();
                }
                if in_anim {
                    self.phase = IncarnonPhase::Transforming { started: now };
                    return IncarnonStepOutput { pause_all: true, press_mmb: false };
                }
                if !s.is_ready() {
                    self.phase = IncarnonPhase::Idle;
                    return IncarnonStepOutput::default();
                }
                if now.duration_since(attempt_started) >= Duration::from_millis(Self::RETRY_BUDGET_MS) {
                    self.cooldown_until = Some(now + Duration::from_millis(Self::BAILOUT_COOLDOWN_MS));
                    self.phase = IncarnonPhase::Idle;
                    return IncarnonStepOutput::default();
                }
                let wait_ms = if first { Self::PRE_QUIET_MS } else { Self::RETRY_GAP_MS };
                if now.duration_since(started) >= Duration::from_millis(wait_ms) {
                    self.phase = IncarnonPhase::PressMmb { started: now, attempt_started };
                    return IncarnonStepOutput { pause_all: true, press_mmb: true };
                }
                IncarnonStepOutput { pause_all: true, press_mmb: false }
            }
            IncarnonPhase::PressMmb { started, attempt_started } => {
                if s.active {
                    if in_anim {
                        self.phase = IncarnonPhase::Transforming { started: now };
                        return IncarnonStepOutput { pause_all: true, press_mmb: false };
                    }
                    self.cooldown_until = Some(now + Duration::from_millis(Self::RETRY_COOLDOWN_MS));
                    self.phase = IncarnonPhase::Idle;
                    return IncarnonStepOutput::default();
                }
                if in_anim {
                    // Warframe accepted MMB and entered MODE_SWITCH; release MMB immediately.
                    self.phase = IncarnonPhase::Transforming { started: now };
                    return IncarnonStepOutput { pause_all: true, press_mmb: false };
                }
                if !s.is_ready() {
                    self.cooldown_until = Some(now + Duration::from_millis(Self::RETRY_COOLDOWN_MS));
                    self.phase = IncarnonPhase::Idle;
                    return IncarnonStepOutput::default();
                }
                if now.duration_since(started) >= Duration::from_millis(Self::MMB_HOLD_MS) {
                    // Keep `pause_all` locked on and retry MMB once REFIRE_WAIT clears.
                    self.phase = IncarnonPhase::WaitQuiet {
                        started: now,
                        attempt_started,
                        first: false,
                    };
                    return IncarnonStepOutput { pause_all: true, press_mmb: false };
                }
                IncarnonStepOutput { pause_all: true, press_mmb: true }
            }
            IncarnonPhase::Transforming { started } => {
                if s.active && !in_anim {
                    self.cooldown_until = Some(now + Duration::from_millis(Self::RETRY_COOLDOWN_MS));
                    self.phase = IncarnonPhase::Idle;
                    return IncarnonStepOutput::default();
                }
                if !in_anim || now.duration_since(started) >= Duration::from_millis(Self::TRANSFORM_MAX_MS) {
                    self.cooldown_until = Some(now + Duration::from_millis(Self::RETRY_COOLDOWN_MS));
                    self.phase = IncarnonPhase::Idle;
                    return IncarnonStepOutput::default();
                }
                IncarnonStepOutput { pause_all: true, press_mmb: false }
            }
        }
    }
}

/// Default Tap hold duration (ms) for `Ability System` casts when `ability_cast_hold_ms == 0`.
const ABILITY_TAP_HOLD_MS: u64 = 65;

/// Tracks one timed `Ability System` key gesture (`Tap` = 65 ms or `Hold` = `hold_ms`) in the
/// 250 Hz arbiter without interrupting combat aim/fire or manual WASD.
#[derive(Clone, Copy, Debug, Default)]
struct TimedAbilityGesture {
    last_cast_id: u64,
    active: Option<(u16, Instant)>,
}

impl TimedAbilityGesture {
    fn reset(&mut self) {
        self.active = None;
    }

    fn step(
        &mut self,
        now: Instant,
        cast_id: u64,
        cast_scan: Option<u16>,
        hold_ms: u32,
        suppressed: bool,
    ) -> Option<u16> {
        if suppressed {
            self.active = None;
            return None;
        }
        if cast_id != 0 && cast_id != self.last_cast_id {
            self.last_cast_id = cast_id;
            if let Some(scan) = cast_scan {
                let dur_ms = if hold_ms == 0 {
                    ABILITY_TAP_HOLD_MS
                } else {
                    u64::from(hold_ms)
                };
                self.active = Some((scan, now + Duration::from_millis(dur_ms)));
            }
        }
        match self.active {
            Some((scan, until)) if now < until => Some(scan),
            _ => {
                self.active = None;
                None
            }
        }
    }
}

/// Resolves AT Set 1 scan codes for ability slots 1..=4 from `KeybindsConfig::ability_1..ability_4`,
/// falling back per-slot to `SCAN_1..SCAN_4` (`0x02..=0x05`) when empty or unrecognized.
fn resolve_ability_scancodes(keybinds: &wf_proto::KeybindsConfig) -> [u16; 4] {
    const DEFAULTS: [u16; 4] = [SCAN_1, SCAN_2, SCAN_3, SCAN_4];
    let names = [
        keybinds.ability_1.as_str(),
        keybinds.ability_2.as_str(),
        keybinds.ability_3.as_str(),
        keybinds.ability_4.as_str(),
    ];
    let mut out = DEFAULTS;
    for i in 0..4 {
        let name = names[i].trim();
        if let Some(sc) = wf_autopilot::minigames::scancode_for_key_name(name)
            .or_else(|| crate::runtime::input_lease::key_to_scancode(name))
        {
            out[i] = sc;
        }
    }
    out
}

/// Remaps default ability slot scan codes (`SCAN_1..SCAN_4`) to custom `ability_1..ability_4` binds.
fn remap_ability_scan(scan: u16, ability_scans: &[u16; 4]) -> u16 {
    match scan {
        SCAN_1 => ability_scans[0],
        SCAN_2 => ability_scans[1],
        SCAN_3 => ability_scans[2],
        SCAN_4 => ability_scans[3],
        other => other,
    }
}

/// Derives `(guard_allow_abilities, guard_reason)` for `AbilityController` from the live
/// `GuardOrchestrator` verdict, active UI modal/minigame state, interact gate, higher-priority
/// `InputLeaseOwner`, Incarnon transformation pause, and unsupported vehicles (K-Drive).
fn derive_ability_guard_gate(
    guard_verdict: &GuardVerdict,
    modal_active: bool,
    interact_gate: InteractGate,
    lease_owner: InputLeaseOwner,
    inc_busy: bool,
    vehicle: wf_proto::VehicleKind,
) -> (bool, Option<String>) {
    match guard_verdict {
        GuardVerdict::Allow => {}
        GuardVerdict::Constrain { allow_abilities, reason, .. } => {
            if !allow_abilities {
                return (false, Some(reason.clone()));
            }
        }
        GuardVerdict::Deny { reason, .. } | GuardVerdict::Override { reason, .. } => {
            return (false, Some(reason.clone()));
        }
    }
    if vehicle == wf_proto::VehicleKind::KDrive {
        return (false, Some("kdrive".to_owned()));
    }
    if modal_active {
        return (false, Some("ui modal or minigame active".to_owned()));
    }
    if lease_owner > InputLeaseOwner::Gameplay {
        return (false, Some(format!("input lease held by {lease_owner:?}")));
    }
    if interact_gate != InteractGate::None {
        return (false, Some(format!("interact gate active ({interact_gate:?})")));
    }
    if inc_busy {
        return (false, Some("incarnon transform active".to_owned()));
    }
    (true, None)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct AbilityDispatch {
    allow_abilities: bool,
    cast_id: u64,
    cast_scan: Option<u16>,
    cast_hold_ms: u32,
}

impl AbilityDispatch {
    fn apply_to(self, dir: &mut PlannerDirective) {
        dir.allow_abilities = self.allow_abilities;
        dir.ability_cast_id = self.cast_id;
        dir.ability_cast_scan = self.cast_scan;
        dir.ability_cast_hold_ms = self.cast_hold_ms;
    }
}

struct AbilityStepParams<'a> {
    abilities_cfg: &'a wf_proto::AbilitySystemConfig,
    form: wf_proto::AvatarForm,
    suit_class: Option<&'a str>,
    in_combat_zone: bool,
    slots: [wf_proto::AbilitySlotTelemetry; 4],
    delegated_energy: Option<f32>,
    vit_energy: Option<f32>,
    ability_scans: &'a [u16; 4],
    now_ms: u64,
    guard_allow_abilities: bool,
    guard_reason: Option<&'a str>,
    nullified: bool,
    respawn_pit_drop: bool,
    policy_claimed_slots: [bool; 4],
}

fn step_ability_system(
    ability_ctrl: &mut wf_autopilot::ability_controller::AbilityController,
    next_ability_cast_id: &mut u64,
    p: AbilityStepParams<'_>,
) -> AbilityDispatch {
    let (profile_key, profile) =
        crate::tas::abilities_store::resolve_profile(p.abilities_cfg, p.form, p.suit_class);
    let energy = p.delegated_energy.unwrap_or_else(|| {
        if p.form == wf_proto::AvatarForm::Warframe {
            p.vit_energy.unwrap_or(0.0)
        } else {
            0.0
        }
    });
    let tick_in = wf_autopilot::ability_controller::AbilityTickInput {
        now_ms: p.now_ms,
        enabled: p.abilities_cfg.enabled,
        form: p.form,
        suit_class: p.suit_class,
        profile_key: &profile_key,
        profile: &profile,
        slots: p.slots,
        energy,
        in_combat_zone: p.in_combat_zone,
        guard_allow_abilities: p.guard_allow_abilities,
        guard_reason: p.guard_reason,
        nullified: p.nullified,
        respawn_pit_drop: p.respawn_pit_drop,
        policy_claimed_slots: p.policy_claimed_slots,
    };
    let out = ability_ctrl.step(&tick_in);
    crate::tas::abilities_store::publish_state(out.state);

    let allow_abilities = p.abilities_cfg.enabled && p.guard_allow_abilities && p.in_combat_zone;
    if !allow_abilities {
        return AbilityDispatch::default();
    }
    if let Some(cmd) = out.cast {
        if let Some(scan) = p.ability_scans.get(cmd.slot_idx as usize).copied() {
            let id = *next_ability_cast_id;
            *next_ability_cast_id = next_ability_cast_id.wrapping_add(1).max(1);
            return AbilityDispatch {
                allow_abilities: true,
                cast_id: id,
                cast_scan: Some(scan),
                cast_hold_ms: cmd.hold_ms,
            };
        }
    }
    AbilityDispatch {
        allow_abilities: true,
        cast_id: 0,
        cast_scan: None,
        cast_hold_ms: 0,
    }
}

struct NoLocomotionTickInput<'a> {
    cfg: &'a TasConfig,
    abilities_cfg: &'a wf_proto::AbilitySystemConfig,
    snap: &'a wf_mem::Snapshot,
    player: [f32; 3],
    vel: [f32; 3],
    vit: wf_mem::vitals::PlayerVitals,
    cap_snap: &'a wf_proto::CapabilitySnapshot,
    ee_state: &'a crate::runtime::eelog::EeLogState,
    ui_modal: wf_proto::UiModalState,
    dir_cursor_mode: wf_proto::CursorMode,
    ability_snap: &'a wf_mem::ability_reader::AbilityBarSnapshot,
    ability_scans: &'a [u16; 4],
    ability_now_ms: u64,
    respawn_pit_drop: bool,
    sight: Option<&'a wf_mem::geometry::Geometry>,
    coll: Option<&'a wf_mem::geometry::Geometry>,
}

/// Shared guard + ability + standalone-combat directive tick used when autorun is off or no goal exists.
fn step_no_locomotion_tick(
    guards: &GuardOrchestrator,
    ability_ctrl: &mut wf_autopilot::ability_controller::AbilityController,
    next_ability_cast_id: &mut u64,
    input: NoLocomotionTickInput<'_>,
) -> (Option<([f32; 3], [f32; 3])>, Option<String>, wf_proto::FrameKind) {
    let window_focused = !input.snap.hidden && aim::game_focused(input.snap.pid);
    let is_downed = input.vit.dead == Some(true) || input.vit.hp.is_some_and(|h| h <= 0);
    let allow_auto_incarnon = input.cfg.auto_incarnon
        && !input.snap.in_operator
        && input.dir_cursor_mode == wf_proto::CursorMode::Relative3DCamera
        && window_focused;
    let live_mat = LIVE.read().unwrap().unwrap_or(input.snap.matrix);
    let eye = [input.player[0], input.player[1] + EYE_HEIGHT_M, input.player[2]];
    let cam_origin = wf_mem::LIVE_CAMERA_POS.read().unwrap().unwrap_or(eye);
    let inc_busy = allow_auto_incarnon
        && (incarnon_memory_needs_pause(*wf_mem::LIVE_INCARNON.read().unwrap())
            || INCARNON_PAUSING.load(Ordering::Acquire));
    let guard_verdict = guards.evaluate(&GuardContext {
        window_focused,
        process_attached: true,
        is_downed,
        in_cinematic: input.ee_state.pending_skip_key.is_some(),
        in_nullifier_bubble: input.cap_snap.nullified,
        mode_desynced: false,
    });
    let guard_str = match &guard_verdict {
        GuardVerdict::Allow => None,
        other => Some(format!("{other:?}")),
    };
    let release_all = matches!(
        guard_verdict,
        GuardVerdict::Override {
            action: GuardOverrideAction::ReleaseAll,
            ..
        }
    );
    let lease_owner_now = global_input_lease()
        .lock()
        .map(|mut l| l.current_owner())
        .unwrap_or(InputLeaseOwner::None);
    let modal_active = input.ui_modal != wf_proto::UiModalState::None
        || input.ee_state.endless_prompt_open
        || input.dir_cursor_mode != wf_proto::CursorMode::Relative3DCamera;
    let (guard_allow_abilities, guard_reason) = derive_ability_guard_gate(
        &guard_verdict,
        modal_active,
        InteractGate::None,
        lease_owner_now,
        inc_busy,
        input.cap_snap.vehicle,
    );
    let eff = input.cfg.locomotion.effective_frame(input.cap_snap.frame);
    let policy_claimed = wf_autopilot::ability_controller::policy_claimed_slots(
        &input.cfg.locomotion,
        eff,
        input.cfg.on,
    );
    let ability_dispatch = step_ability_system(
        ability_ctrl,
        next_ability_cast_id,
        AbilityStepParams {
            abilities_cfg: input.abilities_cfg,
            form: input.ability_snap.form,
            suit_class: input.ability_snap.suit_class.as_deref(),
            in_combat_zone: input.ability_snap.in_combat_zone,
            slots: input.ability_snap.slots,
            delegated_energy: input.ability_snap.energy,
            vit_energy: input.vit.energy,
            ability_scans: input.ability_scans,
            now_ms: input.ability_now_ms,
            guard_allow_abilities,
            guard_reason: guard_reason.as_deref(),
            nullified: input.cap_snap.nullified,
            respawn_pit_drop: input.respawn_pit_drop,
            policy_claimed_slots: policy_claimed,
        },
    );
    let (mut dir, combat_snap) = build_no_locomotion_directive_with(
        input.cfg,
        &input.snap.objects,
        Some(input.snap.updated),
        input.player,
        input.vel,
        cam_origin,
        &live_mat,
        input.sight,
        input.coll,
        map_weapon_state(*LIVE_WEAPON.read().unwrap()),
        allow_auto_incarnon,
        inc_busy,
        input.abilities_cfg.enabled && !release_all,
    );
    if release_all {
        dir.active = false;
    }
    if inc_busy {
        dir.combat.request_reload = false;
    }
    ability_dispatch.apply_to(&mut dir);
    directive_slot().store(dir);
    (combat_snap, guard_str, eff)
}

/// Returns the target address if the 1 kHz memory tracker already observed it die/break after `snap_updated`.
fn dead_tracked_addr(snap_updated: Option<Instant>) -> Option<u64> {
    let snap_t = snap_updated?;
    wf_mem::LIVE_TARGET_TRACK
        .read()
        .unwrap()
        .filter(|t| !t.alive && t.updated >= snap_t)
        .map(|t| t.addr)
}

/// Resolves live target metadata `(addr, aim_offset)` for a chosen `CombatAction`
/// and updates `wf_mem::LIVE_TARGET_REF` so the 1 kHz fast thread tracks this target.
fn sync_live_target_metadata(action: CombatAction, objects: &[Object]) -> (u64, [f32; 3]) {
    let (target_id, aim_point) = match action {
        CombatAction::Shoot { target_id, aim_point, .. }
        | CombatAction::Melee { target_id, aim_point, .. } => (target_id, aim_point),
        CombatAction::None => {
            *wf_mem::LIVE_TARGET_REF.write().unwrap() = None;
            return (0, [0.0; 3]);
        }
    };
    let matched = objects
        .iter()
        .enumerate()
        .find(|(idx, o)| (o.address != 0 && o.address == target_id) || (*idx as u64 == target_id))
        .map(|(_, o)| o);
    if let Some(o) = matched {
        let live_kind = if o.categories.iter().any(|c| c == "enemies") {
            Some(wf_mem::LiveTargetKind::Enemy)
        } else if o.categories.iter().any(|c| c == "destructibles") {
            Some(wf_mem::LiveTargetKind::Destructible)
        } else {
            None
        };
        if let (Some(kind), true) = (live_kind, o.address != 0 && o.handle != 0) {
            let (bone_idx, base_anchor) = match kind {
                wf_mem::LiveTargetKind::Enemy => {
                    let head_anchor = o.head.unwrap_or([o.pos[0], o.pos[1] + 1.55, o.pos[2]]);
                    let use_torso = o.torso.is_some_and(|t| {
                        o.bones.torso.is_some()
                            && d3(aim_point, t) < 0.35
                            && d3(aim_point, t) + 0.05 < d3(aim_point, head_anchor)
                    });
                    if use_torso {
                        (o.bones.torso, o.torso.unwrap())
                    } else {
                        (o.bones.head, head_anchor)
                    }
                }
                wf_mem::LiveTargetKind::Destructible => (None, o.head.unwrap_or(o.pos)),
            };
            *wf_mem::LIVE_TARGET_REF.write().unwrap() = Some(wf_mem::LiveTargetRef {
                addr: o.address,
                handle: o.handle,
                kind,
                bone_idx,
            });
            let raw_off = [
                aim_point[0] - base_anchor[0],
                aim_point[1] - base_anchor[1],
                aim_point[2] - base_anchor[2],
            ];
            let off_len = (raw_off[0] * raw_off[0] + raw_off[1] * raw_off[1] + raw_off[2] * raw_off[2]).sqrt();
            // Keep explicit sub-offset (boss weakspot or wide prop LOS corner) only when distinct (> 0.35 m).
            let aim_offset = if off_len > 0.35 && off_len < 4.0 { raw_off } else { [0.0; 3] };
            return (o.address, aim_offset);
        }
    }
    *wf_mem::LIVE_TARGET_REF.write().unwrap() = None;
    (0, [0.0; 3])
}

/// Resolves the locked combat target's live 1 kHz posture/head position (no velocity extrapolation).
/// Returns `None` if the 1 kHz tracker reports the locked enemy has already died.
fn resolve_live_combat_aim(
    dir: &PlannerDirective,
    fallback_aim: [f32; 3],
    _cam_origin: [f32; 3],
    now: Instant,
) -> Option<[f32; 3]> {
    if dir.combat_target_addr != 0 {
        if let Some(track) = *wf_mem::LIVE_TARGET_TRACK.read().unwrap() {
            if track.addr == dir.combat_target_addr
                && now.duration_since(track.updated) <= Duration::from_millis(120)
            {
                if !track.alive {
                    return None;
                }
                return Some([
                    track.aim_pos[0] + dir.combat_aim_offset[0],
                    track.aim_pos[1] + dir.combat_aim_offset[1],
                    track.aim_pos[2] + dir.combat_aim_offset[2],
                ]);
            }
        }
    }
    Some(fallback_aim)
}

fn is_priority_enemy(o: &Object) -> bool {
    if o.categories.iter().any(|c| c == "demolisher") {
        return true;
    }
    let matches = |s: &str| {
        let low = s.to_ascii_lowercase();
        low.contains("shielddrone")
            || low.contains("elitealert")
            || (low.contains("arbitration") && (low.contains("drone") || low.contains("osprey")))
            || low.contains("demolisher")
            || low.contains("demolyst")
    };
    matches(&o.kind) || o.hierarchy.iter().any(|h| matches(h))
}

fn is_priority_kill_marker(o: &Object, is_exterminate: bool) -> bool {
    let has_ci = |needle: &str| {
        o.kind.to_ascii_lowercase().contains(needle)
            || o.hierarchy.iter().any(|h| h.to_ascii_lowercase().contains(needle))
    };
    if o.kind == "CaptureTargetObjectiveMarker"
        || o.kind == "CaptureTargetObjectiveNoKillMarker"
        || o.kind == "ExitMarkerInfo"
    {
        return false;
    }
    if has_ci("demolisher") || has_ci("demolyst") {
        return true;
    }
    // In Disruption (and other non-Exterminate missions), Warframe attaches an active red
    // `AttackMarkerInfo` / `NewAttackMarker` directly onto the Demolisher/Demolyst even when
    // its underlying avatar uses a generic faction unit class name.
    !is_exterminate
        && (o.kind == "AttackMarkerInfo"
            || o.kind == "NewAttackMarker"
            || o.hierarchy.iter().any(|h| h == "AttackMarkerInfo" || h == "NewAttackMarker"))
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

    // Skip downed CaptureTarget NPCs standing at `CaptureTargetObjectiveNoKillMarker` (waiting to be captured).
    let downed_cap_pos = objects
        .iter()
        .find(|o| {
            o.kind == "CaptureTargetObjectiveNoKillMarker"
                || o.hierarchy.iter().any(|h| h == "CaptureTargetObjectiveNoKillMarker")
        })
        .map(|o| o.pos);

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
    // Match Disruption Demolisher/Demolyst NPCs tagged by an active red attack/demolisher marker.
    let matched_priority_idxs: Vec<usize> = if suppress_combat {
        Vec::new()
    } else {
        objects
            .iter()
            .filter(|o| is_priority_kill_marker(o, is_exterminate))
            .filter_map(|m| {
                objects
                    .iter()
                    .enumerate()
                    .filter(|(idx, o)| {
                        matched_cap_idx != Some(*idx)
                            && o.categories.iter().any(|c| c == "enemies")
                            && d3(o.pos, m.pos) < 4.5
                    })
                    .min_by(|(_, a), (_, b)| d3(a.pos, m.pos).total_cmp(&d3(b.pos, m.pos)))
                    .map(|(idx, _)| idx)
            })
            .collect()
    };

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
            if downed_cap_pos.is_some_and(|dp| d3(o.pos, dp) < 4.5) {
                continue;
            }
            let priority = is_priority_enemy(o) || matched_priority_idxs.contains(&idx);
            // During Capture chase or `suppress_side_combat`, never waste camera flicks on trash mobs.
            if is_capture_chase || (suppress_side_combat && !is_exterminate && !priority) {
                continue;
            }
            if priority {
                TargetKind::PriorityEnemy { is_objective: is_exterminate || matched_priority_idxs.contains(&idx) }
            } else {
                TargetKind::HostileEnemy { is_objective: is_exterminate }
            }
        } else if o.categories.iter().any(|c| c == "destructibles") {
            if suppress_side_combat {
                continue;
            }
            TargetKind::DestructibleLoot
        } else {
            continue;
        };
        let mut weakpoints = [None; wf_autopilot::tas_combat::MAX_WEAKPOINTS];
        for (slot, wp) in weakpoints.iter_mut().zip(o.weakpoints.iter()) {
            *slot = Some(wf_autopilot::tas_combat::Weakpoint {
                pos: wp.pos,
                multiplier: wp.multiplier,
            });
        }
        let cand_id = if o.address != 0 { o.address } else { idx as u64 };
        out.push(CombatCandidate {
            id: cand_id,
            kind,
            pos: o.pos,
            head: o.head,
            torso: o.torso,
            weakpoints,
            vel: if kind == TargetKind::CaptureTarget { cap_vel } else { [0.0; 3] },
            alive: true,
        });
    }
    out
}

/// Evaluates standalone combat (auto-aim / autofire) while auto-movement (`cfg.on`) is off.
/// Leaves `directive: None` so the 250 Hz arbiter never presses or releases the human's WASD keys.
fn build_standalone_combat_directive(
    cfg: &TasConfig,
    objects: &[Object],
    player: [f32; 3],
    vel: [f32; 3],
    cam_origin: [f32; 3],
    cam_matrix: &[f32; 16],
    sight_geom: Option<&wf_mem::geometry::Geometry>,
    coll_geom: Option<&wf_mem::geometry::Geometry>,
    weapon: WeaponState,
) -> PlannerDirective {
    build_standalone_combat_directive_with(
        cfg,
        objects,
        None,
        player,
        vel,
        cam_origin,
        cam_matrix,
        sight_geom,
        coll_geom,
        weapon,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_standalone_combat_directive_with(
    cfg: &TasConfig,
    objects: &[Object],
    snap_updated: Option<Instant>,
    player: [f32; 3],
    vel: [f32; 3],
    cam_origin: [f32; 3],
    cam_matrix: &[f32; 16],
    sight_geom: Option<&wf_mem::geometry::Geometry>,
    coll_geom: Option<&wf_mem::geometry::Geometry>,
    weapon: WeaponState,
) -> PlannerDirective {
    let cam_basis = camera_basis_from_matrix(cam_matrix);
    let max_half_fov_rad = (cfg.aim_fov_deg.clamp(0.0, 360.0) * 0.5).to_radians();
    let full_360 = cfg.aim_fov_deg >= 359.5;
    let dead_addr = dead_tracked_addr(snap_updated);
    let candidates: Vec<CombatCandidate> = collect_combat_candidates(
        objects,
        [0.0; 3],
        wf_proto::TaskAtomKind::HoldOrClearZone,
        &TypedMissionFlags::default(),
        InteractGate::None,
    )
    .into_iter()
    .filter(|c| !matches!(c.kind, TargetKind::DestructibleGrate) && Some(c.id) != dead_addr)
    .filter(|c| {
        if full_360 {
            return true;
        }
        if max_half_fov_rad <= 1e-4 {
            return false;
        }
        let Some(b) = cam_basis else {
            return true;
        };
        let aim = c
            .weakpoints
            .iter()
            .flatten()
            .next()
            .map(|w| w.pos)
            .or(c.head)
            .unwrap_or([c.pos[0], c.pos[1] + 1.55, c.pos[2]]);
        let to = [aim[0] - cam_origin[0], aim[1] - cam_origin[1], aim[2] - cam_origin[2]];
        let (ey, ep) = angular_error_to_dir(&b, to);
        ey.hypot(ep) <= max_half_fov_rad
    })
    .collect();
    let combat_eval = TasCombat::new(cfg.loadout);
    let mut evaluated = combat_eval.evaluate(&CombatEvalInput {
        player_pos: player,
        player_vel: vel,
        move_dir: [0.0; 3],
        mode: MoveMode::ParkourGround,
        in_wukong_cloud: false,
        sight_geom: if cfg.visible_only { sight_geom } else { None },
        coll_geom: if cfg.visible_only { coll_geom } else { None },
        weapon,
        candidates: &candidates,
        allow_idle_reload: false,
        weakpoint_only: cfg.weakpoint_only,
    });
    if !cfg.autofire && matches!(evaluated.action, CombatAction::Melee { .. }) {
        evaluated.action = CombatAction::None;
    }
    let (combat_target_addr, combat_aim_offset) =
        sync_live_target_metadata(evaluated.action, objects);
    PlannerDirective {
        active: true,
        directive: None,
        combat: evaluated,
        allow_combat_aim: cfg.auto_aim,
        allow_combat_fire: cfg.autofire,
        auto_ads: cfg.auto_ads,
        weakpoint_only: cfg.weakpoint_only,
        aim_smoothness: cfg.aim_smoothness,
        abcurves: cfg.abcurves,
        aim_fov_deg: cfg.aim_fov_deg,
        combat_target_addr,
        combat_aim_offset,
        allow_operator: false,
        ..PlannerDirective::default()
    }
}

/// Builds the combat + auto-Incarnon + standalone abilities directive used whenever locomotion is
/// inactive (either auto-walk is paused or the current mission phase has no navigation goal).
#[allow(clippy::too_many_arguments)]
fn build_no_locomotion_directive(
    cfg: &TasConfig,
    objects: &[Object],
    player: [f32; 3],
    vel: [f32; 3],
    cam_origin: [f32; 3],
    cam_matrix: &[f32; 16],
    sight_geom: Option<&wf_mem::geometry::Geometry>,
    coll_geom: Option<&wf_mem::geometry::Geometry>,
    weapon: WeaponState,
    allow_auto_incarnon: bool,
    hold_incarnon: bool,
    keep_active_for_abilities: bool,
) -> (PlannerDirective, Option<([f32; 3], [f32; 3])>) {
    build_no_locomotion_directive_with(
        cfg,
        objects,
        None,
        player,
        vel,
        cam_origin,
        cam_matrix,
        sight_geom,
        coll_geom,
        weapon,
        allow_auto_incarnon,
        hold_incarnon,
        keep_active_for_abilities,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_no_locomotion_directive_with(
    cfg: &TasConfig,
    objects: &[Object],
    snap_updated: Option<Instant>,
    player: [f32; 3],
    vel: [f32; 3],
    cam_origin: [f32; 3],
    cam_matrix: &[f32; 16],
    sight_geom: Option<&wf_mem::geometry::Geometry>,
    coll_geom: Option<&wf_mem::geometry::Geometry>,
    weapon: WeaponState,
    allow_auto_incarnon: bool,
    hold_incarnon: bool,
    keep_active_for_abilities: bool,
) -> (PlannerDirective, Option<([f32; 3], [f32; 3])>) {
    if cfg.auto_aim || cfg.autofire {
        let mut dir = build_standalone_combat_directive_with(
            cfg,
            objects,
            snap_updated,
            player,
            vel,
            cam_origin,
            cam_matrix,
            sight_geom,
            coll_geom,
            weapon,
        );
        dir.allow_auto_incarnon = allow_auto_incarnon;
        let snap_line = match dir.combat.action {
            CombatAction::Shoot { aim_point, .. } | CombatAction::Melee { aim_point, .. } => {
                Some((player, aim_point))
            }
            CombatAction::None => None,
        };
        (dir, snap_line)
    } else {
        *wf_mem::LIVE_TARGET_REF.write().unwrap() = None;
        (
            PlannerDirective {
                active: hold_incarnon || keep_active_for_abilities,
                allow_auto_incarnon,
                ..PlannerDirective::default()
            },
            None,
        )
    }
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
        } else if o.kind.contains("Grate")
            || o.kind.contains("Hatch")
            || o.categories.iter().any(|c| c == "destructibles")
        {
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
        name: "wf-bot".to_owned(),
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
    let _ = crate::tas::abilities_store::init_from_disk();
    SHUTDOWN.store(false, Ordering::Release);
    let arbiter = start_arbiter_thread(shared.clone());
    let planner = start_planner_thread(shared);
    EngineHandles { arbiter, planner }
}

fn start_arbiter_thread(shared: Arc<RwLock<Shared>>) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("tas-arbiter".to_owned())
        .spawn(move || {
        let mut arbiter = PredictiveInputArbiter::new();
        // Match Warframe's ~25 ms mouse transport lag so 144-240 FPS reads never stack deltas.
        arbiter.set_min_mouse_interval_ms(14);
        let mut last_matrix_bits: Option<[u32; 16]> = None;
        let mut matrix_seq: u64 = 0;
        let mut last_tap_id: u64 = 0;
        let mut incarnon_ctrl = IncarnonController::default();
        let mut ability_gesture = TimedAbilityGesture::default();
        let mut incarnon_phys_lmb_released = false;
        let mut manual_altfire_quiet_until: Option<Instant> = None;
        let mut active_tap: Option<(u16, Instant)> = None;
        let mut aux_tap: Option<(u16, Instant)> = None;
        let mut last_melee_ms: u64 = 0;
        let mut last_swap_ms: u64 = 0;
        let mut last_reload_ms: u64 = 0;
        let mut last_weapon_drop_ms: u64 = 0;
        let mut last_lease_owner = InputLeaseOwner::None;
        let mut modal_lease_started: Option<Instant> = None;
        const MAX_MODAL_LEASE: Duration = Duration::from_millis(15_000);
        const SEMI_FIRE_HOLD_MS: u64 = 30;
        const SEMI_FIRE_CYCLE_MS: u64 = 68;
        let t0 = Instant::now();

        loop {
            if SHUTDOWN.load(Ordering::Acquire) {
                arbiter.reset();
                incarnon_ctrl.reset();
                ability_gesture.reset();
                INCARNON_PAUSING.store(false, Ordering::Release);
                if let Ok(mut lease) = global_input_lease().lock() {
                    lease.release(last_lease_owner);
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(4));

            if RELEASE_REQUESTED.swap(false, Ordering::AcqRel) {
                arbiter.reset();
                active_tap = None;
                aux_tap = None;
                incarnon_ctrl.reset();
                ability_gesture.reset();
                incarnon_phys_lmb_released = false;
                INCARNON_PAUSING.store(false, Ordering::Release);
                if let Ok(mut lease) = global_input_lease().lock() {
                    lease.release(last_lease_owner);
                }
                last_lease_owner = InputLeaseOwner::None;
                modal_lease_started = None;
            }

            let snap = shared.read().unwrap().snapshot.clone();
            let dir = directive_slot().load();

            let Some(snap) = snap else {
                arbiter.reset();
                active_tap = None;
                aux_tap = None;
                incarnon_ctrl.reset();
                ability_gesture.reset();
                incarnon_phys_lmb_released = false;
                INCARNON_PAUSING.store(false, Ordering::Release);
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
                arbiter.reset();
                active_tap = None;
                aux_tap = None;
                incarnon_ctrl.reset();
                ability_gesture.reset();
                incarnon_phys_lmb_released = false;
                INCARNON_PAUSING.store(false, Ordering::Release);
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
                arbiter.reset();
                active_tap = None;
                aux_tap = None;
                incarnon_ctrl.reset();
                ability_gesture.reset();
                incarnon_phys_lmb_released = false;
                INCARNON_PAUSING.store(false, Ordering::Release);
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
            let grounded = TELEMETRY.read().unwrap().grounded;
            let now_inst = Instant::now();
            let now_ms = t0.elapsed().as_millis() as u64;

            let allow_operator = dir.allow_operator;
            let in_operator = snap.in_operator && allow_operator;
            arbiter.set_allow_operator(allow_operator);
            arbiter.set_combat_aim_smoothness(dir.aim_smoothness);
            arbiter.set_abcurves_config(dir.abcurves);

            if dir.tap_id != 0 && dir.tap_id != last_tap_id {
                last_tap_id = dir.tap_id;
                if let Some(scan) = dir.one_shot_scan {
                    if allow_operator || scan != SCAN_5 {
                        active_tap = Some((scan, now_inst + Duration::from_millis(65)));
                    }
                }
            }
            let manual_mmb_down = !incarnon_ctrl.holding_mmb() && key_down(0x04);
            let live_incarnon = *wf_mem::LIVE_INCARNON.read().unwrap();
            let inc_out = incarnon_ctrl.step(
                now_inst,
                dir.allow_auto_incarnon && dir.cursor_mode == wf_proto::CursorMode::Relative3DCamera,
                live_incarnon,
                manual_mmb_down,
            );
            INCARNON_PAUSING.store(inc_out.pause_all, Ordering::Release);
            if !inc_out.pause_all {
                incarnon_phys_lmb_released = false;
            }
            let suppress_lmb_for_incarnon = inc_out.pause_all;
            let want_incarnon_mmb = inc_out.press_mmb;
            // Only detect manual human MMB presses outside our own synthetic pulse (otherwise
            // `GetAsyncKeyState(0x04)` stays down on the exact tick our own MMB finishes).
            if !inc_out.pause_all && manual_mmb_down {
                manual_altfire_quiet_until = Some(now_inst + Duration::from_millis(700));
            }
            let manual_altfire_quiet = match manual_altfire_quiet_until {
                Some(until) if now_inst < until => true,
                _ => {
                    manual_altfire_quiet_until = None;
                    false
                }
            };
            let current_tap_scan = match active_tap {
                Some((scan, until)) if now_inst < until => Some(scan),
                _ => {
                    active_tap = None;
                    None
                }
            };
            if aux_tap.is_some_and(|(_, until)| now_inst >= until) {
                aux_tap = None;
            }

            let lease_owner = if dir.cursor_mode != wf_proto::CursorMode::Relative3DCamera {
                InputLeaseOwner::UiModalOrConsole
            } else if dir.interact_gate == InteractGate::ReviveDowned {
                InputLeaseOwner::Revive
            } else {
                InputLeaseOwner::Gameplay
            };
            let ability_gesture_suppressed = !dir.allow_abilities
                || inc_out.pause_all
                || lease_owner != InputLeaseOwner::Gameplay
                || dir.interact_gate != InteractGate::None;
            let current_ability_scan = ability_gesture.step(
                now_inst,
                dir.ability_cast_id,
                dir.ability_cast_scan,
                dir.ability_cast_hold_ms,
                ability_gesture_suppressed,
            );

            let mut ui_norm_pos: Option<[f32; 2]> = None;
            let (mut frame, atomic_release) =
                if dir.cursor_mode != wf_proto::CursorMode::Relative3DCamera {
                    let mut modal_keys: Vec<u16> = Vec::with_capacity(1);
                    if let Some(sc) = current_tap_scan {
                        modal_keys.push(sc);
                    }
                    let (out, ui_step) =
                        arbiter.step_ui_cursor(dir.cursor_mode, now_ms, true, &modal_keys);
                    ui_norm_pos = ui_step.ui_norm_pos;
                    (out.frame, out.atomic_release)
                } else if inc_out.pause_all {
                    // Pause all bot actions (movement, parkour, aim, fire, reload, melee, abilities)
                    // while pressing Alt-Fire and waiting for the Incarnon transform reload to finish.
                    arbiter.reset();
                    active_tap = None;
                    aux_tap = None;
                    ability_gesture.reset();
                    (wf_autopilot::TasInputFrame::default(), true)
                } else if dir.interact_gate != InteractGate::None {
                    let p_in = PredictiveArbiterInput {
                        now_ms,
                        matrix_seq,
                        camera_matrix: matrix,
                        focused: true,
                        owner: FlatInputOwner::Interact,
                        directive: None,
                        combat_aim_dir: None,
                        combat_fire: false,
                        interact_scan: dir.interact_scan,
                        grounded,
                        owner_keys: &[],
                    };
                    let out = arbiter.step_interact_gate(&p_in, dir.interact_gate, in_operator);
                    (out.frame, out.atomic_release)
                } else {
                    let basis = camera_basis_from_matrix(&matrix);
                    let eye = [player_pos[0], player_pos[1] + EYE_HEIGHT_M, player_pos[2]];
                    // Third-person camera sits behind and to the right of the Warframe; aiming from
                    // the live camera lens (`camera + 0x70`) eliminates shoulder parallax on the crosshair.
                    let cam_origin = wf_mem::LIVE_CAMERA_POS.read().unwrap().unwrap_or(eye);
                    let mov_impulse_active = dir.directive.is_some_and(|d| {
                        matches!(
                            d.action,
                            TasAction::BulletJump { .. }
                                | TasAction::VoidSling { .. }
                                | TasAction::WormholeCast { .. }
                        )
                    });

                    // Resolve whether `CombatAim` claims the single flat input owner for this tick.
                    // When auto-walk is active (`dir.directive.is_some()`) and only `autofire` is
                    // enabled (`!dir.allow_combat_aim`), keep `Locomotion` in charge of camera &
                    // parkour and trigger fire opportunistically when the crosshair crosses the target.
                    let combat_claim: Option<([f32; 3], f32, Option<([f32; 3], FireMode)>, bool)> =
                        if dir.allow_combat_aim
                            || (dir.allow_combat_fire && dir.directive.is_none())
                        {
                            match dir.combat.action {
                                CombatAction::Shoot { kind, aim_point, fire_mode, .. } => {
                                    resolve_live_combat_aim(&dir, aim_point, cam_origin, now_inst)
                                        .and_then(|live_aim| {
                                            let to_tgt = [
                                                live_aim[0] - cam_origin[0],
                                                live_aim[1] - cam_origin[1],
                                                live_aim[2] - cam_origin[2],
                                            ];
                                            let dist = d3(eye, live_aim);
                                            let is_priority = matches!(
                                                kind,
                                                TargetKind::CaptureTarget
                                                    | TargetKind::DestructibleGrate
                                                    | TargetKind::PriorityEnemy { is_objective: true }
                                                    | TargetKind::HostileEnemy { is_objective: true }
                                            );
                                            let close_priority = is_priority && dist <= 12.0;
                                            let ang_err = basis.map_or(0.0, |b| {
                                                let (ey, ep) = angular_error_to_dir(&b, to_tgt);
                                                ey.hypot(ep)
                                            });
                                            let allow_angle =
                                                if close_priority || dir.aim_fov_deg >= 359.5 {
                                                    std::f32::consts::PI + 0.01
                                                } else {
                                                    (dir.aim_fov_deg.clamp(0.0, 360.0) * 0.5)
                                                        .to_radians()
                                                };
                                            if ang_err <= allow_angle
                                                && (close_priority || !mov_impulse_active)
                                            {
                                                Some((
                                                    to_tgt,
                                                    dist,
                                                    Some((live_aim, fire_mode)),
                                                    false,
                                                ))
                                            } else {
                                                None
                                            }
                                        })
                                }
                                CombatAction::Melee { aim_point, .. } => {
                                    let live_aim = resolve_live_combat_aim(
                                        &dir,
                                        aim_point,
                                        cam_origin,
                                        now_inst,
                                    );
                                    live_aim.map(|pt| {
                                        let to_tgt = [
                                            pt[0] - cam_origin[0],
                                            pt[1] - cam_origin[1],
                                            pt[2] - cam_origin[2],
                                        ];
                                        let dist = d3(eye, pt);
                                        (to_tgt, dist, None, true)
                                    })
                                }
                                CombatAction::None => None,
                            }
                        } else {
                            None
                        };

                    if let Some((to_tgt, dist, shoot_spec, is_melee)) = combat_claim {
                        let mut combat_keys: Vec<u16> = Vec::with_capacity(6);
                        if let (Some(b), Some(d)) = (basis, dir.directive) {
                            let [w, a, s, d_key] =
                                compute_ground_wasd(d.move_dir_xz, b.fwd_xz, b.right_xz);
                            if w {
                                combat_keys.push(SCAN_W);
                            }
                            if a {
                                combat_keys.push(SCAN_A);
                            }
                            if s {
                                combat_keys.push(SCAN_S);
                            }
                            if d_key {
                                combat_keys.push(SCAN_D);
                            }
                            if (w || a || s || d_key) && d.state != SkillState::PrecisionArrival {
                                combat_keys.push(SCAN_SHIFT);
                            }
                        }
                        if is_melee
                            && !(suppress_lmb_for_incarnon || manual_altfire_quiet)
                            && dir.allow_combat_fire
                            && now_ms.saturating_sub(last_melee_ms) >= 140
                        {
                            last_melee_ms = now_ms;
                            aux_tap = Some((SCAN_E, now_inst + Duration::from_millis(45)));
                        }
                        if (suppress_lmb_for_incarnon || manual_altfire_quiet)
                            && aux_tap.is_some_and(|(sc, _)| {
                                sc == SCAN_R || sc == SCAN_F || sc == SCAN_E
                            })
                        {
                            aux_tap = None;
                        }
                        if let Some((sc, _)) = aux_tap {
                            combat_keys.push(sc);
                        }
                        if let Some(sc) = current_ability_scan {
                            combat_keys.push(sc);
                        }
                        let p_in = PredictiveArbiterInput {
                            now_ms,
                            matrix_seq,
                            camera_matrix: matrix,
                            focused: true,
                            owner: FlatInputOwner::CombatAim,
                            directive: dir.directive,
                            combat_aim_dir: Some(to_tgt),
                            combat_fire: false,
                            interact_scan: None,
                            grounded,
                            owner_keys: &combat_keys,
                        };
                        let mut out = arbiter.step(&p_in);
                        if !dir.allow_combat_aim {
                            out.frame.mouse_dx = 0;
                            out.frame.mouse_dy = 0;
                        }
                        if !out.atomic_release {
                            if let Some((aim_point, fire_mode)) = shoot_spec {
                                if dir.auto_ads
                                    && !(suppress_lmb_for_incarnon || manual_altfire_quiet)
                                {
                                    out.frame.rmb = true;
                                }
                                let fire_cone = if dir.weakpoint_only {
                                    (0.14 / dist.max(1.0)).clamp(0.015, 0.06)
                                } else if dist < 5.5 {
                                    0.36
                                } else if dist < 10.0 {
                                    0.24
                                } else if dist < 18.0 {
                                    0.14
                                } else {
                                    0.085
                                };
                                if dir.allow_combat_fire && out.camera_err_rad <= fire_cone {
                                    out.frame.lmb = match fire_mode {
                                        FireMode::Auto => true,
                                        FireMode::Semi | FireMode::Burst | FireMode::Charge => {
                                            (now_ms % SEMI_FIRE_CYCLE_MS) < SEMI_FIRE_HOLD_MS
                                        }
                                    };
                                    out.frame.telemetry.flick_state = FlickState::Firing {
                                        target: aim_point,
                                        matrix_seq,
                                        fire_mode,
                                    };
                                } else {
                                    out.frame.lmb = false;
                                    out.frame.telemetry.flick_state = FlickState::AimingTarget {
                                        target: aim_point,
                                        sent_at_ms: now_ms,
                                        matrix_seq,
                                        fire_mode,
                                        frames_waited: 0,
                                    };
                                }
                            }
                        }
                        (out.frame, out.atomic_release)
                    } else {
                        let p_in = PredictiveArbiterInput {
                            now_ms,
                            matrix_seq,
                            camera_matrix: matrix,
                            focused: true,
                            owner: FlatInputOwner::Locomotion,
                            directive: dir.directive,
                            combat_aim_dir: None,
                            combat_fire: false,
                            interact_scan: None,
                            grounded,
                            owner_keys: &[],
                        };
                        let mut out = arbiter.step(&p_in);
                        if !out.atomic_release {
                            if let Some(hold_sc) = dir.hold_ability_scan {
                                if allow_operator || hold_sc != SCAN_5 {
                                    out.frame.keys_down.push(hold_sc);
                                }
                            }
                            // Pure autofire during auto-walk (without auto-aim): pull trigger/melee
                            // whenever the natural locomotion crosshair crosses the target cone.
                            if !dir.allow_combat_aim && dir.allow_combat_fire {
                                match dir.combat.action {
                                    CombatAction::Shoot { aim_point, fire_mode, .. } => {
                                        if let Some(live_aim) = resolve_live_combat_aim(
                                            &dir, aim_point, cam_origin, now_inst,
                                        ) {
                                            let to_tgt = [
                                                live_aim[0] - cam_origin[0],
                                                live_aim[1] - cam_origin[1],
                                                live_aim[2] - cam_origin[2],
                                            ];
                                            let dist = d3(eye, live_aim);
                                            let ang_err = basis.map_or(f32::MAX, |b| {
                                                let (ey, ep) = angular_error_to_dir(&b, to_tgt);
                                                ey.hypot(ep)
                                            });
                                            let fire_cone = if dir.weakpoint_only {
                                                (0.14 / dist.max(1.0)).clamp(0.015, 0.06)
                                            } else if dist < 5.5 {
                                                0.36
                                            } else if dist < 10.0 {
                                                0.24
                                            } else if dist < 18.0 {
                                                0.14
                                            } else {
                                                0.085
                                            };
                                            if ang_err <= fire_cone {
                                                if dir.auto_ads
                                                    && !(suppress_lmb_for_incarnon
                                                        || manual_altfire_quiet)
                                                {
                                                    out.frame.rmb = true;
                                                }
                                                out.frame.lmb = match fire_mode {
                                                    FireMode::Auto => true,
                                                    FireMode::Semi | FireMode::Burst | FireMode::Charge => {
                                                        (now_ms % SEMI_FIRE_CYCLE_MS) < SEMI_FIRE_HOLD_MS
                                                    }
                                                };
                                            }
                                        }
                                    }
                                    CombatAction::Melee { .. }
                                        if !(suppress_lmb_for_incarnon || manual_altfire_quiet)
                                            && now_ms.saturating_sub(last_melee_ms) >= 140 =>
                                    {
                                        last_melee_ms = now_ms;
                                        aux_tap = Some((SCAN_E, now_inst + Duration::from_millis(45)));
                                    }
                                    _ => {}
                                }
                            }
                            let incarnon_quiet =
                                suppress_lmb_for_incarnon || manual_altfire_quiet;
                            if incarnon_quiet {
                                if aux_tap.is_some_and(|(sc, _)| {
                                    sc == SCAN_R || sc == SCAN_F || sc == SCAN_E
                                }) {
                                    aux_tap = None;
                                }
                            } else if dir.combat.need_warframe_weapons
                                && now_ms.saturating_sub(last_weapon_drop_ms) >= 500
                            {
                                if in_operator && allow_operator {
                                    last_weapon_drop_ms = now_ms;
                                    aux_tap = Some((SCAN_5, now_inst + Duration::from_millis(55)));
                                } else if !snap.in_operator {
                                    last_weapon_drop_ms = now_ms;
                                    aux_tap = Some((SCAN_2, now_inst + Duration::from_millis(45)));
                                }
                            } else if dir.combat.request_weapon_swap
                                && (dir.allow_combat_fire || dir.directive.is_some())
                                && now_ms.saturating_sub(last_swap_ms) >= 500
                            {
                                last_swap_ms = now_ms;
                                aux_tap = Some((SCAN_F, now_inst + Duration::from_millis(45)));
                            } else if dir.combat.request_reload
                                && (dir.allow_combat_fire || dir.directive.is_some())
                                && !out.pre_align_waiting
                                && !out.impulse_fired
                                && now_ms.saturating_sub(last_reload_ms) >= 900
                            {
                                last_reload_ms = now_ms;
                                aux_tap = Some((SCAN_R, now_inst + Duration::from_millis(45)));
                            }
                            if let Some((sc, _)) = aux_tap {
                                if allow_operator || sc != SCAN_5 {
                                    out.frame.keys_down.push(sc);
                                }
                            }
                            if let Some(sc) = current_ability_scan {
                                out.frame.keys_down.push(sc);
                            }
                        }
                        (out.frame, out.atomic_release)
                    }
                };

            if !atomic_release && dir.cursor_mode == wf_proto::CursorMode::Relative3DCamera {
                if let Some(scan) = current_tap_scan {
                    if allow_operator || scan != SCAN_5 {
                        frame.keys_down.push(scan);
                    }
                }
            }
            if !allow_operator {
                frame.keys_down.retain(|&sc| sc != SCAN_5);
            }
            frame.keys_down.sort_unstable();
            frame.keys_down.dedup();

            *ARBITER_TEL.write().unwrap() = frame.telemetry;
            HOLDING_ASCEND.store(frame.is_down(SCAN_SPACE), Ordering::Relaxed);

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
                        if let Some([nx, ny]) = ui_norm_pos {
                            let w = (snap.rect[2] - snap.rect[0]).max(1) as f32;
                            let h = (snap.rect[3] - snap.rect[1]).max(1) as f32;
                            let sx = snap.rect[0] + (nx.clamp(0.0, 1.0) * w).round() as i32;
                            let sy = snap.rect[1] + (ny.clamp(0.0, 1.0) * h).round() as i32;
                            let _ = lease.set_cursor_pos(lease_owner, sx, sy);
                        }
                        let in_3d = dir.cursor_mode == wf_proto::CursorMode::Relative3DCamera;
                        let quiet_3d = (suppress_lmb_for_incarnon || manual_altfire_quiet) && in_3d;
                        let mmb = want_incarnon_mmb && in_3d;
                        let lmb = frame.lmb && !quiet_3d;
                        let rmb = frame.rmb && !quiet_3d;
                        let _ = lease.apply_frame(
                            lease_owner,
                            &frame.keys_down,
                            frame.mouse_dx,
                            frame.mouse_dy,
                            lmb,
                            rmb,
                        );
                        if suppress_lmb_for_incarnon
                            && in_3d
                            && !incarnon_phys_lmb_released
                            && (key_down(0x01) || key_down(0x02))
                        {
                            // Release physically held LMB/RMB once on entering Incarnon pause so
                            // manual shooting/ADS does not block Warframe from accepting Alt-Fire.
                            incarnon_phys_lmb_released = true;
                            if key_down(0x01) {
                                let _ = lease.send_mouse_btn(lease_owner, true, false);
                            }
                            if key_down(0x02) {
                                let _ = lease.send_mouse_btn(lease_owner, false, false);
                            }
                        }
                        let _ = lease.send_middle_btn(lease_owner, mmb);
                    }
                }
                lease.current_owner()
            } else {
                InputLeaseOwner::None
            };

            // Update WASD+Shift indicator for GUI/state.
            let wasd_shift = [
                frame.is_down(SCAN_W),
                frame.is_down(SCAN_A),
                frame.is_down(SCAN_S),
                frame.is_down(SCAN_D),
                frame.is_down(SCAN_SHIFT),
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
    .expect("spawn tas-arbiter")
}

fn resolve_nav_v2_worker_and_family(
    active_barrier: Option<wf_spatial::telemetry::InteractiveBarrier>,
    interact_gate: InteractGate,
    effective_frame: wf_proto::FrameKind,
    vehicle: wf_proto::VehicleKind,
    state: SkillState,
    in_operator: bool,
    gauss_rush_active: bool,
    buff_remaining_s: f32,
) -> (WorkerId, &'static str) {
    if interact_gate == InteractGate::ReviveDowned {
        return (WorkerId::ModalRevive, "UniversalParkour");
    }
    if active_barrier.is_some() {
        return (WorkerId::WorldBarrier, "UniversalParkour");
    }
    if in_operator {
        return (WorkerId::Operator, "OperatorParkour");
    }
    match vehicle {
        wf_proto::VehicleKind::Archwing => return (WorkerId::Archwing, "Archwing"),
        wf_proto::VehicleKind::KDrive => return (WorkerId::KDrive, "KDrive"),
        wf_proto::VehicleKind::Operator => return (WorkerId::Operator, "OperatorParkour"),
        wf_proto::VehicleKind::Necramech | wf_proto::VehicleKind::None => {}
    }
    if state == SkillState::FlightFollow {
        return match effective_frame {
            wf_proto::FrameKind::Titania => (WorkerId::Titania, "TitaniaFlight"),
            wf_proto::FrameKind::Wukong => (WorkerId::Wukong, "WukongCloud"),
            _ => (WorkerId::Archwing, "Flight3D"),
        };
    }
    match effective_frame {
        wf_proto::FrameKind::Volt if buff_remaining_s > 0.0 => (WorkerId::Volt, "VoltSpeed"),
        wf_proto::FrameKind::Gauss if gauss_rush_active => (WorkerId::Gauss, "GaussRush"),
        wf_proto::FrameKind::Nova => (WorkerId::Nova, "NovaPortal"),
        wf_proto::FrameKind::Zephyr => (WorkerId::Zephyr, "ZephyrTailwind"),
        _ => (WorkerId::Parkour, "UniversalParkour"),
    }
}

fn start_planner_thread(shared: Arc<RwLock<Shared>>) -> std::thread::JoinHandle<()> {
    PLANNER_PANICKED.store(false, Ordering::Release);
    std::thread::Builder::new()
        .name("tas-planner".to_owned())
        .spawn(move || {
        let mut pipeline = NavV2Pipeline::new();
        let mut calibrator = SpeedCalibrator::default();
        let physics_model = TasPhysics::default().model;
        let mut director = MissionDirector::default();
        let mut hack_ctrl = ConsoleHackingWorker::new();
        let mut ability_ctrl = wf_autopilot::ability_controller::AbilityController::new();
        let guards = GuardOrchestrator::with_default_guards();
        let mut modal_worker = ModalVisionWorker::start_live(DEFAULT_POLL_HZ);
        let mut endless_vote_tracker = EndlessVoteTracker::default();
        let mut last_defense_mem_poll: Option<Instant> = None;
        let mut mem_defense_open: Option<bool> = None;
        let mut live_prompt_open = false;
        let mut live_prompt_seq: u32 = 0;

        // Always-on background `IndoorNavMesh` builder (Stage 1 <=40 m -> Stage 2 -> Stage 3 Pass-2 links).
        let navmesh_tile_size_m = crate::runtime::IndoorNavMeshDriver::default().tile_size_m();
        let navmesh_worker =
            crate::runtime::NavMeshWorker::spawn(crate::runtime::IndoorNavMeshDriver::default());
        let mut last_navmesh_geom_ptr: usize = 0;

        let mut modal_incident_logged = false;
        let mut keybinds = current_keybinds();
        let mut last_keybinds_gen = keybinds_generation();
        let mut interact_scan = wf_autopilot::minigames::scancode_for_key_name(&keybinds.interact_key);
        let mut archwing_scan = wf_autopilot::minigames::scancode_for_key_name(&keybinds.archwing_launcher)
            .unwrap_or(SCAN_ARCHWING_LAUNCHER);
        let mut kdrive_scan = wf_autopilot::minigames::scancode_for_key_name(&keybinds.kdrive_launcher)
            .unwrap_or(SCAN_KDRIVE_LAUNCHER);
        let mut ability_scans = resolve_ability_scancodes(&keybinds);

        let mut prev_recovery_active = false;
        let mut prev_console_gate = false;
        let mut prev_pressure_plate = false;
        let mut was_active = false;

        // Dedicated non-blocking SPSC/MPSC `AsyncReplayWriter` (#60): 0 filesystem I/O in control loop!
        let async_replay = AsyncReplayWriter::new(replay::replays_root());
        let replay_tx = async_replay.sender();
        let _panic_guard = PlannerPanicGuard {
            replay_tx: replay_tx.clone(),
        };
        let mut active_run_id: Option<(String, String)> = None;

        // Background worker for `SceneDump` (`export_snap`): guarantees 0 mesh clones and 0 `std::fs`
        // calls inside the 60 Hz planner loop!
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
        let mut last_vel: [f32; 3] = [0.0; 3];
        let mut same_pos_s: f32 = 0.0;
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
        let mut next_tap_id: u64 = 1;
        let mut next_ability_cast_id: u64 = 1;
        let mut prev_raw_in_operator = false;
        let mut prev_ability_form = wf_proto::AvatarForm::Warframe;
        let mut last_one_shot_scan: Option<u16> = None;
        let mut one_shot_cd_s: f32 = 0.0;
        let mut desync_observer = DesyncObserver::default();
        let mut tracked_mode = MoveMode::ParkourGround;
        let mut buff_remaining_s = 0.0f32;
        let mut gauss_rush_active = false;
        let mut persisted_agent = AgentState::default();
        let mut last_impulse_at = Instant::now();
        let mut last_bj_plan_at: Option<Instant> = None;
        let mut last_air_roll_cmd_at: Option<Instant> = None;
        let mut air_roll_retried: bool = false;
        let mut prev_directive_kind: Option<u8> = None;
        let mut prev_action_needs_impulse = false;
        let mut prev_move_dir_3d: [f32; 3] = [0.0, 0.0, 1.0];
        let mut airborne_since_s: f32 = 0.0;
        let mut still_s: f32 = 0.0;
        let mut prev_cap_pos: Option<[f32; 3]> = None;
        let mut cap_vel_ema: [f32; 3] = [0.0; 3];
        let mut cap_interact_s: f32 = 0.0;
        let mut prev_in_operator: bool = false;
        let mut op_elapsed_s: f32 = 0.0;
        let mut op_in_burst: bool = false;
        let mut since_sling_s: f32 = 5.0;

        // Dedicated ~20 Hz (`>= 45 ms`) camera telemetry sanitizer so 60 Hz frame phase-beats never
        // produce synthetic `cam_accel` spikes in `TRACE_SAMPLES` or `DecisionFrame`.
        let mut trace_cam_sanitizer = TelemetrySanitizer::new();
        let mut last_trace_cam_at: Option<Instant> = None;
        let mut last_trace_cam_yp: Option<(f32, f32)> = None;
        let mut trace_cam_kin: (f32, f32, f32, f32) = (0.0, 0.0, 0.0, 0.0);
        let mut cam_suppress_until: Option<Instant> = None;
        let mut last_trace_emit_at: Option<Instant> = None;
        let mut last_trace_action_kind: Option<u8> = None;

        let planner_t0 = Instant::now();
        let mut detached_since: Option<Instant> = None;
        let mut last_route_gen: u64 = u64::MAX;
        let mut last_route_phase: String = String::new();
        let mut seen_phases: Vec<String> = Vec::new();
        let mut cached_macro_route: Vec<[f32; 3]> = Vec::new();
        let mut cached_macro_jumps: Vec<bool> = Vec::new();
        let mut last_drop_pos: Option<[f32; 3]> = None;
        let mut next_tick_at = Instant::now();

        loop {
            let cur_kb_gen = keybinds_generation();
            if cur_kb_gen != last_keybinds_gen {
                keybinds = current_keybinds();
                interact_scan = wf_autopilot::minigames::scancode_for_key_name(&keybinds.interact_key);
                archwing_scan = wf_autopilot::minigames::scancode_for_key_name(&keybinds.archwing_launcher)
                    .unwrap_or(SCAN_ARCHWING_LAUNCHER);
                kdrive_scan = wf_autopilot::minigames::scancode_for_key_name(&keybinds.kdrive_launcher)
                    .unwrap_or(SCAN_KDRIVE_LAUNCHER);
                ability_scans = resolve_ability_scancodes(&keybinds);
                last_keybinds_gen = cur_kb_gen;
            }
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

            let cfg = CONFIG.lock().unwrap().clone();
            let abilities_cfg = crate::tas::abilities_store::current_config();
            let standalone_combat = !cfg.on && (cfg.auto_aim || cfg.autofire);
            // Crisp 60 Hz (16 ms) planner cadence while auto-walk or standalone combat is active,
            // 40 Hz (25 ms) when watching Auto-Incarnon or Ability System alone, else 25 Hz (40 ms).
            let tick_dur = Duration::from_millis(if cfg.on || standalone_combat {
                16
            } else if cfg.auto_incarnon || abilities_cfg.enabled {
                25
            } else {
                40
            });
            let now_pace = Instant::now();
            if next_tick_at > now_pace {
                std::thread::sleep(next_tick_at - now_pace);
                next_tick_at += tick_dur;
            } else {
                next_tick_at = now_pace + tick_dur;
            }

            if last_cfg_profile != cfg.profile {
                last_cfg_profile = cfg.profile;
                desync_observer.reset();
                tracked_mode = MoveMode::ParkourGround;
                persisted_agent.mode = MoveMode::ParkourGround;
                buff_remaining_s = 0.0;
                gauss_rush_active = false;
            }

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
                            pipeline.reset();
                            trace_cam_sanitizer.reset();
                            last_trace_cam_at = None;
                            last_trace_cam_yp = None;
                            trace_cam_kin = (0.0, 0.0, 0.0, 0.0);
                            last_trace_emit_at = None;
                            last_trace_action_kind = None;
                            seen_phases.clear();
                            last_route_gen = u64::MAX;
                            last_route_phase.clear();
                            cached_macro_route.clear();
                            cached_macro_jumps.clear();
                            director.barriers_mut().clear_session_pits();
                            last_drop_pos = None;
                            still_s = 0.0;
                            run_started = None;
                            speed_sum = 0.0;
                            speed_cnt = 0;
                            max_speed = 0.0;
                            was_active = false;
                        }
                        detached_since = None;
                    }
                }
                let detached_verdict = guards.evaluate(&GuardContext {
                    window_focused: false,
                    process_attached: false,
                    is_downed: false,
                    in_cinematic: false,
                    in_nullifier_bubble: false,
                    mode_desynced: false,
                });
                let (guard_allow_abilities, guard_reason) = derive_ability_guard_gate(
                    &detached_verdict,
                    false,
                    InteractGate::None,
                    InputLeaseOwner::None,
                    false,
                    wf_proto::VehicleKind::None,
                );
                let _ = step_ability_system(
                    &mut ability_ctrl,
                    &mut next_ability_cast_id,
                    AbilityStepParams {
                        abilities_cfg: &abilities_cfg,
                        form: wf_proto::AvatarForm::Warframe,
                        suit_class: None,
                        in_combat_zone: false,
                        slots: [wf_proto::AbilitySlotTelemetry::Unavailable; 4],
                        delegated_energy: None,
                        vit_energy: None,
                        ability_scans: &ability_scans,
                        now_ms: planner_t0.elapsed().as_millis() as u64,
                        guard_allow_abilities,
                        guard_reason: guard_reason.as_deref(),
                        nullified: false,
                        respawn_pit_drop: false,
                        policy_claimed_slots: [false; 4],
                    },
                );
                directive_slot().store(PlannerDirective::default());
                continue;
            };
            detached_since = None;

            let raw_in_operator = snap.in_operator;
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
            let avatar_swapped = snap.in_operator != prev_in_operator;
            let vel = if avatar_swapped {
                // Avatar swap (Warframe <-> Operator) shifts root height by ~1.5 m in 1 tick.
                same_pos_s = 0.0;
                last_vel = [0.0; 3];
                [0.0; 3]
            } else if let Some(pp) = prev_pos {
                if player == pp {
                    // At 60 Hz planner cadence, Warframe at 60 FPS can occasionally present an
                    // identical position on two adjacent reads; hold `last_vel` for < 45 ms so
                    // we don't inject synthetic 1-tick `[0, 0, 0]` speed drops.
                    same_pos_s = (same_pos_s + dt).min(1.0);
                    if same_pos_s < 0.045 {
                        last_vel
                    } else {
                        last_vel = [0.0; 3];
                        [0.0; 3]
                    }
                } else {
                    same_pos_s = 0.0;
                    let raw = [
                        (player[0] - pp[0]) / dt,
                        (player[1] - pp[1]) / dt,
                        (player[2] - pp[2]) / dt,
                    ];
                    let clamped = if raw[0].hypot(raw[2]) < 120.0 && raw[1].abs() < 120.0 {
                        raw
                    } else {
                        [0.0; 3]
                    };
                    last_vel = clamped;
                    clamped
                }
            } else {
                [0.0; 3]
            };
            prev_pos = Some(player);
            let cur_speed = (vel[0] * vel[0] + vel[1] * vel[1] + vel[2] * vel[2]).sqrt();

            let coll = router::COLLISION.read().unwrap().clone();
            let sight = router::GEOM.read().unwrap().clone();
            let dynamics = router::DYNAMIC_OBSTACLES.read().unwrap().clone();

            // Time-based grounded confirmation (0.10 s stationary / 0.30 s flat vy) matching 60 Hz cleanly.
            if vel[1].abs() < 0.25 && tracked_mode != MoveMode::Flight3D {
                still_s = (still_s + dt).min(5.0);
            } else {
                still_s = 0.0;
            }
            let grounded = if (still_s >= 0.10 && cur_speed < 0.35) || still_s >= 0.30 {
                true
            } else {
                coll.as_deref().map_or(vel[1].abs() < 0.8, |g| {
                    if vel[1].abs() >= 2.5 {
                        return false;
                    }
                    const OFFSETS: [[f32; 2]; 5] =
                        [[0.0, 0.0], [0.28, 0.0], [-0.28, 0.0], [0.0, 0.28], [0.0, -0.28]];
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

            // Detect new mission / world collision pointer change -> reset NavV2Pipeline & rebuild IndoorNavMesh.
            let coll_ptr = coll.as_ref().map_or(0, |a| Arc::as_ptr(a) as usize);
            if coll_ptr != last_navmesh_geom_ptr {
                last_navmesh_geom_ptr = coll_ptr;
                pipeline.reset();
                ability_ctrl.reset_mission();
                trace_cam_sanitizer.reset();
                last_trace_cam_at = None;
                last_trace_cam_yp = None;
                trace_cam_kin = (0.0, 0.0, 0.0, 0.0);
                director.barriers_mut().clear_session_pits();
                calibrator = SpeedCalibrator::default();
                last_drop_pos = None;
                last_route_gen = u64::MAX;
                last_route_phase.clear();
                cached_macro_route.clear();
                cached_macro_jumps.clear();
                prev_recovery_active = false;
                cached_topology = coll.as_deref().map_or(
                    wf_proto::WorldTopology::Indoor,
                    wf_spatial::landscape::detect_world_topology,
                );
                if let Some(ref g_arc) = coll {
                    if let Some((lo, _)) = wf_spatial::navmesh::level_bounds(g_arc) {
                        navmesh_worker.set_world(Arc::clone(g_arc), lo, navmesh_tile_size_m);
                    }
                }
            }
            let topology = cached_topology;
            let ee_state = crate::runtime::eelog::latest_state();
            let want_endless_vote = cfg.director_cfg.endless_vote_mode
                != wf_proto::EndlessVoteMode::Off
                || (cfg.on && cfg.director_enabled);
            if want_endless_vote
                && last_defense_mem_poll
                    .is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(ENDLESS_VOTE_MEM_POLL_MS))
            {
                last_defense_mem_poll = Some(now);
                mem_defense_open = wf_mem::mining_reader::is_defense_reward_open(snap.pid).ok();
            } else if !want_endless_vote {
                mem_defense_open = None;
            }
            let effective_prompt_open = mem_defense_open.unwrap_or(ee_state.endless_prompt_open);
            if effective_prompt_open && !live_prompt_open {
                live_prompt_seq = live_prompt_seq.wrapping_add(1);
            }
            live_prompt_open = effective_prompt_open;
            LIVE_ENDLESS_PROMPT_OPEN.store(effective_prompt_open, Ordering::Relaxed);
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
            let ui_modal = if effective_prompt_open && eval.ui_modal == wf_proto::UiModalState::None
            {
                wf_proto::UiModalState::EndlessVote {
                    completed_rotations: ee_state.completed_rotations,
                }
            } else {
                eval.ui_modal
            };
            let dir_interact_stop = eval.interact_stop;
            let interact_radius_m = eval.interact_radius_m.unwrap_or(2.2);

            if coll_ptr != 0 {
                // Keep IndoorNavMesh tiles pre-baking around the player & current objective even while idle.
                navmesh_worker.set_focus(player, goal);
            }
            if interact_gate != InteractGate::None {
                modal_interact_until = Some(now + Duration::from_secs(6));
            }
            if eval.reset_local_stop_gates {
                pipeline.clear_door_hazards();
            }

            let ability_snap = wf_mem::latest_abilities();
            let ability_form_changed = ability_snap.form != prev_ability_form;
            let manual_respawn_pit_drop = !raw_in_operator
                && !prev_raw_in_operator
                && !ability_form_changed
                && prev_player_pos.is_some_and(|pp| d3(pp, player) >= 9.0 && player[1] > pp[1] + 2.5);
            prev_raw_in_operator = raw_in_operator;
            prev_ability_form = ability_snap.form;
            let ability_now_ms = planner_t0.elapsed().as_millis() as u64;

            if !cfg.on {
                if was_active {
                    pipeline.reset();
                    trace_cam_sanitizer.reset();
                    last_trace_cam_at = None;
                    last_trace_cam_yp = None;
                    trace_cam_kin = (0.0, 0.0, 0.0, 0.0);
                    last_trace_emit_at = None;
                    last_trace_action_kind = None;
                    was_active = false;
                }
                hack_ctrl.reset();
                modal_interact_until = None;
                let standalone_vote_choice = wf_autopilot::director::resolve_endless_vote_choice(
                    cfg.director_cfg.endless_vote_mode,
                    cfg.director_cfg.endless_min_waves,
                    ee_state.completed_waves,
                );
                let vote_step = endless_vote_tracker.step(
                    effective_prompt_open,
                    live_prompt_seq,
                    standalone_vote_choice,
                    now,
                );
                if vote_step != EndlessVoteStep::Idle && !snap.hidden && aim::game_focused(snap.pid)
                {
                    #[cfg(windows)]
                    let hwnd = unsafe { GetForegroundWindow() };
                    #[cfg(target_os = "linux")]
                    let hwnd = wf_mem::active_window().map_or(0, |window| window as isize);
                    let vote_modal = wf_proto::UiModalState::EndlessVote {
                        completed_rotations: ee_state.completed_rotations,
                    };
                    modal_worker.set_modal(vote_modal, hwnd);
                    let latest_vis = modal_worker.latest();
                    let (cursor_mode, vote_status) = match vote_step {
                        EndlessVoteStep::Click { extract } => {
                            let target = match latest_vis.as_ref().map(|s| &s.result) {
                                Some(crate::ui_vision::ModalVisionResult::EndlessVote(btns)) => {
                                    if extract {
                                        btns.extract_norm
                                    } else {
                                        btns.continue_norm
                                    }
                                }
                                _ => {
                                    if extract {
                                        [0.314, 0.52]
                                    } else {
                                        [0.686, 0.52]
                                    }
                                }
                            };
                            (
                                wf_proto::CursorMode::AbsoluteUiCursor {
                                    norm_x: target[0],
                                    norm_y: target[1],
                                    click_left: true,
                                    click_right: false,
                                },
                                if extract {
                                    format!(
                                        "автовыбор: эвакуация (волна {})",
                                        ee_state.completed_waves
                                    )
                                } else {
                                    format!("автовыбор: битва (волна {})", ee_state.completed_waves)
                                },
                            )
                        }
                        EndlessVoteStep::Waiting => (
                            wf_proto::CursorMode::Relative3DCamera,
                            "автовыбор: ожидание экрана".to_owned(),
                        ),
                        EndlessVoteStep::Idle => unreachable!(),
                    };
                    directive_slot().store(PlannerDirective {
                        active: cursor_mode != wf_proto::CursorMode::Relative3DCamera,
                        cursor_mode,
                        ..PlannerDirective::default()
                    });
                    if let Ok(mut t) = TELEMETRY.write() {
                        t.status = vote_status;
                        t.completed_rotations = ee_state.completed_rotations;
                        t.active_worker = Some(WorkerId::ModalEndlessVote);
                    }
                    continue;
                }
                modal_worker.set_modal(wf_proto::UiModalState::None, 0);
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
                cached_macro_jumps.clear();
                director.barriers_mut().clear_session_pits();
                last_drop_pos = None;
                still_s = 0.0;
                run_started = None;
                speed_sum = 0.0;
                speed_cnt = 0;
                max_speed = 0.0;
                persisted_agent.sling_energy = 100.0;
                persisted_agent.transference_cd_s = 0.0;
                tracked_mode = MoveMode::ParkourGround;
                buff_remaining_s = 0.0;
                gauss_rush_active = false;
                prev_recovery_active = false;
                prev_console_gate = false;
                prev_pressure_plate = false;
                prev_in_operator = false;
                op_elapsed_s = 0.0;
                op_in_burst = false;
                since_sling_s = 5.0;
                let (standalone_snap, manual_guard_str, eff) = step_no_locomotion_tick(
                    &guards,
                    &mut ability_ctrl,
                    &mut next_ability_cast_id,
                    NoLocomotionTickInput {
                        cfg: &cfg,
                        abilities_cfg: &abilities_cfg,
                        snap: &snap,
                        player,
                        vel,
                        vit,
                        cap_snap: &cap_snap,
                        ee_state: &ee_state,
                        ui_modal,
                        dir_cursor_mode,
                        ability_snap: &ability_snap,
                        ability_scans: &ability_scans,
                        ability_now_ms,
                        respawn_pit_drop: manual_respawn_pit_drop,
                        sight: sight.as_deref(),
                        coll: coll.as_deref(),
                    },
                );
                if let Ok(mut t) = TELEMETRY.write() {
                    t.cur_speed = cur_speed;
                    t.vy = vel[1];
                    t.grounded = grounded;
                    t.goal = goal;
                    t.stop_dist = goal.map_or(0.0, |g| d3(player, g));
                    t.phase = phase.to_owned();
                    t.tile_id = tile_id;
                    t.status = if standalone_combat {
                        "бой (ручной)".to_owned()
                    } else if abilities_cfg.enabled {
                        "способности (ручной)".to_owned()
                    } else {
                        "остановлен".to_owned()
                    };
                    t.combat_snap_line = standalone_snap;
                    t.completed_rotations = ee_state.completed_rotations;
                    t.topology = topology;
                    t.active_frame = eff;
                    t.detected_frame = cap_snap.frame;
                    t.effective_frame = eff;
                    t.active_vehicle = cap_snap.vehicle;
                    t.active_family = "UniversalParkour".to_owned();
                    t.respawn_pits = 0;
                    t.active_worker = None;
                    t.guard_verdict = manual_guard_str;
                    t.transition_state = TransitionPhase::Idle;
                    t.hold_zone_exempt_stuck = eval_flags.hold_zone_exempt_stuck;
                    t.backtracking = false;
                    t.active_hazards.clear();
                    t.skill_state.clear();
                }
                continue;
            }
            was_active = true;

            // P0: Active 2D UI Modal (`EndlessVote` «Battle / Extract», `HubBountyBoard`, or `ConsoleHack` minigame).
            if ui_modal != wf_proto::UiModalState::None {
                pipeline.reset_cam_telemetry();
                trace_cam_sanitizer.reset();
                last_trace_cam_yp = None;
                cam_suppress_until = Some(now + Duration::from_millis(300));
                #[cfg(windows)]
                let hwnd = unsafe { GetForegroundWindow() };
                // Linux: активное окно переднего плана (X11 id); 0 — активно Wayland-окно или его нет.
                #[cfg(target_os = "linux")]
                let hwnd = wf_mem::active_window().map_or(0, |window| window as isize);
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
                        let should_extract = wf_autopilot::director::resolve_endless_vote_choice(
                            cfg.director_cfg.endless_vote_mode,
                            cfg.director_cfg.endless_min_waves,
                            ee_state.completed_waves,
                        )
                        .unwrap_or(completed_rotations >= cfg.director_cfg.target_rotations);
                        let cursor = match latest_vis.as_ref().map(|s| &s.result) {
                            Some(crate::ui_vision::ModalVisionResult::EndlessVote(btns)) => {
                                let target = if should_extract {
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
                let eff = cfg.locomotion.effective_frame(cap_snap.frame);
                let _ = step_ability_system(
                    &mut ability_ctrl,
                    &mut next_ability_cast_id,
                    AbilityStepParams {
                        abilities_cfg: &abilities_cfg,
                        form: ability_snap.form,
                        suit_class: ability_snap.suit_class.as_deref(),
                        in_combat_zone: ability_snap.in_combat_zone,
                        slots: ability_snap.slots,
                        delegated_energy: ability_snap.energy,
                        vit_energy: vit.energy,
                        ability_scans: &ability_scans,
                        now_ms: ability_now_ms,
                        guard_allow_abilities: false,
                        guard_reason: Some("ui modal or minigame active"),
                        nullified: cap_snap.nullified,
                        respawn_pit_drop: manual_respawn_pit_drop,
                        policy_claimed_slots: wf_autopilot::ability_controller::policy_claimed_slots(
                            &cfg.locomotion,
                            eff,
                            cfg.on,
                        ),
                    },
                );
                directive_slot().store(PlannerDirective {
                    active: true,
                    directive: None,
                    combat: CombatDirective::default(),
                    allow_combat_aim: false,
                    allow_combat_fire: false,
                    auto_ads: false,
                    weakpoint_only: false,
                    aim_smoothness: cfg.aim_smoothness,
                    abcurves: cfg.abcurves,
                    aim_fov_deg: cfg.aim_fov_deg,
                    combat_target_addr: 0,
                    combat_aim_offset: [0.0; 3],
                    allow_operator: false,
                    interact_gate: InteractGate::None,
                    interact_scan,
                    cursor_mode: modal_cursor,
                    one_shot_scan: modal_scan,
                    hold_ability_scan: None,
                    tap_id,
                    allow_auto_incarnon: false,
                    allow_abilities: false,
                    ability_cast_id: 0,
                    ability_cast_scan: None,
                    ability_cast_hold_ms: 0,
                });
                if let Ok(mut t) = TELEMETRY.write() {
                    t.phase = phase.to_owned();
                    t.status = format!("UI-модал: {phase}");
                    t.completed_rotations = ee_state.completed_rotations;
                    t.topology = topology;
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

            let Some(goal_pos) = goal else {
                let (no_goal_snap, no_goal_guard_str, eff) = step_no_locomotion_tick(
                    &guards,
                    &mut ability_ctrl,
                    &mut next_ability_cast_id,
                    NoLocomotionTickInput {
                        cfg: &cfg,
                        abilities_cfg: &abilities_cfg,
                        snap: &snap,
                        player,
                        vel,
                        vit,
                        cap_snap: &cap_snap,
                        ee_state: &ee_state,
                        ui_modal: wf_proto::UiModalState::None,
                        dir_cursor_mode,
                        ability_snap: &ability_snap,
                        ability_scans: &ability_scans,
                        ability_now_ms,
                        respawn_pit_drop: manual_respawn_pit_drop,
                        sight: sight.as_deref(),
                        coll: coll.as_deref(),
                    },
                );
                if let Ok(mut t) = TELEMETRY.write() {
                    t.cur_speed = cur_speed;
                    t.vy = vel[1];
                    t.grounded = grounded;
                    t.phase = phase.to_owned();
                    t.tile_id = tile_id;
                    t.status = if cfg.auto_aim || cfg.autofire {
                        "бой (нет цели)".to_owned()
                    } else if abilities_cfg.enabled {
                        "способности (нет цели)".to_owned()
                    } else {
                        "нет цели".to_owned()
                    };
                    t.trajectory.clear();
                    t.combat_snap_line = no_goal_snap;
                    t.completed_rotations = ee_state.completed_rotations;
                    t.topology = topology;
                    t.active_frame = eff;
                    t.detected_frame = cap_snap.frame;
                    t.effective_frame = eff;
                    t.active_vehicle = cap_snap.vehicle;
                    t.active_family = "UniversalParkour".to_owned();
                    t.respawn_pits = director.barriers().session_pits().len();
                    t.guard_verdict = no_goal_guard_str;
                }
                continue;
            };

            let run_t0 = *run_started.get_or_insert(now);
            speed_sum += cur_speed as f64;
            speed_cnt += 1;
            max_speed = max_speed.max(cur_speed);
            let avg_speed = (speed_sum / speed_cnt.max(1) as f64) as f32;

            let effective_frame = cfg.locomotion.effective_frame(cap_snap.frame);
            let live_profile = match effective_frame {
                wf_proto::FrameKind::Titania if cfg.locomotion.frame_ability_enabled(wf_proto::FrameKind::Titania) => {
                    MovementProfile::TitaniaFlight
                }
                wf_proto::FrameKind::Wukong if cfg.locomotion.frame_ability_enabled(wf_proto::FrameKind::Wukong) => {
                    MovementProfile::WukongCloud
                }
                wf_proto::FrameKind::Volt if cfg.locomotion.frame_ability_enabled(wf_proto::FrameKind::Volt) => {
                    MovementProfile::VoltSpeed
                }
                wf_proto::FrameKind::Gauss if cfg.locomotion.frame_ability_enabled(wf_proto::FrameKind::Gauss) => {
                    MovementProfile::GaussRush
                }
                wf_proto::FrameKind::Nova if cfg.locomotion.frame_ability_enabled(wf_proto::FrameKind::Nova) => {
                    MovementProfile::NovaPortal
                }
                _ if cfg.locomotion.allow_archwing
                    && cap_snap.vehicle == wf_proto::VehicleKind::Archwing =>
                {
                    MovementProfile::Flight3D
                }
                _ => cfg.profile,
            };

            if cfg.record_replay && active_run_id.is_none() {
                let id = format!("tas_{}", replay::now_unix_ms());
                let label = format!("TAS NavV2 {live_profile:?}");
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
            } else if (cfg.locomotion.allow_archwing
                && cap_snap.vehicle == wf_proto::VehicleKind::Archwing)
                || live_profile == MovementProfile::Flight3D
            {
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
            match desync {
                DesyncCorrection::ResetToParkourAir => {
                    current_mode = MoveMode::ParkourAir;
                    tracked_mode = MoveMode::ParkourAir;
                    buff_remaining_s = 0.0;
                    gauss_rush_active = false;
                }
                DesyncCorrection::ExitFlightForInteract => {
                    effective_interact_gate = InteractGate::ExitFlightForInteract;
                    tracked_mode = MoveMode::ParkourAir;
                }
                DesyncCorrection::None => {}
            }

            // Persist internal AgentState across live 60 Hz ticks (energy, charges, cooldowns).
            persisted_agent.pos = player;
            persisted_agent.vel = vel;
            persisted_agent.mode = current_mode;
            persisted_agent.grounded = grounded;
            persisted_agent.in_water = false;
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
                && vel[1] > -3.5
                && cur_speed < 22.0
            {
                persisted_agent.air_roll_ok = true;
                air_roll_retried = true;
            }
            since_sling_s = (since_sling_s + dt).min(10.0);
            if avatar_swapped {
                persisted_agent.action_lock_s = 0.0;
                persisted_agent.transference_cd_s = if snap.in_operator { 0.18 } else { 0.75 };
                prev_in_operator = snap.in_operator;
            }
            let holding_space = HOLDING_ASCEND.load(Ordering::Relaxed);
            if snap.in_operator {
                op_elapsed_s += dt;
                if op_elapsed_s > 0.12 && cur_speed >= 22.0 {
                    if !op_in_burst {
                        op_in_burst = true;
                        persisted_agent.sling_energy = (persisted_agent.sling_energy - 25.0).max(0.0);
                    }
                    since_sling_s = 0.0;
                } else {
                    if cur_speed < 16.0 || (holding_space && cur_speed < 22.0) {
                        op_in_burst = false;
                    }
                    if since_sling_s >= 1.1 && !holding_space {
                        persisted_agent.sling_energy = (persisted_agent.sling_energy + 25.0 * dt).min(100.0);
                    }
                }
            } else {
                op_elapsed_s = 0.0;
                op_in_burst = false;
                persisted_agent.sling_energy = (persisted_agent.sling_energy + 26.0 * dt).min(100.0);
            }

            // Track Respawn Pit teleports in `MissionDirector`'s barrier state as well (feeds `pits`).
            if !grounded && vel[1] < -4.0 {
                last_drop_pos = Some(player);
            } else if grounded {
                last_drop_pos = None;
            }
            let respawn_pit_drop = director.barriers_mut().track_respawn_pit(
                prev_player_pos,
                player,
                goal_pos,
                last_drop_pos,
                snap.in_operator,
                avatar_swapped ^ snap.in_operator,
            );

            // Clear temporary locked-door hazards once a console `[X]` activates or pressure plate finishes.
            let is_pressure_plate_now = eval_flags
                .active_barrier
                .is_some_and(|b| matches!(b.kind, wf_spatial::telemetry::InteractiveBarrierKind::PressurePlate));
            let console_gate_now =
                effective_interact_gate == InteractGate::ConsoleOrElevator && grounded;
            if (console_gate_now && !prev_console_gate)
                || (prev_pressure_plate && !is_pressure_plate_now)
            {
                pipeline.clear_door_hazards();
            }
            prev_console_gate = console_gate_now;
            prev_pressure_plate = is_pressure_plate_now;

            let since_impulse_ms = last_impulse_at.elapsed().as_millis().min(u32::MAX as u128) as u32;

            // Track EMA velocity of the live CaptureTarget for projectile lead.
            if eval_atom == wf_proto::TaskAtomKind::ChaseKill && !eval_flags.objective_exterminate {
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

            // Evaluate `TasCombat` BEFORE `NavV2Pipeline::tick` so live `combat_target` and
            // `combat_owns_camera` drive `PrecisionArrival`'s smooth `5..=8 m` Capture standoff.
            let in_wukong_cloud = live_profile == MovementProfile::WukongCloud
                && tracked_mode == MoveMode::Flight3D
                && buff_remaining_s > 0.0;
            let weapon_state = map_weapon_state(*LIVE_WEAPON.read().unwrap());
            let mut combat_dir = if cfg.auto_aim || cfg.autofire {
                let eye = [player[0], player[1] + EYE_HEIGHT_M, player[2]];
                let cam_origin = wf_mem::LIVE_CAMERA_POS.read().unwrap().unwrap_or(eye);
                let cam_basis = camera_basis_from_matrix(&matrix);
                let max_half_fov_rad = (cfg.aim_fov_deg.clamp(0.0, 360.0) * 0.5).to_radians();
                let full_360 = cfg.aim_fov_deg >= 359.5;
                let dead_addr = dead_tracked_addr(Some(snap.updated));
                let candidates: Vec<CombatCandidate> = collect_combat_candidates(
                    &snap.objects,
                    cap_vel_ema,
                    eval_atom,
                    &eval_flags,
                    effective_interact_gate,
                )
                .into_iter()
                .filter(|c| Some(c.id) != dead_addr)
                .filter(|c| {
                    let is_priority = matches!(
                        c.kind,
                        TargetKind::CaptureTarget
                            | TargetKind::DestructibleGrate
                            | TargetKind::PriorityEnemy { is_objective: true }
                            | TargetKind::HostileEnemy { is_objective: true }
                    );
                    let aim = c
                        .weakpoints
                        .iter()
                        .flatten()
                        .next()
                        .map(|w| w.pos)
                        .or(c.head)
                        .unwrap_or([c.pos[0], c.pos[1] + 1.55, c.pos[2]]);
                    if is_priority && d3(eye, aim) <= 12.0 {
                        return true;
                    }
                    if full_360 {
                        return true;
                    }
                    if max_half_fov_rad <= 1e-4 {
                        return false;
                    }
                    let Some(b) = cam_basis else {
                        return true;
                    };
                    let to = [
                        aim[0] - cam_origin[0],
                        aim[1] - cam_origin[1],
                        aim[2] - cam_origin[2],
                    ];
                    let (ey, ep) = angular_error_to_dir(&b, to);
                    ey.hypot(ep) <= max_half_fov_rad
                })
                .collect();
                let combat_eval = TasCombat::new(cfg.loadout);
                let mut evaluated = combat_eval.evaluate(&CombatEvalInput {
                    player_pos: player,
                    player_vel: vel,
                    move_dir: prev_move_dir_3d,
                    mode: current_mode,
                    in_wukong_cloud,
                    sight_geom: if cfg.visible_only { sight.as_deref() } else { None },
                    coll_geom: if cfg.visible_only { coll.as_deref() } else { None },
                    weapon: weapon_state,
                    candidates: &candidates,
                    allow_idle_reload: !prev_action_needs_impulse,
                    weakpoint_only: cfg.weakpoint_only,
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
                    combat_dir.need_warframe_weapons = false;
                }
            }
            // Only engage PrecisionArrival's 5..=8 m combat standoff for actual objective combat
            // targets when `auto_aim` owns the camera — never brake/strafe for grates, autofire-only,
            // or random side mobs while parkouring to Capture/Extraction.
            let combat_target = match combat_dir.action {
                CombatAction::Shoot {
                    kind:
                        TargetKind::CaptureTarget
                        | TargetKind::PriorityEnemy { is_objective: true }
                        | TargetKind::HostileEnemy { is_objective: true },
                    aim_point,
                    ..
                }
                | CombatAction::Melee {
                    kind:
                        TargetKind::CaptureTarget
                        | TargetKind::PriorityEnemy { is_objective: true }
                        | TargetKind::HostileEnemy { is_objective: true },
                    aim_point,
                    ..
                } => Some(aim_point),
                _ => None,
            };
            let combat_owns_camera = cfg.auto_aim && combat_target.is_some();

            // Map MissionDirector objective into NavV2 `stop_goal` + `ArrivalTargetKind`.
            let is_extraction_phase = eval_atom == wf_proto::TaskAtomKind::Extract;
            let stop_goal = if is_extraction_phase {
                Some(goal_pos)
            } else {
                dir_interact_stop.or_else(|| interact_requested.then_some(goal_pos))
            };
            let arrival_target_kind = if is_extraction_phase {
                ArrivalTargetKind::ExtractionPad
            } else if is_pressure_plate_now {
                ArrivalTargetKind::PressurePlate
            } else if eval_atom == wf_proto::TaskAtomKind::EmergencyUnblock
                || effective_interact_gate == InteractGate::ConsoleOrElevator
            {
                ArrivalTargetKind::Console
            } else {
                ArrivalTargetKind::InteractX
            };
            // Tight physical settle radii for `PrecisionArrival` so we step directly onto Void
            // `PressurePlate` pads (<= 0.45 m) and well inside Warframe's ~1.5 m `[X]` prompt
            // radius for downed Capture targets & consoles, instead of halting 2.1 m short.
            let cap_step_closer = effective_interact_gate == InteractGate::CaptureTarget
                && cap_interact_s > 0.65
                && (cap_interact_s % 1.00) > 0.65;
            let arrival_interact_radius_m = match arrival_target_kind {
                ArrivalTargetKind::PressurePlate => 0.45,
                ArrivalTargetKind::InteractX => {
                    if cap_step_closer {
                        0.65
                    } else {
                        interact_radius_m.min(1.20)
                    }
                }
                ArrivalTargetKind::Console => interact_radius_m.min(1.25),
                // Walk right into the center of the glowing Void Extraction pad (<= 0.60 m)
                // instead of halting 2.1 m outside the trigger zone!
                ArrivalTargetKind::ExtractionPad => 0.60,
            };

            // Raw phase-matched HUD Waypoint branch tie-breaker (NO `PortalPassthrough`!).
            let hud_waypoint = wf_mem::latest_hud_waypoint()
                .filter(|w| {
                    if is_extraction_phase {
                        w.kind == wf_proto::HudWaypointKind::Extraction
                    } else {
                        w.kind != wf_proto::HudWaypointKind::Extraction
                    }
                })
                .map(|w| w.pos);

            // Defer AirRoll for ~210 ms after BulletJump takeoff so Warframe clears the initial
            // steep upward launch before rolling horizontally down the corridor.
            let mut plan_agent = persisted_agent;
            let defer_post_bj_roll = !grounded
                && airborne_since_s < 0.21
                && last_bj_plan_at.is_some_and(|t| t.elapsed() < Duration::from_millis(500));
            if defer_post_bj_roll {
                plan_agent.air_roll_ok = false;
            }

            let navmesh_snap = navmesh_worker.snapshot();
            let pit_boxes: Vec<([f32; 3], [f32; 3])> = director
                .barriers()
                .session_pits()
                .iter()
                .map(|p| (p.lo, p.hi))
                .collect();
            let is_downed = vit.dead == Some(true) || vit.hp.is_some_and(|h| h <= 0);
            let scripted_cam_now = is_downed
                || effective_interact_gate != InteractGate::None
                || persisted_agent.transference_cd_s > 0.18;
            if scripted_cam_now {
                let grace_ms = if is_downed { 650 } else { 300 };
                cam_suppress_until = Some(now + Duration::from_millis(grace_ms));
            }
            let suppress_cam_kin =
                scripted_cam_now || cam_suppress_until.is_some_and(|until| now < until);
            let waiting_for_opening_door = grounded
                && cur_speed < 1.2
                && dynamics.iter().any(|d| {
                    d.kind == wf_spatial::physx::DynamicObstacleKind::DoorLeaf
                        && d.has_valid_bounds()
                        && d.hi[1] >= player[1] - 0.25
                        && d.lo[1] <= player[1] + 2.0
                        && d3(
                            player,
                            [
                                0.5 * (d.lo[0] + d.hi[0]),
                                0.5 * (d.lo[1] + d.hi[1]),
                                0.5 * (d.lo[2] + d.hi[2]),
                            ],
                        ) <= 2.6
                });
            let nav_inp = NavV2TickInput {
                state: &plan_agent,
                mission_goal: goal_pos,
                mission_goal_vel: cap_vel_ema,
                hud_waypoint,
                stop_goal,
                arrival_target_kind,
                interact_radius_m: arrival_interact_radius_m,
                combat_target: combat_target.or(eval.combat_stop),
                combat_owns_camera,
                camera_matrix: matrix,
                now_s: planner_t0.elapsed().as_secs_f32(),
                dt_s: dt,
                geom: coll.as_deref(),
                navmesh: navmesh_snap.as_deref(),
                dynamics: &dynamics,
                pits: &pit_boxes,
                policy: &cfg.locomotion,
                capabilities: &cap_snap,
                profile: live_profile,
                ability_params: cfg.abilities,
                speed_scale: calibrator.speed_scale,
                interact_active: effective_interact_gate != InteractGate::None,
                waiting_for_opening_door,
                suppress_teleport: avatar_swapped,
                suppress_cam_kinematics: suppress_cam_kin,
                gauss_rush_active,
                in_operator: snap.in_operator && cfg.locomotion.allow_operator,
                in_archwing: cap_snap.vehicle == wf_proto::VehicleKind::Archwing,
                in_kdrive: cap_snap.vehicle == wf_proto::VehicleKind::KDrive,
            };
            let nav_out = pipeline.tick(&nav_inp);
            let live_topology = nav_out.topology;
            if matches!(current_mode, MoveMode::ParkourGround | MoveMode::SpeedSprint | MoveMode::Flight3D) {
                let expected_speed = match current_mode {
                    MoveMode::ParkourGround => physics_model.sprint_speed,
                    MoveMode::SpeedSprint => {
                        physics_model.sprint_speed * cfg.abilities.speed_multiplier.clamp(1.0, 2.5)
                    }
                    _ => live_profile.air_speed_m_s(),
                };
                let live_clr = nav_out.live_clearance_m;
                calibrator.update(cur_speed, expected_speed, live_clr, since_impulse_ms, live_clr < 0.55);
            }

            // Gate `InteractGate::CaptureTarget` behind `PrecisionArrival`'s `ready_to_interact`
            // (or slow grounded proximity) so the Warframe stops cleanly before pressing `[X]`,
            // while keeping the 0.65 s step-closer fallback if railings block kneeling.
            if effective_interact_gate == InteractGate::CaptureTarget {
                let settled_for_x = nav_out.ready_to_interact
                    || (grounded && cur_speed <= 2.5 && d3(player, goal_pos) <= 1.35);
                if !settled_for_x {
                    effective_interact_gate = InteractGate::None;
                    cap_interact_s = 0.0;
                } else {
                    cap_interact_s += dt;
                    if cap_interact_s > 0.65
                        && d3(player, goal_pos) > 0.85
                        && (cap_interact_s % 1.00) > 0.65
                    {
                        effective_interact_gate = InteractGate::None;
                    }
                }
            } else {
                cap_interact_s = 0.0;
            }

            // Update `prev_move_dir_3d` for next tick's `TasCombat` trajectory grate filter.
            prev_move_dir_3d = [
                nav_out.directive.move_dir_xz[0],
                nav_out.directive.look_dir[1],
                nav_out.directive.move_dir_xz[1],
            ];

            // Translate `NavV2TickOutput::ability_trigger` into non-blocking taps, hold scans, and
            // local mode/buff timers (blocking casts already live inside `nav_out.directive.action`).
            let mut raw_one_shot_scan: Option<u16> = None;
            let mut raw_hold_scan: Option<u16> = None;
            let mut speed_buff_fired = false;
            if let Some(trig) = nav_out.ability_trigger {
                let is_archwing_launch = trig.scan_code == Some(SCAN_ARCHWING_LAUNCHER);
                let is_kdrive_launch = trig.scan_code == Some(SCAN_KDRIVE_LAUNCHER);
                let is_vehicle_launcher = is_archwing_launch || is_kdrive_launch;
                if trig.hold {
                    raw_hold_scan = trig
                        .scan_code
                        .map(|sc| remap_ability_scan(sc, &ability_scans));
                    gauss_rush_active = raw_hold_scan.is_some();
                } else {
                    if trig.reason == "gauss_mach_rush_cancel" {
                        gauss_rush_active = false;
                    } else if trig.reason == "gauss_mach_rush_start" {
                        gauss_rush_active = true;
                        tracked_mode = MoveMode::SpeedSprint;
                    }
                    if trig.non_blocking || is_vehicle_launcher {
                        let mapped_scan = if is_archwing_launch {
                            Some(archwing_scan)
                        } else if is_kdrive_launch {
                            Some(kdrive_scan)
                        } else {
                            trig.scan_code
                                .map(|sc| remap_ability_scan(sc, &ability_scans))
                        };
                        if let Some(sc) = mapped_scan {
                            if one_shot_cd_s <= 0.0 || last_one_shot_scan != Some(sc) {
                                raw_one_shot_scan = Some(sc);
                                last_one_shot_scan = Some(sc);
                                one_shot_cd_s = 0.85;
                                match trig.reason {
                                    "volt_speed_refresh" => {
                                        buff_remaining_s = cfg.abilities.speed_duration_s;
                                        tracked_mode = MoveMode::SpeedSprint;
                                        speed_buff_fired = true;
                                    }
                                    "saryn_molt_refresh" => {
                                        buff_remaining_s = 5.2;
                                        speed_buff_fired = true;
                                    }
                                    _ => {}
                                }
                            }
                        }
                    } else {
                        match trig.reason {
                            "titania_razorwing_enter" => {
                                tracked_mode = MoveMode::Flight3D;
                            }
                            "titania_razorwing_exit" => {
                                tracked_mode = MoveMode::ParkourAir;
                            }
                            "wukong_cloud_walker" => {
                                tracked_mode = MoveMode::Flight3D;
                                buff_remaining_s = cfg.abilities.cloud_duration_s;
                                speed_buff_fired = true;
                            }
                            _ => {}
                        }
                    }
                }
            } else {
                gauss_rush_active = false;
            }
            if nav_out.should_dismount_vehicle && raw_one_shot_scan.is_none() && one_shot_cd_s <= 0.0 {
                raw_one_shot_scan = Some(SCAN_E);
                last_one_shot_scan = Some(SCAN_E);
                one_shot_cd_s = 0.85;
            }

            // Evaluate session-level `GuardOrchestrator` (Focus Guard, downed revive, nullifier, desync).
            let window_focused = !snap.hidden && aim::game_focused(snap.pid);
            let guard_ctx = GuardContext {
                window_focused,
                process_attached: true,
                is_downed,
                in_cinematic: ee_state.pending_skip_key.is_some(),
                in_nullifier_bubble: cap_snap.nullified,
                mode_desynced: desync != DesyncCorrection::None,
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
                        if cfg.locomotion.allow_operator && snap.in_operator {
                            raw_one_shot_scan = Some(SCAN_5);
                        } else if !snap.in_operator && tracked_mode == MoveMode::Flight3D {
                            effective_interact_gate = InteractGate::ExitFlightForInteract;
                        }
                    }
                    GuardOverrideAction::SkipCinematic | GuardOverrideAction::TriggerEscape => {}
                },
            }

            // Apply Guard & LocomotionPolicy sanitization unconditionally.
            let mut final_directive = nav_out.directive;
            if guard_sprint_only
                && matches!(
                    final_directive.action,
                    TasAction::BulletJump { .. }
                        | TasAction::VoidSling { .. }
                        | TasAction::WormholeCast { .. }
                        | TasAction::AbilityCast(_)
                )
            {
                final_directive.action = TasAction::Sprint {
                    dir: final_directive.move_dir_xz,
                };
            }
            if PolicyAdapter::sanitize_action(final_directive.action, &cfg.locomotion).is_none() {
                final_directive.action = TasAction::Sprint {
                    dir: final_directive.move_dir_xz,
                };
            }
            let published_directive = (!guard_release_all).then_some(final_directive);

            // Update persistent charges/cooldowns from committed action.
            if let Some(d) = published_directive {
                prev_action_needs_impulse = d.action.needs_camera_impulse();
                if prev_action_needs_impulse {
                    last_impulse_at = Instant::now();
                }
                match d.action {
                    TasAction::BulletJump { .. } => {
                        last_bj_plan_at = Some(Instant::now());
                        persisted_agent.transference_cd_s = persisted_agent.transference_cd_s.max(0.14);
                    }
                    TasAction::DoubleJump { .. } | TasAction::BrakeDoubleJump => {
                        persisted_agent.air_jumps = persisted_agent.air_jumps.saturating_sub(1);
                    }
                    TasAction::AirRoll { .. } | TasAction::GlideRoll { .. } => {
                        persisted_agent.air_roll_ok = false;
                        last_air_roll_cmd_at = Some(Instant::now());
                        persisted_agent.transference_cd_s = persisted_agent.transference_cd_s.max(0.88);
                    }
                    TasAction::GroundRoll { .. } => {
                        if prev_directive_kind != Some(d.action.kind_id()) {
                            persisted_agent.action_lock_s = persisted_agent.action_lock_s.max(0.24);
                        }
                        persisted_agent.transference_cd_s = persisted_agent.transference_cd_s.max(0.88);
                    }
                    TasAction::WallHop { .. } => {
                        persisted_agent.air_jumps = 1;
                        persisted_agent.air_roll_ok = true;
                        persisted_agent.wall_hop_cd_s = 0.25;
                    }
                    TasAction::TransferenceToggle => {
                        persisted_agent.transference_cd_s = if snap.in_operator { 0.85 } else { 0.90 };
                        persisted_agent.action_lock_s = 0.20;
                    }
                    _ => {}
                }
                prev_directive_kind = Some(d.action.kind_id());
            } else {
                prev_action_needs_impulse = false;
                prev_directive_kind = None;
            }

            let one_shot_scan = (!guard_release_all && !guard_suppress_abilities)
                .then_some(raw_one_shot_scan)
                .flatten()
                .and_then(|sc| PolicyAdapter::sanitize_scan_code(sc, &cfg.locomotion));
            let hold_ability_scan = (!guard_release_all && !guard_suppress_abilities && !guard_clear_hold)
                .then_some(raw_hold_scan)
                .flatten()
                .and_then(|sc| PolicyAdapter::sanitize_scan_code(sc, &cfg.locomotion));
            let tap_id = if one_shot_scan.is_some() {
                let id = next_tap_id;
                next_tap_id = next_tap_id.wrapping_add(1);
                id
            } else {
                0
            };

            let (combat_target_addr, combat_aim_offset) =
                sync_live_target_metadata(combat_dir.action, &snap.objects);
            let allow_auto_incarnon = cfg.auto_incarnon
                && !guard_release_all
                && !snap.in_operator
                && !snap.hidden
                && aim::game_focused(snap.pid);
            let inc_busy = allow_auto_incarnon
                && (incarnon_memory_needs_pause(*wf_mem::LIVE_INCARNON.read().unwrap())
                    || INCARNON_PAUSING.load(Ordering::Acquire));
            if inc_busy {
                combat_dir.request_reload = false;
            }
            let lease_owner_now = global_input_lease()
                .lock()
                .map(|mut l| l.current_owner())
                .unwrap_or(InputLeaseOwner::None);
            let modal_active = ee_state.endless_prompt_open
                || dir_cursor_mode != wf_proto::CursorMode::Relative3DCamera;
            let (guard_allow_abilities, guard_reason) = derive_ability_guard_gate(
                &guard_verdict,
                modal_active,
                effective_interact_gate,
                lease_owner_now,
                inc_busy,
                cap_snap.vehicle,
            );
            let policy_claimed = wf_autopilot::ability_controller::policy_claimed_slots(
                &cfg.locomotion,
                effective_frame,
                cfg.on,
            );
            let ability_dispatch = step_ability_system(
                &mut ability_ctrl,
                &mut next_ability_cast_id,
                AbilityStepParams {
                    abilities_cfg: &abilities_cfg,
                    form: ability_snap.form,
                    suit_class: ability_snap.suit_class.as_deref(),
                    in_combat_zone: ability_snap.in_combat_zone,
                    slots: ability_snap.slots,
                    delegated_energy: ability_snap.energy,
                    vit_energy: vit.energy,
                    ability_scans: &ability_scans,
                    now_ms: ability_now_ms,
                    guard_allow_abilities: guard_allow_abilities
                        && !guard_release_all
                        && !guard_suppress_abilities,
                    guard_reason: guard_reason.as_deref(),
                    nullified: cap_snap.nullified,
                    respawn_pit_drop,
                    policy_claimed_slots: policy_claimed,
                },
            );
            let mut next_dir = PlannerDirective {
                active: !guard_release_all,
                directive: published_directive,
                combat: combat_dir,
                allow_combat_aim: cfg.auto_aim,
                allow_combat_fire: cfg.autofire,
                auto_ads: cfg.auto_ads,
                weakpoint_only: cfg.weakpoint_only,
                aim_smoothness: cfg.aim_smoothness,
                abcurves: cfg.abcurves,
                aim_fov_deg: cfg.aim_fov_deg,
                combat_target_addr,
                combat_aim_offset,
                allow_operator: cfg.locomotion.allow_operator,
                interact_gate: effective_interact_gate,
                interact_scan,
                cursor_mode: wf_proto::CursorMode::Relative3DCamera,
                one_shot_scan: if inc_busy { None } else { one_shot_scan },
                hold_ability_scan: if inc_busy { None } else { hold_ability_scan },
                tap_id: if inc_busy { 0 } else { tap_id },
                allow_auto_incarnon,
                allow_abilities: false,
                ability_cast_id: 0,
                ability_cast_scan: None,
                ability_cast_hold_ms: 0,
            };
            ability_dispatch.apply_to(&mut next_dir);
            directive_slot().store(next_dir);

            // Sample ~20 Hz (`>= 45 ms`) `TelemetrySanitizer` camera kinematics to avoid 60 Hz phase-beat jitter.
            if suppress_cam_kin {
                trace_cam_sanitizer.reset();
                last_trace_cam_at = None;
                last_trace_cam_yp = None;
                trace_cam_kin = (0.0, 0.0, 0.0, 0.0);
            } else if last_trace_cam_at.is_none_or(|t| now.duration_since(t) >= Duration::from_millis(45)) {
                let cam_dt = last_trace_cam_at
                    .map_or(0.05, |t| now.duration_since(t).as_secs_f32().clamp(0.045, 0.25));
                last_trace_cam_at = Some(now);
                if let Some(b) = camera_basis_from_matrix(&matrix) {
                    let yaw = b.fwd_xz[0].atan2(b.fwd_xz[1]);
                    let pitch = b.pitch_rad;
                    let (cv, ca) = trace_cam_sanitizer.sample_cam_accel(yaw, pitch, cam_dt, false);
                    let (vyaw, vpitch) = if let Some((py, pp)) = last_trace_cam_yp {
                        let mut dyaw = yaw - py;
                        if dyaw > std::f32::consts::PI {
                            dyaw -= std::f32::consts::TAU;
                        } else if dyaw < -std::f32::consts::PI {
                            dyaw += std::f32::consts::TAU;
                        }
                        (dyaw / cam_dt, (pitch - pp) / cam_dt)
                    } else {
                        (0.0, 0.0)
                    };
                    last_trace_cam_yp = Some((yaw, pitch));
                    trace_cam_kin = (cv, ca, vyaw, vpitch);
                } else {
                    trace_cam_sanitizer.reset();
                    last_trace_cam_yp = None;
                    trace_cam_kin = (0.0, 0.0, 0.0, 0.0);
                }
            }
            let (cam_vel_now, cam_accel_now, cam_vel_yaw_now, cam_vel_pitch_now) = trace_cam_kin;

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

            // Route snapshot & rebuild tracking from NavV2Pipeline's exact clearance-biased `active_path`.
            let corridor_gen = nav_out.route_generation;
            let nav_reason = nav_out
                .route_rebuilt
                .map(CorridorRebuildEvent::as_str)
                .unwrap_or("replan");
            let route_rebuild_reason = resolve_route_rebuild_reason(
                last_route_gen,
                corridor_gen,
                &last_route_phase,
                phase,
                nav_reason,
            );
            if let Some(reason) = route_rebuild_reason {
                if nav_out.active_path.pts.len() >= 2 {
                    cached_macro_route = nav_out.active_path.pts.clone();
                    cached_macro_jumps = nav_out.active_path.jumps.clone();
                    cached_macro_jumps.resize(cached_macro_route.len().saturating_sub(1), false);
                } else {
                    cached_macro_route = vec![player, goal_pos];
                    cached_macro_jumps = vec![false];
                }
                last_route_gen = corridor_gen;
                last_route_phase = phase.to_owned();
                if let Ok(mut t) = TELEMETRY.write() {
                    t.macro_route = cached_macro_route.clone();
                    t.macro_jumps = cached_macro_jumps.clone();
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

            let (active_worker_id, active_family_name) = resolve_nav_v2_worker_and_family(
                active_barrier,
                effective_interact_gate,
                effective_frame,
                cap_snap.vehicle,
                final_directive.state,
                snap.in_operator,
                gauss_rush_active,
                buff_remaining_s,
            );

            let bj_reject_now = nav_v2_bj_reject(&nav_out, grounded);
            let ceil_ok_now = nav_out.ahead.min_ceil_h >= 2.3;
            let skill_state_label = format!("{:?}", final_directive.state);
            let hazard_pit_count = nav_out
                .active_hazards
                .iter()
                .filter(|h| matches!(h.kind, SessionHazardKind::RespawnPit { .. }))
                .count();
            let respawn_pits_count = director.barriers().session_pits().len().max(hazard_pit_count);
            let traj_preview = if nav_out.active_path.pts.len() >= 2 {
                let start = nav_out
                    .ahead
                    .active_seg_idx
                    .min(nav_out.active_path.pts.len().saturating_sub(2));
                let end = (start + 10).min(nav_out.active_path.pts.len());
                nav_out.active_path.pts[start..end].to_vec()
            } else {
                Vec::new()
            };

            let keys_wasd = {
                let mut t = TELEMETRY.write().unwrap();
                update_action_counters(&mut t.counters, prev_action_kind, final_directive.action);
                if speed_buff_fired {
                    t.counters.speed_buffs = t.counters.speed_buffs.saturating_add(1);
                }
                if nav_out.recovery_active && !prev_recovery_active {
                    t.counters.backtracks = t.counters.backtracks.saturating_add(1);
                }
                prev_recovery_active = nav_out.recovery_active;
                prev_action_kind = Some(final_directive.action.kind_id());
                t.mode = current_mode;
                t.action_name = final_directive.action.short_name().to_owned();
                t.mpc_ms = nav_out.compute_us as f32 / 1000.0;
                t.eval_branches = 1;
                t.min_clearance = nav_out.live_clearance_m;
                t.speed_scale = calibrator.speed_scale;
                t.cur_speed = cur_speed;
                t.avg_speed = avg_speed;
                t.max_speed = max_speed;
                t.vy = vel[1];
                t.grounded = grounded;
                t.trajectory = traj_preview;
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
                t.goal_angle_deg = nav_out.goal_angle_deg;
                t.leg_idx = nav_out.ahead.active_seg_idx;
                t.ceil_ok = ceil_ok_now;
                t.backtracking = nav_out.recovery_active;
                t.skill_state = skill_state_label.clone();
                t.active_hazards = nav_out.active_hazards.clone();
                t.completed_rotations = ee_state.completed_rotations;
                t.topology = live_topology;
                t.active_frame = effective_frame;
                t.detected_frame = cap_snap.frame;
                t.effective_frame = effective_frame;
                t.active_vehicle = cap_snap.vehicle;
                t.active_family = active_family_name.to_owned();
                t.respawn_pits = respawn_pits_count;
                t.active_worker = Some(active_worker_id);
                t.input_lease = lease_owner_now;
                t.guard_verdict = guard_verdict_str.clone();
                t.transition_state = TransitionPhase::Idle;
                t.hold_zone_exempt_stuck = eval_flags.hold_zone_exempt_stuck;
                t.status = format!(
                    "{} · {} · {:.1} м/с",
                    skill_state_label,
                    final_directive.action.short_name(),
                    cur_speed
                );
                t.keys_wasd_shift
            };

            // Throttle `AsyncReplayWriter` (`DecisionFrame`) & `TRACE_SAMPLES` pushes to ~20 Hz
            // (every >= 50 ms, or immediately on route rebuild / action transition).
            let action_changed = last_trace_action_kind != Some(final_directive.action.kind_id());
            let emit_replay_and_trace = route_rebuild_reason.is_some()
                || action_changed
                || last_trace_emit_at
                    .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(50));

            if emit_replay_and_trace {
                last_trace_emit_at = Some(now);
                last_trace_action_kind = Some(final_directive.action.kind_id());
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

                // Stream into WFS3 Run Replay via non-blocking `AsyncReplayWriter` (0 FS I/O in loop).
                if active_run_id.is_some() {
                    let world_ver = replay_tx.current_world_version();
                    let route_ver = replay_tx.current_route_version();
                    let (route_snap, mut dec_frame) = build_nav_v2_replay_records(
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
                        &nav_out,
                        &arb,
                        combat_target,
                        dynamics,
                        cam_vel_now,
                        cam_accel_now,
                        &cached_macro_route,
                        &cached_macro_jumps,
                        route_rebuild_reason.unwrap_or(""),
                        active_barrier,
                        effective_interact_gate,
                        eval_flags.hold_zone_exempt_stuck,
                    );
                    dec_frame.dynamic_targets = collect_dynamic_targets(&snap.objects, player);
                    dec_frame.active_worker = Some(active_worker_id);
                    dec_frame.input_lease = lease_owner_now;
                    dec_frame.guard_verdict = guard_verdict_str;
                    dec_frame.transition_state = TransitionPhase::Idle;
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
                        has_route: !nav_out.active_path.pts.is_empty(),
                        stuck: cur_speed < 0.5
                            && effective_interact_gate == InteractGate::None
                            && !eval_flags.hold_zone_exempt_stuck,
                        backtracking: nav_out.recovery_active,
                        close_block: nav_out.live_clearance_m < CLOSE_BLOCK_CLEARANCE_M,
                        aiming: arb.camera_owner == CameraOwner::CombatFreeFrame,
                        bj_clear: nav_out.live_clearance_m,
                        roll_clear: nav_out.ahead.straight_clear_m,
                        stop_dist: d3(player, goal_pos),
                        keys: keys_wasd,
                        action: final_directive.action.short_name().to_owned(),
                        phase: phase.to_owned(),
                        bj_reject: bj_reject_now,
                        aim_reject: String::new(),
                        sector_id: tile_id,
                        goal_angle_deg: nav_out.goal_angle_deg,
                        leg_idx: nav_out.ahead.active_seg_idx,
                        ceil_ok: ceil_ok_now,
                        arc_ok: nav_out.live_clearance_m > 0.05,
                        route_mode: skill_state_label,
                        route_gen: corridor_gen,
                        cam_vel: cam_vel_now,
                        cam_accel: cam_accel_now,
                        dyn_obs_near,
                    });
                }
            }
        }
    })
    .expect("spawn tas-planner")
}

/// Finite-difference camera angular kinematics `(vel, accel, vel_yaw, vel_pitch)` with clean
/// two-sample warmup after `suppress` resets (`InteractGate` / `Transference`) so the first
/// resumed velocity sample never produces a synthetic `v / dt` acceleration spike.
#[cfg(test)]
fn sample_camera_kinematics(
    prev_fwd: &mut Option<[f32; 3]>,
    prev_vel: &mut Option<f32>,
    basis: Option<wf_autopilot::tas_arbiter::CameraBasis>,
    dt: f32,
    suppress: bool,
) -> (f32, f32, f32, f32) {
    if suppress {
        *prev_fwd = None;
        *prev_vel = None;
        return (0.0, 0.0, 0.0, 0.0);
    }
    let Some(basis) = basis else {
        return (0.0, 0.0, 0.0, 0.0);
    };
    let Some(pf) = *prev_fwd else {
        *prev_fwd = Some(basis.fwd3);
        *prev_vel = None;
        return (0.0, 0.0, 0.0, 0.0);
    };
    let dot = (pf[0] * basis.fwd3[0] + pf[1] * basis.fwd3[1] + pf[2] * basis.fwd3[2]).clamp(-1.0, 1.0);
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
    let v = dot.acos() / dt;
    let a = prev_vel.map_or(0.0, |pv| ((v - pv) / dt).abs());
    *prev_fwd = Some(basis.fwd3);
    *prev_vel = Some(v);
    (v, a, dyaw / dt, (cur_pitch - prev_pitch) / dt)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay::{ReplayStore, ReplayWriter};

    #[test]
    fn planner_panic_guard_finalizes_replay_and_flags_panic() {
        // Shares `TELEMETRY` with the `dev_api` tests: serialize on their lock.
        let _guard = crate::tas::dev_api::tests::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        struct RestoreGlobals {
            prev_active: Option<String>,
            prev_last: Option<String>,
            prev_status: String,
        }
        impl Drop for RestoreGlobals {
            fn drop(&mut self) {
                PLANNER_PANICKED.store(false, Ordering::Release);
                if let Ok(mut t) = TELEMETRY.write() {
                    t.active_replay_id = self.prev_active.clone();
                    t.last_replay_id = self.prev_last.clone();
                    t.status = self.prev_status.clone();
                }
            }
        }
        let _restore = {
            let t = TELEMETRY.read().unwrap();
            RestoreGlobals {
                prev_active: t.active_replay_id.clone(),
                prev_last: t.last_replay_id.clone(),
                prev_status: t.status.clone(),
            }
        };

        let tmp = std::env::temp_dir().join(format!(
            "wf_tas_panic_guard_{}_{}",
            std::process::id(),
            replay::now_unix_ms()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        PLANNER_PANICKED.store(false, Ordering::Release);
        let rid = "tas_panic_guard_01".to_owned();
        let writer = AsyncReplayWriter::new(tmp.clone());
        let tx = writer.sender();
        assert!(tx.start_run(&rid, "TAS PanicTest", "tas"));
        TELEMETRY.write().unwrap().active_replay_id = Some(rid.clone());

        let handle = std::thread::spawn(move || {
            let _guard = PlannerPanicGuard { replay_tx: tx };
            panic!("synthetic planner panic");
        });
        assert!(handle.join().is_err());
        let _ = writer.shutdown();

        assert!(planner_panicked());
        assert_eq!(TELEMETRY.read().unwrap().active_replay_id, None);
        let loaded = ReplayStore::load(&tmp.join(&rid)).expect("finalized panic replay");
        assert!(loaded.meta.finalized);
        assert_eq!(loaded.meta.stop_reason, "planner_panic");
        assert!(loaded.meta.anomaly);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn sample_camera_kinematics_has_zero_spike_after_reset() {
        use wf_autopilot::tas_arbiter::{camera_basis_from_matrix, matrix_from_yaw_pitch};
        let mut prev_fwd = None;
        let mut prev_vel = None;
        let dt = 0.05;

        // Suppressed during InteractGate / Transference.
        let b0 = camera_basis_from_matrix(&matrix_from_yaw_pitch(0.0, 0.0));
        assert_eq!(sample_camera_kinematics(&mut prev_fwd, &mut prev_vel, b0, dt, true), (0.0, 0.0, 0.0, 0.0));

        // First resumed tick captures baseline forward; second computes constant-speed 9.0 rad/s
        // with zero synthetic acceleration spike; third confirms steady 0.0 rad/s².
        let b1 = camera_basis_from_matrix(&matrix_from_yaw_pitch(0.45, 0.0));
        let (v1, a1, _, _) = sample_camera_kinematics(&mut prev_fwd, &mut prev_vel, b1, dt, false);
        assert_eq!((v1, a1), (0.0, 0.0));

        let b2 = camera_basis_from_matrix(&matrix_from_yaw_pitch(0.90, 0.0));
        let (v2, a2, _, _) = sample_camera_kinematics(&mut prev_fwd, &mut prev_vel, b2, dt, false);
        assert!((v2 - 9.0).abs() < 0.05, "expected ~9 rad/s, got {v2}");
        assert_eq!(a2, 0.0, "first velocity sample after reset must not emit synthetic v/dt spike");

        let b3 = camera_basis_from_matrix(&matrix_from_yaw_pitch(1.35, 0.0));
        let (v3, a3, _, _) = sample_camera_kinematics(&mut prev_fwd, &mut prev_vel, b3, dt, false);
        assert!((v3 - 9.0).abs() < 0.05);
        assert!(a3 < 1e-2, "constant speed must report ~0 accel, got {a3}");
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
    fn capture_chase_with_suppress_side_combat_still_targets_capture_npc() {
        let mk = |kind: &str, pos: [f32; 3], cats: &[&str]| Object {
            address: 0,
            handle: 0,
            pos,
            bounds: None,
            head: Some([pos[0], pos[1] + 1.5, pos[2]]),
            torso: None,
            bones: wf_mem::SkeletonBoneIndices::default(),
            weakpoints: Vec::new(),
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
    fn standalone_combat_targets_enemy_without_locomotion_and_skips_grates() {
        let mk = |kind: &str, pos: [f32; 3], cats: &[&str]| Object {
            address: 0,
            handle: 0,
            pos,
            bounds: None,
            head: Some([pos[0], pos[1] + 1.6, pos[2]]),
            torso: None,
            bones: wf_mem::SkeletonBoneIndices::default(),
            weakpoints: vec![wf_mem::Weakpoint {
                pos: [pos[0], pos[1] + 1.6, pos[2]],
                multiplier: 3.0,
            }],
            kind: kind.to_owned(),
            hierarchy: vec![kind.to_owned()],
            categories: cats.iter().map(|s| (*s).to_owned()).collect(),
            rarity: wf_mem::Rarity::Common,
            projected: None,
            distance: 10.0,
            service: false,
        };
        let objs = vec![
            mk("OrokinVentGrate", [0.0, 1.5, 6.0], &[]),
            mk("CloserBehindEnemy", [0.0, 0.0, -4.0], &["enemies"]),
            mk("RifleLancerAvatar", [0.0, 0.0, 12.0], &["enemies"]),
        ];
        let mut cfg = TasConfig::default_const();
        cfg.on = false;
        cfg.combat_on = true;
        cfg.auto_aim = true;
        cfg.autofire = false;
        cfg.weakpoint_only = true;
        let weapon = WeaponState {
            active_slot: WeaponSlot::Primary,
            ammo_in_clip: 20,
            clip_size: 30,
            reserve_ammo: 100,
        };
        let cam_matrix = wf_autopilot::tas_arbiter::matrix_from_yaw_pitch(0.0, 0.0);
        let cam_origin = [0.6, 1.75, -2.5];
        let dir = build_standalone_combat_directive(
            &cfg,
            &objs,
            [0.0; 3],
            [0.0; 3],
            cam_origin,
            &cam_matrix,
            None,
            None,
            weapon,
        );
        assert!(dir.active);
        assert!(dir.directive.is_none(), "standalone combat must not emit locomotion directive");
        assert!(dir.allow_combat_aim);
        assert!(!dir.allow_combat_fire);
        assert!(dir.weakpoint_only);
        assert!(matches!(
            dir.combat.action,
            CombatAction::Shoot {
                target_id: 2,
                kind: TargetKind::HostileEnemy { .. },
                ..
            }
        ));

        // Full 360° FOV allows targeting the closer enemy behind the camera.
        cfg.aim_fov_deg = 360.0;
        let dir_360 = build_standalone_combat_directive(
            &cfg, &objs, [0.0; 3], [0.0; 3], cam_origin, &cam_matrix, None, None, weapon,
        );
        assert!(matches!(dir_360.combat.action, CombatAction::Shoot { target_id: 1, .. }));
        cfg.aim_fov_deg = 100.0;

        // Verify `visible_only` toggles LOS occlusion gating, and `aim_smoothness = 0.0` snaps faster than `1.0`.
        let wall = wf_mem::geometry::Geometry::from_tris(vec![
            [[-5.0, -1.0, 5.0], [5.0, -1.0, 5.0], [5.0, 5.0, 5.0]],
            [[-5.0, -1.0, 5.0], [5.0, 5.0, 5.0], [-5.0, 5.0, 5.0]],
        ]);
        cfg.visible_only = true;
        let blocked = build_standalone_combat_directive(
            &cfg, &objs, [0.0; 3], [0.0; 3], cam_origin, &cam_matrix, Some(&wall), None, weapon,
        );
        assert_eq!(blocked.combat.action, CombatAction::None);
        cfg.visible_only = false;
        let through_wall = build_standalone_combat_directive(
            &cfg, &objs, [0.0; 3], [0.0; 3], cam_origin, &cam_matrix, Some(&wall), None, weapon,
        );
        assert!(matches!(through_wall.combat.action, CombatAction::Shoot { target_id: 2, .. }));

        let mut snap_arb = PredictiveInputArbiter::new();
        snap_arb.set_combat_aim_smoothness(0.0);
        let mut smooth_arb = PredictiveInputArbiter::new();
        smooth_arb.set_combat_aim_smoothness(1.0);
        let p_in = PredictiveArbiterInput {
            now_ms: 100,
            matrix_seq: 1,
            camera_matrix: cam_matrix,
            focused: true,
            owner: FlatInputOwner::CombatAim,
            combat_aim_dir: Some([0.3, 0.0, 1.0]),
            ..PredictiveArbiterInput::default()
        };
        let snap_out = snap_arb.step(&p_in);
        let smooth_out = smooth_arb.step(&p_in);
        assert!(
            snap_out.frame.mouse_dx > smooth_out.frame.mouse_dx * 5,
            "instant snap dx={} must far exceed ultra-smooth dx={}",
            snap_out.frame.mouse_dx,
            smooth_out.frame.mouse_dx
        );
    }

    static LIVE_TRACK_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn live_aim_tracks_posture_without_velocity_lead_and_drops_dead() {
        let _guard = LIVE_TRACK_TEST_LOCK.lock().unwrap();
        let t1 = Instant::now();
        let addr = 0x1122_3344_5566u64;
        *wf_mem::LIVE_TARGET_TRACK.write().unwrap() = Some(wf_mem::LiveTargetTrack {
            addr,
            pos: [0.5, 0.2, 15.0],
            aim_pos: [0.5, 1.05, 15.0],
            vel: [0.0; 3],
            alive: true,
            updated: t1,
        });
        let dir = PlannerDirective {
            combat_target_addr: addr,
            combat_aim_offset: [0.0; 3],
            ..PlannerDirective::default()
        };
        let aimed = resolve_live_combat_aim(&dir, [0.5, 1.7, 15.0], [0.0, 1.7, 0.0], t1)
            .expect("alive target must return live 1 kHz posture head");
        assert_eq!(aimed, [0.5, 1.05, 15.0]);

        // Once 1 kHz tracker sees the enemy die, resolve_live_combat_aim stops immediately.
        *wf_mem::LIVE_TARGET_TRACK.write().unwrap() = Some(wf_mem::LiveTargetTrack {
            addr,
            pos: [0.5, 0.2, 15.0],
            aim_pos: [0.5, 1.05, 15.0],
            vel: [0.0; 3],
            alive: false,
            updated: t1,
        });
        assert!(resolve_live_combat_aim(&dir, [0.5, 1.7, 15.0], [0.0, 1.7, 0.0], t1).is_none());
        *wf_mem::LIVE_TARGET_TRACK.write().unwrap() = None;
    }

    #[test]
    fn downed_capture_target_during_interact_objective_suppresses_combat() {
        let mk = |kind: &str, pos: [f32; 3], cats: &[&str]| Object {
            address: 0,
            handle: 0,
            pos,
            bounds: None,
            head: Some([pos[0], pos[1] + 1.5, pos[2]]),
            torso: None,
            bones: wf_mem::SkeletonBoneIndices::default(),
            weakpoints: Vec::new(),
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
    fn standalone_combat_targets_destructible_loot_and_drops_immediately_when_broken() {
        let _guard = LIVE_TRACK_TEST_LOCK.lock().unwrap();
        *wf_mem::LIVE_TARGET_REF.write().unwrap() = None;
        *wf_mem::LIVE_TARGET_TRACK.write().unwrap() = None;
        let objs = vec![Object {
            address: 0xDEAD_BEEF,
            handle: 0xCAFE_BABE,
            pos: [0.0, 0.0, 6.0],
            bounds: Some(([-0.4, 0.0, 5.6], [0.4, 0.6, 6.4])),
            head: Some([0.0, 0.3, 6.0]),
            torso: Some([0.0, 0.3, 6.0]),
            bones: wf_mem::SkeletonBoneIndices::default(),
            weakpoints: Vec::new(),
            kind: "FNXxDrugUrnOpenFullDestructible".to_owned(),
            hierarchy: vec![
                "FNXxDrugUrnOpenFullDestructible".to_owned(),
                "SentientCitySmallDestructibleTemplate".to_owned(),
                "Decoration".to_owned(),
            ],
            categories: vec!["destructibles".to_owned()],
            rarity: wf_mem::Rarity::Common,
            projected: None,
            distance: 6.0,
            service: false,
        }];
        let mut cfg = TasConfig::default_const();
        cfg.on = false;
        cfg.auto_aim = true;
        cfg.autofire = true;
        cfg.weakpoint_only = true;
        cfg.visible_only = false;
        let weapon = WeaponState {
            active_slot: WeaponSlot::Primary,
            ammo_in_clip: 20,
            clip_size: 30,
            reserve_ammo: 100,
        };
        let cam_matrix = wf_autopilot::tas_arbiter::matrix_from_yaw_pitch(0.0, 0.0);
        let snap_t0 = Instant::now();
        let dir = build_standalone_combat_directive_with(
            &cfg,
            &objs,
            Some(snap_t0),
            [0.0; 3],
            [0.0; 3],
            [0.0, 1.5, 0.0],
            &cam_matrix,
            None,
            None,
            weapon,
        );
        assert!(matches!(
            dir.combat.action,
            CombatAction::Shoot {
                target_id: 0xDEAD_BEEF,
                kind: TargetKind::DestructibleLoot,
                aim_point,
                ..
            } if (aim_point[1] - 0.3).abs() < 0.01
        ));
        assert_eq!(dir.combat_target_addr, 0xDEAD_BEEF);
        assert_eq!(
            *wf_mem::LIVE_TARGET_REF.read().unwrap(),
            Some(wf_mem::LiveTargetRef {
                addr: 0xDEAD_BEEF,
                handle: 0xCAFE_BABE,
                kind: wf_mem::LiveTargetKind::Destructible,
                bone_idx: None,
            })
        );

        // Once 1 kHz tracker reports destructible destroyed, both live aim and stale-snapshot re-selection stop immediately.
        let t_broken = snap_t0 + Duration::from_millis(1);
        *wf_mem::LIVE_TARGET_TRACK.write().unwrap() = Some(wf_mem::LiveTargetTrack {
            addr: 0xDEAD_BEEF,
            pos: [0.0; 3],
            aim_pos: [0.0; 3],
            vel: [0.0; 3],
            alive: false,
            updated: t_broken,
        });
        assert!(resolve_live_combat_aim(&dir, [0.0, 0.3, 6.0], [0.0, 1.5, 0.0], t_broken).is_none());
        let dir_after = build_standalone_combat_directive_with(
            &cfg,
            &objs,
            Some(snap_t0),
            [0.0; 3],
            [0.0; 3],
            [0.0, 1.5, 0.0],
            &cam_matrix,
            None,
            None,
            weapon,
        );
        assert!(matches!(dir_after.combat.action, CombatAction::None));
        *wf_mem::LIVE_TARGET_REF.write().unwrap() = None;
        *wf_mem::LIVE_TARGET_TRACK.write().unwrap() = None;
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
        cfg.apply_toml_str(
            r#"
            # headless config
            toggle_autopilot = "F8"
            toggle_combat = "F9"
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
        assert_eq!(cfg.combat_hotkey, 0x78);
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
    fn toggle_combat_disables_both_when_either_on_and_reenables_both() {
        let saved = CONFIG.lock().unwrap().clone();
        {
            let mut g = CONFIG.lock().unwrap();
            g.auto_aim = true;
            g.autofire = false;
        }
        assert!(!toggle_combat(), "must disable both when auto_aim is on");
        {
            let g = CONFIG.lock().unwrap();
            assert!(!g.auto_aim && !g.autofire);
        }
        assert!(toggle_combat(), "must re-enable both when both are off");
        {
            let g = CONFIG.lock().unwrap();
            assert!(g.auto_aim && g.autofire);
        }
        *CONFIG.lock().unwrap() = saved;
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
        reloaded.apply_toml_str(&saved);
        assert_eq!(reloaded.hotkey, 0x77);
        assert_eq!(
            reloaded.director_cfg.hack_mode,
            wf_proto::HackMode::ManualSolverOnly
        );
        assert!(!reloaded.combat_on);
        assert_eq!(reloaded.locomotion, policy);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn route_rebuild_reason_forwards_phase_switch_and_generation_changes() {
        assert_eq!(
            resolve_route_rebuild_reason(u64::MAX, 1, "", "Захват", "initial"),
            Some("initial")
        );
        assert_eq!(
            resolve_route_rebuild_reason(1, 1, "Захват", "Эвакуация", "off_corridor"),
            Some("phase_switch")
        );
        assert_eq!(
            resolve_route_rebuild_reason(1, 2, "Эвакуация", "Эвакуация", "goal_changed"),
            Some("goal_changed")
        );
        assert_eq!(
            resolve_route_rebuild_reason(2, 2, "Эвакуация", "Эвакуация", "goal_changed"),
            None
        );
    }

    #[test]
    fn wfs3_replay_round_trip_from_nav_v2_output() {
        let tmp = std::env::temp_dir().join(format!(
            "wf_tas_nav_v2_wfs3_test_{}_{}",
            std::process::id(),
            replay::now_unix_ms()
        ));
        let _ = std::fs::remove_dir_all(&tmp);

        let mut writer = ReplayWriter::create(&tmp, "tas_nav_v2_01", "TAS NavV2 Test", "tas")
            .expect("create ReplayWriter");

        let path = wf_spatial::local_3d::Local3DPath {
            pts: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [20.0, 2.0, 0.0]],
            jumps: vec![false, true],
            segments: Vec::new(),
            reached_goal: true,
            partial: false,
            expanded_nodes: 4,
            compute_us: 120,
        };
        let mut ahead = wf_autopilot::nav_v2::AheadWindow::compute(
            [10.0, 0.0, 0.0],
            &path,
            Some([20.0, 2.0, 0.0]),
            16.0,
            None,
            &[],
        );
        ahead.active_seg_idx = 1;
        ahead.min_ceil_h = 4.2;
        let nav_out = NavV2TickOutput {
            directive: SkillDirective {
                state: SkillState::ParkourLaunch,
                action: TasAction::BulletJump { yaw: 1.57, pitch: 0.35 },
                move_dir_xz: [1.0, 0.0],
                look_dir: [0.94, 0.34, 0.0],
                pre_turn_camera: false,
                reason: "parkour_launch_clear_straight",
            },
            active_path: path.clone(),
            route_rebuilt: Some(CorridorRebuildEvent::Initial),
            route_generation: 1,
            ahead,
            live_clearance_m: 1.65,
            goal_angle_deg: -14.5,
            cam_vel: 2.1,
            cam_accel: 8.4,
            cam_vel_yaw: 1.9,
            cam_vel_pitch: 0.2,
            hold_keys_released: false,
            ready_to_interact: false,
            ability_trigger: None,
            active_hazards: Vec::new(),
            recovery_active: false,
            needs_door_console_escalation: false,
            locked_door_center: None,
            topology: wf_proto::WorldTopology::Indoor,
            should_dismount_vehicle: false,
            compute_us: 140,
        };
        let arb = ArbiterTelemetry {
            camera_owner: CameraOwner::MovementImpulse,
            flick_state: FlickState::Idle,
            frame_dt_ms: 8.0,
            phase_ms: 16.0,
            px_per_rad_x: 420.0,
            px_per_rad_y: 420.0,
            interact_gate: InteractGate::None,
            flick_suppressed_by_impulse: false,
            flick_timed_out: false,
        };
        let matrix = wf_autopilot::matrix_from_yaw_pitch(1.3, 0.1);
        let (route, frame) = build_nav_v2_replay_records(
            100,
            1_700_000_000_100,
            0,
            0,
            [10.0, 0.0, 0.0],
            [12.0, 0.0, 0.0],
            &matrix,
            true,
            [true, false, false, false, true],
            "Захват",
            "sec_0_0",
            Some([20.0, 2.0, 0.0]),
            WeaponSlot::Primary,
            &nav_out,
            &arb,
            None,
            Vec::new(),
            2.1,
            8.4,
            &path.pts,
            &path.jumps,
            CorridorRebuildEvent::Initial.as_str(),
            None,
            InteractGate::None,
            false,
        );

        writer.push_route(route).expect("push_route");
        writer.push_frame(frame).expect("push_frame");
        let dir = writer.dir().to_path_buf();
        writer.finish("test_ok").expect("finish");

        let loaded = ReplayStore::load(&dir).expect("ReplayStore::load");
        assert_eq!(loaded.routes.len(), 1);
        assert_eq!(loaded.routes[0].pts, path.pts);
        assert_eq!(loaded.routes[0].jumps, vec![false, true]);
        assert_eq!(loaded.routes[0].rebuild_reason, "initial");
        assert_eq!(loaded.routes[0].mode, "ParkourLaunch");

        let f = &loaded.frames[0];
        assert_eq!(f.maneuver_phase, "ParkourLaunch");
        assert_eq!(f.leg_idx, 1);
        assert!(f.ceil_ok);
        assert!(!f.close_block);
        assert!(!f.backtracking);
        assert!((f.goal_angle_deg - (-14.5)).abs() < 1e-3);
        assert!((f.mpc_ms - 0.14).abs() < 1e-3);
        assert_eq!(f.candidates.len(), 1);
        assert_eq!(f.candidates[0].reject_reason, "parkour_launch_clear_straight");
        assert!(f.bj_reject.is_empty());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn incarnon_controller_triggers_instantly_and_pauses_all_actions_until_transform_finishes() {
        use vitals::{IncarnonRead, IncarnonState, WEAPON_STATE_MODE_SWITCH};

        let mut ctrl = IncarnonController::default();
        let t0 = Instant::now();
        let partial = IncarnonRead::Weapon(IncarnonState {
            unlocked: true,
            active: false,
            switching: false,
            weapon_state: 0,
            charges: 180,
            max_charges: 270,
        });
        let ready = IncarnonRead::Weapon(IncarnonState {
            unlocked: true,
            active: false,
            switching: false,
            weapon_state: 0,
            charges: 270,
            max_charges: 270,
        });
        let switching = IncarnonRead::Weapon(IncarnonState {
            unlocked: true,
            active: false,
            switching: true,
            weapon_state: WEAPON_STATE_MODE_SWITCH,
            charges: 270,
            max_charges: 270,
        });
        let switching_active = IncarnonRead::Weapon(IncarnonState {
            unlocked: true,
            active: true,
            switching: true,
            weapon_state: WEAPON_STATE_MODE_SWITCH,
            charges: 270,
            max_charges: 270,
        });
        let active = IncarnonRead::Weapon(IncarnonState {
            unlocked: true,
            active: true,
            switching: false,
            weapon_state: 0,
            charges: 270,
            max_charges: 270,
        });

        // Partial charge does nothing.
        assert_eq!(ctrl.step(t0, true, partial, false), IncarnonStepOutput::default());

        // Instant trigger on first tick at 100% charge: pauses all actions immediately (WaitQuiet).
        assert_eq!(
            ctrl.step(t0 + Duration::from_millis(4), true, ready, false),
            IncarnonStepOutput { pause_all: true, press_mmb: false }
        );
        // After 30 ms pre-quiet, presses MMB while keeping all actions paused.
        assert_eq!(
            ctrl.step(t0 + Duration::from_millis(36), true, ready, false),
            IncarnonStepOutput { pause_all: true, press_mmb: true }
        );
        // If weapon is still in REFIRE_WAIT when first MMB ends (50 ms), releases MMB while
        // KEEPING `pause_all = true` so autofire cannot fire another shot before retry.
        assert_eq!(
            ctrl.step(t0 + Duration::from_millis(88), true, ready, false),
            IncarnonStepOutput { pause_all: true, press_mmb: false }
        );
        // After 70 ms retry gap, pulses MMB again without ever dropping `pause_all`.
        assert_eq!(
            ctrl.step(t0 + Duration::from_millis(160), true, ready, false),
            IncarnonStepOutput { pause_all: true, press_mmb: true }
        );
        // As soon as memory enters MODE_SWITCH (0x12), releases MMB immediately and stays paused.
        assert_eq!(
            ctrl.step(t0 + Duration::from_millis(172), true, switching, false),
            IncarnonStepOutput { pause_all: true, press_mmb: false }
        );
        // Even if active flag flips mid-animation while MODE_SWITCH is still playing, stay paused.
        assert_eq!(
            ctrl.step(t0 + Duration::from_millis(900), true, switching_active, false),
            IncarnonStepOutput { pause_all: true, press_mmb: false }
        );
        // The instant MODE_SWITCH finishes and Incarnon form is active, unpause immediately!
        assert_eq!(
            ctrl.step(t0 + Duration::from_millis(1200), true, active, false),
            IncarnonStepOutput { pause_all: false, press_mmb: false }
        );
        // Never re-triggers while active Incarnon form is running.
        assert_eq!(
            ctrl.step(t0 + Duration::from_millis(2000), true, active, false),
            IncarnonStepOutput::default()
        );

        // Holstered or unavailable immediately clears pause without triggering.
        assert_eq!(
            ctrl.step(t0 + Duration::from_millis(2500), true, ready, false),
            IncarnonStepOutput { pause_all: true, press_mmb: false }
        );
        assert_eq!(
            ctrl.step(t0 + Duration::from_millis(2508), true, IncarnonRead::Holstered, false),
            IncarnonStepOutput::default()
        );
    }

    #[test]
    fn no_locomotion_directive_keeps_combat_and_incarnon_active_when_walk_has_no_goal() {
        let mut cfg = TasConfig::default();
        cfg.on = true;
        cfg.auto_aim = true;
        cfg.autofire = true;
        cfg.weakpoint_only = true;
        cfg.aim_fov_deg = 360.0;
        let drone = Object {
            address: 0xAA01,
            handle: 1,
            kind: "EliteAlertShieldDroneAvatar".into(),
            hierarchy: vec!["EliteAlertShieldDroneAvatar".into(), "LotusNpcAvatar".into()],
            categories: vec!["enemies".into()],
            rarity: wf_mem::Rarity::Common,
            service: false,
            pos: [0.0, 2.0, 8.0],
            bounds: None,
            head: Some([0.0, 2.0, 8.0]),
            torso: None,
            bones: wf_mem::SkeletonBoneIndices::default(),
            weakpoints: vec![wf_mem::Weakpoint { pos: [0.0, 2.0, 8.0], multiplier: 2.0 }],
            distance: 8.0,
            projected: None,
        };
        let weapon = WeaponState {
            active_slot: WeaponSlot::Primary,
            clip_size: 10,
            ammo_in_clip: 10,
            reserve_ammo: 60,
        };
        let mat = wf_autopilot::matrix_from_yaw_pitch(0.0, 0.0);
        let (dir, snap_line) = build_no_locomotion_directive(
            &cfg,
            &[drone],
            [0.0, 0.0, 0.0],
            [0.0; 3],
            [0.0, EYE_HEIGHT_M, 0.0],
            &mat,
            None,
            None,
            weapon,
            true,
            true,
            false,
        );
        assert!(dir.active);
        assert!(dir.directive.is_none());
        assert!(dir.allow_combat_aim && dir.allow_combat_fire);
        assert!(dir.allow_auto_incarnon);
        assert!(matches!(
            dir.combat.action,
            CombatAction::Shoot {
                target_id: 0xAA01,
                kind: TargetKind::PriorityEnemy { is_objective: false },
                ..
            }
        ));
        assert!(snap_line.is_some());

        // Farther Arbitration Shield Drone (`CorpusEliteShieldDroneAvatar`, 14 m) must beat closer mob (5 m).
        let mob = Object {
            address: 0xBB02,
            handle: 2,
            kind: "RifleLancerAvatar".into(),
            hierarchy: vec!["RifleLancerAvatar".into(), "LotusNpcAvatar".into()],
            categories: vec!["enemies".into()],
            rarity: wf_mem::Rarity::Common,
            service: false,
            pos: [0.0, 0.0, 5.0],
            bounds: None,
            head: Some([0.0, 1.6, 5.0]),
            torso: None,
            bones: wf_mem::SkeletonBoneIndices::default(),
            weakpoints: vec![wf_mem::Weakpoint { pos: [0.0, 1.6, 5.0], multiplier: 3.0 }],
            distance: 5.0,
            projected: None,
        };
        let arb_drone = Object {
            address: 0xCC03,
            handle: 3,
            kind: "CorpusEliteShieldDroneAvatar".into(),
            hierarchy: vec!["CorpusEliteShieldDroneAvatar".into(), "LotusNpcAvatar".into()],
            categories: vec!["enemies".into()],
            rarity: wf_mem::Rarity::Common,
            service: false,
            pos: [0.0, 2.2, 14.0],
            bounds: None,
            head: Some([0.0, 2.2, 14.0]),
            torso: None,
            bones: wf_mem::SkeletonBoneIndices::default(),
            weakpoints: vec![wf_mem::Weakpoint { pos: [0.0, 2.2, 14.0], multiplier: 2.0 }],
            distance: 14.0,
            projected: None,
        };
        let (prio_dir, _) = build_no_locomotion_directive(
            &cfg,
            &[mob.clone(), arb_drone],
            [0.0, 0.0, 0.0],
            [0.0; 3],
            [0.0, EYE_HEIGHT_M, 0.0],
            &mat,
            None,
            None,
            weapon,
            false,
            false,
            false,
        );
        assert!(matches!(
            prio_dir.combat.action,
            CombatAction::Shoot {
                target_id: 0xCC03,
                kind: TargetKind::PriorityEnemy { is_objective: false },
                ..
            }
        ));

        // Disruption Demolyst (by name AND by active AttackMarkerInfo on a generic heavy avatar)
        // must beat closer regular mobs.
        let demolyst_named = Object {
            address: 0xDD04,
            handle: 4,
            kind: "AmalgamDemolystHeqetAvatar".into(),
            hierarchy: vec!["AmalgamDemolystHeqetAvatar".into(), "LotusNpcAvatar".into()],
            categories: vec!["enemies".into()],
            rarity: wf_mem::Rarity::Common,
            service: false,
            pos: [0.0, 0.0, 18.0],
            bounds: None,
            head: Some([0.0, 1.7, 18.0]),
            torso: None,
            bones: wf_mem::SkeletonBoneIndices::default(),
            weakpoints: vec![wf_mem::Weakpoint { pos: [0.0, 1.7, 18.0], multiplier: 3.0 }],
            distance: 18.0,
            projected: None,
        };
        let (demo_named_dir, _) = build_no_locomotion_directive(
            &cfg,
            &[mob.clone(), demolyst_named],
            [0.0, 0.0, 0.0],
            [0.0; 3],
            [0.0, EYE_HEIGHT_M, 0.0],
            &mat,
            None,
            None,
            weapon,
            false,
            false,
            false,
        );
        assert!(matches!(
            demo_named_dir.combat.action,
            CombatAction::Shoot {
                target_id: 0xDD04,
                kind: TargetKind::PriorityEnemy { .. },
                ..
            }
        ));

        let generic_demolisher = Object {
            address: 0xEE05,
            handle: 5,
            kind: "GrineerNoxAvatar".into(),
            hierarchy: vec!["GrineerNoxAvatar".into(), "LotusNpcAvatar".into()],
            categories: vec!["enemies".into()],
            rarity: wf_mem::Rarity::Common,
            service: false,
            pos: [0.0, 0.0, 22.0],
            bounds: None,
            head: Some([0.0, 1.7, 22.0]),
            torso: None,
            bones: wf_mem::SkeletonBoneIndices::default(),
            weakpoints: vec![wf_mem::Weakpoint { pos: [0.0, 1.7, 22.0], multiplier: 4.0 }],
            distance: 22.0,
            projected: None,
        };
        let attack_marker = Object {
            address: 0xEE06,
            handle: 6,
            kind: "DisruptionAttackMarker".into(),
            hierarchy: vec!["DisruptionAttackMarker".into(), "AttackMarkerInfo".into(), "ObjectiveMarkerInfo".into()],
            categories: vec!["objectives".into()],
            rarity: wf_mem::Rarity::Common,
            service: true,
            pos: [0.0, 1.5, 22.0],
            bounds: None,
            head: None,
            torso: None,
            bones: wf_mem::SkeletonBoneIndices::default(),
            weakpoints: Vec::new(),
            distance: 22.0,
            projected: None,
        };
        let (demo_marked_dir, _) = build_no_locomotion_directive(
            &cfg,
            &[mob, generic_demolisher, attack_marker],
            [0.0, 0.0, 0.0],
            [0.0; 3],
            [0.0, EYE_HEIGHT_M, 0.0],
            &mat,
            None,
            None,
            weapon,
            false,
            false,
            false,
        );
        assert!(matches!(
            demo_marked_dir.combat.action,
            CombatAction::Shoot {
                target_id: 0xEE05,
                kind: TargetKind::PriorityEnemy { is_objective: true },
                ..
            }
        ));
    }

    #[test]
    fn resolve_ability_scancodes_uses_keybinds_and_falls_back_to_defaults() {
        let def = wf_proto::KeybindsConfig::default();
        assert_eq!(resolve_ability_scancodes(&def), [SCAN_1, SCAN_2, SCAN_3, SCAN_4]);

        let custom = wf_proto::KeybindsConfig {
            ability_1: "Q".into(),
            ability_2: "e".into(),
            ability_3: "C".into(),
            ability_4: "F1".into(),
            ..wf_proto::KeybindsConfig::default()
        };
        let scans = resolve_ability_scancodes(&custom);
        assert_eq!(scans, [0x10, 0x12, 0x2E, 0x3B]);
        assert_eq!(remap_ability_scan(SCAN_1, &scans), 0x10);
        assert_eq!(remap_ability_scan(SCAN_2, &scans), 0x12);
        assert_eq!(remap_ability_scan(SCAN_3, &scans), 0x2E);
        assert_eq!(remap_ability_scan(SCAN_4, &scans), 0x3B);
        assert_eq!(remap_ability_scan(SCAN_5, &scans), SCAN_5);

        let partial_invalid = wf_proto::KeybindsConfig {
            ability_1: "".into(),
            ability_2: "bad_key".into(),
            ability_3: "V".into(),
            ability_4: "ctrl".into(),
            ..wf_proto::KeybindsConfig::default()
        };
        assert_eq!(
            resolve_ability_scancodes(&partial_invalid),
            [SCAN_1, SCAN_2, 0x2F, 0x1D]
        );
    }

    #[test]
    fn timed_ability_gesture_executes_tap_65ms_hold_duration_and_suppresses_on_guard() {
        let mut g = TimedAbilityGesture::default();
        let t0 = Instant::now();

        // Tap (hold_ms == 0) holds the scan code for 65 ms and never retriggers on the same cast_id.
        assert_eq!(g.step(t0, 1, Some(0x10), 0, false), Some(0x10));
        assert_eq!(
            g.step(t0 + Duration::from_millis(60), 1, Some(0x10), 0, false),
            Some(0x10)
        );
        assert_eq!(
            g.step(t0 + Duration::from_millis(65), 1, Some(0x10), 0, false),
            None
        );
        assert_eq!(
            g.step(t0 + Duration::from_millis(70), 1, Some(0x10), 0, false),
            None
        );

        // Hold (hold_ms == 500) stays pressed across ticks after planner clears cast_id back to 0.
        let t1 = t0 + Duration::from_millis(200);
        assert_eq!(g.step(t1, 2, Some(0x12), 500, false), Some(0x12));
        assert_eq!(
            g.step(t1 + Duration::from_millis(250), 0, None, 0, false),
            Some(0x12)
        );
        assert_eq!(
            g.step(t1 + Duration::from_millis(495), 0, None, 0, false),
            Some(0x12)
        );
        assert_eq!(
            g.step(t1 + Duration::from_millis(500), 0, None, 0, false),
            None
        );

        // Suppression (inc_busy / guard / modal) aborts an in-flight Hold immediately.
        let t2 = t1 + Duration::from_millis(700);
        assert_eq!(g.step(t2, 3, Some(0x2E), 800, false), Some(0x2E));
        assert_eq!(
            g.step(t2 + Duration::from_millis(100), 0, None, 0, true),
            None
        );
        assert_eq!(
            g.step(t2 + Duration::from_millis(120), 0, None, 0, false),
            None
        );
    }

    #[test]
    fn derive_ability_guard_gate_blocks_safety_guards_modals_lease_incarnon_and_kdrive() {
        let orch = GuardOrchestrator::with_default_guards();

        let allow = orch.evaluate(&GuardContext::default());
        assert_eq!(
            derive_ability_guard_gate(
                &allow,
                false,
                InteractGate::None,
                InputLeaseOwner::Gameplay,
                false,
                wf_proto::VehicleKind::None,
            ),
            (true, None)
        );
        assert_eq!(
            derive_ability_guard_gate(
                &allow,
                false,
                InteractGate::None,
                InputLeaseOwner::None,
                false,
                wf_proto::VehicleKind::Archwing,
            ),
            (true, None)
        );
        assert_eq!(
            derive_ability_guard_gate(
                &allow,
                false,
                InteractGate::None,
                InputLeaseOwner::Gameplay,
                false,
                wf_proto::VehicleKind::KDrive,
            ),
            (false, Some("kdrive".to_owned()))
        );

        for (label, ctx) in [
            ("focus", GuardContext { window_focused: false, ..GuardContext::default() }),
            ("attach", GuardContext { process_attached: false, ..GuardContext::default() }),
            ("downed", GuardContext { is_downed: true, ..GuardContext::default() }),
            ("cinematic", GuardContext { in_cinematic: true, ..GuardContext::default() }),
            ("nullifier", GuardContext { in_nullifier_bubble: true, ..GuardContext::default() }),
        ] {
            let v = orch.evaluate(&ctx);
            let (ok, reason) = derive_ability_guard_gate(
                &v,
                false,
                InteractGate::None,
                InputLeaseOwner::Gameplay,
                false,
                wf_proto::VehicleKind::None,
            );
            assert!(!ok, "{label} guard must block abilities");
            assert!(reason.is_some(), "{label} guard must report a reason");
        }

        // Modal / higher lease / interact gate / Incarnon busy all block abilities.
        assert!(
            !derive_ability_guard_gate(
                &allow,
                true,
                InteractGate::None,
                InputLeaseOwner::Gameplay,
                false,
                wf_proto::VehicleKind::None,
            )
            .0
        );
        assert!(
            !derive_ability_guard_gate(
                &allow,
                false,
                InteractGate::None,
                InputLeaseOwner::UiModalOrConsole,
                false,
                wf_proto::VehicleKind::None,
            )
            .0
        );
        assert!(
            !derive_ability_guard_gate(
                &allow,
                false,
                InteractGate::CaptureTarget,
                InputLeaseOwner::Gameplay,
                false,
                wf_proto::VehicleKind::None,
            )
            .0
        );
        assert!(
            !derive_ability_guard_gate(
                &allow,
                false,
                InteractGate::None,
                InputLeaseOwner::Gameplay,
                true,
                wf_proto::VehicleKind::None,
            )
            .0
        );
    }

    #[test]
    fn no_locomotion_directive_stays_active_for_abilities_without_touching_wasd() {
        let mut cfg = TasConfig::default();
        cfg.on = false;
        cfg.auto_aim = false;
        cfg.autofire = false;
        let weapon = WeaponState {
            active_slot: WeaponSlot::Primary,
            clip_size: 30,
            ammo_in_clip: 30,
            reserve_ammo: 120,
        };
        let mat = wf_autopilot::matrix_from_yaw_pitch(0.0, 0.0);
        let (mut dir, snap_line) = build_no_locomotion_directive(
            &cfg,
            &[],
            [0.0; 3],
            [0.0; 3],
            [0.0, EYE_HEIGHT_M, 0.0],
            &mat,
            None,
            None,
            weapon,
            false,
            false,
            true,
        );
        assert!(dir.active, "abilities enabled in manual mode must keep arbiter active");
        assert!(dir.directive.is_none(), "manual abilities must never emit locomotion/WASD directive");
        assert!(!dir.allow_combat_aim && !dir.allow_combat_fire);
        assert!(snap_line.is_none());

        AbilityDispatch {
            allow_abilities: true,
            cast_id: 7,
            cast_scan: Some(0x12),
            cast_hold_ms: 500,
        }
        .apply_to(&mut dir);
        assert!(dir.allow_abilities);
        assert_eq!(dir.ability_cast_id, 7);
        assert_eq!(dir.ability_cast_scan, Some(0x12));
        assert_eq!(dir.ability_cast_hold_ms, 500);
    }

    #[test]
    fn endless_vote_tracker_waits_clicks_once_per_prompt_and_respects_min_waves() {
        use wf_autopilot::director::resolve_endless_vote_choice;
        use wf_proto::EndlessVoteMode;

        assert_eq!(resolve_endless_vote_choice(EndlessVoteMode::Off, 15, 20), None);
        assert_eq!(resolve_endless_vote_choice(EndlessVoteMode::Continue, 5, 20), Some(false));
        assert_eq!(resolve_endless_vote_choice(EndlessVoteMode::Extract, 15, 12), Some(false));
        assert_eq!(resolve_endless_vote_choice(EndlessVoteMode::Extract, 15, 15), Some(true));
        assert_eq!(resolve_endless_vote_choice(EndlessVoteMode::Extract, 0, 1), Some(true));

        let mut tracker = EndlessVoteTracker::default();
        let t0 = Instant::now();
        // Settle window
        assert_eq!(tracker.step(true, 1, Some(false), t0), EndlessVoteStep::Waiting);
        assert_eq!(
            tracker.step(true, 1, Some(false), t0 + Duration::from_millis(ENDLESS_VOTE_SETTLE_MS - 1)),
            EndlessVoteStep::Waiting
        );
        // Click window
        assert_eq!(
            tracker.step(true, 1, Some(false), t0 + Duration::from_millis(ENDLESS_VOTE_SETTLE_MS)),
            EndlessVoteStep::Click { extract: false }
        );
        // After click window expires, releases cursor for the rest of prompt 1
        assert_eq!(
            tracker.step(
                true,
                1,
                Some(false),
                t0 + Duration::from_millis(ENDLESS_VOTE_SETTLE_MS + ENDLESS_VOTE_CLICK_WINDOW_MS),
            ),
            EndlessVoteStep::Idle
        );
        // Prompt closes and next prompt (seq=2) opens with wave >= min_waves -> clicks Extract
        assert_eq!(tracker.step(false, 1, Some(true), t0 + Duration::from_secs(2)), EndlessVoteStep::Idle);
        let t2 = t0 + Duration::from_secs(30);
        assert_eq!(tracker.step(true, 2, Some(true), t2), EndlessVoteStep::Waiting);
        assert_eq!(
            tracker.step(true, 2, Some(true), t2 + Duration::from_millis(ENDLESS_VOTE_SETTLE_MS)),
            EndlessVoteStep::Click { extract: true }
        );
    }
}

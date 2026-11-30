//! Live TAS runtime engine for `warframe-tas.exe`:
//! - 60 Hz planner thread: reads world statics + `scenarios::Manager`, steps `TasPlanner` + `TasCombat`,
//!   records `WFS2` `Run Replay` archives via `replay::ReplayWriter`, and publishes directives.
//! - 250 Hz arbiter thread: tracks `LIVE` matrix sequence counter, steps `TasInputArbiter`, and
//!   dispatches minimal AT Set 1 scan codes + mouse deltas via Win32 `SendInput`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use wf_nav::d3;
use wf_nav::hpa::HpaGraph;
use wf_nav::telemetry::ArcProbe;
use wf_tas_core::abilities::{AbilityBuildParams, DesyncCorrection, DesyncObserver};
use wf_tas_core::{
    AgentState, ArbiterTelemetry, ArbiterTickInput, CameraOwner, CombatAction, CombatCandidate,
    CombatDirective, CombatEvalInput, FireMode, FlickState, InteractGate, LoadoutPolicy, MoveMode,
    MovementProfile, TargetKind, TasAction, TasCombat, TasInputArbiter, TasInputFrame, TasMpcPlan,
    TasPhysics, TasPlanner, TasWorldRef, WeaponSlot, WeaponSpec, WeaponState,
};

use crate::dev_proto::{TraceSample, WalkCounters};
use crate::replay::{self, DecisionFrame, ReplayWriter, RouteSnapshot};
use crate::scene::SceneDump;
use crate::{aim, cache, is_selected, router, scenarios, vitals, Object, Shared, LIVE, LIVE_PLAYER, LIVE_VITALS, LIVE_WEAPON};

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
    pub combat_on: bool,
    pub autofire: bool,
    pub loadout: LoadoutPolicy,
    pub record_replay: bool,
    pub use_shortcut_cache: bool,
}

impl Default for TasConfig {
    fn default() -> Self {
        Self {
            on: false,
            hotkey: 0x75, // F6
            profile: MovementProfile::UniversalParkour,
            abilities: AbilityBuildParams::default_const(),
            combat_on: true,
            autofire: true,
            loadout: LoadoutPolicy {
                allow_primary: true,
                allow_secondary: true,
                allow_melee: true,
                primary: WeaponSpec {
                    fire_mode: FireMode::Semi,
                    proj_speed_m_s: 0.0,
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
            use_shortcut_cache: true,
        }
    }
}

pub static CONFIG: Mutex<TasConfig> = Mutex::new(TasConfig {
    on: false,
    hotkey: 0x75,
    profile: MovementProfile::UniversalParkour,
    abilities: AbilityBuildParams::default_const(),
    combat_on: true,
    autofire: true,
    loadout: LoadoutPolicy {
        allow_primary: true,
        allow_secondary: true,
        allow_melee: true,
        primary: WeaponSpec { fire_mode: FireMode::Semi, proj_speed_m_s: 0.0, range_m: 45.0 },
        secondary: WeaponSpec { fire_mode: FireMode::Auto, proj_speed_m_s: 0.0, range_m: 35.0 },
        melee_range_m: 2.6,
        grate_range_m: 15.0,
    },
    record_replay: true,
    use_shortcut_cache: true,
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
});

/// Ring buffer of recent `TraceSample`s for `wf-dev trace summary` and `POST /run`.
pub static TRACE_SAMPLES: Mutex<Vec<TraceSample>> = Mutex::new(Vec::new());
pub static TRACE_RECORDING: AtomicBool = AtomicBool::new(false);
const MAX_TRACE_SAMPLES: usize = 36_000;

/// Latest planner directive consumed by the 250 Hz `TasInputArbiter` thread.
#[derive(Clone, Debug, Default)]
struct PlannerDirective {
    active: bool,
    action: Option<TasAction>,
    move_dir: [f32; 3],
    next_impulse_in_ms: f32,
    combat: CombatDirective,
    interact_gate: InteractGate,
}

static DIRECTIVE: Mutex<PlannerDirective> = Mutex::new(PlannerDirective {
    active: false,
    action: None,
    move_dir: [0.0; 3],
    next_impulse_in_ms: 1000.0,
    combat: CombatDirective {
        action: CombatAction::None,
        request_reload: false,
        request_weapon_swap: false,
        need_warframe_weapons: false,
    },
    interact_gate: InteractGate::None,
});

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
    if let Ok(mut d) = DIRECTIVE.lock() {
        *d = PlannerDirective::default();
    }
    release_all_hardware_immediate();
}

// ── Win32 SendInput dispatcher ───────────────────────────────────────────────────────────────────

#[repr(C)]
#[derive(Clone, Copy)]
struct MouseData {
    dx: i32,
    dy: i32,
    data: u32,
    flags: u32,
    time: u32,
    _pad2: u32,
    extra: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct KeyData {
    vk: u16,
    scan: u16,
    flags: u32,
    time: u32,
    _pad2: u32,
    extra: usize,
    _tail: u64,
}

#[repr(C)]
union WinInputData {
    mouse: MouseData,
    kb: KeyData,
}

#[repr(C)]
struct WinInput {
    kind: u32,
    _pad: u32,
    data: WinInputData,
}

const _: () = assert!(std::mem::size_of::<WinInput>() == 40);

#[link(name = "user32")]
extern "system" {
    fn SendInput(n: u32, inputs: *const WinInput, size: i32) -> u32;
    fn GetAsyncKeyState(key: i32) -> i16;
}

fn kb_input(scan: u16, down: bool) -> WinInput {
    WinInput {
        kind: 1,
        _pad: 0,
        data: WinInputData {
            kb: KeyData {
                vk: 0,
                scan,
                flags: 0x0008 | if down { 0 } else { 0x0002 },
                time: 0,
                _pad2: 0,
                extra: 0,
                _tail: 0,
            },
        },
    }
}

fn mouse_input(dx: i32, dy: i32, flags: u32) -> WinInput {
    WinInput {
        kind: 0,
        _pad: 0,
        data: WinInputData {
            mouse: MouseData { dx, dy, data: 0, flags, time: 0, _pad2: 0, extra: 0 },
        },
    }
}

fn send_batch(batch: &[WinInput]) {
    if !batch.is_empty() {
        unsafe {
            SendInput(batch.len() as u32, batch.as_ptr(), std::mem::size_of::<WinInput>() as i32);
        }
    }
}

struct HardwareState {
    keys_down: Vec<u16>,
    lmb: bool,
    rmb: bool,
}

impl HardwareState {
    const fn new() -> Self {
        Self { keys_down: Vec::new(), lmb: false, rmb: false }
    }

    fn apply_frame(&mut self, frame: &TasInputFrame) {
        let mut batch = Vec::with_capacity(self.keys_down.len() + frame.keys_down.len() + 3);
        // Release keys no longer held.
        for &scan in &self.keys_down {
            if !frame.keys_down.contains(&scan) {
                batch.push(kb_input(scan, false));
            }
        }
        // Press newly requested keys.
        for &scan in &frame.keys_down {
            if !self.keys_down.contains(&scan) {
                batch.push(kb_input(scan, true));
            }
        }
        self.keys_down.clear();
        self.keys_down.extend_from_slice(&frame.keys_down);

        if frame.mouse_dx != 0 || frame.mouse_dy != 0 {
            batch.push(mouse_input(frame.mouse_dx, frame.mouse_dy, 0x0001));
        }
        if frame.lmb != self.lmb {
            self.lmb = frame.lmb;
            batch.push(mouse_input(0, 0, if frame.lmb { 0x0002 } else { 0x0004 }));
        }
        if frame.rmb != self.rmb {
            self.rmb = frame.rmb;
            batch.push(mouse_input(0, 0, if frame.rmb { 0x0008 } else { 0x0010 }));
        }
        send_batch(&batch);
    }

    fn release_all(&mut self) {
        let mut batch = Vec::with_capacity(self.keys_down.len() + 2);
        for &scan in &self.keys_down {
            batch.push(kb_input(scan, false));
        }
        self.keys_down.clear();
        if self.lmb {
            self.lmb = false;
            batch.push(mouse_input(0, 0, 0x0004));
        }
        if self.rmb {
            self.rmb = false;
            batch.push(mouse_input(0, 0, 0x0010));
        }
        send_batch(&batch);
    }
}

static HW_STATE: Mutex<HardwareState> = Mutex::new(HardwareState::new());

fn release_all_hardware_immediate() {
    if let Ok(mut hw) = HW_STATE.lock() {
        hw.release_all();
    }
}

// ── WFS2 Run Replay frame mapping (pure & unit-tested) ───────────────────────────────────────────

/// Maps a `TasMpcPlan` + `ArbiterTelemetry` into `wf-replay` (`WFS2`) `RouteSnapshot` and `DecisionFrame`.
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
) -> (RouteSnapshot, DecisionFrame) {
    let (yaw, pitch) = replay::yaw_pitch_from_matrix(matrix);
    let speed = (vel[0] * vel[0] + vel[1] * vel[1] + vel[2] * vel[2]).sqrt();
    let stop_dist = stop.map_or(0.0, |g| d3(player, g));

    let route = RouteSnapshot {
        version: route_version,
        generation: route_version as u64,
        mode: format!("{:?}", plan.mode),
        rebuild_reason: format!("{:?}", plan.action),
        committed_prefix_len: plan.trajectory.len(),
        pts: plan.trajectory.clone(),
        jumps: vec![plan.action.needs_camera_impulse(); plan.trajectory.len()],
        stop,
    };

    let arc_probes = if plan.trajectory.len() >= 2 {
        vec![ArcProbe {
            kind: format!("{:?}", plan.action),
            points: plan.trajectory.clone(),
            clear: plan.min_clearance > 0.05,
            hit_pos: None,
        }]
    } else {
        Vec::new()
    };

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
        tile_id: tile_id.to_owned(),
        maneuver_phase: format!("{:?}", plan.mode),
        candidates: Vec::new(),
        camera_owner: format!("{:?}", arbiter.camera_owner),
        camera_reason: format!("{:?}", arbiter.flick_state),
        cam_vel: 0.0,
        cam_accel: 0.0,
        combat_target,
        weapon_slot: format!("{:?}", weapon_slot),
        active_barrier: None,
        arc_probes,
        dynamic_obstacles: dynamics,
        dynamic_obstacles_delta: false,
        stuck: speed < 0.5,
        backtracking: false,
        close_block: plan.min_clearance < 0.45,
        aiming: arbiter.camera_owner == CameraOwner::CombatFreeFrame,
        ceil_ok: true,
        arc_ok: plan.min_clearance > 0.05,
        bj_clear: plan.min_clearance,
        roll_clear: plan.min_clearance,
        stop_dist,
        goal_angle_deg: 0.0,
        leg_idx: 0,
        bj_reject: String::new(),
        aim_reject: String::new(),
    };

    (route, frame)
}

// ── Live goal & combat candidate extraction ──────────────────────────────────────────────────────

fn resolve_goal(
    snap: &crate::Snapshot,
    player: [f32; 3],
    scenario_mgr: &mut scenarios::Manager,
    nav_id: usize,
) -> (Option<[f32; 3]>, &'static str, InteractGate) {
    let mode = *scenarios::MODE.lock().unwrap();
    if let Some(dir) = scenario_mgr.tick(mode, nav_id, &snap.objects, Instant::now()) {
        let best_obj = dir
            .targets
            .iter()
            .chain(dir.fallback.iter())
            .copied()
            .min_by(|a, b| d3(player, a.pos).total_cmp(&d3(player, b.pos)));
        if let Some(obj) = best_obj {
            let gate = match dir.action {
                scenarios::ActionHint::Interact { dist, .. } if d3(player, obj.pos) <= dist => {
                    InteractGate::CaptureTarget
                }
                _ => InteractGate::None,
            };
            return (Some(obj.pos), dir.phase, gate);
        }
    }

    // Fallback: user-selected objects from the "Объекты" tab.
    if let Some(sel) = router::SELECTION.lock().unwrap().clone() {
        let chosen = snap
            .objects
            .iter()
            .filter(|o| is_selected(o, &sel.exact, &sel.hierarchy, &sel.categories, &sel.rarity))
            .min_by(|a, b| d3(player, a.pos).total_cmp(&d3(player, b.pos)));
        if let Some(obj) = chosen {
            return (Some(obj.pos), "Выбранная цель", InteractGate::None);
        }
    }

    // Final fallback: generic mission objective markers.
    let obj_marker = snap
        .objects
        .iter()
        .filter(|o| o.categories.iter().any(|c| c == "objectives"))
        .min_by(|a, b| d3(player, a.pos).total_cmp(&d3(player, b.pos)));
    if let Some(obj) = obj_marker {
        return (Some(obj.pos), "Цель миссии", InteractGate::None);
    }

    (None, "", InteractGate::None)
}

fn collect_combat_candidates(objects: &[Object], phase: &str) -> Vec<CombatCandidate> {
    let is_exterminate = phase.contains("Зачистка");
    let mut out = Vec::new();
    for (idx, o) in objects.iter().enumerate() {
        let kind = if o.kind.contains("CaptureTarget")
            || o.hierarchy.iter().any(|h| h.contains("CaptureTarget"))
        {
            if o.kind == "CaptureTargetObjectiveNoKillMarker"
                || o.hierarchy.iter().any(|h| h == "CaptureTargetObjectiveNoKillMarker")
            {
                continue;
            }
            TargetKind::CaptureTarget
        } else if o.kind.contains("Grate") || o.kind.contains("Hatch") {
            TargetKind::DestructibleGrate
        } else if o.categories.iter().any(|c| c == "enemies") {
            TargetKind::HostileEnemy { is_objective: is_exterminate }
        } else {
            continue;
        };
        out.push(CombatCandidate {
            id: idx as u64,
            kind,
            pos: o.pos,
            head: o.head,
            vel: [0.0; 3],
            alive: true,
        });
    }
    out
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
    let nav = router::NAV.read().unwrap().clone()?;
    let coll = router::COLLISION.read().unwrap().clone();
    let view = router::GEOM.read().unwrap().clone();
    let visual = router::VISUAL_STATIC.read().unwrap().clone();
    let dynamics = router::DYNAMIC_OBSTACLES.read().unwrap().clone();
    Some(SceneDump {
        name: "warframe-tas".to_owned(),
        tile_id,
        incident_kind: None,
        ts_ms: replay::now_unix_ms(),
        player,
        matrix,
        phase: phase.to_owned(),
        nav: nav.export_snap(),
        collision: coll.as_deref().map(|g| g.export_snap()),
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

pub fn start(shared: Arc<RwLock<Shared>>) {
    start_arbiter_thread(shared.clone());
    start_planner_thread(shared);
}

fn start_arbiter_thread(shared: Arc<RwLock<Shared>>) {
    std::thread::spawn(move || {
        let mut arbiter = TasInputArbiter::new();
        let mut last_matrix_bits: Option<[u32; 16]> = None;
        let mut matrix_seq: u64 = 0;
        let t0 = Instant::now();

        loop {
            std::thread::sleep(Duration::from_millis(4));

            if RELEASE_REQUESTED.swap(false, Ordering::AcqRel) {
                arbiter.sequencer.clear();
                arbiter.flick_state = FlickState::Idle;
                release_all_hardware_immediate();
            }

            let snap = shared.read().unwrap().snapshot.clone();
            let dir = DIRECTIVE.lock().unwrap().clone();

            let Some(snap) = snap else {
                release_all_hardware_immediate();
                continue;
            };
            if !dir.active || snap.hidden || !aim::game_focused(snap.pid) {
                release_all_hardware_immediate();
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

            let tick_in = ArbiterTickInput {
                now_ms: t0.elapsed().as_millis() as u64,
                matrix_seq,
                camera_matrix: matrix,
                player_pos,
                grounded,
                in_operator: snap.in_operator,
                hp,
                action: dir.action,
                move_dir: dir.move_dir,
                next_impulse_in_ms: dir.next_impulse_in_ms,
                combat: dir.combat,
                interact_gate: dir.interact_gate,
            };

            let frame = arbiter.step(&tick_in);
            *ARBITER_TEL.write().unwrap() = frame.telemetry;
            HOLDING_ASCEND.store(
                frame.is_down(wf_tas_core::tas_arbiter::SCAN_SPACE),
                Ordering::Relaxed,
            );

            // Update WASD+Shift indicator for GUI/state.
            let wasd_shift = [
                frame.is_down(wf_tas_core::tas_arbiter::SCAN_W),
                frame.is_down(wf_tas_core::tas_arbiter::SCAN_A),
                frame.is_down(wf_tas_core::tas_arbiter::SCAN_S),
                frame.is_down(wf_tas_core::tas_arbiter::SCAN_D),
                frame.is_down(wf_tas_core::tas_arbiter::SCAN_SHIFT),
            ];
            if let Ok(mut t) = TELEMETRY.write() {
                t.keys_wasd_shift = wasd_shift;
                t.camera_owner = frame.telemetry.camera_owner;
                t.flick_state = frame.telemetry.flick_state;
                t.px_per_rad_x = frame.telemetry.px_per_rad_x;
                t.px_per_rad_y = frame.telemetry.px_per_rad_y;
                t.frame_dt_ms = frame.telemetry.frame_dt_ms;
            }

            if let Ok(mut hw) = HW_STATE.lock() {
                hw.apply_frame(&frame);
            }
        }
    });
}

fn start_planner_thread(shared: Arc<RwLock<Shared>>) {
    std::thread::spawn(move || {
        let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        let mut scenario_mgr = scenarios::Manager::default();
        let mut cached_nav_arc: Option<Arc<crate::nav::Nav>> = None;
        let mut cached_hpa: Option<HpaGraph> = None;

        let mut prev_pos: Option<[f32; 3]> = None;
        let mut prev_t = Instant::now();
        let mut prev_action_kind: Option<u8> = None;
        let mut hotkey_prev = false;

        let mut run_started: Option<Instant> = None;
        let mut speed_sum = 0.0f64;
        let mut speed_cnt = 0u64;
        let mut max_speed = 0.0f32;
        let mut replay_writer: Option<ReplayWriter> = None;
        let mut last_world_nav_ptr: usize = 0;
        let mut desync_observer = DesyncObserver::default();
        let mut tracked_mode = MoveMode::ParkourGround;
        let mut buff_remaining_s = 0.0f32;
        let mut persisted_agent = AgentState::default();
        let mut last_impulse_at = Instant::now();
        let mut still_ticks: u32 = 0;
        let mut shortcuts_key: (usize, MovementProfile, bool) = (0, MovementProfile::UniversalParkour, false);
        let mut tile_capture = crate::tas::tile_capture::TileCaptureQueue::default_dir();
        let planner_t0 = Instant::now();

        loop {
            std::thread::sleep(Duration::from_millis(16));

            // Poll configured auto-run toggle hotkey.
            let cfg = {
                let mut g = CONFIG.lock().unwrap();
                if g.hotkey != 0 {
                    let down = unsafe { GetAsyncKeyState(g.hotkey as i32) } < 0;
                    if down && !hotkey_prev {
                        g.on = !g.on;
                        if !g.on {
                            RELEASE_REQUESTED.store(true, Ordering::Release);
                        }
                    }
                    hotkey_prev = down;
                }
                g.clone()
            };

            if planner.profile != cfg.profile {
                planner.profile = cfg.profile;
                desync_observer.reset();
                tracked_mode = MoveMode::ParkourGround;
                buff_remaining_s = 0.0;
            }
            planner.physics.abilities = cfg.abilities;

            let snap = shared.read().unwrap().snapshot.clone();
            let Some(snap) = snap else {
                if let Some(rw) = replay_writer.take() {
                    let _ = rw.finish("detached");
                }
                *DIRECTIVE.lock().unwrap() = PlannerDirective::default();
                continue;
            };

            let now = Instant::now();
            let dt = now.duration_since(prev_t).as_secs_f32().clamp(0.004, 0.2);
            prev_t = now;

            let player = LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
            let matrix = LIVE.read().unwrap().unwrap_or(snap.matrix);
            let vel = if let Some(pp) = prev_pos {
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
            let clearance = router::CLEARANCE.read().unwrap().clone();
            let nav = router::NAV.read().unwrap().clone();
            let sight = router::GEOM.read().unwrap().clone();
            let dynamics = router::DYNAMIC_OBSTACLES.read().unwrap().clone();
            let tiles = cache::ACTIVE_TILES.read().unwrap().clone();

            if let Some(ref g) = coll {
                if !tiles.is_empty() {
                    let portals: Vec<[f32; 3]> = cached_hpa
                        .as_ref()
                        .map(|h| h.portals().iter().map(|p| p.pos).collect())
                        .unwrap_or_default();
                    let _ = tile_capture.enqueue_unseen(&tiles, g, &portals);
                }
            }

            // Rebuild HPA graph lazily when Nav changes.
            let nav_ptr = nav.as_ref().map_or(0, |a| Arc::as_ptr(a) as usize);
            let nav_changed = match (&cached_nav_arc, &nav) {
                (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
                (None, None) => false,
                _ => true,
            };
            if nav_changed {
                cached_hpa = nav.as_deref().map(|n| HpaGraph::build(n, &tiles));
                cached_nav_arc = nav.clone();
            }

            if vel[1].abs() < 0.20 && cur_speed < 0.35 && tracked_mode != MoveMode::Flight3D {
                still_ticks = still_ticks.saturating_add(1);
            } else {
                still_ticks = 0;
            }
            let grounded = if still_ticks >= 2 {
                true
            } else {
                let ray_ground = coll.as_deref().map_or(vel[1].abs() < 0.8, |g| {
                    if vel[1].abs() >= 2.5 {
                        return false;
                    }
                    const OFFSETS: [[f32; 2]; 5] = [[0.0, 0.0], [0.28, 0.0], [-0.28, 0.0], [0.0, 0.28], [0.0, -0.28]];
                    OFFSETS.iter().any(|&[ox, oz]| {
                        let a = [player[0] + ox, player[1] + 0.45, player[2] + oz];
                        let b = [player[0] + ox, player[1] - 0.55, player[2] + oz];
                        g.raycast(a, b).is_some()
                    })
                });
                let nav_ground = vel[1].abs() < 1.5
                    && nav.as_deref().is_some_and(|n| n.locate(player).is_some());
                ray_ground || nav_ground
            };

            let tile_id = cache::locate_tile(player).map(|(t, _)| t.tile_id).unwrap_or_default();
            let (goal, phase, interact_gate) = resolve_goal(&snap, player, &mut scenario_mgr, nav_ptr);

            if !cfg.on {
                if let Some(rw) = replay_writer.take() {
                    let path_str = rw.dir().display().to_string();
                    let _ = rw.finish("stopped");
                    TELEMETRY.write().unwrap().last_replay_path = Some(path_str);
                }
                run_started = None;
                speed_sum = 0.0;
                speed_cnt = 0;
                max_speed = 0.0;
                *DIRECTIVE.lock().unwrap() = PlannerDirective::default();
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
                }
                continue;
            }

            // Start run metrics & WFS2 replay recording on activation.
            let run_t0 = *run_started.get_or_insert(now);
            speed_sum += cur_speed as f64;
            speed_cnt += 1;
            max_speed = max_speed.max(cur_speed);
            let avg_speed = (speed_sum / speed_cnt.max(1) as f64) as f32;

            if cfg.record_replay && replay_writer.is_none() {
                let id = format!("tas_{}", replay::now_unix_ms());
                let label = format!("TAS {:?}", cfg.profile);
                if let Ok(mut rw) = ReplayWriter::create(&replay::replays_root(), &id, &label, "tas") {
                    if let Some(dump) = build_scene_dump(player, matrix, phase, (!tile_id.is_empty()).then(|| tile_id.clone()), goal, Vec::new()) {
                        let _ = rw.write_world(&dump);
                        last_world_nav_ptr = nav_ptr;
                    }
                    replay_writer = Some(rw);
                }
            } else if let Some(rw) = replay_writer.as_mut() {
                if nav_ptr != 0 && nav_ptr != last_world_nav_ptr {
                    if let Some(dump) = build_scene_dump(player, matrix, phase, (!tile_id.is_empty()).then(|| tile_id.clone()), goal, Vec::new()) {
                        let _ = rw.write_world(&dump);
                        last_world_nav_ptr = nav_ptr;
                    }
                }
            }

            let Some(goal_pos) = goal else {
                *DIRECTIVE.lock().unwrap() = PlannerDirective::default();
                if let Ok(mut t) = TELEMETRY.write() {
                    t.cur_speed = cur_speed;
                    t.avg_speed = avg_speed;
                    t.max_speed = max_speed;
                    t.vy = vel[1];
                    t.grounded = grounded;
                    t.phase = phase.to_owned();
                    t.status = "нет цели".to_owned();
                    t.trajectory.clear();
                    t.combat_snap_line = None;
                }
                continue;
            };

            let vit = *LIVE_VITALS.read().unwrap();
            let frame_energy = vit.energy.unwrap_or(150.0);
            buff_remaining_s = (buff_remaining_s - dt).max(0.0);
            if buff_remaining_s <= 0.0
                && matches!(
                    cfg.profile,
                    MovementProfile::WukongCloud | MovementProfile::VoltSpeed | MovementProfile::GaussRush
                )
            {
                tracked_mode = if grounded { MoveMode::ParkourGround } else { MoveMode::ParkourAir };
            }

            let mut current_mode = if snap.in_operator {
                MoveMode::OperatorSling
            } else if cfg.profile == MovementProfile::Flight3D {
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
                cfg.profile,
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
                }
                DesyncCorrection::ExitFlightForInteract => {
                    effective_interact_gate = InteractGate::ExitFlightForInteract;
                    tracked_mode = MoveMode::ParkourAir;
                }
                DesyncCorrection::None => {}
            }

            // Refresh per-tile cached RRT* shortcuts when tiles, profile, or toggle change.
            let next_sc_key = (tiles.len(), cfg.profile, cfg.use_shortcut_cache);
            if next_sc_key != shortcuts_key {
                shortcuts_key = next_sc_key;
                planner.active_shortcuts.clear();
                if cfg.use_shortcut_cache {
                    let sc_dir = wf_tas_core::shortcut_cache::default_shortcuts_dir();
                    let fam = wf_tas_core::shortcut_cache::ProfileFamily::from_profile(cfg.profile);
                    for tp in &tiles {
                        if let Ok(graph) = wf_tas_core::shortcut_cache::load_shortcuts(&sc_dir, &tp.tile_id, fam) {
                            for sc in &graph.shortcuts {
                                planner.active_shortcuts.push(sc.to_world(tp));
                            }
                        }
                    }
                }
            }

            // Persist internal AgentState across live ticks (energy, charges, cooldowns).
            persisted_agent.pos = player;
            persisted_agent.vel = vel;
            persisted_agent.mode = current_mode;
            persisted_agent.grounded = grounded;
            persisted_agent.frame_energy = frame_energy;
            persisted_agent.buff_remaining_s = buff_remaining_s;
            persisted_agent.wall_hop_cd_s = (persisted_agent.wall_hop_cd_s - dt).max(0.0);
            persisted_agent.transference_cd_s = (persisted_agent.transference_cd_s - dt).max(0.0);
            persisted_agent.action_lock_s = (persisted_agent.action_lock_s - dt).max(0.0);
            if grounded {
                persisted_agent.air_jumps = 1;
                persisted_agent.air_roll_ok = true;
            }
            let sling_regen = if snap.in_operator { 12.0 } else { 25.0 };
            persisted_agent.sling_energy = (persisted_agent.sling_energy + sling_regen * dt).min(100.0);

            planner.mpc_cfg.interact_stop = interact_requested.then_some(goal_pos);

            let world_ref = TasWorldRef {
                geom: coll.as_deref(),
                clearance: clearance.as_deref(),
                nav: nav.as_deref(),
                dynamics: &dynamics,
                pits: &[],
            };

            // Update bounded EMA speed calibrator only during clean collision-free motion.
            let local_clr = TasPhysics::sample_clearance(player, &world_ref);
            let since_impulse_ms = last_impulse_at.elapsed().as_millis().min(u32::MAX as u128) as u32;
            let wall_contact = local_clr < 0.55;
            let expected_speed = cfg.profile.air_speed_m_s() * 0.6;
            planner.calibrator.update(cur_speed, expected_speed, local_clr, since_impulse_ms, wall_contact);

            let plan = planner.plan_step(&persisted_agent, goal_pos, &world_ref, cached_hpa.as_ref(), &tiles);

            // Update persistent charges/cooldowns from committed action.
            if plan.action.needs_camera_impulse() {
                last_impulse_at = Instant::now();
            }
            match plan.action {
                TasAction::DoubleJump { .. } | TasAction::BrakeDoubleJump => {
                    persisted_agent.air_jumps = persisted_agent.air_jumps.saturating_sub(1);
                }
                TasAction::AirRoll { .. } | TasAction::GlideRoll { .. } => {
                    persisted_agent.air_roll_ok = false;
                }
                TasAction::WallHop { .. } => {
                    persisted_agent.air_jumps = 1;
                    persisted_agent.air_roll_ok = true;
                    persisted_agent.wall_hop_cd_s = 0.25;
                }
                TasAction::VoidSling { .. } => {
                    persisted_agent.sling_energy = (persisted_agent.sling_energy - 25.0).max(0.0);
                }
                TasAction::TransferenceToggle => {
                    persisted_agent.transference_cd_s = 0.25;
                    persisted_agent.action_lock_s = 0.18;
                }
                _ => {}
            }

            // Track modeled speed-frame toggle/duration ability state across live ticks.
            if let TasAction::AbilityCast(slot) = plan.action {
                match (cfg.profile, slot) {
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

            // Desired world movement vector for ground WASD + camera restore.
            let move_dir = if plan.trajectory.len() >= 2 {
                let p1 = plan.trajectory[1];
                [p1[0] - player[0], p1[1] - player[1], p1[2] - player[2]]
            } else {
                [goal_pos[0] - player[0], goal_pos[1] - player[1], goal_pos[2] - player[2]]
            };

            // Mid-flight integrated combat evaluation.
            let in_wukong_cloud = cfg.profile == MovementProfile::WukongCloud
                && tracked_mode == MoveMode::Flight3D
                && buff_remaining_s > 0.0;
            let weapon_state = map_weapon_state(*LIVE_WEAPON.read().unwrap());
            let combat_dir = if cfg.combat_on && cfg.autofire {
                let candidates = collect_combat_candidates(&snap.objects, phase);
                let combat_eval = TasCombat::new(cfg.loadout);
                combat_eval.evaluate(&CombatEvalInput {
                    player_pos: player,
                    player_vel: vel,
                    move_dir,
                    mode: plan.mode,
                    in_wukong_cloud,
                    sight_geom: sight.as_deref(),
                    weapon: weapon_state,
                    candidates: &candidates,
                    allow_idle_reload: !plan.action.needs_camera_impulse(),
                })
            } else {
                CombatDirective::default()
            };

            let combat_target = match combat_dir.action {
                CombatAction::Shoot { aim_point, .. } | CombatAction::Melee { aim_point, .. } => {
                    Some(aim_point)
                }
                CombatAction::None => None,
            };

            let next_impulse_in_ms = if plan.action.needs_camera_impulse() { 0.0 } else { 180.0 };

            *DIRECTIVE.lock().unwrap() = PlannerDirective {
                active: true,
                action: Some(plan.action),
                move_dir,
                next_impulse_in_ms,
                combat: combat_dir,
                interact_gate: effective_interact_gate,
            };

            let arb = *ARBITER_TEL.read().unwrap();
            let snap_line = match arb.flick_state {
                FlickState::AimingTarget { target, .. } | FlickState::Firing { target, .. } => {
                    Some(([player[0], player[1] + 1.45, player[2]], target))
                }
                _ => None,
            };

            // Update telemetry & counters.
            let keys_wasd = {
                let mut t = TELEMETRY.write().unwrap();
                update_action_counters(&mut t.counters, prev_action_kind, plan.action);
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

            // Stream into WFS2 Run Replay.
            if let Some(rw) = replay_writer.as_mut() {
                let world_ver = rw.current_world_version();
                let route_ver = rw.current_route_version();
                let (route_snap, dec_frame) = build_replay_records(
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
                );
                let _ = rw.push_route(route_snap);
                let _ = rw.push_frame(dec_frame);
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
                    stuck: cur_speed < 0.5,
                    backtracking: false,
                    close_block: plan.min_clearance < 0.45,
                    aiming: arb.camera_owner == CameraOwner::CombatFreeFrame,
                    bj_clear: plan.min_clearance,
                    roll_clear: plan.min_clearance,
                    stop_dist: d3(player, goal_pos),
                    keys: keys_wasd,
                    action: plan.action.short_name().to_owned(),
                    phase: phase.to_owned(),
                    bj_reject: String::new(),
                    aim_reject: String::new(),
                    tile_id,
                    goal_angle_deg: 0.0,
                    leg_idx: 0,
                    ceil_ok: true,
                    arc_ok: plan.min_clearance > 0.05,
                    route_mode: format!("{:?}", plan.mode),
                    route_gen: planner.air_field_gen(),
                    cam_vel: 0.0,
                    cam_accel: 0.0,
                    dyn_obs_near: 0,
                });
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay::ReplayStore;

    #[test]
    fn wfs2_replay_round_trip_from_tas_plan() {
        let tmp = std::env::temp_dir().join(format!(
            "wf_tas_wfs2_test_{}_{}",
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
        let matrix = wf_tas_core::matrix_from_yaw_pitch(0.35, 0.20);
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
            "tile_abc123",
            Some([20.0, 1.0, 30.0]),
            WeaponSlot::Primary,
            &plan,
            &arb,
            Some([8.0, 1.5, 14.0]),
            Vec::new(),
        );

        writer.push_route(route).expect("push_route");
        writer.push_frame(frame).expect("push_frame");
        let dir = writer.dir().to_path_buf();
        writer.finish("test_ok").expect("finish");

        let loaded = ReplayStore::load(&dir).expect("ReplayStore::load");
        assert_eq!(loaded.meta.stop_reason, "test_ok");
        assert_eq!(loaded.routes.len(), 1);
        assert_eq!(loaded.routes[0].pts, plan.trajectory);
        assert_eq!(loaded.frames.len(), 1);
        let f = &loaded.frames[0];
        assert_eq!(f.action, format!("{:?}", plan.action));
        assert_eq!(f.maneuver_phase, format!("{:?}", plan.mode));
        assert_eq!(f.camera_owner, "MovementImpulse");
        assert_eq!(f.arc_probes.len(), 1);
        assert_eq!(f.arc_probes[0].points, plan.trajectory);
        assert!(f.arc_probes[0].clear);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}

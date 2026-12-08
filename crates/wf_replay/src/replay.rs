//! Самодостаточные архивы проходов бота (**Run Replay**), потоковая запись **Decision Frames**
//! и headless-контроллер воспроизведения `ReplaySession` (ADR-0009).
#![allow(dead_code)]

use crate::geometry::DynamicObstacle;
use crate::scene::SceneDump;
pub use wf_spatial::telemetry::{ArcProbe, InteractiveBarrier, InteractiveBarrierKind, ManeuverCandidate};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub const DEFAULT_MAX_RUNS: usize = 30;
pub const DEFAULT_MAX_ANOMALY_RUNS: usize = 20;
pub const DEFAULT_MAX_BYTES: u64 = 3 * 1024 * 1024 * 1024; // 3 GiB
const FRAMES_MAGIC: &[u8; 4] = b"WFR1";
const FLUSH_INTERVAL_MS: u64 = 1000;

/// Общие переключатели видимости слоёв 3D-геометрии уровня в `wf-replay` (ADR-0011).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayerVisibility {
    pub static_collision: bool,
    pub sight_geometry: bool,
    pub visual_static: bool,
    pub heightfield: bool,
    pub dynamic_obstacles: bool,
    pub clipping_overlay: bool,
}

impl Default for LayerVisibility {
    fn default() -> Self {
        Self {
            static_collision: true,
            sight_geometry: false,
            visual_static: false,
            heightfield: true,
            dynamic_obstacles: true,
            clipping_overlay: true,
        }
    }
}

impl LayerVisibility {
    /// Возвращает, включён ли указанный архитектурный слой геометрии уровня.
    #[inline]
    pub fn is_visible(&self, layer: wf_spatial::level_render::LayerKind) -> bool {
        use wf_spatial::level_render::LayerKind;
        match layer {
            LayerKind::StaticCollision => self.static_collision,
            LayerKind::SightGeometry => self.sight_geometry,
            LayerKind::VisualStatic => self.visual_static,
            LayerKind::HeightField => self.heightfield,
            LayerKind::DynamicObstacle => self.dynamic_obstacles,
        }
    }
}

/// Быстрый отпечаток списка `DynamicObstacle` (число + квантованные границы `lo`/`hi` до 5 см)
/// для инвалидации кэша клиренса маршрута и следа при движении дверей и барьеров.
pub fn dynamic_obstacles_fingerprint(dynamics: &[DynamicObstacle]) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    dynamics.len().hash(&mut h);
    for d in dynamics {
        for v in d.lo.iter().chain(&d.hi) {
            ((v * 20.0).round() as i32).hash(&mut h);
        }
    }
    h.finish()
}

/// Выбранная кликом форма уровня для отображения метаданных в инспекторе `wf-replay`.
#[derive(Clone, Copy, Debug)]
pub struct InspectedShape {
    pub meta: wf_spatial::level_render::ShapeMeta,
    pub clearance: Option<f32>,
    pub world_pos: [f32; 3],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DynamicTargetKind {
    CaptureTarget,
    Enemy,
    #[default]
    Npc,
    Objective,
    Destructible,
}

/// Динамическая цель в кадре `wf-replay` (`LotusNpcAvatar`, враги, цель захвата, активные маркеры).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DynamicTarget {
    pub pos: [f32; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<[f32; 3]>,
    pub kind: DynamicTargetKind,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RouteSnapshot {
    pub version: u32,
    pub generation: u64,
    pub mode: String,
    pub rebuild_reason: String,
    pub committed_prefix_len: usize,
    pub pts: Vec<[f32; 3]>,
    pub jumps: Vec<bool>,
    pub stop: Option<[f32; 3]>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DecisionFrame {
    pub idx: u32,
    pub t_ms: u32,
    pub ts_ms: u64,
    pub world_version: u32,
    pub route_version: u32,
    pub player: [f32; 3],
    pub vel: [f32; 3],
    pub eye: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub speed: f32,
    pub grounded: bool,
    pub keys: [bool; 5],
    pub action: String,
    pub phase: String,
    #[serde(default, alias = "tile_id")]
    pub sector_id: String,
    pub maneuver_phase: String,
    pub candidates: Vec<ManeuverCandidate>,
    pub camera_owner: String,
    pub camera_reason: String,
    pub cam_vel: f32,
    pub cam_accel: f32,
    pub combat_target: Option<[f32; 3]>,
    pub weapon_slot: String,
    pub active_barrier: Option<InteractiveBarrier>,
    pub arc_probes: Vec<ArcProbe>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dynamic_obstacles: Vec<DynamicObstacle>,
    /// True, если `dynamic_obstacles` на этом кадре изменились (дельта-кодирование потока).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dynamic_obstacles_delta: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dynamic_targets: Vec<DynamicTarget>,
    /// True, если `dynamic_targets` на этом кадре изменились (дельта-кодирование потока).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dynamic_targets_delta: bool,
    pub stuck: bool,
    pub backtracking: bool,
    pub close_block: bool,
    pub aiming: bool,
    pub ceil_ok: bool,
    pub arc_ok: bool,
    pub bj_clear: f32,
    pub roll_clear: f32,
    pub stop_dist: f32,
    pub goal_angle_deg: f32,
    pub leg_idx: usize,
    pub bj_reject: String,
    pub aim_reject: String,
    #[serde(default)]
    pub hud_waypoint: Option<crate::dev_proto::HudWaypointTelemetry>,
    #[serde(default)]
    pub mpc_ms: f32,
    #[serde(default)]
    pub eval_branches: usize,
    #[serde(default)]
    pub topology: String,
    #[serde(default)]
    pub active_worker: Option<wf_proto::workers::WorkerId>,
    #[serde(default)]
    pub input_lease: wf_proto::workers::InputLeaseOwner,
    #[serde(default)]
    pub guard_verdict: Option<String>,
    #[serde(default)]
    pub transition_state: wf_proto::workers::TransitionPhase,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
enum StreamRecord {
    Frame(DecisionFrame),
    Route(RouteSnapshot),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ReplayMeta {
    pub id: String,
    pub label: String,
    pub started_ms: u64,
    pub duration_s: f32,
    pub frames: usize,
    pub world_versions: u32,
    pub stop_reason: String,
    pub loadout: String,
    pub pinned: bool,
    pub finalized: bool,
    pub mission: String,
    pub gameplay_s: Option<f64>,
    pub git_rev: String,
    pub anomaly: bool,
    pub avg_speed: f32,
    pub stuck_s: f32,
    pub wall_hits: u32,
}

#[derive(Clone, Debug, Default)]
pub struct FinishContext {
    pub mission: Option<String>,
    pub gameplay_s: Option<f64>,
    pub git_rev: Option<String>,
    pub anomaly: Option<bool>,
    pub avg_speed: f32,
    pub stuck_s: f32,
    pub wall_hits: u32,
}

/// Returns true if a run should be auto-protected in the anomaly rotation pool (ADR-0015).
pub fn is_anomaly_run(stop_reason: &str, phases: &[&str]) -> bool {
    let bad_stop = matches!(
        stop_reason,
        "timeout"
            | "stuck_timeout"
            | "planner_panic"
            | "mission_failed"
            | "detached"
            | "snapshot_lost"
            | "crashed/incomplete"
    );
    let saw_capture = phases.iter().any(|p| p.contains("Захват"));
    let switched_exterm = saw_capture && phases.iter().any(|p| p.contains("Зачистка"));
    bad_stop || switched_exterm
}

/// Best-effort short git commit hash cached once per process.
pub fn current_git_rev() -> String {
    static REV: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    REV.get_or_init(|| {
        std::process::Command::new("git")
            .args(["rev-parse", "--short=8", "HEAD"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .unwrap_or_default()
    })
    .clone()
}

#[derive(Clone, Debug)]
pub struct ReplayEntry {
    pub meta: ReplayMeta,
    pub path: PathBuf,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineEvent {
    pub frame_idx: usize,
    pub t_ms: u32,
    pub kind: String,
    pub detail: String,
}





pub struct LoadedReplay {
    pub meta: ReplayMeta,
    pub path: PathBuf,
    pub worlds: Vec<SceneDump>,
    pub routes: Vec<RouteSnapshot>,
    pub frames: Vec<DecisionFrame>,
    pub events: Vec<TimelineEvent>,
}

pub fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Форматирует Unix-время (мс) в компактный UTC `HH:MM:SS` для списка прогонов.
pub fn format_utc_hms(unix_ms: u64) -> String {
    let secs = (unix_ms / 1000) % 86_400;
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    format!("{h:02}:{m:02}:{s:02}Z")
}

/// Извлекает `(yaw, pitch)` из view-projection матрицы игры (строка `w` клип-пространства).
pub fn yaw_pitch_from_matrix(m: &[f32; 16]) -> (f32, f32) {
    let f = [m[3], m[7], m[11]];
    let len = (f[0] * f[0] + f[1] * f[1] + f[2] * f[2]).sqrt();
    if !len.is_finite() || len < 1e-6 {
        return (0.0, 0.0);
    }
    (f[0].atan2(f[2]), (f[1] / len).clamp(-1.0, 1.0).asin())
}

fn dyn_obs_fingerprint(obs: &[DynamicObstacle]) -> Vec<([i32; 3], [i32; 3], u8)> {
    obs.iter()
        .map(|o| {
            let q = |v: [f32; 3]| [(v[0] * 20.0).round() as i32, (v[1] * 20.0).round() as i32, (v[2] * 20.0).round() as i32];
            (q(o.lo), q(o.hi), o.kind as u8)
        })
        .collect()
}

fn dyn_targets_fingerprint(targets: &[DynamicTarget]) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    targets.len().hash(&mut h);
    for t in targets {
        for v in t.pos {
            ((v * 20.0).round() as i32).hash(&mut h);
        }
        t.kind.hash(&mut h);
        t.name.hash(&mut h);
    }
    h.finish()
}

/// Корень локальных данных по переданным значениям окружения: `LOCALAPPDATA`, иначе
/// `XDG_DATA_HOME` (только абсолютный путь), иначе `$HOME/.local/share`, иначе temp dir.
pub fn local_data_root_from_env(
    local_appdata: Option<std::ffi::OsString>,
    xdg_data_home: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> PathBuf {
    if let Some(p) = local_appdata {
        return PathBuf::from(p);
    }
    if let Some(p) = xdg_data_home.map(PathBuf::from).filter(|p| p.is_absolute()) {
        return p;
    }
    if let Some(p) = home.filter(|h| !h.is_empty()) {
        return PathBuf::from(p).join(".local").join("share");
    }
    std::env::temp_dir()
}

pub fn local_data_root() -> PathBuf {
    local_data_root_from_env(
        std::env::var_os("LOCALAPPDATA"),
        std::env::var_os("XDG_DATA_HOME"),
        std::env::var_os("HOME"),
    )
}

pub fn replays_root() -> PathBuf {
    local_data_root().join("warframe-overlay").join("replays")
}

pub fn world_file_name(version: u32) -> String {
    if version == 0 {
        "world.wfs".to_owned()
    } else {
        format!("world_v{version}.wfs")
    }
}

pub struct ReplayWriter {
    dir: PathBuf,
    store_root: PathBuf,
    meta: ReplayMeta,
    frames_out: BufWriter<File>,
    last_flush: Instant,
    next_world_version: u32,
    next_route_version: u32,
    next_frame_idx: u32,
    last_t_ms: u32,
    last_dyn_fp: Option<Vec<([i32; 3], [i32; 3], u8)>>,
    last_targets_fp: Option<u64>,
}

impl ReplayWriter {
    pub fn create(store_root: &Path, id: &str, label: &str, loadout: &str) -> Result<Self, String> {
        let dir = store_root.join(id);
        fs::create_dir_all(&dir).map_err(|e| format!("mkdir {}: {e}", dir.display()))?;
        let meta = ReplayMeta {
            id: id.to_owned(),
            label: label.to_owned(),
            started_ms: now_unix_ms(),
            duration_s: 0.0,
            frames: 0,
            world_versions: 0,
            stop_reason: "running".to_owned(),
            loadout: loadout.to_owned(),
            pinned: false,
            finalized: false,
            ..Default::default()
        };
        write_meta(&dir, &meta)?;
        let frames_path = dir.join("frames.bin");
        let mut f = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&frames_path)
            .map_err(|e| format!("open {}: {e}", frames_path.display()))?;
        f.write_all(FRAMES_MAGIC)
            .map_err(|e| format!("write magic: {e}"))?;
        f.flush().map_err(|e| format!("flush magic: {e}"))?;
        Ok(Self {
            dir,
            store_root: store_root.to_path_buf(),
            meta,
            frames_out: BufWriter::new(f),
            last_flush: Instant::now(),
            next_world_version: 0,
            next_route_version: 0,
            next_frame_idx: 0,
            last_t_ms: 0,
            last_dyn_fp: None,
            last_targets_fp: None,
        })
    }

    pub fn id(&self) -> &str {
        &self.meta.id
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn current_world_version(&self) -> u32 {
        self.next_world_version.saturating_sub(1)
    }

    pub fn current_route_version(&self) -> u32 {
        self.next_route_version.saturating_sub(1)
    }

    pub fn write_world(&mut self, dump: &SceneDump) -> Result<u32, String> {
        let ver = self.next_world_version;
        let path = self.dir.join(world_file_name(ver));
        dump.save(&path)?;
        self.next_world_version += 1;
        self.meta.world_versions = self.next_world_version;
        let _ = write_meta(&self.dir, &self.meta);
        Ok(ver)
    }

    pub fn push_route(&mut self, mut route: RouteSnapshot) -> Result<u32, String> {
        let ver = self.next_route_version;
        route.version = ver;
        self.next_route_version += 1;
        self.append_record(&StreamRecord::Route(route))?;
        Ok(ver)
    }

    pub fn push_frame(&mut self, mut frame: DecisionFrame) -> Result<u32, String> {
        let idx = self.next_frame_idx;
        frame.idx = idx;
        self.last_t_ms = self.last_t_ms.max(frame.t_ms);
        self.next_frame_idx += 1;
        // Дельта-кодирование Dynamic Obstacles: пишем список только при изменении набора/координат.
        let fp = dyn_obs_fingerprint(&frame.dynamic_obstacles);
        if self.last_dyn_fp.as_ref() == Some(&fp) {
            frame.dynamic_obstacles.clear();
            frame.dynamic_obstacles_delta = false;
        } else {
            self.last_dyn_fp = Some(fp);
            frame.dynamic_obstacles_delta = true;
        }
        // Дельта-кодирование динамических целей (NPC, враги, активные маркеры).
        let tfp = dyn_targets_fingerprint(&frame.dynamic_targets);
        if self.last_targets_fp == Some(tfp) {
            frame.dynamic_targets.clear();
            frame.dynamic_targets_delta = false;
        } else {
            self.last_targets_fp = Some(tfp);
            frame.dynamic_targets_delta = true;
        }
        self.append_record(&StreamRecord::Frame(frame))?;
        Ok(idx)
    }

    fn append_record(&mut self, rec: &StreamRecord) -> Result<(), String> {
        let payload = serde_json::to_vec(rec).map_err(|e| format!("serialize record: {e}"))?;
        let len = payload.len() as u32;
        self.frames_out
            .write_all(&len.to_le_bytes())
            .and_then(|_| self.frames_out.write_all(&payload))
            .map_err(|e| format!("append record: {e}"))?;
        if self.last_flush.elapsed().as_millis() as u64 >= FLUSH_INTERVAL_MS {
            self.flush()?;
        }
        Ok(())
    }

    pub fn flush(&mut self) -> Result<(), String> {
        self.frames_out
            .flush()
            .map_err(|e| format!("flush frames: {e}"))?;
        self.last_flush = Instant::now();
        Ok(())
    }

    pub fn finish(self, stop_reason: &str) -> Result<ReplayMeta, String> {
        self.finish_with(stop_reason, FinishContext::default())
    }

    pub fn finish_with(mut self, stop_reason: &str, ctx: FinishContext) -> Result<ReplayMeta, String> {
        self.flush()?;
        self.meta.frames = self.next_frame_idx as usize;
        self.meta.duration_s = self.last_t_ms as f32 / 1000.0;
        self.meta.world_versions = self.next_world_version;
        self.meta.stop_reason = stop_reason.to_owned();
        if let Some(m) = ctx.mission {
            self.meta.mission = m;
        }
        if ctx.gameplay_s.is_some() {
            self.meta.gameplay_s = ctx.gameplay_s;
        }
        self.meta.git_rev = ctx.git_rev.unwrap_or_else(current_git_rev);
        self.meta.anomaly = ctx.anomaly.unwrap_or_else(|| is_anomaly_run(stop_reason, &[]));
        self.meta.avg_speed = ctx.avg_speed;
        self.meta.stuck_s = ctx.stuck_s;
        self.meta.wall_hits = ctx.wall_hits;
        self.meta.finalized = true;
        write_meta(&self.dir, &self.meta)?;
        let store = ReplayStore::new(&self.store_root);
        let _ = store.rotate_pools(DEFAULT_MAX_RUNS, DEFAULT_MAX_ANOMALY_RUNS, DEFAULT_MAX_BYTES);
        Ok(self.meta)
    }
}

fn write_meta(dir: &Path, meta: &ReplayMeta) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(meta).map_err(|e| format!("serialize meta: {e}"))?;
    let path = dir.join("meta.json");
    fs::write(&path, bytes).map_err(|e| format!("write {}: {e}", path.display()))
}

fn dir_size_bytes(path: &Path) -> u64 {
    let Ok(rd) = fs::read_dir(path) else { return 0 };
    let mut total = 0u64;
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            total = total.saturating_add(dir_size_bytes(&p));
        } else if let Ok(md) = entry.metadata() {
            total = total.saturating_add(md.len());
        }
    }
    total
}

fn read_frames_stream(path: &Path) -> Result<(Vec<DecisionFrame>, Vec<RouteSnapshot>), String> {
    let mut f = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes)
        .map_err(|e| format!("read {}: {e}", path.display()))?;
    if bytes.len() < 4 || &bytes[0..4] != FRAMES_MAGIC {
        return Err(format!("invalid frames magic in {}", path.display()));
    }
    let mut off = 4usize;
    let mut frames = Vec::new();
    let mut routes = Vec::new();
    let mut stream_route_at_frame: Vec<u32> = Vec::new();
    let mut active_dyn: Vec<DynamicObstacle> = Vec::new();
    let mut active_targets: Vec<DynamicTarget> = Vec::new();
    while off + 4 <= bytes.len() {
        let len = u32::from_le_bytes(bytes[off..off + 4].try_into().unwrap()) as usize;
        off += 4;
        // Обрезанный хвост после краша: останавливаемся на последнем валидном кадре.
        if off + len > bytes.len() {
            break;
        }
        let Ok(rec) = serde_json::from_slice::<StreamRecord>(&bytes[off..off + len]) else {
            break;
        };
        off += len;
        match rec {
            StreamRecord::Frame(mut fr) => {
                if fr.dynamic_obstacles_delta || !fr.dynamic_obstacles.is_empty() {
                    active_dyn = fr.dynamic_obstacles.clone();
                } else if !active_dyn.is_empty() {
                    fr.dynamic_obstacles = active_dyn.clone();
                }
                if fr.dynamic_targets_delta || !fr.dynamic_targets.is_empty() {
                    active_targets = fr.dynamic_targets.clone();
                } else if !active_targets.is_empty() {
                    fr.dynamic_targets = active_targets.clone();
                }
                stream_route_at_frame.push(routes.len().saturating_sub(1) as u32);
                frames.push(fr);
            }
            StreamRecord::Route(rt) => routes.push(rt),
        }
    }
    // Recover legacy replays recorded before `push_route` counter fix where every frame had route_version 0/1.
    if routes.len() > 2 && frames.iter().all(|f| f.route_version <= 1) {
        for (fr, &rv) in frames.iter_mut().zip(&stream_route_at_frame) {
            fr.route_version = rv;
        }
    }
    Ok((frames, routes))
}

pub fn extract_events(frames: &[DecisionFrame], routes: &[RouteSnapshot]) -> Vec<TimelineEvent> {
    let mut events = Vec::new();
    let mut prev_route_ver: Option<u32> = None;
    let mut prev_tile = String::new();
    let mut prev_stuck = false;
    let mut prev_close = false;
    let mut prev_incident = false;
    for (i, f) in frames.iter().enumerate() {
        if prev_route_ver.is_some_and(|v| v != f.route_version) {
            let reason = routes
                .get(f.route_version as usize)
                .map(|r| r.rebuild_reason.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("rebuilt");
            events.push(TimelineEvent {
                frame_idx: i,
                t_ms: f.t_ms,
                kind: "route_rebuild".into(),
                detail: format!("route v{}: {reason}", f.route_version),
            });
        }
        prev_route_ver = Some(f.route_version);
        if !f.sector_id.is_empty() && !prev_tile.is_empty() && f.sector_id != prev_tile {
            events.push(TimelineEvent {
                frame_idx: i,
                t_ms: f.t_ms,
                kind: "sector_change".into(),
                detail: f.sector_id.clone(),
            });
        }
        if !f.sector_id.is_empty() {
            prev_tile = f.sector_id.clone();
        }
        if f.stuck && !prev_stuck {
            events.push(TimelineEvent {
                frame_idx: i,
                t_ms: f.t_ms,
                kind: "stuck".into(),
                detail: f.action.clone(),
            });
        }
        prev_stuck = f.stuck;
        if f.close_block && !prev_close {
            events.push(TimelineEvent {
                frame_idx: i,
                t_ms: f.t_ms,
                kind: "close_block".into(),
                detail: f.action.clone(),
            });
        }
        prev_close = f.close_block;
        let is_incident = f.backtracking
            || f.action.contains("Запретная зона")
            || f.action.contains("Оживление")
            || f.action.contains("Дверь заперта");
        if is_incident && !prev_incident {
            events.push(TimelineEvent {
                frame_idx: i,
                t_ms: f.t_ms,
                kind: "incident".into(),
                detail: f.action.clone(),
            });
        }
        prev_incident = is_incident;
    }
    events
}

#[derive(Deserialize)]
struct IncidentLine {
    #[serde(default)]
    t_ms: u32,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    detail: String,
    #[serde(default)]
    player: [f32; 3],
}

/// Reads structured incidents from `<run_dir>/incidents.jsonl` if present.
pub fn load_incidents(dir: &Path) -> Vec<crate::async_writer::IncidentRecord> {
    let path = dir.join("incidents.jsonl");
    let Ok(raw) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    raw.lines()
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| serde_json::from_str::<IncidentLine>(line).ok())
        .map(|rec| crate::async_writer::IncidentRecord {
            kind: rec.kind,
            detail: rec.detail,
            t_ms: rec.t_ms,
            player: rec.player,
            scene: None,
        })
        .collect()
}

/// Merges derived frame/route timeline events with recorded `incidents.jsonl` records in chronological order.
pub fn merge_timeline_and_incidents(
    frames: &[DecisionFrame],
    routes: &[RouteSnapshot],
    incidents: &[crate::async_writer::IncidentRecord],
) -> Vec<TimelineEvent> {
    let mut events = extract_events(frames, routes);
    for inc in incidents {
        let frame_idx = if frames.is_empty() {
            0
        } else {
            let pos = frames.partition_point(|f| f.t_ms < inc.t_ms);
            pos.min(frames.len() - 1)
        };
        let kind = if inc.kind.is_empty() {
            "incident".to_owned()
        } else if inc.kind.starts_with("incident") {
            inc.kind.clone()
        } else {
            format!("incident:{}", inc.kind)
        };
        let detail = if inc.detail.is_empty() {
            format!(
                "pos=({:.1},{:.1},{:.1})",
                inc.player[0], inc.player[1], inc.player[2]
            )
        } else {
            format!(
                "{} @({:.1},{:.1},{:.1})",
                inc.detail, inc.player[0], inc.player[1], inc.player[2]
            )
        };
        events.push(TimelineEvent {
            frame_idx,
            t_ms: inc.t_ms,
            kind,
            detail,
        });
    }
    events.sort_by_key(|e| (e.t_ms, e.frame_idx));
    events
}

fn recover_unfinalized_meta(frames: &[DecisionFrame], world_versions: Option<u32>, meta: &mut ReplayMeta) {
    if meta.finalized {
        return;
    }
    meta.frames = frames.len();
    meta.duration_s = frames.last().map_or(0.0, |f| f.t_ms as f32 / 1000.0);
    if let Some(wv) = world_versions {
        meta.world_versions = wv;
    }
    if meta.stop_reason.is_empty() || meta.stop_reason == "running" {
        meta.stop_reason = "crashed/incomplete".into();
    }
}

pub struct ReplayStore {
    root: PathBuf,
}

impl ReplayStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn default_store() -> Self {
        Self::new(replays_root())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn list(&self) -> Vec<ReplayEntry> {
        let Ok(rd) = fs::read_dir(&self.root) else {
            return Vec::new();
        };
        let mut entries = Vec::new();
        for item in rd.flatten() {
            let p = item.path();
            if !p.is_dir() {
                continue;
            }
            let meta_path = p.join("meta.json");
            let mut meta: ReplayMeta = fs::read_to_string(&meta_path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_else(|| ReplayMeta {
                    id: p.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                    stop_reason: "unfinalized".into(),
                    ..Default::default()
                });
            if !meta.finalized {
                if let Ok((frames, _)) = read_frames_stream(&p.join("frames.bin")) {
                    recover_unfinalized_meta(&frames, None, &mut meta);
                }
            }
            entries.push(ReplayEntry {
                size_bytes: dir_size_bytes(&p),
                meta,
                path: p,
            });
        }
        entries.sort_by(|a, b| {
            b.meta
                .started_ms
                .cmp(&a.meta.started_ms)
                .then_with(|| b.meta.id.cmp(&a.meta.id))
        });
        entries
    }

    pub fn set_pinned(&self, run_id: &str, pinned: bool) -> Result<(), String> {
        let dir = self.root.join(run_id);
        let meta_path = dir.join("meta.json");
        let raw = fs::read_to_string(&meta_path)
            .map_err(|e| format!("read {}: {e}", meta_path.display()))?;
        let mut meta: ReplayMeta =
            serde_json::from_str(&raw).map_err(|e| format!("parse meta: {e}"))?;
        meta.pinned = pinned;
        write_meta(&dir, &meta)
    }

    pub fn update_meta(&self, run_id: &str, f: impl FnOnce(&mut ReplayMeta)) -> Result<ReplayMeta, String> {
        let dir = self.root.join(run_id);
        let meta_path = dir.join("meta.json");
        let raw = fs::read_to_string(&meta_path)
            .map_err(|e| format!("read {}: {e}", meta_path.display()))?;
        let mut meta: ReplayMeta =
            serde_json::from_str(&raw).map_err(|e| format!("parse meta: {e}"))?;
        f(&mut meta);
        write_meta(&dir, &meta)?;
        Ok(meta)
    }

    /// Удаляет старейшие незапиненные прогоны сверх `max_runs` или `max_bytes`.
    pub fn rotate(&self, max_runs: usize, max_bytes: u64) -> Result<usize, String> {
        self.rotate_pools(max_runs, 0, max_bytes)
    }

    /// Двухпульная ротация (ADR-0015): отдельно `max_normal` обычных и `max_anomaly` аномальных прогонов,
    /// плюс общий потолок `max_bytes` (пропуская `pinned`).
    pub fn rotate_pools(&self, max_normal: usize, max_anomaly: usize, max_bytes: u64) -> Result<usize, String> {
        let mut entries = self.list(); // newest first
        let mut total_bytes: u64 = entries.iter().map(|e| e.size_bytes).sum();
        let mut removed = 0usize;

        let mut remove_at = |entries: &mut Vec<ReplayEntry>, pos: usize, total: &mut u64| {
            let victim = entries.remove(pos);
            *total = total.saturating_sub(victim.size_bytes);
            if fs::remove_dir_all(&victim.path).is_ok() {
                removed += 1;
            }
        };

        // 1. Trim normal pool above `max_normal`.
        loop {
            let normal_cnt = entries.iter().filter(|e| !e.meta.anomaly).count();
            if normal_cnt <= max_normal {
                break;
            }
            let Some(pos) = entries.iter().rposition(|e| !e.meta.pinned && !e.meta.anomaly) else {
                break;
            };
            remove_at(&mut entries, pos, &mut total_bytes);
        }

        // 2. Trim anomaly pool above `max_anomaly`.
        if max_anomaly > 0 {
            loop {
                let anom_cnt = entries.iter().filter(|e| e.meta.anomaly).count();
                if anom_cnt <= max_anomaly {
                    break;
                }
                let Some(pos) = entries.iter().rposition(|e| !e.meta.pinned && e.meta.anomaly) else {
                    break;
                };
                remove_at(&mut entries, pos, &mut total_bytes);
            }
        }

        // 3. Enforce total byte cap (evict oldest normal first, then oldest anomaly; never pinned).
        while total_bytes > max_bytes {
            let pos = entries
                .iter()
                .rposition(|e| !e.meta.pinned && !e.meta.anomaly)
                .or_else(|| entries.iter().rposition(|e| !e.meta.pinned));
            let Some(pos) = pos else {
                break;
            };
            remove_at(&mut entries, pos, &mut total_bytes);
        }
        Ok(removed)
    }

    pub fn resolve_target(&self, arg: Option<&str>) -> Result<PathBuf, String> {
        match arg {
            None | Some("last") => self
                .list()
                .into_iter()
                .next()
                .map(|e| e.path)
                .ok_or_else(|| format!("no Run Replays found in {}", self.root.display())),
            Some(s) => {
                let direct = PathBuf::from(s);
                if direct.exists() {
                    return Ok(direct);
                }
                let by_id = self.root.join(s);
                if by_id.exists() {
                    return Ok(by_id);
                }
                Err(format!("replay or scene not found: '{s}'"))
            }
        }
    }

    

    

    

    pub fn load(path: &Path) -> Result<LoadedReplay, String> {
        if !path.is_dir() {
            return Err(format!(
                "replay path must be a run directory (legacy .wfscene files are unsupported): {}",
                path.display()
            ));
        }
        let meta_path = path.join("meta.json");
        let mut meta: ReplayMeta = fs::read_to_string(&meta_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| ReplayMeta {
                id: path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                ..Default::default()
            });
        let mut worlds = Vec::new();
        for ver in 0..256u32 {
            let wp = path.join(world_file_name(ver));
            if !wp.exists() {
                break;
            }
            worlds.push(SceneDump::load(&wp)?);
        }
        let frames_path = path.join("frames.bin");
        let (frames, routes) = if frames_path.exists() {
            read_frames_stream(&frames_path)?
        } else {
            (Vec::new(), Vec::new())
        };
        recover_unfinalized_meta(&frames, Some(worlds.len() as u32), &mut meta);
        let incidents = load_incidents(path);
        let events = merge_timeline_and_incidents(&frames, &routes, &incidents);
        Ok(LoadedReplay {
            meta,
            path: path.to_path_buf(),
            worlds,
            routes,
            frames,
            events,
        })
    }
}

/// Единые переключатели слоёв для 3D-вьюпорта `wf-replay`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SharedLayers {
    pub route: bool,
    pub trail: bool,
    pub deviation: bool,
    pub dynamic_obstacles: bool,
    pub dynamic_targets: bool,
    pub interactive_barriers: bool,
    pub arc_probes: bool,
}

impl Default for SharedLayers {
    fn default() -> Self {
        Self {
            route: true,
            trail: true,
            deviation: true,
            dynamic_obstacles: true,
            dynamic_targets: true,
            interactive_barriers: true,
            arc_probes: true,
        }
    }
}

/// Возвращает ближайшую точку на полилинии `route.pts` к позиции `player` и горизонтальное (XZ) отклонение в метрах.
pub fn nearest_point_on_route(player: [f32; 3], route: &RouteSnapshot) -> Option<([f32; 3], f32)> {
    if route.pts.is_empty() {
        return None;
    }
    if route.pts.len() == 1 {
        let p = route.pts[0];
        return Some((p, (player[0] - p[0]).hypot(player[2] - p[2])));
    }
    let mut best_pt = route.pts[0];
    let mut best_d2 = f32::INFINITY;
    for w in route.pts.windows(2) {
        let a = w[0];
        let b = w[1];
        let dx = b[0] - a[0];
        let dz = b[2] - a[2];
        let len2 = dx * dx + dz * dz;
        let t = if len2 > 1e-6 {
            (((player[0] - a[0]) * dx + (player[2] - a[2]) * dz) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let cx = a[0] + dx * t;
        let cy = a[1] + (b[1] - a[1]) * t;
        let cz = a[2] + dz * t;
        let d2 = (player[0] - cx).powi(2) + (player[2] - cz).powi(2);
        if d2 < best_d2 {
            best_d2 = d2;
            best_pt = [cx, cy, cz];
        }
    }
    Some((best_pt, best_d2.sqrt()))
}

pub struct ReplaySession {
    pub replay: LoadedReplay,
    pub cursor: usize,
    pub playing: bool,
    pub speed: f32,
    accum_ms: f32,
}

impl ReplaySession {
    pub fn new(replay: LoadedReplay) -> Self {
        Self {
            replay,
            cursor: 0,
            playing: false,
            speed: 1.0,
            accum_ms: 0.0,
        }
    }

    pub fn frame_count(&self) -> usize {
        self.replay.frames.len()
    }

    pub fn current_frame(&self) -> Option<&DecisionFrame> {
        self.replay.frames.get(self.cursor)
    }

    pub fn current_world(&self) -> Option<&SceneDump> {
        let ver = self.current_frame().map_or(0, |f| f.world_version) as usize;
        self.replay
            .worlds
            .get(ver)
            .or_else(|| self.replay.worlds.first())
    }

    pub fn current_route(&self) -> Option<&RouteSnapshot> {
        let ver = self.current_frame().map_or(0, |f| f.route_version) as usize;
        self.replay
            .routes
            .get(ver)
            .or_else(|| self.replay.routes.last())
    }

    pub fn seek_frame(&mut self, idx: usize) {
        if self.replay.frames.is_empty() {
            self.cursor = 0;
        } else {
            self.cursor = idx.min(self.replay.frames.len() - 1);
        }
        self.accum_ms = 0.0;
    }

    pub fn step(&mut self, delta: isize) {
        if self.replay.frames.is_empty() {
            return;
        }
        let next = (self.cursor as isize + delta).clamp(0, self.replay.frames.len() as isize - 1);
        self.cursor = next as usize;
        self.accum_ms = 0.0;
    }

    pub fn seek_time_ms(&mut self, t_ms: u32) {
        if self.replay.frames.is_empty() {
            return;
        }
        let idx = self
            .replay
            .frames
            .partition_point(|f| f.t_ms < t_ms)
            .min(self.replay.frames.len() - 1);
        self.seek_frame(idx);
    }

    pub fn advance(&mut self, dt_s: f32) {
        if !self.playing || self.replay.frames.len() < 2 {
            return;
        }
        let cur_t = self.replay.frames[self.cursor].t_ms as f32;
        self.accum_ms += dt_s.max(0.0) * 1000.0 * self.speed.clamp(0.1, 4.0);
        let target_t = cur_t + self.accum_ms;
        let mut next = self.cursor;
        while next + 1 < self.replay.frames.len()
            && (self.replay.frames[next + 1].t_ms as f32) <= target_t
        {
            next += 1;
        }
        if next > self.cursor {
            let advanced_ms = (self.replay.frames[next].t_ms as f32) - cur_t;
            self.accum_ms = (self.accum_ms - advanced_ms).max(0.0);
            self.cursor = next;
        }
        if self.cursor + 1 >= self.replay.frames.len() {
            self.playing = false;
        }
    }

    /// Ищет ближайший по XZ `DecisionFrame` в пределах `max_dist` м и перематывает к нему.
    pub fn seek_nearest_2d(&mut self, x: f32, z: f32, max_dist: f32) -> Option<usize> {
        let mut best: Option<(usize, f32)> = None;
        for (i, f) in self.replay.frames.iter().enumerate() {
            let d = (f.player[0] - x).hypot(f.player[2] - z);
            if d <= max_dist && best.is_none_or(|(_, bd)| d < bd) {
                best = Some((i, d));
            }
        }
        if let Some((idx, _)) = best {
            self.seek_frame(idx);
            Some(idx)
        } else {
            None
        }
    }
}

// ── Offline & Shared Stall Hotspot / Replay Analytics (ADR-0015) ────────────────────────────────

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ReplayHotspot {
    pub idx: usize,
    pub t_start_s: f32,
    pub t_end_s: f32,
    pub ts_start_ms: u64,
    pub ts_end_ms: u64,
    pub lost_s: f32,
    #[serde(default, alias = "tile_id")]
    pub sector_id: String,
    pub pos: [f32; 3],
    pub phase: String,
    pub dominant_reason: String,
    pub top_action: String,
    pub top_reject: String,
    #[serde(default)]
    pub root_cause: crate::root_cause::RootCauseEvidence,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ReplayPhaseStats {
    pub phase: String,
    pub duration_s: f32,
    pub distance_m: f32,
    pub avg_speed: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ReplaySectorStats {
    #[serde(default, alias = "tile_id")]
    pub sector_id: String,
    pub duration_s: f32,
    pub distance_m: f32,
    pub avg_speed: f32,
    pub lost_s: f32,
    pub hotspot_count: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ReplaySummaryReport {
    pub duration_s: f32,
    pub frames: usize,
    pub routes: usize,
    pub fps: f32,
    pub distance_m: f32,
    pub avg_speed: f32,
    pub net_speed: f32,
    pub slow_s: f32,
    pub kneel_s: f32,
    pub stuck_s: f32,
    pub attach_gaps: usize,
    pub max_dt_ms: u32,
    pub wall_hits: u32,
    #[serde(default)]
    pub airborne_pct: f32,
    #[serde(default)]
    pub clearance_min: Option<f32>,
    #[serde(default)]
    pub clearance_p5: Option<f32>,
    #[serde(default)]
    pub clearance_p50: Option<f32>,
    #[serde(default)]
    pub cam_vel_p50: f32,
    pub cam_vel_p95: f32,
    #[serde(default)]
    pub cam_accel_p50: f32,
    pub cam_accel_p95: f32,
    pub cam_accel_max: f32,
    #[serde(default)]
    pub route_rebuilds: usize,
    #[serde(default)]
    pub rebuild_reasons: Vec<(String, usize)>,
    #[serde(default)]
    pub locomotion_modes: Vec<(String, usize)>,
    #[serde(default)]
    pub hud_wp_valid_pct: Option<f32>,
    #[serde(default)]
    pub incidents_count: usize,
    #[serde(default)]
    pub root_causes: Vec<(String, usize)>,
    #[serde(default)]
    pub geometry: Option<crate::geometry_audit::GeometryAuditReport>,
    pub phases: Vec<ReplayPhaseStats>,
    #[serde(default, alias = "tiles")]
    pub sectors: Vec<ReplaySectorStats>,
    pub hotspots: Vec<ReplayHotspot>,
    pub actions: Vec<(String, usize)>,
    pub top_rejects: Vec<(String, usize)>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SectorLossRank {
    #[serde(default, alias = "tile_id")]
    pub sector_id: String,
    pub total_lost_s: f32,
    pub runs_affected: usize,
    pub hotspot_count: usize,
    pub dominant_reason: String,
    pub sample_run_id: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BatchReport {
    pub runs_analyzed: usize,
    pub completed: usize,
    pub anomalies: usize,
    pub avg_duration_s: f32,
    pub avg_speed: f32,
    pub total_lost_s: f32,
    pub total_attach_gaps: usize,
    #[serde(default, alias = "worst_tiles")]
    pub worst_sectors: Vec<SectorLossRank>,
    pub stop_reasons: Vec<(String, usize)>,
    #[serde(default)]
    pub root_causes: Vec<(String, usize)>,
    #[serde(default)]
    pub geometry_runs: usize,
    #[serde(default)]
    pub total_wall_clips: usize,
}

/// Strips float arguments from debug-formatted actions (`"Sprint { dir: [...] }"` -> `"Sprint"`).
pub fn normalize_action_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "None".to_owned();
    }
    trimmed
        .split([' ', '{', '('])
        .next()
        .unwrap_or(trimmed)
        .to_owned()
}

fn is_legit_pause_phase(phase: &str) -> bool {
    phase.contains("захватить [X]") || phase.contains("Катсцена") || phase.contains("cutscene")
}

fn pct_sorted(vals: &mut [f32], p: f32) -> f32 {
    if vals.is_empty() {
        return 0.0;
    }
    vals.sort_by(|a, b| a.total_cmp(b));
    let idx = ((vals.len() - 1) as f32 * p).round() as usize;
    vals[idx.min(vals.len() - 1)]
}

fn d3_pos(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// Deterministic 32 m quantized 3D XZ sector label (`sec_X_Z`) used when `tile_id` is absent.
pub fn sector_id_for_pos(pos: [f32; 3]) -> String {
    format!(
        "sec_{}_{}",
        (pos[0] / 32.0).floor() as i32,
        (pos[2] / 32.0).floor() as i32
    )
}

/// Canonical Stall Hotspot & telemetry analysis shared by `wf-dev replay` and live `TraceReport` (ADR-0015).
pub fn analyze_frames(frames: &[DecisionFrame], routes: &[RouteSnapshot]) -> ReplaySummaryReport {
    analyze_frames_with_geometry(frames, routes, None)
}

/// Canonical Stall Hotspot, 3D telemetry, and optional `WFS3` geometry root-cause analysis.
pub fn analyze_frames_with_geometry(
    frames: &[DecisionFrame],
    routes: &[RouteSnapshot],
    geo: Option<&crate::geometry_audit::GeometryAuditReport>,
) -> ReplaySummaryReport {
    use std::collections::{BTreeMap, HashMap};

    if frames.is_empty() {
        return ReplaySummaryReport {
            geometry: geo.cloned(),
            ..Default::default()
        };
    }
    let t0 = frames[0].t_ms;
    let t1 = frames[frames.len() - 1].t_ms;
    let duration_s = t1.saturating_sub(t0) as f32 / 1000.0;
    let fps = if duration_s > 0.05 { frames.len() as f32 / duration_s } else { 0.0 };

    let mut distance_m = 0.0f32;
    let mut slow_s = 0.0f32;
    let mut kneel_s = 0.0f32;
    let mut attach_gaps = 0usize;
    let mut max_dt_ms = 0u32;
    let mut wall_hits = 0u32;
    let mut prev_wall_hit = false;
    let mut airborne_n = 0usize;
    let mut route_rebuilds = 0usize;
    let mut hud_wp_total = 0usize;
    let mut hud_wp_valid = 0usize;

    let mut phases: Vec<ReplayPhaseStats> = Vec::new();
    let mut tile_map: BTreeMap<String, (f32, f32)> = BTreeMap::new();
    let mut action_counts: HashMap<String, usize> = HashMap::new();
    let mut reject_counts: HashMap<String, usize> = HashMap::new();
    let mut rebuild_reason_counts: HashMap<String, usize> = HashMap::new();
    let mut mode_counts: HashMap<String, usize> = HashMap::new();
    let mut cam_vels: Vec<f32> = Vec::with_capacity(frames.len());
    let mut cam_accels: Vec<f32> = Vec::with_capacity(frames.len());
    let mut clearances: Vec<f32> = Vec::new();

    for (i, f) in frames.iter().enumerate() {
        if !f.grounded {
            airborne_n += 1;
        }
        if f.bj_clear > 0.0 {
            clearances.push(f.bj_clear);
        }
        if let Some(hw) = &f.hud_waypoint {
            hud_wp_total += 1;
            if hw.valid {
                hud_wp_valid += 1;
            }
        }
        let mode_label = if !f.maneuver_phase.is_empty() {
            f.maneuver_phase.as_str()
        } else {
            routes
                .get(f.route_version as usize)
                .map(|r| r.mode.as_str())
                .unwrap_or("")
        };
        if !mode_label.is_empty() {
            *mode_counts.entry(mode_label.to_owned()).or_default() += 1;
        }
        *action_counts.entry(normalize_action_name(&f.action)).or_default() += 1;
        if !f.bj_reject.is_empty() {
            *reject_counts.entry(f.bj_reject.clone()).or_default() += 1;
        }
        if !f.aim_reject.is_empty() {
            *reject_counts.entry(f.aim_reject.clone()).or_default() += 1;
        }
        for c in &f.candidates {
            if !c.chosen && !c.reject_reason.is_empty() {
                *reject_counts.entry(c.reject_reason.clone()).or_default() += 1;
            }
        }
        cam_vels.push(f.cam_vel.abs());
        cam_accels.push(f.cam_accel.abs());

        let is_wall_hit = f.close_block && f.speed < 2.0 && !is_legit_pause_phase(&f.phase);
        if is_wall_hit && !prev_wall_hit {
            wall_hits += 1;
        }
        prev_wall_hit = is_wall_hit;

        if i == 0 {
            continue;
        }
        let prev = &frames[i - 1];
        if f.route_version != prev.route_version {
            route_rebuilds += 1;
            let reason = routes
                .get(f.route_version as usize)
                .map(|r| r.rebuild_reason.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("rebuilt");
            *rebuild_reason_counts.entry(reason.to_owned()).or_default() += 1;
        }
        let raw_dt_ms = f.t_ms.saturating_sub(prev.t_ms);
        if raw_dt_ms > max_dt_ms {
            max_dt_ms = raw_dt_ms;
        }
        if raw_dt_ms > 500 {
            attach_gaps += 1;
        }
        let dt = (raw_dt_ms.min(500) as f32) / 1000.0;
        let step_d = d3_pos(prev.player, f.player);
        let step_clean = if step_d < 25.0 { step_d } else { 0.0 };
        distance_m += step_clean;
        if f.speed < 4.0 {
            slow_s += dt;
        }
        if is_legit_pause_phase(&f.phase) {
            kneel_s += dt;
        }
        if !f.phase.is_empty() {
            if let Some(last) = phases.last_mut().filter(|p| p.phase == f.phase) {
                last.duration_s += dt;
                last.distance_m += step_clean;
            } else {
                phases.push(ReplayPhaseStats {
                    phase: f.phase.clone(),
                    duration_s: dt,
                    distance_m: step_clean,
                    avg_speed: 0.0,
                });
            }
        }
        let sec_id = if f.sector_id.is_empty() {
            sector_id_for_pos(f.player)
        } else {
            f.sector_id.clone()
        };
        let e = tile_map.entry(sec_id).or_insert((0.0, 0.0));
        e.0 += dt;
        e.1 += step_clean;
    }
    for p in &mut phases {
        p.avg_speed = if p.duration_s > 0.05 { p.distance_m / p.duration_s } else { 0.0 };
    }

    // Detect canonical Stall Hotspots: continuous non-kneel, non-cutscene windows >= 3.0 s
    // where 3 s net displacement < 2.5 m or speed < 3.5 m/s.
    let mut is_stalled = vec![false; frames.len()];
    let mut win_start = 0usize;
    for i in 0..frames.len() {
        if is_legit_pause_phase(&frames[i].phase) {
            continue;
        }
        while win_start < i && frames[i].t_ms.saturating_sub(frames[win_start].t_ms) > 3000 {
            win_start += 1;
        }
        let span_ms = frames[i].t_ms.saturating_sub(frames[win_start].t_ms);
        let low_disp = span_ms >= 2000 && d3_pos(frames[win_start].player, frames[i].player) < 2.5;
        let low_spd = frames[i].speed < 3.5;
        if low_disp || low_spd {
            is_stalled[i] = true;
        }
    }

    // Group contiguous stalled spans (bridging tiny < 0.6 s gaps) and filter to >= 3.0 s.
    let mut raw_spans: Vec<(usize, usize)> = Vec::new();
    let mut cur_start: Option<usize> = None;
    let mut last_true: usize = 0;
    for (i, &st) in is_stalled.iter().enumerate() {
        if st {
            if cur_start.is_none() {
                cur_start = Some(i);
            }
            last_true = i;
        } else if let Some(s) = cur_start {
            if frames[i].t_ms.saturating_sub(frames[last_true].t_ms) > 600 || is_legit_pause_phase(&frames[i].phase) {
                raw_spans.push((s, last_true));
                cur_start = None;
            }
        }
    }
    if let Some(s) = cur_start {
        raw_spans.push((s, last_true));
    }

    // Filter valid stall spans and sort by lost_s descending so 1-based hotspot idx matches geo.hotspot_contexts.
    let mut valid_spans: Vec<(usize, usize, f32)> = Vec::new();
    for (s, e) in raw_spans {
        let dur_s = frames[e].t_ms.saturating_sub(frames[s].t_ms) as f32 / 1000.0;
        if dur_s < 3.0 {
            continue;
        }
        let slice = &frames[s..=e];
        let mut span_dist = 0.0f32;
        for k in 1..slice.len() {
            let d = d3_pos(slice[k - 1].player, slice[k].player);
            if d < 25.0 {
                span_dist += d;
            }
        }
        let net_disp = d3_pos(slice[0].player, slice[slice.len() - 1].player);
        let avg_span_spd = span_dist / dur_s.max(0.1);
        if net_disp >= 2.5 && avg_span_spd >= 3.5 {
            continue;
        }
        valid_spans.push((s, e, dur_s));
    }
    valid_spans.sort_by(|a, b| b.2.total_cmp(&a.2));

    let mut hotspots: Vec<ReplayHotspot> = Vec::with_capacity(valid_spans.len());
    let mut tile_hotspots: HashMap<String, (f32, usize)> = HashMap::new();
    let mut root_cause_counts: HashMap<String, usize> = HashMap::new();

    for (pos_i, (s, e, dur_s)) in valid_spans.into_iter().enumerate() {
        let idx = pos_i + 1;
        let slice = &frames[s..=e];
        let mut slice_max_dt_ms = 0u32;
        let mut slice_rebuilds = 0usize;
        let mut acts: HashMap<String, usize> = HashMap::new();
        let mut rejs: HashMap<String, usize> = HashMap::new();
        let mut tile_votes: HashMap<&str, usize> = HashMap::new();
        let mut phase_votes: HashMap<&str, usize> = HashMap::new();

        for (k, f) in slice.iter().enumerate() {
            if k > 0 {
                let dt_ms = f.t_ms.saturating_sub(slice[k - 1].t_ms);
                if dt_ms > slice_max_dt_ms {
                    slice_max_dt_ms = dt_ms;
                }
                if f.route_version != slice[k - 1].route_version {
                    slice_rebuilds += 1;
                }
            }
            *acts.entry(normalize_action_name(&f.action)).or_default() += 1;
            if !f.bj_reject.is_empty() {
                *rejs.entry(f.bj_reject.clone()).or_default() += 1;
            }
            for c in &f.candidates {
                if !c.chosen && !c.reject_reason.is_empty() {
                    *rejs.entry(c.reject_reason.clone()).or_default() += 1;
                }
            }
            if !f.sector_id.is_empty() {
                *tile_votes.entry(f.sector_id.as_str()).or_default() += 1;
            }
            if !f.phase.is_empty() {
                *phase_votes.entry(f.phase.as_str()).or_default() += 1;
            }
        }

        let mid = &slice[slice.len() / 2];
        let geo_ctx = geo.and_then(|g| {
            g.hotspot_contexts
                .iter()
                .find(|c| c.hotspot_idx == idx)
                .or_else(|| {
                    g.hotspot_contexts
                        .iter()
                        .min_by(|a, b| d3_pos(a.pos, mid.player).total_cmp(&d3_pos(b.pos, mid.player)))
                        .filter(|c| d3_pos(c.pos, mid.player) <= 5.0)
                })
        });
        let root_cause = crate::root_cause::classify_hotspot(
            slice,
            routes,
            geo_ctx,
            slice_max_dt_ms,
            slice_rebuilds,
        );
        let dominant_reason = root_cause.kind.as_str().to_owned();
        *root_cause_counts.entry(dominant_reason.clone()).or_default() += 1;

        let sector_id = tile_votes
            .into_iter()
            .max_by_key(|&(_, v)| v)
            .map(|(k, _)| k.to_owned())
            .unwrap_or_else(|| sector_id_for_pos(mid.player));
        let phase = phase_votes
            .into_iter()
            .max_by_key(|&(_, v)| v)
            .map(|(k, _)| k.to_owned())
            .unwrap_or_default();
        let top_action = acts
            .into_iter()
            .max_by_key(|(_, v)| *v)
            .map(|(k, _)| k)
            .unwrap_or_default();
        let top_reject = rejs
            .into_iter()
            .max_by_key(|(_, v)| *v)
            .map(|(k, _)| k)
            .unwrap_or_default();

        if !sector_id.is_empty() {
            let te = tile_hotspots.entry(sector_id.clone()).or_insert((0.0, 0));
            te.0 += dur_s;
            te.1 += 1;
        }
        hotspots.push(ReplayHotspot {
            idx,
            t_start_s: slice[0].t_ms as f32 / 1000.0,
            t_end_s: slice[slice.len() - 1].t_ms as f32 / 1000.0,
            ts_start_ms: slice[0].ts_ms,
            ts_end_ms: slice[slice.len() - 1].ts_ms,
            lost_s: dur_s,
            sector_id,
            pos: mid.player,
            phase,
            dominant_reason,
            top_action,
            top_reject,
            root_cause,
        });
    }

    let stuck_s: f32 = hotspots.iter().map(|h| h.lost_s).fold(0.0f32, |a, b| a + b);
    let mut sectors: Vec<ReplaySectorStats> = tile_map
        .into_iter()
        .map(|(sector_id, (dur, dist))| {
            let (lost_s, hotspot_count) = tile_hotspots.get(&sector_id).copied().unwrap_or((0.0, 0));
            ReplaySectorStats {
                sector_id,
                duration_s: dur,
                distance_m: dist,
                avg_speed: if dur > 0.05 { dist / dur } else { 0.0 },
                lost_s,
                hotspot_count,
            }
        })
        .collect();
    sectors.sort_by(|a, b| b.lost_s.total_cmp(&a.lost_s).then_with(|| a.avg_speed.total_cmp(&b.avg_speed)));

    let mut actions: Vec<(String, usize)> = action_counts.into_iter().collect();
    actions.sort_by(|a, b| b.1.cmp(&a.1));
    let mut top_rejects: Vec<(String, usize)> = reject_counts.into_iter().collect();
    top_rejects.sort_by(|a, b| b.1.cmp(&a.1));
    top_rejects.truncate(10);
    let mut rebuild_reasons: Vec<(String, usize)> = rebuild_reason_counts.into_iter().collect();
    rebuild_reasons.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut locomotion_modes: Vec<(String, usize)> = mode_counts.into_iter().collect();
    locomotion_modes.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut root_causes: Vec<(String, usize)> = root_cause_counts.into_iter().collect();
    root_causes.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let avg_speed = if duration_s > 0.05 { distance_m / duration_s } else { 0.0 };
    let net_dur = (duration_s - kneel_s).max(0.05);
    let net_speed = distance_m / net_dur;
    let cam_accel_max = cam_accels.iter().copied().fold(0.0f32, f32::max);
    let cam_vel_p50 = pct_sorted(&mut cam_vels, 0.50);
    let cam_vel_p95 = pct_sorted(&mut cam_vels, 0.95);
    let cam_accel_p50 = pct_sorted(&mut cam_accels, 0.50);
    let cam_accel_p95 = pct_sorted(&mut cam_accels, 0.95);
    let (clearance_min, clearance_p5, clearance_p50) = if clearances.is_empty() {
        (None, None, None)
    } else {
        let p5 = pct_sorted(&mut clearances, 0.05);
        let p50 = pct_sorted(&mut clearances, 0.50);
        (Some(clearances[0]), Some(p5), Some(p50))
    };
    let airborne_pct = (airborne_n as f32 / frames.len() as f32) * 100.0;
    let hud_wp_valid_pct =
        (hud_wp_total > 0).then(|| (hud_wp_valid as f32 / hud_wp_total as f32) * 100.0);

    ReplaySummaryReport {
        duration_s,
        frames: frames.len(),
        routes: routes.len(),
        fps,
        distance_m,
        avg_speed,
        net_speed,
        slow_s,
        kneel_s,
        stuck_s,
        attach_gaps,
        max_dt_ms,
        wall_hits,
        airborne_pct,
        clearance_min,
        clearance_p5,
        clearance_p50,
        cam_vel_p50,
        cam_vel_p95,
        cam_accel_p50,
        cam_accel_p95,
        cam_accel_max,
        route_rebuilds,
        rebuild_reasons,
        locomotion_modes,
        hud_wp_valid_pct,
        incidents_count: 0,
        root_causes,
        geometry: geo.cloned(),
        phases,
        sectors,
        hotspots,
        actions,
        top_rejects,
    }
}

/// Fast frames-only replay analyzer (skips loading `world.wfs` so batch over 30 runs takes < 0.5 s).
pub fn analyze_replay_dir(dir: &Path) -> Result<(ReplayMeta, ReplaySummaryReport), String> {
    analyze_replay_dir_with_geometry(dir, false)
}

/// Replay analyzer that optionally loads `WFS3` scenes headlessly to populate `GeometryAuditReport`
/// and enable `wall_clip` 3D root-cause classification.
pub fn analyze_replay_dir_with_geometry(
    dir: &Path,
    include_geometry: bool,
) -> Result<(ReplayMeta, ReplaySummaryReport), String> {
    let meta_path = dir.join("meta.json");
    let mut meta: ReplayMeta = fs::read_to_string(&meta_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| ReplayMeta {
            id: dir.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            ..Default::default()
        });
    let (frames, routes) = read_frames_stream(&dir.join("frames.bin"))?;
    if !meta.finalized {
        recover_unfinalized_meta(&frames, None, &mut meta);
    }
    let mut report = analyze_frames(&frames, &routes);
    if include_geometry {
        let geo = crate::geometry_audit::audit_replay_geometry(dir, &frames, &routes, &report.hotspots);
        if geo.available {
            report = analyze_frames_with_geometry(&frames, &routes, Some(&geo));
        }
    }
    report.incidents_count = load_incidents(dir).len();
    Ok((meta, report))
}

/// Loads only `frames.bin` without `world.wfs` (for fast `wf-dev replay slice`).
pub fn load_frames_only(dir: &Path) -> Result<(ReplayMeta, Vec<DecisionFrame>, Vec<RouteSnapshot>), String> {
    let meta_path = dir.join("meta.json");
    let mut meta: ReplayMeta = fs::read_to_string(&meta_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| ReplayMeta {
            id: dir.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            ..Default::default()
        });
    let (frames, routes) = read_frames_stream(&dir.join("frames.bin"))?;
    if !meta.finalized {
        recover_unfinalized_meta(&frames, None, &mut meta);
    }
    Ok((meta, frames, routes))
}

/// Aggregates multiple replays into a cross-run summary and ranked worst-Tile Stall Hotspot leaderboard.
pub fn aggregate_batch(runs: &[(ReplayMeta, ReplaySummaryReport)]) -> BatchReport {
    use std::collections::{HashMap, HashSet};

    if runs.is_empty() {
        return BatchReport::default();
    }
    let mut completed = 0usize;
    let mut anomalies = 0usize;
    let mut dur_sum = 0.0f32;
    let mut spd_sum = 0.0f32;
    let mut total_lost_s = 0.0f32;
    let mut total_attach_gaps = 0usize;
    let mut geometry_runs = 0usize;
    let mut total_wall_clips = 0usize;
    let mut stop_map: HashMap<String, usize> = HashMap::new();
    let mut root_cause_map: HashMap<String, usize> = HashMap::new();

    struct TileAgg {
        lost_s: f32,
        runs: HashSet<String>,
        hotspots: usize,
        reasons: HashMap<String, usize>,
        worst_run: (f32, String),
    }
    let mut tile_aggs: HashMap<String, TileAgg> = HashMap::new();

    for (meta, rep) in runs {
        if meta.stop_reason == "mission_complete" {
            completed += 1;
        }
        let phase_refs: Vec<&str> = rep.phases.iter().map(|p| p.phase.as_str()).collect();
        if meta.anomaly || is_anomaly_run(&meta.stop_reason, &phase_refs) {
            anomalies += 1;
        }
        dur_sum += rep.duration_s;
        spd_sum += rep.avg_speed;
        total_lost_s += rep.stuck_s;
        total_attach_gaps += rep.attach_gaps;
        if let Some(ref geo) = rep.geometry {
            if geo.available {
                geometry_runs += 1;
                total_wall_clips += geo.total_wall_clips;
            }
        }
        *stop_map.entry(meta.stop_reason.clone()).or_default() += 1;

        for h in &rep.hotspots {
            let cause_key = if h.dominant_reason.is_empty() {
                h.root_cause.kind.as_str().to_owned()
            } else {
                h.dominant_reason.clone()
            };
            *root_cause_map.entry(cause_key).or_default() += 1;
            if h.sector_id.is_empty() {
                continue;
            }
            let agg = tile_aggs.entry(h.sector_id.clone()).or_insert_with(|| TileAgg {
                lost_s: 0.0,
                runs: HashSet::new(),
                hotspots: 0,
                reasons: HashMap::new(),
                worst_run: (0.0, meta.id.clone()),
            });
            agg.lost_s += h.lost_s;
            agg.runs.insert(meta.id.clone());
            agg.hotspots += 1;
            *agg.reasons.entry(h.dominant_reason.clone()).or_default() += 1;
            if h.lost_s > agg.worst_run.0 {
                agg.worst_run = (h.lost_s, meta.id.clone());
            }
        }
    }

    let mut worst_sectors: Vec<SectorLossRank> = tile_aggs
        .into_iter()
        .map(|(sector_id, a)| {
            let dominant_reason = a
                .reasons
                .into_iter()
                .max_by_key(|(_, v)| *v)
                .map(|(k, _)| k)
                .unwrap_or_default();
            SectorLossRank {
                sector_id,
                total_lost_s: a.lost_s,
                runs_affected: a.runs.len(),
                hotspot_count: a.hotspots,
                dominant_reason,
                sample_run_id: a.worst_run.1,
            }
        })
        .collect();
    worst_sectors.sort_by(|a, b| b.total_lost_s.total_cmp(&a.total_lost_s));

    let mut stop_reasons: Vec<(String, usize)> = stop_map.into_iter().collect();
    stop_reasons.sort_by(|a, b| b.1.cmp(&a.1));
    let mut root_causes: Vec<(String, usize)> = root_cause_map.into_iter().collect();
    root_causes.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let n = runs.len() as f32;
    BatchReport {
        runs_analyzed: runs.len(),
        completed,
        anomalies,
        avg_duration_s: dur_sum / n,
        avg_speed: spd_sum / n,
        total_lost_s,
        total_attach_gaps,
        worst_sectors,
        stop_reasons,
        root_causes,
        geometry_runs,
        total_wall_clips,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Geometry;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn local_data_root_fallback_order() {
        let env = |v: &str| Some(std::ffi::OsString::from(v));
        let xdg = std::env::temp_dir().join("xdg"); // абсолютный путь на любой платформе
        let home = PathBuf::from("/home/u").join(".local").join("share");
        assert_eq!(
            local_data_root_from_env(env("C:/Users/u/AppData/Local"), env("/xdg"), env("/home/u")),
            PathBuf::from("C:/Users/u/AppData/Local")
        );
        assert_eq!(local_data_root_from_env(None, env(xdg.to_str().unwrap()), env("/home/u")), xdg);
        assert_eq!(local_data_root_from_env(None, env("rel-xdg"), env("/home/u")), home);
        assert_eq!(local_data_root_from_env(None, None, env("/home/u")), home);
        assert_eq!(local_data_root_from_env(None, None, env("")), std::env::temp_dir());
        assert_eq!(local_data_root_from_env(None, None, None), std::env::temp_dir());
    }

    fn temp_store_dir(tag: &str) -> PathBuf {
        let n = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "wf_replay_test_{}_{}_{}",
            tag,
            std::process::id(),
            n
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn dummy_scene(name: &str, box_size: f32) -> SceneDump {
        let coll = Geometry::from_tris(vec![
            [[0.0, 0.0, 0.0], [box_size, 0.0, 0.0], [box_size, 0.0, box_size]],
            [[0.0, 0.0, 0.0], [box_size, 0.0, box_size], [0.0, 0.0, box_size]],
        ]);
        SceneDump {
            name: name.into(),
            sector_id: Some("sec_0_0".into()),
            incident_kind: None,
            ts_ms: 1000,
            player: [1.0, 0.0, 1.0],
            matrix: [0.0; 16],
            phase: "Capture".into(),
            collision: Some(coll.export_snap()),
            view: None,
            visual: None,
            route_pts: vec![[1.0, 0.0, 1.0], [box_size - 1.0, 0.0, box_size - 1.0]],
            route_jumps: vec![false],
            stop: Some([box_size - 1.0, 0.0, box_size - 1.0]),
            trace_samples: vec![],
            dynamic_obstacles: vec![],
            interactive_barriers: vec![],
        }
    }

    #[test]
    fn append_only_writer_recovers_after_crash_truncation() {
        let root = temp_store_dir("crash");
        let mut w = ReplayWriter::create(&root, "run_crash", "Ukko", "Volt").unwrap();
        w.write_world(&dummy_scene("w0", 10.0)).unwrap();
        w.push_route(RouteSnapshot {
            generation: 1,
            mode: "static".into(),
            rebuild_reason: "initial".into(),
            pts: vec![[0.0; 3], [10.0, 0.0, 0.0]],
            jumps: vec![false],
            stop: Some([10.0, 0.0, 0.0]),
            ..Default::default()
        })
        .unwrap();
        for i in 0..4u32 {
            w.push_frame(DecisionFrame {
                t_ms: i * 50,
                player: [i as f32, 0.0, 0.0],
                action: "Sprint".into(),
                ..Default::default()
            })
            .unwrap();
        }
        w.flush().unwrap();
        let dir = w.dir().to_path_buf();
        drop(w); // Симуляция краша без finish()

        // Дописываем битый обрезанный хвост в frames.bin
        let mut f = OpenOptions::new().append(true).open(dir.join("frames.bin")).unwrap();
        f.write_all(&500u32.to_le_bytes()).unwrap();
        f.write_all(b"{\"partial\":true").unwrap();

        let loaded = ReplayStore::load(&dir).unwrap();
        assert!(!loaded.meta.finalized);
        assert_eq!(loaded.frames.len(), 4);
        assert_eq!(loaded.routes.len(), 1);
        assert_eq!(loaded.worlds.len(), 1);
        assert!((loaded.meta.duration_s - 0.15).abs() < 1e-3);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn world_versioning_and_rotation_preserve_pinned_runs() {
        let root = temp_store_dir("rot");
        let store = ReplayStore::new(&root);

        for k in 0..4u32 {
            let id = format!("run_{k:02}");
            let mut w = ReplayWriter::create(&root, &id, "Ukko", "Volt").unwrap();
            let v0 = w.write_world(&dummy_scene("v0", 10.0)).unwrap();
            w.push_frame(DecisionFrame {
                t_ms: 0,
                world_version: v0,
                player: [0.0, 0.0, 0.0],
                ..Default::default()
            })
            .unwrap();
            let v1 = w.write_world(&dummy_scene("v1", 20.0)).unwrap();
            w.push_frame(DecisionFrame {
                t_ms: 100,
                world_version: v1,
                player: [12.0, 0.0, 0.0],
                ..Default::default()
            })
            .unwrap();
            w.finish("completed").unwrap();
            // Разводим started_ms, чтобы порядок ротации был детерминирован.
            let mp = root.join(&id).join("meta.json");
            let mut m: ReplayMeta = serde_json::from_str(&fs::read_to_string(&mp).unwrap()).unwrap();
            m.started_ms = 10_000 + k as u64 * 1000;
            write_meta(&root.join(&id), &m).unwrap();
        }
        // Пиним самый старый run_00
        store.set_pinned("run_00", true).unwrap();
        let removed = store.rotate(2, DEFAULT_MAX_BYTES).unwrap();
        assert_eq!(removed, 2);
        let remaining: Vec<String> = store.list().into_iter().map(|e| e.meta.id).collect();
        assert!(remaining.contains(&"run_00".to_owned()), "pinned run must survive: {remaining:?}");
        assert!(remaining.contains(&"run_03".to_owned()), "newest run must survive: {remaining:?}");

        let loaded = ReplayStore::load(&root.join("run_00")).unwrap();
        let mut sess = ReplaySession::new(loaded);
        assert_eq!(sess.current_world().unwrap().name, "v0");
        sess.seek_frame(1);
        assert_eq!(sess.current_world().unwrap().name, "v1");
        sess.seek_frame(0);
        assert_eq!(sess.current_world().unwrap().name, "v0");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn load_rejects_legacy_single_wfscene_file_and_supports_seek_and_events_in_wfs3_run() {
        let root = temp_store_dir("no_legacy");
        let legacy_file = root.join("inc.wfscene");
        dummy_scene("inc_tile", 15.0).save(&legacy_file).unwrap();
        assert!(
            ReplayStore::load(&legacy_file).is_err(),
            "single .wfscene file must be rejected"
        );

        let mut w = ReplayWriter::create(&root, "run_seek", "Capture", "tas").unwrap();
        w.write_world(&dummy_scene("w0", 15.0)).unwrap();
        w.push_route(RouteSnapshot {
            rebuild_reason: "initial".into(),
            pts: vec![[1.0, 0.0, 1.0], [9.0, 0.0, 9.0]],
            jumps: vec![false],
            stop: Some([9.0, 0.0, 9.0]),
            ..Default::default()
        })
        .unwrap();
        w.push_frame(DecisionFrame {
            t_ms: 0,
            player: [1.0, 0.0, 1.0],
            speed: 8.0,
            sector_id: "sec_0_0".into(),
            action: "Sprint".into(),
            ..Default::default()
        })
        .unwrap();
        w.push_frame(DecisionFrame {
            t_ms: 200,
            player: [9.0, 0.0, 9.0],
            speed: 0.5,
            stuck: true,
            close_block: true,
            backtracking: true,
            sector_id: "sec_1_0".into(),
            action: "Stuck".into(),
            ..Default::default()
        })
        .unwrap();
        w.finish("mission_complete").unwrap();

        let loaded = ReplayStore::load(&root.join("run_seek")).unwrap();
        assert_eq!(loaded.frames.len(), 2);
        assert!(loaded.events.iter().any(|e| e.kind == "stuck"));
        assert!(loaded.events.iter().any(|e| e.kind == "sector_change"));
        assert!(loaded.events.iter().any(|e| e.kind == "incident"));

        let mut sess = ReplaySession::new(loaded);
        assert_eq!(sess.seek_nearest_2d(8.8, 9.2, 2.0), Some(1));
        assert_eq!(sess.cursor, 1);
        assert_eq!(sess.seek_nearest_2d(50.0, 50.0, 2.0), None);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn nearest_point_on_route_projects_onto_segments() {
        let route = RouteSnapshot {
            pts: vec![[0.0, 0.0, 0.0], [10.0, 2.0, 0.0], [10.0, 2.0, 10.0]],
            ..Default::default()
        };
        let (pt, dist) = nearest_point_on_route([5.0, 0.0, 3.0], &route).unwrap();
        assert!((pt[0] - 5.0).abs() < 1e-4);
        assert!((pt[1] - 1.0).abs() < 1e-4);
        assert!((pt[2] - 0.0).abs() < 1e-4);
        assert!((dist - 3.0).abs() < 1e-4);

        let (pt2, dist2) = nearest_point_on_route([12.0, 2.0, 6.0], &route).unwrap();
        assert!((pt2[0] - 10.0).abs() < 1e-4);
        assert!((pt2[2] - 6.0).abs() < 1e-4);
        assert!((dist2 - 2.0).abs() < 1e-4);

        assert!(nearest_point_on_route([0.0, 0.0, 0.0], &RouteSnapshot::default()).is_none());
    }

    #[test]
    fn layer_visibility_maps_all_five_3d_layers() {
        use wf_spatial::level_render::LayerKind;
        let vis = LayerVisibility::default();
        assert!(vis.is_visible(LayerKind::StaticCollision));
        assert!(!vis.is_visible(LayerKind::SightGeometry));
        assert!(!vis.is_visible(LayerKind::VisualStatic));
        assert!(vis.is_visible(LayerKind::HeightField));
        assert!(vis.is_visible(LayerKind::DynamicObstacle));
    }

    #[test]
    fn dual_pool_rotation_preserves_anomalies() {
        let root = temp_store_dir("dual_pool");
        let store = ReplayStore::new(&root);
        // Create 3 normal runs and 2 anomaly runs, then rotate with (max_normal=1, max_anomaly=2).
        for i in 0..5u64 {
            let id = format!("run_{i}");
            let mut w = ReplayWriter::create(&root, &id, "test", "tas").unwrap();
            w.meta.started_ms = 1000 + i * 100;
            let stop = if i == 0 || i == 1 { "timeout" } else { "mission_complete" };
            let _ = w.finish_with(stop, FinishContext { anomaly: Some(i < 2), ..Default::default() }).unwrap();
        }
        let removed = store.rotate_pools(1, 2, u64::MAX).unwrap();
        assert_eq!(removed, 2, "should evict 2 oldest normal runs and keep both anomaly runs");
        let remaining: Vec<String> = store.list().into_iter().map(|e| e.meta.id).collect();
        assert!(remaining.contains(&"run_0".to_owned()));
        assert!(remaining.contains(&"run_1".to_owned()));
        assert!(remaining.contains(&"run_4".to_owned()));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn analyze_frames_detects_stall_hotspot_excluding_kneel() {
        let mut frames = Vec::new();
        // 0..4s: kneeling [X] (must NOT be a Stall Hotspot)
        for i in 0..40u32 {
            frames.push(DecisionFrame {
                idx: i,
                t_ms: i * 100,
                ts_ms: 1000 + i as u64 * 100,
                player: [0.0, 0.0, 0.0],
                speed: 0.1,
                phase: "Захват: захватить [X]".into(),
                sector_id: "tile_kneel".into(),
                action: "Sprint { dir: [0.0, 1.0] }".into(),
                ..Default::default()
            });
        }
        // 4..8s: fast movement (15 m/s)
        for i in 40..80u32 {
            let dt_i = (i - 40) as f32 * 0.1;
            frames.push(DecisionFrame {
                idx: i,
                t_ms: i * 100,
                ts_ms: 1000 + i as u64 * 100,
                player: [dt_i * 15.0, 0.0, 0.0],
                speed: 15.0,
                phase: "Захват: эвакуация".into(),
                sector_id: "tile_fast".into(),
                action: "BulletJump { yaw: 0.0, pitch: 0.1 }".into(),
                ..Default::default()
            });
        }
        // 8..13s: 5s wall_pin stall in tile_bad
        for i in 80..130u32 {
            frames.push(DecisionFrame {
                idx: i,
                t_ms: i * 100,
                ts_ms: 1000 + i as u64 * 100,
                player: [60.0, 0.0, 0.0],
                speed: 0.4,
                close_block: true,
                phase: "Захват: эвакуация".into(),
                sector_id: "tile_bad".into(),
                action: "Sprint { dir: [1.0, 0.0] }".into(),
                bj_reject: "wall_clip".into(),
                ..Default::default()
            });
        }
        let rep = analyze_frames(&frames, &[]);
        assert_eq!(rep.hotspots.len(), 1, "only tile_bad should be a Stall Hotspot");
        assert_eq!(rep.hotspots[0].sector_id, "tile_bad");
        assert_eq!(rep.hotspots[0].dominant_reason, "low_clearance_reject");
        assert_eq!(
            rep.hotspots[0].root_cause.kind,
            crate::root_cause::RootCauseKind::LowClearanceReject
        );
        assert_eq!(rep.hotspots[0].top_action, "Sprint");
        assert_eq!(rep.hotspots[0].top_reject, "wall_clip");
        assert!(rep.hotspots[0].lost_s >= 4.5);
    }

    #[test]
    fn analyze_frames_with_geometry_classifies_wall_clip_and_legacy_tile_id_deserializes() {
        let mut frames = Vec::new();
        for i in 0..45u32 {
            frames.push(DecisionFrame {
                idx: i,
                t_ms: i * 100,
                ts_ms: 1000 + i as u64 * 100,
                player: [12.0, 0.0, 8.0],
                speed: 0.2,
                grounded: i % 2 == 0,
                bj_clear: 0.9,
                maneuver_phase: "Parkour".into(),
                action: "Sprint".into(),
                sector_id: "sec_0_0".into(),
                ..Default::default()
            });
        }
        let geo = crate::geometry_audit::GeometryAuditReport {
            available: true,
            worlds_loaded: 1,
            routes_audited: 1,
            total_wall_clips: 3,
            hotspot_contexts: vec![crate::geometry_audit::HotspotGeometryContext {
                hotspot_idx: 1,
                pos: [12.0, 0.0, 8.0],
                nearest_static_m: Some(0.28),
                wall_clips_in_window: 3,
                ..Default::default()
            }],
            ..Default::default()
        };
        let rep = analyze_frames_with_geometry(&frames, &[], Some(&geo));
        assert_eq!(rep.hotspots.len(), 1);
        assert_eq!(rep.hotspots[0].dominant_reason, "wall_clip");
        assert_eq!(
            rep.hotspots[0].root_cause.kind,
            crate::root_cause::RootCauseKind::WallClip
        );
        assert_eq!(rep.hotspots[0].root_cause.wall_clips, Some(3));
        assert_eq!(rep.root_causes, vec![("wall_clip".to_owned(), 1)]);
        assert!(rep.geometry.as_ref().is_some_and(|g| g.total_wall_clips == 3));
        assert!(rep.airborne_pct > 40.0 && rep.airborne_pct < 60.0);
        assert_eq!(rep.clearance_min, Some(0.9));

        // Verify legacy `tile_id` JSON deserialization compatibility.
        let legacy_frame: DecisionFrame = serde_json::from_str(
            r#"{"t_ms":100,"player":[1.0,2.0,3.0],"tile_id":"legacy_grn_01"}"#,
        )
        .expect("legacy DecisionFrame with tile_id");
        assert_eq!(legacy_frame.sector_id, "legacy_grn_01");
        let legacy_hotspot: ReplayHotspot =
            serde_json::from_str(r#"{"idx":1,"tile_id":"legacy_grn_01","lost_s":4.2}"#)
                .expect("legacy ReplayHotspot with tile_id");
        assert_eq!(legacy_hotspot.sector_id, "legacy_grn_01");
    }

    #[test]
    fn load_incidents_and_merge_timeline_preserve_chronological_order() {
        let dir = temp_store_dir("incidents_merge");
        fs::write(
            dir.join("incidents.jsonl"),
            "{\"idx\":0,\"t_ms\":550,\"kind\":\"door_stuck\",\"detail\":\"locked\",\"player\":[1.0,2.0,3.0]}\n",
        )
        .unwrap();
        let incidents = load_incidents(&dir);
        assert_eq!(incidents.len(), 1);
        assert_eq!(incidents[0].kind, "door_stuck");
        assert_eq!(incidents[0].t_ms, 550);

        let frames = vec![
            DecisionFrame { t_ms: 0, route_version: 0, ..Default::default() },
            DecisionFrame { t_ms: 500, route_version: 1, ..Default::default() },
            DecisionFrame { t_ms: 1000, route_version: 1, stuck: true, ..Default::default() },
        ];
        let routes = vec![
            RouteSnapshot::default(),
            RouteSnapshot { rebuild_reason: "detour".into(), ..Default::default() },
        ];
        let merged = merge_timeline_and_incidents(&frames, &routes, &incidents);
        let kinds: Vec<&str> = merged.iter().map(|e| e.kind.as_str()).collect();
        assert_eq!(kinds, vec!["route_rebuild", "incident:door_stuck", "stuck"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_frames_stream_recovers_legacy_stuck_route_versions() {
        let dir = std::env::temp_dir().join(format!("wf_replay_rv_recover_{}", now_unix_ms()));
        let mut w = ReplayWriter::create(&dir, "r1", "test", "tas").expect("create");
        for i in 0..4u32 {
            w.push_route(RouteSnapshot {
                pts: vec![[i as f32 * 10.0, 0.0, 0.0], [i as f32 * 10.0 + 5.0, 0.0, 0.0]],
                ..Default::default()
            })
            .expect("push_route");
            // Simulate legacy bug: frames always wrote route_version = 1.
            w.push_frame(DecisionFrame {
                t_ms: i * 100,
                route_version: 1,
                player: [i as f32 * 10.0, 0.0, 0.0],
                ..Default::default()
            })
            .expect("push_frame");
        }
        w.finish("ok").expect("finish");
        let (frames, routes) = read_frames_stream(&dir.join("r1").join("frames.bin")).expect("read");
        assert_eq!(routes.len(), 4);
        assert_eq!(
            frames.iter().map(|f| f.route_version).collect::<Vec<_>>(),
            vec![0, 1, 2, 3]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn decision_frame_worker_guard_telemetry_legacy_and_wfr1_roundtrip() {
        use wf_proto::workers::{InputLeaseOwner, TransitionPhase, WorkerId};

        let legacy: DecisionFrame = serde_json::from_str(
            r#"{"idx":7,"t_ms":250,"player":[1.0,2.0,3.0],"action":"Sprint"}"#,
        )
        .expect("legacy DecisionFrame JSON");
        assert_eq!(legacy.active_worker, None);
        assert_eq!(legacy.input_lease, InputLeaseOwner::None);
        assert_eq!(legacy.guard_verdict, None);
        assert_eq!(legacy.transition_state, TransitionPhase::Idle);

        let dir = temp_store_dir("wfr1_worker_guard");
        let frames_path = dir.join("frames.bin");
        let mut bytes = Vec::from(&FRAMES_MAGIC[..]);
        let legacy_rec = br#"{"Frame":{"idx":0,"t_ms":100,"player":[0.0,0.0,0.0],"action":"Sprint"}}"#;
        bytes.extend_from_slice(&(legacy_rec.len() as u32).to_le_bytes());
        bytes.extend_from_slice(legacy_rec);

        let populated = DecisionFrame {
            idx: 1,
            t_ms: 200,
            player: [5.0, 1.0, 2.0],
            action: "TitaniaFlight".into(),
            active_worker: Some(WorkerId::Titania),
            input_lease: InputLeaseOwner::UiModalOrConsole,
            guard_verdict: Some("Deny(LowCeilingGuard)".into()),
            transition_state: TransitionPhase::Confirmed,
            ..Default::default()
        };
        let pop_rec = serde_json::to_vec(&StreamRecord::Frame(populated)).unwrap();
        bytes.extend_from_slice(&(pop_rec.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&pop_rec);
        fs::write(&frames_path, bytes).unwrap();

        let (frames, _routes) = read_frames_stream(&frames_path).expect("read WFR1");
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].active_worker, None);
        assert_eq!(frames[0].input_lease, InputLeaseOwner::None);
        assert_eq!(frames[0].guard_verdict, None);
        assert_eq!(frames[0].transition_state, TransitionPhase::Idle);

        assert_eq!(frames[1].active_worker, Some(WorkerId::Titania));
        assert_eq!(frames[1].input_lease, InputLeaseOwner::UiModalOrConsole);
        assert_eq!(frames[1].guard_verdict.as_deref(), Some("Deny(LowCeilingGuard)"));
        assert_eq!(frames[1].transition_state, TransitionPhase::Confirmed);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn dynamic_targets_delta_roundtrip_and_clear() {
        let root = temp_store_dir("dyn_targets_delta");
        let npc = DynamicTarget {
            pos: [10.0, 1.0, 20.0],
            head: Some([10.0, 2.5, 20.0]),
            kind: DynamicTargetKind::CaptureTarget,
            name: "CorpusCaptureTargetAvatar".into(),
        };
        let mut w = ReplayWriter::create(&root, "run_targets", "test", "tas").unwrap();
        w.push_frame(DecisionFrame { t_ms: 0, dynamic_targets: vec![npc.clone()], ..Default::default() }).unwrap();
        w.push_frame(DecisionFrame { t_ms: 50, dynamic_targets: vec![npc.clone()], ..Default::default() }).unwrap();
        w.push_frame(DecisionFrame { t_ms: 100, dynamic_targets: vec![], ..Default::default() }).unwrap();
        let dir = w.dir().to_path_buf();
        w.finish("done").unwrap();

        let (frames, _) = read_frames_stream(&dir.join("frames.bin")).unwrap();
        assert_eq!(frames.len(), 3);
        assert_eq!(frames[0].dynamic_targets, vec![npc.clone()]);
        assert_eq!(frames[1].dynamic_targets, vec![npc]);
        assert!(frames[2].dynamic_targets.is_empty());
        let _ = fs::remove_dir_all(&root);
    }
}

//! Самодостаточные архивы проходов бота (**Run Replay**), потоковая запись **Decision Frames**
//! и headless-контроллер воспроизведения `ReplaySession` (ADR-0009).
#![allow(dead_code)]

use crate::geometry::DynamicObstacle;
use crate::scene::SceneDump;
pub use wf_spatial::telemetry::{ArcProbe, InteractiveBarrier, ManeuverCandidate};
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

/// Общие переключатели видимости слоёв геометрии уровня в `wf-replay` (2D, 3D и инспектор, ADR-0011).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayerVisibility {
    pub static_collision: bool,
    pub sight_geometry: bool,
    pub visual_static: bool,
    pub heightfield: bool,
    pub navmesh: bool,
    pub dynamic_obstacles: bool,
    pub clearance_field: bool,
    pub clipping_overlay: bool,
}

impl Default for LayerVisibility {
    fn default() -> Self {
        Self {
            static_collision: true,
            sight_geometry: false,
            visual_static: true,
            heightfield: true,
            navmesh: true,
            dynamic_obstacles: true,
            clearance_field: false,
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
            LayerKind::NavMesh => self.navmesh,
            LayerKind::DynamicObstacle => self.dynamic_obstacles,
            LayerKind::ClearanceField => self.clearance_field,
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
    pub tile_id: String,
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
        "timeout" | "stuck_timeout" | "mission_failed" | "detached" | "snapshot_lost" | "crashed/incomplete"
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineEvent {
    pub frame_idx: usize,
    pub t_ms: u32,
    pub kind: String,
    pub detail: String,
}





pub struct LoadedReplay {
    pub meta: ReplayMeta,
    pub path: PathBuf,
    pub is_legacy_scene: bool,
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

pub fn replays_root() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("warframe-overlay").join("replays")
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
    let mut active_dyn: Vec<DynamicObstacle> = Vec::new();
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
                frames.push(fr);
            }
            StreamRecord::Route(rt) => routes.push(rt),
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
        if !f.tile_id.is_empty() && !prev_tile.is_empty() && f.tile_id != prev_tile {
            events.push(TimelineEvent {
                frame_idx: i,
                t_ms: f.t_ms,
                kind: "tile_change".into(),
                detail: f.tile_id.clone(),
            });
        }
        if !f.tile_id.is_empty() {
            prev_tile = f.tile_id.clone();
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
        if path.is_file() {
            return Self::load_legacy_scene(path);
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
        let events = extract_events(&frames, &routes);
        Ok(LoadedReplay {
            meta,
            path: path.to_path_buf(),
            is_legacy_scene: false,
            worlds,
            routes,
            frames,
            events,
        })
    }

    fn load_legacy_scene(path: &Path) -> Result<LoadedReplay, String> {
        let dump = SceneDump::load(path)?;
        let route = RouteSnapshot {
            version: 0,
            generation: 1,
            mode: "static".into(),
            rebuild_reason: "scene_dump".into(),
            committed_prefix_len: dump.route_pts.len(),
            pts: dump.route_pts.clone(),
            jumps: dump.route_jumps.clone(),
            stop: dump.stop,
        };
        let (legacy_yaw, legacy_pitch) = yaw_pitch_from_matrix(&dump.matrix);
        let mut frames = Vec::with_capacity(dump.trace_samples.len().max(1));
        if dump.trace_samples.is_empty() {
            frames.push(DecisionFrame {
                idx: 0,
                t_ms: 0,
                ts_ms: dump.ts_ms,
                world_version: 0,
                route_version: 0,
                player: dump.player,
                eye: [dump.player[0], dump.player[1] + 1.5, dump.player[2]],
                yaw: legacy_yaw,
                pitch: legacy_pitch,
                phase: dump.phase.clone(),
                tile_id: dump.tile_id.clone().unwrap_or_default(),
                action: dump.incident_kind.clone().unwrap_or_else(|| "snapshot".into()),
                dynamic_obstacles: dump.dynamic_obstacles.clone(),
                active_barrier: dump.interactive_barriers.first().copied(),
                ..Default::default()
            });
        } else {
            let t0 = dump.trace_samples[0].ts_ms;
            for (i, s) in dump.trace_samples.iter().enumerate() {
                frames.push(DecisionFrame {
                    idx: i as u32,
                    t_ms: s.ts_ms.saturating_sub(t0) as u32,
                    ts_ms: s.ts_ms,
                    world_version: 0,
                    route_version: 0,
                    player: s.player,
                    eye: [s.player[0], s.player[1] + 1.5, s.player[2]],
                    speed: s.speed,
                    grounded: s.grounded,
                    keys: s.keys,
                    action: s.action.clone(),
                    phase: s.phase.clone(),
                    tile_id: s.tile_id.clone(),
                    cam_vel: s.cam_vel,
                    cam_accel: s.cam_accel,
                    stuck: s.stuck,
                    backtracking: s.backtracking,
                    close_block: s.close_block,
                    aiming: s.aiming,
                    ceil_ok: s.ceil_ok,
                    arc_ok: s.arc_ok,
                    bj_clear: s.bj_clear,
                    roll_clear: s.roll_clear,
                    stop_dist: s.stop_dist,
                    goal_angle_deg: s.goal_angle_deg,
                    leg_idx: s.leg_idx,
                    bj_reject: s.bj_reject.clone(),
                    aim_reject: s.aim_reject.clone(),
                    dynamic_obstacles: if i + 1 == dump.trace_samples.len() {
                        dump.dynamic_obstacles.clone()
                    } else {
                        Vec::new()
                    },
                    ..Default::default()
                });
            }
        }
        let duration_s = frames.last().map_or(0.0, |f| f.t_ms as f32 / 1000.0);
        let mut events = extract_events(&frames, std::slice::from_ref(&route));
        if let Some(kind) = &dump.incident_kind {
            if let Some(last) = frames.last() {
                events.push(TimelineEvent {
                    frame_idx: frames.len() - 1,
                    t_ms: last.t_ms,
                    kind: "incident".into(),
                    detail: kind.clone(),
                });
            }
        }
        let meta = ReplayMeta {
            id: dump.name.clone(),
            label: dump.phase.clone(),
            started_ms: dump.ts_ms,
            duration_s,
            frames: frames.len(),
            world_versions: 1,
            stop_reason: dump
                .incident_kind
                .clone()
                .unwrap_or_else(|| "wfscene".into()),
            finalized: true,
            ..Default::default()
        };
        Ok(LoadedReplay {
            meta,
            path: path.to_path_buf(),
            is_legacy_scene: true,
            worlds: vec![dump],
            routes: vec![route],
            frames,
            events,
        })
    }
}

/// Единые переключатели слоёв для 2D-карты и 3D-вьюпорта `wf-replay` (без дублирования между панелями).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SharedLayers {
    pub navmesh: bool,
    pub route: bool,
    pub trail: bool,
    pub deviation: bool,
    pub off_mesh: bool,
    pub dynamic_obstacles: bool,
    pub interactive_barriers: bool,
    pub arc_probes: bool,
}

impl Default for SharedLayers {
    fn default() -> Self {
        Self {
            navmesh: true,
            route: true,
            trail: true,
            deviation: true,
            off_mesh: true,
            dynamic_obstacles: true,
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
    pub tile_id: String,
    pub pos: [f32; 3],
    pub phase: String,
    pub dominant_reason: String,
    pub top_action: String,
    pub top_reject: String,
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
pub struct ReplayTileStats {
    pub tile_id: String,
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
    pub cam_vel_p95: f32,
    pub cam_accel_p95: f32,
    pub cam_accel_max: f32,
    pub phases: Vec<ReplayPhaseStats>,
    pub tiles: Vec<ReplayTileStats>,
    pub hotspots: Vec<ReplayHotspot>,
    pub actions: Vec<(String, usize)>,
    pub top_rejects: Vec<(String, usize)>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TileLossRank {
    pub tile_id: String,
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
    pub worst_tiles: Vec<TileLossRank>,
    pub stop_reasons: Vec<(String, usize)>,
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

/// Canonical Stall Hotspot & telemetry analysis shared by `wf-dev replay` and live `TraceReport` (ADR-0015).
pub fn analyze_frames(frames: &[DecisionFrame], routes: &[RouteSnapshot]) -> ReplaySummaryReport {
    use std::collections::{BTreeMap, HashMap};

    if frames.is_empty() {
        return ReplaySummaryReport::default();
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

    let mut phases: Vec<ReplayPhaseStats> = Vec::new();
    let mut tile_map: BTreeMap<String, (f32, f32)> = BTreeMap::new();
    let mut action_counts: HashMap<String, usize> = HashMap::new();
    let mut reject_counts: HashMap<String, usize> = HashMap::new();
    let mut cam_vels: Vec<f32> = Vec::with_capacity(frames.len());
    let mut cam_accels: Vec<f32> = Vec::with_capacity(frames.len());

    for (i, f) in frames.iter().enumerate() {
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
        if !f.tile_id.is_empty() {
            let e = tile_map.entry(f.tile_id.clone()).or_insert((0.0, 0.0));
            e.0 += dt;
            e.1 += step_clean;
        }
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

    let mut hotspots: Vec<ReplayHotspot> = Vec::new();
    let mut tile_hotspots: HashMap<String, (f32, usize)> = HashMap::new();
    for (s, e) in raw_spans {
        let dur_s = frames[e].t_ms.saturating_sub(frames[s].t_ms) as f32 / 1000.0;
        if dur_s < 3.0 {
            continue;
        }
        let slice = &frames[s..=e];
        let mut span_dist = 0.0f32;
        let mut has_gap = false;
        let mut aiming_n = 0usize;
        let mut close_blk_n = 0usize;
        let mut barrier_n = 0usize;
        let mut no_route_n = 0usize;
        let mut acts: HashMap<String, usize> = HashMap::new();
        let mut rejs: HashMap<String, usize> = HashMap::new();
        let mut tile_votes: HashMap<&str, usize> = HashMap::new();
        let mut phase_votes: HashMap<&str, usize> = HashMap::new();

        for (k, f) in slice.iter().enumerate() {
            if k > 0 {
                let dt_ms = f.t_ms.saturating_sub(slice[k - 1].t_ms);
                if dt_ms > 500 {
                    has_gap = true;
                }
                let d = d3_pos(slice[k - 1].player, f.player);
                if d < 25.0 {
                    span_dist += d;
                }
            }
            if f.aiming {
                aiming_n += 1;
            }
            if f.close_block {
                close_blk_n += 1;
            }
            if f.active_barrier.is_some() {
                barrier_n += 1;
            }
            if routes.get(f.route_version as usize).is_some_and(|r| r.pts.is_empty()) {
                no_route_n += 1;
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
            if !f.tile_id.is_empty() {
                *tile_votes.entry(f.tile_id.as_str()).or_default() += 1;
            }
            if !f.phase.is_empty() {
                *phase_votes.entry(f.phase.as_str()).or_default() += 1;
            }
        }
        let net_disp = d3_pos(slice[0].player, slice[slice.len() - 1].player);
        let avg_span_spd = span_dist / dur_s.max(0.1);
        if net_disp >= 2.5 && avg_span_spd >= 3.5 {
            continue;
        }
        let n = slice.len().max(1);
        let dominant_reason = if has_gap {
            "attach_gap"
        } else if no_route_n * 2 >= n {
            "no_route"
        } else if barrier_n * 4 >= n {
            "door_wait"
        } else if aiming_n * 5 >= n * 2 {
            "combat_aim"
        } else if close_blk_n * 2 >= n {
            "wall_pin"
        } else {
            "oscillation"
        }
        .to_owned();

        let tile_id = tile_votes
            .into_iter()
            .max_by_key(|&(_, v)| v)
            .map(|(k, _)| k.to_owned())
            .unwrap_or_default();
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

        if !tile_id.is_empty() {
            let te = tile_hotspots.entry(tile_id.clone()).or_insert((0.0, 0));
            te.0 += dur_s;
            te.1 += 1;
        }
        let mid = &slice[slice.len() / 2];
        hotspots.push(ReplayHotspot {
            idx: hotspots.len() + 1,
            t_start_s: slice[0].t_ms as f32 / 1000.0,
            t_end_s: slice[slice.len() - 1].t_ms as f32 / 1000.0,
            ts_start_ms: slice[0].ts_ms,
            ts_end_ms: slice[slice.len() - 1].ts_ms,
            lost_s: dur_s,
            tile_id,
            pos: mid.player,
            phase,
            dominant_reason,
            top_action,
            top_reject,
        });
    }
    hotspots.sort_by(|a, b| b.lost_s.total_cmp(&a.lost_s));
    for (i, h) in hotspots.iter_mut().enumerate() {
        h.idx = i + 1;
    }

    let stuck_s: f32 = hotspots.iter().map(|h| h.lost_s).sum();
    let mut tiles: Vec<ReplayTileStats> = tile_map
        .into_iter()
        .map(|(tile_id, (dur, dist))| {
            let (lost_s, hotspot_count) = tile_hotspots.get(&tile_id).copied().unwrap_or((0.0, 0));
            ReplayTileStats {
                tile_id,
                duration_s: dur,
                distance_m: dist,
                avg_speed: if dur > 0.05 { dist / dur } else { 0.0 },
                lost_s,
                hotspot_count,
            }
        })
        .collect();
    tiles.sort_by(|a, b| b.lost_s.total_cmp(&a.lost_s).then_with(|| a.avg_speed.total_cmp(&b.avg_speed)));

    let mut actions: Vec<(String, usize)> = action_counts.into_iter().collect();
    actions.sort_by(|a, b| b.1.cmp(&a.1));
    let mut top_rejects: Vec<(String, usize)> = reject_counts.into_iter().collect();
    top_rejects.sort_by(|a, b| b.1.cmp(&a.1));
    top_rejects.truncate(10);

    let avg_speed = if duration_s > 0.05 { distance_m / duration_s } else { 0.0 };
    let net_dur = (duration_s - kneel_s).max(0.05);
    let net_speed = distance_m / net_dur;
    let cam_accel_max = cam_accels.iter().copied().fold(0.0f32, f32::max);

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
        cam_vel_p95: pct_sorted(&mut cam_vels, 0.95),
        cam_accel_p95: pct_sorted(&mut cam_accels, 0.95),
        cam_accel_max,
        phases,
        tiles,
        hotspots,
        actions,
        top_rejects,
    }
}

/// Fast frames-only replay analyzer (skips loading `world.wfs` so batch over 30 runs takes < 0.5 s).
pub fn analyze_replay_dir(dir: &Path) -> Result<(ReplayMeta, ReplaySummaryReport), String> {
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
    let report = analyze_frames(&frames, &routes);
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
    let mut stop_map: HashMap<String, usize> = HashMap::new();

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
        *stop_map.entry(meta.stop_reason.clone()).or_default() += 1;

        for h in &rep.hotspots {
            if h.tile_id.is_empty() {
                continue;
            }
            let agg = tile_aggs.entry(h.tile_id.clone()).or_insert_with(|| TileAgg {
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

    let mut worst_tiles: Vec<TileLossRank> = tile_aggs
        .into_iter()
        .map(|(tile_id, a)| {
            let dominant_reason = a
                .reasons
                .into_iter()
                .max_by_key(|(_, v)| *v)
                .map(|(k, _)| k)
                .unwrap_or_default();
            TileLossRank {
                tile_id,
                total_lost_s: a.lost_s,
                runs_affected: a.runs.len(),
                hotspot_count: a.hotspots,
                dominant_reason,
                sample_run_id: a.worst_run.1,
            }
        })
        .collect();
    worst_tiles.sort_by(|a, b| b.total_lost_s.total_cmp(&a.total_lost_s));

    let mut stop_reasons: Vec<(String, usize)> = stop_map.into_iter().collect();
    stop_reasons.sort_by(|a, b| b.1.cmp(&a.1));

    let n = runs.len() as f32;
    BatchReport {
        runs_analyzed: runs.len(),
        completed,
        anomalies,
        avg_duration_s: dur_sum / n,
        avg_speed: spd_sum / n,
        total_lost_s,
        total_attach_gaps,
        worst_tiles,
        stop_reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nav::{Nav, RawMesh};
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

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

    fn dummy_scene(name: &str, nav_size: f32) -> SceneDump {
        let nav = Nav::build(&[RawMesh {
            verts: vec![
                [0.0, 0.0, 0.0],
                [nav_size, 0.0, 0.0],
                [nav_size, 0.0, nav_size],
                [0.0, 0.0, nav_size],
            ],
            edges: vec![
                [0, 1, 0, 0xFFFF],
                [1, 2, 0, 0xFFFF],
                [2, 0, 0, 1],
                [2, 3, 1, 0xFFFF],
                [3, 0, 1, 0xFFFF],
            ],
        }]);
        SceneDump {
            name: name.into(),
            tile_id: Some("tile_a".into()),
            incident_kind: None,
            ts_ms: 1000,
            player: [1.0, 0.0, 1.0],
            matrix: [0.0; 16],
            phase: "Capture".into(),
            nav: nav.export_snap_box([-1.0, -2.0, -1.0], [nav_size + 1.0, 4.0, nav_size + 1.0]),
            collision: None,
            view: None,
            visual: None,
            route_pts: vec![[1.0, 0.0, 1.0], [nav_size - 1.0, 0.0, nav_size - 1.0]],
            route_jumps: vec![false],
            stop: Some([nav_size - 1.0, 0.0, nav_size - 1.0]),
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
    fn loads_legacy_wfscene_and_supports_2d_click_to_seek_and_events() {
        let root = temp_store_dir("legacy");
        let scene_path = root.join("inc.wfscene");
        let mut dump = dummy_scene("inc_tile", 15.0);
        dump.incident_kind = Some("stuck".into());
        dump.trace_samples = vec![
            crate::dev_proto::TraceSample {
                ts_ms: 1000, t_s: 0.0, player: [1.0, 0.0, 1.0], speed: 8.0, grounded: true,
                has_route: true, stuck: false, backtracking: false, close_block: false, aiming: false,
                bj_clear: 12.0, roll_clear: 8.0, stop_dist: 14.0, keys: [true, false, false, false, true],
                action: "Sprint".into(), phase: "Capture".into(), bj_reject: String::new(),
                aim_reject: String::new(), tile_id: "t1".into(), goal_angle_deg: 0.0, leg_idx: 0,
                ceil_ok: true, arc_ok: true, route_mode: "static".into(), route_gen: 1,
                cam_vel: 0.0, cam_accel: 0.0, dyn_obs_near: 0,
            },
            crate::dev_proto::TraceSample {
                ts_ms: 1200, t_s: 0.2, player: [9.0, 0.0, 9.0], speed: 0.5, grounded: true,
                has_route: true, stuck: true, backtracking: false, close_block: true, aiming: false,
                bj_clear: 1.0, roll_clear: 1.0, stop_dist: 5.0, keys: [true, false, false, false, false],
                action: "Stuck".into(), phase: "Capture".into(), bj_reject: "close_block".into(),
                aim_reject: String::new(), tile_id: "t2".into(), goal_angle_deg: 45.0, leg_idx: 1,
                ceil_ok: true, arc_ok: false, route_mode: "static".into(), route_gen: 1,
                cam_vel: 1.0, cam_accel: 2.0, dyn_obs_near: 1,
            },
        ];
        dump.save(&scene_path).unwrap();

        let loaded = ReplayStore::load(&scene_path).unwrap();
        assert!(loaded.is_legacy_scene);
        assert_eq!(loaded.frames.len(), 2);
        assert!(loaded.events.iter().any(|e| e.kind == "stuck"));
        assert!(loaded.events.iter().any(|e| e.kind == "tile_change"));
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
    fn loads_wfs2_replay_with_legacy_wfn1_portals_and_wfn2_ballistic_links() {
        let root = temp_store_dir("wfs2_wfn1_compat");

        // 1. Hand-craft a legacy WFS2 .wfscene containing a WFN1 NavSnap with a non-empty portals block.
        let mut wfn1 = Vec::new();
        wfn1.extend_from_slice(b"WFN1");
        let pu32 = |o: &mut Vec<u8>, v: u32| o.extend_from_slice(&v.to_le_bytes());
        let pv3 = |o: &mut Vec<u8>, p: [f32; 3]| {
            for c in p {
                o.extend_from_slice(&c.to_le_bytes());
            }
        };
        pu32(&mut wfn1, 1); // links
        pu32(&mut wfn1, 0); // entity_links
        pu32(&mut wfn1, 0); // drop_links
        pu32(&mut wfn1, 2); // mid len
        pv3(&mut wfn1, [0.0, 0.0, 0.0]);
        pv3(&mut wfn1, [4.0, 2.0, 0.0]);
        pu32(&mut wfn1, 0); // ends
        pu32(&mut wfn1, 2); // adj len
        pu32(&mut wfn1, 0);
        pu32(&mut wfn1, 0);
        pu32(&mut wfn1, 0); // tris
        pu32(&mut wfn1, 0); // boundary
        pu32(&mut wfn1, 2); // comp len
        pu32(&mut wfn1, 0);
        pu32(&mut wfn1, 0);
        pu32(&mut wfn1, 1); // jump_edges
        pu32(&mut wfn1, 0);
        pu32(&mut wfn1, 1);
        pu32(&mut wfn1, 0); // tele_edges
        pu32(&mut wfn1, 1); // legacy portals block (1 entry)
        pu32(&mut wfn1, 0);
        pu32(&mut wfn1, 1);
        pv3(&mut wfn1, [2.0, 2.2, 0.0]);
        pu32(&mut wfn1, 0); // exempt_boxes

        let meta_json = serde_json::json!({
            "name": "legacy_wfn1_scene",
            "ts_ms": 1000u64,
            "player": [0.0, 0.0, 0.0],
            "matrix": vec![0.0f32; 16],
            "phase": "Capture",
            "route_pts": [],
            "route_jumps": [],
            "stop": null,
            "trace_samples": []
        });
        let meta_bytes = serde_json::to_vec(&meta_json).unwrap();
        let mut wfs2 = Vec::new();
        wfs2.extend_from_slice(b"WFS2");
        pu32(&mut wfs2, meta_bytes.len() as u32);
        wfs2.extend_from_slice(&meta_bytes);
        pu32(&mut wfs2, wfn1.len() as u32);
        wfs2.extend_from_slice(&wfn1);
        pu32(&mut wfs2, 0); // collision
        pu32(&mut wfs2, 0); // view
        pu32(&mut wfs2, 0); // visual

        let legacy_path = root.join("legacy_wfn1.wfscene");
        fs::write(&legacy_path, &wfs2).unwrap();
        let loaded_legacy = ReplayStore::load(&legacy_path)
            .expect("WFS2 replay containing legacy WFN1 portal_links must deserialize cleanly");
        assert_eq!(loaded_legacy.worlds.len(), 1);
        assert!(loaded_legacy.worlds[0].nav.ballistic_links().is_empty());

        // 2. Roundtrip a WFS2 scene carrying WFN2 ballistic_links.
        let make_grid = |x0: f32, y: f32, z0: f32, w: usize, h: usize| -> RawMesh {
            let verts: Vec<[f32; 3]> = (0..=h)
                .flat_map(|j| (0..=w).map(move |i| [x0 + i as f32, y, z0 + j as f32]))
                .collect();
            let vi = |i: usize, j: usize| (j * (w + 1) + i) as u16;
            let mut owners: std::collections::HashMap<(u16, u16), Vec<u16>> = std::collections::HashMap::new();
            let mut tri_idx = 0u16;
            for j in 0..h {
                for i in 0..w {
                    for tri in [
                        [vi(i, j), vi(i + 1, j), vi(i + 1, j + 1)],
                        [vi(i, j), vi(i + 1, j + 1), vi(i, j + 1)],
                    ] {
                        for k in 0..3 {
                            let (a, b) = (tri[k], tri[(k + 1) % 3]);
                            owners.entry((a.min(b), a.max(b))).or_default().push(tri_idx);
                        }
                        tri_idx += 1;
                    }
                }
            }
            let edges = owners
                .into_iter()
                .map(|((a, b), o)| [a, b, o[0], *o.get(1).unwrap_or(&0xFFFF)])
                .collect();
            RawMesh { verts, edges }
        };
        let low = make_grid(0.0, 0.0, 0.0, 6, 6);
        let high = make_grid(0.0, 3.0, 6.4, 6, 4);
        let nav = Nav::build_linked_geom(&[low, high], &[], None);
        let mut dump = dummy_scene("wfn2_ballistic", 10.0);
        dump.nav = nav.export_snap();
        assert!(!dump.nav.ballistic_links().is_empty(), "two-tier floor must produce ballistic links");
        let wfn2_path = root.join("wfn2_ballistic.wfscene");
        dump.save(&wfn2_path).unwrap();

        let loaded_wfn2 = ReplayStore::load(&wfn2_path).unwrap();
        assert_eq!(
            loaded_wfn2.worlds[0].nav.ballistic_links().len(),
            dump.nav.ballistic_links().len(),
            "WFS2/WFN2 roundtrip must preserve all ballistic Parkour Links"
        );
        let _ = fs::remove_dir_all(&root);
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
                tile_id: "tile_kneel".into(),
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
                tile_id: "tile_fast".into(),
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
                tile_id: "tile_bad".into(),
                action: "Sprint { dir: [1.0, 0.0] }".into(),
                bj_reject: "wall_clip".into(),
                ..Default::default()
            });
        }
        let rep = analyze_frames(&frames, &[]);
        assert_eq!(rep.hotspots.len(), 1, "only tile_bad should be a Stall Hotspot");
        assert_eq!(rep.hotspots[0].tile_id, "tile_bad");
        assert_eq!(rep.hotspots[0].dominant_reason, "wall_pin");
        assert_eq!(rep.hotspots[0].top_action, "Sprint");
        assert_eq!(rep.hotspots[0].top_reject, "wall_clip");
        assert!(rep.hotspots[0].lost_s >= 4.5);
    }
}

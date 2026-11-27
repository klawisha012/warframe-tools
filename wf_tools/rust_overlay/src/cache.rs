//! Персистентный бинарный дисковый кэш (`%LOCALAPPDATA%\warframe-overlay\cache\<build>`) с 3 слоями:
//! 1. `meshes/<hash>.bin` — PhysX `Mesh` (треугольники + готовый BVH) по хэшу геометрии;
//! 2. `tiles/<tile_id>.bin` — локальные тайлы NavMesh (`tile_id = sha256(local_verts, local_edges)`);
//! 3. `knowledge/<tile_id>.json` — память комнат (`tile_knowledge`: локальные avoid-зоны с порогом 2+ хитов, статистика скорости);
//! а также `last_run/` (авто-дампы проблемных тайлов последнего забега, чистятся каждый забег) и `pinned/` (закреплённые регрессии).
#![allow(dead_code)]

use crate::geometry::Mesh;
use crate::nav::RawMesh;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub const CACHE_CAP_BYTES: u64 = 512 * 1024 * 1024;
const MESH_MAGIC: &[u8; 4] = b"WFM1";
const TILE_MAGIC: &[u8; 4] = b"WFT1";
pub const AUTO_AVOID_MIN_HITS: u32 = 2;
const AVOID_MERGE_R: f32 = 2.5;
const MAX_AVOID_PER_TILE: usize = 16;

/// Идентификатор сборки игры для авто-инвалидации кэша при патче Warframe.
pub const BUILD_TAG: &str = "dae100202115919c";

/// Размещение одной комнаты (`LevelInfo`) в текущем процедурном сиде миссии.
#[derive(Clone, Debug)]
pub struct TilePlacement {
    pub tile_id: String,
    /// Матрица `local -> world` (row-major как в `reader.rs`: `x*m[0..3] + y*m[4..7] + z*m[8..11] + m[12..15]`).
    pub matrix: [f32; 16],
    /// Обратная матрица `world -> local` для проекции позиции игрока/инцидентов в локальные координаты тайла.
    pub inv_matrix: [f32; 16],
    pub world_lo: [f32; 3],
    pub world_hi: [f32; 3],
    pub verts_n: u32,
    pub edges_n: u32,
}

impl TilePlacement {
    pub fn local_to_world(&self, p: [f32; 3]) -> [f32; 3] {
        mul_row_mat4(&self.matrix, p)
    }

    pub fn world_to_local(&self, p: [f32; 3]) -> [f32; 3] {
        mul_row_mat4(&self.inv_matrix, p)
    }

    pub fn contains_world(&self, p: [f32; 3], margin: f32) -> bool {
        p[0] >= self.world_lo[0] - margin
            && p[0] <= self.world_hi[0] + margin
            && p[1] >= self.world_lo[1] - margin
            && p[1] <= self.world_hi[1] + margin
            && p[2] >= self.world_lo[2] - margin
            && p[2] <= self.world_hi[2] + margin
    }

    pub fn volume(&self) -> f32 {
        let dx = (self.world_hi[0] - self.world_lo[0]).max(0.1);
        let dy = (self.world_hi[1] - self.world_lo[1]).max(0.1);
        let dz = (self.world_hi[2] - self.world_lo[2]).max(0.1);
        dx * dy * dz
    }
}

/// Текущие размещённые тайлы загруженного уровня.
pub static ACTIVE_TILES: RwLock<Vec<TilePlacement>> = RwLock::new(Vec::new());

/// Счётчики попаданий/промахов персистентного кэша за сессию.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct CacheRuntimeStats {
    pub mesh_disk_hits: u64,
    pub mesh_disk_misses: u64,
    pub tile_disk_hits: u64,
    pub tile_disk_misses: u64,
}

// H7.10: lock-free AtomicU64 счётчики без Mutex-контенции при параллельной загрузке кэша.
static STAT_MESH_HITS: AtomicU64 = AtomicU64::new(0);
static STAT_MESH_MISSES: AtomicU64 = AtomicU64::new(0);
static STAT_TILE_HITS: AtomicU64 = AtomicU64::new(0);
static STAT_TILE_MISSES: AtomicU64 = AtomicU64::new(0);
static LAST_TILE_IDX: AtomicUsize = AtomicUsize::new(usize::MAX);
static LAST_LOCATE_POS: RwLock<Option<[f32; 3]>> = RwLock::new(None);

pub fn runtime_stats() -> CacheRuntimeStats {
    CacheRuntimeStats {
        mesh_disk_hits: STAT_MESH_HITS.load(Ordering::Relaxed),
        mesh_disk_misses: STAT_MESH_MISSES.load(Ordering::Relaxed),
        tile_disk_hits: STAT_TILE_HITS.load(Ordering::Relaxed),
        tile_disk_misses: STAT_TILE_MISSES.load(Ordering::Relaxed),
    }
}

pub fn set_active_tiles(tiles: Vec<TilePlacement>) {
    LAST_TILE_IDX.store(usize::MAX, Ordering::Relaxed);
    *ACTIVE_TILES.write().unwrap() = tiles;
}

pub fn active_tiles() -> Vec<TilePlacement> {
    ACTIVE_TILES.read().unwrap().clone()
}

/// Находит тайл, внутри AABB которого находится мировая точка `p` (H7.16: O(1) fast-path по последнему тайлу).
pub fn locate_tile(p: [f32; 3]) -> Option<(TilePlacement, [f32; 3])> {
    if let Ok(mut lp) = LAST_LOCATE_POS.try_write() { *lp = Some(p); }
    let tiles = ACTIVE_TILES.read().unwrap();
    let last = LAST_TILE_IDX.load(Ordering::Relaxed);
    if let Some(t) = tiles.get(last) {
        if t.contains_world(p, 1.0) && !tiles.iter().enumerate().any(|(i, o)| i != last && o.contains_world(p, 1.5) && o.volume() < t.volume()) {
            return Some((t.clone(), t.world_to_local(p)));
        }
    }
    let (idx, best) = tiles
        .iter()
        .enumerate()
        .filter(|(_, t)| t.contains_world(p, 1.5))
        .min_by(|(_, a), (_, b)| a.volume().total_cmp(&b.volume()))
        .or_else(|| {
            tiles
                .iter()
                .enumerate()
                .filter(|(_, t)| t.contains_world(p, 8.0))
                .min_by(|(_, a), (_, b)| a.volume().total_cmp(&b.volume()))
        })?;
    LAST_TILE_IDX.store(idx, Ordering::Relaxed);
    Some((best.clone(), best.world_to_local(p)))
}

// ---------- Пути и лимит диска ----------

pub fn cache_root() -> PathBuf {
    if let Ok(custom) = std::env::var("WF_CACHE_DIR") {
        if !custom.is_empty() {
            return PathBuf::from(custom).join(BUILD_TAG);
        }
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("warframe-overlay").join("cache").join(BUILD_TAG)
}

pub fn meshes_dir() -> PathBuf { cache_root().join("meshes") }
pub fn tiles_dir() -> PathBuf { cache_root().join("tiles") }
pub fn clearance_dir() -> PathBuf { cache_root().join("clearance") }
pub fn surfaces_dir() -> PathBuf { cache_root().join("surfaces") }
pub fn knowledge_dir() -> PathBuf { cache_root().join("knowledge") }
pub fn last_run_dir() -> PathBuf { cache_root().join("last_run") }
pub fn pinned_dir() -> PathBuf { cache_root().join("pinned") }

// H7.3: RAM-кэш `TileSurfaceGraph` и `ClearanceField` по `tile_id` между миссиями (< 0.1 мс повторный старт).
fn surface_ram() -> &'static RwLock<HashMap<String, Arc<crate::geometry::TileSurfaceGraph>>> {
    static MAP: OnceLock<RwLock<HashMap<String, Arc<crate::geometry::TileSurfaceGraph>>>> = OnceLock::new();
    MAP.get_or_init(|| RwLock::new(HashMap::new()))
}

fn clearance_ram() -> &'static RwLock<HashMap<String, Arc<crate::geometry::ClearanceField>>> {
    static MAP: OnceLock<RwLock<HashMap<String, Arc<crate::geometry::ClearanceField>>>> = OnceLock::new();
    MAP.get_or_init(|| RwLock::new(HashMap::new()))
}

fn mesh_ram() -> &'static RwLock<HashMap<String, Arc<Mesh>>> {
    static MAP: OnceLock<RwLock<HashMap<String, Arc<Mesh>>>> = OnceLock::new();
    MAP.get_or_init(|| RwLock::new(HashMap::new()))
}

pub fn load_surface_graph(tile_id: &str) -> Option<crate::geometry::TileSurfaceGraph> {
    if let Some(sg) = surface_ram().read().unwrap().get(tile_id) {
        return Some((**sg).clone());
    }
    let path = surfaces_dir().join(format!("{tile_id}.bin"));
    let bytes = std::fs::read(path).ok()?;
    let sg = crate::geometry::TileSurfaceGraph::from_bytes(&bytes)?;
    let mut g = surface_ram().write().unwrap();
    if g.len() < 512 {
        g.insert(tile_id.to_owned(), Arc::new(sg.clone()));
    }
    Some(sg)
}

pub fn save_surface_graph(tile_id: &str, sg: &crate::geometry::TileSurfaceGraph) {
    {
        let mut g = surface_ram().write().unwrap();
        if g.len() < 512 {
            g.insert(tile_id.to_owned(), Arc::new(sg.clone()));
        }
    }
    let dir = surfaces_dir();
    if std::fs::create_dir_all(&dir).is_err() { return; }
    let tmp = dir.join(format!("{tile_id}.bin.tmp"));
    let dst = dir.join(format!("{tile_id}.bin"));
    if std::fs::write(&tmp, sg.to_bytes()).is_ok() {
        let _ = std::fs::rename(&tmp, &dst);
    }
}

/// Статус потайлового кэша `PhysX Surface Graph`: `(cached, building, total)`.
static SURFACE_STATUS: RwLock<(usize, usize, usize)> = RwLock::new((0, 0, 0));
static SURFACE_EPOCH: AtomicU64 = AtomicU64::new(0);
static CLEARANCE_EPOCH: AtomicU64 = AtomicU64::new(0);

pub fn surface_build_status() -> (usize, usize, usize) {
    *SURFACE_STATUS.read().unwrap()
}

/// Синхронно параллельно загружает тёплые `PhysX Surface Graph` (`rayon`, RAM+диск, H7.3/H7.6),
/// а холодные тайлы сортирует по близости к игроку (H7.7) и достраивает в фоне с отменой по `SURFACE_EPOCH`.
pub fn build_world_surfaces(
    placements: Vec<TilePlacement>,
    local_verts: Vec<Vec<[f32; 3]>>,
    geom: Arc<crate::geometry::Geometry>,
    on_complete: impl Fn(Vec<(TilePlacement, Arc<crate::geometry::TileSurfaceGraph>)>) + Send + Sync + 'static,
) -> Vec<(TilePlacement, Arc<crate::geometry::TileSurfaceGraph>)> {
    use rayon::prelude::*;
    let epoch = SURFACE_EPOCH.fetch_add(1, Ordering::SeqCst) + 1;
    let total = placements.len();
    let pairs: Vec<_> = placements.into_iter().zip(local_verts.into_iter()).collect();
    let loaded: Vec<_> = pairs
        .into_par_iter()
        .map(|(tp, verts)| {
            let hit = load_surface_graph(&tp.tile_id).map(Arc::new);
            (tp, verts, hit)
        })
        .collect();
    let mut ready = Vec::new();
    let mut cold = Vec::new();
    for (tp, verts, hit) in loaded {
        if let Some(sg) = hit {
            ready.push((tp, sg));
        } else {
            cold.push((tp, verts));
        }
    }
    *SURFACE_STATUS.write().unwrap() = (ready.len(), cold.len(), total);
    let initial = ready.clone();
    if cold.is_empty() {
        return initial;
    }
    if let Some(p) = *LAST_LOCATE_POS.read().unwrap() {
        cold.sort_by(|(a, _), (b, _)| {
            let ca = [0.5 * (a.world_lo[0] + a.world_hi[0]), 0.5 * (a.world_lo[1] + a.world_hi[1]), 0.5 * (a.world_lo[2] + a.world_hi[2])];
            let cb = [0.5 * (b.world_lo[0] + b.world_hi[0]), 0.5 * (b.world_lo[1] + b.world_hi[1]), 0.5 * (b.world_lo[2] + b.world_hi[2])];
            d3(ca, p).total_cmp(&d3(cb, p))
        });
    }
    std::thread::spawn(move || {
        let mut all = ready;
        let mut remaining = cold.len();
        for (tp, verts) in cold {
            if SURFACE_EPOCH.load(Ordering::SeqCst) != epoch {
                return;
            }
            let sg = crate::geometry::TileSurfaceGraph::build_for_tile(&tp, &verts, &geom);
            save_surface_graph(&tp.tile_id, &sg);
            all.push((tp, Arc::new(sg)));
            remaining = remaining.saturating_sub(1);
            *SURFACE_STATUS.write().unwrap() = (all.len(), remaining, total);
        }
        if SURFACE_EPOCH.load(Ordering::SeqCst) == epoch {
            on_complete(all);
        }
    });
    initial
}

pub fn load_clearance(tile_id: &str) -> Option<crate::geometry::ClearanceField> {
    if let Some(cf) = clearance_ram().read().unwrap().get(tile_id) {
        return Some((**cf).clone());
    }
    let path = clearance_dir().join(format!("{tile_id}.bin"));
    let bytes = std::fs::read(path).ok()?;
    let cf = crate::geometry::ClearanceField::from_bytes(&bytes)?;
    let mut g = clearance_ram().write().unwrap();
    if g.len() < 512 {
        g.insert(tile_id.to_owned(), Arc::new(cf.clone()));
    }
    Some(cf)
}

/// Атомарное сохранение `WFC1` через `.bin.tmp` + `rename` (H7.9).
pub fn save_clearance(tile_id: &str, cf: &crate::geometry::ClearanceField) {
    {
        let mut g = clearance_ram().write().unwrap();
        if g.len() < 512 {
            g.insert(tile_id.to_owned(), Arc::new(cf.clone()));
        }
    }
    let dir = clearance_dir();
    if std::fs::create_dir_all(&dir).is_err() { return; }
    let tmp = dir.join(format!("{tile_id}.bin.tmp"));
    let dst = dir.join(format!("{tile_id}.bin"));
    if std::fs::write(&tmp, cf.to_bytes()).is_ok() {
        let _ = std::fs::rename(&tmp, &dst);
    }
}

/// Загружает тёплые `Clearance Field` параллельно (H7.3/H7.6) и достраивает холодные в фоне с отменой `CLEARANCE_EPOCH` (H7.7/H7.8).
pub fn build_world_clearance(
    placements: Vec<TilePlacement>,
    local_verts: Vec<Vec<[f32; 3]>>,
    geom: Arc<crate::geometry::Geometry>,
    on_update: impl Fn(Arc<crate::geometry::WorldClearance>) + Send + Sync + 'static,
) {
    use rayon::prelude::*;
    let epoch = CLEARANCE_EPOCH.fetch_add(1, Ordering::SeqCst) + 1;
    let pairs: Vec<_> = placements.into_iter().zip(local_verts.into_iter()).collect();
    let loaded: Vec<_> = pairs
        .into_par_iter()
        .map(|(tp, verts)| {
            let hit = load_clearance(&tp.tile_id).map(Arc::new);
            (tp, verts, hit)
        })
        .collect();
    let mut ready = Vec::new();
    let mut cold = Vec::new();
    for (tp, verts, hit) in loaded {
        if let Some(cf) = hit {
            ready.push((tp, cf));
        } else {
            cold.push((tp, verts));
        }
    }
    if !ready.is_empty() {
        on_update(Arc::new(crate::geometry::WorldClearance { tiles: ready.clone() }));
    }
    if cold.is_empty() {
        return;
    }
    if let Some(p) = *LAST_LOCATE_POS.read().unwrap() {
        cold.sort_by(|(a, _), (b, _)| {
            let ca = [0.5 * (a.world_lo[0] + a.world_hi[0]), 0.5 * (a.world_lo[1] + a.world_hi[1]), 0.5 * (a.world_lo[2] + a.world_hi[2])];
            let cb = [0.5 * (b.world_lo[0] + b.world_hi[0]), 0.5 * (b.world_lo[1] + b.world_hi[1]), 0.5 * (b.world_lo[2] + b.world_hi[2])];
            d3(ca, p).total_cmp(&d3(cb, p))
        });
    }
    std::thread::spawn(move || {
        let mut all = ready;
        for (tp, verts) in cold {
            if CLEARANCE_EPOCH.load(Ordering::SeqCst) != epoch {
                return;
            }
            let cf = crate::geometry::ClearanceField::build_for_tile(&tp, &verts, &geom);
            save_clearance(&tp.tile_id, &cf);
            all.push((tp, Arc::new(cf)));
            if CLEARANCE_EPOCH.load(Ordering::SeqCst) == epoch {
                on_update(Arc::new(crate::geometry::WorldClearance { tiles: all.clone() }));
            }
        }
    });
}

/// Очищает авто-дампы предыдущего забега (`last_run/`), чтобы диск не раздувался.
pub fn clear_last_run_dir() {
    let dir = last_run_dir();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_file() {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

/// Поддерживает суммарный размер кэша в пределах `cap_bytes` (H7.12: не чаще раза в 5 минут).
pub fn enforce_cache_cap(cap_bytes: u64) {
    static LAST_CAP_MS: AtomicU64 = AtomicU64::new(0);
    let now = now_ms();
    let prev = LAST_CAP_MS.load(Ordering::Relaxed);
    if prev != 0 && now.saturating_sub(prev) < 300_000 {
        return;
    }
    LAST_CAP_MS.store(now, Ordering::Relaxed);
    let mut files: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
    let mut total = 0u64;
    for dir in [meshes_dir(), tiles_dir(), clearance_dir(), surfaces_dir()] {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(md) = e.metadata() else { continue };
            if !md.is_file() { continue; }
            let sz = md.len();
            let mt = md.modified().unwrap_or(UNIX_EPOCH);
            total = total.saturating_add(sz);
            files.push((mt, sz, p));
        }
    }
    if total <= cap_bytes {
        return;
    }
    files.sort_by_key(|(mt, _, _)| *mt);
    for (_, sz, p) in files {
        if total <= cap_bytes * 9 / 10 {
            break;
        }
        if std::fs::remove_file(&p).is_ok() {
            total = total.saturating_sub(sz);
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DiskCacheSummary {
    pub root: String,
    pub mesh_files: usize,
    pub tile_files: usize,
    pub knowledge_files: usize,
    pub last_run_files: usize,
    pub pinned_files: usize,
    pub total_bytes: u64,
    pub cap_bytes: u64,
    pub runtime: CacheRuntimeStats,
}

pub fn disk_summary() -> DiskCacheSummary {
    let count_dir = |d: PathBuf| -> (usize, u64) {
        let Ok(rd) = std::fs::read_dir(d) else { return (0, 0) };
        let (mut n, mut b) = (0usize, 0u64);
        for e in rd.flatten() {
            if let Ok(md) = e.metadata() {
                if md.is_file() {
                    n += 1;
                    b = b.saturating_add(md.len());
                }
            }
        }
        (n, b)
    };
    let (mf, mb) = count_dir(meshes_dir());
    let (tf, tb) = count_dir(tiles_dir());
    let (kf, kb) = count_dir(knowledge_dir());
    let (lf, lb) = count_dir(last_run_dir());
    let (pf, pb) = count_dir(pinned_dir());
    DiskCacheSummary {
        root: cache_root().to_string_lossy().into_owned(),
        mesh_files: mf,
        tile_files: tf,
        knowledge_files: kf,
        last_run_files: lf,
        pinned_files: pf,
        total_bytes: mb + tb + kb + lb + pb,
        cap_bytes: CACHE_CAP_BYTES,
        runtime: runtime_stats(),
    }
}

// ---------- Математика 4×4 (row-vector v * M) ----------

pub fn mul_row_mat4(m: &[f32; 16], p: [f32; 3]) -> [f32; 3] {
    [
        p[0] * m[0] + p[1] * m[4] + p[2] * m[8] + m[12],
        p[0] * m[1] + p[1] * m[5] + p[2] * m[9] + m[13],
        p[0] * m[2] + p[1] * m[6] + p[2] * m[10] + m[14],
    ]
}

/// Обратная аффинная матрица 4×4 (для row-vector `v' = v * R + t`).
pub fn invert_affine_mat4(m: &[f32; 16]) -> Option<[f32; 16]> {
    let a00 = m[0]; let a01 = m[1]; let a02 = m[2];
    let a10 = m[4]; let a11 = m[5]; let a12 = m[6];
    let a20 = m[8]; let a21 = m[9]; let a22 = m[10];
    let c00 = a11 * a22 - a12 * a21;
    let c01 = -(a10 * a22 - a12 * a20);
    let c02 = a10 * a21 - a11 * a20;
    let det = a00 * c00 + a01 * c01 + a02 * c02;
    if !det.is_finite() || det.abs() < 1e-8 {
        return None;
    }
    let inv = 1.0 / det;
    let i00 = c00 * inv;
    let i01 = -(a01 * a22 - a02 * a21) * inv;
    let i02 = (a01 * a12 - a02 * a11) * inv;
    let i10 = c01 * inv;
    let i11 = (a00 * a22 - a02 * a20) * inv;
    let i12 = -(a00 * a12 - a02 * a10) * inv;
    let i20 = c02 * inv;
    let i21 = -(a00 * a21 - a01 * a20) * inv;
    let i22 = (a00 * a11 - a01 * a10) * inv;
    let (tx, ty, tz) = (m[12], m[13], m[14]);
    let itx = -(tx * i00 + ty * i10 + tz * i20);
    let ity = -(tx * i01 + ty * i11 + tz * i21);
    let itz = -(tx * i02 + ty * i12 + tz * i22);
    Some([
        i00, i01, i02, 0.0,
        i10, i11, i12, 0.0,
        i20, i21, i22, 0.0,
        itx, ity, itz, 1.0,
    ])
}

pub fn hash_hex16(parts: &[&[u8]]) -> String {
    let mut h = Sha256::new();
    for p in parts {
        h.update((p.len() as u64).to_le_bytes());
        h.update(p);
    }
    let d = h.finalize();
    let mut s = String::with_capacity(16);
    for b in &d[..8] {
        use std::fmt::Write;
        let _ = write!(s, "{b:02x}");
    }
    s
}

// ---------- Слой 1: Персистентный кэш PhysX Mesh + BVH ----------

pub fn hash_physx_mesh(nv: u32, nt: u32, wide: bool, vb: &[u8], ib: &[u8]) -> String {
    let mut hdr = [0u8; 9];
    hdr[0..4].copy_from_slice(&nv.to_le_bytes());
    hdr[4..8].copy_from_slice(&nt.to_le_bytes());
    hdr[8] = wide as u8;
    hash_hex16(&[&hdr, vb, ib])
}

pub fn load_mesh_from_disk(hash: &str) -> Option<Arc<Mesh>> {
    // H7.2: content-hash RAM-слой экономит чтение с диска при перезагрузке тех же мешей по новым адресам.
    if let Some(m) = mesh_ram().read().unwrap().get(hash) {
        STAT_MESH_HITS.fetch_add(1, Ordering::Relaxed);
        return Some(m.clone());
    }
    let path = meshes_dir().join(format!("{hash}.bin"));
    let data = std::fs::read(&path).ok()?;
    let mesh = Arc::new(Mesh::from_bvh_bytes(&data)?);
    {
        let mut g = mesh_ram().write().unwrap();
        if g.len() >= 2048 {
            // H7.20: сбрасываем неиспользуемые меши (`strong_count == 1`), чтобы RAM не росла за часы работы.
            g.retain(|_, v| Arc::strong_count(v) > 1);
        }
        if g.len() < 2048 {
            g.insert(hash.to_owned(), mesh.clone());
        }
    }
    STAT_MESH_HITS.fetch_add(1, Ordering::Relaxed);
    Some(mesh)
}

pub fn save_mesh_to_disk(hash: &str, mesh: &Mesh) {
    STAT_MESH_MISSES.fetch_add(1, Ordering::Relaxed);
    let dir = meshes_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join(format!("{hash}.bin"));
    if path.exists() {
        return;
    }
    let bytes = mesh.to_bvh_bytes(MESH_MAGIC);
    let tmp = dir.join(format!("{hash}.tmp"));
    if std::fs::write(&tmp, &bytes).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

// ---------- Слой 2: Персистентный кэш локальных тайлов NavMesh ----------

pub fn hash_local_tile(vb: &[u8], eb: &[u8]) -> String {
    hash_hex16(&[vb, eb])
}

pub fn load_tile_nav_from_disk(tile_id: &str) -> Option<RawMesh> {
    let path = tiles_dir().join(format!("{tile_id}.bin"));
    let data = std::fs::read(&path).ok()?;
    if data.len() < 12 || &data[0..4] != TILE_MAGIC {
        return None;
    }
    let nv = u32::from_le_bytes(data[4..8].try_into().ok()?) as usize;
    let ne = u32::from_le_bytes(data[8..12].try_into().ok()?) as usize;
    let expected = 12usize.checked_add(nv.checked_mul(12)?)?.checked_add(ne.checked_mul(8)?)?;
    if data.len() != expected {
        return None;
    }
    let mut off = 12;
    let mut verts = Vec::with_capacity(nv);
    for _ in 0..nv {
        let x = f32::from_le_bytes(data[off..off + 4].try_into().ok()?);
        let y = f32::from_le_bytes(data[off + 4..off + 8].try_into().ok()?);
        let z = f32::from_le_bytes(data[off + 8..off + 12].try_into().ok()?);
        verts.push([x, y, z]);
        off += 12;
    }
    let mut edges = Vec::with_capacity(ne);
    for _ in 0..ne {
        let e0 = u16::from_le_bytes(data[off..off + 2].try_into().ok()?);
        let e1 = u16::from_le_bytes(data[off + 2..off + 4].try_into().ok()?);
        let e2 = u16::from_le_bytes(data[off + 4..off + 6].try_into().ok()?);
        let e3 = u16::from_le_bytes(data[off + 6..off + 8].try_into().ok()?);
        edges.push([e0, e1, e2, e3]);
        off += 8;
    }
    STAT_TILE_HITS.fetch_add(1, Ordering::Relaxed);
    Some(RawMesh { verts, edges })
}

pub fn save_tile_nav_to_disk(tile_id: &str, raw: &RawMesh) {
    STAT_TILE_MISSES.fetch_add(1, Ordering::Relaxed);
    let dir = tiles_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join(format!("{tile_id}.bin"));
    if path.exists() {
        return;
    }
    let mut out = Vec::with_capacity(12 + raw.verts.len() * 12 + raw.edges.len() * 8);
    out.extend_from_slice(TILE_MAGIC);
    out.extend_from_slice(&(raw.verts.len() as u32).to_le_bytes());
    out.extend_from_slice(&(raw.edges.len() as u32).to_le_bytes());
    for v in &raw.verts {
        for c in v {
            out.extend_from_slice(&c.to_le_bytes());
        }
    }
    for e in &raw.edges {
        for w in e {
            out.extend_from_slice(&w.to_le_bytes());
        }
    }
    let tmp = dir.join(format!("{tile_id}.tmp"));
    if std::fs::write(&tmp, &out).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

// ---------- Слой 3: Персистентная память тайлов (`tile_knowledge`) ----------

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AvoidSpot {
    pub local_pos: [f32; 3],
    pub radius: f32,
    pub hits: u32,
    pub manual: bool,
    pub last_reason: String,
    pub last_ts_ms: u64,
}

impl Default for AvoidSpot {
    fn default() -> Self {
        Self {
            local_pos: [0.0; 3],
            radius: 3.5,
            hits: 1,
            manual: false,
            last_reason: String::new(),
            last_ts_ms: 0,
        }
    }
}

impl AvoidSpot {
    pub fn is_active(&self) -> bool {
        self.manual || self.hits >= AUTO_AVOID_MIN_HITS
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TileKnowledge {
    pub tile_id: String,
    pub visits: u32,
    pub total_time_s: f32,
    pub avg_speed: f32,
    pub best_time_s: f32,
    pub worst_time_s: f32,
    pub incidents: u32,
    pub avoid_spots: Vec<AvoidSpot>,
}

static KNOWLEDGE_MEM: RwLock<Option<HashMap<String, TileKnowledge>>> = RwLock::new(None);

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn d3(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn load_all_knowledge_disk() -> HashMap<String, TileKnowledge> {
    let mut map = HashMap::new();
    let dir = knowledge_dir();
    let Ok(rd) = std::fs::read_dir(&dir) else { return map };
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        if let Ok(txt) = std::fs::read_to_string(&p) {
            if let Ok(tk) = serde_json::from_str::<TileKnowledge>(&txt) {
                if !tk.tile_id.is_empty() {
                    map.insert(tk.tile_id.clone(), tk);
                }
            }
        }
    }
    map
}

fn save_knowledge_file(tk: &TileKnowledge) {
    let dir = knowledge_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let tmp = dir.join(format!("{}.json.tmp", tk.tile_id));
    let path = dir.join(format!("{}.json", tk.tile_id));
    if let Ok(txt) = serde_json::to_string_pretty(tk) {
        if std::fs::write(&tmp, txt).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

fn ensure_loaded() {
    if KNOWLEDGE_MEM.read().unwrap().is_some() {
        return;
    }
    let mut g = KNOWLEDGE_MEM.write().unwrap();
    if g.is_none() {
        *g = Some(load_all_knowledge_disk());
    }
}

/// Перезагружает кэш знаний с диска (для тестов при смене `WF_CACHE_DIR`).
#[cfg(test)]
pub fn reload_knowledge_for_test() {
    *KNOWLEDGE_MEM.write().unwrap() = Some(load_all_knowledge_disk());
}

pub fn list_knowledge() -> Vec<TileKnowledge> {
    ensure_loaded();
    let g = KNOWLEDGE_MEM.read().unwrap();
    let mut out: Vec<TileKnowledge> = g.as_ref().map_or(Vec::new(), |m| m.values().cloned().collect());
    out.sort_by(|a, b| b.incidents.cmp(&a.incidents).then_with(|| b.visits.cmp(&a.visits)));
    out
}

pub fn get_knowledge(tile_id: &str) -> Option<TileKnowledge> {
    ensure_loaded();
    KNOWLEDGE_MEM.read().unwrap().as_ref()?.get(tile_id).cloned()
}

/// Записывает инцидент в локальных координатах текущего тайла; авто-avoid включается при `hits >= 2`.
pub fn record_world_incident(world_pos: [f32; 3], reason: &str, radius: f32) -> Option<(String, u32)> {
    let (tile, local_pos) = locate_tile(world_pos)?;
    let hits = record_tile_incident(&tile.tile_id, local_pos, reason, radius, false);
    Some((tile.tile_id, hits))
}

/// Мгновенно (с 1-го падения) фиксирует обнаруженную `Respawn Pit` в персистентной памяти `Tile` (ADR-0006).
pub fn record_respawn_pit(world_pos: [f32; 3]) -> Option<String> {
    let (tile, local_pos) = locate_tile(world_pos)?;
    let _ = record_tile_incident(&tile.tile_id, local_pos, "respawn_pit", 4.5, true);
    Some(tile.tile_id)
}

/// Количество активных исключений `Respawn Pit` среди текущих тайлов миссии.
pub fn active_respawn_pits_count() -> usize {
    ensure_loaded();
    let tiles = ACTIVE_TILES.read().unwrap().clone();
    let g = KNOWLEDGE_MEM.read().unwrap();
    let Some(map) = g.as_ref() else { return 0 };
    tiles.iter()
        .filter_map(|t| map.get(&t.tile_id))
        .flat_map(|tk| tk.avoid_spots.iter())
        .filter(|s| s.is_active() && s.last_reason == "respawn_pit")
        .count()
}

pub fn record_tile_incident(tile_id: &str, local_pos: [f32; 3], reason: &str, radius: f32, manual: bool) -> u32 {
    ensure_loaded();
    let ts = now_ms();
    let mut g = KNOWLEDGE_MEM.write().unwrap();
    let map = g.get_or_insert_with(HashMap::new);
    let tk = map.entry(tile_id.to_owned()).or_insert_with(|| TileKnowledge {
        tile_id: tile_id.to_owned(),
        ..TileKnowledge::default()
    });
    if !manual {
        tk.incidents += 1;
    }
    let hits = if let Some(spot) = tk.avoid_spots.iter_mut().find(|s| d3(s.local_pos, local_pos) < AVOID_MERGE_R) {
        spot.hits = spot.hits.saturating_add(1);
        spot.radius = spot.radius.max(radius);
        spot.manual |= manual;
        spot.last_reason = reason.to_owned();
        spot.last_ts_ms = ts;
        spot.hits
    } else {
        let h = if manual { AUTO_AVOID_MIN_HITS } else { 1 };
        tk.avoid_spots.push(AvoidSpot {
            local_pos,
            radius,
            hits: h,
            manual,
            last_reason: reason.to_owned(),
            last_ts_ms: ts,
        });
        if tk.avoid_spots.len() > MAX_AVOID_PER_TILE {
            // Удаляем самую старую неподтверждённую точку (или самую старую вообще).
            if let Some(idx) = tk.avoid_spots.iter().position(|s| !s.is_active()) {
                tk.avoid_spots.remove(idx);
            } else {
                tk.avoid_spots.remove(0);
            }
        }
        h
    };
    save_knowledge_file(tk);
    hits
}

/// Обновляет статистику скорости и времени прохождения тайла.
pub fn record_tile_visit(tile_id: &str, duration_s: f32, avg_speed: f32) {
    if tile_id.is_empty() || duration_s < 0.25 {
        return;
    }
    ensure_loaded();
    let mut g = KNOWLEDGE_MEM.write().unwrap();
    let map = g.get_or_insert_with(HashMap::new);
    let tk = map.entry(tile_id.to_owned()).or_insert_with(|| TileKnowledge {
        tile_id: tile_id.to_owned(),
        ..TileKnowledge::default()
    });
    let prev_t = tk.total_time_s;
    tk.visits += 1;
    tk.total_time_s += duration_s;
    tk.avg_speed = if tk.total_time_s > 0.01 {
        (tk.avg_speed * prev_t + avg_speed * duration_s) / tk.total_time_s
    } else {
        avg_speed
    };
    if tk.best_time_s <= 0.0 || duration_s < tk.best_time_s {
        tk.best_time_s = duration_s;
    }
    if duration_s > tk.worst_time_s {
        tk.worst_time_s = duration_s;
    }
    save_knowledge_file(tk);
}

/// Очищает avoid-зоны для одного тайла или для всех тайлов.
pub fn clear_tile_avoid(tile_id: Option<&str>) -> usize {
    ensure_loaded();
    let mut g = KNOWLEDGE_MEM.write().unwrap();
    let Some(map) = g.as_mut() else { return 0 };
    let mut removed = 0usize;
    match tile_id {
        Some(id) => {
            if let Some(tk) = map.get_mut(id) {
                removed = tk.avoid_spots.len();
                tk.avoid_spots.clear();
                save_knowledge_file(tk);
            }
        }
        None => {
            for tk in map.values_mut() {
                removed += tk.avoid_spots.len();
                tk.avoid_spots.clear();
                save_knowledge_file(tk);
            }
        }
    }
    removed
}

/// Проецирует все подтверждённые (`manual || hits >= 2`) локальные avoid-зоны активных тайлов в мировые координаты.
pub fn persistent_world_avoid_zones() -> Vec<[f32; 3]> {
    ensure_loaded();
    let tiles = ACTIVE_TILES.read().unwrap();
    if tiles.is_empty() {
        return Vec::new();
    }
    let g = KNOWLEDGE_MEM.read().unwrap();
    let Some(map) = g.as_ref() else { return Vec::new() };
    let mut out = Vec::new();
    for tile in tiles.iter() {
        let Some(tk) = map.get(&tile.tile_id) else { continue };
        for spot in &tk.avoid_spots {
            if spot.is_active() {
                out.push(tile.local_to_world(spot.local_pos));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn affine_matrix_inverse_roundtrips_rotated_and_translated_points() {
        let (s, c) = (37.0f32).to_radians().sin_cos();
        let m = [
            c, 0.0, s, 0.0,
            0.0, 1.0, 0.0, 0.0,
            -s, 0.0, c, 0.0,
            120.5, -14.2, 48.7, 1.0,
        ];
        let inv = invert_affine_mat4(&m).unwrap();
        let local = [7.25, 3.5, -11.4];
        let world = mul_row_mat4(&m, local);
        let back = mul_row_mat4(&inv, world);
        for k in 0..3 {
            assert!((back[k] - local[k]).abs() < 1e-4, "axis {k}: {back:?} vs {local:?}");
        }
    }

    #[test]
    fn tile_knowledge_activates_avoid_only_after_two_confirmed_hits() {
        let tmp = std::env::temp_dir().join(format!("wf_cache_test_{}", now_ms()));
        std::env::set_var("WF_CACHE_DIR", &tmp);
        reload_knowledge_for_test();

        let id = "aabbccdd11223344";
        let m = [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            100.0, 5.0, 200.0, 1.0,
        ];
        let tile = TilePlacement {
            tile_id: id.into(),
            matrix: m,
            inv_matrix: invert_affine_mat4(&m).unwrap(),
            world_lo: [90.0, 0.0, 190.0],
            world_hi: [120.0, 20.0, 220.0],
            verts_n: 10,
            edges_n: 20,
        };
        set_active_tiles(vec![tile]);

        // Первый инцидент: hits=1, ещё не активен автоматически.
        let h1 = record_tile_incident(id, [2.0, 1.0, 3.0], "stuck", 3.5, false);
        assert_eq!(h1, 1);
        assert!(persistent_world_avoid_zones().is_empty(), "1 хит не должен сразу штрафовать комнату");

        // Второй инцидент рядом (< 2.5 м): hits=2, проецируется в мировые координаты (102, 6, 203).
        let h2 = record_tile_incident(id, [2.4, 1.0, 3.2], "stuck", 3.5, false);
        assert_eq!(h2, 2);
        let zones = persistent_world_avoid_zones();
        assert_eq!(zones.len(), 1);
        assert!((zones[0][0] - 102.0).abs() < 0.01 && (zones[0][1] - 6.0).abs() < 0.01 && (zones[0][2] - 203.0).abs() < 0.01);

        // Статистика и очистка.
        record_tile_visit(id, 4.5, 12.2);
        let tk = get_knowledge(id).unwrap();
        assert_eq!(tk.visits, 1);
        assert!((tk.avg_speed - 12.2).abs() < 1e-3);
        assert_eq!(clear_tile_avoid(Some(id)), 1);
        assert!(persistent_world_avoid_zones().is_empty());

        // Обнаруженная `Respawn Pit` активируется сразу с 1-го падения и видна в active_respawn_pits_count().
        assert_eq!(record_respawn_pit([105.0, 5.0, 206.0]).as_deref(), Some(id));
        assert_eq!(active_respawn_pits_count(), 1);
        assert_eq!(persistent_world_avoid_zones().len(), 1);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}

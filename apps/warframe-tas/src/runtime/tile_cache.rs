//! Non-blocking background `WFG2`/`WFN2`/`WFC1` + `Respawn Pit` tile cache worker (Ticket #60)
//! so `BrainRunner` (`20 Hz`) never touches the filesystem.

use crate::geometry::{ClearanceField, Geometry, GeometrySnap};
use crate::nav::{Nav, NavSnap};
use crate::runtime::arc_slot::ArcSlot;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

const DEFAULT_CACHE_QUEUE_CAP: usize = 256;

#[derive(Clone, Default)]
pub struct CachedTileEntry {
    pub collision: Option<Arc<Geometry>>,
    pub nav: Option<Arc<Nav>>,
    pub clearance: Option<Arc<ClearanceField>>,
}

enum TileCacheJob {
    LoadTile {
        tile_id: String,
    },
    SaveWfg2 {
        tile_id: String,
        snap: GeometrySnap,
    },
    SaveWfn2 {
        tile_id: String,
        snap: NavSnap,
    },
    SaveWfc1 {
        tile_id: String,
        clearance: ClearanceField,
    },
    RecordRespawnPit {
        world_pos: [f32; 3],
    },
    RecordIncident {
        tile_id: String,
        local_pos: [f32; 3],
        reason: String,
        radius: f32,
        manual: bool,
    },
    FlushAndShutdown,
}

pub struct AsyncTileCache {
    root: PathBuf,
    tx: SyncSender<TileCacheJob>,
    entries: Arc<ArcSlot<HashMap<String, CachedTileEntry>>>,
    dropped_jobs: Arc<AtomicU64>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl AsyncTileCache {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self::with_capacity(root, DEFAULT_CACHE_QUEUE_CAP)
    }

    pub fn with_capacity(root: impl Into<PathBuf>, queue_cap: usize) -> Self {
        let root = root.into();
        let (tx, rx) = mpsc::sync_channel(queue_cap.max(4));
        let entries = Arc::new(ArcSlot::default());
        let dropped_jobs = Arc::new(AtomicU64::new(0));
        let worker_root = root.clone();
        let worker_entries = Arc::clone(&entries);

        let handle = thread::Builder::new()
            .name("wf-tile-cache".into())
            .spawn(move || cache_worker_loop(worker_root, rx, worker_entries))
            .expect("spawn wf-tile-cache thread");

        Self {
            root,
            tx,
            entries,
            dropped_jobs,
            worker: Mutex::new(Some(handle)),
        }
    }

    pub fn default_cache() -> Self {
        Self::new(crate::cache::cache_root())
    }

    fn enqueue(&self, job: TileCacheJob) -> bool {
        match self.tx.try_send(job) {
            Ok(()) => true,
            Err(_) => {
                self.dropped_jobs.fetch_add(1, Ordering::Relaxed);
                false
            }
        }
    }

    pub fn request_load(&self, tile_id: &str) -> bool {
        if tile_id.is_empty() {
            return false;
        }
        self.enqueue(TileCacheJob::LoadTile {
            tile_id: tile_id.to_owned(),
        })
    }

    pub fn save_wfg2(&self, tile_id: &str, snap: GeometrySnap) -> bool {
        if tile_id.is_empty() {
            return false;
        }
        self.enqueue(TileCacheJob::SaveWfg2 {
            tile_id: tile_id.to_owned(),
            snap,
        })
    }

    pub fn save_wfn2(&self, tile_id: &str, snap: NavSnap) -> bool {
        if tile_id.is_empty() {
            return false;
        }
        self.enqueue(TileCacheJob::SaveWfn2 {
            tile_id: tile_id.to_owned(),
            snap,
        })
    }

    pub fn save_wfc1(&self, tile_id: &str, clearance: ClearanceField) -> bool {
        if tile_id.is_empty() {
            return false;
        }
        self.enqueue(TileCacheJob::SaveWfc1 {
            tile_id: tile_id.to_owned(),
            clearance,
        })
    }

    pub fn record_respawn_pit(&self, world_pos: [f32; 3]) -> bool {
        self.enqueue(TileCacheJob::RecordRespawnPit { world_pos })
    }

    pub fn record_tile_incident(
        &self,
        tile_id: &str,
        local_pos: [f32; 3],
        reason: &str,
        radius: f32,
        manual: bool,
    ) -> bool {
        if tile_id.is_empty() {
            return false;
        }
        self.enqueue(TileCacheJob::RecordIncident {
            tile_id: tile_id.to_owned(),
            local_pos,
            reason: reason.to_owned(),
            radius,
            manual,
        })
    }

    /// Wait-free/lock-free RAM lookup (`0` disk I/O).
    pub fn get(&self, tile_id: &str) -> Option<CachedTileEntry> {
        self.entries.load().get(tile_id).cloned()
    }

    pub fn snapshot(&self) -> Arc<HashMap<String, CachedTileEntry>> {
        self.entries.load()
    }

    pub fn dropped_jobs(&self) -> u64 {
        self.dropped_jobs.load(Ordering::Relaxed)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn flush_and_shutdown(self) {
        let _ = self.tx.send(TileCacheJob::FlushAndShutdown);
        if let Some(h) = self
            .worker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = h.join();
        }
    }
}

impl Drop for AsyncTileCache {
    fn drop(&mut self) {
        if let Some(h) = self
            .worker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = self.tx.try_send(TileCacheJob::FlushAndShutdown);
            let _ = h.join();
        }
    }
}

fn sanitize_tile_id(tile_id: &str) -> String {
    tile_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn write_atomic(dst: &Path, bytes: &[u8]) {
    let Some(parent) = dst.parent() else { return };
    if std::fs::create_dir_all(parent).is_err() {
        return;
    }
    let tmp = dst.with_extension("tmp");
    if std::fs::write(&tmp, bytes).is_ok() {
        let _ = std::fs::rename(&tmp, dst);
    }
}

fn cache_worker_loop(
    root: PathBuf,
    rx: Receiver<TileCacheJob>,
    entries_slot: Arc<ArcSlot<HashMap<String, CachedTileEntry>>>,
) {
    let mut map: HashMap<String, CachedTileEntry> = HashMap::new();
    while let Ok(job) = rx.recv() {
        match job {
            TileCacheJob::LoadTile { tile_id } => {
                let safe = sanitize_tile_id(&tile_id);
                let mut cur = map.get(&tile_id).cloned().unwrap_or_default();
                let mut changed = false;

                if cur.collision.is_none() {
                    let p = root.join("geom_wfg2").join(format!("{safe}.wfg2"));
                    if let Some(snap) = std::fs::read(&p)
                        .ok()
                        .and_then(|b| GeometrySnap::from_bytes(&b))
                    {
                        cur.collision = Some(Arc::new(Geometry::from_snap(snap)));
                        changed = true;
                    }
                }
                if cur.nav.is_none() {
                    let p = root.join("nav_wfn2").join(format!("{safe}.wfn2"));
                    if let Some(snap) = std::fs::read(&p)
                        .ok()
                        .and_then(|b| NavSnap::from_bytes(&b))
                    {
                        cur.nav = Some(Arc::new(Nav::from_snap(snap)));
                        changed = true;
                    }
                }
                if cur.clearance.is_none() {
                    let p = root.join("clearance").join(format!("{safe}.bin"));
                    if let Some(cf) = std::fs::read(&p)
                        .ok()
                        .and_then(|b| ClearanceField::from_bytes(&b))
                    {
                        cur.clearance = Some(Arc::new(cf));
                        changed = true;
                    }
                }

                if changed {
                    map.insert(tile_id, cur);
                    entries_slot.store(map.clone());
                }
            }
            TileCacheJob::SaveWfg2 { tile_id, snap } => {
                let safe = sanitize_tile_id(&tile_id);
                write_atomic(
                    &root.join("geom_wfg2").join(format!("{safe}.wfg2")),
                    &snap.to_bytes(),
                );
                let geom = Arc::new(Geometry::from_snap(snap));
                map.entry(tile_id).or_default().collision = Some(geom);
                entries_slot.store(map.clone());
            }
            TileCacheJob::SaveWfn2 { tile_id, snap } => {
                let safe = sanitize_tile_id(&tile_id);
                write_atomic(
                    &root.join("nav_wfn2").join(format!("{safe}.wfn2")),
                    &snap.to_bytes(),
                );
                let nav = Arc::new(Nav::from_snap(snap));
                map.entry(tile_id).or_default().nav = Some(nav);
                entries_slot.store(map.clone());
            }
            TileCacheJob::SaveWfc1 { tile_id, clearance } => {
                let safe = sanitize_tile_id(&tile_id);
                write_atomic(
                    &root.join("clearance").join(format!("{safe}.bin")),
                    &clearance.to_bytes(),
                );
                map.entry(tile_id).or_default().clearance = Some(Arc::new(clearance));
                entries_slot.store(map.clone());
            }
            TileCacheJob::RecordRespawnPit { world_pos } => {
                let _ = crate::cache::record_respawn_pit(world_pos);
            }
            TileCacheJob::RecordIncident {
                tile_id,
                local_pos,
                reason,
                radius,
                manual,
            } => {
                let _ =
                    crate::cache::record_tile_incident(&tile_id, local_pos, &reason, radius, manual);
            }
            TileCacheJob::FlushAndShutdown => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nav::RawMesh;

    fn temp_cache_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "wf_async_tile_cache_{tag}_{}_{}",
            std::process::id(),
            crate::replay::now_unix_ms()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn async_tile_cache_roundtrips_wfg2_wfn2_wfc1_without_blocking_caller() {
        let root = temp_cache_dir("roundtrip");
        let mut wfg2_bytes = Vec::new();
        wfg2_bytes.extend_from_slice(b"WFG2");
        wfg2_bytes.extend_from_slice(&0u32.to_le_bytes()); // skipped
        wfg2_bytes.extend_from_slice(&0u32.to_le_bytes()); // meshes
        wfg2_bytes.extend_from_slice(&0u32.to_le_bytes()); // shapes
        let geom_snap = GeometrySnap::from_bytes(&wfg2_bytes).expect("valid WFG2");
        let raw = RawMesh {
            verts: vec![
                [0.0, 0.0, 0.0],
                [4.0, 0.0, 0.0],
                [4.0, 0.0, 4.0],
                [0.0, 0.0, 4.0],
            ],
            edges: vec![
                [0, 1, 0, 0xFFFF],
                [1, 2, 0, 0xFFFF],
                [2, 0, 0, 1],
                [2, 3, 1, 0xFFFF],
                [3, 0, 1, 0xFFFF],
            ],
        };
        let nav_snap = Nav::build(&[raw]).export_snap();
        let mut wfc1_bytes = Vec::new();
        wfc1_bytes.extend_from_slice(b"WFC1");
        wfc1_bytes.extend_from_slice(&0.5f32.to_le_bytes());
        wfc1_bytes.extend_from_slice(&4.0f32.to_le_bytes());
        wfc1_bytes.extend_from_slice(&1u32.to_le_bytes());
        wfc1_bytes.extend_from_slice(&0i16.to_le_bytes());
        wfc1_bytes.extend_from_slice(&2i16.to_le_bytes());
        wfc1_bytes.extend_from_slice(&0i16.to_le_bytes());
        wfc1_bytes.push(200u8);
        let cf = ClearanceField::from_bytes(&wfc1_bytes).expect("valid WFC1");

        // Phase 1: write WFG2 + WFN2 + WFC1 asynchronously and flush worker.
        {
            let cache = AsyncTileCache::new(&root);
            assert!(cache.save_wfg2("tile_alpha", geom_snap));
            assert!(cache.save_wfn2("tile_alpha", nav_snap));
            assert!(cache.save_wfc1("tile_alpha", cf));
            cache.flush_and_shutdown();
        }

        // Verify disk files carry exact WFG2 / WFN2 / WFC1 headers.
        assert_eq!(
            &std::fs::read(root.join("geom_wfg2/tile_alpha.wfg2")).unwrap()[0..4],
            b"WFG2"
        );
        assert_eq!(
            &std::fs::read(root.join("nav_wfn2/tile_alpha.wfn2")).unwrap()[0..4],
            b"WFN2"
        );
        assert_eq!(
            &std::fs::read(root.join("clearance/tile_alpha.bin")).unwrap()[0..4],
            b"WFC1"
        );

        // Phase 2: cold-start a fresh AsyncTileCache, request async load, and read via ArcSlot.
        let cache2 = AsyncTileCache::new(&root);
        assert!(cache2.get("tile_alpha").is_none());
        assert!(cache2.request_load("tile_alpha"));
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(500);
        let loaded = loop {
            if let Some(entry) = cache2.get("tile_alpha") {
                if entry.collision.is_some() && entry.nav.is_some() && entry.clearance.is_some() {
                    break entry;
                }
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for async tile load"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(loaded.nav.as_ref().unwrap().triangles(), 2);
        assert_eq!(loaded.clearance.as_ref().unwrap().len(), 1);
        cache2.flush_and_shutdown();

        let _ = std::fs::remove_dir_all(&root);
    }
}

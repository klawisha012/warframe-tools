//! Non-blocking background `.tilegeom` capture for unseen `TilePlacement`s (#58).
//!
//! Wiring into `src/tas/engine.rs` takes ~5 lines:
//! ```ignore
//! // In TasEngine: tile_capture: TileCaptureQueue::default_dir()
//! // On world snapshot: self.tile_capture.enqueue_unseen(&world.tiles, &world.geom, &portal_positions);
//! ```

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::Arc;
use std::thread;

use wf_nav::physx::Geometry;
use wf_nav::TilePlacement;
use wf_tas_core::shortcut_cache::{
    default_tiles_dir, sanitize_tile_id, tilegeom_path, TileGeomSnapshot,
};

/// Upper cap on static collision triangles exported per tile snapshot.
const MAX_TILE_TRIS: usize = 24_000;
/// Bounded queue depth so the live loop never blocks or accumulates unbounded memory.
const QUEUE_CAPACITY: usize = 16;

struct CaptureJob {
    tile: TilePlacement,
    geom: Arc<Geometry>,
    world_portals: Vec<[f32; 3]>,
}

/// Tracks seen `tile_id`s and writes `.tilegeom` snapshots on a background worker thread.
pub struct TileCaptureQueue {
    tiles_dir: PathBuf,
    seen: HashSet<String>,
    tx: SyncSender<CaptureJob>,
}

impl TileCaptureQueue {
    /// Creates a capture queue targeting `%LOCALAPPDATA%\warframe-tas\tiles`.
    pub fn default_dir() -> Self {
        Self::new(default_tiles_dir())
    }

    /// Creates a capture queue writing `.tilegeom` files to `tiles_dir`.
    /// Pre-populates `seen` from existing `.tilegeom` files so already-captured tiles are skipped.
    pub fn new(tiles_dir: PathBuf) -> Self {
        let mut seen = HashSet::new();
        if let Ok(rd) = std::fs::read_dir(&tiles_dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.extension().and_then(|s| s.to_str()) == Some("tilegeom") {
                    if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                        seen.insert(stem.to_owned());
                    }
                }
            }
        }

        let (tx, rx) = mpsc::sync_channel::<CaptureJob>(QUEUE_CAPACITY);
        let out_dir = tiles_dir.clone();

        let _ = thread::Builder::new()
            .name("tas-tile-capture".into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    let snap = TileGeomSnapshot::from_world_geometry(
                        &job.tile,
                        &job.geom,
                        &job.world_portals,
                        MAX_TILE_TRIS,
                    );
                    if !snap.tris_local.is_empty() {
                        let _ = snap.save_to_dir(&out_dir);
                    }
                }
            });

        Self { tiles_dir, seen, tx }
    }

    /// Non-blocking enqueue of unseen `TilePlacement`s. Returns number of tiles queued this call.
    pub fn enqueue_unseen(
        &mut self,
        tiles: &[TilePlacement],
        geom: &Arc<Geometry>,
        world_portals: &[[f32; 3]],
    ) -> usize {
        let mut queued = 0usize;
        for tile in tiles {
            if tile.tile_id.is_empty() {
                continue;
            }
            let key = sanitize_tile_id(&tile.tile_id);
            if self.seen.contains(&key) {
                continue;
            }
            if tilegeom_path(&self.tiles_dir, &tile.tile_id).is_file() {
                self.seen.insert(key);
                continue;
            }
            let local_portals: Vec<[f32; 3]> = world_portals
                .iter()
                .copied()
                .filter(|&p| tile.contains_world(p, 4.0))
                .collect();
            let job = CaptureJob {
                tile: tile.clone(),
                geom: Arc::clone(geom),
                world_portals: local_portals,
            };
            match self.tx.try_send(job) {
                Ok(()) => {
                    self.seen.insert(key);
                    queued += 1;
                }
                Err(TrySendError::Full(_)) => break, // retry on next tick without blocking
                Err(TrySendError::Disconnected(_)) => break,
            }
        }
        queued
    }
}

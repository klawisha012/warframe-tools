//! Lock-free `ArcSlot` and `EE.log` sensor seam.

pub mod arc_slot;
pub mod eelog;
pub mod input_lease;
pub mod navmesh_worker;
#[cfg(target_os = "linux")]
pub mod uinput_linux;

pub use arc_slot::ArcSlot;
pub use eelog::{
    arm, finish_since, latest_state as latest_eelog_state, ready, start as start_eelog, EeLogEvent,
    EeLogParser, EeLogState, MissionOutcome,
};
pub use navmesh_worker::{NavMeshWorker, TileBakeDriver};

/// `TileBakeDriver` gluing `wf_spatial::navmesh::IndoorNavMesh` to `NavMeshWorker` (ADR-0024 / #158).
pub struct IndoorNavMeshDriver {
    cfg: wf_spatial::navmesh::NavMeshBakeConfig,
    nav: Option<std::sync::Arc<wf_spatial::navmesh::IndoorNavMesh>>,
    pass1_cache: Vec<(
        wf_spatial::navmesh::TileCoord,
        wf_spatial::navmesh::TilePolyMesh,
        Vec<wf_spatial::navmesh::BorderEdge>,
    )>,
}

impl IndoorNavMeshDriver {
    pub fn tile_size_m(&self) -> f32 {
        self.cfg.tile_size_m
    }
}

impl Default for IndoorNavMeshDriver {
    fn default() -> Self {
        Self {
            cfg: wf_spatial::navmesh::NavMeshBakeConfig::default(),
            nav: None,
            pass1_cache: Vec::new(),
        }
    }
}

impl TileBakeDriver for IndoorNavMeshDriver {
    type Snapshot = wf_spatial::navmesh::IndoorNavMesh;

    fn tile_grid(&self, geom: &wf_spatial::physx::Geometry) -> Vec<wf_spatial::navmesh::TileCoord> {
        let Some((lo, _)) = wf_spatial::navmesh::level_bounds(geom) else {
            return Vec::new();
        };
        wf_spatial::navmesh::non_empty_tile_grid(geom, lo, self.cfg.tile_size_m)
    }

    fn bake_and_mount(
        &mut self,
        geom: &wf_spatial::physx::Geometry,
        coord: wf_spatial::navmesh::TileCoord,
    ) -> Option<std::sync::Arc<Self::Snapshot>> {
        if self.nav.is_none() {
            self.nav =
                wf_spatial::navmesh::IndoorNavMesh::new(geom, self.cfg).map(std::sync::Arc::new);
        }
        let nav = self.nav.as_ref()?;
        let reach = wf_spatial::reachability::ReachabilityTable::default_calibrated();
        if nav.bake_tile(geom, coord, reach) {
            Some(std::sync::Arc::clone(nav))
        } else {
            None
        }
    }

    fn supports_parallel_batch(&self) -> bool {
        true
    }

    fn bake_batch_base(
        &mut self,
        geom: &wf_spatial::physx::Geometry,
        coords: &[wf_spatial::navmesh::TileCoord],
    ) -> Option<std::sync::Arc<Self::Snapshot>> {
        if self.nav.is_none() {
            self.nav =
                wf_spatial::navmesh::IndoorNavMesh::new(geom, self.cfg).map(std::sync::Arc::new);
        }
        let nav = self.nav.as_ref()?;
        let batch = nav.bake_tiles_base_parallel(geom, coords);
        let mounted = !batch.is_empty();
        self.pass1_cache.extend(batch);
        if mounted || nav.baked_tile_count() > 0 {
            Some(std::sync::Arc::clone(nav))
        } else {
            None
        }
    }

    fn finalize_batch_links(
        &mut self,
        geom: &wf_spatial::physx::Geometry,
    ) -> Option<std::sync::Arc<Self::Snapshot>> {
        let nav = self.nav.as_ref()?;
        let cached = std::mem::take(&mut self.pass1_cache);
        if cached.is_empty() {
            return None;
        }
        let reach = wf_spatial::reachability::ReachabilityTable::default_calibrated();
        let _ = nav.attach_parkour_links_parallel(geom, cached, reach);
        Some(std::sync::Arc::clone(nav))
    }

    fn reset_world(&mut self) {
        self.nav = None;
        self.pass1_cache.clear();
    }
}

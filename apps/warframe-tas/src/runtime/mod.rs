//! Lock-free `ArcSlot` and `EE.log` sensor seam.

pub mod arc_slot;
pub mod eelog;
pub mod input_lease;
pub mod navmesh_worker;

pub use arc_slot::ArcSlot;
pub use eelog::{
    arm, finish_since, latest_state as latest_eelog_state, ready, start as start_eelog, EeLogEvent,
    EeLogParser, EeLogState, MissionOutcome,
};
pub use navmesh_worker::{NavMeshWorker, TileBakeDriver};

/// `TileBakeDriver` gluing `wf_spatial::navmesh::IndoorNavMesh` to `NavMeshWorker` (ADR-0024).
pub struct IndoorNavMeshDriver {
    cfg: wf_spatial::navmesh::NavMeshBakeConfig,
    nav: Option<std::sync::Arc<wf_spatial::navmesh::IndoorNavMesh>>,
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
        }
    }
}

impl TileBakeDriver for IndoorNavMeshDriver {
    type Snapshot = wf_spatial::navmesh::IndoorNavMesh;

    fn tile_grid(&self, geom: &wf_spatial::physx::Geometry) -> Vec<wf_spatial::navmesh::TileCoord> {
        let Some((lo, hi)) = wf_spatial::navmesh::level_bounds(geom) else {
            return Vec::new();
        };
        wf_spatial::navmesh::tiles_in_bounds(lo, lo, hi, self.cfg.tile_size_m)
    }

    fn bake_and_mount(
        &mut self,
        geom: &wf_spatial::physx::Geometry,
        coord: wf_spatial::navmesh::TileCoord,
    ) -> Option<std::sync::Arc<Self::Snapshot>> {
        if self.nav.is_none() {
            self.nav = wf_spatial::navmesh::IndoorNavMesh::new(geom, self.cfg).map(std::sync::Arc::new);
        }
        let nav = self.nav.as_ref()?;
        let reach = wf_spatial::reachability::ReachabilityTable::default_calibrated();
        if nav.bake_tile(geom, coord, reach) {
            Some(std::sync::Arc::clone(nav))
        } else {
            None
        }
    }

    fn reset_world(&mut self) {
        self.nav = None;
    }
}

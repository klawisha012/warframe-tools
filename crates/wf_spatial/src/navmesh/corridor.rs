//! Unified indoor corridor planning seam (ADR-0024, ADR-0028).
//!
//! Routes strictly through [`IndoorNavMesh`] (with read-only dynamic obstacle / pit cost-box
//! filtering and Clearance-Biased Portal Funnel) whenever `navmesh` has a baked tile at `start`.

use crate::local_3d::Local3DPath;
use crate::navmesh::offmesh_links::price_parkour_link;
use crate::navmesh::router::plan_indoor_navmesh_with_dynamics;
use crate::navmesh::types::NavMeshQueryBackend;
use crate::navmesh::IndoorNavMesh;
use crate::physx::{DynamicObstacle, Geometry};
use crate::reachability::ReachabilityTable;

/// Input query for [`plan_indoor_corridor`].
pub struct IndoorCorridorQuery<'a> {
    pub geom: &'a Geometry,
    pub navmesh: Option<&'a IndoorNavMesh>,
    pub start: [f32; 3],
    pub goal: [f32; 3],
    pub dynamics: &'a [DynamicObstacle],
    pub pits: &'a [([f32; 3], [f32; 3])],
    pub reach: &'a ReachabilityTable,
    pub allow_flight_los: bool,
}

/// Plans an indoor 3D corridor strictly via `IndoorNavMesh` once the tile at `start` is baked,
/// returning `None` while unbaked or when `navmesh` is `None`.
pub fn plan_indoor_corridor(q: &IndoorCorridorQuery<'_>) -> Option<Local3DPath> {
    let nav = q.navmesh.filter(|n| n.has_tile_at(q.start))?;
    let mut path = plan_indoor_navmesh_with_dynamics(
        nav,
        q.geom,
        q.start,
        q.goal,
        q.dynamics,
        q.pits,
        q.reach,
        price_parkour_link,
        q.allow_flight_los,
    );

    // Relax read-only pit cost boxes if a pit seals the only route out of the current room.
    if !q.pits.is_empty() && path.as_ref().is_none_or(|p| p.partial) {
        let retry = plan_indoor_navmesh_with_dynamics(
            nav,
            q.geom,
            q.start,
            q.goal,
            q.dynamics,
            &[],
            q.reach,
            price_parkour_link,
            q.allow_flight_los,
        );
        if path.is_none() || retry.as_ref().is_some_and(|p| !p.partial) {
            path = retry;
        }
    }

    // Relax read-only dynamic obstacle boxes if a barrier seals the only passage.
    if !q.dynamics.is_empty() && path.as_ref().is_none_or(|p| p.partial) {
        let retry = plan_indoor_navmesh_with_dynamics(
            nav,
            q.geom,
            q.start,
            q.goal,
            &[],
            q.pits,
            q.reach,
            price_parkour_link,
            q.allow_flight_los,
        );
        if path.is_none() || retry.as_ref().is_some_and(|p| !p.partial) {
            path = retry;
        }
    }

    path
}

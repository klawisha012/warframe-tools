//! Unified indoor corridor planning seam (ADR-0024, Spec #136 / Nav v2 #158).
//!
//! Routes strictly through [`IndoorNavMesh`] (with read-only dynamic obstacle / pit cost-box
//! filtering and Clearance-Biased Portal Funnel) whenever `navmesh` has a baked tile at `start`.
//! Retains the `Local 3D PhysX Router` fallback **only** when `navmesh` is `None` or
//! `!nav.has_tile_at(start)` (unbaked startup window until #166 removes `local_3d.rs`).

use crate::local_3d::{plan_local_3d_with_reachability, Local3DConfig, Local3DPath};
use crate::navmesh::offmesh_links::price_parkour_link;
use crate::navmesh::router::plan_indoor_navmesh_with_dynamics;
use crate::navmesh::types::NavMeshQueryBackend;
use crate::navmesh::IndoorNavMesh;
use crate::physx::{DynamicObstacle, Geometry};
use crate::reachability::ReachabilityTable;

/// Grounded parkour single-hop vertical reach cap (`BulletJump + DoubleJump`); multi-level rooms
/// route via stairs or two-tier ledges before falling back to sheer-shaft climb reach.
const GROUND_PARKOUR_MAX_UP_M: f32 = 7.8;
/// Minimum upward delta-Y that triggers the sheer-shaft climb retry when grounded.
const SHEER_CLIMB_TRIGGER_DY_M: f32 = 6.5;

/// Input query for [`plan_indoor_corridor`] (Spec #136 frozen contract).
pub struct IndoorCorridorQuery<'a> {
    pub geom: &'a Geometry,
    pub navmesh: Option<&'a IndoorNavMesh>,
    pub start: [f32; 3],
    pub goal: [f32; 3],
    pub dynamics: &'a [DynamicObstacle],
    pub pits: &'a [([f32; 3], [f32; 3])],
    pub reach: &'a ReachabilityTable,
    pub allow_flight_los: bool,
    pub sheer_climb_max_dy: f32,
}

/// Plans an indoor 3D corridor: strictly via `IndoorNavMesh` once the tile at `start` is baked,
/// falling back to `Local 3D PhysX Router` only while unbaked or when `navmesh` is `None`.
pub fn plan_indoor_corridor(q: &IndoorCorridorQuery<'_>) -> Option<Local3DPath> {
    plan_indoor_corridor_with_cfg(q, Local3DConfig::default())
}

/// Variant of [`plan_indoor_corridor`] accepting a caller-supplied [`Local3DConfig`] baseline
/// (used only during the unbaked startup fallback).
pub fn plan_indoor_corridor_with_cfg(
    q: &IndoorCorridorQuery<'_>,
    mut local_cfg: Local3DConfig,
) -> Option<Local3DPath> {
    if let Some(nav) = q.navmesh.filter(|n| n.has_tile_at(q.start)) {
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

        return path;
    }

    // Startup fallback only when `navmesh` is `None` or the tile at `start` is not yet baked.
    if !q.allow_flight_los {
        local_cfg.max_parkour_up_m = local_cfg.max_parkour_up_m.min(GROUND_PARKOUR_MAX_UP_M);
    }

    let mut path = plan_local_3d_with_reachability(
        q.geom,
        q.start,
        q.goal,
        q.dynamics,
        q.pits,
        &local_cfg,
        q.reach,
    );

    if !q.allow_flight_los
        && q.sheer_climb_max_dy > local_cfg.max_parkour_up_m
        && q.goal[1] > q.start[1] + SHEER_CLIMB_TRIGGER_DY_M
        && path.as_ref().is_none_or(|p| p.partial)
    {
        let mut sheer_cfg = local_cfg;
        sheer_cfg.max_parkour_up_m = q.sheer_climb_max_dy;
        let retry = plan_local_3d_with_reachability(
            q.geom,
            q.start,
            q.goal,
            q.dynamics,
            q.pits,
            &sheer_cfg,
            q.reach,
        );
        if path.is_none() || retry.as_ref().is_some_and(|p| !p.partial) {
            path = retry;
        }
    }

    if !q.pits.is_empty() && path.as_ref().is_none_or(|p| p.partial) {
        let retry = plan_local_3d_with_reachability(
            q.geom,
            q.start,
            q.goal,
            q.dynamics,
            &[],
            &local_cfg,
            q.reach,
        );
        if path.is_none() || retry.as_ref().is_some_and(|p| !p.partial) {
            path = retry;
        }
    }

    if !q.dynamics.is_empty() && path.as_ref().is_none_or(|p| p.partial) {
        let retry = plan_local_3d_with_reachability(
            q.geom,
            q.start,
            q.goal,
            &[],
            q.pits,
            &local_cfg,
            q.reach,
        );
        if path.is_none() || retry.as_ref().is_some_and(|p| !p.partial) {
            path = retry;
        }
    }

    path
}

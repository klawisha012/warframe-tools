//! Unified indoor corridor planning seam (ADR-0024, Spec #136 Slice 02).
//!
//! Hides primary `Indoor NavMesh` querying, `Local 3D PhysX Router` fallback for unbaked/partial
//! tiles, and sheer-shaft / pit-relaxed / dynamic-relaxed retries behind [`plan_indoor_corridor`].

use crate::local_3d::{
    audit_corridor_clips, corridor_hits_blocking_dynamic, plan_local_3d_with_reachability,
    Local3DConfig, Local3DPath,
};
use crate::navmesh::offmesh_links::price_parkour_link;
use crate::navmesh::router::plan_indoor_navmesh_with_pricer;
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

/// Plans an indoor 3D corridor, preferring `Indoor NavMesh` when baked and seamlessly falling back
/// to `Local 3D PhysX Router` (with sheer-shaft, pit-relaxed, and dynamic-relaxed retries).
pub fn plan_indoor_corridor(q: &IndoorCorridorQuery<'_>) -> Option<Local3DPath> {
    plan_indoor_corridor_with_cfg(q, Local3DConfig::default())
}

/// Variant of [`plan_indoor_corridor`] accepting a caller-supplied [`Local3DConfig`] baseline.
pub fn plan_indoor_corridor_with_cfg(
    q: &IndoorCorridorQuery<'_>,
    mut local_cfg: Local3DConfig,
) -> Option<Local3DPath> {
    if !q.allow_flight_los {
        local_cfg.max_parkour_up_m = local_cfg.max_parkour_up_m.min(GROUND_PARKOUR_MAX_UP_M);
    }

    let raw_nav = q.navmesh.and_then(|nav| {
        if !nav.has_tile_at(q.start) {
            return None;
        }
        nav.mark_pits(q.pits);
        plan_indoor_navmesh_with_pricer(
            nav,
            q.geom,
            q.start,
            q.goal,
            q.reach,
            price_parkour_link,
            q.allow_flight_los,
        )
    });
    // Reject NavMesh paths that clip live static geometry or hard-blocking dynamic obstacles
    // (`TallPillar`/`MovingPlatform`) so baked corridors never loop `dyn_blocked`/`post_escape`.
    let (mut path, clipped_nav_backup) = match raw_nav {
        Some(p)
            if !audit_corridor_clips(q.geom, &p.pts, &p.jumps).is_empty()
                || corridor_hits_blocking_dynamic(
                    &p.pts,
                    &p.jumps,
                    q.dynamics,
                    local_cfg.capsule_radius_m,
                ) =>
        {
            (None, Some(p))
        }
        other => (other, None),
    };

    if path.as_ref().is_none_or(|p| p.partial) {
        let fb = plan_local_3d_with_reachability(
            q.geom,
            q.start,
            q.goal,
            q.dynamics,
            q.pits,
            &local_cfg,
            q.reach,
        );
        if path.is_none() || fb.as_ref().is_some_and(|p| !p.partial) {
            path = fb;
        }
    }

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

    path.or(clipped_nav_backup)
}

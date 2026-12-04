//! High-level `Indoor NavMesh` router over [`NavMeshQueryBackend`] (ADR-0024, Spec #126 Contract 5).

use std::time::Instant;

use crate::d3;
use crate::local_3d::{Local3DPath, SMOOTH_CLEARANCE_MIN_M};
use crate::navmesh::types::{
    NavMeshQueryBackend, ParkourLinkKind, ParkourLinkPricer, ParkourLinkSpec, StraightPathStep,
    AREA_PIT,
};
use crate::physx::{Capsule, Geometry};
use crate::reachability::ReachabilityTable;

/// Sentinel cost returned to Detour's `dtQueryFilter::getCost` when an off-mesh link is missing
/// metadata or disallowed by the active [`ParkourLinkPricer`].
pub const DISALLOWED_LINK_COST: f32 = 1.0e6;

/// Tight standing capsule radius matching `Local3DConfig::default().capsule_radius_m`.
const TIGHT_CAPSULE_R: f32 = 0.36;

/// Marks each `Respawn Pit` AABB with [`AREA_PIT`] on the navmesh query backend.
pub fn mark_respawn_pits<B: NavMeshQueryBackend>(
    backend: &mut B,
    pit_aabbs: &[([f32; 3], [f32; 3])],
) {
    for &(lo, hi) in pit_aabbs {
        backend.mark_box_area(lo, hi, AREA_PIT);
    }
}

/// Default dynamic link pricer using [`ReachabilityTable`] (used by [`plan_indoor_navmesh`]).
pub fn default_parkour_link_pricer(
    spec: &ParkourLinkSpec,
    reach: &ReachabilityTable,
) -> Option<f32> {
    if let Some(entry) = reach.lookup(spec.dy, spec.dxz) {
        return Some(entry.min_time_s.max(0.05));
    }
    if spec.kind == ParkourLinkKind::Drop && spec.dy < 0.0 && spec.dy >= -16.0 {
        let fall_t = (2.0 * (-spec.dy) / 18.0).sqrt();
        let horiz_t = spec.dxz / reach.ground_speed_eff().max(1.0);
        return Some(fall_t.max(horiz_t).max(0.05));
    }
    None
}

/// Plans an indoor corridor over `backend` using [`default_parkour_link_pricer`] (Spec #126 Contract 5).
pub fn plan_indoor_navmesh<B: NavMeshQueryBackend>(
    backend: &B,
    geom: &Geometry,
    start: [f32; 3],
    goal: [f32; 3],
    reach: &ReachabilityTable,
    allow_flight_los: bool,
) -> Option<Local3DPath> {
    plan_indoor_navmesh_with_pricer(
        backend,
        geom,
        start,
        goal,
        reach,
        default_parkour_link_pricer,
        allow_flight_los,
    )
}

/// Plans an indoor corridor over `backend` with an explicit [`ParkourLinkPricer`].
pub fn plan_indoor_navmesh_with_pricer<B: NavMeshQueryBackend>(
    backend: &B,
    geom: &Geometry,
    start: [f32; 3],
    goal: [f32; 3],
    reach: &ReachabilityTable,
    pricer: ParkourLinkPricer,
    allow_flight_los: bool,
) -> Option<Local3DPath> {
    let t0 = Instant::now();
    let cost_fn = |user_id: u32, _dist: f32| -> f32 {
        backend
            .link_meta(user_id)
            .and_then(|spec| pricer(&spec, reach))
            .filter(|c| c.is_finite() && *c > 0.0)
            .unwrap_or(DISALLOWED_LINK_COST)
    };

    let (raw_steps, reached_goal) = backend.find_straight_path(start, goal, &cost_fn)?;
    if raw_steps.is_empty() {
        return None;
    }
    let expanded_nodes = raw_steps.len();

    let mut dedup: Vec<StraightPathStep> = Vec::with_capacity(raw_steps.len());
    for step in raw_steps {
        if let Some(prev) = dedup.last_mut() {
            if d3(prev.pos, step.pos) < 1e-4 {
                prev.is_offmesh_link |= step.is_offmesh_link;
                continue;
            }
        }
        dedup.push(step);
    }

    let mut pts: Vec<[f32; 3]> = dedup.iter().map(|s| s.pos).collect();
    let mut jumps: Vec<bool> = dedup
        .iter()
        .take(pts.len().saturating_sub(1))
        .map(|s| s.is_offmesh_link)
        .collect();

    center_walking_corners(geom, &mut pts, &jumps);

    if allow_flight_los && pts.len() >= 3 {
        shortcut_flight_3d(geom, &mut pts, &mut jumps);
    }

    Some(Local3DPath {
        pts,
        jumps,
        reached_goal,
        partial: !reached_goal,
        expanded_nodes,
        compute_us: t0.elapsed().as_micros() as u64,
    })
}

/// Nudges interior walking corners away from walls up to [`SMOOTH_CLEARANCE_MIN_M`] (`0.70 m`)
/// wherever local geometry allows, preserving narrow (`~1.0 m`) doorway passability.
fn center_walking_corners(geom: &Geometry, pts: &mut [[f32; 3]], jumps: &[bool]) {
    if pts.len() < 3 {
        return;
    }
    // Two gentle passes handle back-to-back corners without oscillating in tight doorways.
    for _pass in 0..2 {
        for i in 1..pts.len() - 1 {
            if jumps.get(i - 1).copied().unwrap_or(false) || jumps.get(i).copied().unwrap_or(false)
            {
                continue;
            }
            let p = pts[i];
            let eye = [p[0], p[1] + 0.90, p[2]];
            let clr = geom.point_distance(eye, 1.5);
            if clr >= SMOOTH_CLEARANCE_MIN_M {
                continue;
            }
            let grad = geom.clearance_gradient_xz(eye, 2.0);
            let gl = grad[0].hypot(grad[1]);
            if gl < 1e-3 {
                continue;
            }
            let nx = grad[0] / gl;
            let nz = grad[1] / gl;
            let want = (SMOOTH_CLEARANCE_MIN_M - clr + 0.05).clamp(0.05, 0.65);
            let prev = pts[i - 1];
            let next = pts[i + 1];

            for frac in [1.0f32, 0.5, 0.25] {
                let step = want * frac;
                let cand = [p[0] + nx * step, p[1], p[2] + nz * step];
                let cand_clr = geom.point_distance([cand[0], cand[1] + 0.90, cand[2]], 1.5);
                if cand_clr <= clr + 0.02 {
                    continue;
                }
                if geom.corridor_sweep(prev, cand, TIGHT_CAPSULE_R).is_none()
                    && geom.corridor_sweep(cand, next, TIGHT_CAPSULE_R).is_none()
                {
                    pts[i] = cand;
                    break;
                }
            }
        }
    }
}

/// Greedy 3D line-of-sight air shortcutting for `Flight3D` locomotion workers.
fn shortcut_flight_3d(geom: &Geometry, pts: &mut Vec<[f32; 3]>, jumps: &mut Vec<bool>) {
    let cap = Capsule::AIRBORNE;
    let n = pts.len();
    let mut out_pts = Vec::with_capacity(n);
    let mut out_jumps = Vec::with_capacity(n.saturating_sub(1));
    out_pts.push(pts[0]);

    let mut i = 0usize;
    while i + 1 < n {
        let mut best_j = i + 1;
        let a = pts[i];
        let a_air = [a[0], a[1] + 0.35, a[2]];
        for j in (i + 2..n).rev() {
            let b = pts[j];
            let b_air = [b[0], b[1] + 0.35, b[2]];
            if geom.capsule_sweep(a_air, b_air, cap).is_none() {
                best_j = j;
                break;
            }
        }
        let seg_jump = if best_j == i + 1 {
            jumps.get(i).copied().unwrap_or(false)
        } else {
            (pts[best_j][1] - pts[i][1]).abs() > 0.8
                || jumps[i..best_j].iter().any(|&j| j)
        };
        out_jumps.push(seg_jump);
        out_pts.push(pts[best_j]);
        i = best_j;
    }

    *pts = out_pts;
    *jumps = out_jumps;
}

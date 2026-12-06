//! High-level `Indoor NavMesh` router over [`NavMeshQueryBackend`] (ADR-0024, Spec #126 Contract 5).

use std::time::Instant;

use crate::d3;
use crate::local_3d::{Local3DPath, SMOOTH_CLEARANCE_MIN_M};
use crate::navmesh::offmesh_links::price_parkour_link;
use crate::navmesh::types::{
    NavMeshQueryBackend, ParkourLinkPricer, StraightPathStep, AREA_PIT,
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

/// Plans an indoor corridor over `backend` using [`price_parkour_link`] (Spec #126 Contract 5).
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
        price_parkour_link,
        allow_flight_los,
    )
}

/// Plans an indoor corridor over `backend` with an explicit [`ParkourLinkPricer`].
///
/// Converts `pricer` traversal seconds into equivalent walking meters (`cost_s * ground_speed_eff`)
/// so off-mesh link costs share the exact unit scale of Detour's walkable polygon meter costs and
/// Euclidean heuristic.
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
    let v_ground = reach.ground_speed_eff().max(4.0);
    let cost_fn = |user_id: u32, dist: f32| -> f32 {
        backend
            .link_meta(user_id)
            .and_then(|spec| {
                let sec = pricer(&spec, reach)?;
                if !sec.is_finite() || sec <= 0.0 {
                    return None;
                }
                let link_dist = dist.max(d3(spec.start, spec.end));
                // Never price an off-mesh parkour link below its Euclidean walking distance + margin:
                // keeps Detour's Euclidean heuristic admissible and prevents sideways detours off
                // open corridors just to chain sub-Euclidean off-mesh links.
                Some((sec * v_ground).max(link_dist + 0.15 * v_ground))
            })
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

    center_walking_corners(geom, &mut pts, &mut jumps);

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
pub(crate) fn center_walking_corners(geom: &Geometry, pts: &mut Vec<[f32; 3]>, jumps: &mut Vec<bool>) {
    if pts.len() < 2 {
        return;
    }
    // Subdivide long walking segments (> 2.5 m) whose midpoint grazes a wall buttress or doorway
    // jamb (`clearance < 0.65 m`) so the centering passes below can pull them into open space.
    let mut sub_pts = Vec::with_capacity(pts.len() + 8);
    let mut sub_jumps = Vec::with_capacity(jumps.len() + 8);
    sub_pts.push(pts[0]);
    for i in 0..pts.len() - 1 {
        let a = pts[i];
        let b = pts[i + 1];
        let is_jump = jumps.get(i).copied().unwrap_or(false);
        if !is_jump && d3(a, b) > 2.5 {
            let mid = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1]), 0.5 * (a[2] + b[2])];
            let mid_clr = geom.point_distance([mid[0], mid[1] + 0.90, mid[2]], 1.5);
            if mid_clr < 0.65 {
                sub_pts.push(mid);
                sub_jumps.push(false);
            }
        }
        sub_pts.push(b);
        sub_jumps.push(is_jump);
    }
    *pts = sub_pts;
    *jumps = sub_jumps;

    if pts.len() < 3 {
        return;
    }
    // If `pts[0]` starts in tight corner/wall contact (`< 0.50 m`), compute a wall-separated
    // anchor (`~0.75 m` clearance). Use it as `start_sweep_origin` when `pts[0]` itself is wedged
    // inside the tight capsule so nearby doorway corners can center, then insert `sep` at `pts[1]`
    // only after verifying `corridor_sweep(sep, next, TIGHT_CAPSULE_R).is_none()` so it never
    // introduces wall clips.
    let start_eye = [pts[0][0], pts[0][1] + 0.90, pts[0][2]];
    let start_clr = geom.point_distance(start_eye, 1.0);
    let mut start_sweep_origin = pts[0];
    let mut pending_sep: Option<[f32; 3]> = None;
    if start_clr < 0.50 && !jumps.first().copied().unwrap_or(false) {
        let g = geom.clearance_gradient_xz(start_eye, 1.5);
        let gl = g[0].hypot(g[1]);
        if gl > 1e-3 {
            let push = (SMOOTH_CLEARANCE_MIN_M - start_clr + 0.10).clamp(0.20, 0.55);
            let sep = [
                pts[0][0] + (g[0] / gl) * push,
                pts[0][1],
                pts[0][2] + (g[1] / gl) * push,
            ];
            let sep_eye = [sep[0], sep[1] + 0.90, sep[2]];
            if geom.point_distance(sep_eye, 1.5) > start_clr + 0.10
                && geom.raycast(start_eye, sep_eye).is_none()
            {
                let start_to_sep_ok = geom
                    .corridor_sweep(pts[0], sep, TIGHT_CAPSULE_R)
                    .is_none_or(|t| t <= 1e-4 && start_clr < TIGHT_CAPSULE_R + 0.02);
                if start_to_sep_ok {
                    if start_clr < TIGHT_CAPSULE_R + 0.02 {
                        start_sweep_origin = sep;
                    }
                    pending_sep = Some(sep);
                }
            }
        }
    }

    // Three gentle passes handle back-to-back doorway corners without oscillating in tight doorways.
    for _pass in 0..3 {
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
            let prev = if i == 1 { start_sweep_origin } else { pts[i - 1] };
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

    if let Some(sep) = pending_sep {
        if geom.corridor_sweep(sep, pts[1], TIGHT_CAPSULE_R).is_none() {
            pts.insert(1, sep);
            jumps.insert(0, false);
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

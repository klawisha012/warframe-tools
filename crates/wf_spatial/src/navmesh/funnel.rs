//! Clearance-Biased Portal Funnel & per-segment traversal metadata (`#158`).
//!
//! Replaces wall-hugging Detour `findStraightPath` vertices by shrinking each polygon portal inward
//! along its edge by `min(0.85 m, portal_width * 0.42)`, running the Simple Stupid Funnel Algorithm
//! (SSFA), verifying every walking segment with `Geometry::corridor_sweep` (subdividing onto portal
//! midpoints on rare 3D clips so static `wall_clips == 0`), skirting any single-polygon blocking
//! dynamic obstacle (`TallPillar`/`MovingPlatform`), and populating [`CorridorSegment`] metadata.

use crate::local_3d::seg_hits_aabb;
use crate::navmesh::types::{
    CorridorEdgeKind, CorridorPortal, CorridorSegment, ParkourLinkKind, ParkourLinkSpec,
    PortalCorridor,
};
use crate::physx::{Capsule, DynamicObstacle, DynamicObstacleKind, Geometry};
use crate::{d3, dxz};

/// Maximum inward pull along each portal edge (meters).
pub const FUNNEL_MAX_INWARD_PULL_M: f32 = 0.85;
/// Fraction of portal width pulled inward from each endpoint (`<= 0.49` to preserve orientation).
pub const FUNNEL_PORTAL_PULL_RATIO: f32 = 0.42;

/// Configuration for minimum-curvature Elastic Band portal smoothing (`#170`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElasticBandConfig {
    pub iterations: u8,
    pub min_wall_margin_m: f32,
    pub max_portal_pull_ratio: f32,
}

impl Default for ElasticBandConfig {
    fn default() -> Self {
        Self {
            iterations: 8,
            min_wall_margin_m: 0.55,
            max_portal_pull_ratio: 0.45,
        }
    }
}

const TIGHT_CAPSULE_R: f32 = 0.36;
const CLEAR_TARGET_M: f32 = 0.72;
const CLIP_GUARD_THRESHOLD_M: f32 = 0.48;
const MAX_CEILING_PROBE_M: f32 = 8.0;
const LOW_VENT_CEIL_THRESHOLD_M: f32 = 1.85;
const DOORWAY_WIDTH_THRESHOLD_M: f32 = 2.20;

#[inline]
fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Signed 2x triangle area in XZ matching Detour's `dtTriArea2D`.
#[inline]
fn tri_area_2d(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> f32 {
    let abx = b[0] - a[0];
    let abz = b[2] - a[2];
    let acx = c[0] - a[0];
    let acz = c[2] - a[2];
    acx * abz - abx * acz
}

#[inline]
fn vequal_xz(a: [f32; 3], b: [f32; 3]) -> bool {
    let dx = a[0] - b[0];
    let dz = a[2] - b[2];
    dx * dx + dz * dz < 1e-6
}

#[derive(Clone, Copy)]
struct ShrunkenPortal {
    s_left: [f32; 3],
    s_right: [f32; 3],
    mid: [f32; 3],
    width_m: f32,
}

impl ShrunkenPortal {
    fn from_portal(p: &CorridorPortal) -> Self {
        let w = dxz(p.left, p.right);
        let pull = FUNNEL_MAX_INWARD_PULL_M.min(w * FUNNEL_PORTAL_PULL_RATIO);
        let frac = if w > 1e-4 { (pull / w).min(0.49) } else { 0.5 };
        Self {
            s_left: lerp3(p.left, p.right, frac),
            s_right: lerp3(p.right, p.left, frac),
            mid: lerp3(p.left, p.right, 0.5),
            width_m: w,
        }
    }
}

#[derive(Clone, Copy)]
struct FunnelVertex {
    pos: [f32; 3],
    /// Portal index within the walking run (`None` for run start/end anchors).
    portal_idx: Option<usize>,
    /// True when the incoming segment into this vertex steps over a `0.36..0.75 m` walkable riser.
    step_hop: bool,
    /// Cached overhead ceiling height at `pos` (`<= 0.0` means not yet probed).
    ceil_h: f32,
}

impl FunnelVertex {
    #[inline]
    fn new(pos: [f32; 3], portal_idx: Option<usize>) -> Self {
        Self {
            pos,
            portal_idx,
            step_hop: false,
            ceil_h: 0.0,
        }
    }
}

/// Runs Detour-compatible SSFA over the clearance-shrunken portals of one contiguous walking run.
fn ssfa_walking_run(
    run_start: [f32; 3],
    run_end: [f32; 3],
    portals: &[ShrunkenPortal],
) -> Vec<FunnelVertex> {
    let mut out = Vec::with_capacity(portals.len().min(32) + 2);
    out.push(FunnelVertex::new(run_start, None));

    if portals.is_empty() {
        if d3(run_start, run_end) > 1e-4 {
            out.push(FunnelVertex::new(run_end, None));
        }
        return out;
    }

    let n_steps = portals.len() + 1;
    let mut apex = run_start;
    let mut portal_left = apex;
    let mut portal_right = apex;
    let mut left_idx: usize = 0;
    let mut right_idx: usize = 0;

    let mut i: usize = 0;
    let mut safety_iters: usize = 0;
    let max_iters = n_steps * 4 + 16;

    while i < n_steps && safety_iters < max_iters {
        safety_iters += 1;
        let (left, right) = if i < portals.len() {
            (portals[i].s_left, portals[i].s_right)
        } else {
            (run_end, run_end)
        };

        // Right vertex update.
        if tri_area_2d(apex, portal_right, right) <= 0.0 {
            if vequal_xz(apex, portal_right) || tri_area_2d(apex, portal_left, right) > 0.0 {
                portal_right = right;
                right_idx = i;
            } else {
                // Right crossed over left: emit left corner and restart from left_idx.
                apex = portal_left;
                let apex_idx = left_idx;
                if d3(out.last().unwrap().pos, apex) > 1e-3 {
                    out.push(FunnelVertex::new(
                        apex,
                        (apex_idx < portals.len()).then_some(apex_idx),
                    ));
                }
                portal_left = apex;
                portal_right = apex;
                left_idx = apex_idx;
                right_idx = apex_idx;
                i = apex_idx + 1;
                continue;
            }
        }

        // Left vertex update.
        if tri_area_2d(apex, portal_left, left) >= 0.0 {
            if vequal_xz(apex, portal_left) || tri_area_2d(apex, portal_right, left) < 0.0 {
                portal_left = left;
                left_idx = i;
            } else {
                // Left crossed over right: emit right corner and restart from right_idx.
                apex = portal_right;
                let apex_idx = right_idx;
                if d3(out.last().unwrap().pos, apex) > 1e-3 {
                    out.push(FunnelVertex::new(
                        apex,
                        (apex_idx < portals.len()).then_some(apex_idx),
                    ));
                }
                portal_left = apex;
                portal_right = apex;
                left_idx = apex_idx;
                right_idx = apex_idx;
                i = apex_idx + 1;
                continue;
            }
        }

        i += 1;
    }

    if d3(out.last().unwrap().pos, run_end) > 1e-3 {
        out.push(FunnelVertex::new(run_end, None));
    }
    out
}

/// Pure-arithmetic 3D elevation preservation: 2D XZ funneling skips portals along straight ramps
/// and staircases, causing chords to dip below ramp crests or hover above landings. Insert
/// collinear portal crossings wherever a skipped portal deviates vertically by `> 0.18 m`.
fn insert_3d_vertical_inflections(
    raw_verts: Vec<FunnelVertex>,
    portals: &[ShrunkenPortal],
) -> Vec<FunnelVertex> {
    if raw_verts.len() < 2 || portals.is_empty() {
        return raw_verts;
    }

    fn refine(
        a: FunnelVertex,
        b: FunnelVertex,
        portals: &[ShrunkenPortal],
        depth: u8,
        out: &mut Vec<FunnelVertex>,
    ) {
        let lo = a.portal_idx.map_or(0, |k| k + 1);
        let hi = b.portal_idx.unwrap_or(portals.len()).min(portals.len());
        if lo >= hi || depth >= 5 {
            out.push(b);
            return;
        }
        let abx = b.pos[0] - a.pos[0];
        let abz = b.pos[2] - a.pos[2];
        let ab2 = abx * abx + abz * abz;
        if ab2 < 0.25 {
            out.push(b);
            return;
        }

        let mut best_k = None;
        let mut best_dev = 0.22f32;
        let mut best_pos = [0.0f32; 3];
        for (offset, sp) in portals[lo..hi].iter().enumerate() {
            let k = lo + offset;
            // Intersect/project XZ chord onto shrunken portal segment [s_left, s_right] so the
            // inserted ramp vertex stays horizontally straight AND clearance-centered.
            let ex = sp.s_right[0] - sp.s_left[0];
            let ez = sp.s_right[2] - sp.s_left[2];
            let denom = abx * ez - abz * ex;
            let u = if denom.abs() > 1e-5 {
                let px = sp.s_left[0] - a.pos[0];
                let pz = sp.s_left[2] - a.pos[2];
                ((px * abz - pz * abx) / denom).clamp(0.0, 1.0)
            } else {
                0.5
            };
            let pt = lerp3(sp.s_left, sp.s_right, u);
            let t = (((pt[0] - a.pos[0]) * abx + (pt[2] - a.pos[2]) * abz) / ab2).clamp(0.0, 1.0);
            let chord_y = a.pos[1] + (b.pos[1] - a.pos[1]) * t;
            let dev = (pt[1] - chord_y).abs();
            if dev > best_dev && dxz(pt, a.pos) > 0.30 && dxz(pt, b.pos) > 0.30 {
                best_dev = dev;
                best_k = Some(k);
                best_pos = pt;
            }
        }

        if let Some(k) = best_k {
            let mid = FunnelVertex::new(best_pos, Some(k));
            refine(a, mid, portals, depth + 1, out);
            refine(mid, b, portals, depth + 1, out);
        } else {
            out.push(b);
        }
    }

    let mut out = Vec::with_capacity(raw_verts.len() + 8);
    out.push(raw_verts[0]);
    for w in raw_verts.windows(2) {
        refine(w[0], w[1], portals, 0, &mut out);
    }
    out
}

/// Snaps a navmesh vertex's Y coordinate onto the exact PhysX floor surface without climbing up
/// into overhead solid slabs (`t <= 1e-3` hits are rejected as inside-solid starts).
///
/// Uses a two-stage probe:
/// 1) Local window `[y - 0.65, y + 0.45]` verifying `>= 1.00 m` open headroom above `fy` (handles
///    Recast voxel-top lift and true crouch vents without jumping onto a vent roof).
/// 2) Raised window `[y - 0.65, y + 1.40]` when stage 1 finds no clear floor (handles coarse
///    polygon chords dipping `0.5..1.1 m` underneath a ramp/stair step).
/// Snaps a navmesh vertex's Y coordinate onto the exact PhysX floor surface and returns
/// `(snapped_pos, ceiling_h_m)` in a single pass so headroom validation (`>= 1.02 m`, rejecting
/// under-stair cavities) and `CorridorSegment::ceiling_h_m` share one upward raycast.
#[inline]
fn snap_vertex_floor_with_ceil(geom: &Geometry, p: [f32; 3]) -> ([f32; 3], f32) {
    let bot = p[1] - 0.65;
    for top in [p[1] + 0.55, p[1] + 1.40, p[1] + 2.25] {
        if let Some(t) = geom.raycast([p[0], top, p[2]], [p[0], bot, p[2]]) {
            if t > 1e-3 {
                let fy = top + (bot - top) * t;
                let snapped = [p[0], fy, p[2]];
                let ceil_h = probe_ceiling_at(geom, snapped);
                if ceil_h >= 1.02 {
                    return (snapped, ceil_h);
                }
            }
        }
    }
    (p, probe_ceiling_at(geom, p))
}

#[inline]
fn snap_vertex_floor(geom: &Geometry, p: [f32; 3]) -> [f32; 3] {
    snap_vertex_floor_with_ceil(geom, p).0
}

/// Crouch-height capsule sweep (`y = +0.25 .. +1.00 m`) used inside low crouch vents (`< 1.85 m`)
/// where a standing `1.68 m` sweep hits the vent ceiling even when the passage is laterally clear.
#[inline]
fn crouch_corridor_sweep(geom: &Geometry, a: [f32; 3], b: [f32; 3], radius: f32) -> Option<f32> {
    let lift = 0.25f32;
    let cap = Capsule {
        radius,
        height: (1.00 - lift).max(radius * 2.0),
    };
    geom.capsule_sweep([a[0], a[1] + lift, a[2]], [b[0], b[1] + lift, b[2]], cap)
}

/// Checks whether a short walkable step (`|dy| in 0.22..0.90 m`, `horiz <= 2.0 m`) that hit
/// `corridor_sweep`'s `0.35 m` ankle lift is actually 100% clear for the upper body above the step
/// top (standing `1.68 m`, or crouch `1.00 m` under a low doorway lintel `< 1.85 m`).
#[inline]
fn is_clear_walkable_step_riser(geom: &Geometry, a: [f32; 3], b: [f32; 3]) -> bool {
    let dy = (b[1] - a[1]).abs();
    let horiz = dxz(a, b);
    if !(0.22..=2.20).contains(&dy) || horiz > 2.2 {
        return false;
    }
    let top_y = a[1].max(b[1]);
    let lift = 0.25f32;
    let cap = Capsule {
        radius: TIGHT_CAPSULE_R,
        height: (1.68 - lift).max(TIGHT_CAPSULE_R * 2.0),
    };
    if geom
        .capsule_sweep([a[0], top_y + lift, a[2]], [b[0], top_y + lift, b[2]], cap)
        .is_none()
    {
        return true;
    }
    let crouch = Capsule {
        radius: TIGHT_CAPSULE_R,
        height: (1.00 - lift).max(TIGHT_CAPSULE_R * 2.0),
    };
    geom.capsule_sweep([a[0], top_y + lift, a[2]], [b[0], top_y + lift, b[2]], crouch)
        .is_none()
}

/// If a floor-snapped point itself intersects the tight standing capsule (`corridor_sweep(p, p)`),
/// nudges it away from walls along the horizontal clearance gradient so segments starting or ending
/// at `p` do not fail immediately at `t = 0.0`.
fn nudge_point_clear(geom: &Geometry, p: [f32; 3]) -> [f32; 3] {
    // Fast 3-sphere pre-check matching `corridor_sweep` sphere heights (`0.71, 1.015, 1.32`).
    let d_lo = geom.point_distance([p[0], p[1] + 0.71, p[2]], 0.38);
    let d_mid = geom.point_distance([p[0], p[1] + 1.01, p[2]], 0.38);
    let d_hi = geom.point_distance([p[0], p[1] + 1.32, p[2]], 0.38);
    if d_lo >= 0.38 && d_mid >= 0.38 && d_hi >= 0.38 {
        return p;
    }
    if geom.corridor_sweep(p, p, TIGHT_CAPSULE_R).is_none() {
        return p;
    }
    // Under a true low crouch vent, leave the vertex alone if the crouch capsule is already clear.
    if geom
        .raycast([p[0], p[1] + 0.25, p[2]], [p[0], p[1] + 1.85, p[2]])
        .is_some()
        && crouch_corridor_sweep(geom, p, p, TIGHT_CAPSULE_R).is_none()
    {
        return p;
    }
    // Probe gradient at whichever body height sits closest to the obstacle.
    let best_y = if d_lo <= d_mid && d_lo <= d_hi {
        p[1] + 0.65
    } else if d_mid <= d_hi {
        p[1] + 1.00
    } else {
        p[1] + 1.32
    };
    let grad = geom.clearance_gradient_xz([p[0], best_y, p[2]], 0.85);
    let gl = grad[0].hypot(grad[1]);
    if gl <= 1e-3 {
        return p;
    }
    let (nx, nz) = (grad[0] / gl, grad[1] / gl);
    for push in [0.22f32, 0.42, 0.65] {
        let cand = snap_vertex_floor(geom, [p[0] + nx * push, p[1], p[2] + nz * push]);
        if (cand[1] - p[1]).abs() <= 0.75
            && geom.corridor_sweep(cand, cand, TIGHT_CAPSULE_R).is_none()
        {
            return cand;
        }
    }
    p
}

/// Ensures segment `a -> b` (spanning portal indices `[p_start, p_end]`) passes
/// `Geometry::corridor_sweep` with `TIGHT_CAPSULE_R`, inserting portal midpoints or a cleared
/// midpoint nudge if static geometry clips the chord.
#[allow(clippy::too_many_arguments)]
fn verify_and_subdivide_segment(
    geom: &Geometry,
    a: [f32; 3],
    b: [f32; 3],
    b_ceil: f32,
    p_start: Option<usize>,
    p_end: Option<usize>,
    portals: &[ShrunkenPortal],
    depth: u8,
    budget: &mut u8,
    out: &mut Vec<FunnelVertex>,
) {
    let horiz = dxz(a, b);
    if horiz < 0.15 && (b[1] - a[1]).abs() < 0.25 {
        out.push(FunnelVertex { pos: b, portal_idx: p_end, step_hop: false, ceil_h: b_ceil });
        return;
    }

    let Some(t_hit) = geom.corridor_sweep(a, b, TIGHT_CAPSULE_R) else {
        out.push(FunnelVertex { pos: b, portal_idx: p_end, step_hop: false, ceil_h: b_ceil });
        return;
    };

    // If the standing capsule only touched a low crouch-vent ceiling (`< 1.85 m`) while the
    // crouch-height capsule clears the walls completely, accept the segment without lateral detours.
    let hit_pt = lerp3(a, b, t_hit);
    if geom
        .raycast([hit_pt[0], hit_pt[1] + 0.25, hit_pt[2]], [hit_pt[0], hit_pt[1] + 1.85, hit_pt[2]])
        .is_some()
        && crouch_corridor_sweep(geom, a, b, TIGHT_CAPSULE_R).is_none()
    {
        out.push(FunnelVertex { pos: b, portal_idx: p_end, step_hop: false, ceil_h: b_ceil });
        return;
    }

    // Recast `agent_max_climb_m = 0.75 m` bridges 0.36..0.75 m stairs/curbs as walkable polygons;
    // when a short step-up/down clears completely above the riser top, mark it as a step-hop.
    if is_clear_walkable_step_riser(geom, a, b) {
        out.push(FunnelVertex { pos: b, portal_idx: p_end, step_hop: true, ceil_h: b_ceil });
        return;
    }

    if depth >= 8 || *budget == 0 {
        out.push(FunnelVertex { pos: b, portal_idx: p_end, step_hop: false, ceil_h: b_ceil });
        return;
    }
    *budget -= 1;

    // 0) Lazy endpoint nudge if `a` or `b` itself is grazing a wall or step riser (`t_hit ~ 0` or `~ 1`).
    if t_hit <= 1e-3 {
        let mut cands: [[f32; 3]; 3] = [a; 3];
        let mut n_cands = 0usize;
        let grad_a = nudge_point_clear(geom, a);
        if d3(grad_a, a) > 0.02 {
            cands[n_cands] = grad_a;
            n_cands += 1;
        }
        if horiz > 0.45 {
            for step_m in [0.25f32, 0.45] {
                let frac = step_m / horiz;
                if frac < 0.65 {
                    let fwd = snap_vertex_floor(geom, lerp3(a, b, frac));
                    if (fwd[1] - a[1]).abs() <= 0.40 && d3(fwd, a) > 0.02 {
                        cands[n_cands] = fwd;
                        n_cands += 1;
                    }
                }
            }
        }
        let prev_is_step = out.last().is_some_and(|v| v.step_hop);
        for &cand_a in &cands[..n_cands] {
            let prev_ok = out.len() < 2
                || (prev_is_step && is_clear_walkable_step_riser(geom, out[out.len() - 2].pos, cand_a))
                || geom.corridor_sweep(out[out.len() - 2].pos, cand_a, TIGHT_CAPSULE_R).is_none();
            if prev_ok && geom.corridor_sweep(cand_a, cand_a, TIGHT_CAPSULE_R).is_none() {
                if let Some(last) = out.last_mut() {
                    last.pos = cand_a;
                    last.ceil_h = 0.0;
                }
                if geom.corridor_sweep(cand_a, b, TIGHT_CAPSULE_R).is_none() {
                    out.push(FunnelVertex { pos: b, portal_idx: p_end, step_hop: false, ceil_h: b_ceil });
                    return;
                }
                verify_and_subdivide_segment(geom, cand_a, b, b_ceil, p_start, p_end, portals, depth + 1, budget, out);
                return;
            }
        }
    }
    if t_hit >= 0.999 {
        let nudged_b = nudge_point_clear(geom, b);
        if d3(nudged_b, b) > 0.02 && geom.corridor_sweep(a, nudged_b, TIGHT_CAPSULE_R).is_none() {
            out.push(FunnelVertex::new(nudged_b, p_end));
            return;
        }
    }

    // 1) If intermediate portals were skipped, split using balanced binary search (preferring a
    //    hit-adjacent portal only when it sits in the interior 60% of `[lo_idx..hi_idx]`).
    let lo_idx = p_start.map_or(0, |idx| idx + 1);
    let hi_idx = p_end.unwrap_or(portals.len()).min(portals.len());
    if lo_idx < hi_idx {
        let span = hi_idx - lo_idx;
        let median_k = lo_idx + span / 2;
        let mut best_k = median_k;
        if span >= 3 {
            let margin = span / 5;
            let search_lo = lo_idx + margin;
            let search_hi = (hi_idx - margin).max(search_lo + 1);
            let mut best_d = f32::INFINITY;
            for (offset, sp) in portals[search_lo..search_hi].iter().enumerate() {
                let k = search_lo + offset;
                let dist = dxz(sp.mid, hit_pt);
                if dist < best_d && dxz(sp.mid, a) > 0.25 && dxz(sp.mid, b) > 0.25 {
                    best_d = dist;
                    best_k = k;
                }
            }
        }
        let (mid_pt, mid_ceil) = snap_vertex_floor_with_ceil(geom, portals[best_k].mid);
        if dxz(mid_pt, a) > 0.25 && dxz(mid_pt, b) > 0.25 {
            verify_and_subdivide_segment(geom, a, mid_pt, mid_ceil, p_start, Some(best_k), portals, depth + 1, budget, out);
            let cur_mid = out.last().map_or(mid_pt, |v| v.pos);
            verify_and_subdivide_segment(geom, cur_mid, b, b_ceil, Some(best_k), p_end, portals, depth + 1, budget, out);
            return;
        }
    }

    // 2) Ramp-crest / vertical-dip check: if the straight chord dipped below a convex ramp crest,
    //    inserting a floor-snapped point at the hit lifts the chord cleanly over the ridge.
    let clamped_hit = lerp3(a, b, t_hit.clamp(0.15, 0.85));
    let (floor_hit, fh_ceil) = snap_vertex_floor_with_ceil(geom, clamped_hit);
    if (floor_hit[1] - clamped_hit[1]).abs() > 0.08
        && floor_hit[1] <= a[1].max(b[1]) + 0.40
        && dxz(floor_hit, a) > 0.25
        && dxz(floor_hit, b) > 0.25
    {
        let ridge = nudge_point_clear(geom, floor_hit);
        let rc = if d3(ridge, floor_hit) < 1e-3 { fh_ceil } else { 0.0 };
        if geom.corridor_sweep(a, ridge, TIGHT_CAPSULE_R).is_none()
            && geom.corridor_sweep(ridge, b, TIGHT_CAPSULE_R).is_none()
        {
            out.push(FunnelVertex { pos: ridge, portal_idx: p_end, step_hop: false, ceil_h: rc });
            out.push(FunnelVertex { pos: b, portal_idx: p_end, step_hop: false, ceil_h: b_ceil });
            return;
        }
        verify_and_subdivide_segment(geom, a, ridge, rc, p_start, p_end, portals, depth + 1, budget, out);
        let cur_r = out.last().map_or(ridge, |v| v.pos);
        verify_and_subdivide_segment(geom, cur_r, b, b_ceil, p_start, p_end, portals, depth + 1, budget, out);
        return;
    }

    // 3) Single-portal or adjacent-portal clip: nudge the hit point away from the side obstacle
    //    along the clearance gradient (trying fine 0.12 m step for tight doorways), falling back
    //    to ±perp lateral probes only when gradient fails. Pre-filter candidates with 2 cheap rays.
    let eye = [floor_hit[0], floor_hit[1] + 0.90, floor_hit[2]];
    let grad = geom.clearance_gradient_xz(eye, 0.85);
    let gl = grad[0].hypot(grad[1]);
    let inv_h = 1.0 / horiz.max(1e-4);
    let perp_x = -(b[2] - a[2]) * inv_h;
    let perp_z = (b[0] - a[0]) * inv_h;
    let mut dirs: [((f32, f32), &[f32]); 3] = [
        ((0.0, 0.0), &[]),
        ((perp_x, perp_z), &[0.14, 0.34]),
        ((-perp_x, -perp_z), &[0.14, 0.34]),
    ];
    if gl > 1e-3 {
        dirs[0] = ((grad[0] / gl, grad[1] / gl), &[0.14, 0.38, 0.72]);
    }

    let mut half_clear_cand: Option<[f32; 3]> = None;
    for (dir_i, ((nx, nz), pushes)) in dirs.into_iter().enumerate() {
        if dir_i > 0 && half_clear_cand.is_some() {
            break;
        }
        for &push in pushes {
            let cand = snap_vertex_floor(
                geom,
                [floor_hit[0] + nx * push, floor_hit[1], floor_hit[2] + nz * push],
            );
            if (cand[1] - floor_hit[1]).abs() > 0.85 {
                continue;
            }
            // Fast 1-ray pre-filter skips obviously blocked candidates before `corridor_sweep`.
            if geom
                .raycast([a[0], a[1] + 0.71, a[2]], [cand[0], cand[1] + 0.71, cand[2]])
                .is_some()
            {
                continue;
            }
            if geom.corridor_sweep(a, cand, TIGHT_CAPSULE_R).is_none() {
                if geom
                    .raycast([cand[0], cand[1] + 0.71, cand[2]], [b[0], b[1] + 0.71, b[2]])
                    .is_none()
                    && geom.corridor_sweep(cand, b, TIGHT_CAPSULE_R).is_none()
                {
                    out.push(FunnelVertex::new(cand, p_end));
                    out.push(FunnelVertex { pos: b, portal_idx: p_end, step_hop: false, ceil_h: b_ceil });
                    return;
                }
                if half_clear_cand.is_none() && dxz(cand, a) > 0.25 && dxz(cand, b) > 0.25 {
                    half_clear_cand = Some(cand);
                }
            }
        }
    }
    if let Some(cand) = half_clear_cand {
        out.push(FunnelVertex::new(cand, p_end));
        verify_and_subdivide_segment(geom, cand, b, b_ceil, p_start, p_end, portals, depth + 1, budget, out);
        return;
    }

    // 4) Long curved ramp/staircase fallback: bisect at floor-snapped midpoint and recurse.
    if horiz > 1.2 {
        let (snapped_m, mc) = snap_vertex_floor_with_ceil(geom, lerp3(a, b, 0.5));
        let mid = nudge_point_clear(geom, snapped_m);
        let mid_c = if d3(mid, snapped_m) < 1e-3 { mc } else { 0.0 };
        if dxz(mid, a) > 0.25 && dxz(mid, b) > 0.25 {
            verify_and_subdivide_segment(geom, a, mid, mid_c, p_start, p_end, portals, depth + 1, budget, out);
            let cur_m = out.last().map_or(mid, |v| v.pos);
            verify_and_subdivide_segment(geom, cur_m, b, b_ceil, p_start, p_end, portals, depth + 1, budget, out);
            return;
        }
    }

    // 5) Fallback: if `b` came from a pulled portal endpoint, try its floor-snapped midpoint.
    if let Some(k) = p_end {
        if let Some(sp) = portals.get(k) {
            let mid = nudge_point_clear(geom, snap_vertex_floor(geom, sp.mid));
            if d3(mid, b) > 0.05 && geom.corridor_sweep(a, mid, TIGHT_CAPSULE_R).is_none() {
                out.push(FunnelVertex::new(mid, p_end));
                return;
            }
        }
    }

    out.push(FunnelVertex { pos: b, portal_idx: p_end, step_hop: false, ceil_h: b_ceil });
}

/// Fast clearance polish on corner or narrow-passage interior vertices that graze `< 0.48 m`
/// from a wall or pillar. Straight collinear points in wide hallways are already >= 1.2 m clear.
fn polish_walking_clearance(
    geom: &Geometry,
    verts: &mut Vec<FunnelVertex>,
    portals: &[ShrunkenPortal],
) {
    if verts.len() < 3 {
        return;
    }

    let mut nudged = 0usize;
    for i in 1..verts.len() - 1 {
        if nudged >= 2 {
            break;
        }
        if verts[i].step_hop || verts[i + 1].step_hop {
            continue;
        }
        let prev = verts[i - 1].pos;
        let p = verts[i].pos;
        let next = verts[i + 1].pos;
        let is_wide_portal = verts[i]
            .portal_idx
            .and_then(|k| portals.get(k))
            .is_some_and(|sp| sp.width_m >= 2.2);
        if is_wide_portal {
            // Only inspect wide-portal vertices that form a real turn (> ~15 deg); skip straight
            // collinear ramp subdivisions that sit in the middle of an open corridor.
            let d0x = p[0] - prev[0];
            let d0z = p[2] - prev[2];
            let d1x = next[0] - p[0];
            let d1z = next[2] - p[2];
            let l0 = d0x.hypot(d0z);
            let l1 = d1x.hypot(d1z);
            if l0 > 1e-4 && l1 > 1e-4 && (d0x * d1x + d0z * d1z) / (l0 * l1) > 0.965 {
                continue;
            }
        }
        let eye = [p[0], p[1] + 0.90, p[2]];
        let clr = geom.point_distance(eye, CLIP_GUARD_THRESHOLD_M);
        if clr >= CLIP_GUARD_THRESHOLD_M {
            continue;
        }
        let grad = geom.clearance_gradient_xz(eye, 0.85);
        let gl = grad[0].hypot(grad[1]);
        if gl < 1e-3 {
            continue;
        }
        let (nx, nz) = (grad[0] / gl, grad[1] / gl);
        let want = (CLEAR_TARGET_M - clr + 0.05).clamp(0.08, 0.65);
        for frac in [1.0f32, 0.55] {
            let step = want * frac;
            let cand = snap_vertex_floor(geom, [p[0] + nx * step, p[1], p[2] + nz * step]);
            if (cand[1] - p[1]).abs() > 0.75 {
                continue;
            }
            let cand_clr = geom.point_distance([cand[0], cand[1] + 0.90, cand[2]], 0.80);
            if cand_clr <= clr + 0.02 {
                continue;
            }
            if geom.corridor_sweep(prev, cand, TIGHT_CAPSULE_R).is_none()
                && geom.corridor_sweep(cand, next, TIGHT_CAPSULE_R).is_none()
            {
                verts[i].pos = cand;
                verts[i].ceil_h = 0.0;
                nudged += 1;
                break;
            }
        }
    }
}

fn collect_blocking_dynamics(dynamics: &[DynamicObstacle]) -> Vec<&DynamicObstacle> {
    dynamics
        .iter()
        .filter(|d| {
            d.has_valid_bounds()
                && matches!(
                    d.kind,
                    DynamicObstacleKind::TallPillar
                        | DynamicObstacleKind::PopUpBarrier
                        | DynamicObstacleKind::MovingPlatform
                )
        })
        .collect()
}

#[inline]
fn seg_hits_blocking_dynamic(a: [f32; 3], b: [f32; 3], d: &DynamicObstacle) -> bool {
    const PAD_XZ: f32 = 0.55;
    let y_pad = match d.kind {
        DynamicObstacleKind::TallPillar => 0.65,
        DynamicObstacleKind::PopUpBarrier => 0.25,
        _ => 0.0,
    };
    let lo = [d.lo[0] - PAD_XZ, d.lo[1] - y_pad, d.lo[2] - PAD_XZ];
    let hi = [d.hi[0] + PAD_XZ, d.hi[1] + y_pad, d.hi[2] + PAD_XZ];
    seg_hits_aabb([a[0], a[1] + 0.90, a[2]], [b[0], b[1] + 0.90, b[2]], lo, hi)
}

#[inline]
fn is_smoothed_chord_clear(
    geom: &Geometry,
    a: [f32; 3],
    b: [f32; 3],
    blockers: &[&DynamicObstacle],
) -> bool {
    if blockers.iter().any(|d| seg_hits_blocking_dynamic(a, b, d)) {
        return false;
    }
    let Some(t_hit) = geom.corridor_sweep(a, b, TIGHT_CAPSULE_R) else {
        return true;
    };
    let hit_pt = lerp3(a, b, t_hit);
    geom.raycast(
        [hit_pt[0], hit_pt[1] + 0.25, hit_pt[2]],
        [hit_pt[0], hit_pt[1] + LOW_VENT_CEIL_THRESHOLD_M, hit_pt[2]],
    )
    .is_some()
        && crouch_corridor_sweep(geom, a, b, TIGHT_CAPSULE_R).is_none()
}

#[inline]
fn portal_alpha_bounds(p: &CorridorPortal, cfg: ElasticBandConfig) -> (f32, f32) {
    let w = dxz(p.left, p.right);
    if w < DOORWAY_WIDTH_THRESHOLD_M || w <= 1e-4 {
        return (0.5, 0.5);
    }
    let margin_frac = (cfg.min_wall_margin_m.max(0.0) / w).min(0.5);
    let pull_edge = (0.5 - cfg.max_portal_pull_ratio.clamp(0.0, 0.5)).max(0.0);
    let lo = margin_frac.max(pull_edge).min(0.5);
    let hi = (1.0 - lo).max(lo);
    (lo, hi)
}

#[inline]
fn project_point_portal_xz(pt: [f32; 3], p: &CorridorPortal) -> f32 {
    let ex = p.right[0] - p.left[0];
    let ez = p.right[2] - p.left[2];
    let e2 = ex * ex + ez * ez;
    if e2 <= 1e-8 {
        return 0.5;
    }
    (((pt[0] - p.left[0]) * ex + (pt[2] - p.left[2]) * ez) / e2).clamp(0.0, 1.0)
}

#[inline]
fn intersect_chord_portal_xz(a: [f32; 3], b: [f32; 3], p: &CorridorPortal) -> f32 {
    let abx = b[0] - a[0];
    let abz = b[2] - a[2];
    let ex = p.right[0] - p.left[0];
    let ez = p.right[2] - p.left[2];
    let denom = abx * ez - abz * ex;
    if denom.abs() > 1e-5 {
        let px = p.left[0] - a[0];
        let pz = p.left[2] - a[2];
        ((px * abz - pz * abx) / denom).clamp(0.0, 1.0)
    } else {
        project_point_portal_xz(lerp3(a, b, 0.5), p)
    }
}

#[inline]
fn pt_seg_dist_xz(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = b[0] - a[0];
    let dz = b[2] - a[2];
    let l2 = dx * dx + dz * dz;
    if l2 <= 1e-8 {
        return dxz(p, a);
    }
    let t = (((p[0] - a[0]) * dx + (p[2] - a[2]) * dz) / l2).clamp(0.0, 1.0);
    (p[0] - (a[0] + dx * t)).hypot(p[2] - (a[2] + dz * t))
}

#[derive(Clone, Copy)]
struct BandNode {
    pos: [f32; 3],
    base_pos: [f32; 3],
    portal_idx: Option<usize>,
    alpha: f32,
    base_alpha: f32,
    lo: f32,
    hi: f32,
    locked: bool,
    step_hop: bool,
    ceil_h: f32,
    base_ceil_h: f32,
}

/// Bounded Gauss-Seidel minimum-curvature Elastic Band portal smoother (`#170`).
///
/// Replaces sharp SSFA corner chains in wide corridors with smooth racing-line arcs while
/// keeping `Doorway`, `LowVent`, `step_hop`, and run endpoints locked and rolling back any
/// portal displacement whose incident chords clip static geometry or blocking dynamics.
fn elastic_band_smooth(
    geom: &Geometry,
    verified: &mut Vec<FunnelVertex>,
    raw_portals: &[CorridorPortal],
    dynamics: &[DynamicObstacle],
    cfg: ElasticBandConfig,
) {
    if cfg.iterations == 0 || verified.len() < 3 || raw_portals.is_empty() {
        return;
    }

    let blockers = collect_blocking_dynamics(dynamics);
    let mut nodes: Vec<BandNode> = Vec::with_capacity(verified.len() + raw_portals.len().min(32));

    for i in 0..verified.len() {
        let v = verified[i];
        let is_endpoint = i == 0 || i + 1 == verified.len();
        let adj_step = v.step_hop || verified.get(i + 1).is_some_and(|next| next.step_hop);
        let low_vent = v.ceil_h > 0.0 && v.ceil_h < LOW_VENT_CEIL_THRESHOLD_M;

        let (alpha, lo, hi, locked) = if is_endpoint || adj_step || low_vent {
            (0.5, 0.5, 0.5, true)
        } else if let Some(k) = v.portal_idx.filter(|&k| k < raw_portals.len()) {
            let p = &raw_portals[k];
            let (lo, hi) = portal_alpha_bounds(p, cfg);
            let proj = project_point_portal_xz(v.pos, p);
            let on_portal = dxz(lerp3(p.left, p.right, proj), v.pos) <= 0.15;
            if hi - lo <= 1e-4 || !on_portal {
                (proj, proj, proj, true)
            } else {
                (proj, lo, hi, false)
            }
        } else {
            (0.5, 0.5, 0.5, true)
        };

        nodes.push(BandNode {
            pos: v.pos,
            base_pos: v.pos,
            portal_idx: v.portal_idx,
            alpha,
            base_alpha: alpha,
            lo,
            hi,
            locked,
            step_hop: v.step_hop,
            ceil_h: v.ceil_h,
            base_ceil_h: v.ceil_h,
        });

        // Seed skipped interior portals between consecutive verified anchors so single-apex corners
        // can curve smoothly across adjacent wide portals without bending through narrow doorways.
        if i + 1 < verified.len() && !verified[i + 1].step_hop {
            let a = v.pos;
            let b = verified[i + 1].pos;
            let ab_len = dxz(a, b);
            if ab_len < 1.2 {
                continue;
            }
            let lo_k = v.portal_idx.map_or(0, |k| k + 1);
            let hi_k = verified[i + 1]
                .portal_idx
                .unwrap_or(raw_portals.len())
                .min(raw_portals.len());
            if lo_k >= hi_k {
                continue;
            }
            for (offset, p) in raw_portals[lo_k..hi_k].iter().enumerate() {
                let k = lo_k + offset;
                let w = dxz(p.left, p.right);
                if w <= 1e-4 {
                    continue;
                }
                let prev_pos = nodes.last().unwrap().pos;
                if w < DOORWAY_WIDTH_THRESHOLD_M {
                    let mid = lerp3(p.left, p.right, 0.5);
                    if pt_seg_dist_xz(mid, a, b) <= 0.50
                        && dxz(mid, prev_pos) >= 0.30
                        && dxz(mid, b) >= 0.30
                    {
                        let t = (dxz(a, mid) / ab_len).clamp(0.0, 1.0);
                        let exp_y = a[1] + (b[1] - a[1]) * t;
                        let (snapped, ceil_h) = snap_vertex_floor_with_ceil(geom, mid);
                        if (snapped[1] - exp_y).abs() <= 0.45 {
                            nodes.push(BandNode {
                                pos: snapped,
                                base_pos: snapped,
                                portal_idx: Some(k),
                                alpha: 0.5,
                                base_alpha: 0.5,
                                lo: 0.5,
                                hi: 0.5,
                                locked: true,
                                step_hop: false,
                                ceil_h,
                                base_ceil_h: ceil_h,
                            });
                        }
                    }
                    continue;
                }
                let (lo, hi) = portal_alpha_bounds(p, cfg);
                let u = intersect_chord_portal_xz(a, b, p).clamp(lo, hi);
                let cand = lerp3(p.left, p.right, u);
                if dxz(cand, prev_pos) < 0.70
                    || dxz(cand, b) < 0.70
                    || pt_seg_dist_xz(cand, a, b) > 0.40
                {
                    continue;
                }
                let t = (dxz(a, cand) / ab_len).clamp(0.0, 1.0);
                let exp_y = a[1] + (b[1] - a[1]) * t;
                let (snapped, ceil_h) = snap_vertex_floor_with_ceil(geom, cand);
                if (snapped[1] - exp_y).abs() > 0.45 {
                    continue;
                }
                let is_low = ceil_h < LOW_VENT_CEIL_THRESHOLD_M;
                nodes.push(BandNode {
                    pos: snapped,
                    base_pos: snapped,
                    portal_idx: Some(k),
                    alpha: u,
                    base_alpha: u,
                    lo: if is_low { u } else { lo },
                    hi: if is_low { u } else { hi },
                    locked: is_low || (hi - lo <= 1e-4),
                    step_hop: false,
                    ceil_h,
                    base_ceil_h: ceil_h,
                });
            }
        }
    }

    if !nodes.iter().any(|n| !n.locked) {
        return;
    }

    // Pure-arithmetic Gauss-Seidel coordinate descent minimizing arc-length-normalized discrete
    // curvature ||(p_{j+1}-p_j)/h+ - (p_j-p_{j-1})/h-||^2 with gentle elastic tension to prevent
    // cubic-spline overshoot on straight hallway legs.
    const H_MIN_M: f32 = 0.50;
    const W_TENSION: f32 = 0.20;
    let n_last = nodes.len() - 1;
    let uv = |nodes: &[BandNode], j: usize| -> (f32, f32) {
        let hm = dxz(nodes[j - 1].pos, nodes[j].pos).max(H_MIN_M);
        let hp = dxz(nodes[j].pos, nodes[j + 1].pos).max(H_MIN_M);
        (1.0 / hm, 1.0 / hp)
    };

    for _ in 0..cfg.iterations {
        for i in 1..n_last {
            if nodes[i].locked {
                continue;
            }
            let Some(k) = nodes[i].portal_idx else {
                continue;
            };
            let p = &raw_portals[k];
            let ex = p.right[0] - p.left[0];
            let ez = p.right[2] - p.left[2];
            let e2 = ex * ex + ez * ez;
            if e2 <= 1e-8 {
                continue;
            }

            let (ui, vi) = uv(&nodes, i);
            let c0 = -(ui + vi);
            let b0x = ui * nodes[i - 1].pos[0] + vi * nodes[i + 1].pos[0];
            let b0z = ui * nodes[i - 1].pos[2] + vi * nodes[i + 1].pos[2];
            let mut numx = -c0 * b0x;
            let mut numz = -c0 * b0z;
            let mut den = c0 * c0;

            if i >= 2 {
                let (um, vm) = uv(&nodes, i - 1);
                let cm = vm;
                let bmx = um * nodes[i - 2].pos[0] - (um + vm) * nodes[i - 1].pos[0];
                let bmz = um * nodes[i - 2].pos[2] - (um + vm) * nodes[i - 1].pos[2];
                numx -= cm * bmx;
                numz -= cm * bmz;
                den += cm * cm;
            }
            if i + 2 <= n_last {
                let (up, vp) = uv(&nodes, i + 1);
                let cp = up;
                let bpx = vp * nodes[i + 2].pos[0] - (up + vp) * nodes[i + 1].pos[0];
                let bpz = vp * nodes[i + 2].pos[2] - (up + vp) * nodes[i + 1].pos[2];
                numx -= cp * bpx;
                numz -= cp * bpz;
                den += cp * cp;
            }

            let wt = W_TENSION * (ui * ui + vi * vi);
            let inv_uv = 1.0 / (ui + vi);
            numx += wt * (ui * nodes[i - 1].pos[0] + vi * nodes[i + 1].pos[0]) * inv_uv;
            numz += wt * (ui * nodes[i - 1].pos[2] + vi * nodes[i + 1].pos[2]) * inv_uv;
            den += wt;

            let tx = numx / den;
            let tz = numz / den;
            let alpha = (((tx - p.left[0]) * ex + (tz - p.left[2]) * ez) / e2)
                .clamp(nodes[i].lo, nodes[i].hi);
            nodes[i].alpha = alpha;
            nodes[i].pos = lerp3(p.left, p.right, alpha);
        }
    }

    // Floor-snap moved vertices and reject any slide that drops into a pit or under a low vent.
    for node in &mut nodes {
        if node.locked || (node.alpha - node.base_alpha).abs() <= 1e-4 {
            node.pos = node.base_pos;
            node.alpha = node.base_alpha;
            node.ceil_h = node.base_ceil_h;
            continue;
        }
        let (snapped, ceil_h) = snap_vertex_floor_with_ceil(geom, node.pos);
        if (snapped[1] - node.base_pos[1]).abs() > 0.75 || ceil_h < LOW_VENT_CEIL_THRESHOLD_M {
            node.pos = node.base_pos;
            node.alpha = node.base_alpha;
            node.ceil_h = node.base_ceil_h;
        } else {
            node.pos = snapped;
            node.ceil_h = ceil_h;
        }
    }

    // Strict per-chord corridor_sweep + dynamic-blocker validation with localized rollback.
    let damp_node = |node: &mut BandNode, frac: f32| {
        if node.locked {
            return;
        }
        if frac <= 0.0 {
            node.pos = node.base_pos;
            node.alpha = node.base_alpha;
            node.ceil_h = node.base_ceil_h;
            return;
        }
        if let Some(k) = node.portal_idx {
            let p = &raw_portals[k];
            let a = node.base_alpha + (node.alpha - node.base_alpha) * frac;
            let (snapped, ceil_h) = snap_vertex_floor_with_ceil(geom, lerp3(p.left, p.right, a));
            if (snapped[1] - node.base_pos[1]).abs() <= 0.75 && ceil_h >= LOW_VENT_CEIL_THRESHOLD_M
            {
                node.pos = snapped;
                node.alpha = a;
                node.ceil_h = ceil_h;
            } else {
                node.pos = node.base_pos;
                node.alpha = node.base_alpha;
                node.ceil_h = node.base_ceil_h;
            }
        }
    };

    for i in 0..nodes.len() - 1 {
        if nodes[i + 1].step_hop
            || is_smoothed_chord_clear(geom, nodes[i].pos, nodes[i + 1].pos, &blockers)
        {
            continue;
        }
        let orig_i = nodes[i];
        let orig_next = nodes[i + 1];
        for frac in [0.5f32, 0.25, 0.0] {
            nodes[i] = orig_i;
            nodes[i + 1] = orig_next;
            damp_node(&mut nodes[i], frac);
            damp_node(&mut nodes[i + 1], frac);
            let cur_ok = is_smoothed_chord_clear(geom, nodes[i].pos, nodes[i + 1].pos, &blockers);
            let prev_ok = i == 0
                || nodes[i].step_hop
                || is_smoothed_chord_clear(geom, nodes[i - 1].pos, nodes[i].pos, &blockers);
            if cur_ok && prev_ok {
                break;
            }
        }
    }

    // Final invariant check: every non-step-hop chord must be static-clear (and dynamic-clear
    // unless the original unsmoothed chord already intersected a dynamic obstacle that
    // `detour_blocking_dynamics` will route around next).
    for i in 0..nodes.len() - 1 {
        if nodes[i + 1].step_hop {
            continue;
        }
        if !is_smoothed_chord_clear(geom, nodes[i].pos, nodes[i + 1].pos, &[]) {
            return;
        }
        let hits_dyn = blockers
            .iter()
            .any(|d| seg_hits_blocking_dynamic(nodes[i].pos, nodes[i + 1].pos, d));
        if hits_dyn {
            let base_hits_dyn = blockers
                .iter()
                .any(|d| seg_hits_blocking_dynamic(nodes[i].base_pos, nodes[i + 1].base_pos, d));
            if !base_hits_dyn {
                return;
            }
        }
    }

    // Collapse redundant unlocked near-collinear interior nodes into long straight chords without
    // increasing local peak turn angle (so smooth curved racing-line apexes are never collapsed
    // back into a single sharp corner), while preserving vertical inflections and zero wall clips.
    const SIMPLIFY_MAX_DEV_M: f32 = 0.25;
    const SIMPLIFY_MAX_Y_DEV_M: f32 = 0.18;
    const SIMPLIFY_MAX_TURN_INC_RAD: f32 = 0.05;
    let turn_xz = |a: [f32; 3], b: [f32; 3], c: [f32; 3]| -> f32 {
        let d0x = b[0] - a[0];
        let d0z = b[2] - a[2];
        let d1x = c[0] - b[0];
        let d1z = c[2] - b[2];
        let l0 = d0x.hypot(d0z);
        let l1 = d1x.hypot(d1z);
        if l0 > 1e-4 && l1 > 1e-4 {
            ((d0x * d1x + d0z * d1z) / (l0 * l1)).clamp(-1.0, 1.0).acos()
        } else {
            0.0
        }
    };

    let mut kept = nodes;
    loop {
        let mut best_remove: Option<(usize, f32)> = None;
        for k in 1..kept.len().saturating_sub(1) {
            if kept[k].locked || kept[k].step_hop || kept[k + 1].step_hop {
                continue;
            }
            let a = kept[k - 1].pos;
            let p = kept[k].pos;
            let b = kept[k + 1].pos;
            if pt_seg_dist_xz(p, a, b) > SIMPLIFY_MAX_DEV_M {
                continue;
            }
            let ab_len = dxz(a, b);
            let t = if ab_len > 1e-4 {
                (dxz(a, p) / ab_len).clamp(0.0, 1.0)
            } else {
                0.5
            };
            let chord_y = a[1] + (b[1] - a[1]) * t;
            if (p[1] - chord_y).abs() > SIMPLIFY_MAX_Y_DEV_M {
                continue;
            }
            let mut old_max = turn_xz(a, p, b);
            let mut new_max = 0.0f32;
            if k >= 2 {
                old_max = old_max.max(turn_xz(kept[k - 2].pos, a, p));
                new_max = new_max.max(turn_xz(kept[k - 2].pos, a, b));
            }
            if k + 2 < kept.len() {
                old_max = old_max.max(turn_xz(p, b, kept[k + 2].pos));
                new_max = new_max.max(turn_xz(a, b, kept[k + 2].pos));
            }
            if new_max <= old_max + SIMPLIFY_MAX_TURN_INC_RAD
                && best_remove.is_none_or(|(_, score)| new_max < score)
                && is_smoothed_chord_clear(geom, a, b, &blockers)
            {
                best_remove = Some((k, new_max));
            }
        }
        if let Some((k, _)) = best_remove {
            kept.remove(k);
        } else {
            break;
        }
    }

    *verified = kept
        .into_iter()
        .map(|n| FunnelVertex {
            pos: n.pos,
            portal_idx: n.portal_idx,
            step_hop: n.step_hop,
            ceil_h: n.ceil_h,
        })
        .collect();
}

/// If a straight walking segment inside a wide polygon intersects a blocking dynamic obstacle
/// (`TallPillar`, `PopUpBarrier`, or `MovingPlatform`), splices a verified 2-corner lateral bypass
/// around the box while keeping `DoorLeaf` strictly passable.
fn detour_blocking_dynamics(
    geom: &Geometry,
    verts: &mut Vec<FunnelVertex>,
    dynamics: &[DynamicObstacle],
) {
    let blockers = collect_blocking_dynamics(dynamics);
    if blockers.is_empty() || verts.len() < 2 {
        return;
    }

    let mut out = Vec::with_capacity(verts.len() + 4);
    out.push(verts[0]);
    for i in 0..verts.len() - 1 {
        let a = verts[i].pos;
        let b = verts[i + 1].pos;
        let p_idx = verts[i + 1].portal_idx;
        let hit_obs = blockers
            .iter()
            .copied()
            .find(|d| seg_hits_blocking_dynamic(a, b, d));
        if let Some(obs) = hit_obs {
            let dx = b[0] - a[0];
            let dz = b[2] - a[2];
            let len = dx.hypot(dz).max(1e-4);
            let (ux, uz) = (dx / len, dz / len);
            let (px, pz) = (-uz, ux);
            let cx = 0.5 * (obs.lo[0] + obs.hi[0]);
            let cz = 0.5 * (obs.lo[2] + obs.hi[2]);
            let hx = 0.5 * (obs.hi[0] - obs.lo[0]);
            let hz = 0.5 * (obs.hi[2] - obs.lo[2]);
            // Project box half-extents onto segment forward and perpendicular axes.
            let proj_fwd = hx * ux.abs() + hz * uz.abs() + 0.65;
            let proj_lat = hx * px.abs() + hz * pz.abs() + 0.70;
            let mid_y = 0.5 * (a[1] + b[1]);

            let mut best: Option<(f32, [f32; 3], [f32; 3])> = None;
            for sign in [1.0f32, -1.0] {
                let lat = sign * proj_lat;
                let c1 = snap_vertex_floor(geom, [cx - ux * proj_fwd + px * lat, mid_y, cz - uz * proj_fwd + pz * lat]);
                let c2 = snap_vertex_floor(geom, [cx + ux * proj_fwd + px * lat, mid_y, cz + uz * proj_fwd + pz * lat]);
                let clear_static = geom.corridor_sweep(a, c1, TIGHT_CAPSULE_R).is_none()
                    && geom.corridor_sweep(c1, c2, TIGHT_CAPSULE_R).is_none()
                    && geom.corridor_sweep(c2, b, TIGHT_CAPSULE_R).is_none();
                let clear_dyn = !blockers.iter().any(|o| {
                    seg_hits_blocking_dynamic(a, c1, o)
                        || seg_hits_blocking_dynamic(c1, c2, o)
                        || seg_hits_blocking_dynamic(c2, b, o)
                });
                if clear_static && clear_dyn {
                    let cost = d3(a, c1) + d3(c1, c2) + d3(c2, b);
                    if best.is_none_or(|(bc, _, _)| cost < bc) {
                        best = Some((cost, c1, c2));
                    }
                }
            }
            if let Some((_, c1, c2)) = best {
                out.push(FunnelVertex::new(c1, p_idx));
                out.push(FunnelVertex::new(c2, p_idx));
            }
        }
        out.push(verts[i + 1]);
    }
    *verts = out;
}

/// Processes one contiguous walking run: shrinks portals inward, runs SSFA, verifies zero static
/// wall clips, applies Elastic Band curvature smoothing, polishes rare grazing vertices, and skirts
/// blocking dynamic obstacles.
fn funnel_walking_run(
    geom: &Geometry,
    run_start: [f32; 3],
    run_end: [f32; 3],
    raw_portals: &[CorridorPortal],
    dynamics: &[DynamicObstacle],
    elastic_cfg: ElasticBandConfig,
) -> (Vec<[f32; 3]>, Vec<f32>, Vec<bool>, Vec<Option<f32>>) {
    let shrunken: Vec<ShrunkenPortal> = raw_portals.iter().map(ShrunkenPortal::from_portal).collect();
    let mut raw_verts = insert_3d_vertical_inflections(
        ssfa_walking_run(run_start, run_end, &shrunken),
        &shrunken,
    );
    for v in &mut raw_verts {
        let (snapped, ceil_h) = snap_vertex_floor_with_ceil(geom, v.pos);
        v.pos = snapped;
        v.ceil_h = ceil_h;
    }

    // Verify & repair every walking segment against static PhysX collision, chaining from the
    // latest repaired vertex so endpoint nudges propagate cleanly into the next segment.
    let mut verified = Vec::with_capacity(raw_verts.len() + 4);
    verified.push(raw_verts[0]);
    for next in &raw_verts[1..] {
        let prev = *verified.last().unwrap();
        let mut budget: u8 = 8;
        verify_and_subdivide_segment(
            geom,
            prev.pos,
            next.pos,
            next.ceil_h,
            prev.portal_idx,
            next.portal_idx,
            &shrunken,
            0,
            &mut budget,
            &mut verified,
        );
    }

    elastic_band_smooth(geom, &mut verified, raw_portals, dynamics, elastic_cfg);
    polish_walking_clearance(geom, &mut verified, &shrunken);
    detour_blocking_dynamics(geom, &mut verified, dynamics);

    // Compute minimum crossed portal width and step-hop flags per final segment.
    let mut pts = Vec::with_capacity(verified.len());
    let mut ceils = Vec::with_capacity(verified.len());
    let mut run_jumps = Vec::with_capacity(verified.len().saturating_sub(1));
    let mut widths = Vec::with_capacity(verified.len().saturating_sub(1));
    for v in &verified {
        pts.push(v.pos);
        ceils.push(v.ceil_h);
    }
    for w in verified.windows(2) {
        run_jumps.push(w[1].step_hop);
        let lo = w[0].portal_idx.unwrap_or(0);
        let hi = w[1].portal_idx.map_or(shrunken.len(), |idx| (idx + 1).min(shrunken.len()));
        let mut min_w = f32::INFINITY;
        if lo < hi && !shrunken.is_empty() {
            for sp in &shrunken[lo..hi] {
                if sp.width_m > 1e-3 {
                    min_w = min_w.min(sp.width_m);
                }
            }
        }
        widths.push(min_w.is_finite().then_some(min_w));
    }
    (pts, ceils, run_jumps, widths)
}

#[inline]
fn probe_ceiling_at(geom: &Geometry, p: [f32; 3]) -> f32 {
    let start_y = p[1] + 0.20;
    let top_y = p[1] + MAX_CEILING_PROBE_M;
    geom.raycast([p[0], start_y, p[2]], [p[0], top_y, p[2]])
        .map_or(MAX_CEILING_PROBE_M, |hit_t| 0.20 + hit_t * (MAX_CEILING_PROBE_M - 0.20))
}

#[inline]
fn probe_segment_ceiling_h(geom: &Geometry, a: [f32; 3], b: [f32; 3], ceil_a: f32, ceil_b: f32) -> f32 {
    let mut min_h = ceil_a.min(ceil_b);
    if min_h >= LOW_VENT_CEIL_THRESHOLD_M && dxz(a, b) > 6.0 {
        min_h = min_h.min(probe_ceiling_at(geom, lerp3(a, b, 0.5)));
    }
    min_h
}

#[inline]
fn probe_lateral_width(geom: &Geometry, a: [f32; 3], b: [f32; 3]) -> f32 {
    const MAX_SIDE_M: f32 = 4.0;
    let mid = lerp3(a, b, 0.5);
    let dx = b[0] - a[0];
    let dz = b[2] - a[2];
    let len = dx.hypot(dz);
    let (px, pz) = if len > 1e-4 {
        (-dz / len, dx / len)
    } else {
        (1.0, 0.0)
    };
    let origin = [mid[0], mid[1] + 0.90, mid[2]];
    let left_d = geom
        .raycast(origin, [origin[0] + px * MAX_SIDE_M, origin[1], origin[2] + pz * MAX_SIDE_M])
        .map_or(MAX_SIDE_M, |t| t * MAX_SIDE_M);
    let right_d = geom
        .raycast(origin, [origin[0] - px * MAX_SIDE_M, origin[1], origin[2] - pz * MAX_SIDE_M])
        .map_or(MAX_SIDE_M, |t| t * MAX_SIDE_M);
    (left_d + right_d).max(0.1)
}

/// Computes rich per-segment [`CorridorSegment`] metadata for any corridor polyline.
pub fn build_segment_metadata(
    geom: &Geometry,
    pts: &[[f32; 3]],
    jumps: &[bool],
    link_ids: &[Option<u32>],
    portal_widths: &[Option<f32>],
    link_meta: &dyn Fn(u32) -> Option<ParkourLinkSpec>,
) -> Vec<CorridorSegment> {
    build_segment_metadata_cached(geom, pts, &[], jumps, link_ids, portal_widths, link_meta)
}

fn build_segment_metadata_cached(
    geom: &Geometry,
    pts: &[[f32; 3]],
    cached_ceils: &[f32],
    jumps: &[bool],
    link_ids: &[Option<u32>],
    portal_widths: &[Option<f32>],
    link_meta: &dyn Fn(u32) -> Option<ParkourLinkSpec>,
) -> Vec<CorridorSegment> {
    let seg_count = pts.len().saturating_sub(1);
    let mut segments = Vec::with_capacity(seg_count);
    let vert_ceils: Vec<f32> = pts
        .iter()
        .enumerate()
        .map(|(i, &p)| {
            let c = cached_ceils.get(i).copied().unwrap_or(0.0);
            if c > 0.0 {
                c
            } else {
                probe_ceiling_at(geom, p)
            }
        })
        .collect();

    for i in 0..seg_count {
        let a = pts[i];
        let b = pts[i + 1];
        let is_jump = jumps.get(i).copied().unwrap_or(false);
        let link_user_id = link_ids.get(i).copied().flatten();
        let link_spec = link_user_id.and_then(link_meta);
        let mut ceiling_h_m = probe_segment_ceiling_h(geom, a, b, vert_ceils[i], vert_ceils[i + 1]);
        if let Some(spec) = link_spec {
            if matches!(
                spec.kind,
                ParkourLinkKind::WallHopShaft | ParkourLinkKind::HighClimbOrFlight
            ) && spec.ceiling_h_m > ceiling_h_m
            {
                ceiling_h_m = spec.ceiling_h_m;
            }
        }
        let portal_width_m = portal_widths
            .get(i)
            .copied()
            .flatten()
            .unwrap_or_else(|| probe_lateral_width(geom, a, b));

        let turn_angle_rad = if i + 2 < pts.len() {
            let c = pts[i + 2];
            let d0x = b[0] - a[0];
            let d0z = b[2] - a[2];
            let d1x = c[0] - b[0];
            let d1z = c[2] - b[2];
            let l0 = d0x.hypot(d0z);
            let l1 = d1x.hypot(d1z);
            if l0 > 1e-4 && l1 > 1e-4 {
                let cos = ((d0x * d1x + d0z * d1z) / (l0 * l1)).clamp(-1.0, 1.0);
                cos.acos()
            } else {
                0.0
            }
        } else {
            0.0
        };

        let edge_kind = if is_jump || link_user_id.is_some() {
            let kind = link_spec
                .map(|m| m.kind)
                .unwrap_or_else(|| {
                    let dy = b[1] - a[1];
                    if dy > 0.5 {
                        ParkourLinkKind::Climb
                    } else if dy < -0.5 {
                        ParkourLinkKind::Drop
                    } else {
                        ParkourLinkKind::Vault
                    }
                });
            CorridorEdgeKind::Parkour(kind)
        } else if ceiling_h_m < LOW_VENT_CEIL_THRESHOLD_M {
            CorridorEdgeKind::LowVent
        } else if portal_width_m < DOORWAY_WIDTH_THRESHOLD_M {
            CorridorEdgeKind::Doorway
        } else {
            CorridorEdgeKind::Walk
        };

        segments.push(CorridorSegment {
            portal_width_m,
            ceiling_h_m,
            turn_angle_rad,
            edge_kind,
            link_user_id,
        });
    }

    segments
}

/// Converts a Detour [`PortalCorridor`] into a clearance-centered, Elastic-Band-smoothed 3D
/// polyline with jump flags and rich per-segment [`CorridorSegment`] metadata.
pub fn funnel_portal_corridor(
    corridor: &PortalCorridor,
    geom: &Geometry,
    dynamics: &[DynamicObstacle],
    link_meta: &dyn Fn(u32) -> Option<ParkourLinkSpec>,
) -> (Vec<[f32; 3]>, Vec<bool>, Vec<CorridorSegment>) {
    funnel_portal_corridor_with_config(
        corridor,
        geom,
        dynamics,
        link_meta,
        ElasticBandConfig::default(),
    )
}

/// Like [`funnel_portal_corridor`], with explicit [`ElasticBandConfig`] smoothing controls.
pub fn funnel_portal_corridor_with_config(
    corridor: &PortalCorridor,
    geom: &Geometry,
    dynamics: &[DynamicObstacle],
    link_meta: &dyn Fn(u32) -> Option<ParkourLinkSpec>,
    elastic_cfg: ElasticBandConfig,
) -> (Vec<[f32; 3]>, Vec<bool>, Vec<CorridorSegment>) {
    let mut pts: Vec<[f32; 3]> = Vec::with_capacity(corridor.portals.len().min(64) + 2);
    let mut vert_ceils: Vec<f32> = Vec::with_capacity(corridor.portals.len().min(64) + 2);
    let mut jumps: Vec<bool> = Vec::with_capacity(corridor.portals.len().min(64) + 1);
    let mut link_ids: Vec<Option<u32>> = Vec::with_capacity(corridor.portals.len().min(64) + 1);
    let mut portal_widths: Vec<Option<f32>> = Vec::with_capacity(corridor.portals.len().min(64) + 1);

    let push_walk_run = |run_pts: Vec<[f32; 3]>,
                         run_ceils: Vec<f32>,
                         run_jumps: Vec<bool>,
                         run_widths: Vec<Option<f32>>,
                         pts: &mut Vec<[f32; 3]>,
                         vert_ceils: &mut Vec<f32>,
                         jumps: &mut Vec<bool>,
                         link_ids: &mut Vec<Option<u32>>,
                         portal_widths: &mut Vec<Option<f32>>| {
        if run_pts.is_empty() {
            return;
        }
        let start_idx = if let Some(&last) = pts.last() {
            if d3(last, run_pts[0]) < 0.05 {
                1
            } else {
                pts.push(run_pts[0]);
                vert_ceils.push(run_ceils.first().copied().unwrap_or(0.0));
                jumps.push(false);
                link_ids.push(None);
                portal_widths.push(run_widths.first().copied().flatten());
                1
            }
        } else {
            pts.push(run_pts[0]);
            vert_ceils.push(run_ceils.first().copied().unwrap_or(0.0));
            1
        };
        for k in start_idx..run_pts.len() {
            let p = run_pts[k];
            if pts.last().is_some_and(|&prev| d3(prev, p) < 1e-4) {
                continue;
            }
            pts.push(p);
            vert_ceils.push(run_ceils.get(k).copied().unwrap_or(0.0));
            jumps.push(run_jumps.get(k - 1).copied().unwrap_or(false));
            link_ids.push(None);
            portal_widths.push(run_widths.get(k - 1).copied().flatten());
        }
    };

    let mut run_start = corridor.start_pos;
    let mut walk_start_idx = 0usize;
    let mut k = 0usize;

    while k < corridor.portals.len() {
        let p = &corridor.portals[k];
        if p.is_offmesh_link {
            let takeoff = p.left;
            let (run_pts, run_ceils, run_jumps, run_widths) = funnel_walking_run(
                geom,
                run_start,
                takeoff,
                &corridor.portals[walk_start_idx..k],
                dynamics,
                elastic_cfg,
            );
            push_walk_run(
                run_pts,
                run_ceils,
                run_jumps,
                run_widths,
                &mut pts,
                &mut vert_ceils,
                &mut jumps,
                &mut link_ids,
                &mut portal_widths,
            );

            // Exit portal (if present) carries the exact off-mesh landing point.
            let (raw_landing, next_k) = if k + 1 < corridor.portals.len() {
                (corridor.portals[k + 1].left, k + 2)
            } else {
                (corridor.end_pos, k + 1)
            };
            let (mut landing, mut land_ceil) = snap_vertex_floor_with_ceil(geom, raw_landing);
            // Pull off-mesh landings gently off a drop wall if < 0.48 m so neither the drop
            // nor the first post-landing walking segment reports ClearanceClass::Clip.
            let land_eye = [landing[0], landing[1] + 0.90, landing[2]];
            let land_clr = geom.point_distance(land_eye, CLIP_GUARD_THRESHOLD_M);
            if land_clr < CLIP_GUARD_THRESHOLD_M {
                let g = geom.clearance_gradient_xz(land_eye, 0.85);
                let gl = g[0].hypot(g[1]);
                if gl > 1e-3 {
                    let step = (0.58 - land_clr).clamp(0.10, 0.40);
                    let (cand, cand_ceil) = snap_vertex_floor_with_ceil(
                        geom,
                        [landing[0] + (g[0] / gl) * step, landing[1], landing[2] + (g[1] / gl) * step],
                    );
                    if (cand[1] - landing[1]).abs() <= 0.50
                        && geom.point_distance([cand[0], cand[1] + 0.90, cand[2]], 0.70) > land_clr + 0.03
                    {
                        landing = cand;
                        land_ceil = cand_ceil;
                    }
                }
            }
            let link_uid = (p.link_user_id != 0).then_some(p.link_user_id);

            if pts.is_empty() {
                let (snapped_t, t_ceil) = snap_vertex_floor_with_ceil(geom, takeoff);
                let pt = nudge_point_clear(geom, snapped_t);
                pts.push(pt);
                vert_ceils.push(if d3(pt, snapped_t) < 1e-3 { t_ceil } else { 0.0 });
            }
            let a = *pts.last().unwrap();
            if d3(a, landing) > 1e-4 {
                let dy = landing[1] - a[1];
                let h = dxz(a, landing);
                // Insert physical parkour arc apex/ledge point when the direct chord slices
                // through a balcony lip, floor edge, or vault barrier (fast 2-ray obstruction check).
                let arc_blocked = h > 0.25
                    && (geom
                        .raycast([a[0], a[1] + 0.45, a[2]], [landing[0], landing[1] + 0.45, landing[2]])
                        .is_some()
                        || geom
                            .raycast([a[0], a[1] + 1.10, a[2]], [landing[0], landing[1] + 1.10, landing[2]])
                            .is_some());
                if arc_blocked {
                    if dy < -0.5 {
                        let ledge = [landing[0], a[1], landing[2]];
                        if geom
                            .raycast([a[0], a[1] + 0.9, a[2]], [ledge[0], ledge[1] + 0.9, ledge[2]])
                            .is_none()
                        {
                            pts.push(ledge);
                            vert_ceils.push(0.0);
                            jumps.push(true);
                            link_ids.push(link_uid);
                            portal_widths.push(None);
                        }
                    } else if dy > 0.5 {
                        let spec_opt = link_uid.and_then(link_meta);
                        let (apex_x, apex_y, apex_z, ceil_above_apex) = if let Some(spec) =
                            spec_opt.filter(|s| s.apex_y_m > 0.0)
                        {
                            let (ax, az) = if spec.kind == ParkourLinkKind::WallHopShaft {
                                if let (Some(wp), Some(wn)) = (spec.wall_pos, spec.wall_normal_xz) {
                                    (wp[0] + wn[0] * 0.55, wp[2] + wn[1] * 0.55)
                                } else {
                                    (a[0], a[2])
                                }
                            } else {
                                (a[0], a[2])
                            };
                            let ay = (spec.start[1] + spec.apex_y_m).max(landing[1] + 0.10);
                            let rem_ceil = (spec.start[1] + spec.ceiling_h_m - ay).max(0.2);
                            (ax, ay, az, rem_ceil)
                        } else {
                            let ceil_start = a[1] + 0.5;
                            let ceil_top = landing[1] + 4.0;
                            let ceil_y = geom
                                .raycast([a[0], ceil_start, a[2]], [a[0], ceil_top, a[2]])
                                .map(|t| ceil_start + (ceil_top - ceil_start) * t)
                                .unwrap_or(ceil_top);
                            let tier1 = (landing[1] + 0.45).min(ceil_y - 1.35);
                            let ay = if geom
                                .raycast([a[0], tier1 + 0.20, a[2]], [landing[0], tier1 + 0.20, landing[2]])
                                .is_some()
                            {
                                (landing[1] + 1.45).min(ceil_y - 1.35).max(landing[1] + 0.10)
                            } else {
                                tier1.max(landing[1] + 0.10)
                            };
                            (a[0], ay, a[2], (ceil_y - ay).max(0.2))
                        };
                        pts.push([apex_x, apex_y, apex_z]);
                        vert_ceils.push(ceil_above_apex);
                        jumps.push(true);
                        link_ids.push(link_uid);
                        portal_widths.push(None);
                    } else {
                        let base_y = a[1].max(landing[1]);
                        let mid_x = 0.5 * (a[0] + landing[0]);
                        let mid_z = 0.5 * (a[2] + landing[2]);
                        let ceil_a_val = vert_ceils.last().copied().filter(|&c| c > 0.0).unwrap_or_else(|| probe_ceiling_at(geom, a));
                        let ceil_a = a[1] + ceil_a_val;
                        let ceil_b = landing[1] + land_ceil;
                        let probe_top = ceil_a.min(ceil_b).min(base_y + 4.8) - 0.15;
                        let probe_bot = base_y + 0.10;
                        let mut bar_top = base_y + 0.80;
                        if probe_top > probe_bot + 0.10 {
                            if let Some(td) = geom.raycast([mid_x, probe_top, mid_z], [mid_x, probe_bot, mid_z]) {
                                if td > 1e-3 {
                                    bar_top = bar_top.max(probe_top + (probe_bot - probe_top) * td);
                                }
                            }
                            if let Some(t_hit) = geom.raycast(
                                [a[0], a[1] + 0.90, a[2]],
                                [landing[0], landing[1] + 0.90, landing[2]],
                            ) {
                                let dx_h = landing[0] - a[0];
                                let dz_h = landing[2] - a[2];
                                let len_h = dx_h.hypot(dz_h).max(1e-4);
                                let hx = a[0] + dx_h * t_hit + (dx_h / len_h) * 0.25;
                                let hz = a[2] + dz_h * t_hit + (dz_h / len_h) * 0.25;
                                if let Some(td) = geom.raycast([hx, probe_top, hz], [hx, probe_bot, hz]) {
                                    if td > 1e-3 {
                                        bar_top = bar_top.max(probe_top + (probe_bot - probe_top) * td);
                                    }
                                }
                            }
                        }
                        let ceil_start = bar_top + 0.15;
                        let ceil_top = (bar_top + 6.0).max(base_y + 6.0);
                        let ceil_y = geom
                            .raycast([mid_x, ceil_start, mid_z], [mid_x, ceil_top, mid_z])
                            .map(|t| ceil_start + (ceil_top - ceil_start) * t)
                            .unwrap_or(ceil_top);
                        let apex_y = (bar_top + 0.55).min(ceil_y - 1.35).max(bar_top + 0.20);
                        pts.push([mid_x, apex_y, mid_z]);
                        vert_ceils.push((ceil_y - apex_y).max(0.2));
                        jumps.push(true);
                        link_ids.push(link_uid);
                        portal_widths.push(None);
                    }
                }
                pts.push(landing);
                vert_ceils.push(land_ceil);
                jumps.push(true);
                link_ids.push(link_uid);
                portal_widths.push(None);
            } else if let Some(last_j) = jumps.last_mut() {
                *last_j = true;
                if let Some(last_id) = link_ids.last_mut() {
                    *last_id = link_uid;
                }
            }

            run_start = landing;
            walk_start_idx = next_k;
            k = next_k;
        } else {
            k += 1;
        }
    }

    if walk_start_idx <= corridor.portals.len() {
        let (run_pts, run_ceils, run_jumps, run_widths) = funnel_walking_run(
            geom,
            run_start,
            corridor.end_pos,
            &corridor.portals[walk_start_idx..],
            dynamics,
            elastic_cfg,
        );
        push_walk_run(
            run_pts,
            run_ceils,
            run_jumps,
            run_widths,
            &mut pts,
            &mut vert_ceils,
            &mut jumps,
            &mut link_ids,
            &mut portal_widths,
        );
    }

    if pts.is_empty() {
        pts.push(corridor.start_pos);
        vert_ceils.push(0.0);
    }
    let segments = build_segment_metadata_cached(
        geom,
        &pts,
        &vert_ceils,
        &jumps,
        &link_ids,
        &portal_widths,
        link_meta,
    );
    (pts, jumps, segments)
}

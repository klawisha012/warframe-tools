//! Shared 3D corridor polyline representation (`Local3DPath`) and geometry-audit helpers.
//!
//! Legacy grid A* (`plan_local_3d`) was retired by Nav v2 (ADR-0028); indoor corridors are
//! planned exclusively by [`crate::navmesh::IndoorNavMesh`].

use crate::navmesh::types::CorridorSegment;
use crate::physx::Geometry;
use crate::{d3, dxz};

/// Minimum wall clearance enforced when string-pulling / funneling walking corridors.
pub const SMOOTH_CLEARANCE_MIN_M: f32 = 0.70;

/// 3D polyline corridor produced by [`crate::navmesh::IndoorNavMesh`] (or direct fallback)
/// with per-segment jump flags and rich [`CorridorSegment`] metadata.
#[derive(Clone, Debug, PartialEq)]
pub struct Local3DPath {
    pub pts: Vec<[f32; 3]>,
    /// Length `pts.len().saturating_sub(1)`: `true` for vertical parkour climbs, drops, or vaults.
    pub jumps: Vec<bool>,
    /// Per-segment traversal metadata populated by `IndoorNavMesh` (`#158`);
    /// length `pts.len().saturating_sub(1)` when populated.
    pub segments: Vec<CorridorSegment>,
    /// True when the path reached the original `goal`.
    pub reached_goal: bool,
    /// True when the router returned a best-progress partial corridor (e.g. sealed door).
    pub partial: bool,
    pub expanded_nodes: usize,
    pub compute_us: u64,
}

impl Local3DPath {
    /// Returns a forward lookahead target `lookahead_m` ahead of `pos` along the 3D corridor.
    pub fn lookahead_target(&self, pos: [f32; 3], lookahead_m: f32) -> [f32; 3] {
        if self.pts.is_empty() {
            return pos;
        }
        if self.pts.len() == 1 {
            return self.pts[0];
        }
        let mut best_seg = 0usize;
        let mut best_t = 0.0f32;
        let mut best_d2 = f32::INFINITY;
        for i in 0..self.pts.len() - 1 {
            let a = self.pts[i];
            let b = self.pts[i + 1];
            let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let l2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
            let t = if l2 > 1e-6 {
                (((pos[0] - a[0]) * d[0] + (pos[1] - a[1]) * d[1] + (pos[2] - a[2]) * d[2]) / l2)
                    .clamp(0.0, 1.0)
            } else {
                0.0
            };
            let proj = [a[0] + d[0] * t, a[1] + d[1] * t, a[2] + d[2] * t];
            let dx = pos[0] - proj[0];
            let dy = pos[1] - proj[1];
            let dz = pos[2] - proj[2];
            let dist2 = dx * dx + dy * dy + dz * dz;
            if dist2 < best_d2 {
                best_d2 = dist2;
                best_seg = i;
                best_t = t;
            }
        }
        let mut rem = lookahead_m.max(1.0);
        let a = self.pts[best_seg];
        let b = self.pts[best_seg + 1];
        let mut cur = [
            a[0] + (b[0] - a[0]) * best_t,
            a[1] + (b[1] - a[1]) * best_t,
            a[2] + (b[2] - a[2]) * best_t,
        ];
        for i in best_seg..self.pts.len() - 1 {
            let next = self.pts[i + 1];
            let seg = d3(cur, next);
            if seg >= rem && seg > 1e-4 {
                let k = rem / seg;
                return [
                    cur[0] + (next[0] - cur[0]) * k,
                    cur[1] + (next[1] - cur[1]) * k,
                    cur[2] + (next[2] - cur[2]) * k,
                ];
            }
            rem -= seg;
            cur = next;
        }
        *self.pts.last().unwrap()
    }
}

#[inline]
fn point_in_aabb(p: [f32; 3], lo: [f32; 3], hi: [f32; 3]) -> bool {
    p[0] >= lo[0]
        && p[0] <= hi[0]
        && p[1] >= lo[1]
        && p[1] <= hi[1]
        && p[2] >= lo[2]
        && p[2] <= hi[2]
}

/// Slab intersection test between 3D segment `a..b` and axis-aligned bounding box `[lo, hi]`.
pub fn seg_hits_aabb(a: [f32; 3], b: [f32; 3], lo: [f32; 3], hi: [f32; 3]) -> bool {
    if point_in_aabb(a, lo, hi) || point_in_aabb(b, lo, hi) {
        return true;
    }
    let mut tmin = 0.0f32;
    let mut tmax = 1.0f32;
    for k in 0..3 {
        let d = b[k] - a[k];
        if d.abs() < 1e-7 {
            if a[k] < lo[k] || a[k] > hi[k] {
                return false;
            }
        } else {
            let inv = 1.0 / d;
            let mut t1 = (lo[k] - a[k]) * inv;
            let mut t2 = (hi[k] - a[k]) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return false;
            }
        }
    }
    true
}

/// Audits every walking (`!jumps[i]`) segment of a 3D polyline against `Static World Collision`
/// using the standing `Corridor Integrity Guard` capsule (`r = 0.36 m`).
pub fn audit_corridor_clips(
    geom: &Geometry,
    pts: &[[f32; 3]],
    jumps: &[bool],
) -> Vec<(usize, f32, [f32; 3])> {
    let mut clips = Vec::new();
    for i in 0..jumps.len().min(pts.len().saturating_sub(1)) {
        if jumps[i] {
            continue;
        }
        let (a, b) = (pts[i], pts[i + 1]);
        let h = dxz(a, b);
        if h < 0.15 || ((b[1] - a[1]).abs() > 2.2 && h < 2.5) {
            continue;
        }
        if let Some(t) = geom.corridor_sweep(a, b, 0.36) {
            let hit = [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t);
            clips.push((i, t, hit));
        }
    }
    clips
}

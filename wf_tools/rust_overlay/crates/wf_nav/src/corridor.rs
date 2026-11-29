//! Corridor Integrity Guard: fast two-stage line-of-sight & 3D standing-capsule clearance checks
//! against Static World Collision, Clearance Field, and Respawn Pit exclusions.

use crate::d3;
use crate::physx::{Capsule, Geometry, WorldClearance};

/// Minimum Clearance Field distance (m) required to pass stage-1 fast rejection without PhysX BVH.
pub const FAST_CLEARANCE_MIN_M: f32 = 0.45;

/// Sample the conservative 3D clearance at `p` from `WorldClearance` (at chest/head heights +1.05/+1.55 m).
pub fn sample_clearance(p: [f32; 3], clearance: Option<&WorldClearance>) -> f32 {
    let Some(wc) = clearance else {
        return f32::INFINITY;
    };
    let c1 = wc.clearance([p[0], p[1] + 1.05, p[2]]).unwrap_or(f32::INFINITY);
    let c2 = wc.clearance([p[0], p[1] + 1.55, p[2]]).unwrap_or(f32::INFINITY);
    c1.min(c2)
}

/// Stage-1 fast rejection: checks Clearance Field along `[a, b]` and ensures the segment stays outside
/// any known `Respawn Pit` exclusion zones (`avoid` with `radius`).
pub fn fast_segment_precheck(
    a: [f32; 3],
    b: [f32; 3],
    clearance: Option<&WorldClearance>,
    avoid: &[[f32; 3]],
    avoid_radius: f32,
) -> bool {
    let dist = d3(a, b);
    if !dist.is_finite() {
        return false;
    }
    if dist < 1e-4 {
        return true;
    }
    // Check avoid / Respawn Pit exclusion zones first.
    if !avoid.is_empty() && avoid_radius > 0.0 {
        let r2 = avoid_radius * avoid_radius;
        for &p in avoid {
            if segment_dist_sq(p, a, b) <= r2 {
                return false;
            }
        }
    }
    // Check sparse Clearance Field samples along the segment.
    if let Some(wc) = clearance {
        let steps = ((dist / 0.85).ceil() as usize).clamp(2, 24);
        for i in 1..steps {
            let t = i as f32 / steps as f32;
            let p = [
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
            ];
            let c = sample_clearance(p, Some(wc));
            if c.is_finite() && c < FAST_CLEARANCE_MIN_M {
                return false;
            }
        }
    }
    true
}

/// Stage-2 exact confirmation: 3D standing-capsule sweep against Static World Collision.
pub fn exact_standing_corridor_clear(geom: Option<&Geometry>, a: [f32; 3], b: [f32; 3]) -> bool {
    let Some(g) = geom else {
        return true;
    };
    g.corridor_sweep(a, b, Capsule::STANDING.radius).is_none()
}

/// Centered doorway sweep (`0.46 m` > `CORRIDOR_R = 0.45 m`) for Lazy Theta* shortcuts
/// so every accepted shortcut passes Corridor Integrity Guard with 0 wall_clips.
pub fn exact_centered_corridor_clear(geom: Option<&Geometry>, a: [f32; 3], b: [f32; 3]) -> bool {
    let Some(g) = geom else {
        return true;
    };
    g.corridor_sweep(a, b, 0.46).is_none()
}

/// Squared distance from point `p` to 3D segment `[a, b]`.
pub fn segment_dist_sq(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> f32 {
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let ap = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
    let l2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
    let t = if l2 > 1e-9 {
        ((ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2]) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = p[0] - (a[0] + ab[0] * t);
    let dy = p[1] - (a[1] + ab[1] * t);
    let dz = p[2] - (a[2] + ab[2] * t);
    dx * dx + dy * dy + dz * dz
}

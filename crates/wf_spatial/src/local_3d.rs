//! Pure `Static World Collision` local 3D router (`~40–60 m` around the player, Issue #72).
//!
//! Operates strictly on `physx::Geometry`, `DynamicObstacle`s, and in-session `RespawnPit` exclusion
//! AABBs with ZERO `Navigation Mesh` or `WorldClearance` dependency.
//! Enforces `Corridor Integrity Guard` (`Geometry::corridor_sweep` with standing capsule radius)
//! on every walking segment and verifies vertical parkour climbs/drops via `capsule_sweep`.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::navmesh::types::CorridorSegment;
use crate::physx::{Capsule, DynamicObstacle, DynamicObstacleKind, Geometry};
use crate::reachability::{ReachCombo, ReachabilityTable};
use crate::{d3, dxz};

/// Minimum wall clearance enforced when string-pulling (`smooth_walking_runs`) walking segments.
pub const SMOOTH_CLEARANCE_MIN_M: f32 = 0.70;
/// Clearance radius below which A* applies a soft wall-centering penalty while preserving tight passability.
pub const WALL_CENTER_PENALTY_RADIUS_M: f32 = 1.10;

/// Configuration for the bounded local 3D collision router.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Local3DConfig {
    /// Maximum horizontal search radius around `start` (`40–60 m` nominal).
    pub max_radius_m: f32,
    /// Horizontal lattice spacing in meters.
    pub cell_xz_m: f32,
    /// Vertical discretization bucket in meters (separates multi-floor decks).
    pub cell_y_m: f32,
    /// Hard node expansion budget to guarantee `< 5 ms` real-time execution.
    pub max_expansions: usize,
    /// Standing capsule radius for `Corridor Integrity Guard` (matches `CORRIDOR_R_TIGHT = 0.36 m`).
    pub capsule_radius_m: f32,
    /// Maximum walkable step-up (stairs / curbs) without a parkour jump.
    pub max_step_up_m: f32,
    /// Maximum vertical parkour / Bullet Jump lift height onto balconies.
    pub max_parkour_up_m: f32,
    /// Maximum safe vertical drop height onto a verified lower floor.
    pub max_drop_m: f32,
}

impl Default for Local3DConfig {
    fn default() -> Self {
        Self {
            max_radius_m: 100.0,
            cell_xz_m: 1.5,
            cell_y_m: 1.0,
            max_expansions: 8000,
            capsule_radius_m: 0.36,
            max_step_up_m: 1.2,
            max_parkour_up_m: 18.0,
            max_drop_m: 16.0,
        }
    }
}

/// Output of [`plan_local_3d`]: a 3D polyline corridor with per-segment jump flags.
#[derive(Clone, Debug, PartialEq)]
pub struct Local3DPath {
    pub pts: Vec<[f32; 3]>,
    /// Length `pts.len().saturating_sub(1)`: `true` for vertical parkour climbs or drops.
    pub jumps: Vec<bool>,
    /// Optional per-segment traversal metadata populated by `IndoorNavMesh` (`#158`);
    /// length `pts.len().saturating_sub(1)` when populated, empty on legacy `plan_local_3d`.
    pub segments: Vec<CorridorSegment>,
    /// True when the path reached the original (unclamped) `goal`.
    pub reached_goal: bool,
    /// True when the router returned a best-progress partial corridor (e.g. sealed door or out of range).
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
        // Find closest segment along the polyline.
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
        // Walk forward `lookahead_m` from the projected point.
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

type Key = (i32, i32, i32);

#[derive(Clone, Copy)]
struct OpenItem {
    f: f32,
    g: f32,
    key: Key,
}

impl PartialEq for OpenItem {
    fn eq(&self, other: &Self) -> bool {
        self.f.to_bits() == other.f.to_bits() && self.key == other.key
    }
}
impl Eq for OpenItem {}
impl PartialOrd for OpenItem {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for OpenItem {
    fn cmp(&self, other: &Self) -> Ordering {
        other.f.total_cmp(&self.f)
    }
}

struct NodeInfo {
    pos: [f32; 3],
    g: f32,
    parent: Option<(Key, bool)>,
    closed: bool,
}

/// Minimum horizontal wall distance (`<= max_dist`) at torso height (`y + 1.05 m`) via 8-way
/// horizontal raycasts so low ceilings (`<= 2.25 m`) and floors never mask lateral wall distance.
#[inline]
fn lateral_wall_clearance(geom: &Geometry, p: [f32; 3], max_dist: f32) -> f32 {
    const RAYS: [[f32; 2]; 4] = [[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0]];
    let o = [p[0], p[1] + 1.05, p[2]];
    let mut best = max_dist;
    for [dx, dz] in RAYS {
        let end = [o[0] + dx * best, o[1], o[2] + dz * best];
        if let Some(t) = geom.raycast(o, end) {
            best *= t;
            if best <= 1e-3 {
                return 0.0;
            }
        }
    }
    best
}

#[inline]
fn snap_floor(geom: &Geometry, x: f32, y_top: f32, y_bot: f32, z: f32) -> Option<f32> {
    if y_top <= y_bot {
        return None;
    }
    let a = [x, y_top, z];
    let b = [x, y_bot, z];
    let (t, n) = geom.raycast_normal(a, b)?;
    if t <= 1e-4 || n[1].abs() < 0.50 {
        return None;
    }
    let fy = y_top + (y_bot - y_top) * t;
    // Standing headroom check (+0.35 .. +1.65 m above floor).
    if geom.blocked([x, fy + 0.35, z], [x, fy + 1.65, z]) {
        return None;
    }
    Some(fy)
}

/// Nudges a wall-grazing start position off the nearest surface so `seg_idx == 0` passes
/// `corridor_sweep` instead of collapsing A* into a 1-point unverified fallback.
fn nudge_start_off_wall(geom: &Geometry, p: [f32; 3], airborne: bool, radius: f32) -> [f32; 3] {
    let chest = [p[0], p[1] + 0.9, p[2]];
    let try_cand = |dx: f32, dz: f32| -> Option<[f32; 3]> {
        let cx = p[0] + dx;
        let cz = p[2] + dz;
        if geom.blocked(chest, [cx, chest[1], cz]) {
            return None;
        }
        let cy = if airborne {
            p[1]
        } else {
            snap_floor(geom, cx, p[1] + 0.6, p[1] - 1.5, cz)?
        };
        let cand = [cx, cy, cz];
        geom.corridor_sweep(cand, cand, radius).is_none().then_some(cand)
    };

    let g = geom.clearance_gradient_xz(chest, 1.5);
    let gl = g[0].hypot(g[1]);
    if gl > 1e-4 {
        let (ux, uz) = (g[0] / gl, g[1] / gl);
        for d in [0.25f32, 0.45, 0.65] {
            if let Some(c) = try_cand(ux * d, uz * d) {
                return c;
            }
        }
    }
    const DIRS: [[f32; 2]; 8] = [
        [1.0, 0.0],
        [-1.0, 0.0],
        [0.0, 1.0],
        [0.0, -1.0],
        [0.707, 0.707],
        [0.707, -0.707],
        [-0.707, 0.707],
        [-0.707, -0.707],
    ];
    for d in [0.45f32, 0.70] {
        for [ux, uz] in DIRS {
            if let Some(c) = try_cand(ux * d, uz * d) {
                return c;
            }
        }
    }
    p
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

#[inline]
fn seg_hits_pit(a: [f32; 3], b: [f32; 3], pits: &[([f32; 3], [f32; 3])]) -> bool {
    pits.iter().any(|&(lo, hi)| seg_hits_aabb(a, b, lo, hi))
}

#[inline]
fn seg_hits_popup_barrier(
    a: [f32; 3],
    b: [f32; 3],
    dynamics: &[DynamicObstacle],
    radius: f32,
) -> bool {
    let a_mid = [a[0], a[1] + 0.70, a[2]];
    let b_mid = [b[0], b[1] + 0.70, b[2]];
    for d in dynamics {
        if d.kind != DynamicObstacleKind::PopUpBarrier {
            continue;
        }
        let lo = [d.lo[0] - radius, d.lo[1] - 0.15, d.lo[2] - radius];
        let hi = [d.hi[0] + radius, d.hi[1] + 0.20, d.hi[2] + radius];
        if seg_hits_aabb(a_mid, b_mid, lo, hi) {
            return true;
        }
    }
    false
}

#[inline]
fn seg_hits_blocking_dynamic(
    a: [f32; 3],
    b: [f32; 3],
    dynamics: &[DynamicObstacle],
    radius: f32,
) -> bool {
    let a_mid = [a[0], a[1] + 0.90, a[2]];
    let b_mid = [b[0], b[1] + 0.90, b[2]];
    for d in dynamics {
        // Align with WFS3 geometry audit: DoorLeaf opens on approach and PopUpBarrier is vaulted
        // in 3D by TasMpc, while TallPillar and chest-height MovingPlatform hard-block corridors.
        let y_pad = match d.kind {
            DynamicObstacleKind::TallPillar => 0.65,
            DynamicObstacleKind::MovingPlatform => 0.0,
            DynamicObstacleKind::DoorLeaf | DynamicObstacleKind::PopUpBarrier => continue,
        };
        let lo = [d.lo[0] - radius, d.lo[1] - y_pad, d.lo[2] - radius];
        let hi = [d.hi[0] + radius, d.hi[1] + y_pad, d.hi[2] + radius];
        if seg_hits_aabb(a_mid, b_mid, lo, hi) {
            return true;
        }
    }
    false
}

/// Returns `true` if any non-jump segment of a corridor intersects a hard-blocking dynamic
/// obstacle (`TallPillar` or `MovingPlatform`) at `radius`.
#[allow(dead_code)]
pub(crate) fn corridor_hits_blocking_dynamic(
    pts: &[[f32; 3]],
    jumps: &[bool],
    dynamics: &[DynamicObstacle],
    radius: f32,
) -> bool {
    if dynamics.is_empty() || pts.len() < 2 {
        return false;
    }
    pts.windows(2).enumerate().any(|(i, w)| {
        !jumps.get(i).copied().unwrap_or(false)
            && seg_hits_blocking_dynamic(w[0], w[1], dynamics, radius)
    })
}

#[inline]
fn combo_risk_margin_s(combo: ReachCombo) -> f32 {
    match combo {
        ReachCombo::BulletJump | ReachCombo::BjAirRoll => 0.15,
        ReachCombo::BjDoubleJump | ReachCombo::BjDoubleJumpAirRoll => 0.30,
        ReachCombo::VoidSling | ReachCombo::Flight3D => 0.10,
        ReachCombo::None => 0.30,
    }
}

#[inline]
fn heuristic_s(a: [f32; 3], b: [f32; 3], v_fast: f32) -> f32 {
    // Admissible-ish time-to-goal in seconds while slightly favoring vertical alignment.
    let h_xz = dxz(a, b);
    let dy = (b[1] - a[1]).abs();
    ((h_xz * h_xz + dy * dy).sqrt() + dy * 0.25) / v_fast
}

/// 3-segment capsule-clear arch: lift at `from` to `apex_y`, cross horizontally to `to`, descend to `to`.
/// Pre-screens with cheap line raycasts (~2 µs) before running 3D capsule sweeps (~80 µs).
fn verify_parkour_arch(
    geom: &Geometry,
    from: [f32; 3],
    to: [f32; 3],
    apex_y: f32,
    cap: Capsule,
) -> bool {
    let lift_a = [from[0], from[1] + 0.35, from[2]];
    let lift_b = [from[0], apex_y, from[2]];
    let across_b = [to[0], apex_y, to[2]];
    let land_b = [to[0], to[1] + 0.35, to[2]];
    // Fast thin-ray pre-screen at capsule torso center (`+0.65 m`) rejects ~90% of solid walls/slabs cheaply.
    let mid_y = apex_y + 0.65;
    if geom.raycast([from[0], mid_y, from[2]], [to[0], mid_y, to[2]]).is_some()
        || geom.raycast([to[0], mid_y, to[2]], [to[0], to[1] + 0.90, to[2]]).is_some()
        || geom.raycast([from[0], from[1] + 0.90, from[2]], [from[0], mid_y, from[2]]).is_some()
    {
        return false;
    }
    geom.capsule_sweep(lift_a, lift_b, cap).is_none()
        && geom.capsule_sweep(lift_b, across_b, cap).is_none()
        && geom.capsule_sweep(across_b, land_b, cap).is_none()
}

/// Two-tier railing clearance: Tier 1 tries `to.y + 0.45 m`; if blocked (e.g. `1.0–1.2 m` Void
/// railing), Tier 2 tries `to.y + 1.45 m` bounded by ceiling and `from.y + max_apex_m`.
/// Returns `Some(used_tier2)` on success.
fn verify_parkour_climb(
    geom: &Geometry,
    from: [f32; 3],
    to: [f32; 3],
    ceil_y: f32,
    max_apex_m: f32,
    cap: Capsule,
) -> Option<bool> {
    let ceil_cap = ceil_y - cap.height - 0.05;
    let apex1 = (to[1] + 0.45).min(ceil_cap);
    if apex1 >= to[1] + 0.10 && verify_parkour_arch(geom, from, to, apex1, cap) {
        return Some(false);
    }
    let apex2 = (to[1] + 1.45).min(ceil_cap).min(from[1] + max_apex_m);
    if apex2 > apex1 + 0.15 && verify_parkour_arch(geom, from, to, apex2, cap) {
        return Some(true);
    }
    None
}

fn verify_vertical_drop(
    geom: &Geometry,
    from: [f32; 3],
    to: [f32; 3],
    radius: f32,
    cap: Capsule,
) -> bool {
    let drop_a = [to[0], from[1] + 0.35, to[2]];
    let drop_b = [to[0], to[1] + 0.35, to[2]];
    // Fast vertical ray pre-screen: if a solid floor slab separates `from.y` and `to.y` at `(to.x, to.z)`,
    // neither a direct step-off nor a railing vault-drop can pass through it.
    if geom.raycast([to[0], from[1] + 0.90, to[2]], [to[0], to[1] + 0.90, to[2]]).is_some() {
        return false;
    }
    let ledge = [to[0], from[1], to[2]];
    if geom
        .raycast([from[0], from[1] + 0.90, from[2]], [to[0], from[1] + 0.90, to[2]])
        .is_none()
        && geom.corridor_sweep(from, ledge, radius).is_none()
        && geom.capsule_sweep(drop_a, drop_b, cap).is_none()
    {
        return true;
    }
    // Vault-over-railing drop (1.45 m above balcony lip) onto a verified lower floor.
    verify_parkour_arch(geom, from, to, from[1] + 1.45, cap)
}

/// Plans a collision-free local 3D corridor from `start` toward `goal` using ONLY
/// `Static World Collision` (`geom`), `DynamicObstacle`s, and in-session `RespawnPit` AABBs.
///
/// Delegates to [`plan_local_3d_with_reachability`] with the default calibrated `PhysicsModel`
/// (`bj_vh = 21.0, sprint_speed = 7.6`) and [`ReachabilityCapabilities::default`].
pub fn plan_local_3d(
    geom: &Geometry,
    start: [f32; 3],
    goal: [f32; 3],
    dynamics: &[DynamicObstacle],
    pit_aabbs: &[([f32; 3], [f32; 3])],
    cfg: &Local3DConfig,
) -> Option<Local3DPath> {
    plan_local_3d_with_reachability(
        geom,
        start,
        goal,
        dynamics,
        pit_aabbs,
        cfg,
        ReachabilityTable::default_calibrated(),
    )
}

/// Plans a time-weighted, collision-free local 3D corridor using `reach` (`Kinodynamic
/// Reachability Table`, ADR-0023) to price parkour climbs, two-tier railing vaults, and
/// Vault / Gap-Leap shortcuts in seconds against walking/stair traversal.
///
/// Guarantees every walking (`!jump`) segment passes `geom.corridor_sweep(a, b, cfg.capsule_radius_m)`.
/// If `goal` is outside `cfg.max_radius_m` or behind a sealed barrier, returns the best-progress
/// partial path with `reached_goal = false, partial = true`.
pub fn plan_local_3d_with_reachability(
    geom: &Geometry,
    start: [f32; 3],
    goal: [f32; 3],
    dynamics: &[DynamicObstacle],
    pit_aabbs: &[([f32; 3], [f32; 3])],
    cfg: &Local3DConfig,
    reach: &ReachabilityTable,
) -> Option<Local3DPath> {
    let t0 = Instant::now();
    if !start.iter().all(|v| v.is_finite()) || !goal.iter().all(|v| v.is_finite()) {
        return None;
    }

    let cell_xz = cfg.cell_xz_m.max(0.5);
    let cell_y = cfg.cell_y_m.max(0.4);
    let max_r = cfg.max_radius_m.clamp(10.0, 120.0);
    let v_ground_eff = reach.ground_speed_eff().max(4.0);
    // Price heuristic on `v_ground_eff` (same scale as walking edges) so A* stays goal-directed
    // instead of flood-filling large Orokin rooms at `h ≈ 0.5 * g`.
    let v_heur = v_ground_eff;
    let max_climb_up = reach.max_climb_y().min(cfg.max_parkour_up_m);
    let cap = Capsule {
        radius: cfg.capsule_radius_m,
        height: 1.33,
    };

    // Snap start onto floor if slightly above one (without snapping across a solid lip);
    // otherwise keep start Y (airborne over shaft/gap).
    let start_floor_y = snap_floor(geom, start[0], start[1] + 0.6, start[1] - 2.5, start[2])
        .filter(|&fy| {
            (fy - start[1]).abs() <= 0.05
                || !geom.blocked(
                    [start[0], start[1] + 0.35, start[2]],
                    [start[0], fy + 0.35, start[2]],
                )
        });
    let start_airborne = start_floor_y.is_none();
    let raw_start = [start[0], start_floor_y.unwrap_or(start[1]), start[2]];
    let start_pos = if geom
        .corridor_sweep(raw_start, raw_start, cfg.capsule_radius_m)
        .is_some()
    {
        nudge_start_off_wall(geom, raw_start, start_airborne, cfg.capsule_radius_m)
    } else {
        raw_start
    };

    // Clamp goal to local search sphere if outside `max_radius_m`.
    let horiz_dist = dxz(start_pos, goal);
    let goal_clamped = horiz_dist > max_r;
    let raw_eff_goal = if goal_clamped {
        let k = (max_r - 0.5) / horiz_dist;
        [
            start_pos[0] + (goal[0] - start_pos[0]) * k,
            goal[1].clamp(start_pos[1] - 20.0, start_pos[1] + 20.0),
            start_pos[2] + (goal[2] - start_pos[2]) * k,
        ]
    } else {
        goal
    };
    let goal_y = snap_floor(
        geom,
        raw_eff_goal[0],
        raw_eff_goal[1] + 1.5,
        raw_eff_goal[1] - 3.0,
        raw_eff_goal[2],
    )
    .unwrap_or(raw_eff_goal[1]);
    let eff_goal = [raw_eff_goal[0], goal_y, raw_eff_goal[2]];

    // Fast direct-line check when unobstructed with full smoothing clearance (`>= SMOOTH_CLEARANCE_MIN_M`).
    // If direct line only clears the tight capsule (`0.36 m`), let A* center away from walls first
    // and keep tight direct-line only as a fallback when A* cannot reach `eff_goal` on its lattice.
    let smooth_r = cfg.capsule_radius_m.max(SMOOTH_CLEARANCE_MIN_M);
    let direct_dy = (eff_goal[1] - start_pos[1]).abs();
    let direct_candidate = d3(start_pos, eff_goal) <= max_r
        && direct_dy <= cfg.max_step_up_m
        && !seg_hits_pit(start_pos, eff_goal, pit_aabbs)
        && !seg_hits_blocking_dynamic(start_pos, eff_goal, dynamics, cfg.capsule_radius_m)
        && has_floor_along_walk(geom, start_pos, eff_goal, cell_xz);
    if direct_candidate
        && geom.corridor_sweep(start_pos, eff_goal, smooth_r).is_none()
        && geom
            .raycast(
                [start_pos[0], start_pos[1] + 0.90, start_pos[2]],
                [eff_goal[0], eff_goal[1] + 0.90, eff_goal[2]],
            )
            .is_none()
    {
        return Some(Local3DPath {
            pts: vec![start_pos, eff_goal],
            jumps: vec![false],
            segments: Vec::new(),
            reached_goal: !goal_clamped,
            partial: goal_clamped,
            expanded_nodes: 1,
            compute_us: t0.elapsed().as_micros() as u64,
        });
    }

    let key_for = |p: [f32; 3]| -> Key {
        (
            ((p[0] - start_pos[0]) / cell_xz).round() as i32,
            ((p[1] - start_pos[1]) / cell_y).round() as i32,
            ((p[2] - start_pos[2]) / cell_xz).round() as i32,
        )
    };

    let start_key: Key = (0, 0, 0);
    let mut nodes: HashMap<Key, NodeInfo> = HashMap::with_capacity(512);
    nodes.insert(
        start_key,
        NodeInfo {
            pos: start_pos,
            g: 0.0,
            parent: None,
            closed: false,
        },
    );

    let mut open = BinaryHeap::with_capacity(256);
    let mut clr_cache: HashMap<Key, f32> = HashMap::with_capacity(512);
    let mut floor_cache: HashMap<(i32, i32, i32, i32), Option<f32>> = HashMap::with_capacity(1024);
    let mut snap_floor_cached = |ix: i32, iz: i32, y_top: f32, y_bot: f32| -> Option<f32> {
        let qt = (y_top * 4.0).round() as i32;
        let qb = (y_bot * 4.0).round() as i32;
        *floor_cache.entry((ix, iz, qt, qb)).or_insert_with(|| {
            let vx = start_pos[0] + ix as f32 * cell_xz;
            let vz = start_pos[2] + iz as f32 * cell_xz;
            snap_floor(geom, vx, qt as f32 * 0.25, qb as f32 * 0.25, vz)
        })
    };
    const H_WEIGHT: f32 = 1.25;
    let h0 = heuristic_s(start_pos, eff_goal, v_heur);
    open.push(OpenItem {
        f: h0 * H_WEIGHT,
        g: 0.0,
        key: start_key,
    });

    let mut best_key = start_key;
    let mut best_h = h0;
    let mut goal_link: Option<(Key, bool)> = None;
    let mut expanded = 0usize;

    const DIRS8: [(i32, i32); 8] = [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (1, -1),
        (-1, 1),
        (-1, -1),
    ];
    const DIRS4: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

    while let Some(cur) = open.pop() {
        let u_pos = {
            let Some(info) = nodes.get_mut(&cur.key) else {
                continue;
            };
            if info.closed || cur.g > info.g + 1e-4 {
                continue;
            }
            info.closed = true;
            info.pos
        };
        expanded += 1;

        let h_u = heuristic_s(u_pos, eff_goal, v_heur);
        if h_u < best_h {
            best_h = h_u;
            best_key = cur.key;
        }

        // Attempt direct connection to `eff_goal` when close.
        let dist_to_goal = d3(u_pos, eff_goal);
        if dist_to_goal <= cell_xz * 2.2
            && !seg_hits_pit(u_pos, eff_goal, pit_aabbs)
            && !seg_hits_blocking_dynamic(u_pos, eff_goal, dynamics, cfg.capsule_radius_m)
        {
            let dy = eff_goal[1] - u_pos[1];
            if dy.abs() <= cfg.max_step_up_m
                && geom.corridor_sweep(u_pos, eff_goal, cfg.capsule_radius_m).is_none()
                && geom
                    .raycast(
                        [u_pos[0], u_pos[1] + 0.90, u_pos[2]],
                        [eff_goal[0], eff_goal[1] + 0.90, eff_goal[2]],
                    )
                    .is_none()
            {
                goal_link = Some((cur.key, false));
                break;
            } else if dy > cfg.max_step_up_m && dy <= max_climb_up {
                let horiz = dxz(u_pos, eff_goal);
                if let Some(entry) = reach.lookup(dy, horiz) {
                    let ceil_top = u_pos[1] + max_climb_up + 1.8;
                    let ceil_y = geom
                        .raycast([u_pos[0], u_pos[1] + 0.4, u_pos[2]], [u_pos[0], ceil_top, u_pos[2]])
                        .map_or(ceil_top, |t| (u_pos[1] + 0.4) + (ceil_top - (u_pos[1] + 0.4)) * t);
                    let max_apex_m = reach
                        .lookup(dy + 1.45, horiz)
                        .map_or(entry.apex_y_m, |e| e.apex_y_m.max(dy + 1.45))
                        .min(max_climb_up);
                    if verify_parkour_climb(geom, u_pos, eff_goal, ceil_y, max_apex_m, cap).is_some()
                    {
                        goal_link = Some((cur.key, true));
                        break;
                    }
                }
            } else if dy < -cfg.max_step_up_m && -dy <= cfg.max_drop_m {
                if verify_vertical_drop(geom, u_pos, eff_goal, cfg.capsule_radius_m, cap) {
                    goal_link = Some((cur.key, true));
                    break;
                }
            }
        }

        let time_budget_us: u128 = if cfg!(debug_assertions) { 500_000 } else { 45_000 };
        if expanded >= cfg.max_expansions
            || (expanded & 15 == 0 && t0.elapsed().as_micros() >= time_budget_us)
        {
            break;
        }

        let push_neighbor = |v_pos: [f32; 3], step_cost: f32, is_jump: bool, nodes: &mut HashMap<Key, NodeInfo>, open: &mut BinaryHeap<OpenItem>| {
            let v_key = key_for(v_pos);
            if v_key == cur.key {
                return;
            }
            let new_g = cur.g + step_cost;
            if let Some(existing) = nodes.get_mut(&v_key) {
                if existing.closed || new_g >= existing.g - 1e-4 {
                    return;
                }
                existing.g = new_g;
                existing.pos = v_pos;
                existing.parent = Some((cur.key, is_jump));
            } else {
                nodes.insert(
                    v_key,
                    NodeInfo {
                        pos: v_pos,
                        g: new_g,
                        parent: Some((cur.key, is_jump)),
                        closed: false,
                    },
                );
            }
            open.push(OpenItem {
                f: new_g + heuristic_s(v_pos, eff_goal, v_heur) * H_WEIGHT,
                g: new_g,
                key: v_key,
            });
        };

        // 1. 8-connected walking / stair neighbors (priced in seconds).
        let step_down_max = if start_airborne && cur.key == start_key { 3.5 } else { 2.2 };
        let step_dy_tol = if start_airborne && cur.key == start_key { 3.5 } else { cfg.max_step_up_m + 0.8 };
        let mut walked_dirs8 = [false; 8];
        for (dir_idx, &(dx, dz)) in DIRS8.iter().enumerate() {
            let ix = cur.key.0 + dx;
            let iz = cur.key.2 + dz;
            let vx = start_pos[0] + ix as f32 * cell_xz;
            let vz = start_pos[2] + iz as f32 * cell_xz;
            if (vx - start_pos[0]).hypot(vz - start_pos[2]) > max_r {
                continue;
            }
            let Some(vy) = snap_floor_cached(
                ix,
                iz,
                u_pos[1] + cfg.max_step_up_m + 0.35,
                u_pos[1] - step_down_max,
            ) else {
                continue;
            };
            if (vy - u_pos[1]).abs() > step_dy_tol {
                continue;
            }
            let v_pos = [vx, vy, vz];
            let v_key = key_for(v_pos);
            let dist_3d = d3(u_pos, v_pos);
            let dy_step = vy - u_pos[1];
            let stair_slope_factor = if dy_step > 0.15 {
                1.0 + 0.35 * (dy_step / dist_3d.max(0.1)).min(1.0)
            } else {
                1.0
            };
            let min_edge_cost = dist_3d / v_ground_eff * stair_slope_factor;
            if nodes
                .get(&v_key)
                .is_some_and(|n| n.closed || cur.g + min_edge_cost >= n.g - 1e-4)
            {
                walked_dirs8[dir_idx] = true;
                continue;
            }
            if seg_hits_pit(u_pos, v_pos, pit_aabbs)
                || seg_hits_blocking_dynamic(u_pos, v_pos, dynamics, cfg.capsule_radius_m)
            {
                continue;
            }
            // Fast chest-height ray pre-screen before expensive 3D capsule sweep (~20x cheaper on walls).
            if geom
                .raycast(
                    [u_pos[0], u_pos[1] + 0.90, u_pos[2]],
                    [v_pos[0], v_pos[1] + 0.90, v_pos[2]],
                )
                .is_some()
                || geom.corridor_sweep(u_pos, v_pos, cfg.capsule_radius_m).is_some()
            {
                continue;
            }
            walked_dirs8[dir_idx] = true;
            // Horizontal-only torso clearance (cached per grid key) so low ceilings never mask wall distance.
            let clr = *clr_cache
                .entry(v_key)
                .or_insert_with(|| lateral_wall_clearance(geom, v_pos, WALL_CENTER_PENALTY_RADIUS_M));
            let clr_pen_s = if clr < WALL_CENTER_PENALTY_RADIUS_M {
                (WALL_CENTER_PENALTY_RADIUS_M - clr) * 4.0 / v_ground_eff
            } else {
                0.0
            };
            let popup_pen_s = if seg_hits_popup_barrier(u_pos, v_pos, dynamics, cfg.capsule_radius_m + 0.35) {
                2.5 / v_ground_eff
            } else {
                0.0
            };
            let cost = min_edge_cost + clr_pen_s + popup_pen_s;
            push_neighbor(v_pos, cost, false, &mut nodes, &mut open);
        }

        // 1b. Airborne-over-shaft / gap horizontal landing probe: when starting mid-air over an
        // open shaft or chasm (e.g. top of a wind-tunnel / elevator shaft), probe 2..4 cells out
        // (`3..6 m`) so A* can leap directly onto the surrounding upper balcony/deck instead of
        // dropping 15 m back to the shaft floor!
        if start_airborne && cur.key == start_key {
            for &(dx, dz) in &DIRS8 {
                for mult in [2i32, 3i32, 4i32] {
                    let vx = start_pos[0] + (dx * mult) as f32 * cell_xz;
                    let vz = start_pos[2] + (dz * mult) as f32 * cell_xz;
                    if (vx - start_pos[0]).hypot(vz - start_pos[2]) > max_r {
                        continue;
                    }
                    let Some(vy) = snap_floor(
                        geom,
                        vx,
                        u_pos[1] + 4.5,
                        u_pos[1] - 4.0,
                        vz,
                    ) else {
                        continue;
                    };
                    let v_pos = [vx, vy, vz];
                    if seg_hits_pit(u_pos, v_pos, pit_aabbs)
                        || seg_hits_blocking_dynamic(u_pos, v_pos, dynamics, cfg.capsule_radius_m)
                    {
                        continue;
                    }
                    let apex_y = u_pos[1].max(vy) + 0.55;
                    let a = [u_pos[0], u_pos[1] + 0.30, u_pos[2]];
                    let mid = [u_pos[0], apex_y, u_pos[2]];
                    let b = [v_pos[0], apex_y, v_pos[2]];
                    let land = [v_pos[0], v_pos[1] + 0.30, v_pos[2]];
                    let clear = geom.capsule_sweep(a, mid, cap).is_none()
                        && geom.capsule_sweep(mid, b, cap).is_none()
                        && geom.capsule_sweep(b, land, cap).is_none();
                    if clear {
                        let cost = d3(u_pos, v_pos) / v_ground_eff + 0.20;
                        push_neighbor(v_pos, cost, true, &mut nodes, &mut open);
                    }
                }
            }
        }

        // 2. Parkour/Bullet-Jump Climbs (`DIRS8`, 1.5–6.0 m), Vault / Gap-Leap edges (`DIRS8`,
        // 3–12 m over <= 4.5 m barriers or chasms), and Vertical Drops (`DIRS4`, 1–2 cells).
        let ceil_top = u_pos[1] + max_climb_up + 1.8;
        let ceil_y = geom
            .raycast([u_pos[0], u_pos[1] + 0.4, u_pos[2]], [u_pos[0], ceil_top, u_pos[2]])
            .map_or(ceil_top, |t| (u_pos[1] + 0.4) + (ceil_top - (u_pos[1] + 0.4)) * t);
        let can_climb_here = ceil_y - u_pos[1] >= cfg.max_step_up_m + 2.0;

        if can_climb_here {
            let max_top = (u_pos[1] + max_climb_up).min(ceil_y - 1.5);
            let low_top = (u_pos[1] + 4.0).min(max_top);
            let mid_top = (u_pos[1] + 5.5).min(max_top);
            let high_top = (u_pos[1] + 7.8).min(max_top);
            let min_bot = u_pos[1] + cfg.max_step_up_m + 0.1;
            let bands = [
                (low_top, min_bot),
                (mid_top, low_top.max(min_bot)),
                (high_top, mid_top.max(min_bot)),
                (max_top, high_top.max(min_bot)),
            ];

            let goal_above = eff_goal[1] > u_pos[1] + 1.5;
            let goal_high_above = eff_goal[1] > u_pos[1] + 4.5;
            let active_bands: &[(f32, f32)] = if goal_high_above {
                &bands
            } else if goal_above {
                &bands[..3]
            } else {
                &bands[..2]
            };

            for (dir_idx, &(dx, dz)) in DIRS8.iter().enumerate() {
                if !goal_above && dir_idx >= 4 {
                    continue;
                }
                // Cardinal climbs probe 1..=4 cells (1.5..6.0 m); diagonals probe 1..=2 cells (2.1..4.2 m).
                let max_mult = if !goal_above || dir_idx >= 4 { 2 } else { 4 };
                for mult in 1i32..=max_mult {
                    let ix = cur.key.0 + dx * mult;
                    let iz = cur.key.2 + dz * mult;
                    let vx = start_pos[0] + ix as f32 * cell_xz;
                    let vz = start_pos[2] + iz as f32 * cell_xz;
                    if (vx - start_pos[0]).hypot(vz - start_pos[2]) > max_r {
                        continue;
                    }

                    // 2a. Vertical Parkour Climb onto an upper balcony/ledge (two-tier railing clearance).
                    let mut try_push_climb = |v_pos: [f32; 3]| {
                        let dy = v_pos[1] - u_pos[1];
                        let horiz = dxz(u_pos, v_pos);
                        let Some(entry) = reach.lookup(dy, horiz) else {
                            return;
                        };
                        let walk_floor_s = d3(u_pos, v_pos) / v_ground_eff;
                        let min_cost =
                            entry.min_time_s.max(walk_floor_s) + combo_risk_margin_s(entry.combo);
                        if nodes
                            .get(&key_for(v_pos))
                            .is_some_and(|n| n.closed || cur.g + min_cost >= n.g - 1e-4)
                        {
                            return;
                        }
                        if seg_hits_pit(u_pos, v_pos, pit_aabbs)
                            || seg_hits_blocking_dynamic(u_pos, v_pos, dynamics, cfg.capsule_radius_m)
                        {
                            return;
                        }
                        let tier2_entry = reach.lookup(dy + 1.45, horiz);
                        let max_apex_m = tier2_entry
                            .map_or(entry.apex_y_m, |e| e.apex_y_m.max(dy + 1.45))
                            .min(max_climb_up);
                        let Some(used_tier2) =
                            verify_parkour_climb(geom, u_pos, v_pos, ceil_y, max_apex_m, cap)
                        else {
                            return;
                        };
                        let chosen = if used_tier2 {
                            tier2_entry.unwrap_or(entry)
                        } else {
                            entry
                        };
                        let cost = chosen.min_time_s.max(walk_floor_s)
                            + combo_risk_margin_s(chosen.combo);
                        push_neighbor(v_pos, cost, true, &mut nodes, &mut open);
                    };

                    for &(probe_top, probe_bot) in active_bands {
                        if probe_top <= probe_bot + 0.1 {
                            continue;
                        }
                        if let Some(vy) = snap_floor_cached(ix, iz, probe_top, probe_bot) {
                            try_push_climb([vx, vy, vz]);
                        }
                    }

                    // Thin-wall/baffle probe when `mult == 1` hits a barrier between lattice lines.
                    if mult == 1 && !walked_dirs8[dir_idx] && mid_top > min_bot + 0.1 {
                        let ray_a = [u_pos[0], u_pos[1] + 1.0, u_pos[2]];
                        let ray_b = [vx, u_pos[1] + 1.0, vz];
                        if let Some(t) = geom.raycast(ray_a, ray_b) {
                            let step_len = (dx as f32).hypot(dz as f32) * cell_xz;
                            let hit_dist = t * step_len + 0.30;
                            if hit_dist < step_len - 0.15 {
                                let dir_norm = (dx as f32).hypot(dz as f32).max(1.0);
                                let bx = u_pos[0] + (dx as f32 / dir_norm) * hit_dist;
                                let bz = u_pos[2] + (dz as f32 / dir_norm) * hit_dist;
                                if let Some(vy) = snap_floor(geom, bx, mid_top, min_bot, bz) {
                                    try_push_climb([bx, vy, bz]);
                                }
                            }
                        }
                    }
                }
            }
        }

        // 2c. Vault / Gap-Leap edges (`3–12 m` along `DIRS8`) when walking in this
        // direction is blocked by a `<= 4.5 m` barrier/partition or chasm (allowed under lower ceilings too).
        if ceil_y - u_pos[1] >= cap.height + 0.30 {
            let ceil_cap = ceil_y - cap.height - 0.05;
            let gx = eff_goal[0] - u_pos[0];
            let gz = eff_goal[2] - u_pos[2];
            let g_len = gx.hypot(gz);
            let (gux, guz) = if g_len > 1e-3 { (gx / g_len, gz / g_len) } else { (0.0, 0.0) };
            for (dir_idx, &(dx, dz)) in DIRS8.iter().enumerate() {
                if walked_dirs8[dir_idx] {
                    continue;
                }
                let dir_len = (dx as f32).hypot(dz as f32).max(1.0);
                let (ux, uz) = (dx as f32 / dir_len, dz as f32 / dir_len);
                // Never waste raycasts probing Vault / Gap-Leap edges strictly backwards away from goal.
                if g_len > 3.0 && ux * gux + uz * guz < -0.25 {
                    continue;
                }
                // Fast pre-screen: skip sealed corridor walls (> 4.5 m tall) in 1–2 raycasts
                // before scanning 3–12 m Vault / Gap-Leap landings.
                let waist_a = [u_pos[0], u_pos[1] + 0.90, u_pos[2]];
                let short_b = [u_pos[0] + ux * 2.5, u_pos[1] + 0.90, u_pos[2] + uz * 2.5];
                let pre_bar_top = if let Some(t_hit) = geom.raycast(waist_a, short_b) {
                    let hx = waist_a[0] + ux * (2.5 * t_hit + 0.25);
                    let hz = waist_a[2] + uz * (2.5 * t_hit + 0.25);
                    let probe_top = u_pos[1] + 4.8;
                    let probe_bot = u_pos[1] + 0.4;
                    let Some(td) = geom.raycast([hx, probe_top, hz], [hx, probe_bot, hz]) else {
                        continue;
                    };
                    if td <= 1e-4 {
                        continue;
                    }
                    let bar_top = probe_top + (probe_bot - probe_top) * td;
                    if bar_top > u_pos[1] + 4.5 {
                        continue;
                    }
                    Some(bar_top)
                } else {
                    None
                };
                for mult in 2i32..=8 {
                    let ix = cur.key.0 + dx * mult;
                    let iz = cur.key.2 + dz * mult;
                    let vx = start_pos[0] + ix as f32 * cell_xz;
                    let vz = start_pos[2] + iz as f32 * cell_xz;
                    if (vx - start_pos[0]).hypot(vz - start_pos[2]) > max_r {
                        break;
                    }
                    let horiz = dxz(u_pos, [vx, u_pos[1], vz]);
                    if horiz < 2.8 {
                        continue;
                    }
                    if horiz > 12.5 {
                        break;
                    }
                    let Some(vy) = snap_floor_cached(ix, iz, u_pos[1] + 2.0, u_pos[1] - 4.0)
                    else {
                        continue;
                    };
                    let v_pos = [vx, vy, vz];
                    let dy = vy - u_pos[1];
                    let Some(land_entry) = reach.lookup(dy, horiz) else {
                        continue;
                    };
                    if seg_hits_pit(u_pos, v_pos, pit_aabbs)
                        || seg_hits_blocking_dynamic(u_pos, v_pos, dynamics, cfg.capsule_radius_m)
                    {
                        continue;
                    }
                    // Reuse pre-measured barrier top or measure distant barrier along waist ray.
                    let base_y = u_pos[1].max(vy);
                    let apex_y = if let Some(bar_top) = pre_bar_top {
                        let a = (bar_top + 0.45).min(ceil_cap);
                        if a < bar_top + 0.10 {
                            continue;
                        }
                        a
                    } else {
                        let waist_b = [v_pos[0], v_pos[1] + 0.90, v_pos[2]];
                        if let Some(t_hit) = geom.raycast(waist_a, waist_b) {
                            let hx = waist_a[0] + (waist_b[0] - waist_a[0]) * t_hit + ux * 0.25;
                            let hz = waist_a[2] + (waist_b[2] - waist_a[2]) * t_hit + uz * 0.25;
                            let probe_top = base_y + 4.8;
                            let probe_bot = base_y + 0.4;
                            let Some(td) =
                                geom.raycast([hx, probe_top, hz], [hx, probe_bot, hz])
                            else {
                                continue;
                            };
                            if td <= 1e-4 {
                                break;
                            }
                            let bar_top = probe_top + (probe_bot - probe_top) * td;
                            if bar_top > base_y + 4.5 {
                                break;
                            }
                            let a = (bar_top + 0.45).min(ceil_cap);
                            if a < bar_top + 0.10 {
                                continue;
                            }
                            a
                        } else {
                            let a = (base_y + 0.55).min(ceil_cap);
                            if a < base_y + 0.10 {
                                continue;
                            }
                            a
                        }
                    };

                    let h_up = (apex_y - u_pos[1]).max(0.0);
                    if h_up > max_climb_up {
                        continue;
                    }
                    let combo = if h_up > 1.0 {
                        let Some(apex_entry) = reach.lookup(h_up, horiz * 0.5) else {
                            continue;
                        };
                        if (apex_entry.combo as u8) > (land_entry.combo as u8) {
                            apex_entry.combo
                        } else {
                            land_entry.combo
                        }
                    } else {
                        land_entry.combo
                    };
                    let h_down = (apex_y - vy).max(0.0);
                    let t_ballistic =
                        (2.0 * h_up / 19.6).sqrt() + (2.0 * h_down / 19.6).sqrt();
                    let walk_floor_s = d3(u_pos, v_pos) / v_ground_eff;
                    let cost = (walk_floor_s + 0.5 * t_ballistic).max(land_entry.min_time_s)
                        + combo_risk_margin_s(combo);
                    if nodes
                        .get(&key_for(v_pos))
                        .is_some_and(|n| n.closed || cur.g + cost >= n.g - 1e-4)
                    {
                        continue;
                    }
                    if verify_parkour_arch(geom, u_pos, v_pos, apex_y, cap) {
                        push_neighbor(v_pos, cost, true, &mut nodes, &mut open);
                        break;
                    }
                }
            }
        }

        // 2b. Vertical Drop onto a lower floor (4-connected, 1–2 cells out so drops stay near ledges).
        // Skip `mult == 1` when horizontal walking already succeeded in that direction (no drop-off there).
        for (dir_idx, &(dx, dz)) in DIRS4.iter().enumerate() {
            for mult in 1i32..=2 {
                if mult == 1 && walked_dirs8[dir_idx] {
                    continue;
                }
                let ix = cur.key.0 + dx * mult;
                let iz = cur.key.2 + dz * mult;
                let vx = start_pos[0] + ix as f32 * cell_xz;
                let vz = start_pos[2] + iz as f32 * cell_xz;
                if (vx - start_pos[0]).hypot(vz - start_pos[2]) > max_r {
                    continue;
                }
                let drop_top = u_pos[1] - 1.4;
                let drop_bot = u_pos[1] - cfg.max_drop_m;
                if let Some(vy) = snap_floor_cached(ix, iz, drop_top, drop_bot) {
                    let v_pos = [vx, vy, vz];
                    let drop_h = (u_pos[1] - v_pos[1]).max(0.0);
                    // Strongly discourage dropping deep below an elevated goal (e.g. falling
                    // 15 m back down a shaft when already at the upper exit level).
                    let drop_away_pen_s = if v_pos[1] < eff_goal[1] - 3.0 && drop_h > 4.0 {
                        drop_h * 3.0 / v_ground_eff
                    } else {
                        0.0
                    };
                    let cost = dxz(u_pos, v_pos) / v_ground_eff
                        + (2.0 * drop_h / 19.6).sqrt()
                        + 0.15
                        + drop_away_pen_s;
                    if nodes
                        .get(&key_for(v_pos))
                        .is_some_and(|n| n.closed || cur.g + cost >= n.g - 1e-4)
                    {
                        continue;
                    }
                    let ledge = [vx, u_pos[1], vz];
                    if !seg_hits_pit(u_pos, ledge, pit_aabbs)
                        && !seg_hits_pit(ledge, v_pos, pit_aabbs)
                        && !seg_hits_blocking_dynamic(u_pos, ledge, dynamics, cfg.capsule_radius_m)
                        && verify_vertical_drop(geom, u_pos, v_pos, cfg.capsule_radius_m, cap)
                    {
                        push_neighbor(v_pos, cost, true, &mut nodes, &mut open);
                    }
                }
            }
        }

        // 3. Zero-neighbor start recovery: if `start_pos` sits on a non-static floor (elevator,
        // glass bridge, dynamic grate) or wedged in tight trim so all local neighbors failed,
        // bridge out to the nearest visible static floor within 1.5..8.0 m (`is_jump = true`).
        if cur.key == start_key && open.is_empty() {
            let start_chest = [u_pos[0], u_pos[1] + 0.90, u_pos[2]];
            for &mult in &[1i32, 2, 3, 4, 5] {
                for &(dx, dz) in &DIRS8 {
                    let vx = start_pos[0] + (dx * mult) as f32 * cell_xz;
                    let vz = start_pos[2] + (dz * mult) as f32 * cell_xz;
                    if (vx - start_pos[0]).hypot(vz - start_pos[2]) > max_r {
                        continue;
                    }
                    let Some(vy) = snap_floor(geom, vx, u_pos[1] + 4.5, u_pos[1] - 4.5, vz) else {
                        continue;
                    };
                    let v_pos = [vx, vy, vz];
                    let v_chest = [vx, vy + 0.90, vz];
                    let clear_link = if vy > u_pos[1] + 0.5 {
                        let lift_top = [u_pos[0], vy + 0.90, u_pos[2]];
                        geom.raycast(start_chest, lift_top).is_none()
                            && geom.raycast(lift_top, v_chest).is_none()
                    } else {
                        geom.raycast(start_chest, v_chest).is_none()
                    };
                    if !seg_hits_pit(u_pos, v_pos, pit_aabbs)
                        && !seg_hits_blocking_dynamic(u_pos, v_pos, dynamics, cfg.capsule_radius_m)
                        && geom.corridor_sweep(v_pos, v_pos, cfg.capsule_radius_m).is_none()
                        && clear_link
                    {
                        push_neighbor(
                            v_pos,
                            d3(u_pos, v_pos) / v_ground_eff + 0.20,
                            true,
                            &mut nodes,
                            &mut open,
                        );
                    }
                }
                if !open.is_empty() {
                    break;
                }
            }
        }
    }

    // Reconstruct raw polyline from A* parent links.
    let (mut pts, mut jumps, reached_eff) = if let Some((last_key, last_jump)) = goal_link {
        let (mut p, mut j) = reconstruct(&nodes, last_key);
        if d3(*p.last().unwrap(), eff_goal) > 0.05 {
            p.push(eff_goal);
            j.push(last_jump);
        }
        (p, j, true)
    } else if direct_candidate
        && geom.corridor_sweep(start_pos, eff_goal, cfg.capsule_radius_m).is_none()
    {
        (vec![start_pos, eff_goal], vec![false], true)
    } else {
        let (p, j) = reconstruct(&nodes, best_key);
        (p, j, false)
    };

    if pts.len() < 2 {
        // Even if boxed in on the start node, return a 1-point partial path if no progress possible.
        return Some(Local3DPath {
            pts,
            jumps,
            segments: Vec::new(),
            reached_goal: false,
            partial: true,
            expanded_nodes: expanded,
            compute_us: t0.elapsed().as_micros() as u64,
        });
    }

    // String-pull smoothing on contiguous walking runs, preserving Corridor Integrity Guard.
    smooth_walking_runs(geom, &mut pts, &mut jumps, dynamics, pit_aabbs, cfg);

    let reached_goal = reached_eff && !goal_clamped;
    Some(Local3DPath {
        pts,
        jumps,
        segments: Vec::new(),
        reached_goal,
        partial: !reached_goal,
        expanded_nodes: expanded,
        compute_us: t0.elapsed().as_micros() as u64,
    })
}

fn reconstruct(nodes: &HashMap<Key, NodeInfo>, end_key: Key) -> (Vec<[f32; 3]>, Vec<bool>) {
    let mut rev_pts = Vec::new();
    let mut rev_jumps = Vec::new();
    let mut cur = end_key;
    while let Some(info) = nodes.get(&cur) {
        rev_pts.push(info.pos);
        if let Some((p_key, is_jump)) = info.parent {
            rev_jumps.push(is_jump);
            cur = p_key;
        } else {
            break;
        }
    }
    rev_pts.reverse();
    rev_jumps.reverse();
    (rev_pts, rev_jumps)
}

/// Minimum horizontal clearance (`<= max_dist`) at torso height (`y + 1.05 m`) against static
/// collision geometry (8-way rays, unaffected by floor or low 2.1 m ceilings, catching 45°
/// diagonal Orokin pillars/corners) AND nearby `PopUpBarrier`/`TallPillar` dynamic obstacles.
#[inline]
fn vertex_clearance_with_dynamics(
    geom: &Geometry,
    dynamics: &[DynamicObstacle],
    p: [f32; 3],
    max_dist: f32,
) -> f32 {
    const D: f32 = std::f32::consts::FRAC_1_SQRT_2;
    const RAYS8: [[f32; 2]; 8] = [
        [1.0, 0.0],
        [-1.0, 0.0],
        [0.0, 1.0],
        [0.0, -1.0],
        [D, D],
        [D, -D],
        [-D, D],
        [-D, -D],
    ];
    let mut best = max_dist;
    for dy in [0.45f32, 0.90, 1.40] {
        let o = [p[0], p[1] + dy, p[2]];
        for [dx, dz] in RAYS8 {
            let end = [o[0] + dx * best, o[1], o[2] + dz * best];
            if let Some(t) = geom.raycast(o, end) {
                best *= t;
                if best <= 1e-3 {
                    return 0.0;
                }
            }
        }
    }
    for obs in dynamics {
        if !obs.has_valid_bounds()
            || !matches!(
                obs.kind,
                DynamicObstacleKind::PopUpBarrier | DynamicObstacleKind::TallPillar
            )
        {
            continue;
        }
        if obs.hi[1] < p[1] + 0.15 || obs.lo[1] > p[1] + 1.80 {
            continue;
        }
        let cx = p[0].clamp(obs.lo[0], obs.hi[0]);
        let cz = p[2].clamp(obs.lo[2], obs.hi[2]);
        let dist = (p[0] - cx).hypot(p[2] - cz);
        if dist < best {
            best = dist;
        }
    }
    best
}

/// Minimum horizontal clearance at `cand` AND the midpoints of `prev -> cand` and `cand -> next`
/// (excluding fixed neighbors `prev`/`next` so wall-adjacent start/goal anchors never cap `cand`).
#[inline]
fn corner_clearance_with_dynamics(
    geom: &Geometry,
    dynamics: &[DynamicObstacle],
    prev: [f32; 3],
    cand: [f32; 3],
    next: [f32; 3],
    max_dist: f32,
) -> f32 {
    let m1 = [0.5 * (prev[0] + cand[0]), 0.5 * (prev[1] + cand[1]), 0.5 * (prev[2] + cand[2])];
    let m2 = [0.5 * (cand[0] + next[0]), 0.5 * (cand[1] + next[1]), 0.5 * (cand[2] + next[2])];
    let c0 = vertex_clearance_with_dynamics(geom, dynamics, cand, max_dist);
    let c1 = vertex_clearance_with_dynamics(geom, dynamics, m1, c0);
    vertex_clearance_with_dynamics(geom, dynamics, m2, c1)
}

fn has_floor_along_walk(geom: &Geometry, a: [f32; 3], b: [f32; 3], step: f32) -> bool {
    let dist = dxz(a, b);
    let samples = ((dist / step.max(1.0)).ceil() as usize).clamp(1, 20);
    let is_sloped = (b[1] - a[1]).abs() > 0.6;
    for k in 1..samples {
        let t = k as f32 / samples as f32;
        let p = [
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
        ];
        let hit = geom.raycast([p[0], p[1] + 0.85, p[2]], [p[0], p[1] - 2.4, p[2]]);
        let Some(th) = hit else {
            return false;
        };
        if is_sloped {
            // On sloped shortcuts across stairs/ramps, ensure the floor neither protrudes sharply
            // above the chord (convex stair crest -> torso clip) nor drops away into a sheer cliff.
            let fy = (p[1] + 0.85) - th * 3.25;
            if fy > p[1] + 0.55 || fy < p[1] - 1.15 {
                return false;
            }
        }
    }
    true
}

#[inline]
fn walk_shortcut_clear(
    geom: &Geometry,
    a: [f32; 3],
    b: [f32; 3],
    dynamics: &[DynamicObstacle],
    pit_aabbs: &[([f32; 3], [f32; 3])],
    cfg: &Local3DConfig,
    sweep_r: f32,
) -> bool {
    let horiz = dxz(a, b);
    let dy = (b[1] - a[1]).abs();
    if dy > cfg.max_step_up_m && !(horiz >= 2.0 && dy <= horiz * 0.45) {
        return false;
    }
    if seg_hits_pit(a, b, pit_aabbs)
        || seg_hits_blocking_dynamic(a, b, dynamics, cfg.capsule_radius_m)
        || seg_hits_popup_barrier(a, b, dynamics, cfg.capsule_radius_m + 0.25)
    {
        return false;
    }
    let waist_clear = geom
        .raycast([a[0], a[1] + 0.90, a[2]], [b[0], b[1] + 0.90, b[2]])
        .is_none();
    waist_clear
        && geom.corridor_sweep(a, b, sweep_r).is_none()
        && has_floor_along_walk(geom, a, b, cfg.cell_xz_m)
}

fn greedy_string_pull(
    geom: &Geometry,
    run: &[[f32; 3]],
    dynamics: &[DynamicObstacle],
    pit_aabbs: &[([f32; 3], [f32; 3])],
    cfg: &Local3DConfig,
    smooth_r: f32,
) -> Vec<[f32; 3]> {
    if run.len() <= 2 {
        return run.to_vec();
    }
    let mut pulled = Vec::with_capacity(run.len());
    pulled.push(run[0]);
    let mut cur = 0usize;
    let last = run.len() - 1;
    while cur < last {
        let mut next = cur + 1;
        for cand in (cur + 2..=last).rev() {
            if walk_shortcut_clear(geom, run[cur], run[cand], dynamics, pit_aabbs, cfg, smooth_r) {
                next = cand;
                break;
            }
        }
        pulled.push(run[next]);
        cur = next;
    }
    pulled
}

/// Secondary string-pull pass for genuinely narrow corridors (`0.50..0.78 m` wide, e.g. Orokin
/// doorways and side aisles with trim/PopUpBarriers) where `smooth_r = 0.78 m` cannot fit:
/// removes jagged A* zig-zags without ever degrading clearance below the bypassed vertices or
/// below `0.50 m` (strictly above the `0.45 m` clip threshold).
fn greedy_string_pull_narrow_lanes(
    geom: &Geometry,
    run: &[[f32; 3]],
    dynamics: &[DynamicObstacle],
    pit_aabbs: &[([f32; 3], [f32; 3])],
    cfg: &Local3DConfig,
    smooth_r: f32,
) -> Vec<[f32; 3]> {
    if run.len() <= 2 {
        return run.to_vec();
    }
    let tight_r = cfg.capsule_radius_m.max(0.52);
    let mut pulled = Vec::with_capacity(run.len());
    pulled.push(run[0]);
    let mut cur = 0usize;
    let last = run.len() - 1;
    while cur < last {
        let mut next = cur + 1;
        for cand in (cur + 2..=last).rev() {
            // Only invoke narrow-lane pull when bypassing vertices that are ALREADY tighter than
            // `smooth_r` (so wide-open halls never cut corners below `smooth_r`).
            let mut min_bypassed = smooth_r;
            for k in (cur + 1)..cand {
                let c = vertex_clearance_with_dynamics(geom, dynamics, run[k], smooth_r);
                if c < min_bypassed {
                    min_bypassed = c;
                }
            }
            if min_bypassed >= smooth_r - 0.02 {
                continue;
            }
            let req_r = min_bypassed.clamp(tight_r, smooth_r);
            if walk_shortcut_clear(geom, run[cur], run[cand], dynamics, pit_aabbs, cfg, req_r) {
                next = cand;
                break;
            }
        }
        pulled.push(run[next]);
        cur = next;
    }
    pulled
}

/// Elastic-band corridor centering + Laplacian corner relaxation on interior walking waypoints:
/// pushes pillar-/wall-/PopUpBarrier-hugging A* corners into the wide-open center of hallways
/// (strictly preserving or improving segment clearance, never creating `< 0.45 m` clips) so
/// follow-up string-pulling collapses jagged staircases into straight, high-clearance lanes.
fn relax_and_center_walk_run(
    geom: &Geometry,
    run: &mut Vec<[f32; 3]>,
    dynamics: &[DynamicObstacle],
    pit_aabbs: &[([f32; 3], [f32; 3])],
    cfg: &Local3DConfig,
    smooth_r: f32,
) {
    if run.len() < 3 {
        return;
    }
    let tight_r = cfg.capsule_radius_m.max(0.50);
    for pass in 0..2 {
        let n = run.len();
        for step in 1..n - 1 {
            let k = if pass % 2 == 0 { step } else { n - 1 - step };
            let prev = run[k - 1];
            let cur = run[k];
            let next = run[k + 1];
            let chord_dx = next[0] - prev[0];
            let chord_dz = next[2] - prev[2];
            let chord_len = chord_dx.hypot(chord_dz);
            if chord_len < 0.4 {
                continue;
            }
            let perp = [-chord_dz / chord_len, chord_dx / chord_len];
            let cur_seg_clr = corner_clearance_with_dynamics(geom, dynamics, prev, cur, next, 1.8);
            let cur_len = d3(prev, cur) + d3(cur, next);
            let orig_both_smooth =
                geom.corridor_sweep(prev, cur, smooth_r).is_none()
                    && geom.corridor_sweep(cur, next, smooth_r).is_none();
            let req_r = if orig_both_smooth { smooth_r } else { tight_r };

            // Score favors both shorter straight chords and wide-open segment clearance (up to 1.45 m).
            let eval_score = |p: [f32; 3], seg_clr: f32| -> f32 {
                2.6 * seg_clr.min(1.45) - (d3(prev, p) + d3(p, next))
            };
            let mut best_pos = cur;
            let mut best_score = eval_score(cur, cur_seg_clr);

            let mut cands: [[f32; 2]; 12] = [[0.0; 2]; 12];
            let mut nc = 0usize;
            // 1. Laplacian relaxation pulls jagged zig-zag kinks straight.
            cands[nc] = [
                0.25 * prev[0] + 0.50 * cur[0] + 0.25 * next[0],
                0.25 * prev[2] + 0.50 * cur[2] + 0.25 * next[2],
            ];
            nc += 1;
            // 2. Lateral corridor centering pushes pillar-/wall-/barrier-hugging corners into open space.
            if cur_seg_clr < 1.35 {
                for &s in &[-0.40f32, 0.40, -0.80, 0.80, -1.55, 1.55, -2.25, 2.25] {
                    cands[nc] = [cur[0] + perp[0] * s, cur[2] + perp[1] * s];
                    nc += 1;
                }
                let g = geom.clearance_gradient_xz([cur[0], cur[1] + 0.90, cur[2]], 1.8);
                let gl = g[0].hypot(g[1]);
                if gl > 1e-4 {
                    let (ux, uz) = (g[0] / gl, g[1] / gl);
                    for &d in &[0.45f32, 0.85, 1.55] {
                        if nc < cands.len() {
                            cands[nc] = [cur[0] + ux * d, cur[2] + uz * d];
                            nc += 1;
                        }
                    }
                }
            }

            let min_accept_clr = if cur_seg_clr < 0.50 {
                cur_seg_clr + 0.03
            } else {
                cur_seg_clr.min(smooth_r).max(0.50)
            };
            for &[cx, cz] in &cands[..nc] {
                let Some(cy) = snap_floor(geom, cx, cur[1] + 0.95, cur[1] - 1.10, cz) else {
                    continue;
                };
                let cand = [cx, cy, cz];
                if d3(prev, cand) + d3(cand, next) > cur_len + 2.6 {
                    continue;
                }
                let seg_clr = corner_clearance_with_dynamics(geom, dynamics, prev, cand, next, 1.8);
                if seg_clr < min_accept_clr {
                    continue;
                }
                let sc = eval_score(cand, seg_clr);
                if sc <= best_score + 0.08 {
                    continue;
                }
                if walk_shortcut_clear(geom, prev, cand, dynamics, pit_aabbs, cfg, req_r)
                    && walk_shortcut_clear(geom, cand, next, dynamics, pit_aabbs, cfg, req_r)
                {
                    best_pos = cand;
                    best_score = sc;
                }
            }
            run[k] = best_pos;
        }
    }
}

fn smooth_walking_runs(
    geom: &Geometry,
    pts: &mut Vec<[f32; 3]>,
    jumps: &mut Vec<bool>,
    dynamics: &[DynamicObstacle],
    pit_aabbs: &[([f32; 3], [f32; 3])],
    cfg: &Local3DConfig,
) {
    if pts.len() <= 2 {
        return;
    }
    let mut out_pts = Vec::with_capacity(pts.len());
    let mut out_jumps = Vec::with_capacity(jumps.len());
    out_pts.push(pts[0]);

    let mut i = 0usize;
    while i < jumps.len() {
        if jumps[i] {
            let a = pts[i];
            let b = pts[i + 1];
            // Emit the verified horizontal ledge waypoint on steep vertical drops so the polyline
            // steps off the balcony cleanly instead of slicing diagonally through the floor lip.
            if b[1] < a[1] - cfg.max_step_up_m
                && dxz(a, b) > 0.25
                && geom.corridor_sweep(a, b, cfg.capsule_radius_m).is_some()
            {
                let ledge = [b[0], a[1], b[2]];
                let ledge_needs_hop = geom.corridor_sweep(a, ledge, cfg.capsule_radius_m).is_some();
                out_pts.push(ledge);
                out_jumps.push(ledge_needs_hop);
            } else if b[1] > a[1] + cfg.max_step_up_m
                && dxz(a, b) > 0.25
                && geom.corridor_sweep(a, b, cfg.capsule_radius_m).is_some()
            {
                // Mirror the verified L-shaped climb from `verify_parkour_climb`: rise above the
                // balcony lip before translating horizontally so `AirField` steers up, not into
                // the underside of the slab.
                let ceil_start = a[1] + 0.5;
                let ceil_top = a[1] + cfg.max_parkour_up_m + 3.0;
                let ceil_y = geom
                    .raycast([a[0], ceil_start, a[2]], [a[0], ceil_top, a[2]])
                    .map(|t| ceil_start + (ceil_top - ceil_start) * t)
                    .unwrap_or(ceil_top);
                let tier1_y = (b[1] + 0.45).min(ceil_y - 1.38);
                let apex_y = if geom
                    .raycast([a[0], tier1_y + 0.20, a[2]], [b[0], tier1_y + 0.20, b[2]])
                    .is_some()
                {
                    (b[1] + 1.45).min(ceil_y - 1.38).max(b[1] + 0.10)
                } else {
                    tier1_y.max(b[1] + 0.10)
                };
                out_pts.push([a[0], apex_y, a[2]]);
                out_jumps.push(true);
            } else if dxz(a, b) > 0.25
                && geom.corridor_sweep(a, b, cfg.capsule_radius_m).is_some()
            {
                // Same-level Vault / Gap-Leap over a partition: emit an elevated midpoint above
                // the barrier top so the corridor polyline arcs over the obstacle instead of
                // slicing straight through it.
                let base_y = a[1].max(b[1]);
                let waist_a = [a[0], a[1] + 0.90, a[2]];
                let waist_b = [b[0], b[1] + 0.90, b[2]];
                let ceil_start = base_y + 0.5;
                let ceil_top = base_y + cfg.max_parkour_up_m + 3.0;
                let mid_x = 0.5 * (a[0] + b[0]);
                let mid_z = 0.5 * (a[2] + b[2]);
                let ceil_y = geom
                    .raycast([mid_x, ceil_start, mid_z], [mid_x, ceil_top, mid_z])
                    .map(|t| ceil_start + (ceil_top - ceil_start) * t)
                    .unwrap_or(ceil_top);
                let apex_y = if let Some(t_hit) = geom.raycast(waist_a, waist_b) {
                    let dx_h = b[0] - a[0];
                    let dz_h = b[2] - a[2];
                    let len_h = dx_h.hypot(dz_h).max(1e-4);
                    let hx = waist_a[0] + dx_h * t_hit + (dx_h / len_h) * 0.25;
                    let hz = waist_a[2] + dz_h * t_hit + (dz_h / len_h) * 0.25;
                    let probe_top = base_y + 4.8;
                    let probe_bot = base_y + 0.4;
                    let bar_top = geom
                        .raycast([hx, probe_top, hz], [hx, probe_bot, hz])
                        .map(|td| probe_top + (probe_bot - probe_top) * td)
                        .unwrap_or(base_y + 1.2);
                    (bar_top + 0.45).min(ceil_y - 1.38).max(base_y + 0.55)
                } else {
                    (base_y + 0.55).min(ceil_y - 1.38).max(base_y + 0.15)
                };
                out_pts.push([mid_x, apex_y, mid_z]);
                out_jumps.push(true);
            }
            out_pts.push(b);
            out_jumps.push(true);
            i += 1;
            continue;
        }
        // Find maximal contiguous walking run [i .. run_end].
        let mut run_end = i;
        while run_end < jumps.len() && !jumps[run_end] {
            run_end += 1;
        }
        // 4-stage walking smoother:
        // 1) Clearance-preserving (`SMOOTH_CLEARANCE_MIN_M = 0.65 m`) sloped-ramp string-pull,
        // 2) Bidirectional elastic-band corridor centering + Laplacian corner relaxation,
        // 3) Second string-pull so centered corners collapse into long straight parkour lanes,
        // 4) Clearance-preserving narrow-lane pull (`>= 0.50 m`) removing zig-zags in tight aisles.
        let smooth_r = cfg.capsule_radius_m.max(SMOOTH_CLEARANCE_MIN_M);
        let mut work = greedy_string_pull(geom, &pts[i..=run_end], dynamics, pit_aabbs, cfg, smooth_r);
        relax_and_center_walk_run(geom, &mut work, dynamics, pit_aabbs, cfg, smooth_r);
        let wide_run = greedy_string_pull(geom, &work, dynamics, pit_aabbs, cfg, smooth_r);
        let final_run = greedy_string_pull_narrow_lanes(geom, &wide_run, dynamics, pit_aabbs, cfg, smooth_r);
        for &p in &final_run[1..] {
            out_pts.push(p);
            out_jumps.push(false);
        }
        i = run_end;
    }

    // Final clearance nudge on any interior vertex (including jump/drop boundaries) still < 0.50 m
    // from a wall or slanted buttress.
    let tight_r = cfg.capsule_radius_m.max(0.50);
    for k in 1..out_pts.len().saturating_sub(1) {
        let cur = out_pts[k];
        let cur_clr = vertex_clearance_with_dynamics(geom, dynamics, cur, 1.4);
        if cur_clr >= 0.50 {
            continue;
        }
        let g = geom.clearance_gradient_xz([cur[0], cur[1] + 0.90, cur[2]], 1.8);
        let gl = g[0].hypot(g[1]);
        if gl <= 1e-4 {
            continue;
        }
        let (ux, uz) = (g[0] / gl, g[1] / gl);
        let prev = out_pts[k - 1];
        let next = out_pts[k + 1];
        let prev_jump = out_jumps[k - 1];
        let next_jump = out_jumps[k];
        let mut best_p = cur;
        let mut best_clr = cur_clr;
        for &d in &[0.35f32, 0.65, 1.0] {
            let cx = cur[0] + ux * d;
            let cz = cur[2] + uz * d;
            let cy = if prev_jump && next_jump {
                cur[1]
            } else if let Some(fy) = snap_floor(geom, cx, cur[1] + 0.85, cur[1] - 0.95, cz) {
                fy
            } else {
                continue;
            };
            let cand = [cx, cy, cz];
            let clr = vertex_clearance_with_dynamics(geom, dynamics, cand, 1.4);
            if clr <= best_clr + 0.04 {
                continue;
            }
            let prev_ok = if prev_jump {
                geom.raycast([prev[0], prev[1] + 0.9, prev[2]], [cand[0], cand[1] + 0.9, cand[2]]).is_none()
            } else {
                walk_shortcut_clear(geom, prev, cand, dynamics, pit_aabbs, cfg, tight_r)
            };
            let next_ok = if next_jump {
                geom.raycast([cand[0], cand[1] + 0.9, cand[2]], [next[0], next[1] + 0.9, next[2]]).is_none()
            } else {
                walk_shortcut_clear(geom, cand, next, dynamics, pit_aabbs, cfg, tight_r)
            };
            if prev_ok && next_ok {
                best_p = cand;
                best_clr = clr;
            }
        }
        out_pts[k] = best_p;
    }

    *pts = out_pts;
    *jumps = out_jumps;
}

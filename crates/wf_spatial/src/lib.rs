//! `wf_spatial`: Pure 3D geometry, Two-Layer PhysX BVH, Indoor & Landscape routing, and 3D TabooMemory.
//! Compile-time isolated from OS, UI, networking, and filesystem I/O.

pub mod indoor;
pub mod landscape;
pub mod local_3d;
pub mod taboo;
pub mod hpa;
pub mod level_render;
pub mod navmesh;
pub mod off_mesh;
pub mod physics;
pub mod physx;
pub mod telemetry;

pub use telemetry::{ArcProbe, InteractiveBarrier, InteractiveBarrierKind, ManeuverCandidate};

use serde::{Deserialize, Serialize};

/// Размещение одной комнаты (`LevelInfo`) в текущем процедурном сиде миссии.
#[derive(Clone, Debug)]
pub struct TilePlacement {
    pub tile_id: String,
    /// Матрица `local -> world` (row-major: `x*m[0..3] + y*m[4..7] + z*m[8..11] + m[12..15]`).
    pub matrix: [f32; 16],
    /// Обратная матрица `world -> local`.
    pub inv_matrix: [f32; 16],
    pub world_lo: [f32; 3],
    pub world_hi: [f32; 3],
    pub verts_n: u32,
    pub edges_n: u32,
}

impl TilePlacement {
    pub fn local_to_world(&self, p: [f32; 3]) -> [f32; 3] {
        mul_row_mat4(&self.matrix, p)
    }

    pub fn world_to_local(&self, p: [f32; 3]) -> [f32; 3] {
        mul_row_mat4(&self.inv_matrix, p)
    }

    pub fn contains_world(&self, p: [f32; 3], margin: f32) -> bool {
        p[0] >= self.world_lo[0] - margin
            && p[0] <= self.world_hi[0] + margin
            && p[1] >= self.world_lo[1] - margin
            && p[1] <= self.world_hi[1] + margin
            && p[2] >= self.world_lo[2] - margin
            && p[2] <= self.world_hi[2] + margin
    }

    pub fn volume(&self) -> f32 {
        let dx = (self.world_hi[0] - self.world_lo[0]).max(0.1);
        let dy = (self.world_hi[1] - self.world_lo[1]).max(0.1);
        let dz = (self.world_hi[2] - self.world_lo[2]).max(0.1);
        dx * dy * dz
    }
}

pub fn mul_row_mat4(m: &[f32; 16], p: [f32; 3]) -> [f32; 3] {
    [
        p[0] * m[0] + p[1] * m[4] + p[2] * m[8] + m[12],
        p[0] * m[1] + p[1] * m[5] + p[2] * m[9] + m[13],
        p[0] * m[2] + p[1] * m[6] + p[2] * m[10] + m[14],
    ]
}

/// Подсказка боевого ядра для `Movement Core` и `MPC`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CombatMovementHint {
    pub want_aim_glide: bool,
    pub hold_standoff_from: Option<([f32; 3], f32)>,
    pub close_melee_target: Option<[f32; 3]>,
    pub engaged_firing: bool,
}

pub fn dxz(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[2] - b[2])
}

pub fn d3(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

pub fn right_xz(dir: [f32; 2]) -> [f32; 2] {
    [dir[1], -dir[0]]
}

pub fn tail_lengths(pts: &[[f32; 3]]) -> Vec<f32> {
    let mut tail = vec![0.0f32; pts.len()];
    for i in (0..pts.len().saturating_sub(1)).rev() {
        tail[i] = tail[i + 1] + dxz(pts[i], pts[i + 1]);
    }
    tail
}

const FLY_DY: f32 = 5.0;
const BACKTRACK_TOL: f32 = 1.6;
const NEAR_SCAN: f32 = 8.0;
const AT_JUMP: f32 = 2.0;

pub fn nearest_forward_geom(
    pts: &[[f32; 3]],
    p: [f32; 3],
    max_tail: Option<f32>,
    geom: Option<&physx::Geometry>,
) -> Option<(usize, f32, f32)> {
    let tail = tail_lengths(pts);
    let ref_tail = max_tail.unwrap_or_else(|| tail.first().copied().unwrap_or(0.0));
    let build_cands = |dy_limit: Option<f32>| -> Vec<(f32, usize, f32, f32)> {
        let mut out = Vec::new();
        for s in 0..pts.len().saturating_sub(1) {
            let seg_len = dxz(pts[s], pts[s + 1]);
            let (a, b) = (pts[s], pts[s + 1]);
            let (dx, dz) = (b[0] - a[0], b[2] - a[2]);
            let l2 = dx * dx + dz * dz;
            let t = if l2 > 1e-9 {
                (((p[0] - a[0]) * dx + (p[2] - a[2]) * dz) / l2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            if let Some(lim) = dy_limit {
                let y_lo = a[1].min(b[1]) - lim;
                let y_hi = a[1].max(b[1]) + lim;
                if p[1] < y_lo || p[1] > y_hi {
                    continue;
                }
            }
            let proj = [a[0] + t * dx, a[1] + t * (b[1] - a[1]), a[2] + t * dz];
            let dy = (proj[1] - p[1]).abs();
            let dxz_p = (p[0] - proj[0]).hypot(p[2] - proj[2]);
            let mut dist = dxz_p + (dy - 0.8).max(0.0) * 1.8;
            if (dxz_p > 0.6 || dy > 1.5)
                && geom.is_some_and(|g| {
                    let to_y = if dy > 1.5 { proj[1] + 0.45 } else { proj[1] + 1.05 };
                    g.blocked([p[0], p[1] + 1.05, p[2]], [proj[0], to_y, proj[2]])
                })
            {
                dist += 100.0;
            }
            let rem = tail[s + 1] + (1.0 - t) * seg_len;
            out.push((dist, s, t, rem));
        }
        out
    };
    let mut cands = build_cands(Some(FLY_DY));
    // Если высокий Bullet Jump или падение вышли за `FLY_DY`, не сбрасываемся в `leg = 0` (разворот на 180°!),
    // а проецируем на ближайший прямой сегмент без жёсткой отсечки по Y.
    if cands.is_empty() {
        cands = build_cands(None);
    }
    let pick_window = || {
        cands
            .iter()
            .copied()
            .filter(|&(_, _, _, rem)| rem <= ref_tail + BACKTRACK_TOL && rem >= ref_tail - NEAR_SCAN)
            .min_by(|x, y| x.0.total_cmp(&y.0))
            .map(|(_, s, t, rem)| (s, t, rem))
    };
    let pick_fwd = || {
        cands
            .iter()
            .copied()
            .filter(|&(_, _, _, rem)| max_tail.is_none_or(|mt| rem <= mt + BACKTRACK_TOL))
            .min_by(|x, y| x.0.total_cmp(&y.0))
            .map(|(_, s, t, rem)| (s, t, rem))
    };
    let pick_any = || {
        cands
            .iter()
            .copied()
            .min_by(|x, y| x.0.total_cmp(&y.0))
            .map(|(_, s, t, rem)| (s, t, rem))
    };
    pick_window().or_else(pick_fwd).or_else(pick_any)
}

pub fn segment_geom(
    pts: &[[f32; 3]],
    jumps: &[bool],
    p: [f32; 3],
    max_tail: Option<f32>,
    geom: Option<&physx::Geometry>,
) -> (usize, f32, f32) {
    let (s, t, rem) = nearest_forward_geom(pts, p, max_tail, geom)
        .unwrap_or((0, 0.0, tail_lengths(pts).first().copied().unwrap_or(0.0)));
    if !jumps.get(s).copied().unwrap_or(false) {
        let max_j = (s + 4).min(jumps.len());
        for j in (s + 1)..max_j {
            if !jumps[j] || j + 1 >= pts.len() {
                continue;
            }
            let edge = pts[j];
            let land = pts[j + 1];
            let near_edge = dxz(p, edge) < AT_JUMP;
            let past_edge = (p[0] - edge[0]) * (land[0] - edge[0]) + (p[2] - edge[2]) * (land[2] - edge[2]) > 0.0
                && dxz(p, edge) < 4.5;
            let wall_between = dxz(p, edge) > 0.6
                && (edge[1] - p[1]).abs() < 1.8
                && geom.is_some_and(|g| g.blocked([p[0], p[1] + 1.05, p[2]], [edge[0], edge[1] + 1.05, edge[2]]));
            if (near_edge || past_edge) && !wall_between {
                let tail = tail_lengths(pts);
                return (j, 0.0, tail[j]);
            }
            break;
        }
    }
    (s, t, rem)
}

/// WANS Global Planner (HPA* macro portal hint -> NavMesh A* -> Corridor-First Funnel & Path Validation).
/// Uses A* over the full NavMesh graph as the primary algorithm (no Theta* as primary), with
/// Corridor Integrity Guard validation and single automatic clip-avoidance retry.
#[allow(clippy::too_many_arguments)]
pub fn plan_three_tier(
    nav: &navmesh::Nav,
    hpa: Option<&hpa::HpaGraph>,
    geom: Option<&physx::Geometry>,
    clearance: Option<&physx::WorldClearance>,
    start_tri: u32,
    start_pt: [f32; 3],
    goal_tri: u32,
    goal_pt: [f32; 3],
    avoid: &[[f32; 3]],
    avoid_radius: f32,
    avoid_penalty: f32,
    exit_portal_y: Option<f32>,
    tile_box: Option<([f32; 3], [f32; 3])>,
) -> Option<navmesh::Path> {
    let macro_corridor = hpa.and_then(|g| g.query_macro_corridor(nav, start_tri, start_pt, goal_tri, goal_pt));
    let eff_exit_y = exit_portal_y.or_else(|| macro_corridor.as_ref().and_then(|c| c.exit_portal_y));

    let search = nav.search_avoiding_portal_ex(
        start_tri,
        start_pt,
        avoid,
        avoid_radius,
        avoid_penalty,
        eff_exit_y,
        tile_box,
        clearance,
        Some((goal_tri, goal_pt)),
    );
    let (_, end) = nav.cost(&search, goal_tri, goal_pt)?;
    let raw = nav.path_raw(&search, end, goal_pt);
    let (opt, unres_clip) = nav.optimize_path_avoiding(&raw, geom, clearance, avoid, avoid_radius);

    // Path Validation: if an unresolvable wall clip remains, retry A* once banning that clip point.
    if let (Some(g), Some(clip_pt)) = (geom, unres_clip) {
        let cur_clips = navmesh::Nav::audit_corridor_clips_ex(g, &opt.pts, &opt.jumps, nav.exempt_boxes()).len();
        if cur_clips > 0 {
            let mut retry_avoid = avoid.to_vec();
            retry_avoid.push(clip_pt);
            let retry_r = avoid_radius.max(2.0);
            let retry_pen = avoid_penalty.max(200.0);
            let retry_search = nav.search_avoiding_portal_ex(
                start_tri,
                start_pt,
                &retry_avoid,
                retry_r,
                retry_pen,
                eff_exit_y,
                tile_box,
                clearance,
                Some((goal_tri, goal_pt)),
            );
            if let Some((_, rend)) = nav.cost(&retry_search, goal_tri, goal_pt) {
                let rraw = nav.path_raw(&retry_search, rend, goal_pt);
                let (ropt, _) = nav.optimize_path_avoiding(&rraw, geom, clearance, &retry_avoid, retry_r);
                let new_clips = navmesh::Nav::audit_corridor_clips_ex(g, &ropt.pts, &ropt.jumps, nav.exempt_boxes()).len();
                if new_clips < cur_clips {
                    return Some(ropt);
                }
            }
        }
    }
    Some(opt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segment_geom_high_bj_arc_never_jumps_back_to_leg_zero() {
        let pts = [
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [20.0, 0.0, 0.0],
            [30.0, 0.0, 0.0],
        ];
        let jumps = [false, false, false];
        // Игрок на последнем сегменте (x=24) высоко в воздухе (+6.5 м от пола) — обязан остаться на leg=2, не leg=0!
        let (s, _, rem) = segment_geom(&pts, &jumps, [24.0, 6.5, 0.0], Some(8.0), None);
        assert_eq!(s, 2, "high BJ arc must stay on forward leg 2, not jump back to leg 0");
        assert!(rem < 8.5, "remaining distance must stay near 6m, got {rem}");
    }
}


/// Pure read-only spatial query seam decoupling `wf_autopilot` from concrete BVH / mesh storage (#59).
pub trait SpatialRef: Send + Sync {
    fn topology(&self) -> wf_proto::WorldTopology;
    fn raycast_solid(&self, from: [f32; 3], to: [f32; 3]) -> Option<f32>;
    fn sample_wall_clearance(&self, pos: [f32; 3]) -> f32;
    fn has_floor_below(&self, pos: [f32; 3], max_drop_m: f32) -> bool;
}

/// Immutable spatial world snapshot shared across runtime loops via atomic `Arc` swap.
#[derive(Default)]
pub struct SpatialWorld {
    pub topology: wf_proto::WorldTopology,
    pub collision: Option<std::sync::Arc<physx::Geometry>>,
    pub sight: Option<std::sync::Arc<physx::Geometry>>,
    pub clearance: Option<std::sync::Arc<physx::WorldClearance>>,
    pub nav: Option<std::sync::Arc<navmesh::Nav>>,
}

impl SpatialRef for SpatialWorld {
    fn topology(&self) -> wf_proto::WorldTopology {
        self.topology
    }

    fn raycast_solid(&self, from: [f32; 3], to: [f32; 3]) -> Option<f32> {
        self.collision.as_deref().and_then(|g| g.raycast(from, to))
    }

    fn sample_wall_clearance(&self, pos: [f32; 3]) -> f32 {
        if let Some(wc) = self.clearance.as_deref() {
            if let Some(c) = wc.clearance(pos) {
                return c;
            }
        }
        self.collision
            .as_deref()
            .map_or(10.0, |g| g.point_distance([pos[0], pos[1] + 0.9, pos[2]], 6.0))
    }

    fn has_floor_below(&self, pos: [f32; 3], max_drop_m: f32) -> bool {
        let drop = max_drop_m.max(0.5);
        if let Some(g) = self.collision.as_deref() {
            if g.raycast([pos[0], pos[1] + 0.4, pos[2]], [pos[0], pos[1] - drop, pos[2]]).is_some() {
                return true;
            }
        }
        self.nav
            .as_deref()
            .is_some_and(|n| n.locate_floor_below(pos, 0.5, drop, 3.0).is_some())
    }
}

/// Invert a row-major affine 4x4 transform (`m[3]=m[7]=m[11]=0, m[15]=1`).
pub fn invert_affine_mat4(m: &[f32; 16]) -> Option<[f32; 16]> {
    let (a00, a01, a02) = (m[0] as f64, m[1] as f64, m[2] as f64);
    let (a10, a11, a12) = (m[4] as f64, m[5] as f64, m[6] as f64);
    let (a20, a21, a22) = (m[8] as f64, m[9] as f64, m[10] as f64);
    let det = a00 * (a11 * a22 - a12 * a21)
        - a01 * (a10 * a22 - a12 * a20)
        + a02 * (a10 * a21 - a11 * a20);
    if !det.is_finite() || det.abs() < 1e-10 {
        return None;
    }
    let inv = 1.0 / det;
    let b00 = ((a11 * a22 - a12 * a21) * inv) as f32;
    let b01 = ((a02 * a21 - a01 * a22) * inv) as f32;
    let b02 = ((a01 * a12 - a02 * a11) * inv) as f32;
    let b10 = ((a12 * a20 - a10 * a22) * inv) as f32;
    let b11 = ((a00 * a22 - a02 * a20) * inv) as f32;
    let b12 = ((a02 * a10 - a00 * a12) * inv) as f32;
    let b20 = ((a10 * a21 - a11 * a20) * inv) as f32;
    let b21 = ((a01 * a20 - a00 * a21) * inv) as f32;
    let b22 = ((a00 * a11 - a01 * a10) * inv) as f32;
    let (tx, ty, tz) = (m[12], m[13], m[14]);
    let itx = -(tx * b00 + ty * b10 + tz * b20);
    let ity = -(tx * b01 + ty * b11 + tz * b21);
    let itz = -(tx * b02 + ty * b12 + tz * b22);
    Some([
        b00, b01, b02, 0.0,
        b10, b11, b12, 0.0,
        b20, b21, b22, 0.0,
        itx, ity, itz, 1.0,
    ])
}

#[cfg(test)]
mod foundation_spatial_tests {
    use super::*;

    #[test]
    fn empty_spatial_world_defaults_to_indoor_and_reports_floor_from_tris() {
        let tris = vec![[[-5.0, 0.0, -5.0], [5.0, 0.0, -5.0], [0.0, 0.0, 5.0]]];
        let world = SpatialWorld {
            topology: wf_proto::WorldTopology::Indoor,
            collision: Some(std::sync::Arc::new(physx::Geometry::from_tris(tris))),
            ..Default::default()
        };
        assert_eq!(world.topology(), wf_proto::WorldTopology::Indoor);
        assert!(world.has_floor_below([0.0, 1.0, 0.0], 3.0));
        assert!(!world.has_floor_below([50.0, 1.0, 50.0], 3.0));
    }
}

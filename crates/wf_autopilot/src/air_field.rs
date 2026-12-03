//! Layer 1: Polyline 3D cost-to-go (`NavigationCorridor` backed directly by `Local3DPath`)
//! and open-world [`SkyRayField`].

use std::time::Instant;

use serde::{Deserialize, Serialize};
use wf_spatial::d3;
use wf_spatial::local_3d::{plan_local_3d, Local3DConfig, Local3DPath};
use wf_spatial::physx::{Capsule, DynamicObstacle, DynamicObstacleKind, Geometry};

use crate::state::MovementProfile;

/// Hard-excluded respawn pit AABB (in-session RAM only, cleared on world/mission change).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RespawnPit {
    pub lo: [f32; 3],
    pub hi: [f32; 3],
}

impl RespawnPit {
    #[inline]
    pub fn contains(&self, p: [f32; 3]) -> bool {
        p[0] >= self.lo[0]
            && p[0] <= self.hi[0]
            && p[1] >= self.lo[1]
            && p[1] <= self.hi[1]
            && p[2] >= self.lo[2]
            && p[2] <= self.hi[2]
    }
}

#[inline]
fn segment_travel_time_s(a: [f32; 3], b: [f32; 3], profile: MovementProfile) -> f32 {
    let v_nom = profile.air_speed_m_s().max(1.0);
    let dist = d3(a, b);
    let dy = b[1] - a[1];
    let climb_extra = if dy > 0.4 && !profile.can_climb_free() {
        let climb_speed = match profile {
            MovementProfile::OperatorParkour => 22.0,
            _ => 8.5,
        };
        (dy / climb_speed - dy / v_nom).max(0.0)
    } else {
        0.0
    };
    dist / v_nom + climb_extra
}

/// Polyline 3D cost-to-go & steering corridor backed directly by [`Local3DPath`].
///
/// Eliminates any mismatch between the planned 3D route and MPC steering: `descent_dir_los`
/// follows the exact capsule-verified `Local3DPath` polyline with LOS-bounded lookahead and
/// `cost_to_go` measures remaining travel time along that polyline plus lateral off-corridor penalty.
#[derive(Clone, Debug)]
pub struct NavigationCorridor {
    pts: Vec<[f32; 3]>,
    jumps: Vec<bool>,
    cum_cost_s: Vec<f32>,
    local_goal: [f32; 3],
    goal: [f32; 3],
    profile: MovementProfile,
    build_us: u64,
}

/// Backward-compatible alias for [`NavigationCorridor`].
pub type AirField = NavigationCorridor;

impl NavigationCorridor {
    pub const LOS_LOOKAHEAD_MAX_M: f32 = 6.0;
    pub const LOS_SWEEP_RADIUS_M: f32 = 0.50;

    /// Constructs a polyline guidance field directly from a [`Local3DPath`].
    pub fn from_local_3d(path: &Local3DPath, goal: [f32; 3], profile: MovementProfile) -> Self {
        let mut c = Self::from_pts(path.pts.clone(), goal, profile, path.compute_us);
        c.jumps = path.jumps.clone();
        c
    }

    /// True when the nearest or immediate next segment of the corridor is a vertical/vault jump edge.
    pub fn is_jump_segment(&self, pos: [f32; 3]) -> bool {
        if self.jumps.is_empty() || self.pts.len() < 2 {
            return false;
        }
        let mut best_seg = 0usize;
        let mut best_d2 = f32::INFINITY;
        for i in 0..self.pts.len() - 1 {
            let a = self.pts[i];
            let b = self.pts[i + 1];
            let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let l2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
            let t = if l2 > 1e-6 {
                (((pos[0] - a[0]) * ab[0] + (pos[1] - a[1]) * ab[1] + (pos[2] - a[2]) * ab[2]) / l2)
                    .clamp(0.0, 1.0)
            } else {
                0.0
            };
            let proj = [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t];
            let dx = pos[0] - proj[0];
            let dy = pos[1] - proj[1];
            let dz = pos[2] - proj[2];
            let d2 = dx * dx + dy * dy + dz * dz;
            if d2 < best_d2 {
                best_d2 = d2;
                best_seg = i;
            }
        }
        self.jumps.get(best_seg).copied().unwrap_or(false)
            || self.jumps.get(best_seg + 1).copied().unwrap_or(false)
    }

    /// Constructs a polyline guidance field from an explicit 3D waypoint sequence.
    pub fn from_pts(
        mut pts: Vec<[f32; 3]>,
        goal: [f32; 3],
        profile: MovementProfile,
        build_us: u64,
    ) -> Self {
        if pts.is_empty() {
            pts.push(goal);
        }
        let local_goal = *pts.last().unwrap_or(&goal);
        let tail_rem_s = segment_travel_time_s(local_goal, goal, profile);
        let n = pts.len();
        let mut cum_cost_s = vec![0.0f32; n];
        cum_cost_s[n - 1] = tail_rem_s;
        for i in (0..n.saturating_sub(1)).rev() {
            cum_cost_s[i] = cum_cost_s[i + 1] + segment_travel_time_s(pts[i], pts[i + 1], profile);
        }
        Self {
            pts,
            jumps: Vec::new(),
            cum_cost_s,
            local_goal,
            goal,
            profile,
            build_us,
        }
    }

    /// Builds an `AirField` directly via `plan_local_3d` over 3D `Static World Collision` (`geom`),
    /// `DynamicObstacle`s, and in-session `RespawnPit` AABBs.
    pub fn build(
        start: [f32; 3],
        goal: [f32; 3],
        profile: MovementProfile,
        geom: Option<&Geometry>,
        dynamics: &[DynamicObstacle],
        pits: &[RespawnPit],
    ) -> Self {
        let t0 = Instant::now();
        if let Some(g) = geom {
            let pit_aabbs: Vec<([f32; 3], [f32; 3])> = pits.iter().map(|p| (p.lo, p.hi)).collect();
            let cfg = Local3DConfig::default();
            if let Some(path) = plan_local_3d(g, start, goal, dynamics, &pit_aabbs, &cfg) {
                if path.pts.len() >= 2 {
                    return Self::from_local_3d(&path, goal, profile);
                }
            }
            // If `start` is wedged in a wall corner (< 0.45 m clearance), step out along the
            // PhysX away-from-wall gradient first so MPC immediately escapes the corner.
            let eye = [start[0], start[1] + 0.9, start[2]];
            if g.point_distance(eye, 1.5) < 0.45 {
                let grad = g.clearance_gradient_xz(eye, 2.0);
                let gl = grad[0].hypot(grad[1]);
                if gl > 0.1 {
                    let nudged = [start[0] + (grad[0] / gl) * 0.75, start[1], start[2] + (grad[1] / gl) * 0.75];
                    let mut pts = vec![start, nudged];
                    if let Some(path) = plan_local_3d(g, nudged, goal, dynamics, &pit_aabbs, &cfg) {
                        pts.extend(path.pts.into_iter().skip(1));
                    } else {
                        pts.push(goal);
                    }
                    return Self::from_pts(pts, goal, profile, t0.elapsed().as_micros() as u64);
                }
            }
        }
        Self::from_pts(vec![start, goal], goal, profile, t0.elapsed().as_micros() as u64)
    }

    fn project(&self, p: [f32; 3]) -> (usize, f32, [f32; 3], f32) {
        if self.pts.len() < 2 {
            let q = self.pts.first().copied().unwrap_or(self.local_goal);
            return (0, 0.0, q, d3(p, q));
        }
        let mut best_seg = 0usize;
        let mut best_t = 0.0f32;
        let mut best_proj = self.pts[0];
        let mut best_d2 = f32::INFINITY;
        for i in 0..self.pts.len() - 1 {
            let a = self.pts[i];
            let b = self.pts[i + 1];
            let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let l2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
            let t = if l2 > 1e-6 {
                (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1] + (p[2] - a[2]) * d[2]) / l2)
                    .clamp(0.0, 1.0)
            } else {
                0.0
            };
            let proj = [a[0] + d[0] * t, a[1] + d[1] * t, a[2] + d[2] * t];
            let dx = p[0] - proj[0];
            let dy = p[1] - proj[1];
            let dz = p[2] - proj[2];
            let d2 = dx * dx + dy * dy + dz * dz;
            if d2 < best_d2 {
                best_d2 = d2;
                best_seg = i;
                best_t = t;
                best_proj = proj;
            }
        }
        (best_seg, best_t, best_proj, best_d2.sqrt())
    }

    pub fn finite_cost(&self, p: [f32; 3]) -> Option<f32> {
        let (_, _, _, d_perp) = self.project(p);
        (d_perp <= 12.0).then(|| self.cost_to_go(p))
    }

    pub fn cost_to_go(&self, p: [f32; 3]) -> f32 {
        let v_nom = self.profile.air_speed_m_s().max(1.0);
        if self.pts.len() < 2 {
            return segment_travel_time_s(p, self.goal, self.profile);
        }
        let (seg, t, proj, _) = self.project(p);
        let seg_s = segment_travel_time_s(self.pts[seg], self.pts[seg + 1], self.profile);
        let rem_along = self.cum_cost_s[seg + 1] + (1.0 - t) * seg_s;
        // Horizontal lateral penalty keeps trajectories centered on the corridor without
        // penalizing upward BulletJump / Flight3D arcs above a flat floor polyline.
        let d_lat_xz = (p[0] - proj[0]).hypot(p[2] - proj[2]);
        let excess_lat = (d_lat_xz - 1.5).max(0.0);
        let lat_s = (d_lat_xz * 1.15 + excess_lat * 1.50) / v_nom;
        let climb_off = if proj[1] - p[1] > 0.5 && !self.profile.can_climb_free() {
            (proj[1] - p[1]) / 10.0
        } else {
            0.0
        };
        rem_along + lat_s + climb_off
    }

    fn lookahead_point(&self, seg: usize, proj: [f32; 3], dist_m: f32) -> [f32; 3] {
        let mut rem = dist_m;
        let mut cur = proj;
        for i in seg..self.pts.len() - 1 {
            let next = self.pts[i + 1];
            let seg_len = d3(cur, next);
            if seg_len >= rem && seg_len > 1e-4 {
                let k = rem / seg_len;
                return [
                    cur[0] + (next[0] - cur[0]) * k,
                    cur[1] + (next[1] - cur[1]) * k,
                    cur[2] + (next[2] - cur[2]) * k,
                ];
            }
            rem -= seg_len;
            cur = next;
        }
        *self.pts.last().unwrap()
    }

    /// Nearest forward corner waypoint (clamped to `LOS_LOOKAHEAD_MAX_M` along its leg) when
    /// `p` itself is within `LOS_SWEEP_RADIUS_M` of a wall or narrow doorframe.
    fn fallback_corner_target(&self, seg: usize, proj: [f32; 3]) -> [f32; 3] {
        let mut cur = proj;
        for i in seg..self.pts.len() - 1 {
            let next = self.pts[i + 1];
            let seg_len = d3(cur, next);
            if seg_len > 0.25 {
                if seg_len > Self::LOS_LOOKAHEAD_MAX_M {
                    let k = Self::LOS_LOOKAHEAD_MAX_M / seg_len;
                    return [
                        cur[0] + (next[0] - cur[0]) * k,
                        cur[1] + (next[1] - cur[1]) * k,
                        cur[2] + (next[2] - cur[2]) * k,
                    ];
                }
                return next;
            }
            cur = next;
        }
        *self.pts.last().unwrap()
    }

    pub fn descent_dir(&self, p: [f32; 3]) -> [f32; 3] {
        self.descent_dir_los(p, None)
    }

    pub fn descent_dir_los(&self, p: [f32; 3], geom: Option<&Geometry>) -> [f32; 3] {
        let (seg_opt, target) = if self.pts.len() >= 2 {
            let (seg, _t, proj, _) = self.project(p);
            let target = if let Some(g) = geom {
                // Sample forward along the polyline up to `LOS_LOOKAHEAD_MAX_M`, including every
                // polyline vertex (corners) and the clamped lookahead endpoint.
                let mut cands = [[0.0f32; 3]; 64];
                let mut n_cands = 0usize;
                let mut push_cand = |pt: [f32; 3]| {
                    if n_cands < cands.len() {
                        cands[n_cands] = pt;
                        n_cands += 1;
                    } else {
                        cands[cands.len() - 1] = pt;
                    }
                };
                const SAMPLE_STEP_M: f32 = 0.5;
                let mut rem = Self::LOS_LOOKAHEAD_MAX_M;
                let mut cur = proj;
                for i in seg..self.pts.len() - 1 {
                    let next = self.pts[i + 1];
                    let seg_len = d3(cur, next);
                    if seg_len <= 1e-4 {
                        cur = next;
                        continue;
                    }
                    let take = seg_len.min(rem);
                    let mut s = SAMPLE_STEP_M;
                    while s + 1e-3 < take {
                        let k = s / seg_len;
                        push_cand([
                            cur[0] + (next[0] - cur[0]) * k,
                            cur[1] + (next[1] - cur[1]) * k,
                            cur[2] + (next[2] - cur[2]) * k,
                        ]);
                        s += SAMPLE_STEP_M;
                    }
                    if take < seg_len {
                        let k = take / seg_len;
                        push_cand([
                            cur[0] + (next[0] - cur[0]) * k,
                            cur[1] + (next[1] - cur[1]) * k,
                            cur[2] + (next[2] - cur[2]) * k,
                        ]);
                        break;
                    }
                    push_cand(next);
                    rem -= seg_len;
                    cur = next;
                    if rem <= 1e-4 {
                        break;
                    }
                }

                // Check furthest-first (1 sweep on clear hallways) for a collision-free corridor.
                let mut chosen = None;
                for &cand in cands[..n_cands].iter().rev() {
                    if d3(p, cand) > 1e-3
                        && g.corridor_sweep(p, cand, Self::LOS_SWEEP_RADIUS_M).is_none()
                    {
                        chosen = Some(cand);
                        break;
                    }
                }
                chosen.unwrap_or_else(|| self.fallback_corner_target(seg, proj))
            } else {
                self.lookahead_point(seg, proj, Self::LOS_LOOKAHEAD_MAX_M)
            };
            (Some(seg), target)
        } else {
            (None, self.local_goal)
        };
        let mut d = [target[0] - p[0], target[1] - p[1], target[2] - p[2]];
        // On near-vertical climb segments (e.g. L-shaped shaft ascent), preserve horizontal heading
        // toward the next horizontal waypoint beyond the climb lip so `dir_xz` never degenerates
        // to `[0, 0]` (which would snap arbitrarily to world `+Z`) or pull backwards at the apex.
        if d[0].hypot(d[2]) < 0.55 && d[1].abs() > 0.8 {
            if let Some(seg) = seg_opt {
                for next in &self.pts[(seg + 1)..] {
                    let hx = next[0] - p[0];
                    let hz = next[2] - p[2];
                    let hl = hx.hypot(hz);
                    if hl > 0.75 {
                        let h_scale = (d[1].abs() * 0.45).clamp(0.45, 2.0);
                        d[0] = (hx / hl) * h_scale;
                        d[2] = (hz / hl) * h_scale;
                        break;
                    }
                }
            }
        }
        normalize3(d, [0.0, 0.0, 1.0])
    }

    pub fn pts(&self) -> &[[f32; 3]] {
        &self.pts
    }

    pub fn local_goal(&self) -> [f32; 3] {
        self.local_goal
    }

    pub fn build_us(&self) -> u64 {
        self.build_us
    }
}

/// Analytical segment vs inflated AABB check for `DynamicObstacle`s.
pub fn dynamic_edge_penalty(a: [f32; 3], b: [f32; 3], cap: Capsule, dynamics: &[DynamicObstacle]) -> f32 {
    let mut pen = 0.0f32;
    let mut hit_door = false;
    let mut hit_plat = false;
    let mut hit_barrier = false;
    let mut hit_pillar = false;
    let mut hit_updraft = false;
    for obs in dynamics {
        let lo = [obs.lo[0] - cap.radius, obs.lo[1] - cap.height, obs.lo[2] - cap.radius];
        let hi = [obs.hi[0] + cap.radius, obs.hi[1], obs.hi[2] + cap.radius];
        if seg_aabb_hit(a, b, lo, hi).is_some() {
            match obs.kind {
                DynamicObstacleKind::DoorLeaf => hit_door = true,
                DynamicObstacleKind::MovingPlatform => hit_plat = true,
                DynamicObstacleKind::PopUpBarrier => hit_barrier = true,
                DynamicObstacleKind::TallPillar => {
                    if (obs.hi[1] - obs.lo[1]).abs() >= 16.0 {
                        hit_updraft = true;
                    } else {
                        hit_pillar = true;
                    }
                }
            }
        }
    }
    if hit_door {
        pen += 0.04;
    }
    if hit_plat {
        pen += 0.10;
    }
    if hit_barrier {
        pen += 0.55;
    }
    if hit_pillar {
        pen += 1.20;
    }
    if hit_updraft {
        pen += 2.40;
    }
    pen
}

/// Exact slab intersection of segment `a -> b` with AABB `[lo, hi]`, returning `t_enter ∈ [0, 1]`.
pub fn seg_aabb_hit(a: [f32; 3], b: [f32; 3], lo: [f32; 3], hi: [f32; 3]) -> Option<f32> {
    let mut tmin = 0.0f32;
    let mut tmax = 1.0f32;
    for ax in 0..3 {
        let d = b[ax] - a[ax];
        if d.abs() < 1e-8 {
            if a[ax] < lo[ax] || a[ax] > hi[ax] {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t0 = (lo[ax] - a[ax]) * inv;
            let mut t1 = (hi[ax] - a[ax]) * inv;
            if t0 > t1 {
                std::mem::swap(&mut t0, &mut t1);
            }
            tmin = tmin.max(t0);
            tmax = tmax.min(t1);
            if tmin > tmax {
                return None;
            }
        }
    }
    Some(tmin)
}

/// Returns `true` when open-world / long-span flight or surface cruising should use [`SkyRayField`].
pub fn should_use_sky_field(
    topology: wf_proto::WorldTopology,
    zone: wf_spatial::landscape::LandscapeZone,
    pos: [f32; 3],
    goal: [f32; 3],
    geom: Option<&Geometry>,
) -> bool {
    if topology != wf_proto::WorldTopology::Landscape
        || zone != wf_spatial::landscape::LandscapeZone::OpenSky
    {
        return false;
    }
    if d3(pos, goal) < 20.0 {
        return false;
    }
    if let Some(g) = geom {
        let up_a = [pos[0], pos[1] + 1.0, pos[2]];
        let up_b = [pos[0] + 0.03, pos[1] + 13.0, pos[2]];
        if g.raycast(up_a, up_b).is_some() {
            return false;
        }
    }
    true
}

/// 32 spherical/fan `(azimuth_deg, pitch_deg)` offsets covering direct line, inner cone,
/// lateral cliff-bypass arcs, and vertical ridge-climb angles.
const SKY_FAN_ANGLES_DEG: [(f32, f32); SkyRayField::RAY_COUNT] = [
    (0.0, 0.0),
    (-16.0, 0.0),
    (16.0, 0.0),
    (0.0, 14.0),
    (0.0, -12.0),
    (-12.0, 10.0),
    (12.0, 10.0),
    (-12.0, -9.0),
    (12.0, -9.0),
    (-32.0, 0.0),
    (32.0, 0.0),
    (-48.0, 0.0),
    (48.0, 0.0),
    (-28.0, 16.0),
    (28.0, 16.0),
    (0.0, 26.0),
    (-44.0, 14.0),
    (44.0, 14.0),
    (-28.0, -12.0),
    (28.0, -12.0),
    (-66.0, 0.0),
    (66.0, 0.0),
    (-84.0, 0.0),
    (84.0, 0.0),
    (-64.0, 18.0),
    (64.0, 18.0),
    (-84.0, 18.0),
    (84.0, 18.0),
    (-20.0, 36.0),
    (20.0, 36.0),
    (0.0, 44.0),
    (0.0, -24.0),
];

#[inline]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn normalize3(v: [f32; 3], fallback: [f32; 3]) -> [f32; 3] {
    let l = dot3(v, v).sqrt();
    if l > 1e-5 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        fallback
    }
}

/// Lightweight 32-ray open-sky local steering & cost-to-go field (`< 2.0 ms`, zero 3D voxel grid).
#[derive(Clone, Debug)]
pub struct SkyRayField {
    origin: [f32; 3],
    local_goal: [f32; 3],
    macro_rem_s: f32,
    speed: f32,
    best_dir: [f32; 3],
    ray_dirs: [[f32; 3]; Self::RAY_COUNT],
    ray_clear_m: [f32; Self::RAY_COUNT],
    floor_y: f32,
    min_agl_m: f32,
    probe_range_m: f32,
    eval_us: u64,
}

impl SkyRayField {
    pub const RAY_COUNT: usize = 32;

    pub fn should_use_sky_field(
        topology: wf_proto::WorldTopology,
        zone: wf_spatial::landscape::LandscapeZone,
        pos: [f32; 3],
        goal: [f32; 3],
        geom: Option<&Geometry>,
    ) -> bool {
        should_use_sky_field(topology, zone, pos, goal, geom)
    }

    pub fn evaluate(
        pos: [f32; 3],
        local_goal: [f32; 3],
        macro_rem_s: f32,
        profile: MovementProfile,
        geom: Option<&Geometry>,
        grid: Option<&wf_spatial::landscape::HeightMapGrid>,
        dynamics: &[DynamicObstacle],
    ) -> Self {
        let t0 = Instant::now();
        let speed = profile.air_speed_m_s().max(1.0);
        let to_goal = [
            local_goal[0] - pos[0],
            local_goal[1] - pos[1],
            local_goal[2] - pos[2],
        ];
        let dist_goal = dot3(to_goal, to_goal).sqrt();
        let fwd = normalize3(to_goal, [0.0, 0.0, 1.0]);

        let horiz_len = fwd[0].hypot(fwd[2]);
        let right = if horiz_len > 1e-4 {
            [-fwd[2] / horiz_len, 0.0, fwd[0] / horiz_len]
        } else {
            [1.0, 0.0, 0.0]
        };
        let up_ortho = normalize3(
            [
                right[1] * fwd[2] - right[2] * fwd[1],
                right[2] * fwd[0] - right[0] * fwd[2],
                right[0] * fwd[1] - right[1] * fwd[0],
            ],
            [0.0, 1.0, 0.0],
        );

        let probe_range_m = dist_goal.clamp(24.0, 68.0);
        let eye = [pos[0], pos[1] + 0.9, pos[2]];
        let cap = profile.capsule(false);
        let is_flight = profile.can_climb_free();

        let water_y = grid
            .and_then(|gr| gr.water_level_y())
            .unwrap_or(f32::NEG_INFINITY);
        let floor_y = if let Some(gr) = grid {
            gr.sample_ground_y(pos[0], pos[2]).max(water_y)
        } else if let Some(g) = geom {
            let a = [pos[0], pos[1] + 1.0, pos[2]];
            let b = [pos[0] + 0.08, pos[1] - 60.0, pos[2]];
            g.raycast(a, b)
                .map_or(pos[1] - 25.0, |t| a[1] + (b[1] - a[1]) * t)
        } else {
            pos[1] - 25.0
        };

        let goal_ground = grid
            .map(|gr| gr.sample_ground_y(local_goal[0], local_goal[2]).max(water_y))
            .unwrap_or(floor_y);
        let goal_agl = (local_goal[1] - goal_ground).max(1.8);
        let min_agl_m = if is_flight {
            if dist_goal > 28.0 {
                18.0f32.min(goal_agl.max(18.0))
            } else {
                goal_agl.clamp(2.0, 18.0)
            }
        } else {
            1.0
        };

        let (near_dist, repulse_xz) = if let Some(g) = geom {
            let d = g.point_distance(eye, 8.0);
            let grad = if d < 7.5 {
                g.clearance_gradient_xz(eye, 8.0)
            } else {
                [0.0, 0.0]
            };
            (d, grad)
        } else {
            (8.0, [0.0, 0.0])
        };

        let mut ray_dirs = [[0.0f32, 0.0, 1.0]; Self::RAY_COUNT];
        let mut ray_clear_m = [probe_range_m; Self::RAY_COUNT];

        for i in 0..Self::RAY_COUNT {
            let (az_deg, el_deg) = SKY_FAN_ANGLES_DEG[i];
            let (sa, ca) = az_deg.to_radians().sin_cos();
            let (se, ce) = el_deg.to_radians().sin_cos();
            let ca_ce = ca * ce;
            let sa_ce = sa * ce;
            let dir = normalize3(
                [
                    fwd[0] * ca_ce + right[0] * sa_ce + up_ortho[0] * se,
                    fwd[1] * ca_ce + right[1] * sa_ce + up_ortho[1] * se,
                    fwd[2] * ca_ce + right[2] * sa_ce + up_ortho[2] * se,
                ],
                fwd,
            );
            ray_dirs[i] = dir;

            let end = [
                eye[0] + dir[0] * probe_range_m,
                eye[1] + dir[1] * probe_range_m,
                eye[2] + dir[2] * probe_range_m,
            ];
            let mut best_t = geom.and_then(|g| g.raycast(eye, end)).unwrap_or(1.0);
            for obs in dynamics {
                let lo = [obs.lo[0] - cap.radius, obs.lo[1] - cap.height, obs.lo[2] - cap.radius];
                let hi = [obs.hi[0] + cap.radius, obs.hi[1], obs.hi[2] + cap.radius];
                if let Some(dt) = seg_aabb_hit(eye, end, lo, hi) {
                    best_t = best_t.min(dt);
                }
            }
            ray_clear_m[i] = best_t * probe_range_m;
        }

        let mut best_score = f32::NEG_INFINITY;
        let mut best_idx = 0usize;
        for i in 0..Self::RAY_COUNT {
            let clr = ray_clear_m[i];
            if clr < 4.5 {
                continue;
            }
            let dir = ray_dirs[i];
            let align = dot3(dir, fwd);

            let obs_pen = if clr < probe_range_m * 0.98 {
                let frac = clr / probe_range_m;
                3.2 + 7.5 * (1.0 - frac).powi(2)
            } else {
                0.0
            };

            let mut neighbor_cliff_pen = 0.0f32;
            for j in 0..Self::RAY_COUNT {
                if ray_clear_m[j] < probe_range_m * 0.92 {
                    let c_ij = dot3(dir, ray_dirs[j]);
                    if c_ij > 0.88 {
                        let prox = (c_ij - 0.88) / 0.12;
                        let sev = 1.0 - (ray_clear_m[j] / probe_range_m);
                        neighbor_cliff_pen += 2.4 * prox * sev;
                    }
                }
            }

            let look_d = 18.0f32.min(clr);
            let look_p = [
                pos[0] + dir[0] * look_d,
                pos[1] + dir[1] * look_d,
                pos[2] + dir[2] * look_d,
            ];
            let ground_ahead = grid
                .map(|gr| gr.sample_ground_y(look_p[0], look_p[2]).max(water_y))
                .unwrap_or(floor_y);
            let floor_target = ground_ahead + min_agl_m;
            let mut floor_pen = 0.0f32;
            if is_flight {
                if look_p[1] < floor_target {
                    let deficit = floor_target - look_p[1];
                    floor_pen += 0.55 * deficit + 0.10 * deficit * deficit;
                } else if look_p[1] > ground_ahead + 36.0 && dir[1] > 0.15 {
                    floor_pen += 0.65 * dir[1];
                }
            } else if let Some(gr) = grid {
                if gr.is_deep_water(look_p[0], look_p[2]) || gr.sample_slope_deg(look_p[0], look_p[2]) > 42.0 {
                    floor_pen += 6.0;
                }
            }

            let wall_push = if near_dist < 7.5 {
                1.4 * ((7.5 - near_dist) / 7.5) * (dir[0] * repulse_xz[0] + dir[2] * repulse_xz[1])
            } else {
                0.0
            };

            let tie_break = 0.003 * dot3(dir, right);
            let score = 2.2 * align + wall_push + tie_break - obs_pen - neighbor_cliff_pen - floor_pen;
            if score > best_score {
                best_score = score;
                best_idx = i;
            }
        }

        let mut best_dir = ray_dirs[best_idx];
        if is_flight && pos[1] < floor_y + min_agl_m - 0.5 {
            let lift = ((floor_y + min_agl_m - pos[1]) / 8.0).clamp(0.15, 0.75);
            best_dir = normalize3([best_dir[0], best_dir[1].max(lift), best_dir[2]], [0.0, 1.0, 0.0]);
        }

        Self {
            origin: pos,
            local_goal,
            macro_rem_s,
            speed,
            best_dir,
            ray_dirs,
            ray_clear_m,
            floor_y,
            min_agl_m,
            probe_range_m,
            eval_us: t0.elapsed().as_micros() as u64,
        }
    }

    pub fn sample_sky_direction(&self, p: [f32; 3]) -> [f32; 3] {
        let mut dir = self.best_dir;
        if p[1] < self.floor_y + self.min_agl_m - 0.5 {
            let lift = ((self.floor_y + self.min_agl_m - p[1]) / 8.0).clamp(0.15, 0.75);
            dir = normalize3([dir[0], dir[1].max(lift), dir[2]], dir);
        }
        dir
    }

    pub fn cost_to_go(&self, p: [f32; 3]) -> f32 {
        let rel = [p[0] - self.origin[0], p[1] - self.origin[1], p[2] - self.origin[2]];
        let step_len = dot3(rel, rel).sqrt();
        let base_rem = (d3(self.origin, self.local_goal) - dot3(rel, self.best_dir)).max(0.0);
        let mut pen_s = 0.0f32;
        if p[1] < self.floor_y + self.min_agl_m {
            pen_s += 0.25 * (self.floor_y + self.min_agl_m - p[1]);
        }
        if step_len > 0.5 {
            let rel_u = [rel[0] / step_len, rel[1] / step_len, rel[2] / step_len];
            for i in 0..Self::RAY_COUNT {
                if self.ray_clear_m[i] < self.probe_range_m * 0.85 {
                    let c = dot3(rel_u, self.ray_dirs[i]);
                    if c > 0.90 {
                        pen_s += 1.5 * ((c - 0.90) / 0.10) * (1.0 - self.ray_clear_m[i] / self.probe_range_m);
                    }
                }
            }
        }
        base_rem / self.speed + self.macro_rem_s + pen_s
    }

    pub fn local_goal(&self) -> [f32; 3] {
        self.local_goal
    }

    pub fn eval_us(&self) -> u64 {
        self.eval_us
    }

    pub fn ray_clearances(&self) -> &[f32; Self::RAY_COUNT] {
        &self.ray_clear_m
    }
}

/// Unified local guidance pairing indoor polyline [`NavigationCorridor`] with open-landscape [`SkyRayField`].
#[derive(Clone, Debug)]
pub enum LandscapeGuidance {
    Indoor(NavigationCorridor),
    OpenSky(SkyRayField),
}

impl LandscapeGuidance {
    pub fn is_open_sky(&self) -> bool {
        matches!(self, Self::OpenSky(_))
    }

    pub fn cost_to_go(&self, p: [f32; 3]) -> f32 {
        match self {
            Self::Indoor(af) => af.cost_to_go(p),
            Self::OpenSky(sf) => sf.cost_to_go(p),
        }
    }

    pub fn descent_dir(&self, p: [f32; 3]) -> [f32; 3] {
        match self {
            Self::Indoor(af) => af.descent_dir(p),
            Self::OpenSky(sf) => sf.sample_sky_direction(p),
        }
    }

    pub fn local_goal(&self) -> [f32; 3] {
        match self {
            Self::Indoor(af) => af.local_goal(),
            Self::OpenSky(sf) => sf.local_goal(),
        }
    }

    pub fn eval_us(&self) -> u64 {
        match self {
            Self::Indoor(af) => af.build_us(),
            Self::OpenSky(sf) => sf.eval_us(),
        }
    }
}

#[cfg(test)]
mod sky_ray_tests {
    use super::*;
    use wf_proto::WorldTopology;
    use wf_spatial::landscape::{
        HeightMapGrid, LandscapeConfig, LandscapeGeometryBuilder, LandscapeZone,
    };

    #[test]
    fn sky_ray_field_steers_cleanly_around_cliff_pillar_under_2ms() {
        let rows = 33usize;
        let cols = 33usize;
        let step = 16.0f32;
        let origin = [-256.0f32, 0.0, -256.0];
        let heights = vec![0.0f32; rows * cols];
        let mut builder = LandscapeGeometryBuilder::new();
        builder.add_heightfield(origin, rows, cols, step, step, heights, Vec::new());
        builder.add_static_box([-11.0, 0.0, 36.0], [11.0, 95.0, 54.0]);
        let geom = builder.build();
        let grid = HeightMapGrid::build(&geom, &LandscapeConfig::default())
            .expect("HeightMapGrid must build");

        let start = [0.0f32, 26.0, 0.0];
        let goal = [0.0f32, 26.0, 120.0];

        assert!(should_use_sky_field(
            WorldTopology::Landscape,
            LandscapeZone::OpenSky,
            start,
            goal,
            Some(&geom),
        ));
        assert!(!should_use_sky_field(
            WorldTopology::Indoor,
            LandscapeZone::OpenSky,
            start,
            goal,
            Some(&geom),
        ));
        assert!(!should_use_sky_field(
            WorldTopology::Landscape,
            LandscapeZone::CaveEntrance {
                portal_pos: [0.0, 2.0, 40.0],
                should_dismount_vehicle: true,
            },
            start,
            goal,
            Some(&geom),
        ));

        let t0 = Instant::now();
        let sky = SkyRayField::evaluate(
            start,
            goal,
            0.0,
            MovementProfile::Flight3D,
            Some(&geom),
            Some(&grid),
            &[],
        );
        let elapsed_us = t0.elapsed().as_micros();
        assert!(elapsed_us < 2_000, "SkyRayField exceeded 2.0 ms budget: {elapsed_us} us");

        let guidance = LandscapeGuidance::OpenSky(sky.clone());
        assert!(guidance.is_open_sky());
        let dir0 = guidance.descent_dir(start);
        assert!(dir0[0].abs() > 0.22 && dir0[2] > 0.30);

        let mut pos = start;
        let step_m = 4.0f32;
        for _ in 0..55 {
            if d3(pos, goal) <= 6.0 {
                break;
            }
            let sf = SkyRayField::evaluate(
                pos,
                goal,
                0.0,
                MovementProfile::Flight3D,
                Some(&geom),
                Some(&grid),
                &[],
            );
            assert!(sf.eval_us() < 2_000);
            let dir = sf.sample_sky_direction(pos);
            let next = [
                pos[0] + dir[0] * step_m,
                pos[1] + dir[1] * step_m,
                pos[2] + dir[2] * step_m,
            ];
            assert!(!geom.blocked(pos, next));
            assert!(next[1] >= 16.0);
            pos = next;
        }
        assert!(d3(pos, goal) <= 6.0);
    }

    #[test]
    fn sky_ray_field_enforces_terrain_clearance_floor_over_rising_hill() {
        let rows = 17usize;
        let cols = 17usize;
        let step = 16.0f32;
        let origin = [-128.0f32, 0.0, -128.0];
        let mut heights = Vec::with_capacity(rows * cols);
        for _r in 0..rows {
            for c in 0..cols {
                let z = origin[2] + c as f32 * step;
                heights.push((0.35 * z).clamp(0.0, 40.0));
            }
        }
        let mut builder = LandscapeGeometryBuilder::new();
        builder.add_heightfield(origin, rows, cols, step, step, heights, Vec::new());
        let geom = builder.build();
        let grid = HeightMapGrid::build(&geom, &LandscapeConfig::default()).unwrap();

        let sf = SkyRayField::evaluate(
            [0.0, 8.0, 0.0],
            [0.0, 52.0, 96.0],
            0.0,
            MovementProfile::TitaniaFlight,
            Some(&geom),
            Some(&grid),
            &[],
        );
        assert_eq!(sf.ray_clearances().len(), 32);
        let dir = sf.sample_sky_direction([0.0, 8.0, 0.0]);
        assert!(dir[1] > 0.25);
        assert!(sf.eval_us() < 2_000);
    }
}

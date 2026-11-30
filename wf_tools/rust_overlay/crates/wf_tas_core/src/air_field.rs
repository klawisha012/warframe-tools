//! Layer 1: Two-level 3D cost-to-go (`HpaGraph` macro portal + local-tile 3D `AirField`).

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use wf_nav::d3;
use wf_nav::hpa::HpaGraph;
use wf_nav::navmesh::Nav;
use wf_nav::physx::{Capsule, DynamicObstacle, DynamicObstacleKind, Geometry, WorldClearance};
use wf_nav::TilePlacement;

use crate::shortcut_cache::WorldShortcut;
use crate::state::MovementProfile;

/// Hard-excluded respawn pit AABB (persisted per tile in live mode).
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

/// Result of macro portal selection (`HpaGraph` when multi-tile, direct goal otherwise).
#[derive(Clone, Copy, Debug)]
pub struct MacroTarget {
    pub local_goal: [f32; 3],
    pub macro_rem_s: f32,
    pub via_portal: bool,
}

/// Selects the active local target using `HpaGraph` macro corridor when available.
pub fn select_macro_target(
    nav: Option<&Nav>,
    hpa: Option<&HpaGraph>,
    start: [f32; 3],
    goal: [f32; 3],
    profile: MovementProfile,
) -> MacroTarget {
    let speed = profile.air_speed_m_s().max(1.0);
    if let (Some(nav), Some(hpa)) = (nav, hpa) {
        if let (Some(st), Some(gt)) = (nav.locate_player(start).or_else(|| nav.locate(start)), nav.locate(goal)) {
            if let Some(corridor) = hpa.query_macro_corridor(nav, st, start, gt, goal) {
                for (idx, &node) in corridor.portal_nodes.iter().enumerate() {
                    let Some(p) = hpa.portals().iter().find(|pt| pt.nav_node == node).map(|pt| pt.pos) else {
                        continue;
                    };
                    let portal_air = [p[0], p[1] + 0.6, p[2]];
                    if d3(start, portal_air) < 4.5 && idx + 1 < corridor.portal_nodes.len() {
                        continue;
                    }
                    let rem_m = d3(portal_air, goal);
                    return MacroTarget {
                        local_goal: portal_air,
                        macro_rem_s: rem_m / speed,
                        via_portal: true,
                    };
                }
            }
        }
    }
    MacroTarget { local_goal: goal, macro_rem_s: 0.0, via_portal: false }
}

/// 18-connected (axis + face-diagonal) neighbor offsets for fast, isotropic 3D reverse Dijkstra.
const NEIGHBORS_18: [(i32, i32, i32); 18] = [
    (1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1),
    (1, 1, 0), (1, -1, 0), (-1, 1, 0), (-1, -1, 0),
    (1, 0, 1), (1, 0, -1), (-1, 0, 1), (-1, 0, -1),
    (0, 1, 1), (0, 1, -1), (0, -1, 1), (0, -1, -1),
];

#[derive(Clone, Copy)]
struct HeapItem {
    cost: f32,
    idx: u32,
}

impl PartialEq for HeapItem {
    fn eq(&self, other: &Self) -> bool { self.cost.to_bits() == other.cost.to_bits() && self.idx == other.idx }
}
impl Eq for HeapItem {}
impl PartialOrd for HeapItem {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> { Some(self.cmp(other)) }
}
impl Ord for HeapItem {
    fn cmp(&self, other: &Self) -> Ordering {
        other.cost.total_cmp(&self.cost).then_with(|| self.idx.cmp(&other.idx))
    }
}

/// Local-tile bounded 3D open-air cost-to-go field (`V_local(x)` in seconds).
#[derive(Clone, Debug)]
pub struct AirField {
    origin: [f32; 3],
    step: f32,
    nx: usize,
    ny: usize,
    nz: usize,
    cost: Vec<f32>,
    local_goal: [f32; 3],
    macro_rem_s: f32,
    speed: f32,
    build_us: u64,
    visited_cells: usize,
}

impl AirField {
    pub const DEFAULT_STEP: f32 = 1.5;
    /// Maximum local box half-extent in XZ (~42 m full box) to guarantee `< 1 ms` build.
    const MAX_SPAN_XZ: f32 = 42.0;
    const MAX_SPAN_Y: f32 = 24.0;

    /// Builds a bounded 3D `AirField` around `start` and `local_goal` (or active tile)
    /// using 26-connected reverse Dijkstra with `WorldClearance` sphere-skip + exact `capsule_sweep`.
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        start: [f32; 3],
        goal: [f32; 3],
        profile: MovementProfile,
        geom: Option<&Geometry>,
        clearance: Option<&WorldClearance>,
        nav: Option<&Nav>,
        hpa: Option<&HpaGraph>,
        tiles: &[TilePlacement],
        dynamics: &[DynamicObstacle],
        pits: &[RespawnPit],
    ) -> Self {
        let t0 = Instant::now();
        let macro_t = select_macro_target(nav, hpa, start, goal, profile);
        let local_goal = macro_t.local_goal;
        let step = Self::DEFAULT_STEP;
        let speed = profile.air_speed_m_s().max(1.0);
        let cap = profile.capsule(false);
        let is_flight = matches!(
            profile,
            MovementProfile::Flight3D | MovementProfile::TitaniaFlight | MovementProfile::WukongCloud
        );
        let can_climb = profile.can_climb_free();

        // Clamp local goal inside our ~42 m local box if the single-tile direct goal is farther away.
        let to_g = [local_goal[0] - start[0], local_goal[1] - start[1], local_goal[2] - start[2]];
        let dist_g = (to_g[0] * to_g[0] + to_g[1] * to_g[1] + to_g[2] * to_g[2]).sqrt();
        let (eff_goal, extra_rem_s) = if dist_g > Self::MAX_SPAN_XZ - 6.0 {
            let k = (Self::MAX_SPAN_XZ - 6.0) / dist_g;
            let clamped = [start[0] + to_g[0] * k, start[1] + to_g[1] * k, start[2] + to_g[2] * k];
            (clamped, (dist_g - (Self::MAX_SPAN_XZ - 6.0)) / speed)
        } else {
            (local_goal, 0.0)
        };
        let macro_rem_s = macro_t.macro_rem_s + extra_rem_s;

        // Compute tight bounding box around start..eff_goal, optionally informed by current tile.
        let tile_hint = tiles.iter().find(|t| t.contains_world(start, 1.0));
        let mut lo = [
            start[0].min(eff_goal[0]) - 4.5,
            start[1].min(eff_goal[1]) - 0.5,
            start[2].min(eff_goal[2]) - 4.5,
        ];
        let mut hi = [
            start[0].max(eff_goal[0]) + 4.5,
            start[1].max(eff_goal[1]) + 6.5,
            start[2].max(eff_goal[2]) + 4.5,
        ];
        if let Some(tp) = tile_hint {
            for ax in 0..3 {
                lo[ax] = lo[ax].max(tp.world_lo[ax] - 2.0).min(start[ax].min(eff_goal[ax]) - 2.0);
                hi[ax] = hi[ax].min(tp.world_hi[ax] + 2.0).max(start[ax].max(eff_goal[ax]) + 2.0);
            }
        }
        // Enforce hard span caps centered on midpoint.
        for (ax, max_span) in [(0, Self::MAX_SPAN_XZ), (1, Self::MAX_SPAN_Y), (2, Self::MAX_SPAN_XZ)] {
            if hi[ax] - lo[ax] > max_span {
                let mid = 0.5 * (start[ax] + eff_goal[ax]);
                lo[ax] = mid - 0.5 * max_span;
                hi[ax] = mid + 0.5 * max_span;
            }
        }

        let origin = lo;
        let nx = (((hi[0] - lo[0]) / step).ceil() as usize).clamp(3, 30);
        let ny = (((hi[1] - lo[1]) / step).ceil() as usize).clamp(3, 18);
        let nz = (((hi[2] - lo[2]) / step).ceil() as usize).clamp(3, 30);
        let total = nx * ny * nz;

        let mut cost = vec![f32::INFINITY; total];
        // Lazy clearance cache: negative means unqueried.
        let mut clr_cache = vec![-1.0f32; total];
        let mut visited_cells = 0usize;

        let to_idx = |ix: usize, iy: usize, iz: usize| -> usize { (iy * nz + iz) * nx + ix };
        let cell_pos = |ix: usize, iy: usize, iz: usize| -> [f32; 3] {
            [
                origin[0] + (ix as f32 + 0.5) * step,
                origin[1] + (iy as f32 + 0.5) * step,
                origin[2] + (iz as f32 + 0.5) * step,
            ]
        };
        let clamp_coord = |p: [f32; 3]| -> (usize, usize, usize) {
            let ix = ((p[0] - origin[0]) / step).floor().clamp(0.0, (nx - 1) as f32) as usize;
            let iy = ((p[1] - origin[1]) / step).floor().clamp(0.0, (ny - 1) as f32) as usize;
            let iz = ((p[2] - origin[2]) / step).floor().clamp(0.0, (nz - 1) as f32) as usize;
            (ix, iy, iz)
        };

        let sample_clr = |idx: usize, p: [f32; 3], cache: &mut [f32]| -> f32 {
            let cached = cache[idx];
            if cached >= 0.0 {
                return cached;
            }
            let c = if let Some(wc) = clearance {
                if let Some(d) = wc.clearance([p[0], p[1] + 0.55, p[2]]) {
                    // Subtract conservative 0.45 m voxel half-diagonal so sphere-skip is exact.
                    (d - 0.40).max(0.0)
                } else if let Some(g) = geom {
                    g.point_distance([p[0], p[1] + 0.55, p[2]], 1.65)
                } else {
                    4.0
                }
            } else if let Some(g) = geom {
                g.point_distance([p[0], p[1] + 0.55, p[2]], 1.65)
            } else {
                4.0
            };
            cache[idx] = c;
            c
        };

        let goal_c = clamp_coord(eff_goal);
        let start_c = clamp_coord(start);
        let goal_idx = to_idx(goal_c.0, goal_c.1, goal_c.2);
        let start_idx = to_idx(start_c.0, start_c.1, start_c.2);

        let mut heap = BinaryHeap::with_capacity(256);
        cost[goal_idx] = 0.0;
        heap.push(HeapItem { cost: 0.0, idx: goal_idx as u32 });

        let mut stop_cost = f32::INFINITY;

        while let Some(HeapItem { cost: cur_c, idx: u_u32 }) = heap.pop() {
            let u = u_u32 as usize;
            if cur_c > cost[u] + 1e-5 {
                continue;
            }
            if cur_c > stop_cost {
                break;
            }
            visited_cells += 1;
            if u == start_idx {
                // Allow a small margin around start so trilinear interpolation & descent_dir are smooth.
                stop_cost = cur_c + 0.25;
            }

            let ix = u % nx;
            let rem = u / nx;
            let iz = rem % nz;
            let iy = rem / nz;
            let pu = cell_pos(ix, iy, iz);
            let cu = sample_clr(u, pu, &mut clr_cache);

            for &(dx, dy, dz) in &NEIGHBORS_18 {
                let nix = ix as i32 + dx;
                let niy = iy as i32 + dy;
                let niz = iz as i32 + dz;
                if nix < 0 || nix >= nx as i32 || niy < 0 || niy >= ny as i32 || niz < 0 || niz >= nz as i32 {
                    continue;
                }
                let v = to_idx(nix as usize, niy as usize, niz as usize);
                let edge_len = ((dx * dx + dy * dy + dz * dz) as f32).sqrt() * step;

                // Reverse Dijkstra: motion goes FROM neighbor `v` TO `u`, so climb is `pu.y - pv.y = -dy * step`.
                let move_dy = -(dy as f32) * step;
                let climb_factor = if is_flight {
                    // Flight3D treats all 3D open air uniformly with zero climb penalty.
                    1.0
                } else if move_dy > 0.1 {
                    if can_climb {
                        // Operator Void Sling / Nova Portal value straight 3D air & vertical shafts cheaply.
                        1.02
                    } else if dx == 0 && dz == 0 {
                        // Pure vertical climb is expensive unless near a climbable wall.
                        if cu < 1.3 { 1.35 } else { 2.2 }
                    } else {
                        1.35
                    }
                } else if move_dy < -0.1 {
                    0.95
                } else {
                    1.0
                };
                let optimistic = cur_c + (edge_len / speed) * climb_factor;
                if optimistic >= cost[v] {
                    continue;
                }

                let pv = cell_pos(nix as usize, niy as usize, niz as usize);
                if pits.iter().any(|pit| pit.contains(pv)) {
                    continue;
                }

                let dyn_pen = dynamic_edge_penalty(pv, pu, cap, dynamics);
                if !dyn_pen.is_finite() {
                    continue;
                }

                let cv = sample_clr(v, pv, &mut clr_cache);
                if cv < 0.18 && geom.is_some() {
                    continue;
                }

                // Exact two-ball sphere-skip: balls of radius `0.5*L + r` at endpoints cover the full segment.
                let need_sweep = geom.is_some() && (cu.min(cv) <= 0.5 * edge_len + cap.radius + 0.05);
                if need_sweep {
                    let g = geom.unwrap();
                    if g.capsule_sweep(pv, pu, cap).is_some() {
                        continue;
                    }
                }

                let clear_bias = if cv < 0.80 { 0.05 * (0.80 - cv) } else { 0.0 };
                let alt = optimistic + dyn_pen + clear_bias;
                if alt < cost[v] {
                    cost[v] = alt;
                    heap.push(HeapItem { cost: alt, idx: v as u32 });
                }
            }
        }

        Self {
            origin,
            step,
            nx,
            ny,
            nz,
            cost,
            local_goal: eff_goal,
            macro_rem_s,
            speed,
            build_us: t0.elapsed().as_micros() as u64,
            visited_cells,
        }
    }

    #[inline]
    fn idx(&self, ix: usize, iy: usize, iz: usize) -> usize {
        (iy * self.nz + iz) * self.nx + ix
    }

    /// Trilinearly interpolated 3D cost-to-go in seconds (`V(p)`), falling back smoothly outside the box.
    pub fn cost_to_go(&self, p: [f32; 3]) -> f32 {
        let fx = (p[0] - self.origin[0]) / self.step - 0.5;
        let fy = (p[1] - self.origin[1]) / self.step - 0.5;
        let fz = (p[2] - self.origin[2]) / self.step - 0.5;
        if fx < -0.5
            || fy < -0.5
            || fz < -0.5
            || fx > (self.nx as f32 - 0.5)
            || fy > (self.ny as f32 - 0.5)
            || fz > (self.nz as f32 - 0.5)
        {
            return d3(p, self.local_goal) / self.speed + self.macro_rem_s;
        }

        let x0 = fx.floor().clamp(0.0, (self.nx - 1) as f32) as usize;
        let y0 = fy.floor().clamp(0.0, (self.ny - 1) as f32) as usize;
        let z0 = fz.floor().clamp(0.0, (self.nz - 1) as f32) as usize;
        let x1 = (x0 + 1).min(self.nx - 1);
        let y1 = (y0 + 1).min(self.ny - 1);
        let z1 = (z0 + 1).min(self.nz - 1);
        let tx = (fx - x0 as f32).clamp(0.0, 1.0);
        let ty = (fy - y0 as f32).clamp(0.0, 1.0);
        let tz = (fz - z0 as f32).clamp(0.0, 1.0);

        let mut w_sum = 0.0f32;
        let mut v_sum = 0.0f32;
        for (ix, wx) in [(x0, 1.0 - tx), (x1, tx)] {
            for (iy, wy) in [(y0, 1.0 - ty), (y1, ty)] {
                for (iz, wz) in [(z0, 1.0 - tz), (z1, tz)] {
                    let c = self.cost[self.idx(ix, iy, iz)];
                    if c.is_finite() {
                        let w = wx * wy * wz;
                        w_sum += w;
                        v_sum += w * c;
                    }
                }
            }
        }
        if w_sum > 1e-5 {
            v_sum / w_sum + self.macro_rem_s
        } else {
            d3(p, self.local_goal) / self.speed + self.macro_rem_s + 2.0
        }
    }

    /// Unit 3D steepest-descent direction of `V(p)` toward `local_goal`.
    pub fn descent_dir(&self, p: [f32; 3]) -> [f32; 3] {
        // Only if ALL 8 trilinear neighbors around `p` are unreachable (truly trapped inside
        // a blocked corner/wall zone), steer toward the nearest reachable open-air cell instead
        // of falling back to a straight line through the solid wall.
        let fx = (p[0] - self.origin[0]) / self.step - 0.5;
        let fy = (p[1] - self.origin[1]) / self.step - 0.5;
        let fz = (p[2] - self.origin[2]) / self.step - 0.5;
        let x0 = fx.floor().clamp(0.0, (self.nx - 1) as f32) as usize;
        let y0 = fy.floor().clamp(0.0, (self.ny - 1) as f32) as usize;
        let z0 = fz.floor().clamp(0.0, (self.nz - 1) as f32) as usize;
        let x1 = (x0 + 1).min(self.nx - 1);
        let y1 = (y0 + 1).min(self.ny - 1);
        let z1 = (z0 + 1).min(self.nz - 1);
        let any_finite = [x0, x1].into_iter().any(|ix| {
            [y0, y1].into_iter().any(|iy| {
                [z0, z1].into_iter().any(|iz| self.cost[self.idx(ix, iy, iz)].is_finite())
            })
        });
        if !any_finite {
            let cx = fx.round().clamp(0.0, (self.nx - 1) as f32) as usize;
            let cy = fy.round().clamp(0.0, (self.ny - 1) as f32) as usize;
            let cz = fz.round().clamp(0.0, (self.nz - 1) as f32) as usize;
            let mut best: Option<(f32, [f32; 3])> = None;
            let rad = 3isize;
            for dy in -1..=2 {
                let iy = cy as isize + dy;
                if iy < 0 || iy >= self.ny as isize { continue; }
                for dz in -rad..=rad {
                    let iz = cz as isize + dz;
                    if iz < 0 || iz >= self.nz as isize { continue; }
                    for dx in -rad..=rad {
                        let ix = cx as isize + dx;
                        if ix < 0 || ix >= self.nx as isize { continue; }
                        let c = self.cost[self.idx(ix as usize, iy as usize, iz as usize)];
                        if !c.is_finite() { continue; }
                        let wp = [
                            self.origin[0] + (ix as f32 + 0.5) * self.step,
                            self.origin[1] + (iy as f32 + 0.5) * self.step,
                            self.origin[2] + (iz as f32 + 0.5) * self.step,
                        ];
                        let score = d3(p, wp) + c * 0.5;
                        if best.map_or(true, |(bs, _)| score < bs) {
                            best = Some((score, wp));
                        }
                    }
                }
            }
            if let Some((_, wp)) = best {
                let d = [wp[0] - p[0], wp[1] - p[1], wp[2] - p[2]];
                let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                if len > 1e-4 {
                    return [d[0] / len, d[1] / len, d[2] / len];
                }
            }
        }

        let eps = self.step * 0.6;
        let lo = [
            self.origin[0] + 0.5 * self.step,
            self.origin[1] + 0.5 * self.step,
            self.origin[2] + 0.5 * self.step,
        ];
        let hi = [
            self.origin[0] + (self.nx as f32 - 0.5) * self.step,
            self.origin[1] + (self.ny as f32 - 0.5) * self.step,
            self.origin[2] + (self.nz as f32 - 0.5) * self.step,
        ];
        let clamp = |q: [f32; 3]| [q[0].clamp(lo[0], hi[0]), q[1].clamp(lo[1], hi[1]), q[2].clamp(lo[2], hi[2])];
        let p0 = clamp(p);
        let grad = |ax: usize| -> f32 {
            let mut qp = p0;
            let mut qm = p0;
            qp[ax] = (p0[ax] + eps).min(hi[ax]);
            qm[ax] = (p0[ax] - eps).max(lo[ax]);
            let span = qp[ax] - qm[ax];
            if span > 1e-3 {
                (self.cost_to_go(qp) - self.cost_to_go(qm)) / span
            } else {
                0.0
            }
        };
        let d = [-grad(0), -grad(1), -grad(2)];
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if len > 1e-4 {
            [d[0] / len, d[1] / len, d[2] / len]
        } else {
            let to_g = [self.local_goal[0] - p[0], self.local_goal[1] - p[1], self.local_goal[2] - p[2]];
            let gl = (to_g[0] * to_g[0] + to_g[1] * to_g[1] + to_g[2] * to_g[2]).sqrt();
            if gl > 1e-4 {
                [to_g[0] / gl, to_g[1] / gl, to_g[2] / gl]
            } else {
                [0.0, 0.0, 1.0]
            }
        }
    }

    pub fn local_goal(&self) -> [f32; 3] { self.local_goal }
    pub fn build_us(&self) -> u64 { self.build_us }
    pub fn visited_cells(&self) -> usize { self.visited_cells }
    pub fn dims(&self) -> (usize, usize, usize) { (self.nx, self.ny, self.nz) }

    /// Injects clear cached `WorldShortcut`s as virtual fast edges (`exit_world -> entry_world`)
    /// with weight `total_duration_s`, relaxing a smooth entry funnel so local `V(x)` pulls MPC
    /// toward valid shortcuts.
    pub fn inject_shortcuts(
        &mut self,
        shortcuts: &[WorldShortcut],
        dynamics: &[DynamicObstacle],
        cap: Capsule,
        geom: Option<&Geometry>,
    ) -> usize {
        if shortcuts.is_empty() {
            return 0;
        }
        let (origin, step, nx, ny, nz) = (self.origin, self.step, self.nx, self.ny, self.nz);
        let max_x = origin[0] + nx as f32 * step;
        let max_y = origin[1] + ny as f32 * step;
        let max_z = origin[2] + nz as f32 * step;
        let in_box = |p: [f32; 3]| -> bool {
            p[0] >= origin[0] - step
                && p[0] <= max_x + step
                && p[1] >= origin[1] - step
                && p[1] <= max_y + step
                && p[2] >= origin[2] - step
                && p[2] <= max_z + step
        };
        let clamp_idx = |p: [f32; 3]| -> usize {
            let ix = ((p[0] - origin[0]) / step).floor().clamp(0.0, (nx - 1) as f32) as usize;
            let iy = ((p[1] - origin[1]) / step).floor().clamp(0.0, (ny - 1) as f32) as usize;
            let iz = ((p[2] - origin[2]) / step).floor().clamp(0.0, (nz - 1) as f32) as usize;
            (iy * nz + iz) * nx + ix
        };

        let mut heap = BinaryHeap::new();
        let mut injected = 0usize;

        for sc in shortcuts {
            if !sc.is_tube_clear_of_dynamics(dynamics, cap) {
                continue;
            }
            if !in_box(sc.entry_world) || !in_box(sc.exit_world) {
                continue;
            }
            let exit_idx = clamp_idx(sc.exit_world);
            let exit_c = if self.cost[exit_idx].is_finite() {
                self.cost[exit_idx]
            } else {
                let v = self.cost_to_go(sc.exit_world) - self.macro_rem_s;
                if v.is_finite() { v.max(0.0) } else { continue }
            };
            let entry_idx = clamp_idx(sc.entry_world);
            let cand = exit_c + sc.total_duration_s.max(0.01);
            if cand < self.cost[entry_idx] - 1e-4 {
                self.cost[entry_idx] = cand;
                heap.push(HeapItem { cost: cand, idx: entry_idx as u32 });
                injected += 1;
            }
        }

        if heap.is_empty() {
            return 0;
        }

        let cell_pos = |origin: [f32; 3], step: f32, ix: usize, iy: usize, iz: usize| -> [f32; 3] {
            [
                origin[0] + (ix as f32 + 0.5) * step,
                origin[1] + (iy as f32 + 0.5) * step,
                origin[2] + (iz as f32 + 0.5) * step,
            ]
        };

        while let Some(HeapItem { cost: cur_c, idx: u_u32 }) = heap.pop() {
            let u = u_u32 as usize;
            if cur_c > self.cost[u] + 1e-5 {
                continue;
            }
            let ix = u % self.nx;
            let rem = u / self.nx;
            let iz = rem % self.nz;
            let iy = rem / self.nz;
            let pu = cell_pos(self.origin, self.step, ix, iy, iz);

            for &(dx, dy, dz) in &NEIGHBORS_18 {
                let nix = ix as i32 + dx;
                let niy = iy as i32 + dy;
                let niz = iz as i32 + dz;
                if nix < 0
                    || nix >= self.nx as i32
                    || niy < 0
                    || niy >= self.ny as i32
                    || niz < 0
                    || niz >= self.nz as i32
                {
                    continue;
                }
                let v = self.idx(nix as usize, niy as usize, niz as usize);
                if !self.cost[v].is_finite() {
                    continue;
                }
                let edge_len = ((dx * dx + dy * dy + dz * dz) as f32).sqrt() * self.step;
                let alt = cur_c + edge_len / self.speed;
                if alt >= self.cost[v] - 1e-4 {
                    continue;
                }
                if let Some(g) = geom {
                    let pv = cell_pos(self.origin, self.step, nix as usize, niy as usize, niz as usize);
                    if g.capsule_sweep(pv, pu, cap).is_some() {
                        continue;
                    }
                }
                self.cost[v] = alt;
                heap.push(HeapItem { cost: alt, idx: v as u32 });
            }
        }

        injected
    }
}

/// Analytical segment vs inflated AABB check for `DynamicObstacle`s in `AirField`.
/// Returns `INFINITY` when blocked (`PopUpBarrier` / `TallPillar`), `+0.6 s` for `DoorLeaf`,
/// `+0.15 s` for `MovingPlatform`, or `0.0` if clear.
pub fn dynamic_edge_penalty(a: [f32; 3], b: [f32; 3], cap: Capsule, dynamics: &[DynamicObstacle]) -> f32 {
    let mut pen = 0.0f32;
    for obs in dynamics {
        let lo = [obs.lo[0] - cap.radius, obs.lo[1] - cap.height, obs.lo[2] - cap.radius];
        let hi = [obs.hi[0] + cap.radius, obs.hi[1], obs.hi[2] + cap.radius];
        if seg_aabb_hit(a, b, lo, hi).is_some() {
            match obs.kind {
                DynamicObstacleKind::DoorLeaf => pen += 0.60,
                DynamicObstacleKind::MovingPlatform => pen += 0.15,
                DynamicObstacleKind::PopUpBarrier | DynamicObstacleKind::TallPillar => {
                    return f32::INFINITY;
                }
            }
        }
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

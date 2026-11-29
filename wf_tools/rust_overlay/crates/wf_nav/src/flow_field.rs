//! Local Flow Field over active/target Tiles (T5 / #27).
//!
//! Builds a bounded reverse-Dijkstra integration field from `goal_tri` over the
//! active `Tile` (or a `radius_m` sphere around `goal_pt`), incorporating
//! `WorldClearance` wall proximity costs, `avoid` / `Respawn Pit` penalties,
//! Clearance Field wall repulsion (`< 1.1 m`), and ADR-0008 Off-Mesh Link
//! priority (aiming strictly at the exact `Traversal Portal` with zero drift).

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

use crate::corridor::{sample_clearance, segment_dist_sq};
use crate::d3;
use crate::navmesh::Nav;
use crate::physx::WorldClearance;

const NONE: u32 = u32::MAX;
/// Matches `navmesh::CELL` (4.0 m spatial grid).
const NAV_GRID_CELL: f32 = 4.0;
/// Margin added around `tile_box` so doorway/border triangles are covered.
const TILE_BOX_MARGIN: f32 = 2.5;
/// Wall clearance threshold (m) below which `WorldClearance::gradient_xz` nudges steering.
const WALL_REPEL_DIST: f32 = 1.1;
/// Maximum repulsion blend weight at zero wall clearance.
const WALL_REPEL_WEIGHT: f32 = 0.85;
/// Penalty added to edges intersecting an `avoid` / `Respawn Pit` exclusion radius.
const AVOID_PENALTY: f32 = 120.0;

/// Single O(1) steering sample from a [`LocalFlowField`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowSample {
    /// Unit horizontal steering vector `[dx, dz]` (or `[0.0, 0.0]` at the goal).
    pub dir_xz: [f32; 2],
    /// Monotonically decreasing integration cost-to-go to `goal_pt`.
    pub cost_to_go: f32,
    /// Exact 3D `Traversal Portal` when the best descending edge is an Off-Mesh Link.
    pub off_mesh_portal: Option<[f32; 3]>,
}

#[derive(Clone, Copy, Debug)]
struct TriFlow {
    dir_xz: [f32; 2],
    base_cost: f32,
    anchor_pt: [f32; 3],
    off_mesh_portal: Option<[f32; 3]>,
    off_mesh_land: [f32; 3],
}

#[derive(Clone, Copy, Debug)]
enum FieldBounds {
    Box { lo: [f32; 3], hi: [f32; 3] },
    Radius { center: [f32; 3], radius: f32 },
}

impl FieldBounds {
    fn contains(&self, p: [f32; 3]) -> bool {
        match *self {
            Self::Box { lo, hi } => {
                p[0] >= lo[0]
                    && p[0] <= hi[0]
                    && p[1] >= lo[1]
                    && p[1] <= hi[1]
                    && p[2] >= lo[2]
                    && p[2] <= hi[2]
            }
            Self::Radius { center, radius } => d3(p, center) <= radius,
        }
    }

    fn xz_aabb(&self) -> ([f32; 2], [f32; 2]) {
        match *self {
            Self::Box { lo, hi } => ([lo[0], lo[2]], [hi[0], hi[2]]),
            Self::Radius { center, radius } => (
                [center[0] - radius, center[2] - radius],
                [center[0] + radius, center[2] + radius],
            ),
        }
    }
}

/// Bounded reverse-Dijkstra integration & steering vector field for a local region.
#[derive(Clone, Debug)]
pub struct LocalFlowField {
    goal_tri: u32,
    goal_pt: [f32; 3],
    bounds: FieldBounds,
    reached_nodes: usize,
    tri_flow: HashMap<u32, TriFlow>,
}

impl LocalFlowField {
    /// Builds a bounded reverse-Dijkstra integration field from `goal_tri` over all
    /// `Nav` nodes within `tile_box` (expanded by `TILE_BOX_MARGIN`) or within `radius_m`
    /// of `goal_pt`, adding clearance-based wall proximity costs and `avoid` penalties.
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        nav: &Nav,
        goal_tri: u32,
        goal_pt: [f32; 3],
        tile_box: Option<([f32; 3], [f32; 3])>,
        radius_m: f32,
        clearance: Option<&WorldClearance>,
        avoid: &[[f32; 3]],
        avoid_radius: f32,
    ) -> Self {
        let bounds = match tile_box {
            Some((lo, hi)) => FieldBounds::Box {
                lo: [
                    lo[0].min(goal_pt[0]) - TILE_BOX_MARGIN,
                    lo[1].min(goal_pt[1]) - TILE_BOX_MARGIN,
                    lo[2].min(goal_pt[2]) - TILE_BOX_MARGIN,
                ],
                hi: [
                    hi[0].max(goal_pt[0]) + TILE_BOX_MARGIN,
                    hi[1].max(goal_pt[1]) + TILE_BOX_MARGIN,
                    hi[2].max(goal_pt[2]) + TILE_BOX_MARGIN,
                ],
            },
            None => FieldBounds::Radius {
                center: goal_pt,
                radius: radius_m.max(0.0),
            },
        };

        if (goal_tri as usize) >= nav.tris.len() {
            return Self {
                goal_tri,
                goal_pt,
                bounds,
                reached_nodes: 0,
                tri_flow: HashMap::new(),
            };
        }

        // 1. Collect candidate triangles in bounds via `nav.grid` without scanning the whole map.
        let (xz_lo, xz_hi) = bounds.xz_aabb();
        let cx0 = (xz_lo[0] / NAV_GRID_CELL).floor() as i32 - 1;
        let cx1 = (xz_hi[0] / NAV_GRID_CELL).floor() as i32 + 1;
        let cz0 = (xz_lo[1] / NAV_GRID_CELL).floor() as i32 - 1;
        let cz1 = (xz_hi[1] / NAV_GRID_CELL).floor() as i32 + 1;

        let mut local_tris: Vec<u32> = Vec::new();
        let mut seen_tris: HashSet<u32> = HashSet::new();
        seen_tris.insert(goal_tri);
        local_tris.push(goal_tri);

        for cx in cx0..=cx1 {
            for cz in cz0..=cz1 {
                let Some(bucket) = nav.grid.get(&(cx, cz)) else {
                    continue;
                };
                for &ti in bucket {
                    if !seen_tris.insert(ti) {
                        continue;
                    }
                    let t = &nav.tris[ti as usize];
                    let c = tri_centroid(&t.v);
                    if bounds.contains(c)
                        || t.nodes.iter().any(|&n| bounds.contains(nav.mid[n as usize]))
                    {
                        local_tris.push(ti);
                    }
                }
            }
        }

        // 2. Gather local graph nodes (triangle edge-midpoints + any in-bounds PhysX surface nodes).
        let mut local_nodes: Vec<u32> = Vec::with_capacity(local_tris.len() * 2);
        let mut node_to_local: HashMap<u32, usize> = HashMap::with_capacity(local_tris.len() * 2);

        for &ti in &local_tris {
            for &n in &nav.tris[ti as usize].nodes {
                node_to_local.entry(n).or_insert_with(|| {
                    let idx = local_nodes.len();
                    local_nodes.push(n);
                    idx
                });
            }
        }

        // Expand one local BFS pass to capture non-triangle surface nodes within bounds.
        let mut bfs_i = 0;
        while bfs_i < local_nodes.len() {
            let u = local_nodes[bfs_i];
            bfs_i += 1;
            for &(v, _) in &nav.adj[u as usize] {
                if !node_to_local.contains_key(&v) && bounds.contains(nav.mid[v as usize]) {
                    let idx = local_nodes.len();
                    local_nodes.push(v);
                    node_to_local.insert(v, idx);
                }
            }
        }

        let n_local = local_nodes.len();

        // 3. Cache per-node clearance once (O(local_nodes)) and build local reverse adjacency.
        let node_clr: Vec<f32> = if let Some(wc) = clearance {
            local_nodes
                .iter()
                .map(|&u| sample_clearance(nav.mid[u as usize], Some(wc)))
                .collect()
        } else {
            vec![f32::INFINITY; n_local]
        };

        let mut rev_adj: Vec<Vec<(usize, f32)>> = vec![Vec::new(); n_local];
        let avoid_r2 = if !avoid.is_empty() && avoid_radius > 0.0 {
            avoid_radius * avoid_radius
        } else {
            -1.0
        };
        let goal_nodes = nav.tris[goal_tri as usize].nodes;

        for (lu, &u) in local_nodes.iter().enumerate() {
            let mu = nav.mid[u as usize];
            let cu = node_clr[lu];
            for &(v, w) in &nav.adj[u as usize] {
                let Some(&lv) = node_to_local.get(&v) else {
                    continue;
                };
                let mv = nav.mid[v as usize];
                let is_off_mesh =
                    nav.jump_edges.contains(&(u, v)) || nav.tele_edges.contains(&(u, v));
                let mut edge_cost = w.max(0.05);

                if !is_off_mesh {
                    // Wall proximity cost (matches navmesh clearance penalty curve).
                    let c_min = cu.min(node_clr[lv]);
                    if c_min.is_finite() && c_min < 1.2 {
                        edge_cost += if c_min >= 0.45 {
                            ((1.2 - c_min) / 0.75).powi(2) * 3.0
                        } else {
                            14.0
                        };
                    }
                }

                // Avoid / Respawn Pit penalty on entering/crossing exclusion zones.
                if avoid_r2 >= 0.0
                    && !goal_nodes.contains(&u)
                    && avoid.iter().any(|&p| segment_dist_sq(p, mu, mv) <= avoid_r2)
                {
                    edge_cost += AVOID_PENALTY;
                }

                // Reverse edge: player moves u -> v, so reverse-Dijkstra relaxes lv -> lu.
                rev_adj[lv].push((lu, edge_cost));
            }
        }

        // 4. Reverse-Dijkstra from `goal_tri`'s nodes.
        let mut dist = vec![f32::INFINITY; n_local];
        let mut next_node = vec![NONE; n_local];
        let mut heap: BinaryHeap<Reverse<(u32, usize)>> = BinaryHeap::new();

        for &gn in &goal_nodes {
            if let Some(&lg) = node_to_local.get(&gn) {
                let d = d3(nav.mid[gn as usize], goal_pt);
                if d < dist[lg] {
                    dist[lg] = d;
                    heap.push(Reverse((d.to_bits(), lg)));
                }
            }
        }

        let mut reached_nodes = 0usize;
        while let Some(Reverse((bits, lv))) = heap.pop() {
            let d = f32::from_bits(bits);
            if d > dist[lv] + 1e-4 {
                continue;
            }
            reached_nodes += 1;
            let v_global = local_nodes[lv];
            for &(lu, edge_cost) in &rev_adj[lv] {
                let nd = d + edge_cost;
                if nd + 1e-5 < dist[lu] {
                    dist[lu] = nd;
                    next_node[lu] = v_global;
                    heap.push(Reverse((nd.to_bits(), lu)));
                }
            }
        }

        // 5. Precompute per-triangle steering vectors, Clearance Field wall repulsion, and Off-Mesh portals.
        let mut tri_flow: HashMap<u32, TriFlow> = HashMap::with_capacity(local_tris.len());
        // Sentinel entry for `goal_tri` so `sample_for_tri` always recognizes it.
        tri_flow.insert(
            goal_tri,
            TriFlow {
                dir_xz: [0.0, 0.0],
                base_cost: 0.0,
                anchor_pt: goal_pt,
                off_mesh_portal: None,
                off_mesh_land: goal_pt,
            },
        );

        for &ti in &local_tris {
            if ti == goal_tri {
                continue;
            }
            let t = &nav.tris[ti as usize];
            let centroid = tri_centroid(&t.v);

            let mut best_u = NONE;
            let mut best_lu = 0usize;
            let mut best_cost = f32::INFINITY;
            let mut node_costs = [f32::INFINITY; 3];
            let mut node_mids = [[0.0f32; 3]; 3];

            for (k, &n) in t.nodes.iter().enumerate() {
                node_mids[k] = nav.mid[n as usize];
                if let Some(&ln) = node_to_local.get(&n) {
                    let c = dist[ln];
                    node_costs[k] = c;
                    if c < best_cost {
                        best_cost = c;
                        best_u = n;
                        best_lu = ln;
                    }
                }
            }

            if !best_cost.is_finite() || best_u == NONE {
                continue;
            }

            let next_v = next_node[best_lu];
            let anchor_pt = nav.mid[best_u as usize];

            // ADR-0008 Off-Mesh Link priority: aim strictly at the exact Traversal Portal with zero wall-repulsion drift.
            let is_off_mesh = next_v != NONE
                && (nav.jump_edges.contains(&(best_u, next_v))
                    || nav.tele_edges.contains(&(best_u, next_v)));

            if is_off_mesh {
                let portal = nav
                    .portals
                    .get(&(best_u, next_v))
                    .copied()
                    .unwrap_or(anchor_pt);
                let land = nav.mid[next_v as usize];
                let dir_xz = dir_toward_xz(centroid, portal)
                    .or_else(|| dir_toward_xz(centroid, land))
                    .unwrap_or([0.0, 0.0]);
                tri_flow.insert(
                    ti,
                    TriFlow {
                        dir_xz,
                        base_cost: best_cost,
                        anchor_pt,
                        off_mesh_portal: Some(portal),
                        off_mesh_land: land,
                    },
                );
                continue;
            }

            // Normal triangle: smooth downhill potential gradient across the 3 edge midpoints,
            // validated against the direction toward `best_u` (or `next_v`).
            let to_best = dir_toward_xz(centroid, anchor_pt)
                .or_else(|| (next_v != NONE).then(|| dir_toward_xz(centroid, nav.mid[next_v as usize])).flatten())
                .unwrap_or([0.0, 0.0]);

            let mut dir_xz = if node_costs.iter().all(|c| c.is_finite()) {
                match tri_potential_gradient_xz(node_mids, node_costs) {
                    Some(grad_dir) if dot2(grad_dir, to_best) > 0.15 => grad_dir,
                    _ => to_best,
                }
            } else {
                to_best
            };

            // Clearance Field wall repulsion when clearance < 1.1 m.
            if let Some(wc) = clearance {
                let clr = sample_clearance(centroid, Some(wc));
                if clr.is_finite() && clr < WALL_REPEL_DIST {
                    let grad = wc
                        .gradient_xz([centroid[0], centroid[1] + 1.05, centroid[2]])
                        .or_else(|| wc.gradient_xz([centroid[0], centroid[1] + 1.55, centroid[2]]));
                    if let Some(g) = grad {
                        if let Some(g_dir) = normalize_xz(g) {
                            let w = ((WALL_REPEL_DIST - clr) / WALL_REPEL_DIST).clamp(0.0, 1.0)
                                * WALL_REPEL_WEIGHT;
                            let blended = [dir_xz[0] + g_dir[0] * w, dir_xz[1] + g_dir[1] * w];
                            if let Some(norm) = normalize_xz(blended) {
                                dir_xz = norm;
                            }
                        }
                    }
                }
            }

            tri_flow.insert(
                ti,
                TriFlow {
                    dir_xz,
                    base_cost: best_cost,
                    anchor_pt,
                    off_mesh_portal: None,
                    off_mesh_land: [0.0; 3],
                },
            );
        }

        Self {
            goal_tri,
            goal_pt,
            bounds,
            reached_nodes,
            tri_flow,
        }
    }

    /// O(1) lookup: locates `pos`'s triangle via `nav.locate` and returns its [`FlowSample`].
    pub fn sample(&self, nav: &Nav, pos: [f32; 3]) -> Option<FlowSample> {
        let tri = nav.locate(pos)?;
        self.sample_for_tri(tri, pos)
    }

    /// Pure O(1) lookup when the caller already knows `tri`.
    pub fn sample_for_tri(&self, tri: u32, pos: [f32; 3]) -> Option<FlowSample> {
        let entry = self.tri_flow.get(&tri)?;
        if tri == self.goal_tri {
            return Some(FlowSample {
                dir_xz: dir_toward_xz(pos, self.goal_pt).unwrap_or([0.0, 0.0]),
                cost_to_go: d3(pos, self.goal_pt),
                off_mesh_portal: None,
            });
        }
        let cost_to_go = entry.base_cost + d3(pos, entry.anchor_pt);
        if let Some(portal) = entry.off_mesh_portal {
            let dir_xz = if (pos[0] - portal[0]).hypot(pos[2] - portal[2]) >= 0.15 {
                dir_toward_xz(pos, portal).unwrap_or(entry.dir_xz)
            } else {
                dir_toward_xz(pos, entry.off_mesh_land).unwrap_or(entry.dir_xz)
            };
            return Some(FlowSample {
                dir_xz,
                cost_to_go,
                off_mesh_portal: Some(portal),
            });
        }
        Some(FlowSample {
            dir_xz: entry.dir_xz,
            cost_to_go,
            off_mesh_portal: None,
        })
    }

    /// Returns `true` if `pos` lies inside this flow field's bounded region.
    pub fn covers(&self, pos: [f32; 3]) -> bool {
        self.reached_nodes > 0 && self.bounds.contains(pos)
    }

    /// Target 3D point this field integrates toward.
    pub fn goal_pt(&self) -> [f32; 3] {
        self.goal_pt
    }

    /// Number of reachable `Nav` graph nodes covered by this field.
    pub fn node_count(&self) -> usize {
        self.reached_nodes
    }
}

fn tri_centroid(v: &[[f32; 3]; 3]) -> [f32; 3] {
    [
        (v[0][0] + v[1][0] + v[2][0]) / 3.0,
        (v[0][1] + v[1][1] + v[2][1]) / 3.0,
        (v[0][2] + v[1][2] + v[2][2]) / 3.0,
    ]
}

fn normalize_xz(v: [f32; 2]) -> Option<[f32; 2]> {
    let len = v[0].hypot(v[1]);
    (len > 1e-4).then(|| [v[0] / len, v[1] / len])
}

fn dir_toward_xz(from: [f32; 3], to: [f32; 3]) -> Option<[f32; 2]> {
    normalize_xz([to[0] - from[0], to[2] - from[2]])
}

fn dot2(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

/// Computes the unit downhill XZ gradient `-\nabla \phi` of the linear potential
/// defined by scalar costs `c` at the 3 edge-midpoint positions `m`.
fn tri_potential_gradient_xz(m: [[f32; 3]; 3], c: [f32; 3]) -> Option<[f32; 2]> {
    let dx1 = m[1][0] - m[0][0];
    let dz1 = m[1][2] - m[0][2];
    let dx2 = m[2][0] - m[0][0];
    let dz2 = m[2][2] - m[0][2];
    let det = dx1 * dz2 - dx2 * dz1;
    if det.abs() < 1e-5 {
        return None;
    }
    let dc1 = c[1] - c[0];
    let dc2 = c[2] - c[0];
    let df_dx = (dc1 * dz2 - dc2 * dz1) / det;
    let df_dz = (dx1 * dc2 - dx2 * dc1) / det;
    normalize_xz([-df_dx, -df_dz])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::navmesh::{LinkBox, LinkKind, RawMesh};
    use crate::physx::{ClearanceField, Geometry};
    use crate::TilePlacement;
    use std::sync::Arc;
    use std::time::Instant;

    /// Builds a flat `w × h` meter grid mesh (2 triangles per 1×1 m cell).
    fn room(x0: f32, z0: f32, w: usize, h: usize) -> RawMesh {
        let mut verts = Vec::with_capacity((w + 1) * (h + 1));
        for z in 0..=h {
            for x in 0..=w {
                verts.push([x0 + x as f32, 0.0, z0 + z as f32]);
            }
        }
        let idx = |x: usize, z: usize| -> u16 { (z * (w + 1) + x) as u16 };
        let mut owners: HashMap<(u16, u16), Vec<u16>> = HashMap::new();
        let mut poly = 0u16;
        for z in 0..h {
            for x in 0..w {
                let tris = [
                    [idx(x, z), idx(x + 1, z), idx(x + 1, z + 1)],
                    [idx(x, z), idx(x + 1, z + 1), idx(x, z + 1)],
                ];
                for t in tris {
                    for k in 0..3 {
                        let (a, b) = (t[k], t[(k + 1) % 3]);
                        owners.entry((a.min(b), a.max(b))).or_default().push(poly);
                    }
                    poly += 1;
                }
            }
        }
        let edges = owners
            .into_iter()
            .map(|((a, b), o)| [a, b, o[0], *o.get(1).unwrap_or(&0xFFFF)])
            .collect();
        RawMesh { verts, edges }
    }

    fn lift(mut m: RawMesh, dy: f32) -> RawMesh {
        for v in &mut m.verts {
            v[1] += dy;
        }
        m
    }

    fn wall_z(z: f32, x0: f32, x1: f32) -> Vec<[[f32; 3]; 3]> {
        vec![
            [[x0, 0.0, z], [x1, 0.0, z], [x1, 3.0, z]],
            [[x0, 0.0, z], [x1, 3.0, z], [x0, 3.0, z]],
        ]
    }

    fn identity_tile(id: &str, lo: [f32; 3], hi: [f32; 3]) -> TilePlacement {
        let m = [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ];
        TilePlacement {
            tile_id: id.into(),
            matrix: m,
            inv_matrix: m,
            world_lo: lo,
            world_hi: hi,
            verts_n: 0,
            edges_n: 0,
        }
    }

    #[test]
    fn open_room_and_l_corridor_decrease_cost_and_steer_around_corner() {
        // 1. Open room: following `sample().dir_xz` decreases `cost_to_go` monotonically to goal.
        let nav_open = Nav::build(&[room(0.0, 0.0, 10, 10)]);
        let goal = [9.2, 0.0, 9.2];
        let goal_tri = nav_open.locate(goal).unwrap();
        let ff = LocalFlowField::build(&nav_open, goal_tri, goal, None, 20.0, None, &[], 0.0);
        assert!(ff.node_count() > 50);
        assert!(ff.covers([1.0, 0.0, 1.0]));
        assert_eq!(ff.goal_pt(), goal);

        let mut pos = [0.8, 0.0, 0.8];
        let mut prev_cost = ff.sample(&nav_open, pos).unwrap().cost_to_go;
        for _ in 0..40 {
            let s = ff.sample(&nav_open, pos).expect("sample in open room");
            assert!(s.off_mesh_portal.is_none());
            if d3(pos, goal) < 0.6 {
                break;
            }
            pos[0] += s.dir_xz[0] * 0.45;
            pos[2] += s.dir_xz[1] * 0.45;
            let next_cost = ff.sample(&nav_open, pos).unwrap().cost_to_go;
            assert!(
                next_cost <= prev_cost + 0.15,
                "cost_to_go must decrease along open room flow: {prev_cost:.2} -> {next_cost:.2} at {pos:?}"
            );
            prev_cost = next_cost;
        }
        assert!(
            d3(pos, goal) < 1.0,
            "following open room flow must reach goal, ended at {pos:?}"
        );

        // 2. L-corridor: horizontal arm x∈[0,10], z∈[0,3], vertical arm x∈[7,10], z∈[3,12].
        let nav_l = Nav::build(&[room(0.0, 0.0, 10, 3), room(7.0, 3.0, 3, 9)]);
        let goal_l = [8.5, 0.0, 11.2];
        let goal_tri_l = nav_l.locate(goal_l).unwrap();
        let ff_l = LocalFlowField::build(
            &nav_l,
            goal_tri_l,
            goal_l,
            Some(([0.0, -1.0, 0.0], [10.0, 2.0, 12.0])),
            25.0,
            None,
            &[],
            0.0,
        );

        // In the horizontal arm (x=2.5, z=1.5), flow must head +X along the corridor, not +Z into the wall.
        let s_arm = ff_l.sample(&nav_l, [2.5, 0.0, 1.5]).unwrap();
        assert!(
            s_arm.dir_xz[0] > 0.7,
            "horizontal arm must steer +X along corridor, got {:?}",
            s_arm.dir_xz
        );

        // Roll out through the L-corner to the goal and verify monotonic progress.
        let mut p = [1.0, 0.0, 1.5];
        let mut last_c = ff_l.sample(&nav_l, p).unwrap().cost_to_go;
        for _ in 0..70 {
            let s = ff_l.sample(&nav_l, p).expect("sample in L-corridor");
            if d3(p, goal_l) < 0.7 {
                break;
            }
            p[0] += s.dir_xz[0] * 0.4;
            p[2] += s.dir_xz[1] * 0.4;
            // Must stay inside the L-corridor footprint (never cut into the blocked inner quadrant x<6.8, z>3.2).
            assert!(
                !(p[0] < 6.6 && p[2] > 3.3),
                "L-corridor flow cut into inner wall at {p:?}"
            );
            let c = ff_l.sample(&nav_l, p).unwrap().cost_to_go;
            assert!(
                c <= last_c + 0.35,
                "L-corridor cost should decrease: {last_c:.2} -> {c:.2} at {p:?}"
            );
            last_c = c;
        }
        assert!(
            d3(p, goal_l) < 1.0,
            "L-corridor flow must reach goal around corner, ended at {p:?}"
        );
    }

    #[test]
    fn wall_repulsion_nudges_steering_away_from_wall_toward_corridor_center() {
        // Straight 12×4 m corridor along +X with PhysX walls at z=0 and z=4.
        let nav = Nav::build(&[room(0.0, 0.0, 12, 4)]);
        let mut wall_tris = Vec::new();
        wall_tris.extend(wall_z(0.0, 0.0, 12.0));
        wall_tris.extend(wall_z(4.0, 0.0, 12.0));
        let geom = Geometry::from_tris(wall_tris);
        let tp = identity_tile("corridor", [-1.0, -1.0, -1.0], [13.0, 4.0, 5.0]);
        let mut floor_pts = Vec::new();
        for x in 1..=11 {
            for z in [0.5f32, 1.5, 2.5, 3.5] {
                floor_pts.push([x as f32, 0.0, z]);
            }
        }
        let cf = Arc::new(ClearanceField::build_for_tile(&tp, &floor_pts, &geom));
        let wc = WorldClearance {
            tiles: vec![(tp, cf)],
        };

        let goal = [11.2, 0.0, 2.0];
        let goal_tri = nav.locate(goal).unwrap();
        let ff_plain = LocalFlowField::build(&nav, goal_tri, goal, None, 20.0, None, &[], 0.0);
        let ff_clear = LocalFlowField::build(&nav, goal_tri, goal, None, 20.0, Some(&wc), &[], 0.0);

        // Near the z=0 wall (z=0.35), repulsion must push dir_xz[1] more strongly toward +Z (center z=2).
        let near_bottom = [5.3, 0.0, 0.35];
        let s_plain_bot = ff_plain.sample(&nav, near_bottom).unwrap();
        let s_clear_bot = ff_clear.sample(&nav, near_bottom).unwrap();
        assert!(
            s_clear_bot.dir_xz[1] > s_plain_bot.dir_xz[1] + 0.08,
            "near z=0 wall, clearance repulsion must nudge +Z: plain={:?}, clear={:?}",
            s_plain_bot.dir_xz,
            s_clear_bot.dir_xz
        );

        // Near the z=4 wall (z=3.65), repulsion must push dir_xz[1] more strongly toward -Z (center z=2).
        let near_top = [5.3, 0.0, 3.65];
        let s_plain_top = ff_plain.sample(&nav, near_top).unwrap();
        let s_clear_top = ff_clear.sample(&nav, near_top).unwrap();
        assert!(
            s_clear_top.dir_xz[1] < s_plain_top.dir_xz[1] - 0.08,
            "near z=4 wall, clearance repulsion must nudge -Z: plain={:?}, clear={:?}",
            s_plain_top.dir_xz,
            s_clear_top.dir_xz
        );
    }

    #[test]
    fn off_mesh_link_handoff_returns_traversal_portal_without_drift() {
        // Upper platform at y=5 connected to lower platform at y=0 via a JumpDown Off-Mesh Link.
        let down = LinkBox {
            kind: LinkKind::JumpDown,
            lo: [0.5, 0.0, 3.0],
            hi: [3.5, 6.0, 7.5],
        };
        let floors = [lift(room(0.0, 0.0, 4, 4), 5.0), room(0.0, 7.0, 4, 4)];
        let nav = Nav::build_linked(&floors, &[down]);
        assert!(!nav.jump_edges.is_empty(), "expected JumpDown off-mesh edges");

        // Place a side wall right next to the upper platform to prove wall repulsion does NOT pull off the portal.
        let side_wall = Geometry::from_tris(vec![
            [[0.0, 4.5, 0.0], [0.0, 4.5, 5.0], [0.0, 8.0, 5.0]],
            [[0.0, 4.5, 0.0], [0.0, 8.0, 5.0], [0.0, 8.0, 0.0]],
        ]);
        let tp = identity_tile("upper", [-1.0, 4.0, -1.0], [5.0, 8.5, 5.0]);
        let mut floor_pts = Vec::new();
        for x in 0..=4 {
            for z in 0..=4 {
                floor_pts.push([x as f32, 5.0, z as f32]);
            }
        }
        let cf = Arc::new(ClearanceField::build_for_tile(&tp, &floor_pts, &side_wall));
        let wc = WorldClearance {
            tiles: vec![(tp, cf)],
        };

        let goal = [2.0, 0.0, 9.5];
        let goal_tri = nav.locate(goal).unwrap();
        let ff = LocalFlowField::build(&nav, goal_tri, goal, None, 25.0, Some(&wc), &[], 0.0);

        // Find a takeoff triangle whose best descending edge is an Off-Mesh Link.
        let mut found_portal_sample = None;
        for (ti, t) in nav.tris.iter().enumerate() {
            let c = tri_centroid(&t.v);
            if c[1] > 4.0 {
                if let Some(s) = ff.sample_for_tri(ti as u32, c) {
                    if let Some(portal) = s.off_mesh_portal {
                        found_portal_sample = Some((c, s, portal));
                        break;
                    }
                }
            }
        }

        let (c, sample, portal) =
            found_portal_sample.expect("takeoff triangle near JumpDown must report off_mesh_portal");
        let expected_dir = dir_toward_xz(c, portal).unwrap();
        let align = dot2(sample.dir_xz, expected_dir);
        assert!(
            align > 0.99,
            "off-mesh sample must aim strictly at Traversal Portal {portal:?}: got {:?}, expected {expected_dir:?}",
            sample.dir_xz
        );
    }

    #[test]
    fn avoid_respawn_pit_zone_routes_flow_around_radius() {
        // 12×10 m open room with an avoid / Respawn Pit zone centered at (6, 0, 5), radius 2.2 m.
        let nav = Nav::build(&[room(0.0, 0.0, 12, 10)]);
        let goal = [11.2, 0.0, 5.0];
        let goal_tri = nav.locate(goal).unwrap();
        let pit = [6.0, 0.0, 5.0];
        let avoid_r = 2.2;
        let ff = LocalFlowField::build(&nav, goal_tri, goal, None, 25.0, None, &[pit], avoid_r);

        // Roll out from (1.0, 0.0, 5.0) to goal and verify the path skirts outside the pit center.
        let mut p = [1.0, 0.0, 5.0];
        let mut min_pit_dist = f32::INFINITY;
        for _ in 0..80 {
            let s = ff.sample(&nav, p).expect("sample in room with pit");
            if d3(p, goal) < 0.7 {
                break;
            }
            p[0] += s.dir_xz[0] * 0.35;
            p[2] += s.dir_xz[1] * 0.35;
            min_pit_dist = min_pit_dist.min((p[0] - pit[0]).hypot(p[2] - pit[2]));
        }
        assert!(
            d3(p, goal) < 1.0,
            "flow around Respawn Pit must still reach goal, ended at {p:?}"
        );
        assert!(
            min_pit_dist >= avoid_r - 0.5,
            "flow must route cleanly around avoid radius {avoid_r}, min_dist={min_pit_dist:.2}"
        );
    }

    #[test]
    fn rebuild_speed_over_200_triangle_room_is_under_2ms() {
        // 10×10 grid = 200 triangles.
        let nav = Nav::build(&[room(0.0, 0.0, 10, 10)]);
        assert_eq!(nav.triangles(), 200);
        let goal = [9.5, 0.0, 9.5];
        let goal_tri = nav.locate(goal).unwrap();
        let tile_box = Some(([0.0, -1.0, 0.0], [10.0, 2.0, 10.0]));

        // Warm up once, then measure median of 5 rebuilds.
        let _warm = LocalFlowField::build(&nav, goal_tri, goal, tile_box, 15.0, None, &[], 0.0);
        let mut times_us = Vec::with_capacity(5);
        for _ in 0..5 {
            let t0 = Instant::now();
            let ff = LocalFlowField::build(&nav, goal_tri, goal, tile_box, 15.0, None, &[], 0.0);
            let dt = t0.elapsed().as_micros();
            assert!(ff.node_count() >= 200);
            times_us.push(dt);
        }
        times_us.sort_unstable();
        let median_us = times_us[times_us.len() / 2];
        assert!(
            median_us < 2_000,
            "200-triangle LocalFlowField rebuild must be < 2 ms, median was {median_us} us (all={times_us:?})"
        );
    }
}

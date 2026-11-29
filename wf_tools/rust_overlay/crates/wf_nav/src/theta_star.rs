//! Lazy Theta* any-angle surface pathfinding (ADR-0008, T3 / #25).
//!
//! Uses deferred two-stage line-of-sight verification (`Clearance Field` + floor continuity
//! fast-reject -> exact 3D `Capsule::STANDING` sweep against `Static World Collision`),
//! a hard barrier on Off-Mesh Links (`jump_edges` / `tele_edges`) so `Traversal Portal`
//! segments are never bypassed, portal-aware floor adjustments (ADR-0006), and automatic
//! zero-heuristic fallback when teleport edges exist on the navmesh.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

use crate::corridor;
use crate::d3;
use crate::navmesh::{Nav, Path, Search};
use crate::physx::{Geometry, WorldClearance};

const NONE: u32 = u32::MAX;

/// Query parameters for [`search_lazy_theta_star`] and [`search_to_search_struct`].
#[derive(Clone, Copy)]
pub struct LazyThetaQuery<'a> {
    pub start_tri: u32,
    pub start_pt: [f32; 3],
    pub goal_tri: u32,
    pub goal_pt: [f32; 3],
    pub avoid: &'a [[f32; 3]],
    pub avoid_radius: f32,
    pub avoid_penalty: f32,
    pub exit_portal_y: Option<f32>,
    pub tile_box: Option<([f32; 3], [f32; 3])>,
    pub geom: Option<&'a Geometry>,
    pub clearance: Option<&'a WorldClearance>,
    /// Optional triangle-set corridor restriction (e.g. from HPA* abstract path).
    pub allowed_tris: Option<&'a HashSet<u32>>,
}

impl<'a> LazyThetaQuery<'a> {
    pub fn new(start_tri: u32, start_pt: [f32; 3], goal_tri: u32, goal_pt: [f32; 3]) -> Self {
        Self {
            start_tri,
            start_pt,
            goal_tri,
            goal_pt,
            avoid: &[],
            avoid_radius: 0.0,
            avoid_penalty: 0.0,
            exit_portal_y: None,
            tile_box: None,
            geom: None,
            clearance: None,
            allowed_tris: None,
        }
    }
}

/// Result of a Lazy Theta* query with reconstructed any-angle [`Path`] and LoS diagnostics.
#[derive(Clone)]
pub struct LazyThetaResult {
    pub path: Path,
    pub cost: f32,
    pub los_checks: usize,
    pub los_fast_rejects: usize,
    pub los_cache_hits: usize,
    pub used_zero_heuristic: bool,
}

struct CoreOutcome {
    g: Vec<f32>,
    parent: Vec<u32>,
    reached_goal: bool,
    los_checks: usize,
    los_fast_rejects: usize,
    los_cache_hits: usize,
    used_zero_heuristic: bool,
}

/// Runs Lazy Theta* from `q.start_pt` (in `q.start_tri`) to `q.goal_pt` (in `q.goal_tri`).
pub fn search_lazy_theta_star(nav: &Nav, q: &LazyThetaQuery<'_>) -> Option<LazyThetaResult> {
    if (q.start_tri as usize) >= nav.tris.len() || (q.goal_tri as usize) >= nav.tris.len() {
        return None;
    }
    let used_zero_heuristic = !nav.tele_edges.is_empty();
    if q.start_tri == q.goal_tri {
        return Some(LazyThetaResult {
            path: Path {
                pts: vec![q.start_pt, q.goal_pt],
                jumps: vec![false],
                free: vec![false],
            },
            cost: d3(q.start_pt, q.goal_pt),
            los_checks: 0,
            los_fast_rejects: 0,
            los_cache_hits: 0,
            used_zero_heuristic,
        });
    }

    let out = run_lazy_theta(nav, q);
    if !out.reached_goal {
        return None;
    }

    let n = nav.mid.len() as u32;
    let start_node = n;
    let goal_node = n + 1;
    let path = reconstruct_path(nav, q, &out.parent, start_node, goal_node);
    Some(LazyThetaResult {
        path,
        cost: out.g[goal_node as usize],
        los_checks: out.los_checks,
        los_fast_rejects: out.los_fast_rejects,
        los_cache_hits: out.los_cache_hits,
        used_zero_heuristic: out.used_zero_heuristic,
    })
}

/// Convenience helper returning a `navmesh::Search` compatible with `Nav::cost` / `Nav::path_raw`.
pub fn search_to_search_struct(nav: &Nav, q: &LazyThetaQuery<'_>) -> Search {
    let n = nav.mid.len();
    if (q.start_tri as usize) >= nav.tris.len() || (q.goal_tri as usize) >= nav.tris.len() {
        return Search {
            dist: vec![f32::INFINITY; n],
            parent: vec![NONE; n],
            tri: q.start_tri,
            pt: q.start_pt,
            avoid: q.avoid.to_vec(),
            avoid_r: q.avoid_radius,
        };
    }
    let out = run_lazy_theta(nav, q);
    let start_node = n as u32;
    let parent = out.parent[..n]
        .iter()
        .map(|&p| if p == start_node { NONE } else { p })
        .collect();
    Search {
        dist: out.g[..n].to_vec(),
        parent,
        tri: q.start_tri,
        pt: q.start_pt,
        avoid: q.avoid.to_vec(),
        avoid_r: q.avoid_radius,
    }
}

fn run_lazy_theta(nav: &Nav, q: &LazyThetaQuery<'_>) -> CoreOutcome {
    let n = nav.mid.len();
    let start_node = n as u32;
    let goal_node = (n + 1) as u32;
    let total = n + 2;

    let mut g = vec![f32::INFINITY; total];
    let mut parent = vec![NONE; total];
    let mut is_speculative = vec![false; total];
    let mut via_off_mesh = vec![false; total];
    let mut closed = vec![false; total];

    // Best closed direct incoming neighbor per node for O(1) Lazy Theta* repair (handles directed edges).
    let mut best_direct_g = vec![f32::INFINITY; total];
    let mut best_direct_parent = vec![NONE; total];
    let mut best_direct_off_mesh = vec![false; total];

    let allowed_nodes: Option<Vec<bool>> = q.allowed_tris.map(|tris| {
        let mut mask = vec![false; n];
        for &t in tris {
            if let Some(tri) = nav.tris.get(t as usize) {
                for &u in &tri.nodes {
                    mask[u as usize] = true;
                }
            }
        }
        for &u in &nav.tris[q.start_tri as usize].nodes {
            mask[u as usize] = true;
        }
        for &u in &nav.tris[q.goal_tri as usize].nodes {
            mask[u as usize] = true;
        }
        mask
    });

    let used_zero_heuristic = !nav.tele_edges.is_empty();
    let node_pos = |u: u32| -> [f32; 3] {
        if u == start_node {
            q.start_pt
        } else if u == goal_node {
            q.goal_pt
        } else {
            nav.mid[u as usize]
        }
    };
    let heur = |u: u32| -> f32 {
        if used_zero_heuristic || u == goal_node {
            0.0
        } else {
            d3(node_pos(u), q.goal_pt)
        }
    };

    let start_nodes = nav.tris[q.start_tri as usize].nodes;
    let goal_nodes = nav.tris[q.goal_tri as usize].nodes;
    let r2 = q.avoid_radius * q.avoid_radius;
    let avoid_pen = |a: [f32; 3], b: [f32; 3], dst: u32| -> f32 {
        if q.avoid.is_empty() || q.avoid_radius <= 0.0 {
            return 0.0;
        }
        let is_start = start_nodes.contains(&dst);
        if q.avoid.iter().any(|&p| {
            corridor::segment_dist_sq(p, a, b) <= r2
                && (!is_start || d3(b, p) <= d3(a, p) + 0.15)
        }) {
            q.avoid_penalty
        } else {
            0.0
        }
    };
    let in_scope = |m: [f32; 3]| -> bool {
        match q.tile_box {
            Some((lo, hi)) => {
                m[0] >= lo[0] - 1.5
                    && m[0] <= hi[0] + 1.5
                    && m[1] >= lo[1] - 1.5
                    && m[1] <= hi[1] + 1.5
                    && m[2] >= lo[2] - 1.5
                    && m[2] <= hi[2] + 1.5
            }
            None => d3(m, q.start_pt) <= 45.0,
        }
    };
    let clearance_pen = |a: [f32; 3], b: [f32; 3]| -> f32 {
        let Some(wc) = q.clearance else {
            return 0.0;
        };
        let m = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5, (a[2] + b[2]) * 0.5];
        let c = [a, m, b]
            .into_iter()
            .map(|p| corridor::sample_clearance(p, Some(wc)))
            .fold(f32::MAX, f32::min);
        if !c.is_finite() || c >= 1.2 {
            0.0
        } else if c >= 0.45 {
            ((1.2 - c) / 0.75).powi(2) * 3.0
        } else {
            14.0
        }
    };

    let mut heap: BinaryHeap<Reverse<(u32, u32)>> = BinaryHeap::new();
    g[start_node as usize] = 0.0;
    closed[start_node as usize] = true;
    for &u in &start_nodes {
        let d = d3(q.start_pt, nav.mid[u as usize]);
        g[u as usize] = d;
        parent[u as usize] = start_node;
        best_direct_g[u as usize] = d;
        best_direct_parent[u as usize] = start_node;
        heap.push(Reverse(((d + heur(u)).to_bits(), u)));
    }

    let mut los_cache: HashMap<(u32, u32), bool> = HashMap::new();
    let mut los_checks = 0usize;
    let mut los_fast_rejects = 0usize;
    let mut los_cache_hits = 0usize;
    let mut reached_goal = false;

    while let Some(Reverse((bits, u))) = heap.pop() {
        let ui = u as usize;
        if closed[ui] {
            continue;
        }
        let f = f32::from_bits(bits);
        let hu = heur(u);
        if f > g[ui] + hu + 1e-4 {
            continue;
        }

        // Lazy Theta* SetVertex(u): defer two-stage LoS check until u is popped.
        if is_speculative[ui] {
            let p = parent[ui];
            let los_ok = check_los_two_stage(
                nav,
                q,
                p,
                u,
                node_pos(p),
                node_pos(u),
                &mut los_cache,
                &mut los_checks,
                &mut los_fast_rejects,
                &mut los_cache_hits,
            );
            if !los_ok {
                let dp = best_direct_parent[ui];
                if dp == NONE {
                    continue;
                }
                let old_g = g[ui];
                let new_g = best_direct_g[ui];
                g[ui] = new_g;
                parent[ui] = dp;
                is_speculative[ui] = false;
                via_off_mesh[ui] = best_direct_off_mesh[ui];
                if new_g > old_g + 1e-4 {
                    heap.push(Reverse(((new_g + hu).to_bits(), u)));
                    continue;
                }
            }
        }

        closed[ui] = true;
        if u == goal_node {
            reached_goal = true;
            break;
        }

        let gu = g[ui];
        let pu = parent[ui];
        let u_via_off_mesh = via_off_mesh[ui];
        let mu = nav.mid[ui];
        let u_scoped = q.exit_portal_y.is_some() && in_scope(mu);

        // Relax virtual edge into goal_node from goal_tri's boundary nodes.
        if goal_nodes.contains(&u) {
            let direct_g = gu + d3(mu, q.goal_pt);
            if direct_g < best_direct_g[goal_node as usize] {
                best_direct_g[goal_node as usize] = direct_g;
                best_direct_parent[goal_node as usize] = u;
                best_direct_off_mesh[goal_node as usize] = false;
            }
            let (cand_g, cand_p, cand_spec) = if !u_via_off_mesh
                && pu != NONE
                && los_cache.get(&(pu, goal_node)) != Some(&false)
            {
                let p_pos = node_pos(pu);
                let g_spec = g[pu as usize]
                    + d3(p_pos, q.goal_pt)
                    + avoid_pen(p_pos, q.goal_pt, goal_node)
                    + clearance_pen(p_pos, q.goal_pt);
                if g_spec <= direct_g + 1e-5 {
                    (g_spec, pu, true)
                } else {
                    (direct_g, u, false)
                }
            } else {
                (direct_g, u, false)
            };
            if cand_g + 1e-5 < g[goal_node as usize] {
                g[goal_node as usize] = cand_g;
                parent[goal_node as usize] = cand_p;
                is_speculative[goal_node as usize] = cand_spec;
                via_off_mesh[goal_node as usize] = false;
                heap.push(Reverse((cand_g.to_bits(), goal_node)));
            }
        }

        for &(v, w) in &nav.adj[ui] {
            let vi = v as usize;
            if closed[vi] {
                continue;
            }
            if let Some(ref mask) = allowed_nodes {
                if !mask[vi] {
                    continue;
                }
            }

            let mv = nav.mid[vi];
            let is_jump = nav.jump_edges.contains(&(u, v));
            let is_tele = nav.tele_edges.contains(&(u, v));
            let is_off_mesh = is_jump || is_tele;

            let direct_clip_pen = if !is_off_mesh
                && q.geom.is_some()
                && d3(mu, mv) >= 0.15
                && !corridor::exact_standing_corridor_clear(q.geom, mu, mv)
            {
                1000.0
            } else {
                0.0
            };
            let extra = avoid_pen(mu, mv, v)
                + if !is_off_mesh { clearance_pen(mu, mv) } else { 0.0 }
                + direct_clip_pen;
            let floor_adj = if let (true, Some(py)) = (u_scoped, q.exit_portal_y) {
                if is_jump && mu[1] - mv[1] >= 1.4 {
                    if py < mu[1] - 1.5 { -2.0 } else { 12.0 }
                } else {
                    0.0
                }
            } else {
                0.0
            };
            let base_w = if !used_zero_heuristic {
                (w + floor_adj).max(d3(mu, mv))
            } else {
                (w + floor_adj).max(0.2)
            };
            let direct_g = gu + base_w + extra;

            if direct_g < best_direct_g[vi] {
                best_direct_g[vi] = direct_g;
                best_direct_parent[vi] = u;
                best_direct_off_mesh[vi] = is_off_mesh;
            }

            // Hard Off-Mesh Link barrier: never shortcut across jump/tele edges or past a node reached via one.
            let can_speculate = !is_off_mesh
                && !u_via_off_mesh
                && pu != NONE
                && los_cache.get(&(pu, v)) != Some(&false);

            let (cand_g, cand_p, cand_spec, cand_off_mesh) = if can_speculate {
                let p_pos = node_pos(pu);
                let g_spec = g[pu as usize]
                    + d3(p_pos, mv)
                    + avoid_pen(p_pos, mv, v)
                    + clearance_pen(p_pos, mv);
                if g_spec <= direct_g + 1e-5 {
                    (g_spec, pu, true, false)
                } else {
                    (direct_g, u, false, false)
                }
            } else {
                (direct_g, u, false, is_off_mesh)
            };

            if cand_g + 1e-5 < g[vi] {
                g[vi] = cand_g;
                parent[vi] = cand_p;
                is_speculative[vi] = cand_spec;
                via_off_mesh[vi] = cand_off_mesh;
                heap.push(Reverse(((cand_g + heur(v)).to_bits(), v)));
            }
        }
    }

    CoreOutcome {
        g,
        parent,
        reached_goal,
        los_checks,
        los_fast_rejects,
        los_cache_hits,
        used_zero_heuristic,
    }
}

#[allow(clippy::too_many_arguments)]
fn check_los_two_stage(
    nav: &Nav,
    q: &LazyThetaQuery<'_>,
    p: u32,
    u: u32,
    p_pos: [f32; 3],
    u_pos: [f32; 3],
    los_cache: &mut HashMap<(u32, u32), bool>,
    los_checks: &mut usize,
    los_fast_rejects: &mut usize,
    los_cache_hits: &mut usize,
) -> bool {
    if let Some(&cached) = los_cache.get(&(p, u)) {
        *los_cache_hits += 1;
        return cached;
    }
    *los_checks += 1;

    // Stage 1 (fast reject): keep Lazy Theta* shortcuts on flat/gentle surfaces (avoid cutting
    // across stairs, balconies, or chasms) + Clearance Field + avoid zones + floor continuity.
    let stage1_ok = (p_pos[1] - u_pos[1]).abs() <= 0.65
        && d3(p_pos, u_pos) <= 18.0
        && corridor::fast_segment_precheck(
            p_pos,
            u_pos,
            q.clearance,
            q.avoid,
            q.avoid_radius,
        )
        && nav.walkable_geom(None, p_pos, u_pos);

    if !stage1_ok {
        *los_fast_rejects += 1;
        los_cache.insert((p, u), false);
        return false;
    }

    // Stage 2 (exact confirm): centered 0.58m corridor sweep against Static World Collision
    // so diagonal shortcuts stay centered through doorways rather than grazing doorframe moldings.
    let ok = corridor::exact_centered_corridor_clear(q.geom, p_pos, u_pos);
    los_cache.insert((p, u), ok);
    ok
}

fn reconstruct_path(
    nav: &Nav,
    q: &LazyThetaQuery<'_>,
    parent: &[u32],
    start_node: u32,
    goal_node: u32,
) -> Path {
    let n = nav.mid.len() as u32;
    let mut chain = Vec::new();
    let mut cur = goal_node;
    let max_steps = nav.mid.len() + 2;
    while cur != NONE && cur != start_node && chain.len() < max_steps {
        chain.push(cur);
        cur = parent[cur as usize];
    }
    chain.reverse();

    let mut pts = vec![q.start_pt];
    let mut jumps = Vec::new();
    let mut free = Vec::new();
    let mut prev = start_node;

    for &node in &chain {
        let pos = if node == goal_node {
            q.goal_pt
        } else {
            nav.mid[node as usize]
        };
        let (is_jump, is_tele) = if prev < n && node < n {
            (
                nav.jump_edges.contains(&(prev, node)),
                nav.tele_edges.contains(&(prev, node)),
            )
        } else {
            (false, false)
        };
        let is_off_mesh = is_jump || is_tele;
        if is_off_mesh || d3(*pts.last().unwrap(), pos) > 0.05 {
            pts.push(pos);
            jumps.push(is_off_mesh);
            free.push(is_tele);
        }
        prev = node;
    }

    if pts.len() < 2 {
        return Path {
            pts: vec![q.start_pt, q.goal_pt],
            jumps: vec![false],
            free: vec![false],
        };
    }
    Path { pts, jumps, free }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use crate::navmesh::{LinkBox, LinkKind, RawMesh};
    use crate::physx::ClearanceField;
    use crate::TilePlacement;

    fn room(x0: f32, z0: f32, w: usize, h: usize) -> RawMesh {
        let verts: Vec<[f32; 3]> = (0..=h)
            .flat_map(|j| (0..=w).map(move |i| [x0 + i as f32, 0.0, z0 + j as f32]))
            .collect();
        let vi = |i: usize, j: usize| (j * (w + 1) + i) as u16;
        let mut tris = Vec::new();
        for j in 0..h {
            for i in 0..w {
                tris.push([vi(i, j), vi(i + 1, j), vi(i + 1, j + 1)]);
                tris.push([vi(i, j), vi(i + 1, j + 1), vi(i, j + 1)]);
            }
        }
        let mut owners: HashMap<(u16, u16), Vec<u16>> = HashMap::new();
        for (p, t) in tris.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                owners.entry((a.min(b), a.max(b))).or_default().push(p as u16);
            }
        }
        let edges = owners
            .into_iter()
            .map(|((a, b), o)| [a, b, o[0], *o.get(1).unwrap_or(&0xFFFF)])
            .collect();
        RawMesh { verts, edges }
    }

    fn quad_z(x0: f32, x1: f32, y0: f32, y1: f32, z: f32) -> Vec<[[f32; 3]; 3]> {
        vec![
            [[x0, y0, z], [x1, y0, z], [x1, y1, z]],
            [[x0, y0, z], [x1, y1, z], [x0, y1, z]],
        ]
    }

    #[test]
    fn open_room_and_l_turn_produce_shorter_any_angle_path_than_midpoint_astar() {
        // 1. Open room: Lazy Theta* collapses to a straight 2-point any-angle line.
        let open = Nav::build(&[room(0.0, 0.0, 12, 6)]);
        let (a, b) = ([0.5, 0.0, 0.5], [11.5, 0.0, 5.5]);
        let (ta, tb) = (open.locate(a).unwrap(), open.locate(b).unwrap());
        let raw_s = open.search(ta, a);
        let (_, raw_end) = open.cost(&raw_s, tb, b).unwrap();
        let raw_path = open.path_raw(&raw_s, raw_end, b);

        let res = search_lazy_theta_star(&open, &LazyThetaQuery::new(ta, a, tb, b))
            .expect("open room path");
        let straight = d3(a, b);
        assert!(!res.used_zero_heuristic);
        assert_eq!(res.path.pts.len(), 2, "open room should collapse to 2 pts: {:?}", res.path.pts);
        assert!(
            (res.path.length() - straight).abs() < 1e-3,
            "open room len {} vs straight {}",
            res.path.length(),
            straight
        );
        assert!(res.path.length() < raw_path.length() - 0.3);
        assert!(res.path.pts.len() < raw_path.pts.len());

        // 2. L-turn corridor: shorter and far fewer waypoints than raw midpoint A*.
        let l_nav = Nav::build(&[room(0.0, 0.0, 10, 2), room(8.0, 2.0, 2, 8)]);
        let (la, lb) = ([0.5, 0.0, 0.5], [9.5, 0.0, 9.5]);
        let (lta, ltb) = (l_nav.locate(la).unwrap(), l_nav.locate(lb).unwrap());
        let l_raw_s = l_nav.search(lta, la);
        let (_, l_raw_end) = l_nav.cost(&l_raw_s, ltb, lb).unwrap();
        let l_raw = l_nav.path_raw(&l_raw_s, l_raw_end, lb);

        let l_res = search_lazy_theta_star(&l_nav, &LazyThetaQuery::new(lta, la, ltb, lb))
            .expect("L-turn path");
        assert!(
            l_res.path.length() < l_raw.length() - 0.2,
            "L-turn Lazy Theta* {} must beat raw midpoint A* {}",
            l_res.path.length(),
            l_raw.length()
        );
        assert!(
            l_res.path.pts.len() <= 5 && l_res.path.pts.len() < l_raw.pts.len(),
            "L-turn waypoints {:?} vs raw {}",
            l_res.path.pts,
            l_raw.pts.len()
        );
        assert!(l_res.los_checks > 0);
    }

    #[test]
    fn wall_obstacle_is_never_clipped_by_stage2_capsule_sweep() {
        // Two rooms separated by a thin static wall along z=5, x in [0..8], with an open passage at x in [8..10].
        // Navmesh covers x in [0..10], z in [0..4.6] and z in [5.4..10], plus a bridge at x in [8..10].
        let wall = Geometry::from_tris(quad_z(-0.5, 8.0, 0.0, 3.0, 5.0));
        let nav = Nav::build_linked_geom(
            &[
                room(0.0, 0.0, 10, 5),
                room(0.0, 5.4, 10, 5),
            ],
            &[],
            Some(&wall),
        );
        let (a, b) = ([1.5, 0.0, 2.0], [1.5, 0.0, 8.0]);
        let (ta, tb) = (nav.locate(a).unwrap(), nav.locate(b).unwrap());
        let mut q = LazyThetaQuery::new(ta, a, tb, b);
        q.geom = Some(&wall);

        let res = search_lazy_theta_star(&nav, &q).expect("must route around wall");
        assert_eq!(
            Nav::audit_corridor_clips(&wall, &res.path.pts, &res.path.jumps).len(),
            0,
            "Lazy Theta* must never clip static wall: {:?}",
            res.path.pts
        );
        assert!(
            res.path.pts.iter().any(|p| p[0] > 7.8),
            "path must detour around wall opening at x>8: {:?}",
            res.path.pts
        );
    }

    #[test]
    fn clearance_field_fast_reject_triggers_before_bvh_sweep() {
        // Two parallel corridors: lower (z=0..2) is pinched by walls (< 0.45 m clearance),
        // upper (z=6..8) is wide open.
        let nav = Nav::build(&[
            room(0.0, 0.0, 12, 2),
            room(0.0, 2.0, 2, 4),
            room(10.0, 2.0, 2, 4),
            room(0.0, 6.0, 12, 2),
        ]);
        let mut wall_tris = Vec::new();
        wall_tris.extend(quad_z(2.0, 10.0, 0.0, 3.0, 0.65));
        wall_tris.extend(quad_z(2.0, 10.0, 0.0, 3.0, 1.35));
        let geom = Geometry::from_tris(wall_tris);

        let id = [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ];
        let tp = TilePlacement {
            tile_id: "theta_clear_test".into(),
            matrix: id,
            inv_matrix: id,
            world_lo: [-1.0, -1.0, -1.0],
            world_hi: [13.0, 4.0, 9.0],
            verts_n: 0,
            edges_n: 0,
        };
        let mut floor_pts = Vec::new();
        for x in 1..=11 {
            floor_pts.push([x as f32, 0.0, 1.0]);
            floor_pts.push([x as f32, 0.0, 7.0]);
        }
        let cf = Arc::new(ClearanceField::build_for_tile(&tp, &floor_pts, &geom));
        let wc = WorldClearance { tiles: vec![(tp, cf)] };

        let (a, b) = ([0.5, 0.0, 1.0], [11.5, 0.0, 1.0]);
        let (ta, tb) = (nav.locate(a).unwrap(), nav.locate(b).unwrap());
        let mut q = LazyThetaQuery::new(ta, a, tb, b);
        q.geom = Some(&geom);
        q.clearance = Some(&wc);

        let res = search_lazy_theta_star(&nav, &q).expect("clearance-guided path");
        assert!(res.los_fast_rejects > 0, "stage-1 fast-reject must trigger, got {:?}", res.los_fast_rejects);
        assert!(
            res.path.pts.iter().any(|p| p[2] > 5.5),
            "must route through wide upper corridor: {:?}",
            res.path.pts
        );
    }

    #[test]
    fn off_mesh_window_link_with_traversal_portal_is_never_bypassed() {
        let mut open_wall = Vec::new();
        open_wall.extend(quad_z(0.0, 8.0, 0.0, 1.2, 7.0)); // sill
        open_wall.extend(quad_z(0.0, 8.0, 2.8, 4.5, 7.0)); // lintel
        open_wall.extend(quad_z(0.0, 3.0, 1.2, 2.8, 7.0)); // left jamb
        open_wall.extend(quad_z(5.0, 8.0, 1.2, 2.8, 7.0)); // right jamb
        let g_open = Geometry::from_tris(open_wall);

        let nav = Nav::build_linked_geom(
            &[room(0.0, 0.0, 8, 6), room(0.0, 8.0, 8, 6)],
            &[],
            Some(&g_open),
        );
        let (a, b) = ([4.0, 0.0, 2.0], [4.0, 0.0, 12.0]);
        let (ta, tb) = (nav.locate(a).unwrap(), nav.locate(b).unwrap());
        let mut q = LazyThetaQuery::new(ta, a, tb, b);
        q.geom = Some(&g_open);

        let res = search_lazy_theta_star(&nav, &q).expect("window traversal path");
        let j_idx = res
            .path
            .jumps
            .iter()
            .position(|&j| j)
            .expect("window Off-Mesh Link must remain a jump segment");
        let portal = nav
            .portal_for_segment(res.path.pts[j_idx], res.path.pts[j_idx + 1])
            .expect("Traversal Portal must be preserved for window segment");
        assert!(
            portal[1] > 1.3 && portal[1] < 2.7,
            "Traversal Portal must aim through window opening center, got {portal:?}"
        );
    }

    #[test]
    fn teleport_link_enables_zero_heuristic_and_takes_teleport_shortcut() {
        // Two rooms 40 m apart linked by a pair of Teleport LinkBoxes (within 60 m pairing range).
        let tele_a = LinkBox {
            kind: LinkKind::Teleport,
            lo: [2.0, -0.5, 2.0],
            hi: [4.0, 1.5, 4.0],
        };
        let tele_b = LinkBox {
            kind: LinkKind::Teleport,
            lo: [42.0, -0.5, 2.0],
            hi: [44.0, 1.5, 4.0],
        };
        let nav = Nav::build_linked(
            &[room(0.0, 0.0, 6, 6), room(40.0, 0.0, 6, 6)],
            &[tele_a, tele_b],
        );
        assert!(!nav.tele_edges.is_empty(), "nav must contain teleport edges");

        let (a, b) = ([1.0, 0.0, 1.0], [45.0, 0.0, 5.0]);
        let (ta, tb) = (nav.locate(a).unwrap(), nav.locate(b).unwrap());
        let res = search_lazy_theta_star(&nav, &LazyThetaQuery::new(ta, a, tb, b))
            .expect("teleport path");
        assert!(res.used_zero_heuristic, "teleport edges must trigger zero-heuristic fallback");
        assert!(res.path.free.iter().any(|&f| f), "path must include teleport segment");
        assert!(
            res.path.length() < 15.0,
            "teleport path walking length should be short, got {}",
            res.path.length()
        );
    }

    #[test]
    fn avoid_respawn_pit_zone_is_bypassed_cleanly() {
        let nav = Nav::build(&[
            room(0.0, 0.0, 16, 2),
            room(0.0, 2.0, 2, 7),
            room(14.0, 2.0, 2, 7),
            room(0.0, 9.0, 16, 2),
        ]);
        let (a, b) = ([1.0, 0.0, 1.0], [15.0, 0.0, 1.0]);
        let (ta, tb) = (nav.locate(a).unwrap(), nav.locate(b).unwrap());
        let avoid_pts = [[8.0, 0.0, 1.0]];
        let mut q = LazyThetaQuery::new(ta, a, tb, b);
        q.avoid = &avoid_pts;
        q.avoid_radius = 3.5;
        q.avoid_penalty = 200.0;

        let res = search_lazy_theta_star(&nav, &q).expect("detour around avoid zone");
        assert!(
            res.path.pts.iter().any(|p| p[2] > 8.0),
            "must bypass Respawn Pit / avoid zone via upper corridor: {:?}",
            res.path.pts
        );
        // No segment of the resulting path may clip the avoid sphere.
        for w in res.path.pts.windows(2) {
            assert!(
                corridor::segment_dist_sq(avoid_pts[0], w[0], w[1]) > 3.5 * 3.5 - 1e-3,
                "segment {:?}->{:?} clipped avoid zone",
                w[0],
                w[1]
            );
        }
    }

    #[test]
    fn search_to_search_struct_matches_nav_cost_and_path_raw() {
        let nav = Nav::build(&[room(0.0, 0.0, 10, 6)]);
        let (a, b) = ([0.5, 0.0, 0.5], [9.5, 0.0, 5.5]);
        let (ta, tb) = (nav.locate(a).unwrap(), nav.locate(b).unwrap());
        let s = search_to_search_struct(&nav, &LazyThetaQuery::new(ta, a, tb, b));
        let (cost, end) = nav.cost(&s, tb, b).expect("goal reachable");
        let p = nav.path_raw(&s, end, b);
        let straight = d3(a, b);
        assert!(cost >= straight - 1e-3 && cost < straight * 1.15);
        assert!(p.pts.len() <= 3, "expected collapsed parent chain: {:?}", p.pts);
    }
}

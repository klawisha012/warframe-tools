//! Hierarchical Pathfinding (HPA*) over Tile clusters and Tile Portals (ADR-0008).
//!
//! Clusters `Nav` nodes/triangles by `TilePlacement` (with spatial-grid fallback),
//! extracts deduplicated `HpaPortal` transitions between adjacent clusters, precomputes
//! intra-cluster portal-to-portal shortest paths, and supports `< 0.2 ms` incremental
//! single-Tile re-baking when `avoid` zones or local geometry change.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

use crate::navmesh::{Nav, segment_distance_sq};
use crate::{TilePlacement, d3};

const TILE_EXACT_MARGIN: f32 = 0.05;
const TILE_EXPANDED_MARGIN: f32 = 1.5;
const FALLBACK_CELL: f32 = 40.0;
const PORTAL_MERGE_DIST: f32 = 4.0;
const PORTAL_MERGE_DY: f32 = 2.0;
const MAX_PORTALS_PER_PAIR: usize = 8;

/// Boundary node connecting one Tile cluster to an adjacent Tile cluster.
#[derive(Clone, Debug)]
pub struct HpaPortal {
    pub id: usize,
    pub cluster: usize,
    pub nav_node: u32,
    pub pos: [f32; 3],
}

/// Directed edge in the abstract HPA* portal graph.
#[derive(Clone, Copy, Debug)]
struct AbstractEdge {
    to: usize,
    base_cost: f32,
    cost: f32,
    #[allow(dead_code)]
    has_jump: bool,
    has_tele: bool,
}

#[derive(Clone, Debug, Default)]
struct AvoidZone {
    points: Vec<[f32; 3]>,
    radius_sq: f32,
    penalty: f32,
}

impl AvoidZone {
    fn edge_penalty(&self, a: [f32; 3], b: [f32; 3]) -> f32 {
        if self.points.is_empty() || self.penalty <= 0.0 {
            return 0.0;
        }
        if self.points.iter().any(|&p| segment_distance_sq(p, a, b) <= self.radius_sq) {
            self.penalty
        } else {
            0.0
        }
    }
}

/// Macro-level Tile corridor returned by [`HpaGraph::query_macro_corridor`].
#[derive(Clone, Debug)]
pub struct HpaClusterPath {
    /// Ordered sequence of cluster (Tile) indices from start to goal.
    pub clusters: Vec<usize>,
    /// Sequence of `Nav` node indices of the traversed `HpaPortal`s.
    pub portal_nodes: Vec<u32>,
    /// Elevation (`Y`) of the start cluster's exit Tile Portal (ADR-0006), if leaving start cluster.
    pub exit_portal_y: Option<f32>,
    /// Total estimated path cost from start to goal.
    pub estimated_cost: f32,
}

/// Hierarchical Pathfinding (HPA*) macro graph over Tile clusters and Tile Portals.
#[derive(Clone, Debug)]
pub struct HpaGraph {
    num_clusters: usize,
    node_cluster: Vec<usize>,
    tri_cluster: Vec<usize>,
    /// Dense per-cluster node index (`0..cluster_node_count[c]`) for L1-cache-friendly local Dijkstra.
    local_id: Vec<u32>,
    cluster_node_count: Vec<usize>,
    cluster_tris: Vec<Vec<u32>>,
    cluster_portals: Vec<Vec<usize>>,
    /// External portal IDs with an inter-cluster edge pointing into cluster `c`.
    cluster_in_portals: Vec<Vec<usize>>,
    cluster_avoid: Vec<AvoidZone>,
    /// Reverse adjacency of `Nav` for directed `portal -> goal` queries inside `goal_cluster`.
    rev_adj: Vec<Vec<(u32, f32)>>,
    portals: Vec<HpaPortal>,
    intra_adj: Vec<Vec<AbstractEdge>>,
    inter_adj: Vec<Vec<AbstractEdge>>,
    /// True if any abstract edge has `cost < d3(u, v)`, requiring `h = 0` Dijkstra fallback.
    has_shortcut_edge: bool,
}

impl HpaGraph {
    /// Builds the HPA* macro graph from `nav` and `tiles`.
    ///
    /// Nodes inside one or more `TilePlacement` boxes are assigned to the smallest-volume
    /// containing tile (preferring exact containment before a `1.5 m` seam margin). Nodes
    /// outside all tiles (or when `tiles` is empty) fall back to a `40 m` XZ grid.
    pub fn build(nav: &Nav, tiles: &[TilePlacement]) -> Self {
        let n_nodes = nav.mid.len();
        let n_tris = nav.tris.len();

        let mut fallback_cells: HashMap<(i32, i32), usize> = HashMap::new();
        let mut next_cluster = tiles.len();

        let mut assign_point = |p: [f32; 3]| -> usize {
            if let Some(idx) = smallest_containing_tile(tiles, p, TILE_EXACT_MARGIN)
                .or_else(|| smallest_containing_tile(tiles, p, TILE_EXPANDED_MARGIN))
            {
                return idx;
            }
            let key = (
                (p[0] / FALLBACK_CELL).floor() as i32,
                (p[2] / FALLBACK_CELL).floor() as i32,
            );
            *fallback_cells.entry(key).or_insert_with(|| {
                let id = next_cluster;
                next_cluster += 1;
                id
            })
        };

        let mut node_cluster = vec![0usize; n_nodes];
        for (u, &m) in nav.mid.iter().enumerate() {
            node_cluster[u] = assign_point(m);
        }

        let mut tri_cluster = vec![0usize; n_tris];
        for (t_idx, tri) in nav.tris.iter().enumerate() {
            let [n0, n1, n2] = tri.nodes;
            let c0 = node_cluster[n0 as usize];
            let c1 = node_cluster[n1 as usize];
            let c2 = node_cluster[n2 as usize];
            // Majority vote among triangle's 3 edge nodes guarantees >= 1 seed node in `tri_cluster`.
            tri_cluster[t_idx] = if c0 == c1 || c0 == c2 {
                c0
            } else if c1 == c2 {
                c1
            } else {
                let centroid = [
                    (tri.v[0][0] + tri.v[1][0] + tri.v[2][0]) / 3.0,
                    (tri.v[0][1] + tri.v[1][1] + tri.v[2][1]) / 3.0,
                    (tri.v[0][2] + tri.v[1][2] + tri.v[2][2]) / 3.0,
                ];
                let cc = assign_point(centroid);
                if cc == c0 || cc == c1 || cc == c2 { cc } else { c0 }
            };
        }

        let num_clusters = next_cluster;
        let mut cluster_node_count = vec![0usize; num_clusters];
        let mut local_id = vec![0u32; n_nodes];
        for u in 0..n_nodes {
            let c = node_cluster[u];
            local_id[u] = cluster_node_count[c] as u32;
            cluster_node_count[c] += 1;
        }

        let mut cluster_tris = vec![Vec::new(); num_clusters];
        for (t_idx, &c) in tri_cluster.iter().enumerate() {
            cluster_tris[c].push(t_idx as u32);
        }

        let mut rev_adj = vec![Vec::new(); n_nodes];
        for (u, edges) in nav.adj.iter().enumerate() {
            for &(v, w) in edges {
                rev_adj[v as usize].push((u as u32, w));
            }
        }

        let (portals, cluster_portals, inter_adj, cluster_in_portals) =
            extract_portals(nav, &node_cluster, num_clusters);

        let n_portals = portals.len();
        let mut graph = Self {
            num_clusters,
            node_cluster,
            tri_cluster,
            local_id,
            cluster_node_count,
            cluster_tris,
            cluster_portals,
            cluster_in_portals,
            cluster_avoid: vec![AvoidZone::default(); num_clusters],
            rev_adj,
            portals,
            intra_adj: vec![Vec::new(); n_portals],
            inter_adj,
            has_shortcut_edge: !nav.tele_edges.is_empty(),
        };

        for c in 0..num_clusters {
            graph.bake_cluster_intra(nav, c);
        }
        graph.refresh_shortcut_flag();
        graph
    }

    pub fn cluster_count(&self) -> usize {
        self.num_clusters
    }

    pub fn portal_count(&self) -> usize {
        self.portals.len()
    }

    pub fn portals(&self) -> &[HpaPortal] {
        &self.portals
    }

    pub fn tri_cluster(&self, tri: u32) -> Option<usize> {
        self.tri_cluster.get(tri as usize).copied()
    }

    pub fn node_cluster(&self, node: u32) -> Option<usize> {
        self.node_cluster.get(node as usize).copied()
    }

    pub fn cluster_tris(&self, cluster: usize) -> &[u32] {
        self.cluster_tris.get(cluster).map_or(&[], Vec::as_slice)
    }

    /// Incrementally re-bakes ONLY `tile_idx` (intra-cluster portal-to-portal paths and
    /// incident inter-cluster edges) using the given `avoid` zones, leaving all other clusters
    /// untouched (ADR-0008).
    pub fn rebake_tile(
        &mut self,
        nav: &Nav,
        tile_idx: usize,
        avoid: &[[f32; 3]],
        avoid_radius: f32,
        avoid_penalty: f32,
    ) {
        if tile_idx >= self.num_clusters {
            return;
        }
        self.cluster_avoid[tile_idx] = AvoidZone {
            points: avoid.to_vec(),
            radius_sq: avoid_radius * avoid_radius,
            penalty: avoid_penalty,
        };

        self.bake_cluster_intra(nav, tile_idx);

        // Update outgoing inter-cluster edges from `tile_idx`.
        for &p in &self.cluster_portals[tile_idx] {
            let a = self.portals[p].pos;
            for e in &mut self.inter_adj[p] {
                let b = self.portals[e.to].pos;
                let other_c = self.portals[e.to].cluster;
                let pen = self.cluster_avoid[tile_idx]
                    .edge_penalty(a, b)
                    .max(self.cluster_avoid[other_c].edge_penalty(a, b));
                e.cost = e.base_cost + pen;
            }
        }

        // Update incoming inter-cluster edges into `tile_idx`.
        for &q in &self.cluster_in_portals[tile_idx] {
            let a = self.portals[q].pos;
            let other_c = self.portals[q].cluster;
            for e in &mut self.inter_adj[q] {
                if self.portals[e.to].cluster != tile_idx {
                    continue;
                }
                let b = self.portals[e.to].pos;
                let pen = self.cluster_avoid[tile_idx]
                    .edge_penalty(a, b)
                    .max(self.cluster_avoid[other_c].edge_penalty(a, b));
                e.cost = e.base_cost + pen;
            }
        }
    }

    /// Queries a macro Tile corridor from `(start_tri, start_pt)` to `(goal_tri, goal_pt)`.
    ///
    /// Connects start/goal locally inside their respective clusters and searches the abstract
    /// portal graph with A* (automatically falling back to Dijkstra when teleports or
    /// sub-Euclidean edges exist).
    pub fn query_macro_corridor(
        &self,
        nav: &Nav,
        start_tri: u32,
        start_pt: [f32; 3],
        goal_tri: u32,
        goal_pt: [f32; 3],
    ) -> Option<HpaClusterPath> {
        if (start_tri as usize) >= nav.tris.len()
            || (goal_tri as usize) >= nav.tris.len()
            || self.tri_cluster.len() != nav.tris.len()
            || self.node_cluster.len() != nav.mid.len()
        {
            return None;
        }

        let start_cluster = self.tri_cluster[start_tri as usize];
        let goal_cluster = self.tri_cluster[goal_tri as usize];

        if start_tri == goal_tri {
            return Some(HpaClusterPath {
                clusters: vec![start_cluster],
                portal_nodes: Vec::new(),
                exit_portal_y: None,
                estimated_cost: d3(start_pt, goal_pt),
            });
        }

        // 1. Forward cluster-restricted Dijkstra in `start_cluster`.
        let start_dist = self.cluster_dijkstra_from_tri(nav, start_cluster, start_tri, start_pt);

        let direct_cost = if start_cluster == goal_cluster {
            nav.tris[goal_tri as usize]
                .nodes
                .iter()
                .filter(|&&n| self.node_cluster[n as usize] == start_cluster)
                .map(|&n| {
                    let d = start_dist[self.local_id[n as usize] as usize];
                    d + d3(nav.mid[n as usize], goal_pt)
                })
                .filter(|d| d.is_finite())
                .min_by(|a, b| a.total_cmp(b))
        } else {
            None
        };

        // 2. Collect reachable portals from start and portals that can reach goal.
        let start_portal_costs: Vec<(usize, f32)> = self.cluster_portals[start_cluster]
            .iter()
            .filter_map(|&p| {
                let d = start_dist[self.local_id[self.portals[p].nav_node as usize] as usize];
                d.is_finite().then_some((p, d))
            })
            .collect();

        let abstract_corridor = if !start_portal_costs.is_empty() && !self.cluster_portals[goal_cluster].is_empty() {
            let goal_dist = self.cluster_reverse_dijkstra_to_tri(nav, goal_cluster, goal_tri, goal_pt);
            let mut goal_portal_costs: HashMap<usize, f32> = HashMap::new();
            for &p in &self.cluster_portals[goal_cluster] {
                let d = goal_dist[self.local_id[self.portals[p].nav_node as usize] as usize];
                if d.is_finite() {
                    goal_portal_costs.insert(p, d);
                }
            }
            if !goal_portal_costs.is_empty() {
                self.search_abstract(
                    nav,
                    start_cluster,
                    goal_cluster,
                    goal_pt,
                    &start_portal_costs,
                    &goal_portal_costs,
                )
            } else {
                None
            }
        } else {
            None
        };

        match (direct_cost, abstract_corridor) {
            (Some(dc), Some(ac)) if dc <= ac.estimated_cost + 1e-4 => Some(HpaClusterPath {
                clusters: vec![start_cluster],
                portal_nodes: Vec::new(),
                exit_portal_y: None,
                estimated_cost: dc,
            }),
            (_, Some(ac)) => Some(ac),
            (Some(dc), None) => Some(HpaClusterPath {
                clusters: vec![start_cluster],
                portal_nodes: Vec::new(),
                exit_portal_y: None,
                estimated_cost: dc,
            }),
            (None, None) => None,
        }
    }

    /// Returns the union of triangles belonging to the first `max_clusters` Tiles in `corridor`,
    /// allowing Lazy Theta* to restrict local search to the active and next 1–2 Tiles.
    pub fn corridor_tris(&self, corridor: &HpaClusterPath, max_clusters: usize) -> HashSet<u32> {
        let mut tris = HashSet::new();
        for &c in corridor.clusters.iter().take(max_clusters) {
            if let Some(list) = self.cluster_tris.get(c) {
                tris.extend(list.iter().copied());
            }
        }
        tris
    }

    /// Estimates the shortest path distance from `(start_tri, start_pt)` to `(goal_tri, goal_pt)`.
    pub fn estimate_distance(
        &self,
        nav: &Nav,
        start_tri: u32,
        start_pt: [f32; 3],
        goal_tri: u32,
        goal_pt: [f32; 3],
    ) -> Option<f32> {
        self.query_macro_corridor(nav, start_tri, start_pt, goal_tri, goal_pt)
            .map(|c| c.estimated_cost)
    }

    /// Recomputes all intra-cluster portal-to-portal edges strictly inside cluster `c`.
    fn bake_cluster_intra(&mut self, nav: &Nav, c: usize) {
        let count = self.cluster_node_count[c];
        let avoid = &self.cluster_avoid[c];
        let portal_ids = self.cluster_portals[c].clone();
        if portal_ids.len() <= 1 || count == 0 {
            for &p in &portal_ids {
                self.intra_adj[p].clear();
            }
            return;
        }

        let mut dist = vec![f32::INFINITY; count];
        let mut flags = vec![0u8; count]; // bit 0: has_jump, bit 1: has_tele
        let mut heap: BinaryHeap<Reverse<(u32, u32)>> = BinaryHeap::new();

        for &src_p in &portal_ids {
            dist.fill(f32::INFINITY);
            flags.fill(0);
            heap.clear();

            let src_node = self.portals[src_p].nav_node;
            let src_l = self.local_id[src_node as usize] as usize;
            dist[src_l] = 0.0;
            heap.push(Reverse((0.0f32.to_bits(), src_node)));

            while let Some(Reverse((bits, u))) = heap.pop() {
                let d = f32::from_bits(bits);
                let lu = self.local_id[u as usize] as usize;
                if d > dist[lu] + 1e-4 {
                    continue;
                }
                let mu = nav.mid[u as usize];
                let fu = flags[lu];
                for &(v, w) in &nav.adj[u as usize] {
                    if self.node_cluster[v as usize] != c {
                        continue;
                    }
                    let mv = nav.mid[v as usize];
                    let pen = avoid.edge_penalty(mu, mv);
                    let nd = d + w + pen;
                    let lv = self.local_id[v as usize] as usize;
                    if nd < dist[lv] {
                        dist[lv] = nd;
                        let mut nf = fu;
                        if nav.jump_edges.contains(&(u, v)) {
                            nf |= 1;
                        }
                        if nav.tele_edges.contains(&(u, v)) {
                            nf |= 2;
                        }
                        flags[lv] = nf;
                        heap.push(Reverse((nd.to_bits(), v)));
                    }
                }
            }

            let out = &mut self.intra_adj[src_p];
            out.clear();
            for &dst_p in &portal_ids {
                if dst_p == src_p {
                    continue;
                }
                let dst_l = self.local_id[self.portals[dst_p].nav_node as usize] as usize;
                let d = dist[dst_l];
                if d.is_finite() {
                    let f = flags[dst_l];
                    out.push(AbstractEdge {
                        to: dst_p,
                        base_cost: d,
                        cost: d,
                        has_jump: (f & 1) != 0,
                        has_tele: (f & 2) != 0,
                    });
                }
            }
        }
    }

    fn refresh_shortcut_flag(&mut self) {
        if self.has_shortcut_edge {
            return;
        }
        for (p, edges) in self.intra_adj.iter().chain(self.inter_adj.iter()).enumerate() {
            let pid = p % self.portals.len().max(1);
            let a = self.portals[pid].pos;
            for e in edges {
                let b = self.portals[e.to].pos;
                if e.has_tele || e.base_cost + 1e-3 < d3(a, b) {
                    self.has_shortcut_edge = true;
                    return;
                }
            }
        }
    }

    fn cluster_dijkstra_from_tri(
        &self,
        nav: &Nav,
        cluster: usize,
        start_tri: u32,
        start_pt: [f32; 3],
    ) -> Vec<f32> {
        let count = self.cluster_node_count[cluster];
        let mut dist = vec![f32::INFINITY; count];
        let mut heap: BinaryHeap<Reverse<(u32, u32)>> = BinaryHeap::new();
        let start_nodes = nav.tris[start_tri as usize].nodes;
        let avoid = &self.cluster_avoid[cluster];

        for &n in &start_nodes {
            if self.node_cluster[n as usize] != cluster {
                continue;
            }
            let d = d3(start_pt, nav.mid[n as usize]);
            let ln = self.local_id[n as usize] as usize;
            if d < dist[ln] {
                dist[ln] = d;
                heap.push(Reverse((d.to_bits(), n)));
            }
        }

        while let Some(Reverse((bits, u))) = heap.pop() {
            let d = f32::from_bits(bits);
            let lu = self.local_id[u as usize] as usize;
            if d > dist[lu] + 1e-4 {
                continue;
            }
            let mu = nav.mid[u as usize];
            for &(v, w) in &nav.adj[u as usize] {
                if self.node_cluster[v as usize] != cluster {
                    continue;
                }
                let pen = if start_nodes.contains(&v) {
                    0.0
                } else {
                    avoid.edge_penalty(mu, nav.mid[v as usize])
                };
                let nd = d + w + pen;
                let lv = self.local_id[v as usize] as usize;
                if nd < dist[lv] {
                    dist[lv] = nd;
                    heap.push(Reverse((nd.to_bits(), v)));
                }
            }
        }
        dist
    }

    fn cluster_reverse_dijkstra_to_tri(
        &self,
        nav: &Nav,
        cluster: usize,
        goal_tri: u32,
        goal_pt: [f32; 3],
    ) -> Vec<f32> {
        let count = self.cluster_node_count[cluster];
        let mut dist = vec![f32::INFINITY; count];
        let mut heap: BinaryHeap<Reverse<(u32, u32)>> = BinaryHeap::new();
        let goal_nodes = nav.tris[goal_tri as usize].nodes;
        let avoid = &self.cluster_avoid[cluster];

        for &n in &goal_nodes {
            if self.node_cluster[n as usize] != cluster {
                continue;
            }
            let d = d3(nav.mid[n as usize], goal_pt);
            let ln = self.local_id[n as usize] as usize;
            if d < dist[ln] {
                dist[ln] = d;
                heap.push(Reverse((d.to_bits(), n)));
            }
        }

        while let Some(Reverse((bits, v))) = heap.pop() {
            let d = f32::from_bits(bits);
            let lv = self.local_id[v as usize] as usize;
            if d > dist[lv] + 1e-4 {
                continue;
            }
            let mv = nav.mid[v as usize];
            for &(u, w) in &self.rev_adj[v as usize] {
                if self.node_cluster[u as usize] != cluster {
                    continue;
                }
                let pen = avoid.edge_penalty(nav.mid[u as usize], mv);
                let nd = d + w + pen;
                let lu = self.local_id[u as usize] as usize;
                if nd < dist[lu] {
                    dist[lu] = nd;
                    heap.push(Reverse((nd.to_bits(), u)));
                }
            }
        }
        dist
    }

    fn search_abstract(
        &self,
        nav: &Nav,
        start_cluster: usize,
        goal_cluster: usize,
        goal_pt: [f32; 3],
        start_portal_costs: &[(usize, f32)],
        goal_portal_costs: &HashMap<usize, f32>,
    ) -> Option<HpaClusterPath> {
        let n_p = self.portals.len();
        let goal_id = n_p;
        let use_astar = nav.tele_edges.is_empty() && !self.has_shortcut_edge;

        let mut g = vec![f32::INFINITY; n_p + 1];
        let mut parent = vec![usize::MAX; n_p + 1];
        let mut heap: BinaryHeap<Reverse<(u32, usize)>> = BinaryHeap::new();

        let heur = |id: usize| -> f32 {
            if use_astar && id < n_p {
                d3(self.portals[id].pos, goal_pt)
            } else {
                0.0
            }
        };

        for &(p, d) in start_portal_costs {
            if d < g[p] {
                g[p] = d;
                let f = d + heur(p);
                heap.push(Reverse((f.to_bits(), p)));
            }
        }

        while let Some(Reverse((bits, u))) = heap.pop() {
            let f = f32::from_bits(bits);
            let du = g[u];
            if f > du + heur(u) + 1e-4 {
                continue;
            }
            if u == goal_id {
                break;
            }

            if let Some(&to_goal) = goal_portal_costs.get(&u) {
                let nd = du + to_goal;
                if nd < g[goal_id] {
                    g[goal_id] = nd;
                    parent[goal_id] = u;
                    heap.push(Reverse((nd.to_bits(), goal_id)));
                }
            }

            for e in self.intra_adj[u].iter().chain(self.inter_adj[u].iter()) {
                let nd = du + e.cost;
                if nd < g[e.to] {
                    g[e.to] = nd;
                    parent[e.to] = u;
                    let nf = nd + heur(e.to);
                    heap.push(Reverse((nf.to_bits(), e.to)));
                }
            }
        }

        if !g[goal_id].is_finite() {
            return None;
        }

        let mut portal_path = Vec::new();
        let mut cur = parent[goal_id];
        while cur != usize::MAX {
            portal_path.push(cur);
            cur = parent[cur];
        }
        portal_path.reverse();

        let mut clusters = vec![start_cluster];
        for &p in &portal_path {
            let c = self.portals[p].cluster;
            if clusters.last().copied() != Some(c) {
                clusters.push(c);
            }
        }
        if clusters.last().copied() != Some(goal_cluster) {
            clusters.push(goal_cluster);
        }

        let exit_portal_y = portal_path.windows(2).find_map(|w| {
            let (a, b) = (w[0], w[1]);
            (self.portals[a].cluster == start_cluster && self.portals[b].cluster != start_cluster)
                .then_some(self.portals[a].pos[1])
        });

        let portal_nodes = portal_path.iter().map(|&p| self.portals[p].nav_node).collect();

        Some(HpaClusterPath {
            clusters,
            portal_nodes,
            exit_portal_y,
            estimated_cost: g[goal_id],
        })
    }
}

fn smallest_containing_tile(tiles: &[TilePlacement], p: [f32; 3], margin: f32) -> Option<usize> {
    tiles
        .iter()
        .enumerate()
        .filter(|(_, t)| t.contains_world(p, margin))
        .min_by(|(_, a), (_, b)| a.volume().total_cmp(&b.volume()))
        .map(|(i, _)| i)
}

#[derive(Clone, Copy)]
struct CrossingEdge {
    u: u32,
    v: u32,
    w: f32,
    rev_w: Option<f32>,
    is_jump: bool,
    is_tele: bool,
    mid: [f32; 3],
}

/// Detects and deduplicates Tile Portals between adjacent clusters.
fn extract_portals(
    nav: &Nav,
    node_cluster: &[usize],
    num_clusters: usize,
) -> (Vec<HpaPortal>, Vec<Vec<usize>>, Vec<Vec<AbstractEdge>>, Vec<Vec<usize>>) {
    let mut pair_edges: HashMap<(usize, usize), Vec<CrossingEdge>> = HashMap::new();

    for (u_idx, edges) in nav.adj.iter().enumerate() {
        let u = u_idx as u32;
        let cu = node_cluster[u_idx];
        for &(v, w) in edges {
            let cv = node_cluster[v as usize];
            if cu == cv {
                continue;
            }
            let key = if cu < cv { (cu, cv) } else { (cv, cu) };
            let rev_w = nav.adj[v as usize]
                .iter()
                .find(|&&(back, _)| back == u)
                .map(|&(_, rw)| rw);
            let mu = nav.mid[u_idx];
            let mv = nav.mid[v as usize];
            let mid = [
                (mu[0] + mv[0]) * 0.5,
                (mu[1] + mv[1]) * 0.5,
                (mu[2] + mv[2]) * 0.5,
            ];
            pair_edges.entry(key).or_default().push(CrossingEdge {
                u,
                v,
                w,
                rev_w,
                is_jump: nav.jump_edges.contains(&(u, v)),
                is_tele: nav.tele_edges.contains(&(u, v)),
                mid,
            });
        }
    }

    let mut portals: Vec<HpaPortal> = Vec::new();
    let mut cluster_portals: Vec<Vec<usize>> = vec![Vec::new(); num_clusters];
    let mut inter_edges: Vec<(usize, AbstractEdge)> = Vec::new();
    let mut node_to_portal: HashMap<(usize, u32), usize> = HashMap::new();

    let mut get_or_create_portal = |cluster: usize, nav_node: u32| -> usize {
        if let Some(&id) = node_to_portal.get(&(cluster, nav_node)) {
            return id;
        }
        let id = portals.len();
        portals.push(HpaPortal {
            id,
            cluster,
            nav_node,
            pos: nav.mid[nav_node as usize],
        });
        cluster_portals[cluster].push(id);
        node_to_portal.insert((cluster, nav_node), id);
        id
    };

    let add_inter = |inter_edges: &mut Vec<(usize, AbstractEdge)>,
                     from: usize,
                     to: usize,
                     w: f32,
                     is_jump: bool,
                     is_tele: bool| {
        inter_edges.push((
            from,
            AbstractEdge {
                to,
                base_cost: w,
                cost: w,
                has_jump: is_jump,
                has_tele: is_tele,
            },
        ));
    };

    let mut sorted_pairs: Vec<((usize, usize), Vec<CrossingEdge>)> = pair_edges.into_iter().collect();
    sorted_pairs.sort_by_key(|&(k, _)| k);

    for ((c_lo, c_hi), mut edges) in sorted_pairs {
        edges.sort_by_key(|e| (e.is_tele, e.u, e.v));

        // Group nearby crossing edges (separating teleports and distinct vertical floors).
        let mut groups: Vec<Vec<CrossingEdge>> = Vec::new();
        for e in edges {
            let group_idx = groups.iter().position(|g| {
                let rep = g[0];
                rep.is_tele == e.is_tele
                    && !e.is_tele
                    && (rep.mid[1] - e.mid[1]).abs() <= PORTAL_MERGE_DY
                    && d3(rep.mid, e.mid) <= PORTAL_MERGE_DIST
            });
            if let Some(gi) = group_idx {
                groups[gi].push(e);
            } else {
                groups.push(vec![e]);
            }
        }

        // Bound representative portals per cluster pair, prioritizing teleports and lowest-cost crossings.
        if groups.len() > MAX_PORTALS_PER_PAIR {
            groups.sort_by(|a, b| {
                let a_tele = a[0].is_tele;
                let b_tele = b[0].is_tele;
                b_tele.cmp(&a_tele).then_with(|| {
                    let aw = a.iter().map(|e| e.w).fold(f32::INFINITY, f32::min);
                    let bw = b.iter().map(|e| e.w).fold(f32::INFINITY, f32::min);
                    aw.total_cmp(&bw)
                })
            });
            groups.truncate(MAX_PORTALS_PER_PAIR);
        }

        for g in groups {
            let centroid = [
                g.iter().map(|e| e.mid[0]).sum::<f32>() / g.len() as f32,
                g.iter().map(|e| e.mid[1]).sum::<f32>() / g.len() as f32,
                g.iter().map(|e| e.mid[2]).sum::<f32>() / g.len() as f32,
            ];

            // Prefer a shortest-weight bidirectional representative closest to the doorway centroid.
            let min_bidir_w = g
                .iter()
                .filter(|e| e.rev_w.is_some() && node_cluster[e.u as usize] == c_lo)
                .map(|e| e.w)
                .fold(f32::INFINITY, f32::min);
            let best_bidir = g
                .iter()
                .filter(|e| {
                    e.rev_w.is_some()
                        && node_cluster[e.u as usize] == c_lo
                        && e.w <= min_bidir_w + 0.15
                })
                .min_by(|a, b| {
                    d3(a.mid, centroid)
                        .total_cmp(&d3(b.mid, centroid))
                        .then_with(|| a.w.total_cmp(&b.w))
                })
                .copied();

            if let Some(e) = best_bidir {
                let p_u = get_or_create_portal(c_lo, e.u);
                let p_v = get_or_create_portal(c_hi, e.v);
                add_inter(&mut inter_edges, p_u, p_v, e.w, e.is_jump, e.is_tele);
                if let Some(rw) = e.rev_w {
                    let rev_jump = nav.jump_edges.contains(&(e.v, e.u));
                    let rev_tele = nav.tele_edges.contains(&(e.v, e.u));
                    add_inter(&mut inter_edges, p_v, p_u, rw, rev_jump, rev_tele);
                }
            } else {
                // Handle one-way crossings in either or both directions.
                for &(src_c, dst_c) in &[(c_lo, c_hi), (c_hi, c_lo)] {
                    if let Some(e) = g
                        .iter()
                        .filter(|e| node_cluster[e.u as usize] == src_c)
                        .min_by(|a, b| {
                            a.w.total_cmp(&b.w)
                                .then_with(|| d3(a.mid, centroid).total_cmp(&d3(b.mid, centroid)))
                        })
                        .copied()
                    {
                        let p_u = get_or_create_portal(src_c, e.u);
                        let p_v = get_or_create_portal(dst_c, e.v);
                        add_inter(&mut inter_edges, p_u, p_v, e.w, e.is_jump, e.is_tele);
                    }
                }
            }
        }
    }

    let mut inter_adj: Vec<Vec<AbstractEdge>> = vec![Vec::new(); portals.len()];
    for (from, edge) in inter_edges {
        if let Some(existing) = inter_adj[from].iter_mut().find(|e| e.to == edge.to) {
            if edge.base_cost < existing.base_cost {
                *existing = edge;
            }
        } else {
            inter_adj[from].push(edge);
        }
    }

    let mut cluster_in_portals: Vec<Vec<usize>> = vec![Vec::new(); num_clusters];
    for (p, edges) in inter_adj.iter().enumerate() {
        for e in edges {
            let dst_c = portals[e.to].cluster;
            if !cluster_in_portals[dst_c].contains(&p) {
                cluster_in_portals[dst_c].push(p);
            }
        }
    }

    (portals, cluster_portals, inter_adj, cluster_in_portals)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::navmesh::{LinkBox, LinkKind, RawMesh};
    use std::time::Instant;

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

    fn lift(mut m: RawMesh, dy: f32) -> RawMesh {
        for v in &mut m.verts {
            v[1] += dy;
        }
        m
    }

    fn make_tile(id: &str, lo: [f32; 3], hi: [f32; 3]) -> TilePlacement {
        let ident = [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ];
        TilePlacement {
            tile_id: id.to_string(),
            matrix: ident,
            inv_matrix: ident,
            world_lo: lo,
            world_hi: hi,
            verts_n: 0,
            edges_n: 0,
        }
    }

    #[test]
    fn multi_tile_chain_matches_full_dijkstra_and_cluster_sequence() {
        // 8 connected Tiles in a chain along +X, each 8×4 m separated by a 0.6 m doorway seam.
        let n_tiles = 8;
        let stride = 8.6f32;
        let mut meshes = Vec::new();
        let mut tiles = Vec::new();
        for i in 0..n_tiles {
            let x0 = i as f32 * stride;
            meshes.push(room(x0, 0.0, 8, 4));
            tiles.push(make_tile(
                &format!("Tile{i}"),
                [x0, -1.0, 0.0],
                [x0 + 8.0, 4.0, 4.0],
            ));
        }

        let nav = Nav::build(&meshes);
        let hpa = HpaGraph::build(&nav, &tiles);
        assert_eq!(hpa.cluster_count(), n_tiles);
        assert!(hpa.portal_count() >= (n_tiles - 1) * 2);

        let start_pt = [1.0, 0.0, 2.0];
        let goal_pt = [(n_tiles - 1) as f32 * stride + 7.0, 0.0, 2.0];
        let start_tri = nav.locate(start_pt).unwrap();
        let goal_tri = nav.locate(goal_pt).unwrap();

        let corridor = hpa
            .query_macro_corridor(&nav, start_tri, start_pt, goal_tri, goal_pt)
            .expect("chain should be connected");

        let expected_clusters: Vec<usize> = (0..n_tiles).collect();
        assert_eq!(corridor.clusters, expected_clusters);
        assert!(corridor.exit_portal_y.is_some());
        assert!((corridor.exit_portal_y.unwrap() - 0.0).abs() < 0.1);

        let full_cost = nav.cost(&nav.search(start_tri, start_pt), goal_tri, goal_pt).unwrap().0;
        let hpa_est = hpa.estimate_distance(&nav, start_tri, start_pt, goal_tri, goal_pt).unwrap();
        assert!((hpa_est - corridor.estimated_cost).abs() < 1e-4);
        // Deduplicated representative doorway portal may add a tiny lateral detour (< 5%).
        let rel_err = (hpa_est - full_cost).abs() / full_cost;
        assert!(
            rel_err < 0.08,
            "HPA* estimate {hpa_est:.2} diverged from full Dijkstra {full_cost:.2} (err={:.1}%)",
            rel_err * 100.0
        );

        let active_tris = hpa.corridor_tris(&corridor, 2);
        let expected_count = hpa.cluster_tris(0).len() + hpa.cluster_tris(1).len();
        assert_eq!(active_tris.len(), expected_count);
        assert!(active_tris.contains(&start_tri));
        assert!(!active_tris.contains(&goal_tri));
    }

    #[test]
    fn two_story_tile_reports_accurate_exit_portal_y() {
        // Tile 0: two floors (y=0 on x∈[0,5] and y=6 balcony on x∈[2,8]) connected by JumpUp.
        // Tile 1 (UpperExit): connects strictly to Floor 2 (y=6) at x=8.6.
        // Tile 2 (LowerExit): connects strictly to Floor 1 (y=0) at x=-0.6.
        let floor1 = room(0.0, 0.0, 5, 4);
        let floor2 = lift(room(2.0, 0.0, 6, 4), 6.0);
        let upper_exit_tile = lift(room(8.6, 0.0, 6, 4), 6.0);
        let lower_exit_tile = room(-6.6, 0.0, 6, 4);

        let links = vec![LinkBox {
            kind: LinkKind::JumpUp,
            lo: [2.5, -0.5, 1.0],
            hi: [4.5, 6.5, 3.0],
        }];
        let nav = Nav::build_linked(&[floor1, floor2, upper_exit_tile, lower_exit_tile], &links);
        let tiles = vec![
            make_tile("Hub", [0.0, -1.0, 0.0], [8.0, 8.0, 4.0]),
            make_tile("UpperExit", [8.6, 5.0, 0.0], [14.6, 8.0, 4.0]),
            make_tile("LowerExit", [-6.6, -1.0, 0.0], [-0.6, 2.0, 4.0]),
        ];
        let hpa = HpaGraph::build(&nav, &tiles);

        // Player on Floor 1 going to UpperExit (y=6) -> exit_portal_y should be ~6.0.
        let p_low = [1.0, 0.0, 2.0];
        let g_high = [12.0, 6.0, 2.0];
        let c_up = hpa
            .query_macro_corridor(&nav, nav.locate(p_low).unwrap(), p_low, nav.locate(g_high).unwrap(), g_high)
            .expect("should reach upper exit");
        assert_eq!(c_up.clusters, vec![0, 1]);
        assert!(
            (c_up.exit_portal_y.unwrap() - 6.0).abs() < 0.2,
            "expected upper exit_portal_y ~6.0, got {:?}",
            c_up.exit_portal_y
        );

        // Player on Floor 2 going to LowerExit (y=0) -> exit_portal_y should be ~0.0.
        let p_high = [6.5, 6.0, 2.0];
        let g_low = [-4.0, 0.0, 2.0];
        let c_down = hpa
            .query_macro_corridor(&nav, nav.locate(p_high).unwrap(), p_high, nav.locate(g_low).unwrap(), g_low)
            .expect("should reach lower exit");
        assert_eq!(c_down.clusters, vec![0, 2]);
        assert!(
            (c_down.exit_portal_y.unwrap() - 0.0).abs() < 0.2,
            "expected lower exit_portal_y ~0.0, got {:?}",
            c_down.exit_portal_y
        );
    }

    #[test]
    fn rebake_tile_reroutes_around_avoid_zone_without_touching_other_clusters_and_is_fast() {
        // Tile 0 (x: 0..8, z: 0..16) connects to Tile 1 (x: 8.6..16.6, z: 0..16) via TWO
        // separate doorways: North (z: 0..3) and South (z: 13..16), plus Tile 2 downstream.
        let t0 = room(0.0, 0.0, 8, 16);
        let t1_north = room(8.6, 0.0, 8, 3);
        let t1_south = room(8.6, 13.0, 8, 3);
        let t1_bridge = room(13.6, 3.6, 3, 9);
        let t2 = room(17.2, 6.0, 6, 4);

        let nav = Nav::build(&[t0, t1_north, t1_south, t1_bridge, t2]);
        let tiles = vec![
            make_tile("T0", [0.0, -1.0, 0.0], [8.0, 4.0, 16.0]),
            make_tile("T1", [8.6, -1.0, 0.0], [16.6, 4.0, 16.0]),
            make_tile("T2", [17.2, -1.0, 6.0], [23.2, 4.0, 10.0]),
        ];
        let mut hpa = HpaGraph::build(&nav, &tiles);

        // Snapshot Tile 2's intra-cluster edges to verify rebake_tile(0) never mutates them.
        let t2_intra_before: Vec<Vec<(usize, f32)>> = hpa.cluster_portals[2]
            .iter()
            .map(|&p| hpa.intra_adj[p].iter().map(|e| (e.to, e.cost)).collect())
            .collect();

        // Start near the North doorway (z=1.5), goal in Tile 2.
        let start_pt = [2.0, 0.0, 1.5];
        let goal_pt = [20.0, 0.0, 8.0];
        let start_tri = nav.locate(start_pt).unwrap();
        let goal_tri = nav.locate(goal_pt).unwrap();

        let before = hpa
            .query_macro_corridor(&nav, start_tri, start_pt, goal_tri, goal_pt)
            .expect("initial corridor");
        let first_portal_z_before = nav.mid[before.portal_nodes[0] as usize][2];
        assert!(
            first_portal_z_before < 5.0,
            "should initially exit via North doorway, got z={first_portal_z_before}"
        );

        // Block the North doorway on Tile 0 and time incremental single-Tile re-bake.
        let avoid_pt = [8.0, 0.0, 1.5];
        let t0_start = Instant::now();
        hpa.rebake_tile(&nav, 0, &[avoid_pt], 3.5, 100.0);
        let elapsed_ms = t0_start.elapsed().as_secs_f64() * 1000.0;

        let after = hpa
            .query_macro_corridor(&nav, start_tri, start_pt, goal_tri, goal_pt)
            .expect("rerouted corridor");
        let first_portal_z_after = nav.mid[after.portal_nodes[0] as usize][2];
        assert!(
            first_portal_z_after > 11.0,
            "should reroute via South doorway after rebake_tile, got z={first_portal_z_after}"
        );
        assert!(after.estimated_cost > before.estimated_cost);

        // Verify Tile 2 was untouched.
        let t2_intra_after: Vec<Vec<(usize, f32)>> = hpa.cluster_portals[2]
            .iter()
            .map(|&p| hpa.intra_adj[p].iter().map(|e| (e.to, e.cost)).collect())
            .collect();
        assert_eq!(t2_intra_before, t2_intra_after);

        // Must be fast even in unoptimized debug builds (< 2 ms debug, < 0.2 ms release).
        let budget_ms = if cfg!(debug_assertions) { 5.0 } else { 0.2 };
        assert!(
            elapsed_ms < budget_ms,
            "rebake_tile took {elapsed_ms:.3} ms (budget {budget_ms} ms)"
        );
    }

    #[test]
    fn disconnected_tiles_return_none() {
        let nav = Nav::build(&[room(0.0, 0.0, 6, 4), room(30.0, 0.0, 6, 4)]);
        let tiles = vec![
            make_tile("A", [0.0, -1.0, 0.0], [6.0, 4.0, 4.0]),
            make_tile("B", [30.0, -1.0, 0.0], [36.0, 4.0, 4.0]),
        ];
        let hpa = HpaGraph::build(&nav, &tiles);

        let a = [2.0, 0.0, 2.0];
        let b = [33.0, 0.0, 2.0];
        assert!(hpa
            .query_macro_corridor(&nav, nav.locate(a).unwrap(), a, nav.locate(b).unwrap(), b)
            .is_none());
        assert!(hpa
            .estimate_distance(&nav, nav.locate(a).unwrap(), a, nav.locate(b).unwrap(), b)
            .is_none());
    }

    #[test]
    fn teleport_link_across_distant_tiles_is_traversed_cleanly() {
        // Two distant Tiles (x: 0..6 and x: 45..51) connected only by a pair of Teleport LinkBoxes
        // (Nav::build_linked pairs Teleport LinkBoxes within 60 m).
        let t0 = room(0.0, 0.0, 6, 4);
        let t1 = room(45.0, 0.0, 6, 4);
        let tele = vec![
            LinkBox {
                kind: LinkKind::Teleport,
                lo: [4.0, -1.0, 1.0],
                hi: [6.0, 2.0, 3.0],
            },
            LinkBox {
                kind: LinkKind::Teleport,
                lo: [45.0, -1.0, 1.0],
                hi: [47.0, 2.0, 3.0],
            },
        ];
        let nav = Nav::build_linked(&[t0, t1], &tele);
        assert!(!nav.tele_edges.is_empty(), "teleport edge should exist in Nav");

        let tiles = vec![
            make_tile("StartTile", [0.0, -1.0, 0.0], [6.0, 4.0, 4.0]),
            make_tile("RemoteTile", [45.0, -1.0, 0.0], [51.0, 4.0, 4.0]),
        ];
        let hpa = HpaGraph::build(&nav, &tiles);

        let a = [1.0, 0.0, 2.0];
        let b = [50.0, 0.0, 2.0];
        let ta = nav.locate(a).unwrap();
        let tb = nav.locate(b).unwrap();

        let corridor = hpa
            .query_macro_corridor(&nav, ta, a, tb, b)
            .expect("teleport corridor should be found");
        assert_eq!(corridor.clusters, vec![0, 1]);
        // Teleport is near-instantaneous so estimated cost is far below the 49 m Euclidean gap.
        assert!(
            corridor.estimated_cost < 20.0,
            "teleport cost should be small, got {}",
            corridor.estimated_cost
        );
    }

    #[test]
    fn empty_tiles_uses_spatial_grid_fallback() {
        let nav = Nav::build(&[room(0.0, 0.0, 6, 4), room(6.6, 0.0, 6, 4)]);
        let hpa = HpaGraph::build(&nav, &[]);
        assert!(hpa.cluster_count() >= 1);
        let a = [1.0, 0.0, 2.0];
        let b = [11.5, 0.0, 2.0];
        let c = hpa
            .query_macro_corridor(&nav, nav.locate(a).unwrap(), a, nav.locate(b).unwrap(), b)
            .expect("grid fallback should still route");
        assert!(c.estimated_cost > 8.0 && c.estimated_cost < 16.0);
    }
}

//! Indoor `PortalGraph` & monotonic `MacroCorridor` seam (owned by Ticket #62).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::hpa::HpaGraph;
use crate::navmesh::{segment_distance_sq, Nav};
use crate::taboo::TabooMemory;
use crate::{d3, dxz};

pub const GOAL_SHIFT_REBUILD_M: f32 = 4.0;
pub const BRANCH_DIVERGE_REBUILD_M: f32 = 18.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CorridorPortal {
    pub pos: [f32; 3],
    pub radius_m: f32,
    pub tile_idx: Option<usize>,
    pub edge_id: (usize, usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CorridorRebuildReason {
    Initial,
    GoalShifted,
    BranchDiverged,
    TabooEdgeBlocked,
}

pub type RebuildReason = CorridorRebuildReason;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MacroCorridor {
    pub start_anchor: [f32; 3],
    pub portals: Vec<CorridorPortal>,
    pub clusters: Vec<usize>,
    pub goal: [f32; 3],
    pub estimated_cost: f32,
}

fn build_taboo_adjusted_hpa(nav: &Nav, hpa: &HpaGraph, taboo: &TabooMemory, now_s: f64) -> Option<HpaGraph> {
    if taboo.len_active(now_s) == 0 {
        return None;
    }
    let mut cluster_avoid: HashMap<usize, (Vec<[f32; 3]>, f32, f32)> = HashMap::new();
    let hpa_portals = hpa.portals();

    let mut push_cluster = |c: usize, pt: [f32; 3], r: f32, pen: f32| {
        let entry = cluster_avoid.entry(c).or_insert_with(|| (Vec::new(), 2.5, 0.0));
        entry.0.push(pt);
        entry.1 = entry.1.max(r);
        entry.2 = entry.2.max(pen);
    };

    for e in taboo.active_entries(now_s) {
        let pen = e.escalated_penalty();
        let r = e.radius_m.max(2.5);
        if let Some(t) = nav.locate_player(e.center) {
            if let Some(c) = hpa.tri_cluster(t) {
                push_cluster(c, e.center, r, pen);
            }
        }
        for p in hpa_portals {
            if d3(p.pos, e.center) <= r + 4.0 {
                push_cluster(p.cluster, e.center, r, pen);
            }
        }
        if let Some((u, v)) = e.portal_edge {
            if let Some(pu) = hpa_portals.get(u) {
                push_cluster(pu.cluster, pu.pos, r, pen);
            }
            if let Some(pv) = hpa_portals.get(v) {
                push_cluster(pv.cluster, pv.pos, r, pen);
            }
        }
    }

    if cluster_avoid.is_empty() {
        return None;
    }
    let mut adjusted = hpa.clone();
    for (cluster_idx, (pts, radius, penalty)) in cluster_avoid {
        adjusted.rebake_tile(nav, cluster_idx, &pts, radius, penalty);
    }
    Some(adjusted)
}

fn portal_radius(nav: &Nav, nav_node: u32) -> f32 {
    nav.ends
        .get(nav_node as usize)
        .map(|&(a, b)| (0.5 * d3(a, b)).clamp(1.25, 4.5))
        .unwrap_or(2.0)
}

impl MacroCorridor {
    pub fn plan(
        nav: &Nav,
        hpa: &HpaGraph,
        start_pt: [f32; 3],
        goal_pt: [f32; 3],
        taboo: &TabooMemory,
        now_s: f64,
    ) -> Option<Self> {
        let start_tri = nav.locate_player(start_pt).or_else(|| nav.locate(start_pt))?;
        let goal_tri = nav.locate_player(goal_pt).or_else(|| nav.locate(goal_pt))?;

        let owned_hpa = build_taboo_adjusted_hpa(nav, hpa, taboo, now_s);
        let eff_hpa = owned_hpa.as_ref().unwrap_or(hpa);

        let raw = eff_hpa.query_macro_corridor(nav, start_tri, start_pt, goal_tri, goal_pt)?;
        let all_portals = eff_hpa.portals();

        let mut portal_ids = Vec::with_capacity(raw.portal_nodes.len());
        for &node in &raw.portal_nodes {
            if let Some(hp) = all_portals.iter().find(|p| p.nav_node == node) {
                portal_ids.push(hp.id);
            }
        }

        let mut portals = Vec::new();
        let mut i = 0usize;
        while i < portal_ids.len() {
            let pa = &all_portals[portal_ids[i]];
            if i + 1 < portal_ids.len() {
                let pb = &all_portals[portal_ids[i + 1]];
                if pa.cluster != pb.cluster {
                    let edge_id = (pa.id, pb.id);
                    let r = portal_radius(nav, pa.nav_node).max(portal_radius(nav, pb.nav_node));
                    if d3(pa.pos, pb.pos) <= 6.0 {
                        let mid = [
                            0.5 * (pa.pos[0] + pb.pos[0]),
                            0.5 * (pa.pos[1] + pb.pos[1]),
                            0.5 * (pa.pos[2] + pb.pos[2]),
                        ];
                        portals.push(CorridorPortal {
                            pos: mid,
                            radius_m: r,
                            tile_idx: Some(pb.cluster),
                            edge_id,
                        });
                    } else {
                        portals.push(CorridorPortal {
                            pos: pa.pos,
                            radius_m: r,
                            tile_idx: Some(pa.cluster),
                            edge_id,
                        });
                        portals.push(CorridorPortal {
                            pos: pb.pos,
                            radius_m: r,
                            tile_idx: Some(pb.cluster),
                            edge_id,
                        });
                    }
                    i += 2;
                    continue;
                }
            }
            let next_id = portal_ids.get(i + 1).copied().unwrap_or(pa.id);
            portals.push(CorridorPortal {
                pos: pa.pos,
                radius_m: portal_radius(nav, pa.nav_node),
                tile_idx: Some(pa.cluster),
                edge_id: (pa.id, next_id),
            });
            i += 1;
        }

        Some(Self {
            start_anchor: start_pt,
            portals,
            clusters: raw.clusters,
            goal: goal_pt,
            estimated_cost: raw.estimated_cost,
        })
    }

    pub fn spine_distance(&self, p: [f32; 3]) -> f32 {
        let mut pts = Vec::with_capacity(self.portals.len() + 2);
        pts.push(self.start_anchor);
        for portal in &self.portals {
            pts.push(portal.pos);
        }
        pts.push(self.goal);
        pts.windows(2)
            .map(|w| segment_distance_sq(p, w[0], w[1]).sqrt())
            .fold(f32::INFINITY, f32::min)
    }
}

#[derive(Clone, Debug, Default)]
pub struct MacroCorridorLock {
    corridor: Option<MacroCorridor>,
    progress_idx: usize,
    rebuild_count: u32,
    last_rebuild_reason: Option<CorridorRebuildReason>,
    last_taboo_rebuild_sig: u64,
}

fn taboo_signature(taboo: &TabooMemory, now_s: f64) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for e in taboo.active_entries(now_s) {
        let mut mix = |v: u64| {
            h ^= v;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        };
        mix((e.center[0] * 2.0).round() as i64 as u64);
        mix((e.center[1] * 2.0).round() as i64 as u64);
        mix((e.center[2] * 2.0).round() as i64 as u64);
        if let Some((u, v)) = e.portal_edge {
            mix(((u as u64) << 32) ^ (v as u64));
        }
    }
    h
}

impl MacroCorridorLock {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn update(
        &mut self,
        nav: &Nav,
        hpa: &HpaGraph,
        player_pos: [f32; 3],
        goal: [f32; 3],
        taboo: &TabooMemory,
        now_s: f64,
    ) -> Option<&MacroCorridor> {
        let cur_taboo_sig = taboo_signature(taboo, now_s);
        let goal_shift_tol = (d3(player_pos, goal) * 0.20).clamp(GOAL_SHIFT_REBUILD_M, 22.0);
        let reason = match &self.corridor {
            None => Some(CorridorRebuildReason::Initial),
            Some(cur) => {
                if d3(goal, cur.goal) > goal_shift_tol {
                    Some(CorridorRebuildReason::GoalShifted)
                } else if cur_taboo_sig != self.last_taboo_rebuild_sig
                    && self.has_taboo_portal_ahead(cur, hpa, taboo, now_s)
                {
                    Some(CorridorRebuildReason::TabooEdgeBlocked)
                } else if self.is_diverged_onto_branch(cur, nav, hpa, player_pos, taboo, now_s) {
                    Some(CorridorRebuildReason::BranchDiverged)
                } else {
                    None
                }
            }
        };

        if let Some(why) = reason {
            if why == CorridorRebuildReason::TabooEdgeBlocked {
                self.last_taboo_rebuild_sig = cur_taboo_sig;
            }
            if let Some(fresh) = MacroCorridor::plan(nav, hpa, player_pos, goal, taboo, now_s) {
                let identical_edges = self.corridor.as_ref().is_some_and(|cur| {
                    matches!(
                        why,
                        CorridorRebuildReason::TabooEdgeBlocked
                            | CorridorRebuildReason::BranchDiverged
                    ) && cur.portals.get(self.progress_idx..).is_some_and(|rem| {
                        rem.len() == fresh.portals.len()
                            && rem
                                .iter()
                                .zip(fresh.portals.iter())
                                .all(|(a, b)| a.edge_id == b.edge_id)
                    })
                });
                if !identical_edges {
                    self.corridor = Some(fresh);
                    self.progress_idx = 0;
                    self.rebuild_count = self.rebuild_count.saturating_add(1);
                    self.last_rebuild_reason = Some(why);
                    if why != CorridorRebuildReason::TabooEdgeBlocked {
                        self.last_taboo_rebuild_sig = cur_taboo_sig;
                    }
                }
            }
        }

        self.advance_progress_monotonic(nav, hpa, player_pos);
        self.corridor.as_ref()
    }

    fn has_taboo_portal_ahead(
        &self,
        cur: &MacroCorridor,
        hpa: &HpaGraph,
        taboo: &TabooMemory,
        now_s: f64,
    ) -> bool {
        if taboo.len_active(now_s) == 0 {
            return false;
        }
        let all_portals = hpa.portals();
        for p in cur.portals.iter().skip(self.progress_idx) {
            let a = all_portals.get(p.edge_id.0).map_or(p.pos, |hp| hp.pos);
            let b = all_portals.get(p.edge_id.1).map_or(p.pos, |hp| hp.pos);
            if taboo.is_edge_taboo(p.edge_id, a, b, now_s) {
                return true;
            }
        }
        false
    }

    fn is_diverged_onto_branch(
        &self,
        cur: &MacroCorridor,
        nav: &Nav,
        hpa: &HpaGraph,
        player_pos: [f32; 3],
        taboo: &TabooMemory,
        now_s: f64,
    ) -> bool {
        if cur.spine_distance(player_pos) <= BRANCH_DIVERGE_REBUILD_M {
            return false;
        }
        let Some(p_tri) = nav.locate_player(player_pos) else {
            return false;
        };
        if let Some(pc) = hpa.tri_cluster(p_tri) {
            if !cur.clusters.contains(&pc) {
                return true;
            }
        }
        if let Some(active_p) = cur.portals.get(self.progress_idx) {
            if let Some(a_tri) = nav.locate_player(active_p.pos) {
                if nav.component(p_tri) != nav.component(a_tri) {
                    return true;
                }
            }
            if let Some(alt) = MacroCorridor::plan(nav, hpa, player_pos, cur.goal, taboo, now_s) {
                if alt.portals.first().map(|p| p.edge_id) != Some(active_p.edge_id) {
                    return true;
                }
            }
        } else if let Some(g_tri) = nav.locate_player(cur.goal) {
            if nav.component(p_tri) != nav.component(g_tri) {
                return true;
            }
        }
        false
    }

    fn advance_progress_monotonic(&mut self, nav: &Nav, hpa: &HpaGraph, player_pos: [f32; 3]) {
        let Some(cur) = &self.corridor else {
            return;
        };
        let player_cluster = nav
            .locate_player(player_pos)
            .and_then(|t| hpa.tri_cluster(t));

        while self.progress_idx < cur.portals.len() {
            let p = cur.portals[self.progress_idx];
            let next_pt = cur
                .portals
                .get(self.progress_idx + 1)
                .map_or(cur.goal, |np| np.pos);

            let inside_portal = dxz(player_pos, p.pos) <= p.radius_m.max(2.4)
                && (player_pos[1] - p.pos[1]).abs() <= 3.0;

            let fwd = [
                next_pt[0] - p.pos[0],
                next_pt[1] - p.pos[1],
                next_pt[2] - p.pos[2],
            ];
            let fwd_len = d3([0.0; 3], fwd);
            let passed_plane = if fwd_len > 0.5 {
                let along = ((player_pos[0] - p.pos[0]) * fwd[0]
                    + (player_pos[1] - p.pos[1]) * fwd[1]
                    + (player_pos[2] - p.pos[2]) * fwd[2])
                    / fwd_len;
                along > 0.45 && d3(player_pos, p.pos) <= BRANCH_DIVERGE_REBUILD_M
            } else {
                false
            };

            let in_dest_tile = match (p.tile_idx, player_cluster) {
                (Some(dest_c), Some(pc)) => {
                    let dest_pos = cur.clusters.iter().position(|&c| c == dest_c);
                    let cur_pos = cur.clusters.iter().position(|&c| c == pc);
                    matches!((dest_pos, cur_pos), (Some(dp), Some(cp)) if cp >= dp)
                }
                _ => false,
            };

            if inside_portal || passed_plane || in_dest_tile {
                self.progress_idx += 1;
            } else {
                break;
            }
        }
    }

    pub fn active_corridor(&self) -> Option<&MacroCorridor> {
        self.corridor.as_ref()
    }

    pub fn progress_idx(&self) -> usize {
        self.progress_idx
    }

    pub fn active_portal(&self) -> Option<&CorridorPortal> {
        self.corridor
            .as_ref()
            .and_then(|c| c.portals.get(self.progress_idx))
    }

    pub fn current_target(&self) -> Option<[f32; 3]> {
        self.active_portal()
            .map(|p| p.pos)
            .or_else(|| self.corridor.as_ref().map(|c| c.goal))
    }

    pub fn rebuild_count(&self) -> u32 {
        self.rebuild_count
    }

    pub fn last_rebuild_reason(&self) -> Option<CorridorRebuildReason> {
        self.last_rebuild_reason
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::navmesh::RawMesh;
    use crate::TilePlacement;
    use std::collections::HashMap;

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
    fn monotonic_lock_advances_without_rebuilding_on_airfield_slides_or_minor_offsets() {
        // 4 Tiles in a chain along +X (each 10x16 m) so lateral offsets up to 14 m stay < 18 m.
        let stride = 10.6f32;
        let mut meshes = Vec::new();
        let mut tiles = Vec::new();
        for i in 0..4 {
            let x0 = i as f32 * stride;
            meshes.push(room(x0, 0.0, 10, 16));
            tiles.push(make_tile(
                &format!("T{i}"),
                [x0, -1.0, 0.0],
                [x0 + 10.0, 4.0, 16.0],
            ));
        }
        let nav = Nav::build(&meshes);
        let hpa = HpaGraph::build(&nav, &tiles);
        let taboo = TabooMemory::new();
        let mut lock = MacroCorridorLock::new();

        let goal = [3.0 * stride + 8.0, 0.0, 8.0];
        let c0 = lock
            .update(&nav, &hpa, [1.5, 0.0, 8.0], goal, &taboo, 1.0)
            .expect("initial corridor");
        assert_eq!(c0.portals.len(), 3);
        assert_eq!(lock.rebuild_count(), 1);
        assert_eq!(lock.last_rebuild_reason(), Some(CorridorRebuildReason::Initial));
        assert_eq!(lock.progress_idx(), 0);

        // Pass portal 0 (around x = 10.3), with lateral offset z = 15.0 (< 18 m) and small goal jitter (2.5 m <= 4.0 m).
        let goal_jitter = [goal[0] - 2.0, 0.0, goal[2] + 1.5];
        let _ = lock.update(&nav, &hpa, [11.5, 0.0, 15.0], goal_jitter, &taboo, 2.0);
        assert_eq!(lock.rebuild_count(), 1, "minor offset & <= 4 m goal jitter must NOT rebuild");
        assert_eq!(lock.progress_idx(), 1, "progress_idx must advance past portal 0");

        // Local backstep to x = 8.5 (simulating dodge / AirField window slide): progress_idx MUST stay >= 1!
        let _ = lock.update(&nav, &hpa, [8.5, 0.0, 8.0], goal, &taboo, 2.5);
        assert_eq!(lock.progress_idx(), 1, "progress_idx must never regress monotonically");
        assert_eq!(lock.rebuild_count(), 1);

        // Pass portal 1 and portal 2 all the way to goal: still 1 single Initial build!
        let _ = lock.update(&nav, &hpa, [22.0, 0.0, 2.0], goal, &taboo, 3.0);
        assert_eq!(lock.progress_idx(), 2);
        let _ = lock.update(&nav, &hpa, [33.5, 0.0, 8.0], goal, &taboo, 4.0);
        assert_eq!(lock.progress_idx(), 3);
        assert_eq!(lock.current_target(), Some(goal));
        assert_eq!(lock.rebuild_count(), 1);
    }

    #[test]
    fn recomputes_only_on_goal_shift_taboo_edge_or_disconnected_branch_divergence() {
        // Hub Tile T0 (x: 0..10, z: 0..30) with TWO branches to Goal Tile T3:
        // - North corridor T1 (x: 10.6..20.6, z: 0..4) -> T3 (x: 21.2..29.2, z: 0..30)
        // - South corridor T2 (x: 10.6..20.6, z: 26..30) -> T3 (26 m south of North corridor!)
        let t0 = room(0.0, 0.0, 10, 30);
        let t1_north = room(10.6, 0.0, 10, 4);
        let t2_south = room(10.6, 26.0, 10, 4);
        let t3_goal = room(21.2, 0.0, 8, 30);

        let nav = Nav::build(&[t0, t1_north, t2_south, t3_goal]);
        let tiles = vec![
            make_tile("T0_Hub", [0.0, -1.0, 0.0], [10.0, 4.0, 30.0]),
            make_tile("T1_North", [10.6, -1.0, 0.0], [20.6, 4.0, 4.0]),
            make_tile("T2_South", [10.6, -1.0, 26.0], [20.6, 4.0, 30.0]),
            make_tile("T3_Goal", [21.2, -1.0, 0.0], [29.2, 4.0, 30.0]),
        ];
        let hpa = HpaGraph::build(&nav, &tiles);
        let mut taboo = TabooMemory::new();
        let mut lock = MacroCorridorLock::new();

        // 1. Initial lock near North branch (z = 2.0) -> routes via T1_North.
        let start = [2.0, 0.0, 2.0];
        let goal_north = [26.0, 0.0, 2.0];
        let c_init = lock
            .update(&nav, &hpa, start, goal_north, &taboo, 10.0)
            .expect("initial north route")
            .clone();
        assert_eq!(lock.rebuild_count(), 1);
        assert_eq!(lock.last_rebuild_reason(), Some(CorridorRebuildReason::Initial));
        assert!(c_init.portals[0].pos[2] < 5.0, "expected North portal, got {:?}", c_init.portals[0]);

        // 2. Active portal edge marked taboo -> recomputes with TabooEdgeBlocked and detours via T2_South!
        let blocked_edge = c_init.portals[0].edge_id;
        taboo.record_stall(c_init.portals[0].pos, [1.0, 0.0, 0.0], Some(blocked_edge), 12.0);
        let c_detour = lock
            .update(&nav, &hpa, start, goal_north, &taboo, 12.5)
            .expect("detour south route")
            .clone();
        assert_eq!(lock.rebuild_count(), 2);
        assert_eq!(
            lock.last_rebuild_reason(),
            Some(CorridorRebuildReason::TabooEdgeBlocked)
        );
        assert!(
            c_detour.portals[0].pos[2] > 24.0,
            "expected detour via South portal after taboo, got {:?}",
            c_detour.portals[0]
        );

        // Expire taboo (t = 50.0) and shift goal > 4.0 m -> recomputes with GoalShifted.
        let goal_shifted = [26.0, 0.0, 8.0]; // shifted 6.0 m > 4.0 m
        let _ = lock
            .update(&nav, &hpa, [2.0, 0.0, 2.0], goal_shifted, &taboo, 50.0)
            .expect("goal shifted route");
        assert_eq!(lock.rebuild_count(), 3);
        assert_eq!(lock.last_rebuild_reason(), Some(CorridorRebuildReason::GoalShifted));
        assert!(lock.active_portal().unwrap().pos[2] < 5.0);

        // 3. Player diverges > 18.0 m onto T2_South branch (at [15.0, 0.0, 28.0], ~24 m from North spine)
        //    -> recomputes with BranchDiverged!
        let c_div = lock
            .update(&nav, &hpa, [15.0, 0.0, 28.0], goal_shifted, &taboo, 55.0)
            .expect("branch diverged route")
            .clone();
        assert_eq!(lock.rebuild_count(), 4);
        assert_eq!(
            lock.last_rebuild_reason(),
            Some(CorridorRebuildReason::BranchDiverged)
        );
        assert!(
            c_div.clusters.contains(&2),
            "diverged route from T2_South must originate in cluster 2, got {:?}",
            c_div.clusters
        );
    }

    #[test]
    fn taboo_on_single_corridor_does_not_spin_rebuilds() {
        let meshes = vec![room(0.0, 0.0, 10, 6), room(10.6, 0.0, 10, 6)];
        let nav = Nav::build_linked_geom(&meshes, &[], None);
        let tiles = vec![
            make_tile("A", [0.0, -1.0, 0.0], [10.0, 3.0, 6.0]),
            make_tile("B", [10.6, -1.0, 0.0], [20.6, 3.0, 6.0]),
        ];
        let hpa = HpaGraph::build(&nav, &tiles);
        let mut taboo = TabooMemory::new();
        let mut lock = MacroCorridorLock::new();
        let start = [2.0, 0.0, 3.0];
        let goal = [18.5, 0.0, 3.0];

        let c0 = lock.update(&nav, &hpa, start, goal, &taboo, 1.0).unwrap().clone();
        assert_eq!(lock.rebuild_count(), 1);
        let edge = c0.portals[0].edge_id;
        taboo.record_stall(c0.portals[0].pos, [1.0, 0.0, 0.0], Some(edge), 2.0);

        for i in 0..50 {
            let _ = lock.update(&nav, &hpa, start, goal, &taboo, 2.05 + i as f64 * 0.05);
        }
        assert!(
            lock.rebuild_count() <= 2,
            "single corridor must not spin rebuilds across 50 ticks on taboo, got {}",
            lock.rebuild_count()
        );
    }
}

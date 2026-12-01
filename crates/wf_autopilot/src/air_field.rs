//! Layer 1: Two-level 3D cost-to-go (`HpaGraph` macro portal + local-tile 3D `AirField`).

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use wf_spatial::d3;
use wf_spatial::hpa::HpaGraph;
use wf_spatial::navmesh::Nav;
use wf_spatial::physx::{Capsule, DynamicObstacle, DynamicObstacleKind, Geometry, WorldClearance};
use wf_spatial::TilePlacement;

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

/// True when `bridge_pt` (on another NavMesh component) is actually reachable from `actual_pos`
/// without phasing through a solid floor slab or wall (e.g. `ace383b0` spawn platform directly
/// above a `-6.3 m` basement corridor). Allows stepping over a waist railing and dropping down.
fn bridge_point_reachable(actual_pos: [f32; 3], bridge_pt: [f32; 3], geom: Option<&Geometry>) -> bool {
    let Some(g) = geom else { return true };
    let head = [actual_pos[0], actual_pos[1] + 1.15, actual_pos[2]];
    let b_head = [bridge_pt[0], bridge_pt[1] + 1.15, bridge_pt[2]];
    if g.raycast(head, b_head).is_none() {
        return true;
    }
    let over = [bridge_pt[0], actual_pos[1].max(bridge_pt[1]) + 1.15, bridge_pt[2]];
    g.raycast(head, over).is_none() && g.raycast(over, b_head).is_none()
}

/// Locates the true walkable NavMesh floor underneath `p` without ever snapping upward through
/// solid ceilings/catwalks onto an upper deck (which causes 25 m backwards staircase ping-pong).
fn locate_tas_floor(nav: &Nav, geom: Option<&Geometry>, p: [f32; 3]) -> Option<u32> {
    if let Some(t) = nav.locate_floor_below(p, 0.85, 2.8, 4.0) {
        return Some(t);
    }
    if let Some(g) = geom {
        let a = [p[0], p[1] + 0.45, p[2]];
        let b = [p[0], p[1] - 24.0, p[2]];
        if let Some(t_hit) = g.raycast(a, b) {
            let floor_y = a[1] + (b[1] - a[1]) * t_hit;
            if let Some(tri) = nav.locate_floor_below([p[0], floor_y, p[2]], 0.9, 1.8, 4.0) {
                return Some(tri);
            }
        }
    }
    nav.locate_floor_below(p, 0.85, 30.0, 4.0)
        .or_else(|| nav.locate_floor_below(p, 0.85, 4.0, 8.0))
        .or_else(|| nav.locate_player(p))
}

/// Resolves a guaranteed-walkable NavMesh A* corridor from `anchor` toward `goal`, advancing
/// strictly forward from the polyline vertex closest to `actual_pos` so airborne leaps past a
/// doorway or balcony railing never pull `local_goal` backwards behind the agent.
fn resolve_nav_corridor(
    nav: &Nav,
    geom: Option<&Geometry>,
    actual_pos: [f32; 3],
    anchor: [f32; 3],
    goal: [f32; 3],
    speed: f32,
    max_walk_m: f32,
) -> Option<(MacroTarget, Vec<[f32; 3]>)> {
    let st = locate_tas_floor(nav, geom, anchor)?;
    let st_comp = nav.component(st);
    let mut resolved: Option<(u32, [f32; 3])> = nav
        .locate(goal)
        .filter(|&t| nav.component(t) == st_comp)
        .map(|t| (t, goal))
        .or_else(|| nav.nearest_in_clear(goal, st_comp, None, 30.0, geom, true));

    if resolved.is_none() {
        if let Some(gt_other) = nav.locate(goal).or_else(|| nav.locate_player(goal)) {
            let gt_comp = nav.component(gt_other);
            if gt_comp != st_comp {
                if let Some((_, bridge_pt)) = nav.nearest_in_clear(actual_pos, gt_comp, None, 45.0, geom, true) {
                    if d3(actual_pos, bridge_pt) <= 14.0 && bridge_point_reachable(actual_pos, bridge_pt, geom) {
                        let tgt = [bridge_pt[0], bridge_pt[1] + 0.6, bridge_pt[2]];
                        return Some((
                            MacroTarget { local_goal: tgt, macro_rem_s: d3(tgt, goal) / speed, via_portal: true },
                            vec![actual_pos, tgt],
                        ));
                    }
                }
            }
        }
        if let Some((ft, fpt)) = nav.nearest_in_clear(goal, st_comp, None, 500.0, geom, true) {
            if d3(fpt, actual_pos) > 2.0 {
                resolved = Some((ft, fpt));
            }
        }
    }

    let (gt, eff_goal) = resolved?;
    let search = nav.search_avoiding_portal_ex(
        st,
        anchor,
        &[],
        0.0,
        0.0,
        None,
        None,
        None,
        Some((gt, eff_goal)),
    );
    let (total_cost, end_node) = nav.cost(&search, gt, eff_goal)?;
    if total_cost < 4.5 && d3(actual_pos, goal) < 8.0 {
        return Some((
            MacroTarget { local_goal: goal, macro_rem_s: 0.0, via_portal: false },
            vec![actual_pos, goal],
        ));
    }
    let raw = nav.path_raw(&search, end_node, eff_goal);
    if raw.pts.is_empty() {
        return None;
    }
    // Only advance `closest_i` along the initial walkable prefix (`<= 12 m` arc length on the
    // same floor with clear 3D LOS) so U-turn staircases passing underneath `actual_pos` never
    // skip straight through a solid floor slab!
    let mut closest_i = 0usize;
    let mut best_d = d3(actual_pos, raw.pts[0]);
    let mut prefix_arc = 0.0f32;
    for i in 1..raw.pts.len() {
        prefix_arc += d3(raw.pts[i - 1], raw.pts[i]);
        if prefix_arc > 12.0 {
            break;
        }
        let pt = raw.pts[i];
        if (pt[1] - actual_pos[1]).abs() <= 2.5 && has_portal_los(actual_pos, pt, geom) {
            let d = d3(actual_pos, pt);
            if d < best_d {
                best_d = d;
                closest_i = i;
            }
        }
    }
    let mut acc = 0.0f32;
    let mut chosen = raw.pts[closest_i];
    let mut pts = Vec::with_capacity(16);
    pts.push([chosen[0], chosen[1] + 0.6, chosen[2]]);
    for w in raw.pts[closest_i..].windows(2) {
        acc += d3(w[0], w[1]);
        chosen = w[1];
        pts.push([chosen[0], chosen[1] + 0.6, chosen[2]]);
        if (acc >= max_walk_m && d3(actual_pos, chosen) >= 8.0) || d3(actual_pos, chosen) >= 28.0 {
            break;
        }
    }
    let tgt = if d3(actual_pos, chosen) < 4.5 && d3(chosen, eff_goal) < 1.0 {
        goal
    } else {
        [chosen[0], chosen[1] + 0.6, chosen[2]]
    };
    // Keep `macro_rem_s` on the same Euclidean scale as HPA portal targets so transitions
    // between direct-LOS portals and NavMesh-corridor bends never create synthetic +9 s cost cliffs.
    let rem_m = d3(tgt, goal);
    Some((
        MacroTarget {
            local_goal: tgt,
            macro_rem_s: rem_m / speed,
            via_portal: true,
        },
        pts,
    ))
}

/// Selects the active local target using `HpaGraph` macro corridor when available.
///
/// Handles off-mesh objective markers and disconnected navmesh components (matching `router.rs`):
/// 1. Snap `goal` onto `start`'s connected component within `30 m` when off-mesh / on a ledge island.
/// 2. Otherwise bridge `start` into `goal`'s component if close (`<= 14 m`), or route to the
///    closest frontier of `start`'s component toward `goal` so HPA* still follows real rooms/doors.
pub fn select_macro_target(
    nav: Option<&Nav>,
    hpa: Option<&HpaGraph>,
    geom: Option<&Geometry>,
    start: [f32; 3],
    goal: [f32; 3],
    profile: MovementProfile,
) -> MacroTarget {
    select_macro_target_anchored(nav, hpa, geom, start, start, goal, profile).0
}

/// Straight-line 3D visibility check from chest height (`+1.15 m`) to a portal/waypoint (`+0.55 m`),
/// preventing HPA portal selection from jumping through solid floor slabs or U-turn walls.
#[inline]
fn has_portal_los(from: [f32; 3], to: [f32; 3], geom: Option<&Geometry>) -> bool {
    let Some(g) = geom else { return true };
    let eye = [from[0], from[1] + 1.15, from[2]];
    let tgt = [to[0], to[1] + 0.55, to[2]];
    g.raycast(eye, tgt).is_none()
}

/// Returns `Some((edge_top, drop_landing))` when a full player-width (`r = 0.52 m`) open balcony
/// edge / drop shaft exists within 4 m horizontally at head height (`y + 1.2 m`, clearing waist
/// railings) down to a walkable NavMesh floor on `st_comp` near `bot_y`.
fn find_nearby_drop_opening(
    pos: [f32; 3],
    bot_y: f32,
    st_comp: u32,
    nav: &Nav,
    geom: Option<&Geometry>,
) -> Option<([f32; 3], [f32; 3])> {
    let Some(g) = geom else {
        return Some(([pos[0], pos[1] + 0.6, pos[2]], [pos[0], bot_y + 0.6, pos[2]]));
    };
    let cap = wf_spatial::physx::Capsule { radius: 0.52, height: 1.20 };
    let head = [pos[0], pos[1] + 1.15, pos[2]];
    const DIRS: [[f32; 2]; 8] = [
        [1.0, 0.0],
        [-1.0, 0.0],
        [0.0, 1.0],
        [0.0, -1.0],
        [0.707, 0.707],
        [-0.707, 0.707],
        [0.707, -0.707],
        [-0.707, -0.707],
    ];
    for &dist in &[2.0f32, 4.0, 6.0] {
        for [dx, dz] in DIRS {
            let edge = [pos[0] + dx * dist, pos[1] + 1.15, pos[2] + dz * dist];
            if g.capsule_sweep(head, edge, cap).is_none() {
                let drop_end = [edge[0], bot_y + 0.35, edge[2]];
                if g.capsule_sweep(edge, drop_end, cap).is_none()
                    && nav
                        .locate_floor_below([edge[0], bot_y + 0.9, edge[2]], 0.6, 2.2, 1.8)
                        .is_some_and(|t| nav.component(t) == st_comp)
                {
                    return Some((edge, [edge[0], bot_y + 0.6, edge[2]]));
                }
            }
        }
    }
    None
}

/// Resolves the best NavMesh goal triangle `(gt, eff_goal)` reachable from start triangle `st`.
fn resolve_goal_on_component(
    nav: &Nav,
    geom: Option<&Geometry>,
    st: u32,
    actual_pos: [f32; 3],
    goal: [f32; 3],
) -> Option<(u32, [f32; 3])> {
    let st_comp = nav.component(st);
    let direct = nav
        .locate(goal)
        .filter(|&t| nav.component(t) == st_comp)
        .map(|t| (t, goal))
        .or_else(|| nav.nearest_in_clear(goal, st_comp, None, 30.0, geom, true));
    if direct.is_some() {
        return direct;
    }
    nav.nearest_in_clear(goal, st_comp, None, 500.0, geom, true)
        .filter(|&(_, fpt)| d3(fpt, actual_pos) > 2.0)
}

fn select_macro_target_anchored(
    nav: Option<&Nav>,
    hpa: Option<&HpaGraph>,
    geom: Option<&Geometry>,
    actual_pos: [f32; 3],
    anchor: [f32; 3],
    goal: [f32; 3],
    profile: MovementProfile,
) -> (MacroTarget, Vec<[f32; 3]>) {
    let speed = profile.air_speed_m_s().max(1.0);
    if let (Some(nav), Some(hpa)) = (nav, hpa) {
        if let Some(st) = locate_tas_floor(nav, geom, anchor) {
            let eff_anchor = anchor;
            let st_comp = nav.component(st);
            let mut resolved: Option<(u32, [f32; 3])> = nav
                .locate(goal)
                .filter(|&t| nav.component(t) == st_comp)
                .map(|t| (t, goal))
                .or_else(|| nav.nearest_in_clear(goal, st_comp, None, 30.0, geom, true));

            if resolved.is_none() {
                if let Some(gt_other) = nav.locate(goal).or_else(|| nav.locate_player(goal)) {
                    let gt_comp = nav.component(gt_other);
                    if gt_comp != st_comp {
                        if let Some((_, bridge_pt)) = nav.nearest_in_clear(actual_pos, gt_comp, None, 45.0, geom, true) {
                            if d3(actual_pos, bridge_pt) <= 14.0 && bridge_point_reachable(actual_pos, bridge_pt, geom) {
                                let tgt = [bridge_pt[0], bridge_pt[1] + 0.6, bridge_pt[2]];
                                return (
                                    MacroTarget {
                                        local_goal: tgt,
                                        macro_rem_s: d3(tgt, goal) / speed,
                                        via_portal: true,
                                    },
                                    Vec::new(),
                                );
                            }
                        }
                    }
                }
                // Route through real rooms to the frontier of `st_comp` closest to `goal`.
                if let Some((ft, fpt)) = nav.nearest_in_clear(goal, st_comp, None, 500.0, geom, true) {
                    if d3(fpt, actual_pos) > 2.0 {
                        resolved = Some((ft, fpt));
                    }
                }
            }

            // Balcony drop-off shortcut: if we are on an upper balcony whose NavMesh routes
            // > 20 m backwards to stairs while a lower floor 2..10 m below on the SAME connected
            // component (reachable through an open drop edge within 5 m) has a genuinely shorter
            // total cost to `goal`, drop straight down instead of running 60 m backwards to stairs.
            let chosen_corridor = resolved
                .and_then(|(gt, eff_goal)| hpa.query_macro_corridor(nav, st, eff_anchor, gt, eff_goal));
            let top_total_cost = match (resolved, chosen_corridor.as_ref()) {
                (Some((_, eff_top)), Some(c)) => c.estimated_cost + d3(eff_top, goal),
                _ => f32::INFINITY,
            };
            if let Some(st_bot) = nav.locate_floor_below([anchor[0], anchor[1] - 2.0, anchor[2]], 0.35, 8.5, 7.0) {
                if st_bot != st && nav.component(st_bot) == st_comp {
                    if let Some(bot_pt) = nav.tri_center(st_bot) {
                        if bot_pt[1] < actual_pos[1] - 1.8 {
                            if let Some((edge_top, drop_landing)) =
                                find_nearby_drop_opening(actual_pos, bot_pt[1], st_comp, nav, geom)
                            {
                                if let Some((gt_bot, eff_bot)) = resolve_goal_on_component(nav, geom, st_bot, actual_pos, goal) {
                                    if let Some(corr_bot) = hpa.query_macro_corridor(nav, st_bot, bot_pt, gt_bot, eff_bot) {
                                        let bot_total_cost = corr_bot.estimated_cost + d3(eff_bot, goal);
                                        if bot_total_cost + 15.0 < top_total_cost {
                                            // Target the verified open drop landing directly below the
                                            // hole so we fall straight onto the lower floor instead of
                                            // launching horizontally across the shaft onto the far rim!
                                            return (
                                                MacroTarget {
                                                    local_goal: drop_landing,
                                                    macro_rem_s: d3(drop_landing, goal) / speed,
                                                    via_portal: true,
                                                },
                                                vec![actual_pos, edge_top, drop_landing],
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if let Some((_, eff_goal)) = resolved {
                if let Some(corridor) = chosen_corridor {
                    let portal_pts: Vec<[f32; 3]> = corridor
                        .portal_nodes
                        .iter()
                        .filter_map(|&node| {
                            hpa.portals()
                                .iter()
                                .find(|pt| pt.nav_node == node)
                                .map(|pt| [pt.pos[0], pt.pos[1] + 0.6, pt.pos[2]])
                        })
                        .collect();
                    let eff_air = [eff_goal[0], eff_goal[1] + 0.6, eff_goal[2]];
                    let min_pd = if d3(actual_pos, goal) > 18.0 { 9.5 } else { 4.5 };
                    // Only jump ahead to a closer later portal when clear 3D LOS exists (e.g. after
                    // dropping into an open atrium), NEVER skipping stairs through solid floors/walls!
                    let mut start_i = 0usize;
                    if let Some(&first_pt) = portal_pts.first() {
                        let mut best_d = d3(actual_pos, first_pt);
                        for (i, &pt) in portal_pts.iter().enumerate().skip(1) {
                            let d = d3(actual_pos, pt);
                            if d < best_d && has_portal_los(actual_pos, pt, geom) {
                                best_d = d;
                                start_i = i;
                            }
                        }
                    }
                    for i in start_i..portal_pts.len() {
                        let portal_air = portal_pts[i];
                        let pd = d3(actual_pos, portal_air);
                        let portal_visible = has_portal_los(actual_pos, portal_air, geom);
                        if pd < min_pd && (pd < 3.0 || portal_visible) {
                            continue;
                        }
                        // Skip portals the agent has already flown past toward a visible next point.
                        let next_pt = portal_pts.get(i + 1).copied().unwrap_or(eff_air);
                        let seg = [
                            next_pt[0] - portal_air[0],
                            next_pt[1] - portal_air[1],
                            next_pt[2] - portal_air[2],
                        ];
                        let rel = [
                            actual_pos[0] - portal_air[0],
                            actual_pos[1] - portal_air[1],
                            actual_pos[2] - portal_air[2],
                        ];
                        if rel[0] * seg[0] + rel[1] * seg[1] + rel[2] * seg[2] > 0.0
                            && d3(actual_pos, next_pt) < d3(portal_air, next_pt)
                            && has_portal_los(actual_pos, next_pt, geom)
                        {
                            continue;
                        }
                        // Jump straight to the HPA portal ONLY when within 28 m AND directly visible
                        // in 3D air; when obstructed by a floor slab, U-turn staircase, or wall
                        // (e.g. whole-tile HPA clusters in `f88667d3`/`52d914af`/`f1cc963b`), fall
                        // through to exact NavMesh A* corridor waypoints + polyline bbox expansion!
                        if pd <= 28.0 && portal_visible {
                            let rem_m = d3(portal_air, goal);
                            return (
                                MacroTarget {
                                    local_goal: portal_air,
                                    macro_rem_s: rem_m / speed,
                                    via_portal: true,
                                },
                                Vec::new(),
                            );
                        }
                        break;
                    }
                    // Same cluster or past final portal: jump directly ONLY if visible or very close,
                    // otherwise follow exact NavMesh A* corridor waypoints around internal walls/stairs.
                    if portal_pts.is_empty() || d3(actual_pos, eff_goal) <= 28.0 {
                        let near_snapped = d3(actual_pos, eff_goal) < 4.5;
                        let use_snapped = d3(eff_goal, goal) > 0.5 && !near_snapped;
                        let tgt = if use_snapped { eff_air } else { goal };
                        if d3(actual_pos, tgt) <= 6.0 || has_portal_los(actual_pos, tgt, geom) {
                            return (
                                MacroTarget {
                                    local_goal: tgt,
                                    macro_rem_s: d3(tgt, goal) / speed,
                                    via_portal: use_snapped,
                                },
                                Vec::new(),
                            );
                        }
                    }
                }
                // Exact NavMesh A* corridor waypoint + polyline for multi-floor/U-turn rooms & bends.
                if let Some((mt, pts)) = resolve_nav_corridor(nav, geom, actual_pos, eff_anchor, goal, speed, 26.0) {
                    return (mt, pts);
                }
            }
        }
    }
    (MacroTarget { local_goal: goal, macro_rem_s: 0.0, via_portal: false }, Vec::new())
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
    /// using 18-connected reverse Dijkstra with `WorldClearance` sphere-skip + exact `capsule_sweep`.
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
        Self::build_with_macro_anchor(start, start, goal, profile, geom, clearance, nav, hpa, tiles, dynamics, pits)
    }

    /// Variant of [`AirField::build`] allowing an explicit `macro_anchor` (e.g. last grounded position
    /// while airborne over a multi-floor gap) for macro `Nav`/`HpaGraph` lookup so mid-air jumps never
    /// snap down to a basement floor and reverse the corridor.
    #[allow(clippy::too_many_arguments)]
    pub fn build_with_macro_anchor(
        start: [f32; 3],
        macro_anchor: [f32; 3],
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
        let (macro_t, macro_corridor) = select_macro_target_anchored(nav, hpa, geom, start, macro_anchor, goal, profile);
        let speed = profile.air_speed_m_s().max(1.0);

        // Clamp local goal inside our ~42 m local box if the single-tile direct goal is farther away.
        // Snap the clamped point onto the player's NavMesh component when possible so it never lands in solid rock.
        let local_goal = macro_t.local_goal;
        let to_g = [local_goal[0] - start[0], local_goal[1] - start[1], local_goal[2] - start[2]];
        let dist_g = (to_g[0] * to_g[0] + to_g[1] * to_g[1] + to_g[2] * to_g[2]).sqrt();
        let (eff_goal, extra_rem_s) = if dist_g > Self::MAX_SPAN_XZ - 8.0 {
            let max_r = Self::MAX_SPAN_XZ - 8.0;
            let k = max_r / dist_g;
            let raw_clamped = [start[0] + to_g[0] * k, start[1] + to_g[1] * k, start[2] + to_g[2] * k];
            let clamped = nav
                .and_then(|n| {
                    let st = locate_tas_floor(n, geom, start)?;
                    let comp = n.component(st);
                    n.nearest_in_clear(raw_clamped, comp, None, 12.0, geom, true)
                        .map(|(_, p)| [p[0], p[1] + 0.6, p[2]])
                })
                .unwrap_or(raw_clamped);
            (clamped, d3(clamped, local_goal) / speed)
        } else {
            (local_goal, 0.0)
        };
        let macro_rem_s = macro_t.macro_rem_s + extra_rem_s;

        let af = Self::build_grid(
            start,
            eff_goal,
            macro_rem_s,
            profile,
            geom,
            clearance,
            tiles,
            dynamics,
            pits,
            &macro_corridor,
            false,
            t0,
        );
        if af.finite_cost(start).is_some() {
            return af;
        }
        if !macro_corridor.is_empty() {
            return Self::build_grid(
                start,
                eff_goal,
                macro_rem_s,
                profile,
                geom,
                clearance,
                tiles,
                dynamics,
                pits,
                &macro_corridor,
                true,
                t0,
            );
        }

        // Recovery for U-turn rooms (e.g. HPA portal sitting behind a solid wall whose real corridor
        // exited our ±6 m local box) and narrow doorways straddling 1.5 m voxels: follow the exact
        // walkable NavMesh A* corridor polyline so `AirField` NEVER points straight into a solid wall.
        if let Some(n) = nav {
            let nav_res = resolve_nav_corridor(n, geom, start, macro_anchor, goal, speed, 20.0)
                .or_else(|| resolve_nav_corridor(n, geom, start, start, goal, speed, 20.0));
            if let Some((mt, pts)) = nav_res {
                let af2 = Self::build_grid(
                    start,
                    mt.local_goal,
                    mt.macro_rem_s,
                    profile,
                    geom,
                    clearance,
                    tiles,
                    dynamics,
                    pits,
                    &pts,
                    false,
                    t0,
                );
                if af2.finite_cost(start).is_some() {
                    return af2;
                }
                return Self::build_grid(
                    start,
                    mt.local_goal,
                    mt.macro_rem_s,
                    profile,
                    geom,
                    clearance,
                    tiles,
                    dynamics,
                    pits,
                    &pts,
                    true,
                    t0,
                );
            }
        }
        af
    }

    #[allow(clippy::too_many_arguments)]
    fn build_grid(
        start: [f32; 3],
        eff_goal: [f32; 3],
        macro_rem_s: f32,
        profile: MovementProfile,
        geom: Option<&Geometry>,
        clearance: Option<&WorldClearance>,
        tiles: &[TilePlacement],
        dynamics: &[DynamicObstacle],
        pits: &[RespawnPit],
        corridor_pts: &[[f32; 3]],
        seed_corridor: bool,
        t0: Instant,
    ) -> Self {
        let step = Self::DEFAULT_STEP;
        let speed = profile.air_speed_m_s().max(1.0);
        let cap = profile.capsule(false);
        let is_flight = matches!(
            profile,
            MovementProfile::Flight3D | MovementProfile::TitaniaFlight | MovementProfile::WukongCloud
        );
        let can_climb = profile.can_climb_free();

        // Compute tight bounding box around start..eff_goal (+ any NavMesh corridor bend),
        // optionally informed by current tile.
        let tile_hint = tiles.iter().find(|t| t.contains_world(start, 1.0));
        let mut lo = [
            start[0].min(eff_goal[0]) - 6.0,
            start[1].min(eff_goal[1]) - 3.5,
            start[2].min(eff_goal[2]) - 6.0,
        ];
        let mut hi = [
            start[0].max(eff_goal[0]) + 6.0,
            start[1].max(eff_goal[1]) + 6.5,
            start[2].max(eff_goal[2]) + 6.0,
        ];
        for p in corridor_pts {
            lo[0] = lo[0].min(p[0] - 4.5);
            lo[1] = lo[1].min(p[1] - 2.5);
            lo[2] = lo[2].min(p[2] - 4.5);
            hi[0] = hi[0].max(p[0] + 4.5);
            hi[1] = hi[1].max(p[1] + 4.5);
            hi[2] = hi[2].max(p[2] + 4.5);
        }
        if let Some(tp) = tile_hint {
            if corridor_pts.is_empty() {
                for ax in 0..3 {
                    lo[ax] = lo[ax].max(tp.world_lo[ax] - 2.0).min(start[ax].min(eff_goal[ax]) - 2.5);
                    hi[ax] = hi[ax].min(tp.world_hi[ax] + 2.0).max(start[ax].max(eff_goal[ax]) + 2.5);
                }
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
                    // Subtract conservative 0.40 m voxel margin so sphere-skip is exact.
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
        // If the exact goal cell sits inside/on floor or wall geometry, also seed nearby open cells
        // so reverse Dijkstra never stalls at `visited_cells == 1`.
        if geom.is_some() && sample_clr(goal_idx, cell_pos(goal_c.0, goal_c.1, goal_c.2), &mut clr_cache) < 0.35 {
            for dy in 0..=2isize {
                let niy = goal_c.1 as isize + dy;
                if niy < 0 || niy >= ny as isize { continue; }
                for dz in -1..=1isize {
                    let niz = goal_c.2 as isize + dz;
                    if niz < 0 || niz >= nz as isize { continue; }
                    for dx in -1..=1isize {
                        let nix = goal_c.0 as isize + dx;
                        if nix < 0 || nix >= nx as isize || (dx == 0 && dy == 0 && dz == 0) { continue; }
                        let idx = to_idx(nix as usize, niy as usize, niz as usize);
                        let p = cell_pos(nix as usize, niy as usize, niz as usize);
                        if sample_clr(idx, p, &mut clr_cache) >= 0.25 {
                            let c0 = d3(p, eff_goal) / speed;
                            if c0 < cost[idx] {
                                cost[idx] = c0;
                                heap.push(HeapItem { cost: c0, idx: idx as u32 });
                            }
                        }
                    }
                }
            }
        }

        // Narrow-doorway / U-turn fallback: seed exact NavMesh corridor polyline into the 3D grid
        // so reverse Dijkstra has a continuous wall-following gradient even when 1.5 m cells straddle
        // a tight doorframe.
        if seed_corridor && corridor_pts.len() >= 2 {
            let mut rem_dist = 0.0f32;
            for w in corridor_pts.windows(2).rev() {
                let a = w[0];
                let b = w[1];
                let seg_len = d3(a, b);
                let steps = ((seg_len / 0.75).ceil() as usize).max(1);
                for k in 0..=steps {
                    let frac = k as f32 / steps as f32;
                    let p = [
                        b[0] + (a[0] - b[0]) * frac,
                        b[1] + (a[1] - b[1]) * frac,
                        b[2] + (a[2] - b[2]) * frac,
                    ];
                    let c_val = (rem_dist + seg_len * frac) / speed;
                    let cc = clamp_coord(p);
                    let idx = to_idx(cc.0, cc.1, cc.2);
                    if c_val < cost[idx] {
                        cost[idx] = c_val;
                        heap.push(HeapItem { cost: c_val, idx: idx as u32 });
                    }
                }
                rem_dist += seg_len;
            }
        }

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
                // Generous basin (~18 m) around start prevents artificial `+2.0 s` fallback cliffs
                // as the agent moves before the next rebuild.
                stop_cost = cur_c + 1.0;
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

                // Center corridors and doorways horizontally using chest-height clearance (`+1.10 m`),
                // avoiding floor-distance contamination that would otherwise push flat paths upward.
                let clear_bias = if cv < 1.10 && geom.is_some() {
                    let chest_p = [pv[0], pv[1] + 1.10, pv[2]];
                    let cw = clearance
                        .and_then(|wc| wc.clearance(chest_p))
                        .unwrap_or_else(|| geom.unwrap().point_distance(chest_p, 1.10));
                    if cw < 1.05 { 0.14 * (1.05 - cw) } else { 0.0 }
                } else {
                    0.0
                };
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

    /// Trilinearly interpolated local grid cost (without fallback cliff); `None` if no finite neighbor.
    pub fn finite_cost(&self, p: [f32; 3]) -> Option<f32> {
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
            return None;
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
        (w_sum > 1e-5).then(|| v_sum / w_sum + self.macro_rem_s)
    }

    /// Trilinearly interpolated 3D cost-to-go in seconds (`V(p)`), falling back smoothly outside the box.
    pub fn cost_to_go(&self, p: [f32; 3]) -> f32 {
        if let Some(v) = self.finite_cost(p) {
            return v;
        }
        let fx = (p[0] - self.origin[0]) / self.step - 0.5;
        let fy = (p[1] - self.origin[1]) / self.step - 0.5;
        let fz = (p[2] - self.origin[2]) / self.step - 0.5;
        let in_box = !(fx < -0.5
            || fy < -0.5
            || fz < -0.5
            || fx > (self.nx as f32 - 0.5)
            || fy > (self.ny as f32 - 0.5)
            || fz > (self.nz as f32 - 0.5));
        let penalty = if in_box { 2.0 } else { 0.0 };
        d3(p, self.local_goal) / self.speed + self.macro_rem_s + penalty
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
        let c0 = self.finite_cost(p0);
        let grad = |ax: usize| -> f32 {
            let mut qp = p0;
            let mut qm = p0;
            qp[ax] = (p0[ax] + eps).min(hi[ax]);
            qm[ax] = (p0[ax] - eps).max(lo[ax]);
            let cp = self.finite_cost(qp);
            let cm = self.finite_cost(qm);
            // Avoid `+2.0 s` wall-cliff distortion and boundary clamping attenuation by taking a
            // full interior one-sided difference on the open side when the opposite side is solid.
            match (cp, cm) {
                (Some(vp), Some(vm)) if qp[ax] - qm[ax] > 1e-3 => (vp - vm) / (qp[ax] - qm[ax]),
                (Some(_), None) => {
                    let mut qa = p0;
                    let mut qb = p0;
                    qa[ax] = (p0[ax] + 0.5 * self.step).min(hi[ax]);
                    qb[ax] = (p0[ax] + 1.5 * self.step).min(hi[ax]);
                    if let (Some(va), Some(vb)) = (self.finite_cost(qa), self.finite_cost(qb)) {
                        if qb[ax] - qa[ax] > 1e-3 {
                            return (vb - va) / (qb[ax] - qa[ax]);
                        }
                    }
                    c0.filter(|_| qp[ax] - p0[ax] > 1e-3)
                        .map_or(0.0, |v0| (cp.unwrap() - v0) / (qp[ax] - p0[ax]))
                }
                (None, Some(_)) => {
                    let mut qa = p0;
                    let mut qb = p0;
                    qa[ax] = (p0[ax] - 0.5 * self.step).max(lo[ax]);
                    qb[ax] = (p0[ax] - 1.5 * self.step).max(lo[ax]);
                    if let (Some(va), Some(vb)) = (self.finite_cost(qa), self.finite_cost(qb)) {
                        if qa[ax] - qb[ax] > 1e-3 {
                            return (va - vb) / (qa[ax] - qb[ax]);
                        }
                    }
                    c0.filter(|_| p0[ax] - qm[ax] > 1e-3)
                        .map_or(0.0, |v0| (v0 - cm.unwrap()) / (p0[ax] - qm[ax]))
                }
                _ => 0.0,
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
}

/// True when a PhysX `TallPillar` AABB is actually an automatic Void sliding door/gate
/// (thin slab spanning a corridor) or a large rotating Void decoration/arch rather than a
/// compact solid pillar or vertical updraft zone.
#[inline]
pub fn is_passable_void_mechanism(obs: &DynamicObstacle) -> bool {
    if obs.kind != DynamicObstacleKind::TallPillar {
        return false;
    }
    let dx = (obs.hi[0] - obs.lo[0]).abs();
    let dy = (obs.hi[1] - obs.lo[1]).abs();
    let dz = (obs.hi[2] - obs.lo[2]).abs();
    // Preserve synthetic `updraft_blocks` (`dy >= 16 m`) as real hazards.
    if dy >= 16.0 {
        return false;
    }
    let min_xz = dx.min(dz);
    let max_xz = dx.max(dz);
    // Thin tall sliding Void doors/gates (e.g. `1f579d25` 1.8x9x0.8 m, `858cac03` 7.4x4.6x0.2 m)
    // or wide rotating Void rings/baffles (e.g. `0c631a7f` 9.5x9.5x3.8 m, 2.7x2.4x6.0 m).
    (min_xz <= 1.15 && max_xz >= 1.4 && dy >= 2.8) || max_xz > 4.2
}

/// Analytical segment vs inflated AABB check for `DynamicObstacle`s in `AirField`.
/// Uses capped finite penalties so `AirField` cleanly routes around real pillars/barriers
/// (`+0.55..2.4 s`) without disconnecting choke corridors behind closed automatic Void doors/gates.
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
                    if is_passable_void_mechanism(obs) {
                        hit_door = true;
                    } else if (obs.hi[1] - obs.lo[1]).abs() >= 16.0 {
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

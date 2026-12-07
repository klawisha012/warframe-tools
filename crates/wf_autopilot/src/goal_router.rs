//! Full-mission `GoalRouter`, `HUD Waypoint` branch bias, and `TelemetrySanitizer` (`#160`).
//!
//! Routes indoor navigation directly to the true `mission_goal` on the full-mission
//! `Indoor NavMesh` whenever connected, using optional `HUD Waypoint` coordinates strictly as:
//! - a topological doorway-branch tie-breaker (without `PortalPassthrough` or threshold braking), and
//! - a temporary fallback **only** while `!nav.has_tile_at(start)` or the full-mission route is
//!   disconnected/partial.
//!
//! Corridor rebuilds are restricted strictly to `Initial` plus 3 runtime events:
//! `GoalChanged`, `HazardIntersected`, and `OffCorridor`.

use std::time::Instant;

use serde::{Deserialize, Serialize};
use wf_spatial::d3;
use wf_spatial::local_3d::Local3DPath;
use wf_spatial::navmesh::{
    build_dynamic_cost_boxes, build_segment_metadata, funnel_portal_corridor,
    plan_indoor_navmesh_with_dynamics, price_parkour_link, CorridorEdgeKind, CorridorSegment,
    DynamicCostBox, NavMeshQueryBackend,
};
use wf_spatial::physx::{Capsule, DynamicObstacle, Geometry};
use wf_spatial::reachability::ReachabilityTable;

use crate::session_hazards::HazardDetector;

/// Minimum goal shift (meters) required before considering a `GoalChanged` rebuild.
pub const GOAL_CHANGED_DIST_M: f32 = 10.0;
/// Lateral / vertical tolerance (meters) within which a shifted goal is still on the active corridor.
const GOAL_ON_CORRIDOR_XZ_M: f32 = 3.0;
const GOAL_ON_CORRIDOR_Y_M: f32 = 2.5;
/// Lateral deviation threshold (meters) from the remaining corridor triggering `OffCorridor`.
pub const OFF_CORRIDOR_XZ_M: f32 = 10.0;
/// Vertical deviation threshold (meters) from the remaining corridor triggering `OffCorridor`.
pub const OFF_CORRIDOR_Y_M: f32 = 4.0;

/// Strict rebuild event set for [`GoalRouter`] (no periodic rebuilds, no HUD-dropout wipes).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CorridorRebuildEvent {
    Initial,
    GoalChanged,
    HazardIntersected,
    OffCorridor,
}

impl CorridorRebuildEvent {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Initial => "initial",
            Self::GoalChanged => "goal_changed",
            Self::HazardIntersected => "hazard_intersected",
            Self::OffCorridor => "off_corridor",
        }
    }
}

/// Cumulative rebuild counters broken down by [`CorridorRebuildEvent`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RebuildEventCounts {
    pub initial: u64,
    pub goal_changed: u64,
    pub hazard_intersected: u64,
    pub off_corridor: u64,
}

impl RebuildEventCounts {
    pub const fn total(&self) -> u64 {
        self.initial + self.goal_changed + self.hazard_intersected + self.off_corridor
    }
}

/// Per-tick immutable routing inputs to [`GoalRouter::update`].
pub struct GoalRouteInput<'a, B: NavMeshQueryBackend + ?Sized> {
    pub pos: [f32; 3],
    pub mission_goal: [f32; 3],
    pub hud_waypoint: Option<[f32; 3]>,
    pub now_s: f32,
    pub geom: Option<&'a Geometry>,
    pub navmesh: Option<&'a B>,
    pub dynamics: &'a [DynamicObstacle],
    pub pits: &'a [([f32; 3], [f32; 3])],
    pub hazards: &'a HazardDetector,
    pub reach: &'a ReachabilityTable,
    pub allow_flight_los: bool,
}

/// Result of one [`GoalRouter::update`] tick.
#[derive(Clone, Debug)]
pub struct GoalRouteUpdate<'a> {
    pub path: &'a Local3DPath,
    pub rebuilt: Option<CorridorRebuildEvent>,
    pub target: [f32; 3],
    pub using_hud_fallback: bool,
    pub biased_by_hud: bool,
    pub rebuild_count: u64,
}

/// Full-mission `Indoor NavMesh` router with `HUD Waypoint` branch tie-breaking and strict
/// 3-event corridor invalidation.
#[derive(Clone, Debug)]
pub struct GoalRouter {
    active_path: Option<Local3DPath>,
    active_target: [f32; 3],
    cached_mission_goal: [f32; 3],
    using_hud_fallback: bool,
    biased_by_hud: bool,
    last_had_tile_at_start: bool,
    last_had_tile_at_goal: bool,
    grounded: bool,
    force_replan: bool,
    last_rebuild_s: f32,
    last_rebuild_pos: Option<[f32; 3]>,
    considered_hazard_ids: Vec<u32>,
    active_seg_idx: usize,
    last_event: Option<CorridorRebuildEvent>,
    counts: RebuildEventCounts,
}

impl Default for GoalRouter {
    fn default() -> Self {
        Self::new()
    }
}

impl GoalRouter {
    pub fn new() -> Self {
        Self {
            active_path: None,
            active_target: [0.0; 3],
            cached_mission_goal: [0.0; 3],
            using_hud_fallback: false,
            biased_by_hud: false,
            last_had_tile_at_start: false,
            last_had_tile_at_goal: false,
            grounded: true,
            force_replan: false,
            last_rebuild_s: f32::NEG_INFINITY,
            last_rebuild_pos: None,
            considered_hazard_ids: Vec::new(),
            active_seg_idx: 0,
            last_event: None,
            counts: RebuildEventCounts::default(),
        }
    }

    /// Clears the cached corridor and counters (call on world/mission change).
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Informs `GoalRouter` whether the agent is currently grounded so airborne jumps/climbs
    /// above the NavMesh floor do not trigger rapid `OffCorridor` vertical rebuild storms.
    pub fn set_grounded(&mut self, grounded: bool) {
        self.grounded = grounded;
    }

    /// Schedules an immediate corridor rebuild on the next [`Self::update`] call without resetting
    /// cumulative rebuild counters (e.g. after hazard recovery step-out or 2-miss link penalty).
    pub fn request_replan(&mut self) {
        self.force_replan = true;
    }

    pub fn active_path(&self) -> Option<&Local3DPath> {
        self.active_path.as_ref()
    }

    pub fn active_target(&self) -> Option<[f32; 3]> {
        self.active_path.as_ref().map(|_| self.active_target)
    }

    pub fn last_event(&self) -> Option<CorridorRebuildEvent> {
        self.last_event
    }

    pub fn rebuild_count(&self) -> u64 {
        self.counts.total()
    }

    pub fn event_counts(&self) -> RebuildEventCounts {
        self.counts
    }

    pub fn using_hud_fallback(&self) -> bool {
        self.using_hud_fallback
    }

    pub fn active_seg_idx(&self) -> usize {
        self.active_seg_idx
    }

    /// Evaluates rebuild triggers and returns the active full-mission corridor.
    pub fn update<B: NavMeshQueryBackend + ?Sized>(
        &mut self,
        inp: &GoalRouteInput<'_, B>,
    ) -> GoalRouteUpdate<'_> {
        let nav_has_tile = inp.navmesh.is_some_and(|n| n.has_tile_at(inp.pos));
        let nav_has_goal_tile = inp.navmesh.is_some_and(|n| n.has_tile_at(inp.mission_goal));
        let (mut event, projected_seg) =
            self.decide_rebuild(inp, nav_has_tile, nav_has_goal_tile);

        if let Some(ev) = event {
            let (path, target, using_hud_fallback, biased_by_hud) =
                self.build_corridor(inp, nav_has_tile);
            // Never replace an already-valid full-mission corridor with a degraded partial/HUD
            // dead-end (e.g. after overshooting onto an isolated ledge or during a StaticPin
            // step-out), unless we have drifted far (> 22 m) from the valid corridor.
            let reject_degraded_off_corridor = ev == CorridorRebuildEvent::OffCorridor
                && (!path.reached_goal || path.partial || using_hud_fallback)
                && self.active_path.as_ref().is_some_and(|prev| {
                    prev.reached_goal
                        && !prev.partial
                        && !self.using_hud_fallback
                        && d3(self.cached_mission_goal, inp.mission_goal) <= GOAL_CHANGED_DIST_M
                        && project_polyline(inp.pos, &prev.pts).2 <= 22.0
                });
            if reject_degraded_off_corridor {
                self.last_had_tile_at_start = nav_has_tile;
                self.last_had_tile_at_goal = nav_has_goal_tile;
                self.force_replan = false;
                self.last_rebuild_s = inp.now_s;
                self.last_rebuild_pos = Some(inp.pos);
                self.active_seg_idx = projected_seg;
                event = None;
            } else {
                self.active_path = Some(path);
                self.active_target = target;
                self.cached_mission_goal = inp.mission_goal;
                self.using_hud_fallback = using_hud_fallback;
                self.biased_by_hud = biased_by_hud;
                self.last_had_tile_at_start = nav_has_tile;
                self.last_had_tile_at_goal = nav_has_goal_tile;
                self.force_replan = false;
                self.last_rebuild_s = inp.now_s;
                self.last_rebuild_pos = Some(inp.pos);
                self.considered_hazard_ids = inp
                    .hazards
                    .active_hazards(inp.now_s)
                    .into_iter()
                    .map(|h| h.id)
                    .collect();
                self.active_seg_idx = 0;
                self.last_event = Some(ev);
                match ev {
                    CorridorRebuildEvent::Initial => self.counts.initial += 1,
                    CorridorRebuildEvent::GoalChanged => self.counts.goal_changed += 1,
                    CorridorRebuildEvent::HazardIntersected => self.counts.hazard_intersected += 1,
                    CorridorRebuildEvent::OffCorridor => self.counts.off_corridor += 1,
                }
            }
        } else {
            self.last_had_tile_at_start = nav_has_tile;
            self.last_had_tile_at_goal = nav_has_goal_tile;
            self.force_replan = false;
            self.active_seg_idx = projected_seg;
        }

        GoalRouteUpdate {
            path: self.active_path.as_ref().expect("active_path populated on Initial"),
            rebuilt: event,
            target: self.active_target,
            using_hud_fallback: self.using_hud_fallback,
            biased_by_hud: self.biased_by_hud,
            rebuild_count: self.counts.total(),
        }
    }

    fn decide_rebuild<B: NavMeshQueryBackend + ?Sized>(
        &self,
        inp: &GoalRouteInput<'_, B>,
        nav_has_tile: bool,
        nav_has_goal_tile: bool,
    ) -> (Option<CorridorRebuildEvent>, usize) {
        let Some(active) = &self.active_path else {
            return (Some(CorridorRebuildEvent::Initial), 0);
        };

        let dxz_limit = if self.grounded { OFF_CORRIDOR_XZ_M } else { 14.0 };
        let dy_limit = if self.grounded { OFF_CORRIDOR_Y_M } else { 14.0 };
        let (seg, proj, dxz_off, dy_off) = project_polyline_windowed(
            inp.pos,
            &active.pts,
            self.active_seg_idx,
            dxz_limit,
            dy_limit,
        );

        // 1. GoalChanged: mission goal moved > 10 m and is not already on the active corridor,
        //    OR navmesh startup tiles finished baking while on temporary HUD/partial fallback,
        //    OR temporary HUD fallback target was reached while far from true mission_goal.
        if self.using_hud_fallback && !self.last_had_tile_at_start && nav_has_tile {
            return (Some(CorridorRebuildEvent::GoalChanged), seg);
        }
        if (self.using_hud_fallback || active.partial)
            && !self.last_had_tile_at_goal
            && nav_has_goal_tile
        {
            return (Some(CorridorRebuildEvent::GoalChanged), seg);
        }
        let since_rebuild_s = if self.last_rebuild_s.is_finite() && inp.now_s >= self.last_rebuild_s
        {
            inp.now_s - self.last_rebuild_s
        } else {
            f32::INFINITY
        };
        if self.using_hud_fallback
            && d3(inp.pos, self.active_target) < 4.5
            && d3(self.active_target, inp.mission_goal) > 6.0
            && since_rebuild_s >= 1.0
        {
            return (Some(CorridorRebuildEvent::GoalChanged), seg);
        }
        let goal_shift = d3(inp.mission_goal, self.cached_mission_goal);
        let dist_to_cached = d3(inp.pos, self.cached_mission_goal);
        // Keep exact 10 m sensitivity within ~32 m, scale deadband with range for moving Capture
        // targets 40–100+ m ahead, and still rebuild immediately on phase switches (> 35 m jump).
        let move_thresh = ((dist_to_cached - 10.0).max(0.0) * 0.45).clamp(GOAL_CHANGED_DIST_M, 30.0);
        let chase_cd = dist_to_cached > 32.0 && goal_shift <= 35.0 && since_rebuild_s < 2.5;
        if goal_shift > move_thresh && !chase_cd {
            let (g_dxz, g_dy) =
                project_remaining_polyline_offsets(inp.mission_goal, &active.pts, seg, proj);
            if g_dxz > GOAL_ON_CORRIDOR_XZ_M || g_dy > GOAL_ON_CORRIDOR_Y_M {
                return (Some(CorridorRebuildEvent::GoalChanged), seg);
            }
        }

        // 2. HazardIntersected: a newly stamped active SessionHazard intersects remaining corridor
        //    (checked via zero-alloc slices without cloning `remaining_polyline`).
        if has_unconsidered_hazard_on_remaining(
            inp.hazards,
            &self.considered_hazard_ids,
            &active.pts,
            seg,
            proj,
            inp.now_s,
        ) {
            return (Some(CorridorRebuildEvent::HazardIntersected), seg);
        }

        // 3. OffCorridor: player deviated > 10 m XZ or > 4 m Y from the remaining corridor
        //    (relaxed while airborne so normal jumps/climbs/drops never spam 60 Hz rebuilds),
        //    or recovery/link-penalty requested an immediate replan. Suppress identical in-place
        //    rebuilds within 3.0 m for 4.0 s when not explicitly forced by recovery/link penalty.
        let in_place_cd = !self.force_replan
            && self
                .last_rebuild_pos
                .is_some_and(|p| d3(inp.pos, p) < 3.0)
            && since_rebuild_s < 4.0;
        if !in_place_cd && (dxz_off > dxz_limit || dy_off > dy_limit || self.force_replan) {
            return (Some(CorridorRebuildEvent::OffCorridor), seg);
        }

        (None, seg)
    }

    fn build_corridor<B: NavMeshQueryBackend + ?Sized>(
        &self,
        inp: &GoalRouteInput<'_, B>,
        nav_has_tile: bool,
    ) -> (Local3DPath, [f32; 3], bool, bool) {
        let valid_hud = inp
            .hud_waypoint
            .filter(|wp| wp.iter().all(|v| v.is_finite()));

        let mut extra_boxes = build_dynamic_cost_boxes(inp.dynamics, inp.pits);
        extra_boxes.extend(inp.hazards.to_dynamic_cost_boxes(inp.now_s));

        let mut combined_pits: Vec<([f32; 3], [f32; 3])> = inp.pits.to_vec();
        combined_pits.extend(inp.hazards.to_pit_aabbs());
        combined_pits.extend(inp.hazards.to_hazard_aabbs(inp.now_s));

        // Primary path: full-mission IndoorNavMesh routing when tile at `start` is baked.
        if let (Some(nav), Some(geom)) = (inp.navmesh.filter(|_| nav_has_tile), inp.geom) {
            let direct = plan_navmesh_with_boxes(
                nav,
                geom,
                inp.pos,
                inp.mission_goal,
                inp.dynamics,
                &combined_pits,
                &extra_boxes,
                inp.reach,
                inp.allow_flight_los,
            );

            if direct.as_ref().is_some_and(|p| p.reached_goal && !p.partial) {
                let direct_path = direct.unwrap();
                // Use HUD Waypoint strictly as a topological doorway-branch tie-breaker.
                if let Some(wp) = valid_hud {
                    if d3(wp, inp.mission_goal) > 6.0 && d3(inp.pos, wp) > 2.0 {
                        let (_, _, wp_dxz, wp_dy) = project_polyline(wp, &direct_path.pts);
                        if wp_dxz <= 2.5 && wp_dy <= 2.0 {
                            return (direct_path, inp.mission_goal, false, true);
                        }
                        let direct_len =
                            polyline_len(&direct_path.pts).max(d3(inp.pos, inp.mission_goal));
                        // O(1) triangle-inequality rejection for 180 m HUD glitch waypoints.
                        if d3(inp.pos, wp) + d3(wp, inp.mission_goal) <= direct_len * 1.45 + 12.0 {
                            if let (Some(leg1), Some(leg2)) = (
                                plan_navmesh_with_boxes(
                                    nav,
                                    geom,
                                    inp.pos,
                                    wp,
                                    inp.dynamics,
                                    &combined_pits,
                                    &extra_boxes,
                                    inp.reach,
                                    inp.allow_flight_los,
                                ),
                                plan_navmesh_with_boxes(
                                    nav,
                                    geom,
                                    wp,
                                    inp.mission_goal,
                                    inp.dynamics,
                                    &combined_pits,
                                    &extra_boxes,
                                    inp.reach,
                                    inp.allow_flight_los,
                                ),
                            ) {
                                if leg1.reached_goal && leg2.reached_goal {
                                    if let Some(stitched) = stitch_paths(leg1, leg2) {
                                        let stitched_len = polyline_len(&stitched.pts);
                                        let stitched_hits_haz = inp
                                            .hazards
                                            .intersects_corridor(&stitched.pts, inp.now_s);
                                        let direct_hits_haz = inp
                                            .hazards
                                            .intersects_corridor(&direct_path.pts, inp.now_s);
                                        if stitched_len <= direct_len * 1.35 + 8.0
                                            && (!stitched_hits_haz || direct_hits_haz)
                                        {
                                            return (stitched, inp.mission_goal, false, true);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                return (direct_path, inp.mission_goal, false, false);
            }

            // Full-mission route is disconnected or partial: temporary HUD waypoint fallback.
            if let Some(wp) = valid_hud.filter(|&w| d3(inp.pos, w) > 1.5) {
                if let Some(hud_path) = plan_navmesh_with_boxes(
                    nav,
                    geom,
                    inp.pos,
                    wp,
                    inp.dynamics,
                    &combined_pits,
                    &extra_boxes,
                    inp.reach,
                    inp.allow_flight_los,
                ) {
                    if !hud_path.partial || direct.is_none() {
                        return (hud_path, wp, true, true);
                    }
                }
            }

            if let Some(partial_direct) = direct {
                return (partial_direct, inp.mission_goal, false, false);
            }
        }

        // Startup fallback only while `!nav.has_tile_at(start)` or `navmesh` is `None`.
        let (fallback_target, using_hud_fallback) = match valid_hud {
            Some(wp) => (wp, true),
            None => (inp.mission_goal, false),
        };
        (
            direct_fallback_path(inp.pos, fallback_target),
            fallback_target,
            using_hud_fallback,
            using_hud_fallback,
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn plan_navmesh_with_boxes<B: NavMeshQueryBackend + ?Sized>(
    backend: &B,
    geom: &Geometry,
    start: [f32; 3],
    goal: [f32; 3],
    dynamics: &[DynamicObstacle],
    combined_pits: &[([f32; 3], [f32; 3])],
    dyn_boxes: &[DynamicCostBox],
    reach: &ReachabilityTable,
    allow_flight_los: bool,
) -> Option<Local3DPath> {
    let t0 = Instant::now();
    let link_lookup = |uid: u32| backend.link_meta(uid);

    if let Some(corridor) =
        backend.find_portal_corridor_priced(start, goal, reach, price_parkour_link, dyn_boxes)
    {
        let reached_goal = corridor.reached_goal;
        let expanded_nodes = corridor.poly_count;
        let (mut pts, mut jumps, mut segments) =
            funnel_portal_corridor(&corridor, geom, dynamics, &link_lookup);
        if allow_flight_los && pts.len() >= 3 {
            shortcut_flight_3d(geom, &mut pts, &mut jumps);
            let link_ids = vec![None; jumps.len()];
            let widths = vec![None; jumps.len()];
            segments = build_segment_metadata(geom, &pts, &jumps, &link_ids, &widths, &link_lookup);
        }
        return Some(Local3DPath {
            pts,
            jumps,
            segments,
            reached_goal,
            partial: !reached_goal,
            expanded_nodes,
            compute_us: t0.elapsed().as_micros() as u64,
        });
    }

    // Mock/legacy backend fallback when `find_portal_corridor_priced` returns `None`.
    struct BorrowedBackend<'a, T: NavMeshQueryBackend + ?Sized>(&'a T);
    impl<T: NavMeshQueryBackend + ?Sized> NavMeshQueryBackend for BorrowedBackend<'_, T> {
        fn has_tile_at(&self, pos: [f32; 3]) -> bool {
            self.0.has_tile_at(pos)
        }
        fn find_straight_path(
            &self,
            start: [f32; 3],
            goal: [f32; 3],
            link_cost: wf_spatial::navmesh::LinkCostFn<'_>,
        ) -> Option<(Vec<wf_spatial::navmesh::StraightPathStep>, bool)> {
            self.0.find_straight_path(start, goal, link_cost)
        }
        fn mark_box_area(&mut self, _lo: [f32; 3], _hi: [f32; 3], _area: u8) {}
        fn link_meta(&self, user_id: u32) -> Option<wf_spatial::navmesh::ParkourLinkSpec> {
            self.0.link_meta(user_id)
        }
    }

    plan_indoor_navmesh_with_dynamics(
        &BorrowedBackend(backend),
        geom,
        start,
        goal,
        dynamics,
        combined_pits,
        reach,
        price_parkour_link,
        allow_flight_los,
    )
}

fn stitch_paths(mut a: Local3DPath, b: Local3DPath) -> Option<Local3DPath> {
    if a.pts.len() < 2 || b.pts.len() < 2 {
        return None;
    }
    let join_gap = d3(*a.pts.last()?, b.pts[0]);
    if join_gap > 1.5 {
        return None;
    }

    let have_segs = a.segments.len() == a.jumps.len() && b.segments.len() == b.jumps.len();
    let join_seg_idx = a.jumps.len().saturating_sub(1);

    if join_gap <= 0.35 {
        a.pts.extend_from_slice(&b.pts[1..]);
        a.jumps.extend_from_slice(&b.jumps);
        if have_segs {
            a.segments.extend_from_slice(&b.segments);
        } else {
            a.segments.clear();
        }
    } else {
        a.pts.extend_from_slice(&b.pts);
        a.jumps.push(false);
        a.jumps.extend_from_slice(&b.jumps);
        if have_segs {
            a.segments.push(CorridorSegment {
                portal_width_m: 2.0,
                ceiling_h_m: 4.0,
                turn_angle_rad: 0.0,
                edge_kind: CorridorEdgeKind::Walk,
                link_user_id: None,
            });
            a.segments.extend_from_slice(&b.segments);
        } else {
            a.segments.clear();
        }
    }

    if !a.segments.is_empty() && join_seg_idx + 1 < a.segments.len() && join_seg_idx + 2 < a.pts.len() {
        let p0 = a.pts[join_seg_idx];
        let p1 = a.pts[join_seg_idx + 1];
        let p2 = a.pts[join_seg_idx + 2];
        let d0 = [p1[0] - p0[0], p1[2] - p0[2]];
        let d1 = [p2[0] - p1[0], p2[2] - p1[2]];
        let l0 = d0[0].hypot(d0[1]);
        let l1 = d1[0].hypot(d1[1]);
        if l0 > 1e-3 && l1 > 1e-3 {
            let cos_t = ((d0[0] * d1[0] + d0[1] * d1[1]) / (l0 * l1)).clamp(-1.0, 1.0);
            a.segments[join_seg_idx].turn_angle_rad = cos_t.acos();
        }
    }

    a.reached_goal = a.reached_goal && b.reached_goal;
    a.partial = !a.reached_goal;
    a.expanded_nodes += b.expanded_nodes;
    a.compute_us += b.compute_us;
    Some(a)
}

/// Projects a fleeing moving target forward by `t_lead = clamp(dist / closing_speed, 0.5, 2.8) s`
/// so `GoalRouter` intercepts moving `CaptureTarget`s instead of chasing their tail.
///
/// Collapses cleanly to `target` when `|target_vel| < 0.5 m/s`, clamps against static `Geometry`
/// walls and floor drop-offs, and keeps the intercept point on walkable `NavMesh` surfaces.
pub fn predict_intercept_goal<B: NavMeshQueryBackend + ?Sized>(
    pos: [f32; 3],
    target: [f32; 3],
    target_vel: [f32; 3],
    closing_speed_m_s: f32,
    navmesh: Option<&B>,
    geom: Option<&Geometry>,
) -> [f32; 3] {
    if !finite3(pos) || !finite3(target) || !finite3(target_vel) {
        return target;
    }
    let speed = (target_vel[0] * target_vel[0]
        + target_vel[1] * target_vel[1]
        + target_vel[2] * target_vel[2])
        .sqrt();
    if !speed.is_finite() || speed < 0.5 {
        return target;
    }

    let dist = d3(pos, target);
    let eff_closing = if closing_speed_m_s.is_finite() && closing_speed_m_s > 0.5 {
        closing_speed_m_s
    } else {
        10.0
    };
    let t_lead = (dist / eff_closing).clamp(0.5, 2.8);
    let mut predicted = [
        target[0] + target_vel[0] * t_lead,
        target[1] + target_vel[1] * t_lead,
        target[2] + target_vel[2] * t_lead,
    ];

    if let Some(g) = geom {
        let a = [target[0], target[1] + 0.85, target[2]];
        let b = [predicted[0], predicted[1] + 0.85, predicted[2]];
        if let Some(t_hit) = g.raycast(a, b) {
            let seg_len = d3(target, predicted).max(1e-4);
            let backoff = (0.65 / seg_len).min(t_hit);
            let t_safe = (t_hit - backoff).clamp(0.0, 1.0);
            predicted = lerp3(target, predicted, t_safe);
        }

        let has_floor = |pt: [f32; 3]| -> bool {
            g.raycast([pt[0], pt[1] + 0.50, pt[2]], [pt[0], pt[1] - 1.80, pt[2]])
                .is_some()
        };
        if has_floor(target) && !has_floor(predicted) {
            let mut lo = 0.0f32;
            let mut hi = 1.0f32;
            for _ in 0..6 {
                let mid = 0.5 * (lo + hi);
                if has_floor(lerp3(target, predicted, mid)) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            predicted = lerp3(target, predicted, (lo - 0.05).max(0.0));
        }
    }

    if let Some(nav) = navmesh {
        if nav.has_tile_at(target) {
            if let Some(clamped) = nav.move_along_surface(target, predicted) {
                predicted = clamped;
            } else {
                // Fallback for mock NavMeshQueryBackend implementations that leave move_along_surface default.
                let no_links = |_uid: u32, _dist: f32| 1.0e6f32;
                let walk_clamp = |cand: [f32; 3]| -> Option<[f32; 3]> {
                    if !nav.has_tile_at(cand) {
                        return None;
                    }
                    let (steps, _) = nav.find_straight_path(target, cand, &no_links)?;
                    let mut last = target;
                    for step in steps {
                        if step.is_offmesh_link {
                            break;
                        }
                        last = step.pos;
                    }
                    Some(last)
                };
                if let Some(clamped) = walk_clamp(predicted) {
                    predicted = clamped;
                } else {
                    let mut lo = 0.0f32;
                    let mut hi = 1.0f32;
                    let mut best = target;
                    for _ in 0..5 {
                        let mid = 0.5 * (lo + hi);
                        if let Some(clamped) = walk_clamp(lerp3(target, predicted, mid)) {
                            best = clamped;
                            lo = mid;
                        } else {
                            hi = mid;
                        }
                    }
                    predicted = best;
                }
            }
        }
    }

    predicted
}

#[inline]
fn finite3(v: [f32; 3]) -> bool {
    v[0].is_finite() && v[1].is_finite() && v[2].is_finite()
}

#[inline]
fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn exp_binary_search_furthest(
    start: usize,
    last: usize,
    mut is_clear: impl FnMut(usize) -> bool,
) -> usize {
    let mut lo = start + 1;
    if lo >= last {
        return last;
    }
    let mut hi: Option<usize> = None;
    let mut step = 1usize;
    while lo < last {
        let probe = (lo + step).min(last);
        if is_clear(probe) {
            lo = probe;
            if probe == last {
                break;
            }
            step = step.saturating_mul(2);
        } else {
            hi = Some(probe);
            break;
        }
    }
    if let Some(mut upper) = hi {
        while lo + 1 < upper {
            let mid = lo + (upper - lo) / 2;
            if is_clear(mid) {
                lo = mid;
            } else {
                upper = mid;
            }
        }
    }
    lo
}

fn shortcut_flight_3d(geom: &Geometry, pts: &mut Vec<[f32; 3]>, jumps: &mut Vec<bool>) {
    let cap = Capsule::AIRBORNE;
    let n = pts.len();
    let mut out_pts = Vec::with_capacity(n);
    let mut out_jumps = Vec::with_capacity(n.saturating_sub(1));
    out_pts.push(pts[0]);

    let mut i = 0usize;
    while i + 1 < n {
        let a = pts[i];
        let a_air = [a[0], a[1] + 0.35, a[2]];
        let best_j = exp_binary_search_furthest(i, n - 1, |j| {
            let b = pts[j];
            let b_air = [b[0], b[1] + 0.35, b[2]];
            geom.capsule_sweep(a_air, b_air, cap).is_none()
        });
        let seg_jump = if best_j == i + 1 {
            jumps.get(i).copied().unwrap_or(false)
        } else {
            (pts[best_j][1] - pts[i][1]).abs() > 0.8 || jumps[i..best_j].iter().any(|&j| j)
        };
        out_jumps.push(seg_jump);
        out_pts.push(pts[best_j]);
        i = best_j;
    }

    *pts = out_pts;
    *jumps = out_jumps;
}

fn direct_fallback_path(start: [f32; 3], goal: [f32; 3]) -> Local3DPath {
    Local3DPath {
        pts: vec![start, goal],
        jumps: vec![false],
        segments: Vec::new(),
        reached_goal: false,
        partial: true,
        expanded_nodes: 0,
        compute_us: 0,
    }
}

fn project_polyline(p: [f32; 3], pts: &[[f32; 3]]) -> (usize, [f32; 3], f32, f32) {
    project_polyline_range(p, pts, 0, pts.len().saturating_sub(1))
}

/// Projects `p` onto a local window around `hint_seg`, falling back to a full corridor scan
/// only when outside `(dxz_limit, dy_limit)` so overlapping multi-floor loops never hijack tracking.
fn project_polyline_windowed(
    p: [f32; 3],
    pts: &[[f32; 3]],
    hint_seg: usize,
    dxz_limit: f32,
    dy_limit: f32,
) -> (usize, [f32; 3], f32, f32) {
    let seg_count = pts.len().saturating_sub(1);
    if seg_count <= 6 {
        return project_polyline(p, pts);
    }
    let clamped_hint = hint_seg.min(seg_count - 1);
    let win_lo = clamped_hint.saturating_sub(2);
    let win_hi = (clamped_hint + 4).min(seg_count);
    let local = project_polyline_range(p, pts, win_lo, win_hi);
    if local.2 <= dxz_limit && local.3 <= dy_limit {
        return local;
    }
    project_polyline(p, pts)
}

fn project_polyline_range(
    p: [f32; 3],
    pts: &[[f32; 3]],
    seg_lo: usize,
    seg_hi: usize,
) -> (usize, [f32; 3], f32, f32) {
    if pts.is_empty() {
        return (0, p, f32::MAX, f32::MAX);
    }
    if pts.len() == 1 {
        let q = pts[0];
        return (0, q, (p[0] - q[0]).hypot(p[2] - q[2]), (p[1] - q[1]).abs());
    }
    let max_seg = pts.len() - 1;
    let lo = seg_lo.min(max_seg);
    let hi = seg_hi.min(max_seg);
    let mut best_seg = lo;
    let mut best_proj = pts[lo];
    let mut best_d2 = f32::INFINITY;
    for i in lo..hi {
        let (a, b) = (pts[i], pts[i + 1]);
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let l2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
        let t = if l2 > 1e-6 {
            (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1] + (p[2] - a[2]) * ab[2]) / l2)
                .clamp(0.0, 1.0)
        } else {
            0.0
        };
        let q = [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t];
        let dx = p[0] - q[0];
        let dy = p[1] - q[1];
        let dz = p[2] - q[2];
        let d2 = dx * dx + dy * dy + dz * dz;
        if d2 < best_d2 {
            best_d2 = d2;
            best_seg = i;
            best_proj = q;
        }
    }
    let dxz_off = (p[0] - best_proj[0]).hypot(p[2] - best_proj[2]);
    let dy_off = (p[1] - best_proj[1]).abs();
    (best_seg, best_proj, dxz_off, dy_off)
}

fn project_remaining_polyline_offsets(
    p: [f32; 3],
    pts: &[[f32; 3]],
    seg: usize,
    proj: [f32; 3],
) -> (f32, f32) {
    if pts.len() < 2 {
        let (_, _, dxz, dy) = project_polyline(p, pts);
        return (dxz, dy);
    }
    let next_idx = (seg + 1).min(pts.len() - 1);
    let first_seg = [proj, pts[next_idx]];
    let (_, _, d1_xz, d1_y) = project_polyline(p, &first_seg);
    let tail = &pts[next_idx..];
    if tail.len() < 2 {
        return (d1_xz, d1_y);
    }
    let (_, _, d2_xz, d2_y) = project_polyline(p, tail);
    if d2_xz * d2_xz + d2_y * d2_y < d1_xz * d1_xz + d1_y * d1_y {
        (d2_xz, d2_y)
    } else {
        (d1_xz, d1_y)
    }
}

fn has_unconsidered_hazard_on_remaining(
    hazards: &HazardDetector,
    considered_ids: &[u32],
    pts: &[[f32; 3]],
    seg: usize,
    proj: [f32; 3],
    now_s: f32,
) -> bool {
    let check_slice = |slice: &[[f32; 3]]| -> bool {
        if !hazards.intersects_corridor(slice, now_s) {
            return false;
        }
        hazards
            .intersecting_hazard_ids(slice, now_s)
            .iter()
            .any(|id| !considered_ids.contains(id))
    };

    if pts.len() < 2 {
        return check_slice(pts);
    }
    let next_idx = (seg + 1).min(pts.len() - 1);
    let first_seg = [proj, pts[next_idx]];
    let tail = &pts[next_idx..];
    check_slice(&first_seg) || (tail.len() >= 2 && check_slice(tail))
}

fn polyline_len(pts: &[[f32; 3]]) -> f32 {
    pts.windows(2).map(|w| d3(w[0], w[1])).sum()
}

/// Sanitizes live telemetry metrics so `Decision Frame` and `Dev HTTP API` report true
/// torso-height `Wall Clearance`, real signed `goal_angle_deg`, and `dt`-filtered camera kinematics.
#[derive(Clone, Copy, Debug, Default)]
pub struct TelemetrySanitizer {
    prev_yaw_pitch: Option<(f32, f32)>,
    prev_cam_vel: Option<f32>,
}

impl TelemetrySanitizer {
    pub const MAX_LIVE_CLEARANCE_M: f32 = 8.0;
    pub const MIN_CAM_DT_S: f32 = 0.002;
    pub const MAX_CAM_DT_S: f32 = 0.08;

    pub fn new() -> Self {
        Self::default()
    }

    /// Resets cached camera finite-difference state (call on respawn, mission change, or focus loss).
    pub fn reset(&mut self) {
        self.prev_yaw_pitch = None;
        self.prev_cam_vel = None;
    }

    /// Measures true torso-height lateral `Wall Clearance` strictly at `pos` via single-pass
    /// 3D BVH `Geometry::closest_point_and_normal` (returning immediately when the closest surface
    /// is a near-vertical wall `|ny| < 0.55`), falling back to a single 8-ray horizontal torso ring
    /// only in wide open rooms where the floor or ceiling is closer than any wall.
    pub fn live_clearance(pos: [f32; 3], geom: Option<&Geometry>) -> f32 {
        let Some(g) = geom else {
            return Self::MAX_LIVE_CLEARANCE_M;
        };
        let torso = [pos[0], pos[1] + 1.0, pos[2]];
        if let Some(surf) = g.closest_point_and_normal(torso, Self::MAX_LIVE_CLEARANCE_M) {
            if surf.normal[1].abs() < 0.55 {
                return surf.dist.clamp(0.0, Self::MAX_LIVE_CLEARANCE_M);
            }
        } else {
            return Self::MAX_LIVE_CLEARANCE_M;
        }

        const RAYS: usize = 8;
        let mut min_d = Self::MAX_LIVE_CLEARANCE_M;
        for i in 0..RAYS {
            let ang = (i as f32) * (std::f32::consts::TAU / RAYS as f32);
            let (ux, uz) = ang.sin_cos();
            let end = [torso[0] + ux * min_d, torso[1], torso[2] + uz * min_d];
            if let Some((t, n)) = g.raycast_normal(torso, end) {
                if n[1].abs() < 0.55 {
                    min_d = (t * min_d).min(min_d);
                    if min_d <= 1e-3 {
                        return 0.0;
                    }
                }
            }
        }
        min_d
    }

    /// Signed horizontal angle in degrees `[-180, 180]` from `cam_fwd_xz` to `desired_dir_xz`
    /// (`+` turns right / `+yaw`, `-` turns left / `-yaw`, matching Warframe's camera basis).
    pub fn goal_angle_deg(cam_fwd_xz: [f32; 2], desired_dir_xz: [f32; 2]) -> f32 {
        let fl = cam_fwd_xz[0].hypot(cam_fwd_xz[1]);
        let dl = desired_dir_xz[0].hypot(desired_dir_xz[1]);
        if !fl.is_finite() || !dl.is_finite() || fl < 1e-4 || dl < 1e-4 {
            return 0.0;
        }
        let fx = cam_fwd_xz[0] / fl;
        let fz = cam_fwd_xz[1] / fl;
        let dx = desired_dir_xz[0] / dl;
        let dz = desired_dir_xz[1] / dl;
        let right_dot = dx * fz - dz * fx;
        let fwd_dot = dx * fx + dz * fz;
        right_dot.atan2(fwd_dot).to_degrees().clamp(-180.0, 180.0)
    }

    /// Computes `dt`-filtered `(cam_vel, cam_accel)` in `(rad/s, rad/s^2)`, rejecting attach gaps
    /// (`dt_s > 0.08 s`), duplicate sub-2ms polls (`dt_s < 0.002 s`), and scripted animations
    /// (`[X]` interact / transference) without emitting post-reset acceleration spikes.
    pub fn sample_cam_accel(
        &mut self,
        yaw: f32,
        pitch: f32,
        dt_s: f32,
        suppress_scripted: bool,
    ) -> (f32, f32) {
        if suppress_scripted || !yaw.is_finite() || !pitch.is_finite() || !dt_s.is_finite() {
            self.reset();
            return (0.0, 0.0);
        }
        if dt_s < Self::MIN_CAM_DT_S || dt_s > Self::MAX_CAM_DT_S {
            self.prev_yaw_pitch = Some((yaw, pitch));
            self.prev_cam_vel = None;
            return (0.0, 0.0);
        }
        let Some((py, pp)) = self.prev_yaw_pitch else {
            self.prev_yaw_pitch = Some((yaw, pitch));
            self.prev_cam_vel = None;
            return (0.0, 0.0);
        };

        let (sy0, cy0) = py.sin_cos();
        let (sp0, cp0) = pp.clamp(-1.55, 1.55).sin_cos();
        let f0 = [sy0 * cp0, sp0, cy0 * cp0];

        let (sy1, cy1) = yaw.sin_cos();
        let (sp1, cp1) = pitch.clamp(-1.55, 1.55).sin_cos();
        let f1 = [sy1 * cp1, sp1, cy1 * cp1];

        let df = [f1[0] - f0[0], f1[1] - f0[1], f1[2] - f0[2]];
        let chord = (df[0] * df[0] + df[1] * df[1] + df[2] * df[2]).sqrt();
        let dtheta = 2.0 * (0.5 * chord).clamp(0.0, 1.0).asin();

        let cam_vel = dtheta / dt_s;
        let cam_accel = self.prev_cam_vel.map_or(0.0, |pv| ((cam_vel - pv) / dt_s).abs());
        self.prev_yaw_pitch = Some((yaw, pitch));
        self.prev_cam_vel = Some(cam_vel);
        (cam_vel, cam_accel)
    }
}

#[cfg(test)]
mod tests {
    use super::exp_binary_search_furthest;

    #[test]
    fn exp_binary_search_furthest_matches_linear_in_o_log_jump_probes() {
        for last in [1usize, 2, 5, 16, 64] {
            for max_clear in 1..=last {
                let mut probes = 0usize;
                let got = exp_binary_search_furthest(0, last, |j| {
                    probes += 1;
                    j <= max_clear
                });
                assert_eq!(got, max_clear, "last={last}, max_clear={max_clear}");
                let jump_len = max_clear.max(1);
                let bound = 2 * (usize::BITS - jump_len.leading_zeros()) as usize + 2;
                assert!(
                    probes <= bound,
                    "last={last}, max_clear={max_clear}: probes={probes} exceeded O(log jump) bound {bound}"
                );
            }
        }
    }
}

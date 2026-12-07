//! Nav v2 adapters (`#164`): Open-World `Landscape` corridor & cave-handoff bridge,
//! single-state `FlightFollowCorridor` 6DOF controller, `K-Drive` surface steering,
//! and `LocomotionPolicy`-enforced Warframe / Operator ability adapters.

use serde::{Deserialize, Serialize};
use wf_proto::{
    CapabilitySnapshot, FrameKind, FrameSourceMode, LocomotionPolicy, VehicleKind, WorldTopology,
};
use wf_spatial::landscape::{
    CaveTransitionDetector, LandscapeConfig, LandscapeLocomotion, LandscapeZone,
    MacroLandscapeRoute, TerrainSkyRouter,
};
use wf_spatial::local_3d::Local3DPath;
use wf_spatial::navmesh::{CorridorEdgeKind, CorridorSegment, ParkourLinkKind};
use wf_spatial::physx::{Capsule, DynamicObstacle, DynamicObstacleKind, Geometry};
use wf_spatial::{d3, dxz};

use crate::abilities::{
    clear_los_range_m, should_cancel_gauss_rush, step_kdrive_turn, AbilityBuildParams,
};
use crate::physics::seg_aabb_hit;
use crate::nav_v2::ahead::{
    angle_between_xz, norm_xz, norm_xz_or, CorridorEvent, LOW_VENT_CEIL_H_M,
};
use crate::nav_v2::executor::{SkillContext, SkillDirective, SkillExtension, SkillState};
use crate::physics::TasWorldRef;
use crate::state::{AgentState, MoveMode, TasAction};
use crate::tas_arbiter::{SCAN_1, SCAN_2, SCAN_3, SCAN_4, SCAN_5, SCAN_SPACE};

/// Default open-sky lateral clearance width (m) when no flanking obstacle bounds a landscape leg.
const LANDSCAPE_SKY_OPEN_WIDTH_M: f32 = 16.0;
/// Default open-sky ceiling height (m) when upward raycast sees unobstructed sky.
const LANDSCAPE_SKY_OPEN_CEIL_M: f32 = 40.0;
/// Default open-ground lateral clearance width (m) for surface tracks.
const LANDSCAPE_GROUND_OPEN_WIDTH_M: f32 = 12.0;
/// Default open-ground ceiling height (m) when overhead sky is unobstructed.
const LANDSCAPE_GROUND_OPEN_CEIL_M: f32 = 30.0;
/// Width below which a landscape canyon/cave mouth segment is tagged as `CorridorEdgeKind::Doorway`.
const LANDSCAPE_DOORWAY_WIDTH_M: f32 = 2.2;
/// Maximum distance from final landscape waypoint to `goal` counted as `reached_goal = true`
/// (covers one 16 m grid cell diagonal half + 1.2 m surface offset while rejecting cave-mouth stops).
const LANDSCAPE_GOAL_REACHED_M: f32 = 18.0;

/// Converts a `TerrainSkyRouter` [`MacroLandscapeRoute`] (`Sky` or `Ground`) into the exact typed
/// [`Local3DPath`] corridor contract (`pts`, `jumps`, and `segments` with `portal_width_m`,
/// `ceiling_h_m`, `turn_angle_rad`, and `edge_kind`).
pub fn landscape_route_to_corridor(
    route: &MacroLandscapeRoute,
    goal: [f32; 3],
    geom: Option<&Geometry>,
) -> Local3DPath {
    let (raw_pts, compute_us, is_sky) = match route {
        MacroLandscapeRoute::Sky(sky) => (&sky.waypoints, sky.compute_us, true),
        MacroLandscapeRoute::Ground(ground) => (&ground.waypoints, ground.compute_us, false),
    };

    let mut pts: Vec<[f32; 3]> = Vec::with_capacity(raw_pts.len());
    for &p in raw_pts {
        if pts.last().is_none_or(|&prev| d3(prev, p) > 1e-3) {
            pts.push(p);
        }
    }

    let seg_count = pts.len().saturating_sub(1);
    let mut jumps = Vec::with_capacity(seg_count);
    let mut segments = Vec::with_capacity(seg_count);

    for i in 0..seg_count {
        let a = pts[i];
        let b = pts[i + 1];
        let dy = b[1] - a[1];
        let horiz = dxz(a, b);
        let turn_angle_rad = polyline_turn_angle_xz(&pts, i);

        let (portal_width_m, ceiling_h_m) = if is_sky {
            let width = probe_landscape_width(geom, a, b, 0.0, 0.5 * LANDSCAPE_SKY_OPEN_WIDTH_M);
            let ceil = probe_landscape_ceiling(geom, a, b, LANDSCAPE_SKY_OPEN_CEIL_M);
            (width, ceil)
        } else {
            // GroundTrack points sit at ground_y + 1.2 m; probe lateral clearance at +1.1 m above
            // the waypoint (~2.3 m AGL) so gentle 30-42 deg hillsides don't trigger false Doorways.
            let width =
                probe_landscape_width(geom, a, b, 1.1, 0.5 * LANDSCAPE_GROUND_OPEN_WIDTH_M);
            let ceil = probe_landscape_ceiling(geom, a, b, LANDSCAPE_GROUND_OPEN_CEIL_M);
            (width, ceil)
        };

        let (edge_kind, is_jump) = if is_sky && dy > 4.0 && horiz < 4.0 {
            (CorridorEdgeKind::Parkour(ParkourLinkKind::HighClimbOrFlight), true)
        } else if is_sky && dy < -4.0 && horiz < 4.0 {
            (CorridorEdgeKind::Parkour(ParkourLinkKind::Drop), true)
        } else if ceiling_h_m < LOW_VENT_CEIL_H_M {
            (CorridorEdgeKind::LowVent, false)
        } else if portal_width_m < LANDSCAPE_DOORWAY_WIDTH_M {
            (CorridorEdgeKind::Doorway, false)
        } else {
            (CorridorEdgeKind::Walk, false)
        };

        jumps.push(is_jump);
        segments.push(CorridorSegment {
            portal_width_m,
            ceiling_h_m,
            turn_angle_rad,
            edge_kind,
            link_user_id: None,
        });
    }

    let reached_goal = pts
        .last()
        .is_some_and(|&end| d3(end, goal) <= LANDSCAPE_GOAL_REACHED_M);
    Local3DPath {
        pts,
        jumps,
        segments,
        reached_goal,
        partial: !reached_goal,
        expanded_nodes: 0,
        compute_us,
    }
}

/// Output of one [`LandscapeTopologyBridge::update`] evaluation across the outdoor/cave seam.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LandscapeBridgeUpdate {
    pub zone: LandscapeZone,
    /// Effective active topology (`Landscape` outdoors, `Indoor` at cave mouth / inside cave).
    pub topology: WorldTopology,
    /// True when routing should hand off to `IndoorNavMesh` (`CaveEntrance` or `SubterraneanIndoor`).
    pub handoff_to_indoor: bool,
    /// True when Archwing / K-Drive must dismount for cave entry or subterranean traversal.
    pub should_dismount_vehicle: bool,
    /// World position of the detected cave entrance portal, when approaching/crossing a cave mouth.
    pub cave_portal: Option<[f32; 3]>,
}

/// Wraps [`CaveTransitionDetector`] and [`TerrainSkyRouter`] so open-world outdoor routing emits
/// typed [`Local3DPath`] corridors and smoothly hands off to `IndoorNavMesh` at cave entrances
/// and back to `Landscape` outdoors without boundary thrashing.
#[derive(Clone, Debug)]
pub struct LandscapeTopologyBridge {
    router: TerrainSkyRouter,
    cave_detector: CaveTransitionDetector,
    active_topology: WorldTopology,
}

impl LandscapeTopologyBridge {
    pub fn new(router: TerrainSkyRouter, hysteresis_m: f32) -> Self {
        Self {
            router,
            cave_detector: CaveTransitionDetector::new(hysteresis_m),
            active_topology: WorldTopology::Landscape,
        }
    }

    pub fn from_geometry(
        geom: &Geometry,
        cfg: LandscapeConfig,
        hysteresis_m: f32,
    ) -> Option<Self> {
        TerrainSkyRouter::from_geometry(geom, cfg).map(|router| Self::new(router, hysteresis_m))
    }

    pub fn reset(&mut self) {
        let hyst = self.cave_detector.hysteresis_m();
        self.cave_detector = CaveTransitionDetector::new(hyst);
        self.active_topology = WorldTopology::Landscape;
    }

    pub fn router(&self) -> &TerrainSkyRouter {
        &self.router
    }

    pub fn cave_detector(&self) -> &CaveTransitionDetector {
        &self.cave_detector
    }

    pub fn current_zone(&self) -> LandscapeZone {
        self.cave_detector.current_zone()
    }

    pub fn effective_topology(&self) -> WorldTopology {
        self.active_topology
    }

    /// Updates cave/outdoor zone hysteresis and computes whether routing should use `Landscape`
    /// (`TerrainSkyRouter`) or hand off to `IndoorNavMesh`.
    pub fn update(
        &mut self,
        geom: &Geometry,
        player_pos: [f32; 3],
        goal_pos: Option<[f32; 3]>,
    ) -> LandscapeBridgeUpdate {
        let zone = self
            .cave_detector
            .update(geom, Some(self.router.grid()), player_pos, goal_pos);
        let (topology, handoff_to_indoor, should_dismount_vehicle, cave_portal) = match zone {
            LandscapeZone::OpenSky => (WorldTopology::Landscape, false, false, None),
            LandscapeZone::CaveEntrance {
                portal_pos,
                should_dismount_vehicle,
            } => (
                WorldTopology::Indoor,
                true,
                should_dismount_vehicle,
                Some(portal_pos),
            ),
            LandscapeZone::SubterraneanIndoor => (WorldTopology::Indoor, true, true, None),
        };
        self.active_topology = topology;
        LandscapeBridgeUpdate {
            zone,
            topology,
            handoff_to_indoor,
            should_dismount_vehicle,
            cave_portal,
        }
    }

    /// Selects `SkyFlight` vs `SurfaceTrack` strictly obeying [`LocomotionPolicy`] and
    /// [`CapabilitySnapshot`] permissions.
    pub fn choose_locomotion(
        &self,
        policy: &LocomotionPolicy,
        cap: &CapabilitySnapshot,
        geom: Option<&Geometry>,
        start: [f32; 3],
        goal: [f32; 3],
    ) -> LandscapeLocomotion {
        let sky_span_ok = match geom {
            Some(g) => self.router.should_use_sky_corridor(g, start, goal),
            None => d3(start, goal) > self.router.config().min_sky_span_m,
        };
        if !sky_span_ok {
            return LandscapeLocomotion::SurfaceTrack;
        }

        let archwing_ok = policy.allow_archwing
            && (cap.vehicle == VehicleKind::Archwing
                || (!cap.carrying_item && cap.archwing_gear_ready));
        let operator_ok = policy.allow_operator
            && cap.operator_available
            && !cap.carrying_item
            && cap.vehicle == VehicleKind::Operator;
        let eff_frame = policy.effective_frame(cap.frame);
        let flight_frame_ok = !cap.nullified
            && matches!(
                eff_frame,
                FrameKind::Titania | FrameKind::Wukong | FrameKind::Zephyr
            )
            && policy.frame_ability_enabled(eff_frame);

        if archwing_ok || operator_ok || flight_frame_ok {
            LandscapeLocomotion::SkyFlight
        } else {
            LandscapeLocomotion::SurfaceTrack
        }
    }

    /// Plans an outdoor typed [`Local3DPath`] via [`TerrainSkyRouter`]. Returns `None` once deep
    /// inside a cave (`SubterraneanIndoor`) so `IndoorNavMesh` exclusively owns subterranean routing.
    pub fn plan_corridor(
        &self,
        geom: Option<&Geometry>,
        start: [f32; 3],
        goal: [f32; 3],
        policy: &LocomotionPolicy,
        cap: &CapabilitySnapshot,
    ) -> Option<Local3DPath> {
        let (target, mode) = match self.cave_detector.current_zone() {
            LandscapeZone::SubterraneanIndoor => return None,
            LandscapeZone::CaveEntrance { portal_pos, .. } => {
                (portal_pos, LandscapeLocomotion::SurfaceTrack)
            }
            LandscapeZone::OpenSky => (
                goal,
                self.choose_locomotion(policy, cap, geom, start, goal),
            ),
        };
        let route = self.router.plan_route(geom, start, target, mode)?;
        Some(landscape_route_to_corridor(&route, goal, geom))
    }
}

fn polyline_turn_angle_xz(pts: &[[f32; 3]], idx: usize) -> f32 {
    if idx + 2 >= pts.len() {
        return 0.0;
    }
    let d0 = norm_xz([pts[idx + 1][0] - pts[idx][0], pts[idx + 1][2] - pts[idx][2]]);
    let d1 = norm_xz([
        pts[idx + 2][0] - pts[idx + 1][0],
        pts[idx + 2][2] - pts[idx + 1][2],
    ]);
    match (d0, d1) {
        (Some(a), Some(b)) => angle_between_xz(a, b),
        _ => 0.0,
    }
}

fn probe_landscape_width(
    geom: Option<&Geometry>,
    a: [f32; 3],
    b: [f32; 3],
    y_offset: f32,
    half_max_m: f32,
) -> f32 {
    let Some(g) = geom else {
        return 2.0 * half_max_m;
    };
    let mid = [
        0.5 * (a[0] + b[0]),
        0.5 * (a[1] + b[1]) + y_offset,
        0.5 * (a[2] + b[2]),
    ];
    let (px, pz) = match norm_xz([b[0] - a[0], b[2] - a[2]]) {
        Some([ux, uz]) => (-uz, ux),
        None => (1.0, 0.0),
    };
    let left_d = g
        .raycast(
            mid,
            [mid[0] + px * half_max_m, mid[1], mid[2] + pz * half_max_m],
        )
        .map_or(half_max_m, |t| t * half_max_m);
    let right_d = g
        .raycast(
            mid,
            [mid[0] - px * half_max_m, mid[1], mid[2] - pz * half_max_m],
        )
        .map_or(half_max_m, |t| t * half_max_m);
    (left_d + right_d).max(0.2)
}

fn probe_landscape_ceiling(
    geom: Option<&Geometry>,
    a: [f32; 3],
    b: [f32; 3],
    max_ceil_m: f32,
) -> f32 {
    let Some(g) = geom else {
        return max_ceil_m;
    };
    let mid = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1]), 0.5 * (a[2] + b[2])];
    let mut best = max_ceil_m;
    for p in [a, mid, b] {
        let start = [p[0], p[1] + 0.35, p[2]];
        let top = [p[0] + 0.02, p[1] + max_ceil_m, p[2] + 0.02];
        if let Some(t) = g.raycast(start, top) {
            if t > 1e-3 {
                best = best.min(0.35 + (max_ceil_m - 0.35) * t);
            }
        }
    }
    best
}

/// Forward 3D LOS chord shortcut scan horizon (m) for [`FlightFollowCorridor`].
pub const FLIGHT_LOS_SCAN_M: f32 = 28.0;
/// Live 3D surface clearance threshold (m) below which [`FlightFollowCorridor`] blends wall/ceiling
/// repulsion into the 6DOF thrust vector.
pub const FLIGHT_WALL_REPULSION_CLR_M: f32 = 1.1;
/// Minimum clear 3D chord length (m) required to activate flight boost / Archwing Blink.
pub const FLIGHT_BOOST_MIN_CHORD_M: f32 = 18.0;
/// Standard 6DOF flight capsule radius (m) for `Wukong`, `Archwing`, and `Sharkwing`.
pub const FLIGHT_STANDARD_CAPSULE_R_M: f32 = 0.45;
/// Compact Razorwing capsule radius (m) for `Titania`.
pub const FLIGHT_TITANIA_CAPSULE_R_M: f32 = 0.25;

/// Active 6DOF flight form handled by [`FlightFollowCorridor`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FlightKind {
    Titania,
    Wukong,
    Archwing,
    Sharkwing,
}

impl FlightKind {
    /// Collision capsule used for 3D LOS chord shortcuts (`r = 0.25 m` for `Titania`, `0.45 m` otherwise).
    pub const fn capsule(self) -> Capsule {
        match self {
            Self::Titania => Capsule {
                radius: FLIGHT_TITANIA_CAPSULE_R_M,
                height: 0.65,
            },
            Self::Wukong | Self::Archwing | Self::Sharkwing => Capsule {
                radius: FLIGHT_STANDARD_CAPSULE_R_M,
                height: 1.15,
            },
        }
    }

    pub const fn reason_label(self, boost: bool) -> &'static str {
        match (self, boost) {
            (Self::Titania, true) => "flight_follow_titania_boost",
            (Self::Titania, false) => "flight_follow_titania",
            (Self::Wukong, true) => "flight_follow_wukong_boost",
            (Self::Wukong, false) => "flight_follow_wukong",
            (Self::Archwing, true) => "flight_follow_archwing_blink_boost",
            (Self::Archwing, false) => "flight_follow_archwing",
            (Self::Sharkwing, true) => "flight_follow_sharkwing_boost",
            (Self::Sharkwing, false) => "flight_follow_sharkwing",
        }
    }
}

/// Detailed 6DOF flight evaluation emitted by [`FlightFollowCorridor::evaluate`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlightFollowDecision {
    pub directive: SkillDirective,
    pub kind: FlightKind,
    pub shortcut_target: [f32; 3],
    pub chord_dist_m: f32,
    pub live_clearance_m: f32,
    pub repulsion_vec: [f32; 3],
    pub blink_recommended: bool,
}

/// Single-state 6DOF corridor follower for `Titania`, `Wukong`, `Archwing`, and `Sharkwing`.
///
/// Combines furthest-clear 3D LOS capsule-swept chord shortcutting (up to `28 m`), 3D wall and
/// ceiling repulsion (`Geometry::clearance_gradient_xz` + vertical gradient when clearance `< 1.1 m`),
/// and afterburner/Blink boost activation on clear chords `>= 18 m`.
#[derive(Clone, Copy, Debug)]
pub struct FlightFollowCorridor {
    pub scan_horizon_m: f32,
    pub sample_step_m: f32,
    pub wall_repulsion_clr_m: f32,
    pub wall_repulsion_weight: f32,
    pub boost_min_chord_m: f32,
}

impl Default for FlightFollowCorridor {
    fn default() -> Self {
        Self {
            scan_horizon_m: FLIGHT_LOS_SCAN_M,
            sample_step_m: 2.0,
            wall_repulsion_clr_m: FLIGHT_WALL_REPULSION_CLR_M,
            wall_repulsion_weight: 0.65,
            boost_min_chord_m: FLIGHT_BOOST_MIN_CHORD_M,
        }
    }
}

impl FlightFollowCorridor {
    /// Evaluates one 6DOF `FlightFollow` tick along `ctx.input.path` with full diagnostic fields.
    pub fn evaluate(&self, ctx: &SkillContext<'_>, kind: FlightKind) -> FlightFollowDecision {
        let pos = ctx.input.state.pos;
        let path = ctx.input.path;
        let geom = ctx.input.geom;
        let dynamics = ctx.input.dynamics;
        let cap = kind.capsule();

        let (shortcut_target, chord_dist_m) =
            self.find_furthest_clear_chord(pos, path, ctx.ahead.lookahead_pt, cap, geom, dynamics);

        let fallback_dir = norm3_or(
            [ctx.ahead.chord_dir_xz[0], 0.0, ctx.ahead.chord_dir_xz[1]],
            [0.0, 0.0, 1.0],
        );
        let chord_dir = norm3_or(
            [
                shortcut_target[0] - pos[0],
                shortcut_target[1] - pos[1],
                shortcut_target[2] - pos[2],
            ],
            fallback_dir,
        );

        let (live_clearance_m, repulsion_vec) = self.compute_wall_repulsion(pos, cap, geom);
        let thrust_dir = norm3_or(
            [
                chord_dir[0] + repulsion_vec[0],
                chord_dir[1] + repulsion_vec[1],
                chord_dir[2] + repulsion_vec[2],
            ],
            chord_dir,
        );

        let clear_of_walls = live_clearance_m >= cap.radius + 0.15;
        let boost = chord_dist_m >= self.boost_min_chord_m && clear_of_walls;
        let blink_recommended = kind == FlightKind::Archwing && boost;

        let directive = SkillDirective {
            state: SkillState::FlightFollow,
            action: TasAction::FlightThrust3D {
                dir: thrust_dir,
                boost,
            },
            move_dir_xz: norm_xz_or([thrust_dir[0], thrust_dir[2]], ctx.ahead.chord_dir_xz),
            look_dir: thrust_dir,
            pre_turn_camera: false,
            reason: kind.reason_label(boost),
        };

        FlightFollowDecision {
            directive,
            kind,
            shortcut_target,
            chord_dist_m,
            live_clearance_m,
            repulsion_vec,
            blink_recommended,
        }
    }

    /// Convenience wrapper returning only the [`SkillDirective`] for `SkillExtension::try_flight_follow`.
    pub fn directive(&self, ctx: &SkillContext<'_>, kind: FlightKind) -> SkillDirective {
        self.evaluate(ctx, kind).directive
    }

    fn find_furthest_clear_chord(
        &self,
        pos: [f32; 3],
        path: &Local3DPath,
        fallback_target: [f32; 3],
        cap: Capsule,
        geom: Option<&Geometry>,
        dynamics: &[DynamicObstacle],
    ) -> ([f32; 3], f32) {
        if path.pts.len() < 2 {
            let tgt = path.pts.first().copied().unwrap_or(fallback_target);
            let clear = flight_capsule_clear(pos, tgt, cap, geom, dynamics);
            return (tgt, if clear { d3(pos, tgt) } else { 0.0 });
        }

        let (start_seg, proj) = project_onto_pts(pos, &path.pts);
        let horizon = self.scan_horizon_m.max(2.0);
        let step = self.sample_step_m.max(0.5);

        let mut samples: Vec<[f32; 3]> = Vec::with_capacity(24);
        let mut traveled = 0.0f32;
        let mut cur = proj;

        for seg_idx in start_seg..path.pts.len() - 1 {
            if traveled >= horizon {
                break;
            }
            let next = path.pts[seg_idx + 1];
            let seg_len = d3(cur, next);
            if seg_len <= 1e-4 {
                cur = next;
                continue;
            }
            let take = seg_len.min(horizon - traveled);
            let mut s = step;
            while s < take - 0.25 {
                let f = s / seg_len;
                samples.push([
                    cur[0] + (next[0] - cur[0]) * f,
                    cur[1] + (next[1] - cur[1]) * f,
                    cur[2] + (next[2] - cur[2]) * f,
                ]);
                s += step;
            }
            let end_f = take / seg_len;
            let end_pt = [
                cur[0] + (next[0] - cur[0]) * end_f,
                cur[1] + (next[1] - cur[1]) * end_f,
                cur[2] + (next[2] - cur[2]) * end_f,
            ];
            samples.push(end_pt);
            traveled += take;
            cur = next;
        }

        // Binary search for the furthest unobstructed 3D LOS chord shortcut (O(log N) sweeps).
        if let Some(found) = binary_search_furthest_clear(samples.len(), |idx| {
            let cand = lift_floor_waypoint_for_flight(samples[idx], cap, geom);
            let dist = d3(pos, cand);
            if dist < 0.20 {
                ChordProbe::TooClose
            } else if flight_capsule_clear(pos, cand, cap, geom, dynamics) {
                ChordProbe::Clear((cand, dist))
            } else {
                ChordProbe::Blocked
            }
        }) {
            return found;
        }

        let fb = lift_floor_waypoint_for_flight(fallback_target, cap, geom);
        let fb_dist = if flight_capsule_clear(pos, fb, cap, geom, dynamics) {
            d3(pos, fb)
        } else {
            0.0
        };
        (fb, fb_dist)
    }

    fn compute_wall_repulsion(
        &self,
        pos: [f32; 3],
        cap: Capsule,
        geom: Option<&Geometry>,
    ) -> (f32, [f32; 3]) {
        let Some(g) = geom else {
            return (f32::INFINITY, [0.0; 3]);
        };
        let center = [pos[0], pos[1] + 0.5 * cap.height, pos[2]];
        let probe_max = self.wall_repulsion_clr_m.max(0.5);
        let clr = g.point_distance(center, probe_max);
        if clr >= probe_max {
            return (clr, [0.0; 3]);
        }

        let grad_range = (probe_max + 0.5).max(1.6);
        let g_xz = g.clearance_gradient_xz(center, grad_range);
        let eps = 0.35f32;
        let g_y = (g.point_distance([center[0], center[1] + eps, center[2]], grad_range)
            - g.point_distance([center[0], center[1] - eps, center[2]], grad_range))
            / (2.0 * eps);

        let raw = [g_xz[0], g_y, g_xz[1]];
        let mag = (raw[0] * raw[0] + raw[1] * raw[1] + raw[2] * raw[2]).sqrt();
        if !mag.is_finite() || mag <= 1e-3 {
            return (clr, [0.0; 3]);
        }
        let weight = ((probe_max - clr) / probe_max).clamp(0.0, 1.0) * self.wall_repulsion_weight;
        (
            clr,
            [raw[0] / mag * weight, raw[1] / mag * weight, raw[2] / mag * weight],
        )
    }
}

#[derive(Clone, Copy)]
enum ChordProbe<T> {
    TooClose,
    Clear(T),
    Blocked,
}

/// Finds the largest index in `0..len` returning [`ChordProbe::Clear`] in `O(log N)` probes,
/// fast-pathing open corridors in 1 probe by checking `len - 1` first.
fn binary_search_furthest_clear<T>(
    len: usize,
    mut probe: impl FnMut(usize) -> ChordProbe<T>,
) -> Option<T> {
    if len == 0 {
        return None;
    }
    if let ChordProbe::Clear(val) = probe(len - 1) {
        return Some(val);
    }
    let mut lo = 0usize;
    let mut hi = len - 1;
    let mut best: Option<T> = None;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        match probe(mid) {
            ChordProbe::TooClose => lo = mid + 1,
            ChordProbe::Clear(val) => {
                best = Some(val);
                lo = mid + 1;
            }
            ChordProbe::Blocked => hi = mid,
        }
    }
    best
}

fn lift_floor_waypoint_for_flight(
    pt: [f32; 3],
    cap: Capsule,
    geom: Option<&Geometry>,
) -> [f32; 3] {
    let Some(g) = geom else {
        return pt;
    };
    let near_floor = g
        .raycast([pt[0], pt[1] + 0.25, pt[2]], [pt[0], pt[1] - 0.45, pt[2]])
        .is_some();
    if !near_floor {
        return pt;
    }
    let ceil_h = g
        .raycast([pt[0], pt[1] + 0.25, pt[2]], [pt[0], pt[1] + 4.0, pt[2]])
        .map_or(4.0, |t| 0.25 + 3.75 * t);
    let max_lift = (ceil_h - cap.height - 0.25).clamp(0.0, 0.40);
    [pt[0], pt[1] + max_lift, pt[2]]
}

fn flight_capsule_clear(
    a: [f32; 3],
    b: [f32; 3],
    cap: Capsule,
    geom: Option<&Geometry>,
    dynamics: &[DynamicObstacle],
) -> bool {
    if let Some(g) = geom {
        if g.capsule_sweep(a, b, cap).is_some() {
            return false;
        }
    }
    for obs in dynamics {
        if !obs.has_valid_bounds()
            || !matches!(
                obs.kind,
                DynamicObstacleKind::TallPillar | DynamicObstacleKind::PopUpBarrier
            )
        {
            continue;
        }
        let lo = [
            obs.lo[0] - cap.radius,
            obs.lo[1] - cap.height,
            obs.lo[2] - cap.radius,
        ];
        let hi = [obs.hi[0] + cap.radius, obs.hi[1], obs.hi[2] + cap.radius];
        if seg_aabb_hit(a, b, lo, hi).is_some() {
            return false;
        }
    }
    true
}

fn project_onto_pts(pos: [f32; 3], pts: &[[f32; 3]]) -> (usize, [f32; 3]) {
    let mut best_seg = 0usize;
    let mut best_proj = pts[0];
    let mut best_d2 = f32::INFINITY;
    for i in 0..pts.len() - 1 {
        let a = pts[i];
        let b = pts[i + 1];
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
        let d2 = dx * dx + dy * dy + dz * dz;
        if d2 < best_d2 {
            best_d2 = d2;
            best_seg = i;
            best_proj = proj;
        }
    }
    (best_seg, best_proj)
}

#[inline]
fn norm3_or(v: [f32; 3], fallback: [f32; 3]) -> [f32; 3] {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if n.is_finite() && n > 1e-4 {
        [v[0] / n, v[1] / n, v[2] / n]
    } else {
        fallback
    }
}

/// Default AT Set 1 scan code for Archwing Launcher (`F9`).
pub const SCAN_ARCHWING_LAUNCHER: u16 = 0x43;
/// Default AT Set 1 scan code for K-Drive Launcher (`F10`).
pub const SCAN_KDRIVE_LAUNCHER: u16 = 0x44;

/// Minimum unbroken straight clearance (m) to trigger `Wukong` Cloud Walker `[2]`.
pub const WUKONG_CLOUD_MIN_STRAIGHT_M: f32 = 12.0;
/// Remaining buff threshold (s) below which `Volt [2]` and `Saryn [2]` refresh speed buffs.
pub const SPEED_BUFF_REFRESH_S: f32 = 1.0;
/// Minimum clear straightaway (m) to initiate `Gauss` Mach Rush `[1]`.
pub const GAUSS_RUSH_MIN_STRAIGHT_M: f32 = 16.0;
/// Minimum clear 3D LOS chord (m) to cast `Nova` Wormhole `[3]`.
pub const NOVA_WORMHOLE_MIN_LOS_M: f32 = 20.0;
/// Minimum clear open/air chord (m) to cast `Zephyr` TailWind `[1]`.
pub const ZEPHYR_TAILWIND_MIN_CHORD_M: f32 = 18.0;
/// Minimum clear chord (m) and Operator energy required for optional `Operator` VoidSling.
pub const OPERATOR_SLING_MIN_CLEAR_M: f32 = 16.0;
pub const OPERATOR_SLING_MIN_ENERGY: f32 = 25.0;

/// Live policy, capability, and vehicle state handed to [`PolicyAdapter`] each 60 Hz tick.
#[derive(Clone, Copy, Debug)]
pub struct PolicyAdapterInput<'a> {
    pub policy: &'a LocomotionPolicy,
    pub capabilities: &'a CapabilitySnapshot,
    pub topology: WorldTopology,
    /// True near interact stops, consoles, extraction triggers, or cave mouths.
    pub near_interact: bool,
    pub in_operator: bool,
    pub in_archwing: bool,
    pub in_kdrive: bool,
    pub small_obstacle_ahead: bool,
    pub gauss_rush_active: bool,
    pub params: AbilityBuildParams,
}

impl<'a> PolicyAdapterInput<'a> {
    pub fn new(policy: &'a LocomotionPolicy, capabilities: &'a CapabilitySnapshot) -> Self {
        Self {
            policy,
            capabilities,
            topology: WorldTopology::Indoor,
            near_interact: false,
            in_operator: capabilities.vehicle == VehicleKind::Operator,
            in_archwing: capabilities.vehicle == VehicleKind::Archwing,
            in_kdrive: capabilities.vehicle == VehicleKind::KDrive,
            small_obstacle_ahead: false,
            gauss_rush_active: false,
            params: AbilityBuildParams::default_const(),
        }
    }
}

/// Ability, vehicle launcher, or form-toggle trigger produced by [`PolicyAdapter`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AbilityTrigger {
    /// Hardware AT Set 1 scan code (`SCAN_1..SCAN_5`, `SCAN_SPACE`, `F9`, `F10`), or `None` when
    /// releasing a held ability (e.g., `Gauss` Mach Rush pre-turn cancel slide).
    pub scan_code: Option<u16>,
    pub action: TasAction,
    /// True for non-blocking casts/holds (`Volt [2]`, `Saryn [2]`, `Gauss [1]`) that fire without
    /// interrupting `TacticalSkillExecutor` parkour.
    pub non_blocking: bool,
    /// True when `scan_code` should be held continuously rather than tapped (`Gauss` Mach Rush).
    pub hold: bool,
    pub reason: &'static str,
}

/// Unified Nav v2 locomotion policy enforcer, `FlightFollowCorridor` dispatcher, `K-Drive` surface
/// steerer, and 7-Warframe + optional `Operator` ability adapter.
#[derive(Clone, Copy, Debug, Default)]
pub struct PolicyAdapter {
    pub flight: FlightFollowCorridor,
}

impl PolicyAdapter {
    pub fn new(flight: FlightFollowCorridor) -> Self {
        Self { flight }
    }

    /// Resolves which 6DOF [`FlightKind`] is currently active and permitted by [`LocomotionPolicy`].
    pub fn resolve_active_flight_kind(
        state: &AgentState,
        policy_ctx: &PolicyAdapterInput<'_>,
    ) -> Option<FlightKind> {
        let policy = policy_ctx.policy;
        let cap = policy_ctx.capabilities;

        if state.in_water {
            return Some(FlightKind::Sharkwing);
        }
        if policy_ctx.near_interact {
            return None;
        }
        let in_archwing = policy_ctx.in_archwing || cap.vehicle == VehicleKind::Archwing;
        if in_archwing {
            return policy.allow_archwing.then_some(FlightKind::Archwing);
        }
        if state.mode != MoveMode::Flight3D {
            return None;
        }

        let eff = policy.effective_frame(cap.frame);
        let energy = state.frame_energy.min(cap.frame_energy);
        match eff {
            FrameKind::Titania => {
                let min_stay = (policy_ctx.params.titania_energy_min * 0.35).max(8.0);
                (policy.frame_ability_enabled(FrameKind::Titania)
                    && !cap.nullified
                    && !cap.carrying_item
                    && energy >= min_stay)
                    .then_some(FlightKind::Titania)
            }
            FrameKind::Wukong => (policy.frame_ability_enabled(FrameKind::Wukong) && !cap.nullified)
                .then_some(FlightKind::Wukong),
            _ => None,
        }
    }

    /// Runs [`FlightFollowCorridor`] whenever an allowed 6DOF flight form (`Sharkwing`, `Archwing`,
    /// `Titania`, or `Wukong`) is active.
    pub fn try_flight_follow(
        &mut self,
        ctx: &SkillContext<'_>,
        policy_ctx: &PolicyAdapterInput<'_>,
    ) -> Option<SkillDirective> {
        let kind = Self::resolve_active_flight_kind(ctx.input.state, policy_ctx)?;
        let directive = self.flight.directive(ctx, kind);
        Self::sanitize_action(directive.action, policy_ctx.policy)?;
        Some(directive)
    }

    /// Steers an active Open-World `K-Drive` along the corridor with turn-radius modulation,
    /// boulder/wall clearance repulsion, and small-obstacle hops. Strictly gated by
    /// `policy.allow_kdrive` and outdoor non-interact topology.
    pub fn try_kdrive_steer(
        &mut self,
        ctx: &SkillContext<'_>,
        policy_ctx: &PolicyAdapterInput<'_>,
    ) -> Option<SkillDirective> {
        let policy = policy_ctx.policy;
        let cap = policy_ctx.capabilities;
        let st = ctx.input.state;
        let in_kdrive = policy_ctx.in_kdrive || cap.vehicle == VehicleKind::KDrive;

        if !in_kdrive
            || !policy.allow_kdrive
            || policy_ctx.topology != WorldTopology::Landscape
            || st.in_water
            || policy_ctx.near_interact
            || cap.carrying_item
        {
            return None;
        }

        let ahead = ctx.ahead;
        let mut wish_xz = norm_xz_or(
            [
                ahead.lookahead_pt[0] - st.pos[0],
                ahead.lookahead_pt[2] - st.pos[2],
            ],
            ahead.chord_dir_xz,
        );

        // Blend lateral clearance gradient when grazing boulders/trees (< 1.5 m).
        if let Some(g) = ctx.input.geom {
            let probe = [st.pos[0], st.pos[1] + 0.9, st.pos[2]];
            let clr = g.point_distance(probe, 1.5);
            if clr < 1.5 {
                let grad = g.clearance_gradient_xz(probe, 2.0);
                if let Some(g_dir) = norm_xz(grad) {
                    let w = ((1.5 - clr) / 1.5).clamp(0.0, 1.0) * 0.50;
                    wish_xz = norm_xz_or([wish_xz[0] + g_dir[0] * w, wish_xz[1] + g_dir[1] * w], wish_xz);
                }
            }
        }

        let dt = ctx.input.dt_s.clamp(0.005, 0.10);
        let (_, next_vel, _) = step_kdrive_turn(
            st.pos,
            [st.vel[0], st.vel[2]],
            wish_xz,
            policy_ctx.small_obstacle_ahead,
            dt,
            &policy_ctx.params,
        );
        let dir_xz = norm_xz_or([next_vel[0], next_vel[2]], wish_xz);
        let look_dir = [dir_xz[0], 0.03, dir_xz[1]];

        let (action, reason) = if policy_ctx.small_obstacle_ahead {
            (TasAction::DoubleJump { dir: dir_xz }, "kdrive_obstacle_hop")
        } else {
            (TasAction::Sprint { dir: dir_xz }, "kdrive_surface_steer")
        };

        Some(SkillDirective {
            state: SkillState::CornerSlideRoll,
            action,
            move_dir_xz: dir_xz,
            look_dir,
            pre_turn_camera: false,
            reason,
        })
    }

    /// Evaluates open-world vehicle gear launcher deployment (`Archwing` `F9` or `K-Drive` `F10`),
    /// strictly enforcing `policy.allow_archwing`, `policy.allow_kdrive`, and dismount zones.
    pub fn try_vehicle_launch(
        &self,
        ctx: &SkillContext<'_>,
        policy_ctx: &PolicyAdapterInput<'_>,
    ) -> Option<AbilityTrigger> {
        let policy = policy_ctx.policy;
        let cap = policy_ctx.capabilities;
        let st = ctx.input.state;
        let in_any_vehicle = policy_ctx.in_archwing
            || policy_ctx.in_kdrive
            || policy_ctx.in_operator
            || cap.vehicle != VehicleKind::None;

        if policy_ctx.topology != WorldTopology::Landscape
            || in_any_vehicle
            || st.in_water
            || st.mode == MoveMode::Flight3D
            || policy_ctx.near_interact
            || cap.carrying_item
            || ctx.ahead.dist_to_goal_m < policy_ctx.params.vehicle_dismount_dist_m
        {
            return None;
        }

        if policy.allow_archwing && cap.archwing_gear_ready {
            return Some(AbilityTrigger {
                scan_code: Some(SCAN_ARCHWING_LAUNCHER),
                action: TasAction::FlightThrust3D {
                    dir: norm3_or([ctx.ahead.chord_dir_xz[0], 0.2, ctx.ahead.chord_dir_xz[1]], [0.0, 0.2, 1.0]),
                    boost: false,
                },
                non_blocking: false,
                hold: false,
                reason: "archwing_launcher",
            });
        }

        if policy.allow_kdrive && cap.kdrive_gear_ready {
            return Some(AbilityTrigger {
                scan_code: Some(SCAN_KDRIVE_LAUNCHER),
                action: TasAction::Sprint {
                    dir: ctx.ahead.chord_dir_xz,
                },
                non_blocking: false,
                hold: false,
                reason: "kdrive_launcher",
            });
        }

        None
    }

    /// Evaluates the 7 Warframe mobility adapters (`Titania`, `Wukong`, `Volt`, `Saryn`, `Gauss`,
    /// `Nova`, `Zephyr`) plus optional `Operator` Transference / VoidSling under strict
    /// [`LocomotionPolicy`] enforcement.
    ///
    /// Hard invariant: when `policy.allow_operator == false`, NEVER emits
    /// `TasAction::TransferenceToggle`, `TasAction::VoidSling`, or `SCAN_5`.
    pub fn evaluate_ability_modifier(
        &mut self,
        ctx: &SkillContext<'_>,
        policy_ctx: &PolicyAdapterInput<'_>,
    ) -> Option<AbilityTrigger> {
        let trigger = self.evaluate_ability_modifier_raw(ctx, policy_ctx)?;
        Self::sanitize_trigger(trigger, policy_ctx.policy)
    }

    /// Strips any [`TasAction`] forbidden by [`LocomotionPolicy`].
    ///
    /// When `policy.allow_operator == false`, `TransferenceToggle`, `VoidSling`, and `AbilityCast(5)`
    /// ALWAYS return `None`.
    pub fn sanitize_action(action: TasAction, policy: &LocomotionPolicy) -> Option<TasAction> {
        match action {
            TasAction::TransferenceToggle | TasAction::VoidSling { .. } => {
                policy.allow_operator.then_some(action)
            }
            TasAction::WormholeCast { .. } => {
                policy.frame_ability_enabled(FrameKind::Nova).then_some(action)
            }
            TasAction::AbilityCast(5) => policy.allow_operator.then_some(action),
            TasAction::AbilityCast(_) => {
                if !any_frame_ability_allowed(policy) {
                    None
                } else {
                    Some(action)
                }
            }
            _ => Some(action),
        }
    }

    /// Strips hardware scan codes forbidden by [`LocomotionPolicy`] (guarantees `SCAN_5` is never
    /// emitted when `policy.allow_operator == false`).
    pub const fn sanitize_scan_code(scan_code: u16, policy: &LocomotionPolicy) -> Option<u16> {
        if !policy.allow_operator && scan_code == SCAN_5 {
            None
        } else {
            Some(scan_code)
        }
    }

    fn sanitize_trigger(
        trigger: AbilityTrigger,
        policy: &LocomotionPolicy,
    ) -> Option<AbilityTrigger> {
        Self::sanitize_action(trigger.action, policy)?;
        if let Some(sc) = trigger.scan_code {
            Self::sanitize_scan_code(sc, policy)?;
        }
        Some(trigger)
    }

    fn evaluate_ability_modifier_raw(
        &mut self,
        ctx: &SkillContext<'_>,
        policy_ctx: &PolicyAdapterInput<'_>,
    ) -> Option<AbilityTrigger> {
        let st = ctx.input.state;
        let ahead = ctx.ahead;
        let policy = policy_ctx.policy;
        let cap = policy_ctx.capabilities;
        let params = &policy_ctx.params;

        let in_archwing = policy_ctx.in_archwing || cap.vehicle == VehicleKind::Archwing;
        let in_kdrive = policy_ctx.in_kdrive || cap.vehicle == VehicleKind::KDrive;
        let in_operator = policy_ctx.in_operator || cap.vehicle == VehicleKind::Operator;
        if st.in_water || in_archwing || in_kdrive {
            return None;
        }

        let stop_dist = resolve_stop_dist(st.pos, ctx.input.stop_goal, ahead);
        let near_interact = policy_ctx.near_interact || stop_dist.is_some_and(|d| d < 6.0);
        let frame_energy = st.frame_energy.min(cap.frame_energy);
        let op_energy = st.sling_energy.min(cap.operator_energy);
        let buff_rem = st.buff_remaining_s.max(cap.speed_buff_remaining_s);

        // Active Operator state: strictly gated by allow_operator + availability + non-carry/interact.
        if in_operator {
            if !policy.allow_operator
                || !cap.operator_available
                || cap.carrying_item
                || near_interact
                || op_energy < OPERATOR_SLING_MIN_ENERGY
                || ahead.straight_clear_m < OPERATOR_SLING_MIN_CLEAR_M
                || ahead.dist_to_goal_m < OPERATOR_SLING_MIN_CLEAR_M
                || stop_dist.is_some_and(|d| d < 14.0)
            {
                return None;
            }
            let dir3 = norm3_or(
                [
                    ahead.lookahead_pt[0] - st.pos[0],
                    ahead.lookahead_pt[1] - st.pos[1],
                    ahead.lookahead_pt[2] - st.pos[2],
                ],
                [ahead.chord_dir_xz[0], 0.05, ahead.chord_dir_xz[1]],
            );
            let yaw = dir3[0].atan2(dir3[2]);
            let pitch = dir3[1].clamp(-0.9, 1.05).asin();
            let charge_s = (ahead.dist_to_goal_m.min(ahead.straight_clear_m) / 35.0).clamp(0.12, 0.45);
            return Some(AbilityTrigger {
                scan_code: Some(SCAN_SPACE),
                action: TasAction::VoidSling {
                    yaw,
                    pitch,
                    charge_s,
                },
                non_blocking: false,
                hold: false,
                reason: "operator_void_sling",
            });
        }

        // Warframe abilities (7 frames).
        let eff = policy.effective_frame(cap.frame);
        if !cap.nullified && policy.frame_ability_enabled(eff) {
            match eff {
                FrameKind::Titania => {
                    let exit_energy = (params.titania_energy_min * 0.35).max(8.0);
                    if st.mode != MoveMode::Flight3D {
                        if !near_interact
                            && !cap.carrying_item
                            && frame_energy >= params.titania_energy_min
                            && ahead.dist_to_goal_m >= 10.0
                        {
                            return Some(AbilityTrigger {
                                scan_code: Some(SCAN_4),
                                action: TasAction::AbilityCast(4),
                                non_blocking: false,
                                hold: false,
                                reason: "titania_razorwing_enter",
                            });
                        }
                    } else if near_interact || cap.carrying_item || frame_energy < exit_energy {
                        return Some(AbilityTrigger {
                            scan_code: Some(SCAN_4),
                            action: TasAction::AbilityCast(4),
                            non_blocking: false,
                            hold: false,
                            reason: "titania_razorwing_exit",
                        });
                    }
                }
                FrameKind::Wukong => {
                    if st.mode != MoveMode::Flight3D
                        && !near_interact
                        && ahead.straight_clear_m >= WUKONG_CLOUD_MIN_STRAIGHT_M
                        && frame_energy >= params.cloud_energy_cost
                        && ahead.dist_to_goal_m >= 10.0
                        && stop_dist.is_none_or(|d| d >= 10.0)
                    {
                        return Some(AbilityTrigger {
                            scan_code: Some(SCAN_2),
                            action: TasAction::AbilityCast(2),
                            non_blocking: false,
                            hold: false,
                            reason: "wukong_cloud_walker",
                        });
                    }
                }
                FrameKind::Volt => {
                    if st.mode != MoveMode::Flight3D
                        && !near_interact
                        && buff_rem <= SPEED_BUFF_REFRESH_S
                        && frame_energy >= params.speed_energy_cost
                    {
                        return Some(AbilityTrigger {
                            scan_code: Some(SCAN_2),
                            action: TasAction::AbilityCast(2),
                            non_blocking: true,
                            hold: false,
                            reason: "volt_speed_refresh",
                        });
                    }
                }
                FrameKind::Saryn => {
                    if st.mode != MoveMode::Flight3D
                        && !near_interact
                        && buff_rem <= SPEED_BUFF_REFRESH_S
                        && frame_energy >= params.speed_energy_cost
                    {
                        return Some(AbilityTrigger {
                            scan_code: Some(SCAN_2),
                            action: TasAction::AbilityCast(2),
                            non_blocking: true,
                            hold: false,
                            reason: "saryn_molt_refresh",
                        });
                    }
                }
                FrameKind::Gauss => {
                    let upcoming_turn_deg = match ahead.next_event {
                        CorridorEvent::Corner { angle_rad, .. } => angle_rad.to_degrees(),
                        _ => angle_between_xz(ahead.chord_dir_xz, ahead.post_corner_dir_xz)
                            .to_degrees(),
                    };
                    let must_cancel = should_cancel_gauss_rush(
                        ahead.straight_clear_m,
                        upcoming_turn_deg,
                        st.speed_xz(),
                        params,
                    ) || near_interact
                        || stop_dist.is_some_and(|d| d < 8.0)
                        || ctx.crouch_latched;

                    if policy_ctx.gauss_rush_active || st.mode == MoveMode::SpeedSprint {
                        if must_cancel {
                            return Some(AbilityTrigger {
                                scan_code: None,
                                action: TasAction::Slide {
                                    dir: ahead.chord_dir_xz,
                                },
                                non_blocking: false,
                                hold: false,
                                reason: "gauss_mach_rush_cancel",
                            });
                        }
                        if frame_energy > 1.0 && params.gauss_hold_rush {
                            return Some(AbilityTrigger {
                                scan_code: Some(SCAN_1),
                                action: TasAction::AbilityCast(1),
                                non_blocking: true,
                                hold: true,
                                reason: "gauss_mach_rush_hold",
                            });
                        }
                    } else if st.grounded
                        && !must_cancel
                        && ahead.straight_clear_m >= GAUSS_RUSH_MIN_STRAIGHT_M
                        && ahead.min_ceil_h.min(ctx.live_ceil_h) >= 2.0
                        && frame_energy >= params.gauss_energy_cost
                        && ahead.dist_to_goal_m >= GAUSS_RUSH_MIN_STRAIGHT_M
                        && stop_dist.is_none_or(|d| d >= 12.0)
                    {
                        return Some(AbilityTrigger {
                            scan_code: Some(SCAN_1),
                            action: TasAction::AbilityCast(1),
                            non_blocking: true,
                            hold: params.gauss_hold_rush,
                            reason: "gauss_mach_rush_start",
                        });
                    }
                }
                FrameKind::Nova => {
                    if st.mode != MoveMode::Flight3D
                        && !near_interact
                        && frame_energy >= params.wormhole_energy_cost
                        && ahead.dist_to_goal_m >= NOVA_WORMHOLE_MIN_LOS_M
                        && stop_dist.is_none_or(|d| d >= NOVA_WORMHOLE_MIN_LOS_M)
                    {
                        let max_range = params.wormhole_range_m.min(ahead.dist_to_goal_m);
                        let aim_pt = ctx.input.path.lookahead_target(st.pos, max_range);
                        let dir3 = norm3_or(
                            [
                                aim_pt[0] - st.pos[0],
                                aim_pt[1] - st.pos[1],
                                aim_pt[2] - st.pos[2],
                            ],
                            norm3_or(
                                [ahead.chord_dir_xz[0], 0.0, ahead.chord_dir_xz[1]],
                                [0.0, 0.0, 1.0],
                            ),
                        );
                        let world = TasWorldRef {
                            geom: ctx.input.geom,
                            dynamics: ctx.input.dynamics,
                            pits: &[],
                        };
                        let los_clear = clear_los_range_m(st.pos, dir3, max_range, 0.45, &world);
                        let reach = los_clear.min(ahead.straight_clear_m).min(max_range);
                        if reach >= NOVA_WORMHOLE_MIN_LOS_M {
                            let target = [
                                st.pos[0] + dir3[0] * reach,
                                st.pos[1] + dir3[1] * reach,
                                st.pos[2] + dir3[2] * reach,
                            ];
                            return Some(AbilityTrigger {
                                scan_code: Some(SCAN_3),
                                action: TasAction::WormholeCast { target },
                                non_blocking: false,
                                hold: false,
                                reason: "nova_wormhole",
                            });
                        }
                    }
                }
                FrameKind::Zephyr => {
                    if st.mode != MoveMode::Flight3D
                        && !near_interact
                        && frame_energy >= params.zephyr_tailwind_energy_cost
                        && ahead.min_ceil_h.min(ctx.live_ceil_h) >= params.zephyr_min_ceiling_m
                        && ahead.dist_to_goal_m >= ZEPHYR_TAILWIND_MIN_CHORD_M
                        && stop_dist.is_none_or(|d| d >= ZEPHYR_TAILWIND_MIN_CHORD_M)
                    {
                        let open_chord_ok = ahead.straight_clear_m >= ZEPHYR_TAILWIND_MIN_CHORD_M
                            || (!st.grounded
                                && self.flight.evaluate(ctx, FlightKind::Wukong).chord_dist_m
                                    >= ZEPHYR_TAILWIND_MIN_CHORD_M);
                        if open_chord_ok {
                            return Some(AbilityTrigger {
                                scan_code: Some(SCAN_1),
                                action: TasAction::AbilityCast(1),
                                non_blocking: false,
                                hold: false,
                                reason: "zephyr_tailwind",
                            });
                        }
                    }
                }
                FrameKind::Generic => {}
            }
        }

        // Optional Operator Transference entry ONLY when explicitly permitted by policy.
        if policy.allow_operator
            && cap.operator_available
            && !cap.carrying_item
            && !near_interact
            && st.mode != MoveMode::Flight3D
            && op_energy >= 35.0
            && ahead.straight_clear_m >= OPERATOR_SLING_MIN_CLEAR_M
            && ahead.dist_to_goal_m >= 20.0
            && stop_dist.is_none_or(|d| d >= 16.0)
        {
            return Some(AbilityTrigger {
                scan_code: Some(SCAN_5),
                action: TasAction::TransferenceToggle,
                non_blocking: false,
                hold: false,
                reason: "operator_transference_enter",
            });
        }

        None
    }
}

/// Lightweight [`SkillExtension`] bridge plugging [`PolicyAdapter`] into
/// [`crate::nav_v2::TacticalSkillExecutor::tick_with_extension`].
pub struct PolicySkillExtension<'a, 'b> {
    adapter: &'a mut PolicyAdapter,
    policy_ctx: PolicyAdapterInput<'b>,
    last_ability: Option<AbilityTrigger>,
}

impl<'a, 'b> PolicySkillExtension<'a, 'b> {
    pub fn new(adapter: &'a mut PolicyAdapter, policy_ctx: PolicyAdapterInput<'b>) -> Self {
        Self {
            adapter,
            policy_ctx,
            last_ability: None,
        }
    }

    /// Most recent ability modifier trigger evaluated during `TacticalSkillExecutor::tick_with_extension`.
    pub fn last_ability(&self) -> Option<AbilityTrigger> {
        self.last_ability
    }
}

impl SkillExtension for PolicySkillExtension<'_, '_> {
    fn try_flight_follow(&mut self, ctx: &SkillContext<'_>) -> Option<SkillDirective> {
        self.last_ability = self.adapter.evaluate_ability_modifier(ctx, &self.policy_ctx);
        self.adapter
            .try_flight_follow(ctx, &self.policy_ctx)
            .or_else(|| self.adapter.try_kdrive_steer(ctx, &self.policy_ctx))
    }
}

fn any_frame_ability_allowed(policy: &LocomotionPolicy) -> bool {
    match policy.frame_source {
        FrameSourceMode::AbilitiesOff => false,
        FrameSourceMode::Manual(frame) => policy.frame_ability_enabled(frame),
        FrameSourceMode::Auto => {
            policy.frames.titania
                || policy.frames.wukong
                || policy.frames.nova
                || policy.frames.volt
                || policy.frames.gauss
                || policy.frames.zephyr
                || policy.frames.saryn
        }
    }
}

fn resolve_stop_dist(
    pos: [f32; 3],
    stop_goal: Option<[f32; 3]>,
    ahead: &crate::nav_v2::AheadWindow,
) -> Option<f32> {
    if let CorridorEvent::StopGoal { dist_m, .. } = ahead.next_event {
        return Some(dist_m);
    }
    stop_goal.map(|sg| d3(pos, sg))
}

#[cfg(test)]
mod tests {
    use super::{binary_search_furthest_clear, ChordProbe};

    #[test]
    fn binary_search_furthest_clear_matches_linear_in_log_n_probes() {
        for len in [0usize, 1, 2, 14, 48] {
            for clear_prefix in 0..=len {
                let mut probes = 0usize;
                let got = binary_search_furthest_clear(len, |idx| {
                    probes += 1;
                    if idx < clear_prefix {
                        ChordProbe::Clear(idx)
                    } else {
                        ChordProbe::Blocked
                    }
                });
                let expected = clear_prefix.checked_sub(1);
                assert_eq!(got, expected, "len={len}, clear_prefix={clear_prefix}");
                let max_probes = if len == 0 {
                    0
                } else {
                    (usize::BITS - len.leading_zeros()) as usize + 1
                };
                assert!(
                    probes <= max_probes,
                    "len={len}, clear_prefix={clear_prefix}: probes={probes} exceeded O(log N) bound {max_probes}"
                );
            }
        }
    }
}

//! Frozen cross-slice contracts for `Indoor NavMesh` & `Parkour Off-Mesh Links` (ADR-0024, Spec #126).

use crate::reachability::ReachabilityTable;

pub const AREA_WALKABLE: u8 = 1;
/// `Respawn Pit` area tag (marked O(1) via `setPolyArea`, excluded in Detour query filter).
pub const AREA_PIT: u8 = 2;
/// `Parkour Off-Mesh Link` area tag.
pub const AREA_PARKOUR: u8 = 3;
/// `SessionHazard` area tag (updrafts / blocked doors / temporary hazards, #160).
pub const AREA_HAZARD: u8 = 4;
/// Low-headroom crouch-only area tag (`1.05..1.75 m` ceiling clearance; penalized so standing
/// hallways are preferred while mandatory crouch vents remain connected).
pub const AREA_LOW_CEIL: u8 = 5;
/// Wide high-speed hall area tag (medial-axis clearance `>= 1.5 m` / `>= 3.0 m` corridor width, cost `1.0`).
pub const AREA_WIDE: u8 = 6;
/// Narrow corridor area tag (medial-axis clearance `< 0.9 m` / `< 1.8 m` corridor width, cost `2.0`).
pub const AREA_NARROW: u8 = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TileCoord {
    pub tx: i32,
    pub tz: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavMeshBakeConfig {
    pub tile_size_m: f32,
    pub cell_size_m: f32,
    pub cell_height_m: f32,
    pub agent_radius_m: f32,
    pub agent_height_m: f32,
    pub agent_max_climb_m: f32,
    pub agent_max_slope_deg: f32,
}

impl Default for NavMeshBakeConfig {
    fn default() -> Self {
        Self {
            tile_size_m: 20.0,
            // 0.125 m gives exact 160x160 voxel alignment per 20 m tile and walkableRadius = 3
            // (0.375 m > 0.36 m tight capsule) while keeping narrow 1.0-1.2 m doorways open.
            cell_size_m: 0.125,
            cell_height_m: 0.15,
            agent_radius_m: 0.42,
            agent_height_m: 1.05,
            agent_max_climb_m: 0.75,
            agent_max_slope_deg: 50.0,
        }
    }
}

pub(crate) const SOLID_CONVEX_MAX_PLANES: usize = 24;

/// World-space half-space representation of a solid `Geom::Convex` (`n · x + d < 0` inside)
/// used during Pass-1 compact heightfield culling so Recast never bakes interior islands.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct SolidConvex {
    pub planes: [[f32; 4]; SOLID_CONVEX_MAX_PLANES],
    pub plane_count: i32,
    pub aabb_lo: [f32; 3],
    pub aabb_hi: [f32; 3],
}

/// Oriented solid `Geom::Box` volume used during Pass-1 compact heightfield culling so Recast
/// never bakes fake walkable islands inside solid PhysX boxes.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct SolidBoxObb {
    pub center: [f32; 3],
    pub axis_x: [f32; 3],
    pub axis_y: [f32; 3],
    pub axis_z: [f32; 3],
    pub half: [f32; 3],
    pub aabb_lo: [f32; 3],
    pub aabb_hi: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BorderEdge {
    pub a: [f32; 3],
    pub b: [f32; 3],
    /// Unit XZ normal pointing off the polygon edge.
    pub outward_xz: [f32; 2],
    pub poly_ref: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ParkourLinkKind {
    Climb = 1,
    Drop = 2,
    Vault = 3,
    GapLeap = 4,
    HighClimbOrFlight = 5,
    WallHopShaft = 6,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParkourLinkSpec {
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub dy: f32,
    pub dxz: f32,
    pub kind: ParkourLinkKind,
    pub bidirectional: bool,
    pub user_id: u32,
    /// Verified required trajectory apex height above `start[1]` in meters (world apex Y is
    /// `start[1] + apex_y_m`, matching `ReachEntry::apex_y_m`).
    pub apex_y_m: f32,
    /// Measured overhead ceiling clearance above `start[1]` in meters.
    pub ceiling_h_m: f32,
    /// Optimal launch pitch in radians derived from `ReachabilityTable::best_pitch_for`.
    pub launch_pitch_rad: f32,
    /// World-space contact anchor on the climbable vertical wall (`WallHopShaft` only).
    pub wall_pos: Option<[f32; 3]>,
    /// Unit horizontal XZ normal pointing away from the wall into open shaft airspace (`WallHopShaft` only).
    pub wall_normal_xz: Option<[f32; 2]>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StraightPathStep {
    pub pos: [f32; 3],
    pub is_offmesh_link: bool,
    pub link_user_id: u32,
}

/// Read-only dynamic obstacle or temporary hazard cost box applied during a single Detour query
/// without mutating `dtNavMesh`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DynamicCostBox {
    pub lo: [f32; 3],
    pub hi: [f32; 3],
    /// Traversal cost multiplier (`> 1.0` detours around box; `<= 0.0` applies a heavy penalty).
    pub cost_mult: f32,
}

/// One shared portal edge between consecutive Detour corridor polygons.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CorridorPortal {
    pub left: [f32; 3],
    pub right: [f32; 3],
    pub area: u8,
    pub is_offmesh_link: bool,
    pub link_user_id: u32,
    pub poly_ref: u64,
}

/// Complete Detour polygon-corridor portal chain returned by [`NavMeshQueryBackend::find_portal_corridor`].
#[derive(Clone, Debug, PartialEq)]
pub struct PortalCorridor {
    pub start_pos: [f32; 3],
    pub end_pos: [f32; 3],
    pub portals: Vec<CorridorPortal>,
    pub poly_count: usize,
    pub reached_goal: bool,
}

/// Traversal category for one segment of a clearance-biased `Navigation Corridor`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CorridorEdgeKind {
    Walk,
    Doorway,
    LowVent,
    Parkour(ParkourLinkKind),
}

/// Rich per-segment traversal metadata emitted by the Clearance-Biased Portal Funnel (`#158`)
/// and consumed by downstream parkour/skill executors (`#159`, `#160`, `#161`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CorridorSegment {
    /// Portal opening width in meters along this segment (finite lateral passage width).
    pub portal_width_m: f32,
    /// Measured overhead ceiling clearance in meters above the segment floor.
    pub ceiling_h_m: f32,
    /// Horizontal turn angle in radians (`0.0..=PI`) into the following segment (`0.0` on final segment).
    pub turn_angle_rad: f32,
    pub edge_kind: CorridorEdgeKind,
    pub link_user_id: Option<u32>,
}

/// Callback invoked by custom C++ `dtQueryFilter::getCost` for dynamic ADR-0023 link pricing.
pub type LinkCostFn<'a> = &'a dyn Fn(u32, f32) -> f32;

#[derive(Clone, Debug, Default)]
pub struct TriangleSoup {
    pub verts: Vec<[f32; 3]>,
    pub indices: Vec<[u32; 3]>,
}

pub trait NavMeshQueryBackend: Send + Sync {
    fn has_tile_at(&self, pos: [f32; 3]) -> bool;
    fn find_straight_path(
        &self,
        start: [f32; 3],
        goal: [f32; 3],
        link_cost: LinkCostFn<'_>,
    ) -> Option<(Vec<StraightPathStep>, bool)>;
    fn find_portal_corridor(
        &self,
        start: [f32; 3],
        goal: [f32; 3],
        link_cost: LinkCostFn<'_>,
        dynamic_boxes: &[DynamicCostBox],
    ) -> Option<PortalCorridor> {
        let _ = (start, goal, link_cost, dynamic_boxes);
        None
    }
    /// Fast-path portal corridor query that prices off-mesh links under a single lock acquisition
    /// on concrete backends; defaults to [`Self::find_portal_corridor`].
    fn find_portal_corridor_priced(
        &self,
        start: [f32; 3],
        goal: [f32; 3],
        reach: &ReachabilityTable,
        pricer: ParkourLinkPricer,
        dynamic_boxes: &[DynamicCostBox],
    ) -> Option<PortalCorridor> {
        let v_ground = reach.ground_speed_eff().max(4.0);
        let cost_fn = |uid: u32, dist: f32| -> f32 {
            self.link_meta(uid)
                .and_then(|spec| {
                    let sec = pricer(&spec, reach)?;
                    if !sec.is_finite() || sec <= 0.0 {
                        return None;
                    }
                    let link_dist = dist.max(crate::d3(spec.start, spec.end));
                    let base = (sec * v_ground).max(link_dist + 0.15 * v_ground);
                    let mult = self.link_penalty(uid).max(1.0);
                    let cost = base * mult;
                    Some(if cost.is_finite() { cost.min(1.0e6) } else { 1.0e6 })
                })
                .unwrap_or(1.0e6)
        };
        self.find_portal_corridor(start, goal, &cost_fn, dynamic_boxes)
    }
    fn mark_box_area(&mut self, lo: [f32; 3], hi: [f32; 3], area: u8);
    fn link_meta(&self, user_id: u32) -> Option<ParkourLinkSpec>;
    /// Dynamic traversal cost multiplier for an off-mesh link (`1.0` = unpenalized).
    fn link_penalty(&self, _user_id: u32) -> f32 {
        1.0
    }
    /// Projects a movement step `start -> target` along walkable NavMesh surface (`dtNavMeshQuery::moveAlongSurface`).
    fn move_along_surface(&self, _start: [f32; 3], _target: [f32; 3]) -> Option<[f32; 3]> {
        None
    }
}

/// Dynamic pricing function signature shared between `offmesh_links` and `router`.
pub type ParkourLinkPricer = fn(&ParkourLinkSpec, &ReachabilityTable) -> Option<f32>;

/// Exported convex polygon from a baked `Indoor NavMesh` tile (for 3D visualization in `wf-replay`).
#[derive(Clone, Debug, PartialEq)]
pub struct NavMeshPoly {
    pub verts: Vec<[f32; 3]>,
    pub area: u8,
    pub poly_ref: u64,
}

/// Complete debug snapshot of a baked `Indoor NavMesh` for 3D rendering in `wf-replay`.
#[derive(Clone, Debug, Default)]
pub struct NavMeshDebugSnapshot {
    pub origin: [f32; 3],
    pub tile_size_m: f32,
    pub total_tiles: usize,
    pub baked_tiles: usize,
    pub tiles: Vec<TileCoord>,
    pub polys: Vec<NavMeshPoly>,
    pub borders: Vec<BorderEdge>,
    pub links: Vec<ParkourLinkSpec>,
}

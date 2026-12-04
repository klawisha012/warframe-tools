//! Frozen cross-slice contracts for `Indoor NavMesh` & `Parkour Off-Mesh Links` (ADR-0024, Spec #126).

use crate::reachability::ReachabilityTable;

pub const AREA_WALKABLE: u8 = 1;
/// `Respawn Pit` area tag (marked O(1) via `setPolyArea`, excluded in Detour query filter).
pub const AREA_PIT: u8 = 2;
/// `Parkour Off-Mesh Link` area tag.
pub const AREA_PARKOUR: u8 = 3;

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
            cell_size_m: 0.20,
            cell_height_m: 0.15,
            agent_radius_m: 0.36,
            agent_height_m: 1.00,
            agent_max_climb_m: 1.20,
            agent_max_slope_deg: 48.0,
        }
    }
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
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StraightPathStep {
    pub pos: [f32; 3],
    pub is_offmesh_link: bool,
    pub link_user_id: u32,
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
    fn mark_box_area(&mut self, lo: [f32; 3], hi: [f32; 3], area: u8);
    fn link_meta(&self, user_id: u32) -> Option<ParkourLinkSpec>;
}

/// Dynamic pricing function signature shared between `offmesh_links` and `router`.
pub type ParkourLinkPricer = fn(&ParkourLinkSpec, &ReachabilityTable) -> Option<f32>;

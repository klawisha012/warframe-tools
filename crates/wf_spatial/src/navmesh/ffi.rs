//! Safe Rust FFI bridge to vendored C++ Recast/Detour (`wf_recast_shim`).

use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::Mutex;

use super::types::{
    AREA_PARKOUR, BorderEdge, CorridorPortal, DynamicCostBox, LinkCostFn, NavMeshBakeConfig,
    NavMeshPoly, ParkourLinkSpec, PortalCorridor, SolidBoxObb, SolidConvex, StraightPathStep,
    TileCoord, TriangleSoup,
};

#[repr(C)]
struct WfNavMesh {
    _private: [u8; 0],
}

#[repr(C)]
struct WfNavMeshQuery {
    _private: [u8; 0],
}

#[repr(C)]
struct WfTilePolyMesh {
    _private: [u8; 0],
}

#[repr(C)]
struct WfBakeConfig {
    tile_size_m: f32,
    cell_size_m: f32,
    cell_height_m: f32,
    agent_radius_m: f32,
    agent_height_m: f32,
    agent_max_climb_m: f32,
    agent_max_slope_deg: f32,
}

#[repr(C)]
struct WfOffMeshLink {
    start: [f32; 3],
    end: [f32; 3],
    radius: f32,
    user_id: u32,
    bidirectional: u8,
    area: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct WfBorderEdge {
    a: [f32; 3],
    b: [f32; 3],
    outward_xz: [f32; 2],
    poly_ref: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct WfNavPoly {
    verts: [[f32; 3]; 6],
    vert_count: u8,
    area: u8,
    poly_ref: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct WfStraightPathStep {
    pos: [f32; 3],
    is_offmesh_link: u8,
    link_user_id: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct WfDynamicCostBox {
    lo: [f32; 3],
    hi: [f32; 3],
    cost_mult: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct WfCorridorPortal {
    left: [f32; 3],
    right: [f32; 3],
    area: u8,
    is_offmesh_link: u8,
    link_user_id: u32,
    poly_ref: u64,
}

type WfLinkCostCallback = extern "C" fn(user_data: *mut c_void, user_id: u32, dist: f32) -> f32;

extern "C" {
    fn wf_bake_tile(
        tx: i32,
        tz: i32,
        bounds_lo: *const f32,
        bounds_hi: *const f32,
        verts: *const f32,
        vert_count: i32,
        tris: *const i32,
        tri_count: i32,
        cfg: *const WfBakeConfig,
        links: *const WfOffMeshLink,
        link_count: i32,
        out_data: *mut *mut u8,
        out_size: *mut i32,
    ) -> i32;

    fn wf_free_tile_data(data: *mut u8);

    fn wf_bake_tile_polymesh(
        tx: i32,
        tz: i32,
        bounds_lo: *const f32,
        bounds_hi: *const f32,
        verts: *const f32,
        vert_count: i32,
        tris: *const i32,
        tri_count: i32,
        cfg: *const WfBakeConfig,
        solid_boxes: *const SolidBoxObb,
        solid_box_count: i32,
        solid_convexes: *const SolidConvex,
        solid_convex_count: i32,
        out_base_data: *mut *mut u8,
        out_base_size: *mut i32,
    ) -> *mut WfTilePolyMesh;

    fn wf_polymesh_build_tile_data(
        pm: *const WfTilePolyMesh,
        links: *const WfOffMeshLink,
        link_count: i32,
        out_data: *mut *mut u8,
        out_size: *mut i32,
    ) -> i32;

    fn wf_free_tile_polymesh(pm: *mut WfTilePolyMesh);

    fn wf_navmesh_create(
        origin: *const f32,
        tile_size_m: f32,
        max_tiles: i32,
        max_polys: i32,
    ) -> *mut WfNavMesh;

    fn wf_navmesh_destroy(nav: *mut WfNavMesh);

    fn wf_query_create(nav: *const WfNavMesh, max_nodes: i32) -> *mut WfNavMeshQuery;
    fn wf_query_destroy(query: *mut WfNavMeshQuery);

    fn wf_navmesh_add_tile(nav: *mut WfNavMesh, data: *const u8, data_size: i32) -> i32;
    fn wf_navmesh_remove_tile(nav: *mut WfNavMesh, tx: i32, tz: i32) -> i32;
    fn wf_navmesh_has_tile_at(nav: *const WfNavMesh, pos: *const f32) -> i32;

    fn wf_navmesh_mark_box_area(
        nav: *mut WfNavMesh,
        query: *mut WfNavMeshQuery,
        lo: *const f32,
        hi: *const f32,
        area: u8,
    );

    fn wf_navmesh_export_tile_borders(
        nav: *const WfNavMesh,
        tx: i32,
        tz: i32,
        out_edges: *mut WfBorderEdge,
        cap: i32,
    ) -> i32;

    fn wf_navmesh_export_tile_polys(
        nav: *const WfNavMesh,
        tx: i32,
        tz: i32,
        out_polys: *mut WfNavPoly,
        cap: i32,
    ) -> i32;

    fn wf_navmesh_find_straight_path(
        nav: *const WfNavMesh,
        query: *mut WfNavMeshQuery,
        start: *const f32,
        goal: *const f32,
        cost_cb: Option<WfLinkCostCallback>,
        cost_user_data: *mut c_void,
        out_steps: *mut WfStraightPathStep,
        max_steps: i32,
        out_reached_goal: *mut u8,
    ) -> i32;

    fn wf_navmesh_find_portal_corridor(
        nav: *const WfNavMesh,
        query: *mut WfNavMeshQuery,
        start: *const f32,
        goal: *const f32,
        cost_cb: Option<WfLinkCostCallback>,
        cost_user_data: *mut c_void,
        dyn_boxes: *const WfDynamicCostBox,
        dyn_box_count: i32,
        out_start_pos: *mut f32,
        out_end_pos: *mut f32,
        out_portals: *mut WfCorridorPortal,
        max_portals: i32,
        out_poly_count: *mut i32,
        out_reached_goal: *mut u8,
    ) -> i32;

    fn wf_navmesh_move_along_surface(
        nav: *const WfNavMesh,
        query: *mut WfNavMeshQuery,
        start: *const f32,
        target: *const f32,
        out_pos: *mut f32,
    ) -> i32;
}

/// Owned serialized Detour tile bytes produced by [`bake_tile`].
#[derive(Clone, Debug)]
pub struct RawTileData {
    bytes: Vec<u8>,
}

impl RawTileData {
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
}

/// Safe RAII wrapper around `dtNavMesh` + synchronized reusable `dtNavMeshQuery`.
pub struct DetourNavMesh {
    nav: NonNull<WfNavMesh>,
    query: Mutex<NonNull<WfNavMeshQuery>>,
}

// SAFETY: `dtNavMesh` is read-safe across threads; mutations require `&mut self`,
// and `dtNavMeshQuery` scratch buffers are serialized behind `self.query`.
unsafe impl Send for DetourNavMesh {}
unsafe impl Sync for DetourNavMesh {}

impl Drop for DetourNavMesh {
    fn drop(&mut self) {
        let q = self.query.get_mut().map(|p| p.as_ptr());
        unsafe {
            if let Ok(q_ptr) = q {
                wf_query_destroy(q_ptr);
            }
            wf_navmesh_destroy(self.nav.as_ptr());
        }
    }
}

extern "C" fn link_cost_trampoline(user_data: *mut c_void, user_id: u32, dist: f32) -> f32 {
    if user_data.is_null() {
        return dist;
    }
    let cb = unsafe { &*(user_data as *const LinkCostFn<'_>) };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cb(user_id, dist))).unwrap_or(1e6)
}

impl DetourNavMesh {
    pub fn new(
        origin: [f32; 3],
        tile_size_m: f32,
        max_tiles: i32,
        max_polys: i32,
    ) -> Option<Self> {
        const QUERY_MAX_NODES: i32 = 16384;
        let nav_ptr = unsafe { wf_navmesh_create(origin.as_ptr(), tile_size_m, max_tiles, max_polys) };
        let nav = NonNull::new(nav_ptr)?;
        let query_ptr = unsafe { wf_query_create(nav.as_ptr(), QUERY_MAX_NODES) };
        let Some(query) = NonNull::new(query_ptr) else {
            unsafe { wf_navmesh_destroy(nav.as_ptr()) };
            return None;
        };
        Some(Self {
            nav,
            query: Mutex::new(query),
        })
    }

    pub fn add_tile(&mut self, tile: RawTileData) -> bool {
        let Ok(len) = i32::try_from(tile.bytes.len()) else {
            return false;
        };
        if len == 0 {
            return false;
        }
        unsafe { wf_navmesh_add_tile(self.nav.as_ptr(), tile.bytes.as_ptr(), len) != 0 }
    }

    pub fn remove_tile(&mut self, coord: TileCoord) -> bool {
        unsafe { wf_navmesh_remove_tile(self.nav.as_ptr(), coord.tx, coord.tz) != 0 }
    }

    pub fn has_tile_at(&self, pos: [f32; 3]) -> bool {
        unsafe { wf_navmesh_has_tile_at(self.nav.as_ptr(), pos.as_ptr()) != 0 }
    }

    pub fn mark_box_area(&mut self, lo: [f32; 3], hi: [f32; 3], area: u8) {
        let q = self
            .query
            .get_mut()
            .expect("DetourNavMesh query mutex poisoned")
            .as_ptr();
        unsafe {
            wf_navmesh_mark_box_area(self.nav.as_ptr(), q, lo.as_ptr(), hi.as_ptr(), area);
        }
    }

    pub fn export_tile_borders(&self, tx: i32, tz: i32) -> Vec<BorderEdge> {
        let count = unsafe {
            wf_navmesh_export_tile_borders(self.nav.as_ptr(), tx, tz, std::ptr::null_mut(), 0)
        };
        if count <= 0 {
            return Vec::new();
        }
        let mut raw = vec![WfBorderEdge::default(); count as usize];
        let written = unsafe {
            wf_navmesh_export_tile_borders(
                self.nav.as_ptr(),
                tx,
                tz,
                raw.as_mut_ptr(),
                count,
            )
        };
        let n = written.clamp(0, count) as usize;
        raw[..n]
            .iter()
            .map(|e| BorderEdge {
                a: e.a,
                b: e.b,
                outward_xz: e.outward_xz,
                poly_ref: e.poly_ref,
            })
            .collect()
    }

    pub fn export_tile_polys(&self, tx: i32, tz: i32) -> Vec<NavMeshPoly> {
        let count = unsafe {
            wf_navmesh_export_tile_polys(self.nav.as_ptr(), tx, tz, std::ptr::null_mut(), 0)
        };
        if count <= 0 {
            return Vec::new();
        }
        let mut raw = vec![WfNavPoly::default(); count as usize];
        let written = unsafe {
            wf_navmesh_export_tile_polys(
                self.nav.as_ptr(),
                tx,
                tz,
                raw.as_mut_ptr(),
                count,
            )
        };
        let n = written.clamp(0, count) as usize;
        raw[..n]
            .iter()
            .filter_map(|p| {
                let vc = (p.vert_count as usize).min(6);
                (vc >= 3).then(|| NavMeshPoly {
                    verts: p.verts[..vc].to_vec(),
                    area: p.area,
                    poly_ref: p.poly_ref,
                })
            })
            .collect()
    }

    pub fn find_straight_path(
        &self,
        start: [f32; 3],
        goal: [f32; 3],
        link_cost: LinkCostFn<'_>,
    ) -> Option<(Vec<StraightPathStep>, bool)> {
        const MAX_STEPS: usize = 512;
        let query_guard = self
            .query
            .lock()
            .expect("DetourNavMesh query mutex poisoned");
        let q = query_guard.as_ptr();

        let mut raw_steps = vec![WfStraightPathStep::default(); MAX_STEPS];
        let mut reached_goal: u8 = 0;
        let cb_slot: LinkCostFn<'_> = link_cost;

        let written = unsafe {
            wf_navmesh_find_straight_path(
                self.nav.as_ptr(),
                q,
                start.as_ptr(),
                goal.as_ptr(),
                Some(link_cost_trampoline),
                (&cb_slot as *const LinkCostFn<'_>) as *mut c_void,
                raw_steps.as_mut_ptr(),
                MAX_STEPS as i32,
                &mut reached_goal,
            )
        };

        if written <= 0 {
            return None;
        }
        let n = (written as usize).min(MAX_STEPS);
        let steps = raw_steps[..n]
            .iter()
            .map(|s| StraightPathStep {
                pos: s.pos,
                is_offmesh_link: s.is_offmesh_link != 0,
                link_user_id: s.link_user_id,
            })
            .collect();
        Some((steps, reached_goal != 0))
    }

    pub fn find_portal_corridor(
        &self,
        start: [f32; 3],
        goal: [f32; 3],
        link_cost: LinkCostFn<'_>,
        dynamic_boxes: &[DynamicCostBox],
    ) -> Option<PortalCorridor> {
        const MAX_PORTALS: usize = 1024;
        let query_guard = self
            .query
            .lock()
            .expect("DetourNavMesh query mutex poisoned");
        let q = query_guard.as_ptr();

        let c_boxes: Vec<WfDynamicCostBox> = dynamic_boxes
            .iter()
            .map(|b| WfDynamicCostBox {
                lo: b.lo,
                hi: b.hi,
                cost_mult: b.cost_mult,
            })
            .collect();
        let mut raw_portals: [std::mem::MaybeUninit<WfCorridorPortal>; MAX_PORTALS] =
            unsafe { std::mem::MaybeUninit::uninit().assume_init() };
        let mut start_pos = [0.0f32; 3];
        let mut end_pos = [0.0f32; 3];
        let mut poly_count: i32 = 0;
        let mut reached_goal: u8 = 0;
        let cb_slot: LinkCostFn<'_> = link_cost;

        let written = unsafe {
            wf_navmesh_find_portal_corridor(
                self.nav.as_ptr(),
                q,
                start.as_ptr(),
                goal.as_ptr(),
                Some(link_cost_trampoline),
                (&cb_slot as *const LinkCostFn<'_>) as *mut c_void,
                if c_boxes.is_empty() {
                    std::ptr::null()
                } else {
                    c_boxes.as_ptr()
                },
                i32::try_from(c_boxes.len()).ok()?,
                start_pos.as_mut_ptr(),
                end_pos.as_mut_ptr(),
                raw_portals.as_mut_ptr() as *mut WfCorridorPortal,
                MAX_PORTALS as i32,
                &mut poly_count,
                &mut reached_goal,
            )
        };

        if written < 0 {
            return None;
        }
        let n = (written as usize).min(MAX_PORTALS);
        let portals = raw_portals[..n]
            .iter()
            .map(|p| {
                // SAFETY: `wf_navmesh_find_portal_corridor` initialized the first `n` elements.
                let p = unsafe { p.assume_init_ref() };
                CorridorPortal {
                    left: p.left,
                    right: p.right,
                    area: p.area,
                    is_offmesh_link: p.is_offmesh_link != 0,
                    link_user_id: p.link_user_id,
                    poly_ref: p.poly_ref,
                }
            })
            .collect();
        Some(PortalCorridor {
            start_pos,
            end_pos,
            portals,
            poly_count: poly_count.max(1) as usize,
            reached_goal: reached_goal != 0,
        })
    }

    pub fn move_along_surface(&self, start: [f32; 3], target: [f32; 3]) -> Option<[f32; 3]> {
        if !start.iter().all(|v| v.is_finite()) || !target.iter().all(|v| v.is_finite()) {
            return None;
        }
        let query_guard = self
            .query
            .lock()
            .expect("DetourNavMesh query mutex poisoned");
        let mut out_pos = [0.0f32; 3];
        let ok = unsafe {
            wf_navmesh_move_along_surface(
                self.nav.as_ptr(),
                query_guard.as_ptr(),
                start.as_ptr(),
                target.as_ptr(),
                out_pos.as_mut_ptr(),
            )
        };
        (ok != 0 && out_pos.iter().all(|v| v.is_finite())).then_some(out_pos)
    }
}

/// Owned Recast `rcPolyMesh + rcPolyMeshDetail` retained between Pass 1 and Pass 2 so off-mesh
/// links can be attached in ~0.05 ms without re-running Recast voxelization.
pub struct TilePolyMesh {
    raw: NonNull<WfTilePolyMesh>,
    agent_radius_m: f32,
}

// SAFETY: `WfTilePolyMesh` owns immutable `rcPolyMesh`/`rcPolyMeshDetail` buffers after Pass 1.
unsafe impl Send for TilePolyMesh {}
unsafe impl Sync for TilePolyMesh {}

impl Drop for TilePolyMesh {
    fn drop(&mut self) {
        unsafe { wf_free_tile_polymesh(self.raw.as_ptr()) };
    }
}

impl TilePolyMesh {
    /// Serializes a Detour tile with `links` attached from this cached Recast polymesh.
    pub fn build_tile_data(&self, links: &[ParkourLinkSpec]) -> Option<RawTileData> {
        let link_count = i32::try_from(links.len()).ok()?;
        let c_links: Vec<WfOffMeshLink> = links
            .iter()
            .map(|l| WfOffMeshLink {
                start: l.start,
                end: l.end,
                radius: (self.agent_radius_m * 1.5).max(0.5),
                user_id: l.user_id,
                bidirectional: u8::from(l.bidirectional),
                area: AREA_PARKOUR,
            })
            .collect();
        let mut out_ptr: *mut u8 = std::ptr::null_mut();
        let mut out_size: i32 = 0;
        let ok = unsafe {
            wf_polymesh_build_tile_data(
                self.raw.as_ptr(),
                if c_links.is_empty() {
                    std::ptr::null()
                } else {
                    c_links.as_ptr()
                },
                link_count,
                &mut out_ptr,
                &mut out_size,
            )
        };
        if ok == 0 || out_ptr.is_null() || out_size <= 0 {
            if !out_ptr.is_null() {
                unsafe { wf_free_tile_data(out_ptr) };
            }
            return None;
        }
        let bytes = unsafe { std::slice::from_raw_parts(out_ptr, out_size as usize).to_vec() };
        unsafe { wf_free_tile_data(out_ptr) };
        Some(RawTileData { bytes })
    }
}

fn flatten_soup(soup: &TriangleSoup) -> Option<(Vec<f32>, i32, Vec<i32>, i32)> {
    if soup.verts.is_empty() || soup.indices.is_empty() {
        return None;
    }
    let vert_count = i32::try_from(soup.verts.len()).ok()?;
    let tri_count = i32::try_from(soup.indices.len()).ok()?;
    let mut flat_verts = Vec::with_capacity(soup.verts.len() * 3);
    for v in &soup.verts {
        flat_verts.extend_from_slice(v);
    }
    let mut flat_tris = Vec::with_capacity(soup.indices.len() * 3);
    let max_v = soup.verts.len() as u32;
    for tri in &soup.indices {
        if tri[0] >= max_v || tri[1] >= max_v || tri[2] >= max_v {
            return None;
        }
        flat_tris.push(tri[0] as i32);
        flat_tris.push(tri[1] as i32);
        flat_tris.push(tri[2] as i32);
    }
    Some((flat_verts, vert_count, flat_tris, tri_count))
}

/// Runs Recast Pass 1 once, returning both the reusable [`TilePolyMesh`] and the 0-link base tile.
pub fn bake_tile_polymesh(
    coord: TileCoord,
    bounds_lo: [f32; 3],
    bounds_hi: [f32; 3],
    soup: &TriangleSoup,
    cfg: &NavMeshBakeConfig,
) -> Option<(TilePolyMesh, RawTileData)> {
    bake_tile_polymesh_with_solids(coord, bounds_lo, bounds_hi, soup, cfg, &[], &[])
}

/// Runs Recast Pass 1 while culling fake walkable spans trapped inside solid PhysX `Box`/`Convex` volumes.
pub(crate) fn bake_tile_polymesh_with_solids(
    coord: TileCoord,
    bounds_lo: [f32; 3],
    bounds_hi: [f32; 3],
    soup: &TriangleSoup,
    cfg: &NavMeshBakeConfig,
    solid_boxes: &[SolidBoxObb],
    solid_convexes: &[SolidConvex],
) -> Option<(TilePolyMesh, RawTileData)> {
    let (flat_verts, vert_count, flat_tris, tri_count) = flatten_soup(soup)?;
    let c_cfg = WfBakeConfig {
        tile_size_m: cfg.tile_size_m,
        cell_size_m: cfg.cell_size_m,
        cell_height_m: cfg.cell_height_m,
        agent_radius_m: cfg.agent_radius_m,
        agent_height_m: cfg.agent_height_m,
        agent_max_climb_m: cfg.agent_max_climb_m,
        agent_max_slope_deg: cfg.agent_max_slope_deg,
    };
    let mut out_ptr: *mut u8 = std::ptr::null_mut();
    let mut out_size: i32 = 0;
    let pm_ptr = unsafe {
        wf_bake_tile_polymesh(
            coord.tx,
            coord.tz,
            bounds_lo.as_ptr(),
            bounds_hi.as_ptr(),
            flat_verts.as_ptr(),
            vert_count,
            flat_tris.as_ptr(),
            tri_count,
            &c_cfg,
            if solid_boxes.is_empty() {
                std::ptr::null()
            } else {
                solid_boxes.as_ptr()
            },
            i32::try_from(solid_boxes.len()).ok()?,
            if solid_convexes.is_empty() {
                std::ptr::null()
            } else {
                solid_convexes.as_ptr()
            },
            i32::try_from(solid_convexes.len()).ok()?,
            &mut out_ptr,
            &mut out_size,
        )
    };
    let Some(pm) = NonNull::new(pm_ptr) else {
        if !out_ptr.is_null() {
            unsafe { wf_free_tile_data(out_ptr) };
        }
        return None;
    };
    if out_ptr.is_null() || out_size <= 0 {
        unsafe {
            if !out_ptr.is_null() {
                wf_free_tile_data(out_ptr);
            }
            wf_free_tile_polymesh(pm.as_ptr());
        }
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(out_ptr, out_size as usize).to_vec() };
    unsafe { wf_free_tile_data(out_ptr) };
    Some((
        TilePolyMesh {
            raw: pm,
            agent_radius_m: cfg.agent_radius_m,
        },
        RawTileData { bytes },
    ))
}

/// Synchronously bakes one Recast/Detour navmesh tile from a triangle soup and optional off-mesh links.
pub fn bake_tile(
    coord: TileCoord,
    bounds_lo: [f32; 3],
    bounds_hi: [f32; 3],
    soup: &TriangleSoup,
    cfg: &NavMeshBakeConfig,
    links: &[ParkourLinkSpec],
) -> Option<RawTileData> {
    let (flat_verts, vert_count, flat_tris, tri_count) = flatten_soup(soup)?;

    let c_cfg = WfBakeConfig {
        tile_size_m: cfg.tile_size_m,
        cell_size_m: cfg.cell_size_m,
        cell_height_m: cfg.cell_height_m,
        agent_radius_m: cfg.agent_radius_m,
        agent_height_m: cfg.agent_height_m,
        agent_max_climb_m: cfg.agent_max_climb_m,
        agent_max_slope_deg: cfg.agent_max_slope_deg,
    };

    let c_links: Vec<WfOffMeshLink> = links
        .iter()
        .map(|l| WfOffMeshLink {
            start: l.start,
            end: l.end,
            radius: (cfg.agent_radius_m * 1.5).max(0.5),
            user_id: l.user_id,
            bidirectional: u8::from(l.bidirectional),
            area: AREA_PARKOUR,
        })
        .collect();

    let mut out_ptr: *mut u8 = std::ptr::null_mut();
    let mut out_size: i32 = 0;

    let ok = unsafe {
        wf_bake_tile(
            coord.tx,
            coord.tz,
            bounds_lo.as_ptr(),
            bounds_hi.as_ptr(),
            flat_verts.as_ptr(),
            vert_count,
            flat_tris.as_ptr(),
            tri_count,
            &c_cfg,
            if c_links.is_empty() {
                std::ptr::null()
            } else {
                c_links.as_ptr()
            },
            i32::try_from(c_links.len()).ok()?,
            &mut out_ptr,
            &mut out_size,
        )
    };

    if ok == 0 || out_ptr.is_null() || out_size <= 0 {
        if !out_ptr.is_null() {
            unsafe { wf_free_tile_data(out_ptr) };
        }
        return None;
    }

    let bytes = unsafe { std::slice::from_raw_parts(out_ptr, out_size as usize).to_vec() };
    unsafe { wf_free_tile_data(out_ptr) };

    Some(RawTileData { bytes })
}

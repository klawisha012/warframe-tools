//! Safe Rust FFI bridge to vendored C++ Recast/Detour (`wf_recast_shim`).

use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::Mutex;

use super::types::{
    AREA_PARKOUR, BorderEdge, LinkCostFn, NavMeshBakeConfig, NavMeshPoly, ParkourLinkSpec,
    StraightPathStep, TileCoord, TriangleSoup,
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
        const QUERY_MAX_NODES: i32 = 2048;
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
        let q = self
            .query
            .lock()
            .expect("DetourNavMesh query mutex poisoned")
            .as_ptr();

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

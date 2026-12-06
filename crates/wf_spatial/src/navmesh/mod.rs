//! `Indoor NavMesh` & `Parkour Off-Mesh Link` subsystem (ADR-0024, Spec #126).

use std::collections::HashMap;
use std::sync::RwLock;

use crate::physx::Geometry;
use crate::reachability::ReachabilityTable;

pub mod corridor;
pub mod ffi;
pub mod offmesh_links;
pub mod router;
pub mod triangulate;
pub mod types;

pub use corridor::{plan_indoor_corridor, plan_indoor_corridor_with_cfg, IndoorCorridorQuery};
pub use ffi::{bake_tile, DetourNavMesh, RawTileData};
pub use offmesh_links::{generate_parkour_links, price_parkour_link};
pub use router::{
    mark_respawn_pits, plan_indoor_navmesh, plan_indoor_navmesh_with_pricer, DISALLOWED_LINK_COST,
};
pub use triangulate::{level_bounds, tile_bounds, tiles_in_bounds, triangulate_region};
pub use types::*;

struct IndoorNavMeshInner {
    mesh: DetourNavMesh,
    borders: HashMap<TileCoord, Vec<BorderEdge>>,
    baked_tiles: usize,
}

/// Thread-safe tiled `Indoor NavMesh` backed by vendored C++ `Recast + Detour` and
/// `Parkour Off-Mesh Links` (ADR-0024).
pub struct IndoorNavMesh {
    origin: [f32; 3],
    level_y: (f32, f32),
    cfg: NavMeshBakeConfig,
    inner: RwLock<IndoorNavMeshInner>,
    // Separate from `inner` so `link_meta` inside Detour's `find_straight_path` callback never
    // re-enters `inner.read()` (which deadlocks Windows SRWLOCK when a writer waits on `inner`).
    links: RwLock<HashMap<u32, ParkourLinkSpec>>,
}

impl IndoorNavMesh {
    /// Initializes an empty tiled `IndoorNavMesh` sized to `geom`'s static collision bounds.
    pub fn new(geom: &Geometry, cfg: NavMeshBakeConfig) -> Option<Self> {
        let (lo, hi) = level_bounds(geom)?;
        let origin = [lo[0], lo[1], lo[2]];
        let tiles = tiles_in_bounds(origin, lo, hi, cfg.tile_size_m);
        let max_tiles = (tiles.len().max(16) * 2).next_power_of_two().min(4096) as i32;
        let max_polys = 2048;
        let mesh = DetourNavMesh::new(origin, cfg.tile_size_m, max_tiles, max_polys)?;
        Some(Self {
            origin,
            level_y: (lo[1] - 2.0, hi[1] + 2.0),
            cfg,
            inner: RwLock::new(IndoorNavMeshInner {
                mesh,
                borders: HashMap::new(),
                baked_tiles: 0,
            }),
            links: RwLock::new(HashMap::new()),
        })
    }

    pub fn origin(&self) -> [f32; 3] {
        self.origin
    }

    pub fn config(&self) -> NavMeshBakeConfig {
        self.cfg
    }

    pub fn baked_tile_count(&self) -> usize {
        self.inner.read().unwrap().baked_tiles
    }

    /// Returns all `TileCoord`s covering `geom`'s static bounds.
    pub fn tile_grid(&self, geom: &Geometry) -> Vec<TileCoord> {
        let Some((lo, hi)) = level_bounds(geom) else {
            return Vec::new();
        };
        tiles_in_bounds(self.origin, lo, hi, self.cfg.tile_size_m)
    }

    /// Deterministically bakes and mounts one tile (with 2-pass `Parkour Off-Mesh Link` generation).
    pub fn bake_tile(&self, geom: &Geometry, coord: TileCoord, reach: &ReachabilityTable) -> bool {
        let border_pad = (self.cfg.agent_radius_m / self.cfg.cell_size_m.max(0.05)).ceil()
            * self.cfg.cell_size_m
            + 1.0;
        let (mut tile_lo, mut tile_hi) = tile_bounds(self.origin, coord, self.cfg.tile_size_m, 0.0);
        tile_lo[1] = self.level_y.0;
        tile_hi[1] = self.level_y.1;

        let (mut pad_lo, mut pad_hi) =
            tile_bounds(self.origin, coord, self.cfg.tile_size_m, border_pad);
        pad_lo[1] = self.level_y.0;
        pad_hi[1] = self.level_y.1;

        let soup = triangulate_region(geom, pad_lo, pad_hi);
        if soup.indices.is_empty() {
            return false;
        }
        // Tighten Y bounds to this tile's actual geometry span (avoids voxelizing 100 m of empty air).
        let (mut y_min, mut y_max) = (f32::INFINITY, f32::NEG_INFINITY);
        for v in &soup.verts {
            y_min = y_min.min(v[1]);
            y_max = y_max.max(v[1]);
        }
        if !y_min.is_finite() || !y_max.is_finite() {
            return false;
        }
        tile_lo[1] = (y_min - 1.0).max(self.level_y.0);
        tile_hi[1] = (y_max + 2.0).min(self.level_y.1);

        // Pass 1: bake base walkable polygons without off-mesh links.
        let Some(base_tile) = bake_tile(coord, tile_lo, tile_hi, &soup, &self.cfg, &[]) else {
            return false;
        };

        let (borders, neighbor_borders) = {
            let mut inner = self.inner.write().unwrap();
            if !inner.mesh.add_tile(base_tile) {
                return false;
            }
            let borders = inner.mesh.export_tile_borders(coord.tx, coord.tz);
            let mut neighbor_borders = Vec::new();
            for dx in -1..=1 {
                for dz in -1..=1 {
                    if dx == 0 && dz == 0 {
                        continue;
                    }
                    let nc = TileCoord {
                        tx: coord.tx + dx,
                        tz: coord.tz + dz,
                    };
                    if let Some(nb) = inner.borders.get(&nc) {
                        neighbor_borders.extend_from_slice(nb);
                    }
                }
            }
            inner.borders.insert(coord, borders.clone());
            inner.baked_tiles = inner.borders.len();
            (borders, neighbor_borders)
        };

        // Pass 2: generate parkour & vertical shaft off-mesh links from border edges and re-bake if any.
        let links = generate_parkour_links(geom, &borders, &neighbor_borders, reach, 20.0);
        if !links.is_empty() {
            if let Some(linked_tile) = bake_tile(coord, tile_lo, tile_hi, &soup, &self.cfg, &links)
            {
                // Populate link metadata before mounting the tile and without nesting `links` inside `inner`.
                {
                    let mut link_map = self.links.write().unwrap();
                    for link in links {
                        link_map.insert(link.user_id, link);
                    }
                }
                let mut inner = self.inner.write().unwrap();
                let _ = inner.mesh.add_tile(linked_tile);
            }
        }
        true
    }

    /// Synchronously bakes every tile in `geom` (used by offline tests and `wfs3_navmesh_bench`).
    pub fn bake_all(
        geom: &Geometry,
        cfg: NavMeshBakeConfig,
        reach: &ReachabilityTable,
    ) -> Option<Self> {
        let nav = Self::new(geom, cfg)?;
        for coord in nav.tile_grid(geom) {
            nav.bake_tile(geom, coord, reach);
        }
        Some(nav)
    }

    /// Marks `Respawn Pit` AABBs with `AREA_PIT` in O(1) without rebuilding tiles.
    pub fn mark_pits(&self, pit_aabbs: &[([f32; 3], [f32; 3])]) {
        if pit_aabbs.is_empty() {
            return;
        }
        let mut inner = self.inner.write().unwrap();
        for &(lo, hi) in pit_aabbs {
            inner.mesh.mark_box_area(lo, hi, AREA_PIT);
        }
    }

    /// Exports all currently mounted polygons, tile coords, border edges, and parkour links
    /// for 3D visualization in `wf-replay`.
    pub fn debug_snapshot(&self, total_tiles: usize) -> NavMeshDebugSnapshot {
        let (tiles, polys, borders) = {
            let inner = self.inner.read().unwrap();
            let mut tiles: Vec<TileCoord> = inner.borders.keys().copied().collect();
            tiles.sort_by_key(|c| (c.tx, c.tz));
            let mut polys = Vec::new();
            let mut borders = Vec::new();
            for &coord in &tiles {
                polys.extend(inner.mesh.export_tile_polys(coord.tx, coord.tz));
                if let Some(b) = inner.borders.get(&coord) {
                    borders.extend_from_slice(b);
                }
            }
            (tiles, polys, borders)
        };
        let mut links: Vec<ParkourLinkSpec> = self.links.read().unwrap().values().copied().collect();
        links.sort_by_key(|l| l.user_id);
        NavMeshDebugSnapshot {
            origin: self.origin,
            tile_size_m: self.cfg.tile_size_m,
            total_tiles: total_tiles.max(tiles.len()),
            baked_tiles: tiles.len(),
            tiles,
            polys,
            borders,
            links,
        }
    }
}

impl NavMeshQueryBackend for IndoorNavMesh {
    fn has_tile_at(&self, pos: [f32; 3]) -> bool {
        self.inner.read().unwrap().mesh.has_tile_at(pos)
    }

    fn find_straight_path(
        &self,
        start: [f32; 3],
        goal: [f32; 3],
        link_cost: LinkCostFn<'_>,
    ) -> Option<(Vec<StraightPathStep>, bool)> {
        self.inner
            .read()
            .unwrap()
            .mesh
            .find_straight_path(start, goal, link_cost)
    }

    fn mark_box_area(&mut self, lo: [f32; 3], hi: [f32; 3], area: u8) {
        self.inner.write().unwrap().mesh.mark_box_area(lo, hi, area);
    }

    fn link_meta(&self, user_id: u32) -> Option<ParkourLinkSpec> {
        self.links.read().unwrap().get(&user_id).copied()
    }
}

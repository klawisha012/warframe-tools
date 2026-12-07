//! `Indoor NavMesh` & `Parkour Off-Mesh Link` subsystem (ADR-0024, Spec #126).

use std::cell::Cell;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::RwLock;

/// Zero-dependency fast multiplicative hasher for `u32` off-mesh link IDs.
#[derive(Default)]
struct U32FastHasher(u64);

impl Hasher for U32FastHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = self.0.wrapping_mul(0x517cc1b727220a95).wrapping_add(b as u64);
        }
    }
    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.0 = (i as u64).wrapping_mul(0x9e3779b97f4a7c15);
    }
}

type LinkMap = HashMap<u32, ParkourLinkSpec, BuildHasherDefault<U32FastHasher>>;
type PenaltyMap = HashMap<u32, f32, BuildHasherDefault<U32FastHasher>>;

use crate::d3;
use crate::physx::Geometry;
use crate::reachability::ReachabilityTable;

pub mod corridor;
pub mod ffi;
pub mod funnel;
pub mod offmesh_links;
pub mod router;
pub mod triangulate;
pub mod types;

pub use corridor::{plan_indoor_corridor, IndoorCorridorQuery};
pub use ffi::{bake_tile, bake_tile_polymesh, DetourNavMesh, RawTileData, TilePolyMesh};
pub use funnel::{
    build_segment_metadata, funnel_portal_corridor, FUNNEL_MAX_INWARD_PULL_M,
    FUNNEL_PORTAL_PULL_RATIO,
};
pub use offmesh_links::{generate_parkour_links, price_parkour_link};
pub use router::{
    build_dynamic_cost_boxes, mark_respawn_pits, plan_indoor_navmesh,
    plan_indoor_navmesh_with_dynamics, plan_indoor_navmesh_with_pricer, DISALLOWED_LINK_COST,
};
pub use triangulate::{
    level_bounds, non_empty_tile_grid, tile_bounds, tiles_in_bounds, triangulate_region,
    triangulate_tiles_batch,
};
pub use types::*;

/// Filters out solid wall-backed border edges, props flush against room walls, flat-floor
/// low-ceiling overhangs, exterior rooftops above indoor rooms, and dense jagged sub-edges.
fn filter_parkour_borders(
    geom: &Geometry,
    edges: &[BorderEdge],
    cull_exterior_rooftops: bool,
) -> Vec<BorderEdge> {
    const PRE_CELL_XZ_M: f32 = 2.0;
    const CELL_XZ_M: f32 = 6.0;
    const CELL_Y_M: f32 = 2.4;
    const MAX_BORDERS_PER_TILE: usize = 16;

    let quadrant_of = |nx: f32, nz: f32| -> u8 {
        if nx * nx + nz * nz > 0.25 {
            if nx.abs() >= nz.abs() {
                if nx >= 0.0 { 0 } else { 1 }
            } else if nz >= 0.0 {
                2
            } else {
                3
            }
        } else {
            4
        }
    };

    // Collapse jagged contour sub-edges first (pure arithmetic) so PhysX raycasts run ~4x fewer times.
    let mut pre_bins: HashMap<(i32, i32, i32, u8), (f32, BorderEdge)> =
        HashMap::with_capacity(edges.len() / 4 + 1);
    for &e in edges {
        let len = d3(e.a, e.b);
        let mx = 0.5 * (e.a[0] + e.b[0]);
        let my = 0.5 * (e.a[1] + e.b[1]);
        let mz = 0.5 * (e.a[2] + e.b[2]);
        let key = (
            (mx / PRE_CELL_XZ_M).floor() as i32,
            (my / CELL_Y_M).floor() as i32,
            (mz / PRE_CELL_XZ_M).floor() as i32,
            quadrant_of(e.outward_xz[0], e.outward_xz[1]),
        );
        match pre_bins.get_mut(&key) {
            Some((best_len, best_e)) => {
                if len > *best_len {
                    *best_len = len;
                    *best_e = e;
                }
            }
            None => {
                pre_bins.insert(key, (len, e));
            }
        }
    }

    let mut bins: HashMap<(i32, i32, i32, u8), (f32, BorderEdge)> =
        HashMap::with_capacity(pre_bins.len() / 2 + 1);

    for (len, e) in pre_bins.into_values() {
        let mx = 0.5 * (e.a[0] + e.b[0]);
        let my = 0.5 * (e.a[1] + e.b[1]);
        let mz = 0.5 * (e.a[2] + e.b[2]);
        let nx = e.outward_xz[0];
        let nz = e.outward_xz[1];

        // In indoor tilesets, Recast also meshes the outer top of room ceiling slabs (`open_sky`
        // above an enclosed room). Skip exterior rooftops so Pass 2 never links outside shells.
        if cull_exterior_rooftops && !geom.blocked([mx, my + 0.40, mz], [mx, my + 25.0, mz]) {
            let ix = mx - nx * 0.75;
            let iz = mz - nz * 0.75;
            if geom.blocked([mx, my - 0.35, mz], [mx, my - 18.0, mz])
                || geom.blocked([ix, my - 0.35, iz], [ix, my - 18.0, iz])
                || !geom.blocked([mx + nx * 1.2, my + 0.35, mz + nz * 1.2], [mx + nx * 1.2, my - 18.0, mz + nz * 1.2])
            {
                continue;
            }
        }

        let hit_torso = geom.blocked(
            [mx, my + 0.90, mz],
            [mx + nx * 1.35, my + 0.90, mz + nz * 1.35],
        );
        if hit_torso {
            // Check up to 2.2 m outward so crates/consoles flush against a solid room wall are
            // recognized as wall-backed too, while keeping open balconies & thin vault barriers.
            let hit_mid = geom.blocked(
                [mx, my + 2.30, mz],
                [mx + nx * 2.20, my + 2.30, mz + nz * 2.20],
            );
            if hit_mid {
                if geom.blocked(
                    [mx, my + 4.70, mz],
                    [mx + nx * 2.20, my + 4.70, mz + nz * 2.20],
                ) {
                    continue;
                }
                if let Some(t_ceil) = geom.raycast([mx, my + 0.40, mz], [mx, my + 8.0, mz]) {
                    let ceil_h = 0.40 + t_ceil * 7.60;
                    let probe_h = (ceil_h - 0.35).max(1.25);
                    if geom.blocked(
                        [mx, my + probe_h, mz],
                        [mx + nx * 2.20, my + probe_h, mz + nz * 2.20],
                    ) {
                        continue;
                    }
                }
            }
        } else {
            // Open at torso height, yet a flat floor continues right outside (no drop/gap/wall):
            // low-ceiling overhang or trim step — never a Drop, GapLeap, or Vault.
            let ox = mx + nx * 0.85;
            let oz = mz + nz * 0.85;
            if geom.blocked([ox, my + 0.60, oz], [ox, my - 1.05, oz]) {
                continue;
            }
        }

        // 4 cardinal quadrants keep all 4 rims of openings/balconies while collapsing curved sub-edges.
        let key = (
            (mx / CELL_XZ_M).floor() as i32,
            (my / CELL_Y_M).floor() as i32,
            (mz / CELL_XZ_M).floor() as i32,
            quadrant_of(nx, nz),
        );
        match bins.get_mut(&key) {
            Some((best_len, best_e)) => {
                if len > *best_len {
                    *best_len = len;
                    *best_e = e;
                }
            }
            None => {
                bins.insert(key, (len, e));
            }
        }
    }

    let mut out_scored: Vec<(f32, BorderEdge)> = bins.into_values().collect();
    if out_scored.len() > MAX_BORDERS_PER_TILE {
        out_scored.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        out_scored.truncate(MAX_BORDERS_PER_TILE);
    }
    let mut out: Vec<BorderEdge> = out_scored.into_iter().map(|(_, e)| e).collect();
    out.sort_unstable_by(|a, b| {
        a.poly_ref
            .cmp(&b.poly_ref)
            .then_with(|| a.a[0].total_cmp(&b.a[0]))
            .then_with(|| a.a[1].total_cmp(&b.a[1]))
            .then_with(|| a.a[2].total_cmp(&b.a[2]))
    });
    out
}

struct IndoorNavMeshInner {
    mesh: DetourNavMesh,
    borders: HashMap<TileCoord, Vec<BorderEdge>>,
    parkour_borders: HashMap<TileCoord, Vec<BorderEdge>>,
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
    links: RwLock<LinkMap>,
    // Own RwLock (never nested inside `inner` writers) for O(1) dynamic per-link penalties (#159).
    link_penalties: RwLock<PenaltyMap>,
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
                parkour_borders: HashMap::new(),
                baked_tiles: 0,
            }),
            links: RwLock::new(LinkMap::default()),
            link_penalties: RwLock::new(PenaltyMap::default()),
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

    pub fn link_count(&self) -> usize {
        self.links.read().unwrap().len()
    }

    /// Returns all non-empty `TileCoord`s covering `geom`'s static collision shapes.
    pub fn tile_grid(&self, geom: &Geometry) -> Vec<TileCoord> {
        non_empty_tile_grid(geom, self.origin, self.cfg.tile_size_m)
    }

    fn tile_y_bounds(&self, coord: TileCoord, soup: &TriangleSoup) -> Option<([f32; 3], [f32; 3])> {
        if soup.indices.is_empty() {
            return None;
        }
        let (mut tile_lo, mut tile_hi) = tile_bounds(self.origin, coord, self.cfg.tile_size_m, 0.0);
        let (mut y_min, mut y_max) = (f32::INFINITY, f32::NEG_INFINITY);
        for v in &soup.verts {
            y_min = y_min.min(v[1]);
            y_max = y_max.max(v[1]);
        }
        if !y_min.is_finite() || !y_max.is_finite() {
            return None;
        }
        tile_lo[1] = (y_min - 1.0).max(self.level_y.0);
        tile_hi[1] = (y_max + 2.0).min(self.level_y.1);
        Some((tile_lo, tile_hi))
    }

    /// Deterministically bakes and mounts one tile (with 2-pass `Parkour Off-Mesh Link` generation
    /// reusing the Pass-1 `TilePolyMesh` without re-running Recast).
    pub fn bake_tile(&self, geom: &Geometry, coord: TileCoord, reach: &ReachabilityTable) -> bool {
        let border_pad = (self.cfg.agent_radius_m / self.cfg.cell_size_m.max(0.05)).ceil()
            * self.cfg.cell_size_m
            + 1.0;
        let (mut pad_lo, mut pad_hi) =
            tile_bounds(self.origin, coord, self.cfg.tile_size_m, border_pad);
        pad_lo[1] = self.level_y.0;
        pad_hi[1] = self.level_y.1;

        let (soup, solid_boxes, solid_convexes) =
            triangulate::triangulate_region_with_solids(geom, pad_lo, pad_hi);
        let Some((tile_lo, tile_hi)) = self.tile_y_bounds(coord, &soup) else {
            return false;
        };

        // Pass 1: bake base walkable polygons without holding any lock.
        let Some((pmesh, base_tile)) = ffi::bake_tile_polymesh_with_solids(
            coord,
            tile_lo,
            tile_hi,
            &soup,
            &self.cfg,
            &solid_boxes,
            &solid_convexes,
        ) else {
            return false;
        };

        let raw_borders = {
            let mut inner = self.inner.write().unwrap();
            if !inner.mesh.add_tile(base_tile) {
                return false;
            }
            let borders = inner.mesh.export_tile_borders(coord.tx, coord.tz);
            inner.borders.insert(coord, borders.clone());
            inner.baked_tiles = inner.borders.len();
            borders
        };

        // Filter candidate borders outside lock, then store + snapshot neighbors under brief lock.
        let has_indoor_ceil = raw_borders.iter().step_by((raw_borders.len() / 16).max(1)).any(|b| {
            let mx = 0.5 * (b.a[0] + b.b[0]);
            let my = 0.5 * (b.a[1] + b.b[1]);
            let mz = 0.5 * (b.a[2] + b.b[2]);
            geom.blocked([mx, my + 0.40, mz], [mx, my + 25.0, mz])
        });
        let cand_borders = filter_parkour_borders(geom, &raw_borders, has_indoor_ceil);
        let neighbor_borders = {
            let mut inner = self.inner.write().unwrap();
            inner.parkour_borders.insert(coord, cand_borders.clone());
            let mut nb = Vec::new();
            for dx in -1..=1 {
                for dz in -1..=1 {
                    if dx == 0 && dz == 0 {
                        continue;
                    }
                    let nc = TileCoord {
                        tx: coord.tx + dx,
                        tz: coord.tz + dz,
                    };
                    if let Some(b) = inner.parkour_borders.get(&nc) {
                        nb.extend_from_slice(b);
                    }
                }
            }
            nb
        };

        // Pass 2: generate parkour & vertical shaft links and serialize directly from `pmesh`.
        let links = generate_parkour_links(geom, &cand_borders, &neighbor_borders, reach, 22.0);
        if !links.is_empty() {
            if let Some(linked_tile) = pmesh.build_tile_data(&links) {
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

    /// Pass-1 parallel bake: triangulates, voxelizes, and mounts base walkable tiles across CPU
    /// cores without waiting for Pass-2 off-mesh parkour link generation. Returns mounted
    /// `(TileCoord, TilePolyMesh, Vec<BorderEdge>)` records so callers (such as `NavMeshWorker`)
    /// can publish local priority tiles in `< 30 ms` and attach links immediately afterward via
    /// [`Self::attach_parkour_links_parallel`].
    pub fn bake_tiles_base_parallel(
        &self,
        geom: &Geometry,
        coords: &[TileCoord],
    ) -> Vec<(TileCoord, TilePolyMesh, Vec<BorderEdge>)> {
        if coords.is_empty() {
            return Vec::new();
        }
        let border_pad = (self.cfg.agent_radius_m / self.cfg.cell_size_m.max(0.05)).ceil()
            * self.cfg.cell_size_m
            + 1.0;

        let (mut soups, solid_boxes, solid_convexes) =
            triangulate::triangulate_tiles_batch_with_solids(
                geom,
                self.origin,
                self.cfg.tile_size_m,
                border_pad,
                self.level_y,
                coords,
            );
        if soups.is_empty() {
            return Vec::new();
        }
        // Longest-Processing-Time-first scheduling eliminates heavy-tile tail stragglers.
        soups.sort_unstable_by(|a, b| b.1.indices.len().cmp(&a.1.indices.len()));

        let n_threads = std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .min(soups.len());

        // Pass 1 (lock-free parallel work-stealing): Recast voxelization + polymesh build.
        let next_idx = AtomicUsize::new(0);
        let pass1_results: Vec<(TileCoord, TilePolyMesh, RawTileData)> = std::thread::scope(|s| {
            let mut handles = Vec::with_capacity(n_threads);
            for _ in 0..n_threads {
                let soups_ref = &soups;
                let boxes_ref = &solid_boxes;
                let cvx_ref = &solid_convexes;
                let next_ref = &next_idx;
                handles.push(s.spawn(move || {
                    let mut local = Vec::new();
                    let mut tile_boxes: Vec<SolidBoxObb> = Vec::new();
                    let mut tile_cvx: Vec<SolidConvex> = Vec::new();
                    loop {
                        let i = next_ref.fetch_add(1, Ordering::Relaxed);
                        if i >= soups_ref.len() {
                            break;
                        }
                        let (coord, ref soup) = soups_ref[i];
                        let Some((tile_lo, tile_hi)) = self.tile_y_bounds(coord, soup) else {
                            continue;
                        };
                        tile_boxes.clear();
                        for &sb in boxes_ref {
                            if sb.aabb_hi[0] >= tile_lo[0] - border_pad
                                && sb.aabb_lo[0] <= tile_hi[0] + border_pad
                                && sb.aabb_hi[2] >= tile_lo[2] - border_pad
                                && sb.aabb_lo[2] <= tile_hi[2] + border_pad
                                && sb.aabb_hi[1] >= tile_lo[1]
                                && sb.aabb_lo[1] <= tile_hi[1]
                            {
                                tile_boxes.push(sb);
                            }
                        }
                        tile_cvx.clear();
                        for &sc in cvx_ref {
                            if sc.aabb_hi[0] >= tile_lo[0] - border_pad
                                && sc.aabb_lo[0] <= tile_hi[0] + border_pad
                                && sc.aabb_hi[2] >= tile_lo[2] - border_pad
                                && sc.aabb_lo[2] <= tile_hi[2] + border_pad
                                && sc.aabb_hi[1] >= tile_lo[1]
                                && sc.aabb_lo[1] <= tile_hi[1]
                            {
                                tile_cvx.push(sc);
                            }
                        }
                        if let Some((pmesh, base_tile)) = ffi::bake_tile_polymesh_with_solids(
                            coord,
                            tile_lo,
                            tile_hi,
                            soup,
                            &self.cfg,
                            &tile_boxes,
                            &tile_cvx,
                        ) {
                            local.push((coord, pmesh, base_tile));
                        }
                    }
                    local
                }));
            }
            let mut all = Vec::with_capacity(soups.len());
            for h in handles {
                all.extend(h.join().unwrap());
            }
            all
        });
        drop(soups);

        if pass1_results.is_empty() {
            return Vec::new();
        }

        // Brief write lock: mount all Pass-1 tiles and export border edges.
        let mut mounted_pass1: Vec<(TileCoord, TilePolyMesh, Vec<BorderEdge>)> =
            Vec::with_capacity(pass1_results.len());
        {
            let mut inner = self.inner.write().unwrap();
            for (coord, pmesh, base_tile) in pass1_results {
                if inner.mesh.add_tile(base_tile) {
                    let borders = inner.mesh.export_tile_borders(coord.tx, coord.tz);
                    inner.borders.insert(coord, borders.clone());
                    mounted_pass1.push((coord, pmesh, borders));
                }
            }
            inner.baked_tiles = inner.borders.len();
        }
        mounted_pass1
    }

    /// Pass-2 parallel link generation & Detour tile serialization from Pass-1 `TilePolyMesh`es.
    /// Never holds `inner` or `links` locks during PhysX/C++ work and never nests the two locks.
    pub fn attach_parkour_links_parallel(
        &self,
        geom: &Geometry,
        mounted_pass1: Vec<(TileCoord, TilePolyMesh, Vec<BorderEdge>)>,
        reach: &ReachabilityTable,
    ) -> usize {
        let mounted_count = mounted_pass1.len();
        if mounted_count == 0 {
            return 0;
        }

        // Detect whether this scene is an indoor tileset (has overhead ceilings) so exterior
        // rooftop shells above indoor rooms are not linked in Pass 2 while outdoor/synthetic scenes
        // stay untouched.
        let mut sampled_total = 0usize;
        let mut sampled_indoor = 0usize;
        for (_, _, borders) in &mounted_pass1 {
            let step = (borders.len() / 8).max(1);
            for b in borders.iter().step_by(step) {
                sampled_total += 1;
                let mx = 0.5 * (b.a[0] + b.b[0]);
                let my = 0.5 * (b.a[1] + b.b[1]);
                let mz = 0.5 * (b.a[2] + b.b[2]);
                if geom.blocked([mx, my + 0.40, mz], [mx, my + 25.0, mz]) {
                    sampled_indoor += 1;
                }
            }
        }
        let cull_exterior_rooftops =
            sampled_total >= 16 && sampled_indoor * 10 >= sampled_total * 3;

        // Filter parkour-candidate borders in parallel outside any lock.
        let n_p2_threads = std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .min(mounted_count);
        let next_filt = AtomicUsize::new(0);
        let filtered_pairs: Vec<(usize, Vec<BorderEdge>)> = std::thread::scope(|s| {
            let mut handles = Vec::with_capacity(n_p2_threads);
            for _ in 0..n_p2_threads {
                let m_ref = &mounted_pass1;
                let nf = &next_filt;
                handles.push(s.spawn(move || {
                    let mut local = Vec::new();
                    loop {
                        let i = nf.fetch_add(1, Ordering::Relaxed);
                        if i >= m_ref.len() {
                            break;
                        }
                        local.push((
                            i,
                            filter_parkour_borders(geom, &m_ref[i].2, cull_exterior_rooftops),
                        ));
                    }
                    local
                }));
            }
            let mut out = Vec::with_capacity(mounted_count);
            for h in handles {
                out.extend(h.join().unwrap());
            }
            out
        });

        let mut cand_per_tile: Vec<Vec<BorderEdge>> = vec![Vec::new(); mounted_count];
        for (i, cb) in filtered_pairs {
            cand_per_tile[i] = cb;
        }

        // Brief write lock: publish filtered parkour borders and snapshot 8-neighbor candidate sets.
        let neighbor_per_tile: Vec<Vec<BorderEdge>> = {
            let mut inner = self.inner.write().unwrap();
            for (i, (coord, _, _)) in mounted_pass1.iter().enumerate() {
                inner.parkour_borders.insert(*coord, cand_per_tile[i].clone());
            }
            mounted_pass1
                .iter()
                .map(|(coord, _, _)| {
                    let mut nb = Vec::new();
                    for dx in -1..=1 {
                        for dz in -1..=1 {
                            if dx == 0 && dz == 0 {
                                continue;
                            }
                            let nc = TileCoord {
                                tx: coord.tx + dx,
                                tz: coord.tz + dz,
                            };
                            if let Some(b) = inner.parkour_borders.get(&nc) {
                                nb.extend_from_slice(b);
                            }
                        }
                    }
                    nb
                })
                .collect()
        };

        // Pass 2 (lock-free parallel work-stealing, LPT-sorted): split dense tiles into small
        // border chunks so one multi-story room never bottlenecks on a single core.
        const BORDER_CHUNK: usize = 8;
        let mut p2_jobs: Vec<(usize, usize, usize, usize)> = Vec::with_capacity(mounted_count * 2);
        for (tile_i, cb) in cand_per_tile.iter().enumerate() {
            if cb.is_empty() {
                continue;
            }
            let est_targets = neighbor_per_tile[tile_i].len() + cb.len();
            let mut start = 0;
            while start < cb.len() {
                let end = (start + BORDER_CHUNK).min(cb.len());
                p2_jobs.push((tile_i, start, end, (end - start) * est_targets));
                start = end;
            }
        }
        p2_jobs.sort_unstable_by(|a, b| b.3.cmp(&a.3));

        let n_link_threads = std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .min(p2_jobs.len().max(1));
        let next_job = AtomicUsize::new(0);
        let chunk_links: Vec<(usize, Vec<ParkourLinkSpec>)> = if p2_jobs.is_empty() {
            Vec::new()
        } else {
            std::thread::scope(|s| {
                let mut handles = Vec::with_capacity(n_link_threads);
                for _ in 0..n_link_threads {
                    let jobs_ref = &p2_jobs;
                    let c_ref = &cand_per_tile;
                    let nb_ref = &neighbor_per_tile;
                    let nj = &next_job;
                    handles.push(s.spawn(move || {
                        let mut local = Vec::new();
                        loop {
                            let j = nj.fetch_add(1, Ordering::Relaxed);
                            if j >= jobs_ref.len() {
                                break;
                            }
                            let (tile_i, start, end, _) = jobs_ref[j];
                            let src_slice = &c_ref[tile_i][start..end];
                            let (mut x0, mut x1, mut z0, mut z1) =
                                (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY);
                            for b in src_slice {
                                x0 = x0.min(b.a[0]).min(b.b[0]);
                                x1 = x1.max(b.a[0]).max(b.b[0]);
                                z0 = z0.min(b.a[2]).min(b.b[2]);
                                z1 = z1.max(b.a[2]).max(b.b[2]);
                            }
                            const REACH_PAD: f32 = 14.5;
                            let in_reach = |b: &BorderEdge| -> bool {
                                let bx0 = b.a[0].min(b.b[0]);
                                let bx1 = b.a[0].max(b.b[0]);
                                let bz0 = b.a[2].min(b.b[2]);
                                let bz1 = b.a[2].max(b.b[2]);
                                bx1 >= x0 - REACH_PAD
                                    && bx0 <= x1 + REACH_PAD
                                    && bz1 >= z0 - REACH_PAD
                                    && bz0 <= z1 + REACH_PAD
                            };
                            let mut targets = Vec::new();
                            for b in &nb_ref[tile_i] {
                                if in_reach(b) {
                                    targets.push(*b);
                                }
                            }
                            for b in &c_ref[tile_i][..start] {
                                if in_reach(b) {
                                    targets.push(*b);
                                }
                            }
                            for b in &c_ref[tile_i][end..] {
                                if in_reach(b) {
                                    targets.push(*b);
                                }
                            }
                            let links = generate_parkour_links(
                                geom,
                                src_slice,
                                &targets,
                                reach,
                                22.0,
                            );
                            if !links.is_empty() {
                                local.push((tile_i, links));
                            }
                        }
                        local
                    }));
                }
                let mut out = Vec::new();
                for h in handles {
                    out.extend(h.join().unwrap());
                }
                out
            })
        };

        // Route every generated link to the tile owning `link.start` (`DetourNavMeshBuilder`
        // discards off-mesh connections whose `start` lies outside the serialized tile's bounds,
        // which otherwise silently drops cross-tile reverse climbs & `WallHopShaft` links).
        let coord_to_idx: HashMap<TileCoord, usize> = mounted_pass1
            .iter()
            .enumerate()
            .map(|(i, (c, _, _))| (*c, i))
            .collect();
        let mut links_per_tile: Vec<Vec<ParkourLinkSpec>> = vec![Vec::new(); mounted_count];
        for (tile_i, ls) in chunk_links {
            for link in ls {
                let sx = ((link.start[0] - self.origin[0]) / self.cfg.tile_size_m).floor() as i32;
                let sz = ((link.start[2] - self.origin[2]) / self.cfg.tile_size_m).floor() as i32;
                let owner_i = coord_to_idx
                    .get(&TileCoord { tx: sx, tz: sz })
                    .copied()
                    .unwrap_or(tile_i);
                links_per_tile[owner_i].push(link);
            }
        }

        // Deduplicate merged chunk links per tile & serialize Detour tiles in parallel (~0.05 ms/tile).
        let tiles_with_links: Vec<usize> = links_per_tile
            .iter()
            .enumerate()
            .filter_map(|(i, ls)| (!ls.is_empty()).then_some(i))
            .collect();
        let next_ser = AtomicUsize::new(0);
        let pass2_results: Vec<(Vec<ParkourLinkSpec>, RawTileData)> = if tiles_with_links.is_empty() {
            Vec::new()
        } else {
            let n_ser = std::thread::available_parallelism()
                .map_or(4, |n| n.get())
                .min(tiles_with_links.len());
            std::thread::scope(|s| {
                let mut handles = Vec::with_capacity(n_ser);
                for _ in 0..n_ser {
                    let twl = &tiles_with_links;
                    let m_ref = &mounted_pass1;
                    let l_ref = &links_per_tile;
                    let ns = &next_ser;
                    handles.push(s.spawn(move || {
                        let mut local = Vec::new();
                        loop {
                            let k = ns.fetch_add(1, Ordering::Relaxed);
                            if k >= twl.len() {
                                break;
                            }
                            let tile_i = twl[k];
                            let mut seen = std::collections::HashSet::with_capacity(l_ref[tile_i].len());
                            let deduped: Vec<ParkourLinkSpec> = l_ref[tile_i]
                                .iter()
                                .copied()
                                .filter(|l| seen.insert(l.user_id))
                                .collect();
                            if let Some(linked_tile) = m_ref[tile_i].1.build_tile_data(&deduped) {
                                local.push((deduped, linked_tile));
                            }
                        }
                        local
                    }));
                }
                let mut out = Vec::with_capacity(tiles_with_links.len());
                for h in handles {
                    out.extend(h.join().unwrap());
                }
                out
            })
        };

        // Populate `links` BEFORE mounting tiles into `inner`, never holding both locks at once.
        if !pass2_results.is_empty() {
            {
                let mut link_map = self.links.write().unwrap();
                for (links, _) in &pass2_results {
                    for &link in links {
                        link_map.insert(link.user_id, link);
                    }
                }
            }
            let mut inner = self.inner.write().unwrap();
            for (_, linked_tile) in pass2_results {
                let _ = inner.mesh.add_tile(linked_tile);
            }
        }

        mounted_count
    }

    /// Bakes and mounts a batch of tiles in parallel across CPU cores (Pass 1 + Pass 2).
    pub fn bake_tiles_parallel(
        &self,
        geom: &Geometry,
        coords: &[TileCoord],
        reach: &ReachabilityTable,
    ) -> usize {
        let base = self.bake_tiles_base_parallel(geom, coords);
        self.attach_parkour_links_parallel(geom, base, reach)
    }

    /// Synchronously bakes every non-empty tile in `geom` in parallel across CPU cores.
    pub fn bake_all(
        geom: &Geometry,
        cfg: NavMeshBakeConfig,
        reach: &ReachabilityTable,
    ) -> Option<Self> {
        let nav = Self::new(geom, cfg)?;
        let grid = nav.tile_grid(geom);
        nav.bake_tiles_parallel(geom, &grid, reach);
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

    /// Marks an arbitrary 3D AABB with `area` (`AREA_PIT` / `AREA_HAZARD`) in O(1) via shared `&self`.
    pub fn mark_box_area_shared(&self, lo: [f32; 3], hi: [f32; 3], area: u8) {
        self.inner.write().unwrap().mesh.mark_box_area(lo, hi, area);
    }

    /// Sets an O(1) dynamic cost multiplier on an off-mesh link without rebaking any tile.
    /// Values `> 1.0` scale link traversal cost; `<= 0.0` or `+inf` applies `DISALLOWED_LINK_COST`;
    /// `(0.0..=1.0]` clears the penalty back to `1.0`; `NaN` is ignored.
    pub fn penalize_link(&self, user_id: u32, cost_mult: f32) {
        if user_id == 0 || cost_mult.is_nan() {
            return;
        }
        let mut map = self.link_penalties.write().unwrap();
        if cost_mult <= 0.0 || (cost_mult.is_infinite() && cost_mult.is_sign_positive()) {
            map.insert(user_id, DISALLOWED_LINK_COST);
        } else if cost_mult <= 1.0 {
            map.remove(&user_id);
        } else {
            map.insert(user_id, cost_mult);
        }
    }

    /// Clears all dynamic per-link penalties in O(1).
    pub fn clear_link_penalties(&self) {
        self.link_penalties.write().unwrap().clear();
    }

    /// Returns the active cost multiplier for `user_id` (`1.0` when unpenalized).
    pub fn link_penalty(&self, user_id: u32) -> f32 {
        if user_id == 0 {
            return 1.0;
        }
        self.link_penalties
            .read()
            .unwrap()
            .get(&user_id)
            .copied()
            .unwrap_or(1.0)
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

    fn find_portal_corridor(
        &self,
        start: [f32; 3],
        goal: [f32; 3],
        link_cost: LinkCostFn<'_>,
        dynamic_boxes: &[DynamicCostBox],
    ) -> Option<PortalCorridor> {
        self.inner
            .read()
            .unwrap()
            .mesh
            .find_portal_corridor(start, goal, link_cost, dynamic_boxes)
    }

    fn find_portal_corridor_priced(
        &self,
        start: [f32; 3],
        goal: [f32; 3],
        reach: &ReachabilityTable,
        pricer: ParkourLinkPricer,
        dynamic_boxes: &[DynamicCostBox],
    ) -> Option<PortalCorridor> {
        // Lock `inner` -> `links` -> `link_penalties` once per query (strict total read order;
        // writers only ever acquire a single lock, so lock inversion / deadlock is impossible).
        let inner = self.inner.read().unwrap();
        let links = self.links.read().unwrap();
        let penalties = self.link_penalties.read().unwrap();
        let has_penalties = !penalties.is_empty();
        let v_ground = reach.ground_speed_eff().max(4.0);
        // Tiny direct-mapped stack cache avoids repeating HashMap + bilinear table lookup
        // when Detour re-evaluates the same off-mesh link during A*.
        let cache: [Cell<(u32, f32)>; 64] = std::array::from_fn(|_| Cell::new((0, 0.0)));
        let cost_fn = |uid: u32, dist: f32| -> f32 {
            let slot = &cache[(uid as usize) & 63];
            let (cached_id, cached_cost) = slot.get();
            if cached_id == uid && uid != 0 {
                return cached_cost.max(dist);
            }
            let cost = links
                .get(&uid)
                .and_then(|spec| {
                    let sec = pricer(spec, reach)?;
                    if !sec.is_finite() || sec <= 0.0 {
                        return None;
                    }
                    let link_dist = dist.max(d3(spec.start, spec.end));
                    let base = (sec * v_ground).max(link_dist + 0.15 * v_ground);
                    let mult = if has_penalties {
                        penalties.get(&uid).copied().unwrap_or(1.0).max(1.0)
                    } else {
                        1.0
                    };
                    let scaled = base * mult;
                    Some(if scaled.is_finite() {
                        scaled.min(DISALLOWED_LINK_COST)
                    } else {
                        DISALLOWED_LINK_COST
                    })
                })
                .unwrap_or(DISALLOWED_LINK_COST);
            if uid != 0 {
                slot.set((uid, cost));
            }
            cost
        };
        inner
            .mesh
            .find_portal_corridor(start, goal, &cost_fn, dynamic_boxes)
    }

    fn mark_box_area(&mut self, lo: [f32; 3], hi: [f32; 3], area: u8) {
        self.inner.write().unwrap().mesh.mark_box_area(lo, hi, area);
    }

    fn link_meta(&self, user_id: u32) -> Option<ParkourLinkSpec> {
        self.links.read().unwrap().get(&user_id).copied()
    }

    fn link_penalty(&self, user_id: u32) -> f32 {
        IndoorNavMesh::link_penalty(self, user_id)
    }

    fn move_along_surface(&self, start: [f32; 3], target: [f32; 3]) -> Option<[f32; 3]> {
        self.inner
            .read()
            .unwrap()
            .mesh
            .move_along_surface(start, target)
    }
}

//! Open-world `PxHeightField` `TerrainSkyRouter` & cave transition seam (owned by Ticket #63).

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use wf_proto::{CapabilitySnapshot, FrameKind, VehicleKind, WorldTopology};

use crate::physx::{
    rot, scale_apply, GeomSnap, Geometry, GeometrySnap, Iso, Kind, ShapeInfo, ShapeSnap,
    FLAG_SCENE_QUERY, FLAG_SIMULATION,
};
use crate::{d3, dxz, TilePlacement};

const CELL_HAS_GROUND: u8 = 1 << 0;
const CELL_HOLE: u8 = 1 << 1;
const CELL_DEEP_WATER: u8 = 1 << 2;
const CELL_TALL_OBSTACLE: u8 = 1 << 3;

const MAX_REASONABLE_EXTENT_M: f32 = 25_000.0;

/// Builder for assembling `physx::Geometry` scenes containing `PxHeightField` terrains,
/// static rock/cliff boxes, and cave/structure triangle meshes.
#[derive(Default)]
pub struct LandscapeGeometryBuilder {
    meshes: Vec<Vec<[[f32; 3]; 3]>>,
    shapes: Vec<ShapeSnap>,
}

impl LandscapeGeometryBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a `PxHeightField` (`Geom::Height`) placed at `origin` (`[x0, y0, z0]`).
    pub fn add_heightfield(
        &mut self,
        origin: [f32; 3],
        rows: usize,
        cols: usize,
        dx: f32,
        dz: f32,
        heights: Vec<f32>,
        holes: Vec<u8>,
    ) -> &mut Self {
        assert!(rows >= 2 && cols >= 2, "heightfield requires >= 2x2 samples");
        assert_eq!(heights.len(), rows * cols);
        let holes = if holes.is_empty() {
            vec![0u8; rows * cols]
        } else {
            assert_eq!(holes.len(), rows * cols);
            holes
        };
        let (mut mn, mut mx) = (f32::MAX, f32::MIN);
        for (&y, &hole) in heights.iter().zip(&holes) {
            if hole == 0 && y.is_finite() {
                mn = mn.min(y);
                mx = mx.max(y);
            }
        }
        if mn > mx {
            mn = 0.0;
            mx = 0.0;
        }
        let local_lo = [0.0, mn, 0.0];
        let local_hi = [(rows - 1) as f32 * dx, mx, (cols - 1) as f32 * dz];
        self.shapes.push(ShapeSnap {
            geom: GeomSnap::Height { rows, cols, dx, dz, h: heights, holes },
            pose: Iso { q: [0.0, 0.0, 0.0, 1.0], p: origin },
            scale: None,
            lo: local_lo,
            hi: local_hi,
            info: ShapeInfo {
                kind: Kind::HeightField,
                dynamic: false,
                flags: FLAG_SIMULATION | FLAG_SCENE_QUERY,
                query: [0; 4],
            },
        });
        self
    }

    /// Adds a static world-aligned solid box `[lo, hi]`.
    pub fn add_static_box(&mut self, lo: [f32; 3], hi: [f32; 3]) -> &mut Self {
        let half = [
            0.5 * (hi[0] - lo[0]).abs(),
            0.5 * (hi[1] - lo[1]).abs(),
            0.5 * (hi[2] - lo[2]).abs(),
        ];
        let center = [
            0.5 * (lo[0] + hi[0]),
            0.5 * (lo[1] + hi[1]),
            0.5 * (lo[2] + hi[2]),
        ];
        self.shapes.push(ShapeSnap {
            geom: GeomSnap::Box(half),
            pose: Iso { q: [0.0, 0.0, 0.0, 1.0], p: center },
            scale: None,
            lo: [-half[0], -half[1], -half[2]],
            hi: half,
            info: ShapeInfo {
                kind: Kind::Box,
                dynamic: false,
                flags: FLAG_SIMULATION | FLAG_SCENE_QUERY,
                query: [0; 4],
            },
        });
        self
    }

    /// Adds a static triangle mesh in world coordinates.
    pub fn add_static_mesh(&mut self, tris: Vec<[[f32; 3]; 3]>) -> &mut Self {
        if tris.is_empty() {
            return self;
        }
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for tri in &tris {
            for v in tri {
                for k in 0..3 {
                    lo[k] = lo[k].min(v[k]);
                    hi[k] = hi[k].max(v[k]);
                }
            }
        }
        let idx = self.meshes.len();
        self.meshes.push(tris);
        self.shapes.push(ShapeSnap {
            geom: GeomSnap::Mesh(idx),
            pose: Iso { q: [0.0, 0.0, 0.0, 1.0], p: [0.0; 3] },
            scale: None,
            lo,
            hi,
            info: ShapeInfo {
                kind: Kind::Mesh,
                dynamic: false,
                flags: FLAG_SIMULATION | FLAG_SCENE_QUERY,
                query: [0; 4],
            },
        });
        self
    }

    pub fn build(self) -> Geometry {
        Geometry::from_snap(GeometrySnap {
            meshes: self.meshes,
            shapes: self.shapes,
            skipped: 0,
        })
    }
}

/// Configuration for `HeightMapGrid` and `TerrainSkyRouter`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LandscapeConfig {
    /// Grid cell size in meters (`8.0..=16.0 m`).
    pub cell_m: f32,
    /// Target cruising altitude above terrain (`18.0..=35.0 m`).
    pub cruise_agl_m: f32,
    /// Minimum allowed cruising corridor clearance above terrain (`18.0 m`).
    pub min_sky_agl_m: f32,
    /// Maximum cruising corridor altitude above terrain on open slopes (`35.0 m`).
    pub max_sky_agl_m: f32,
    /// Maximum walkable/driveable ground slope in degrees (`42.0 deg`).
    pub max_ground_slope_deg: f32,
    /// Optional water table elevation (`y` in world meters); terrain deeper than `min_water_hazard_depth_m` below this is marked deep water.
    pub water_level_y: Option<f32>,
    /// Depth below `water_level_y` treated as an impassable surface-vehicle water hazard.
    pub min_water_hazard_depth_m: f32,
    /// Minimum horizontal/3D distance for launching an open-sky corridor (`65.0 m`).
    pub min_sky_span_m: f32,
}

impl Default for LandscapeConfig {
    fn default() -> Self {
        Self {
            cell_m: 16.0,
            cruise_agl_m: 25.0,
            min_sky_agl_m: 18.0,
            max_sky_agl_m: 35.0,
            max_ground_slope_deg: 42.0,
            water_level_y: None,
            min_water_hazard_depth_m: 1.8,
            min_sky_span_m: 65.0,
        }
    }
}

#[inline]
fn shape_bounds_valid(lo: [f32; 3], hi: [f32; 3]) -> bool {
    lo.iter().chain(&hi).all(|v| v.is_finite())
        && (hi[0] - lo[0]) >= 0.0
        && (hi[1] - lo[1]) >= 0.0
        && (hi[2] - lo[2]) >= 0.0
        && (hi[0] - lo[0]) <= MAX_REASONABLE_EXTENT_M
        && (hi[2] - lo[2]) <= MAX_REASONABLE_EXTENT_M
}

#[inline]
fn xform_shape_point(s: &ShapeSnap, local_p: [f32; 3]) -> [f32; 3] {
    let scaled = match s.scale {
        Some(sc) => scale_apply(sc, local_p),
        None => local_p,
    };
    let rp = rot(s.pose.q, scaled);
    [rp[0] + s.pose.p[0], rp[1] + s.pose.p[1], rp[2] + s.pose.p[2]]
}

#[inline]
fn inv_scale_point((sc, sq): ([f32; 3], [f32; 4]), v: [f32; 3]) -> [f32; 3] {
    let w = rot(sq, v);
    rot([-sq[0], -sq[1], -sq[2], sq[3]], [w[0] / sc[0], w[1] / sc[1], w[2] / sc[2]])
}

/// Inspects `physx::Geometry` shapes and bounds to classify `WorldTopology::Landscape` vs `WorldTopology::Indoor`
/// with zero heap allocations or mesh clones.
pub fn detect_world_topology(geom: &Geometry) -> WorldTopology {
    if geom.infos().any(|info| !info.dynamic && info.kind == Kind::HeightField) {
        return WorldTopology::Landscape;
    }
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    let mut max_single_span = 0.0f32;
    let mut max_single_minor = 0.0f32;
    let mut static_count = 0usize;

    for (info, slo, shi) in geom.shape_bounds() {
        if info.dynamic || !shape_bounds_valid(slo, shi) {
            continue;
        }
        static_count += 1;
        let sx = shi[0] - slo[0];
        let sz = shi[2] - slo[2];
        let major = sx.max(sz);
        if major > max_single_span {
            max_single_span = major;
            max_single_minor = sx.min(sz);
        }
        for k in 0..3 {
            lo[k] = lo[k].min(slo[k]);
            hi[k] = hi[k].max(shi[k]);
        }
    }
    if static_count == 0 {
        return WorldTopology::Indoor;
    }
    let span_x = hi[0] - lo[0];
    let span_z = hi[2] - lo[2];
    if span_x.max(span_z) < 250.0 {
        return WorldTopology::Indoor;
    }
    // Many room-sized static shapes without any large contiguous terrain chunk -> procedural indoor cluster.
    if static_count >= 6 && max_single_span < 180.0 {
        return WorldTopology::Indoor;
    }
    if max_single_span < 250.0 && max_single_minor < 80.0 {
        return WorldTopology::Indoor;
    }

    // Verify open overhead sky across interior samples (rules out giant enclosed indoor hangars/corridors).
    let mut grounded = 0usize;
    let mut open_sky = 0usize;
    for ix in 1..=3 {
        let fx = ix as f32 * 0.25;
        let x = lo[0] + span_x * fx;
        for iz in 1..=3 {
            let fz = iz as f32 * 0.25;
            let z = lo[2] + span_z * fz;
            let top = [x, hi[1] + 10.0, z];
            let bot = [x + 0.04, lo[1] - 10.0, z];
            if let Some(t) = geom.raycast(top, bot) {
                grounded += 1;
                let gy = top[1] + (bot[1] - top[1]) * t;
                let up_from = [x, gy + 1.5, z];
                let up_to = [x + 0.03, gy + 60.0, z];
                let sky_ok = geom.raycast(up_from, up_to).map_or(true, |ut| ut * 58.5 >= 35.0);
                if sky_ok {
                    open_sky += 1;
                }
            }
        }
    }
    if grounded > 0 && open_sky * 2 >= grounded {
        WorldTopology::Landscape
    } else {
        WorldTopology::Indoor
    }
}

/// Variant of [`detect_world_topology`] incorporating procedural `TilePlacement` room clustering.
pub fn detect_world_topology_with_tiles(geom: &Geometry, tiles: &[TilePlacement]) -> WorldTopology {
    if geom.infos().any(|info| !info.dynamic && info.kind == Kind::HeightField) {
        return WorldTopology::Landscape;
    }
    if tiles.len() >= 4 {
        let max_tile_span = tiles
            .iter()
            .map(|t| (t.world_hi[0] - t.world_lo[0]).max(t.world_hi[2] - t.world_lo[2]))
            .fold(0.0f32, f32::max);
        if max_tile_span < 220.0 {
            return WorldTopology::Indoor;
        }
    }
    detect_world_topology(geom)
}

/// 2.5D terrain height, slope, water-hazard, and tall-cliff grid over `2x2..4x4 km`.
#[derive(Clone, Debug)]
pub struct HeightMapGrid {
    origin_xz: [f32; 2],
    cell_m: f32,
    nx: usize,
    nz: usize,
    ground_y: Vec<f32>,
    obstacle_top_y: Vec<f32>,
    slope_deg: Vec<f32>,
    flags: Vec<u8>,
    water_level_y: Option<f32>,
}

impl HeightMapGrid {
    pub fn build(geom: &Geometry, cfg: &LandscapeConfig) -> Option<Self> {
        let snap = geom.export_snap();
        let mut hf_indices = Vec::new();
        let mut lo_x = f32::MAX;
        let mut lo_z = f32::MAX;
        let mut hi_x = f32::MIN;
        let mut hi_z = f32::MIN;

        for (i, s) in snap.shapes.iter().enumerate() {
            if s.info.dynamic || !shape_bounds_valid(s.lo, s.hi) {
                continue;
            }
            if matches!(s.geom, GeomSnap::Height { .. }) {
                hf_indices.push(i);
                lo_x = lo_x.min(s.lo[0]);
                lo_z = lo_z.min(s.lo[2]);
                hi_x = hi_x.max(s.hi[0]);
                hi_z = hi_z.max(s.hi[2]);
            }
        }
        if hf_indices.is_empty() {
            for s in &snap.shapes {
                if s.info.dynamic || !shape_bounds_valid(s.lo, s.hi) {
                    continue;
                }
                lo_x = lo_x.min(s.lo[0]);
                lo_z = lo_z.min(s.lo[2]);
                hi_x = hi_x.max(s.hi[0]);
                hi_z = hi_z.max(s.hi[2]);
            }
        }
        if lo_x >= hi_x || lo_z >= hi_z {
            return None;
        }

        let base_cell = cfg.cell_m.clamp(8.0, 16.0);
        let span_x = (hi_x - lo_x).max(base_cell);
        let span_z = (hi_z - lo_z).max(base_cell);
        let min_cell_for_cap = (span_x.max(span_z) / 512.0).max(base_cell);
        let cell_m = min_cell_for_cap;
        let nx = ((span_x / cell_m).round() as usize + 1).clamp(2, 513);
        let nz = ((span_z / cell_m).round() as usize + 1).clamp(2, 513);
        let total = nx * nz;

        let mut ground_y = vec![f32::NEG_INFINITY; total];
        let mut flags = vec![0u8; total];

        // 1. Direct O(1) bilinear rasterization of PxHeightField shapes.
        for &idx in &hf_indices {
            let s = &snap.shapes[idx];
            let GeomSnap::Height { rows, cols, dx, dz, ref h, ref holes } = s.geom else { continue };
            let ix0 = (((s.lo[0] - lo_x) / cell_m).floor() as isize).max(0) as usize;
            let ix1 = (((s.hi[0] - lo_x) / cell_m).ceil() as usize).min(nx - 1);
            let iz0 = (((s.lo[2] - lo_z) / cell_m).floor() as isize).max(0) as usize;
            let iz1 = (((s.hi[2] - lo_z) / cell_m).ceil() as usize).min(nz - 1);
            let max_r = (rows - 1) as f32;
            let max_c = (cols - 1) as f32;

            for ix in ix0..=ix1 {
                let wx = lo_x + ix as f32 * cell_m;
                for iz in iz0..=iz1 {
                    let wz = lo_z + iz as f32 * cell_m;
                    let mut lp = s.pose.inverse_apply([wx, s.pose.p[1], wz]);
                    if let Some(sc) = s.scale {
                        lp = inv_scale_point(sc, lp);
                    }
                    let fr = lp[0] / dx;
                    let fc = lp[2] / dz;
                    if fr < -1e-3 || fc < -1e-3 || fr > max_r + 1e-3 || fc > max_c + 1e-3 {
                        continue;
                    }
                    let fr_c = fr.clamp(0.0, max_r - 1e-5);
                    let fc_c = fc.clamp(0.0, max_c - 1e-5);
                    let r = (fr_c as usize).min(rows - 2);
                    let c = (fc_c as usize).min(cols - 2);
                    let u = fr_c - r as f32;
                    let v = fc_c - c as f32;

                    let i00 = r * cols + c;
                    let i10 = (r + 1) * cols + c;
                    let i01 = r * cols + c + 1;
                    let i11 = (r + 1) * cols + c + 1;
                    let any_hole = holes.get(i00).copied().unwrap_or(0) != 0
                        || holes.get(i10).copied().unwrap_or(0) != 0
                        || holes.get(i01).copied().unwrap_or(0) != 0
                        || holes.get(i11).copied().unwrap_or(0) != 0;

                    let cell_idx = ix * nz + iz;
                    if any_hole {
                        flags[cell_idx] |= CELL_HOLE;
                    }

                    let (h00, h10, h01, h11) = (h[i00], h[i10], h[i01], h[i11]);
                    if h00 > -10_000.0 && h10 > -10_000.0 && h01 > -10_000.0 && h11 > -10_000.0 {
                        let ly = h00 * (1.0 - u) * (1.0 - v)
                            + h10 * u * (1.0 - v)
                            + h01 * (1.0 - u) * v
                            + h11 * u * v;
                        let wy = xform_shape_point(s, [lp[0], ly, lp[2]])[1];
                        if wy > ground_y[cell_idx] {
                            ground_y[cell_idx] = wy;
                            flags[cell_idx] |= CELL_HAS_GROUND;
                        }
                    }
                }
            }
        }

        // 2. If no HeightField exists, rasterize static ground meshes / boxes into ground_y.
        if hf_indices.is_empty() {
            for s in &snap.shapes {
                if s.info.dynamic || !shape_bounds_valid(s.lo, s.hi) {
                    continue;
                }
                match &s.geom {
                    GeomSnap::Mesh(m_idx) => {
                        if let Some(tris) = snap.meshes.get(*m_idx) {
                            for tri in tris {
                                let v0 = xform_shape_point(s, tri[0]);
                                let v1 = xform_shape_point(s, tri[1]);
                                let v2 = xform_shape_point(s, tri[2]);
                                let e1 = [v1[0] - v0[0], v1[1] - v0[1], v1[2] - v0[2]];
                                let e2 = [v2[0] - v0[0], v2[1] - v0[1], v2[2] - v0[2]];
                                let ny = e1[2] * e2[0] - e1[0] * e2[2];
                                let n_len = ((e1[1] * e2[2] - e1[2] * e2[1]).powi(2)
                                    + ny * ny
                                    + (e1[0] * e2[1] - e1[1] * e2[0]).powi(2))
                                .sqrt();
                                if n_len < 1e-6 || (ny.abs() / n_len) < 0.35 {
                                    continue;
                                }
                                let t_lo_x = v0[0].min(v1[0]).min(v2[0]);
                                let t_hi_x = v0[0].max(v1[0]).max(v2[0]);
                                let t_lo_z = v0[2].min(v1[2]).min(v2[2]);
                                let t_hi_z = v0[2].max(v1[2]).max(v2[2]);
                                let ix0 = (((t_lo_x - lo_x) / cell_m).floor() as isize).max(0) as usize;
                                let ix1 = (((t_hi_x - lo_x) / cell_m).ceil() as usize).min(nx - 1);
                                let iz0 = (((t_lo_z - lo_z) / cell_m).floor() as isize).max(0) as usize;
                                let iz1 = (((t_hi_z - lo_z) / cell_m).ceil() as usize).min(nz - 1);
                                let denom = (v1[2] - v2[2]) * (v0[0] - v2[0]) + (v2[0] - v1[0]) * (v0[2] - v2[2]);
                                if denom.abs() < 1e-6 {
                                    continue;
                                }
                                for ix in ix0..=ix1 {
                                    let px = lo_x + ix as f32 * cell_m;
                                    for iz in iz0..=iz1 {
                                        let pz = lo_z + iz as f32 * cell_m;
                                        let w0 = ((v1[2] - v2[2]) * (px - v2[0]) + (v2[0] - v1[0]) * (pz - v2[2])) / denom;
                                        let w1 = ((v2[2] - v0[2]) * (px - v2[0]) + (v0[0] - v2[0]) * (pz - v2[2])) / denom;
                                        let w2 = 1.0 - w0 - w1;
                                        if w0 >= -1e-3 && w1 >= -1e-3 && w2 >= -1e-3 {
                                            let y = w0 * v0[1] + w1 * v1[1] + w2 * v2[1];
                                            let c_idx = ix * nz + iz;
                                            if y > ground_y[c_idx] {
                                                ground_y[c_idx] = y;
                                                flags[c_idx] |= CELL_HAS_GROUND;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    _ => {
                        if (s.hi[0] - s.lo[0]).max(s.hi[2] - s.lo[2]) >= cell_m * 1.5
                            && (s.hi[1] - s.lo[1]) <= 6.0
                        {
                            let ix0 = (((s.lo[0] - lo_x) / cell_m).floor() as isize).max(0) as usize;
                            let ix1 = (((s.hi[0] - lo_x) / cell_m).ceil() as usize).min(nx - 1);
                            let iz0 = (((s.lo[2] - lo_z) / cell_m).floor() as isize).max(0) as usize;
                            let iz1 = (((s.hi[2] - lo_z) / cell_m).ceil() as usize).min(nz - 1);
                            for ix in ix0..=ix1 {
                                for iz in iz0..=iz1 {
                                    let c_idx = ix * nz + iz;
                                    if s.hi[1] > ground_y[c_idx] {
                                        ground_y[c_idx] = s.hi[1];
                                        flags[c_idx] |= CELL_HAS_GROUND;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Fill any missing/raw-hole ground heights from valid neighbors (fallback 0.0).
        let first_valid = ground_y.iter().copied().find(|y| y.is_finite()).unwrap_or(0.0);
        for _pass in 0..4 {
            let mut any_unfilled = false;
            let prev = ground_y.clone();
            for ix in 0..nx {
                for iz in 0..nz {
                    let idx = ix * nz + iz;
                    if prev[idx].is_finite() {
                        continue;
                    }
                    let mut sum = 0.0f32;
                    let mut cnt = 0usize;
                    for (dx, dz) in [(-1isize, 0isize), (1, 0), (0, -1), (0, 1)] {
                        let nix = ix as isize + dx;
                        let niz = iz as isize + dz;
                        if nix >= 0 && nix < nx as isize && niz >= 0 && niz < nz as isize {
                            let ny = prev[nix as usize * nz + niz as usize];
                            if ny.is_finite() {
                                sum += ny;
                                cnt += 1;
                            }
                        }
                    }
                    if cnt > 0 {
                        ground_y[idx] = sum / cnt as f32;
                    } else {
                        any_unfilled = true;
                    }
                }
            }
            if !any_unfilled {
                break;
            }
        }
        for y in &mut ground_y {
            if !y.is_finite() {
                *y = first_valid;
            }
        }

        // 3. Populate tall cliff/tower obstacle top mask (ignoring subterranean cave roofs flush with surface).
        let mut obstacle_top_y = ground_y.clone();
        let lateral_pad = 6.0f32;
        for s in &snap.shapes {
            if s.info.dynamic || matches!(s.geom, GeomSnap::Height { .. }) || !shape_bounds_valid(s.lo, s.hi) {
                continue;
            }
            let ix0 = (((s.lo[0] - lateral_pad - lo_x) / cell_m).floor() as isize).max(0) as usize;
            let ix1 = (((s.hi[0] + lateral_pad - lo_x) / cell_m).ceil() as usize).min(nx - 1);
            let iz0 = (((s.lo[2] - lateral_pad - lo_z) / cell_m).floor() as isize).max(0) as usize;
            let iz1 = (((s.hi[2] + lateral_pad - lo_z) / cell_m).ceil() as usize).min(nz - 1);
            for ix in ix0..=ix1 {
                for iz in iz0..=iz1 {
                    let c_idx = ix * nz + iz;
                    if s.hi[1] > ground_y[c_idx] + 3.0 {
                        obstacle_top_y[c_idx] = obstacle_top_y[c_idx].max(s.hi[1]);
                        flags[c_idx] |= CELL_TALL_OBSTACLE;
                    }
                }
            }
        }

        // 4. Compute terrain slope (degrees) and deep-water hazard flags.
        let mut slope_deg = vec![0.0f32; total];
        for ix in 0..nx {
            for iz in 0..nz {
                let idx = ix * nz + iz;
                if let Some(wy) = cfg.water_level_y {
                    if wy - ground_y[idx] >= cfg.min_water_hazard_depth_m {
                        flags[idx] |= CELL_DEEP_WATER;
                    }
                }
                let xm = ix.saturating_sub(1);
                let xp = (ix + 1).min(nx - 1);
                let zm = iz.saturating_sub(1);
                let zp = (iz + 1).min(nz - 1);
                let dx_m = ((xp - xm).max(1) as f32) * cell_m;
                let dz_m = ((zp - zm).max(1) as f32) * cell_m;
                let gx = (ground_y[xp * nz + iz] - ground_y[xm * nz + iz]) / dx_m;
                let gz = (ground_y[ix * nz + zp] - ground_y[ix * nz + zm]) / dz_m;
                slope_deg[idx] = gx.hypot(gz).atan().to_degrees();
            }
        }

        Some(Self {
            origin_xz: [lo_x, lo_z],
            cell_m,
            nx,
            nz,
            ground_y,
            obstacle_top_y,
            slope_deg,
            flags,
            water_level_y: cfg.water_level_y,
        })
    }

    #[inline]
    fn idx(&self, ix: usize, iz: usize) -> usize {
        ix * self.nz + iz
    }

    #[inline]
    fn cell_world_xz(&self, ix: usize, iz: usize) -> [f32; 2] {
        [
            self.origin_xz[0] + ix as f32 * self.cell_m,
            self.origin_xz[1] + iz as f32 * self.cell_m,
        ]
    }

    #[inline]
    fn clamp_cell(&self, x: f32, z: f32) -> (usize, usize) {
        let ix = ((x - self.origin_xz[0]) / self.cell_m)
            .round()
            .clamp(0.0, (self.nx - 1) as f32) as usize;
        let iz = ((z - self.origin_xz[1]) / self.cell_m)
            .round()
            .clamp(0.0, (self.nz - 1) as f32) as usize;
        (ix, iz)
    }

    fn bilinear(&self, field: &[f32], x: f32, z: f32) -> f32 {
        let fx = ((x - self.origin_xz[0]) / self.cell_m).clamp(0.0, (self.nx - 1) as f32);
        let fz = ((z - self.origin_xz[1]) / self.cell_m).clamp(0.0, (self.nz - 1) as f32);
        let x0 = (fx.floor() as usize).min(self.nx - 1);
        let z0 = (fz.floor() as usize).min(self.nz - 1);
        let x1 = (x0 + 1).min(self.nx - 1);
        let z1 = (z0 + 1).min(self.nz - 1);
        let ux = fx - x0 as f32;
        let uz = fz - z0 as f32;
        field[self.idx(x0, z0)] * (1.0 - ux) * (1.0 - uz)
            + field[self.idx(x1, z0)] * ux * (1.0 - uz)
            + field[self.idx(x0, z1)] * (1.0 - ux) * uz
            + field[self.idx(x1, z1)] * ux * uz
    }

    pub fn origin_xz(&self) -> [f32; 2] {
        self.origin_xz
    }

    pub fn cell_m(&self) -> f32 {
        self.cell_m
    }

    pub fn dims(&self) -> (usize, usize) {
        (self.nx, self.nz)
    }

    pub fn bounds_xz(&self) -> ([f32; 2], [f32; 2]) {
        (
            self.origin_xz,
            [
                self.origin_xz[0] + (self.nx - 1) as f32 * self.cell_m,
                self.origin_xz[1] + (self.nz - 1) as f32 * self.cell_m,
            ],
        )
    }

    pub fn sample_ground_y(&self, x: f32, z: f32) -> f32 {
        self.bilinear(&self.ground_y, x, z)
    }

    pub fn sample_ceiling_top_y(&self, x: f32, z: f32) -> f32 {
        let fx = ((x - self.origin_xz[0]) / self.cell_m).clamp(0.0, (self.nx - 1) as f32);
        let fz = ((z - self.origin_xz[1]) / self.cell_m).clamp(0.0, (self.nz - 1) as f32);
        let x0 = (fx.floor() as usize).min(self.nx - 1);
        let z0 = (fz.floor() as usize).min(self.nz - 1);
        let x1 = (x0 + 1).min(self.nx - 1);
        let z1 = (z0 + 1).min(self.nz - 1);
        // Conservative max over neighboring obstacle cells so chord smoothing never clips cliff edges.
        let obs_max = self.obstacle_top_y[self.idx(x0, z0)]
            .max(self.obstacle_top_y[self.idx(x1, z0)])
            .max(self.obstacle_top_y[self.idx(x0, z1)])
            .max(self.obstacle_top_y[self.idx(x1, z1)]);
        if self.is_cliff_or_obstacle(x, z) {
            obs_max
        } else {
            self.sample_ground_y(x, z)
        }
    }

    pub fn sample_slope_deg(&self, x: f32, z: f32) -> f32 {
        self.bilinear(&self.slope_deg, x, z)
    }

    pub fn is_deep_water(&self, x: f32, z: f32) -> bool {
        let (ix, iz) = self.clamp_cell(x, z);
        if (self.flags[self.idx(ix, iz)] & CELL_DEEP_WATER) != 0 {
            return true;
        }
        if let Some(wy) = self.water_level_y {
            return wy - self.sample_ground_y(x, z) >= 1.8;
        }
        false
    }

    pub fn is_cliff_or_obstacle(&self, x: f32, z: f32) -> bool {
        let (ix, iz) = self.clamp_cell(x, z);
        (self.flags[self.idx(ix, iz)] & CELL_TALL_OBSTACLE) != 0
    }

    pub fn has_heightfield_hole(&self, x: f32, z: f32) -> bool {
        let (ix, iz) = self.clamp_cell(x, z);
        (self.flags[self.idx(ix, iz)] & CELL_HOLE) != 0
    }

    pub fn water_level_y(&self) -> Option<f32> {
        self.water_level_y
    }
}

/// Piecewise-linear 3D sky corridor (`18..35 m` AGL) for `Archwing` / `Titania` / `VoidSling`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SkyCorridor {
    pub waypoints: Vec<[f32; 3]>,
    pub total_length_m: f32,
    pub min_agl_m: f32,
    pub max_agl_m: f32,
    pub compute_us: u64,
}

impl SkyCorridor {
    pub fn lookahead_target(&self, pos: [f32; 3], lookahead_m: f32) -> [f32; 3] {
        lookahead_along_polyline(&self.waypoints, pos, lookahead_m)
    }
}

/// Slope-bounded (`<= 42 deg`) surface route avoiding deep water and cliffs for `K-Drive` / `Volt` / `Gauss` / `Parkour`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GroundTrack {
    pub waypoints: Vec<[f32; 3]>,
    pub total_length_m: f32,
    pub max_grade_deg: f32,
    pub compute_us: u64,
}

impl GroundTrack {
    pub fn lookahead_target(&self, pos: [f32; 3], lookahead_m: f32) -> [f32; 3] {
        lookahead_along_polyline(&self.waypoints, pos, lookahead_m)
    }
}

fn lookahead_along_polyline(pts: &[[f32; 3]], pos: [f32; 3], lookahead_m: f32) -> [f32; 3] {
    if pts.is_empty() {
        return pos;
    }
    if pts.len() == 1 {
        return pts[0];
    }
    let mut best_seg = 0usize;
    let mut best_t = 0.0f32;
    let mut best_d2 = f32::MAX;
    for (i, w) in pts.windows(2).enumerate() {
        let ab = [w[1][0] - w[0][0], w[1][1] - w[0][1], w[1][2] - w[0][2]];
        let l2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
        let t = if l2 > 1e-6 {
            (((pos[0] - w[0][0]) * ab[0] + (pos[1] - w[0][1]) * ab[1] + (pos[2] - w[0][2]) * ab[2]) / l2)
                .clamp(0.0, 1.0)
        } else {
            0.0
        };
        let proj = [w[0][0] + ab[0] * t, w[0][1] + ab[1] * t, w[0][2] + ab[2] * t];
        let d2 = (pos[0] - proj[0]).powi(2) + (pos[1] - proj[1]).powi(2) + (pos[2] - proj[2]).powi(2);
        if d2 < best_d2 {
            best_d2 = d2;
            best_seg = i;
            best_t = t;
        }
    }
    let mut rem = lookahead_m.max(1.0);
    for (i, w) in pts[best_seg..].windows(2).enumerate() {
        let start_t = if i == 0 { best_t } else { 0.0 };
        let cur = [
            w[0][0] + (w[1][0] - w[0][0]) * start_t,
            w[0][1] + (w[1][1] - w[0][1]) * start_t,
            w[0][2] + (w[1][2] - w[0][2]) * start_t,
        ];
        let seg_rem = d3(cur, w[1]);
        if seg_rem >= rem && seg_rem > 1e-4 {
            let f = rem / seg_rem;
            return [
                cur[0] + (w[1][0] - cur[0]) * f,
                cur[1] + (w[1][1] - cur[1]) * f,
                cur[2] + (w[1][2] - cur[2]) * f,
            ];
        }
        rem -= seg_rem;
    }
    *pts.last().unwrap()
}

/// Macro locomotion class on open landscapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LandscapeLocomotion {
    SkyFlight,
    SurfaceTrack,
}

impl LandscapeLocomotion {
    pub fn from_capabilities(cap: &CapabilitySnapshot) -> Self {
        if matches!(cap.vehicle, VehicleKind::Archwing | VehicleKind::Operator)
            || (!cap.carrying_item && cap.archwing_gear_ready)
            || matches!(cap.frame, FrameKind::Titania | FrameKind::Wukong | FrameKind::Zephyr)
        {
            Self::SkyFlight
        } else {
            Self::SurfaceTrack
        }
    }
}

/// Macro landscape route variant returned by `TerrainSkyRouter`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum MacroLandscapeRoute {
    Sky(SkyCorridor),
    Ground(GroundTrack),
}

#[derive(Clone, Copy)]
struct AStarNode {
    f_score: f32,
    idx: u32,
}

impl PartialEq for AStarNode {
    fn eq(&self, other: &Self) -> bool {
        self.f_score.to_bits() == other.f_score.to_bits() && self.idx == other.idx
    }
}
impl Eq for AStarNode {}
impl PartialOrd for AStarNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for AStarNode {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .f_score
            .total_cmp(&self.f_score)
            .then_with(|| self.idx.cmp(&other.idx))
    }
}

const NEIGHBORS_8: [(isize, isize, f32); 8] = [
    (1, 0, 1.0),
    (-1, 0, 1.0),
    (0, 1, 1.0),
    (0, -1, 1.0),
    (1, 1, std::f32::consts::SQRT_2),
    (1, -1, std::f32::consts::SQRT_2),
    (-1, 1, std::f32::consts::SQRT_2),
    (-1, -1, std::f32::consts::SQRT_2),
];

/// Macro 2.5D/sparse-3D router over `HeightMapGrid`.
#[derive(Clone, Debug)]
pub struct TerrainSkyRouter {
    grid: HeightMapGrid,
    cfg: LandscapeConfig,
}

impl TerrainSkyRouter {
    pub fn new(grid: HeightMapGrid, cfg: LandscapeConfig) -> Self {
        Self { grid, cfg }
    }

    pub fn from_geometry(geom: &Geometry, cfg: LandscapeConfig) -> Option<Self> {
        HeightMapGrid::build(geom, &cfg).map(|grid| Self { grid, cfg })
    }

    pub fn grid(&self) -> &HeightMapGrid {
        &self.grid
    }

    pub fn config(&self) -> &LandscapeConfig {
        &self.cfg
    }

    /// True when `start -> goal` exceeds `min_sky_span_m` (`> 65 m`) and overhead sky at `start` is open.
    pub fn should_use_sky_corridor(&self, geom: &Geometry, start: [f32; 3], goal: [f32; 3]) -> bool {
        if d3(start, goal) <= self.cfg.min_sky_span_m {
            return false;
        }
        overhead_ceiling_clearance(geom, start).map_or(true, |clr| clr >= 12.0)
    }

    /// Resolves subterranean objectives (`dy < -10 m` or blocked from overhead sky) to their nearest
    /// open-sky cave mouth approach point so landscape routes never plunge through solid rock roofs.
    fn resolve_surface_endpoint(&self, geom: Option<&Geometry>, start: [f32; 3], goal: [f32; 3]) -> ([f32; 3], bool) {
        let g_surface = self.grid.sample_ground_y(goal[0], goal[2]);
        let sky_probe = [goal[0], g_surface + self.cfg.cruise_agl_m, goal[2]];
        let underground = goal[1] < g_surface - 10.0
            || geom.is_some_and(|g| g.blocked(sky_probe, [goal[0], goal[1] + 1.5, goal[2]]));
        if !underground {
            return (goal, false);
        }

        let (gx, gz) = self.grid.clamp_cell(goal[0], goal[2]);
        let rad = ((280.0 / self.grid.cell_m).ceil() as isize).max(4);
        let ix0 = (gx as isize - rad).max(0) as usize;
        let ix1 = (gx as isize + rad).min(self.grid.nx as isize - 1) as usize;
        let iz0 = (gz as isize - rad).max(0) as usize;
        let iz1 = (gz as isize + rad).min(self.grid.nz as isize - 1) as usize;

        // Locate open-sky cells adjacent to a cave hole that have unobstructed 3D entry LOS
        // under the cave mouth lintel (rejecting buried cave side/back walls).
        let mut best: Option<(f32, [f32; 3])> = None;
        let mut best_fallback: Option<(f32, [f32; 3])> = None;
        for ix in ix0..=ix1 {
            for iz in iz0..=iz1 {
                let mut hole_dirs: Vec<[f32; 2]> = Vec::new();
                for dx in -1isize..=1 {
                    for dz in -1isize..=1 {
                        if dx == 0 && dz == 0 {
                            continue;
                        }
                        let nix = ix as isize + dx;
                        let niz = iz as isize + dz;
                        if nix >= 0
                            && nix < self.grid.nx as isize
                            && niz >= 0
                            && niz < self.grid.nz as isize
                            && (self.grid.flags[self.grid.idx(nix as usize, niz as usize)] & CELL_HOLE) != 0
                        {
                            let len = ((dx * dx + dz * dz) as f32).sqrt();
                            hole_dirs.push([dx as f32 / len, dz as f32 / len]);
                        }
                    }
                }
                if hole_dirs.is_empty() {
                    continue;
                }
                let [wx, wz] = self.grid.cell_world_xz(ix, iz);
                if self.grid.is_deep_water(wx, wz) || self.grid.is_cliff_or_obstacle(wx, wz) {
                    continue;
                }
                let surf_y = self.grid.ground_y[self.grid.idx(ix, iz)];
                let outside_pt = [wx, surf_y + 1.8, wz];
                let clear_sky = geom.map_or(true, |g| {
                    overhead_ceiling_clearance(g, [wx, surf_y + 0.5, wz]).map_or(true, |c| c >= 18.0)
                        && !g.blocked([wx, surf_y + self.cfg.cruise_agl_m, wz], outside_pt)
                });
                if !clear_sky {
                    continue;
                }
                let dist_goal = (wx - goal[0]).hypot(wz - goal[2]);
                let dist_start = (wx - start[0]).hypot(wz - start[2]);
                let score = dist_goal + 0.08 * dist_start;
                if best_fallback.map_or(true, |(bs, _)| score < bs) {
                    best_fallback = Some((score, outside_pt));
                }

                let has_mouth_los = geom.map_or(true, |g| {
                    hole_dirs.iter().any(|&[dx, dz]| {
                        for reach in [self.grid.cell_m * 1.25, self.grid.cell_m * 2.0] {
                            let mx = wx + dx * reach;
                            let mz = wz + dz * reach;
                            for probe_drop in [4.5f32, 9.0, 14.0] {
                                let top_y = surf_y - probe_drop;
                                let bot_y = surf_y - 35.0;
                                if let Some(t) = g.raycast([mx, top_y, mz], [mx + 0.03, bot_y, mz]) {
                                    let fy = top_y + (bot_y - top_y) * t;
                                    let inside_pt = [mx, fy + 1.4, mz];
                                    if overhead_ceiling_clearance(g, [mx, fy + 0.4, mz])
                                        .is_some_and(|c| c < 14.0)
                                        && !g.blocked(outside_pt, inside_pt)
                                    {
                                        return true;
                                    }
                                }
                            }
                        }
                        false
                    })
                });
                if has_mouth_los && best.map_or(true, |(bs, _)| score < bs) {
                    best = Some((score, outside_pt));
                }
            }
        }
        match best.or(best_fallback) {
            Some((_, approach)) => (approach, true),
            None => ([goal[0], g_surface + 1.8, goal[2]], true),
        }
    }

    #[inline]
    fn sky_base_y(&self, idx: usize) -> f32 {
        let gy = self.grid.ground_y[idx];
        let wy = self.grid.water_level_y.unwrap_or(f32::NEG_INFINITY);
        gy.max(wy)
    }

    #[inline]
    fn is_tall_spire(&self, idx: usize) -> bool {
        (self.grid.flags[idx] & CELL_TALL_OBSTACLE) != 0
            && (self.grid.obstacle_top_y[idx] - self.grid.ground_y[idx]) > 20.0
    }

    #[inline]
    fn cell_sky_altitude(&self, idx: usize, cruise_agl: f32) -> f32 {
        let base = self.sky_base_y(idx);
        let top = if self.is_tall_spire(idx) {
            self.grid.obstacle_top_y[idx]
        } else {
            base
        };
        top + cruise_agl
    }

    fn sky_chord_valid(&self, geom: Option<&Geometry>, a: [f32; 3], b: [f32; 3]) -> bool {
        let horiz = dxz(a, b);
        let steps = ((horiz / (self.grid.cell_m * 0.5)).ceil() as usize).max(2);
        let wy = self.grid.water_level_y.unwrap_or(f32::NEG_INFINITY);
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let p = [
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
            ];
            let (ix, iz) = self.grid.clamp_cell(p[0], p[2]);
            let c_idx = self.grid.idx(ix, iz);
            if self.is_tall_spire(c_idx) && p[1] < self.grid.obstacle_top_y[c_idx] + self.cfg.min_sky_agl_m {
                return false;
            }
            let surf = self.grid.sample_ceiling_top_y(p[0], p[2]).max(wy);
            let agl = p[1] - surf;
            if agl < self.cfg.min_sky_agl_m || agl > self.cfg.max_sky_agl_m {
                return false;
            }
        }
        if let Some(g) = geom {
            if g.blocked(a, b) || g.blocked([a[0], a[1] - 2.5, a[2]], [b[0], b[1] - 2.5, b[2]]) {
                return false;
            }
        }
        true
    }

    /// Plans a piecewise-linear 3D `SkyCorridor` (`18..35 m` AGL) around cliffs and towers.
    pub fn plan_sky_corridor(
        &self,
        geom: Option<&Geometry>,
        start: [f32; 3],
        goal: [f32; 3],
    ) -> Option<SkyCorridor> {
        let t0 = Instant::now();
        let (eff_goal, _) = self.resolve_surface_endpoint(geom, start, goal);
        let cruise_agl = self
            .cfg
            .cruise_agl_m
            .clamp(self.cfg.min_sky_agl_m + 1.0, self.cfg.max_sky_agl_m - 1.0);

        let (sx, sz) = self.grid.clamp_cell(start[0], start[2]);
        let (gx, gz) = self.grid.clamp_cell(eff_goal[0], eff_goal[2]);
        let start_idx = self.grid.idx(sx, sz);
        let goal_idx = self.grid.idx(gx, gz);
        let total = self.grid.nx * self.grid.nz;

        let mut g_score = vec![f32::INFINITY; total];
        let mut parent = vec![u32::MAX; total];
        let mut heap = BinaryHeap::with_capacity(512);
        let [goal_wx, goal_wz] = self.grid.cell_world_xz(gx, gz);

        let heuristic = |ix: usize, iz: usize| -> f32 {
            let [wx, wz] = self.grid.cell_world_xz(ix, iz);
            1.08 * (wx - goal_wx).hypot(wz - goal_wz)
        };

        g_score[start_idx] = 0.0;
        heap.push(AStarNode {
            f_score: heuristic(sx, sz),
            idx: start_idx as u32,
        });

        let mut found = false;
        while let Some(AStarNode { f_score, idx }) = heap.pop() {
            let u = idx as usize;
            if u == goal_idx {
                found = true;
                break;
            }
            let gu = g_score[u];
            let ux = u / self.grid.nz;
            let uz = u % self.grid.nz;
            if f_score > gu + heuristic(ux, uz) + 1e-3 {
                continue;
            }
            let yu = self.cell_sky_altitude(u, cruise_agl);

            for &(dx, dz, step_k) in &NEIGHBORS_8 {
                let nix = ux as isize + dx;
                let niz = uz as isize + dz;
                if nix < 0 || nix >= self.grid.nx as isize || niz < 0 || niz >= self.grid.nz as isize {
                    continue;
                }
                let v = self.grid.idx(nix as usize, niz as usize);
                // Route around tall spires/towers unless start or goal lies directly inside that cell.
                if v != goal_idx && v != start_idx && self.is_tall_spire(v) {
                    continue;
                }
                let horiz = step_k * self.grid.cell_m;
                let yv = self.cell_sky_altitude(v, cruise_agl);
                let dy = (yv - yu).abs();
                let obs_bias = if (self.grid.flags[v] & CELL_TALL_OBSTACLE) != 0 {
                    3.0 * self.grid.cell_m
                } else {
                    0.0
                };
                let alt = gu + horiz + 2.4 * dy + obs_bias;
                if alt < g_score[v] {
                    g_score[v] = alt;
                    parent[v] = u as u32;
                    heap.push(AStarNode {
                        f_score: alt + heuristic(nix as usize, niz as usize),
                        idx: v as u32,
                    });
                }
            }
        }
        if !found {
            return None;
        }

        // Reconstruct raw 3D cruising path.
        let mut raw_cells = Vec::with_capacity(256);
        let mut cur = goal_idx;
        raw_cells.push(cur);
        while cur != start_idx {
            let p = parent[cur];
            if p == u32::MAX {
                return None;
            }
            cur = p as usize;
            raw_cells.push(cur);
        }
        raw_cells.reverse();

        let mut raw_pts: Vec<[f32; 3]> = raw_cells
            .iter()
            .map(|&idx| {
                let ix = idx / self.grid.nz;
                let iz = idx % self.grid.nz;
                let [wx, wz] = self.grid.cell_world_xz(ix, iz);
                [wx, self.cell_sky_altitude(idx, cruise_agl), wz]
            })
            .collect();
        // Snap exact XZ of first & last cruising anchors over start & eff_goal.
        let wy = self.grid.water_level_y.unwrap_or(f32::NEG_INFINITY);
        let start_surf = self.grid.sample_ground_y(start[0], start[2]).max(wy);
        let goal_surf = self.grid.sample_ground_y(eff_goal[0], eff_goal[2]).max(wy);
        if let Some(first) = raw_pts.first_mut() {
            *first = [start[0], start_surf + cruise_agl, start[2]];
        }
        if let Some(last) = raw_pts.last_mut() {
            *last = [eff_goal[0], goal_surf + cruise_agl, eff_goal[2]];
        }

        // Horizon binary-search 3D LOS string-pulling (O(K log N) instead of O(N^2)).
        let mut cruise_pts = Vec::with_capacity(32);
        cruise_pts.push(raw_pts[0]);
        let mut anchor_i = 0usize;
        let last_i = raw_pts.len() - 1;
        while anchor_i < last_i {
            let a = *cruise_pts.last().unwrap();
            if self.sky_chord_valid(geom, a, raw_pts[last_i]) {
                cruise_pts.push(raw_pts[last_i]);
                break;
            }
            let mut step = 1usize;
            while anchor_i + step < last_i && self.sky_chord_valid(geom, a, raw_pts[anchor_i + step]) {
                step *= 2;
            }
            let mut lo_i = anchor_i + (step / 2).max(1);
            let mut hi_i = (anchor_i + step).min(last_i);
            while lo_i + 1 < hi_i {
                let mid = (lo_i + hi_i) / 2;
                if self.sky_chord_valid(geom, a, raw_pts[mid]) {
                    lo_i = mid;
                } else {
                    hi_i = mid;
                }
            }
            let next_pt = raw_pts[lo_i];
            if let Some(g) = geom {
                if g.blocked(a, next_pt) {
                    let lift = [a[0], a[1].max(next_pt[1]) + 4.0, a[2]];
                    if !g.blocked(a, lift) && !g.blocked(lift, next_pt) {
                        cruise_pts.push(lift);
                    }
                }
            }
            cruise_pts.push(next_pt);
            anchor_i = lo_i;
        }

        // Measure cruising corridor AGL bounds across all cruising chords.
        let mut min_agl = f32::MAX;
        let mut max_agl = f32::MIN;
        for w in cruise_pts.windows(2) {
            let steps = ((dxz(w[0], w[1]) / 8.0).ceil() as usize).max(1);
            for s in 0..=steps {
                let t = s as f32 / steps as f32;
                let p = [
                    w[0][0] + (w[1][0] - w[0][0]) * t,
                    w[0][1] + (w[1][1] - w[0][1]) * t,
                    w[0][2] + (w[1][2] - w[0][2]) * t,
                ];
                let agl = p[1] - self.grid.sample_ground_y(p[0], p[2]).max(wy);
                min_agl = min_agl.min(agl);
                max_agl = max_agl.max(agl);
            }
        }
        if min_agl > max_agl {
            min_agl = cruise_agl;
            max_agl = cruise_agl;
        }

        // Prepend vertical launch from start & append vertical descent to eff_goal when clear.
        let mut waypoints = Vec::with_capacity(cruise_pts.len() + 2);
        let launch_pt = [start[0], start[1].max(start_surf + 1.5), start[2]];
        if d3(launch_pt, cruise_pts[0]) > 1.0 && geom.map_or(true, |g| !g.blocked(launch_pt, cruise_pts[0])) {
            waypoints.push(launch_pt);
        }
        waypoints.extend_from_slice(&cruise_pts);
        let land_pt = [eff_goal[0], eff_goal[1].max(goal_surf + 1.5), eff_goal[2]];
        let cruise_end = *waypoints.last().unwrap();
        if d3(cruise_end, land_pt) > 1.0 && geom.map_or(true, |g| !g.blocked(cruise_end, land_pt)) {
            waypoints.push(land_pt);
        }

        let total_length_m = waypoints.windows(2).map(|w| d3(w[0], w[1])).sum();
        Some(SkyCorridor {
            waypoints,
            total_length_m,
            min_agl_m: min_agl,
            max_agl_m: max_agl,
            compute_us: t0.elapsed().as_micros() as u64,
        })
    }

    fn ground_chord_valid(&self, geom: Option<&Geometry>, a: [f32; 3], b: [f32; 3], max_tan: f32) -> bool {
        let horiz = dxz(a, b);
        if horiz < 1e-3 {
            return true;
        }
        if (b[1] - a[1]).abs() / horiz > max_tan {
            return false;
        }
        let steps = ((horiz / (self.grid.cell_m * 0.5)).ceil() as usize).max(2);
        let mut prev = a;
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let x = a[0] + (b[0] - a[0]) * t;
            let z = a[2] + (b[2] - a[2]) * t;
            if self.grid.is_deep_water(x, z) || self.grid.is_cliff_or_obstacle(x, z) {
                return false;
            }
            let gy = self.grid.sample_ground_y(x, z) + 1.2;
            let cur = [x, gy, z];
            let sh = dxz(prev, cur).max(1e-3);
            if (cur[1] - prev[1]).abs() / sh > max_tan {
                return false;
            }
            // Keep chord close to actual ground contour so smoothing doesn't tunnel through hills.
            let line_y = a[1] + (b[1] - a[1]) * t;
            if (line_y - gy).abs() > 3.0 {
                return false;
            }
            prev = cur;
        }
        geom.map_or(true, |g| !g.blocked(a, b))
    }

    /// Plans a slope-penalized (`<= 42 deg`) surface `GroundTrack` avoiding deep water and cliffs.
    pub fn plan_ground_track(
        &self,
        geom: Option<&Geometry>,
        start: [f32; 3],
        goal: [f32; 3],
    ) -> Option<GroundTrack> {
        let t0 = Instant::now();
        let (eff_goal, _) = self.resolve_surface_endpoint(geom, start, goal);
        let max_tan = self.cfg.max_ground_slope_deg.to_radians().tan().max(0.1);

        let (sx, sz) = self.grid.clamp_cell(start[0], start[2]);
        let (gx, gz) = self.grid.clamp_cell(eff_goal[0], eff_goal[2]);
        let start_idx = self.grid.idx(sx, sz);
        let goal_idx = self.grid.idx(gx, gz);
        let total = self.grid.nx * self.grid.nz;

        let mut g_score = vec![f32::INFINITY; total];
        let mut parent = vec![u32::MAX; total];
        let mut heap = BinaryHeap::with_capacity(512);
        let [goal_wx, goal_wz] = self.grid.cell_world_xz(gx, gz);

        let heuristic = |ix: usize, iz: usize| -> f32 {
            let [wx, wz] = self.grid.cell_world_xz(ix, iz);
            1.05 * (wx - goal_wx).hypot(wz - goal_wz)
        };

        g_score[start_idx] = 0.0;
        heap.push(AStarNode {
            f_score: heuristic(sx, sz),
            idx: start_idx as u32,
        });

        let mut found = false;
        while let Some(AStarNode { f_score, idx }) = heap.pop() {
            let u = idx as usize;
            if u == goal_idx {
                found = true;
                break;
            }
            let gu = g_score[u];
            let ux = u / self.grid.nz;
            let uz = u % self.grid.nz;
            if f_score > gu + heuristic(ux, uz) + 1e-3 {
                continue;
            }
            let yu = self.grid.ground_y[u];
            let [ux_w, uz_w] = self.grid.cell_world_xz(ux, uz);

            for &(dx, dz, step_k) in &NEIGHBORS_8 {
                let nix = ux as isize + dx;
                let niz = uz as isize + dz;
                if nix < 0 || nix >= self.grid.nx as isize || niz < 0 || niz >= self.grid.nz as isize {
                    continue;
                }
                let v = self.grid.idx(nix as usize, niz as usize);
                let fv = self.grid.flags[v];
                if v != goal_idx && ((fv & CELL_DEEP_WATER) != 0 || (fv & CELL_TALL_OBSTACLE) != 0) {
                    continue;
                }
                let horiz = step_k * self.grid.cell_m;
                let yv = self.grid.ground_y[v];
                let [vx_w, vz_w] = self.grid.cell_world_xz(nix as usize, niz as usize);
                let mid_y = self.grid.sample_ground_y(0.5 * (ux_w + vx_w), 0.5 * (uz_w + vz_w));
                let seg_tan = ((yv - yu).abs() / horiz)
                    .max((mid_y - yu).abs() / (0.5 * horiz))
                    .max((yv - mid_y).abs() / (0.5 * horiz));
                if seg_tan > max_tan {
                    continue;
                }
                let ratio = seg_tan / max_tan;
                let slope_pen = 1.0 + 2.2 * ratio * ratio;
                let alt = gu + horiz * slope_pen;
                if alt < g_score[v] {
                    g_score[v] = alt;
                    parent[v] = u as u32;
                    heap.push(AStarNode {
                        f_score: alt + heuristic(nix as usize, niz as usize),
                        idx: v as u32,
                    });
                }
            }
        }
        if !found {
            return None;
        }

        let mut raw_cells = Vec::with_capacity(256);
        let mut cur = goal_idx;
        raw_cells.push(cur);
        while cur != start_idx {
            let p = parent[cur];
            if p == u32::MAX {
                return None;
            }
            cur = p as usize;
            raw_cells.push(cur);
        }
        raw_cells.reverse();

        let raw_pts: Vec<[f32; 3]> = raw_cells
            .iter()
            .map(|&idx| {
                let ix = idx / self.grid.nz;
                let iz = idx % self.grid.nz;
                let [wx, wz] = self.grid.cell_world_xz(ix, iz);
                [wx, self.grid.ground_y[idx] + 1.2, wz]
            })
            .collect();

        let mut waypoints = Vec::with_capacity(64);
        waypoints.push(raw_pts[0]);
        let mut anchor_i = 0usize;
        let last_i = raw_pts.len() - 1;
        while anchor_i < last_i {
            let a = *waypoints.last().unwrap();
            let mut step = 1usize;
            while anchor_i + step < last_i
                && step < 32
                && self.ground_chord_valid(geom, a, raw_pts[anchor_i + step], max_tan)
            {
                step *= 2;
            }
            let mut best_i = anchor_i + 1;
            let hi_i = (anchor_i + step).min(last_i);
            for cand in ((anchor_i + 1)..=hi_i).rev() {
                if self.ground_chord_valid(geom, a, raw_pts[cand], max_tan) {
                    best_i = cand;
                    break;
                }
            }
            waypoints.push(raw_pts[best_i]);
            anchor_i = best_i;
        }

        let mut max_grade_deg = 0.0f32;
        for w in waypoints.windows(2) {
            let h = dxz(w[0], w[1]);
            if h > 1e-3 {
                let deg = ((w[1][1] - w[0][1]).abs() / h).atan().to_degrees();
                max_grade_deg = max_grade_deg.max(deg);
            }
        }
        let total_length_m = waypoints.windows(2).map(|w| d3(w[0], w[1])).sum();
        Some(GroundTrack {
            waypoints,
            total_length_m,
            max_grade_deg,
            compute_us: t0.elapsed().as_micros() as u64,
        })
    }

    pub fn plan_route(
        &self,
        geom: Option<&Geometry>,
        start: [f32; 3],
        goal: [f32; 3],
        mode: LandscapeLocomotion,
    ) -> Option<MacroLandscapeRoute> {
        match mode {
            LandscapeLocomotion::SkyFlight => self.plan_sky_corridor(geom, start, goal).map(MacroLandscapeRoute::Sky),
            LandscapeLocomotion::SurfaceTrack => {
                self.plan_ground_track(geom, start, goal).map(MacroLandscapeRoute::Ground)
            }
        }
    }
}

/// Samples overhead ceiling clearance above `pos` (`+1.0..+46.0 m`), requiring multi-probe agreement
/// so thin poles/branches do not masquerade as cave roofs.
fn overhead_ceiling_clearance(geom: &Geometry, pos: [f32; 3]) -> Option<f32> {
    let span = 45.0f32;
    let offsets = [[0.0f32, 0.0], [0.65, 0.0], [-0.65, 0.0]];
    let mut hits = [f32::MAX; 3];
    let mut cnt = 0usize;
    for [ox, oz] in offsets {
        let a = [pos[0] + ox, pos[1] + 1.0, pos[2] + oz];
        let b = [a[0] + 0.02, a[1] + span, a[2] + 0.02];
        if let Some(t) = geom.raycast(a, b) {
            hits[cnt] = t * span + 1.0;
            cnt += 1;
        }
    }
    if cnt >= 2 {
        hits[..cnt].sort_by(|a, b| a.total_cmp(b));
        Some(hits[0])
    } else {
        None
    }
}

fn nominal_surface_y(geom: &Geometry, grid: Option<&HeightMapGrid>, x: f32, z: f32, fallback_y: f32) -> f32 {
    if let Some(g) = grid {
        return g.sample_ground_y(x, z);
    }
    let a = [x, fallback_y + 250.0, z];
    let b = [x + 0.04, fallback_y - 80.0, z];
    geom.raycast(a, b)
        .map_or(fallback_y, |t| a[1] + (b[1] - a[1]) * t)
}

fn find_forward_cave_portal(
    geom: &Geometry,
    grid: Option<&HeightMapGrid>,
    player_pos: [f32; 3],
    goal_pos: Option<[f32; 3]>,
) -> Option<[f32; 3]> {
    let goal = goal_pos?;
    let horiz = dxz(player_pos, goal);
    if horiz < 1.0 {
        return None;
    }
    let goal_surface = nominal_surface_y(geom, grid, goal[0], goal[2], goal[1]);
    let goal_underground = goal[1] < goal_surface - 10.0
        || overhead_ceiling_clearance(geom, goal).is_some_and(|c| c < 12.0);
    if !goal_underground && horiz > 32.0 {
        return None;
    }

    let dir = [(goal[0] - player_pos[0]) / horiz, (goal[2] - player_pos[2]) / horiz];
    let player_eye = [player_pos[0], player_pos[1] + 1.2, player_pos[2]];
    let max_scan = horiz.min(28.0);

    // Cast forward sightlines at level and downward pitches from `player_eye`, stopping strictly
    // before any solid surface hit so probes never enter underground half-space.
    for tan_pitch in [0.0f32, -0.22, -0.45, -0.72] {
        let end = [
            player_eye[0] + dir[0] * max_scan,
            player_eye[1] + tan_pitch * max_scan,
            player_eye[2] + dir[1] * max_scan,
        ];
        let clear_t = geom.raycast(player_eye, end).map_or(1.0, |t| (t - 0.04).max(0.0));
        let usable_dist = max_scan * clear_t;
        let mut d = 3.0f32;
        while d <= usable_dist {
            let f = d / max_scan;
            let q = [
                player_eye[0] + (end[0] - player_eye[0]) * f,
                player_eye[1] + (end[1] - player_eye[1]) * f,
                player_eye[2] + (end[2] - player_eye[2]) * f,
            ];
            if overhead_ceiling_clearance(geom, [q[0], q[1] - 0.6, q[2]])
                .is_some_and(|c| (1.4..12.0).contains(&c))
            {
                let floor_y = geom
                    .raycast(q, [q[0] + 0.03, q[1] - 12.0, q[2]])
                    .map(|t| q[1] - 12.0 * t)
                    .unwrap_or(q[1] - 1.2);
                return Some([q[0], floor_y + 1.0, q[2]]);
            }
            d += 3.0;
        }
    }
    None
}

/// Active zone along the Open-World <-> Subterranean Cave transition boundary.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum LandscapeZone {
    OpenSky,
    CaveEntrance {
        portal_pos: [f32; 3],
        should_dismount_vehicle: bool,
    },
    SubterraneanIndoor,
}

/// Stateful detector with `>= 4.0 m` spatial & ceiling hysteresis for seamless cave transitions.
#[derive(Clone, Debug)]
pub struct CaveTransitionDetector {
    zone: LandscapeZone,
    hysteresis_m: f32,
    anchor_portal: Option<[f32; 3]>,
    low_ceiling_streak: u8,
}

impl Default for CaveTransitionDetector {
    fn default() -> Self {
        Self::new(5.0)
    }
}

impl CaveTransitionDetector {
    pub fn new(hysteresis_m: f32) -> Self {
        Self {
            zone: LandscapeZone::OpenSky,
            hysteresis_m: hysteresis_m.max(4.0),
            anchor_portal: None,
            low_ceiling_streak: 0,
        }
    }

    pub fn current_zone(&self) -> LandscapeZone {
        self.zone
    }

    pub fn hysteresis_m(&self) -> f32 {
        self.hysteresis_m
    }

    pub fn update(
        &mut self,
        geom: &Geometry,
        grid: Option<&HeightMapGrid>,
        player_pos: [f32; 3],
        goal_pos: Option<[f32; 3]>,
    ) -> LandscapeZone {
        let up_clr = overhead_ceiling_clearance(geom, player_pos);
        let surf_y = nominal_surface_y(geom, grid, player_pos[0], player_pos[2], player_pos[1]);
        let dy_surf = player_pos[1] - surf_y;
        let low_ceiling = up_clr.is_some_and(|c| c < 12.0);
        let deep_underground = dy_surf < -10.0;

        if low_ceiling || deep_underground {
            self.low_ceiling_streak = self.low_ceiling_streak.saturating_add(1);
        } else {
            self.low_ceiling_streak = 0;
        }

        match self.zone {
            LandscapeZone::OpenSky => {
                if deep_underground || (low_ceiling && self.low_ceiling_streak >= 2) {
                    let portal = self.anchor_portal.unwrap_or(player_pos);
                    self.anchor_portal = Some(portal);
                    self.zone = LandscapeZone::SubterraneanIndoor;
                } else if low_ceiling {
                    let portal = *self.anchor_portal.get_or_insert(player_pos);
                    self.zone = LandscapeZone::CaveEntrance {
                        portal_pos: portal,
                        should_dismount_vehicle: true,
                    };
                } else if let Some(portal) = find_forward_cave_portal(geom, grid, player_pos, goal_pos) {
                    self.anchor_portal = Some(portal);
                    self.zone = LandscapeZone::CaveEntrance {
                        portal_pos: portal,
                        should_dismount_vehicle: true,
                    };
                }
            }
            LandscapeZone::CaveEntrance { portal_pos, .. } => {
                if deep_underground
                    || (low_ceiling
                        && (self.low_ceiling_streak >= 2 || dxz(player_pos, portal_pos) >= self.hysteresis_m))
                {
                    self.zone = LandscapeZone::SubterraneanIndoor;
                } else {
                    let clear_sky = up_clr.map_or(true, |c| c >= 12.0 + self.hysteresis_m);
                    if clear_sky
                        && dy_surf > -10.0 + self.hysteresis_m
                        && dxz(player_pos, portal_pos) > 28.0 + self.hysteresis_m
                        && find_forward_cave_portal(geom, grid, player_pos, goal_pos).is_none()
                    {
                        self.anchor_portal = None;
                        self.zone = LandscapeZone::OpenSky;
                    }
                }
            }
            LandscapeZone::SubterraneanIndoor => {
                let clear_sky = up_clr.map_or(true, |c| c >= 12.0 + self.hysteresis_m);
                let above_subterranean_band = dy_surf > -10.0 + self.hysteresis_m;
                let past_portal_hysteresis = self
                    .anchor_portal
                    .map_or(true, |portal| dxz(player_pos, portal) >= self.hysteresis_m);
                if clear_sky
                    && above_subterranean_band
                    && past_portal_hysteresis
                    && find_forward_cave_portal(geom, grid, player_pos, goal_pos).is_none()
                {
                    self.anchor_portal = None;
                    self.low_ceiling_streak = 0;
                    self.zone = LandscapeZone::OpenSky;
                }
            }
        }
        self.zone
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    struct SyntheticLandscape {
        geom: Geometry,
        cfg: LandscapeConfig,
        cave_mouth_pos: [f32; 3],
        cave_objective_pos: [f32; 3],
    }

    /// Builds a synthetic `4000 m x 4000 m` open-world landscape (`[-2000..2000]` XZ) containing:
    /// - Central `140 m` mountain ridge along `x = 0` with steep cliffs (`> 47 deg`), a tall spire
    ///   tower (`y = 0..195 m`) at `(0, 0)`, and a gentler pass around `z = 650 m`.
    /// - Deep lake hazard (`y = -18 m` below `water_level_y = 0.0 m`) centered at `(-650, 150)`.
    /// - Eastern plateau (`y = 20 m` around `x = 1100..1500`) with a cave mouth at `[1148, 12, 200]`
    ///   leading down into an enclosed subterranean cave chamber `25 m` below terrain (`[1270, -5, 200]`).
    fn build_synthetic_4km_landscape() -> SyntheticLandscape {
        let rows = 251usize;
        let cols = 251usize;
        let step = 16.0f32; // (251 - 1) * 16 = 4000 m
        let origin = [-2000.0f32, 0.0, -2000.0];
        let mut heights = Vec::with_capacity(rows * cols);
        let mut holes = vec![0u8; rows * cols];

        for r in 0..rows {
            let x = origin[0] + r as f32 * step;
            for c in 0..cols {
                let z = origin[2] + c as f32 * step;

                // Gentle eastern plateau rising smoothly to y = 20 m for x > 500 m.
                let plateau = 20.0 * ((x - 500.0) / 350.0).clamp(0.0, 1.0);

                // Mountain ridge along x = 0: crest 140 m across central span, dipping to a 42 m pass near z = 650 m.
                let pass_dip = 1.0 - 0.70 * (-((z - 650.0) / 260.0).powi(2)).exp();
                let ridge_sigma = 110.0 + 140.0 * (-((z - 650.0) / 300.0).powi(2)).exp();
                let ridge = 140.0 * pass_dip * (-(x / ridge_sigma).powi(2)).exp();

                // Deep lake basin centered at (-650, 150), radius ~220 m, depth -18 m below water_level_y = 0.0.
                let lake_r2 = ((x + 650.0).powi(2) + (z - 150.0).powi(2)) / (220.0 * 220.0);
                let lake = if lake_r2 < 1.0 {
                    -18.0 * (1.0 - lake_r2).powi(2)
                } else {
                    0.0
                };

                let y = plateau + ridge + lake;
                heights.push(y);

                // Punch PxHeightField holes over the cave mouth & subterranean tunnel [1136..1312, 176..224]
                // so underground space is open beneath our rock ceiling boxes.
                if (1136.0..=1312.0).contains(&x) && (176.0..=224.0).contains(&z) {
                    holes[r * cols + c] = 1;
                }
            }
        }

        let mut builder = LandscapeGeometryBuilder::new();
        builder.add_heightfield(origin, rows, cols, step, step, heights, holes);

        // Tall static rock spire / cliff tower right on the central ridge crest (0, 0) up to y = 195 m.
        builder.add_static_box([-45.0, 0.0, -90.0], [45.0, 195.0, 90.0]);

        // Subterranean cave structure (physically open ramp from x = 1132, y = 20 down to x = 1176, y = -6):
        // - Mouth lintel ceiling at x = 1148..1176, y = 16.5..21.0 m (~7..11 m clearance < 12 m ceiling!)
        // - Main subterranean cave roof at x = 1176..1320, y = 4.0..21.5 m (~9 m clearance over y = -6 floor!)
        // - Side rock walls at z = 172..177 and z = 223..228, back wall at x = 1315..1322
        builder.add_static_box([1148.0, 16.5, 172.0], [1176.0, 21.0, 228.0]);
        builder.add_static_box([1176.0, 4.0, 172.0], [1320.0, 21.5, 228.0]);
        builder.add_static_box([1148.0, -8.0, 172.0], [1320.0, 21.0, 177.0]);
        builder.add_static_box([1148.0, -8.0, 223.0], [1320.0, 21.0, 228.0]);
        builder.add_static_box([1315.0, -8.0, 172.0], [1322.0, 21.0, 228.0]);
        builder.add_static_mesh(vec![
            [[1132.0, 20.0, 176.0], [1176.0, -6.0, 176.0], [1176.0, -6.0, 224.0]],
            [[1132.0, 20.0, 176.0], [1176.0, -6.0, 224.0], [1132.0, 20.0, 224.0]],
            [[1176.0, -6.0, 176.0], [1318.0, -6.0, 176.0], [1318.0, -6.0, 224.0]],
            [[1176.0, -6.0, 176.0], [1318.0, -6.0, 224.0], [1176.0, -6.0, 224.0]],
        ]);

        let cfg = LandscapeConfig {
            cell_m: 16.0,
            cruise_agl_m: 25.0,
            min_sky_agl_m: 18.0,
            max_sky_agl_m: 35.0,
            max_ground_slope_deg: 42.0,
            water_level_y: Some(0.0),
            min_water_hazard_depth_m: 1.8,
            min_sky_span_m: 65.0,
        };

        SyntheticLandscape {
            geom: builder.build(),
            cfg,
            cave_mouth_pos: [1148.0, 12.0, 200.0],
            cave_objective_pos: [1270.0, -5.0, 200.0],
        }
    }

    #[test]
    fn topology_classifier_distinguishes_heightfield_and_open_span_from_indoor_clusters() {
        let world = build_synthetic_4km_landscape();
        assert_eq!(detect_world_topology(&world.geom), WorldTopology::Landscape);

        // Open 320x320 m mesh terrain without HeightField and with clear overhead sky -> Landscape.
        let mut open_mesh = LandscapeGeometryBuilder::new();
        open_mesh.add_static_mesh(vec![
            [[-160.0, 0.0, -160.0], [160.0, 0.0, -160.0], [160.0, 0.0, 160.0]],
            [[-160.0, 0.0, -160.0], [160.0, 0.0, 160.0], [-160.0, 0.0, 160.0]],
        ]);
        assert_eq!(detect_world_topology(&open_mesh.build()), WorldTopology::Landscape);

        // Multi-room indoor ship corridor spanning 360 m made of 12 enclosed 30m rooms with ceilings -> Indoor.
        let mut indoor = LandscapeGeometryBuilder::new();
        let mut tiles = Vec::new();
        let id = [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ];
        for i in 0..12 {
            let x0 = i as f32 * 30.0;
            let x1 = x0 + 30.0;
            indoor.add_static_box([x0, -0.5, -12.0], [x1, 0.0, 12.0]);
            indoor.add_static_box([x0, 8.0, -12.0], [x1, 8.5, 12.0]);
            tiles.push(TilePlacement {
                tile_id: format!("room_{i}"),
                matrix: id,
                inv_matrix: id,
                world_lo: [x0, -0.5, -12.0],
                world_hi: [x1, 8.5, 12.0],
                verts_n: 8,
                edges_n: 8,
            });
        }
        let indoor_geom = indoor.build();
        assert_eq!(detect_world_topology(&indoor_geom), WorldTopology::Indoor);
        assert_eq!(detect_world_topology_with_tiles(&indoor_geom, &tiles), WorldTopology::Indoor);
    }

    #[test]
    fn terrain_sky_router_routes_3_2km_across_140m_ridge_and_avoids_cliffs_and_deep_lake() {
        let world = build_synthetic_4km_landscape();
        let router = TerrainSkyRouter::from_geometry(&world.geom, world.cfg)
            .expect("TerrainSkyRouter must build from 4x4 km landscape");

        let start = [-1600.0f32, 1.5, -200.0];
        let goal = [1600.0f32, 21.5, 200.0];
        let span_m = dxz(start, goal);
        assert!(span_m >= 3200.0, "expected >= 3.2 km horizontal span, got {span_m}");
        assert!(router.should_use_sky_corridor(&world.geom, start, goal));

        assert!(
            world.geom.blocked([start[0], 30.0, start[2]], [goal[0], 45.0, goal[2]]),
            "straight line across x=0 must be blocked by the 140 m ridge"
        );

        let t0 = Instant::now();
        let sky = router
            .plan_sky_corridor(Some(&world.geom), start, goal)
            .expect("SkyCorridor across 3.2 km ridge must succeed");
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let budget_ms = if cfg!(debug_assertions) { 25.0 } else { 8.0 };
        assert!(
            elapsed_ms < budget_ms,
            "3.2 km SkyCorridor exceeded budget: {elapsed_ms:.2} ms >= {budget_ms:.1} ms"
        );
        assert!(sky.waypoints.len() >= 3, "expected multi-segment sky corridor");
        assert!(sky.total_length_m >= span_m);
        assert!(
            sky.min_agl_m >= 18.0 - 0.5 && sky.max_agl_m <= 35.0 + 1.5,
            "cruising corridor AGL out of [18, 35] m band: min={} max={}",
            sky.min_agl_m,
            sky.max_agl_m
        );

        for (seg_idx, w) in sky.waypoints.windows(2).enumerate() {
            assert!(
                !world.geom.blocked(w[0], w[1]),
                "SkyCorridor segment {seg_idx} ({:?} -> {:?}) intersected terrain/cliff!",
                w[0],
                w[1]
            );
        }

        let ground = router
            .plan_ground_track(Some(&world.geom), start, goal)
            .expect("GroundTrack across pass must succeed");
        assert!(
            ground.max_grade_deg <= 42.5,
            "GroundTrack exceeded 42 deg slope limit: {}",
            ground.max_grade_deg
        );
        for w in ground.waypoints.windows(2) {
            let len = dxz(w[0], w[1]);
            let steps = ((len / 8.0).ceil() as usize).max(1);
            for s in 0..=steps {
                let t = s as f32 / steps as f32;
                let x = w[0][0] + (w[1][0] - w[0][0]) * t;
                let z = w[0][2] + (w[1][2] - w[0][2]) * t;
                assert!(
                    !router.grid().is_deep_water(x, z),
                    "GroundTrack entered deep lake hazard at ({x:.1}, {z:.1})"
                );
            }
        }
    }

    #[test]
    fn cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing() {
        let world = build_synthetic_4km_landscape();
        let router = TerrainSkyRouter::from_geometry(&world.geom, world.cfg).unwrap();
        let grid = router.grid();
        let obj = Some(world.cave_objective_pos);

        let sky_to_cave = router
            .plan_sky_corridor(Some(&world.geom), [-1600.0, 1.5, -200.0], world.cave_objective_pos)
            .expect("SkyCorridor to subterranean cave mouth must succeed");
        for (i, w) in sky_to_cave.waypoints.windows(2).enumerate() {
            assert!(
                !world.geom.blocked(w[0], w[1]),
                "SkyCorridor to cave segment {i} intersected rock: {:?} -> {:?}",
                w[0],
                w[1]
            );
        }
        let sky_end = *sky_to_cave.waypoints.last().unwrap();
        assert!(
            d3(sky_end, world.cave_mouth_pos) < 60.0,
            "SkyCorridor to underground objective should terminate near cave mouth {:?}, got {:?}",
            world.cave_mouth_pos,
            sky_end
        );

        let mut det = CaveTransitionDetector::default();
        assert!(det.hysteresis_m() >= 4.0);

        let z0 = det.update(&world.geom, Some(grid), [1050.0, 21.0, 200.0], obj);
        assert_eq!(z0, LandscapeZone::OpenSky);

        let z_approach = det.update(&world.geom, Some(grid), [1138.0, 17.5, 200.0], obj);
        match z_approach {
            LandscapeZone::CaveEntrance { portal_pos, should_dismount_vehicle } => {
                assert!(should_dismount_vehicle, "must signal Archwing/K-Drive dismount at cave entrance");
                assert!(
                    dxz(portal_pos, world.cave_mouth_pos) < 30.0,
                    "portal_pos {:?} should lie near cave mouth {:?}",
                    portal_pos,
                    world.cave_mouth_pos
                );
            }
            other => panic!("expected CaveEntrance on cave mouth approach, got {other:?}"),
        }

        let _ = det.update(&world.geom, Some(grid), [1162.0, 4.0, 200.0], obj);
        let z_inside = det.update(&world.geom, Some(grid), [1195.0, -5.0, 200.0], obj);
        assert_eq!(z_inside, LandscapeZone::SubterraneanIndoor);

        for &jitter_x in &[1154.0f32, 1151.5, 1153.5, 1150.5, 1155.0] {
            let z_jit = det.update(&world.geom, Some(grid), [jitter_x, 7.0, 200.0], obj);
            assert_eq!(
                z_jit,
                LandscapeZone::SubterraneanIndoor,
                "thrashing detected at x={jitter_x}: switched to {z_jit:?}"
            );
        }

        let z_exit = det.update(&world.geom, Some(grid), [1110.0, 21.0, 200.0], Some([900.0, 21.0, 200.0]));
        assert_eq!(z_exit, LandscapeZone::OpenSky);
    }
}

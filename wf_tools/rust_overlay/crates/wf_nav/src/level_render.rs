//! Shared level-geometry extraction, feature-edge analysis, clearance classification,
//! 2D/3D picking, and homogeneous clip-space projection (ADR-0011).

use crate::navmesh::NavSnap;
use crate::physx::{
    scale_apply, DynamicObstacle, DynamicShape, GeomSnap, Geometry, GeometrySnap, Iso, Kind,
    ShapeSnap,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub type V = [f32; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LayerKind {
    StaticCollision,
    SightGeometry,
    VisualStatic,
    HeightField,
    NavMesh,
    DynamicObstacle,
    ClearanceField,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FloorBand {
    Current,
    Upper,
    Lower,
}

pub fn floor_band(y: f32, ref_y: f32) -> FloorBand {
    let dy = y - ref_y;
    if dy.abs() <= 3.0 {
        FloorBand::Current
    } else if dy > 3.0 {
        FloorBand::Upper
    } else {
        FloorBand::Lower
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClearanceClass {
    Clip,
    Tight,
    Clear,
}

#[derive(Clone, Copy, Debug)]
pub struct FeatureEdge {
    pub a: V,
    pub b: V,
    pub layer: LayerKind,
    pub shape_idx: usize,
    pub y_min: f32,
    pub y_max: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct ShadedTri {
    pub a: V,
    pub b: V,
    pub c: V,
    pub normal: V,
    pub layer: LayerKind,
    pub shape_idx: usize,
    pub height_norm: Option<f32>,
}

#[derive(Clone, Copy, Debug)]
pub struct HeightCell {
    pub corners: [V; 4],
    pub h_norm: f32,
    pub y_avg: f32,
    pub shape_idx: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct NavContour {
    pub a: V,
    pub b: V,
    pub y_avg: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct ShapeMeta {
    pub idx: usize,
    pub layer: LayerKind,
    pub kind_name: &'static str,
    pub flags: u8,
    pub query0: u32,
    pub lo: V,
    pub hi: V,
}

#[derive(Clone, Debug, Default)]
pub struct LevelGeometry {
    pub edges: Vec<FeatureEdge>,
    pub tris: Vec<ShadedTri>,
    pub hf_cells: Vec<HeightCell>,
    pub nav_contours: Vec<NavContour>,
    pub nav_tris: Vec<[V; 3]>,
    pub shapes: Vec<ShapeMeta>,
}

#[inline]
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn mul(a: V, k: f32) -> V {
    [a[0] * k, a[1] * k, a[2] * k]
}

#[inline]
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn normalize(v: V) -> Option<V> {
    let l = dot(v, v).sqrt();
    (l > 1e-8).then(|| mul(v, 1.0 / l))
}

#[inline]
fn xform_point(pose: Iso, scale: Option<(V, [f32; 4])>, p: V) -> V {
    let sp = match scale {
        Some(sc) => scale_apply(sc, p),
        None => p,
    };
    pose.apply(sp)
}

#[inline]
fn quant_key(p: V) -> (i64, i64, i64) {
    (
        (p[0] * 1000.0).round() as i64,
        (p[1] * 1000.0).round() as i64,
        (p[2] * 1000.0).round() as i64,
    )
}

#[inline]
fn canon_edge_key(a: V, b: V) -> ((i64, i64, i64), (i64, i64, i64)) {
    let ka = quant_key(a);
    let kb = quant_key(b);
    if ka <= kb { (ka, kb) } else { (kb, ka) }
}

fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Sphere => "Sphere",
        Kind::Plane => "Plane",
        Kind::Capsule => "Capsule",
        Kind::Box => "Box",
        Kind::Convex => "Convex",
        Kind::Mesh => "TriMesh",
        Kind::HeightField => "HeightField",
    }
}

impl LevelGeometry {
    pub fn build(
        collision: Option<&GeometrySnap>,
        sight: Option<&GeometrySnap>,
        visual: Option<&GeometrySnap>,
        nav: Option<&NavSnap>,
        dynamics: &[DynamicObstacle],
    ) -> Self {
        let mut out = Self::default();
        if let Some(snap) = collision {
            out.append_snap(snap, LayerKind::StaticCollision);
        }
        if let Some(snap) = sight {
            out.append_snap(snap, LayerKind::SightGeometry);
        }
        if let Some(snap) = visual {
            out.append_snap(snap, LayerKind::VisualStatic);
        }
        if let Some(n) = nav {
            for &(a, b) in n.boundary_edges() {
                out.nav_contours.push(NavContour {
                    a,
                    b,
                    y_avg: 0.5 * (a[1] + b[1]),
                });
            }
            for (tri, _) in n.tri_vertices() {
                out.nav_tris.push(tri);
            }
        }
        for d in dynamics {
            out.append_dynamic(d);
        }
        out
    }

    fn push_edge(&mut self, a: V, b: V, layer: LayerKind, shape_idx: usize) {
        self.edges.push(FeatureEdge {
            a,
            b,
            layer,
            shape_idx,
            y_min: a[1].min(b[1]),
            y_max: a[1].max(b[1]),
        });
    }

    fn push_tri(&mut self, a: V, b: V, c: V, layer: LayerKind, shape_idx: usize, height_norm: Option<f32>) {
        if let Some(normal) = normalize(cross(sub(b, a), sub(c, a))) {
            self.tris.push(ShadedTri { a, b, c, normal, layer, shape_idx, height_norm });
        }
    }

    fn append_box_corners(&mut self, c: [V; 8], layer: LayerKind, shape_idx: usize) {
        const BOX_EDGES: [(usize, usize); 12] = [
            (0, 1), (1, 2), (2, 3), (3, 0),
            (4, 5), (5, 6), (6, 7), (7, 4),
            (0, 4), (1, 5), (2, 6), (3, 7),
        ];
        const BOX_FACES: [[usize; 3]; 12] = [
            [0, 3, 2], [0, 2, 1], // -Z
            [4, 5, 6], [4, 6, 7], // +Z
            [0, 1, 5], [0, 5, 4], // -Y
            [3, 7, 6], [3, 6, 2], // +Y
            [0, 4, 7], [0, 7, 3], // -X
            [1, 2, 6], [1, 6, 5], // +X
        ];
        for (i, j) in BOX_EDGES {
            self.push_edge(c[i], c[j], layer, shape_idx);
        }
        for [i, j, k] in BOX_FACES {
            self.push_tri(c[i], c[j], c[k], layer, shape_idx, None);
        }
    }

    fn append_obb(&mut self, h: V, pose: Iso, scale: Option<(V, [f32; 4])>, layer: LayerKind, shape_idx: usize) {
        let local = [
            [-h[0], -h[1], -h[2]], [h[0], -h[1], -h[2]], [h[0], h[1], -h[2]], [-h[0], h[1], -h[2]],
            [-h[0], -h[1],  h[2]], [h[0], -h[1],  h[2]], [h[0], h[1],  h[2]], [-h[0], h[1],  h[2]],
        ];
        let world = std::array::from_fn(|i| xform_point(pose, scale, local[i]));
        self.append_box_corners(world, layer, shape_idx);
    }

    fn append_aabb(&mut self, lo: V, hi: V, layer: LayerKind, shape_idx: usize) {
        let c = [
            [lo[0], lo[1], lo[2]], [hi[0], lo[1], lo[2]], [hi[0], hi[1], lo[2]], [lo[0], hi[1], lo[2]],
            [lo[0], lo[1], hi[2]], [hi[0], lo[1], hi[2]], [hi[0], hi[1], hi[2]], [lo[0], hi[1], hi[2]],
        ];
        self.append_box_corners(c, layer, shape_idx);
    }

    fn append_sphere(&mut self, radius: f32, pose: Iso, layer: LayerKind, shape_idx: usize) {
        const SEGS: usize = 12;
        const RINGS: usize = 6;
        let step = std::f32::consts::TAU / SEGS as f32;
        // 3 orthogonal great circles
        for plane in 0..3 {
            let ring: Vec<V> = (0..SEGS)
                .map(|i| {
                    let a = i as f32 * step;
                    let (ca, sa) = (a.cos() * radius, a.sin() * radius);
                    let lp = match plane {
                        0 => [ca, sa, 0.0],
                        1 => [ca, 0.0, sa],
                        _ => [0.0, ca, sa],
                    };
                    pose.apply(lp)
                })
                .collect();
            for i in 0..SEGS {
                self.push_edge(ring[i], ring[(i + 1) % SEGS], layer, shape_idx);
            }
        }
        // Low-poly UV sphere triangles
        for r in 0..RINGS {
            let phi0 = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * (r as f32 / RINGS as f32);
            let phi1 = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * ((r + 1) as f32 / RINGS as f32);
            let (cp0, sp0) = (phi0.cos() * radius, phi0.sin() * radius);
            let (cp1, sp1) = (phi1.cos() * radius, phi1.sin() * radius);
            for s in 0..SEGS {
                let th0 = s as f32 * step;
                let th1 = (s + 1) as f32 * step;
                let p00 = pose.apply([cp0 * th0.cos(), sp0, cp0 * th0.sin()]);
                let p10 = pose.apply([cp0 * th1.cos(), sp0, cp0 * th1.sin()]);
                let p01 = pose.apply([cp1 * th0.cos(), sp1, cp1 * th0.sin()]);
                let p11 = pose.apply([cp1 * th1.cos(), sp1, cp1 * th1.sin()]);
                if r > 0 {
                    self.push_tri(p00, p10, p11, layer, shape_idx, None);
                }
                if r + 1 < RINGS {
                    self.push_tri(p00, p11, p01, layer, shape_idx, None);
                }
            }
        }
    }

    fn append_capsule(&mut self, radius: f32, half: f32, pose: Iso, layer: LayerKind, shape_idx: usize) {
        const SEGS: usize = 12;
        let step = std::f32::consts::TAU / SEGS as f32;
        // PhysX capsule axis is local X in [-half, +half].
        let ring_l: Vec<V> = (0..SEGS)
            .map(|i| {
                let a = i as f32 * step;
                pose.apply([-half, radius * a.cos(), radius * a.sin()])
            })
            .collect();
        let ring_r: Vec<V> = (0..SEGS)
            .map(|i| {
                let a = i as f32 * step;
                pose.apply([half, radius * a.cos(), radius * a.sin()])
            })
            .collect();
        for i in 0..SEGS {
            let j = (i + 1) % SEGS;
            self.push_edge(ring_l[i], ring_l[j], layer, shape_idx);
            self.push_edge(ring_r[i], ring_r[j], layer, shape_idx);
            self.push_tri(ring_l[i], ring_r[i], ring_r[j], layer, shape_idx, None);
            self.push_tri(ring_l[i], ring_r[j], ring_l[j], layer, shape_idx, None);
        }
        // 4 longitudinal ribs
        for q in 0..4 {
            let idx = q * (SEGS / 4);
            self.push_edge(ring_l[idx], ring_r[idx], layer, shape_idx);
        }
        // Hemisphere caps (2 meridian wireframe arcs + low-poly cap tris)
        let cap_mid_l: Vec<V> = (0..SEGS)
            .map(|i| {
                let a = i as f32 * step;
                let r_mid = radius * 0.70710677;
                pose.apply([-half - r_mid, r_mid * a.cos(), r_mid * a.sin()])
            })
            .collect();
        let cap_mid_r: Vec<V> = (0..SEGS)
            .map(|i| {
                let a = i as f32 * step;
                let r_mid = radius * 0.70710677;
                pose.apply([half + r_mid, r_mid * a.cos(), r_mid * a.sin()])
            })
            .collect();
        let tip_l = pose.apply([-half - radius, 0.0, 0.0]);
        let tip_r = pose.apply([half + radius, 0.0, 0.0]);
        for i in 0..SEGS {
            let j = (i + 1) % SEGS;
            self.push_tri(ring_l[i], ring_l[j], cap_mid_l[j], layer, shape_idx, None);
            self.push_tri(ring_l[i], cap_mid_l[j], cap_mid_l[i], layer, shape_idx, None);
            self.push_tri(cap_mid_l[i], cap_mid_l[j], tip_l, layer, shape_idx, None);
            self.push_tri(ring_r[i], cap_mid_r[i], cap_mid_r[j], layer, shape_idx, None);
            self.push_tri(ring_r[i], cap_mid_r[j], ring_r[j], layer, shape_idx, None);
            self.push_tri(cap_mid_r[i], tip_r, cap_mid_r[j], layer, shape_idx, None);
        }
        for q in 0..4 {
            let idx = q * (SEGS / 4);
            self.push_edge(ring_l[idx], cap_mid_l[idx], layer, shape_idx);
            self.push_edge(cap_mid_l[idx], tip_l, layer, shape_idx);
            self.push_edge(ring_r[idx], cap_mid_r[idx], layer, shape_idx);
            self.push_edge(cap_mid_r[idx], tip_r, layer, shape_idx);
        }
    }

    fn append_convex(
        &mut self,
        verts: &[V],
        faces: &[Vec<u8>],
        pose: Iso,
        scale: Option<(V, [f32; 4])>,
        fallback_lo: V,
        fallback_hi: V,
        layer: LayerKind,
        shape_idx: usize,
    ) {
        if verts.is_empty() || faces.is_empty() {
            self.append_aabb(fallback_lo, fallback_hi, layer, shape_idx);
            return;
        }
        let wv: Vec<V> = verts.iter().map(|&v| xform_point(pose, scale, v)).collect();
        let mut seen_edges: HashSet<(u8, u8)> = HashSet::new();
        for face in faces {
            if face.len() < 3 {
                continue;
            }
            for k in 0..face.len() {
                let u = face[k];
                let v = face[(k + 1) % face.len()];
                if (u as usize) < wv.len() && (v as usize) < wv.len() {
                    let key = if u <= v { (u, v) } else { (v, u) };
                    if seen_edges.insert(key) {
                        self.push_edge(wv[u as usize], wv[v as usize], layer, shape_idx);
                    }
                }
            }
            let i0 = face[0] as usize;
            if i0 >= wv.len() {
                continue;
            }
            for k in 1..face.len() - 1 {
                let i1 = face[k] as usize;
                let i2 = face[k + 1] as usize;
                if i1 < wv.len() && i2 < wv.len() {
                    self.push_tri(wv[i0], wv[i1], wv[i2], layer, shape_idx, None);
                }
            }
        }
    }

    fn append_trimesh(&mut self, tris: &[[V; 3]], s: &ShapeSnap, layer: LayerKind, shape_idx: usize) {
        let cos_thresh = 30.0_f32.to_radians().cos();
        let mut edge_map: HashMap<((i64, i64, i64), (i64, i64, i64)), (V, V, V, u32, bool)> =
            HashMap::with_capacity(tris.len() * 2);
        for t in tris {
            let a = xform_point(s.pose, s.scale, t[0]);
            let b = xform_point(s.pose, s.scale, t[1]);
            let c = xform_point(s.pose, s.scale, t[2]);
            let Some(n) = normalize(cross(sub(b, a), sub(c, a))) else {
                continue;
            };
            self.tris.push(ShadedTri { a, b, c, normal: n, layer, shape_idx, height_norm: None });
            for (u, v) in [(a, b), (b, c), (c, a)] {
                let key = canon_edge_key(u, v);
                edge_map
                    .entry(key)
                    .and_modify(|e| {
                        e.3 += 1;
                        if dot(e.2, n) < cos_thresh {
                            e.4 = true;
                        }
                    })
                    .or_insert((u, v, n, 1, false));
            }
        }
        for (_, (a, b, _, count, is_crease)) in edge_map {
            if count == 1 || is_crease {
                self.push_edge(a, b, layer, shape_idx);
            }
        }
    }

    fn append_heightfield(
        &mut self,
        rows: usize,
        cols: usize,
        dx: f32,
        dz: f32,
        h: &[f32],
        holes: &[u8],
        s: &ShapeSnap,
        shape_idx: usize,
    ) {
        if rows < 2 || cols < 2 || h.len() < rows * cols {
            return;
        }
        let is_hole = |r: usize, c: usize| holes.get(r * cols + c).copied().unwrap_or(0) != 0;
        let (mut mn, mut mx) = (f32::MAX, f32::MIN);
        for r in 0..rows {
            for c in 0..cols {
                if !is_hole(r, c) {
                    let y = h[r * cols + c];
                    mn = mn.min(y);
                    mx = mx.max(y);
                }
            }
        }
        let span = (mx - mn).max(1e-4);
        let pt = |r: usize, c: usize| -> V {
            xform_point(s.pose, s.scale, [r as f32 * dx, h[r * cols + c], c as f32 * dz])
        };
        let mut seen_grid_edges: HashSet<((usize, usize), (usize, usize))> = HashSet::new();
        for r in 0..rows - 1 {
            for c in 0..cols - 1 {
                if is_hole(r, c) || is_hole(r + 1, c) || is_hole(r, c + 1) || is_hole(r + 1, c + 1) {
                    continue;
                }
                let p00 = pt(r, c);
                let p10 = pt(r + 1, c);
                let p11 = pt(r + 1, c + 1);
                let p01 = pt(r, c + 1);
                let h_avg = 0.25
                    * (h[r * cols + c]
                        + h[(r + 1) * cols + c]
                        + h[(r + 1) * cols + c + 1]
                        + h[r * cols + c + 1]);
                let h_norm = ((h_avg - mn) / span).clamp(0.0, 1.0);
                let y_avg = 0.25 * (p00[1] + p10[1] + p11[1] + p01[1]);
                self.hf_cells.push(HeightCell {
                    corners: [p00, p10, p11, p01],
                    h_norm,
                    y_avg,
                    shape_idx,
                });
                self.push_tri(p00, p10, p11, LayerKind::HeightField, shape_idx, Some(h_norm));
                self.push_tri(p00, p11, p01, LayerKind::HeightField, shape_idx, Some(h_norm));
                let cell_edges = [
                    ((r, c), (r + 1, c), p00, p10),
                    ((r + 1, c), (r + 1, c + 1), p10, p11),
                    ((r, c + 1), (r + 1, c + 1), p01, p11),
                    ((r, c), (r, c + 1), p00, p01),
                ];
                for (k0, k1, a, b) in cell_edges {
                    let key = if k0 <= k1 { (k0, k1) } else { (k1, k0) };
                    if seen_grid_edges.insert(key) {
                        self.push_edge(a, b, LayerKind::HeightField, shape_idx);
                    }
                }
            }
        }
    }

    fn append_snap(&mut self, snap: &GeometrySnap, default_layer: LayerKind) {
        for s in &snap.shapes {
            let layer = if matches!(s.geom, GeomSnap::Height { .. }) {
                LayerKind::HeightField
            } else {
                default_layer
            };
            let shape_idx = self.shapes.len();
            self.shapes.push(ShapeMeta {
                idx: shape_idx,
                layer,
                kind_name: kind_name(s.info.kind),
                flags: s.info.flags,
                query0: s.info.query[0],
                lo: s.lo,
                hi: s.hi,
            });
            match &s.geom {
                GeomSnap::Mesh(mid) => {
                    if let Some(tris) = snap.meshes.get(*mid) {
                        self.append_trimesh(tris, s, layer, shape_idx);
                    }
                }
                GeomSnap::Box(h) => self.append_obb(*h, s.pose, s.scale, layer, shape_idx),
                GeomSnap::Sphere(r) => self.append_sphere(*r, s.pose, layer, shape_idx),
                GeomSnap::Capsule { radius, half } => {
                    self.append_capsule(*radius, *half, s.pose, layer, shape_idx)
                }
                GeomSnap::Convex { verts, faces, .. } => {
                    self.append_convex(verts, faces, s.pose, s.scale, s.lo, s.hi, layer, shape_idx)
                }
                GeomSnap::Height { rows, cols, dx, dz, h, holes } => {
                    self.append_heightfield(*rows, *cols, *dx, *dz, h, holes, s, shape_idx)
                }
            }
        }
    }

    fn append_dynamic(&mut self, d: &DynamicObstacle) {
        let shape_idx = self.shapes.len();
        let kname = match d.shape {
            Some(DynamicShape::Box(_)) => "DynamicBox",
            Some(DynamicShape::Sphere(_)) => "DynamicSphere",
            Some(DynamicShape::Capsule { .. }) => "DynamicCapsule",
            Some(DynamicShape::Convex { .. }) => "DynamicConvex",
            Some(DynamicShape::Aabb) | None => "DynamicAabb",
        };
        self.shapes.push(ShapeMeta {
            idx: shape_idx,
            layer: LayerKind::DynamicObstacle,
            kind_name: kname,
            flags: 0,
            query0: 0,
            lo: d.lo,
            hi: d.hi,
        });
        match (d.pose, &d.shape) {
            (Some(pose), Some(DynamicShape::Box(h))) => {
                self.append_obb(*h, pose, None, LayerKind::DynamicObstacle, shape_idx);
            }
            (Some(pose), Some(DynamicShape::Sphere(r))) => {
                self.append_sphere(*r, pose, LayerKind::DynamicObstacle, shape_idx);
            }
            (Some(pose), Some(DynamicShape::Capsule { radius, half })) => {
                self.append_capsule(*radius, *half, pose, LayerKind::DynamicObstacle, shape_idx);
            }
            (Some(pose), Some(DynamicShape::Convex { verts, faces })) => {
                self.append_convex(
                    verts,
                    faces,
                    pose,
                    None,
                    d.lo,
                    d.hi,
                    LayerKind::DynamicObstacle,
                    shape_idx,
                );
            }
            _ => self.append_aabb(d.lo, d.hi, LayerKind::DynamicObstacle, shape_idx),
        }
    }
}

fn pt_aabb_dist(p: V, lo: V, hi: V) -> f32 {
    let mut d2 = 0.0f32;
    for k in 0..3 {
        let d = (lo[k] - p[k]).max(0.0).max(p[k] - hi[k]);
        d2 += d * d;
    }
    d2.sqrt()
}

fn pt_dynamic_dist(p: V, d: &DynamicObstacle) -> f32 {
    match (d.pose, &d.shape) {
        (Some(pose), Some(DynamicShape::Box(h))) => {
            let lp = pose.inverse_apply(p);
            pt_aabb_dist(lp, [-h[0], -h[1], -h[2]], *h)
        }
        (Some(pose), Some(DynamicShape::Sphere(r))) => {
            let lp = pose.inverse_apply(p);
            (dot(lp, lp).sqrt() - r).max(0.0)
        }
        (Some(pose), Some(DynamicShape::Capsule { radius, half })) => {
            let lp = pose.inverse_apply(p);
            let ax = lp[0].clamp(-*half, *half);
            let dist = ((lp[0] - ax).powi(2) + lp[1] * lp[1] + lp[2] * lp[2]).sqrt();
            (dist - radius).max(0.0)
        }
        _ => pt_aabb_dist(p, d.lo, d.hi),
    }
}

/// Classifies each path segment (`pts[i] -> pts[i+1]`) by minimum clearance to static collision
/// and dynamic obstacles (`< 0.45 m` Clip, `< 0.75 m` Tight, `>= 0.75 m` Clear).
pub fn analyze_path_clearance(
    pts: &[V],
    collision: Option<&Geometry>,
    dynamics: &[DynamicObstacle],
) -> Vec<ClearanceClass> {
    let n = pts.len().saturating_sub(1);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let a = pts[i];
        let b = pts[i + 1];
        let mid = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1]), 0.5 * (a[2] + b[2])];
        let mut min_d = 2.0f32;
        for base in [a, mid, b] {
            // Sample at standing torso height (+0.9 m) so a flat floor at y does not trigger Clip.
            let sample = [base[0], base[1] + 0.9, base[2]];
            if let Some(g) = collision {
                min_d = min_d.min(g.point_distance(sample, min_d));
            }
            for d in dynamics {
                min_d = min_d.min(pt_dynamic_dist(sample, d));
            }
            if min_d < 0.45 {
                break;
            }
        }
        let cls = if min_d < 0.45 {
            ClearanceClass::Clip
        } else if min_d < 0.75 {
            ClearanceClass::Tight
        } else {
            ClearanceClass::Clear
        };
        out.push(cls);
    }
    out
}

/// Sutherland-Hodgman 6-plane clip in homogeneous clip space (`w >= 0.01`, `z >= 0.0`,
/// `-w <= x <= w`, `-w <= y <= w`), compatible with Warframe's reverse-Z VP matrix where
/// `z/w = near/dist` drops below `1e-3` beyond ~50 m (up to the 150 m HUD slider),
/// returning normalized `0..1` screen coordinates matching `main.rs::project()`.
pub fn project_clip_segment(vp: &[f32; 16], a: V, b: V) -> Option<([f32; 2], [f32; 2])> {
    let to_clip = |p: V| -> [f32; 4] {
        [
            p[0] * vp[0] + p[1] * vp[4] + p[2] * vp[8] + vp[12],
            p[0] * vp[1] + p[1] * vp[5] + p[2] * vp[9] + vp[13],
            p[0] * vp[2] + p[1] * vp[6] + p[2] * vp[10] + vp[14],
            p[0] * vp[3] + p[1] * vp[7] + p[2] * vp[11] + vp[15],
        ]
    };
    let mut c0 = to_clip(a);
    let mut c1 = to_clip(b);
    if !c0.iter().chain(&c1).all(|x| x.is_finite()) {
        return None;
    }
    let lerp4 = |p: [f32; 4], q: [f32; 4], t: f32| -> [f32; 4] {
        [
            p[0] + (q[0] - p[0]) * t,
            p[1] + (q[1] - p[1]) * t,
            p[2] + (q[2] - p[2]) * t,
            p[3] + (q[3] - p[3]) * t,
        ]
    };
    let planes: [fn([f32; 4]) -> f32; 6] = [
        |c| c[3] - 1e-2,            // w >= 0.01
        |c| c[2],                   // z >= 0.0 (reverse-Z safe beyond 50 m)
        |c| c[0] + c[3],            // x >= -w
        |c| c[3] - c[0],            // x <= w
        |c| c[1] + c[3],            // y >= -w
        |c| c[3] - c[1],            // y <= w
    ];
    for eval in planes {
        let d0 = eval(c0);
        let d1 = eval(c1);
        if d0 < 0.0 && d1 < 0.0 {
            return None;
        }
        if d0 < 0.0 {
            let t = d0 / (d0 - d1);
            c0 = lerp4(c0, c1, t);
        } else if d1 < 0.0 {
            let t = d0 / (d0 - d1);
            c1 = lerp4(c0, c1, t);
        }
    }
    if c0[3] <= 1e-6 || c1[3] <= 1e-6 {
        return None;
    }
    let p0 = [(c0[0] / c0[3]) * 0.5 + 0.5, 0.5 - (c0[1] / c0[3]) * 0.5];
    let p1 = [(c1[0] / c1[3]) * 0.5 + 0.5, 0.5 - (c1[1] / c1[3]) * 0.5];
    (p0.iter().chain(&p1).all(|v| v.is_finite())).then_some((p0, p1))
}

fn pt_seg_dist_2d(px: f32, pz: f32, ax: f32, az: f32, bx: f32, bz: f32) -> f32 {
    let (dx, dz) = (bx - ax, bz - az);
    let l2 = dx * dx + dz * dz;
    let t = if l2 > 1e-9 {
        (((px - ax) * dx + (pz - az) * dz) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (px - (ax + t * dx)).hypot(pz - (az + t * dz))
}

pub fn pick_shape_2d(
    level: &LevelGeometry,
    x: f32,
    z: f32,
    y_range: Option<(f32, f32)>,
    tol: f32,
) -> Option<ShapeMeta> {
    pick_shape_2d_filtered(level, x, z, y_range, tol, |_| true)
}

pub fn pick_shape_2d_filtered(
    level: &LevelGeometry,
    x: f32,
    z: f32,
    y_range: Option<(f32, f32)>,
    tol: f32,
    visible: impl Fn(LayerKind) -> bool,
) -> Option<ShapeMeta> {
    let mut best: Option<(f32, usize)> = None;
    for e in &level.edges {
        if !visible(e.layer) {
            continue;
        }
        if let Some((ylo, yhi)) = y_range {
            if e.y_max < ylo || e.y_min > yhi {
                continue;
            }
        }
        let d = pt_seg_dist_2d(x, z, e.a[0], e.a[2], e.b[0], e.b[2]);
        if d <= tol && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, e.shape_idx));
        }
    }
    if let Some((_, idx)) = best {
        return level.shapes.get(idx).copied();
    }
    let mut best_box: Option<(f32, ShapeMeta)> = None;
    for s in &level.shapes {
        if !visible(s.layer) {
            continue;
        }
        if let Some((ylo, yhi)) = y_range {
            if s.hi[1] < ylo || s.lo[1] > yhi {
                continue;
            }
        }
        if x >= s.lo[0] - tol && x <= s.hi[0] + tol && z >= s.lo[2] - tol && z <= s.hi[2] + tol {
            let area = (s.hi[0] - s.lo[0]).max(0.01) * (s.hi[2] - s.lo[2]).max(0.01);
            if best_box.is_none_or(|(ba, _)| area < ba) {
                best_box = Some((area, *s));
            }
        }
    }
    best_box.map(|(_, s)| s)
}

fn ray_tri(ro: V, rd: V, a: V, b: V, c: V) -> Option<f32> {
    let e1 = sub(b, a);
    let e2 = sub(c, a);
    let p = cross(rd, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-8 {
        return None;
    }
    let inv = 1.0 / det;
    let tvec = sub(ro, a);
    let u = dot(tvec, p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(tvec, e1);
    let v = dot(rd, q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = dot(e2, q) * inv;
    (t > 1e-4).then_some(t)
}

fn ray_aabb(ro: V, rd: V, lo: V, hi: V) -> Option<f32> {
    let (mut t0, mut t1) = (1e-4f32, f32::MAX);
    for k in 0..3 {
        if rd[k].abs() < 1e-12 {
            if ro[k] < lo[k] || ro[k] > hi[k] {
                return None;
            }
        } else {
            let inv = 1.0 / rd[k];
            let (mut a, mut b) = ((lo[k] - ro[k]) * inv, (hi[k] - ro[k]) * inv);
            if a > b {
                std::mem::swap(&mut a, &mut b);
            }
            t0 = t0.max(a);
            t1 = t1.min(b);
            if t0 > t1 {
                return None;
            }
        }
    }
    Some(t0)
}

pub fn pick_shape_3d(level: &LevelGeometry, ray_o: V, ray_d: V) -> Option<ShapeMeta> {
    pick_shape_3d_filtered(level, ray_o, ray_d, None, |_| true).map(|(m, _)| m)
}

pub fn pick_shape_3d_filtered(
    level: &LevelGeometry,
    ray_o: V,
    ray_d: V,
    ceiling_cut_y: Option<f32>,
    visible: impl Fn(LayerKind) -> bool,
) -> Option<(ShapeMeta, V)> {
    let rd = normalize(ray_d)?;
    let hit_point = |t: f32| -> V {
        [ray_o[0] + rd[0] * t, ray_o[1] + rd[1] * t, ray_o[2] + rd[2] * t]
    };
    let mut best: Option<(f32, usize)> = None;
    for t in &level.tris {
        if !visible(t.layer) {
            continue;
        }
        if let Some(max_y) = ceiling_cut_y {
            if t.a[1].min(t.b[1]).min(t.c[1]) > max_y {
                continue;
            }
        }
        if let Some(hit_t) = ray_tri(ray_o, rd, t.a, t.b, t.c) {
            if best.is_none_or(|(bt, _)| hit_t < bt) {
                best = Some((hit_t, t.shape_idx));
            }
        }
    }
    if let Some((hit_t, idx)) = best {
        return level.shapes.get(idx).copied().map(|s| (s, hit_point(hit_t)));
    }
    let mut best_aabb: Option<(f32, ShapeMeta)> = None;
    for s in &level.shapes {
        if !visible(s.layer) {
            continue;
        }
        if let Some(max_y) = ceiling_cut_y {
            if s.lo[1] > max_y {
                continue;
            }
        }
        if let Some(hit_t) = ray_aabb(ray_o, rd, s.lo, s.hi) {
            if best_aabb.is_none_or(|(bt, _)| hit_t < bt) {
                best_aabb = Some((hit_t, *s));
            }
        }
    }
    best_aabb.map(|(hit_t, s)| (s, hit_point(hit_t)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::navmesh::{Nav, RawMesh};
    use crate::physx::{DynamicObstacleKind, FLAG_SCENE_QUERY, FLAG_SIMULATION, ShapeInfo};

    const ID_ISO: Iso = Iso { q: [0.0, 0.0, 0.0, 1.0], p: [0.0; 3] };

    fn box_tris(lo: V, hi: V) -> Vec<[V; 3]> {
        let [x0, y0, z0] = lo;
        let [x1, y1, z1] = hi;
        vec![
            [[x0, y0, z0], [x0, y1, z0], [x1, y1, z0]], [[x0, y0, z0], [x1, y1, z0], [x1, y0, z0]],
            [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1]], [[x0, y0, z1], [x1, y1, z1], [x0, y1, z1]],
            [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1]], [[x0, y0, z0], [x1, y0, z1], [x0, y0, z1]],
            [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1]], [[x0, y1, z0], [x1, y1, z1], [x1, y1, z0]],
            [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1]], [[x0, y0, z0], [x0, y1, z1], [x0, y1, z0]],
            [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1]], [[x1, y0, z0], [x1, y1, z1], [x1, y0, z1]],
        ]
    }

    #[test]
    fn trimesh_cube_emits_12_crease_edges_and_zero_diagonals_and_open_sheet_emits_boundary() {
        let cube = Geometry::from_tris(box_tris([0.0, 0.0, 0.0], [2.0, 2.0, 2.0])).export_snap();
        let lvl = LevelGeometry::build(Some(&cube), None, None, None, &[]);
        assert_eq!(lvl.edges.len(), 12, "closed cube must emit exactly 12 crease edges, got {}", lvl.edges.len());
        assert_eq!(lvl.tris.len(), 12);

        // Open coplanar 2-triangle quad sheet: 4 boundary edges, 0 interior diagonal.
        let sheet = Geometry::from_tris(vec![
            [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 0.0, 4.0]],
            [[0.0, 0.0, 0.0], [4.0, 0.0, 4.0], [0.0, 0.0, 4.0]],
        ])
        .export_snap();
        let lvl_sheet = LevelGeometry::build(Some(&sheet), None, None, None, &[]);
        assert_eq!(lvl_sheet.edges.len(), 4, "open quad sheet must emit 4 boundary edges and 0 interior diagonals");
    }

    #[test]
    fn trimesh_exceeding_60000_tris_is_not_truncated() {
        // 180x180 grid = 32400 quads = 64800 tris (> 60,000 old cap).
        let mut tris = Vec::with_capacity(64_800);
        for x in 0..180 {
            for z in 0..180 {
                let (fx, fz) = (x as f32, z as f32);
                tris.push([[fx, 0.0, fz], [fx + 1.0, 0.0, fz], [fx + 1.0, 0.0, fz + 1.0]]);
                tris.push([[fx, 0.0, fz], [fx + 1.0, 0.0, fz + 1.0], [fx, 0.0, fz + 1.0]]);
            }
        }
        let snap = Geometry::from_tris(tris).export_snap();
        let lvl = LevelGeometry::build(Some(&snap), None, None, None, &[]);
        assert_eq!(lvl.tris.len(), 64_800, "must not truncate >60,000 triangles");
    }

    #[test]
    fn navmesh_emits_only_boundary_contours_without_internal_diagonals() {
        let nav = Nav::build(&[RawMesh {
            verts: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 0.0, 10.0], [0.0, 0.0, 10.0]],
            edges: vec![
                [0, 1, 0, 0xFFFF],
                [1, 2, 0, 0xFFFF],
                [2, 0, 0, 1],
                [2, 3, 1, 0xFFFF],
                [3, 0, 1, 0xFFFF],
            ],
        }])
        .export_snap();
        let lvl = LevelGeometry::build(None, None, None, Some(&nav), &[]);
        assert_eq!(lvl.nav_contours.len(), 4, "4 outer boundary edges, 0 internal diagonals");
        assert_eq!(lvl.nav_tris.len(), 2);
    }

    #[test]
    fn primitives_heightfield_holes_convex_capsule_sphere_and_dynamic_emit_true_shapes() {
        let yaw45 = [0.0, (std::f32::consts::FRAC_PI_8).sin(), 0.0, (std::f32::consts::FRAC_PI_8).cos()];
        let mk_info = |kind| ShapeInfo { kind, dynamic: false, flags: FLAG_SIMULATION | FLAG_SCENE_QUERY, query: [0x22, 0, 0, 0] };
        let snap = GeometrySnap {
            meshes: vec![],
            shapes: vec![
                ShapeSnap {
                    geom: GeomSnap::Box([1.0, 2.0, 0.5]),
                    pose: Iso { q: yaw45, p: [0.0, 2.0, 0.0] },
                    scale: None,
                    lo: [-2.0, 0.0, -2.0],
                    hi: [2.0, 4.0, 2.0],
                    info: mk_info(Kind::Box),
                },
                ShapeSnap {
                    geom: GeomSnap::Height {
                        rows: 3,
                        cols: 3,
                        dx: 2.0,
                        dz: 2.0,
                        h: vec![0.0, 1.0, 2.0, 1.0, -32768.0, 3.0, 2.0, 3.0, 4.0],
                        // Center vertex (1,1) is a hole -> all 4 adjacent cells skipped!
                        // Wait: let's put hole at corner (2,2) so 3 of 4 cells survive and 1 is skipped.
                        holes: vec![0, 0, 0, 0, 0, 0, 0, 0, 1],
                    },
                    pose: ID_ISO,
                    scale: None,
                    lo: [0.0, 0.0, 0.0],
                    hi: [4.0, 4.0, 4.0],
                    info: mk_info(Kind::HeightField),
                },
                ShapeSnap {
                    geom: GeomSnap::Convex {
                        planes: vec![],
                        verts: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]],
                        faces: vec![vec![0, 2, 1], vec![0, 1, 3], vec![1, 2, 3], vec![2, 0, 3]],
                    },
                    pose: Iso { q: ID_ISO.q, p: [10.0, 0.0, 0.0] },
                    scale: None,
                    lo: [10.0, 0.0, 0.0],
                    hi: [11.0, 1.0, 1.0],
                    info: mk_info(Kind::Convex),
                },
                ShapeSnap {
                    geom: GeomSnap::Capsule { radius: 0.5, half: 1.0 },
                    pose: Iso { q: ID_ISO.q, p: [20.0, 1.0, 0.0] },
                    scale: None,
                    lo: [18.5, 0.5, -0.5],
                    hi: [21.5, 1.5, 0.5],
                    info: mk_info(Kind::Capsule),
                },
                ShapeSnap {
                    geom: GeomSnap::Sphere(1.0),
                    pose: Iso { q: ID_ISO.q, p: [30.0, 1.0, 0.0] },
                    scale: None,
                    lo: [29.0, 0.0, -1.0],
                    hi: [31.0, 2.0, 1.0],
                    info: mk_info(Kind::Sphere),
                },
            ],
            skipped: 0,
        };
        let dyn_obs = vec![DynamicObstacle {
            lo: [40.0, 0.0, -1.0],
            hi: [42.0, 2.0, 1.0],
            kind: DynamicObstacleKind::PopUpBarrier,
            pose: Some(Iso { q: yaw45, p: [41.0, 1.0, 0.0] }),
            shape: Some(DynamicShape::Box([1.0, 1.0, 0.25])),
        }];
        let lvl = LevelGeometry::build(Some(&snap), None, None, None, &dyn_obs);
        // HeightField 3x3 has 4 cells, 1 corner is a hole -> exactly 3 valid HeightCells.
        assert_eq!(lvl.hf_cells.len(), 3);
        // Rotated box has 12 edges (shape 0) and is rotated (not axis-aligned).
        let box_edges: Vec<_> = lvl.edges.iter().filter(|e| e.shape_idx == 0).collect();
        assert_eq!(box_edges.len(), 12);
        assert!(box_edges.iter().any(|e| (e.a[0] - e.b[0]).abs() > 0.1 && (e.a[2] - e.b[2]).abs() > 0.1));
        // Tetrahedron convex hull has 6 edges & 4 tris (shape 2).
        assert_eq!(lvl.edges.iter().filter(|e| e.shape_idx == 2).count(), 6);
        assert_eq!(lvl.tris.iter().filter(|t| t.shape_idx == 2).count(), 4);
        // Capsule (shape 3) and Sphere (shape 4) emit > 12 wireframe edges (not AABB).
        assert!(lvl.edges.iter().filter(|e| e.shape_idx == 3).count() > 12);
        assert!(lvl.edges.iter().filter(|e| e.shape_idx == 4).count() == 36);
        // Dynamic obstacle (shape 5) emits rotated box (12 edges, not axis-aligned).
        let dyn_edges: Vec<_> = lvl.edges.iter().filter(|e| e.layer == LayerKind::DynamicObstacle).collect();
        assert_eq!(dyn_edges.len(), 12);
        assert!(dyn_edges.iter().any(|e| (e.a[0] - e.b[0]).abs() > 0.1 && (e.a[2] - e.b[2]).abs() > 0.1));
    }

    #[test]
    fn analyze_path_clearance_classifies_clip_tight_and_clear() {
        // Wall at x = 0.0, y in [0, 3], z in [-5, 15].
        let wall = Geometry::from_tris(box_tris([-0.1, 0.0, -5.0], [0.0, 3.0, 15.0]));
        let pts = vec![
            [0.30, 0.0, 0.0], // dist 0.30 -> Clip (< 0.45)
            [0.30, 0.0, 2.0],
            [0.60, 0.0, 4.0], // midpoint at x=0.45, start at 0.30 -> Clip
            [0.60, 0.0, 6.0], // both endpoints & mid at x=0.60 -> Tight (0.45..0.75)
            [2.00, 0.0, 8.0], // start at 0.60 -> Tight
            [2.00, 0.0, 10.0], // all at x=2.0 -> Clear (>= 0.75)
        ];
        let classes = analyze_path_clearance(&pts, Some(&wall), &[]);
        assert_eq!(classes.len(), 5);
        assert_eq!(classes[0], ClearanceClass::Clip);
        assert_eq!(classes[2], ClearanceClass::Tight);
        assert_eq!(classes[4], ClearanceClass::Clear);
    }

    #[test]
    fn floor_band_and_picking_and_project_clip_segment_work_accurately() {
        assert_eq!(floor_band(10.0, 10.0), FloorBand::Current);
        assert_eq!(floor_band(12.9, 10.0), FloorBand::Current);
        assert_eq!(floor_band(13.1, 10.0), FloorBand::Upper);
        assert_eq!(floor_band(6.9, 10.0), FloorBand::Lower);

        let cube = Geometry::from_tris(box_tris([4.0, 0.0, 4.0], [6.0, 2.0, 6.0])).export_snap();
        let lvl = LevelGeometry::build(Some(&cube), None, None, None, &[]);
        let hit2d = pick_shape_2d(&lvl, 4.05, 5.0, Some((-1.0, 3.0)), 0.25).expect("2D pick");
        assert_eq!(hit2d.kind_name, "TriMesh");
        assert!(pick_shape_2d(&lvl, 0.0, 0.0, None, 0.25).is_none());

        let hit3d = pick_shape_3d(&lvl, [0.0, 1.0, 5.0], [1.0, 0.0, 0.0]).expect("3D pick");
        assert_eq!(hit3d.idx, 0);
        assert!(pick_shape_3d(&lvl, [0.0, 1.0, 5.0], [-1.0, 0.0, 0.0]).is_none());

        // Simple perspective-like VP matrix: x_clip = x, y_clip = y, z_clip = z, w_clip = z.
        let vp: [f32; 16] = [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 1.0,
            0.0, 0.0, 0.0, 0.0,
        ];
        // Segment from behind camera (z = -2) to in front (z = 2) at x = 0, y = 0 -> clipped cleanly to center (0.5, 0.5).
        let (p0, p1) = project_clip_segment(&vp, [0.0, 0.0, -2.0], [0.0, 0.0, 2.0]).expect("clipped segment");
        assert!((p0[0] - 0.5).abs() < 1e-3 && (p0[1] - 0.5).abs() < 1e-3);
        assert!((p1[0] - 0.5).abs() < 1e-3 && (p1[1] - 0.5).abs() < 1e-3);
        // Segment completely behind camera -> None.
        assert!(project_clip_segment(&vp, [0.0, 0.0, -5.0], [0.0, 0.0, -1.0]).is_none());
    }

    #[test]
    fn project_clip_segment_supports_reverse_z_at_120m() {
        // Warframe-style reverse-Z VP: x_clip = x, y_clip = y, z_clip = near (0.05), w_clip = z.
        // At dist = 120 m, z/w = 0.05 / 120 = 4.17e-4 < 1e-3 (old plane would wrongly clip it out).
        let near = 0.05_f32;
        let vp: [f32; 16] = [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
            0.0, 0.0, near, 0.0,
        ];
        let (p0, p1) = project_clip_segment(&vp, [-10.0, 0.0, 120.0], [10.0, 0.0, 120.0])
            .expect("120 m reverse-Z segment must NOT be clipped out");
        assert!(p0[0] > 0.0 && p0[0] < 0.5 && p1[0] > 0.5 && p1[0] < 1.0);
        assert!((p0[1] - 0.5).abs() < 1e-4 && (p1[1] - 0.5).abs() < 1e-4);
        // Behind camera (w < 0.01) still clipped out.
        assert!(project_clip_segment(&vp, [-1.0, 0.0, -2.0], [1.0, 0.0, -1.0]).is_none());
    }

    #[test]
    fn filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point() {
        let wall = Geometry::from_tris(box_tris([4.0, 0.0, 4.0], [6.0, 2.0, 6.0])).export_snap();
        // Ceiling slab at y = 6..6.5 directly in front of a ray from above, plus a hidden sight box in front of the wall.
        let sight_front = Geometry::from_tris(box_tris([2.0, 0.0, 4.0], [3.0, 2.0, 6.0])).export_snap();
        let ceiling = Geometry::from_tris(box_tris([4.0, 6.0, 4.0], [6.0, 6.5, 6.0])).export_snap();
        let lvl = LevelGeometry::build(Some(&wall), Some(&sight_front), Some(&ceiling), None, &[]);

        // 2D filtered pick: when SightGeometry is hidden, clicking x=2.5 misses it.
        assert!(pick_shape_2d_filtered(&lvl, 2.5, 5.0, None, 0.25, |l| l == LayerKind::SightGeometry).is_some());
        assert!(pick_shape_2d_filtered(&lvl, 2.5, 5.0, None, 0.25, |l| l != LayerKind::SightGeometry).is_none());

        // 3D filtered pick: ray along +X from [0, 1, 5] hits sight_front at x=2 when visible,
        // or skips it and hits wall at exact front face x=4.0 (NOT AABB center x=5.0) when hidden.
        let (hit_sight, pos_sight) = pick_shape_3d_filtered(
            &lvl,
            [0.0, 1.0, 5.0],
            [1.0, 0.0, 0.0],
            None,
            |_| true,
        )
        .expect("should hit sight_front");
        assert_eq!(hit_sight.layer, LayerKind::SightGeometry);
        assert!((pos_sight[0] - 2.0).abs() < 1e-3 && (pos_sight[1] - 1.0).abs() < 1e-3);

        let (hit_wall, pos_wall) = pick_shape_3d_filtered(
            &lvl,
            [0.0, 1.0, 5.0],
            [1.0, 0.0, 0.0],
            None,
            |l| l != LayerKind::SightGeometry,
        )
        .expect("should skip hidden SightGeometry and hit wall");
        assert_eq!(hit_wall.layer, LayerKind::StaticCollision);
        assert!((pos_wall[0] - 4.0).abs() < 1e-3 && (pos_wall[1] - 1.0).abs() < 1e-3 && (pos_wall[2] - 5.0).abs() < 1e-3);

        // 3D ceiling cut: ray straight down from [5, 10, 5] hits ceiling (y=6.5) without cut,
        // and skips ceiling to hit wall top (y=2.0) when ceiling_cut_y = 4.5.
        let (hit_no_cut, pos_no_cut) = pick_shape_3d_filtered(
            &lvl,
            [5.0, 10.0, 5.0],
            [0.0, -1.0, 0.0],
            None,
            |_| true,
        )
        .expect("no cut hits ceiling");
        assert_eq!(hit_no_cut.layer, LayerKind::VisualStatic);
        assert!((pos_no_cut[1] - 6.5).abs() < 1e-3);

        let (hit_cut, pos_cut) = pick_shape_3d_filtered(
            &lvl,
            [5.0, 10.0, 5.0],
            [0.0, -1.0, 0.0],
            Some(4.5),
            |_| true,
        )
        .expect("ceiling cut skips ceiling and hits wall top");
        assert_eq!(hit_cut.layer, LayerKind::StaticCollision);
        assert!((pos_cut[1] - 2.0).abs() < 1e-3);
    }
}

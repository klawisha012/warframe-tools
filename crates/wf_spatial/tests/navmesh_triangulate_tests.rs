use wf_spatial::landscape::LandscapeGeometryBuilder;
use wf_spatial::navmesh::triangulate::{
    level_bounds, tile_bounds, tiles_in_bounds, triangulate_region,
};
use wf_spatial::navmesh::types::{TileCoord, TriangleSoup};
use wf_spatial::physx::{Geometry, GeometrySnap, Iso, Kind, FLAG_SCENE_QUERY, FLAG_SIMULATION};

type V3 = [f32; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn quat_y(angle_rad: f32) -> [f32; 4] {
    let half = 0.5 * angle_rad;
    [0.0, half.sin(), 0.0, half.cos()]
}

/// Möller–Trumbore segment-triangle intersection test (independent oracle for doorway clearance).
fn seg_hits_tri(a: V3, b: V3, t: [V3; 3]) -> bool {
    let d = sub(b, a);
    let e1 = sub(t[1], t[0]);
    let e2 = sub(t[2], t[0]);
    let p = cross(d, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-10 {
        return false;
    }
    let inv = 1.0 / det;
    let s = sub(a, t[0]);
    let u = dot(s, p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return false;
    }
    let q = cross(s, e1);
    let v = dot(d, q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return false;
    }
    let tt = dot(e2, q) * inv;
    (0.0..=1.0).contains(&tt)
}

fn seg_hits_soup(soup: &TriangleSoup, a: V3, b: V3) -> bool {
    soup.indices.iter().any(|&[i0, i1, i2]| {
        seg_hits_tri(
            a,
            b,
            [
                soup.verts[i0 as usize],
                soup.verts[i1 as usize],
                soup.verts[i2 as usize],
            ],
        )
    })
}

fn assert_soup_valid(soup: &TriangleSoup) {
    assert!(!soup.indices.is_empty(), "expected non-empty TriangleSoup");
    for &v in &soup.verts {
        assert!(
            v[0].is_finite() && v[1].is_finite() && v[2].is_finite(),
            "non-finite vertex in soup: {v:?}"
        );
    }
    for &[i0, i1, i2] in &soup.indices {
        let a = soup.verts[i0 as usize];
        let b = soup.verts[i1 as usize];
        let c = soup.verts[i2 as usize];
        let n = cross(sub(b, a), sub(c, a));
        assert!(
            dot(n, n) > 1e-12,
            "degenerate triangle in soup: [{a:?}, {b:?}, {c:?}]"
        );
    }
}

/// Minimal WFG2 binary encoder using only the public `GeometrySnap::from_bytes` seam.
#[derive(Default)]
struct Wfg2Builder {
    meshes: Vec<Vec<[V3; 3]>>,
    shapes: Vec<Vec<u8>>,
}

impl Wfg2Builder {
    fn push_f32(buf: &mut Vec<u8>, v: f32) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn push_u32(buf: &mut Vec<u8>, v: u32) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn push_v3(buf: &mut Vec<u8>, v: V3) {
        for c in v {
            Self::push_f32(buf, c);
        }
    }
    fn push_tail(
        buf: &mut Vec<u8>,
        pose: Iso,
        scale: Option<(V3, [f32; 4])>,
        kind: Kind,
        flags: u8,
    ) {
        for c in pose.q {
            Self::push_f32(buf, c);
        }
        Self::push_v3(buf, pose.p);
        match scale {
            Some((sc, r)) => {
                buf.push(1);
                Self::push_v3(buf, sc);
                for c in r {
                    Self::push_f32(buf, c);
                }
            }
            None => buf.push(0),
        }
        // Dummy lo/hi — `Geometry::from_snap` recomputes exact world AABBs in `from_shapes`.
        Self::push_v3(buf, [0.0; 3]);
        Self::push_v3(buf, [0.0; 3]);
        let kind_b = match kind {
            Kind::Sphere => 0u8,
            Kind::Plane => 1,
            Kind::Capsule => 2,
            Kind::Box => 3,
            Kind::Convex => 4,
            Kind::Mesh => 5,
            Kind::HeightField => 6,
        };
        buf.push(kind_b);
        buf.push(0); // dynamic = false
        buf.push(flags);
        for _ in 0..4 {
            Self::push_u32(buf, 0);
        }
    }

    fn add_box(&mut self, half: V3, pose: Iso, scale: Option<(V3, [f32; 4])>, flags: u8) {
        let mut s = Vec::new();
        s.push(2); // Box
        Self::push_v3(&mut s, half);
        Self::push_tail(&mut s, pose, scale, Kind::Box, flags);
        self.shapes.push(s);
    }

    fn add_convex(
        &mut self,
        verts: &[V3],
        faces: &[Vec<u8>],
        pose: Iso,
        scale: Option<(V3, [f32; 4])>,
        flags: u8,
    ) {
        let mut s = Vec::new();
        s.push(3); // Convex
        Self::push_u32(&mut s, 0); // planes
        Self::push_u32(&mut s, verts.len() as u32);
        for &v in verts {
            Self::push_v3(&mut s, v);
        }
        Self::push_u32(&mut s, faces.len() as u32);
        for f in faces {
            Self::push_u32(&mut s, f.len() as u32);
            s.extend_from_slice(f);
        }
        Self::push_tail(&mut s, pose, scale, Kind::Convex, flags);
        self.shapes.push(s);
    }

    fn add_mesh(&mut self, tris: Vec<[V3; 3]>, pose: Iso, scale: Option<(V3, [f32; 4])>, flags: u8) {
        let mesh_idx = self.meshes.len() as u32;
        self.meshes.push(tris);
        let mut s = Vec::new();
        s.push(4); // Mesh
        Self::push_u32(&mut s, mesh_idx);
        Self::push_tail(&mut s, pose, scale, Kind::Mesh, flags);
        self.shapes.push(s);
    }

    fn add_sphere(&mut self, radius: f32, pose: Iso, flags: u8) {
        let mut s = Vec::new();
        s.push(0); // Sphere
        Self::push_f32(&mut s, radius);
        Self::push_tail(&mut s, pose, None, Kind::Sphere, flags);
        self.shapes.push(s);
    }

    fn add_capsule(&mut self, radius: f32, half: f32, pose: Iso, flags: u8) {
        let mut s = Vec::new();
        s.push(1); // Capsule
        Self::push_f32(&mut s, radius);
        Self::push_f32(&mut s, half);
        Self::push_tail(&mut s, pose, None, Kind::Capsule, flags);
        self.shapes.push(s);
    }

    fn add_height(
        &mut self,
        rows: usize,
        cols: usize,
        dx: f32,
        dz: f32,
        h: &[f32],
        holes: &[u8],
        pose: Iso,
        flags: u8,
    ) {
        let mut s = Vec::new();
        s.push(5); // Height
        Self::push_u32(&mut s, rows as u32);
        Self::push_u32(&mut s, cols as u32);
        Self::push_f32(&mut s, dx);
        Self::push_f32(&mut s, dz);
        Self::push_u32(&mut s, h.len() as u32);
        for &v in h {
            Self::push_f32(&mut s, v);
        }
        Self::push_u32(&mut s, holes.len() as u32);
        s.extend_from_slice(holes);
        Self::push_tail(&mut s, pose, None, Kind::HeightField, flags);
        self.shapes.push(s);
    }

    fn build(self) -> Geometry {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"WFG2");
        Self::push_u32(&mut buf, 0); // skipped
        Self::push_u32(&mut buf, self.meshes.len() as u32);
        for m in &self.meshes {
            Self::push_u32(&mut buf, m.len() as u32);
            for tri in m {
                for &v in tri {
                    Self::push_v3(&mut buf, v);
                }
            }
        }
        Self::push_u32(&mut buf, self.shapes.len() as u32);
        for s in self.shapes {
            buf.extend_from_slice(&s);
        }
        let snap = GeometrySnap::from_bytes(&buf).expect("valid WFG2 test buffer");
        Geometry::from_snap(snap)
    }
}

#[test]
fn level_bounds_empty_returns_none_and_nonempty_returns_union() {
    let empty = LandscapeGeometryBuilder::new().build();
    assert!(level_bounds(&empty).is_none());

    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-10.0, -2.0, 5.0], [4.0, 6.0, 15.0]);
    b.add_static_box([12.0, 0.0, -8.0], [20.0, 12.0, 2.0]);
    let geom = b.build();

    let (lo, hi) = level_bounds(&geom).expect("non-empty geometry must have level bounds");
    assert_eq!(lo, [-10.0, -2.0, -8.0]);
    assert_eq!(hi, [20.0, 12.0, 15.0]);
}

#[test]
fn tile_bounds_and_tiles_in_bounds_grid_math() {
    let origin = [-10.0, 0.0, -20.0];
    let (lo, hi) = tile_bounds(origin, TileCoord { tx: 2, tz: -1 }, 20.0, 1.5);
    assert!((lo[0] - 28.5).abs() < 1e-4, "lo.x={}", lo[0]);
    assert!((hi[0] - 51.5).abs() < 1e-4, "hi.x={}", hi[0]);
    assert!((lo[2] - (-41.5)).abs() < 1e-4, "lo.z={}", lo[2]);
    assert!((hi[2] - (-18.5)).abs() < 1e-4, "hi.z={}", hi[2]);
    assert!(lo[1].is_finite() && hi[1].is_finite() && lo[1] < -1000.0 && hi[1] > 1000.0);

    // Exact 2x1 tile span [0, 40] x [0, 20] from origin [0, 0, 0] with tile_size 20.0
    let tiles = tiles_in_bounds([0.0, 0.0, 0.0], [0.0, -5.0, 0.0], [40.0, 10.0, 20.0], 20.0);
    assert_eq!(
        tiles,
        vec![TileCoord { tx: 0, tz: 0 }, TileCoord { tx: 1, tz: 0 }]
    );

    // Negative coordinates spanning tile boundary
    let neg_tiles =
        tiles_in_bounds([0.0, 0.0, 0.0], [-5.0, 0.0, -25.0], [5.0, 0.0, -15.0], 20.0);
    assert_eq!(
        neg_tiles,
        vec![
            TileCoord { tx: -1, tz: -2 },
            TileCoord { tx: 0, tz: -2 },
            TileCoord { tx: -1, tz: -1 },
            TileCoord { tx: 0, tz: -1 },
        ]
    );
}

#[test]
fn rotated_scaled_boxes_preserve_diagonal_doorway_gap() {
    // Two long thin walls rotated 45 deg around Y, separated by a 1.4 m doorway at the origin.
    // Because each wall is 6 m long along local X and rotated 45 deg, their world AABBs heavily
    // overlap around (0, 1, 0) — an AABB approximation would completely seal the doorway.
    let q45 = quat_y(std::f32::consts::FRAC_PI_4);
    let offset = 3.7_f32 * std::f32::consts::FRAC_1_SQRT_2; // center-to-doorway = 3.0 + 0.7 = 3.7 m along wall axis
    let mut b = Wfg2Builder::default();
    // Wall 1: local half [1.5, 2.0, 0.25] scaled by [2.0, 1.0, 1.0] -> true half [3.0, 2.0, 0.25]
    b.add_box(
        [1.5, 2.0, 0.25],
        Iso { q: q45, p: [-offset, 2.0, offset] },
        Some(([2.0, 1.0, 1.0], [0.0, 0.0, 0.0, 1.0])),
        FLAG_SIMULATION | FLAG_SCENE_QUERY,
    );
    // Wall 2: opposite side of the 1.4 m doorway
    b.add_box(
        [3.0, 2.0, 0.25],
        Iso { q: q45, p: [offset, 2.0, -offset] },
        None,
        FLAG_SIMULATION | FLAG_SCENE_QUERY,
    );
    let geom = b.build();

    let soup = triangulate_region(&geom, [-10.0, -1.0, -10.0], [10.0, 5.0, 10.0]);
    assert_soup_valid(&soup);
    assert_eq!(soup.indices.len(), 24, "two OBBs must emit exactly 24 triangles");

    // Walk ray straight through the diagonal doorway (along +X/+Z through the origin): must be clear!
    assert!(
        !seg_hits_soup(&soup, [-3.0, 1.0, -3.0], [3.0, 1.0, 3.0]),
        "doorway center ray must pass cleanly between rotated OBB walls"
    );
    // Walk ray parallel, shifted 0.55 m toward Wall 2 (still inside 0.70 m half-gap): must be clear!
    let shift = 0.55 * std::f32::consts::FRAC_1_SQRT_2;
    assert!(
        !seg_hits_soup(&soup, [-3.0 + shift, 1.0, -3.0 - shift], [3.0 + shift, 1.0, 3.0 - shift]),
        "ray 0.55 m off center inside 1.4 m doorway must stay clear"
    );
    // Walk ray shifted 1.2 m toward Wall 2 (into solid wall): MUST hit Wall 2!
    let hit_shift = 1.2 * std::f32::consts::FRAC_1_SQRT_2;
    assert!(
        seg_hits_soup(
            &soup,
            [-3.0 + hit_shift, 1.0, -3.0 - hit_shift],
            [3.0 + hit_shift, 1.0, 3.0 - hit_shift]
        ),
        "ray hitting the rotated wall must intersect triangulated OBB"
    );
}

#[test]
fn rotated_convex_walls_preserve_doorway_and_outward_winding() {
    let q45 = quat_y(std::f32::consts::FRAC_PI_4);
    // Unit box as a convex hull, with intentionally reversed winding on one face to verify outward check.
    let verts = [
        [-3.0, -2.0, -0.25],
        [3.0, -2.0, -0.25],
        [3.0, 2.0, -0.25],
        [-3.0, 2.0, -0.25],
        [-3.0, -2.0, 0.25],
        [3.0, -2.0, 0.25],
        [3.0, 2.0, 0.25],
        [-3.0, 2.0, 0.25],
    ];
    let faces = vec![
        vec![0, 1, 2, 3], // intentionally inward CW on -Z
        vec![4, 5, 6, 7], // +Z
        vec![0, 1, 5, 4], // -Y
        vec![3, 7, 6, 2], // +Y
        vec![0, 4, 7, 3], // -X
        vec![1, 2, 6, 5], // +X
    ];
    let offset = 3.7_f32 * std::f32::consts::FRAC_1_SQRT_2;
    let mut b = Wfg2Builder::default();
    b.add_convex(
        &verts,
        &faces,
        Iso { q: q45, p: [-offset, 2.0, offset] },
        None,
        FLAG_SIMULATION | FLAG_SCENE_QUERY,
    );
    b.add_convex(
        &verts,
        &faces,
        Iso { q: q45, p: [offset, 2.0, -offset] },
        None,
        FLAG_SIMULATION | FLAG_SCENE_QUERY,
    );
    let geom = b.build();

    let soup = triangulate_region(&geom, [-10.0, -1.0, -10.0], [10.0, 5.0, 10.0]);
    assert_soup_valid(&soup);
    assert_eq!(soup.indices.len(), 24, "two convex boxes must fan-triangulate to 24 tris");
    assert!(
        !seg_hits_soup(&soup, [-3.0, 1.0, -3.0], [3.0, 1.0, 3.0]),
        "doorway between rotated convex hulls must stay open"
    );

    // Check outward winding on a single convex hull centered at origin: dot(normal, v0) > 0 for every tri.
    let mut single = Wfg2Builder::default();
    single.add_convex(
        &verts,
        &faces,
        Iso { q: q45, p: [0.0, 0.0, 0.0] },
        None,
        FLAG_SIMULATION,
    );
    let single_soup = triangulate_region(&single.build(), [-5.0, -5.0, -5.0], [5.0, 5.0, 5.0]);
    assert_eq!(single_soup.indices.len(), 12);
    for &[i0, i1, i2] in &single_soup.indices {
        let a = single_soup.verts[i0 as usize];
        let b = single_soup.verts[i1 as usize];
        let c = single_soup.verts[i2 as usize];
        let n = cross(sub(b, a), sub(c, a));
        assert!(
            dot(n, a) > 0.0,
            "convex face normal must point outward, got dot={}",
            dot(n, a)
        );
    }
}

#[test]
fn mesh_filters_nan_and_degenerate_tris_and_applies_world_transform() {
    let mut b = Wfg2Builder::default();
    let tris = vec![
        // Valid floor triangle in local space
        [[0.0, 0.0, 0.0], [0.0, 0.0, 2.0], [2.0, 0.0, 0.0]],
        // Degenerate collinear triangle
        [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]],
        // Non-finite triangle
        [[f32::NAN, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]],
    ];
    b.add_mesh(
        tris,
        Iso { q: [0.0, 0.0, 0.0, 1.0], p: [5.0, 1.0, -3.0] },
        Some(([2.0, 1.0, 2.0], [0.0, 0.0, 0.0, 1.0])),
        FLAG_SIMULATION,
    );
    let geom = b.build();

    let soup = triangulate_region(&geom, [-10.0, -10.0, -10.0], [20.0, 10.0, 20.0]);
    assert_soup_valid(&soup);
    assert_eq!(soup.indices.len(), 1, "only the single valid triangle must remain");
    let [i0, i1, i2] = soup.indices[0];
    assert_eq!(soup.verts[i0 as usize], [5.0, 1.0, -3.0]);
    assert_eq!(soup.verts[i1 as usize], [5.0, 1.0, 1.0]);
    assert_eq!(soup.verts[i2 as usize], [9.0, 1.0, -3.0]);
}

#[test]
fn capsule_sphere_and_height_triangulate_with_outward_normals_and_holes() {
    // 1. Capsule rotated 90 deg around Z: local X axis becomes world Y axis -> pillar y in [-2, +2]
    let qz90 = [0.0, 0.0, std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2];
    let mut cap_b = Wfg2Builder::default();
    let cap_center = [10.0, 0.0, 0.0];
    cap_b.add_capsule(0.5, 1.5, Iso { q: qz90, p: cap_center }, FLAG_SIMULATION);
    let cap_soup = triangulate_region(&cap_b.build(), [0.0, -10.0, -10.0], [20.0, 10.0, 10.0]);
    assert_soup_valid(&cap_soup);
    let min_y = cap_soup.verts.iter().map(|v| v[1]).fold(f32::MAX, f32::min);
    let max_y = cap_soup.verts.iter().map(|v| v[1]).fold(f32::MIN, f32::max);
    assert!((min_y - (-2.0)).abs() < 1e-3 && (max_y - 2.0).abs() < 1e-3, "min_y={min_y}, max_y={max_y}");
    for &[i0, i1, i2] in &cap_soup.indices {
        let a = cap_soup.verts[i0 as usize];
        let b = cap_soup.verts[i1 as usize];
        let c = cap_soup.verts[i2 as usize];
        let n = cross(sub(b, a), sub(c, a));
        let centroid = [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0, (a[2] + b[2] + c[2]) / 3.0];
        assert!(dot(n, sub(centroid, cap_center)) > 0.0, "capsule tri normal must face outward");
    }

    // 2. Sphere of radius 2.0 at (20, 3, -4)
    let mut sph_b = Wfg2Builder::default();
    let sph_center = [20.0, 3.0, -4.0];
    sph_b.add_sphere(2.0, Iso { q: [0.0, 0.0, 0.0, 1.0], p: sph_center }, FLAG_SIMULATION);
    let sph_soup = triangulate_region(&sph_b.build(), [15.0, -5.0, -10.0], [25.0, 10.0, 5.0]);
    assert_soup_valid(&sph_soup);
    for &v in &sph_soup.verts {
        let d = sub(v, sph_center);
        let r = dot(d, d).sqrt();
        assert!((r - 2.0).abs() < 1e-3, "sphere vertex radius mismatch: {r}");
    }
    for &[i0, i1, i2] in &sph_soup.indices {
        let a = sph_soup.verts[i0 as usize];
        let b = sph_soup.verts[i1 as usize];
        let c = sph_soup.verts[i2 as usize];
        let n = cross(sub(b, a), sub(c, a));
        assert!(dot(n, sub(a, sph_center)) > 0.0, "sphere tri normal must face outward");
    }

    // 3. 3x3 HeightField with 1 hole at (2, 2) -> 4 cells minus 1 = 3 cells = 6 upward triangles
    let mut hf_b = Wfg2Builder::default();
    let heights = [0.0, 0.5, 1.0, 0.2, 0.6, 1.1, 0.4, 0.8, 1.2];
    let mut holes = [0u8; 9];
    holes[8] = 1; // (r=2, c=2) is a hole -> skips cell (1, 1)
    hf_b.add_height(
        3,
        3,
        2.0,
        3.0,
        &heights,
        &holes,
        Iso { q: [0.0, 0.0, 0.0, 1.0], p: [0.0, 1.0, 0.0] },
        FLAG_SIMULATION,
    );
    let hf_soup = triangulate_region(&hf_b.build(), [-5.0, -5.0, -5.0], [10.0, 10.0, 10.0]);
    assert_soup_valid(&hf_soup);
    assert_eq!(hf_soup.indices.len(), 6, "3 non-hole cells must produce 6 triangles");
    for &[i0, i1, i2] in &hf_soup.indices {
        let a = hf_soup.verts[i0 as usize];
        let b = hf_soup.verts[i1 as usize];
        let c = hf_soup.verts[i2 as usize];
        let n = cross(sub(b, a), sub(c, a));
        assert!(n[1] > 0.0, "heightfield triangle normal must point upward (+Y), got {n:?}");
    }
}

#[test]
fn triangulate_region_filters_spatially_and_skips_non_solid_query_volumes() {
    let mut b = Wfg2Builder::default();
    // Solid box inside region A: [0..4, 0..4, 0..4]
    b.add_box(
        [2.0, 2.0, 2.0],
        Iso { q: [0.0, 0.0, 0.0, 1.0], p: [2.0, 2.0, 2.0] },
        None,
        FLAG_SIMULATION | FLAG_SCENE_QUERY,
    );
    // Non-solid query-only trigger volume inside region A (must be excluded)
    b.add_box(
        [1.0, 1.0, 1.0],
        Iso { q: [0.0, 0.0, 0.0, 1.0], p: [2.0, 2.0, 2.0] },
        None,
        FLAG_SCENE_QUERY,
    );
    // Far solid box outside region A: [50..54, 0..4, 50..54]
    b.add_box(
        [2.0, 2.0, 2.0],
        Iso { q: [0.0, 0.0, 0.0, 1.0], p: [52.0, 2.0, 52.0] },
        None,
        FLAG_SIMULATION | FLAG_SCENE_QUERY,
    );
    let geom = b.build();

    let soup = triangulate_region(&geom, [-1.0, -1.0, -1.0], [10.0, 10.0, 10.0]);
    assert_soup_valid(&soup);
    assert_eq!(soup.indices.len(), 12, "only the single solid box in region A must be triangulated");
    assert!(
        soup.verts.iter().all(|v| v[0] <= 4.1 && v[2] <= 4.1),
        "far box vertices leaked into region A soup"
    );
}


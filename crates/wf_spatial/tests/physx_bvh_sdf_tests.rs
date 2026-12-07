use wf_spatial::physx::{
    Capsule, ClosestSurface, Geometry, GeometrySnap, Iso, Kind, FLAG_SCENE_QUERY,
};

struct Wfg2Builder {
    meshes: Vec<Vec<[[f32; 3]; 3]>>,
    shapes: Vec<Vec<u8>>,
}

impl Wfg2Builder {
    fn new() -> Self {
        Self { meshes: Vec::new(), shapes: Vec::new() }
    }

    fn add_mesh_data(&mut self, tris: Vec<[[f32; 3]; 3]>) -> u32 {
        let id = self.meshes.len() as u32;
        self.meshes.push(tris);
        id
    }

    fn push_tail(
        buf: &mut Vec<u8>,
        pose: Iso,
        scale: Option<([f32; 3], [f32; 4])>,
        kind: Kind,
    ) {
        for c in pose.q { buf.extend_from_slice(&c.to_le_bytes()); }
        for c in pose.p { buf.extend_from_slice(&c.to_le_bytes()); }
        match scale {
            Some((sc, r)) => {
                buf.push(1);
                for c in sc { buf.extend_from_slice(&c.to_le_bytes()); }
                for c in r { buf.extend_from_slice(&c.to_le_bytes()); }
            }
            None => buf.push(0),
        }
        // lo, hi placeholders (recomputed by Geometry::from_snap -> from_shapes)
        for _ in 0..6 { buf.extend_from_slice(&0.0f32.to_le_bytes()); }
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
        buf.push(FLAG_SCENE_QUERY);
        for _ in 0..4 { buf.extend_from_slice(&0u32.to_le_bytes()); }
    }

    fn add_box(&mut self, half: [f32; 3], pose: Iso) {
        let mut buf = Vec::new();
        buf.push(2);
        for c in half { buf.extend_from_slice(&c.to_le_bytes()); }
        Self::push_tail(&mut buf, pose, None, Kind::Box);
        self.shapes.push(buf);
    }

    fn add_sphere(&mut self, radius: f32, pose: Iso) {
        let mut buf = Vec::new();
        buf.push(0);
        buf.extend_from_slice(&radius.to_le_bytes());
        Self::push_tail(&mut buf, pose, None, Kind::Sphere);
        self.shapes.push(buf);
    }

    fn add_capsule(&mut self, radius: f32, half: f32, pose: Iso) {
        let mut buf = Vec::new();
        buf.push(1);
        buf.extend_from_slice(&radius.to_le_bytes());
        buf.extend_from_slice(&half.to_le_bytes());
        Self::push_tail(&mut buf, pose, None, Kind::Capsule);
        self.shapes.push(buf);
    }

    fn add_convex(
        &mut self,
        planes: &[[f32; 4]],
        verts: &[[f32; 3]],
        faces: &[Vec<u8>],
        pose: Iso,
        scale: Option<([f32; 3], [f32; 4])>,
        lo: [f32; 3],
        hi: [f32; 3],
    ) {
        let mut buf = Vec::new();
        buf.push(3);
        buf.extend_from_slice(&(planes.len() as u32).to_le_bytes());
        for pl in planes {
            for c in pl { buf.extend_from_slice(&c.to_le_bytes()); }
        }
        buf.extend_from_slice(&(verts.len() as u32).to_le_bytes());
        for v in verts {
            for c in v { buf.extend_from_slice(&c.to_le_bytes()); }
        }
        buf.extend_from_slice(&(faces.len() as u32).to_le_bytes());
        for f in faces {
            buf.extend_from_slice(&(f.len() as u32).to_le_bytes());
            buf.extend_from_slice(f);
        }
        for c in pose.q { buf.extend_from_slice(&c.to_le_bytes()); }
        for c in pose.p { buf.extend_from_slice(&c.to_le_bytes()); }
        match scale {
            Some((sc, r)) => {
                buf.push(1);
                for c in sc { buf.extend_from_slice(&c.to_le_bytes()); }
                for c in r { buf.extend_from_slice(&c.to_le_bytes()); }
            }
            None => buf.push(0),
        }
        for c in lo { buf.extend_from_slice(&c.to_le_bytes()); }
        for c in hi { buf.extend_from_slice(&c.to_le_bytes()); }
        buf.push(4); // Kind::Convex
        buf.push(0);
        buf.push(FLAG_SCENE_QUERY);
        for _ in 0..4 { buf.extend_from_slice(&0u32.to_le_bytes()); }
        self.shapes.push(buf);
    }

    fn add_mesh_shape(
        &mut self,
        mesh_idx: u32,
        pose: Iso,
        scale: Option<([f32; 3], [f32; 4])>,
    ) {
        let mut buf = Vec::new();
        buf.push(4);
        buf.extend_from_slice(&mesh_idx.to_le_bytes());
        Self::push_tail(&mut buf, pose, scale, Kind::Mesh);
        self.shapes.push(buf);
    }

    fn add_height(
        &mut self,
        rows: u32,
        cols: u32,
        dx: f32,
        dz: f32,
        h: &[f32],
        holes: &[u8],
        pose: Iso,
    ) {
        let mut buf = Vec::new();
        buf.push(5);
        buf.extend_from_slice(&rows.to_le_bytes());
        buf.extend_from_slice(&cols.to_le_bytes());
        buf.extend_from_slice(&dx.to_le_bytes());
        buf.extend_from_slice(&dz.to_le_bytes());
        buf.extend_from_slice(&(h.len() as u32).to_le_bytes());
        for v in h { buf.extend_from_slice(&v.to_le_bytes()); }
        buf.extend_from_slice(&(holes.len() as u32).to_le_bytes());
        buf.extend_from_slice(holes);
        Self::push_tail(&mut buf, pose, None, Kind::HeightField);
        self.shapes.push(buf);
    }

    fn build(self) -> Geometry {
        let mut out = Vec::new();
        out.extend_from_slice(b"WFG2");
        out.extend_from_slice(&0u32.to_le_bytes()); // skipped
        out.extend_from_slice(&(self.meshes.len() as u32).to_le_bytes());
        for m in &self.meshes {
            out.extend_from_slice(&(m.len() as u32).to_le_bytes());
            for tri in m {
                for v in tri {
                    for c in v { out.extend_from_slice(&c.to_le_bytes()); }
                }
            }
        }
        out.extend_from_slice(&(self.shapes.len() as u32).to_le_bytes());
        for s in &self.shapes {
            out.extend_from_slice(s);
        }
        let snap = GeometrySnap::from_bytes(&out).expect("valid WFG2 synthetic snapshot");
        Geometry::from_snap(snap)
    }
}

const ID_Q: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

fn assert_vec3_near(actual: [f32; 3], expected: [f32; 3], tol: f32, ctx: &str) {
    for k in 0..3 {
        assert!(
            (actual[k] - expected[k]).abs() <= tol,
            "{ctx}: axis {k} mismatch: actual={actual:?}, expected={expected:?} (tol={tol})"
        );
    }
}

#[test]
fn closest_point_and_normal_exact_for_box_sphere_and_capsule() {
    let yaw90 = [0.0, std::f32::consts::FRAC_1_SQRT_2, 0.0, std::f32::consts::FRAC_1_SQRT_2];
    let mut b = Wfg2Builder::new();
    // Rotated box at (10, 1.5, 0): local half=(2.0, 1.5, 0.5) rotated 90 deg yaw => world X in [9.5, 10.5], Y in [0, 3], Z in [-2, 2].
    b.add_box([2.0, 1.5, 0.5], Iso { q: yaw90, p: [10.0, 1.5, 0.0] });
    // Sphere of radius 1.0 at (30, 2, 0).
    b.add_sphere(1.0, Iso { q: ID_Q, p: [30.0, 2.0, 0.0] });
    // Capsule (local X axis, half=1.5, radius=0.5) at (50, 2, 0) => axis from x=48.5 to x=51.5.
    b.add_capsule(0.5, 1.5, Iso { q: ID_Q, p: [50.0, 2.0, 0.0] });
    let g = b.build();

    // Box face query (-X face at x=9.5).
    let cs: ClosestSurface = g.closest_point_and_normal([8.0, 1.5, 0.0], 5.0).expect("box face hit");
    assert!((cs.dist - 1.5).abs() < 1e-3, "box face dist={}", cs.dist);
    assert_vec3_near(cs.point, [9.5, 1.5, 0.0], 1e-3, "box face point");
    assert_vec3_near(cs.normal, [-1.0, 0.0, 0.0], 1e-3, "box face normal");

    // Box edge/corner query outside (+X=10.5, +Z=2.0).
    let cs_edge = g.closest_point_and_normal([11.5, 1.5, 3.0], 5.0).expect("box edge hit");
    let inv_sqrt2 = std::f32::consts::FRAC_1_SQRT_2;
    assert!((cs_edge.dist - 2.0f32.sqrt()).abs() < 1e-3, "box edge dist={}", cs_edge.dist);
    assert_vec3_near(cs_edge.point, [10.5, 1.5, 2.0], 1e-3, "box edge point");
    assert_vec3_near(cs_edge.normal, [inv_sqrt2, 0.0, inv_sqrt2], 1e-3, "box edge normal");

    // Box interior query near -X face (x=9.6 => closest face x=9.5, dist=0, normal=-X).
    let cs_in = g.closest_point_and_normal([9.6, 1.5, 0.0], 5.0).expect("box interior hit");
    assert!(cs_in.dist.abs() < 1e-3, "box interior dist={}", cs_in.dist);
    assert_vec3_near(cs_in.point, [9.5, 1.5, 0.0], 1e-3, "box interior point");
    assert_vec3_near(cs_in.normal, [-1.0, 0.0, 0.0], 1e-3, "box interior normal");

    // Sphere exterior query.
    let cs_sph = g.closest_point_and_normal([30.0, 5.0, 0.0], 5.0).expect("sphere hit");
    assert!((cs_sph.dist - 2.0).abs() < 1e-3, "sphere dist={}", cs_sph.dist);
    assert_vec3_near(cs_sph.point, [30.0, 3.0, 0.0], 1e-3, "sphere point");
    assert_vec3_near(cs_sph.normal, [0.0, 1.0, 0.0], 1e-3, "sphere normal");

    // Capsule barrel query.
    let cs_cap_b = g.closest_point_and_normal([50.5, 2.0, 2.0], 5.0).expect("capsule barrel hit");
    assert!((cs_cap_b.dist - 1.5).abs() < 1e-3, "capsule barrel dist={}", cs_cap_b.dist);
    assert_vec3_near(cs_cap_b.point, [50.5, 2.0, 0.5], 1e-3, "capsule barrel point");
    assert_vec3_near(cs_cap_b.normal, [0.0, 0.0, 1.0], 1e-3, "capsule barrel normal");

    // Capsule endcap query along +X beyond x=51.5.
    let cs_cap_e = g.closest_point_and_normal([53.0, 2.0, 0.0], 5.0).expect("capsule endcap hit");
    assert!((cs_cap_e.dist - 1.0).abs() < 1e-3, "capsule endcap dist={}", cs_cap_e.dist);
    assert_vec3_near(cs_cap_e.point, [52.0, 2.0, 0.0], 1e-3, "capsule endcap point");
    assert_vec3_near(cs_cap_e.normal, [1.0, 0.0, 0.0], 1e-3, "capsule endcap normal");

    // Beyond max_dist returns None.
    assert!(g.closest_point_and_normal([20.0, 1.5, 0.0], 3.0).is_none());
}

#[test]
fn closest_point_and_normal_exact_for_convex_mesh_and_height() {
    let mut b = Wfg2Builder::new();

    // 1. Plane-only Convex cube [-1, 1]^3 at (10, 1, 0).
    let cube_planes = [
        [1.0, 0.0, 0.0, -1.0],
        [-1.0, 0.0, 0.0, -1.0],
        [0.0, 1.0, 0.0, -1.0],
        [0.0, -1.0, 0.0, -1.0],
        [0.0, 0.0, 1.0, -1.0],
        [0.0, 0.0, -1.0, -1.0],
    ];
    b.add_convex(
        &cube_planes,
        &[],
        &[],
        Iso { q: ID_Q, p: [10.0, 1.0, 0.0] },
        None,
        [-1.0; 3],
        [1.0; 3],
    );

    // 2. Plane-only acute tetrahedron / wedge at (30, 0, 0):
    //    x >= 0, y >= 0, z >= 0, and slanted plane (2x + y + z <= 2).
    let inv_s6 = 1.0 / 6.0f32.sqrt();
    let tet_planes = [
        [-1.0, 0.0, 0.0, 0.0],
        [0.0, -1.0, 0.0, 0.0],
        [0.0, 0.0, -1.0, 0.0],
        [2.0 * inv_s6, inv_s6, inv_s6, -2.0 * inv_s6],
    ];
    b.add_convex(
        &tet_planes,
        &[],
        &[],
        Iso { q: ID_Q, p: [30.0, 0.0, 0.0] },
        None,
        [0.0, 0.0, 0.0],
        [1.0, 2.0, 2.0],
    );

    // 3. Face-indexed Convex cube [-1, 1]^3 at (50, 1, 0) with non-uniform scale (1, 1, 3) => Z in [-3, 3].
    let cube_verts = [
        [-1.0, -1.0, -1.0],
        [1.0, -1.0, -1.0],
        [1.0, 1.0, -1.0],
        [-1.0, 1.0, -1.0],
        [-1.0, -1.0, 1.0],
        [1.0, -1.0, 1.0],
        [1.0, 1.0, 1.0],
        [-1.0, 1.0, 1.0],
    ];
    let cube_faces = vec![
        vec![0, 3, 2, 1],
        vec![4, 5, 6, 7],
        vec![0, 1, 5, 4],
        vec![2, 3, 7, 6],
        vec![1, 2, 6, 5],
        vec![0, 4, 7, 3],
    ];
    b.add_convex(
        &cube_planes,
        &cube_verts,
        &cube_faces,
        Iso { q: ID_Q, p: [50.0, 1.0, 0.0] },
        Some(([1.0, 1.0, 3.0], ID_Q)),
        [-1.0; 3],
        [1.0; 3],
    );

    // 4. Non-uniformly scaled slanted Mesh at (70, 0, 0):
    //    Local triangle in XZ plane? Better: vertical slanted wall in XZ from (0,0,0) to (1,0,1), height Y in [0,2],
    //    stretched by scale=(1, 1, 3) => world wall segment from (70, y, 0) to (71, y, 3).
    let slanted_wall = b.add_mesh_data(vec![
        [[0.0, 0.0, 0.0], [1.0, 0.0, 1.0], [1.0, 2.0, 1.0]],
        [[0.0, 0.0, 0.0], [1.0, 2.0, 1.0], [0.0, 2.0, 0.0]],
    ]);
    b.add_mesh_shape(
        slanted_wall,
        Iso { q: ID_Q, p: [70.0, 0.0, 0.0] },
        Some(([1.0, 1.0, 3.0], ID_Q)),
    );

    // 5. Heightfield at (90, 0, 0): 3x3 grid, dx=1, dz=1, sloped ramp y = x (0, 1, 2), with a hole at (r=2, c=2).
    //    Row-major r*cols + c: r=0 -> y=0, r=1 -> y=1, r=2 -> y=2.
    let h = vec![
        0.0, 0.0, 0.0,
        1.0, 1.0, 1.0,
        2.0, 2.0, 2.0,
    ];
    let holes = vec![
        0, 0, 0,
        0, 0, 0,
        0, 0, 1, // cell (r=1, c=1) has hole corner at (2,2)
    ];
    b.add_height(3, 3, 1.0, 1.0, &h, &holes, Iso { q: ID_Q, p: [90.0, 0.0, 0.0] });

    let g = b.build();

    // --- Verify plane-only Convex cube ---
    let cs_cf = g.closest_point_and_normal([10.0, 1.0, 3.0], 5.0).expect("convex face");
    assert!((cs_cf.dist - 2.0).abs() < 1e-3, "convex face dist={}", cs_cf.dist);
    assert_vec3_near(cs_cf.point, [10.0, 1.0, 1.0], 1e-3, "convex face point");
    assert_vec3_near(cs_cf.normal, [0.0, 0.0, 1.0], 1e-3, "convex face normal");

    // 3D corner of plane-only Convex cube: (12, 3, 2) -> closest corner (11, 2, 1), dist = sqrt(3).
    let cs_cc = g.closest_point_and_normal([12.0, 3.0, 2.0], 5.0).expect("convex corner");
    let inv_s3 = 1.0 / 3.0f32.sqrt();
    assert!((cs_cc.dist - 3.0f32.sqrt()).abs() < 1e-3, "convex corner dist={}", cs_cc.dist);
    assert_vec3_near(cs_cc.point, [11.0, 2.0, 1.0], 1e-3, "convex corner point");
    assert_vec3_near(cs_cc.normal, [inv_s3, inv_s3, inv_s3], 1e-3, "convex corner normal");

    // Interior of plane-only Convex cube near -Y face (y=0.1 => y=0 face, normal -Y, dist=0).
    let cs_ci = g.closest_point_and_normal([10.0, 0.1, 0.0], 5.0).expect("convex interior");
    assert!(cs_ci.dist.abs() < 1e-3, "convex interior dist={}", cs_ci.dist);
    assert_vec3_near(cs_ci.point, [10.0, 0.0, 0.0], 1e-3, "convex interior point");
    assert_vec3_near(cs_ci.normal, [0.0, -1.0, 0.0], 1e-3, "convex interior normal");

    // --- Verify acute tetrahedron vertex (30 + 1, 0, 0) = (31, 0, 0) ---
    let cs_tet = g.closest_point_and_normal([32.0, -1.0, -1.0], 5.0).expect("tet acute vertex");
    assert!((cs_tet.dist - 3.0f32.sqrt()).abs() < 1e-3, "tet vertex dist={}", cs_tet.dist);
    assert_vec3_near(cs_tet.point, [31.0, 0.0, 0.0], 1e-3, "tet vertex point");
    assert_vec3_near(cs_tet.normal, [inv_s3, -inv_s3, -inv_s3], 1e-3, "tet vertex normal");

    // --- Verify face-indexed non-uniformly scaled Convex cube ---
    let cs_fc = g.closest_point_and_normal([52.0, 1.0, 4.0], 5.0).expect("scaled convex edge");
    let inv_s2 = std::f32::consts::FRAC_1_SQRT_2;
    assert!((cs_fc.dist - 2.0f32.sqrt()).abs() < 1e-3, "scaled convex dist={}", cs_fc.dist);
    assert_vec3_near(cs_fc.point, [51.0, 1.0, 3.0], 1e-3, "scaled convex point");
    assert_vec3_near(cs_fc.normal, [inv_s2, 0.0, inv_s2], 1e-3, "scaled convex normal");

    // --- Verify non-uniformly scaled Mesh (both sides of two-sided wall) ---
    // Wall segment in world XZ: from (70, 0) to (71, 3). Direction = (1, 0, 3), unit normal = (3, 0, -1)/sqrt(10).
    let inv_s10 = 1.0 / 10.0f32.sqrt();
    let mid_wall = [70.5, 1.0, 1.5];
    let n_pos = [3.0 * inv_s10, 0.0, -inv_s10];
    let probe_pos = [mid_wall[0] + n_pos[0] * 1.2, 1.0, mid_wall[2] + n_pos[2] * 1.2];
    let cs_m1 = g.closest_point_and_normal(probe_pos, 5.0).expect("mesh +side");
    assert!((cs_m1.dist - 1.2).abs() < 1e-3, "mesh +side dist={}", cs_m1.dist);
    assert_vec3_near(cs_m1.point, mid_wall, 1e-3, "mesh +side point");
    assert_vec3_near(cs_m1.normal, n_pos, 1e-3, "mesh +side normal");

    let probe_neg = [mid_wall[0] - n_pos[0] * 1.2, 1.0, mid_wall[2] - n_pos[2] * 1.2];
    let cs_m2 = g.closest_point_and_normal(probe_neg, 5.0).expect("mesh -side");
    assert!((cs_m2.dist - 1.2).abs() < 1e-3, "mesh -side dist={}", cs_m2.dist);
    assert_vec3_near(cs_m2.point, mid_wall, 1e-3, "mesh -side point");
    assert_vec3_near(cs_m2.normal, [-n_pos[0], 0.0, -n_pos[2]], 1e-3, "mesh -side normal");

    // --- Verify Heightfield ramp y = x - 90 ---
    // Point at (90.5, 1.5, 0.5) is 1.0m vertically above ramp point (90.5, 0.5, 0.5).
    // Perpendicular distance to 45 deg ramp y = x - 90 is 1.0 * cos(45) = 1/sqrt(2),
    // closest point is (91.0, 1.0, 0.5), normal is (-1/sqrt(2), 1/sqrt(2), 0).
    let cs_hf = g.closest_point_and_normal([90.5, 1.5, 0.5], 5.0).expect("heightfield ramp");
    assert!((cs_hf.dist - inv_s2).abs() < 1e-3, "heightfield dist={}", cs_hf.dist);
    assert_vec3_near(cs_hf.point, [91.0, 1.0, 0.5], 1e-3, "heightfield point");
    assert_vec3_near(cs_hf.normal, [-inv_s2, inv_s2, 0.0], 1e-3, "heightfield normal");

    // Underground under ramp: (90.5, 0.1, 0.5) => dist=0, point=(90.5, 0.5, 0.5), upward ramp normal.
    let cs_hf_in = g.closest_point_and_normal([90.5, 0.1, 0.5], 5.0).expect("heightfield underground");
    assert!(cs_hf_in.dist.abs() < 1e-3, "heightfield underground dist={}", cs_hf_in.dist);
    assert_vec3_near(cs_hf_in.point, [90.5, 0.5, 0.5], 1e-3, "heightfield underground point");
    assert_vec3_near(cs_hf_in.normal, [-inv_s2, inv_s2, 0.0], 1e-3, "heightfield underground normal");

    // Hole cell (r=1, c=1) covers x in [91, 92], z in [1, 2]; probe at (91.8, 1.8, 1.8) with tight max_dist=0.3
    // must NOT treat the hole as solid ground.
    assert!(
        g.closest_point_and_normal([91.8, 1.8, 1.8], 0.3).is_none(),
        "heightfield hole cell must not return solid surface"
    );
}

#[test]
fn clearance_gradient_xz_points_strictly_away_from_nearest_wall_in_narrow_corridor() {
    let mut b = Wfg2Builder::new();
    // Narrow corridor: floor at y=0, ceiling at y=3, left wall at x=-0.7, right wall at x=+0.7 (1.4m wide).
    b.add_box([4.0, 0.2, 10.0], Iso { q: ID_Q, p: [0.0, -0.2, 0.0] });
    b.add_box([4.0, 0.2, 10.0], Iso { q: ID_Q, p: [0.0, 3.2, 0.0] });
    b.add_box([0.2, 1.5, 10.0], Iso { q: ID_Q, p: [-0.9, 1.5, 0.0] }); // inner face at x = -0.7
    b.add_box([0.2, 1.5, 10.0], Iso { q: ID_Q, p: [0.9, 1.5, 0.0] });  // inner face at x = +0.7

    // Diagonal wall corridor rotated 45 deg around Y at (20, 0, 0): inner face normal (-1, 0, -1)/sqrt(2).
    let yaw45 = [0.0, (std::f32::consts::FRAC_PI_8).sin(), 0.0, (std::f32::consts::FRAC_PI_8).cos()];
    b.add_box([0.2, 1.5, 6.0], Iso { q: yaw45, p: [20.0, 1.5, 0.0] });
    let g = b.build();

    // Near +X wall (x=0.35 => 0.35m from +X wall, 1.0m from floor): gradient must be [-1, 0].
    let grad_r = g.clearance_gradient_xz([0.35, 1.0, 0.0], 2.0);
    assert!((grad_r[0] - (-1.0)).abs() < 1e-3 && grad_r[1].abs() < 1e-3, "grad_r={grad_r:?}");
    assert!((g.point_distance([0.35, 1.0, 0.0], 2.0) - 0.35).abs() < 1e-3);

    // Near -X wall (x=-0.45 => 0.25m from -X wall): gradient must be [+1, 0].
    let grad_l = g.clearance_gradient_xz([-0.45, 1.0, 2.0], 2.0);
    assert!((grad_l[0] - 1.0).abs() < 1e-3 && grad_l[1].abs() < 1e-3, "grad_l={grad_l:?}");
    assert!((g.point_distance([-0.45, 1.0, 2.0], 2.0) - 0.25).abs() < 1e-3);

    // Beyond max_dist: returns [0, 0] and max_dist.
    let grad_far = g.clearance_gradient_xz([0.35, 1.0, 0.0], 0.2);
    assert_eq!(grad_far, [0.0, 0.0]);
    assert!((g.point_distance([0.35, 1.0, 0.0], 0.2) - 0.2).abs() < 1e-6);

    // Diagonal wall at (20, 1.5, 0) rotated +45 deg around Y: local +X maps to (+cos45, 0, -sin45).
    // Probe shifted along local -X -> (-cos45, 0, +sin45) from center => outward normal is (-cos45, 0, +sin45).
    let inv_s2 = std::f32::consts::FRAC_1_SQRT_2;
    let diag_probe = [20.0 - inv_s2 * 0.8, 1.5, inv_s2 * 0.8];
    let grad_d = g.clearance_gradient_xz(diag_probe, 2.0);
    assert!(
        (grad_d[0] - (-inv_s2)).abs() < 1e-3 && (grad_d[1] - inv_s2).abs() < 1e-3,
        "diagonal grad_d={grad_d:?}"
    );
}

fn build_floor_into(b: &mut Wfg2Builder, floor_y: f32, has_center_blocker: bool) {
    // Floor slab [-15, 15] x [-15, 15] at y = floor_y (thickness 0.4 below floor_y).
    b.add_box([15.0, 0.2, 15.0], Iso { q: ID_Q, p: [0.0, floor_y - 0.2, 0.0] });
    // Grid of perimeter pillars (40 shapes per floor to exercise SAH 3D BVH splitting).
    for i in -4..=4 {
        let z = i as f32 * 3.0;
        b.add_box([0.4, 1.5, 0.4], Iso { q: ID_Q, p: [-10.0, floor_y + 1.5, z] });
        b.add_box([0.4, 1.5, 0.4], Iso { q: ID_Q, p: [10.0, floor_y + 1.5, z] });
    }
    for i in -3..=3 {
        let x = i as f32 * 3.0;
        b.add_box([0.4, 1.5, 0.4], Iso { q: ID_Q, p: [x, floor_y + 1.5, -12.0] });
        b.add_box([0.4, 1.5, 0.4], Iso { q: ID_Q, p: [x, floor_y + 1.5, 12.0] });
    }
    // Interior wall only on floors where `has_center_blocker == true` (right across X=0, Z=0).
    if has_center_blocker {
        b.add_box([0.5, 1.5, 6.0], Iso { q: ID_Q, p: [0.0, floor_y + 1.5, 0.0] });
    }
}

#[test]
fn multistory_3d_bvh_isolates_stacked_floors_and_matches_single_floor_reference() {
    // 5 stacked floors at the exact same XZ footprint: y = 0, 12, 24, 36, 48.
    // Floor 1 (y=0) is open in the middle; Floor 2 (y=12) and Floor 4 (y=36) have walls across (0, y, 0).
    let mut multi = Wfg2Builder::new();
    build_floor_into(&mut multi, 0.0, false);
    build_floor_into(&mut multi, 12.0, true);
    build_floor_into(&mut multi, 24.0, false);
    build_floor_into(&mut multi, 36.0, true);
    build_floor_into(&mut multi, 48.0, false);
    let g_multi = multi.build();

    let mut ref_f1 = Wfg2Builder::new();
    build_floor_into(&mut ref_f1, 0.0, false);
    let g_f1 = ref_f1.build();

    let mut ref_f2 = Wfg2Builder::new();
    build_floor_into(&mut ref_f2, 12.0, true);
    let g_f2 = ref_f2.build();

    // Floor 1 center corridor must be completely clear despite Floor 2's wall directly above at the same XZ.
    assert!(g_multi.raycast([-5.0, 1.0, 0.0], [5.0, 1.0, 0.0]).is_none());
    assert!(!g_multi.blocked([-5.0, 1.0, 0.0], [5.0, 1.0, 0.0]));
    assert!(g_multi.capsule_sweep([-5.0, 0.1, 0.0], [5.0, 0.1, 0.0], Capsule::STANDING).is_none());

    // Floor 2 center corridor MUST hit the wall at x = -0.5.
    let (t2, n2) = g_multi.raycast_normal([-5.0, 13.0, 0.0], [5.0, 13.0, 0.0]).expect("floor 2 wall hit");
    assert!((t2 - 0.45).abs() < 1e-3, "floor 2 wall t={t2}");
    assert_vec3_near(n2, [-1.0, 0.0, 0.0], 1e-3, "floor 2 wall normal");
    assert!(g_multi.capsule_sweep([-5.0, 12.1, 0.0], [5.0, 12.1, 0.0], Capsule::STANDING).is_some());

    // Compare dense sweep of queries on Floor 1 and Floor 2 against single-floor reference geometries.
    for k in 0..40 {
        let x = -8.0 + (k as f32 * 0.41);
        let z = -8.0 + ((k * 7 % 40) as f32 * 0.41);
        let p1 = [x, 1.2, z];
        let p2 = [x, 13.2, z];

        let d_m1 = g_multi.point_distance(p1, 4.0);
        let d_r1 = g_f1.point_distance(p1, 4.0);
        assert!((d_m1 - d_r1).abs() < 1e-3, "floor 1 point_distance mismatch at {p1:?}: multi={d_m1} ref={d_r1}");

        let d_m2 = g_multi.point_distance(p2, 4.0);
        let d_r2 = g_f2.point_distance(p2, 4.0);
        assert!((d_m2 - d_r2).abs() < 1e-3, "floor 2 point_distance mismatch at {p2:?}: multi={d_m2} ref={d_r2}");

        let ray_end_1 = [x + 6.0, 1.2, z - 3.0];
        let r_m1 = g_multi.raycast(p1, ray_end_1);
        let r_r1 = g_f1.raycast(p1, ray_end_1);
        assert_eq!(r_m1.is_some(), r_r1.is_some(), "floor 1 raycast hit mismatch");
        if let (Some(a), Some(b)) = (r_m1, r_r1) {
            assert!((a - b).abs() < 1e-4, "floor 1 raycast t mismatch: {a} vs {b}");
        }

        let sw_m2 = g_multi.capsule_sweep([x, 12.1, z], [x + 4.0, 12.1, z], Capsule::STANDING);
        let sw_r2 = g_f2.capsule_sweep([x, 12.1, z], [x + 4.0, 12.1, z], Capsule::STANDING);
        assert_eq!(sw_m2.is_some(), sw_r2.is_some(), "floor 2 capsule_sweep mismatch");
        if let (Some(a), Some(b)) = (sw_m2, sw_r2) {
            assert!((a - b).abs() < 1e-4, "floor 2 capsule_sweep t mismatch: {a} vs {b}");
        }
    }

    // WFG2 roundtrip preserves exact query behavior on the multi-story BVH.
    let bytes = g_multi.export_snap().to_bytes();
    let restored = Geometry::from_snap(GeometrySnap::from_bytes(&bytes).expect("WFG2 decode"));
    assert_eq!(restored.shape_count(), g_multi.shape_count());
    assert!(restored.raycast([-5.0, 1.0, 0.0], [5.0, 1.0, 0.0]).is_none());
    let (rt2, rn2) = restored.raycast_normal([-5.0, 13.0, 0.0], [5.0, 13.0, 0.0]).expect("restored floor 2 hit");
    assert!((rt2 - t2).abs() < 1e-5);
    assert_vec3_near(rn2, n2, 1e-5, "restored normal");

    // Concurrent multi-thread exercise of thread-local scratch buffers.
    let g_arc = std::sync::Arc::new(restored);
    let handles: Vec<_> = (0..4)
        .map(|tid| {
            let g = g_arc.clone();
            std::thread::spawn(move || {
                for step in 0..200 {
                    let y = if (tid + step) % 2 == 0 { 1.0 } else { 13.0 };
                    let hit = g.capsule_sweep([-5.0, y, 0.0], [5.0, y, 0.0], Capsule::STANDING);
                    assert_eq!(hit.is_some(), y > 6.0);
                    let cs = g.closest_point_and_normal([-1.5, y + 0.5, 0.0], 4.0).expect("nearest surface");
                    assert!(cs.dist.is_finite() && cs.dist >= 0.0);
                }
            })
        })
        .collect();
    for h in handles {
        h.join().expect("worker thread panicked");
    }
}

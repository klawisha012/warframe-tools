//! Exact `Static World Collision` triangulation & tile grid for `Indoor NavMesh` (Contract 3, Spec #126).

use std::collections::{HashMap, HashSet};
use std::f32::consts::{FRAC_1_SQRT_2, TAU};

use crate::navmesh::types::{
    SolidBoxObb, SolidConvex, TileCoord, TriangleSoup, SOLID_CONVEX_MAX_PLANES,
};
use crate::physx::{scale_apply, GeomSnap, Geometry, Iso, ShapeInfo, ShapeSnap, FLAG_SIMULATION};

type V3 = [f32; 3];

const TILE_Y_EXTENT_M: f32 = 1.0e5;
const MIN_TRI_AREA2_SQ: f32 = 1e-12;

#[inline]
fn is_solid_info(info: &ShapeInfo) -> bool {
    info.flags == 0 || (info.flags & FLAG_SIMULATION) != 0
}

#[inline]
fn is_solid_shape(s: &ShapeSnap) -> bool {
    is_solid_info(&s.info)
}

#[inline]
fn is_finite_v3(v: V3) -> bool {
    v[0].is_finite() && v[1].is_finite() && v[2].is_finite()
}

#[inline]
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn normalize(v: V3) -> V3 {
    let len = dot(v, v).sqrt();
    if len > 1e-12 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 1.0, 0.0]
    }
}

#[inline]
fn xform(pose: Iso, scale: Option<(V3, [f32; 4])>, p: V3) -> V3 {
    let scaled = match scale {
        Some(sc) => scale_apply(sc, p),
        None => p,
    };
    pose.apply(scaled)
}

#[inline]
fn scale_flips_winding(scale: Option<(V3, [f32; 4])>) -> bool {
    matches!(scale, Some((sc, _)) if sc[0] * sc[1] * sc[2] < 0.0)
}

#[inline]
fn push_indexed_tri(soup: &mut TriangleSoup, i0: u32, i1: u32, i2: u32, flip: bool) {
    let (b_idx, c_idx) = if flip { (i2, i1) } else { (i1, i2) };
    let a = soup.verts[i0 as usize];
    let b = soup.verts[b_idx as usize];
    let c = soup.verts[c_idx as usize];
    let n = cross(sub(b, a), sub(c, a));
    if dot(n, n) > MIN_TRI_AREA2_SQ {
        soup.indices.push([i0, b_idx, c_idx]);
    }
}

pub fn level_bounds(geom: &Geometry) -> Option<(V3, V3)> {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    let mut found = false;
    for (info, s_lo, s_hi) in geom.shape_bounds() {
        if !is_solid_info(info) || !is_finite_v3(s_lo) || !is_finite_v3(s_hi) {
            continue;
        }
        if s_lo[0] > s_hi[0] || s_lo[1] > s_hi[1] || s_lo[2] > s_hi[2] {
            continue;
        }
        for k in 0..3 {
            lo[k] = lo[k].min(s_lo[k]);
            hi[k] = hi[k].max(s_hi[k]);
        }
        found = true;
    }
    found.then_some((lo, hi))
}

/// Returns only the `(tx, tz)` tiles touched by at least one solid static shape (zero-copy scan).
pub fn non_empty_tile_grid(geom: &Geometry, origin: V3, tile_size_m: f32) -> Vec<TileCoord> {
    if !tile_size_m.is_finite() || tile_size_m <= 0.0 || !origin[0].is_finite() || !origin[2].is_finite() {
        return Vec::new();
    }
    let mut set: HashSet<TileCoord> = HashSet::new();
    for (info, s_lo, s_hi) in geom.shape_bounds() {
        if !is_solid_info(info) || !is_finite_v3(s_lo) || !is_finite_v3(s_hi) {
            continue;
        }
        if s_lo[0] > s_hi[0] || s_lo[1] > s_hi[1] || s_lo[2] > s_hi[2] {
            continue;
        }
        let min_tx = ((s_lo[0] - origin[0]) / tile_size_m).floor() as i32;
        let max_tx = ((((s_hi[0] - origin[0]) / tile_size_m).ceil() as i32) - 1).max(min_tx);
        let min_tz = ((s_lo[2] - origin[2]) / tile_size_m).floor() as i32;
        let max_tz = ((((s_hi[2] - origin[2]) / tile_size_m).ceil() as i32) - 1).max(min_tz);
        for tz in min_tz..=max_tz {
            for tx in min_tx..=max_tx {
                set.insert(TileCoord { tx, tz });
            }
        }
    }
    let mut out: Vec<TileCoord> = set.into_iter().collect();
    out.sort_unstable_by_key(|c| (c.tz, c.tx));
    out
}

pub fn tile_bounds(
    origin: V3,
    coord: TileCoord,
    tile_size_m: f32,
    pad_m: f32,
) -> (V3, V3) {
    let pad = pad_m.max(0.0);
    let x0 = origin[0] + coord.tx as f32 * tile_size_m;
    let z0 = origin[2] + coord.tz as f32 * tile_size_m;
    let lo = [x0 - pad, origin[1] - TILE_Y_EXTENT_M, z0 - pad];
    let hi = [x0 + tile_size_m + pad, origin[1] + TILE_Y_EXTENT_M, z0 + tile_size_m + pad];
    (lo, hi)
}

pub fn tiles_in_bounds(
    origin: V3,
    lo: V3,
    hi: V3,
    tile_size_m: f32,
) -> Vec<TileCoord> {
    if !tile_size_m.is_finite()
        || tile_size_m <= 0.0
        || !origin[0].is_finite()
        || !origin[2].is_finite()
        || !lo[0].is_finite()
        || !lo[2].is_finite()
        || !hi[0].is_finite()
        || !hi[2].is_finite()
        || lo[0] > hi[0]
        || lo[2] > hi[2]
    {
        return Vec::new();
    }
    let min_tx = ((lo[0] - origin[0]) / tile_size_m).floor() as i32;
    let max_tx = ((((hi[0] - origin[0]) / tile_size_m).ceil() as i32) - 1).max(min_tx);
    let min_tz = ((lo[2] - origin[2]) / tile_size_m).floor() as i32;
    let max_tz = ((((hi[2] - origin[2]) / tile_size_m).ceil() as i32) - 1).max(min_tz);

    let mut out = Vec::with_capacity(((max_tx - min_tx + 1) * (max_tz - min_tz + 1)) as usize);
    for tz in min_tz..=max_tz {
        for tx in min_tx..=max_tx {
            out.push(TileCoord { tx, tz });
        }
    }
    out
}

fn append_mesh(
    soup: &mut TriangleSoup,
    tris: &[[V3; 3]],
    pose: Iso,
    scale: Option<(V3, [f32; 4])>,
    clip_xz: Option<(f32, f32, f32, f32)>,
) {
    let flip = scale_flips_winding(scale);
    for t in tris {
        let a = xform(pose, scale, t[0]);
        let mut b = xform(pose, scale, t[1]);
        let mut c = xform(pose, scale, t[2]);
        if !is_finite_v3(a) || !is_finite_v3(b) || !is_finite_v3(c) {
            continue;
        }
        if let Some((min_x, max_x, min_z, max_z)) = clip_xz {
            let tx0 = a[0].min(b[0]).min(c[0]);
            let tx1 = a[0].max(b[0]).max(c[0]);
            let tz0 = a[2].min(b[2]).min(c[2]);
            let tz1 = a[2].max(b[2]).max(c[2]);
            if tx1 < min_x || tx0 > max_x || tz1 < min_z || tz0 > max_z {
                continue;
            }
        }
        if flip {
            std::mem::swap(&mut b, &mut c);
        }
        let n = cross(sub(b, a), sub(c, a));
        if dot(n, n) <= MIN_TRI_AREA2_SQ {
            continue;
        }
        let base = soup.verts.len() as u32;
        soup.verts.push(a);
        soup.verts.push(b);
        soup.verts.push(c);
        soup.indices.push([base, base + 1, base + 2]);
    }
}

fn append_box(soup: &mut TriangleSoup, h: V3, pose: Iso, scale: Option<(V3, [f32; 4])>) {
    if !is_finite_v3(h) || h[0] <= 0.0 || h[1] <= 0.0 || h[2] <= 0.0 {
        return;
    }
    let local = [
        [-h[0], -h[1], -h[2]],
        [h[0], -h[1], -h[2]],
        [h[0], h[1], -h[2]],
        [-h[0], h[1], -h[2]],
        [-h[0], -h[1], h[2]],
        [h[0], -h[1], h[2]],
        [h[0], h[1], h[2]],
        [-h[0], h[1], h[2]],
    ];
    let world: [V3; 8] = std::array::from_fn(|i| xform(pose, scale, local[i]));
    if !world.iter().all(|&v| is_finite_v3(v)) {
        return;
    }
    let base = soup.verts.len() as u32;
    soup.verts.extend_from_slice(&world);
    let flip = scale_flips_winding(scale);
    const BOX_FACES: [[u32; 3]; 12] = [
        [0, 3, 2], [0, 2, 1], // -Z
        [4, 5, 6], [4, 6, 7], // +Z
        [0, 1, 5], [0, 5, 4], // -Y
        [3, 7, 6], [3, 6, 2], // +Y
        [0, 4, 7], [0, 7, 3], // -X
        [1, 2, 6], [1, 6, 5], // +X
    ];
    for [i, j, k] in BOX_FACES {
        push_indexed_tri(soup, base + i, base + j, base + k, flip);
    }
}

fn box_obb_from_shape(s: &ShapeSnap) -> Option<SolidBoxObb> {
    let GeomSnap::Box(h) = s.geom else {
        return None;
    };
    if !is_finite_v3(h) || h[0] <= 0.0 || h[1] <= 0.0 || h[2] <= 0.0 {
        return None;
    }
    if !is_finite_v3(s.lo) || !is_finite_v3(s.hi) || s.hi[1] - s.lo[1] <= 0.85 {
        return None;
    }
    let center = xform(s.pose, s.scale, [0.0; 3]);
    let vx = sub(xform(s.pose, s.scale, [h[0], 0.0, 0.0]), center);
    let vy = sub(xform(s.pose, s.scale, [0.0, h[1], 0.0]), center);
    let vz = sub(xform(s.pose, s.scale, [0.0, 0.0, h[2]]), center);
    let hx = dot(vx, vx).sqrt();
    let hy = dot(vy, vy).sqrt();
    let hz = dot(vz, vz).sqrt();
    if !is_finite_v3(center) || hx <= 1e-3 || hy <= 1e-3 || hz <= 1e-3 {
        return None;
    }
    let wide_axes = usize::from(hx > 0.35) + usize::from(hy > 0.35) + usize::from(hz > 0.35);
    if wide_axes < 3 {
        return None;
    }
    Some(SolidBoxObb {
        center,
        axis_x: [vx[0] / hx, vx[1] / hx, vx[2] / hx],
        axis_y: [vy[0] / hy, vy[1] / hy, vy[2] / hy],
        axis_z: [vz[0] / hz, vz[1] / hz, vz[2] / hz],
        half: [hx, hy, hz],
        aabb_lo: s.lo,
        aabb_hi: s.hi,
    })
}

fn convex_from_shape(s: &ShapeSnap) -> Option<SolidConvex> {
    let GeomSnap::Convex { verts, faces, .. } = &s.geom else {
        return None;
    };
    if !is_finite_v3(s.lo) || !is_finite_v3(s.hi) {
        return None;
    }
    if s.hi[1] - s.lo[1] <= 0.85 || s.hi[0] - s.lo[0] <= 0.70 || s.hi[2] - s.lo[2] <= 0.70 {
        return None;
    }
    if verts.len() < 4 || faces.len() < 4 || faces.len() > SOLID_CONVEX_MAX_PLANES {
        return None;
    }
    let mut w_verts: Vec<V3> = Vec::with_capacity(verts.len());
    let mut sum = [0.0f32; 3];
    for &v in verts {
        let w = xform(s.pose, s.scale, v);
        if !is_finite_v3(w) {
            return None;
        }
        sum[0] += w[0];
        sum[1] += w[1];
        sum[2] += w[2];
        w_verts.push(w);
    }
    let inv_n = 1.0 / w_verts.len() as f32;
    let centroid = [sum[0] * inv_n, sum[1] * inv_n, sum[2] * inv_n];

    let mut planes = [[0.0f32; 4]; SOLID_CONVEX_MAX_PLANES];
    let mut count = 0usize;
    for face in faces {
        if face.len() < 3 || count >= SOLID_CONVEX_MAX_PLANES {
            continue;
        }
        let Some(&a) = w_verts.get(face[0] as usize) else { continue };
        let Some(&b) = w_verts.get(face[1] as usize) else { continue };
        let Some(&c) = w_verts.get(face[2] as usize) else { continue };
        let mut n = cross(sub(b, a), sub(c, a));
        let len2 = dot(n, n);
        if len2 <= 1e-10 {
            continue;
        }
        let inv_l = 1.0 / len2.sqrt();
        n = [n[0] * inv_l, n[1] * inv_l, n[2] * inv_l];
        if dot(n, sub(a, centroid)) < 0.0 {
            n = [-n[0], -n[1], -n[2]];
        }
        let d = -dot(n, a);
        planes[count] = [n[0], n[1], n[2], d];
        count += 1;
    }
    if count < 4 {
        return None;
    }
    Some(SolidConvex {
        planes,
        plane_count: count as i32,
        aabb_lo: s.lo,
        aabb_hi: s.hi,
    })
}

fn append_convex(
    soup: &mut TriangleSoup,
    verts: &[V3],
    faces: &[Vec<u8>],
    pose: Iso,
    scale: Option<(V3, [f32; 4])>,
) {
    if verts.len() < 4 || faces.is_empty() {
        return;
    }
    let mut mapped: Vec<Option<u32>> = Vec::with_capacity(verts.len());
    let mut sum = [0.0f32; 3];
    let mut valid_count = 0usize;
    for &v in verts {
        let w = xform(pose, scale, v);
        if is_finite_v3(w) {
            let idx = soup.verts.len() as u32;
            soup.verts.push(w);
            mapped.push(Some(idx));
            sum[0] += w[0];
            sum[1] += w[1];
            sum[2] += w[2];
            valid_count += 1;
        } else {
            mapped.push(None);
        }
    }
    if valid_count < 4 {
        return;
    }
    let inv_n = 1.0 / valid_count as f32;
    let center = [sum[0] * inv_n, sum[1] * inv_n, sum[2] * inv_n];

    for face in faces {
        if face.len() < 3 {
            continue;
        }
        let Some(Some(i0)) = mapped.get(face[0] as usize) else {
            continue;
        };
        let i0 = *i0;
        let a = soup.verts[i0 as usize];
        for k in 1..face.len() - 1 {
            let (Some(Some(i1)), Some(Some(i2))) =
                (mapped.get(face[k] as usize), mapped.get(face[k + 1] as usize))
            else {
                continue;
            };
            let b = soup.verts[*i1 as usize];
            let c = soup.verts[*i2 as usize];
            let n = cross(sub(b, a), sub(c, a));
            if dot(n, n) <= MIN_TRI_AREA2_SQ {
                continue;
            }
            // Enforce outward winding relative to convex centroid.
            if dot(n, sub(a, center)) < 0.0 {
                soup.indices.push([i0, *i2, *i1]);
            } else {
                soup.indices.push([i0, *i1, *i2]);
            }
        }
    }
}

fn append_capsule(
    soup: &mut TriangleSoup,
    radius: f32,
    half: f32,
    pose: Iso,
    scale: Option<(V3, [f32; 4])>,
) {
    if !radius.is_finite() || radius <= 0.0 || !half.is_finite() || half < 0.0 {
        return;
    }
    // PhysX capsule axis is local X in [-half, +half].
    const SEGS: usize = 12;
    let step = TAU / SEGS as f32;
    let r_mid = radius * FRAC_1_SQRT_2;

    let mut local_verts = Vec::with_capacity(SEGS * 4 + 2);
    for i in 0..SEGS {
        let a = i as f32 * step;
        let (ca, sa) = (a.cos(), a.sin());
        local_verts.push([-half, radius * ca, radius * sa]); // 0..SEGS: ring_l
    }
    for i in 0..SEGS {
        let a = i as f32 * step;
        let (ca, sa) = (a.cos(), a.sin());
        local_verts.push([half, radius * ca, radius * sa]); // SEGS..2*SEGS: ring_r
    }
    for i in 0..SEGS {
        let a = i as f32 * step;
        let (ca, sa) = (a.cos(), a.sin());
        local_verts.push([-half - r_mid, r_mid * ca, r_mid * sa]); // 2*SEGS..3*SEGS: cap_mid_l
    }
    for i in 0..SEGS {
        let a = i as f32 * step;
        let (ca, sa) = (a.cos(), a.sin());
        local_verts.push([half + r_mid, r_mid * ca, r_mid * sa]); // 3*SEGS..4*SEGS: cap_mid_r
    }
    local_verts.push([-half - radius, 0.0, 0.0]); // 4*SEGS: tip_l
    local_verts.push([half + radius, 0.0, 0.0]); // 4*SEGS + 1: tip_r

    let world: Vec<V3> = local_verts.iter().map(|&v| xform(pose, scale, v)).collect();
    if !world.iter().all(|&v| is_finite_v3(v)) {
        return;
    }

    let base = soup.verts.len() as u32;
    soup.verts.extend_from_slice(&world);
    let flip = scale_flips_winding(scale);

    let rl = |i: usize| base + i as u32;
    let rr = |i: usize| base + (SEGS + i) as u32;
    let ml = |i: usize| base + (2 * SEGS + i) as u32;
    let mr = |i: usize| base + (3 * SEGS + i) as u32;
    let tip_l = base + (4 * SEGS) as u32;
    let tip_r = base + (4 * SEGS + 1) as u32;

    for i in 0..SEGS {
        let j = (i + 1) % SEGS;
        // Cylinder barrel
        if half > 1e-6 {
            push_indexed_tri(soup, rl(i), rl(j), rr(j), flip);
            push_indexed_tri(soup, rl(i), rr(j), rr(i), flip);
        }
        // Left (-X) hemisphere cap
        push_indexed_tri(soup, rl(i), ml(i), ml(j), flip);
        push_indexed_tri(soup, rl(i), ml(j), rl(j), flip);
        push_indexed_tri(soup, ml(i), tip_l, ml(j), flip);
        // Right (+X) hemisphere cap
        push_indexed_tri(soup, rr(i), rr(j), mr(j), flip);
        push_indexed_tri(soup, rr(i), mr(j), mr(i), flip);
        push_indexed_tri(soup, mr(i), mr(j), tip_r, flip);
    }
}

fn append_sphere(soup: &mut TriangleSoup, radius: f32, pose: Iso, scale: Option<(V3, [f32; 4])>) {
    if !radius.is_finite() || radius <= 0.0 {
        return;
    }
    let phi = (1.0 + 5.0_f32.sqrt()) * 0.5;
    let mut unit_verts: Vec<V3> = [
        [-1.0, phi, 0.0],
        [1.0, phi, 0.0],
        [-1.0, -phi, 0.0],
        [1.0, -phi, 0.0],
        [0.0, -1.0, phi],
        [0.0, 1.0, phi],
        [0.0, -1.0, -phi],
        [0.0, 1.0, -phi],
        [phi, 0.0, -1.0],
        [phi, 0.0, 1.0],
        [-phi, 0.0, -1.0],
        [-phi, 0.0, 1.0],
    ]
    .into_iter()
    .map(normalize)
    .collect();

    let base_faces: [[u32; 3]; 20] = [
        [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11],
        [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8],
        [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9],
        [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1],
    ];

    // 1x icosahedron subdivision -> 42 vertices, 80 uniform triangles.
    let mut mid_cache: HashMap<(u32, u32), u32> = HashMap::with_capacity(30);
    let mut midpoint = |a: u32, b: u32, verts: &mut Vec<V3>| -> u32 {
        let key = if a < b { (a, b) } else { (b, a) };
        *mid_cache.entry(key).or_insert_with(|| {
            let va = verts[a as usize];
            let vb = verts[b as usize];
            let m = normalize([0.5 * (va[0] + vb[0]), 0.5 * (va[1] + vb[1]), 0.5 * (va[2] + vb[2])]);
            let idx = verts.len() as u32;
            verts.push(m);
            idx
        })
    };

    let mut faces: Vec<[u32; 3]> = Vec::with_capacity(80);
    for [a, b, c] in base_faces {
        let ab = midpoint(a, b, &mut unit_verts);
        let bc = midpoint(b, c, &mut unit_verts);
        let ca = midpoint(c, a, &mut unit_verts);
        faces.push([a, ab, ca]);
        faces.push([b, bc, ab]);
        faces.push([c, ca, bc]);
        faces.push([ab, bc, ca]);
    }

    let world: Vec<V3> = unit_verts
        .iter()
        .map(|&u| xform(pose, scale, [u[0] * radius, u[1] * radius, u[2] * radius]))
        .collect();
    if !world.iter().all(|&v| is_finite_v3(v)) {
        return;
    }

    let base = soup.verts.len() as u32;
    soup.verts.extend_from_slice(&world);
    let flip = scale_flips_winding(scale);
    for [a, b, c] in faces {
        let ua = unit_verts[a as usize];
        let ub = unit_verts[b as usize];
        let uc = unit_verts[c as usize];
        let outward_flip = dot(cross(sub(ub, ua), sub(uc, ua)), ua) < 0.0;
        push_indexed_tri(soup, base + a, base + b, base + c, flip ^ outward_flip);
    }
}

fn append_height(
    soup: &mut TriangleSoup,
    rows: usize,
    cols: usize,
    dx: f32,
    dz: f32,
    h: &[f32],
    holes: &[u8],
    pose: Iso,
    scale: Option<(V3, [f32; 4])>,
) {
    if rows < 2
        || cols < 2
        || h.len() < rows * cols
        || !dx.is_finite()
        || !dz.is_finite()
        || dx == 0.0
        || dz == 0.0
    {
        return;
    }
    let is_hole = |r: usize, c: usize| holes.get(r * cols + c).copied().unwrap_or(0) != 0;
    let flip = scale_flips_winding(scale) ^ (dx * dz < 0.0);
    let mut grid_idx: Vec<Option<u32>> = vec![None; rows * cols];

    let mut get_or_push = |soup: &mut TriangleSoup, r: usize, c: usize| -> Option<u32> {
        let flat = r * cols + c;
        if let Some(idx) = grid_idx[flat] {
            return Some(idx);
        }
        let y = h[flat];
        if !y.is_finite() {
            return None;
        }
        let w = xform(pose, scale, [r as f32 * dx, y, c as f32 * dz]);
        if !is_finite_v3(w) {
            return None;
        }
        let idx = soup.verts.len() as u32;
        soup.verts.push(w);
        grid_idx[flat] = Some(idx);
        Some(idx)
    };

    for r in 0..rows - 1 {
        for c in 0..cols - 1 {
            if is_hole(r, c) || is_hole(r + 1, c) || is_hole(r, c + 1) || is_hole(r + 1, c + 1) {
                continue;
            }
            let (Some(i00), Some(i10), Some(i11), Some(i01)) = (
                get_or_push(soup, r, c),
                get_or_push(soup, r + 1, c),
                get_or_push(soup, r + 1, c + 1),
                get_or_push(soup, r, c + 1),
            ) else {
                continue;
            };
            push_indexed_tri(soup, i00, i01, i11, flip);
            push_indexed_tri(soup, i00, i11, i10, flip);
        }
    }
}

fn append_shape(
    soup: &mut TriangleSoup,
    s: &ShapeSnap,
    meshes: &[Vec<[V3; 3]>],
    clip_xz: Option<(f32, f32, f32, f32)>,
) {
    match &s.geom {
        GeomSnap::Mesh(idx) => {
            if let Some(tris) = meshes.get(*idx) {
                append_mesh(soup, tris, s.pose, s.scale, clip_xz);
            }
        }
        GeomSnap::Box(h) => append_box(soup, *h, s.pose, s.scale),
        GeomSnap::Convex { verts, faces, .. } => {
            append_convex(soup, verts, faces, s.pose, s.scale)
        }
        GeomSnap::Capsule { radius, half } => {
            append_capsule(soup, *radius, *half, s.pose, s.scale)
        }
        GeomSnap::Sphere(r) => append_sphere(soup, *r, s.pose, s.scale),
        GeomSnap::Height { rows, cols, dx, dz, h, holes } => {
            append_height(soup, *rows, *cols, *dx, *dz, h, holes, s.pose, s.scale)
        }
    }
}

pub fn triangulate_region(geom: &Geometry, lo: V3, hi: V3) -> TriangleSoup {
    triangulate_region_with_solids(geom, lo, hi).0
}

pub(crate) fn triangulate_region_with_solids(
    geom: &Geometry,
    lo: V3,
    hi: V3,
) -> (TriangleSoup, Vec<SolidBoxObb>, Vec<SolidConvex>) {
    let snap = geom.export_snap_box(lo, hi);
    let mut soup = TriangleSoup::default();
    let mut boxes = Vec::new();
    let mut convexes = Vec::new();
    let clip = Some((lo[0], hi[0], lo[2], hi[2]));
    for s in &snap.shapes {
        if !is_solid_shape(s) {
            continue;
        }
        if let Some(obb) = box_obb_from_shape(s) {
            boxes.push(obb);
        } else if let Some(cvx) = convex_from_shape(s) {
            convexes.push(cvx);
        }
        append_shape(&mut soup, s, &snap.meshes, clip);
    }
    (soup, boxes, convexes)
}

/// Triangulates and bins all requested `coords` from a single scoped `export_snap_box` in parallel
/// across CPU cores. Every shape is transformed once and each triangle is placed only into the
/// requested tiles whose padded XZ bounds it intersects.
pub fn triangulate_tiles_batch(
    geom: &Geometry,
    origin: V3,
    tile_size_m: f32,
    border_pad_m: f32,
    level_y: (f32, f32),
    coords: &[TileCoord],
) -> Vec<(TileCoord, TriangleSoup)> {
    triangulate_tiles_batch_with_solids(geom, origin, tile_size_m, border_pad_m, level_y, coords).0
}

pub(crate) fn triangulate_tiles_batch_with_solids(
    geom: &Geometry,
    origin: V3,
    tile_size_m: f32,
    border_pad_m: f32,
    level_y: (f32, f32),
    coords: &[TileCoord],
) -> (Vec<(TileCoord, TriangleSoup)>, Vec<SolidBoxObb>, Vec<SolidConvex>) {
    if coords.is_empty() || !tile_size_m.is_finite() || tile_size_m <= 0.0 {
        return (Vec::new(), Vec::new(), Vec::new());
    }
    let pad = border_pad_m.max(0.0);
    let mut min_tx = i32::MAX;
    let mut max_tx = i32::MIN;
    let mut min_tz = i32::MAX;
    let mut max_tz = i32::MIN;
    let wanted: HashSet<TileCoord> = coords.iter().copied().collect();
    for &c in &wanted {
        min_tx = min_tx.min(c.tx);
        max_tx = max_tx.max(c.tx);
        min_tz = min_tz.min(c.tz);
        max_tz = max_tz.max(c.tz);
    }
    let batch_lo = [
        origin[0] + min_tx as f32 * tile_size_m - pad,
        level_y.0,
        origin[2] + min_tz as f32 * tile_size_m - pad,
    ];
    let batch_hi = [
        origin[0] + (max_tx + 1) as f32 * tile_size_m + pad,
        level_y.1,
        origin[2] + (max_tz + 1) as f32 * tile_size_m + pad,
    ];
    let snap = geom.export_snap_box(batch_lo, batch_hi);
    let mut solid_indices = Vec::with_capacity(snap.shapes.len());
    let mut solid_boxes = Vec::new();
    let mut solid_convexes = Vec::new();
    for (i, s) in snap.shapes.iter().enumerate() {
        if !is_solid_shape(s) {
            continue;
        }
        solid_indices.push(i);
        if let Some(obb) = box_obb_from_shape(s) {
            solid_boxes.push(obb);
        } else if let Some(cvx) = convex_from_shape(s) {
            solid_convexes.push(cvx);
        }
    }
    if solid_indices.is_empty() {
        return (Vec::new(), Vec::new(), Vec::new());
    }

    let n_threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(solid_indices.len().max(1))
        .min(16);
    let chunk_len = (solid_indices.len() + n_threads - 1) / n_threads;

    let per_thread_maps: Vec<HashMap<TileCoord, TriangleSoup>> = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(n_threads);
        for chunk in solid_indices.chunks(chunk_len) {
            let shapes = &snap.shapes;
            let meshes = &snap.meshes;
            let wanted_ref = &wanted;
            handles.push(scope.spawn(move || {
                let mut local_bins: HashMap<TileCoord, TriangleSoup> = HashMap::new();
                let mut scratch = TriangleSoup::default();
                let inv_ts = 1.0 / tile_size_m;
                for &idx in chunk {
                    let s = &shapes[idx];
                    // Quick reject shapes outside the requested subset of tiles.
                    let s_tx0 = (((s.lo[0] - pad) - origin[0]) * inv_ts).floor() as i32;
                    let s_tx1 = (((s.hi[0] + pad) - origin[0]) * inv_ts).floor() as i32;
                    let s_tz0 = (((s.lo[2] - pad) - origin[2]) * inv_ts).floor() as i32;
                    let s_tz1 = (((s.hi[2] + pad) - origin[2]) * inv_ts).floor() as i32;
                    if s_tx1 < min_tx || s_tx0 > max_tx || s_tz1 < min_tz || s_tz0 > max_tz {
                        continue;
                    }
                    // Fast single-tile path: if the whole shape fits inside one requested tile,
                    // triangulate directly into that tile's soup with zero triangle re-copying.
                    if s_tx0 == s_tx1 && s_tz0 == s_tz1 {
                        let coord = TileCoord { tx: s_tx0, tz: s_tz0 };
                        if wanted_ref.contains(&coord) {
                            let bin = local_bins.entry(coord).or_default();
                            append_shape(bin, s, meshes, None);
                        }
                        continue;
                    }
                    scratch.verts.clear();
                    scratch.indices.clear();
                    append_shape(
                        &mut scratch,
                        s,
                        meshes,
                        Some((batch_lo[0], batch_hi[0], batch_lo[2], batch_hi[2])),
                    );
                    for &[i0, i1, i2] in &scratch.indices {
                        let a = scratch.verts[i0 as usize];
                        let b = scratch.verts[i1 as usize];
                        let c = scratch.verts[i2 as usize];
                        let tx0 = (((a[0].min(b[0]).min(c[0]) - pad) - origin[0]) * inv_ts).floor() as i32;
                        let tx1 = (((a[0].max(b[0]).max(c[0]) + pad) - origin[0]) * inv_ts).floor() as i32;
                        let tz0 = (((a[2].min(b[2]).min(c[2]) - pad) - origin[2]) * inv_ts).floor() as i32;
                        let tz1 = (((a[2].max(b[2]).max(c[2]) + pad) - origin[2]) * inv_ts).floor() as i32;
                        for tz in tz0.max(min_tz)..=tz1.min(max_tz) {
                            for tx in tx0.max(min_tx)..=tx1.min(max_tx) {
                                let coord = TileCoord { tx, tz };
                                if !wanted_ref.contains(&coord) {
                                    continue;
                                }
                                let bin = local_bins.entry(coord).or_default();
                                let base = bin.verts.len() as u32;
                                bin.verts.push(a);
                                bin.verts.push(b);
                                bin.verts.push(c);
                                bin.indices.push([base, base + 1, base + 2]);
                            }
                        }
                    }
                }
                local_bins
            }));
        }
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    let mut merged: HashMap<TileCoord, TriangleSoup> = HashMap::with_capacity(wanted.len());
    for map in per_thread_maps {
        for (coord, part) in map {
            if part.indices.is_empty() {
                continue;
            }
            let dst = merged.entry(coord).or_default();
            if dst.verts.is_empty() {
                *dst = part;
            } else {
                let off = dst.verts.len() as u32;
                dst.verts.extend_from_slice(&part.verts);
                dst.indices
                    .extend(part.indices.into_iter().map(|[a, b, c]| [a + off, b + off, c + off]));
            }
        }
    }

    let mut out: Vec<(TileCoord, TriangleSoup)> = merged.into_iter().collect();
    out.sort_unstable_by_key(|(c, _)| (c.tz, c.tx));
    (out, solid_boxes, solid_convexes)
}

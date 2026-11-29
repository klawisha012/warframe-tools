use std::collections::HashMap;
use std::ptr;

use wf_nav::ffi::{
    wf_nav_flow_sample, wf_nav_free_path, wf_nav_load_navmesh, wf_nav_load_physx_tris,
    wf_nav_mpc_step, wf_nav_query_path, wf_nav_world_create, wf_nav_world_destroy,
    WF_NAV_ACTION_AIR_COAST, WF_NAV_ACTION_SPRINT, WF_NAV_ERR_INVALID_STATE, WF_NAV_ERR_NULL,
    WF_NAV_OK,
};

/// Build a flat rectangular navmesh grid `x in [x0, x0+w]`, `z in [z0, z0+h]`, step 1 m, `y = 0`.
fn build_room_buffers(x0: f32, z0: f32, w: usize, h: usize) -> (Vec<f32>, usize, Vec<u16>, usize) {
    let mut verts = Vec::with_capacity((w + 1) * (h + 1) * 3);
    for j in 0..=h {
        for i in 0..=w {
            verts.push(x0 + i as f32);
            verts.push(0.0);
            verts.push(z0 + j as f32);
        }
    }
    let vert_count = (w + 1) * (h + 1);
    let vi = |i: usize, j: usize| (j * (w + 1) + i) as u16;
    let mut tris = Vec::new();
    for j in 0..h {
        for i in 0..w {
            tris.push([vi(i, j), vi(i + 1, j), vi(i + 1, j + 1)]);
            tris.push([vi(i, j), vi(i + 1, j + 1), vi(i, j + 1)]);
        }
    }
    let mut owners: HashMap<(u16, u16), Vec<u16>> = HashMap::new();
    for (p, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            owners.entry((a.min(b), a.max(b))).or_default().push(p as u16);
        }
    }
    let edge_count = owners.len();
    let mut edges = Vec::with_capacity(edge_count * 4);
    for ((a, b), o) in owners {
        edges.push(a);
        edges.push(b);
        edges.push(o[0]);
        edges.push(*o.get(1).unwrap_or(&0xFFFF));
    }
    (verts, vert_count, edges, edge_count)
}

/// Build an axis-aligned box as 12 PhysX triangles (`12 * 9` floats).
fn build_box_tris(lo: [f32; 3], hi: [f32; 3]) -> (Vec<f32>, usize) {
    let [x0, y0, z0] = lo;
    let [x1, y1, z1] = hi;
    let c = [
        [x0, y0, z0],
        [x1, y0, z0],
        [x1, y1, z0],
        [x0, y1, z0],
        [x0, y0, z1],
        [x1, y0, z1],
        [x1, y1, z1],
        [x0, y1, z1],
    ];
    let faces = [
        (0, 1, 2, 3), // -Z
        (5, 4, 7, 6), // +Z
        (4, 0, 3, 7), // -X
        (1, 5, 6, 2), // +X
        (3, 2, 6, 7), // +Y
        (4, 5, 1, 0), // -Y
    ];
    let mut out = Vec::with_capacity(12 * 9);
    for (a, b, d, e) in faces {
        for &idx in &[a, b, d, a, d, e] {
            out.extend_from_slice(&c[idx]);
        }
    }
    (out, 12)
}

#[test]
fn ffi_full_lifecycle_smoke() {
    unsafe {
        let world = wf_nav_world_create();
        assert!(!world.is_null());

        // Floor slab below y = 0 so PhysX geometry is loaded.
        let (floor_tris, floor_tri_count) = build_box_tris([-2.0, -1.0, -2.0], [16.0, -0.05, 10.0]);
        assert_eq!(
            wf_nav_load_physx_tris(world, floor_tris.as_ptr(), floor_tri_count),
            WF_NAV_OK
        );

        let (verts, vert_count, edges, edge_count) = build_room_buffers(0.0, 0.0, 14, 8);
        assert_eq!(
            wf_nav_load_navmesh(world, verts.as_ptr(), vert_count, edges.as_ptr(), edge_count),
            WF_NAV_OK
        );

        let start = [1.0f32, 0.0, 4.0];
        let goal = [13.0f32, 0.0, 4.0];

        let mut pts_ptr: *mut f32 = ptr::null_mut();
        let mut jumps_ptr: *mut u8 = ptr::null_mut();
        let mut len: usize = 0;
        assert_eq!(
            wf_nav_query_path(
                world,
                start.as_ptr(),
                goal.as_ptr(),
                &mut pts_ptr,
                &mut jumps_ptr,
                &mut len,
            ),
            WF_NAV_OK
        );
        assert!(len >= 2);
        assert!(!pts_ptr.is_null());
        assert!(!jumps_ptr.is_null());

        let pts = std::slice::from_raw_parts(pts_ptr, len * 3);
        assert!((pts[0] - start[0]).abs() < 0.1);
        assert!((pts[(len - 1) * 3] - goal[0]).abs() < 0.1);

        let mut dir_xz = [0.0f32; 2];
        let mut cost = 0.0f32;
        assert_eq!(
            wf_nav_flow_sample(world, start.as_ptr(), goal.as_ptr(), dir_xz.as_mut_ptr(), &mut cost),
            WF_NAV_OK
        );
        let norm = dir_xz[0].hypot(dir_xz[1]);
        assert!((norm - 1.0).abs() < 1e-4, "expected unit XZ dir, got {dir_xz:?}");
        assert!(dir_xz[0] > 0.5, "expected +X direction, got {dir_xz:?}");
        assert!(cost >= 11.5 && cost <= 15.0, "unexpected cost {cost}");

        let vel = [0.0f32, 0.0, 0.0];
        let mut action_id = -1i32;
        let mut pitch_rad = f32::NAN;
        let mut score = f32::NAN;
        assert_eq!(
            wf_nav_mpc_step(
                world,
                start.as_ptr(),
                vel.as_ptr(),
                0.0,
                goal.as_ptr(),
                &mut action_id,
                &mut pitch_rad,
                &mut score,
            ),
            WF_NAV_OK
        );
        assert!(
            (WF_NAV_ACTION_SPRINT..=WF_NAV_ACTION_AIR_COAST).contains(&action_id),
            "invalid action_id {action_id}"
        );
        assert!(pitch_rad.is_finite());
        assert!(score.is_finite());

        wf_nav_free_path(pts_ptr, jumps_ptr, len);
        wf_nav_world_destroy(world);
    }
}

#[test]
fn ffi_null_and_empty_world_errors() {
    unsafe {
        // Null world / null buffers must never crash or panic.
        wf_nav_world_destroy(ptr::null_mut());
        wf_nav_free_path(ptr::null_mut(), ptr::null_mut(), 0);
        wf_nav_free_path(ptr::null_mut(), ptr::null_mut(), 5);

        let p = [0.0f32; 3];
        let v = [0.0f32; 3];
        let mut pts: *mut f32 = ptr::null_mut();
        let mut jumps: *mut u8 = ptr::null_mut();
        let mut len = 0usize;
        let mut dir = [0.0f32; 2];
        let mut cost = 0.0f32;
        let mut action_id = 0i32;
        let mut pitch = 0.0f32;
        let mut score = 0.0f32;

        assert_eq!(wf_nav_load_navmesh(ptr::null_mut(), p.as_ptr(), 1, ptr::null(), 1), WF_NAV_ERR_NULL);
        assert_eq!(wf_nav_load_physx_tris(ptr::null_mut(), p.as_ptr(), 1), WF_NAV_ERR_NULL);
        assert_eq!(
            wf_nav_query_path(ptr::null(), p.as_ptr(), p.as_ptr(), &mut pts, &mut jumps, &mut len),
            WF_NAV_ERR_NULL
        );
        assert_eq!(
            wf_nav_flow_sample(ptr::null(), p.as_ptr(), p.as_ptr(), dir.as_mut_ptr(), &mut cost),
            WF_NAV_ERR_NULL
        );
        assert_eq!(
            wf_nav_mpc_step(
                ptr::null(),
                p.as_ptr(),
                v.as_ptr(),
                0.0,
                p.as_ptr(),
                &mut action_id,
                &mut pitch,
                &mut score,
            ),
            WF_NAV_ERR_NULL
        );

        let world = wf_nav_world_create();
        assert!(!world.is_null());

        // Null output pointers on valid world.
        assert_eq!(
            wf_nav_query_path(world, p.as_ptr(), p.as_ptr(), ptr::null_mut(), &mut jumps, &mut len),
            WF_NAV_ERR_NULL
        );
        assert_eq!(
            wf_nav_flow_sample(world, p.as_ptr(), p.as_ptr(), ptr::null_mut(), &mut cost),
            WF_NAV_ERR_NULL
        );
        assert_eq!(
            wf_nav_mpc_step(
                world,
                p.as_ptr(),
                v.as_ptr(),
                0.0,
                p.as_ptr(),
                ptr::null_mut(),
                &mut pitch,
                &mut score,
            ),
            WF_NAV_ERR_NULL
        );

        // Empty world (no navmesh loaded) returns WF_NAV_ERR_INVALID_STATE.
        assert_eq!(
            wf_nav_query_path(world, p.as_ptr(), p.as_ptr(), &mut pts, &mut jumps, &mut len),
            WF_NAV_ERR_INVALID_STATE
        );
        assert_eq!(
            wf_nav_flow_sample(world, p.as_ptr(), p.as_ptr(), dir.as_mut_ptr(), &mut cost),
            WF_NAV_ERR_INVALID_STATE
        );
        assert_eq!(
            wf_nav_mpc_step(
                world,
                p.as_ptr(),
                v.as_ptr(),
                0.0,
                p.as_ptr(),
                &mut action_id,
                &mut pitch,
                &mut score,
            ),
            WF_NAV_ERR_INVALID_STATE
        );

        wf_nav_world_destroy(world);
    }
}

#[test]
fn ffi_path_routes_around_physx_wall() {
    unsafe {
        let world = wf_nav_world_create();
        assert!(!world.is_null());

        // 14m x 10m open room.
        let (verts, vert_count, edges, edge_count) = build_room_buffers(0.0, 0.0, 14, 10);
        assert_eq!(
            wf_nav_load_navmesh(world, verts.as_ptr(), vert_count, edges.as_ptr(), edge_count),
            WF_NAV_OK
        );

        // Tall PhysX wall at x in [6.5, 7.5], z in [0.0, 6.5], leaving an opening at z in [6.5, 10.0].
        // Loaded *after* navmesh to verify `wf_nav_load_physx_tris` rebuilds the nav graph.
        let (wall_tris, wall_tri_count) = build_box_tris([6.5, 0.0, 0.0], [7.5, 4.0, 6.5]);
        assert_eq!(
            wf_nav_load_physx_tris(world, wall_tris.as_ptr(), wall_tri_count),
            WF_NAV_OK
        );

        let start = [2.0f32, 0.0, 2.0];
        let goal = [12.0f32, 0.0, 2.0];

        let mut pts_ptr: *mut f32 = ptr::null_mut();
        let mut jumps_ptr: *mut u8 = ptr::null_mut();
        let mut len: usize = 0;
        assert_eq!(
            wf_nav_query_path(
                world,
                start.as_ptr(),
                goal.as_ptr(),
                &mut pts_ptr,
                &mut jumps_ptr,
                &mut len,
            ),
            WF_NAV_OK
        );
        assert!(len >= 3, "expected detour around wall, got only {len} points");

        let flat = std::slice::from_raw_parts(pts_ptr, len * 3);
        let max_z = flat.chunks_exact(3).map(|p| p[2]).fold(f32::NEG_INFINITY, f32::max);
        assert!(
            max_z > 6.5,
            "path must detour past wall end z=6.5, got max_z={max_z}"
        );

        // Verify no segment crosses the wall AABB at x = 7.0 with z < 6.5.
        for seg in flat.chunks_exact(3).collect::<Vec<_>>().windows(2) {
            let (a, b) = (seg[0], seg[1]);
            if (a[0] <= 7.0 && b[0] >= 7.0) || (b[0] <= 7.0 && a[0] >= 7.0) {
                let dx = b[0] - a[0];
                if dx.abs() > 1e-6 {
                    let t = (7.0 - a[0]) / dx;
                    let z_at_wall = a[2] + t * (b[2] - a[2]);
                    assert!(
                        z_at_wall >= 6.5,
                        "segment {a:?} -> {b:?} clipped PhysX wall at x=7.0, z={z_at_wall}"
                    );
                }
            }
        }

        wf_nav_free_path(pts_ptr, jumps_ptr, len);
        wf_nav_world_destroy(world);
    }
}

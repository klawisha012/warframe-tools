//! Safe, opaque-handle C-ABI `.dll` facade for `wf_nav`.
//!
//! Every `extern "C"` entry point validates pointer arguments and wraps its body
//! in `std::panic::catch_unwind` so Rust panics never unwind across the FFI boundary.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;
use std::slice;
use std::sync::{Arc, Mutex};

use crate::flow_field::LocalFlowField;
use crate::hpa::HpaGraph;
use crate::mpc::{plan_mpc, MpcAction, MpcRequest};
use crate::physics::PhysicsModel;
use crate::navmesh::{Nav, Path, RawMesh};
use crate::physx::Geometry;
use crate::{d3, CombatMovementHint};

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WfNavStatus {
    Ok = 0,
    ErrNull = -1,
    ErrInvalidState = -2,
    ErrNoPath = -3,
    ErrPanic = -4,
}

pub const WF_NAV_OK: i32 = WfNavStatus::Ok as i32;
pub const WF_NAV_ERR_NULL: i32 = WfNavStatus::ErrNull as i32;
pub const WF_NAV_ERR_INVALID_STATE: i32 = WfNavStatus::ErrInvalidState as i32;
pub const WF_NAV_ERR_NO_PATH: i32 = WfNavStatus::ErrNoPath as i32;
pub const WF_NAV_ERR_PANIC: i32 = WfNavStatus::ErrPanic as i32;

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WfNavActionId {
    Sprint = 0,
    Slide = 1,
    GroundRoll = 2,
    BulletJump = 3,
    AirRoll = 4,
    AimGlide = 5,
    DoubleJump = 6,
    WallHop = 7,
    AirCoast = 8,
}

pub const WF_NAV_ACTION_SPRINT: i32 = WfNavActionId::Sprint as i32;
pub const WF_NAV_ACTION_SLIDE: i32 = WfNavActionId::Slide as i32;
pub const WF_NAV_ACTION_GROUND_ROLL: i32 = WfNavActionId::GroundRoll as i32;
pub const WF_NAV_ACTION_BULLET_JUMP: i32 = WfNavActionId::BulletJump as i32;
pub const WF_NAV_ACTION_AIR_ROLL: i32 = WfNavActionId::AirRoll as i32;
pub const WF_NAV_ACTION_AIM_GLIDE: i32 = WfNavActionId::AimGlide as i32;
pub const WF_NAV_ACTION_DOUBLE_JUMP: i32 = WfNavActionId::DoubleJump as i32;
pub const WF_NAV_ACTION_WALL_HOP: i32 = WfNavActionId::WallHop as i32;
pub const WF_NAV_ACTION_AIR_COAST: i32 = WfNavActionId::AirCoast as i32;

/// Opaque world handle holding loaded navmesh, PhysX geometry, HPA* macro graph, and cached local Flow Field.
#[derive(Default)]
pub struct WfNavWorld {
    raw_meshes: Vec<RawMesh>,
    nav: Option<Arc<Nav>>,
    geom: Option<Arc<Geometry>>,
    hpa: Option<HpaGraph>,
    flow_cache: Mutex<Option<(u32, [f32; 3], Arc<LocalFlowField>)>>,
}

impl WfNavWorld {
    fn rebuild_nav(&mut self) {
        if self.raw_meshes.is_empty() {
            self.nav = None;
            self.hpa = None;
        } else {
            let nav = Nav::build_linked_geom(&self.raw_meshes, &[], self.geom.as_deref());
            let hpa = HpaGraph::build(&nav, &[]);
            self.nav = Some(Arc::new(nav));
            self.hpa = Some(hpa);
        }
        if let Ok(mut fc) = self.flow_cache.lock() {
            *fc = None;
        }
    }

    fn get_or_build_flow(&self, goal: [f32; 3]) -> Option<Arc<LocalFlowField>> {
        let nav = self.nav.as_deref()?;
        let t_goal = nav.locate(goal)?;
        if let Ok(fc) = self.flow_cache.lock() {
            if let Some((cached_tri, cached_goal, ref ff)) = *fc {
                if cached_tri == t_goal && d3(cached_goal, goal) < 0.75 {
                    return Some(Arc::clone(ff));
                }
            }
        }
        let ff = Arc::new(LocalFlowField::build(nav, t_goal, goal, None, 40.0, None, &[], 0.0));
        if let Ok(mut fc) = self.flow_cache.lock() {
            *fc = Some((t_goal, goal, Arc::clone(&ff)));
        }
        Some(ff)
    }

    fn query_path(&self, start: [f32; 3], goal: [f32; 3]) -> Result<Path, i32> {
        let nav = self.nav.as_deref().ok_or(WF_NAV_ERR_INVALID_STATE)?;
        let t_start = nav.locate(start).ok_or(WF_NAV_ERR_NO_PATH)?;
        let t_goal = nav.locate(goal).ok_or(WF_NAV_ERR_NO_PATH)?;
        let mut avoid: Vec<[f32; 3]> = Vec::new();
        let mut best: Option<Path> = None;
        for _ in 0..8 {
            let Some(path) = crate::plan_three_tier(
                nav,
                self.hpa.as_ref(),
                self.geom.as_deref(),
                None,
                t_start,
                start,
                t_goal,
                goal,
                &avoid,
                1.6,
                120.0,
                None,
                None,
            ) else {
                break;
            };
            let clips = self
                .geom
                .as_deref()
                .map(|g| Nav::audit_corridor_clips_ex(g, &path.pts, &path.jumps, nav.exempt_boxes()))
                .unwrap_or_default();
            if clips.is_empty() {
                return Ok(path);
            }
            let clip_pt = clips[0].2;
            if best.is_none() {
                best = Some(path);
            }
            if avoid.iter().any(|&a| d3(a, clip_pt) < 0.8) {
                break;
            }
            avoid.push(clip_pt);
        }
        best.ok_or(WF_NAV_ERR_NO_PATH)
    }
}

fn map_action(action: MpcAction) -> (i32, f32) {
    match action {
        MpcAction::Sprint => (WF_NAV_ACTION_SPRINT, 0.0),
        MpcAction::Slide => (WF_NAV_ACTION_SLIDE, 0.0),
        MpcAction::GroundRoll => (WF_NAV_ACTION_GROUND_ROLL, 0.0),
        MpcAction::BulletJump { pitch_rad } => (WF_NAV_ACTION_BULLET_JUMP, pitch_rad),
        MpcAction::AirRoll | MpcAction::GlideRoll => (WF_NAV_ACTION_AIR_ROLL, 0.0),
        MpcAction::AimGlide => (WF_NAV_ACTION_AIM_GLIDE, 0.0),
        MpcAction::DoubleJump | MpcAction::BrakeDoubleJump => (WF_NAV_ACTION_DOUBLE_JUMP, 0.0),
        MpcAction::MeleeSlam => (WF_NAV_ACTION_AIR_COAST, -1.0),
        MpcAction::WallHop => (WF_NAV_ACTION_WALL_HOP, 0.0),
        MpcAction::AirCoast => (WF_NAV_ACTION_AIR_COAST, 0.0),
    }
}

unsafe fn read_vec3(p: *const f32) -> [f32; 3] {
    let s = slice::from_raw_parts(p, 3);
    [s[0], s[1], s[2]]
}

#[no_mangle]
pub extern "C" fn wf_nav_world_create() -> *mut WfNavWorld {
    catch_unwind(AssertUnwindSafe(|| Box::into_raw(Box::new(WfNavWorld::default()))))
        .unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn wf_nav_world_destroy(world: *mut WfNavWorld) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !world.is_null() {
            drop(Box::from_raw(world));
        }
    }));
}

#[no_mangle]
pub unsafe extern "C" fn wf_nav_load_navmesh(
    world: *mut WfNavWorld,
    verts_ptr: *const f32,
    vert_count: usize,
    edges_ptr: *const u16,
    edge_count: usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if world.is_null() || verts_ptr.is_null() || edges_ptr.is_null() {
            return WF_NAV_ERR_NULL;
        }
        if vert_count == 0 || edge_count == 0 {
            return WF_NAV_ERR_INVALID_STATE;
        }
        let Some(vert_floats) = vert_count.checked_mul(3) else {
            return WF_NAV_ERR_INVALID_STATE;
        };
        let Some(edge_u16s) = edge_count.checked_mul(4) else {
            return WF_NAV_ERR_INVALID_STATE;
        };

        let raw_verts = slice::from_raw_parts(verts_ptr, vert_floats);
        let raw_edges = slice::from_raw_parts(edges_ptr, edge_u16s);

        let verts: Vec<[f32; 3]> = raw_verts
            .chunks_exact(3)
            .map(|c| [c[0], c[1], c[2]])
            .collect();
        let edges: Vec<[u16; 4]> = raw_edges
            .chunks_exact(4)
            .map(|c| [c[0], c[1], c[2], c[3]])
            .collect();

        let w = &mut *world;
        w.raw_meshes = vec![RawMesh { verts, edges }];
        w.rebuild_nav();
        WF_NAV_OK
    }))
    .unwrap_or(WF_NAV_ERR_PANIC)
}

#[no_mangle]
pub unsafe extern "C" fn wf_nav_load_physx_tris(
    world: *mut WfNavWorld,
    tris_ptr: *const f32,
    tri_count: usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if world.is_null() || (tri_count > 0 && tris_ptr.is_null()) {
            return WF_NAV_ERR_NULL;
        }
        let w = &mut *world;
        if tri_count == 0 {
            w.geom = None;
        } else {
            let Some(tri_floats) = tri_count.checked_mul(9) else {
                return WF_NAV_ERR_INVALID_STATE;
            };
            let raw_tris = slice::from_raw_parts(tris_ptr, tri_floats);
            let tris: Vec<[[f32; 3]; 3]> = raw_tris
                .chunks_exact(9)
                .map(|c| {
                    [
                        [c[0], c[1], c[2]],
                        [c[3], c[4], c[5]],
                        [c[6], c[7], c[8]],
                    ]
                })
                .collect();
            w.geom = Some(Arc::new(Geometry::from_tris(tris)));
        }
        if !w.raw_meshes.is_empty() {
            w.rebuild_nav();
        }
        WF_NAV_OK
    }))
    .unwrap_or(WF_NAV_ERR_PANIC)
}

#[no_mangle]
pub unsafe extern "C" fn wf_nav_query_path(
    world: *const WfNavWorld,
    start: *const f32,
    goal: *const f32,
    out_pts: *mut *mut f32,
    out_jumps: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if world.is_null()
            || start.is_null()
            || goal.is_null()
            || out_pts.is_null()
            || out_jumps.is_null()
            || out_len.is_null()
        {
            return WF_NAV_ERR_NULL;
        }
        *out_pts = ptr::null_mut();
        *out_jumps = ptr::null_mut();
        *out_len = 0;

        let w = &*world;
        let p_start = read_vec3(start);
        let p_goal = read_vec3(goal);

        let path = match w.query_path(p_start, p_goal) {
            Ok(p) => p,
            Err(code) => return code,
        };
        let len = path.pts.len();
        if len == 0 {
            return WF_NAV_ERR_NO_PATH;
        }

        let mut flat_pts = Vec::with_capacity(len * 3);
        for p in &path.pts {
            flat_pts.extend_from_slice(p);
        }
        // Pad jumps to `len` elements so `wf_nav_free_path` can free by `len`.
        let mut jumps = vec![0u8; len];
        for (dst, &j) in jumps.iter_mut().zip(path.jumps.iter()) {
            *dst = u8::from(j);
        }

        *out_pts = Box::into_raw(flat_pts.into_boxed_slice()) as *mut f32;
        *out_jumps = Box::into_raw(jumps.into_boxed_slice()) as *mut u8;
        *out_len = len;
        WF_NAV_OK
    }))
    .unwrap_or(WF_NAV_ERR_PANIC)
}

#[no_mangle]
pub unsafe extern "C" fn wf_nav_free_path(pts: *mut f32, jumps: *mut u8, len: usize) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if len == 0 {
            return;
        }
        if !pts.is_null() {
            if let Some(n) = len.checked_mul(3) {
                drop(Box::from_raw(ptr::slice_from_raw_parts_mut(pts, n)));
            }
        }
        if !jumps.is_null() {
            drop(Box::from_raw(ptr::slice_from_raw_parts_mut(jumps, len)));
        }
    }));
}

#[no_mangle]
pub unsafe extern "C" fn wf_nav_flow_sample(
    world: *const WfNavWorld,
    pos: *const f32,
    goal: *const f32,
    out_dir_xz: *mut f32,
    out_cost: *mut f32,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if world.is_null()
            || pos.is_null()
            || goal.is_null()
            || out_dir_xz.is_null()
            || out_cost.is_null()
        {
            return WF_NAV_ERR_NULL;
        }
        let w = &*world;
        if w.nav.is_none() {
            return WF_NAV_ERR_INVALID_STATE;
        }

        let p = read_vec3(pos);
        let g = read_vec3(goal);
        let nav = w.nav.as_deref().unwrap();

        let (dir, cost) = if let Some(ff) = w.get_or_build_flow(g) {
            if let Some(sample) = ff.sample(nav, p) {
                (sample.dir_xz, sample.cost_to_go)
            } else {
                let dx = g[0] - p[0];
                let dz = g[2] - p[2];
                let norm = dx.hypot(dz);
                (if norm > 1e-6 { [dx / norm, dz / norm] } else { [0.0, 0.0] }, d3(p, g))
            }
        } else {
            let dx = g[0] - p[0];
            let dz = g[2] - p[2];
            let norm = dx.hypot(dz);
            (if norm > 1e-6 { [dx / norm, dz / norm] } else { [0.0, 0.0] }, d3(p, g))
        };

        let out = slice::from_raw_parts_mut(out_dir_xz, 2);
        out[0] = dir[0];
        out[1] = dir[1];
        *out_cost = cost;
        WF_NAV_OK
    }))
    .unwrap_or(WF_NAV_ERR_PANIC)
}

#[no_mangle]
pub unsafe extern "C" fn wf_nav_mpc_step(
    world: *const WfNavWorld,
    pos: *const f32,
    vel: *const f32,
    yaw: f32,
    goal: *const f32,
    out_action_id: *mut i32,
    out_pitch_rad: *mut f32,
    out_score: *mut f32,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if world.is_null()
            || pos.is_null()
            || vel.is_null()
            || goal.is_null()
            || out_action_id.is_null()
            || out_pitch_rad.is_null()
            || out_score.is_null()
        {
            return WF_NAV_ERR_NULL;
        }
        let w = &*world;
        if w.nav.is_none() {
            return WF_NAV_ERR_INVALID_STATE;
        }

        let p = read_vec3(pos);
        let v = read_vec3(vel);
        let g = read_vec3(goal);

        let path = match w.query_path(p, g) {
            Ok(path) => path,
            Err(code) => return code,
        };
        if path.pts.len() < 2 {
            return WF_NAV_ERR_NO_PATH;
        }

        let req = MpcRequest {
            now_ms: 0,
            route_gen: 1,
            player: p,
            vel: v,
            cam_forward: [yaw.cos(), yaw.sin()],
            grounded: v[1].abs() < 0.25,
            can_double_jump: true,
            can_air_roll: true,
            bj_cd_ok: true,
            roll_cd_ok: true,
            aligned: true,
            extracting: false,
            stop: g,
            route_pts: path.pts,
            route_jumps: path.jumps,
            physics: PhysicsModel::default(),
            combat_hint: CombatMovementHint::default(),
            prev_first: None,
            geom: w.geom.clone(),
            clearance: None,
            nav: w.nav.clone(),
            flow_field: w.get_or_build_flow(g),
            dynamic_obstacles: Vec::new(),
        };

        let Some(plan) = plan_mpc(&req) else {
            return WF_NAV_ERR_NO_PATH;
        };
        let Some(first) = plan.first() else {
            return WF_NAV_ERR_NO_PATH;
        };

        let (action_id, pitch_rad) = map_action(first);
        *out_action_id = action_id;
        *out_pitch_rad = pitch_rad;
        *out_score = plan.score;
        WF_NAV_OK
    }))
    .unwrap_or(WF_NAV_ERR_PANIC)
}

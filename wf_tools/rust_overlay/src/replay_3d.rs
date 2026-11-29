//! 3D OpenGL-вьюпорт (`eframe::glow` + `egui_glow::CallbackFn`) для автономного просмотрщика `wf-replay`.
//! Отрисовывает Static World Collision, Navigation Mesh, 3D-маршрут с Parkour Links и Traversal Portals,
//! капсулу игрока, Dynamic Obstacles, Interactive Barriers, Ballistic Arc Check и Counterfactual Rollout.
#![allow(dead_code)]

use crate::geometry::DynamicObstacleKind;
use crate::replay::{
    nearest_point_on_route, ArcProbe, CounterfactualRollout, DecisionFrame, ReplaySession,
    RouteSnapshot, SharedLayers,
};
use crate::replay_2d::deviation_color;
use crate::scene::SceneDump;
use crate::walk_core::{InteractiveBarrier, InteractiveBarrierKind};
use eframe::egui::{self, Align2, Color32, FontId, Key, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use eframe::glow::{self, HasContext};
use std::sync::{Arc, Mutex};

const MAX_COLLISION_TRIS: usize = 60_000;
const VERT_STRIDE_FLOATS: usize = 7; // [x, y, z, r, g, b, a]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollisionDisplay {
    Shaded,
    Wireframe,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraMode {
    Follow,
    FreeFly,
    FirstPerson,
}

pub struct Viewport3DState {
    pub camera_mode: CameraMode,
    pub collision: CollisionDisplay,
    pub free_pos: [f32; 3],
    pub free_yaw: f32,
    pub free_pitch: f32,
    pub follow_dist: f32,
    pub follow_yaw_offset: f32,
    pub follow_pitch: f32,
    free_initialized: bool,
    cached_world_key: (usize, u32),
    cached_col_tris: Vec<f32>,
    cached_col_wire: Vec<f32>,
    cached_nav_tris: Vec<f32>,
    cached_nav_wire: Vec<f32>,
    cached_portals: Vec<[f32; 3]>,
    gl_slot: Arc<Mutex<Option<GlRenderer>>>,
}

impl Default for Viewport3DState {
    fn default() -> Self {
        Self {
            camera_mode: CameraMode::Follow,
            collision: CollisionDisplay::Shaded,
            free_pos: [0.0, 4.0, -8.0],
            free_yaw: 0.0,
            free_pitch: -0.35,
            follow_dist: 9.0,
            follow_yaw_offset: 0.0,
            follow_pitch: 0.42,
            free_initialized: false,
            cached_world_key: (0, u32::MAX),
            cached_col_tris: Vec::new(),
            cached_col_wire: Vec::new(),
            cached_nav_tris: Vec::new(),
            cached_nav_wire: Vec::new(),
            cached_portals: Vec::new(),
            gl_slot: Arc::new(Mutex::new(None)),
        }
    }
}

impl Viewport3DState {
    fn ensure_world_cache(&mut self, world: Option<&SceneDump>, world_version: u32) {
        let key = (world.map_or(0, |w| w as *const SceneDump as usize), world_version);
        if self.cached_world_key == key {
            return;
        }
        self.cached_world_key = key;
        self.cached_col_tris.clear();
        self.cached_col_wire.clear();
        self.cached_nav_tris.clear();
        self.cached_nav_wire.clear();
        self.cached_portals.clear();

        let Some(world) = world else {
            return;
        };
        if let Some(tris) = world.collision.as_ref().map(|g| g.export_world_tris(MAX_COLLISION_TRIS)) {
            build_collision_buffers(&tris, &mut self.cached_col_tris, &mut self.cached_col_wire);
        }
        let nav_tris = world.nav.tri_vertices();
        build_navmesh_buffers(&nav_tris, &mut self.cached_nav_tris, &mut self.cached_nav_wire);
        self.cached_portals = world.nav.portal_points();
    }
}

// ---------------------------------------------------------------------------
// Pure-CPU 3D math (column-major OpenGL matrices, +Y up)
// ---------------------------------------------------------------------------

#[inline]
fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn add3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn scale3(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn norm3(a: [f32; 3]) -> [f32; 3] {
    let len = dot3(a, a).sqrt();
    if len > 1e-6 {
        [a[0] / len, a[1] / len, a[2] / len]
    } else {
        [0.0, 0.0, 1.0]
    }
}

#[inline]
fn dir_from_yaw_pitch(yaw: f32, pitch: f32) -> [f32; 3] {
    let cp = pitch.cos();
    [yaw.sin() * cp, pitch.sin(), yaw.cos() * cp]
}

/// Column-major OpenGL right-handed perspective projection matrix (NDC z in [-1, 1]).
pub fn perspective_mat4(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> [f32; 16] {
    let f = 1.0 / (fov_y_rad * 0.5).tan().max(1e-5);
    let aspect = aspect.max(1e-4);
    let nf = 1.0 / (near - far);
    [
        f / aspect,
        0.0,
        0.0,
        0.0,
        0.0,
        f,
        0.0,
        0.0,
        0.0,
        0.0,
        (far + near) * nf,
        -1.0,
        0.0,
        0.0,
        2.0 * far * near * nf,
        0.0,
    ]
}

/// Column-major OpenGL right-handed look-at view matrix.
pub fn look_at_mat4(eye: [f32; 3], target: [f32; 3], up: [f32; 3]) -> [f32; 16] {
    let f = norm3(sub3(target, eye));
    let mut s = cross3(f, up);
    if dot3(s, s) < 1e-8 {
        s = cross3(f, [1.0, 0.0, 0.0]);
    }
    let s = norm3(s);
    let u = cross3(s, f);
    [
        s[0],
        u[0],
        -f[0],
        0.0,
        s[1],
        u[1],
        -f[1],
        0.0,
        s[2],
        u[2],
        -f[2],
        0.0,
        -dot3(s, eye),
        -dot3(u, eye),
        dot3(f, eye),
        1.0,
    ]
}

/// Column-major 4x4 matrix multiplication (`a * b`).
pub fn mul_mat4(a: [f32; 16], b: [f32; 16]) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for col in 0..4 {
        for row in 0..4 {
            out[col * 4 + row] = a[row] * b[col * 4]
                + a[4 + row] * b[col * 4 + 1]
                + a[8 + row] * b[col * 4 + 2]
                + a[12 + row] * b[col * 4 + 3];
        }
    }
    out
}

fn frame_eye(frame: &DecisionFrame) -> [f32; 3] {
    if frame.eye[0] != 0.0 || frame.eye[1] != 0.0 || frame.eye[2] != 0.0 {
        frame.eye
    } else {
        [frame.player[0], frame.player[1] + 1.5, frame.player[2]]
    }
}

/// Computes `(camera_eye, view_projection_mat4)` for the active `CameraMode`.
pub fn compute_camera_vp(
    state: &Viewport3DState,
    frame: &DecisionFrame,
    aspect: f32,
) -> ([f32; 3], [f32; 16]) {
    let (eye, target) = match state.camera_mode {
        CameraMode::Follow => {
            let target = [frame.player[0], frame.player[1] + 1.3, frame.player[2]];
            let yaw = frame.yaw + state.follow_yaw_offset;
            let pitch = state.follow_pitch.clamp(-1.45, 1.45);
            let dist = state.follow_dist.clamp(2.0, 60.0);
            let cp = pitch.cos();
            let eye = [
                target[0] - yaw.sin() * cp * dist,
                target[1] + pitch.sin() * dist,
                target[2] - yaw.cos() * cp * dist,
            ];
            (eye, target)
        }
        CameraMode::FreeFly => {
            let eye = state.free_pos;
            let fwd = dir_from_yaw_pitch(state.free_yaw, state.free_pitch.clamp(-1.52, 1.52));
            (eye, add3(eye, fwd))
        }
        CameraMode::FirstPerson => {
            let eye = frame_eye(frame);
            let fwd = dir_from_yaw_pitch(frame.yaw, frame.pitch.clamp(-1.52, 1.52));
            (eye, add3(eye, fwd))
        }
    };
    let proj = perspective_mat4(60.0_f32.to_radians(), aspect, 0.15, 600.0);
    let view = look_at_mat4(eye, target, [0.0, 1.0, 0.0]);
    (eye, mul_mat4(proj, view))
}

// ---------------------------------------------------------------------------
// Vertex buffer builders (interleaved [x, y, z, r, g, b, a])
// ---------------------------------------------------------------------------

#[inline]
fn push_vert(out: &mut Vec<f32>, p: [f32; 3], c: [f32; 4]) {
    out.extend_from_slice(&[p[0], p[1], p[2], c[0], c[1], c[2], c[3]]);
}

#[inline]
fn push_line(out: &mut Vec<f32>, a: [f32; 3], b: [f32; 3], c: [f32; 4]) {
    push_vert(out, a, c);
    push_vert(out, b, c);
}

#[inline]
fn push_tri(out: &mut Vec<f32>, a: [f32; 3], b: [f32; 3], c: [f32; 3], col: [f32; 4]) {
    push_vert(out, a, col);
    push_vert(out, b, col);
    push_vert(out, c, col);
}

pub fn build_collision_buffers(
    tris: &[[[f32; 3]; 3]],
    shaded_out: &mut Vec<f32>,
    wire_out: &mut Vec<f32>,
) {
    let key_light = norm3([0.42, 0.82, 0.38]);
    let rim_light = norm3([-0.55, 0.35, -0.75]);
    shaded_out.reserve(tris.len() * 3 * VERT_STRIDE_FLOATS);
    wire_out.reserve(tris.len() * 6 * VERT_STRIDE_FLOATS);
    let wire_col = [0.48, 0.58, 0.72, 0.50];
    for t in tris {
        let n = norm3(cross3(sub3(t[1], t[0]), sub3(t[2], t[0])));
        let ndl = dot3(n, key_light).abs();
        let rim = dot3(n, rim_light).abs();
        let up = n[1].abs();
        // Разделяем тон горизонтальных поверхностей (пол/потолок) и вертикальных стен.
        let shade = (0.28 + 0.56 * ndl + 0.16 * rim).min(1.0);
        let base = if up > 0.65 {
            [0.34, 0.40, 0.48]
        } else {
            [0.44, 0.47, 0.54]
        };
        let col = [base[0] * shade, base[1] * shade, base[2] * shade, 0.94];
        push_tri(shaded_out, t[0], t[1], t[2], col);
        push_line(wire_out, t[0], t[1], wire_col);
        push_line(wire_out, t[1], t[2], wire_col);
        push_line(wire_out, t[2], t[0], wire_col);
    }
}

pub fn build_navmesh_buffers(
    nav_tris: &[([[f32; 3]; 3], u32)],
    tris_out: &mut Vec<f32>,
    wire_out: &mut Vec<f32>,
) {
    tris_out.reserve(nav_tris.len() * 3 * VERT_STRIDE_FLOATS);
    wire_out.reserve(nav_tris.len() * 6 * VERT_STRIDE_FLOATS);
    let lift = |p: [f32; 3]| [p[0], p[1] + 0.03, p[2]];
    for &(t, comp) in nav_tris {
        let hue_shift = ((comp.wrapping_mul(37)) % 5) as f32 * 0.06;
        let fill = [0.16 + hue_shift, 0.46, 0.64 - hue_shift * 0.5, 0.34];
        let edge = [0.35, 0.80, 0.96, 0.55];
        let (a, b, c) = (lift(t[0]), lift(t[1]), lift(t[2]));
        push_tri(tris_out, a, b, c, fill);
        push_line(wire_out, a, b, edge);
        push_line(wire_out, b, c, edge);
        push_line(wire_out, c, a, edge);
    }
}

pub fn append_capsule_wireframe(
    lines: &mut Vec<f32>,
    base: [f32; 3],
    radius: f32,
    height: f32,
    col: [f32; 4],
) {
    let segs = 12usize;
    let y_bot = base[1] + radius.min(height * 0.4);
    let y_top = base[1] + (height - radius).max(radius);
    let apex_bot = [base[0], base[1], base[2]];
    let apex_top = [base[0], base[1] + height, base[2]];
    for i in 0..segs {
        let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        let b0 = [base[0] + c0 * radius, y_bot, base[2] + s0 * radius];
        let b1 = [base[0] + c1 * radius, y_bot, base[2] + s1 * radius];
        let t0 = [base[0] + c0 * radius, y_top, base[2] + s0 * radius];
        let t1 = [base[0] + c1 * radius, y_top, base[2] + s1 * radius];
        push_line(lines, b0, b1, col);
        push_line(lines, t0, t1, col);
        if i % 3 == 0 {
            push_line(lines, b0, t0, col);
            push_line(lines, apex_bot, b0, col);
            push_line(lines, apex_top, t0, col);
        }
    }
}

pub fn append_player_geometry(lines: &mut Vec<f32>, frame: &DecisionFrame) {
    append_capsule_wireframe(lines, frame.player, 0.38, 1.80, [1.0, 0.35, 0.35, 1.0]);
    let chest = [frame.player[0], frame.player[1] + 1.0, frame.player[2]];
    let vel_end = add3(chest, scale3(frame.vel, 0.25));
    push_line(lines, chest, vel_end, [1.0, 0.88, 0.25, 1.0]);

    let eye = frame_eye(frame);
    let look_end = add3(eye, scale3(dir_from_yaw_pitch(frame.yaw, frame.pitch), 2.5));
    push_line(lines, eye, look_end, [0.30, 0.95, 1.0, 1.0]);
}

/// Строит объёмный треугольный сегмент-ленту (ribbon) шириной `2 * half_width` между точками `a` и `b`.
/// Для вырожденных сегментов (< 1e-4 м) ничего не добавляет.
pub fn append_ribbon_segment(
    tris: &mut Vec<f32>,
    a: [f32; 3],
    b: [f32; 3],
    half_width: f32,
    col: [f32; 4],
    with_fin: bool,
) {
    let delta = sub3(b, a);
    let len = dot3(delta, delta).sqrt();
    if !len.is_finite() || len < 1e-4 || half_width <= 0.0 {
        return;
    }
    let dir = scale3(delta, 1.0 / len);
    let mut side = cross3(dir, [0.0, 1.0, 0.0]);
    if dot3(side, side) < 1e-6 {
        side = [1.0, 0.0, 0.0];
    } else {
        side = norm3(side);
    }
    let s = scale3(side, half_width);
    let a0 = sub3(a, s);
    let a1 = add3(a, s);
    let b0 = sub3(b, s);
    let b1 = add3(b, s);
    push_tri(tris, a0, a1, b1, col);
    push_tri(tris, a0, b1, b0, col);

    if with_fin {
        let up = [0.0, half_width * 0.55, 0.0];
        let fin_col = [col[0], col[1], col[2], col[3] * 0.72];
        let au = add3(a, up);
        let bu = add3(b, up);
        push_tri(tris, a, au, bu, fin_col);
        push_tri(tris, a, bu, b, fin_col);
    }
}

pub fn append_route_geometry(
    tris: &mut Vec<f32>,
    lines: &mut Vec<f32>,
    route: Option<&RouteSnapshot>,
) {
    let Some(route) = route else {
        return;
    };
    let committed_col = [0.22, 0.92, 0.50, 0.88];
    let dynamic_col = [0.98, 0.70, 0.22, 0.85];
    let jump_col = [1.0, 0.42, 0.16, 0.92];
    for (i, w) in route.pts.windows(2).enumerate() {
        let a = [w[0][0], w[0][1] + 0.17, w[0][2]];
        let b = [w[1][0], w[1][1] + 0.17, w[1][2]];
        let is_jump = route.jumps.get(i).copied().unwrap_or(false);
        if is_jump {
            let steps = 6usize;
            let mut prev = a;
            for s in 1..=steps {
                let t = s as f32 / steps as f32;
                let arc_y = 4.0 * t * (1.0 - t) * 0.9;
                let cur = [
                    a[0] + (b[0] - a[0]) * t,
                    a[1] + (b[1] - a[1]) * t + arc_y,
                    a[2] + (b[2] - a[2]) * t,
                ];
                append_ribbon_segment(tris, prev, cur, 0.13, jump_col, true);
                push_line(lines, prev, cur, [1.0, 0.78, 0.45, 0.95]);
                prev = cur;
            }
        } else {
            let is_committed = i + 1 < route.committed_prefix_len;
            let col = if is_committed { committed_col } else { dynamic_col };
            append_ribbon_segment(tris, a, b, 0.13, col, false);
            push_line(lines, a, b, [col[0], col[1], col[2], 1.0]);
        }
    }
    if let Some(stop) = route.stop {
        append_cross(lines, [stop[0], stop[1] + 0.5, stop[2]], 0.55, [1.0, 0.85, 0.20, 1.0]);
    }
}

pub fn append_portals_geometry(lines: &mut Vec<f32>, portals: &[[f32; 3]]) {
    let portal_col = [0.78, 0.45, 1.0, 0.95];
    for &p in portals {
        let bot = [p[0], p[1] + 0.1, p[2]];
        let top = [p[0], p[1] + 2.2, p[2]];
        let mid = [p[0], p[1] + 1.15, p[2]];
        push_line(lines, bot, top, portal_col);
        append_cross(lines, mid, 0.45, portal_col);
    }
}

pub fn append_trail_geometry(
    tris: &mut Vec<f32>,
    lines: &mut Vec<f32>,
    trail_frames: &[DecisionFrame],
    active_route_version: u32,
) {
    if trail_frames.len() < 2 {
        return;
    }
    let active_col = [1.0, 0.82, 0.28, 0.88];
    let old_col = [0.80, 0.65, 0.30, 0.40];
    for w in trail_frames.windows(2) {
        let a = [w[0].player[0], w[0].player[1] + 0.09, w[0].player[2]];
        let b = [w[1].player[0], w[1].player[1] + 0.09, w[1].player[2]];
        let is_active = w[1].route_version == active_route_version;
        let col = if is_active { active_col } else { old_col };
        append_ribbon_segment(tris, a, b, if is_active { 0.085 } else { 0.055 }, col, false);
        if is_active {
            push_line(lines, a, b, [1.0, 0.92, 0.55, 0.85]);
        }
    }
}

pub fn append_deviation_geometry(
    tris: &mut Vec<f32>,
    lines: &mut Vec<f32>,
    player: [f32; 3],
    nearest: [f32; 3],
    dist_m: f32,
) {
    let c32 = deviation_color(dist_m);
    let col = [
        c32.r() as f32 / 255.0,
        c32.g() as f32 / 255.0,
        c32.b() as f32 / 255.0,
        0.95,
    ];
    let a = [player[0], player[1] + 0.26, player[2]];
    let b = [nearest[0], nearest[1] + 0.26, nearest[2]];
    append_ribbon_segment(tris, a, b, 0.05, [col[0], col[1], col[2], 0.72], false);
    push_line(lines, a, b, col);
    append_cross(lines, b, 0.28, col);
}

fn append_cross(lines: &mut Vec<f32>, p: [f32; 3], r: f32, col: [f32; 4]) {
    push_line(lines, [p[0] - r, p[1], p[2]], [p[0] + r, p[1], p[2]], col);
    push_line(lines, [p[0], p[1] - r, p[2]], [p[0], p[1] + r, p[2]], col);
    push_line(lines, [p[0], p[1], p[2] - r], [p[0], p[1], p[2] + r], col);
}

fn append_aabb(
    tris: &mut Vec<f32>,
    lines: &mut Vec<f32>,
    lo: [f32; 3],
    hi: [f32; 3],
    col: [f32; 4],
) {
    let c = [
        [lo[0], lo[1], lo[2]],
        [hi[0], lo[1], lo[2]],
        [hi[0], hi[1], lo[2]],
        [lo[0], hi[1], lo[2]],
        [lo[0], lo[1], hi[2]],
        [hi[0], lo[1], hi[2]],
        [hi[0], hi[1], hi[2]],
        [lo[0], hi[1], hi[2]],
    ];
    let edges = [
        (0, 1), (1, 2), (2, 3), (3, 0),
        (4, 5), (5, 6), (6, 7), (7, 4),
        (0, 4), (1, 5), (2, 6), (3, 7),
    ];
    for (i, j) in edges {
        push_line(lines, c[i], c[j], col);
    }
    let fill = [col[0], col[1], col[2], col[3] * 0.28];
    let faces = [
        (0, 1, 2, 3),
        (4, 5, 6, 7),
        (0, 1, 5, 4),
        (2, 3, 7, 6),
        (1, 2, 6, 5),
        (0, 3, 7, 4),
    ];
    for (a, b, d, e) in faces {
        push_tri(tris, c[a], c[b], c[d], fill);
        push_tri(tris, c[a], c[d], c[e], fill);
    }
}

pub fn append_dynamic_obstacles(
    tris: &mut Vec<f32>,
    lines: &mut Vec<f32>,
    frame: &DecisionFrame,
) {
    for obs in &frame.dynamic_obstacles {
        let col = match obs.kind {
            DynamicObstacleKind::PopUpBarrier => [1.0, 0.65, 0.15, 0.90],
            DynamicObstacleKind::TallPillar => [0.95, 0.30, 0.25, 0.90],
            DynamicObstacleKind::DoorLeaf => [0.75, 0.35, 0.95, 0.90],
            DynamicObstacleKind::MovingPlatform => [0.20, 0.85, 0.80, 0.90],
        };
        append_aabb(tris, lines, obs.lo, obs.hi, col);
    }
}

pub fn append_interactive_barriers(
    lines: &mut Vec<f32>,
    world_barriers: &[InteractiveBarrier],
    active: Option<InteractiveBarrier>,
) {
    let barrier_col = |k: InteractiveBarrierKind| match k {
        InteractiveBarrierKind::DestructibleGrate => [1.0, 0.55, 0.15, 0.95],
        InteractiveBarrierKind::ConsoleX => [0.25, 0.78, 1.0, 0.95],
        InteractiveBarrierKind::ForceHazard => [1.0, 0.20, 0.68, 0.95],
    };
    for &b in world_barriers {
        append_cross(lines, b.pos, 0.50, barrier_col(b.kind));
    }
    if let Some(b) = active {
        let col = barrier_col(b.kind);
        append_cross(lines, b.pos, 0.85, col);
        append_capsule_wireframe(lines, [b.pos[0], b.pos[1] - 0.5, b.pos[2]], 0.55, 1.0, col);
    }
}

pub fn append_arc_probes(lines: &mut Vec<f32>, probes: &[ArcProbe]) {
    for probe in probes {
        let col = if probe.clear {
            [0.20, 0.95, 0.35, 0.95]
        } else {
            [1.0, 0.22, 0.22, 0.95]
        };
        for w in probe.points.windows(2) {
            push_line(lines, w[0], w[1], col);
        }
        if !probe.clear {
            if let Some(hit) = probe.hit_pos.or_else(|| probe.points.last().copied()) {
                append_cross(lines, hit, 0.32, [1.0, 0.15, 0.15, 1.0]);
            }
        }
    }
}

pub fn append_rollout_ghost(
    tris: &mut Vec<f32>,
    lines: &mut Vec<f32>,
    rollout: Option<&CounterfactualRollout>,
    ghost_frame: Option<&DecisionFrame>,
) {
    let Some(r) = rollout else {
        return;
    };
    // Перестроенные маршруты симуляции (ярко-голубая лента чуть выше записанного маршрута)
    let sim_route_ribbon = [0.15, 0.90, 1.0, 0.72];
    let sim_route_line = [0.25, 0.95, 1.0, 0.95];
    for pr in &r.planned_routes {
        for w in pr.pts.windows(2) {
            let a = [w[0][0], w[0][1] + 0.34, w[0][2]];
            let b = [w[1][0], w[1][1] + 0.34, w[1][2]];
            append_ribbon_segment(tris, a, b, 0.09, sim_route_ribbon, false);
            push_line(lines, a, b, sim_route_line);
        }
    }
    let ghost_ribbon = [0.92, 0.36, 0.92, 0.78];
    let ghost_line = [0.98, 0.55, 0.98, 0.95];
    for w in r.frames.windows(2) {
        let a = [w[0].player[0], w[0].player[1] + 0.22, w[0].player[2]];
        let b = [w[1].player[0], w[1].player[1] + 0.22, w[1].player[2]];
        append_ribbon_segment(tris, a, b, 0.085, ghost_ribbon, false);
        push_line(lines, a, b, ghost_line);
    }
    if let Some(gf) = ghost_frame {
        append_capsule_wireframe(lines, gf.player, 0.38, 1.80, [0.95, 0.45, 0.95, 0.95]);
    }
}

// ---------------------------------------------------------------------------
// OpenGL (glow) renderer
// ---------------------------------------------------------------------------

struct GlRenderer {
    program: glow::NativeProgram,
    vao: glow::NativeVertexArray,
    vbo: glow::NativeBuffer,
    u_mvp: Option<glow::NativeUniformLocation>,
}

const VERT_SRC_330: &str = r#"#version 330 core
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec4 a_color;
uniform mat4 u_mvp;
out vec4 v_color;
void main() {
    v_color = a_color;
    gl_Position = u_mvp * vec4(a_pos, 1.0);
}
"#;

const FRAG_SRC_330: &str = r#"#version 330 core
in vec4 v_color;
out vec4 o_color;
void main() {
    o_color = v_color;
}
"#;

const VERT_SRC_140: &str = r#"#version 140
in vec3 a_pos;
in vec4 a_color;
uniform mat4 u_mvp;
out vec4 v_color;
void main() {
    v_color = a_color;
    gl_Position = u_mvp * vec4(a_pos, 1.0);
}
"#;

const FRAG_SRC_140: &str = r#"#version 140
in vec4 v_color;
out vec4 o_color;
void main() {
    o_color = v_color;
}
"#;

impl GlRenderer {
    unsafe fn try_compile(gl: &glow::Context, vert: &str, frag: &str) -> Result<glow::NativeProgram, String> {
        let program = gl.create_program()?;
        let vs = gl.create_shader(glow::VERTEX_SHADER)?;
        gl.shader_source(vs, vert);
        gl.compile_shader(vs);
        if !gl.get_shader_compile_status(vs) {
            let log = gl.get_shader_info_log(vs);
            gl.delete_shader(vs);
            gl.delete_program(program);
            return Err(format!("VS: {log}"));
        }
        let fs = gl.create_shader(glow::FRAGMENT_SHADER)?;
        gl.shader_source(fs, frag);
        gl.compile_shader(fs);
        if !gl.get_shader_compile_status(fs) {
            let log = gl.get_shader_info_log(fs);
            gl.delete_shader(vs);
            gl.delete_shader(fs);
            gl.delete_program(program);
            return Err(format!("FS: {log}"));
        }
        gl.attach_shader(program, vs);
        gl.attach_shader(program, fs);
        gl.bind_attrib_location(program, 0, "a_pos");
        gl.bind_attrib_location(program, 1, "a_color");
        gl.link_program(program);
        gl.detach_shader(program, vs);
        gl.detach_shader(program, fs);
        gl.delete_shader(vs);
        gl.delete_shader(fs);
        if !gl.get_program_link_status(program) {
            let log = gl.get_program_info_log(program);
            gl.delete_program(program);
            return Err(format!("Link: {log}"));
        }
        Ok(program)
    }

    unsafe fn new(gl: &glow::Context) -> Result<Self, String> {
        let program = Self::try_compile(gl, VERT_SRC_330, FRAG_SRC_330)
            .or_else(|_| Self::try_compile(gl, VERT_SRC_140, FRAG_SRC_140))?;
        let vao = gl.create_vertex_array()?;
        let vbo = gl.create_buffer()?;
        let u_mvp = gl.get_uniform_location(program, "u_mvp");
        gl.bind_vertex_array(Some(vao));
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
        let stride = (VERT_STRIDE_FLOATS * std::mem::size_of::<f32>()) as i32;
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, stride, 0);
        gl.enable_vertex_attrib_array(1);
        gl.vertex_attrib_pointer_f32(1, 4, glow::FLOAT, false, stride, 3 * std::mem::size_of::<f32>() as i32);
        gl.bind_vertex_array(None);
        gl.bind_buffer(glow::ARRAY_BUFFER, None);
        Ok(Self { program, vao, vbo, u_mvp })
    }

    unsafe fn draw(
        &self,
        gl: &glow::Context,
        mvp: &[f32; 16],
        tris_opaque: &[f32],
        tris_alpha: &[f32],
        lines: &[f32],
    ) {
        let prev_depth = gl.is_enabled(glow::DEPTH_TEST);
        let prev_blend = gl.is_enabled(glow::BLEND);
        let prev_cull = gl.is_enabled(glow::CULL_FACE);

        gl.enable(glow::DEPTH_TEST);
        gl.depth_func(glow::LEQUAL);
        gl.depth_mask(true);
        gl.clear(glow::DEPTH_BUFFER_BIT);
        gl.enable(glow::BLEND);
        gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
        gl.disable(glow::CULL_FACE);

        gl.use_program(Some(self.program));
        if let Some(loc) = self.u_mvp.as_ref() {
            gl.uniform_matrix_4_f32_slice(Some(loc), false, mvp);
        }
        gl.bind_vertex_array(Some(self.vao));
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vbo));

        let draw_slice = |data: &[f32], mode: u32| {
            let verts = data.len() / VERT_STRIDE_FLOATS;
            if verts == 0 {
                return;
            }
            let bytes = std::slice::from_raw_parts(
                data.as_ptr() as *const u8,
                std::mem::size_of_val(data),
            );
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes, glow::STREAM_DRAW);
            gl.draw_arrays(mode, 0, verts as i32);
        };

        // Opaque world collision first with depth writes
        draw_slice(tris_opaque, glow::TRIANGLES);

        // Translucent overlays (navmesh, dynamic obstacle fills) without clobbering depth
        gl.depth_mask(false);
        draw_slice(tris_alpha, glow::TRIANGLES);
        gl.depth_mask(true);

        // Wireframes, route, capsule, probes, rollout ghost
        draw_slice(lines, glow::LINES);

        // Restore GL state cleanly for egui_glow
        gl.bind_vertex_array(None);
        gl.bind_buffer(glow::ARRAY_BUFFER, None);
        gl.use_program(None);
        if !prev_depth {
            gl.disable(glow::DEPTH_TEST);
        }
        if !prev_blend {
            gl.disable(glow::BLEND);
        }
        if prev_cull {
            gl.enable(glow::CULL_FACE);
        }
    }
}

// ---------------------------------------------------------------------------
// Public egui panel entry point
// ---------------------------------------------------------------------------

fn draw_3d_hud_overlay(
    painter: &egui::Painter,
    rect: Rect,
    camera_mode: CameraMode,
    frame: &DecisionFrame,
    dev_m: Option<f32>,
) {
    let bg = Color32::from_rgba_unmultiplied(13, 17, 24, 195);
    let border = Stroke::new(1.0_f32, Color32::from_rgb(44, 54, 72));
    let mono = FontId::monospace(11.5);
    let font = FontId::proportional(11.0);

    // Верхняя левая плашка: отклонение + скорость + действие
    let dev_text = dev_m.map_or_else(|| "Откл.: —".to_owned(), |d| format!("Откл.: {d:.2} м"));
    let hud_text = format!("{}  |  {:.1} м/с  |  {}", dev_text, frame.speed, frame.action);
    let hud_w = (hud_text.chars().count() as f32 * 7.2 + 20.0).clamp(180.0, rect.width() - 20.0);
    let hud_rect = Rect::from_min_size(rect.min + Vec2::new(10.0, 10.0), Vec2::new(hud_w, 24.0));
    let accent = dev_m.map_or(Color32::from_rgb(160, 178, 200), deviation_color);
    painter.rect_filled(hud_rect, 5.0, bg);
    painter.rect_stroke(
        hud_rect,
        5.0,
        Stroke::new(1.0_f32, accent.gamma_multiply(0.65)),
        StrokeKind::Inside,
    );
    painter.text(
        Pos2::new(hud_rect.left() + 10.0, hud_rect.center().y),
        Align2::LEFT_CENTER,
        hud_text,
        mono,
        accent,
    );

    // Нижняя левая подсказка по управлению камерой
    let hint = match camera_mode {
        CameraMode::Follow => "ПКМ: вращение вокруг бота · Колесо: зум",
        CameraMode::FreeFly => "ПКМ: обзор · WASD/QE: полёт · Shift: быстрее",
        CameraMode::FirstPerson => "Камера от 1-го лица (взгляд бота)",
    };
    let hint_w = (hint.chars().count() as f32 * 6.4 + 18.0).min(rect.width() - 20.0);
    let hint_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 10.0, rect.bottom() - 30.0),
        Vec2::new(hint_w, 20.0),
    );
    painter.rect_filled(hint_rect, 5.0, bg);
    painter.rect_stroke(hint_rect, 5.0, border, StrokeKind::Inside);
    painter.text(
        Pos2::new(hint_rect.left() + 9.0, hint_rect.center().y),
        Align2::LEFT_CENTER,
        hint,
        font,
        Color32::from_rgb(185, 198, 218),
    );
}

pub fn draw_3d_viewport(
    ui: &mut egui::Ui,
    state: &mut Viewport3DState,
    layers: &SharedLayers,
    session: &ReplaySession,
) {
    // Только специфичные для 3D настройки (без дублирования общих слоёв)
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.strong("3D-вид");
        ui.separator();
        ui.weak("Камера:");
        for (mode, label) in [
            (CameraMode::Follow, "За ботом"),
            (CameraMode::FreeFly, "Свободная"),
            (CameraMode::FirstPerson, "От 1-го лица"),
        ] {
            if ui.selectable_label(state.camera_mode == mode, label).clicked() {
                if mode == CameraMode::FreeFly && !state.free_initialized {
                    if let Some(frame) = session.current_frame() {
                        let (eye, _) = compute_camera_vp(state, frame, 1.0);
                        state.free_pos = eye;
                        state.free_yaw = frame.yaw + state.follow_yaw_offset;
                        state.free_pitch = -state.follow_pitch.clamp(-1.4, 1.4);
                        state.free_initialized = true;
                    }
                }
                state.camera_mode = mode;
            }
        }
        ui.separator();
        ui.weak("Стены:");
        for (disp, label) in [
            (CollisionDisplay::Shaded, "Заливка"),
            (CollisionDisplay::Wireframe, "Каркас"),
            (CollisionDisplay::Off, "Скрыть"),
        ] {
            if ui.selectable_label(state.collision == disp, label).clicked() {
                state.collision = disp;
            }
        }
    });

    let avail = ui.available_size();
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(avail.x.max(120.0), avail.y.max(120.0)),
        Sense::click_and_drag(),
    );
    ui.painter().rect_filled(rect, 6.0, Color32::from_rgb(13, 17, 23));

    let Some(frame) = session.current_frame() else {
        return;
    };

    // Camera interaction (FreeFly WASD/QE + right-drag, Follow orbit/zoom)
    handle_camera_input(ui, &resp, state, frame);

    // Refresh static world buffers if world changed
    let world = session.current_world();
    state.ensure_world_cache(world, frame.world_version);

    let aspect = (rect.width() / rect.height().max(1.0)).max(0.1);
    let (_eye, mvp) = compute_camera_vp(state, frame, aspect);

    // Assemble draw buffers
    let mut tris_opaque = Vec::new();
    let mut tris_alpha = Vec::new();
    let mut lines = Vec::new();

    match state.collision {
        CollisionDisplay::Shaded => tris_opaque.extend_from_slice(&state.cached_col_tris),
        CollisionDisplay::Wireframe => lines.extend_from_slice(&state.cached_col_wire),
        CollisionDisplay::Off => {}
    }
    if layers.navmesh {
        tris_alpha.extend_from_slice(&state.cached_nav_tris);
        lines.extend_from_slice(&state.cached_nav_wire);
    }

    append_player_geometry(&mut lines, frame);

    let current_route = session.current_route();
    let deviation = current_route.and_then(|r| nearest_point_on_route(frame.player, r));

    if layers.route {
        append_route_geometry(&mut tris_alpha, &mut lines, current_route);
    }
    if layers.portals {
        append_portals_geometry(&mut lines, &state.cached_portals);
    }
    if layers.trail {
        let trail_end = (session.cursor + 1).min(session.replay.frames.len());
        append_trail_geometry(
            &mut tris_alpha,
            &mut lines,
            &session.replay.frames[..trail_end],
            frame.route_version,
        );
    }
    if layers.deviation {
        if let Some((nearest, dist_m)) = deviation {
            append_deviation_geometry(&mut tris_alpha, &mut lines, frame.player, nearest, dist_m);
        }
    }
    if layers.dynamic_obstacles {
        append_dynamic_obstacles(&mut tris_alpha, &mut lines, frame);
    }
    if layers.interactive_barriers {
        let wb = world.map_or(&[][..], |w| w.interactive_barriers.as_slice());
        append_interactive_barriers(&mut lines, wb, frame.active_barrier);
    }
    if layers.arc_probes {
        append_arc_probes(&mut lines, &frame.arc_probes);
    }
    if layers.rollout_ghost {
        append_rollout_ghost(
            &mut tris_alpha,
            &mut lines,
            session.rollout.as_ref(),
            session.rollout_frame_at_cursor(),
        );
    }

    let gl_slot = Arc::clone(&state.gl_slot);
    let cb = egui::PaintCallback {
        rect,
        callback: Arc::new(eframe::egui_glow::CallbackFn::new(move |info, painter| {
            let gl = painter.gl();
            let vp = info.viewport_in_pixels();
            let Ok(mut guard) = gl_slot.lock() else {
                return;
            };
            unsafe {
                gl.viewport(vp.left_px, vp.from_bottom_px, vp.width_px, vp.height_px);
                if guard.is_none() {
                    if let Ok(r) = GlRenderer::new(gl) {
                        *guard = Some(r);
                    }
                }
                if let Some(renderer) = guard.as_ref() {
                    renderer.draw(gl, &mvp, &tris_opaque, &tris_alpha, &lines);
                }
            }
        })),
    };
    let painter = ui.painter_at(rect);
    painter.add(cb);
    painter.rect_stroke(
        rect,
        6.0,
        Stroke::new(1.0_f32, Color32::from_rgb(38, 46, 62)),
        StrokeKind::Inside,
    );
    draw_3d_hud_overlay(&painter, rect, state.camera_mode, frame, deviation.map(|(_, d)| d));
}

fn handle_camera_input(
    ui: &egui::Ui,
    resp: &egui::Response,
    state: &mut Viewport3DState,
    frame: &DecisionFrame,
) {
    match state.camera_mode {
        CameraMode::Follow => {
            if resp.dragged_by(PointerButton::Secondary) {
                let d = resp.drag_delta();
                state.follow_yaw_offset -= d.x * 0.007;
                state.follow_pitch = (state.follow_pitch + d.y * 0.007).clamp(-1.35, 1.45);
            }
            if resp.hovered() {
                let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                if scroll.abs() > 0.1 {
                    state.follow_dist = (state.follow_dist * (1.0 - scroll * 0.0018)).clamp(2.0, 60.0);
                }
            }
        }
        CameraMode::FreeFly => {
            if !state.free_initialized {
                state.free_pos = [frame.player[0], frame.player[1] + 4.0, frame.player[2] - 8.0];
                state.free_yaw = frame.yaw;
                state.free_pitch = -0.35;
                state.free_initialized = true;
            }
            if resp.dragged_by(PointerButton::Secondary) {
                let d = resp.drag_delta();
                state.free_yaw -= d.x * 0.006;
                state.free_pitch = (state.free_pitch - d.y * 0.006).clamp(-1.50, 1.50);
            }
            if resp.hovered() || resp.has_focus() || resp.dragged_by(PointerButton::Secondary) {
                let (dt, fwd_k, back_k, left_k, right_k, up_k, down_k, fast) = ui.input(|i| {
                    (
                        i.unstable_dt.clamp(0.001, 0.05),
                        i.key_down(Key::W),
                        i.key_down(Key::S),
                        i.key_down(Key::A),
                        i.key_down(Key::D),
                        i.key_down(Key::E),
                        i.key_down(Key::Q),
                        i.modifiers.shift,
                    )
                });
                let speed = if fast { 32.0 } else { 14.0 } * dt;
                let fwd = dir_from_yaw_pitch(state.free_yaw, state.free_pitch);
                let right = norm3(cross3(fwd, [0.0, 1.0, 0.0]));
                let mut delta = [0.0f32; 3];
                if fwd_k {
                    delta = add3(delta, fwd);
                }
                if back_k {
                    delta = sub3(delta, fwd);
                }
                if right_k {
                    delta = add3(delta, right);
                }
                if left_k {
                    delta = sub3(delta, right);
                }
                if up_k {
                    delta[1] += 1.0;
                }
                if down_k {
                    delta[1] -= 1.0;
                }
                if dot3(delta, delta) > 1e-6 {
                    state.free_pos = add3(state.free_pos, scale3(norm3(delta), speed));
                    ui.ctx().request_repaint();
                }
            }
        }
        CameraMode::FirstPerson => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::DynamicObstacle;

    fn mul_mat4_vec4(m: [f32; 16], v: [f32; 4]) -> [f32; 4] {
        let mut out = [0.0f32; 4];
        for row in 0..4 {
            out[row] = m[row] * v[0]
                + m[4 + row] * v[1]
                + m[8 + row] * v[2]
                + m[12 + row] * v[3];
        }
        out
    }

    #[test]
    fn perspective_and_look_at_project_center_target_to_origin_ndc() {
        let proj = perspective_mat4(60.0_f32.to_radians(), 16.0 / 9.0, 0.1, 100.0);
        let view = look_at_mat4([0.0, 2.0, -10.0], [0.0, 2.0, 0.0], [0.0, 1.0, 0.0]);
        let vp = mul_mat4(proj, view);
        let clip = mul_mat4_vec4(vp, [0.0, 2.0, 0.0, 1.0]);
        assert!(clip[3] > 0.0);
        let ndc_x = clip[0] / clip[3];
        let ndc_y = clip[1] / clip[3];
        let ndc_z = clip[2] / clip[3];
        assert!(ndc_x.abs() < 1e-5, "ndc_x={ndc_x}");
        assert!(ndc_y.abs() < 1e-5, "ndc_y={ndc_y}");
        assert!(ndc_z > -1.0 && ndc_z < 1.0, "ndc_z={ndc_z}");
    }

    #[test]
    fn compute_camera_vp_handles_all_three_modes() {
        let frame = DecisionFrame {
            player: [10.0, 1.0, 20.0],
            eye: [10.0, 2.5, 20.0],
            yaw: 0.0,
            pitch: 0.0,
            ..Default::default()
        };
        let mut state = Viewport3DState::default();

        // Follow: behind player (-Z when yaw=0), elevated above
        state.camera_mode = CameraMode::Follow;
        let (eye_follow, vp_follow) = compute_camera_vp(&state, &frame, 1.5);
        assert!(eye_follow[2] < frame.player[2]);
        assert!(eye_follow[1] > frame.player[1] + 1.3);
        let clip_player = mul_mat4_vec4(vp_follow, [10.0, 2.3, 20.0, 1.0]);
        assert!((clip_player[0] / clip_player[3]).abs() < 1e-4);

        // FreeFly: exact free_pos
        state.camera_mode = CameraMode::FreeFly;
        state.free_pos = [3.0, 5.0, 7.0];
        state.free_yaw = 0.0;
        state.free_pitch = 0.0;
        let (eye_free, vp_free) = compute_camera_vp(&state, &frame, 1.5);
        assert_eq!(eye_free, [3.0, 5.0, 7.0]);
        let clip_ahead = mul_mat4_vec4(vp_free, [3.0, 5.0, 17.0, 1.0]);
        assert!((clip_ahead[0] / clip_ahead[3]).abs() < 1e-4);

        // FirstPerson: exact frame.eye looking along +Z
        state.camera_mode = CameraMode::FirstPerson;
        let (eye_fp, vp_fp) = compute_camera_vp(&state, &frame, 1.5);
        assert_eq!(eye_fp, frame.eye);
        let clip_fp = mul_mat4_vec4(vp_fp, [10.0, 2.5, 30.0, 1.0]);
        assert!((clip_fp[0] / clip_fp[3]).abs() < 1e-4);
    }

    #[test]
    fn vertex_builders_emit_valid_aligned_buffers() {
        let col_tris = vec![[[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 0.0, 2.0]]];
        let mut shaded = Vec::new();
        let mut wire = Vec::new();
        build_collision_buffers(&col_tris, &mut shaded, &mut wire);
        assert_eq!(shaded.len(), 3 * VERT_STRIDE_FLOATS);
        assert_eq!(wire.len(), 6 * VERT_STRIDE_FLOATS);

        let nav_tris = vec![([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]], 0u32)];
        let mut nav_fill = Vec::new();
        let mut nav_wire = Vec::new();
        build_navmesh_buffers(&nav_tris, &mut nav_fill, &mut nav_wire);
        assert_eq!(nav_fill.len(), 3 * VERT_STRIDE_FLOATS);
        assert_eq!(nav_wire.len(), 6 * VERT_STRIDE_FLOATS);

        let frame = DecisionFrame {
            player: [1.0, 0.0, 1.0],
            vel: [4.0, 0.0, 2.0],
            dynamic_obstacles: vec![DynamicObstacle {
                lo: [2.0, 0.0, 2.0],
                hi: [3.0, 2.0, 3.0],
                kind: DynamicObstacleKind::PopUpBarrier,
                pose: None,
                shape: None,
            }],
            arc_probes: vec![
                ArcProbe {
                    kind: "bj".into(),
                    points: vec![[1.0, 1.0, 1.0], [3.0, 2.0, 3.0]],
                    clear: true,
                    hit_pos: None,
                },
                ArcProbe {
                    kind: "bj".into(),
                    points: vec![[1.0, 1.0, 1.0], [2.0, 1.5, 2.0]],
                    clear: false,
                    hit_pos: Some([2.0, 1.5, 2.0]),
                },
            ],
            ..Default::default()
        };
        let route = RouteSnapshot {
            pts: vec![[0.0, 0.0, 0.0], [5.0, 0.0, 0.0], [10.0, 2.0, 0.0]],
            jumps: vec![false, true],
            stop: Some([10.0, 2.0, 0.0]),
            ..Default::default()
        };

        let mut dyn_tris = Vec::new();
        let mut lines = Vec::new();
        append_player_geometry(&mut lines, &frame);
        append_route_geometry(&mut dyn_tris, &mut lines, Some(&route));
        append_portals_geometry(&mut lines, &[[5.0, 0.0, 0.0]]);
        append_trail_geometry(&mut dyn_tris, &mut lines, &[frame.clone(), frame.clone()], 0);
        append_deviation_geometry(&mut dyn_tris, &mut lines, frame.player, [2.0, 0.0, 1.0], 1.0);
        append_dynamic_obstacles(&mut dyn_tris, &mut lines, &frame);
        append_arc_probes(&mut lines, &frame.arc_probes);
        let before_rollout = lines.len();
        let rollout = CounterfactualRollout {
            planned_routes: vec![route.clone()],
            frames: vec![frame.clone(), frame.clone()],
            ..Default::default()
        };
        append_rollout_ghost(&mut dyn_tris, &mut lines, Some(&rollout), Some(&frame));
        assert!(lines.len() > before_rollout, "rollout planned_routes and ghost must emit lines");

        assert!(!lines.is_empty());
        assert_eq!(lines.len() % (2 * VERT_STRIDE_FLOATS), 0);
        assert_eq!(dyn_tris.len() % (3 * VERT_STRIDE_FLOATS), 0);
    }

    #[test]
    fn ribbon_builder_handles_normal_vertical_and_degenerate_segments() {
        let mut tris = Vec::new();
        // Вырожденный сегмент — ничего не добавляет
        append_ribbon_segment(&mut tris, [1.0, 2.0, 3.0], [1.0, 2.0, 3.0], 0.15, [1.0; 4], true);
        assert!(tris.is_empty());

        // Обычный горизонтальный сегмент (2 треугольника = 6 вершин)
        append_ribbon_segment(&mut tris, [0.0, 0.0, 0.0], [5.0, 0.0, 0.0], 0.15, [0.2, 0.9, 0.4, 0.9], false);
        assert_eq!(tris.len(), 6 * VERT_STRIDE_FLOATS);
        assert!(tris.iter().all(|v| v.is_finite()));

        // Вертикальный сегмент с гребнем (4 треугольника = 12 вершин)
        tris.clear();
        append_ribbon_segment(&mut tris, [0.0, 0.0, 0.0], [0.0, 4.0, 0.0], 0.15, [1.0, 0.4, 0.2, 0.9], true);
        assert_eq!(tris.len(), 12 * VERT_STRIDE_FLOATS);
        assert!(tris.iter().all(|v| v.is_finite()));
    }
}

//! 3D OpenGL-вьюпорт (`eframe::glow` + `egui_glow::CallbackFn`) для автономного просмотрщика `wf-replay`.
//! Отрисовывает Static World Collision, 3D-маршрут с баллистическими Parkour Links,
//! капсулу игрока, Dynamic Obstacles, Interactive Barriers и Ballistic Arc Check.

use crate::geometry::DynamicObstacleKind;
use crate::replay::{
    dynamic_obstacles_fingerprint, nearest_point_on_route, ArcProbe, DecisionFrame,
    DynamicTargetKind, InspectedShape, LayerVisibility, ReplaySession, RouteSnapshot, SharedLayers,
};
use crate::scene::SceneDump;
use eframe::egui::{self, Align2, Color32, FontId, Key, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use eframe::glow::{self, HasContext};
use std::sync::{Arc, Mutex};
use wf_spatial::level_render::{
    analyze_path_clearance, pick_shape_3d_filtered, ClearanceClass, LayerKind, LevelGeometry,
};
use wf_spatial::physx::Geometry;
use wf_spatial::telemetry::{InteractiveBarrier, InteractiveBarrierKind};

/// Цвет индикатора отклонения от маршрута (зелёный < 1.5 м, жёлтый 1.5–4 м, красный > 4 м).
pub fn deviation_color(dist_m: f32) -> Color32 {
    if dist_m < 1.5 {
        Color32::from_rgb(72, 220, 138)
    } else if dist_m < 4.0 {
        Color32::from_rgb(248, 192, 68)
    } else {
        Color32::from_rgb(245, 92, 84)
    }
}

const VERT_STRIDE_FLOATS: usize = 7; // [x, y, z, r, g, b, a]
const DEFAULT_FOV_DEG: f32 = 75.0;
const DEFAULT_FOLLOW_DIST: f32 = 6.5;
const DEFAULT_FOLLOW_PITCH: f32 = 0.35;
const CAMERA_WALL_MARGIN: f32 = 0.35;
const CAMERA_WHISKER_RADIUS: f32 = 0.22;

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
    pub fov_deg: f32,
    pub camera_collision: bool,
    pub free_pos: [f32; 3],
    pub free_yaw: f32,
    pub free_pitch: f32,
    pub follow_dist: f32,
    pub follow_yaw_offset: f32,
    pub follow_pitch: f32,
    pub layer_vis: LayerVisibility,
    pub ceiling_cut: bool,
    pub ceiling_cut_height: f32,
    pub inspected: Option<InspectedShape>,
    pub navmesh_overlay: crate::navmesh_overlay::NavMeshOverlayState,
    follow_current_dist: Option<f32>,
    free_initialized: bool,
    cached_world_key: (usize, u32),
    cached_level: LevelGeometry,
    cached_collision_geom: Option<Arc<Geometry>>,
    cached_buf_key: (LayerVisibility, Option<i32>),
    cached_col_tris: Vec<f32>,
    cached_col_wire: Vec<f32>,
    cached_route_clearance: (usize, u32, u32, u64, Vec<ClearanceClass>),
    cached_trail_clearance: (usize, u32, usize, u64, Vec<ClearanceClass>),
    last_frame: Option<DecisionFrame>,
    gl_slot: Arc<Mutex<Option<GlRenderer>>>,
}

impl Default for Viewport3DState {
    fn default() -> Self {
        let layer_vis = LayerVisibility::default();
        Self {
            camera_mode: CameraMode::Follow,
            collision: CollisionDisplay::Shaded,
            fov_deg: DEFAULT_FOV_DEG,
            camera_collision: true,
            free_pos: [0.0, 4.0, -8.0],
            free_yaw: 0.0,
            free_pitch: -0.35,
            follow_dist: DEFAULT_FOLLOW_DIST,
            follow_yaw_offset: 0.0,
            follow_pitch: DEFAULT_FOLLOW_PITCH,
            layer_vis,
            ceiling_cut: false,
            ceiling_cut_height: 4.5,
            inspected: None,
            navmesh_overlay: crate::navmesh_overlay::NavMeshOverlayState::default(),
            follow_current_dist: None,
            free_initialized: false,
            cached_world_key: (0, u32::MAX),
            cached_level: LevelGeometry::default(),
            cached_collision_geom: None,
            cached_buf_key: (layer_vis, Some(i32::MIN)),
            cached_col_tris: Vec::new(),
            cached_col_wire: Vec::new(),
            cached_route_clearance: (0, u32::MAX, u32::MAX, 0, Vec::new()),
            cached_trail_clearance: (0, u32::MAX, 0, 0, Vec::new()),
            last_frame: None,
            gl_slot: Arc::new(Mutex::new(None)),
        }
    }
}

impl Viewport3DState {
    pub fn reset_for_new_replay(&mut self) {
        self.inspected = None;
        self.navmesh_overlay.reset();
        self.follow_current_dist = None;
        self.free_initialized = false;
    }

    pub fn set_camera_mode(&mut self, mode: CameraMode, frame: Option<&DecisionFrame>) {
        if mode == CameraMode::FreeFly && !self.free_initialized {
            if let Some(frame) = frame {
                let (eye, _) = compute_camera_vp(self, frame, 1.0);
                self.free_pos = eye;
                self.free_yaw = frame.yaw + self.follow_yaw_offset;
                self.free_pitch = -self.follow_pitch.clamp(-1.4, 1.4);
                self.free_initialized = true;
            }
        }
        self.camera_mode = mode;
    }

    pub fn reset_camera(&mut self, frame: &DecisionFrame) {
        match self.camera_mode {
            CameraMode::Follow => {
                self.follow_yaw_offset = 0.0;
                self.follow_pitch = DEFAULT_FOLLOW_PITCH;
                self.follow_dist = DEFAULT_FOLLOW_DIST;
                self.follow_current_dist = None;
            }
            CameraMode::FreeFly => {
                self.camera_mode = CameraMode::Follow;
                let (eye, _) = compute_camera_vp(self, frame, 1.0);
                self.camera_mode = CameraMode::FreeFly;
                self.free_pos = eye;
                self.free_yaw = frame.yaw + self.follow_yaw_offset;
                self.free_pitch = -self.follow_pitch.clamp(-1.4, 1.4);
                self.free_initialized = true;
            }
            CameraMode::FirstPerson => {}
        }
    }
    fn ensure_world_cache(&mut self, world: Option<&SceneDump>, world_version: u32, player_y: f32) {
        let key = (world.map_or(0, |w| w as *const SceneDump as usize), world_version);
        let world_changed = self.cached_world_key != key;
        if world_changed {
            self.cached_world_key = key;
            self.cached_collision_geom = None;
            self.inspected = None;

            if let Some(world) = world {
                self.cached_level = LevelGeometry::build(
                    world.collision.as_ref(),
                    world.view.as_ref(),
                    world.visual.as_ref(),
                    &world.dynamic_obstacles,
                );
                self.cached_collision_geom = world
                    .collision
                    .as_ref()
                    .map(|g| Arc::new(Geometry::from_snap_simulation(g.clone())));
            } else {
                self.cached_level = LevelGeometry::default();
            }
        }

        let cut_y = self.ceiling_cut.then_some(player_y + self.ceiling_cut_height);
        let cut_y_dm = cut_y.map(|y| (y * 10.0).round() as i32);
        let buf_key = (self.layer_vis, cut_y_dm);
        if world_changed || self.cached_buf_key != buf_key {
            self.cached_buf_key = buf_key;
            self.cached_col_tris.clear();
            self.cached_col_wire.clear();
            build_level_buffers(
                &self.cached_level,
                self.layer_vis,
                cut_y,
                &mut self.cached_col_tris,
                &mut self.cached_col_wire,
            );
        }
    }

    /// Unprojects `screen_pos` inside `rect` using the current 3D camera (`compute_camera_vp`)
    /// and picks the closest shape in the cached `LevelGeometry`.
    #[cfg(test)]
    pub fn pick_at_screen_pos(&self, screen_pos: Pos2, rect: Rect) -> Option<InspectedShape> {
        let default_frame = DecisionFrame::default();
        let frame = self.last_frame.as_ref().unwrap_or(&default_frame);
        self.pick_at_screen_pos_with_frame(screen_pos, rect, frame)
    }

    /// Variant of `pick_at_screen_pos` taking an explicit `DecisionFrame`.
    pub fn pick_at_screen_pos_with_frame(
        &self,
        screen_pos: Pos2,
        rect: Rect,
        frame: &DecisionFrame,
    ) -> Option<InspectedShape> {
        let w = rect.width().max(1.0);
        let h = rect.height().max(1.0);
        let aspect = (w / h).max(0.1);
        let (_eye, vp) = compute_camera_vp(self, frame, aspect);
        let inv_vp = invert_mat4(vp)?;

        let ndc_x = ((screen_pos.x - rect.left()) / w) * 2.0 - 1.0;
        let ndc_y = 1.0 - ((screen_pos.y - rect.top()) / h) * 2.0;
        let p_near = unproject_ndc(inv_vp, [ndc_x, ndc_y, -1.0, 1.0])?;
        let p_far = unproject_ndc(inv_vp, [ndc_x, ndc_y, 1.0, 1.0])?;
        let ray_d = norm3(sub3(p_far, p_near));

        let cut_y = self.ceiling_cut.then_some(frame.player[1] + self.ceiling_cut_height);
        let (meta, hit_pos) = pick_shape_3d_filtered(
            &self.cached_level,
            p_near,
            ray_d,
            cut_y,
            |l| self.layer_vis.is_visible(l),
        )?;
        let probe_pos = sub3(hit_pos, scale3(ray_d, 0.05));
        let clearance = self
            .cached_collision_geom
            .as_ref()
            .map(|g| g.point_distance(probe_pos, 10.0));
        Some(InspectedShape { meta, clearance, world_pos: hit_pos })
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

/// Column-major 4x4 matrix inversion (returns `None` for singular matrices).
fn invert_mat4(m: [f32; 16]) -> Option<[f32; 16]> {
    let mut inv = [0.0f32; 16];
    inv[0] = m[5] * m[10] * m[15] - m[5] * m[11] * m[14] - m[9] * m[6] * m[15]
        + m[9] * m[7] * m[14] + m[13] * m[6] * m[11] - m[13] * m[7] * m[10];
    inv[4] = -m[4] * m[10] * m[15] + m[4] * m[11] * m[14] + m[8] * m[6] * m[15]
        - m[8] * m[7] * m[14] - m[12] * m[6] * m[11] + m[12] * m[7] * m[10];
    inv[8] = m[4] * m[9] * m[15] - m[4] * m[11] * m[13] - m[8] * m[5] * m[15]
        + m[8] * m[7] * m[13] + m[12] * m[5] * m[11] - m[12] * m[7] * m[9];
    inv[12] = -m[4] * m[9] * m[14] + m[4] * m[10] * m[13] + m[8] * m[5] * m[14]
        - m[8] * m[6] * m[13] - m[12] * m[5] * m[10] + m[12] * m[6] * m[9];
    inv[1] = -m[1] * m[10] * m[15] + m[1] * m[11] * m[14] + m[9] * m[2] * m[15]
        - m[9] * m[3] * m[14] - m[13] * m[2] * m[11] + m[13] * m[3] * m[10];
    inv[5] = m[0] * m[10] * m[15] - m[0] * m[11] * m[14] - m[8] * m[2] * m[15]
        + m[8] * m[3] * m[14] + m[12] * m[2] * m[11] - m[12] * m[3] * m[10];
    inv[9] = -m[0] * m[9] * m[15] + m[0] * m[11] * m[13] + m[8] * m[1] * m[15]
        - m[8] * m[3] * m[13] - m[12] * m[1] * m[11] + m[12] * m[3] * m[9];
    inv[13] = m[0] * m[9] * m[14] - m[0] * m[10] * m[13] - m[8] * m[1] * m[14]
        + m[8] * m[2] * m[13] + m[12] * m[1] * m[10] - m[12] * m[2] * m[9];
    inv[2] = m[1] * m[6] * m[15] - m[1] * m[7] * m[14] - m[5] * m[2] * m[15]
        + m[5] * m[3] * m[14] + m[13] * m[2] * m[7] - m[13] * m[3] * m[6];
    inv[6] = -m[0] * m[6] * m[15] + m[0] * m[7] * m[14] + m[4] * m[2] * m[15]
        - m[4] * m[3] * m[14] - m[12] * m[2] * m[7] + m[12] * m[3] * m[6];
    inv[10] = m[0] * m[5] * m[15] - m[0] * m[7] * m[13] - m[4] * m[1] * m[15]
        + m[4] * m[3] * m[13] + m[12] * m[1] * m[7] - m[12] * m[3] * m[5];
    inv[14] = -m[0] * m[5] * m[14] + m[0] * m[6] * m[13] + m[4] * m[1] * m[14]
        - m[4] * m[2] * m[13] - m[12] * m[1] * m[6] + m[12] * m[2] * m[5];
    inv[3] = -m[1] * m[6] * m[11] + m[1] * m[7] * m[10] + m[5] * m[2] * m[11]
        - m[5] * m[3] * m[10] - m[9] * m[2] * m[7] + m[9] * m[3] * m[6];
    inv[7] = m[0] * m[6] * m[11] - m[0] * m[7] * m[10] - m[4] * m[2] * m[11]
        + m[4] * m[3] * m[10] + m[8] * m[2] * m[7] - m[8] * m[3] * m[6];
    inv[11] = -m[0] * m[5] * m[11] + m[0] * m[7] * m[9] + m[4] * m[1] * m[11]
        - m[4] * m[3] * m[9] - m[8] * m[1] * m[7] + m[8] * m[3] * m[5];
    inv[15] = m[0] * m[5] * m[10] - m[0] * m[6] * m[9] - m[4] * m[1] * m[10]
        + m[4] * m[2] * m[9] + m[8] * m[1] * m[6] - m[8] * m[2] * m[5];

    let det = m[0] * inv[0] + m[1] * inv[4] + m[2] * inv[8] + m[3] * inv[12];
    if det.abs() < 1e-12 || !det.is_finite() {
        return None;
    }
    let inv_det = 1.0 / det;
    for v in &mut inv {
        *v *= inv_det;
    }
    Some(inv)
}

fn unproject_ndc(inv_vp: [f32; 16], ndc: [f32; 4]) -> Option<[f32; 3]> {
    let x = inv_vp[0] * ndc[0] + inv_vp[4] * ndc[1] + inv_vp[8] * ndc[2] + inv_vp[12] * ndc[3];
    let y = inv_vp[1] * ndc[0] + inv_vp[5] * ndc[1] + inv_vp[9] * ndc[2] + inv_vp[13] * ndc[3];
    let z = inv_vp[2] * ndc[0] + inv_vp[6] * ndc[1] + inv_vp[10] * ndc[2] + inv_vp[14] * ndc[3];
    let w = inv_vp[3] * ndc[0] + inv_vp[7] * ndc[1] + inv_vp[11] * ndc[2] + inv_vp[15] * ndc[3];
    if w.abs() < 1e-8 || !w.is_finite() {
        return None;
    }
    let out = [x / w, y / w, z / w];
    out.iter().all(|v| v.is_finite()).then_some(out)
}

fn frame_eye(frame: &DecisionFrame) -> [f32; 3] {
    if frame.eye[0] != 0.0 || frame.eye[1] != 0.0 || frame.eye[2] != 0.0 {
        frame.eye
    } else {
        [frame.player[0], frame.player[1] + 1.5, frame.player[2]]
    }
}

/// Spring-arm raycast with 4 near-plane corner whiskers so the follow camera never clips into walls.
fn resolve_follow_distance(
    geom: &Geometry,
    target: [f32; 3],
    desired_eye: [f32; 3],
    desired_dist: f32,
) -> f32 {
    let dir = norm3(sub3(desired_eye, target));
    let mut right = cross3(dir, [0.0, 1.0, 0.0]);
    if dot3(right, right) < 1e-6 {
        right = cross3(dir, [1.0, 0.0, 0.0]);
    }
    let right = norm3(right);
    let up = cross3(right, dir);

    let offsets = [
        [0.0, 0.0, 0.0],
        scale3(right, CAMERA_WHISKER_RADIUS),
        scale3(right, -CAMERA_WHISKER_RADIUS),
        scale3(up, CAMERA_WHISKER_RADIUS),
        scale3(up, -CAMERA_WHISKER_RADIUS),
    ];

    let mut min_t = 1.0_f32;
    for off in offsets {
        if let Some(t) = geom.raycast(target, add3(desired_eye, off)) {
            if t < min_t {
                min_t = t;
            }
        }
    }
    if min_t < 1.0 {
        let hit_dist = min_t * desired_dist;
        // Keep strictly in front of close walls and outside the 0.15m near plane.
        (hit_dist - CAMERA_WALL_MARGIN)
            .max(hit_dist * 0.6)
            .max(0.20)
            .min(desired_dist)
    } else {
        desired_dist
    }
}

/// Moves a FreeFly camera while preventing it from clipping into walls (with wall sliding).
fn move_free_camera(geom: Option<&Geometry>, pos: [f32; 3], step: [f32; 3]) -> [f32; 3] {
    let Some(geom) = geom else {
        return add3(pos, step);
    };
    let step_len = dot3(step, step).sqrt();
    if step_len < 1e-6 {
        return pos;
    }
    let dir = scale3(step, 1.0 / step_len);
    let probe_len = step_len + CAMERA_WALL_MARGIN;
    let probe_end = add3(pos, scale3(dir, probe_len));
    if let Some((t, normal)) = geom.raycast_normal(pos, probe_end) {
        let allowed = (t * probe_len - CAMERA_WALL_MARGIN).max(0.0).min(step_len);
        let p1 = add3(pos, scale3(dir, allowed));
        let rem = sub3(step, scale3(dir, allowed));
        let vn = dot3(rem, normal);
        let slide = if vn < 0.0 {
            sub3(rem, scale3(normal, vn))
        } else {
            rem
        };
        let slide_len = dot3(slide, slide).sqrt();
        if slide_len > 1e-5 {
            let sdir = scale3(slide, 1.0 / slide_len);
            let s_probe_len = slide_len + CAMERA_WALL_MARGIN;
            if let Some(st) = geom.raycast(p1, add3(p1, scale3(sdir, s_probe_len))) {
                let s_allowed = (st * s_probe_len - CAMERA_WALL_MARGIN)
                    .max(0.0)
                    .min(slide_len);
                return add3(p1, scale3(sdir, s_allowed));
            }
            return add3(p1, slide);
        }
        return p1;
    }
    add3(pos, step)
}

fn desired_follow_geometry(state: &Viewport3DState, frame: &DecisionFrame) -> ([f32; 3], [f32; 3], f32) {
    let target = [frame.player[0], frame.player[1] + 1.3, frame.player[2]];
    let yaw = frame.yaw + state.follow_yaw_offset;
    let pitch = state.follow_pitch.clamp(-1.45, 1.45);
    let dist = state.follow_dist.clamp(1.5, 60.0);
    let cp = pitch.cos();
    let dir = [-yaw.sin() * cp, pitch.sin(), -yaw.cos() * cp];
    (target, dir, dist)
}

/// Computes `(camera_eye, view_projection_mat4)` for the active `CameraMode`.
pub fn compute_camera_vp(
    state: &Viewport3DState,
    frame: &DecisionFrame,
    aspect: f32,
) -> ([f32; 3], [f32; 16]) {
    let (eye, target) = match state.camera_mode {
        CameraMode::Follow => {
            let (target, dir, desired_dist) = desired_follow_geometry(state, frame);
            let desired_eye = add3(target, scale3(dir, desired_dist));
            let clamped_dist = if state.camera_collision && !state.ceiling_cut {
                state
                    .cached_collision_geom
                    .as_ref()
                    .map_or(desired_dist, |g| {
                        resolve_follow_distance(g, target, desired_eye, desired_dist)
                    })
            } else {
                desired_dist
            };
            let dist = state
                .follow_current_dist
                .map_or(clamped_dist, |cur| cur.min(clamped_dist));
            (add3(target, scale3(dir, dist)), target)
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
    let fov = state.fov_deg.clamp(45.0, 110.0).to_radians();
    let proj = perspective_mat4(fov, aspect, 0.15, 600.0);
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

#[inline]
fn static_layer_visible(layer: LayerKind, vis: LayerVisibility) -> bool {
    layer != LayerKind::DynamicObstacle && vis.is_visible(layer)
}

#[inline]
fn height_ramp_rgb(h_norm: f32) -> [f32; 3] {
    let t = h_norm.clamp(0.0, 1.0);
    if t < 0.5 {
        let u = t * 2.0;
        [
            0.22 + (0.46 - 0.22) * u,
            0.38 + (0.52 - 0.38) * u,
            0.34 + (0.30 - 0.34) * u,
        ]
    } else {
        let u = (t - 0.5) * 2.0;
        [
            0.46 + (0.72 - 0.46) * u,
            0.52 + (0.56 - 0.52) * u,
            0.30 + (0.36 - 0.30) * u,
        ]
    }
}

#[inline]
fn layer_edge_color(layer: LayerKind) -> [f32; 4] {
    match layer {
        LayerKind::StaticCollision => [0.64, 0.76, 0.90, 0.80],
        LayerKind::SightGeometry => [0.35, 0.82, 0.88, 0.72],
        LayerKind::VisualStatic => [0.54, 0.58, 0.66, 0.58],
        LayerKind::HeightField => [0.56, 0.76, 0.48, 0.58],
        LayerKind::DynamicObstacle => [1.0, 0.65, 0.15, 0.92],
    }
}

/// Builds flat-shaded static architectural surfaces (`shaded_out`) and crisp boundary + dihedral
/// crease feature edges (`edges_out`) from `LevelGeometry`, respecting `LayerVisibility` and
/// optional `ceiling_cut_y` (`player.y + ceiling_cut_height`). Zero interior coplanar diagonals.
pub fn build_level_buffers(
    level: &LevelGeometry,
    vis: LayerVisibility,
    ceiling_cut_y: Option<f32>,
    shaded_out: &mut Vec<f32>,
    edges_out: &mut Vec<f32>,
) {
    let key_light = norm3([0.42, 0.82, 0.38]);
    let rim_light = norm3([-0.55, 0.35, -0.75]);
    shaded_out.reserve(level.tris.len() * 3 * VERT_STRIDE_FLOATS);
    edges_out.reserve(level.edges.len() * 2 * VERT_STRIDE_FLOATS);

    for t in &level.tris {
        if !static_layer_visible(t.layer, vis) {
            continue;
        }
        if let Some(max_y) = ceiling_cut_y {
            if t.a[1].min(t.b[1]).min(t.c[1]) > max_y {
                continue;
            }
        }
        let n = t.normal;
        let ndl = dot3(n, key_light).abs();
        let rim = dot3(n, rim_light).abs();
        let up = n[1].abs();
        let shade = (0.28 + 0.56 * ndl + 0.16 * rim).min(1.0);
        let (base, alpha) = if let Some(h_norm) = t.height_norm {
            (height_ramp_rgb(h_norm), 0.94)
        } else {
            match t.layer {
                LayerKind::StaticCollision => {
                    let b = if up > 0.65 {
                        [0.34, 0.40, 0.48]
                    } else {
                        [0.44, 0.47, 0.54]
                    };
                    (b, 0.94)
                }
                LayerKind::SightGeometry => ([0.24, 0.46, 0.52], 0.90),
                LayerKind::VisualStatic => ([0.36, 0.36, 0.42], 0.90),
                LayerKind::HeightField => ([0.36, 0.48, 0.34], 0.94),
                LayerKind::DynamicObstacle => ([0.44, 0.47, 0.54], 0.92),
            }
        };
        let col = [base[0] * shade, base[1] * shade, base[2] * shade, alpha];
        push_tri(shaded_out, t.a, t.b, t.c, col);
    }

    for e in &level.edges {
        if !static_layer_visible(e.layer, vis) {
            continue;
        }
        if let Some(max_y) = ceiling_cut_y {
            if e.y_min > max_y {
                continue;
            }
        }
        push_line(edges_out, e.a, e.b, layer_edge_color(e.layer));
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

#[inline]
fn clearance_override_color(cls: Option<ClearanceClass>) -> Option<[f32; 4]> {
    match cls {
        Some(ClearanceClass::Clip) => Some([1.0, 0.18, 0.18, 0.96]),
        Some(ClearanceClass::Tight) => Some([1.0, 0.68, 0.12, 0.92]),
        _ => None,
    }
}

pub fn append_route_geometry_with_clearance(
    tris: &mut Vec<f32>,
    lines: &mut Vec<f32>,
    route: Option<&RouteSnapshot>,
    clearance: Option<&[ClearanceClass]>,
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
        let clr_override = clearance.and_then(|c| clearance_override_color(c.get(i).copied()));
        let is_jump = route.jumps.get(i).copied().unwrap_or(false);
        if is_jump {
            let col = clr_override.unwrap_or(jump_col);
            let line_col = clr_override.unwrap_or([1.0, 0.78, 0.45, 0.95]);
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
                append_ribbon_segment(tris, prev, cur, if clr_override.is_some() { 0.16 } else { 0.13 }, col, true);
                push_line(lines, prev, cur, line_col);
                prev = cur;
            }
        } else {
            let is_committed = i + 1 < route.committed_prefix_len;
            let col = clr_override.unwrap_or(if is_committed { committed_col } else { dynamic_col });
            append_ribbon_segment(tris, a, b, if clr_override.is_some() { 0.16 } else { 0.13 }, col, false);
            push_line(lines, a, b, [col[0], col[1], col[2], 1.0]);
        }
    }
    if let Some(stop) = route.stop {
        append_cross(lines, [stop[0], stop[1] + 0.5, stop[2]], 0.55, [1.0, 0.85, 0.20, 1.0]);
    }
}

fn append_octahedron(
    tris: &mut Vec<f32>,
    lines: &mut Vec<f32>,
    c: [f32; 3],
    r: f32,
    col: [f32; 4],
) {
    let top = [c[0], c[1] + r, c[2]];
    let bot = [c[0], c[1] - r, c[2]];
    let px = [c[0] + r, c[1], c[2]];
    let nx = [c[0] - r, c[1], c[2]];
    let pz = [c[0], c[1], c[2] + r];
    let nz = [c[0], c[1], c[2] - r];
    let ring = [px, pz, nx, nz];
    let fill = [col[0], col[1], col[2], col[3] * 0.35];
    for i in 0..4 {
        let a = ring[i];
        let b = ring[(i + 1) % 4];
        push_tri(tris, top, a, b, fill);
        push_tri(tris, bot, b, a, fill);
        push_line(lines, top, a, col);
        push_line(lines, bot, a, col);
        push_line(lines, a, b, col);
    }
}

pub fn append_trail_geometry_with_clearance(
    tris: &mut Vec<f32>,
    lines: &mut Vec<f32>,
    trail_frames: &[DecisionFrame],
    active_route_version: u32,
    clearance: Option<&[ClearanceClass]>,
) {
    if trail_frames.len() < 2 {
        return;
    }
    let active_col = [1.0, 0.82, 0.28, 0.88];
    let old_col = [0.80, 0.65, 0.30, 0.40];
    for (i, w) in trail_frames.windows(2).enumerate() {
        let a = [w[0].player[0], w[0].player[1] + 0.09, w[0].player[2]];
        let b = [w[1].player[0], w[1].player[1] + 0.09, w[1].player[2]];
        let is_active = w[1].route_version == active_route_version;
        let clr_override = clearance.and_then(|c| clearance_override_color(c.get(i).copied()));
        let col = clr_override.unwrap_or(if is_active { active_col } else { old_col });
        let hw = if clr_override.is_some() {
            0.11
        } else if is_active {
            0.085
        } else {
            0.055
        };
        append_ribbon_segment(tris, a, b, hw, col, false);
        if is_active || clr_override.is_some() {
            let line_col = clr_override.unwrap_or([1.0, 0.92, 0.55, 0.85]);
            push_line(lines, a, b, line_col);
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

fn dynamic_obstacle_color(kind: DynamicObstacleKind) -> [f32; 4] {
    match kind {
        DynamicObstacleKind::PopUpBarrier => [1.0, 0.65, 0.15, 0.90],
        DynamicObstacleKind::TallPillar => [0.95, 0.30, 0.25, 0.90],
        DynamicObstacleKind::DoorLeaf => [0.75, 0.35, 0.95, 0.90],
        DynamicObstacleKind::MovingPlatform => [0.20, 0.85, 0.80, 0.90],
    }
}

pub fn append_dynamic_obstacles(
    tris: &mut Vec<f32>,
    lines: &mut Vec<f32>,
    frame: &DecisionFrame,
) {
    if frame.dynamic_obstacles.is_empty() {
        return;
    }
    let dyn_level = LevelGeometry::build(None, None, None, &frame.dynamic_obstacles);
    let key_light = norm3([0.42, 0.82, 0.38]);
    for t in &dyn_level.tris {
        let col = frame
            .dynamic_obstacles
            .get(t.shape_idx)
            .map_or([1.0, 0.65, 0.15, 0.90], |o| dynamic_obstacle_color(o.kind));
        let shade = 0.45 + 0.55 * dot3(t.normal, key_light).abs();
        push_tri(
            tris,
            t.a,
            t.b,
            t.c,
            [col[0] * shade, col[1] * shade, col[2] * shade, col[3] * 0.32],
        );
    }
    for e in &dyn_level.edges {
        let col = frame
            .dynamic_obstacles
            .get(e.shape_idx)
            .map_or([1.0, 0.65, 0.15, 0.90], |o| dynamic_obstacle_color(o.kind));
        push_line(lines, e.a, e.b, col);
    }
}

fn append_world_dynamic_obstacles(
    tris: &mut Vec<f32>,
    lines: &mut Vec<f32>,
    level: &LevelGeometry,
    ceiling_cut_y: Option<f32>,
) {
    let key_light = norm3([0.42, 0.82, 0.38]);
    let base = layer_edge_color(LayerKind::DynamicObstacle);
    for t in &level.tris {
        if t.layer != LayerKind::DynamicObstacle {
            continue;
        }
        if let Some(max_y) = ceiling_cut_y {
            if t.a[1].min(t.b[1]).min(t.c[1]) > max_y {
                continue;
            }
        }
        let shade = 0.45 + 0.55 * dot3(t.normal, key_light).abs();
        push_tri(
            tris,
            t.a,
            t.b,
            t.c,
            [base[0] * shade, base[1] * shade, base[2] * shade, base[3] * 0.32],
        );
    }
    for e in &level.edges {
        if e.layer != LayerKind::DynamicObstacle {
            continue;
        }
        if let Some(max_y) = ceiling_cut_y {
            if e.y_min > max_y {
                continue;
            }
        }
        push_line(lines, e.a, e.b, base);
    }
}

fn append_inspected_highlight(
    lines: &mut Vec<f32>,
    level: &LevelGeometry,
    inspected: &InspectedShape,
) {
    let hi_col = [1.0, 0.94, 0.22, 1.0];
    let mut drew_edge = false;
    for e in &level.edges {
        if e.shape_idx == inspected.meta.idx {
            push_line(lines, e.a, e.b, hi_col);
            drew_edge = true;
        }
    }
    if !drew_edge {
        let mut dummy_tris = Vec::new();
        append_aabb(&mut dummy_tris, lines, inspected.meta.lo, inspected.meta.hi, hi_col);
    }
    append_cross(lines, inspected.world_pos, 0.35, hi_col);
}

fn dynamic_target_color(kind: DynamicTargetKind) -> [f32; 4] {
    match kind {
        DynamicTargetKind::CaptureTarget => [1.0, 0.25, 0.90, 0.96],
        DynamicTargetKind::Enemy => [0.98, 0.28, 0.24, 0.92],
        DynamicTargetKind::Npc => [0.25, 0.88, 0.96, 0.92],
        DynamicTargetKind::Objective => [1.0, 0.85, 0.18, 0.96],
        DynamicTargetKind::Destructible => [1.0, 0.58, 0.16, 0.92],
    }
}

pub fn append_dynamic_targets(tris: &mut Vec<f32>, lines: &mut Vec<f32>, frame: &DecisionFrame) {
    for t in &frame.dynamic_targets {
        let col = dynamic_target_color(t.kind);
        match t.kind {
            DynamicTargetKind::CaptureTarget => {
                append_capsule_wireframe(lines, t.pos, 0.45, 1.90, col);
                append_octahedron(tris, lines, [t.pos[0], t.pos[1] + 2.35, t.pos[2]], 0.35, col);
                push_line(lines, t.pos, [t.pos[0], t.pos[1] + 3.2, t.pos[2]], col);
                if let Some(h) = t.head {
                    append_cross(lines, h, 0.22, [1.0, 0.92, 0.30, 1.0]);
                }
            }
            DynamicTargetKind::Enemy | DynamicTargetKind::Npc => {
                append_capsule_wireframe(lines, t.pos, 0.35, 1.75, col);
                let head = t.head.unwrap_or([t.pos[0], t.pos[1] + 1.5, t.pos[2]]);
                append_octahedron(tris, lines, head, 0.16, col);
            }
            DynamicTargetKind::Objective => {
                append_octahedron(tris, lines, [t.pos[0], t.pos[1] + 0.85, t.pos[2]], 0.45, col);
                push_line(lines, t.pos, [t.pos[0], t.pos[1] + 2.4, t.pos[2]], col);
            }
            DynamicTargetKind::Destructible => {
                append_octahedron(tris, lines, [t.pos[0], t.pos[1] + 0.45, t.pos[2]], 0.35, col);
            }
        }
    }
    if let Some(ct) = frame.combat_target {
        let col = [1.0, 0.35, 0.95, 0.95];
        append_octahedron(tris, lines, ct, 0.28, col);
        append_cross(lines, ct, 0.42, col);
        push_line(lines, frame_eye(frame), ct, [1.0, 0.35, 0.95, 0.55]);
    }
}

fn project_to_screen(mvp: &[f32; 16], rect: Rect, p: [f32; 3]) -> Option<Pos2> {
    let x = mvp[0] * p[0] + mvp[4] * p[1] + mvp[8] * p[2] + mvp[12];
    let y = mvp[1] * p[0] + mvp[5] * p[1] + mvp[9] * p[2] + mvp[13];
    let z = mvp[2] * p[0] + mvp[6] * p[1] + mvp[10] * p[2] + mvp[14];
    let w = mvp[3] * p[0] + mvp[7] * p[1] + mvp[11] * p[2] + mvp[15];
    if !w.is_finite() || w <= 0.1 {
        return None;
    }
    let ndc_x = x / w;
    let ndc_y = y / w;
    let ndc_z = z / w;
    if !(-1.02..=1.02).contains(&ndc_x) || !(-1.02..=1.02).contains(&ndc_y) || !(-1.0..=1.0).contains(&ndc_z) {
        return None;
    }
    Some(Pos2::new(
        rect.left() + (ndc_x * 0.5 + 0.5) * rect.width(),
        rect.top() + (0.5 - ndc_y * 0.5) * rect.height(),
    ))
}

fn draw_dynamic_target_labels(
    painter: &egui::Painter,
    rect: Rect,
    mvp: &[f32; 16],
    frame: &DecisionFrame,
) {
    let font = FontId::monospace(10.5);
    let bg = Color32::from_rgba_unmultiplied(12, 16, 24, 185);
    let mut drawn = 0usize;
    for t in &frame.dynamic_targets {
        if drawn >= 24 {
            break;
        }
        let d = sub3(t.pos, frame.player);
        let dist = dot3(d, d).sqrt();
        let always_show = matches!(t.kind, DynamicTargetKind::CaptureTarget | DynamicTargetKind::Objective);
        if !always_show && dist > 40.0 {
            continue;
        }
        let label_y = match t.kind {
            DynamicTargetKind::CaptureTarget => t.pos[1] + 2.85,
            DynamicTargetKind::Enemy | DynamicTargetKind::Npc => t.pos[1] + 2.0,
            DynamicTargetKind::Objective => t.pos[1] + 1.5,
            DynamicTargetKind::Destructible => t.pos[1] + 1.0,
        };
        let Some(sp) = project_to_screen(mvp, rect, [t.pos[0], label_y, t.pos[2]]) else {
            continue;
        };
        let c = dynamic_target_color(t.kind);
        let fg = Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8);
        let text = format!("{} {:.0}м", t.name, dist);
        let galley = painter.layout_no_wrap(text, font.clone(), fg);
        let pad = Vec2::new(4.0, 1.5);
        let box_rect = Rect::from_center_size(sp, galley.size() + pad * 2.0);
        painter.rect_filled(box_rect, 3.0, bg);
        painter.galley(box_rect.min + pad, galley, fg);
        drawn += 1;
    }
}

pub fn append_interactive_barriers(
    tris: &mut Vec<f32>,
    lines: &mut Vec<f32>,
    world_barriers: &[InteractiveBarrier],
    active: Option<InteractiveBarrier>,
) {
    let barrier_col = |k: InteractiveBarrierKind| match k {
        InteractiveBarrierKind::DestructibleGrate => [1.0, 0.55, 0.15, 0.95],
        InteractiveBarrierKind::ConsoleX => [0.25, 0.78, 1.0, 0.95],
        InteractiveBarrierKind::ForceHazard => [1.0, 0.20, 0.68, 0.95],
        InteractiveBarrierKind::PressurePlate => [0.85, 0.95, 0.20, 0.95],
    };
    for &b in world_barriers {
        let col = barrier_col(b.kind);
        append_octahedron(tris, lines, [b.pos[0], b.pos[1] + 0.55, b.pos[2]], 0.45, col);
        push_line(lines, b.pos, [b.pos[0], b.pos[1] + 1.6, b.pos[2]], col);
    }
    if let Some(b) = active {
        let col = barrier_col(b.kind);
        append_octahedron(tris, lines, [b.pos[0], b.pos[1] + 0.75, b.pos[2]], 0.65, col);
        append_capsule_wireframe(lines, [b.pos[0], b.pos[1] - 0.5, b.pos[2]], 0.55, 1.0, col);
    }
}

pub fn append_arc_probes(tris: &mut Vec<f32>, lines: &mut Vec<f32>, probes: &[ArcProbe]) {
    for probe in probes {
        // Legacy replays may still embed retired taboo probes; ignore them silently.
        if probe.kind == "taboo" || probe.kind.starts_with("taboo:") {
            continue;
        }
        if probe.kind == "ceiling" {
            let col = if probe.clear {
                [0.55, 0.62, 0.72, 0.55]
            } else {
                [1.0, 0.30, 0.25, 0.85]
            };
            for w in probe.points.windows(2) {
                push_line(lines, w[0], w[1], col);
            }
            if !probe.clear {
                if let Some(hit) = probe.hit_pos {
                    append_cross(lines, hit, 0.24, [1.0, 0.25, 0.20, 0.95]);
                }
            }
            continue;
        }
        if probe.kind == "roll" {
            let col = if probe.clear {
                [0.25, 0.82, 1.0, 0.70]
            } else {
                [1.0, 0.22, 0.22, 0.95]
            };
            let ribbon_col = [col[0], col[1], col[2], 0.45];
            for w in probe.points.windows(2) {
                append_ribbon_segment(tris, w[0], w[1], 0.04, ribbon_col, false);
                push_line(lines, w[0], w[1], col);
            }
            if !probe.clear {
                if let Some(hit) = probe.hit_pos.or_else(|| probe.points.last().copied()) {
                    append_cross(lines, hit, 0.32, [1.0, 0.15, 0.15, 1.0]);
                }
            }
            continue;
        }
        let is_off_route = probe.kind == "bj_off_route"
            || (probe.kind == "bj" && !probe.clear && probe.hit_pos.is_none());
        if is_off_route {
            let col = [1.0, 0.62, 0.14, 0.90];
            let ribbon_col = [col[0], col[1], col[2], 0.55];
            for w in probe.points.windows(2) {
                append_ribbon_segment(tris, w[0], w[1], 0.08, ribbon_col, true);
                push_line(lines, w[0], w[1], col);
            }
            if let Some(hit) = probe.hit_pos {
                append_cross(lines, hit, 0.34, col);
            }
            continue;
        }
        let col = if probe.clear {
            [0.20, 0.95, 0.35, 0.95]
        } else {
            [1.0, 0.22, 0.22, 0.95]
        };
        let ribbon_col = [col[0], col[1], col[2], 0.55];
        for w in probe.points.windows(2) {
            append_ribbon_segment(tris, w[0], w[1], 0.08, ribbon_col, true);
            push_line(lines, w[0], w[1], col);
        }
        if !probe.clear {
            if let Some(hit) = probe.hit_pos.or_else(|| probe.points.last().copied()) {
                append_cross(lines, hit, 0.38, [1.0, 0.15, 0.15, 1.0]);
            }
        }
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

        // Translucent overlays (route, trail, dynamic obstacle fills) without clobbering depth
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
    let max_w = (rect.width() - 20.0).max(40.0);
    let min_w = 180.0_f32.min(max_w);
    let hud_w = (hud_text.chars().count() as f32 * 7.2 + 20.0).clamp(min_w, max_w);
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
        CameraMode::Follow => "ЛКМ/ПКМ: вращение · Колесо: зум · 2×клик/R: сброс · 1/2/3: камера",
        CameraMode::FreeFly => "ЛКМ/ПКМ: обзор · WASD/QE/Колесо: полёт · Shift: быстрее · R: к боту",
        CameraMode::FirstPerson => "От 1-го лица (взгляд бота) · 1/2/3: камера · Tab: панель",
    };
    let hint_w = (hint.chars().count() as f32 * 6.4 + 18.0).min(max_w);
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
                state.set_camera_mode(mode, session.current_frame());
            }
        }
        if ui
            .small_button("Сброс")
            .on_hover_text("Вернуть камеру к боту (R)")
            .clicked()
        {
            if let Some(frame) = session.current_frame() {
                state.reset_camera(frame);
            }
        }
        ui.separator();
        ui.weak("FOV:");
        ui.add(
            egui::DragValue::new(&mut state.fov_deg)
                .range(45.0..=110.0)
                .speed(0.5)
                .max_decimals(0)
                .suffix("°"),
        );
        ui.checkbox(&mut state.camera_collision, "Не влетать в стены");
        ui.separator();
        ui.weak("Стены:");
        for (disp, label) in [
            (CollisionDisplay::Shaded, "Shaded + Feature Edges"),
            (CollisionDisplay::Wireframe, "Edges Only"),
            (CollisionDisplay::Off, "Off"),
        ] {
            if ui.selectable_label(state.collision == disp, label).clicked() {
                state.collision = disp;
            }
        }
        ui.separator();
        ui.checkbox(&mut state.ceiling_cut, "Срез потолка");
        if state.ceiling_cut {
            ui.add(
                egui::Slider::new(&mut state.ceiling_cut_height, 1.5..=15.0)
                    .suffix(" м"),
            );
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

    // Refresh static world buffers first so camera wall-collision uses current geometry
    let world = session.current_world();
    state.ensure_world_cache(world, frame.world_version, frame.player[1]);

    // Camera interaction (Follow orbit/zoom/reset, FreeFly WASD/QE/scroll + drag)
    handle_camera_input(ui, &resp, state, frame);
    state.last_frame = Some(frame.clone());

    // Smooth Follow spring-arm: pull in immediately on wall hit, ease back out when clear
    if state.camera_mode == CameraMode::Follow {
        let (target, dir, desired_dist) = desired_follow_geometry(state, frame);
        let desired_eye = add3(target, scale3(dir, desired_dist));
        let clamped_dist = if state.camera_collision && !state.ceiling_cut {
            state
                .cached_collision_geom
                .as_ref()
                .map_or(desired_dist, |g| {
                    resolve_follow_distance(g, target, desired_eye, desired_dist)
                })
        } else {
            desired_dist
        };
        let dt = ui.input(|i| i.unstable_dt.clamp(0.001, 0.05));
        let next_dist = match state.follow_current_dist {
            Some(cur) if cur < clamped_dist => {
                let step = (cur + 14.0 * dt).min(clamped_dist);
                if (clamped_dist - step) > 0.01 {
                    ui.ctx().request_repaint();
                }
                step
            }
            _ => clamped_dist,
        };
        state.follow_current_dist = Some(next_dist);
    }

    if resp.clicked_by(PointerButton::Primary) {
        if let Some(pos) = resp.interact_pointer_pos() {
            state.inspected = state.pick_at_screen_pos_with_frame(pos, rect, frame);
        }
    }

    let aspect = (rect.width() / rect.height().max(1.0)).max(0.1);
    let (_eye, mvp) = compute_camera_vp(state, frame, aspect);

    // Assemble draw buffers
    let mut tris_opaque = Vec::new();
    let mut tris_alpha = Vec::new();
    let mut lines = Vec::new();

    match state.collision {
        CollisionDisplay::Shaded => {
            tris_opaque.extend_from_slice(&state.cached_col_tris);
            lines.extend_from_slice(&state.cached_col_wire);
        }
        CollisionDisplay::Wireframe => lines.extend_from_slice(&state.cached_col_wire),
        CollisionDisplay::Off => {}
    }

    let nav_cut_y = state.ceiling_cut.then_some(frame.player[1] + state.ceiling_cut_height);
    state.navmesh_overlay.update_and_append(
        state.cached_world_key,
        state.cached_collision_geom.as_ref(),
        frame,
        nav_cut_y,
        &mut tris_alpha,
        &mut lines,
    );
    if state.navmesh_overlay.is_baking() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
    }

    append_player_geometry(&mut lines, frame);

    let current_route = session.current_route();
    let deviation = current_route.and_then(|r| nearest_point_on_route(frame.player, r));
    let world_ptr = world.map_or(0, |w| w as *const SceneDump as usize);

    let dyn_fp = dynamic_obstacles_fingerprint(&frame.dynamic_obstacles);

    if layers.route {
        let route_clearance = if state.layer_vis.clipping_overlay {
            if let Some(r) = current_route {
                if state.cached_route_clearance.0 != world_ptr
                    || state.cached_route_clearance.1 != frame.world_version
                    || state.cached_route_clearance.2 != r.version
                    || state.cached_route_clearance.3 != dyn_fp
                {
                    let classes = analyze_path_clearance(
                        &r.pts,
                        state.cached_collision_geom.as_deref(),
                        &frame.dynamic_obstacles,
                    );
                    state.cached_route_clearance =
                        (world_ptr, frame.world_version, r.version, dyn_fp, classes);
                }
                Some(state.cached_route_clearance.4.as_slice())
            } else {
                None
            }
        } else {
            None
        };
        append_route_geometry_with_clearance(&mut tris_alpha, &mut lines, current_route, route_clearance);
    }
    if layers.trail {
        let trail_end = (session.cursor + 1).min(session.replay.frames.len());
        let trail_slice = &session.replay.frames[..trail_end];
        let trail_clearance = if state.layer_vis.clipping_overlay && trail_slice.len() >= 2 {
            if state.cached_trail_clearance.0 != world_ptr
                || state.cached_trail_clearance.1 != frame.world_version
                || state.cached_trail_clearance.2 != trail_end
                || state.cached_trail_clearance.3 != dyn_fp
            {
                let pts: Vec<[f32; 3]> = trail_slice.iter().map(|f| f.player).collect();
                let classes = analyze_path_clearance(
                    &pts,
                    state.cached_collision_geom.as_deref(),
                    &frame.dynamic_obstacles,
                );
                state.cached_trail_clearance =
                    (world_ptr, frame.world_version, trail_end, dyn_fp, classes);
            }
            Some(state.cached_trail_clearance.4.as_slice())
        } else {
            None
        };
        append_trail_geometry_with_clearance(
            &mut tris_alpha,
            &mut lines,
            trail_slice,
            frame.route_version,
            trail_clearance,
        );
    }
    if layers.deviation {
        if let Some((nearest, dist_m)) = deviation {
            append_deviation_geometry(&mut tris_alpha, &mut lines, frame.player, nearest, dist_m);
        }
    }
    if layers.dynamic_obstacles && state.layer_vis.dynamic_obstacles {
        if !frame.dynamic_obstacles.is_empty() {
            append_dynamic_obstacles(&mut tris_alpha, &mut lines, frame);
        } else {
            let cut_y = state.ceiling_cut.then_some(frame.player[1] + state.ceiling_cut_height);
            append_world_dynamic_obstacles(&mut tris_alpha, &mut lines, &state.cached_level, cut_y);
        }
    }
    if layers.interactive_barriers {
        let wb = world.map_or(&[][..], |w| w.interactive_barriers.as_slice());
        append_interactive_barriers(&mut tris_alpha, &mut lines, wb, frame.active_barrier);
    }
    if layers.dynamic_targets {
        append_dynamic_targets(&mut tris_alpha, &mut lines, frame);
    }
    if layers.arc_probes {
        append_arc_probes(&mut tris_alpha, &mut lines, &frame.arc_probes);
    }
    if let Some(insp) = state.inspected {
        append_inspected_highlight(&mut lines, &state.cached_level, &insp);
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
    if layers.dynamic_targets {
        draw_dynamic_target_labels(&painter, rect, &mvp, frame);
    }
    draw_3d_hud_overlay(&painter, rect, state.camera_mode, frame, deviation.map(|(_, d)| d));
}

fn handle_camera_input(
    ui: &egui::Ui,
    resp: &egui::Response,
    state: &mut Viewport3DState,
    frame: &DecisionFrame,
) {
    let dragged =
        resp.dragged_by(PointerButton::Secondary) || resp.dragged_by(PointerButton::Primary);
    match state.camera_mode {
        CameraMode::Follow => {
            if resp.double_clicked() {
                state.reset_camera(frame);
            }
            if dragged {
                let d = resp.drag_delta();
                state.follow_yaw_offset -= d.x * 0.007;
                state.follow_pitch = (state.follow_pitch + d.y * 0.007).clamp(-1.35, 1.45);
            }
            if resp.hovered() {
                let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                if scroll.abs() > 0.1 {
                    state.follow_dist =
                        (state.follow_dist * (1.0 - scroll * 0.0018)).clamp(1.5, 60.0);
                    state.follow_current_dist = None;
                }
            }
        }
        CameraMode::FreeFly => {
            if !state.free_initialized {
                state.reset_camera(frame);
            }
            if dragged {
                let d = resp.drag_delta();
                state.free_yaw -= d.x * 0.006;
                state.free_pitch = (state.free_pitch - d.y * 0.006).clamp(-1.50, 1.50);
            }
            let wall_geom = (state.camera_collision && !state.ceiling_cut)
                .then_some(state.cached_collision_geom.as_deref())
                .flatten();
            if resp.hovered() {
                let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                if scroll.abs() > 0.1 {
                    let fwd = dir_from_yaw_pitch(state.free_yaw, state.free_pitch);
                    state.free_pos =
                        move_free_camera(wall_geom, state.free_pos, scale3(fwd, scroll * 0.03));
                }
            }
            if resp.hovered() || resp.has_focus() || dragged {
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
                    let step = scale3(norm3(delta), speed);
                    state.free_pos = move_free_camera(wall_geom, state.free_pos, step);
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
        let col_snap = Geometry::from_tris(vec![[[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 0.0, 2.0]]])
            .export_snap();
        let level = LevelGeometry::build(Some(&col_snap), None, None, &[]);
        let mut shaded = Vec::new();
        let mut wire = Vec::new();
        build_level_buffers(&level, LayerVisibility::default(), None, &mut shaded, &mut wire);
        assert_eq!(shaded.len(), 3 * VERT_STRIDE_FLOATS);
        assert_eq!(wire.len(), 6 * VERT_STRIDE_FLOATS);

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
        append_route_geometry_with_clearance(&mut dyn_tris, &mut lines, Some(&route), None);
        append_trail_geometry_with_clearance(
            &mut dyn_tris,
            &mut lines,
            &[frame.clone(), frame.clone()],
            0,
            None,
        );
        append_deviation_geometry(&mut dyn_tris, &mut lines, frame.player, [2.0, 0.0, 1.0], 1.0);
        append_dynamic_obstacles(&mut dyn_tris, &mut lines, &frame);
        append_interactive_barriers(
            &mut dyn_tris,
            &mut lines,
            &[InteractiveBarrier { pos: [3.0, 1.0, 0.0], kind: InteractiveBarrierKind::DestructibleGrate }],
            None,
        );
        append_arc_probes(&mut dyn_tris, &mut lines, &frame.arc_probes);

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

    fn test_box_tris(lo: [f32; 3], hi: [f32; 3]) -> Vec<[[f32; 3]; 3]> {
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
    fn shaded_and_edges_only_emit_zero_interior_diagonals_and_respect_layers() {
        use crate::replay::LayerVisibility;
        use wf_spatial::level_render::LevelGeometry;
        use wf_spatial::physx::Geometry;

        // Closed cube: 12 triangles, exactly 12 architectural crease edges (0 face diagonals).
        let cube = Geometry::from_tris(test_box_tris([0.0, 0.0, 0.0], [2.0, 2.0, 2.0])).export_snap();
        let visual = Geometry::from_tris(vec![
            [[5.0, 0.0, 0.0], [7.0, 0.0, 0.0], [7.0, 0.0, 2.0]],
            [[5.0, 0.0, 0.0], [7.0, 0.0, 2.0], [5.0, 0.0, 2.0]],
        ])
        .export_snap();
        let level = LevelGeometry::build(Some(&cube), None, Some(&visual), &[]);

        let mut shaded = Vec::new();
        let mut edges = Vec::new();
        let vis = LayerVisibility {
            static_collision: true,
            visual_static: false,
            ..LayerVisibility::default()
        };
        build_level_buffers(&level, vis, None, &mut shaded, &mut edges);
        assert_eq!(shaded.len(), 12 * 3 * VERT_STRIDE_FLOATS);
        assert_eq!(
            edges.len(),
            12 * 2 * VERT_STRIDE_FLOATS,
            "closed cube must emit exactly 12 crease edges and 0 interior diagonals"
        );
        assert!(shaded.iter().all(|v| v.is_finite()));
        assert!(edges.iter().all(|v| v.is_finite()));

        // Enabling visual_static adds the 2 tris and 4 boundary edges (0 diagonal) of the quad.
        shaded.clear();
        edges.clear();
        let vis_both = LayerVisibility {
            static_collision: true,
            visual_static: true,
            ..LayerVisibility::default()
        };
        build_level_buffers(&level, vis_both, None, &mut shaded, &mut edges);
        assert_eq!(shaded.len(), 14 * 3 * VERT_STRIDE_FLOATS);
        assert_eq!(edges.len(), 16 * 2 * VERT_STRIDE_FLOATS);
    }

    #[test]
    fn clipping_overlay_highlights_clip_and_tight_segments_on_route_and_trail() {
        let route = RouteSnapshot {
            pts: vec![
                [0.0, 0.0, 0.0],
                [2.0, 0.0, 0.0],
                [4.0, 0.0, 0.0],
                [6.0, 0.0, 0.0],
            ],
            jumps: vec![false, false, false],
            committed_prefix_len: 4,
            ..Default::default()
        };
        let classes = [ClearanceClass::Clip, ClearanceClass::Tight, ClearanceClass::Clear];
        let mut tris = Vec::new();
        let mut lines = Vec::new();
        append_route_geometry_with_clearance(&mut tris, &mut lines, Some(&route), Some(&classes));
        assert_eq!(lines.len(), 3 * 2 * VERT_STRIDE_FLOATS);
        assert_eq!(tris.len(), 3 * 6 * VERT_STRIDE_FLOATS);

        // Segment 0 (Clip): red override
        let seg0 = &lines[3..6];
        assert!(seg0[0] > 0.9 && seg0[1] < 0.25 && seg0[2] < 0.25, "clip={seg0:?}");
        // Segment 1 (Tight): amber override
        let seg1 = &lines[2 * VERT_STRIDE_FLOATS + 3..2 * VERT_STRIDE_FLOATS + 6];
        assert!(seg1[0] > 0.9 && seg1[1] > 0.6 && seg1[2] < 0.2, "tight={seg1:?}");
        // Segment 2 (Clear): normal committed green
        let seg2 = &lines[4 * VERT_STRIDE_FLOATS + 3..4 * VERT_STRIDE_FLOATS + 6];
        assert!(seg2[1] > 0.85 && seg2[0] < 0.3, "clear={seg2:?}");

        // Trail with clipping classification highlights Clip/Tight and preserves normal Clear.
        let frames: Vec<DecisionFrame> = route
            .pts
            .iter()
            .map(|&player| DecisionFrame { player, route_version: 1, ..Default::default() })
            .collect();
        let mut trail_tris = Vec::new();
        let mut trail_lines = Vec::new();
        append_trail_geometry_with_clearance(
            &mut trail_tris,
            &mut trail_lines,
            &frames,
            1,
            Some(&classes),
        );
        assert_eq!(trail_lines.len(), 3 * 2 * VERT_STRIDE_FLOATS);
        let t0 = &trail_lines[3..6];
        assert!(t0[0] > 0.9 && t0[1] < 0.25, "trail clip={t0:?}");
        let t1 = &trail_lines[2 * VERT_STRIDE_FLOATS + 3..2 * VERT_STRIDE_FLOATS + 6];
        assert!(t1[0] > 0.9 && t1[1] > 0.6 && t1[2] < 0.2, "trail tight={t1:?}");
        let t2 = &trail_lines[4 * VERT_STRIDE_FLOATS + 3..4 * VERT_STRIDE_FLOATS + 6];
        assert!(t2[0] > 0.9 && t2[1] > 0.85 && t2[2] > 0.45, "trail clear={t2:?}");
    }

    #[test]
    fn deviation_color_scale_matches_thresholds() {
        let near = deviation_color(0.8);
        let mid = deviation_color(2.5);
        let far = deviation_color(5.0);
        // Green (< 1.5m), yellow/amber (1.5..4m), red (>= 4m)
        assert!(near.g() > 200 && near.r() < 100);
        assert!(mid.r() > 220 && mid.g() > 170 && mid.b() < 100);
        assert!(far.r() > 220 && far.g() < 120 && far.b() < 120);

        let mut tris = Vec::new();
        let mut lines = Vec::new();
        append_deviation_geometry(&mut tris, &mut lines, [0.0, 0.0, 0.0], [5.0, 0.0, 0.0], 5.0);
        assert_eq!(tris.len(), 6 * VERT_STRIDE_FLOATS);
        assert_eq!(lines.len(), 8 * VERT_STRIDE_FLOATS);
        assert!(tris.iter().chain(&lines).all(|v| v.is_finite()));
        // Line color reflects the red threshold for 5.0m deviation
        assert!(lines[3] > 0.9 && lines[4] < 0.45);
    }

    #[test]
    fn ceiling_cut_filters_geometry_above_player_plus_height() {
        use crate::replay::LayerVisibility;
        use wf_spatial::level_render::LevelGeometry;
        use wf_spatial::physx::Geometry;

        // Floor quad at y=0 and ceiling quad at y=6.0.
        let snap = Geometry::from_tris(vec![
            [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 0.0, 4.0]],
            [[0.0, 0.0, 0.0], [4.0, 0.0, 4.0], [0.0, 0.0, 4.0]],
            [[0.0, 6.0, 0.0], [4.0, 6.0, 0.0], [4.0, 6.0, 4.0]],
            [[0.0, 6.0, 0.0], [4.0, 6.0, 4.0], [0.0, 6.0, 4.0]],
        ])
        .export_snap();
        let level = LevelGeometry::build(Some(&snap), None, None, &[]);

        let mut shaded = Vec::new();
        let mut edges = Vec::new();
        // Without ceiling cut: all 4 tris and 8 boundary edges.
        build_level_buffers(&level, LayerVisibility::default(), None, &mut shaded, &mut edges);
        assert_eq!(shaded.len(), 4 * 3 * VERT_STRIDE_FLOATS);
        assert_eq!(edges.len(), 8 * 2 * VERT_STRIDE_FLOATS);

        // With ceiling cut at player.y (0.0) + 4.5 = 4.5: ceiling at y=6.0 is skipped.
        shaded.clear();
        edges.clear();
        build_level_buffers(&level, LayerVisibility::default(), Some(4.5), &mut shaded, &mut edges);
        assert_eq!(shaded.len(), 2 * 3 * VERT_STRIDE_FLOATS);
        assert_eq!(edges.len(), 4 * 2 * VERT_STRIDE_FLOATS);
    }

    #[test]
    fn pick_at_screen_pos_hits_shape_and_misses_empty_space() {
        use wf_spatial::level_render::LevelGeometry;
        use wf_spatial::physx::Geometry;

        let cube = Geometry::from_tris(test_box_tris([-1.0, 0.0, 4.0], [1.0, 2.0, 6.0])).export_snap();
        let mut state = Viewport3DState::default();
        state.camera_mode = CameraMode::FreeFly;
        state.free_pos = [0.0, 1.0, 0.0];
        state.free_yaw = 0.0; // looking along +Z
        state.free_pitch = 0.0;
        state.cached_level = LevelGeometry::build(Some(&cube), None, None, &[]);

        let rect = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(800.0, 600.0));
        let hit = state.pick_at_screen_pos(Pos2::new(400.0, 300.0), rect);
        assert!(hit.is_some(), "center screen ray must hit cube directly ahead");
        let hit = hit.unwrap();
        assert_eq!(hit.meta.kind_name, "TriMesh");
        // Exact surface hit on front face z = 4.0 (NOT AABB center z = 5.0).
        assert!((hit.world_pos[2] - 4.0).abs() < 1e-2, "expected front face z=4.0, got {:?}", hit.world_pos);

        // Hiding StaticCollision causes picking to skip the cube.
        state.layer_vis.static_collision = false;
        assert!(state.pick_at_screen_pos(Pos2::new(400.0, 300.0), rect).is_none());
        state.layer_vis.static_collision = true;

        // Top-left corner misses the small cube.
        let miss = state.pick_at_screen_pos(Pos2::new(10.0, 10.0), rect);
        assert!(miss.is_none(), "corner ray must miss the cube");
    }

    #[test]
    fn arc_probes_distinguish_ceiling_roll_and_bj_off_route() {
        // 1. ceiling: lines only, 0 triangles
        let mut tris = Vec::new();
        let mut lines = Vec::new();
        append_arc_probes(
            &mut tris,
            &mut lines,
            &[ArcProbe {
                kind: "ceiling".into(),
                points: vec![[0.0, 1.0, 0.0], [0.0, 5.0, 0.0]],
                clear: true,
                hit_pos: None,
            }],
        );
        assert!(tris.is_empty(), "ceiling probe must emit 0 ribbon triangles");
        assert_eq!(lines.len(), 2 * VERT_STRIDE_FLOATS);

        // 2. bj_off_route: orange ribbon + line
        tris.clear();
        lines.clear();
        append_arc_probes(
            &mut tris,
            &mut lines,
            &[ArcProbe {
                kind: "bj_off_route".into(),
                points: vec![[0.0, 1.0, 0.0], [3.0, 2.5, 4.0]],
                clear: false,
                hit_pos: None,
            }],
        );
        assert!(!tris.is_empty(), "bj_off_route must emit ribbon triangles");
        assert!(!lines.is_empty(), "bj_off_route must emit lines");
        let line_col = &lines[3..7];
        assert!(
            (line_col[0] - 1.0).abs() < 1e-4 && (line_col[1] - 0.62).abs() < 1e-4 && (line_col[2] - 0.14).abs() < 1e-4,
            "bj_off_route must be orange, got {:?}",
            line_col
        );

        // 3. bj with !clear and hit_pos=None also renders orange
        tris.clear();
        lines.clear();
        append_arc_probes(
            &mut tris,
            &mut lines,
            &[ArcProbe {
                kind: "bj".into(),
                points: vec![[0.0, 1.0, 0.0], [3.0, 2.5, 4.0]],
                clear: false,
                hit_pos: None,
            }],
        );
        let line_col2 = &lines[3..7];
        assert!(
            (line_col2[0] - 1.0).abs() < 1e-4 && (line_col2[1] - 0.62).abs() < 1e-4,
            "off-route bj (hit_pos=None) must be orange, got {:?}",
            line_col2
        );

        // 4. roll clear: cyan line + narrow ribbon
        tris.clear();
        lines.clear();
        append_arc_probes(
            &mut tris,
            &mut lines,
            &[ArcProbe {
                kind: "roll".into(),
                points: vec![[0.0, 0.5, 0.0], [4.0, 0.5, 0.0]],
                clear: true,
                hit_pos: None,
            }],
        );
        assert!(!tris.is_empty());
        let roll_col = &lines[3..7];
        assert!(
            (roll_col[0] - 0.25).abs() < 1e-4 && (roll_col[1] - 0.82).abs() < 1e-4 && (roll_col[2] - 1.0).abs() < 1e-4,
            "clear roll must be cyan, got {:?}",
            roll_col
        );

        // 5. legacy taboo probes are silently ignored (0 tris, 0 lines)
        tris.clear();
        lines.clear();
        append_arc_probes(
            &mut tris,
            &mut lines,
            &[ArcProbe {
                kind: "taboo:r=2.500,hh=1.600,ttl=22.00,s=2,e=0-1".into(),
                points: vec![[2.0, 1.0, 3.0], [2.0, 1.0, 5.5]],
                clear: false,
                hit_pos: Some([2.0, 1.0, 3.0]),
            }],
        );
        assert!(tris.is_empty() && lines.is_empty(), "legacy taboo probes must not render");
    }

    #[test]
    fn camera_collision_blocks_follow_and_freefly_from_entering_walls_and_fov_is_wider() {
        // Wall plane at z = -2.0 spanning x in [-10, 10], y in [-5, 10]
        let wall = Geometry::from_tris(vec![
            [[-10.0, -5.0, -2.0], [10.0, -5.0, -2.0], [10.0, 10.0, -2.0]],
            [[-10.0, -5.0, -2.0], [10.0, 10.0, -2.0], [-10.0, 10.0, -2.0]],
        ]);
        let frame = DecisionFrame {
            player: [0.0, 0.0, 0.0],
            yaw: 0.0, // Follow camera wants to sit at -Z behind player
            ..Default::default()
        };
        let mut state = Viewport3DState::default();
        assert!(state.fov_deg > 60.0, "default FOV should be wider than 60°");
        state.follow_pitch = 0.0;
        state.follow_dist = 8.0;
        state.cached_collision_geom = Some(Arc::new(wall));

        // With camera_collision enabled, Follow eye stays strictly in front of wall (z > -2.0)
        let (eye_clamped, vp_wide) = compute_camera_vp(&state, &frame, 16.0 / 9.0);
        assert!(
            eye_clamped[2] > -2.0 + 0.25 && eye_clamped[2] < 0.0,
            "Follow camera clipped wall: eye={eye_clamped:?}"
        );

        // Disabling camera_collision restores full desired distance behind wall
        state.camera_collision = false;
        let (eye_noclip, _) = compute_camera_vp(&state, &frame, 16.0 / 9.0);
        assert!((eye_noclip[2] - (-8.0)).abs() < 1e-3);

        // Wider FOV shrinks projected screen-space extent of an off-axis point
        state.camera_collision = true;
        state.fov_deg = 60.0;
        let (_, vp_narrow) = compute_camera_vp(&state, &frame, 16.0 / 9.0);
        let p = [1.0, 1.3, 4.0, 1.0];
        let c_wide = mul_mat4_vec4(vp_wide, p);
        let c_narrow = mul_mat4_vec4(vp_narrow, p);
        assert!((c_wide[0] / c_wide[3]).abs() < (c_narrow[0] / c_narrow[3]).abs());

        // FreeFly stops in front of wall and slides along X instead of passing through z = -2.0
        let geom = state.cached_collision_geom.as_deref();
        let next = move_free_camera(geom, [0.0, 1.0, -1.0], [2.0, 0.0, -4.0]);
        assert!(
            next[2] > -2.0 + 0.25,
            "FreeFly camera passed through wall: next={next:?}"
        );
        assert!(next[0] > 0.5, "FreeFly camera should slide along wall: next={next:?}");
    }

    #[test]
    fn append_dynamic_targets_emits_geometry_for_npcs_and_combat_target() {
        use crate::replay::DynamicTarget;
        let frame = DecisionFrame {
            player: [0.0, 0.0, 0.0],
            combat_target: Some([5.0, 1.5, 5.0]),
            dynamic_targets: vec![
                DynamicTarget {
                    pos: [5.0, 0.0, 5.0],
                    head: Some([5.0, 1.5, 5.0]),
                    kind: DynamicTargetKind::CaptureTarget,
                    name: "LotusNpcAvatar".into(),
                },
                DynamicTarget {
                    pos: [8.0, 0.0, 2.0],
                    head: None,
                    kind: DynamicTargetKind::Enemy,
                    name: "GrineerLancerAvatar".into(),
                },
            ],
            ..Default::default()
        };
        let (mut tris, mut lines) = (Vec::new(), Vec::new());
        append_dynamic_targets(&mut tris, &mut lines, &frame);
        assert!(!tris.is_empty());
        assert!(!lines.is_empty());
    }
}

//! Lazy background-baked `Indoor NavMesh` (Recast + Detour) 3D overlay for `wf-replay`.
//!
//! Renders 5 toggleable layers without freezing the 60 fps viewport:
//! 1. NavMesh polygons (`AREA_WALKABLE` cyan-teal, `AREA_PIT` red) + outlines (`+0.06 m`)
//! 2. Baked `TileCoord` grid boundaries
//! 3. `BorderEdge`s (amber-yellow)
//! 4. `Parkour Off-Mesh Links` as color-coded parabolic 3D arcs (dimmed when disallowed by active `Flight3D`/`VoidSling`)
//! 5. Live A/B Detour corridor for the current frame (`frame.player -> frame.hud_waypoint`, magenta ribbon with jump ticks & clip highlights)

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use wf_spatial::level_render::{analyze_path_clearance, ClearanceClass};
use wf_spatial::local_3d::Local3DPath;
use wf_spatial::navmesh::{
    plan_indoor_navmesh_with_dynamics, price_parkour_link, tile_bounds, CorridorEdgeKind,
    IndoorNavMesh, NavMeshBakeConfig, NavMeshDebugSnapshot, ParkourLinkKind, TileCoord,
    AREA_LOW_CEIL, AREA_PIT,
};
use wf_spatial::physics::PhysicsModel;
use wf_spatial::physx::Geometry;
use wf_spatial::reachability::{ReachabilityCapabilities, ReachabilityTable};

use crate::replay::DecisionFrame;

const IMMEDIATE_PRIORITY_RADIUS_M: f32 = 40.0;
const POLY_Y_OFFSET: f32 = 0.06;
const BORDER_Y_OFFSET: f32 = 0.09;
const AB_ROUTE_Y_OFFSET: f32 = 0.18;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NavMeshOverlaySettings {
    pub enabled: bool,
    pub show_polys: bool,
    pub show_tile_grid: bool,
    pub show_borders: bool,
    pub show_links: bool,
    pub show_ab_route: bool,
    pub allow_flight_3d: bool,
    pub allow_void_sling: bool,
}

impl Default for NavMeshOverlaySettings {
    fn default() -> Self {
        Self {
            enabled: false,
            show_polys: true,
            show_tile_grid: true,
            show_borders: true,
            show_links: true,
            show_ab_route: true,
            allow_flight_3d: false,
            allow_void_sling: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NavMeshOverlayStats {
    pub baked_tiles: usize,
    pub total_tiles: usize,
    pub poly_count: usize,
    pub border_count: usize,
    pub link_count: usize,
    pub ab_found: bool,
    pub ab_partial: bool,
    pub ab_us: u64,
    pub ab_clips: usize,
}

struct BakedPayload {
    version: u64,
    nav: Option<Arc<IndoorNavMesh>>,
    snapshot: NavMeshDebugSnapshot,
}

impl Default for BakedPayload {
    fn default() -> Self {
        Self {
            version: 0,
            nav: None,
            snapshot: NavMeshDebugSnapshot::default(),
        }
    }
}

struct BakerHandle {
    world_key: (usize, u32),
    stop: Arc<AtomicBool>,
    focus: Arc<Mutex<[f32; 3]>>,
    payload: Arc<Mutex<BakedPayload>>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for BakerHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

pub struct NavMeshOverlayState {
    pub settings: NavMeshOverlaySettings,
    pub stats: NavMeshOverlayStats,
    baker: Option<BakerHandle>,
    cached_static_key: (u64, NavMeshOverlaySettings, Option<i32>),
    cached_tris_alpha: Vec<f32>,
    cached_lines: Vec<f32>,
    cached_ab_key: (u64, u32, bool, bool),
    cached_ab_path: Option<(Local3DPath, Vec<ClearanceClass>)>,
}

impl Default for NavMeshOverlayState {
    fn default() -> Self {
        let settings = NavMeshOverlaySettings::default();
        Self {
            settings,
            stats: NavMeshOverlayStats::default(),
            baker: None,
            cached_static_key: (0, settings, Some(i32::MIN)),
            cached_tris_alpha: Vec::new(),
            cached_lines: Vec::new(),
            cached_ab_key: (0, u32::MAX, false, false),
            cached_ab_path: None,
        }
    }
}

impl NavMeshOverlayState {
    pub fn reset(&mut self) {
        self.baker = None;
        self.stats = NavMeshOverlayStats::default();
        self.cached_tris_alpha.clear();
        self.cached_lines.clear();
        self.cached_ab_path = None;
        self.cached_static_key.0 = 0;
        self.cached_ab_key.0 = 0;
    }

    pub fn is_baking(&self) -> bool {
        self.settings.enabled
            && self.stats.total_tiles > 0
            && self.stats.baked_tiles < self.stats.total_tiles
    }

    fn build_reachability(&self) -> ReachabilityTable {
        let model = PhysicsModel {
            sprint_speed: 7.6,
            slide_speed: 11.4,
            ground_roll_speed: 14.5,
            bj_vh: 21.0,
            ground_accel: 14.0,
            ..PhysicsModel::default()
        };
        ReachabilityTable::build(
            &model,
            ReachabilityCapabilities {
                speed_scale: 1.0,
                allow_void_sling: self.settings.allow_void_sling,
                allow_flight_3d: self.settings.allow_flight_3d,
                flight_speed_m_s: 20.0,
                sling_range_m: 20.0,
            },
        )
    }

    /// Ensures the lazy background baker matches `world_key` when enabled, updates live buffers,
    /// and appends all enabled Recast + Detour geometry into `tris_alpha` and `lines`.
    pub fn update_and_append(
        &mut self,
        world_key: (usize, u32),
        geom: Option<&Arc<Geometry>>,
        frame: &DecisionFrame,
        cut_y: Option<f32>,
        tris_alpha: &mut Vec<f32>,
        lines: &mut Vec<f32>,
    ) {
        if !self.settings.enabled {
            if self.baker.is_some() {
                self.reset();
            }
            return;
        }
        let Some(geom_arc) = geom else {
            return;
        };

        // Start or restart background baker when world changes.
        let need_spawn = self
            .baker
            .as_ref()
            .is_none_or(|b| b.world_key != world_key);
        if need_spawn {
            self.reset();
            self.baker = Some(spawn_background_baker(
                world_key,
                Arc::clone(geom_arc),
                frame.player,
            ));
        }

        let Some(baker) = &self.baker else {
            return;
        };
        if let Ok(mut f) = baker.focus.lock() {
            *f = frame.player;
        }

        let (version, nav_opt, snapshot) = {
            let guard = baker.payload.lock().unwrap();
            (guard.version, guard.nav.clone(), guard.snapshot.clone())
        };

        self.stats.baked_tiles = snapshot.baked_tiles;
        self.stats.total_tiles = snapshot.total_tiles;
        self.stats.poly_count = snapshot.polys.len();
        self.stats.border_count = snapshot.borders.len();
        self.stats.link_count = snapshot.links.len();

        let cut_y_dm = cut_y.map(|y| (y * 10.0).round() as i32);
        let static_key = (version, self.settings, cut_y_dm);
        if self.cached_static_key != static_key {
            self.cached_tris_alpha.clear();
            self.cached_lines.clear();
            let reach = self.build_reachability();
            build_static_overlay_buffers(
                &snapshot,
                &self.settings,
                &reach,
                cut_y,
                &mut self.cached_tris_alpha,
                &mut self.cached_lines,
            );
            self.cached_static_key = static_key;
        }

        tris_alpha.extend_from_slice(&self.cached_tris_alpha);
        lines.extend_from_slice(&self.cached_lines);

        // Live A/B Detour route for the current frame.
        if self.settings.show_ab_route {
            let ab_key = (
                version,
                frame.idx,
                self.settings.allow_flight_3d,
                self.settings.allow_void_sling,
            );
            if self.cached_ab_key != ab_key {
                self.cached_ab_path = None;
                self.stats.ab_found = false;
                self.stats.ab_partial = false;
                self.stats.ab_us = 0;
                self.stats.ab_clips = 0;

                if let (Some(nav), Some(wp)) = (nav_opt.as_deref(), frame.hud_waypoint.as_ref()) {
                    let reach = self.build_reachability();
                    if let Some(path) = plan_indoor_navmesh_with_dynamics(
                        nav,
                        geom_arc,
                        frame.player,
                        wp.pos,
                        &frame.dynamic_obstacles,
                        &[],
                        &reach,
                        price_parkour_link,
                        self.settings.allow_flight_3d,
                    ) {
                        let cls = analyze_path_clearance(
                            &path.pts,
                            Some(geom_arc.as_ref()),
                            &frame.dynamic_obstacles,
                        );
                        self.stats.ab_found = true;
                        self.stats.ab_partial = path.partial;
                        self.stats.ab_us = path.compute_us;
                        self.stats.ab_clips = cls
                            .iter()
                            .filter(|&&c| c == ClearanceClass::Clip)
                            .count();
                        self.cached_ab_path = Some((path, cls));
                    }
                }
                self.cached_ab_key = ab_key;
            }
            if let Some((path, cls)) = &self.cached_ab_path {
                append_ab_route_geometry(lines, path, cls, cut_y);
            }
        }
    }
}

fn spawn_background_baker(
    world_key: (usize, u32),
    geom: Arc<Geometry>,
    initial_focus: [f32; 3],
) -> BakerHandle {
    let stop = Arc::new(AtomicBool::new(false));
    let focus = Arc::new(Mutex::new(initial_focus));
    let payload = Arc::new(Mutex::new(BakedPayload::default()));

    let stop_bg = Arc::clone(&stop);
    let focus_bg = Arc::clone(&focus);
    let payload_bg = Arc::clone(&payload);

    let thread = thread::Builder::new()
        .name("wf-replay-navmesh".into())
        .spawn(move || {
            let cfg = NavMeshBakeConfig::default();
            let Some(nav) = IndoorNavMesh::new(&geom, cfg) else {
                return;
            };
            let nav = Arc::new(nav);
            let origin = nav.origin();
            let all_tiles = nav.tile_grid(&geom);
            let total_tiles = all_tiles.len();
            let reach = ReachabilityTable::default_calibrated();

            {
                let mut p = payload_bg.lock().unwrap();
                p.nav = Some(Arc::clone(&nav));
                p.snapshot.total_tiles = total_tiles;
                p.snapshot.origin = origin;
                p.snapshot.tile_size_m = cfg.tile_size_m;
                p.version = 1;
            }

            if all_tiles.is_empty() || stop_bg.load(Ordering::Relaxed) {
                return;
            }

            let fp = *focus_bg.lock().unwrap();
            let (mut immediate, mut rest): (Vec<TileCoord>, Vec<TileCoord>) = all_tiles
                .into_iter()
                .partition(|&c| tile_dist_xz(c, origin, cfg.tile_size_m, fp) <= IMMEDIATE_PRIORITY_RADIUS_M);
            rest.sort_by(|&a, &b| {
                tile_dist_xz(a, origin, cfg.tile_size_m, fp)
                    .total_cmp(&tile_dist_xz(b, origin, cfg.tile_size_m, fp))
            });
            if immediate.is_empty() && !rest.is_empty() {
                let take = rest.len().min(8);
                immediate.extend(rest.drain(..take));
            }

            // Stage 1: parallel immediate player neighborhood (`< 30 ms`) for instant viewport feedback.
            let mut pass1_cache = nav.bake_tiles_base_parallel(&geom, &immediate);
            let mut ver: u64 = 2;
            {
                let snap = nav.debug_snapshot(total_tiles);
                let mut p = payload_bg.lock().unwrap();
                p.snapshot = snap;
                p.version = ver;
            }

            if stop_bg.load(Ordering::Relaxed) {
                return;
            }

            // Stage 2: parallel remaining mission base tiles.
            if !rest.is_empty() {
                pass1_cache.extend(nav.bake_tiles_base_parallel(&geom, &rest));
                ver += 1;
                let snap = nav.debug_snapshot(total_tiles);
                let mut p = payload_bg.lock().unwrap();
                p.snapshot = snap;
                p.version = ver;
            }

            if stop_bg.load(Ordering::Relaxed) {
                return;
            }

            // Stage 3: parallel Pass-2 off-mesh parkour link generation across all mounted tiles.
            if !pass1_cache.is_empty() {
                let _ = nav.attach_parkour_links_parallel(&geom, pass1_cache, reach);
                ver += 1;
                let snap = nav.debug_snapshot(total_tiles);
                let mut p = payload_bg.lock().unwrap();
                p.snapshot = snap;
                p.version = ver;
            }
        })
        .ok();

    BakerHandle {
        world_key,
        stop,
        focus,
        payload,
        thread,
    }
}

fn tile_dist_xz(c: TileCoord, origin: [f32; 3], tile_size_m: f32, focus: [f32; 3]) -> f32 {
    let cx = origin[0] + (c.tx as f32 + 0.5) * tile_size_m;
    let cz = origin[2] + (c.tz as f32 + 0.5) * tile_size_m;
    (cx - focus[0]).hypot(cz - focus[2])
}

#[inline]
fn push_vert(buf: &mut Vec<f32>, p: [f32; 3], c: [f32; 4]) {
    buf.extend_from_slice(&[p[0], p[1], p[2], c[0], c[1], c[2], c[3]]);
}

#[inline]
fn push_line(buf: &mut Vec<f32>, a: [f32; 3], b: [f32; 3], c: [f32; 4]) {
    push_vert(buf, a, c);
    push_vert(buf, b, c);
}

#[inline]
fn above_cut(y: f32, cut_y: Option<f32>) -> bool {
    cut_y.is_some_and(|cy| y > cy)
}

fn build_static_overlay_buffers(
    snap: &NavMeshDebugSnapshot,
    settings: &NavMeshOverlaySettings,
    reach: &ReachabilityTable,
    cut_y: Option<f32>,
    tris_alpha: &mut Vec<f32>,
    lines: &mut Vec<f32>,
) {
    if settings.show_polys {
        for poly in &snap.polys {
            if poly.verts.len() < 3 {
                continue;
            }
            if poly.verts.iter().any(|v| above_cut(v[1], cut_y)) {
                continue;
            }
            let (fill, edge) = if poly.area == AREA_PIT {
                ([0.95, 0.22, 0.22, 0.45], [1.0, 0.32, 0.32, 0.90])
            } else if poly.area == AREA_LOW_CEIL {
                ([0.45, 0.78, 0.32, 0.34], [0.55, 0.90, 0.40, 0.78])
            } else {
                ([0.12, 0.72, 0.85, 0.28], [0.15, 0.82, 0.95, 0.65])
            };
            let v0 = [poly.verts[0][0], poly.verts[0][1] + POLY_Y_OFFSET, poly.verts[0][2]];
            for i in 1..poly.verts.len() - 1 {
                let va = [poly.verts[i][0], poly.verts[i][1] + POLY_Y_OFFSET, poly.verts[i][2]];
                let vb = [
                    poly.verts[i + 1][0],
                    poly.verts[i + 1][1] + POLY_Y_OFFSET,
                    poly.verts[i + 1][2],
                ];
                push_vert(tris_alpha, v0, fill);
                push_vert(tris_alpha, va, fill);
                push_vert(tris_alpha, vb, fill);
            }
            for i in 0..poly.verts.len() {
                let a = poly.verts[i];
                let b = poly.verts[(i + 1) % poly.verts.len()];
                push_line(
                    lines,
                    [a[0], a[1] + POLY_Y_OFFSET + 0.01, a[2]],
                    [b[0], b[1] + POLY_Y_OFFSET + 0.01, b[2]],
                    edge,
                );
            }
        }
    }

    if settings.show_tile_grid && snap.tile_size_m > 0.1 {
        let grid_col = [0.58, 0.50, 0.82, 0.45];
        let y_ref = snap
            .polys
            .first()
            .and_then(|p| p.verts.first())
            .map_or(snap.origin[1], |v| v[1])
            + 0.04;
        if !above_cut(y_ref, cut_y) {
            for &coord in &snap.tiles {
                let (lo, hi) = tile_bounds(snap.origin, coord, snap.tile_size_m, 0.0);
                let c0 = [lo[0], y_ref, lo[2]];
                let c1 = [hi[0], y_ref, lo[2]];
                let c2 = [hi[0], y_ref, hi[2]];
                let c3 = [lo[0], y_ref, hi[2]];
                push_line(lines, c0, c1, grid_col);
                push_line(lines, c1, c2, grid_col);
                push_line(lines, c2, c3, grid_col);
                push_line(lines, c3, c0, grid_col);
            }
        }
    }

    if settings.show_borders {
        let border_col = [1.0, 0.78, 0.18, 0.92];
        for e in &snap.borders {
            if above_cut(e.a[1], cut_y) || above_cut(e.b[1], cut_y) {
                continue;
            }
            push_line(
                lines,
                [e.a[0], e.a[1] + BORDER_Y_OFFSET, e.a[2]],
                [e.b[0], e.b[1] + BORDER_Y_OFFSET, e.b[2]],
                border_col,
            );
        }
    }

    if settings.show_links {
        for link in &snap.links {
            if above_cut(link.start[1], cut_y) && above_cut(link.end[1], cut_y) {
                continue;
            }
            let allowed = price_parkour_link(link, reach).is_some();
            let alpha = if allowed { 0.95 } else { 0.22 };
            let col = match link.kind {
                ParkourLinkKind::Climb => [0.35, 0.95, 0.35, alpha],
                ParkourLinkKind::Drop => [0.25, 0.80, 1.00, alpha],
                ParkourLinkKind::Vault => [1.00, 0.68, 0.15, alpha],
                ParkourLinkKind::GapLeap => [0.95, 0.30, 0.85, alpha],
                ParkourLinkKind::HighClimbOrFlight => [0.65, 0.40, 1.00, alpha],
                ParkourLinkKind::WallHopShaft => [1.00, 0.38, 0.22, alpha],
            };
            if link.kind == ParkourLinkKind::WallHopShaft {
                append_wall_hop_shaft_link(lines, link, col);
            } else {
                append_parabolic_link(lines, link.start, link.end, col);
            }
        }
    }
}

fn append_wall_hop_shaft_link(
    lines: &mut Vec<f32>,
    link: &wf_spatial::navmesh::ParkourLinkSpec,
    col: [f32; 4],
) {
    let a = [link.start[0], link.start[1] + 0.15, link.start[2]];
    let b = [link.end[0], link.end[1] + 0.15, link.end[2]];
    let apex_y = if link.apex_y_m > 0.0 {
        (link.start[1] + link.apex_y_m).max(link.end[1] + 0.25)
    } else {
        link.end[1] + 0.45
    };
    let (col_x, col_z, wn) = match (link.wall_pos, link.wall_normal_xz) {
        (Some(wp), Some(wn)) => (wp[0] + wn[0] * 0.55, wp[2] + wn[1] * 0.55, wn),
        _ => (a[0], a[2], [0.0, 0.0]),
    };
    let col_bot = [col_x, (link.start[1] + 1.2).min(apex_y), col_z];
    let col_top = [col_x, apex_y, col_z];
    push_line(lines, a, col_bot, col);
    push_line(lines, col_bot, col_top, col);
    push_line(lines, col_top, b, col);

    // Wall-hop ladder rungs every ~2.5 m along the climb column pointing toward the wall face.
    let rise = (col_top[1] - col_bot[1]).max(0.0);
    let rungs = ((rise / 2.5).floor() as usize).clamp(1, 10);
    let wall_dx = if wn[0] != 0.0 || wn[1] != 0.0 { -wn[0] * 0.48 } else { 0.35 };
    let wall_dz = if wn[0] != 0.0 || wn[1] != 0.0 { -wn[1] * 0.48 } else { 0.0 };
    for r in 0..=rungs {
        let t = r as f32 / rungs as f32;
        let ry = col_bot[1] + rise * t;
        push_line(
            lines,
            [col_x, ry, col_z],
            [col_x + wall_dx, ry, col_z + wall_dz],
            col,
        );
    }
    // Vertical landing tick at `end`.
    push_line(
        lines,
        [link.end[0], link.end[1] + 0.05, link.end[2]],
        [link.end[0], link.end[1] + 0.55, link.end[2]],
        col,
    );
}

fn append_parabolic_link(lines: &mut Vec<f32>, a: [f32; 3], b: [f32; 3], col: [f32; 4]) {
    const SEGS: usize = 8;
    let apex_lift = ((b[1] - a[1]).abs() * 0.22 + 0.65).clamp(0.65, 2.6);
    let mut prev = [a[0], a[1] + 0.15, a[2]];
    for s in 1..=SEGS {
        let t = s as f32 / SEGS as f32;
        let arc = 4.0 * t * (1.0 - t) * apex_lift;
        let cur = [
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t + arc + 0.15,
            a[2] + (b[2] - a[2]) * t,
        ];
        push_line(lines, prev, cur, col);
        prev = cur;
    }
    // Small vertical landing tick at `b`.
    push_line(
        lines,
        [b[0], b[1] + 0.05, b[2]],
        [b[0], b[1] + 0.55, b[2]],
        col,
    );
}

fn append_ab_route_geometry(
    lines: &mut Vec<f32>,
    path: &Local3DPath,
    cls: &[ClearanceClass],
    cut_y: Option<f32>,
) {
    if path.pts.len() < 2 {
        return;
    }
    for i in 0..path.pts.len() - 1 {
        let a = path.pts[i];
        let b = path.pts[i + 1];
        if above_cut(a[1], cut_y) && above_cut(b[1], cut_y) {
            continue;
        }
        let is_jump = path.jumps.get(i).copied().unwrap_or(false);
        let seg_kind = path.segments.get(i).map(|s| s.edge_kind);
        let is_clip = cls.get(i).copied() == Some(ClearanceClass::Clip)
            || cls.get(i + 1).copied() == Some(ClearanceClass::Clip);
        let col = if is_clip && seg_kind != Some(CorridorEdgeKind::LowVent) {
            [1.0, 0.22, 0.22, 1.0]
        } else if seg_kind == Some(CorridorEdgeKind::Parkour(ParkourLinkKind::WallHopShaft)) {
            [1.0, 0.42, 0.20, 1.0]
        } else if is_jump {
            [1.0, 0.92, 0.22, 0.98]
        } else if seg_kind == Some(CorridorEdgeKind::LowVent) {
            [0.25, 0.92, 0.62, 0.96]
        } else if seg_kind == Some(CorridorEdgeKind::Doorway) {
            [0.28, 0.86, 1.0, 0.96]
        } else {
            [0.98, 0.28, 0.92, 0.96]
        };
        let pa = [a[0], a[1] + AB_ROUTE_Y_OFFSET, a[2]];
        let pb = [b[0], b[1] + AB_ROUTE_Y_OFFSET, b[2]];
        push_line(lines, pa, pb, col);
        // Double-strand offset for crisp visibility over recorded route.
        push_line(
            lines,
            [pa[0], pa[1] + 0.06, pa[2]],
            [pb[0], pb[1] + 0.06, pb[2]],
            col,
        );
        if is_jump {
            let mid = [
                0.5 * (pa[0] + pb[0]),
                0.5 * (pa[1] + pb[1]),
                0.5 * (pa[2] + pb[2]),
            ];
            push_line(
                lines,
                [mid[0], mid[1] - 0.25, mid[2]],
                [mid[0], mid[1] + 0.45, mid[2]],
                [1.0, 0.92, 0.22, 1.0],
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wf_spatial::landscape::LandscapeGeometryBuilder;

    #[test]
    fn static_overlay_builds_polys_grid_borders_and_respects_ceiling_cut() {
        let mut b = LandscapeGeometryBuilder::new();
        b.add_static_box([-6.0, -0.5, -6.0], [6.0, 0.0, 6.0]);
        let geom = b.build();
        let reach = ReachabilityTable::default_calibrated();
        let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach)
            .expect("bake synthetic navmesh");
        let snap = nav.debug_snapshot(1);
        assert!(!snap.polys.is_empty(), "must export baked navmesh polygons");

        let settings = NavMeshOverlaySettings {
            enabled: true,
            ..NavMeshOverlaySettings::default()
        };
        let mut tris = Vec::new();
        let mut lines = Vec::new();
        build_static_overlay_buffers(&snap, &settings, reach, None, &mut tris, &mut lines);
        assert!(!tris.is_empty(), "polygon triangles must be emitted");
        assert!(!lines.is_empty(), "outlines/grid/borders must be emitted");

        // Ceiling cut below floor (`y = -1.0`) must cull everything cleanly.
        let mut tris_cut = Vec::new();
        let mut lines_cut = Vec::new();
        build_static_overlay_buffers(&snap, &settings, reach, Some(-1.0), &mut tris_cut, &mut lines_cut);
        assert!(tris_cut.is_empty());
        assert!(lines_cut.is_empty());
    }

    #[test]
    fn wall_hop_shaft_renders_distinct_color_and_vertical_ladder_geometry() {
        let mut b = LandscapeGeometryBuilder::new();
        b.add_static_box([-6.0, -0.5, -5.0], [5.0, 0.0, 5.0]);
        b.add_static_box([4.0, 0.0, -5.0], [5.0, 14.0, 5.0]);
        b.add_static_box([4.0, 13.5, -5.0], [14.0, 14.0, 5.0]);
        let geom = b.build();
        let reach = ReachabilityTable::default_calibrated();
        let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach)
            .expect("bake walled shaft");
        let snap = nav.debug_snapshot(1);
        assert!(
            snap.links.iter().any(|l| l.kind == ParkourLinkKind::WallHopShaft),
            "walled +14 m shaft must emit WallHopShaft link for overlay rendering"
        );

        let settings = NavMeshOverlaySettings {
            enabled: true,
            show_polys: false,
            show_tile_grid: false,
            show_borders: false,
            show_links: true,
            ..NavMeshOverlaySettings::default()
        };
        let mut tris = Vec::new();
        let mut lines = Vec::new();
        build_static_overlay_buffers(&snap, &settings, reach, None, &mut tris, &mut lines);
        assert!(!lines.is_empty(), "WallHopShaft must emit line vertices");

        // Every vertex has 7 floats: [x, y, z, r, g, b, a]. Verify bright coral-orange WallHopShaft color is present.
        let has_shaft_color = lines.chunks_exact(7).any(|v| {
            (v[3] - 1.00).abs() < 0.02 && (v[4] - 0.38).abs() < 0.02 && (v[5] - 0.22).abs() < 0.02
        });
        assert!(has_shaft_color, "expected distinct coral-orange color for WallHopShaft links");
    }
}

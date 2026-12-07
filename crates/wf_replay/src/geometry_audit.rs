//! Headless offline 3D geometry auditing and raycasting over `WFS3` `SceneDump` archives.
//!
//! Shared DTO contract populated by the `WFS3` auditor and consumed by `wf-dev replay audit`,
//! `wf-dev replay raycast`, and the deterministic 3D root-cause classifier.

use crate::dev_proto::RouteWallClip;
use crate::geometry::{DynamicObstacle, DynamicObstacleKind, DynamicShape, Geometry};
use crate::replay::{
    analyze_frames, load_frames_only, nearest_point_on_route, world_file_name, DecisionFrame,
    InteractiveBarrier, ReplayHotspot, ReplayMeta, RouteSnapshot,
};
use crate::scene::SceneDump;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use wf_spatial::level_render::{analyze_path_clearance, ClearanceClass};

const CHEST_Y_OFFSET: f32 = 0.9;
const MAX_TRAIL_SAMPLES: usize = 600;
const CLEARANCE_PROBE_MAX_M: f32 = 5.0;
const HOTSPOT_STATIC_MAX_M: f32 = 10.0;
const HOTSPOT_BARRIER_MAX_M: f32 = 6.0;
const CEILING_RAY_TOP_M: f32 = 8.0;
const CEILING_RAY_FLOOR_EPS_M: f32 = 0.1;

/// Counts of path or trail vertices classified by `Wall Clearance` (`<0.45m`, `<0.75m`, `>=0.75m`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClearanceCounts {
    pub clip_count: usize,
    pub tight_count: usize,
    pub clear_count: usize,
    pub min_clearance_m: Option<f32>,
    pub avg_clearance_m: Option<f32>,
}

/// Offline 3D geometry audit for a single recorded route snapshot.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RouteGeometryAudit {
    pub route_version: u32,
    pub world_version: u32,
    pub checked_segments: usize,
    pub wall_clips: Vec<RouteWallClip>,
    pub clearance: ClearanceCounts,
}

/// Per-`Stall Hotspot` 3D geometry context derived from `WFS3` static & dynamic colliders.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotspotGeometryContext {
    pub hotspot_idx: usize,
    pub pos: [f32; 3],
    pub nearest_static_m: Option<f32>,
    pub ceiling_clearance_m: Option<f32>,
    pub nearest_dynamic_m: Option<f32>,
    pub nearest_dynamic_kind: Option<String>,
    pub active_barrier_kind: Option<String>,
    pub route_deviation_m: Option<f32>,
    pub wall_clips_in_window: usize,
}

/// Complete headless `WFS3` 3D geometry audit for a `Run Replay`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeometryAuditReport {
    pub available: bool,
    pub worlds_loaded: usize,
    pub routes_audited: usize,
    pub total_wall_clips: usize,
    pub route_clearance: ClearanceCounts,
    pub trail_clearance: ClearanceCounts,
    pub avg_path_deviation_m: Option<f32>,
    pub max_path_deviation_m: Option<f32>,
    pub route_audits: Vec<RouteGeometryAudit>,
    pub hotspot_contexts: Vec<HotspotGeometryContext>,
}

/// Result of an offline 3D PhysX raycast against a recorded `WFS3` scene.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OfflineRaycastResult {
    pub world_version: u32,
    pub layer: String,
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub hit: bool,
    pub t: Option<f32>,
    pub dist_m: f32,
    pub hit_pos: Option<[f32; 3]>,
}

struct LoadedWorld {
    collision: Option<Geometry>,
    dynamic_obstacles: Vec<DynamicObstacle>,
    interactive_barriers: Vec<InteractiveBarrier>,
}

#[derive(Default)]
struct ClearanceAcc {
    clip_count: usize,
    tight_count: usize,
    clear_count: usize,
    min_c: f32,
    sum_c: f32,
    n_pts: usize,
}

impl ClearanceAcc {
    fn new() -> Self {
        Self {
            min_c: f32::MAX,
            ..Default::default()
        }
    }

    fn accumulate(
        &mut self,
        pts: &[[f32; 3]],
        coll: Option<&Geometry>,
        dynamics: &[DynamicObstacle],
    ) {
        if pts.len() >= 2 {
            for cls in analyze_path_clearance(pts, coll, dynamics) {
                match cls {
                    ClearanceClass::Clip => self.clip_count += 1,
                    ClearanceClass::Tight => self.tight_count += 1,
                    ClearanceClass::Clear => self.clear_count += 1,
                }
            }
        }
        if coll.is_none() && dynamics.is_empty() {
            return;
        }
        for &p in pts {
            let sample = [p[0], p[1] + CHEST_Y_OFFSET, p[2]];
            let mut c = coll.map_or(CLEARANCE_PROBE_MAX_M, |g| {
                g.point_distance(sample, CLEARANCE_PROBE_MAX_M)
            });
            for d in dynamics {
                c = c.min(pt_dynamic_dist(sample, d));
            }
            self.min_c = self.min_c.min(c);
            self.sum_c += c;
            self.n_pts += 1;
        }
    }

    fn merge(&mut self, other: &ClearanceAcc) {
        self.clip_count += other.clip_count;
        self.tight_count += other.tight_count;
        self.clear_count += other.clear_count;
        if other.n_pts > 0 {
            self.min_c = self.min_c.min(other.min_c);
            self.sum_c += other.sum_c;
            self.n_pts += other.n_pts;
        }
    }

    fn finish(&self) -> ClearanceCounts {
        ClearanceCounts {
            clip_count: self.clip_count,
            tight_count: self.tight_count,
            clear_count: self.clear_count,
            min_clearance_m: (self.n_pts > 0).then_some(self.min_c),
            avg_clearance_m: (self.n_pts > 0).then_some(self.sum_c / self.n_pts as f32),
        }
    }
}

#[inline]
fn d3(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

#[inline]
fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn pt_aabb_dist(p: [f32; 3], lo: [f32; 3], hi: [f32; 3]) -> f32 {
    let mut d2 = 0.0f32;
    for k in 0..3 {
        let d = (lo[k] - p[k]).max(0.0).max(p[k] - hi[k]);
        d2 += d * d;
    }
    d2.sqrt()
}

fn pt_dynamic_dist(p: [f32; 3], d: &DynamicObstacle) -> f32 {
    match (d.pose, &d.shape) {
        (Some(pose), Some(DynamicShape::Box(h))) => {
            let lp = pose.inverse_apply(p);
            pt_aabb_dist(lp, [-h[0], -h[1], -h[2]], *h)
        }
        (Some(pose), Some(DynamicShape::Sphere(r))) => {
            let lp = pose.inverse_apply(p);
            ((lp[0] * lp[0] + lp[1] * lp[1] + lp[2] * lp[2]).sqrt() - r).max(0.0)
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

fn seg_aabb_hit(a: [f32; 3], b: [f32; 3], lo: [f32; 3], hi: [f32; 3]) -> Option<f32> {
    let mut tmin = 0.0f32;
    let mut tmax = 1.0f32;
    for k in 0..3 {
        let d = b[k] - a[k];
        if d.abs() < 1e-8 {
            if a[k] < lo[k] || a[k] > hi[k] {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t0 = (lo[k] - a[k]) * inv;
            let mut t1 = (hi[k] - a[k]) * inv;
            if t0 > t1 {
                std::mem::swap(&mut t0, &mut t1);
            }
            tmin = tmin.max(t0);
            tmax = tmax.min(t1);
            if tmin > tmax {
                return None;
            }
        }
    }
    Some(tmin)
}

fn load_worlds(dir: &Path) -> Vec<LoadedWorld> {
    let mut worlds = Vec::new();
    for ver in 0..256u32 {
        let wp = dir.join(world_file_name(ver));
        if !wp.exists() {
            break;
        }
        let Ok(dump) = SceneDump::load(&wp) else {
            break;
        };
        worlds.push(LoadedWorld {
            collision: dump.collision.map(Geometry::from_snap_simulation),
            dynamic_obstacles: dump.dynamic_obstacles,
            interactive_barriers: dump.interactive_barriers,
        });
    }
    worlds
}

fn resolve_world(worlds: &[LoadedWorld], world_version: u32) -> &LoadedWorld {
    worlds
        .get(world_version as usize)
        .unwrap_or(&worlds[0])
}

/// Runs a headless 3D geometry audit over `WFS3` scenes in `dir` against recorded `frames`, `routes`, and `hotspots`.
pub fn audit_replay_geometry(
    dir: &Path,
    frames: &[DecisionFrame],
    routes: &[RouteSnapshot],
    hotspots: &[ReplayHotspot],
) -> GeometryAuditReport {
    let worlds = load_worlds(dir);
    if worlds.is_empty() {
        return GeometryAuditReport {
            available: false,
            ..Default::default()
        };
    }

    // Map route_version -> first matching frame index so each route binds to its world_version and dynamic obstacles.
    let mut route_frame_map: HashMap<u32, usize> = HashMap::new();
    for (idx, f) in frames.iter().enumerate() {
        route_frame_map.entry(f.route_version).or_insert(idx);
    }

    let mut route_audits = Vec::with_capacity(routes.len());
    let mut total_route_clearance = ClearanceAcc::new();
    let mut total_wall_clips = 0usize;

    for (idx, route) in routes.iter().enumerate() {
        let route_ver = if route.version != 0 || idx == 0 {
            route.version
        } else {
            idx as u32
        };
        let rep_frame = route_frame_map
            .get(&route_ver)
            .or_else(|| route_frame_map.get(&(idx as u32)))
            .and_then(|&fi| frames.get(fi));
        let world_ver = rep_frame.map_or(0, |f| f.world_version);
        let world = resolve_world(&worlds, world_ver);
        let coll = world.collision.as_ref();
        let dynamics = rep_frame
            .filter(|f| !f.dynamic_obstacles.is_empty())
            .map_or(world.dynamic_obstacles.as_slice(), |f| {
                f.dynamic_obstacles.as_slice()
            });
        // Align with `IndoorNavMesh` / `TacticalSkillExecutor`: DoorLeaf opens on approach and PopUpBarrier is vaulted.
        let solid_dyn: Vec<&DynamicObstacle> = dynamics
            .iter()
            .filter(|d| {
                !matches!(
                    d.kind,
                    DynamicObstacleKind::DoorLeaf | DynamicObstacleKind::PopUpBarrier
                )
            })
            .collect();

        let mut checked_segments = 0usize;
        let mut wall_clips = Vec::new();
        if coll.is_some() || !solid_dyn.is_empty() {
            for (seg_idx, w) in route.pts.windows(2).enumerate() {
                // Skip parkour climb/drop segments (`jumps[seg_idx] == true`), matching `audit_corridor_clips`.
                if route.jumps.get(seg_idx).copied().unwrap_or(false) {
                    continue;
                }
                checked_segments += 1;
                let a = [w[0][0], w[0][1] + CHEST_Y_OFFSET, w[0][2]];
                let b = [w[1][0], w[1][1] + CHEST_Y_OFFSET, w[1][2]];
                let mut best_t = coll
                    .and_then(|g| g.raycast(a, b))
                    .filter(|&t| t > 0.02 && t < 0.98);
                for d in &solid_dyn {
                    if let Some(t) =
                        seg_aabb_hit(a, b, d.lo, d.hi).filter(|&t| t > 0.02 && t < 0.98)
                    {
                        best_t = Some(best_t.map_or(t, |cur| cur.min(t)));
                    }
                }
                if let Some(t) = best_t {
                    wall_clips.push(RouteWallClip {
                        seg_idx,
                        from: w[0],
                        to: w[1],
                        hit_t: t,
                        hit_pos: lerp3(a, b, t),
                    });
                }
            }
        }

        let mut r_acc = ClearanceAcc::new();
        r_acc.accumulate(&route.pts, coll, dynamics);
        total_route_clearance.merge(&r_acc);
        total_wall_clips += wall_clips.len();

        route_audits.push(RouteGeometryAudit {
            route_version: route_ver,
            world_version: world_ver,
            checked_segments,
            wall_clips,
            clearance: r_acc.finish(),
        });
    }

    // Audit subsampled player trail for Wall Clearance and 3D path deviation.
    let stride = (frames.len() / MAX_TRAIL_SAMPLES).max(1);
    let sampled: Vec<&DecisionFrame> = frames.iter().step_by(stride).collect();
    let mut trail_acc = ClearanceAcc::new();
    let mut run_start = 0usize;
    while run_start < sampled.len() {
        let wv = sampled[run_start].world_version;
        let mut run_end = run_start + 1;
        while run_end < sampled.len() && sampled[run_end].world_version == wv {
            run_end += 1;
        }
        let world = resolve_world(&worlds, wv);
        let pts: Vec<[f32; 3]> = sampled[run_start..run_end]
            .iter()
            .map(|f| f.player)
            .collect();
        trail_acc.accumulate(&pts, world.collision.as_ref(), &world.dynamic_obstacles);
        run_start = run_end;
    }

    let mut dev_sum = 0.0f32;
    let mut dev_max = 0.0f32;
    let mut dev_count = 0usize;
    for f in &sampled {
        if let Some(route) = routes.get(f.route_version as usize).or_else(|| routes.last()) {
            if let Some((nearest, _)) = nearest_point_on_route(f.player, route) {
                let dev = d3(f.player, nearest);
                dev_sum += dev;
                dev_max = dev_max.max(dev);
                dev_count += 1;
            }
        }
    }

    // Index wall clip counts by route_version for O(1) hotspot lookup.
    let clips_by_route: HashMap<u32, usize> = route_audits
        .iter()
        .map(|ra| (ra.route_version, ra.wall_clips.len()))
        .collect();

    let mut hotspot_contexts = Vec::with_capacity(hotspots.len());
    for h in hotspots {
        let t0_ms = (h.t_start_s.max(0.0) * 1000.0).floor() as u32;
        let t1_ms = (h.t_end_s.max(0.0) * 1000.0).ceil() as u32;
        let win_frames: Vec<&DecisionFrame> = frames
            .iter()
            .filter(|f| f.t_ms >= t0_ms && f.t_ms <= t1_ms)
            .collect();
        let mid_frame = win_frames.get(win_frames.len() / 2).copied().or_else(|| {
            frames
                .iter()
                .min_by(|a, b| d3(a.player, h.pos).total_cmp(&d3(b.player, h.pos)))
        });

        let world_ver = mid_frame.map_or(0, |f| f.world_version);
        let world = resolve_world(&worlds, world_ver);
        let chest = [h.pos[0], h.pos[1] + CHEST_Y_OFFSET, h.pos[2]];

        let nearest_static_m = world
            .collision
            .as_ref()
            .map(|g| g.point_distance(chest, HOTSPOT_STATIC_MAX_M));

        // Offset start slightly above feet so floor triangles at y == pos.y do not register as t=0 ceiling hits.
        let ceil_start = [h.pos[0], h.pos[1] + CEILING_RAY_FLOOR_EPS_M, h.pos[2]];
        let ceil_end = [h.pos[0], h.pos[1] + CEILING_RAY_TOP_M, h.pos[2]];
        let ceil_span = CEILING_RAY_TOP_M - CEILING_RAY_FLOOR_EPS_M;
        let ceiling_clearance_m = world
            .collision
            .as_ref()
            .and_then(|g| g.raycast(ceil_start, ceil_end))
            .map(|t| CEILING_RAY_FLOOR_EPS_M + t * ceil_span);

        let dynamics = mid_frame
            .filter(|f| !f.dynamic_obstacles.is_empty())
            .map_or(world.dynamic_obstacles.as_slice(), |f| {
                f.dynamic_obstacles.as_slice()
            });
        let (nearest_dynamic_m, nearest_dynamic_kind) = dynamics
            .iter()
            .map(|d| (pt_dynamic_dist(chest, d), format!("{:?}", d.kind)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or((None, None), |(dist, kind)| (Some(dist), Some(kind)));

        let active_barrier_kind = win_frames
            .iter()
            .find_map(|f| f.active_barrier.map(|b| format!("{:?}", b.kind)))
            .or_else(|| {
                world
                    .interactive_barriers
                    .iter()
                    .map(|b| (d3(h.pos, b.pos), format!("{:?}", b.kind)))
                    .filter(|(dist, _)| *dist <= HOTSPOT_BARRIER_MAX_M)
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, kind)| kind)
            });

        let route_deviation_m = mid_frame
            .and_then(|f| routes.get(f.route_version as usize).or_else(|| routes.last()))
            .or_else(|| routes.last())
            .and_then(|route| nearest_point_on_route(h.pos, route))
            .map(|(nearest, _)| d3(h.pos, nearest));

        let mut active_routes: HashSet<u32> = HashSet::new();
        for f in &win_frames {
            active_routes.insert(f.route_version);
        }
        if active_routes.is_empty() {
            if let Some(f) = mid_frame {
                active_routes.insert(f.route_version);
            }
        }
        let wall_clips_in_window: usize = active_routes
            .iter()
            .filter_map(|rv| clips_by_route.get(rv))
            .sum();

        hotspot_contexts.push(HotspotGeometryContext {
            hotspot_idx: h.idx,
            pos: h.pos,
            nearest_static_m,
            ceiling_clearance_m,
            nearest_dynamic_m,
            nearest_dynamic_kind,
            active_barrier_kind,
            route_deviation_m,
            wall_clips_in_window,
        });
    }

    GeometryAuditReport {
        available: true,
        worlds_loaded: worlds.len(),
        routes_audited: route_audits.len(),
        total_wall_clips,
        route_clearance: total_route_clearance.finish(),
        trail_clearance: trail_acc.finish(),
        avg_path_deviation_m: (dev_count > 0).then_some(dev_sum / dev_count as f32),
        max_path_deviation_m: (dev_count > 0).then_some(dev_max),
        route_audits,
        hotspot_contexts,
    }
}

/// Convenience loader: reads `WFR1` frames/routes, detects `Stall Hotspot`s, and runs `audit_replay_geometry`.
pub fn audit_replay_dir(dir: &Path) -> Result<(ReplayMeta, GeometryAuditReport), String> {
    let (meta, frames, routes) = load_frames_only(dir)?;
    let summary = analyze_frames(&frames, &routes);
    let report = audit_replay_geometry(dir, &frames, &routes, &summary.hotspots);
    Ok((meta, report))
}

/// Executes an offline 3D PhysX raycast against a recorded `WFS3` world file (`layer = "collision" | "view"`).
pub fn raycast_replay(
    dir: &Path,
    world_version: u32,
    from: [f32; 3],
    to: [f32; 3],
    layer: &str,
) -> Result<OfflineRaycastResult, String> {
    let layer_norm = layer.to_ascii_lowercase();
    if layer_norm != "collision" && layer_norm != "view" {
        return Err(format!(
            "unsupported raycast layer '{layer}' (expected 'collision' or 'view')"
        ));
    }
    let path = dir.join(world_file_name(world_version));
    if !path.exists() {
        return Err(format!("WFS3 scene not found: {}", path.display()));
    }
    let dump = SceneDump::load(&path)?;
    let geom = match layer_norm.as_str() {
        "collision" => dump.collision.map(Geometry::from_snap_simulation),
        "view" => dump.view.map(Geometry::from_snap),
        _ => unreachable!(),
    }
    .ok_or_else(|| format!("layer '{layer_norm}' is missing in {}", path.display()))?;

    let seg_len = d3(from, to);
    if let Some(t) = geom.raycast(from, to) {
        Ok(OfflineRaycastResult {
            world_version,
            layer: layer_norm,
            from,
            to,
            hit: true,
            t: Some(t),
            dist_m: seg_len * t,
            hit_pos: Some(lerp3(from, to, t)),
        })
    } else {
        Ok(OfflineRaycastResult {
            world_version,
            layer: layer_norm,
            from,
            to,
            hit: false,
            t: None,
            dist_m: seg_len,
            hit_pos: None,
        })
    }
}

/// Offline `IndoorNavMesh` diagnostics against a recorded `WFS3` collision scene.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OfflinePlanResult {
    pub world_version: u32,
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub found: bool,
    pub reached_goal: bool,
    pub partial: bool,
    pub expanded_nodes: usize,
    pub compute_us: u64,
    pub pts: Vec<[f32; 3]>,
}

/// Runs `wf_spatial::navmesh::plan_indoor_corridor` offline against a recorded `WFS3` world file.
pub fn plan_replay(
    dir: &Path,
    world_version: u32,
    from: [f32; 3],
    to: [f32; 3],
    _max_up_m: Option<f32>,
    _max_expansions: Option<usize>,
) -> Result<OfflinePlanResult, String> {
    let path = dir.join(world_file_name(world_version));
    if !path.exists() {
        return Err(format!("WFS3 scene not found: {}", path.display()));
    }
    let dump = SceneDump::load(&path)?;
    let geom = dump
        .collision
        .map(Geometry::from_snap_simulation)
        .ok_or_else(|| format!("collision layer is missing in {}", path.display()))?;
    let reach = wf_spatial::reachability::ReachabilityTable::default_calibrated();
    let nav = wf_spatial::navmesh::IndoorNavMesh::bake_all(
        &geom,
        wf_spatial::navmesh::NavMeshBakeConfig::default(),
        reach,
    );
    let p = nav.as_ref().and_then(|n| {
        wf_spatial::navmesh::plan_indoor_corridor(&wf_spatial::navmesh::IndoorCorridorQuery {
            geom: &geom,
            navmesh: Some(n),
            start: from,
            goal: to,
            dynamics: &[],
            pits: &[],
            reach,
            allow_flight_los: false,
        })
    });
    match p {
        Some(path) => Ok(OfflinePlanResult {
            world_version,
            from,
            to,
            found: true,
            reached_goal: path.reached_goal,
            partial: path.partial,
            expanded_nodes: path.expanded_nodes,
            compute_us: path.compute_us,
            pts: path.pts,
        }),
        None => Ok(OfflinePlanResult {
            world_version,
            from,
            to,
            found: false,
            reached_goal: false,
            partial: true,
            expanded_nodes: 0,
            compute_us: 0,
            pts: Vec::new(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Iso;
    use crate::replay::ReplayWriter;
    use wf_spatial::telemetry::InteractiveBarrierKind;
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "wf_geo_audit_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn box_tris(lo: [f32; 3], hi: [f32; 3]) -> Vec<[[f32; 3]; 3]> {
        let [x0, y0, z0] = lo;
        let [x1, y1, z1] = hi;
        vec![
            [[x0, y0, z0], [x0, y1, z0], [x1, y1, z0]],
            [[x0, y0, z0], [x1, y1, z0], [x1, y0, z0]],
            [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1]],
            [[x0, y0, z1], [x1, y1, z1], [x0, y1, z1]],
            [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1]],
            [[x0, y0, z0], [x1, y0, z1], [x0, y0, z1]],
            [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1]],
            [[x0, y1, z0], [x1, y1, z1], [x1, y1, z0]],
            [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1]],
            [[x0, y0, z0], [x0, y1, z1], [x0, y1, z0]],
            [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1]],
            [[x1, y0, z0], [x1, y1, z1], [x1, y0, z1]],
        ]
    }

    fn export_sim_snap(coll: &Geometry) -> crate::geometry::GeometrySnap {
        let mut val = serde_json::to_value(coll.export_snap()).unwrap();
        if let Some(shapes) = val.get_mut("shapes").and_then(|v| v.as_array_mut()) {
            for s in shapes {
                if let Some(info) = s.get_mut("info").and_then(|v| v.as_object_mut()) {
                    info.insert("flags".into(), serde_json::json!(3));
                }
            }
        }
        serde_json::from_value(val).unwrap()
    }

    fn make_scene_dump(coll: Geometry, view: Option<Geometry>, dynamics: Vec<DynamicObstacle>) -> SceneDump {
        SceneDump {
            name: "audit_test_world".into(),
            sector_id: Some("sec_0_0".into()),
            incident_kind: None,
            ts_ms: 1000,
            player: [0.0, 0.0, 0.0],
            matrix: [0.0; 16],
            phase: "capture".into(),
            collision: Some(export_sim_snap(&coll)),
            view: view.map(|g| g.export_snap()),
            visual: None,
            route_pts: vec![],
            route_jumps: vec![],
            stop: None,
            trace_samples: vec![],
            dynamic_obstacles: dynamics,
            interactive_barriers: vec![InteractiveBarrier {
                pos: [4.5, 0.0, 0.0],
                kind: InteractiveBarrierKind::ConsoleX,
            }],
        }
    }

    #[test]
    fn audit_detects_wall_clip_clear_route_dynamic_obstacle_and_hotspot_context() {
        let root = temp_dir("full");
        let mut writer = ReplayWriter::create(&root, "run_geo_1", "hepit", "Volt").unwrap();

        // Static world: floor at y in [-0.2, 0.0], ceiling at y in [3.5, 3.8],
        // and a solid wall across x in [5.0, 5.4], y in [0.0, 3.5], z in [-2.0, 2.0].
        let mut tris = Vec::new();
        tris.extend(box_tris([-5.0, -0.2, -10.0], [15.0, 0.0, 15.0]));
        tris.extend(box_tris([-5.0, 3.5, -10.0], [15.0, 3.8, 15.0]));
        tris.extend(box_tris([5.0, 0.0, -2.0], [5.4, 3.5, 2.0]));
        let coll = Geometry::from_tris(tris);
        let view = Geometry::from_tris(box_tris([2.0, 0.0, -1.0], [2.2, 3.0, 1.0]));

        let dyn_obs = DynamicObstacle {
            lo: [4.0, 0.0, -0.5],
            hi: [4.4, 1.8, 0.5],
            kind: DynamicObstacleKind::PopUpBarrier,
            pose: Some(Iso {
                q: [0.0, 0.0, 0.0, 1.0],
                p: [4.2, 0.9, 0.0],
            }),
            shape: Some(DynamicShape::Box([0.2, 0.9, 0.5])),
        };
        let scene = make_scene_dump(coll, Some(view), vec![dyn_obs.clone()]);
        writer.write_world(&scene).unwrap();

        // Route 0: clips right through the wall at x = 5.0 (z = 0).
        writer
            .push_route(RouteSnapshot {
                generation: 1,
                mode: "hud_local_3d".into(),
                pts: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
                jumps: vec![false, false],
                stop: Some([10.0, 0.0, 0.0]),
                ..Default::default()
            })
            .unwrap();
        // Route 1: completely clear corridor at z = 6.0 (far from wall & dynamic obstacle).
        writer
            .push_route(RouteSnapshot {
                generation: 2,
                mode: "hud_local_3d".into(),
                pts: vec![[0.0, 0.0, 6.0], [10.0, 0.0, 6.0]],
                jumps: vec![false, false],
                stop: Some([10.0, 0.0, 6.0]),
                ..Default::default()
            })
            .unwrap();

        // Stall frames (4.0 s) at pos=(4.6, 0.0, 0.0) on route 0 -> triggers a Stall Hotspot right next to wall & barrier.
        for i in 0..41u32 {
            writer
                .push_frame(DecisionFrame {
                    t_ms: i * 100,
                    world_version: 0,
                    route_version: 0,
                    player: [4.6, 0.0, 0.0],
                    speed: 0.2,
                    grounded: true,
                    action: "Sprint".into(),
                    phase: "capture".into(),
                    sector_id: "sec_0_0".into(),
                    close_block: true,
                    dynamic_obstacles: vec![dyn_obs.clone()],
                    ..Default::default()
                })
                .unwrap();
        }
        // Clean frames on route 1.
        for i in 0..10u32 {
            writer
                .push_frame(DecisionFrame {
                    t_ms: 4200 + i * 100,
                    world_version: 0,
                    route_version: 1,
                    player: [i as f32, 0.0, 6.5],
                    speed: 12.0,
                    grounded: true,
                    action: "Sprint".into(),
                    phase: "capture".into(),
                    sector_id: "sec_0_0".into(),
                    ..Default::default()
                })
                .unwrap();
        }
        let run_dir = writer.dir().to_path_buf();
        writer.finish("mission_complete").unwrap();

        let (meta, report) = audit_replay_dir(&run_dir).unwrap();
        assert_eq!(meta.id, "run_geo_1");
        assert!(report.available);
        assert_eq!(report.worlds_loaded, 1);
        assert_eq!(report.routes_audited, 2);
        assert_eq!(report.total_wall_clips, 1, "only route 0 clips");
        assert_eq!(report.route_audits[0].wall_clips.len(), 1);
        assert!(report.route_audits[1].wall_clips.is_empty());
        assert!(report.route_clearance.clear_count >= 1);
        assert!(report.route_clearance.min_clearance_m.is_some());
        assert!(report.trail_clearance.min_clearance_m.is_some());
        assert!(report.avg_path_deviation_m.is_some());
        assert!(report.max_path_deviation_m.unwrap() >= 0.49);

        assert_eq!(report.hotspot_contexts.len(), 1);
        let hctx = &report.hotspot_contexts[0];
        assert_eq!(hctx.hotspot_idx, 1);
        // Wall at x=5.0, player chest at x=4.6 -> nearest_static_m ≈ 0.40 m.
        let ns = hctx.nearest_static_m.expect("nearest static");
        assert!((ns - 0.4).abs() < 0.05, "nearest_static_m={ns}");
        // Ceiling at y=3.5 above floor y=0.0 -> ceiling_clearance_m ≈ 3.5 m.
        let cc = hctx.ceiling_clearance_m.expect("ceiling clearance");
        assert!((cc - 3.5).abs() < 0.05, "ceiling_clearance_m={cc}");
        // Dynamic obstacle hi.x = 4.4, chest at 4.6 -> nearest_dynamic_m ≈ 0.2 m.
        let nd = hctx.nearest_dynamic_m.expect("nearest dynamic");
        assert!((nd - 0.2).abs() < 0.05, "nearest_dynamic_m={nd}");
        assert_eq!(hctx.nearest_dynamic_kind.as_deref(), Some("PopUpBarrier"));
        assert_eq!(hctx.active_barrier_kind.as_deref(), Some("ConsoleX"));
        assert_eq!(hctx.wall_clips_in_window, 1);

        // Offline raycast: collision hits wall at x = 5.0; view hits thin sight pane at x = 2.0.
        let rc_hit = raycast_replay(&run_dir, 0, [0.0, 1.0, 0.0], [10.0, 1.0, 0.0], "collision").unwrap();
        assert!(rc_hit.hit);
        assert!((rc_hit.t.unwrap() - 0.5).abs() < 1e-3);
        assert!((rc_hit.dist_m - 5.0).abs() < 1e-2);
        assert!((rc_hit.hit_pos.unwrap()[0] - 5.0).abs() < 1e-2);

        let rc_miss = raycast_replay(&run_dir, 0, [0.0, 1.0, 6.0], [10.0, 1.0, 6.0], "collision").unwrap();
        assert!(!rc_miss.hit);
        assert_eq!(rc_miss.t, None);
        assert!((rc_miss.dist_m - 10.0).abs() < 1e-2);

        let rc_view = raycast_replay(&run_dir, 0, [0.0, 1.0, 0.0], [10.0, 1.0, 0.0], "view").unwrap();
        assert!(rc_view.hit);
        assert!((rc_view.dist_m - 2.0).abs() < 1e-2);

        assert!(raycast_replay(&run_dir, 0, [0.0; 3], [1.0, 0.0, 0.0], "bogus").is_err());
        assert!(raycast_replay(&run_dir, 5, [0.0; 3], [1.0, 0.0, 0.0], "collision").is_err());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_wfs3_gracefully_returns_unavailable_report() {
        let root = temp_dir("missing_wfs3");
        let mut writer = ReplayWriter::create(&root, "run_no_world", "hepit", "Volt").unwrap();
        writer
            .push_frame(DecisionFrame {
                t_ms: 0,
                player: [0.0, 0.0, 0.0],
                speed: 10.0,
                ..Default::default()
            })
            .unwrap();
        let run_dir = writer.dir().to_path_buf();
        writer.finish("mission_complete").unwrap();

        let (meta, report) = audit_replay_dir(&run_dir).unwrap();
        assert_eq!(meta.id, "run_no_world");
        assert!(!report.available);
        assert_eq!(report.worlds_loaded, 0);
        assert_eq!(report.routes_audited, 0);
        assert!(report.route_audits.is_empty());
        assert!(report.hotspot_contexts.is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn audit_skips_popup_barrier_but_flags_tall_pillar() {
        let root = temp_dir("popup_vs_pillar");
        let mut writer = ReplayWriter::create(&root, "run_dyn_1", "ukko", "Volt").unwrap();

        let coll = Geometry::from_tris(box_tris([-5.0, -0.2, -5.0], [15.0, 0.0, 15.0]));
        let popup = DynamicObstacle {
            lo: [4.0, 0.0, -0.5],
            hi: [4.5, 1.5, 0.5],
            kind: DynamicObstacleKind::PopUpBarrier,
            pose: None,
            shape: None,
        };
        let pillar = DynamicObstacle {
            lo: [4.0, 0.0, 5.5],
            hi: [4.5, 3.5, 6.5],
            kind: DynamicObstacleKind::TallPillar,
            pose: None,
            shape: None,
        };
        let scene = make_scene_dump(coll, None, vec![popup.clone(), pillar.clone()]);
        writer.write_world(&scene).unwrap();

        // Route 0 crosses only the vaultable PopUpBarrier at z = 0.
        writer
            .push_route(RouteSnapshot {
                generation: 1,
                mode: "hud_local_3d".into(),
                pts: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
                jumps: vec![false],
                stop: Some([10.0, 0.0, 0.0]),
                ..Default::default()
            })
            .unwrap();
        // Route 1 crosses the solid TallPillar at z = 6.
        writer
            .push_route(RouteSnapshot {
                generation: 2,
                mode: "hud_local_3d".into(),
                pts: vec![[0.0, 0.0, 6.0], [10.0, 0.0, 6.0]],
                jumps: vec![false],
                stop: Some([10.0, 0.0, 6.0]),
                ..Default::default()
            })
            .unwrap();

        for (rv, z) in [(0u32, 0.0f32), (1u32, 6.0f32)] {
            writer
                .push_frame(DecisionFrame {
                    t_ms: rv * 100,
                    world_version: 0,
                    route_version: rv,
                    player: [1.0, 0.0, z],
                    speed: 10.0,
                    grounded: true,
                    dynamic_obstacles: vec![popup.clone(), pillar.clone()],
                    ..Default::default()
                })
                .unwrap();
        }
        let run_dir = writer.dir().to_path_buf();
        writer.finish("mission_complete").unwrap();

        let (_meta, report) = audit_replay_dir(&run_dir).unwrap();
        assert!(
            report.route_audits[0].wall_clips.is_empty(),
            "PopUpBarrier should not be flagged as a route wall_clip: {:?}",
            report.route_audits[0].wall_clips
        );
        assert_eq!(
            report.route_audits[1].wall_clips.len(),
            1,
            "TallPillar must still be flagged as a route wall_clip"
        );
        assert_eq!(report.total_wall_clips, 1);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn audit_skips_jump_segments_and_checks_walking_seg_zero() {
        let root = temp_dir("jump_skip");
        let mut writer = ReplayWriter::create(&root, "run_jump_1", "ukko", "Volt").unwrap();

        // Floor + balcony slab at x in [4.0, 10.0], y in [3.0, 3.4] + wall at x in [2.5, 3.0], y in [0.0, 3.2].
        let mut tris = Vec::new();
        tris.extend(box_tris([-2.0, -0.2, -4.0], [12.0, 0.0, 4.0]));
        tris.extend(box_tris([2.5, 0.0, -2.0], [3.0, 3.2, 2.0]));
        tris.extend(box_tris([4.0, 3.0, -2.0], [10.0, 3.4, 2.0]));
        let coll = Geometry::from_tris(tris);
        let scene = make_scene_dump(coll, None, vec![]);
        writer.write_world(&scene).unwrap();

        // Route 0: seg 0 is a parkour climb (`jumps[0] == true`) over the barrier/balcony lip;
        // seg 1 is a clear walking segment on top of the balcony.
        writer
            .push_route(RouteSnapshot {
                generation: 1,
                mode: "hud_local_3d".into(),
                pts: vec![[0.0, 0.0, 0.0], [5.0, 3.4, 0.0], [9.0, 3.4, 0.0]],
                jumps: vec![true, false],
                stop: Some([9.0, 3.4, 0.0]),
                ..Default::default()
            })
            .unwrap();
        // Route 1: same seg 0 marked as walking (`jumps[0] == false`) -> must flag seg_idx == 0.
        writer
            .push_route(RouteSnapshot {
                generation: 2,
                mode: "hud_local_3d".into(),
                pts: vec![[0.0, 0.0, 0.0], [5.0, 3.4, 0.0], [9.0, 3.4, 0.0]],
                jumps: vec![false, false],
                stop: Some([9.0, 3.4, 0.0]),
                ..Default::default()
            })
            .unwrap();

        for rv in [0u32, 1u32] {
            writer
                .push_frame(DecisionFrame {
                    t_ms: rv * 100,
                    world_version: 0,
                    route_version: rv,
                    player: [0.5, 0.0, 0.0],
                    speed: 10.0,
                    grounded: true,
                    ..Default::default()
                })
                .unwrap();
        }
        let run_dir = writer.dir().to_path_buf();
        writer.finish("mission_complete").unwrap();

        let (_meta, report) = audit_replay_dir(&run_dir).unwrap();
        assert_eq!(report.route_audits[0].checked_segments, 1);
        assert!(
            report.route_audits[0].wall_clips.is_empty(),
            "jump segment must be skipped: {:?}",
            report.route_audits[0].wall_clips
        );
        assert_eq!(report.route_audits[1].checked_segments, 2);
        assert_eq!(report.route_audits[1].wall_clips.len(), 1);
        assert_eq!(report.route_audits[1].wall_clips[0].seg_idx, 0);

        let _ = std::fs::remove_dir_all(&root);
    }
}

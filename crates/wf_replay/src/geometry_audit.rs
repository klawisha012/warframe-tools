//! Headless offline 3D geometry auditing and raycasting over `WFS3` `SceneDump` archives.
//!
//! Shared DTO contract populated by the `WFS3` auditor and consumed by `wf-dev replay audit`,
//! `wf-dev replay raycast`, and the deterministic 3D root-cause classifier.

use crate::dev_proto::RouteWallClip;
use serde::{Deserialize, Serialize};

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

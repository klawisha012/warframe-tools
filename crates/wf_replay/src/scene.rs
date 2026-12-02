//! Офлайн-дампы реальных 3D-сцен Warframe (PhysX + маршрут + траектория) для 3D-вьюпорта и регрессий.
//! Формат `WFS3`: компактный чистый 3D-бинарный файл (метаданные JSON + raw LE бинарные `GeometrySnap`).
#![allow(dead_code)]

use crate::dev_proto::TraceSample;
use crate::geometry::{DynamicObstacle, GeometrySnap};
use wf_spatial::telemetry::InteractiveBarrier;
use serde::{Deserialize, Serialize};
use std::path::Path;

const SCENE_MAGIC: &[u8; 4] = b"WFS3";

#[derive(Clone, Serialize, Deserialize)]
pub struct SceneDump {
    pub name: String,
    #[serde(default, alias = "tile_id")]
    pub sector_id: Option<String>,
    #[serde(default)]
    pub incident_kind: Option<String>,
    pub ts_ms: u64,
    pub player: [f32; 3],
    pub matrix: [f32; 16],
    pub phase: String,
    pub collision: Option<GeometrySnap>,
    pub view: Option<GeometrySnap>,
    #[serde(default)]
    pub visual: Option<GeometrySnap>,
    pub route_pts: Vec<[f32; 3]>,
    pub route_jumps: Vec<bool>,
    pub stop: Option<[f32; 3]>,
    #[serde(default)]
    pub trace_samples: Vec<TraceSample>,
    #[serde(default)]
    pub dynamic_obstacles: Vec<DynamicObstacle>,
    #[serde(default)]
    pub interactive_barriers: Vec<InteractiveBarrier>,
}

#[derive(Serialize)]
struct SceneMeta<'a> {
    name: &'a str,
    #[serde(default)]
    sector_id: Option<&'a str>,
    #[serde(default)]
    incident_kind: Option<&'a str>,
    ts_ms: u64,
    player: [f32; 3],
    matrix: [f32; 16],
    phase: &'a str,
    route_pts: &'a [[f32; 3]],
    route_jumps: &'a [bool],
    stop: Option<[f32; 3]>,
    trace_samples: &'a [TraceSample],
    #[serde(default)]
    dynamic_obstacles: &'a [DynamicObstacle],
    #[serde(default)]
    interactive_barriers: &'a [InteractiveBarrier],
}

#[derive(Deserialize)]
struct SceneMetaOwned {
    name: String,
    #[serde(default, alias = "tile_id")]
    sector_id: Option<String>,
    #[serde(default)]
    incident_kind: Option<String>,
    ts_ms: u64,
    player: [f32; 3],
    matrix: [f32; 16],
    phase: String,
    route_pts: Vec<[f32; 3]>,
    route_jumps: Vec<bool>,
    stop: Option<[f32; 3]>,
    #[serde(default)]
    trace_samples: Vec<TraceSample>,
    #[serde(default)]
    dynamic_obstacles: Vec<DynamicObstacle>,
    #[serde(default)]
    interactive_barriers: Vec<InteractiveBarrier>,
}

impl SceneDump {
    /// Сохраняет дамп в компактный чистый 3D-бинарный формат `WFS3` (`.wfs`).
    pub fn save(&self, path: &Path) -> Result<usize, String> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let meta = SceneMeta {
            name: &self.name,
            sector_id: self.sector_id.as_deref(),
            incident_kind: self.incident_kind.as_deref(),
            ts_ms: self.ts_ms,
            player: self.player,
            matrix: self.matrix,
            phase: &self.phase,
            route_pts: &self.route_pts,
            route_jumps: &self.route_jumps,
            stop: self.stop,
            trace_samples: &self.trace_samples,
            dynamic_obstacles: &self.dynamic_obstacles,
            interactive_barriers: &self.interactive_barriers,
        };
        let meta_bytes = serde_json::to_vec(&meta).map_err(|e| format!("serialize meta: {e}"))?;
        let coll_bytes = self.collision.as_ref().map(|g| g.to_bytes()).unwrap_or_default();
        let view_bytes = self.view.as_ref().map(|g| g.to_bytes()).unwrap_or_default();
        let vis_bytes = self.visual.as_ref().map(|g| g.to_bytes()).unwrap_or_default();

        let mut out = Vec::with_capacity(
            20 + meta_bytes.len() + coll_bytes.len() + view_bytes.len() + vis_bytes.len(),
        );
        out.extend_from_slice(SCENE_MAGIC);
        out.extend_from_slice(&(meta_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&meta_bytes);
        out.extend_from_slice(&(coll_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&coll_bytes);
        out.extend_from_slice(&(view_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&view_bytes);
        out.extend_from_slice(&(vis_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&vis_bytes);

        std::fs::write(path, &out).map_err(|e| format!("write {}: {e}", path.display()))?;
        Ok(out.len())
    }

    /// Загружает дамп строго в бинарном формате `WFS3`.
    pub fn load(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        if bytes.len() < 8 || &bytes[0..4] != SCENE_MAGIC {
            return Err(format!("invalid WFS3 magic in {}", path.display()));
        }
        let mut off = 4usize;
        let take_chunk = |o: &mut usize| -> Result<&[u8], String> {
            let len_sl = bytes.get(*o..*o + 4).ok_or("truncated length in WFS3")?;
            *o += 4;
            let len = u32::from_le_bytes(len_sl.try_into().unwrap()) as usize;
            let sl = bytes.get(*o..*o + len).ok_or("truncated payload in WFS3")?;
            *o += len;
            Ok(sl)
        };
        let meta_b = take_chunk(&mut off)?;
        let coll_b = take_chunk(&mut off)?;
        let view_b = take_chunk(&mut off)?;
        let vis_b = take_chunk(&mut off)?;
        let meta: SceneMetaOwned = serde_json::from_slice(meta_b).map_err(|e| format!("parse meta: {e}"))?;
        let collision = if coll_b.is_empty() {
            None
        } else {
            Some(GeometrySnap::from_bytes(coll_b).ok_or("parse binary collision failed")?)
        };
        let view = if view_b.is_empty() {
            None
        } else {
            Some(GeometrySnap::from_bytes(view_b).ok_or("parse binary view failed")?)
        };
        let visual = if vis_b.is_empty() {
            None
        } else {
            Some(GeometrySnap::from_bytes(vis_b).ok_or("parse binary visual failed")?)
        };
        Ok(SceneDump {
            name: meta.name,
            sector_id: meta.sector_id,
            incident_kind: meta.incident_kind,
            ts_ms: meta.ts_ms,
            player: meta.player,
            matrix: meta.matrix,
            phase: meta.phase,
            collision,
            view,
            visual,
            route_pts: meta.route_pts,
            route_jumps: meta.route_jumps,
            stop: meta.stop,
            trace_samples: meta.trace_samples,
            dynamic_obstacles: meta.dynamic_obstacles,
            interactive_barriers: meta.interactive_barriers,
        })
    }

    /// Обрезает конец маршрута до последней точки, где `keep` истинно (шаг 0.5 м), и ставит туда `stop`:
    /// цель сцены — выход из сохранённой комнаты, а не точка в соседнем тайле, которого нет в дампе.
    pub fn clip_route_end(&mut self, keep: impl Fn([f32; 3]) -> bool) {
        while self.route_pts.len() >= 2 {
            let n = self.route_pts.len();
            let (a, b) = (self.route_pts[n - 2], self.route_pts[n - 1]);
            let len = (b[0] - a[0]).hypot(b[2] - a[2]).hypot(b[1] - a[1]);
            let steps = (len / 0.5).ceil().max(1.0) as usize;
            let lerp = |k: f32| [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k];
            if let Some(p) = (0..=steps).rev().map(|i| lerp(i as f32 / steps as f32)).find(|p| keep(*p)) {
                self.route_pts[n - 1] = p;
                self.stop = Some(p);
                return;
            }
            self.route_pts.pop();
            self.route_jumps.truncate(self.route_pts.len() - 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{DynamicObstacleKind, DynamicShape, Geometry, Iso};

    #[test]
    fn binary_wfs3_scene_dump_roundtrips_3d_geometry_and_dynamic_primitives() {
        let coll_geom = Geometry::from_tris(vec![[[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 0.0, 10.0]]]);
        let vis_geom = Geometry::from_tris(vec![[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]]);
        let dyn_obs = DynamicObstacle {
            lo: [2.0, 0.0, 2.0],
            hi: [4.0, 2.0, 3.0],
            kind: DynamicObstacleKind::PopUpBarrier,
            pose: Some(Iso { q: [0.0, 0.0, 0.0, 1.0], p: [3.0, 1.0, 2.5] }),
            shape: Some(DynamicShape::Box([1.0, 1.0, 0.5])),
        };
        let dump = SceneDump {
            name: "test_sector".into(),
            sector_id: Some("sec_0_0".into()),
            incident_kind: Some("stuck".into()),
            ts_ms: 12345,
            player: [1.0, 0.0, 1.0],
            matrix: [0.0; 16],
            phase: "Эвакуация".into(),
            collision: Some(coll_geom.export_snap()),
            view: None,
            visual: Some(vis_geom.export_snap()),
            route_pts: vec![[1.0, 0.0, 1.0], [9.0, 0.0, 9.0]],
            route_jumps: vec![false],
            stop: Some([9.0, 0.0, 9.0]),
            trace_samples: vec![],
            dynamic_obstacles: vec![dyn_obs],
            interactive_barriers: vec![],
        };
        let path = std::env::temp_dir().join("wf_test_scene_roundtrip_wfs3.wfs");
        let nbytes = dump.save(&path).unwrap();
        assert!(nbytes > 20 && nbytes < 4096, "compact binary size: {nbytes}");
        let raw = std::fs::read(&path).unwrap();
        assert_eq!(&raw[0..4], b"WFS3");
        let loaded = SceneDump::load(&path).unwrap();
        assert_eq!(loaded.name, "test_sector");
        assert_eq!(loaded.sector_id.as_deref(), Some("sec_0_0"));
        assert_eq!(loaded.incident_kind.as_deref(), Some("stuck"));
        assert_eq!(Geometry::from_snap(loaded.collision.unwrap()).shape_count(), 1);
        assert!(loaded.visual.is_some(), "visual layer must roundtrip in WFS3");
        assert_eq!(Geometry::from_snap(loaded.visual.unwrap()).shape_count(), 1);
        assert_eq!(loaded.dynamic_obstacles.len(), 1);
        assert_eq!(loaded.dynamic_obstacles[0].shape, Some(DynamicShape::Box([1.0, 1.0, 0.5])));
        assert!(loaded.dynamic_obstacles[0].pose.is_some());
        let _ = std::fs::remove_file(&path);

        let mut clipped = dump;
        clipped.route_pts = vec![[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [20.0, 0.0, 0.0]];
        clipped.route_jumps = vec![false, false];
        clipped.clip_route_end(|p| p[0] <= 10.0);
        assert_eq!(clipped.route_pts.len(), 3);
        assert_eq!(clipped.stop, Some([10.0, 0.0, 0.0]));
        clipped.clip_route_end(|p| p[0] <= 2.0);
        assert_eq!((clipped.route_pts.len(), clipped.route_jumps.len()), (2, 1));
        assert_eq!(clipped.stop, Some([2.0, 0.0, 0.0]));
    }

    #[test]
    fn wfs3_loader_rejects_legacy_wfs2_json_and_garbage() {
        let dir = std::env::temp_dir();
        for (tag, payload) in [
            ("wfs2", b"WFS2\x02\x00\x00\x00{}".as_slice()),
            ("wfs1", b"WFS1\x02\x00\x00\x00{}".as_slice()),
            ("json", br#"{"name":"legacy","ts_ms":1}"#.as_slice()),
            ("garbage", b"NOPE12345678".as_slice()),
            ("short", b"WFS3".as_slice()),
        ] {
            let p = dir.join(format!("wf_test_reject_{tag}_{}.wfs", std::process::id()));
            std::fs::write(&p, payload).unwrap();
            let err = SceneDump::load(&p).err().expect("must reject non-WFS3 payload");
            assert!(err.contains("WFS3"), "unexpected error for {tag}: {err}");
            let _ = std::fs::remove_file(&p);
        }
    }
}

//! Офлайн-дампы реальных сцен Warframe (NavMesh + PhysX + маршрут + траектория) для 3D-симулятора и регрессий.
//! Формат `WFS1`: компактный гибридный бинарный файл (метаданные JSON + raw LE бинарные `NavSnap` и `GeometrySnap`),
//! в ~10–15× меньше и быстрее текстового JSON; для совместимости `load` также читает старые `.json` дампы.
#![allow(dead_code)]

use crate::dev_proto::TraceSample;
use crate::geometry::{DynamicObstacle, GeometrySnap};
use crate::nav::NavSnap;
use crate::walk_core::InteractiveBarrier;
use serde::{Deserialize, Serialize};
use std::path::Path;

const SCENE_MAGIC: &[u8; 4] = b"WFS1";

#[derive(Clone, Serialize, Deserialize)]
pub struct SceneDump {
    pub name: String,
    #[serde(default)]
    pub tile_id: Option<String>,
    #[serde(default)]
    pub incident_kind: Option<String>,
    pub ts_ms: u64,
    pub player: [f32; 3],
    pub matrix: [f32; 16],
    pub phase: String,
    pub nav: NavSnap,
    pub collision: Option<GeometrySnap>,
    pub view: Option<GeometrySnap>,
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
    tile_id: Option<&'a str>,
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
    #[serde(default)]
    tile_id: Option<String>,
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
    /// Сохраняет дамп в компактный бинарный формат `WFS1` (`.wfscene`).
    pub fn save(&self, path: &Path) -> Result<usize, String> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let meta = SceneMeta {
            name: &self.name,
            tile_id: self.tile_id.as_deref(),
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
        let nav_bytes = self.nav.to_bytes();
        let coll_bytes = self.collision.as_ref().map(|g| g.to_bytes()).unwrap_or_default();
        let view_bytes = self.view.as_ref().map(|g| g.to_bytes()).unwrap_or_default();

        let mut out = Vec::with_capacity(20 + meta_bytes.len() + nav_bytes.len() + coll_bytes.len() + view_bytes.len());
        out.extend_from_slice(SCENE_MAGIC);
        out.extend_from_slice(&(meta_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&meta_bytes);
        out.extend_from_slice(&(nav_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&nav_bytes);
        out.extend_from_slice(&(coll_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&coll_bytes);
        out.extend_from_slice(&(view_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&view_bytes);

        std::fs::write(path, &out).map_err(|e| format!("write {}: {e}", path.display()))?;
        Ok(out.len())
    }

    /// Загружает дамп (поддерживает и компактный бинарный `WFS1`, и старый JSON).
    pub fn load(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        if bytes.len() >= 8 && &bytes[0..4] == SCENE_MAGIC {
            let mut off = 4usize;
            let take_chunk = |o: &mut usize| -> Result<&[u8], String> {
                let len_sl = bytes.get(*o..*o + 4).ok_or("truncated length in WFS1")?;
                *o += 4;
                let len = u32::from_le_bytes(len_sl.try_into().unwrap()) as usize;
                let sl = bytes.get(*o..*o + len).ok_or("truncated payload in WFS1")?;
                *o += len;
                Ok(sl)
            };
            let meta_b = take_chunk(&mut off)?;
            let nav_b = take_chunk(&mut off)?;
            let coll_b = take_chunk(&mut off)?;
            let view_b = take_chunk(&mut off)?;
            let meta: SceneMetaOwned = serde_json::from_slice(meta_b).map_err(|e| format!("parse meta: {e}"))?;
            let nav = NavSnap::from_bytes(nav_b).ok_or("parse binary NavSnap failed")?;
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
            return Ok(SceneDump {
                name: meta.name,
                tile_id: meta.tile_id,
                incident_kind: meta.incident_kind,
                ts_ms: meta.ts_ms,
                player: meta.player,
                matrix: meta.matrix,
                phase: meta.phase,
                nav,
                collision,
                view,
                route_pts: meta.route_pts,
                route_jumps: meta.route_jumps,
                stop: meta.stop,
                trace_samples: meta.trace_samples,
                dynamic_obstacles: meta.dynamic_obstacles,
                interactive_barriers: meta.interactive_barriers,
            });
        }
        serde_json::from_slice(&bytes).map_err(|e| format!("parse {}: {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nav::{Nav, RawMesh};

    #[test]
    fn binary_wfs1_scene_dump_roundtrips_compactly() {
        let nav = Nav::build(&[RawMesh {
            verts: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 0.0, 10.0], [0.0, 0.0, 10.0]],
            edges: vec![[0, 1, 0, 0xFFFF], [1, 2, 0, 0xFFFF], [2, 0, 0, 1], [2, 3, 1, 0xFFFF], [3, 0, 1, 0xFFFF]],
        }]);
        let dump = SceneDump {
            name: "test_tile".into(),
            tile_id: Some("0123456789abcdef".into()),
            incident_kind: Some("stuck".into()),
            ts_ms: 12345,
            player: [1.0, 0.0, 1.0],
            matrix: [0.0; 16],
            phase: "Эвакуация".into(),
            nav: nav.export_snap_box([-1.0, -2.0, -1.0], [11.0, 4.0, 11.0]),
            collision: None,
            view: None,
            route_pts: vec![[1.0, 0.0, 1.0], [9.0, 0.0, 9.0]],
            route_jumps: vec![false],
            stop: Some([9.0, 0.0, 9.0]),
            trace_samples: vec![],
            dynamic_obstacles: vec![],
            interactive_barriers: vec![],
        };
        let path = std::env::temp_dir().join("wf_test_scene_roundtrip.wfscene");
        let nbytes = dump.save(&path).unwrap();
        assert!(nbytes > 20 && nbytes < 4096, "compact binary size: {nbytes}");
        let loaded = SceneDump::load(&path).unwrap();
        assert_eq!(loaded.name, "test_tile");
        assert_eq!(loaded.tile_id.as_deref(), Some("0123456789abcdef"));
        assert_eq!(loaded.incident_kind.as_deref(), Some("stuck"));
        assert_eq!(Nav::from_snap(loaded.nav).triangles(), 2);
        let _ = std::fs::remove_file(&path);
    }
}

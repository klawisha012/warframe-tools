//! Layer 3: Persistent per-tile Kinodynamic RRT* shortcut cache (#58).
//!
//! - Captures tile-local static geometry + portal anchors (`TileGeomSnapshot`, `.tilegeom`).
//! - Runs offline/background Kinodynamic RRT* (`bake_tile_shortcuts`) verified on every step
//!   by exact `Geometry::capsule_sweep` to discover multi-step `Portal -> Portal` 3D cuts.
//! - Persists verified shortcuts per `(tile_id, ProfileFamily)` (`.shortcuts`).
//! - Projects cached shortcuts into world space via `TilePlacement::local_to_world` (including
//!   XZ yaw & direction rotation) and invalidates blocked or drifted tubes for instant
//!   zero-cost fallback to Layer 2 MPC.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use wf_nav::d3;
use wf_nav::physx::{Capsule, DynamicObstacle, Geometry};
use wf_nav::TilePlacement;

use crate::air_field::seg_aabb_hit;
use crate::physics::{TasPhysics, TasWorldRef};
use crate::state::{AgentState, MoveMode, MovementProfile, TasAction};

const TILEGEOM_MAGIC: &[u8; 4] = b"WFTG";
const TILEGEOM_VERSION: u32 = 1;
const SHORTCUT_MAGIC: &[u8; 4] = b"WFSC";
const SHORTCUT_VERSION: u32 = 1;

/// Coarse locomotion family key for disk-cached per-tile shortcuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProfileFamily {
    Parkour,
    OperatorSling,
    Flight3D,
    NovaPortal,
}

impl ProfileFamily {
    pub const ALL: [Self; 4] = [
        Self::Parkour,
        Self::OperatorSling,
        Self::Flight3D,
        Self::NovaPortal,
    ];

    pub fn from_profile(profile: MovementProfile) -> Self {
        match profile {
            MovementProfile::UniversalParkour
            | MovementProfile::VoltSpeed
            | MovementProfile::GaussRush => Self::Parkour,
            MovementProfile::OperatorParkour => Self::OperatorSling,
            MovementProfile::Flight3D
            | MovementProfile::TitaniaFlight
            | MovementProfile::WukongCloud => Self::Flight3D,
            MovementProfile::NovaPortal => Self::NovaPortal,
        }
    }

    pub fn default_profile(self) -> MovementProfile {
        match self {
            Self::Parkour => MovementProfile::UniversalParkour,
            Self::OperatorSling => MovementProfile::OperatorParkour,
            Self::Flight3D => MovementProfile::Flight3D,
            Self::NovaPortal => MovementProfile::NovaPortal,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Parkour => "parkour",
            Self::OperatorSling => "operator",
            Self::Flight3D => "flight",
            Self::NovaPortal => "portal",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "parkour" | "universal" | "universalparkour" => Some(Self::Parkour),
            "operator" | "operatorsling" | "sling" => Some(Self::OperatorSling),
            "flight" | "flight3d" | "titania" | "wukong" => Some(Self::Flight3D),
            "portal" | "novaportal" | "nova" | "wormhole" => Some(Self::NovaPortal),
            _ => None,
        }
    }

    fn to_u8(self) -> u8 {
        match self {
            Self::Parkour => 0,
            Self::OperatorSling => 1,
            Self::Flight3D => 2,
            Self::NovaPortal => 3,
        }
    }

    fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Parkour),
            1 => Some(Self::OperatorSling),
            2 => Some(Self::Flight3D),
            3 => Some(Self::NovaPortal),
            _ => None,
        }
    }
}

/// Default `%LOCALAPPDATA%\warframe-tas\tiles` directory for `.tilegeom` snapshots.
pub fn default_tiles_dir() -> PathBuf {
    cache_root().join("tiles")
}

/// Default `%LOCALAPPDATA%\warframe-tas\shortcuts` directory for `.shortcuts` graphs.
pub fn default_shortcuts_dir() -> PathBuf {
    cache_root().join("shortcuts")
}

fn cache_root() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        if !local.is_empty() {
            return PathBuf::from(local).join("warframe-tas");
        }
    }
    std::env::temp_dir().join("warframe-tas")
}

/// Sanitizes a `tile_id` into a safe filename stem.
pub fn sanitize_tile_id(tile_id: &str) -> String {
    let clean: String = tile_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    if clean.is_empty() {
        "unknown_tile".to_owned()
    } else {
        clean
    }
}

pub fn tilegeom_path(dir: &Path, tile_id: &str) -> PathBuf {
    dir.join(format!("{}.tilegeom", sanitize_tile_id(tile_id)))
}

pub fn shortcuts_path(dir: &Path, tile_id: &str, family: ProfileFamily) -> PathBuf {
    dir.join(format!("{}_{}.shortcuts", sanitize_tile_id(tile_id), family.as_str()))
}

/// Tile-local static collision geometry and portal anchors captured from a live `TilePlacement`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TileGeomSnapshot {
    pub tile_id: String,
    pub tris_local: Vec<[[f32; 3]; 3]>,
    pub portals_local: Vec<[f32; 3]>,
    pub local_lo: [f32; 3],
    pub local_hi: [f32; 3],
}

impl TileGeomSnapshot {
    /// Captures tile-local triangles and nearby portal anchors from world-space `Geometry`.
    pub fn from_world_geometry(
        tile: &TilePlacement,
        geom: &Geometry,
        world_portals: &[[f32; 3]],
        max_tris: usize,
    ) -> Self {
        let pad = 2.0;
        let lo = [tile.world_lo[0] - pad, tile.world_lo[1] - pad, tile.world_lo[2] - pad];
        let hi = [tile.world_hi[0] + pad, tile.world_hi[1] + pad, tile.world_hi[2] + pad];
        let world_tris = geom.export_snap_box(lo, hi).export_world_tris(max_tris);

        let mut tris_local = Vec::with_capacity(world_tris.len());
        let mut local_lo = [f32::INFINITY; 3];
        let mut local_hi = [f32::NEG_INFINITY; 3];
        let mut expand = |p: [f32; 3]| {
            for ax in 0..3 {
                if p[ax].is_finite() {
                    local_lo[ax] = local_lo[ax].min(p[ax]);
                    local_hi[ax] = local_hi[ax].max(p[ax]);
                }
            }
        };

        for tri in world_tris {
            let a = tile.world_to_local(tri[0]);
            let b = tile.world_to_local(tri[1]);
            let c = tile.world_to_local(tri[2]);
            expand(a);
            expand(b);
            expand(c);
            tris_local.push([a, b, c]);
        }

        let mut portals_local = Vec::new();
        for &wp in world_portals {
            if tile.contains_world(wp, 4.0) {
                let lp = tile.world_to_local(wp);
                expand(lp);
                portals_local.push(lp);
            }
        }

        if !local_lo[0].is_finite() {
            local_lo = [-10.0, -2.0, -10.0];
            local_hi = [10.0, 10.0, 10.0];
        }

        Self {
            tile_id: tile.tile_id.clone(),
            tris_local,
            portals_local,
            local_lo,
            local_hi,
        }
    }

    /// Reconstructs an exact tile-local `Geometry` BVH for `capsule_sweep` / `raycast_normal`.
    pub fn to_geometry(&self) -> Geometry {
        Geometry::from_tris(self.tris_local.clone())
    }

    /// Compact binary encoding (`WFTG` + v1).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = BinWriter::with_capacity(64 + self.tris_local.len() * 36 + self.portals_local.len() * 12);
        w.bytes(TILEGEOM_MAGIC);
        w.u32(TILEGEOM_VERSION);
        w.string(&self.tile_id);
        w.vec3(self.local_lo);
        w.vec3(self.local_hi);
        w.u32(self.portals_local.len() as u32);
        for &p in &self.portals_local {
            w.vec3(p);
        }
        w.u32(self.tris_local.len() as u32);
        for tri in &self.tris_local {
            w.vec3(tri[0]);
            w.vec3(tri[1]);
            w.vec3(tri[2]);
        }
        w.into_vec()
    }

    pub fn from_bytes(data: &[u8]) -> Option<Self> {
        let mut r = BinReader::new(data);
        if r.fixed::<4>()? != *TILEGEOM_MAGIC {
            return None;
        }
        if r.u32()? != TILEGEOM_VERSION {
            return None;
        }
        let tile_id = r.string()?;
        let local_lo = r.vec3()?;
        let local_hi = r.vec3()?;
        let n_portals = r.u32()? as usize;
        let mut portals_local = Vec::with_capacity(n_portals.min(4096));
        for _ in 0..n_portals {
            portals_local.push(r.vec3()?);
        }
        let n_tris = r.u32()? as usize;
        let mut tris_local = Vec::with_capacity(n_tris.min(200_000));
        for _ in 0..n_tris {
            tris_local.push([r.vec3()?, r.vec3()?, r.vec3()?]);
        }
        Some(Self { tile_id, tris_local, portals_local, local_lo, local_hi })
    }

    pub fn save_to_file(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, self.to_bytes())
    }

    pub fn save_to_dir(&self, dir: &Path) -> io::Result<PathBuf> {
        let path = tilegeom_path(dir, &self.tile_id);
        self.save_to_file(&path)?;
        Ok(path)
    }

    pub fn load_from_file(path: &Path) -> io::Result<Self> {
        let data = std::fs::read(path)?;
        Self::from_bytes(&data)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid WFTG tilegeom file"))
    }
}

/// One verified kinodynamic segment inside a tile-local shortcut.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShortcutStep {
    pub action: TasAction,
    pub local_start: [f32; 3],
    pub local_end: [f32; 3],
    pub duration_s: f32,
    pub min_clearance_m: f32,
    pub tube_radius_m: f32,
}

/// Verified multi-step `Portal -> Portal` shortcut in tile-local coordinates.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TileShortcut {
    pub id: u32,
    pub entry_local: [f32; 3],
    pub exit_local: [f32; 3],
    pub total_duration_s: f32,
    pub tube_radius_m: f32,
    pub steps: Vec<ShortcutStep>,
}

/// Disk-persisted set of verified shortcuts for `(tile_id, family)`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TileShortcutGraph {
    pub tile_id: String,
    pub family: ProfileFamily,
    pub shortcuts: Vec<TileShortcut>,
}

impl TileShortcutGraph {
    /// Compact binary encoding (`WFSC` + v1).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = BinWriter::with_capacity(64 + self.shortcuts.len() * 128);
        w.bytes(SHORTCUT_MAGIC);
        w.u32(SHORTCUT_VERSION);
        w.string(&self.tile_id);
        w.u8(self.family.to_u8());
        w.u32(self.shortcuts.len() as u32);
        for sc in &self.shortcuts {
            w.u32(sc.id);
            w.vec3(sc.entry_local);
            w.vec3(sc.exit_local);
            w.f32(sc.total_duration_s);
            w.f32(sc.tube_radius_m);
            w.u32(sc.steps.len() as u32);
            for st in &sc.steps {
                write_action(&mut w, st.action);
                w.vec3(st.local_start);
                w.vec3(st.local_end);
                w.f32(st.duration_s);
                w.f32(st.min_clearance_m);
                w.f32(st.tube_radius_m);
            }
        }
        w.into_vec()
    }

    pub fn from_bytes(data: &[u8]) -> Option<Self> {
        let mut r = BinReader::new(data);
        if r.fixed::<4>()? != *SHORTCUT_MAGIC {
            return None;
        }
        if r.u32()? != SHORTCUT_VERSION {
            return None;
        }
        let tile_id = r.string()?;
        let family = ProfileFamily::from_u8(r.u8()?)?;
        let n_sc = r.u32()? as usize;
        let mut shortcuts = Vec::with_capacity(n_sc.min(4096));
        for _ in 0..n_sc {
            let id = r.u32()?;
            let entry_local = r.vec3()?;
            let exit_local = r.vec3()?;
            let total_duration_s = r.f32()?;
            let tube_radius_m = r.f32()?;
            let n_steps = r.u32()? as usize;
            let mut steps = Vec::with_capacity(n_steps.min(1024));
            for _ in 0..n_steps {
                let action = read_action(&mut r)?;
                let local_start = r.vec3()?;
                let local_end = r.vec3()?;
                let duration_s = r.f32()?;
                let min_clearance_m = r.f32()?;
                let step_tube = r.f32()?;
                steps.push(ShortcutStep {
                    action,
                    local_start,
                    local_end,
                    duration_s,
                    min_clearance_m,
                    tube_radius_m: step_tube,
                });
            }
            shortcuts.push(TileShortcut {
                id,
                entry_local,
                exit_local,
                total_duration_s,
                tube_radius_m,
                steps,
            });
        }
        Some(Self { tile_id, family, shortcuts })
    }
}

/// Saves a `TileShortcutGraph` to `<dir>/<tile_id>_<family>.shortcuts`.
pub fn save_shortcuts(dir: &Path, graph: &TileShortcutGraph) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = shortcuts_path(dir, &graph.tile_id, graph.family);
    std::fs::write(&path, graph.to_bytes())?;
    Ok(path)
}

/// Loads a `TileShortcutGraph` from `<dir>/<tile_id>_<family>.shortcuts`.
pub fn load_shortcuts(dir: &Path, tile_id: &str, family: ProfileFamily) -> io::Result<TileShortcutGraph> {
    let path = shortcuts_path(dir, tile_id, family);
    let data = std::fs::read(&path)?;
    TileShortcutGraph::from_bytes(&data)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid WFSC shortcuts file"))
}

/// Budgets for offline/background Kinodynamic RRT* baking.
#[derive(Clone, Copy, Debug)]
pub struct BakeConfig {
    pub max_iters: usize,
    pub time_budget_ms: u64,
    pub goal_tolerance_m: f32,
    pub seed: u64,
}

impl Default for BakeConfig {
    fn default() -> Self {
        Self {
            max_iters: 360,
            time_budget_ms: 400,
            goal_tolerance_m: 1.8,
            seed: 0x5746_5441_5331,
        }
    }
}

struct RrtNode {
    state: AgentState,
    parent: Option<usize>,
    step: Option<ShortcutStep>,
    cost_s: f32,
}

/// Discovers verified multi-step `Portal -> Portal` 3D shortcuts inside `snap` for `family`.
///
/// Every accepted step is verified against `snap.to_geometry()` using exact `Geometry::capsule_sweep`.
pub fn bake_tile_shortcuts(
    snap: &TileGeomSnapshot,
    family: ProfileFamily,
    cfg: &BakeConfig,
) -> TileShortcutGraph {
    let geom = snap.to_geometry();
    let world = TasWorldRef {
        geom: Some(&geom),
        clearance: None,
        nav: None,
        dynamics: &[],
        pits: &[],
    };
    let physics = TasPhysics::default();
    let profile = family.default_profile();
    let mut shortcuts = Vec::new();
    let mut next_id = 1u32;

    for i in 0..snap.portals_local.len() {
        for j in 0..snap.portals_local.len() {
            if i == j {
                continue;
            }
            let entry = snap.portals_local[i];
            let exit = snap.portals_local[j];
            if d3(entry, exit) < 2.5 {
                continue;
            }
            let pair_seed = cfg.seed ^ ((i as u64) << 16) ^ (j as u64) ^ 0x9E37_79B9_7F4A_7C15;
            if let Some(mut sc) = solve_portal_pair(
                entry,
                exit,
                snap.local_lo,
                snap.local_hi,
                family,
                profile,
                &physics,
                &geom,
                &world,
                cfg,
                pair_seed,
            ) {
                sc.id = next_id;
                next_id += 1;
                shortcuts.push(sc);
            }
        }
    }

    TileShortcutGraph {
        tile_id: snap.tile_id.clone(),
        family,
        shortcuts,
    }
}

#[allow(clippy::too_many_arguments)]
fn solve_portal_pair(
    entry: [f32; 3],
    exit: [f32; 3],
    local_lo: [f32; 3],
    local_hi: [f32; 3],
    family: ProfileFamily,
    profile: MovementProfile,
    physics: &TasPhysics,
    geom: &Geometry,
    world: &TasWorldRef<'_>,
    cfg: &BakeConfig,
    seed: u64,
) -> Option<TileShortcut> {
    let t0 = Instant::now();
    let mut rng = XorShift64(seed.max(1));

    let mut root = AgentState::new_grounded(entry);
    if family == ProfileFamily::Flight3D {
        root.mode = MoveMode::Flight3D;
        root.grounded = false;
    } else if family == ProfileFamily::OperatorSling {
        root.mode = MoveMode::OperatorSling;
        root.sling_energy = 100.0;
    }

    let mut nodes = Vec::with_capacity(cfg.max_iters.min(512) + 8);
    nodes.push(RrtNode { state: root, parent: None, step: None, cost_s: 0.0 });
    let mut best_goal: Option<(usize, f32)> = None;

    // Sample bounds cover both portals with vertical headroom for 3D aerial cuts.
    let box_lo = [
        local_lo[0].min(entry[0].min(exit[0])) - 1.5,
        local_lo[1].min(entry[1].min(exit[1])) - 0.5,
        local_lo[2].min(entry[2].min(exit[2])) - 1.5,
    ];
    let box_hi = [
        local_hi[0].max(entry[0].max(exit[0])) + 1.5,
        local_hi[1].max(entry[1].max(exit[1])) + 5.0,
        local_hi[2].max(entry[2].max(exit[2])) + 1.5,
    ];

    for iter in 0..cfg.max_iters {
        if iter % 16 == 0 && t0.elapsed().as_millis() as u64 >= cfg.time_budget_ms {
            break;
        }
        // Goal-biased + elevated-midpoint + uniform 3D sampling.
        let sample = if iter == 0 {
            exit
        } else if iter == 1 {
            [0.5 * (entry[0] + exit[0]), entry[1].max(exit[1]) + 2.5, 0.5 * (entry[2] + exit[2])]
        } else {
            let u = rng.next_f32();
            if u < 0.40 {
                exit
            } else if u < 0.65 {
                let t = 0.2 + 0.6 * rng.next_f32();
                [
                    entry[0] + (exit[0] - entry[0]) * t + (rng.next_f32() - 0.5) * 4.0,
                    entry[1].max(exit[1]) + rng.next_f32() * 4.5,
                    entry[2] + (exit[2] - entry[2]) * t + (rng.next_f32() - 0.5) * 4.0,
                ]
            } else {
                [
                    box_lo[0] + rng.next_f32() * (box_hi[0] - box_lo[0]),
                    box_lo[1] + rng.next_f32() * (box_hi[1] - box_lo[1]),
                    box_lo[2] + rng.next_f32() * (box_hi[2] - box_lo[2]),
                ]
            }
        };

        // Pick nearest tree node (with slight cost-to-come preference for RRT* quality).
        let near_idx = (0..nodes.len())
            .min_by(|&a, &b| {
                let da = d3(nodes[a].state.pos, sample) + nodes[a].cost_s * 1.5;
                let db = d3(nodes[b].state.pos, sample) + nodes[b].cost_s * 1.5;
                da.total_cmp(&db)
            })
            .unwrap_or(0);

        let parent_state = nodes[near_idx].state;
        let parent_cost = nodes[near_idx].cost_s;
        if let Some((_, best_c)) = best_goal {
            if parent_cost >= best_c {
                continue;
            }
        }

        let candidates = propose_actions(&parent_state, sample, exit, family, geom);
        let mut best_local: Option<(AgentState, ShortcutStep, f32)> = None;

        for (action, dt_step) in candidates {
            if let Some((next_state, step)) =
                simulate_verified_step(&parent_state, action, dt_step, profile, physics, geom, world)
            {
                let d_sample = d3(next_state.pos, sample);
                let d_exit = d3(next_state.pos, exit);
                let score = d_sample * 0.6 + d_exit * 0.4 + step.duration_s * 2.0;
                if best_local.as_ref().is_none_or(|b| score < b.2) {
                    best_local = Some((next_state, step, score));
                }
            }
        }

        let Some((next_state, step, _)) = best_local else {
            continue;
        };
        let new_cost = parent_cost + step.duration_s;

        // Skip if an existing node already covers this neighborhood faster.
        let dominated = nodes
            .iter()
            .any(|n| d3(n.state.pos, next_state.pos) < 0.9 && n.cost_s <= new_cost + 0.02);
        if dominated {
            continue;
        }

        let new_idx = nodes.len();
        nodes.push(RrtNode {
            state: next_state,
            parent: Some(near_idx),
            step: Some(step),
            cost_s: new_cost,
        });

        let dist_to_exit = d3(next_state.pos, exit);
        if dist_to_exit <= cfg.goal_tolerance_m {
            if best_goal.is_none_or(|(_, bc)| new_cost < bc) {
                best_goal = Some((new_idx, new_cost));
            }
        } else if dist_to_exit <= 12.0 {
            // Attempt direct verified closing step to `exit` for crisp RRT* goal connection.
            for (action, dt_step) in propose_actions(&next_state, exit, exit, family, geom) {
                if let Some((end_state, close_step)) =
                    simulate_verified_step(&next_state, action, dt_step, profile, physics, geom, world)
                {
                    if d3(end_state.pos, exit) <= cfg.goal_tolerance_m {
                        let end_cost = new_cost + close_step.duration_s;
                        if best_goal.is_none_or(|(_, bc)| end_cost < bc) {
                            let close_idx = nodes.len();
                            nodes.push(RrtNode {
                                state: end_state,
                                parent: Some(new_idx),
                                step: Some(close_step),
                                cost_s: end_cost,
                            });
                            best_goal = Some((close_idx, end_cost));
                        }
                        break;
                    }
                }
            }
        }
    }

    let (goal_idx, total_duration_s) = best_goal?;
    let mut steps = Vec::new();
    let mut cur = goal_idx;
    while let Some(p) = nodes[cur].parent {
        if let Some(st) = nodes[cur].step.clone() {
            steps.push(st);
        }
        cur = p;
    }
    steps.reverse();
    if steps.is_empty() {
        return None;
    }
    let tube_radius_m = steps
        .iter()
        .map(|s| s.tube_radius_m)
        .fold(f32::INFINITY, f32::min)
        .clamp(0.45, 2.0);

    Some(TileShortcut {
        id: 0,
        entry_local: entry,
        exit_local: exit,
        total_duration_s,
        tube_radius_m,
        steps,
    })
}

fn propose_actions(
    state: &AgentState,
    target: [f32; 3],
    exit: [f32; 3],
    family: ProfileFamily,
    geom: &Geometry,
) -> Vec<(TasAction, f32)> {
    let mut out = Vec::with_capacity(6);
    let to = [target[0] - state.pos[0], target[1] - state.pos[1], target[2] - state.pos[2]];
    let dist_xz = to[0].hypot(to[2]).max(1e-4);
    let dist_3d = (to[0] * to[0] + to[1] * to[1] + to[2] * to[2]).sqrt().max(1e-4);
    let yaw = to[0].atan2(to[2]);
    let dir_xz = [to[0] / dist_xz, to[2] / dist_xz];
    let dir_3d = [to[0] / dist_3d, to[1] / dist_3d, to[2] / dist_3d];
    let pitch = (to[1] / dist_xz).atan().clamp(-0.65, 1.15);

    match family {
        ProfileFamily::Flight3D => {
            let dt = (dist_3d / 30.0).clamp(0.18, 0.55);
            out.push((TasAction::FlightThrust3D { dir: dir_3d, boost: true }, dt));
            out.push((TasAction::FlightThrust3D { dir: dir_3d, boost: false }, dt));
        }
        ProfileFamily::OperatorSling => {
            let charge = (dist_3d / 28.0).clamp(0.15, 0.55);
            out.push((TasAction::VoidSling { yaw, pitch, charge_s: charge }, charge + 0.12));
            out.push((TasAction::BulletJump { yaw, pitch: pitch.max(0.25) }, 0.40));
            if !state.grounded && state.air_roll_ok {
                out.push((TasAction::AirRoll { yaw }, 0.30));
            }
        }
        ProfileFamily::NovaPortal => {
            let d_exit = d3(state.pos, exit);
            if d_exit <= 50.0 {
                out.push((TasAction::WormholeCast { target: exit }, 0.12));
            }
            if dist_3d <= 45.0 {
                out.push((TasAction::WormholeCast { target }, 0.12));
            }
            out.push((TasAction::BulletJump { yaw, pitch: pitch.max(0.25) }, 0.40));
            if !state.grounded && state.air_roll_ok {
                out.push((TasAction::GlideRoll { yaw }, 0.35));
            }
        }
        ProfileFamily::Parkour => {
            if state.grounded {
                out.push((TasAction::BulletJump { yaw, pitch: pitch.max(0.22) }, 0.42));
                out.push((TasAction::BulletJump { yaw, pitch: (pitch + 0.40).clamp(0.35, 1.10) }, 0.45));
                out.push((TasAction::GroundRoll { dir: dir_xz }, 0.32));
                out.push((TasAction::Sprint { dir: dir_xz }, 0.35));
            } else {
                if state.wall_hop_cd_s <= 0.05 {
                    if let Some(normal) = TasPhysics::find_wall_hop_normal(state.pos, Some(geom), 1.35) {
                        out.push((TasAction::WallHop { normal, exit_yaw: yaw }, 0.35));
                    }
                }
                if state.air_roll_ok {
                    out.push((TasAction::GlideRoll { yaw }, 0.35));
                    out.push((TasAction::AirRoll { yaw }, 0.30));
                }
                if state.air_jumps > 0 {
                    out.push((TasAction::DoubleJump { dir: dir_xz }, 0.35));
                }
                out.push((TasAction::AimGlide { dir: dir_xz }, 0.35));
            }
        }
    }
    out
}

/// Simulates one step and enforces exact `Geometry::capsule_sweep` verification on every subsegment.
fn simulate_verified_step(
    init: &AgentState,
    action: TasAction,
    dt_step: f32,
    profile: MovementProfile,
    physics: &TasPhysics,
    geom: &Geometry,
    world: &TasWorldRef<'_>,
) -> Option<(AgentState, ShortcutStep)> {
    let cap = profile.capsule(false);

    // Special exact verification for Nova Wormhole teleport: clear LOS ray + capsule clearance at arrival.
    if let TasAction::WormholeCast { target } = action {
        let dist = d3(init.pos, target);
        if dist < 1.0 || dist > 50.0 {
            return None;
        }
        let eye_a = [init.pos[0], init.pos[1] + 1.0, init.pos[2]];
        let eye_b = [target[0], target[1] + 1.0, target[2]];
        if geom.raycast_normal(eye_a, eye_b).is_some() {
            return None;
        }
        // Confirm landing capsule is collision-free via a tiny capsule sweep at target.
        let probe_b = [target[0], target[1] + 0.05, target[2]];
        if geom.capsule_sweep(target, probe_b, cap).is_some() {
            return None;
        }
        let clr = geom.point_distance([target[0], target[1] + 0.6, target[2]], 2.5);
        if clr < cap.radius {
            return None;
        }
        let mut st = *init;
        st.pos = target;
        st.grounded = TasPhysics::find_ground(target, world).is_some();
        let tube_r = (clr * 0.65).clamp(0.45, 2.0);
        return Some((
            st,
            ShortcutStep {
                action,
                local_start: init.pos,
                local_end: target,
                duration_s: dt_step.max(0.10),
                min_clearance_m: clr,
                tube_radius_m: tube_r,
            },
        ));
    }

    let res = physics.step_action(init, action, dt_step, cap.radius, profile, world, true);
    if res.hit_wall || d3(init.pos, res.state.pos) < 0.35 {
        return None;
    }

    // Exact Geometry::capsule_sweep verification along every recorded subsegment.
    let lift = if init.grounded { 0.22 } else { 0.0 };
    let sweep_cap = Capsule {
        radius: cap.radius,
        height: (cap.height - lift).max(cap.radius * 2.0 + 0.05),
    };
    if res.points.len() >= 2 {
        for win in res.points.windows(2) {
            let sa = [win[0][0], win[0][1] + lift, win[0][2]];
            let sb = [win[1][0], win[1][1] + lift, win[1][2]];
            if geom.capsule_sweep(sa, sb, sweep_cap).is_some() {
                return None;
            }
        }
    } else {
        let sa = [init.pos[0], init.pos[1] + lift, init.pos[2]];
        let sb = [res.state.pos[0], res.state.pos[1] + lift, res.state.pos[2]];
        if geom.capsule_sweep(sa, sb, sweep_cap).is_some() {
            return None;
        }
    }

    let tube_radius_m = (res.min_clearance * 0.65).clamp(0.45, 2.0);
    Some((
        res.state,
        ShortcutStep {
            action,
            local_start: init.pos,
            local_end: res.state.pos,
            duration_s: dt_step,
            min_clearance_m: res.min_clearance,
            tube_radius_m,
        },
    ))
}

/// One step of a cached shortcut projected into live world space.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldShortcutStep {
    pub action: TasAction,
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub duration_s: f32,
    pub min_clearance_m: f32,
    pub tube_radius_m: f32,
}

/// Cached tile shortcut projected into world space via `TilePlacement::local_to_world`.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldShortcut {
    pub id: u32,
    pub tile_id: String,
    pub entry_world: [f32; 3],
    pub exit_world: [f32; 3],
    pub total_duration_s: f32,
    pub tube_radius_m: f32,
    pub steps: Vec<WorldShortcutStep>,
}

impl TileShortcut {
    /// Transforms this tile-local shortcut into world space, rotating all action yaws and directions.
    pub fn to_world(&self, tile: &TilePlacement) -> WorldShortcut {
        let steps = self
            .steps
            .iter()
            .map(|st| WorldShortcutStep {
                action: transform_action_to_world(st.action, tile),
                start: tile.local_to_world(st.local_start),
                end: tile.local_to_world(st.local_end),
                duration_s: st.duration_s,
                min_clearance_m: st.min_clearance_m,
                tube_radius_m: st.tube_radius_m,
            })
            .collect();
        WorldShortcut {
            id: self.id,
            tile_id: tile.tile_id.clone(),
            entry_world: tile.local_to_world(self.entry_local),
            exit_world: tile.local_to_world(self.exit_local),
            total_duration_s: self.total_duration_s,
            tube_radius_m: self.tube_radius_m,
            steps,
        }
    }
}

impl WorldShortcut {
    /// Returns `true` iff no live `DynamicObstacle` intersects any step tube of this shortcut.
    pub fn is_tube_clear_of_dynamics(&self, dynamics: &[DynamicObstacle], cap: Capsule) -> bool {
        if dynamics.is_empty() {
            return true;
        }
        for st in &self.steps {
            let r = cap.radius.max(0.35);
            for obs in dynamics {
                let lo = [obs.lo[0] - r, obs.lo[1] - cap.height, obs.lo[2] - r];
                let hi = [obs.hi[0] + r, obs.hi[1], obs.hi[2] + r];
                if seg_aabb_hit(st.start, st.end, lo, hi).is_some() {
                    return false;
                }
            }
        }
        true
    }
}

/// Runtime tracker that follows an active `WorldShortcut` tube and falls back to `None`
/// (pure Layer 2 MPC) on any dynamic obstruction or tube exit.
#[derive(Clone, Debug, Default)]
pub struct ShortcutTracker {
    active: Option<WorldShortcut>,
    step_idx: usize,
}

impl ShortcutTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn activate(&mut self, shortcut: WorldShortcut) {
        self.active = Some(shortcut);
        self.step_idx = 0;
    }

    pub fn clear(&mut self) {
        self.active = None;
        self.step_idx = 0;
    }

    pub fn active(&self) -> Option<&WorldShortcut> {
        self.active.as_ref()
    }

    pub fn step_index(&self) -> usize {
        self.step_idx
    }

    /// Evaluates the active tube at `player_pos` against live `dynamics`.
    /// Returns `Some(TasAction)` while safely inside a clear tube, or `None` to fall back to MPC.
    pub fn track(
        &mut self,
        player_pos: [f32; 3],
        dynamics: &[DynamicObstacle],
        cap: Capsule,
    ) -> Option<TasAction> {
        let sc = self.active.as_ref()?;
        if !sc.is_tube_clear_of_dynamics(dynamics, cap) {
            self.clear();
            return None;
        }
        while self.step_idx < sc.steps.len() {
            let st = &sc.steps[self.step_idx];
            if d3(player_pos, st.end) <= st.tube_radius_m.max(1.25) {
                self.step_idx += 1;
            } else {
                break;
            }
        }
        if self.step_idx >= sc.steps.len() {
            self.clear();
            return None;
        }
        let st = &sc.steps[self.step_idx];
        let dist = point_segment_dist(player_pos, st.start, st.end);
        if dist > st.tube_radius_m {
            self.clear();
            return None;
        }
        Some(st.action)
    }
}

/// Rotates a 3D direction vector by the linear part of `TilePlacement::matrix` (row-major).
fn transform_dir(m: &[f32; 16], v: [f32; 3]) -> [f32; 3] {
    [
        v[0] * m[0] + v[1] * m[4] + v[2] * m[8],
        v[0] * m[1] + v[1] * m[5] + v[2] * m[9],
        v[0] * m[2] + v[1] * m[6] + v[2] * m[10],
    ]
}

fn rotate_xz(m: &[f32; 16], d: [f32; 2]) -> [f32; 2] {
    let w = transform_dir(m, [d[0], 0.0, d[1]]);
    let l = w[0].hypot(w[2]);
    if l > 1e-6 { [w[0] / l, w[2] / l] } else { [0.0, 1.0] }
}

fn rotate_yaw(m: &[f32; 16], yaw: f32) -> f32 {
    let w = transform_dir(m, [yaw.sin(), 0.0, yaw.cos()]);
    w[0].atan2(w[2])
}

fn norm3(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-6 { [v[0] / l, v[1] / l, v[2] / l] } else { [0.0, 0.0, 1.0] }
}

/// Transforms a tile-local `TasAction` into world space via `tile`.
pub fn transform_action_to_world(action: TasAction, tile: &TilePlacement) -> TasAction {
    let m = &tile.matrix;
    match action {
        TasAction::Sprint { dir } => TasAction::Sprint { dir: rotate_xz(m, dir) },
        TasAction::Slide { dir } => TasAction::Slide { dir: rotate_xz(m, dir) },
        TasAction::LandingCancel { dir } => TasAction::LandingCancel { dir: rotate_xz(m, dir) },
        TasAction::GroundRoll { dir } => TasAction::GroundRoll { dir: rotate_xz(m, dir) },
        TasAction::BulletJump { yaw, pitch } => TasAction::BulletJump { yaw: rotate_yaw(m, yaw), pitch },
        TasAction::GlideRoll { yaw } => TasAction::GlideRoll { yaw: rotate_yaw(m, yaw) },
        TasAction::AirRoll { yaw } => TasAction::AirRoll { yaw: rotate_yaw(m, yaw) },
        TasAction::DoubleJump { dir } => TasAction::DoubleJump { dir: rotate_xz(m, dir) },
        TasAction::BrakeDoubleJump => TasAction::BrakeDoubleJump,
        TasAction::AimGlide { dir } => TasAction::AimGlide { dir: rotate_xz(m, dir) },
        TasAction::WallHop { normal, exit_yaw } => TasAction::WallHop {
            normal: norm3(transform_dir(m, normal)),
            exit_yaw: rotate_yaw(m, exit_yaw),
        },
        TasAction::MeleeSlam { dir } => TasAction::MeleeSlam { dir: rotate_xz(m, dir) },
        TasAction::TransferenceToggle => TasAction::TransferenceToggle,
        TasAction::VoidSling { yaw, pitch, charge_s } => {
            TasAction::VoidSling { yaw: rotate_yaw(m, yaw), pitch, charge_s }
        }
        TasAction::FlightThrust3D { dir, boost } => {
            TasAction::FlightThrust3D { dir: norm3(transform_dir(m, dir)), boost }
        }
        TasAction::AbilityCast(slot) => TasAction::AbilityCast(slot),
        TasAction::WormholeCast { target } => TasAction::WormholeCast { target: tile.local_to_world(target) },
    }
}

fn point_segment_dist(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> f32 {
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let ap = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
    let len2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
    let t = if len2 > 1e-8 {
        ((ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2]) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let proj = [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t];
    d3(p, proj)
}

// --- Deterministic PRNG for reproducible RRT* baking ---

struct XorShift64(u64);

impl XorShift64 {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) / ((1u32 << 24) as f32)
    }
}

// --- Compact little-endian binary codec helpers ---

struct BinWriter(Vec<u8>);

impl BinWriter {
    fn with_capacity(cap: usize) -> Self { Self(Vec::with_capacity(cap)) }
    fn into_vec(self) -> Vec<u8> { self.0 }
    fn bytes(&mut self, b: &[u8]) { self.0.extend_from_slice(b); }
    fn u8(&mut self, v: u8) { self.0.push(v); }
    fn u32(&mut self, v: u32) { self.0.extend_from_slice(&v.to_le_bytes()); }
    fn f32(&mut self, v: f32) { self.0.extend_from_slice(&v.to_le_bytes()); }
    fn vec2(&mut self, v: [f32; 2]) { self.f32(v[0]); self.f32(v[1]); }
    fn vec3(&mut self, v: [f32; 3]) { self.f32(v[0]); self.f32(v[1]); self.f32(v[2]); }
    fn string(&mut self, s: &str) {
        let b = s.as_bytes();
        self.u32(b.len() as u32);
        self.bytes(b);
    }
}

struct BinReader<'a> {
    data: &'a [u8],
    off: usize,
}

impl<'a> BinReader<'a> {
    fn new(data: &'a [u8]) -> Self { Self { data, off: 0 } }
    fn fixed<const N: usize>(&mut self) -> Option<[u8; N]> {
        let end = self.off.checked_add(N)?;
        let slice = self.data.get(self.off..end)?;
        self.off = end;
        slice.try_into().ok()
    }
    fn u8(&mut self) -> Option<u8> { Some(self.fixed::<1>()?[0]) }
    fn u32(&mut self) -> Option<u32> { Some(u32::from_le_bytes(self.fixed::<4>()?)) }
    fn f32(&mut self) -> Option<f32> { Some(f32::from_le_bytes(self.fixed::<4>()?)) }
    fn vec2(&mut self) -> Option<[f32; 2]> { Some([self.f32()?, self.f32()?]) }
    fn vec3(&mut self) -> Option<[f32; 3]> { Some([self.f32()?, self.f32()?, self.f32()?]) }
    fn string(&mut self) -> Option<String> {
        let len = self.u32()? as usize;
        let end = self.off.checked_add(len)?;
        let slice = self.data.get(self.off..end)?;
        self.off = end;
        String::from_utf8(slice.to_vec()).ok()
    }
}

fn write_action(w: &mut BinWriter, action: TasAction) {
    match action {
        TasAction::Sprint { dir } => { w.u8(0); w.vec2(dir); }
        TasAction::Slide { dir } => { w.u8(1); w.vec2(dir); }
        TasAction::LandingCancel { dir } => { w.u8(2); w.vec2(dir); }
        TasAction::GroundRoll { dir } => { w.u8(3); w.vec2(dir); }
        TasAction::BulletJump { yaw, pitch } => { w.u8(4); w.f32(yaw); w.f32(pitch); }
        TasAction::GlideRoll { yaw } => { w.u8(5); w.f32(yaw); }
        TasAction::AirRoll { yaw } => { w.u8(6); w.f32(yaw); }
        TasAction::DoubleJump { dir } => { w.u8(7); w.vec2(dir); }
        TasAction::BrakeDoubleJump => { w.u8(8); }
        TasAction::AimGlide { dir } => { w.u8(9); w.vec2(dir); }
        TasAction::WallHop { normal, exit_yaw } => { w.u8(10); w.vec3(normal); w.f32(exit_yaw); }
        TasAction::MeleeSlam { dir } => { w.u8(11); w.vec2(dir); }
        TasAction::TransferenceToggle => { w.u8(12); }
        TasAction::VoidSling { yaw, pitch, charge_s } => { w.u8(13); w.f32(yaw); w.f32(pitch); w.f32(charge_s); }
        TasAction::FlightThrust3D { dir, boost } => { w.u8(14); w.vec3(dir); w.u8(u8::from(boost)); }
        TasAction::AbilityCast(slot) => { w.u8(15); w.u8(slot); }
        TasAction::WormholeCast { target } => { w.u8(16); w.vec3(target); }
    }
}

fn read_action(r: &mut BinReader<'_>) -> Option<TasAction> {
    match r.u8()? {
        0 => Some(TasAction::Sprint { dir: r.vec2()? }),
        1 => Some(TasAction::Slide { dir: r.vec2()? }),
        2 => Some(TasAction::LandingCancel { dir: r.vec2()? }),
        3 => Some(TasAction::GroundRoll { dir: r.vec2()? }),
        4 => Some(TasAction::BulletJump { yaw: r.f32()?, pitch: r.f32()? }),
        5 => Some(TasAction::GlideRoll { yaw: r.f32()? }),
        6 => Some(TasAction::AirRoll { yaw: r.f32()? }),
        7 => Some(TasAction::DoubleJump { dir: r.vec2()? }),
        8 => Some(TasAction::BrakeDoubleJump),
        9 => Some(TasAction::AimGlide { dir: r.vec2()? }),
        10 => Some(TasAction::WallHop { normal: r.vec3()?, exit_yaw: r.f32()? }),
        11 => Some(TasAction::MeleeSlam { dir: r.vec2()? }),
        12 => Some(TasAction::TransferenceToggle),
        13 => Some(TasAction::VoidSling { yaw: r.f32()?, pitch: r.f32()?, charge_s: r.f32()? }),
        14 => Some(TasAction::FlightThrust3D { dir: r.vec3()?, boost: r.u8()? != 0 }),
        15 => Some(TasAction::AbilityCast(r.u8()?)),
        16 => Some(TasAction::WormholeCast { target: r.vec3()? }),
        _ => None,
    }
}

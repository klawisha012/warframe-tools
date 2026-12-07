//! `wf_spatial`: Pure 3D PhysX geometry (`Static World Collision` + `DynamicObstacle`s),
//! `Indoor NavMesh` (`Recast + Detour` + `Parkour Off-Mesh Links`), `TerrainSkyRouter`,
//! and 3D level visualization geometry.
//! Compile-time isolated from OS, UI, networking, and filesystem I/O.

pub mod landscape;
pub mod level_render;
pub mod local_3d;
pub mod navmesh;
pub mod physics;
pub mod physx;
pub mod reachability;
pub mod telemetry;

pub use telemetry::{ArcProbe, InteractiveBarrier, InteractiveBarrierKind, ManeuverCandidate};

pub fn dxz(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[2] - b[2])
}

pub fn d3(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

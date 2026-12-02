//! `wf_replay`: Self-contained `WFR1` / `WFS3` pure-3D Run Replay I/O and Hotspot analysis.

pub mod async_writer;
pub mod geometry_audit;
pub mod replay;
pub mod root_cause;
pub mod scene;

pub mod dev_proto {
    pub use wf_proto::*;
}
pub mod geometry {
    pub use wf_spatial::physx::*;
}

pub use geometry_audit::*;
pub use replay::*;
pub use root_cause::*;

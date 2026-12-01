//! Lock-free 4-loop runtime orchestration & `EE.log` sensor seam (Ticket #60).
#![allow(dead_code)]

pub mod arc_slot;
pub mod eelog;
pub mod loops;
pub mod tile_cache;

pub use arc_slot::{ArcSlot, EyeFillInterpolator};
pub use eelog::{arm, finish_since, latest_state as latest_eelog_state, ready, start as start_eelog, EeLogEvent, EeLogParser, EeLogState, MissionOutcome};
pub use loops::{
    BrainStepOutput, ControlDirective, FocusGuard, FocusStatus, InputBackend, LoopTimingStats,
    RecordingInputBackend, RuntimeConfig, RuntimeCoordinator, WorldSnapshot,
};
#[cfg(target_os = "windows")]
pub use loops::Win32InputBackend;
pub use tile_cache::{AsyncTileCache, CachedTileEntry};

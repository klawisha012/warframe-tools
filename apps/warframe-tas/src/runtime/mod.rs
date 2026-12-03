//! Lock-free `ArcSlot` and `EE.log` sensor seam.

pub mod arc_slot;
pub mod eelog;
pub mod input_lease;

pub use arc_slot::ArcSlot;
pub use eelog::{
    arm, finish_since, latest_state as latest_eelog_state, ready, start as start_eelog, EeLogEvent,
    EeLogParser, EeLogState, MissionOutcome,
};

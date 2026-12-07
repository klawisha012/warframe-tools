//! Nav v2 tactical skill execution (`#161`): 30 m `AheadWindow`, 60 Hz corridor-driven
//! `TacticalSkillExecutor`, and 250 Hz `PredictiveInputArbiter` with `FlatInputOwner`.

pub mod adapters;
pub mod ahead;
pub mod arbiter;
pub mod arrival;
pub mod ballistics;
pub mod corridor_dp;
pub mod executor;
pub mod pipeline;
pub mod vertical_recovery;

pub use adapters::*;
pub use ahead::{
    AheadWindow, CorridorEvent, DOORWAY_LINTEL_DEFAULT_H_M, LOOKAHEAD_HORIZON_M,
    LOW_VENT_CEIL_H_M, STRAIGHT_MIN_CEIL_H_M, STRAIGHT_MIN_WIDTH_M, STRAIGHT_TURN_LIMIT_RAD,
};
pub use arbiter::{
    FlatInputOwner, PredictiveArbiterInput, PredictiveArbiterOutput, PredictiveInputArbiter,
    HARD_CAM_ACCEL_RAD_S2, NOMINAL_CAM_ACCEL_RAD_S2,
};
pub use arrival::*;
pub use ballistics::*;
pub use corridor_dp::*;
pub use executor::{
    NoopSkillExtension, SkillContext, SkillDirective, SkillExtension, SkillState, SkillTickInput,
    TacticalSkillExecutor,
};
pub use pipeline::*;
pub use vertical_recovery::*;

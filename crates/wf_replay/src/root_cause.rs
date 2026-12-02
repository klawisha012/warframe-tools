//! Deterministic 10-class 3D root-cause classification for `Stall Hotspot`s and `Run Replay`s.

use serde::{Deserialize, Serialize};

/// Priority-ordered deterministic 3D root-cause classes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RootCauseKind {
    AttachGap,
    WallClip,
    DoorOrBarrier,
    HudWaypointLost,
    VerticalStall,
    LowClearanceReject,
    ReplanThrash,
    CameraInstability,
    CombatAimStall,
    #[default]
    UnknownStall,
}

impl RootCauseKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AttachGap => "attach_gap",
            Self::WallClip => "wall_clip",
            Self::DoorOrBarrier => "door_or_barrier",
            Self::HudWaypointLost => "hud_waypoint_lost",
            Self::VerticalStall => "vertical_stall",
            Self::LowClearanceReject => "low_clearance_reject",
            Self::ReplanThrash => "replan_thrash",
            Self::CameraInstability => "camera_instability",
            Self::CombatAimStall => "combat_aim_stall",
            Self::UnknownStall => "unknown_stall",
        }
    }
}

/// Concrete frame and `WFS3` geometry evidence supporting a hotspot's root-cause diagnosis.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RootCauseEvidence {
    pub kind: RootCauseKind,
    pub summary: String,
    pub max_dt_ms: Option<u32>,
    pub wall_clips: Option<usize>,
    pub min_clearance_m: Option<f32>,
    pub nearest_static_m: Option<f32>,
    pub nearest_dynamic_kind: Option<String>,
    pub active_barrier_kind: Option<String>,
    pub hud_wp_valid_pct: Option<f32>,
    pub hud_wp_max_age_ms: Option<u64>,
    pub stop_dy_m: Option<f32>,
    pub route_rebuilds: Option<usize>,
    pub cam_accel_max: Option<f32>,
    pub top_reject: Option<String>,
}

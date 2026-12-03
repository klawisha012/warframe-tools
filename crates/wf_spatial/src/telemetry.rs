//! Shared POD telemetry types recorded in `WFR1`/`WFS3` Run Replays.

use serde::{Deserialize, Serialize};

/// Интерактивная преграда/воздействие на маршруте (`Interactive Barrier`): разрушаемая решётка (`Hatch`),
/// консоль `[X]`, силовой поток/ловушка или проходная нажимная плита (`PressurePlate`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InteractiveBarrierKind {
    DestructibleGrate,
    ConsoleX,
    ForceHazard,
    PressurePlate,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct InteractiveBarrier {
    pub pos: [f32; 3],
    pub kind: InteractiveBarrierKind,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ManeuverCandidate {
    pub name: String,
    pub feasible: bool,
    pub reject_reason: String,
    /// Оценка скорости прогресса по маршруту (`Δs / Δt`, м/с).
    pub progress_rate: f32,
    pub chosen: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ArcProbe {
    pub kind: String,
    pub points: Vec<[f32; 3]>,
    pub clear: bool,
    pub hit_pos: Option<[f32; 3]>,
}

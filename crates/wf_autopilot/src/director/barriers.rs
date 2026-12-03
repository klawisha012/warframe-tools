//! `WorldBarrierWorker` — deterministic barrier, cooldown, force-hazard & `RespawnPit` tracker (ADR-0022).

use wf_spatial::d3;
use wf_spatial::telemetry::{InteractiveBarrier, InteractiveBarrierKind};

use crate::{InteractGate, RespawnPit};

use super::entity_predicates::{
    is_blocking_pressure_plate, is_destructible_grate, is_elevator_panel, is_force_hazard,
    is_friendship_door, is_lockdown_console, is_nearby_console_control,
};
use super::{nearest, DirectorObservation};

/// Blocking P1 (`EmergencyUnblock`) action emitted for `ConsoleX` or `PressurePlate` barriers.
#[derive(Clone, Debug, PartialEq)]
pub struct BarrierAction {
    pub pos: [f32; 3],
    pub interact_radius_m: Option<f32>,
    pub phase_label: &'static str,
    pub interact_gate: InteractGate,
    pub interact_stop: Option<[f32; 3]>,
}

/// Per-tick evaluation result from [`WorldBarrierWorker::evaluate`].
#[derive(Clone, Debug, Default)]
pub struct BarrierEvaluation {
    pub blocking: Option<BarrierAction>,
    pub active_barrier: Option<InteractiveBarrier>,
}

/// Stateful domain worker tracking all 4 [`InteractiveBarrierKind`]s (`ConsoleX`, `PressurePlate`,
/// `DestructibleGrate`, `ForceHazard`), elevator/plate cooldowns, and in-session [`RespawnPit`]s.
#[derive(Clone, Debug, Default)]
pub struct WorldBarrierWorker {
    elevator_press_started: Option<([f32; 3], f64)>,
    elevator_cooldowns: Vec<([f32; 3], f64)>,
    plate_cooldowns: Vec<([f32; 3], f64)>,
    session_pits: Vec<RespawnPit>,
}

impl WorldBarrierWorker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Resets per-mission elevator/plate cooldowns while preserving in-session `RespawnPit` memory.
    pub fn reset_cooldowns(&mut self) {
        self.elevator_press_started = None;
        self.elevator_cooldowns.clear();
        self.plate_cooldowns.clear();
    }

    /// Clears recorded in-session `RespawnPit` entries (call on level/world unload).
    pub fn clear_session_pits(&mut self) {
        self.session_pits.clear();
    }

    pub fn session_pits(&self) -> &[RespawnPit] {
        &self.session_pits
    }

    /// Detects an unexpected fade-to-black respawn-pit teleport and records a deduplicated
    /// in-session RAM `RespawnPit` AABB (`r = 2.8 m`, `y ∈ [-6.0, +0.8]`). Returns `true` when
    /// a pit reset is detected so callers can invalidate active routing.
    pub fn track_respawn_pit(
        &mut self,
        prev_player: Option<[f32; 3]>,
        player: [f32; 3],
        goal_pos: [f32; 3],
        last_drop_pos: Option<[f32; 3]>,
        in_operator: bool,
        prev_in_operator: bool,
    ) -> bool {
        let Some(pp) = prev_player else {
            return false;
        };
        if d3(pp, player) < 9.0 || in_operator || prev_in_operator {
            return false;
        }
        let moved_back = d3(player, goal_pos) > d3(pp, goal_pos) - 1.0;
        let snapped_up = player[1] > pp[1] + 2.5;
        if !moved_back || !snapped_up {
            return false;
        }
        let pit_pos = last_drop_pos.unwrap_or(pp);
        let dup = self.session_pits.iter().any(|p| {
            let cx = (p.lo[0] + p.hi[0]) * 0.5;
            let cz = (p.lo[2] + p.hi[2]) * 0.5;
            (cx - pit_pos[0]).hypot(cz - pit_pos[2]) < 3.5
        });
        if !dup {
            let r = 2.8f32;
            self.session_pits.push(RespawnPit {
                lo: [pit_pos[0] - r, pit_pos[1] - 6.0, pit_pos[2] - r],
                hi: [pit_pos[0] + r, pit_pos[1] + 0.8, pit_pos[2] + r],
            });
        }
        true
    }

    /// Evaluates blocking (`ConsoleX`, `PressurePlate`) and environmental (`DestructibleGrate`,
    /// `ForceHazard`) barriers for the current tick.
    pub fn evaluate(&mut self, world: &DirectorObservation) -> BarrierEvaluation {
        self.elevator_cooldowns.retain(|&(_, until)| until > world.now_s);
        self.plate_cooldowns.retain(|&(_, until)| until > world.now_s);

        if let Some(lockdown) = nearest(world, is_lockdown_console) {
            return BarrierEvaluation {
                blocking: Some(BarrierAction {
                    pos: lockdown.pos,
                    interact_radius_m: Some(2.4),
                    phase_label: "Блокировка: взлом тревоги [X]",
                    interact_gate: InteractGate::ConsoleOrElevator,
                    interact_stop: Some(lockdown.pos),
                }),
                active_barrier: Some(InteractiveBarrier {
                    pos: lockdown.pos,
                    kind: InteractiveBarrierKind::ConsoleX,
                }),
            };
        }

        let elev = nearest(world, |e| {
            let explicit = is_elevator_panel(e);
            let nearby_ctrl = is_nearby_console_control(world, e);
            (explicit || nearby_ctrl)
                && !self.elevator_cooldowns.iter().any(|&(p, until)| {
                    until > world.now_s && (p[0] - e.pos[0]).hypot(p[2] - e.pos[2]) <= 3.5
                })
        });
        if let Some(elev) = elev {
            let near_press = (world.player_pos[0] - elev.pos[0])
                .hypot(world.player_pos[2] - elev.pos[2])
                <= 2.4
                && (world.player_pos[1] - elev.pos[1]).abs() <= 2.2;
            if near_press {
                match self.elevator_press_started {
                    Some((p, t0))
                        if (p[0] - elev.pos[0]).hypot(p[2] - elev.pos[2]) <= 3.5 =>
                    {
                        if world.now_s - t0 >= 0.7 {
                            self.elevator_cooldowns.push((elev.pos, world.now_s + 12.0));
                            self.elevator_press_started = None;
                            return self.evaluate_non_blocking(world);
                        }
                    }
                    _ => {
                        self.elevator_press_started = Some((elev.pos, world.now_s));
                    }
                }
            } else {
                self.elevator_press_started = None;
            }
            return BarrierEvaluation {
                blocking: Some(BarrierAction {
                    pos: elev.pos,
                    interact_radius_m: Some(2.4),
                    phase_label: "Лифт / консоль: кнопка [X]",
                    interact_gate: InteractGate::ConsoleOrElevator,
                    interact_stop: Some(elev.pos),
                }),
                active_barrier: Some(InteractiveBarrier {
                    pos: elev.pos,
                    kind: InteractiveBarrierKind::ConsoleX,
                }),
            };
        }
        self.elevator_press_started = None;

        if let Some(fdoor) = nearest(world, is_friendship_door) {
            return BarrierEvaluation {
                blocking: Some(BarrierAction {
                    pos: fdoor.pos,
                    interact_radius_m: Some(2.4),
                    phase_label: "Парная дверь: консоль [X]",
                    interact_gate: InteractGate::ConsoleOrElevator,
                    interact_stop: Some(fdoor.pos),
                }),
                active_barrier: Some(InteractiveBarrier {
                    pos: fdoor.pos,
                    kind: InteractiveBarrierKind::ConsoleX,
                }),
            };
        }

        if let Some(plate) = nearest(world, |e| {
            is_blocking_pressure_plate(world, e)
                && !self.plate_cooldowns.iter().any(|&(p, until)| {
                    until > world.now_s && (p[0] - e.pos[0]).hypot(p[2] - e.pos[2]) <= 3.0
                })
        }) {
            let dxz = (world.player_pos[0] - plate.pos[0])
                .hypot(world.player_pos[2] - plate.pos[2]);
            let dy = (world.player_pos[1] - plate.pos[1]).abs();
            if dxz <= 1.35 && dy <= 1.8 {
                self.plate_cooldowns.push((plate.pos, world.now_s + 20.0));
                return self.evaluate_non_blocking(world);
            }
            return BarrierEvaluation {
                blocking: Some(BarrierAction {
                    pos: plate.pos,
                    interact_radius_m: None,
                    phase_label: "Нажимная плита: открыть проход",
                    interact_gate: InteractGate::None,
                    interact_stop: None,
                }),
                active_barrier: Some(InteractiveBarrier {
                    pos: plate.pos,
                    kind: InteractiveBarrierKind::PressurePlate,
                }),
            };
        }

        self.evaluate_non_blocking(world)
    }

    fn evaluate_non_blocking(&self, world: &DirectorObservation) -> BarrierEvaluation {
        if let Some(grate) = nearest(world, |e| is_destructible_grate(world, e)) {
            return BarrierEvaluation {
                blocking: None,
                active_barrier: Some(InteractiveBarrier {
                    pos: grate.pos,
                    kind: InteractiveBarrierKind::DestructibleGrate,
                }),
            };
        }
        if let Some(hazard) = nearest(world, |e| is_force_hazard(world, e)) {
            return BarrierEvaluation {
                blocking: None,
                active_barrier: Some(InteractiveBarrier {
                    pos: hazard.pos,
                    kind: InteractiveBarrierKind::ForceHazard,
                }),
            };
        }
        BarrierEvaluation::default()
    }
}

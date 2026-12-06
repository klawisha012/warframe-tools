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

/// Active vertical elevator ride tracker: keeps Warframe inside the moving cabin after pressing `[X]`
/// so parkour does not BulletJump out of the shaft before the platform lifts off (`tas_1796391077863`).
#[derive(Clone, Copy, Debug)]
struct ElevatorRide {
    panel_pos: [f32; 3],
    start_y: f32,
    prev_y: f32,
    started_at_s: f64,
    moved: bool,
    settled_since_s: Option<f64>,
}

/// Stateful domain worker tracking all 4 [`InteractiveBarrierKind`]s (`ConsoleX`, `PressurePlate`,
/// `DestructibleGrate`, `ForceHazard`), elevator/plate cooldowns, and in-session [`RespawnPit`]s.
#[derive(Clone, Debug, Default)]
pub struct WorldBarrierWorker {
    elevator_press_started: Option<([f32; 3], f64)>,
    /// Latched elevator switch `(pos, expiry_s)` so stepping inside an Orokin elevator cabin
    /// (which causes Warframe's HUD Waypoint to advance to the upper floor) never drops the
    /// inner `[X]` panel before pressing it (`tas_1796360198196`, 159x phase flip-flop).
    latched_elevator: Option<([f32; 3], f64)>,
    /// Active vertical cabin ride after pressing an elevator `[X]` switch.
    riding_elevator: Option<ElevatorRide>,
    elevator_cooldowns: Vec<([f32; 3], f64)>,
    /// Per-console `(pos, attempts)` counter in the current mission so a decorative or broken
    /// `door_control` panel escalates to a 180 s blacklist after 2 failed attempts instead of
    /// trapping Evacuation in an infinite 30 s loop (`tas_1796380416535`).
    elevator_attempts: Vec<([f32; 3], u8)>,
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
        self.latched_elevator = None;
        self.riding_elevator = None;
        self.elevator_cooldowns.clear();
        self.elevator_attempts.clear();
        self.plate_cooldowns.clear();
    }

    fn record_elevator_cooldown(&mut self, pos: [f32; 3], now_s: f64, first_cd_s: f64) {
        let count = if let Some(entry) = self
            .elevator_attempts
            .iter_mut()
            .find(|(p, _)| (p[0] - pos[0]).hypot(p[2] - pos[2]) <= 3.5)
        {
            entry.1 = entry.1.saturating_add(1);
            entry.1
        } else {
            self.elevator_attempts.push((pos, 1));
            1
        };
        let cd_s = if count >= 2 { 180.0 } else { first_cd_s };
        self.elevator_cooldowns.push((pos, now_s + cd_s));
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

        if let Some(mut ride) = self.riding_elevator {
            let elapsed = world.now_s - ride.started_at_s;
            let dy_total = (world.player_pos[1] - ride.start_y).abs();
            let step_dy = (world.player_pos[1] - ride.prev_y).abs();
            ride.prev_y = world.player_pos[1];
            if dy_total >= 1.2 {
                ride.moved = true;
            }
            if ride.moved && dy_total >= 3.0 {
                if step_dy < 0.05 {
                    let t0 = *ride.settled_since_s.get_or_insert(world.now_s);
                    if world.now_s - t0 >= 0.40 {
                        // Arrived cleanly at the destination floor: blacklist the shaft `(x, z)`
                        // so we never press the exit-floor switch back down.
                        self.record_elevator_cooldown(ride.panel_pos, world.now_s, 30.0);
                        self.record_elevator_cooldown(world.player_pos, world.now_s, 30.0);
                        self.riding_elevator = None;
                        return self.evaluate_non_blocking(world);
                    }
                } else {
                    ride.settled_since_s = None;
                }
            }
            let drifted_out = (world.player_pos[0] - ride.panel_pos[0])
                .hypot(world.player_pos[2] - ride.panel_pos[2])
                > 6.5;
            if (!ride.moved && elapsed >= 2.2) || elapsed >= 14.0 || drifted_out {
                self.record_elevator_cooldown(ride.panel_pos, world.now_s, 30.0);
                self.riding_elevator = None;
                return self.evaluate_non_blocking(world);
            }
            self.riding_elevator = Some(ride);
            let hold_pos = [ride.panel_pos[0], world.player_pos[1], ride.panel_pos[2]];
            let retry_press = !ride.moved && elapsed < 0.85;
            let (ride_gate, ride_radius) = if retry_press {
                (InteractGate::ConsoleOrElevator, Some(1.65))
            } else {
                // Keep movement/Shift suppressed while riding the cabin without re-tapping `[X]`.
                (InteractGate::HoldPosition, Some(2.5))
            };
            return BarrierEvaluation {
                blocking: Some(BarrierAction {
                    pos: hold_pos,
                    interact_radius_m: ride_radius,
                    phase_label: "Лифт: поездка",
                    interact_gate: ride_gate,
                    interact_stop: Some(hold_pos),
                }),
                active_barrier: Some(InteractiveBarrier {
                    pos: hold_pos,
                    kind: InteractiveBarrierKind::ConsoleX,
                }),
            };
        }

        if let Some((lp, until)) = self.latched_elevator {
            let on_cd = self.elevator_cooldowns.iter().any(|&(p, u)| {
                u > world.now_s && (p[0] - lp[0]).hypot(p[2] - lp[2]) <= 3.5
            });
            let far_or_changed_floor = (world.player_pos[0] - lp[0]).hypot(world.player_pos[2] - lp[2]) > 15.0
                || (world.player_pos[1] - lp[1]).abs() > 3.5;
            if until <= world.now_s {
                // Timed out without reaching `near_press <= 2.4 m` (e.g. decorative Void `door_control`
                // behind a solid wall): blacklist with escalating cooldown so we never re-latch forever.
                if !on_cd {
                    self.record_elevator_cooldown(lp, world.now_s, 25.0);
                }
                self.latched_elevator = None;
            } else if on_cd || far_or_changed_floor {
                self.latched_elevator = None;
            }
        }
        let latched_pos = self.latched_elevator.map(|(p, _)| p);
        let elev = nearest(world, |e| {
            let explicit = is_elevator_panel(e);
            let nearby_ctrl = is_nearby_console_control(world, e);
            let matches_latched = latched_pos.is_some_and(|lp| {
                e.has_cat("door_control")
                    && (lp[0] - e.pos[0]).hypot(lp[2] - e.pos[2]) <= 2.5
                    && (lp[1] - e.pos[1]).abs() <= 2.0
            });
            (explicit || nearby_ctrl || matches_latched)
                && !self.elevator_cooldowns.iter().any(|&(p, until)| {
                    until > world.now_s && (p[0] - e.pos[0]).hypot(p[2] - e.pos[2]) <= 3.5
                })
        });
        if let Some(elev) = elev {
            if self.latched_elevator.is_none_or(|(lp, _)| {
                (lp[0] - elev.pos[0]).hypot(lp[2] - elev.pos[2]) > 2.5
            }) {
                self.latched_elevator = Some((elev.pos, world.now_s + 4.5));
            }
            let near_press = (world.player_pos[0] - elev.pos[0])
                .hypot(world.player_pos[2] - elev.pos[2])
                <= 1.65
                && (world.player_pos[1] - elev.pos[1]).abs() <= 2.2;
            if near_press {
                match self.elevator_press_started {
                    Some((p, t0))
                        if (p[0] - elev.pos[0]).hypot(p[2] - elev.pos[2]) <= 3.5 =>
                    {
                        if world.now_s - t0 >= 0.7 {
                            let is_vertical_elevator = is_elevator_panel(elev)
                                || world.entities.iter().any(|other| {
                                    other.has_cat("door_control")
                                        && (other.pos[0] - elev.pos[0]).hypot(other.pos[2] - elev.pos[2]) <= 1.5
                                        && (other.pos[1] - elev.pos[1]).abs() >= 4.0
                                })
                                || world
                                    .hud_waypoint
                                    .is_some_and(|wp| (wp[1] - world.player_pos[1]).abs() >= 3.5);
                            self.elevator_press_started = None;
                            self.latched_elevator = None;
                            if is_vertical_elevator {
                                self.riding_elevator = Some(ElevatorRide {
                                    panel_pos: elev.pos,
                                    start_y: world.player_pos[1],
                                    prev_y: world.player_pos[1],
                                    started_at_s: world.now_s,
                                    moved: false,
                                    settled_since_s: None,
                                });
                                let hold_pos = [elev.pos[0], world.player_pos[1], elev.pos[2]];
                                // Keep `ConsoleOrElevator` on tick 0 so a 1-tick `InteractGate::None`
                                // gap never taps `WASD+Shift` and triggers Warframe's `DoDodgeRoll`.
                                return BarrierEvaluation {
                                    blocking: Some(BarrierAction {
                                        pos: hold_pos,
                                        interact_radius_m: Some(1.65),
                                        phase_label: "Лифт: поездка",
                                        interact_gate: InteractGate::ConsoleOrElevator,
                                        interact_stop: Some(hold_pos),
                                    }),
                                    active_barrier: Some(InteractiveBarrier {
                                        pos: hold_pos,
                                        kind: InteractiveBarrierKind::ConsoleX,
                                    }),
                                };
                            }
                            self.record_elevator_cooldown(elev.pos, world.now_s, 30.0);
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
                    interact_radius_m: Some(1.60),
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
        self.latched_elevator = None;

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
            // Require actual floor contact (`dy <= 0.75 m`, `dxz <= 1.65 m`, matching the 2.5 m
            // Void floor plate pad) so flying overhead never triggers cooldown while crossing the
            // pad edge never forces a 180 deg U-turn.
            if dxz <= 1.65 && dy <= 0.75 {
                self.plate_cooldowns.push((plate.pos, world.now_s + 20.0));
                return self.evaluate_non_blocking(world);
            }
            return BarrierEvaluation {
                blocking: Some(BarrierAction {
                    pos: plate.pos,
                    interact_radius_m: None,
                    phase_label: "Нажимная плита: открыть проход",
                    interact_gate: InteractGate::None,
                    interact_stop: Some(plate.pos),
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

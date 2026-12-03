//! Universal 8-atom `MissionDirector`, endless rotation rules & Hub NPC Bounty FSM (Ticket #67).

use serde::{Deserialize, Serialize};
use wf_spatial::d3;

pub use wf_proto::{
    CursorMode, HackFaction, HackMode, TaskAtomKind, TaskDirective, UiModalState, WorldTopology,
};

use crate::{InteractGate, TasPlanner};

/// Normalized 2D cursor coordinates for «Сражаться / Battle» on Endless vote modals.
pub const VOTE_BATTLE_NORM: [f32; 2] = [0.68, 0.52];
/// Normalized 2D cursor coordinates for «Эвакуироваться / Extract» on Endless vote modals.
pub const VOTE_EXTRACT_NORM: [f32; 2] = [0.32, 0.52];
/// Normalized 2D cursor coordinates for confirming an accepted Open-World Bounty.
pub const BOUNTY_CONFIRM_NORM: [f32; 2] = [0.78, 0.84];
/// Normalized 2D cursor anchor for console cipher button (`[Y]`).
pub const HACK_CIPHER_BTN_NORM: [f32; 2] = [0.50, 0.82];
/// Normalized 2D cursor center for manual console hacking minigames.
pub const HACK_CENTER_NORM: [f32; 2] = [0.50, 0.50];
/// Survival Life Support percentage threshold below which capsules (`P3`) become urgent.
pub const LIFE_SUPPORT_CRITICAL_PCT: f32 = 45.0;
/// Fallback delay (s) after a Capture target vanishes without extraction before latching Exterminate.
const CAPTURE_TO_EXTERMINATE_FALLBACK_S: f64 = 11.0;

/// Normalized 2D list coordinates for Open-World Bounty tier `1..=5`.
#[inline]
pub fn bounty_tier_slot_norm(tier: u8) -> [f32; 2] {
    let idx = tier.clamp(1, 5) - 1;
    [0.28, 0.26 + (idx as f32) * 0.11]
}

/// Carryable secondary-hand mission items handled by `P2 CarryToSocket`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CarryItemKind {
    DataMass,
    PowerCell,
    VoidKey,
    CoolantCanister,
    Amphora,
}

impl CarryItemKind {
    pub fn is_endless_item(self) -> bool {
        matches!(self, Self::PowerCell | Self::VoidKey | Self::Amphora)
    }
}

/// Specific 2D modal or minigame action requested while `P0 UiModalAndMinigame` is active.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModalAction {
    #[default]
    None,
    VoteBattle {
        completed_rotations: u32,
        target_rotations: u32,
    },
    VoteExtract {
        completed_rotations: u32,
        target_rotations: u32,
    },
    SelectBountyTier {
        tier: u8,
    },
    ConfirmBounty {
        tier: u8,
    },
    PressCipherHotkey {
        faction: HackFaction,
    },
    ManualHackSolve {
        faction: HackFaction,
    },
    CipherBlocked {
        faction: HackFaction,
    },
}

/// Engine-agnostic sensed world marker, pickup, console, NPC, or avatar.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SensedEntity {
    pub pos: [f32; 3],
    pub kind: String,
    pub hierarchy: Vec<String>,
    pub categories: Vec<String>,
}

impl SensedEntity {
    pub fn new(kind: impl Into<String>, pos: [f32; 3]) -> Self {
        let k = kind.into();
        Self {
            pos,
            hierarchy: vec![k.clone()],
            kind: k,
            categories: Vec::new(),
        }
    }

    pub fn with_tags(
        kind: impl Into<String>,
        pos: [f32; 3],
        hierarchy: &[&str],
        categories: &[&str],
    ) -> Self {
        Self {
            pos,
            kind: kind.into(),
            hierarchy: hierarchy.iter().map(|s| (*s).to_owned()).collect(),
            categories: categories.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    #[inline]
    fn has_cat(&self, cat: &str) -> bool {
        self.categories.iter().any(|c| c.eq_ignore_ascii_case(cat))
    }

    #[inline]
    fn has_type(&self, needle: &str) -> bool {
        self.kind.eq_ignore_ascii_case(needle)
            || self.hierarchy.iter().any(|h| h.eq_ignore_ascii_case(needle))
    }

    #[inline]
    fn contains_ci(&self, sub: &str) -> bool {
        let needle = sub.to_ascii_lowercase();
        self.kind.to_ascii_lowercase().contains(&needle)
            || self
                .hierarchy
                .iter()
                .any(|h| h.to_ascii_lowercase().contains(&needle))
    }
}

/// User-controlled policy for rotations, console hacking, and Open-World Bounty loops.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectorConfig {
    pub target_rotations: u32,
    pub hack_mode: HackMode,
    pub bounty_tier: u8,
    pub auto_accept_hub_bounty: bool,
    pub bounty_repeat: bool,
}

impl Default for DirectorConfig {
    fn default() -> Self {
        Self {
            target_rotations: 1,
            hack_mode: HackMode::AutoCipherWithFallback,
            bounty_tier: 1,
            auto_accept_hub_bounty: true,
            bounty_repeat: true,
        }
    }
}

/// Sensed world, HUD modal, and `EE.log` snapshot passed to [`MissionDirector::evaluate`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DirectorObservation {
    pub level_id: u64,
    pub now_s: f64,
    pub player_pos: [f32; 3],
    pub topology: WorldTopology,
    pub in_hub: bool,
    pub ui_modal: UiModalState,
    pub carrying: Option<CarryItemKind>,
    pub carrying_item: bool,
    pub completed_rotations: u32,
    pub life_support_pct: Option<f32>,
    pub bounty_stage: u8,
    pub bounty_stages_total: u8,
    pub bounty_completed: bool,
    pub extraction_unlocked: bool,
    pub lotus_plan_changed_to_exterminate: bool,
    pub cipher_charges_available: bool,
    #[serde(default)]
    pub hud_waypoint: Option<[f32; 3]>,
    pub entities: Vec<SensedEntity>,
}

impl Default for DirectorObservation {
    fn default() -> Self {
        Self {
            level_id: 1,
            now_s: 0.0,
            player_pos: [0.0; 3],
            topology: WorldTopology::Indoor,
            in_hub: false,
            ui_modal: UiModalState::None,
            carrying: None,
            carrying_item: false,
            completed_rotations: 0,
            life_support_pct: None,
            bounty_stage: 0,
            bounty_stages_total: 5,
            bounty_completed: false,
            extraction_unlocked: false,
            lotus_plan_changed_to_exterminate: false,
            cipher_charges_available: true,
            hud_waypoint: None,
            entities: Vec::new(),
        }
    }
}

/// Full per-tick decision emitted by [`MissionDirector`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DirectorDecision {
    pub directive: TaskDirective,
    pub cursor_mode: CursorMode,
    pub interact_gate: InteractGate,
    pub interact_stop: Option<[f32; 3]>,
    pub combat_stop: Option<[f32; 3]>,
    pub modal_action: ModalAction,
    /// Signals that local stop/commitment gates (`interact_stop`, `InteractGate`, `stuck_s`) must reset.
    pub reset_local_stop_gates: bool,
    /// Invariant across mid-mission shifts: in-session `RespawnPit` entries are preserved.
    pub preserve_session_pits: bool,
}

/// Deterministic 8-Atom Universal Mission Director (`P0..P7`).
#[derive(Clone, Debug, Default)]
pub struct MissionDirector {
    last_level_id: Option<u64>,
    last_atom: Option<TaskAtomKind>,
    last_interact_gate: InteractGate,
    last_interact_stop: Option<[f32; 3]>,
    objective_shifts: u64,
    saw_capture_target: bool,
    last_capture_pos: Option<[f32; 3]>,
    capture_target_lost_at_s: Option<f64>,
    exterminate_latched: bool,
    switched_from_capture: bool,
    extraction_latched: bool,
    bounty_queued: bool,
    bounty_board_selected_tier: Option<u8>,
    last_bounty_stage: u8,
    bounty_finished_cycle: bool,
    elevator_press_started: Option<([f32; 3], f64)>,
    elevator_cooldowns: Vec<([f32; 3], f64)>,
    plate_cooldowns: Vec<([f32; 3], f64)>,
}

impl MissionDirector {
    pub fn new() -> Self {
        Self::default()
    }

    /// Resets per-mission state latches while preserving in-session `RespawnPit` memory.
    pub fn reset_mission(&mut self) {
        self.last_atom = None;
        self.last_interact_gate = InteractGate::None;
        self.last_interact_stop = None;
        self.saw_capture_target = false;
        self.last_capture_pos = None;
        self.capture_target_lost_at_s = None;
        self.exterminate_latched = false;
        self.switched_from_capture = false;
        self.extraction_latched = false;
        self.bounty_queued = false;
        self.bounty_board_selected_tier = None;
        self.last_bounty_stage = 0;
        self.bounty_finished_cycle = false;
        self.elevator_press_started = None;
        self.elevator_cooldowns.clear();
        self.plate_cooldowns.clear();
    }

    pub fn objective_shifts(&self) -> u64 {
        self.objective_shifts
    }

    pub fn switched_from_capture(&self) -> bool {
        self.switched_from_capture
    }

    pub fn bounty_queued(&self) -> bool {
        self.bounty_queued
    }

    /// Applies local stop gates (`interact_stop`, `combat_stop`) and mid-mission reset to [`TasPlanner`]
    /// without clearing in-session `RespawnPit` memory.
    pub fn apply_to_planner(&self, decision: &DirectorDecision, planner: &mut TasPlanner) {
        planner.mpc_cfg.interact_stop = decision.interact_stop;
        planner.mpc_cfg.combat_stop = decision.combat_stop;
        if decision.reset_local_stop_gates {
            planner.reset_stuck_timer();
        }
    }

    /// Evaluates the world observation and returns the highest-priority active atom (`P0..P7`).
    pub fn evaluate(
        &mut self,
        world: &DirectorObservation,
        cfg: &DirectorConfig,
    ) -> DirectorDecision {
        let level_changed = self.last_level_id.is_some_and(|id| id != world.level_id);
        if self.last_level_id != Some(world.level_id) {
            self.reset_mission();
            self.last_level_id = Some(world.level_id);
        }

        let target_rotations = cfg.target_rotations.max(1);
        let configured_tier = cfg.bounty_tier.clamp(1, 5);

        if !matches!(world.ui_modal, UiModalState::HubBountyBoard { .. }) {
            self.bounty_board_selected_tier = None;
        }

        // Track Open-World Bounty stage progression & completion.
        let stages_total = if world.bounty_stages_total == 0 {
            5
        } else {
            world.bounty_stages_total
        };
        if world.bounty_stage > 0 {
            self.last_bounty_stage = world.bounty_stage;
            self.bounty_finished_cycle = false;
        } else if world.bounty_completed
            || (self.last_bounty_stage >= stages_total && !world.in_hub)
        {
            self.bounty_queued = false;
            self.last_bounty_stage = 0;
            self.bounty_finished_cycle = true;
        }

        // Track Capture -> Exterminate mid-mission Lotus shift & extraction latch.
        let mut mid_mission_shift = false;
        let has_exterminate_zone = world.entities.iter().any(is_exterminate_zone_or_attack);
        let raw_extraction_unlocked =
            world.extraction_unlocked || world.entities.iter().any(is_extraction_unlock_entity);
        let has_capture_any = world
            .entities
            .iter()
            .any(|e| is_capture_live(e) || is_capture_downed(e));

        if has_capture_any && !has_exterminate_zone && !world.lotus_plan_changed_to_exterminate {
            self.saw_capture_target = true;
            self.last_capture_pos = nearest(world, |e| is_capture_downed(e) || is_capture_live(e)).map(|e| e.pos);
            self.capture_target_lost_at_s = None;
        }

        let fallback_exterminate = if self.saw_capture_target
            && !has_capture_any
            && !raw_extraction_unlocked
            && !self.extraction_latched
        {
            let lost_at = *self.capture_target_lost_at_s.get_or_insert(world.now_s);
            (world.now_s - lost_at) >= CAPTURE_TO_EXTERMINATE_FALLBACK_S
                && world.entities.iter().any(is_live_enemy)
        } else {
            false
        };

        if world.lotus_plan_changed_to_exterminate || has_exterminate_zone || fallback_exterminate {
            if self.saw_capture_target && !self.exterminate_latched {
                self.switched_from_capture = true;
                mid_mission_shift = true;
            }
            self.exterminate_latched = true;
            if world.lotus_plan_changed_to_exterminate || has_exterminate_zone {
                self.extraction_latched = false;
            }
        } else if raw_extraction_unlocked && !has_capture_any {
            self.extraction_latched = true;
        }

        let endless_quota_met = world.completed_rotations >= target_rotations;

        // ── P0..P7 Priority Cascade ──────────────────────────────────────────────────────────────
        let raw = self
            .eval_p0_ui_modal(world, cfg, target_rotations, configured_tier)
            .or_else(|| self.eval_p1_emergency_unblock(world))
            .or_else(|| self.eval_p2_carry_to_socket(world, endless_quota_met))
            .or_else(|| self.eval_p3_interact_objective(world))
            .or_else(|| self.eval_p4_chase_kill(world, has_exterminate_zone))
            .or_else(|| self.eval_p5_hold_or_clear_zone(world, endless_quota_met, target_rotations))
            .or_else(|| self.eval_p6_explore_bounty_stage(world, cfg, stages_total))
            .unwrap_or_else(|| self.eval_p7_extract(world));

        self.finalize_decision(
            raw,
            world,
            cfg,
            target_rotations,
            configured_tier,
            level_changed,
            mid_mission_shift,
        )
    }

    fn eval_p0_ui_modal(
        &mut self,
        world: &DirectorObservation,
        cfg: &DirectorConfig,
        target_rotations: u32,
        configured_tier: u8,
    ) -> Option<RawAtom> {
        match world.ui_modal {
            UiModalState::None => None,
            UiModalState::EndlessVote {
                completed_rotations,
            } => {
                let done = if completed_rotations > 0 {
                    completed_rotations
                } else {
                    world.completed_rotations
                };
                let (coords, modal_action, label) = if done < target_rotations {
                    (
                        VOTE_BATTLE_NORM,
                        ModalAction::VoteBattle {
                            completed_rotations: done,
                            target_rotations,
                        },
                        format!("Голосование: Сражаться ({done}/{target_rotations})"),
                    )
                } else {
                    (
                        VOTE_EXTRACT_NORM,
                        ModalAction::VoteExtract {
                            completed_rotations: done,
                            target_rotations,
                        },
                        format!("Голосование: Эвакуироваться ({done}/{target_rotations})"),
                    )
                };
                Some(RawAtom {
                    atom: TaskAtomKind::UiModalAndMinigame,
                    goal_pos: None,
                    interact_radius_m: None,
                    phase_label: label,
                    completed_rotations: done,
                    suppress_side_combat: true,
                    cursor_mode: CursorMode::AbsoluteUiCursor {
                        norm_x: coords[0],
                        norm_y: coords[1],
                        click_left: true,
                        click_right: false,
                    },
                    interact_gate: InteractGate::None,
                    interact_stop: None,
                    combat_stop: None,
                    modal_action,
                })
            }
            UiModalState::HubBountyBoard { bounty_tier } => {
                let tier = if cfg.bounty_tier != 1 && cfg.bounty_tier != 0 {
                    configured_tier
                } else if bounty_tier != 0 {
                    bounty_tier.clamp(1, 5)
                } else {
                    configured_tier
                };
                self.bounty_queued = true;
                self.bounty_finished_cycle = false;
                let (coords, modal_action, label) =
                    if self.bounty_board_selected_tier != Some(tier) {
                        self.bounty_board_selected_tier = Some(tier);
                        (
                            bounty_tier_slot_norm(tier),
                            ModalAction::SelectBountyTier { tier },
                            format!("Доска заказов: выбор тира {tier}"),
                        )
                    } else {
                        (
                            BOUNTY_CONFIRM_NORM,
                            ModalAction::ConfirmBounty { tier },
                            format!("Доска заказов: подтверждение тира {tier}"),
                        )
                    };
                Some(RawAtom {
                    atom: TaskAtomKind::UiModalAndMinigame,
                    goal_pos: None,
                    interact_radius_m: None,
                    phase_label: label,
                    completed_rotations: world.completed_rotations,
                    suppress_side_combat: true,
                    cursor_mode: CursorMode::AbsoluteUiCursor {
                        norm_x: coords[0],
                        norm_y: coords[1],
                        click_left: true,
                        click_right: false,
                    },
                    interact_gate: InteractGate::None,
                    interact_stop: None,
                    combat_stop: None,
                    modal_action,
                })
            }
            UiModalState::ConsoleHack {
                faction,
                ciphers_blocked,
            } => {
                let can_cipher = !ciphers_blocked && world.cipher_charges_available;
                let (coords, click_left, modal_action, label) = match cfg.hack_mode {
                    HackMode::AutoCipherWithFallback if can_cipher => (
                        HACK_CIPHER_BTN_NORM,
                        false,
                        ModalAction::PressCipherHotkey { faction },
                        "Взлом: Дешифратор [Y]".to_owned(),
                    ),
                    HackMode::AutoCipherWithFallback | HackMode::ManualSolverOnly => (
                        HACK_CENTER_NORM,
                        true,
                        ModalAction::ManualHackSolve { faction },
                        format!("Взлом: ручной солвер ({faction:?})"),
                    ),
                    HackMode::CipherOnly if can_cipher => (
                        HACK_CIPHER_BTN_NORM,
                        false,
                        ModalAction::PressCipherHotkey { faction },
                        "Взлом: Дешифратор [Y]".to_owned(),
                    ),
                    HackMode::CipherOnly => (
                        HACK_CIPHER_BTN_NORM,
                        false,
                        ModalAction::CipherBlocked { faction },
                        "Взлом: дешифратор заблокирован".to_owned(),
                    ),
                };
                Some(RawAtom {
                    atom: TaskAtomKind::UiModalAndMinigame,
                    goal_pos: None,
                    interact_radius_m: None,
                    phase_label: label,
                    completed_rotations: world.completed_rotations,
                    suppress_side_combat: true,
                    cursor_mode: CursorMode::AbsoluteUiCursor {
                        norm_x: coords[0],
                        norm_y: coords[1],
                        click_left,
                        click_right: false,
                    },
                    interact_gate: InteractGate::None,
                    interact_stop: None,
                    combat_stop: None,
                    modal_action,
                })
            }
        }
    }

    fn eval_p1_emergency_unblock(&mut self, world: &DirectorObservation) -> Option<RawAtom> {
        self.elevator_cooldowns.retain(|&(_, until)| until > world.now_s);
        self.plate_cooldowns.retain(|&(_, until)| until > world.now_s);
        if let Some(lockdown) = nearest(world, is_lockdown_console) {
            return Some(interact_atom(
                TaskAtomKind::EmergencyUnblock,
                lockdown.pos,
                2.4,
                "Блокировка: взлом тревоги [X]",
                world.completed_rotations,
                true,
                InteractGate::ConsoleOrElevator,
            ));
        }
        let elev = nearest(world, |e| {
            let explicit = is_elevator_panel(e);
            let nearby_ctrl = is_nearby_console_control(world, e);
            (explicit || nearby_ctrl)
                && !self
                    .elevator_cooldowns
                    .iter()
                    .any(|&(p, until)| {
                        until > world.now_s && (p[0] - e.pos[0]).hypot(p[2] - e.pos[2]) <= 3.5
                    })
        });
        if let Some(elev) = elev {
            // Once the player reaches a `door_control` / elevator panel and holds `[X]` for >= 0.7 s,
            // put that elevator shaft (XZ <= 3.5 m, ignoring vertical cabin travel) on a 12 s cooldown
            // so the bot rides the elevator cleanly and exits at the top instead of re-pressing it.
            let near_press = (world.player_pos[0] - elev.pos[0]).hypot(world.player_pos[2] - elev.pos[2]) <= 2.4
                && (world.player_pos[1] - elev.pos[1]).abs() <= 2.2;
            if near_press {
                match self.elevator_press_started {
                    Some((p, t0)) if (p[0] - elev.pos[0]).hypot(p[2] - elev.pos[2]) <= 3.5 => {
                        if world.now_s - t0 >= 0.7 {
                            self.elevator_cooldowns.push((elev.pos, world.now_s + 12.0));
                            self.elevator_press_started = None;
                            return None;
                        }
                    }
                    _ => {
                        self.elevator_press_started = Some((elev.pos, world.now_s));
                    }
                }
            } else {
                self.elevator_press_started = None;
            }
            return Some(interact_atom(
                TaskAtomKind::EmergencyUnblock,
                elev.pos,
                2.4,
                "Лифт / консоль: кнопка [X]",
                world.completed_rotations,
                true,
                InteractGate::ConsoleOrElevator,
            ));
        }
        self.elevator_press_started = None;
        if let Some(fdoor) = nearest(world, is_friendship_door) {
            return Some(interact_atom(
                TaskAtomKind::EmergencyUnblock,
                fdoor.pos,
                2.4,
                "Парная дверь: консоль [X]",
                world.completed_rotations,
                true,
                InteractGate::ConsoleOrElevator,
            ));
        }
        // Pass-through floor pressure plates (`FloorTriggerSpawner` / `FloorSquareTriggerSpawner`)
        // paired with a forward `DynamicNavmeshBridge` gate: walk over the plate (no `[X]` press),
        // then put it on a 20 s cooldown so the bot sprints straight through the opening gate.
        if let Some(plate) = nearest(world, |e| {
            is_blocking_pressure_plate(world, e)
                && !self.plate_cooldowns.iter().any(|&(p, until)| {
                    until > world.now_s && (p[0] - e.pos[0]).hypot(p[2] - e.pos[2]) <= 3.0
                })
        }) {
            let dxz = (world.player_pos[0] - plate.pos[0]).hypot(world.player_pos[2] - plate.pos[2]);
            let dy = (world.player_pos[1] - plate.pos[1]).abs();
            if dxz <= 1.35 && dy <= 1.8 {
                self.plate_cooldowns.push((plate.pos, world.now_s + 20.0));
                return None;
            }
            return Some(RawAtom {
                atom: TaskAtomKind::EmergencyUnblock,
                goal_pos: Some(plate.pos),
                interact_radius_m: None,
                phase_label: "Нажимная плита: открыть проход".to_owned(),
                completed_rotations: world.completed_rotations,
                suppress_side_combat: true,
                cursor_mode: CursorMode::Relative3DCamera,
                interact_gate: InteractGate::None,
                interact_stop: None,
                combat_stop: None,
                modal_action: ModalAction::None,
            });
        }
        None
    }

    fn eval_p2_carry_to_socket(
        &self,
        world: &DirectorObservation,
        endless_quota_met: bool,
    ) -> Option<RawAtom> {
        let held = world.carrying.or_else(|| {
            world
                .carrying_item
                .then_some(CarryItemKind::DataMass)
        });

        if let Some(item) = held {
            if endless_quota_met && item.is_endless_item() {
                return None;
            }
            if let Some(socket) = nearest(world, |e| is_socket_for_item(e, Some(item))) {
                return Some(interact_atom(
                    TaskAtomKind::CarryToSocket,
                    socket.pos,
                    2.6,
                    format!("Доставка {item:?} к разъёму [X]"),
                    world.completed_rotations,
                    false,
                    InteractGate::ConsoleOrElevator,
                ));
            }
            return None;
        }

        // Empty-handed: find a waiting socket (or marked objective pickup) and pick up matching carryable first.
        for item in [
            CarryItemKind::DataMass,
            CarryItemKind::CoolantCanister,
            CarryItemKind::PowerCell,
            CarryItemKind::VoidKey,
            CarryItemKind::Amphora,
        ] {
            if endless_quota_met && item.is_endless_item() {
                continue;
            }
            let pickup = nearest(world, |e| is_pickup_for_item(e, item));
            let Some(p) = pickup else { continue };
            let socket_waiting = world
                .entities
                .iter()
                .any(|e| is_socket_for_item(e, Some(item)));
            if socket_waiting || p.has_cat("objectives") || p.has_cat("carry_pickup") {
                return Some(interact_atom(
                    TaskAtomKind::CarryToSocket,
                    p.pos,
                    2.4,
                    format!("Подбор {item:?} [X]"),
                    world.completed_rotations,
                    false,
                    InteractGate::ConsoleOrElevator,
                ));
            }
        }
        None
    }

    fn eval_p3_interact_objective(&self, world: &DirectorObservation) -> Option<RawAtom> {
        // 1. Downed Capture target (`[X]` channel with `suppress_side_combat = true`).
        if !self.extraction_latched {
            if let Some(downed) = nearest(world, is_capture_downed) {
                return Some(interact_atom(
                    TaskAtomKind::InteractObjective,
                    downed.pos,
                    2.30,
                    "Захват: захватить цель [X]",
                    world.completed_rotations,
                    true,
                    InteractGate::CaptureTarget,
                ));
            }
        }

        // 2. Survival Life Support capsule when oxygen `< 45%`.
        if world
            .life_support_pct
            .is_some_and(|pct| pct < LIFE_SUPPORT_CRITICAL_PCT)
        {
            if let Some(capsule) = nearest(world, is_life_support_capsule) {
                return Some(interact_atom(
                    TaskAtomKind::InteractObjective,
                    capsule.pos,
                    2.5,
                    "Выживание: капсула СЖО [X]",
                    world.completed_rotations,
                    true,
                    InteractGate::ConsoleOrElevator,
                ));
            }
        }

        // 3. Rescue prison consoles, Spy vault consoles, Sabotage / Exolizer objective consoles.
        if let Some(console) = nearest(world, is_objective_console) {
            return Some(interact_atom(
                TaskAtomKind::InteractObjective,
                console.pos,
                2.4,
                "Цель: взаимодействие с консолью [X]",
                world.completed_rotations,
                true,
                InteractGate::ConsoleOrElevator,
            ));
        }

        None
    }

    fn eval_p4_chase_kill(
        &self,
        world: &DirectorObservation,
        has_exterminate_zone: bool,
    ) -> Option<RawAtom> {
        // 1. Disruption Demolisher (highest kill priority before it reaches conduit).
        if let Some(demo) = nearest(world, is_demolisher) {
            return Some(chase_atom(
                demo.pos,
                "Сбой: уничтожить Разрушителя",
                world.completed_rotations,
                false,
            ));
        }

        // 2. Live Capture target (before downed).
        if !self.extraction_latched {
            if let Some(cap) = nearest(world, is_capture_live) {
                return Some(chase_atom(
                    cap.pos,
                    "Захват: преследование цели",
                    world.completed_rotations,
                    true,
                ));
            }
        }

        // 3. Assassination boss or Sabotage destructible reactor core / hive.
        if let Some(boss) = nearest(world, |e| is_boss_target(e) || is_destructible_objective(e)) {
            return Some(chase_atom(
                boss.pos,
                "Цель: ликвидация босса / ядра",
                world.completed_rotations,
                false,
            ));
        }

        // 4. Exterminate (or Lotus mid-mission Exterminate conversion / Bounty kill stage).
        let kill_phase_active =
            has_exterminate_zone || (self.exterminate_latched && !self.extraction_latched);
        if kill_phase_active {
            if let Some(enemy) = nearest(world, is_live_enemy) {
                return Some(chase_atom(
                    enemy.pos,
                    "Зачистка: ближайший враг",
                    world.completed_rotations,
                    false,
                ));
            }
            if let Some(zone) = nearest(world, is_exterminate_zone_or_attack) {
                return Some(chase_atom(
                    zone.pos,
                    "Зачистка: маркер зоны врагов",
                    world.completed_rotations,
                    false,
                ));
            }
        }

        None
    }

    fn eval_p5_hold_or_clear_zone(
        &self,
        world: &DirectorObservation,
        endless_quota_met: bool,
        target_rotations: u32,
    ) -> Option<RawAtom> {
        // 1. Non-endless active hold zones (Mobile Defense active terminal, Bounty area defense, Reactor defense).
        if let Some(zone) = nearest(world, is_non_endless_hold_zone) {
            return Some(hold_atom(
                zone.pos,
                "Удержание зоны цели",
                world.completed_rotations,
            ));
        }

        // 2. Endless hold zones (Defense, Interception, Excavation, Survival, Disruption, Void modes)
        //    stay active strictly while `completed_rotations < target_rotations`.
        if !endless_quota_met {
            // Interception: prioritize neutral/enemy uncaptured towers before already-held towers.
            if let Some(uncaptured) = nearest(world, is_uncaptured_interception_tower) {
                return Some(hold_atom(
                    uncaptured.pos,
                    format!(
                        "Перехват: захват башни ({}/{target_rotations})",
                        world.completed_rotations
                    ),
                    world.completed_rotations,
                ));
            }
            if let Some(zone) = nearest(world, is_endless_hold_zone) {
                return Some(hold_atom(
                    zone.pos,
                    format!(
                        "Удержание точки ({}/{target_rotations})",
                        world.completed_rotations
                    ),
                    world.completed_rotations,
                ));
            }
        }

        // 3. Post-Capture Lotus dialogue hold (< 11 s before extraction unlocks or Lotus converts to Exterminate).
        if self.saw_capture_target && !self.extraction_latched && !self.exterminate_latched {
            if let Some(hold_pos) = self.last_capture_pos {
                return Some(hold_atom(
                    hold_pos,
                    "Захват: ожидание директивы Лотус",
                    world.completed_rotations,
                ));
            }
        }

        None
    }

    fn eval_p6_explore_bounty_stage(
        &self,
        world: &DirectorObservation,
        cfg: &DirectorConfig,
        stages_total: u8,
    ) -> Option<RawAtom> {
        // 1. Inside Social Hub (Cetus / Fortuna / Necralisk):
        //    - If bounty already queued -> walk into Hub Gate / Airlock.
        //    - Else if auto_accept_hub_bounty -> walk to Hub Bounty NPC (`ConversationAction`).
        if world.in_hub {
            if self.bounty_queued {
                if let Some(gate) = nearest(world, is_hub_gate) {
                    return Some(RawAtom {
                        atom: TaskAtomKind::ExploreBountyStage,
                        goal_pos: Some(gate.pos),
                        interact_radius_m: Some(3.5),
                        phase_label: "Хаб: переход в шлюз открытого мира".to_owned(),
                        completed_rotations: world.completed_rotations,
                        suppress_side_combat: true,
                        cursor_mode: CursorMode::Relative3DCamera,
                        interact_gate: InteractGate::None,
                        interact_stop: None,
                        combat_stop: None,
                        modal_action: ModalAction::None,
                    });
                }
            } else if cfg.auto_accept_hub_bounty {
                if let Some(npc) = nearest(world, is_bounty_npc) {
                    return Some(interact_atom(
                        TaskAtomKind::ExploreBountyStage,
                        npc.pos,
                        2.6,
                        "Хаб: подход к NPC заказов [X]",
                        world.completed_rotations,
                        true,
                        InteractGate::ConsoleOrElevator,
                    ));
                }
            }
        }

        // 2. Active Open-World Bounty stage (`1..=5`) search / cache sweep / escort.
        if let Some(stage_marker) = nearest(world, is_bounty_explore_marker) {
            let stg = world.bounty_stage.max(1);
            return Some(RawAtom {
                atom: TaskAtomKind::ExploreBountyStage,
                goal_pos: Some(stage_marker.pos),
                interact_radius_m: None,
                phase_label: format!("Заказ: поиск этапа {stg}/{stages_total}"),
                completed_rotations: world.completed_rotations,
                suppress_side_combat: false,
                cursor_mode: CursorMode::Relative3DCamera,
                interact_gate: InteractGate::None,
                interact_stop: None,
                combat_stop: None,
                modal_action: ModalAction::None,
            });
        }

        // 3. Stage 5 completed in Open-World: re-queue at Field Bounty NPC (or return to Hub Gate) if `bounty_repeat`.
        if (world.bounty_completed || self.bounty_finished_cycle)
            && !self.bounty_queued
            && cfg.bounty_repeat
        {
            if let Some(field_npc) = nearest(world, is_bounty_npc) {
                return Some(interact_atom(
                    TaskAtomKind::ExploreBountyStage,
                    field_npc.pos,
                    2.6,
                    "Открытый мир: новый заказ у полевого NPC [X]",
                    world.completed_rotations,
                    true,
                    InteractGate::ConsoleOrElevator,
                ));
            }
            if let Some(gate) = nearest(world, is_hub_gate) {
                return Some(RawAtom {
                    atom: TaskAtomKind::ExploreBountyStage,
                    goal_pos: Some(gate.pos),
                    interact_radius_m: Some(3.5),
                    phase_label: "Открытый мир: возврат в шлюз хаба за заказом".to_owned(),
                    completed_rotations: world.completed_rotations,
                    suppress_side_combat: false,
                    cursor_mode: CursorMode::Relative3DCamera,
                    interact_gate: InteractGate::None,
                    interact_stop: None,
                    combat_stop: None,
                    modal_action: ModalAction::None,
                });
            }
        }

        None
    }

    fn eval_p7_extract(&self, world: &DirectorObservation) -> RawAtom {
        let exit = nearest(world, |e| is_exit_entity(e) || (!world.in_hub && is_hub_gate(e)));
        RawAtom {
            atom: TaskAtomKind::Extract,
            goal_pos: exit.map(|e| e.pos),
            interact_radius_m: None,
            phase_label: if exit.is_some() {
                "Эвакуация".to_owned()
            } else {
                "Ожидание маркера эвакуации".to_owned()
            },
            completed_rotations: world.completed_rotations,
            suppress_side_combat: true,
            cursor_mode: CursorMode::Relative3DCamera,
            interact_gate: InteractGate::None,
            interact_stop: None,
            combat_stop: None,
            modal_action: ModalAction::None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn finalize_decision(
        &mut self,
        raw: RawAtom,
        world: &DirectorObservation,
        cfg: &DirectorConfig,
        target_rotations: u32,
        configured_tier: u8,
        level_changed: bool,
        mid_mission_shift: bool,
    ) -> DirectorDecision {
        let atom_changed = self.last_atom.is_some_and(|prev| prev != raw.atom);
        let gate_changed = self.last_atom.is_some() && self.last_interact_gate != raw.interact_gate;
        let stop_shifted = match (self.last_interact_stop, raw.interact_stop) {
            (Some(a), Some(b)) => d3(a, b) > 3.5,
            (Some(_), None) | (None, Some(_)) => self.last_atom.is_some(),
            (None, None) => false,
        };
        let reset_local_stop_gates =
            level_changed || mid_mission_shift || atom_changed || gate_changed || stop_shifted;
        if atom_changed || mid_mission_shift {
            self.objective_shifts += 1;
        }

        self.last_atom = Some(raw.atom);
        self.last_interact_gate = raw.interact_gate;
        self.last_interact_stop = raw.interact_stop;

        DirectorDecision {
            directive: TaskDirective {
                atom: raw.atom,
                goal_pos: raw.goal_pos,
                interact_radius_m: raw.interact_radius_m,
                phase_label: raw.phase_label,
                target_rotations,
                completed_rotations: raw.completed_rotations,
                hack_mode: cfg.hack_mode,
                bounty_tier: configured_tier,
                ui_modal: world.ui_modal,
                suppress_side_combat: raw.suppress_side_combat,
            },
            cursor_mode: raw.cursor_mode,
            interact_gate: raw.interact_gate,
            interact_stop: raw.interact_stop,
            combat_stop: raw.combat_stop,
            modal_action: raw.modal_action,
            reset_local_stop_gates,
            preserve_session_pits: true,
        }
    }
}

struct RawAtom {
    atom: TaskAtomKind,
    goal_pos: Option<[f32; 3]>,
    interact_radius_m: Option<f32>,
    phase_label: String,
    completed_rotations: u32,
    suppress_side_combat: bool,
    cursor_mode: CursorMode,
    interact_gate: InteractGate,
    interact_stop: Option<[f32; 3]>,
    combat_stop: Option<[f32; 3]>,
    modal_action: ModalAction,
}

fn interact_atom(
    atom: TaskAtomKind,
    pos: [f32; 3],
    radius_m: f32,
    label: impl Into<String>,
    completed_rotations: u32,
    suppress_side_combat: bool,
    gate: InteractGate,
) -> RawAtom {
    RawAtom {
        atom,
        goal_pos: Some(pos),
        interact_radius_m: Some(radius_m),
        phase_label: label.into(),
        completed_rotations,
        suppress_side_combat,
        cursor_mode: CursorMode::Relative3DCamera,
        interact_gate: gate,
        interact_stop: Some(pos),
        combat_stop: None,
        modal_action: ModalAction::None,
    }
}

fn chase_atom(
    pos: [f32; 3],
    label: impl Into<String>,
    completed_rotations: u32,
    suppress_side_combat: bool,
) -> RawAtom {
    RawAtom {
        atom: TaskAtomKind::ChaseKill,
        goal_pos: Some(pos),
        interact_radius_m: None,
        phase_label: label.into(),
        completed_rotations,
        suppress_side_combat,
        cursor_mode: CursorMode::Relative3DCamera,
        interact_gate: InteractGate::None,
        interact_stop: None,
        combat_stop: Some(pos),
        modal_action: ModalAction::None,
    }
}

fn hold_atom(pos: [f32; 3], label: impl Into<String>, completed_rotations: u32) -> RawAtom {
    RawAtom {
        atom: TaskAtomKind::HoldOrClearZone,
        goal_pos: Some(pos),
        interact_radius_m: None,
        phase_label: label.into(),
        completed_rotations,
        suppress_side_combat: false,
        cursor_mode: CursorMode::Relative3DCamera,
        interact_gate: InteractGate::None,
        interact_stop: None,
        combat_stop: None,
        modal_action: ModalAction::None,
    }
}

fn nearest<F>(world: &DirectorObservation, pred: F) -> Option<&SensedEntity>
where
    F: Fn(&SensedEntity) -> bool,
{
    world
        .entities
        .iter()
        .filter(|e| pred(e))
        .min_by(|a, b| d3(world.player_pos, a.pos).total_cmp(&d3(world.player_pos, b.pos)))
}

// ── Entity & Marker Predicates Across All Warframe Mission Types ─────────────────────────────────

fn is_exit_entity(e: &SensedEntity) -> bool {
    e.has_cat("exit_pad") || e.has_type("ExitMarkerInfo")
}

fn is_extraction_unlock_entity(e: &SensedEntity) -> bool {
    e.has_cat("extraction_unlocked")
        || e.has_type("NewExtractionMarker")
        || (e.has_cat("objectives") && is_exit_entity(e))
}

fn is_lockdown_console(e: &SensedEntity) -> bool {
    e.has_cat("lockdown")
        || e.has_cat("alarm_console")
        || e.has_type("PanicButtonMarkerInfo")
        || e.has_type("SecurityHackMarkerInfo")
}

fn is_elevator_panel(e: &SensedEntity) -> bool {
    e.has_cat("elevator")
        || e.has_type("ElevatorUpMarkerInfo")
        || e.has_type("ElevatorDownMarkerInfo")
        || e.contains_ci("ElevatorCall")
        || e.contains_ci("ElevatorSwitch")
}

/// Matches explicit Warframe elevator control panels (`ElevatorButton`/`ElevatorPanel`/`ElevatorControl`)
/// on the same floor, OR a `door_control` switch (`ReplicatedHitSwitch`) when the active HUD Waypoint
/// itself points directly into the elevator cabin (`<= 5.5 m` from the switch). Generic side-corridor
/// Void laser traps / alarm panels are never within `5.5 m` of the HUD Waypoint and never hijack routing.
fn is_nearby_console_control(world: &DirectorObservation, e: &SensedEntity) -> bool {
    let dxz = (world.player_pos[0] - e.pos[0]).hypot(world.player_pos[2] - e.pos[2]);
    let dy = (world.player_pos[1] - e.pos[1]).abs();
    if dy > 2.5 {
        return false;
    }
    let is_elevator_ctrl = e.contains_ci("ElevatorButton")
        || e.contains_ci("ElevatorPanel")
        || e.contains_ci("ElevatorControl");
    if is_elevator_ctrl {
        return dxz <= 10.0;
    }
    if e.has_cat("door_control") && dxz <= 14.0 {
        if let Some(wp) = world.hud_waypoint {
            if d3(wp, e.pos) <= 5.5 {
                return true;
            }
            // Outer elevator call switch outside a closed shaft door (repro `tas_1796286029451`):
            // `hud_waypoint` sits inside the elevator shaft (`<= 10.5 m` from the switch and
            // `<= 14 m` from the player on the same elevator floor), while side-corridor laser
            // traps / alarm panels sit far from `hud_waypoint` (`> 10.5 m`).
            let player_to_wp_xz = (world.player_pos[0] - wp[0]).hypot(world.player_pos[2] - wp[2]);
            let wp_dy = (wp[1] - world.player_pos[1]).abs();
            if d3(wp, e.pos) <= 10.5 && dxz <= 10.0 && player_to_wp_xz <= 14.0 && wp_dy <= 4.5 {
                return true;
            }
        }
    }
    false
}

fn is_friendship_door(e: &SensedEntity) -> bool {
    e.has_cat("friendship_door")
        || e.has_type("FriendshipDoorMarkerInfo")
        || e.contains_ci("FriendshipDoor")
        || e.contains_ci("CoopDoor")
}

/// Matches a pass-through floor pressure plate (`FloorTriggerSpawner` / `FloorSquareTriggerSpawner`)
/// on the player's floor (`<= 12 m` XZ) that is paired with a `DynamicNavmeshBridge` (`<= 9.5 m`)
/// still ahead of the player toward `hud_waypoint`. Optional side-corridor trap plates without a
/// paired `DynamicNavmeshBridge` (or behind an already-passed gate) are ignored.
fn is_blocking_pressure_plate(world: &DirectorObservation, e: &SensedEntity) -> bool {
    let is_plate = e.has_cat("floor_switch")
        || e.has_type("FloorTriggerSpawner")
        || e.has_type("FloorSquareTriggerSpawner");
    if !is_plate {
        return false;
    }
    let dxz = (world.player_pos[0] - e.pos[0]).hypot(world.player_pos[2] - e.pos[2]);
    let dy = (world.player_pos[1] - e.pos[1]).abs();
    if dxz > 12.0 || dy > 2.5 {
        return false;
    }
    world.entities.iter().any(|b| {
        let is_bridge = b.has_cat("navmesh_bridge") || b.has_type("DynamicNavmeshBridge");
        if !is_bridge || d3(e.pos, b.pos) > 9.5 {
            return false;
        }
        match world.hud_waypoint {
            Some(wp) => {
                let d_bridge = d3(b.pos, wp);
                let d_player = d3(world.player_pos, wp);
                let d_plate = d3(e.pos, wp);
                d_bridge <= d_player + 2.5 && d_bridge <= d_plate + 2.0
            }
            None => true,
        }
    })
}

fn is_pickup_for_item(e: &SensedEntity, item: CarryItemKind) -> bool {
    match item {
        CarryItemKind::DataMass => {
            e.contains_ci("DataMass")
                && !e.contains_ci("Socket")
                && !e.contains_ci("Console")
        }
        CarryItemKind::PowerCell => {
            e.contains_ci("PowerCell") || e.contains_ci("EnergyCellPickup")
        }
        CarryItemKind::VoidKey => {
            e.contains_ci("VoidKey") || e.contains_ci("ConduitKey") || e.contains_ci("VitoplastPickup")
        }
        CarryItemKind::CoolantCanister => {
            e.contains_ci("CoolantCanister") || e.contains_ci("FuelCell") || e.contains_ci("CoolantCell")
        }
        CarryItemKind::Amphora => e.contains_ci("Amphora"),
    }
}

fn is_socket_for_item(e: &SensedEntity, item: Option<CarryItemKind>) -> bool {
    if e.has_cat("carry_socket") {
        return true;
    }
    match item {
        Some(CarryItemKind::DataMass) => {
            e.contains_ci("MobileDefenseConsole")
                || e.contains_ci("DeceptionCore")
                || e.contains_ci("DataMassSocket")
                || e.contains_ci("TerminalSocket")
        }
        Some(CarryItemKind::PowerCell) => {
            e.has_cat("excavator_needs_power")
                || e.contains_ci("ExcavatorNeedsPower")
                || e.contains_ci("PowerSocket")
        }
        Some(CarryItemKind::VoidKey) => {
            e.contains_ci("DisruptionConduit")
                || e.contains_ci("ArtifactConduit")
                || e.contains_ci("ConduitSocket")
                || e.contains_ci("VitoplastRupture")
        }
        Some(CarryItemKind::CoolantCanister) => {
            e.contains_ci("SabotageSocket")
                || e.contains_ci("CoolantSocket")
                || e.contains_ci("FuelPort")
                || e.contains_ci("ReactorPort")
        }
        Some(CarryItemKind::Amphora) => {
            e.contains_ci("AlchemyCrucible") || e.contains_ci("CrucibleSocket")
        }
        None => false,
    }
}

fn is_capture_downed(e: &SensedEntity) -> bool {
    e.has_cat("capture_downed")
        || e.has_type("CaptureTargetObjectiveNoKillMarker")
        || e.contains_ci("CaptureTargetDowned")
}

fn is_capture_live(e: &SensedEntity) -> bool {
    !is_capture_downed(e) && e.contains_ci("CaptureTarget")
}

fn is_life_support_capsule(e: &SensedEntity) -> bool {
    e.has_cat("life_support")
        || e.contains_ci("LifeSupportCapsule")
        || e.contains_ci("LifeSupportTower")
        || e.contains_ci("SurvivalLifeSupportMarker")
}

fn is_objective_console(e: &SensedEntity) -> bool {
    e.has_cat("rescue_console")
        || e.has_cat("spy_console")
        || e.has_cat("interact_objective")
        || e.contains_ci("RescuePrisonConsole")
        || e.contains_ci("PrisonDoorConsole")
        || e.contains_ci("RescueMarkerInfo")
        || e.contains_ci("SpyVaultConsole")
        || e.contains_ci("DataVaultConsole")
        || e.contains_ci("SpyMarkerInfo")
        || e.contains_ci("SabotageConsole")
        || e.contains_ci("ReactorConsole")
        || e.contains_ci("ExolizerPurge")
}

fn is_demolisher(e: &SensedEntity) -> bool {
    e.has_cat("demolisher") || e.contains_ci("Demolisher") || e.contains_ci("Demolyst")
}

fn is_boss_target(e: &SensedEntity) -> bool {
    e.has_cat("boss")
        || e.has_cat("assassination_target")
        || e.contains_ci("AssassinationBoss")
        || e.contains_ci("BossMarkerInfo")
        || e.contains_ci("AssassinateTarget")
}

fn is_destructible_objective(e: &SensedEntity) -> bool {
    e.has_cat("destroy_objective")
        || e.contains_ci("ReactorCoreTarget")
        || e.contains_ci("SabotageCoreTarget")
        || e.contains_ci("InfestedHive")
}

fn is_exterminate_zone_or_attack(e: &SensedEntity) -> bool {
    !is_capture_live(e)
        && !is_capture_downed(e)
        && (e.has_type("EnemyZoneMarkerInfo")
            || e.has_type("AttackMarkerInfo")
            || e.has_cat("kill_objective"))
}

fn is_live_enemy(e: &SensedEntity) -> bool {
    e.has_cat("enemies")
}

fn is_non_endless_hold_zone(e: &SensedEntity) -> bool {
    e.has_cat("mobile_defense_active")
        || e.has_cat("bounty_hold_zone")
        || e.contains_ci("MobileDefenseActive")
        || e.contains_ci("TerminalDefendMarker")
        || e.contains_ci("BountyDefendZone")
        || e.contains_ci("AreaControlMarker")
        || e.contains_ci("DefendReactorMarker")
}

fn is_uncaptured_interception_tower(e: &SensedEntity) -> bool {
    e.contains_ci("UncapturedTower") || e.contains_ci("EnemyTowerMarker")
}

fn is_endless_hold_zone(e: &SensedEntity) -> bool {
    e.has_cat("defense_pod")
        || e.has_cat("interception_tower")
        || e.has_cat("excavation_drill")
        || e.has_cat("survival_zone")
        || e.has_cat("endless_hold_zone")
        || e.contains_ci("DefenseCryopod")
        || e.contains_ci("CryopodMarkerInfo")
        || e.contains_ci("InterceptionTower")
        || e.contains_ci("TerritoryTower")
        || e.contains_ci("ExcavationDrill")
        || e.contains_ci("ExcavatorSite")
        || e.contains_ci("SurvivalZone")
        || e.contains_ci("ExolizerZone")
        || e.contains_ci("ActiveConduitZone")
        || e.contains_ci("VoidFloodZone")
}

fn is_bounty_npc(e: &SensedEntity) -> bool {
    e.has_cat("hub_bounty_npc")
        || e.has_cat("field_bounty_npc")
        || e.has_cat("bounty_npc")
        || e.contains_ci("BountyNpc")
        || e.contains_ci("ConversationAction")
        || e.contains_ci("Konzu")
        || e.contains_ci("Eudico")
        || e.contains_ci("MotherBounty")
}

fn is_hub_gate(e: &SensedEntity) -> bool {
    e.has_cat("hub_gate")
        || e.contains_ci("CetusGate")
        || e.contains_ci("FortunaElevatorGate")
        || e.contains_ci("NecraliskGate")
        || e.contains_ci("LandscapeGate")
        || e.contains_ci("HubGate")
}

fn is_bounty_explore_marker(e: &SensedEntity) -> bool {
    e.has_cat("bounty_search")
        || e.has_cat("bounty_stage")
        || e.contains_ci("BountySearchArea")
        || e.contains_ci("SupplyCacheMarker")
        || e.contains_ci("CacheRadiusMarker")
        || e.contains_ci("DroneEscortMarker")
        || e.contains_ci("BountyStageMarker")
}

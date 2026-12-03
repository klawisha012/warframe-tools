//! Deterministic 2-tier `GuardOrchestrator` (`SafetySession -> Transition -> ActionNavigation`)
//! and isolated `GuardWorker` trait (ADR-0022). Pure domain logic with zero OS/Win32/FS imports.

pub mod navigation;
pub mod safety;

use serde::{Deserialize, Serialize};

use crate::air_field::RespawnPit;
use crate::guards::navigation::{
    BallisticArcGuard, ClosedDoorGuard, PreAlignGuard, RespawnPitGuard, StuckGuard,
};
use crate::guards::safety::{
    AttachGuard, CinematicGuard, DesyncGuard, DownedGuard, FocusGuard, NullifierGuard,
};

// Integration Wiring: replace with wf_proto::workers::*
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuardTier {
    SafetySession,
    Transition,
    ActionNavigation,
}

// Integration Wiring: replace with wf_proto::workers::*
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuardVerdict {
    Allow,
    Constrain {
        guard: String,
        allow_abilities: bool,
        sprint_only: bool,
        reason: String,
    },
    Deny {
        guard: String,
        reason: String,
    },
    Override {
        guard: String,
        action: GuardOverrideAction,
        reason: String,
    },
}

// Integration Wiring: replace with wf_proto::workers::*
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuardOverrideAction {
    ReleaseAll,
    HoldRevive,
    SkipCinematic,
    ExitFlightOrOperator,
    TriggerEscape,
}

/// Snapshot of pure domain state evaluated by [`GuardWorker`]s on each tick.
#[derive(Clone, Debug, PartialEq)]
pub struct GuardContext {
    pub window_focused: bool,
    pub process_attached: bool,
    pub is_downed: bool,
    pub in_cinematic: bool,
    pub in_nullifier_bubble: bool,
    pub mode_desynced: bool,
    pub arc_blocked: bool,
    pub landing_has_support: bool,
    pub closed_door_within_m: Option<f32>,
    pub proposed_landing: Option<[f32; 3]>,
    pub respawn_pits: Vec<RespawnPit>,
    pub requires_pre_align: bool,
    pub camera_angular_error_rad: f32,
    pub stuck_duration_s: f32,
    pub hold_zone_exempt_stuck: bool,
    pub near_goal: bool,
}

impl Default for GuardContext {
    fn default() -> Self {
        Self {
            window_focused: true,
            process_attached: true,
            is_downed: false,
            in_cinematic: false,
            in_nullifier_bubble: false,
            mode_desynced: false,
            arc_blocked: false,
            landing_has_support: true,
            closed_door_within_m: None,
            proposed_landing: None,
            respawn_pits: Vec::new(),
            requires_pre_align: false,
            camera_angular_error_rad: 0.0,
            stuck_duration_s: 0.0,
            hold_zone_exempt_stuck: false,
            near_goal: false,
        }
    }
}

pub trait GuardWorker: Send + Sync {
    fn name(&self) -> &str;
    fn tier(&self) -> GuardTier;
    fn evaluate(&self, ctx: &GuardContext) -> GuardVerdict;
}

/// Evaluates registered [`GuardWorker`]s in strict tier order:
/// `SafetySession -> Transition -> ActionNavigation`.
#[derive(Default)]
pub struct GuardOrchestrator {
    guards: Vec<Box<dyn GuardWorker>>,
}

impl GuardOrchestrator {
    const TIER_ORDER: [GuardTier; 3] = [
        GuardTier::SafetySession,
        GuardTier::Transition,
        GuardTier::ActionNavigation,
    ];

    pub fn new() -> Self {
        Self { guards: Vec::new() }
    }

    pub fn with_default_guards() -> Self {
        let mut orch = Self::new();
        // Tier 1: SafetySession
        orch.register(Box::new(FocusGuard));
        orch.register(Box::new(AttachGuard));
        orch.register(Box::new(DownedGuard));
        orch.register(Box::new(CinematicGuard));
        orch.register(Box::new(DesyncGuard));
        orch.register(Box::new(NullifierGuard));
        // Tier 3: ActionNavigation
        orch.register(Box::new(BallisticArcGuard));
        orch.register(Box::new(RespawnPitGuard));
        orch.register(Box::new(PreAlignGuard::default()));
        orch.register(Box::new(ClosedDoorGuard::default()));
        orch.register(Box::new(StuckGuard::default()));
        orch
    }

    pub fn register(&mut self, guard: Box<dyn GuardWorker>) {
        self.guards.push(guard);
    }

    pub fn evaluate(&self, ctx: &GuardContext) -> GuardVerdict {
        let mut merged_constrain: Option<(String, bool, bool, String)> = None;

        for tier in Self::TIER_ORDER {
            let mut tier_deny: Option<GuardVerdict> = None;

            for guard in self.guards.iter().filter(|g| g.tier() == tier) {
                match guard.evaluate(ctx) {
                    GuardVerdict::Allow => {}
                    verdict @ GuardVerdict::Override { .. } => return verdict,
                    verdict @ GuardVerdict::Deny { .. } => {
                        if tier_deny.is_none() {
                            tier_deny = Some(verdict);
                        }
                    }
                    GuardVerdict::Constrain {
                        guard: name,
                        allow_abilities,
                        sprint_only,
                        reason,
                    } => {
                        merged_constrain = Some(match merged_constrain {
                            None => (name, allow_abilities, sprint_only, reason),
                            Some((mut g_acc, a_acc, s_acc, mut r_acc)) => {
                                g_acc.push('+');
                                g_acc.push_str(&name);
                                r_acc.push_str("; ");
                                r_acc.push_str(&reason);
                                (g_acc, a_acc && allow_abilities, s_acc || sprint_only, r_acc)
                            }
                        });
                    }
                }
            }

            if let Some(deny) = tier_deny {
                return deny;
            }
        }

        match merged_constrain {
            Some((guard, allow_abilities, sprint_only, reason)) => GuardVerdict::Constrain {
                guard,
                allow_abilities,
                sprint_only,
                reason,
            },
            None => GuardVerdict::Allow,
        }
    }
}

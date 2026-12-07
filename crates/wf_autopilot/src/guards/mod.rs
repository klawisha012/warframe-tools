//! Deterministic session safety `GuardOrchestrator` (`SafetySession` tier)
//! and isolated `GuardWorker` trait (ADR-0022 / ADR-0028). Pure domain logic with zero OS/Win32/FS imports.

pub mod safety;

use crate::guards::safety::{
    AttachGuard, CinematicGuard, DesyncGuard, DownedGuard, FocusGuard, NullifierGuard,
};

pub use wf_proto::workers::{GuardOverrideAction, GuardTier, GuardVerdict};

/// Snapshot of pure domain session state evaluated by [`GuardWorker`]s on each tick.
#[derive(Clone, Debug, PartialEq)]
pub struct GuardContext {
    pub window_focused: bool,
    pub process_attached: bool,
    pub is_downed: bool,
    pub in_cinematic: bool,
    pub in_nullifier_bubble: bool,
    pub mode_desynced: bool,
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

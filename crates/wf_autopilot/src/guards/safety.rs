//! Tier 1 (`SafetySession`) guards: window focus, process attach, downed/revive,
//! cinematic skip, nullifier bubble, and locomotion mode desync.

use crate::guards::{GuardContext, GuardOverrideAction, GuardTier, GuardVerdict, GuardWorker};

pub struct FocusGuard;

impl GuardWorker for FocusGuard {
    fn name(&self) -> &str {
        "focus"
    }

    fn tier(&self) -> GuardTier {
        GuardTier::SafetySession
    }

    fn evaluate(&self, ctx: &GuardContext) -> GuardVerdict {
        if !ctx.window_focused {
            return GuardVerdict::Override {
                guard: self.name().into(),
                action: GuardOverrideAction::ReleaseAll,
                reason: "game window unfocused".into(),
            };
        }
        GuardVerdict::Allow
    }
}

pub struct AttachGuard;

impl GuardWorker for AttachGuard {
    fn name(&self) -> &str {
        "attach"
    }

    fn tier(&self) -> GuardTier {
        GuardTier::SafetySession
    }

    fn evaluate(&self, ctx: &GuardContext) -> GuardVerdict {
        if !ctx.process_attached {
            return GuardVerdict::Override {
                guard: self.name().into(),
                action: GuardOverrideAction::ReleaseAll,
                reason: "process detached".into(),
            };
        }
        GuardVerdict::Allow
    }
}

pub struct DownedGuard;

impl GuardWorker for DownedGuard {
    fn name(&self) -> &str {
        "downed"
    }

    fn tier(&self) -> GuardTier {
        GuardTier::SafetySession
    }

    fn evaluate(&self, ctx: &GuardContext) -> GuardVerdict {
        if ctx.is_downed {
            return GuardVerdict::Override {
                guard: self.name().into(),
                action: GuardOverrideAction::HoldRevive,
                reason: "player downed".into(),
            };
        }
        GuardVerdict::Allow
    }
}

pub struct CinematicGuard;

impl GuardWorker for CinematicGuard {
    fn name(&self) -> &str {
        "cinematic"
    }

    fn tier(&self) -> GuardTier {
        GuardTier::SafetySession
    }

    fn evaluate(&self, ctx: &GuardContext) -> GuardVerdict {
        if ctx.in_cinematic {
            return GuardVerdict::Override {
                guard: self.name().into(),
                action: GuardOverrideAction::SkipCinematic,
                reason: "cinematic active".into(),
            };
        }
        GuardVerdict::Allow
    }
}

pub struct NullifierGuard;

impl GuardWorker for NullifierGuard {
    fn name(&self) -> &str {
        "nullifier"
    }

    fn tier(&self) -> GuardTier {
        GuardTier::SafetySession
    }

    fn evaluate(&self, ctx: &GuardContext) -> GuardVerdict {
        if ctx.in_nullifier_bubble {
            return GuardVerdict::Constrain {
                guard: self.name().into(),
                allow_abilities: false,
                sprint_only: false,
                reason: "inside nullifier bubble".into(),
            };
        }
        GuardVerdict::Allow
    }
}

pub struct DesyncGuard;

impl GuardWorker for DesyncGuard {
    fn name(&self) -> &str {
        "desync"
    }

    fn tier(&self) -> GuardTier {
        GuardTier::SafetySession
    }

    fn evaluate(&self, ctx: &GuardContext) -> GuardVerdict {
        if ctx.mode_desynced {
            return GuardVerdict::Override {
                guard: self.name().into(),
                action: GuardOverrideAction::ExitFlightOrOperator,
                reason: "locomotion mode desynced".into(),
            };
        }
        GuardVerdict::Allow
    }
}

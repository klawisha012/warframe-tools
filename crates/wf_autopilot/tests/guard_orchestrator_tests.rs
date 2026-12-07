use wf_autopilot::guards::safety::{
    AttachGuard, CinematicGuard, DesyncGuard, DownedGuard, FocusGuard, NullifierGuard,
};
use wf_autopilot::guards::{
    GuardContext, GuardOrchestrator, GuardOverrideAction, GuardTier, GuardVerdict, GuardWorker,
};

struct StubGuard {
    name: &'static str,
    tier: GuardTier,
    verdict: GuardVerdict,
}

impl GuardWorker for StubGuard {
    fn name(&self) -> &str {
        self.name
    }

    fn tier(&self) -> GuardTier {
        self.tier
    }

    fn evaluate(&self, _ctx: &GuardContext) -> GuardVerdict {
        self.verdict.clone()
    }
}

// ---------------------------------------------------------------------------
// Orchestrator tier priority & verdict composition
// ---------------------------------------------------------------------------

#[test]
fn healthy_default_context_allows_in_default_orchestrator() {
    let orch = GuardOrchestrator::with_default_guards();
    let ctx = GuardContext::default();
    assert_eq!(orch.evaluate(&ctx), GuardVerdict::Allow);
}

#[test]
fn safety_session_override_preempts_transition_and_action_navigation_regardless_of_registration_order(
) {
    let mut orch = GuardOrchestrator::new();
    // Register in reverse priority order to prove orchestrator sorts by tier.
    orch.register(Box::new(StubGuard {
        name: "nav_override",
        tier: GuardTier::ActionNavigation,
        verdict: GuardVerdict::Override {
            guard: "nav_override".into(),
            action: GuardOverrideAction::TriggerEscape,
            reason: "nav".into(),
        },
    }));
    orch.register(Box::new(StubGuard {
        name: "transition_deny",
        tier: GuardTier::Transition,
        verdict: GuardVerdict::Deny {
            guard: "transition_deny".into(),
            reason: "transition".into(),
        },
    }));
    orch.register(Box::new(StubGuard {
        name: "safety_override",
        tier: GuardTier::SafetySession,
        verdict: GuardVerdict::Override {
            guard: "safety_override".into(),
            action: GuardOverrideAction::ReleaseAll,
            reason: "safety".into(),
        },
    }));

    assert_eq!(
        orch.evaluate(&GuardContext::default()),
        GuardVerdict::Override {
            guard: "safety_override".into(),
            action: GuardOverrideAction::ReleaseAll,
            reason: "safety".into(),
        }
    );
}

#[test]
fn transition_tier_preempts_action_navigation_tier() {
    let mut orch = GuardOrchestrator::new();
    orch.register(Box::new(StubGuard {
        name: "nav_override",
        tier: GuardTier::ActionNavigation,
        verdict: GuardVerdict::Override {
            guard: "nav_override".into(),
            action: GuardOverrideAction::TriggerEscape,
            reason: "stuck".into(),
        },
    }));
    orch.register(Box::new(StubGuard {
        name: "transition_gate",
        tier: GuardTier::Transition,
        verdict: GuardVerdict::Deny {
            guard: "transition_gate".into(),
            reason: "waiting confirm".into(),
        },
    }));

    assert_eq!(
        orch.evaluate(&GuardContext::default()),
        GuardVerdict::Deny {
            guard: "transition_gate".into(),
            reason: "waiting confirm".into(),
        }
    );
}

#[test]
fn constraints_across_tiers_merge_strictest_flags() {
    let mut orch = GuardOrchestrator::with_default_guards();
    orch.register(Box::new(StubGuard {
        name: "sprint_only_stub",
        tier: GuardTier::ActionNavigation,
        verdict: GuardVerdict::Constrain {
            guard: "sprint_only_stub".into(),
            allow_abilities: true,
            sprint_only: true,
            reason: "synthetic sprint constraint".into(),
        },
    }));
    let ctx = GuardContext {
        in_nullifier_bubble: true,
        ..GuardContext::default()
    };

    match orch.evaluate(&ctx) {
        GuardVerdict::Constrain {
            allow_abilities,
            sprint_only,
            ..
        } => {
            assert!(!allow_abilities);
            assert!(sprint_only);
        }
        other => panic!("expected merged Constrain verdict, got {other:?}"),
    }
}

#[test]
fn focus_loss_overrides_downed_in_default_orchestrator() {
    let orch = GuardOrchestrator::with_default_guards();
    let ctx = GuardContext {
        window_focused: false,
        is_downed: true,
        ..GuardContext::default()
    };

    assert_eq!(
        orch.evaluate(&ctx),
        GuardVerdict::Override {
            guard: "focus".into(),
            action: GuardOverrideAction::ReleaseAll,
            reason: "game window unfocused".into(),
        }
    );
}

// ---------------------------------------------------------------------------
// Tier 1: SafetySession guards (6)
// ---------------------------------------------------------------------------

#[test]
fn focus_guard_overrides_with_release_all_when_unfocused() {
    let g = FocusGuard;
    assert_eq!(g.name(), "focus");
    assert_eq!(g.tier(), GuardTier::SafetySession);
    assert_eq!(g.evaluate(&GuardContext::default()), GuardVerdict::Allow);

    let ctx = GuardContext {
        window_focused: false,
        ..GuardContext::default()
    };
    assert_eq!(
        g.evaluate(&ctx),
        GuardVerdict::Override {
            guard: "focus".into(),
            action: GuardOverrideAction::ReleaseAll,
            reason: "game window unfocused".into(),
        }
    );
}

#[test]
fn attach_guard_overrides_with_release_all_when_detached() {
    let g = AttachGuard;
    assert_eq!(g.name(), "attach");
    assert_eq!(g.tier(), GuardTier::SafetySession);
    assert_eq!(g.evaluate(&GuardContext::default()), GuardVerdict::Allow);

    let ctx = GuardContext {
        process_attached: false,
        ..GuardContext::default()
    };
    assert_eq!(
        g.evaluate(&ctx),
        GuardVerdict::Override {
            guard: "attach".into(),
            action: GuardOverrideAction::ReleaseAll,
            reason: "process detached".into(),
        }
    );
}

#[test]
fn downed_guard_overrides_with_hold_revive_when_downed() {
    let g = DownedGuard;
    assert_eq!(g.name(), "downed");
    assert_eq!(g.tier(), GuardTier::SafetySession);
    assert_eq!(g.evaluate(&GuardContext::default()), GuardVerdict::Allow);

    let ctx = GuardContext {
        is_downed: true,
        ..GuardContext::default()
    };
    assert_eq!(
        g.evaluate(&ctx),
        GuardVerdict::Override {
            guard: "downed".into(),
            action: GuardOverrideAction::HoldRevive,
            reason: "player downed".into(),
        }
    );
}

#[test]
fn cinematic_guard_overrides_with_skip_cinematic_when_active() {
    let g = CinematicGuard;
    assert_eq!(g.name(), "cinematic");
    assert_eq!(g.tier(), GuardTier::SafetySession);
    assert_eq!(g.evaluate(&GuardContext::default()), GuardVerdict::Allow);

    let ctx = GuardContext {
        in_cinematic: true,
        ..GuardContext::default()
    };
    assert_eq!(
        g.evaluate(&ctx),
        GuardVerdict::Override {
            guard: "cinematic".into(),
            action: GuardOverrideAction::SkipCinematic,
            reason: "cinematic active".into(),
        }
    );
}

#[test]
fn nullifier_guard_constrains_abilities_inside_bubble() {
    let g = NullifierGuard;
    assert_eq!(g.name(), "nullifier");
    assert_eq!(g.tier(), GuardTier::SafetySession);
    assert_eq!(g.evaluate(&GuardContext::default()), GuardVerdict::Allow);

    let ctx = GuardContext {
        in_nullifier_bubble: true,
        ..GuardContext::default()
    };
    assert_eq!(
        g.evaluate(&ctx),
        GuardVerdict::Constrain {
            guard: "nullifier".into(),
            allow_abilities: false,
            sprint_only: false,
            reason: "inside nullifier bubble".into(),
        }
    );
}

#[test]
fn desync_guard_overrides_with_exit_flight_or_operator_when_desynced() {
    let g = DesyncGuard;
    assert_eq!(g.name(), "desync");
    assert_eq!(g.tier(), GuardTier::SafetySession);
    assert_eq!(g.evaluate(&GuardContext::default()), GuardVerdict::Allow);

    let ctx = GuardContext {
        mode_desynced: true,
        ..GuardContext::default()
    };
    assert_eq!(
        g.evaluate(&ctx),
        GuardVerdict::Override {
            guard: "desync".into(),
            action: GuardOverrideAction::ExitFlightOrOperator,
            reason: "locomotion mode desynced".into(),
        }
    );
}

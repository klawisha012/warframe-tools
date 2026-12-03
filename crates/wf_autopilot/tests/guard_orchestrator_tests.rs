use wf_autopilot::guards::navigation::{
    BallisticArcGuard, ClosedDoorGuard, PreAlignGuard, RespawnPitGuard, StuckGuard,
};
use wf_autopilot::guards::safety::{
    AttachGuard, CinematicGuard, DesyncGuard, DownedGuard, FocusGuard, NullifierGuard,
};
use wf_autopilot::guards::{
    GuardContext, GuardOrchestrator, GuardOverrideAction, GuardTier, GuardVerdict, GuardWorker,
};
use wf_autopilot::RespawnPit;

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
    let orch = GuardOrchestrator::with_default_guards();
    let ctx = GuardContext {
        in_nullifier_bubble: true,
        closed_door_within_m: Some(2.0),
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
fn focus_loss_overrides_stuck_escape_and_downed_in_default_orchestrator() {
    let orch = GuardOrchestrator::with_default_guards();
    let ctx = GuardContext {
        window_focused: false,
        is_downed: true,
        stuck_duration_s: 5.0,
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

// ---------------------------------------------------------------------------
// Tier 3: ActionNavigation guards (5)
// ---------------------------------------------------------------------------

#[test]
fn ballistic_arc_guard_denies_blocked_arc_or_missing_landing_support() {
    let g = BallisticArcGuard;
    assert_eq!(g.name(), "ballistic_arc");
    assert_eq!(g.tier(), GuardTier::ActionNavigation);
    assert_eq!(g.evaluate(&GuardContext::default()), GuardVerdict::Allow);

    let blocked_ctx = GuardContext {
        arc_blocked: true,
        ..GuardContext::default()
    };
    assert!(matches!(
        g.evaluate(&blocked_ctx),
        GuardVerdict::Deny { ref guard, .. } if guard == "ballistic_arc"
    ));

    let unsupported_ctx = GuardContext {
        landing_has_support: false,
        ..GuardContext::default()
    };
    assert!(matches!(
        g.evaluate(&unsupported_ctx),
        GuardVerdict::Deny { ref guard, .. } if guard == "ballistic_arc"
    ));
}

#[test]
fn closed_door_guard_constrains_to_sprint_only_within_threshold() {
    let g = ClosedDoorGuard::default();
    assert_eq!(g.name(), "closed_door");
    assert_eq!(g.tier(), GuardTier::ActionNavigation);
    assert_eq!(g.evaluate(&GuardContext::default()), GuardVerdict::Allow);

    let far_ctx = GuardContext {
        closed_door_within_m: Some(5.0),
        ..GuardContext::default()
    };
    assert_eq!(g.evaluate(&far_ctx), GuardVerdict::Allow);

    let near_ctx = GuardContext {
        closed_door_within_m: Some(2.5),
        ..GuardContext::default()
    };
    assert_eq!(
        g.evaluate(&near_ctx),
        GuardVerdict::Constrain {
            guard: "closed_door".into(),
            allow_abilities: false,
            sprint_only: true,
            reason: "closed door ahead".into(),
        }
    );
}

#[test]
fn respawn_pit_guard_denies_landing_inside_known_pit() {
    let g = RespawnPitGuard;
    assert_eq!(g.name(), "respawn_pit");
    assert_eq!(g.tier(), GuardTier::ActionNavigation);
    assert_eq!(g.evaluate(&GuardContext::default()), GuardVerdict::Allow);

    let pit = RespawnPit {
        lo: [10.0, -5.0, 10.0],
        hi: [20.0, 2.0, 20.0],
    };
    let safe_ctx = GuardContext {
        proposed_landing: Some([0.0, 0.0, 0.0]),
        respawn_pits: vec![pit],
        ..GuardContext::default()
    };
    assert_eq!(g.evaluate(&safe_ctx), GuardVerdict::Allow);

    let pit_ctx = GuardContext {
        proposed_landing: Some([15.0, 0.0, 15.0]),
        respawn_pits: vec![pit],
        ..GuardContext::default()
    };
    assert_eq!(
        g.evaluate(&pit_ctx),
        GuardVerdict::Deny {
            guard: "respawn_pit".into(),
            reason: "landing inside known respawn pit".into(),
        }
    );
}

#[test]
fn pre_align_guard_denies_when_directional_launch_exceeds_cone() {
    let g = PreAlignGuard::default();
    assert_eq!(g.name(), "pre_align");
    assert_eq!(g.tier(), GuardTier::ActionNavigation);
    assert_eq!(g.evaluate(&GuardContext::default()), GuardVerdict::Allow);

    // Large error ignored when action does not require pre-align.
    let no_pre_align_ctx = GuardContext {
        requires_pre_align: false,
        camera_angular_error_rad: 1.0,
        ..GuardContext::default()
    };
    assert_eq!(g.evaluate(&no_pre_align_ctx), GuardVerdict::Allow);

    // Within cone -> Allow.
    let aligned_ctx = GuardContext {
        requires_pre_align: true,
        camera_angular_error_rad: 0.10,
        ..GuardContext::default()
    };
    assert_eq!(g.evaluate(&aligned_ctx), GuardVerdict::Allow);

    // Outside cone -> Deny.
    let misaligned_ctx = GuardContext {
        requires_pre_align: true,
        camera_angular_error_rad: 0.35,
        ..GuardContext::default()
    };
    assert_eq!(
        g.evaluate(&misaligned_ctx),
        GuardVerdict::Deny {
            guard: "pre_align".into(),
            reason: "camera not aligned within pre-align cone".into(),
        }
    );
}

#[test]
fn stuck_guard_triggers_escape_and_respects_exemptions_and_closed_door_threshold() {
    let g = StuckGuard::default();
    assert_eq!(g.name(), "stuck");
    assert_eq!(g.tier(), GuardTier::ActionNavigation);
    assert_eq!(g.evaluate(&GuardContext::default()), GuardVerdict::Allow);

    // Exceeds base threshold -> TriggerEscape.
    let stuck_ctx = GuardContext {
        stuck_duration_s: 0.90,
        ..GuardContext::default()
    };
    assert_eq!(
        g.evaluate(&stuck_ctx),
        GuardVerdict::Override {
            guard: "stuck".into(),
            action: GuardOverrideAction::TriggerEscape,
            reason: "stuck threshold exceeded".into(),
        }
    );

    // Closed door nearby raises threshold to 1.5 s.
    let door_waiting_ctx = GuardContext {
        stuck_duration_s: 1.10,
        closed_door_within_m: Some(2.0),
        ..GuardContext::default()
    };
    assert_eq!(g.evaluate(&door_waiting_ctx), GuardVerdict::Allow);

    let door_stuck_ctx = GuardContext {
        stuck_duration_s: 1.60,
        closed_door_within_m: Some(2.0),
        ..GuardContext::default()
    };
    assert_eq!(
        g.evaluate(&door_stuck_ctx),
        GuardVerdict::Override {
            guard: "stuck".into(),
            action: GuardOverrideAction::TriggerEscape,
            reason: "stuck threshold exceeded".into(),
        }
    );

    // Hold-zone and near-goal suppress stuck escape.
    let hold_zone_ctx = GuardContext {
        stuck_duration_s: 5.0,
        hold_zone_exempt_stuck: true,
        ..GuardContext::default()
    };
    assert_eq!(g.evaluate(&hold_zone_ctx), GuardVerdict::Allow);

    let near_goal_ctx = GuardContext {
        stuck_duration_s: 5.0,
        near_goal: true,
        ..GuardContext::default()
    };
    assert_eq!(g.evaluate(&near_goal_ctx), GuardVerdict::Allow);
}

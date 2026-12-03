//! Frozen worker, guard, input-lease, and transition wire contracts (ADR-0022).

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkerId {
    Parkour,
    Operator,
    Titania,
    Wukong,
    Archwing,
    KDrive,
    Sharkwing,
    Volt,
    Gauss,
    Nova,
    Zephyr,
    ConsoleCipher,
    ConsoleGrineer,
    ConsoleCorpus,
    ConsoleNarmer,
    ModalStarChart,
    ModalVariantPicker,
    ModalEndlessVote,
    ModalHubBounty,
    ModalCinematicSkip,
    ModalRevive,
    WorldBarrier,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum InputLeaseOwner {
    #[default]
    None = 0,
    Gameplay = 1,
    Revive = 2,
    CinematicSkip = 3,
    UiModalOrConsole = 4,
    DevApiOrLauncher = 5,
    FocusGuard = 6,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuardTier {
    SafetySession,
    Transition,
    ActionNavigation,
}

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuardOverrideAction {
    ReleaseAll,
    HoldRevive,
    SkipCinematic,
    ExitFlightOrOperator,
    TriggerEscape,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TransitionPhase {
    #[default]
    Idle,
    Requested,
    WaitingConfirm,
    Confirmed,
    Backoff,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn worker_id_all_variants_roundtrip_and_hash() {
        let all = [
            WorkerId::Parkour,
            WorkerId::Operator,
            WorkerId::Titania,
            WorkerId::Wukong,
            WorkerId::Archwing,
            WorkerId::KDrive,
            WorkerId::Sharkwing,
            WorkerId::Volt,
            WorkerId::Gauss,
            WorkerId::Nova,
            WorkerId::Zephyr,
            WorkerId::ConsoleCipher,
            WorkerId::ConsoleGrineer,
            WorkerId::ConsoleCorpus,
            WorkerId::ConsoleNarmer,
            WorkerId::ModalStarChart,
            WorkerId::ModalVariantPicker,
            WorkerId::ModalEndlessVote,
            WorkerId::ModalHubBounty,
            WorkerId::ModalCinematicSkip,
            WorkerId::ModalRevive,
            WorkerId::WorldBarrier,
        ];
        let mut seen = HashSet::new();
        for id in all {
            assert!(seen.insert(id), "duplicate WorkerId variant: {id:?}");
            let json = serde_json::to_string(&id).expect("serialize WorkerId");
            let decoded: WorkerId = serde_json::from_str(&json).expect("deserialize WorkerId");
            assert_eq!(decoded, id);
        }
        assert_eq!(seen.len(), 22);
    }

    #[test]
    fn input_lease_owner_default_ordering_and_roundtrip() {
        assert_eq!(InputLeaseOwner::default(), InputLeaseOwner::None);
        let ordered = [
            InputLeaseOwner::None,
            InputLeaseOwner::Gameplay,
            InputLeaseOwner::Revive,
            InputLeaseOwner::CinematicSkip,
            InputLeaseOwner::UiModalOrConsole,
            InputLeaseOwner::DevApiOrLauncher,
            InputLeaseOwner::FocusGuard,
        ];
        for pair in ordered.windows(2) {
            assert!(pair[0] < pair[1], "{:?} must be < {:?}", pair[0], pair[1]);
        }
        for (idx, owner) in ordered.iter().enumerate() {
            assert_eq!(*owner as u8, idx as u8);
            let json = serde_json::to_string(owner).expect("serialize InputLeaseOwner");
            let decoded: InputLeaseOwner =
                serde_json::from_str(&json).expect("deserialize InputLeaseOwner");
            assert_eq!(decoded, *owner);
        }
    }

    #[test]
    fn guard_tier_override_action_and_verdict_roundtrip() {
        let tiers = [
            GuardTier::SafetySession,
            GuardTier::Transition,
            GuardTier::ActionNavigation,
        ];
        for tier in tiers {
            let json = serde_json::to_string(&tier).expect("serialize GuardTier");
            let decoded: GuardTier = serde_json::from_str(&json).expect("deserialize GuardTier");
            assert_eq!(decoded, tier);
        }

        let actions = [
            GuardOverrideAction::ReleaseAll,
            GuardOverrideAction::HoldRevive,
            GuardOverrideAction::SkipCinematic,
            GuardOverrideAction::ExitFlightOrOperator,
            GuardOverrideAction::TriggerEscape,
        ];
        for action in actions {
            let json = serde_json::to_string(&action).expect("serialize GuardOverrideAction");
            let decoded: GuardOverrideAction =
                serde_json::from_str(&json).expect("deserialize GuardOverrideAction");
            assert_eq!(decoded, action);
        }

        let verdicts = [
            GuardVerdict::Allow,
            GuardVerdict::Constrain {
                guard: "LowCeilingGuard".into(),
                allow_abilities: false,
                sprint_only: true,
                reason: "ceiling < 2.2m".into(),
            },
            GuardVerdict::Deny {
                guard: "TransitionCooldownGuard".into(),
                reason: "backoff active".into(),
            },
            GuardVerdict::Override {
                guard: "FocusGuard".into(),
                action: GuardOverrideAction::ReleaseAll,
                reason: "window unfocused".into(),
            },
        ];
        for verdict in verdicts {
            let json = serde_json::to_string(&verdict).expect("serialize GuardVerdict");
            let decoded: GuardVerdict =
                serde_json::from_str(&json).expect("deserialize GuardVerdict");
            assert_eq!(decoded, verdict);
        }
    }

    #[test]
    fn transition_phase_default_and_roundtrip() {
        assert_eq!(TransitionPhase::default(), TransitionPhase::Idle);
        let phases = [
            TransitionPhase::Idle,
            TransitionPhase::Requested,
            TransitionPhase::WaitingConfirm,
            TransitionPhase::Confirmed,
            TransitionPhase::Backoff,
        ];
        for phase in phases {
            let json = serde_json::to_string(&phase).expect("serialize TransitionPhase");
            let decoded: TransitionPhase =
                serde_json::from_str(&json).expect("deserialize TransitionPhase");
            assert_eq!(decoded, phase);
        }
    }
}

//! Tier 3 (`ActionNavigation`) guards: ballistic arc clearance, closed doors,
//! respawn pits, directional pre-align cone, and stuck-escape trigger.

use crate::guards::{GuardContext, GuardOverrideAction, GuardTier, GuardVerdict, GuardWorker};

pub struct BallisticArcGuard;

impl GuardWorker for BallisticArcGuard {
    fn name(&self) -> &str {
        "ballistic_arc"
    }

    fn tier(&self) -> GuardTier {
        GuardTier::ActionNavigation
    }

    fn evaluate(&self, ctx: &GuardContext) -> GuardVerdict {
        if ctx.arc_blocked {
            return GuardVerdict::Deny {
                guard: self.name().into(),
                reason: "ballistic arc blocked".into(),
            };
        }
        if !ctx.landing_has_support {
            return GuardVerdict::Deny {
                guard: self.name().into(),
                reason: "landing lacks support".into(),
            };
        }
        GuardVerdict::Allow
    }
}

pub struct ClosedDoorGuard {
    pub threshold_m: f32,
}

impl Default for ClosedDoorGuard {
    fn default() -> Self {
        Self { threshold_m: 3.5 }
    }
}

impl GuardWorker for ClosedDoorGuard {
    fn name(&self) -> &str {
        "closed_door"
    }

    fn tier(&self) -> GuardTier {
        GuardTier::ActionNavigation
    }

    fn evaluate(&self, ctx: &GuardContext) -> GuardVerdict {
        if ctx
            .closed_door_within_m
            .is_some_and(|dist| dist <= self.threshold_m)
        {
            return GuardVerdict::Constrain {
                guard: self.name().into(),
                allow_abilities: false,
                sprint_only: true,
                reason: "closed door ahead".into(),
            };
        }
        GuardVerdict::Allow
    }
}

pub struct RespawnPitGuard;

impl GuardWorker for RespawnPitGuard {
    fn name(&self) -> &str {
        "respawn_pit"
    }

    fn tier(&self) -> GuardTier {
        GuardTier::ActionNavigation
    }

    fn evaluate(&self, ctx: &GuardContext) -> GuardVerdict {
        if let Some(landing) = ctx.proposed_landing {
            if ctx.respawn_pits.iter().any(|pit| pit.contains(landing)) {
                return GuardVerdict::Deny {
                    guard: self.name().into(),
                    reason: "landing inside known respawn pit".into(),
                };
            }
        }
        GuardVerdict::Allow
    }
}

pub struct PreAlignGuard {
    pub max_error_rad: f32,
}

impl Default for PreAlignGuard {
    fn default() -> Self {
        Self {
            max_error_rad: 0.25,
        }
    }
}

impl GuardWorker for PreAlignGuard {
    fn name(&self) -> &str {
        "pre_align"
    }

    fn tier(&self) -> GuardTier {
        GuardTier::ActionNavigation
    }

    fn evaluate(&self, ctx: &GuardContext) -> GuardVerdict {
        if ctx.requires_pre_align && ctx.camera_angular_error_rad.abs() > self.max_error_rad {
            return GuardVerdict::Deny {
                guard: self.name().into(),
                reason: "camera not aligned within pre-align cone".into(),
            };
        }
        GuardVerdict::Allow
    }
}

pub struct StuckGuard {
    pub base_threshold_s: f32,
    pub closed_door_threshold_s: f32,
    pub closed_door_dist_m: f32,
}

impl Default for StuckGuard {
    fn default() -> Self {
        Self {
            base_threshold_s: 0.85,
            closed_door_threshold_s: 1.5,
            closed_door_dist_m: 3.5,
        }
    }
}

impl GuardWorker for StuckGuard {
    fn name(&self) -> &str {
        "stuck"
    }

    fn tier(&self) -> GuardTier {
        GuardTier::ActionNavigation
    }

    fn evaluate(&self, ctx: &GuardContext) -> GuardVerdict {
        if ctx.hold_zone_exempt_stuck || ctx.near_goal {
            return GuardVerdict::Allow;
        }
        let threshold = if ctx
            .closed_door_within_m
            .is_some_and(|dist| dist <= self.closed_door_dist_m)
        {
            self.closed_door_threshold_s
        } else {
            self.base_threshold_s
        };
        if ctx.stuck_duration_s >= threshold {
            return GuardVerdict::Override {
                guard: self.name().into(),
                action: GuardOverrideAction::TriggerEscape,
                reason: "stuck threshold exceeded".into(),
            };
        }
        GuardVerdict::Allow
    }
}

//! Pure-core deterministic ability scheduler (`ADR-0031`).
//!
//! Zero OS, UI, or filesystem dependencies: consumes read-only memory telemetry
//! and guard state each tick and emits at most one serialized [`AbilityCastCommand`].

use std::array;

use wf_proto::{
    AbilityProfile, AbilityRuleMode, AbilitySlotRule, AbilitySlotStateDto, AbilitySlotTelemetry,
    AbilitySystemStateDto, AvatarForm, CastGesture, FrameKind, LocomotionPolicy,
    SlotRuntimeStatus,
};

/// Minimum hold duration (ms) when [`CastGesture::Hold`] is selected.
pub const HOLD_MIN_MS: u32 = 150;
/// Maximum hold duration (ms) when [`CastGesture::Hold`] is selected.
pub const HOLD_MAX_MS: u32 = 2000;
/// Minimum interval (s) for [`AbilityRuleMode::Periodic`].
pub const PERIODIC_MIN_INTERVAL_S: f32 = 0.25;

/// Per-tick immutable inputs to [`AbilityController::step`].
#[derive(Clone, Copy, Debug)]
pub struct AbilityTickInput<'a> {
    pub now_ms: u64,
    pub enabled: bool,
    pub form: AvatarForm,
    pub suit_class: Option<&'a str>,
    pub profile_key: &'a str,
    pub profile: &'a AbilityProfile,
    pub slots: [AbilitySlotTelemetry; 4],
    pub energy: f32,
    pub in_combat_zone: bool,
    pub guard_allow_abilities: bool,
    pub guard_reason: Option<&'a str>,
    pub nullified: bool,
    pub respawn_pit_drop: bool,
    pub policy_claimed_slots: [bool; 4],
}

/// Serialized cast command emitted by [`AbilityController::step`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbilityCastCommand {
    /// Zero-based ability slot index (`0..4`).
    pub slot_idx: u8,
    /// `0` => tap (~65 ms), `> 0` => hold duration clamped to `150..=2000` ms.
    pub hold_ms: u32,
    pub reason: &'static str,
}

/// Output of a single [`AbilityController::step`] evaluation.
#[derive(Clone, Debug, PartialEq)]
pub struct AbilityTickOutput {
    pub cast: Option<AbilityCastCommand>,
    pub state: AbilitySystemStateDto,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ModeKind {
    #[default]
    Off,
    Upkeep,
    KeepActive,
    Periodic,
}

impl ModeKind {
    const fn of(mode: AbilityRuleMode) -> Self {
        match mode {
            AbilityRuleMode::Off => Self::Off,
            AbilityRuleMode::Upkeep { .. } => Self::Upkeep,
            AbilityRuleMode::KeepActive => Self::KeepActive,
            AbilityRuleMode::Periodic { .. } => Self::Periodic,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct SlotRuntime {
    mode_kind: ModeKind,
    armed: bool,
    prev_active: bool,
    prev_abnormal: bool,
    lockout_until_ms: Option<u64>,
    periodic_next_due_ms: Option<u64>,
}

impl SlotRuntime {
    fn clear_arming(&mut self) {
        self.mode_kind = ModeKind::Off;
        self.armed = false;
        self.prev_active = false;
        self.prev_abnormal = false;
        self.periodic_next_due_ms = None;
    }
}

/// Deterministic, memory-first 4-slot ability controller (`ADR-0031`).
#[derive(Clone, Debug, Default)]
pub struct AbilityController {
    slots: [SlotRuntime; 4],
    global_lockout_until_ms: Option<u64>,
    last_form: Option<AvatarForm>,
    last_profile_key: Option<String>,
}

impl AbilityController {
    pub const SLOT_LOCKOUT_MS: u64 = 600;
    pub const INTER_SLOT_GAP_MS: u64 = 250;

    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset_mission(&mut self) {
        self.slots = [SlotRuntime::default(); 4];
        self.global_lockout_until_ms = None;
        self.last_form = None;
        self.last_profile_key = None;
    }

    fn clear_arming_state(&mut self) {
        for slot in &mut self.slots {
            slot.clear_arming();
        }
    }

    fn in_lockout(&self, slot_idx: usize, now_ms: u64) -> bool {
        let slot_locked = self.slots[slot_idx]
            .lockout_until_ms
            .is_some_and(|until| now_ms < until);
        let gap_locked = self
            .global_lockout_until_ms
            .is_some_and(|until| now_ms < until);
        slot_locked || gap_locked
    }

    pub fn step(&mut self, input: &AbilityTickInput<'_>) -> AbilityTickOutput {
        let form_changed = self.last_form.is_some_and(|prev| prev != input.form);
        let profile_changed = self
            .last_profile_key
            .as_deref()
            .is_some_and(|prev| prev != input.profile_key);
        self.last_form = Some(input.form);
        if self.last_profile_key.as_deref() != Some(input.profile_key) {
            self.last_profile_key = Some(input.profile_key.to_owned());
        }

        if form_changed || profile_changed || !input.enabled || !input.in_combat_zone {
            self.clear_arming_state();
        }

        let mut cast: Option<AbilityCastCommand> = None;

        let slot_states = array::from_fn(|idx| {
            let rule = input.profile.slots[idx];
            let telemetry = input.slots[idx];
            let (status, armed) = self.eval_slot(idx, rule, telemetry, input, &mut cast);
            AbilitySlotStateDto {
                slot: (idx + 1) as u8,
                telemetry,
                status,
                armed,
                rule,
            }
        });

        AbilityTickOutput {
            cast,
            state: AbilitySystemStateDto {
                enabled: input.enabled,
                form: input.form,
                suit_class: input.suit_class.map(str::to_owned),
                active_profile_key: input.profile_key.to_owned(),
                in_combat_zone: input.in_combat_zone,
                guard_reason: input.guard_reason.map(str::to_owned),
                slots: slot_states,
            },
        }
    }

    fn eval_slot(
        &mut self,
        idx: usize,
        rule: AbilitySlotRule,
        telemetry: AbilitySlotTelemetry,
        input: &AbilityTickInput<'_>,
        emitted_cast: &mut Option<AbilityCastCommand>,
    ) -> (SlotRuntimeStatus, bool) {
        if !input.enabled
            || matches!(rule.mode, AbilityRuleMode::Off)
            || (input.form == AvatarForm::Operator && idx >= 2)
        {
            self.slots[idx].clear_arming();
            return (SlotRuntimeStatus::Disabled, false);
        }

        if !input.in_combat_zone {
            self.slots[idx].clear_arming();
            return (SlotRuntimeStatus::GuardBlocked, false);
        }

        if input.policy_claimed_slots[idx] {
            self.slots[idx].clear_arming();
            return (SlotRuntimeStatus::PolicyOwned, false);
        }

        let kind = ModeKind::of(rule.mode);
        if self.slots[idx].mode_kind != kind {
            self.slots[idx].clear_arming();
            self.slots[idx].mode_kind = kind;
        }

        match rule.mode {
            AbilityRuleMode::Off => (SlotRuntimeStatus::Disabled, false),
            AbilityRuleMode::Upkeep { threshold_s } => {
                self.eval_upkeep(idx, rule, threshold_s, telemetry, input, emitted_cast)
            }
            AbilityRuleMode::KeepActive => {
                self.eval_keep_active(idx, rule, telemetry, input, emitted_cast)
            }
            AbilityRuleMode::Periodic { interval_s } => {
                self.eval_periodic(idx, rule, interval_s, telemetry, input, emitted_cast)
            }
        }
    }

    fn eval_upkeep(
        &mut self,
        idx: usize,
        rule: AbilitySlotRule,
        threshold_s: f32,
        telemetry: AbilitySlotTelemetry,
        input: &AbilityTickInput<'_>,
        emitted_cast: &mut Option<AbilityCastCommand>,
    ) -> (SlotRuntimeStatus, bool) {
        let AbilitySlotTelemetry::Ready {
            active,
            remaining_s,
            cooldown_s,
            usable,
            ..
        } = telemetry
        else {
            return (SlotRuntimeStatus::MemUnavailable, self.slots[idx].armed);
        };

        if active {
            self.slots[idx].armed = true;
        }
        let armed = rule.auto_start || self.slots[idx].armed;

        if !input.guard_allow_abilities {
            return (SlotRuntimeStatus::GuardBlocked, armed);
        }
        if !armed {
            return (SlotRuntimeStatus::WaitingForManualCast, false);
        }

        let threshold = sanitize_non_negative(threshold_s);
        let eff_remaining = if active {
            if remaining_s.is_finite() {
                remaining_s.max(0.0)
            } else {
                f32::INFINITY
            }
        } else {
            0.0
        };
        let needs_cast = eff_remaining <= threshold;
        if !needs_cast || !usable || on_cooldown(cooldown_s) {
            return (SlotRuntimeStatus::Armed, true);
        }

        let reason = if active { "upkeep_recast" } else { "upkeep_cast" };
        let status = self.try_emit_cast(idx, rule, input, reason, emitted_cast);
        (status, true)
    }

    fn eval_keep_active(
        &mut self,
        idx: usize,
        rule: AbilitySlotRule,
        telemetry: AbilitySlotTelemetry,
        input: &AbilityTickInput<'_>,
        emitted_cast: &mut Option<AbilityCastCommand>,
    ) -> (SlotRuntimeStatus, bool) {
        let AbilitySlotTelemetry::Ready {
            active,
            cooldown_s,
            channeled,
            usable,
            ..
        } = telemetry
        else {
            return (SlotRuntimeStatus::MemUnavailable, self.slots[idx].armed);
        };

        let abnormal_now =
            input.nullified || input.respawn_pit_drop || !has_enough_energy(input.energy, rule);

        if rule.auto_start {
            self.slots[idx].armed = true;
            self.slots[idx].prev_active = active;
            self.slots[idx].prev_abnormal = false;
        } else if active {
            self.slots[idx].armed = true;
            self.slots[idx].prev_active = true;
            self.slots[idx].prev_abnormal = abnormal_now;
        } else if self.slots[idx].prev_active {
            self.slots[idx].prev_active = false;
            if channeled && self.slots[idx].armed && !(abnormal_now || self.slots[idx].prev_abnormal) {
                // Healthy drop of a channeled toggle while player is in control: respect manual toggle-off.
                self.slots[idx].armed = false;
            }
            self.slots[idx].prev_abnormal = false;
        }

        let armed = self.slots[idx].armed;

        if !input.guard_allow_abilities {
            return (SlotRuntimeStatus::GuardBlocked, armed);
        }
        if !armed {
            return (SlotRuntimeStatus::WaitingForManualCast, false);
        }
        if active || !usable || on_cooldown(cooldown_s) {
            return (SlotRuntimeStatus::Armed, true);
        }

        let reason = if rule.auto_start {
            "keep_active"
        } else {
            "keep_active_recover"
        };
        let status = self.try_emit_cast(idx, rule, input, reason, emitted_cast);
        (status, true)
    }

    fn eval_periodic(
        &mut self,
        idx: usize,
        rule: AbilitySlotRule,
        interval_s: f32,
        telemetry: AbilitySlotTelemetry,
        input: &AbilityTickInput<'_>,
        emitted_cast: &mut Option<AbilityCastCommand>,
    ) -> (SlotRuntimeStatus, bool) {
        let interval_ms = periodic_interval_ms(interval_s);
        let due_ms = match self.slots[idx].periodic_next_due_ms {
            Some(due) => {
                // Shrink pending deadline if user reduced interval_s mid-session.
                let capped = due.min(input.now_ms.saturating_add(interval_ms));
                self.slots[idx].periodic_next_due_ms = Some(capped);
                capped
            }
            None => {
                let first_due = if rule.auto_start {
                    input.now_ms
                } else {
                    input.now_ms.saturating_add(interval_ms)
                };
                self.slots[idx].periodic_next_due_ms = Some(first_due);
                first_due
            }
        };

        if !input.guard_allow_abilities {
            return (SlotRuntimeStatus::GuardBlocked, true);
        }
        if input.now_ms < due_ms {
            return (SlotRuntimeStatus::Armed, true);
        }
        if let AbilitySlotTelemetry::Ready {
            usable, cooldown_s, ..
        } = telemetry
        {
            if !usable || on_cooldown(cooldown_s) {
                return (SlotRuntimeStatus::Armed, true);
            }
        }

        let status = self.try_emit_cast(idx, rule, input, "periodic", emitted_cast);
        if status == SlotRuntimeStatus::Casting {
            self.slots[idx].periodic_next_due_ms = Some(input.now_ms.saturating_add(interval_ms));
        }
        (status, true)
    }

    fn try_emit_cast(
        &mut self,
        idx: usize,
        rule: AbilitySlotRule,
        input: &AbilityTickInput<'_>,
        reason: &'static str,
        emitted_cast: &mut Option<AbilityCastCommand>,
    ) -> SlotRuntimeStatus {
        if !has_enough_energy(input.energy, rule) {
            return SlotRuntimeStatus::LowEnergy;
        }
        if emitted_cast.is_some() || self.in_lockout(idx, input.now_ms) {
            return SlotRuntimeStatus::Lockout;
        }

        let hold_ms = resolve_hold_ms(rule.gesture);
        // Lockouts measure from cast completion (`now_ms + hold_ms`) so holds are never truncated or re-emitted mid-hold.
        let cast_end_ms = input.now_ms.saturating_add(u64::from(hold_ms));
        self.slots[idx].lockout_until_ms = Some(cast_end_ms.saturating_add(Self::SLOT_LOCKOUT_MS));
        self.global_lockout_until_ms = Some(cast_end_ms.saturating_add(Self::INTER_SLOT_GAP_MS));
        *emitted_cast = Some(AbilityCastCommand {
            slot_idx: idx as u8,
            hold_ms,
            reason,
        });
        SlotRuntimeStatus::Casting
    }
}

/// Returns which ability slots (`0..4`) are currently claimed by `PolicyAdapter` mobility logic.
pub fn policy_claimed_slots(
    policy: &LocomotionPolicy,
    effective_frame: FrameKind,
    autorun_on: bool,
) -> [bool; 4] {
    let mut claimed = [false; 4];
    if !autorun_on || !policy.frame_ability_enabled(effective_frame) {
        return claimed;
    }
    match effective_frame {
        FrameKind::Generic => {}
        FrameKind::Titania => claimed[3] = true,
        FrameKind::Wukong => claimed[1] = true,
        FrameKind::Volt => claimed[1] = true,
        FrameKind::Gauss => claimed[0] = true,
        FrameKind::Nova => claimed[2] = true,
        FrameKind::Zephyr => claimed[0] = true,
        FrameKind::Saryn => claimed[1] = true,
    }
    claimed
}

fn resolve_hold_ms(gesture: CastGesture) -> u32 {
    match gesture {
        CastGesture::Tap => 0,
        CastGesture::Hold { hold_ms } => hold_ms.clamp(HOLD_MIN_MS, HOLD_MAX_MS),
    }
}

fn sanitize_non_negative(v: f32) -> f32 {
    if v.is_finite() {
        v.max(0.0)
    } else {
        0.0
    }
}

fn on_cooldown(cooldown_s: f32) -> bool {
    !cooldown_s.is_finite() || cooldown_s > 0.0
}

fn has_enough_energy(energy: f32, rule: AbilitySlotRule) -> bool {
    energy.is_finite() && energy >= sanitize_non_negative(rule.min_energy)
}

fn periodic_interval_ms(interval_s: f32) -> u64 {
    let clamped = if interval_s.is_finite() {
        interval_s.clamp(PERIODIC_MIN_INTERVAL_S, 86_400.0)
    } else {
        PERIODIC_MIN_INTERVAL_S
    };
    (clamped * 1000.0).round() as u64
}

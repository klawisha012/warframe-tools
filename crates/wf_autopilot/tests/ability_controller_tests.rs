use wf_autopilot::ability_controller::{
    policy_claimed_slots, AbilityCastCommand, AbilityController, AbilityTickInput,
};
use wf_proto::{
    AbilityProfile, AbilityRuleMode, AbilitySlotRule, AbilitySlotTelemetry, AvatarForm,
    CastGesture, FrameKind, FrameSourceMode, LocomotionPolicy, SlotRuntimeStatus,
};

fn ready(active: bool, remaining_s: f32, usable: bool) -> AbilitySlotTelemetry {
    AbilitySlotTelemetry::Ready {
        active,
        remaining_s,
        cooldown_s: 0.0,
        channeled: false,
        usable,
    }
}

fn rule(mode: AbilityRuleMode, auto_start: bool) -> AbilitySlotRule {
    AbilitySlotRule {
        mode,
        gesture: CastGesture::Tap,
        min_energy: 25.0,
        auto_start,
    }
}

fn base_input<'a>(
    now_ms: u64,
    profile: &'a AbilityProfile,
    slots: [AbilitySlotTelemetry; 4],
) -> AbilityTickInput<'a> {
    AbilityTickInput {
        now_ms,
        enabled: true,
        form: AvatarForm::Warframe,
        suit_class: Some("Volt"),
        profile_key: "warframe:volt",
        profile,
        slots,
        energy: 150.0,
        in_combat_zone: true,
        guard_allow_abilities: true,
        guard_reason: None,
        nullified: false,
        respawn_pit_drop: false,
        policy_claimed_slots: [false; 4],
    }
}

#[test]
fn upkeep_auto_start_false_arms_on_first_active_and_recasts_at_threshold() {
    let mut ctrl = AbilityController::new();
    let mut profile = AbilityProfile::default();
    profile.slots[0] = rule(AbilityRuleMode::Upkeep { threshold_s: 2.0 }, false);

    // Before player manually casts: waiting for manual cast.
    let out = ctrl.step(&base_input(
        0,
        &profile,
        [ready(false, 0.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[0].slot, 1);
    assert_eq!(out.state.slots[0].status, SlotRuntimeStatus::WaitingForManualCast);
    assert!(!out.state.slots[0].armed);

    // Player manually casts: slot arms and stays quiet above threshold.
    let out = ctrl.step(&base_input(
        1_000,
        &profile,
        [ready(true, 12.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[0].status, SlotRuntimeStatus::Armed);
    assert!(out.state.slots[0].armed);

    // Remaining reaches threshold_s (2.0 <= 2.0): recasts.
    let out = ctrl.step(&base_input(
        11_000,
        &profile,
        [ready(true, 2.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(
        out.cast,
        Some(AbilityCastCommand {
            slot_idx: 0,
            hold_ms: 0,
            reason: "upkeep_recast",
        })
    );
    assert_eq!(out.state.slots[0].status, SlotRuntimeStatus::Casting);
    assert!(out.state.slots[0].armed);

    // Even if buff fully expires later, slot remains armed until reset_mission/form/disable.
    let out = ctrl.step(&base_input(
        20_000,
        &profile,
        [ready(false, 0.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast.map(|c| c.slot_idx), Some(0));
    assert_eq!(out.state.slots[0].status, SlotRuntimeStatus::Casting);

    // reset_mission disarms the slot.
    ctrl.reset_mission();
    let out = ctrl.step(&base_input(
        25_000,
        &profile,
        [ready(false, 0.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[0].status, SlotRuntimeStatus::WaitingForManualCast);
    assert!(!out.state.slots[0].armed);
}

#[test]
fn upkeep_zero_threshold_recasts_non_recastable_only_on_expiry() {
    let mut ctrl = AbilityController::new();
    let mut profile = AbilityProfile::default();
    profile.slots[1] = rule(AbilityRuleMode::Upkeep { threshold_s: 0.0 }, false);

    // Arm on active non-recastable ability (usable == false while running).
    let out = ctrl.step(&base_input(
        100,
        &profile,
        [AbilitySlotTelemetry::Unavailable, ready(true, 10.0, false), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[1].status, SlotRuntimeStatus::Armed);

    // Remaining > 0: do not cast even if usable were true.
    let out = ctrl.step(&base_input(
        9_900,
        &profile,
        [AbilitySlotTelemetry::Unavailable, ready(true, 0.1, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[1].status, SlotRuntimeStatus::Armed);

    // Remaining == 0.0 but still not usable yet: stay Armed.
    let out = ctrl.step(&base_input(
        10_000,
        &profile,
        [AbilitySlotTelemetry::Unavailable, ready(true, 0.0, false), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[1].status, SlotRuntimeStatus::Armed);

    // Expired and usable: recast!
    let out = ctrl.step(&base_input(
        10_100,
        &profile,
        [AbilitySlotTelemetry::Unavailable, ready(false, 0.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast.map(|c| c.slot_idx), Some(1));
    assert_eq!(out.state.slots[1].status, SlotRuntimeStatus::Casting);
}

#[test]
fn upkeep_auto_start_true_casts_immediately_and_respects_cooldown() {
    let mut ctrl = AbilityController::new();
    let mut profile = AbilityProfile::default();
    profile.slots[0] = rule(AbilityRuleMode::Upkeep { threshold_s: 2.0 }, true);

    // On cooldown: must not cast.
    let on_cd = AbilitySlotTelemetry::Ready {
        active: false,
        remaining_s: 0.0,
        cooldown_s: 1.5,
        channeled: false,
        usable: true,
    };
    let out = ctrl.step(&base_input(
        0,
        &profile,
        [on_cd, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[0].status, SlotRuntimeStatus::Armed);

    // Off cooldown and usable: casts immediately.
    let out = ctrl.step(&base_input(
        2_000,
        &profile,
        [ready(false, 0.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast.map(|c| c.slot_idx), Some(0));
    assert_eq!(out.state.slots[0].status, SlotRuntimeStatus::Casting);
}

#[test]
fn upkeep_disarms_on_form_change_disable_and_leaving_combat_zone() {
    let mut ctrl = AbilityController::new();
    let mut profile = AbilityProfile::default();
    profile.slots[0] = rule(AbilityRuleMode::Upkeep { threshold_s: 2.0 }, false);

    // 1) Arm in Warframe, switch to Operator, switch back to Warframe -> disarmed.
    ctrl.step(&base_input(
        0,
        &profile,
        [ready(true, 10.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    let mut op_in = base_input(
        1_000,
        &profile,
        [ready(false, 0.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    );
    op_in.form = AvatarForm::Operator;
    ctrl.step(&op_in);

    let out = ctrl.step(&base_input(
        2_000,
        &profile,
        [ready(false, 0.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[0].status, SlotRuntimeStatus::WaitingForManualCast);

    // 2) Re-arm, disable module, re-enable -> disarmed.
    ctrl.step(&base_input(
        3_000,
        &profile,
        [ready(true, 10.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    let mut disabled_in = base_input(
        4_000,
        &profile,
        [ready(true, 9.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    );
    disabled_in.enabled = false;
    let out_dis = ctrl.step(&disabled_in);
    assert_eq!(out_dis.cast, None);
    assert_eq!(out_dis.state.slots[0].status, SlotRuntimeStatus::Disabled);
    assert!(!out_dis.state.slots[0].armed);

    let out = ctrl.step(&base_input(
        5_000,
        &profile,
        [ready(false, 0.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[0].status, SlotRuntimeStatus::WaitingForManualCast);

    // 3) Re-arm, leave combat zone, re-enter -> disarmed.
    ctrl.step(&base_input(
        6_000,
        &profile,
        [ready(true, 10.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    let mut orbiter_in = base_input(
        7_000,
        &profile,
        [ready(false, 0.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    );
    orbiter_in.in_combat_zone = false;
    let out_orb = ctrl.step(&orbiter_in);
    assert_eq!(out_orb.cast, None);
    assert_eq!(out_orb.state.slots[0].status, SlotRuntimeStatus::GuardBlocked);

    let out = ctrl.step(&base_input(
        8_000,
        &profile,
        [ready(false, 0.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[0].status, SlotRuntimeStatus::WaitingForManualCast);
}

#[test]
fn keep_active_auto_start_true_always_reenables() {
    let mut ctrl = AbilityController::new();
    let mut profile = AbilityProfile::default();
    profile.slots[3] = rule(AbilityRuleMode::KeepActive, true);

    // Inactive -> casts immediately.
    let out = ctrl.step(&base_input(
        0,
        &profile,
        [AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, ready(false, 0.0, true)],
    ));
    assert_eq!(out.cast.map(|c| c.slot_idx), Some(3));
    assert_eq!(out.state.slots[3].status, SlotRuntimeStatus::Casting);

    // Active -> quiet.
    let out = ctrl.step(&base_input(
        1_000,
        &profile,
        [AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, ready(true, 0.0, true)],
    ));
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[3].status, SlotRuntimeStatus::Armed);

    // Turned off even while healthy -> re-casts because auto_start == true.
    let out = ctrl.step(&base_input(
        2_000,
        &profile,
        [AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, ready(false, 0.0, true)],
    ));
    assert_eq!(out.cast.map(|c| c.slot_idx), Some(3));
    assert_eq!(out.state.slots[3].status, SlotRuntimeStatus::Casting);
}

fn ready_channeled(active: bool, usable: bool) -> AbilitySlotTelemetry {
    AbilitySlotTelemetry::Ready {
        active,
        remaining_s: 0.0,
        cooldown_s: 0.0,
        channeled: true,
        usable,
    }
}

#[test]
fn keep_active_auto_start_false_disarms_on_healthy_manual_toggle_off() {
    let mut ctrl = AbilityController::new();
    let mut profile = AbilityProfile::default();
    profile.slots[2] = rule(AbilityRuleMode::KeepActive, false);

    // Inactive -> waiting for manual cast.
    let out = ctrl.step(&base_input(
        0,
        &profile,
        [AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, ready_channeled(false, true), AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[2].status, SlotRuntimeStatus::WaitingForManualCast);

    // Player enables channeled ability -> arms.
    let out = ctrl.step(&base_input(
        1_000,
        &profile,
        [AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, ready_channeled(true, true), AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[2].status, SlotRuntimeStatus::Armed);
    assert!(out.state.slots[2].armed);

    // Player manually toggles off while healthy -> disarms, does NOT recast.
    let out = ctrl.step(&base_input(
        2_000,
        &profile,
        [AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, ready_channeled(false, true), AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[2].status, SlotRuntimeStatus::WaitingForManualCast);
    assert!(!out.state.slots[2].armed);

    // Still quiet on subsequent ticks.
    let out = ctrl.step(&base_input(
        3_000,
        &profile,
        [AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, ready_channeled(false, true), AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[2].status, SlotRuntimeStatus::WaitingForManualCast);
}

#[test]
fn keep_active_auto_start_false_recasts_expired_non_channeled_ability() {
    let mut ctrl = AbilityController::new();
    let mut profile = AbilityProfile::default();
    profile.slots[3] = rule(AbilityRuleMode::KeepActive, false);

    // Player casts non-channeled duration ability (e.g. Energized Munitions) -> arms.
    let out = ctrl.step(&base_input(
        1_000,
        &profile,
        [AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, ready(true, 10.0, false)],
    ));
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[3].status, SlotRuntimeStatus::Armed);
    assert!(out.state.slots[3].armed);

    // Natural expiry while healthy (channeled == false) -> stays armed and recasts immediately.
    let out = ctrl.step(&base_input(
        11_000,
        &profile,
        [AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, ready(false, 0.0, true)],
    ));
    assert_eq!(out.cast.map(|c| c.slot_idx), Some(3));
    assert_eq!(out.state.slots[3].status, SlotRuntimeStatus::Casting);
    assert!(out.state.slots[3].armed);
}

#[test]
fn keep_active_auto_start_false_recovers_after_nullifier_low_energy_and_respawn_pit() {
    let mut profile = AbilityProfile::default();
    profile.slots[0] = rule(AbilityRuleMode::KeepActive, false);

    // (A) Nullifier while guard_allow_abilities == false -> recovers after bubble clears.
    let mut ctrl = AbilityController::new();
    ctrl.step(&base_input(
        0,
        &profile,
        [ready(true, 0.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    let mut null_in = base_input(
        1_000,
        &profile,
        [ready(false, 0.0, false), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    );
    null_in.nullified = true;
    null_in.guard_allow_abilities = false;
    null_in.guard_reason = Some("nullified");
    let out = ctrl.step(&null_in);
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[0].status, SlotRuntimeStatus::GuardBlocked);
    assert!(out.state.slots[0].armed);

    let out = ctrl.step(&base_input(
        2_000,
        &profile,
        [ready(false, 0.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast.map(|c| c.slot_idx), Some(0));
    assert_eq!(out.state.slots[0].status, SlotRuntimeStatus::Casting);

    // (B) Energy drain < min_energy -> waits as LowEnergy, then recovers once energy >= min_energy.
    let mut ctrl_e = AbilityController::new();
    ctrl_e.step(&base_input(
        0,
        &profile,
        [ready(true, 0.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    let mut low_e = base_input(
        1_000,
        &profile,
        [ready(false, 0.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    );
    low_e.energy = 5.0;
    let out = ctrl_e.step(&low_e);
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[0].status, SlotRuntimeStatus::LowEnergy);
    assert!(out.state.slots[0].armed);

    let out = ctrl_e.step(&base_input(
        2_000,
        &profile,
        [ready(false, 0.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast.map(|c| c.slot_idx), Some(0));

    // (C) Brief energy dip while STILL active, followed by recovery while active, then manual off -> disarms.
    let mut ctrl_recover = AbilityController::new();
    ctrl_recover.step(&base_input(
        0,
        &profile,
        [ready_channeled(true, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    let mut dip = base_input(
        500,
        &profile,
        [ready_channeled(true, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    );
    dip.energy = 10.0;
    ctrl_recover.step(&dip);
    // Healthy again while still active:
    ctrl_recover.step(&base_input(
        1_000,
        &profile,
        [ready_channeled(true, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    // Manual toggle-off:
    let out = ctrl_recover.step(&base_input(
        1_500,
        &profile,
        [ready_channeled(false, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[0].status, SlotRuntimeStatus::WaitingForManualCast);
    assert!(!out.state.slots[0].armed);

    // (D) Respawn pit drop -> stays armed and recasts.
    let mut ctrl_pit = AbilityController::new();
    ctrl_pit.step(&base_input(
        0,
        &profile,
        [ready(true, 0.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    let mut pit_in = base_input(
        1_000,
        &profile,
        [ready(false, 0.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    );
    pit_in.respawn_pit_drop = true;
    let out = ctrl_pit.step(&pit_in);
    assert_eq!(out.cast.map(|c| c.slot_idx), Some(0));
    assert!(out.state.slots[0].armed);

    // (E) Nullifier seen on the tick BEFORE active flips false -> still counts as abnormal drop.
    let mut ctrl_lag = AbilityController::new();
    let mut null_while_active = base_input(
        0,
        &profile,
        [ready(true, 0.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    );
    null_while_active.nullified = true;
    null_while_active.guard_allow_abilities = false;
    ctrl_lag.step(&null_while_active);

    let out = ctrl_lag.step(&base_input(
        100,
        &profile,
        [ready(false, 0.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast.map(|c| c.slot_idx), Some(0));
    assert!(out.state.slots[0].armed);
}

#[test]
fn archwing_and_necramech_evaluate_all_four_slots_and_guard_preserves_arming() {
    for form in [AvatarForm::Archwing, AvatarForm::Necramech] {
        let mut ctrl = AbilityController::new();
        let mut profile = AbilityProfile::default();
        profile.slots[3] = rule(AbilityRuleMode::Upkeep { threshold_s: 2.0 }, false);

        // Guard blocked while active -> still arms slot 4 (idx 3), emits no cast.
        let mut guard_in = base_input(
            0,
            &profile,
            [
                AbilitySlotTelemetry::Unavailable,
                AbilitySlotTelemetry::Unavailable,
                AbilitySlotTelemetry::Unavailable,
                ready(true, 10.0, true),
            ],
        );
        guard_in.form = form;
        guard_in.profile_key = "test:form";
        guard_in.guard_allow_abilities = false;
        guard_in.guard_reason = Some("hacking");
        let out = ctrl.step(&guard_in);
        assert_eq!(out.cast, None);
        assert_eq!(out.state.form, form);
        assert_eq!(out.state.slots[3].slot, 4);
        assert_eq!(out.state.slots[3].status, SlotRuntimeStatus::GuardBlocked);
        assert!(out.state.slots[3].armed);

        // Guard clears and remaining drops below threshold -> slot 4 casts!
        let mut ok_in = base_input(
            9_000,
            &profile,
            [
                AbilitySlotTelemetry::Unavailable,
                AbilitySlotTelemetry::Unavailable,
                AbilitySlotTelemetry::Unavailable,
                ready(true, 1.5, true),
            ],
        );
        ok_in.form = form;
        ok_in.profile_key = "test:form";
        let out = ctrl.step(&ok_in);
        assert_eq!(out.cast.map(|c| c.slot_idx), Some(3));
        assert_eq!(out.state.slots[3].status, SlotRuntimeStatus::Casting);
        assert_eq!(out.state.active_profile_key, "test:form");
    }
}

#[test]
fn non_finite_remaining_and_negative_threshold_fail_closed() {
    let mut ctrl = AbilityController::new();
    let mut profile = AbilityProfile::default();
    profile.slots[0] = rule(AbilityRuleMode::Upkeep { threshold_s: -2.0 }, true);

    // Active with NaN remaining_s: fail-closed (no spurious cast).
    let out = ctrl.step(&base_input(
        0,
        &profile,
        [ready(true, f32::NAN, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[0].status, SlotRuntimeStatus::Armed);

    // Active with remaining_s > 0.0 (negative threshold clamped to 0.0): no cast.
    let out = ctrl.step(&base_input(
        500,
        &profile,
        [ready(true, 0.2, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast, None);

    // Expired (0.0 <= 0.0): casts.
    let out = ctrl.step(&base_input(
        1_000,
        &profile,
        [ready(false, 0.0, true), AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable, AbilitySlotTelemetry::Unavailable],
    ));
    assert_eq!(out.cast.map(|c| c.slot_idx), Some(0));
}

#[test]
fn fail_closed_on_unavailable_for_upkeep_and_keep_active_while_periodic_still_casts() {
    let mut ctrl = AbilityController::new();
    let mut profile = AbilityProfile::default();
    profile.slots[0] = rule(AbilityRuleMode::Upkeep { threshold_s: 2.0 }, true);
    profile.slots[1] = rule(AbilityRuleMode::KeepActive, true);
    profile.slots[2] = rule(AbilityRuleMode::Periodic { interval_s: 1.0 }, true);

    let unavail = [AbilitySlotTelemetry::Unavailable; 4];

    let out = ctrl.step(&base_input(0, &profile, unavail));
    assert_eq!(out.state.slots[0].status, SlotRuntimeStatus::MemUnavailable);
    assert_eq!(out.state.slots[1].status, SlotRuntimeStatus::MemUnavailable);
    assert_eq!(out.state.slots[2].status, SlotRuntimeStatus::Casting);
    assert_eq!(out.cast.map(|c| c.slot_idx), Some(2));

    // Before 1.0 s elapses: Periodic waits in Armed.
    let out = ctrl.step(&base_input(999, &profile, unavail));
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[2].status, SlotRuntimeStatus::Armed);

    // At 1.0 s: Periodic casts again even with Unavailable telemetry.
    let out = ctrl.step(&base_input(1_000, &profile, unavail));
    assert_eq!(out.cast.map(|c| c.slot_idx), Some(2));
}

#[test]
fn periodic_auto_start_false_waits_for_interval_and_enforces_min_interval() {
    let mut ctrl = AbilityController::new();
    let mut profile = AbilityProfile::default();
    profile.slots[0] = rule(AbilityRuleMode::Periodic { interval_s: 2.0 }, false);

    // Entering combat at t=1000: first cast due at t=3000.
    let out = ctrl.step(&base_input(1_000, &profile, [AbilitySlotTelemetry::Unavailable; 4]));
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[0].status, SlotRuntimeStatus::Armed);

    let out = ctrl.step(&base_input(2_999, &profile, [AbilitySlotTelemetry::Unavailable; 4]));
    assert_eq!(out.cast, None);

    let out = ctrl.step(&base_input(3_000, &profile, [AbilitySlotTelemetry::Unavailable; 4]));
    assert_eq!(out.cast.map(|c| c.slot_idx), Some(0));

    // Next cast at t=5000.
    let out = ctrl.step(&base_input(4_999, &profile, [AbilitySlotTelemetry::Unavailable; 4]));
    assert_eq!(out.cast, None);
    let out = ctrl.step(&base_input(5_000, &profile, [AbilitySlotTelemetry::Unavailable; 4]));
    assert_eq!(out.cast.map(|c| c.slot_idx), Some(0));

    // Sub-0.25s interval clamps to 0.25 s (250 ms), and still respects 600 ms slot lockout on repeats.
    let mut ctrl_fast = AbilityController::new();
    let mut fast_profile = AbilityProfile::default();
    fast_profile.slots[0] = rule(AbilityRuleMode::Periodic { interval_s: 0.05 }, false);

    assert_eq!(
        ctrl_fast
            .step(&base_input(0, &fast_profile, [AbilitySlotTelemetry::Unavailable; 4]))
            .cast,
        None
    );
    assert_eq!(
        ctrl_fast
            .step(&base_input(249, &fast_profile, [AbilitySlotTelemetry::Unavailable; 4]))
            .cast,
        None
    );
    assert_eq!(
        ctrl_fast
            .step(&base_input(250, &fast_profile, [AbilitySlotTelemetry::Unavailable; 4]))
            .cast
            .map(|c| c.slot_idx),
        Some(0)
    );
    // Due again at 500 ms, but blocked by 600 ms per-slot lockout until 850 ms.
    let locked = ctrl_fast.step(&base_input(
        500,
        &fast_profile,
        [AbilitySlotTelemetry::Unavailable; 4],
    ));
    assert_eq!(locked.cast, None);
    assert_eq!(locked.state.slots[0].status, SlotRuntimeStatus::Lockout);
    assert_eq!(
        ctrl_fast
            .step(&base_input(850, &fast_profile, [AbilitySlotTelemetry::Unavailable; 4]))
            .cast
            .map(|c| c.slot_idx),
        Some(0)
    );
}

#[test]
fn operator_form_only_evaluates_first_two_slots() {
    let mut ctrl = AbilityController::new();
    let mut profile = AbilityProfile::default();
    for slot in &mut profile.slots {
        *slot = rule(AbilityRuleMode::Periodic { interval_s: 1.0 }, true);
    }

    let mut input = base_input(0, &profile, [AbilitySlotTelemetry::Unavailable; 4]);
    input.form = AvatarForm::Operator;
    input.profile_key = "operator:default";

    let out0 = ctrl.step(&input);
    assert_eq!(out0.cast.map(|c| c.slot_idx), Some(0));
    assert_eq!(out0.state.slots[2].status, SlotRuntimeStatus::Disabled);
    assert_eq!(out0.state.slots[3].status, SlotRuntimeStatus::Disabled);
    assert!(!out0.state.slots[2].armed);
    assert!(!out0.state.slots[3].armed);

    // Slot 1 fires after inter-slot gap (250 ms).
    input.now_ms = 250;
    let out1 = ctrl.step(&input);
    assert_eq!(out1.cast.map(|c| c.slot_idx), Some(1));

    // Slots 2 and 3 remain disabled and never fire even after gap clears.
    input.now_ms = 600;
    let out2 = ctrl.step(&input);
    assert_eq!(out2.cast, None);
    assert_eq!(out2.state.slots[2].status, SlotRuntimeStatus::Disabled);
    assert_eq!(out2.state.slots[3].status, SlotRuntimeStatus::Disabled);
}

#[test]
fn anti_spam_enforces_slot_lockout_600ms_and_inter_slot_gap_250ms() {
    let mut ctrl = AbilityController::new();
    let mut profile = AbilityProfile::default();
    profile.slots[0] = rule(AbilityRuleMode::Upkeep { threshold_s: 2.0 }, true);
    profile.slots[1] = rule(AbilityRuleMode::Upkeep { threshold_s: 2.0 }, true);

    let both_need = [
        ready(false, 0.0, true),
        ready(false, 0.0, true),
        AbilitySlotTelemetry::Unavailable,
        AbilitySlotTelemetry::Unavailable,
    ];

    // t=1000: serialized — only slot 0 emits, slot 1 waits in Lockout.
    let out = ctrl.step(&base_input(1_000, &profile, both_need));
    assert_eq!(out.cast.map(|c| c.slot_idx), Some(0));
    assert_eq!(out.state.slots[0].status, SlotRuntimeStatus::Casting);
    assert_eq!(out.state.slots[1].status, SlotRuntimeStatus::Lockout);

    // t=1249 (< 1000 + 250): inter-slot gap blocks slot 1.
    let out = ctrl.step(&base_input(1_249, &profile, both_need));
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[0].status, SlotRuntimeStatus::Lockout);
    assert_eq!(out.state.slots[1].status, SlotRuntimeStatus::Lockout);

    // t=1250 (== 1000 + 250): slot 1 casts; slot 0 still locked until 1600.
    let out = ctrl.step(&base_input(1_250, &profile, both_need));
    assert_eq!(out.cast.map(|c| c.slot_idx), Some(1));
    assert_eq!(out.state.slots[0].status, SlotRuntimeStatus::Lockout);
    assert_eq!(out.state.slots[1].status, SlotRuntimeStatus::Casting);

    // t=1599 (< 1000 + 600): slot 0 still in per-slot lockout.
    let out = ctrl.step(&base_input(1_599, &profile, both_need));
    assert_eq!(out.cast, None);

    // t=1600 (== 1000 + 600, and >= 1250 + 250): slot 0 can cast again.
    let out = ctrl.step(&base_input(1_600, &profile, both_need));
    assert_eq!(out.cast.map(|c| c.slot_idx), Some(0));
}

#[test]
fn gesture_hold_clamping_min_energy_and_guard_blocking() {
    let mut ctrl = AbilityController::new();
    let mut profile = AbilityProfile::default();
    profile.slots[0] = AbilitySlotRule {
        mode: AbilityRuleMode::Upkeep { threshold_s: 2.0 },
        gesture: CastGesture::Hold { hold_ms: 50 }, // clamps up to 150
        min_energy: 50.0,
        auto_start: true,
    };
    profile.slots[1] = AbilitySlotRule {
        mode: AbilityRuleMode::Upkeep { threshold_s: 2.0 },
        gesture: CastGesture::Hold { hold_ms: 5_000 }, // clamps down to 2000
        min_energy: 25.0,
        auto_start: true,
    };

    let slots = [
        ready(false, 0.0, true),
        ready(false, 0.0, true),
        AbilitySlotTelemetry::Unavailable,
        AbilitySlotTelemetry::Unavailable,
    ];

    // Guard blocked: suppresses all casts and forwards guard_reason.
    let mut blocked = base_input(0, &profile, slots);
    blocked.guard_allow_abilities = false;
    blocked.guard_reason = Some("ui_modal");
    let out = ctrl.step(&blocked);
    assert_eq!(out.cast, None);
    assert_eq!(out.state.guard_reason.as_deref(), Some("ui_modal"));
    assert_eq!(out.state.slots[0].status, SlotRuntimeStatus::GuardBlocked);
    assert_eq!(out.state.slots[1].status, SlotRuntimeStatus::GuardBlocked);

    // Energy 30 < 50 (slot 0 LowEnergy), >= 25 (slot 1 casts with hold_ms clamped to 2000).
    let mut low = base_input(1_000, &profile, slots);
    low.energy = 30.0;
    let out = ctrl.step(&low);
    assert_eq!(out.state.slots[0].status, SlotRuntimeStatus::LowEnergy);
    assert_eq!(
        out.cast,
        Some(AbilityCastCommand {
            slot_idx: 1,
            hold_ms: 2000,
            reason: "upkeep_cast",
        })
    );

    // Energy 80 during slot 1's 2000 ms hold + 250 ms gap: slot 0 must stay locked out until 3250 ms.
    let mut still_holding = base_input(1_250, &profile, slots);
    still_holding.energy = 80.0;
    let out = ctrl.step(&still_holding);
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[0].status, SlotRuntimeStatus::Lockout);

    // After hold completes + inter-slot gap (1000 + 2000 + 250 = 3250 ms): slot 0 casts with hold_ms clamped to 150.
    let mut ok = base_input(3_250, &profile, slots);
    ok.energy = 80.0;
    let out = ctrl.step(&ok);
    assert_eq!(
        out.cast,
        Some(AbilityCastCommand {
            slot_idx: 0,
            hold_ms: 150,
            reason: "upkeep_cast",
        })
    );
}

#[test]
fn hold_cast_extends_inter_slot_gap_so_other_slots_cannot_truncate_hold() {
    let mut ctrl = AbilityController::new();
    let mut profile = AbilityProfile::default();
    profile.slots[0] = AbilitySlotRule {
        mode: AbilityRuleMode::Upkeep { threshold_s: 2.0 },
        gesture: CastGesture::Hold { hold_ms: 500 },
        min_energy: 25.0,
        auto_start: true,
    };
    profile.slots[1] = rule(AbilityRuleMode::Upkeep { threshold_s: 2.0 }, true);

    let both_need = [
        ready(false, 0.0, true),
        ready(false, 0.0, true),
        AbilitySlotTelemetry::Unavailable,
        AbilitySlotTelemetry::Unavailable,
    ];

    // t=0: slot 0 starts a 500 ms Hold.
    let out = ctrl.step(&base_input(0, &profile, both_need));
    assert_eq!(
        out.cast,
        Some(AbilityCastCommand {
            slot_idx: 0,
            hold_ms: 500,
            reason: "upkeep_cast",
        })
    );

    // t=250 (old bug point) and t=749 (< 500 + 250): slot 1 must remain locked out.
    for t in [250, 500, 749] {
        let locked = ctrl.step(&base_input(t, &profile, both_need));
        assert_eq!(locked.cast, None, "slot 1 must not truncate slot 0 hold at t={t}");
        assert_eq!(locked.state.slots[1].status, SlotRuntimeStatus::Lockout);
    }

    // t=750 (== 500 + 250): slot 1 can now fire cleanly.
    let out = ctrl.step(&base_input(750, &profile, both_need));
    assert_eq!(out.cast.map(|c| c.slot_idx), Some(1));
    assert_eq!(out.state.slots[1].status, SlotRuntimeStatus::Casting);
}

#[test]
fn hold_cast_extends_same_slot_lockout_until_hold_plus_600ms() {
    let mut ctrl = AbilityController::new();
    let mut profile = AbilityProfile::default();
    profile.slots[0] = AbilitySlotRule {
        mode: AbilityRuleMode::Upkeep { threshold_s: 2.0 },
        gesture: CastGesture::Hold { hold_ms: 1200 },
        min_energy: 25.0,
        auto_start: true,
    };

    let need = [
        ready(false, 0.0, true),
        AbilitySlotTelemetry::Unavailable,
        AbilitySlotTelemetry::Unavailable,
        AbilitySlotTelemetry::Unavailable,
    ];

    // t=0: slot 0 starts a 1200 ms Hold.
    let out = ctrl.step(&base_input(0, &profile, need));
    assert_eq!(
        out.cast,
        Some(AbilityCastCommand {
            slot_idx: 0,
            hold_ms: 1200,
            reason: "upkeep_cast",
        })
    );

    // t=600 (old bug point) and t=1799 (< 1200 + 600): must not re-emit mid-hold.
    for t in [600, 1_200, 1_799] {
        let locked = ctrl.step(&base_input(t, &profile, need));
        assert_eq!(locked.cast, None, "slot 0 must not re-emit mid-hold at t={t}");
        assert_eq!(locked.state.slots[0].status, SlotRuntimeStatus::Lockout);
    }

    // t=1800 (== 1200 + 600): slot 0 may recast again.
    let out = ctrl.step(&base_input(1_800, &profile, need));
    assert_eq!(
        out.cast,
        Some(AbilityCastCommand {
            slot_idx: 0,
            hold_ms: 1200,
            reason: "upkeep_cast",
        })
    );
}

#[test]
fn policy_claimed_slots_matches_policy_adapter_and_takes_priority() {
    let policy = LocomotionPolicy::default();

    assert_eq!(policy_claimed_slots(&policy, FrameKind::Generic, true), [false; 4]);
    assert_eq!(policy_claimed_slots(&policy, FrameKind::Titania, true), [false, false, false, true]);
    assert_eq!(policy_claimed_slots(&policy, FrameKind::Wukong, true), [false, true, false, false]);
    assert_eq!(policy_claimed_slots(&policy, FrameKind::Volt, true), [false, true, false, false]);
    assert_eq!(policy_claimed_slots(&policy, FrameKind::Gauss, true), [true, false, false, false]);
    assert_eq!(policy_claimed_slots(&policy, FrameKind::Nova, true), [false, false, true, false]);
    assert_eq!(policy_claimed_slots(&policy, FrameKind::Zephyr, true), [true, false, false, false]);
    assert_eq!(policy_claimed_slots(&policy, FrameKind::Saryn, true), [false, true, false, false]);

    // Autorun off -> no slots claimed.
    assert_eq!(policy_claimed_slots(&policy, FrameKind::Titania, false), [false; 4]);
    assert_eq!(policy_claimed_slots(&policy, FrameKind::Volt, false), [false; 4]);

    // Individual frame disabled -> no slots claimed.
    let mut no_volt = policy;
    no_volt.frames.volt = false;
    assert_eq!(policy_claimed_slots(&no_volt, FrameKind::Volt, true), [false; 4]);

    // FrameSourceMode::AbilitiesOff -> no slots claimed.
    let mut off_policy = policy;
    off_policy.frame_source = FrameSourceMode::AbilitiesOff;
    assert_eq!(policy_claimed_slots(&off_policy, FrameKind::Gauss, true), [false; 4]);

    // Priority in AbilityController: Volt slot 2 (idx 1) claimed by PolicyAdapter -> PolicyOwned,
    // while slot 1 (idx 0) still casts normally.
    let mut ctrl = AbilityController::new();
    let mut profile = AbilityProfile::default();
    profile.slots[0] = rule(AbilityRuleMode::Upkeep { threshold_s: 2.0 }, true);
    profile.slots[1] = rule(AbilityRuleMode::Upkeep { threshold_s: 2.0 }, true);

    let mut input = base_input(
        0,
        &profile,
        [
            ready(false, 0.0, true),
            ready(false, 0.0, true),
            AbilitySlotTelemetry::Unavailable,
            AbilitySlotTelemetry::Unavailable,
        ],
    );
    input.policy_claimed_slots = policy_claimed_slots(&policy, FrameKind::Volt, true);

    let out = ctrl.step(&input);
    assert_eq!(out.cast.map(|c| c.slot_idx), Some(0));
    assert_eq!(out.state.slots[1].status, SlotRuntimeStatus::PolicyOwned);
    assert!(!out.state.slots[1].armed);

    // Even after slot 0 becomes active and gap clears, slot 1 stays PolicyOwned and never casts.
    input.now_ms = 1_000;
    input.slots[0] = ready(true, 10.0, true);
    let out = ctrl.step(&input);
    assert_eq!(out.cast, None);
    assert_eq!(out.state.slots[1].status, SlotRuntimeStatus::PolicyOwned);
}

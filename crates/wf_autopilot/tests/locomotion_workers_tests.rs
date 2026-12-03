use wf_autopilot::locomotion::{
    step_tailwind_dash, AbilityHotkey, ArchwingWorker, GaussWorker, KDriveWorker,
    LocomotionCoordinator, LocomotionCtx, LocomotionWorker, NavDirectionSource, NovaWorker,
    OperatorWorker, ParkourModifierWorker, ParkourWorker, SharkwingWorker, TitaniaWorker,
    TransitionPhase, VoltWorker, WorkerId, WukongWorker, ZephyrWorker,
};
use wf_autopilot::physics::TasWorldRef;
use wf_autopilot::state::{AgentState, MoveMode, TasAction};
use wf_autopilot::tas_arbiter::{SCAN_1, SCAN_5};
use wf_proto::{CapabilitySnapshot, FastPose, FrameKind, LocomotionPolicy, VehicleKind};

fn base_indoor_ctx() -> LocomotionCtx {
    LocomotionCtx {
        state: AgentState::new_grounded([0.0, 0.0, 0.0]),
        pose: FastPose::default(),
        snapshot: CapabilitySnapshot::default(),
        policy: LocomotionPolicy::default(),
        nav: NavDirectionSource::IndoorCorridor {
            dir: [0.0, 0.0, 1.0],
            local_goal: [0.0, 0.0, 40.0],
            corridor_straight_m: 40.0,
            ceiling_clearance_m: 8.0,
        },
        dist_to_goal_m: 40.0,
        los_clear_m: 40.0,
        ..LocomotionCtx::default()
    }
}

fn base_landscape_ctx() -> LocomotionCtx {
    LocomotionCtx {
        state: AgentState::new_grounded([0.0, 0.0, 0.0]),
        pose: FastPose::default(),
        snapshot: CapabilitySnapshot::default(),
        policy: LocomotionPolicy::default(),
        nav: NavDirectionSource::LandscapeSky {
            dir: [0.0, 0.15, 0.988],
            local_goal: [0.0, 20.0, 200.0],
            sky_clear_m: 150.0,
            ceiling_clearance_m: 80.0,
        },
        dist_to_goal_m: 200.0,
        los_clear_m: 150.0,
        ..LocomotionCtx::default()
    }
}

#[test]
fn parkour_worker_generates_ground_and_air_candidates_and_steps_physics() {
    let w = ParkourWorker;
    assert_eq!(w.id(), WorkerId::Parkour);
    assert_eq!(w.transition_hotkey(), None);

    let ctx = base_indoor_ctx();
    assert!(w.can_enter(&ctx));
    assert!(!w.should_exit(&ctx));

    let mut out = Vec::new();
    w.generate_candidates(&ctx, &mut out);
    assert!(
        out.iter().any(|a| matches!(a.tas_action, TasAction::BulletJump { .. })),
        "grounded clear corridor should offer BulletJump"
    );

    let world = TasWorldRef::default();
    let next = w.step_physics(&ctx.state, &out[0], 0.1, &world);
    assert!(next.pos[2] > ctx.state.pos[2], "parkour step should advance forward");

    let mut water_ctx = ctx;
    water_ctx.state.in_water = true;
    assert!(w.should_exit(&water_ctx));
}

#[test]
fn operator_worker_contract_entry_exit_and_void_sling() {
    let w = OperatorWorker;
    assert_eq!(w.id(), WorkerId::Operator);
    assert_eq!(w.transition_hotkey(), Some(AbilityHotkey::Transference));

    let mut ctx = base_indoor_ctx();
    ctx.policy.allow_operator = true;
    ctx.snapshot.operator_available = true;
    ctx.snapshot.operator_energy = 80.0;
    ctx.dist_to_goal_m = 45.0;
    assert!(w.can_enter(&ctx));
    assert!(!w.should_exit(&ctx));

    let mut out = Vec::new();
    w.generate_candidates(&ctx, &mut out);
    assert!(out.iter().any(|a| matches!(a.tas_action, TasAction::VoidSling { .. })));

    ctx.snapshot.operator_energy = 10.0;
    assert!(w.should_exit(&ctx));
}

#[test]
fn archwing_and_sharkwing_6dof_workers_contract() {
    let aw = ArchwingWorker;
    assert_eq!(aw.id(), WorkerId::Archwing);
    assert_eq!(aw.transition_hotkey(), Some(AbilityHotkey::ArchwingLauncher));

    let mut ctx = base_landscape_ctx();
    ctx.snapshot.archwing_gear_ready = true;
    assert!(aw.can_enter(&ctx));
    assert!(!aw.should_exit(&ctx));

    let mut out = Vec::new();
    aw.generate_candidates(&ctx, &mut out);
    let act = out.first().expect("archwing candidate");
    assert!(matches!(act.tas_action, TasAction::FlightThrust3D { boost: true, .. }));
    assert!(act.archwing_blink, "clear 150m LOS should allow Archwing Blink");

    let world = TasWorldRef::default();
    let next = aw.step_physics(&ctx.state, act, 0.1, &world);
    assert!(next.pos[2] > 50.0, "archwing blink + thrust should cover large distance");

    // Indoor forces Archwing exit.
    let indoor = base_indoor_ctx();
    assert!(!aw.can_enter(&indoor));
    assert!(aw.should_exit(&indoor));

    // Sharkwing activates strictly in water.
    let sw = SharkwingWorker;
    assert_eq!(sw.id(), WorkerId::Sharkwing);
    assert_eq!(sw.transition_hotkey(), None);
    assert!(!sw.can_enter(&indoor));

    let mut water_ctx = indoor;
    water_ctx.state.in_water = true;
    assert!(sw.can_enter(&water_ctx));
    assert!(!sw.should_exit(&water_ctx));
    out.clear();
    sw.generate_candidates(&water_ctx, &mut out);
    assert!(matches!(out[0].tas_action, TasAction::FlightThrust3D { .. }));
}

#[test]
fn kdrive_worker_turns_jumps_and_dismounts_near_cave() {
    let kd = KDriveWorker;
    assert_eq!(kd.id(), WorkerId::KDrive);
    assert_eq!(kd.transition_hotkey(), Some(AbilityHotkey::KDriveLauncher));

    let mut ctx = base_landscape_ctx();
    ctx.policy.allow_archwing = false;
    ctx.snapshot.kdrive_gear_ready = true;
    ctx.small_obstacle_ahead = true;
    assert!(kd.can_enter(&ctx));

    let mut out = Vec::new();
    kd.generate_candidates(&ctx, &mut out);
    assert!(out[0].kdrive_jump);
    assert!(matches!(out[0].tas_action, TasAction::DoubleJump { .. }));

    let world = TasWorldRef::default();
    let next = kd.step_physics(&ctx.state, &out[0], 0.1, &world);
    assert!(next.pos[1] > ctx.state.pos[1], "kdrive obstacle jump should lift off ground");

    ctx.cave_or_interact_dist_m = Some(10.0);
    assert!(kd.should_exit(&ctx), "K-Drive must dismount within dismount radius");
}

#[test]
fn titania_and_wukong_flight_workers_contract() {
    let titania = TitaniaWorker;
    assert_eq!(titania.id(), WorkerId::Titania);
    assert_eq!(titania.transition_hotkey(), Some(AbilityHotkey::AbilitySlot(4)));

    let mut tctx = base_indoor_ctx();
    tctx.snapshot.frame = FrameKind::Titania;
    tctx.snapshot.frame_energy = 80.0;
    assert!(titania.can_enter(&tctx));

    let mut out = Vec::new();
    titania.generate_candidates(&tctx, &mut out);
    assert!(matches!(out[0].tas_action, TasAction::FlightThrust3D { .. }));

    tctx.approaching_cave_or_interact = true;
    assert!(titania.should_exit(&tctx));

    let wukong = WukongWorker;
    assert_eq!(wukong.id(), WorkerId::Wukong);
    assert_eq!(wukong.transition_hotkey(), Some(AbilityHotkey::AbilitySlot(2)));

    let mut wctx = base_indoor_ctx();
    wctx.snapshot.frame = FrameKind::Wukong;
    wctx.snapshot.frame_energy = 60.0;
    assert!(wukong.can_enter(&wctx));

    out.clear();
    wukong.generate_candidates(&wctx, &mut out);
    assert!(out[0].bypass_laser_barriers, "Wukong Cloud Walker bypasses laser barriers");
}

#[test]
fn volt_and_nova_parkour_modifiers_augment_candidates() {
    let volt = VoltWorker;
    assert_eq!(volt.id(), WorkerId::Volt);

    let mut vctx = base_indoor_ctx();
    vctx.snapshot.frame = FrameKind::Volt;
    vctx.snapshot.frame_energy = 60.0;
    vctx.snapshot.speed_buff_remaining_s = 0.0;
    let mut out = Vec::new();
    volt.augment_candidates(&vctx, &mut out);
    assert!(out.iter().any(|a| a.tas_action == TasAction::AbilityCast(2)));
    assert_eq!(volt.hold_key(&vctx.state, &out[0]), None);

    let nova = NovaWorker;
    assert_eq!(nova.id(), WorkerId::Nova);

    let mut nctx = base_indoor_ctx();
    nctx.snapshot.frame = FrameKind::Nova;
    nctx.snapshot.frame_energy = 100.0;
    nctx.los_clear_m = 35.0;
    nctx.dist_to_goal_m = 40.0;
    nctx.valid_landing_floor = true;
    out.clear();
    nova.augment_candidates(&nctx, &mut out);
    assert!(
        out.iter().any(|a| matches!(a.tas_action, TasAction::WormholeCast { .. })),
        "Nova should augment with WormholeCast when LOS and landing floor are valid"
    );
}

#[test]
fn gauss_modifier_holds_key_1_and_cancels_before_sharp_turn() {
    let gauss = GaussWorker;
    assert_eq!(gauss.id(), WorkerId::Gauss);

    let mut ctx = base_indoor_ctx();
    ctx.snapshot.frame = FrameKind::Gauss;
    ctx.snapshot.frame_energy = 80.0;
    ctx.state.frame_energy = 80.0;

    let mut out = Vec::new();
    gauss.augment_candidates(&ctx, &mut out);
    let rush = out.first().expect("Gauss Mach Rush candidate");
    assert_eq!(rush.hold_scan_code, Some(SCAN_1));
    assert_eq!(gauss.hold_key(&ctx.state, rush), Some(SCAN_1));

    // Sharp turn ahead inside cancel distance -> proactive Slide cancel, release [1].
    ctx.nav = NavDirectionSource::IndoorCorridor {
        dir: [0.0, 0.0, 1.0],
        local_goal: [0.0, 0.0, 6.0],
        corridor_straight_m: 6.0,
        ceiling_clearance_m: 8.0,
    };
    ctx.upcoming_turn_deg = 65.0;
    ctx.state.mode = MoveMode::SpeedSprint;
    out.clear();
    gauss.augment_candidates(&ctx, &mut out);
    let cancel = out.first().expect("Gauss cancel candidate");
    assert!(cancel.pre_turn_cancelled);
    assert!(matches!(cancel.tas_action, TasAction::Slide { .. }));
    assert_eq!(cancel.hold_scan_code, None);
    assert_eq!(gauss.hold_key(&ctx.state, cancel), None);
}

#[test]
fn zephyr_modifier_models_tailwind_ballistic_dash_not_permanent_flight3d() {
    let zephyr = ZephyrWorker;
    assert_eq!(zephyr.id(), WorkerId::Zephyr);

    let mut ctx = base_indoor_ctx();
    ctx.snapshot.frame = FrameKind::Zephyr;
    ctx.snapshot.frame_energy = 80.0;

    let mut out = Vec::new();
    zephyr.augment_candidates(&ctx, &mut out);
    let dash = out.first().expect("Zephyr TailWind candidate");
    assert!(dash.tailwind_dash);
    assert_eq!(dash.tas_action, TasAction::AbilityCast(1));
    assert_eq!(zephyr.hold_key(&ctx.state, dash), None);

    // Ballistic TailWind kinematics: fast forward impulse, ParkourAir (NOT Flight3D), subject to gravity.
    let world = TasWorldRef::default();
    let s1 = step_tailwind_dash(&ctx.state, [0.0, 0.2, 0.98], 0.15, &world);
    assert_eq!(s1.mode, MoveMode::ParkourAir);
    assert_ne!(s1.mode, MoveMode::Flight3D, "Zephyr TailWind must not enter permanent Flight3D");
    assert!(s1.pos[2] > 3.5, "TailWind dash should produce high forward displacement");
    let s2 = step_tailwind_dash(&s1, [0.0, 0.0, 1.0], 0.25, &world);
    assert!(s2.vel[1] < s1.vel[1], "TailWind dash remains ballistic under gravity");
}

#[test]
fn coordinator_transition_gate_confirms_then_backoff_falls_back_to_parkour_and_sharkwing() {
    let mut coord = LocomotionCoordinator::with_transition_timing(50, 200, 2, 3000);
    let mut ctx = base_indoor_ctx();
    ctx.policy.allow_operator = true;
    ctx.snapshot.operator_available = true;
    ctx.snapshot.operator_energy = 90.0;
    ctx.dist_to_goal_m = 45.0;

    // Tick 1: requests Operator transition (presses SCAN_5).
    ctx.now_ms = 1000;
    let t1 = coord.tick(&ctx);
    assert_eq!(t1.transition_phase, TransitionPhase::Requested);
    assert_eq!(t1.transition_key_down, Some(SCAN_5));
    assert_eq!(t1.active_worker, WorkerId::Parkour);

    // Tick 2: hold expired, waiting for FastPose confirmation.
    ctx.now_ms = 1080;
    let t2 = coord.tick(&ctx);
    assert_eq!(t2.transition_phase, TransitionPhase::WaitingConfirm);
    assert_eq!(t2.transition_key_down, None);

    // Tick 3: retry attempt 2.
    ctx.now_ms = 1220;
    let t3 = coord.tick(&ctx);
    assert_eq!(t3.transition_phase, TransitionPhase::Requested);
    assert_eq!(t3.transition_key_down, Some(SCAN_5));

    // Tick 4: retry 2 times out -> Backoff + immediate Parkour fallback!
    ctx.now_ms = 1500;
    let t4 = coord.tick(&ctx);
    assert_eq!(t4.transition_phase, TransitionPhase::Backoff);
    assert_eq!(t4.active_worker, WorkerId::Parkour);
    assert!(coord.is_in_backoff(WorkerId::Operator, 1600));

    // While in backoff, coordinator stays on Parkour without spamming SCAN_5.
    ctx.now_ms = 2000;
    let t5 = coord.tick(&ctx);
    assert_eq!(t5.active_worker, WorkerId::Parkour);
    assert_eq!(t5.transition_key_down, None);

    // If agent enters water during backoff/transition failure, immediate Sharkwing fallback!
    ctx.state.in_water = true;
    ctx.now_ms = 2100;
    let t_water = coord.tick(&ctx);
    assert_eq!(t_water.active_worker, WorkerId::Sharkwing);

    // After backoff expires and out of water, Operator transition can succeed when FastPose confirms.
    ctx.state.in_water = false;
    ctx.now_ms = 5000;
    let t6 = coord.tick(&ctx);
    assert_eq!(t6.transition_phase, TransitionPhase::Requested);
    assert_eq!(t6.transition_key_down, Some(SCAN_5));

    ctx.pose.in_operator = true;
    ctx.snapshot.vehicle = VehicleKind::Operator;
    ctx.now_ms = 5040;
    let t7 = coord.tick(&ctx);
    assert_eq!(t7.transition_phase, TransitionPhase::Confirmed);
    assert_eq!(t7.active_worker, WorkerId::Operator);
    assert!(matches!(t7.chosen_action.tas_action, TasAction::VoidSling { .. }));
}

#[test]
fn coordinator_runs_unified_pipeline_for_indoor_and_landscape_sources() {
    let mut coord = LocomotionCoordinator::new();

    // Indoor: Gauss modifier runs through the coordinator on Parkour base and holds [1].
    let mut indoor = base_indoor_ctx();
    indoor.snapshot.frame = FrameKind::Gauss;
    indoor.snapshot.frame_energy = 90.0;
    indoor.state.frame_energy = 90.0;
    indoor.now_ms = 100;
    let out_in = coord.tick(&indoor);
    assert_eq!(out_in.active_worker, WorkerId::Parkour);
    assert_eq!(out_in.chosen_action.worker, WorkerId::Gauss);
    assert_eq!(out_in.hold_scan_code, Some(SCAN_1));

    // Landscape: same coordinator transitions to Archwing when LandscapeSky is provided and confirmed.
    let mut land = base_landscape_ctx();
    land.snapshot.archwing_gear_ready = true;
    land.now_ms = 200;
    let req = coord.tick(&land);
    assert_eq!(req.transition_phase, TransitionPhase::Requested);

    land.pose.in_archwing = true;
    land.snapshot.vehicle = VehicleKind::Archwing;
    land.now_ms = 240;
    let confirmed = coord.tick(&land);
    assert_eq!(confirmed.transition_phase, TransitionPhase::Confirmed);
    assert_eq!(confirmed.active_worker, WorkerId::Archwing);
    assert!(matches!(
        confirmed.chosen_action.tas_action,
        TasAction::FlightThrust3D { boost: true, .. }
    ));

    // Entering Indoor from Landscape cleanly exits Archwing back to Parkour.
    indoor.pose.in_archwing = false;
    indoor.snapshot.vehicle = VehicleKind::None;
    indoor.now_ms = 300;
    let back_indoor = coord.tick(&indoor);
    assert_eq!(back_indoor.active_worker, WorkerId::Parkour);
}

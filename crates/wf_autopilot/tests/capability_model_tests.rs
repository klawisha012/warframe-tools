use wf_autopilot::abilities::{
    step_archwing_6dof, step_kdrive_turn, AbilityBuildParams,
};
use wf_autopilot::capabilities::{
    CapabilityModel, CapabilityQuery, LocomotionFamily, ParkourStep, VehicleCommand,
};
use wf_autopilot::planners::{detect_medium, LocomotionMedium};
use wf_autopilot::{
    plan_mpc, AgentState, AirField, MoveMode, MovementProfile, TasAction, TasMpcConfig, TasPhysics,
    TasWorldRef,
};
use wf_proto::{
    CapabilitySnapshot, FrameAbilityToggles, FrameKind, FrameSourceMode, KeybindsConfig,
    LocomotionPolicy, VehicleKind, WorldTopology,
};
use wf_spatial::physx::Geometry;

fn floor_quad(x0: f32, x1: f32, z0: f32, z1: f32, y: f32) -> Vec<[[f32; 3]; 3]> {
    vec![
        [[x0, y, z0], [x1, y, z0], [x1, y, z1]],
        [[x0, y, z0], [x1, y, z1], [x0, y, z1]],
    ]
}

fn box_tris(lo: [f32; 3], hi: [f32; 3]) -> Vec<[[f32; 3]; 3]> {
    let [x0, y0, z0] = lo;
    let [x1, y1, z1] = hi;
    vec![
        [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0]],
        [[x0, y0, z0], [x1, y1, z0], [x0, y1, z0]],
        [[x0, y0, z1], [x1, y1, z1], [x1, y0, z1]],
        [[x0, y0, z1], [x0, y1, z1], [x1, y1, z1]],
        [[x0, y0, z0], [x0, y1, z1], [x0, y0, z1]],
        [[x0, y0, z0], [x0, y1, z0], [x0, y1, z1]],
        [[x1, y0, z0], [x1, y0, z1], [x1, y1, z1]],
        [[x1, y0, z0], [x1, y1, z1], [x1, y1, z0]],
        [[x0, y0, z0], [x1, y0, z1], [x1, y0, z0]],
        [[x0, y0, z0], [x0, y0, z1], [x1, y0, z1]],
        [[x0, y1, z0], [x1, y1, z0], [x1, y1, z1]],
        [[x0, y1, z0], [x1, y1, z1], [x0, y1, z1]],
    ]
}

/// Builds a corridor heading `+Z` from `z = 0..25` that bends sharply by `60 deg` toward `+X/+Z`
/// with a solid end-wall at `z = 25.0` blocking straight-ahead motion.
fn bent_60_deg_corridor_geom() -> Geometry {
    let mut tris = Vec::new();
    tris.extend(floor_quad(-6.0, 35.0, -4.0, 45.0, 0.0));
    // Left wall along straight leg
    tris.extend(box_tris([-4.5, 0.0, -4.0], [-4.0, 6.0, 26.0]));
    // Right wall opening into 60-deg branch at z = 19..25
    tris.extend(box_tris([4.0, 0.0, -4.0], [4.5, 6.0, 18.5]));
    // Solid front wall at z = 25 across straight corridor so continuing +Z slams into wall!
    tris.extend(box_tris([-4.5, 0.0, 25.0], [8.0, 6.0, 25.6]));
    Geometry::from_tris(tris)
}

#[test]
fn titania_razorwing_auto_selects_flight_and_exits_for_interact_or_carry() {
    let mut model = CapabilityModel::new();
    let keybinds = KeybindsConfig::default();
    let snap = CapabilitySnapshot {
        frame: FrameKind::Titania,
        frame_energy: 25.0,
        ..CapabilitySnapshot::default()
    };

    // 1. Enters Razorwing [4] when frame == Titania && frame_energy >= 25.
    let p_enter = model.select(
        snap,
        WorldTopology::Indoor,
        45.0,
        30.0,
        5.0,
        false,
        &keybinds,
    );
    assert_eq!(p_enter.family, LocomotionFamily::TitaniaRazorwing);
    assert_eq!(p_enter.profile, MovementProfile::TitaniaFlight);
    assert_eq!(p_enter.ability_cast, Some(4));
    assert_eq!(p_enter.action, TasAction::AbilityCast(4));
    assert!(p_enter.sprint_boost);

    // 2. Subsequent tick sustains 6-DoF flight + sprint boost without re-casting [4].
    let p_fly = model.select(
        snap,
        WorldTopology::Indoor,
        38.0,
        25.0,
        5.0,
        false,
        &keybinds,
    );
    assert_eq!(p_fly.family, LocomotionFamily::TitaniaRazorwing);
    assert_eq!(p_fly.ability_cast, None);
    assert!(matches!(
        p_fly.action,
        TasAction::FlightThrust3D { boost: true, .. }
    ));

    // 3. Approaching [X] console/capture interact auto-exits Razorwing ([4]) and blocks [X] until grounded.
    let p_exit_interact = model.select(
        snap,
        WorldTopology::Indoor,
        4.0,
        4.0,
        5.0,
        true,
        &keybinds,
    );
    assert_eq!(p_exit_interact.ability_cast, Some(4));
    assert_eq!(p_exit_interact.action, TasAction::AbilityCast(4));
    assert!(p_exit_interact.block_interact_until_grounded);

    // 4. Re-enter Razorwing, then require ground item pickup (`carrying_item == true`) -> auto-exits [4].
    let _ = model.select(snap, WorldTopology::Indoor, 40.0, 30.0, 5.0, false, &keybinds);
    let snap_carry = CapabilitySnapshot {
        carrying_item: true,
        ..snap
    };
    let p_exit_carry = model.select(
        snap_carry,
        WorldTopology::Indoor,
        40.0,
        30.0,
        5.0,
        false,
        &keybinds,
    );
    assert_eq!(p_exit_carry.ability_cast, Some(4));
    assert!(p_exit_carry.block_interact_until_grounded);

    // Once exited while carrying_item, stays in UniversalParkour with zero [4] spam.
    let p_ground_carry = model.select(
        snap_carry,
        WorldTopology::Indoor,
        35.0,
        30.0,
        5.0,
        false,
        &keybinds,
    );
    assert_eq!(p_ground_carry.family, LocomotionFamily::UniversalParkour);
    assert_eq!(p_ground_carry.ability_cast, None);
}

#[test]
fn wukong_cloud_walker_flies_bypasses_lasers_and_recasts_on_2s_expiry() {
    let mut model = CapabilityModel::new();
    let keybinds = KeybindsConfig::default();
    let snap = CapabilitySnapshot {
        frame: FrameKind::Wukong,
        frame_energy: 60.0,
        ..CapabilitySnapshot::default()
    };
    let q = CapabilityQuery::new(snap, WorldTopology::Indoor, 50.0, 35.0, 4.0, false);

    // Tick 0: casts Cloud Walker [2].
    let p0 = model.evaluate(&q, &keybinds, 0.05);
    assert_eq!(p0.family, LocomotionFamily::WukongCloudWalker);
    assert_eq!(p0.profile, MovementProfile::WukongCloud);
    assert_eq!(p0.ability_cast, Some(2));
    assert!(p0.bypass_laser_barriers);

    // Tick +1.0 s (mid-cloud): 3D cloud flight without recasting, bypassing laser barriers.
    let p_mid = model.evaluate(&q, &keybinds, 1.0);
    assert_eq!(p_mid.family, LocomotionFamily::WukongCloudWalker);
    assert_eq!(p_mid.ability_cast, None);
    assert!(p_mid.bypass_laser_barriers);
    assert!(matches!(p_mid.action, TasAction::FlightThrust3D { .. }));

    // Tick +1.1 s (total > 2.0 s -> cloud expired): recasts [2] since frame_energy (35) >= 25.
    let q_recast = CapabilityQuery::new(
        CapabilitySnapshot { frame_energy: 35.0, ..snap },
        WorldTopology::Indoor,
        30.0,
        25.0,
        4.0,
        false,
    );
    let p_recast = model.evaluate(&q_recast, &keybinds, 1.1);
    assert_eq!(p_recast.family, LocomotionFamily::WukongCloudWalker);
    assert_eq!(p_recast.ability_cast, Some(2));

    // Expire again with insufficient energy (10 < 25) -> instant fallback to Parkour, 0 spam.
    let q_low = CapabilityQuery::new(
        CapabilitySnapshot { frame_energy: 10.0, ..snap },
        WorldTopology::Indoor,
        20.0,
        20.0,
        4.0,
        false,
    );
    let p_low = model.evaluate(&q_low, &keybinds, 2.1);
    assert_eq!(p_low.family, LocomotionFamily::UniversalParkour);
    assert_eq!(p_low.ability_cast, None);
    assert!(!p_low.bypass_laser_barriers);
}

#[test]
fn volt_speed_non_blocking_cast_and_refresh_below_0_4s() {
    let mut model = CapabilityModel::new();
    let keybinds = KeybindsConfig::default();

    // 1. Buff expired (0.0 s <= 0.4 s) & energy >= 25 -> non-blocking cast [2] + 1.6x speed.
    let snap_cast = CapabilitySnapshot {
        frame: FrameKind::Volt,
        frame_energy: 50.0,
        speed_buff_remaining_s: 0.0,
        ..CapabilitySnapshot::default()
    };
    let p_cast = model.select(snap_cast, WorldTopology::Indoor, 40.0, 25.0, 4.0, false, &keybinds);
    assert_eq!(p_cast.family, LocomotionFamily::VoltSpeed);
    assert_eq!(p_cast.profile, MovementProfile::VoltSpeed);
    assert_eq!(p_cast.ability_cast, Some(2));
    assert!(p_cast.non_blocking_cast, "Volt Speed must be a non-blocking cast");
    assert!((p_cast.speed_multiplier - 1.6).abs() < 1e-4);
    assert!(!matches!(p_cast.action, TasAction::AbilityCast(_)), "movement primitive must continue unblocked");

    // 2. Buff active (5.0 s > 0.4 s) -> maintains 1.6x speed without recasting [2].
    let snap_active = CapabilitySnapshot {
        speed_buff_remaining_s: 5.0,
        ..snap_cast
    };
    let p_active = model.select(snap_active, WorldTopology::Indoor, 32.0, 20.0, 4.0, false, &keybinds);
    assert_eq!(p_active.family, LocomotionFamily::VoltSpeed);
    assert_eq!(p_active.ability_cast, None);
    assert!((p_active.speed_multiplier - 1.6).abs() < 1e-4);

    // 3. Buff about to expire (0.35 s <= 0.4 s) & energy >= 25 -> refreshes [2] seamlessly.
    let snap_refresh = CapabilitySnapshot {
        speed_buff_remaining_s: 0.35,
        frame_energy: 25.0,
        ..snap_cast
    };
    let p_refresh = model.select(snap_refresh, WorldTopology::Indoor, 25.0, 20.0, 4.0, false, &keybinds);
    assert_eq!(p_refresh.family, LocomotionFamily::VoltSpeed);
    assert_eq!(p_refresh.ability_cast, Some(2));
    assert!(p_refresh.non_blocking_cast);
}

#[test]
fn gauss_mach_rush_sustains_straight_and_cancels_before_60_deg_corner() {
    let mut model = CapabilityModel::new();
    let keybinds = KeybindsConfig::default();
    let snap = CapabilitySnapshot {
        frame: FrameKind::Gauss,
        frame_energy: 100.0,
        ..CapabilitySnapshot::default()
    };

    // 1. Straight corridor (28 m >= 16 m) leading toward a 60-deg corner -> engages MachRush [1].
    let q_start = CapabilityQuery::new(snap, WorldTopology::Indoor, 45.0, 28.0, 4.0, false)
        .with_turn_deg(60.0)
        .with_speed(8.0);
    let p_start = model.evaluate(&q_start, &keybinds, 0.05);
    assert_eq!(p_start.family, LocomotionFamily::GaussMachRush);
    assert_eq!(p_start.ability_cast, Some(1));
    assert!(p_start.hold_ability);
    assert!(!p_start.pre_turn_cancelled);

    // 2. Mid-straight (15 m before 60-deg corner at 26 m/s) -> sustains MachRush hold without recasting.
    let q_mid = CapabilityQuery::new(snap, WorldTopology::Indoor, 32.0, 15.0, 4.0, false)
        .with_turn_deg(60.0)
        .with_speed(26.0);
    let p_mid = model.evaluate(&q_mid, &keybinds, 0.05);
    assert_eq!(p_mid.family, LocomotionFamily::GaussMachRush);
    assert_eq!(p_mid.ability_cast, None);
    assert!(p_mid.hold_ability);

    // 3. Approaching 6.5 m (<= 7.0 m / 0.25 s) BEFORE the 60-deg (> 38 deg) corner -> PROACTIVE CANCEL!
    let q_cancel = CapabilityQuery::new(snap, WorldTopology::Indoor, 24.0, 6.5, 4.0, false)
        .with_turn_deg(60.0)
        .with_speed(26.0);
    let p_cancel = model.evaluate(&q_cancel, &keybinds, 0.05);
    assert_eq!(p_cancel.family, LocomotionFamily::UniversalParkour);
    assert!(p_cancel.pre_turn_cancelled, "Gauss must proactively cancel MachRush before a 60 deg corner");
    assert!(!p_cancel.hold_ability);
    assert_eq!(p_cancel.ability_cast, None);
    assert!(matches!(p_cancel.action, TasAction::Slide { .. }));

    // 4. Verify 3D Geometry sensing + MPC also cancels SpeedSprint before hitting the 60-deg corner wall.
    let geom = bent_60_deg_corridor_geom();
    let world = TasWorldRef { geom: Some(&geom), ..TasWorldRef::default() };
    let pos_near_turn = [0.0, 0.0, 19.0]; // 6.0 m before solid wall at z = 25.0
    let goal_around_bend = [18.0, 0.0, 30.0]; // ~60 deg off +Z
    let af = AirField::build(
        pos_near_turn,
        goal_around_bend,
        MovementProfile::GaussRush,
        Some(&geom),
        &[],
        &[],
    );
    let mut st = AgentState::new_grounded(pos_near_turn);
    st.vel = [0.0, 0.0, 26.0];
    st.mode = MoveMode::SpeedSprint;
    st.buff_remaining_s = 1.2;
    st.frame_energy = 100.0;

    let sensed_q = CapabilityQuery::from_world(
        snap,
        WorldTopology::Indoor,
        &st,
        goal_around_bend,
        &af,
        &world,
        false,
    );
    assert!(sensed_q.corridor_straight_m <= 7.0, "expected <= 7 m to bend wall, got {}", sensed_q.corridor_straight_m);
    assert!(sensed_q.upcoming_turn_deg > 38.0, "expected > 38 deg turn, got {}", sensed_q.upcoming_turn_deg);

    let mpc_plan = plan_mpc(
        &st,
        MovementProfile::GaussRush,
        &TasPhysics::default(),
        &af,
        &world,
        None,
        &TasMpcConfig::default(),
    );
    assert_ne!(
        mpc_plan.mode,
        MoveMode::SpeedSprint,
        "Gauss MPC must exit SpeedSprint before the 60 deg corner wall, got action {:?}",
        mpc_plan.action
    );
}

#[test]
fn nova_wormhole_and_zephyr_tailwind_geometry_gates() {
    let mut model = CapabilityModel::new();
    let keybinds = KeybindsConfig::default();

    // 1. Nova Wormhole [3]: selects 18..50 m clear LOS with valid landing floor (Spec L197).
    let snap_nova = CapabilitySnapshot {
        frame: FrameKind::Nova,
        frame_energy: 100.0,
        ..CapabilitySnapshot::default()
    };
    let q_nova_ok = CapabilityQuery::new(snap_nova, WorldTopology::Indoor, 45.0, 38.0, 5.0, false)
        .with_los(38.0, true);
    let p_nova = model.evaluate(&q_nova_ok, &keybinds, 0.05);
    assert_eq!(p_nova.family, LocomotionFamily::NovaWormhole);
    assert_eq!(p_nova.ability_cast, Some(3));
    assert!(matches!(p_nova.action, TasAction::WormholeCast { target } if target[2] >= 18.0 && target[2] <= 50.0));

    // Rejects when landing floor is missing (chasm) or LOS < 18 m.
    let q_nova_pit = q_nova_ok.with_los(38.0, false);
    assert_eq!(model.evaluate(&q_nova_pit, &keybinds, 0.05).family, LocomotionFamily::UniversalParkour);
    let q_nova_short = CapabilityQuery::new(snap_nova, WorldTopology::Indoor, 45.0, 14.0, 5.0, false)
        .with_los(14.0, true);
    assert_eq!(model.evaluate(&q_nova_short, &keybinds, 0.05).family, LocomotionFamily::UniversalParkour);

    // 2. Zephyr TailWind [1]: requires ceiling_clearance_m >= 4.5 m.
    let snap_zephyr = CapabilitySnapshot {
        frame: FrameKind::Zephyr,
        frame_energy: 75.0,
        ..CapabilitySnapshot::default()
    };
    let p_zephyr_open = model.select(snap_zephyr, WorldTopology::Indoor, 40.0, 30.0, 6.0, false, &keybinds);
    assert_eq!(p_zephyr_open.family, LocomotionFamily::ZephyrTailWind);
    assert_eq!(p_zephyr_open.profile, MovementProfile::UniversalParkour);
    assert_eq!(p_zephyr_open.ability_cast, Some(1));

    let p_zephyr_low = model.select(snap_zephyr, WorldTopology::Indoor, 40.0, 30.0, 3.2, false, &keybinds);
    assert_eq!(p_zephyr_low.family, LocomotionFamily::UniversalParkour);
    assert_eq!(p_zephyr_low.ability_cast, None);
}

#[test]
fn operator_void_sling_engages_long_span_and_returns_to_warframe_cleanly() {
    let mut model = CapabilityModel::new().with_policy(LocomotionPolicy {
        allow_operator: true,
        ..LocomotionPolicy::default_const()
    });
    let keybinds = KeybindsConfig::default();

    // 1. Generic frame on >= 28 m span with operator_available && operator_energy >= 35 && !carrying_item.
    let snap_wf = CapabilitySnapshot {
        frame: FrameKind::Generic,
        vehicle: VehicleKind::None,
        operator_available: true,
        operator_energy: 80.0,
        carrying_item: false,
        ..CapabilitySnapshot::default()
    };
    let p_enter = model.select(snap_wf, WorldTopology::Indoor, 42.0, 32.0, 5.0, false, &keybinds);
    assert_eq!(p_enter.family, LocomotionFamily::OperatorVoidSling);
    assert_eq!(p_enter.profile, MovementProfile::OperatorParkour);
    assert_eq!(p_enter.hotkey.as_deref(), Some("5"));

    // 2. Once in VehicleKind::Operator, chains VoidSling (crouch+jump).
    let snap_op = CapabilitySnapshot {
        vehicle: VehicleKind::Operator,
        operator_energy: 55.0,
        ..snap_wf
    };
    let p_sling = model.select(snap_op, WorldTopology::Indoor, 30.0, 24.0, 5.0, false, &keybinds);
    assert_eq!(p_sling.family, LocomotionFamily::OperatorVoidSling);
    assert!(matches!(p_sling.action, TasAction::VoidSling { .. }));

    // 3. When operator_energy drops < 35 (or approaching interact), cleanly taps [5] back to Warframe.
    let snap_op_drained = CapabilitySnapshot {
        operator_energy: 20.0,
        ..snap_op
    };
    let p_return = model.select(snap_op_drained, WorldTopology::Indoor, 25.0, 20.0, 5.0, false, &keybinds);
    assert_eq!(p_return.action, TasAction::TransferenceToggle);
    assert_eq!(p_return.hotkey.as_deref(), Some(keybinds.transference_key.as_str()));
}

#[test]
fn landscape_archwing_summon_blink_cooldown_and_15m_cave_auto_dismount() {
    let keybinds_toml = include_str!("../../../config/keybinds.toml");
    let mut keybinds = KeybindsConfig::parse_toml_subset(keybinds_toml);
    assert_eq!(keybinds.archwing_launcher, "F9");
    keybinds.archwing_launcher = "F8".into(); // verify custom user bind is respected

    let mut model = CapabilityModel::new();
    let snap_foot = CapabilitySnapshot {
        frame: FrameKind::Generic,
        vehicle: VehicleKind::None,
        archwing_gear_ready: true,
        ..CapabilitySnapshot::default()
    };

    // 1. Open-World Landscape >= 95 m summons Archwing via configured launcher hotkey.
    let p_summon = model.select(
        snap_foot,
        WorldTopology::Landscape,
        160.0,
        140.0,
        80.0,
        false,
        &keybinds,
    );
    assert_eq!(p_summon.family, LocomotionFamily::Archwing);
    assert_eq!(
        p_summon.vehicle_cmd,
        VehicleCommand::SummonArchwing { hotkey: "F8".into() }
    );
    assert_eq!(p_summon.hotkey.as_deref(), Some("F8"));

    // 2. Mounted in Archwing with >= 90 m clear LOS: 6-DoF flight + Shift Afterburner + initial Blink pulse!
    let snap_aw = CapabilitySnapshot {
        vehicle: VehicleKind::Archwing,
        ..snap_foot
    };
    let q_aw_open = CapabilityQuery::new(snap_aw, WorldTopology::Landscape, 220.0, 150.0, 80.0, false)
        .with_los(130.0, true)
        .with_cave_dist(80.0);
    let p_blink_1 = model.evaluate(&q_aw_open, &keybinds, 0.05);
    assert_eq!(p_blink_1.family, LocomotionFamily::Archwing);
    assert!(p_blink_1.sprint_boost, "Archwing must hold Shift Afterburner");
    assert!(p_blink_1.archwing_blink, "Archwing must pulse Blink when cooldown ready and LOS >= 90 m");

    // 3. During the 3.0 s Blink cooldown, keeps flying with Afterburner without pulsing Blink.
    let p_cd = model.evaluate(&q_aw_open, &keybinds, 1.5);
    assert_eq!(p_cd.family, LocomotionFamily::Archwing);
    assert!(p_cd.sprint_boost);
    assert!(!p_cd.archwing_blink, "Blink must wait for 3.0 s cooldown");

    // After 3.0 s total elapsed, Blink fires again when LOS >= 90 m!
    let p_blink_2 = model.evaluate(&q_aw_open, &keybinds, 1.6);
    assert!(p_blink_2.archwing_blink, "Blink must pulse again once 3.0 s cooldown expires");

    // Blocked LOS (< 90 m) suppresses Blink even when cooldown expires.
    let q_short_los = q_aw_open.with_los(65.0, true);
    let p_no_blink = model.evaluate(&q_short_los, &keybinds, 3.1);
    assert!(!p_no_blink.archwing_blink);

    // 4. Auto-Dismount: at 22 m from cave (> 15 m), stays mounted; at 14.0 m (<= 15 m), emits melee dismount!
    let q_cave_22 = CapabilityQuery::new(snap_aw, WorldTopology::Landscape, 45.0, 22.0, 30.0, false)
        .with_cave_dist(22.0);
    assert_eq!(model.evaluate(&q_cave_22, &keybinds, 0.1).vehicle_cmd, VehicleCommand::None);

    let q_cave_14 = CapabilityQuery::new(snap_aw, WorldTopology::Landscape, 35.0, 14.0, 10.0, true)
        .with_cave_dist(14.0);
    let p_dismount = model.evaluate(&q_cave_14, &keybinds, 0.1);
    assert_eq!(
        p_dismount.vehicle_cmd,
        VehicleCommand::Dismount { hotkey: "E".into() }
    );
    assert!(p_dismount.block_interact_until_grounded);

    // 5. Verify 6-DoF Archwing Blink + high-speed damping physics helper & MPC integration.
    let world = TasWorldRef::default();
    let params = AbilityBuildParams::default();
    let (pos_b, vel_b, blinked) = step_archwing_6dof(
        [0.0, 20.0, 0.0],
        [0.0, 0.0, 50.0],
        [0.0, 0.0, 1.0],
        true,
        true,
        0.20,
        &world,
        &params,
    );
    assert!(blinked);
    assert!(pos_b[2] > 90.0, "Archwing Blink must advance ~100 m on clear LOS, got z={}", pos_b[2]);
    assert!(vel_b[2] > 40.0);

    // 6. Verify configure_mpc wires Archwing 6-DoF + Blink directly into plan_mpc.
    let model_fresh = CapabilityModel::new();
    let mut mpc_cfg = TasMpcConfig::default();
    model_fresh.configure_mpc(&snap_aw, &mut mpc_cfg);
    assert_eq!(mpc_cfg.active_vehicle, VehicleKind::Archwing);
    assert!(mpc_cfg.archwing_blink_ready);
    let mut st_aw = AgentState::new_grounded([0.0, 20.0, 0.0]);
    st_aw.grounded = false;
    st_aw.mode = MoveMode::Flight3D;
    let af_aw = AirField::build(
        st_aw.pos,
        [0.0, 25.0, 140.0],
        MovementProfile::Flight3D,
        None,
        &[],
        &[],
    );
    let aw_mpc = plan_mpc(&st_aw, MovementProfile::Flight3D, &TasPhysics::default(), &af_aw, &world, None, &mpc_cfg);
    assert!(matches!(aw_mpc.action, TasAction::FlightThrust3D { boost: true, .. }));
}

#[test]
fn landscape_kdrive_fallback_obstacle_jump_turn_radius_and_dismount() {
    let keybinds = KeybindsConfig::default();
    let mut model = CapabilityModel::new();

    // 1. Archwing unavailable (`!archwing_gear_ready && kdrive_gear_ready && dist >= 80 m`) -> summons K-Drive!
    let snap_no_aw = CapabilitySnapshot {
        frame: FrameKind::Generic,
        vehicle: VehicleKind::None,
        archwing_gear_ready: false,
        kdrive_gear_ready: true,
        ..CapabilitySnapshot::default()
    };
    let p_summon = model.select(
        snap_no_aw,
        WorldTopology::Landscape,
        88.0,
        60.0,
        50.0,
        false,
        &keybinds,
    );
    assert_eq!(p_summon.family, LocomotionFamily::KDrive);
    assert_eq!(
        p_summon.vehicle_cmd,
        VehicleCommand::SummonKDrive {
            hotkey: keybinds.kdrive_launcher.clone(),
        }
    );

    // 2. Mounted K-Drive steers along ground track and jumps over small obstacles.
    let snap_kd = CapabilitySnapshot {
        vehicle: VehicleKind::KDrive,
        ..snap_no_aw
    };
    let q_jump = CapabilityQuery::new(snap_kd, WorldTopology::Landscape, 65.0, 40.0, 50.0, false)
        .with_small_obstacle(true);
    let p_jump = model.evaluate(&q_jump, &keybinds, 0.05);
    assert_eq!(p_jump.family, LocomotionFamily::KDrive);
    assert!(p_jump.kdrive_jump, "K-Drive must jump over small obstacles");

    // 3. K-Drive turn-radius physics enforces bounded yaw rate on sharp 90-deg steering inputs.
    let params = AbilityBuildParams::default();
    let (_next_p, next_v, yaw_delta) = step_kdrive_turn(
        [0.0, 0.0, 0.0],
        [0.0, 26.0], // moving +Z at 26 m/s
        [1.0, 0.0],  // sudden +X 90-deg turn request
        false,
        0.10,
        &params,
    );
    let max_allowed = (26.0 / params.kdrive_min_turn_radius_m) * 0.10 + 0.05;
    assert!(
        yaw_delta.abs() <= max_allowed,
        "K-Drive turn rate ({yaw_delta:.3} rad) must obey min_turn_radius_m ({max_allowed:.3} rad)"
    );
    assert!(next_v[2] > 5.0, "forward momentum must curve smoothly rather than snapping 90 deg instantaneously");

    // 4. Auto-dismounts within 15 m of cave/objective.
    let q_dismount = CapabilityQuery::new(snap_kd, WorldTopology::Landscape, 12.0, 12.0, 15.0, true)
        .with_cave_dist(12.0);
    let p_dis = model.evaluate(&q_dismount, &keybinds, 0.05);
    assert!(matches!(p_dis.vehicle_cmd, VehicleCommand::Dismount { .. }));
}

#[test]
fn instant_parkour_fallback_on_zero_energy_nullifier_and_carrying_item() {
    let keybinds = KeybindsConfig::default();
    let frames = [
        FrameKind::Generic,
        FrameKind::Titania,
        FrameKind::Wukong,
        FrameKind::Volt,
        FrameKind::Gauss,
        FrameKind::Nova,
        FrameKind::Zephyr,
    ];

    // 1. Zero-energy invariant: 0 failed cast spam across ALL frames, cycling BulletJump -> DoubleJump -> Roll -> Slide.
    for frame in frames {
        let mut model = CapabilityModel::new();
        let snap_zero = CapabilitySnapshot {
            frame,
            vehicle: VehicleKind::None,
            frame_energy: 0.0,
            operator_energy: 0.0,
            speed_buff_remaining_s: 0.0,
            ..CapabilitySnapshot::default()
        };
        let mut steps = Vec::new();
        for _ in 0..4 {
            let p = model.select(snap_zero, WorldTopology::Indoor, 40.0, 35.0, 8.0, false, &keybinds);
            assert_eq!(p.family, LocomotionFamily::UniversalParkour, "frame {frame:?} with 0 energy must degrade to Parkour");
            assert_eq!(p.ability_cast, None, "frame {frame:?} must emit 0 failed cast spam");
            assert_eq!(p.hotkey, None);
            steps.push(p.parkour_step);
        }
        assert_eq!(
            steps,
            vec![
                Some(ParkourStep::BulletJump),
                Some(ParkourStep::DoubleJump),
                Some(ParkourStep::Roll),
                Some(ParkourStep::Slide),
            ],
            "UniversalParkour fallback must cycle BulletJump -> DoubleJump -> Roll -> Slide"
        );
    }

    // 2. Nullifier invariant: even with full energy and active buffs, nullified == true degrades on the very same tick!
    for frame in frames {
        let mut model = CapabilityModel::new();
        let snap_null = CapabilitySnapshot {
            frame,
            nullified: true,
            frame_energy: 250.0,
            operator_energy: 100.0,
            speed_buff_remaining_s: 9.0,
            ..CapabilitySnapshot::default()
        };
        let p = model.select(snap_null, WorldTopology::Landscape, 150.0, 120.0, 50.0, false, &keybinds);
        assert_eq!(p.family, LocomotionFamily::UniversalParkour, "nullified {frame:?} must degrade immediately");
        assert_eq!(p.ability_cast, None);
        assert_eq!(p.vehicle_cmd, VehicleCommand::None);
        assert_eq!(p.hotkey, None);
    }

    // 3. carrying_item invariant: blocks Operator VoidSling, Flight frames, and Open-World vehicle summons.
    let mut model = CapabilityModel::new();
    let snap_carry_op = CapabilitySnapshot {
        frame: FrameKind::Generic,
        carrying_item: true,
        operator_available: true,
        operator_energy: 100.0,
        archwing_gear_ready: true,
        ..CapabilitySnapshot::default()
    };
    let p_carry = model.select(
        snap_carry_op,
        WorldTopology::Landscape,
        150.0,
        120.0,
        50.0,
        false,
        &keybinds,
    );
    assert_eq!(p_carry.family, LocomotionFamily::UniversalParkour);
    assert_eq!(p_carry.vehicle_cmd, VehicleCommand::None);
    assert_eq!(p_carry.hotkey, None);
}

#[test]
fn default_policy_blocks_operator_entry_and_exits_active_operator_with_transference_key() {
    let mut model = CapabilityModel::new();
    assert!(!model.policy.allow_operator, "Operator must be disabled by default in CapabilityModel");
    let mut keybinds = KeybindsConfig::default();
    keybinds.transference_key = "6".into();

    // 1. Long span in Warframe with full operator energy -> never enters Operator when allow_operator == false.
    let snap_wf = CapabilitySnapshot {
        frame: FrameKind::Generic,
        vehicle: VehicleKind::None,
        operator_available: true,
        operator_energy: 100.0,
        ..CapabilitySnapshot::default()
    };
    let p_wf = model.select(snap_wf, WorldTopology::Indoor, 50.0, 40.0, 5.0, false, &keybinds);
    assert_eq!(p_wf.family, LocomotionFamily::UniversalParkour);
    assert_ne!(p_wf.action, TasAction::TransferenceToggle);
    assert_eq!(p_wf.hotkey, None);

    // 2. Already in VehicleKind::Operator while allow_operator == false -> emits TransferenceToggle with configured key.
    let snap_op = CapabilitySnapshot {
        vehicle: VehicleKind::Operator,
        ..snap_wf
    };
    let p_exit = model.select(snap_op, WorldTopology::Indoor, 50.0, 40.0, 5.0, false, &keybinds);
    assert_eq!(p_exit.family, LocomotionFamily::UniversalParkour);
    assert_eq!(p_exit.action, TasAction::TransferenceToggle);
    assert_eq!(p_exit.hotkey.as_deref(), Some("6"));

    // 3. Once back in Warframe, stays in UniversalParkour with no further TransferenceToggle.
    let p_after = model.select(snap_wf, WorldTopology::Indoor, 45.0, 35.0, 5.0, false, &keybinds);
    assert_eq!(p_after.family, LocomotionFamily::UniversalParkour);
    assert_ne!(p_after.action, TasAction::TransferenceToggle);
}

#[test]
fn configure_mpc_intersects_snapshot_with_locomotion_policy() {
    let healthy = CapabilitySnapshot {
        frame: FrameKind::Volt,
        vehicle: VehicleKind::None,
        operator_available: true,
        carrying_item: false,
        nullified: false,
        ..CapabilitySnapshot::default()
    };

    // 1. Default policy disables Operator while keeping all 6 frame abilities enabled.
    let mut model = CapabilityModel::new();
    let mut cfg = TasMpcConfig::default();
    model.configure_mpc(&healthy, &mut cfg);
    assert!(!cfg.allow_operator);
    assert!(cfg.allow_titania);
    assert!(cfg.allow_wukong);
    assert!(cfg.allow_nova);
    assert!(cfg.allow_volt);
    assert!(cfg.allow_gauss);
    assert!(cfg.allow_zephyr);

    // 2. Enabling Operator and disabling individual frames is reflected via logical AND.
    model.set_policy(LocomotionPolicy {
        allow_operator: true,
        frames: FrameAbilityToggles {
            volt: false,
            gauss: false,
            ..FrameAbilityToggles::default_const()
        },
        ..LocomotionPolicy::default_const()
    });
    model.configure_mpc(&healthy, &mut cfg);
    assert!(cfg.allow_operator);
    assert!(cfg.allow_titania);
    assert!(cfg.allow_wukong);
    assert!(cfg.allow_nova);
    assert!(!cfg.allow_volt);
    assert!(!cfg.allow_gauss);
    assert!(cfg.allow_zephyr);

    // 3. Snapshot restrictions (carrying_item / !operator_available / nullified) still win.
    let carrying = CapabilitySnapshot {
        carrying_item: true,
        ..healthy
    };
    model.configure_mpc(&carrying, &mut cfg);
    assert!(!cfg.allow_operator);
    assert!(!cfg.allow_titania);
    assert!(!cfg.allow_wukong);
    assert!(cfg.allow_nova);

    let nullified = CapabilitySnapshot {
        nullified: true,
        ..healthy
    };
    model.configure_mpc(&nullified, &mut cfg);
    assert!(!cfg.allow_operator);
    assert!(!cfg.allow_titania);
    assert!(!cfg.allow_wukong);
    assert!(!cfg.allow_nova);
    assert!(!cfg.allow_volt);
    assert!(!cfg.allow_gauss);
    assert!(!cfg.allow_zephyr);

    // 4. AbilitiesOff disables all 6 frame flags even on a healthy snapshot.
    model.set_policy(LocomotionPolicy {
        allow_operator: true,
        frame_source: FrameSourceMode::AbilitiesOff,
        ..LocomotionPolicy::default_const()
    });
    model.configure_mpc(&healthy, &mut cfg);
    assert!(cfg.allow_operator);
    assert!(!cfg.allow_titania);
    assert!(!cfg.allow_wukong);
    assert!(!cfg.allow_nova);
    assert!(!cfg.allow_volt);
    assert!(!cfg.allow_gauss);
    assert!(!cfg.allow_zephyr);
}

#[test]
fn manual_frame_override_and_ability_toggles_control_frame_abilities() {
    let keybinds = KeybindsConfig::default();

    // 1. Manual(Wukong) overrides detected FrameKind::Generic and casts Cloud Walker [2].
    let mut model = CapabilityModel::new().with_policy(LocomotionPolicy {
        frame_source: FrameSourceMode::Manual(FrameKind::Wukong),
        ..LocomotionPolicy::default_const()
    });
    let snap_generic = CapabilitySnapshot {
        frame: FrameKind::Generic,
        frame_energy: 100.0,
        ..CapabilitySnapshot::default()
    };
    let p_wukong = model.select(snap_generic, WorldTopology::Indoor, 50.0, 35.0, 5.0, false, &keybinds);
    assert_eq!(p_wukong.family, LocomotionFamily::WukongCloudWalker);
    assert_eq!(p_wukong.ability_cast, Some(2));

    // 2. Manual(Titania) overrides detected FrameKind::Volt and casts Razorwing [4].
    model.set_policy(LocomotionPolicy {
        frame_source: FrameSourceMode::Manual(FrameKind::Titania),
        ..LocomotionPolicy::default_const()
    });
    let snap_volt = CapabilitySnapshot {
        frame: FrameKind::Volt,
        frame_energy: 100.0,
        speed_buff_remaining_s: 0.0,
        ..CapabilitySnapshot::default()
    };
    let p_titania = model.select(snap_volt, WorldTopology::Indoor, 50.0, 35.0, 5.0, false, &keybinds);
    assert_eq!(p_titania.family, LocomotionFamily::TitaniaRazorwing);
    assert_eq!(p_titania.ability_cast, Some(4));

    // 3. AbilitiesOff suppresses all frame abilities -> UniversalParkour with 0 casts.
    model.set_policy(LocomotionPolicy {
        frame_source: FrameSourceMode::AbilitiesOff,
        ..LocomotionPolicy::default_const()
    });
    let p_off = model.select(snap_volt, WorldTopology::Indoor, 50.0, 35.0, 5.0, false, &keybinds);
    assert_eq!(p_off.family, LocomotionFamily::UniversalParkour);
    assert_eq!(p_off.ability_cast, None);

    // 4. Per-frame toggle disabled (frames.volt = false) in Auto mode -> UniversalParkour with 0 casts.
    model.set_policy(LocomotionPolicy {
        frame_source: FrameSourceMode::Auto,
        frames: FrameAbilityToggles {
            volt: false,
            ..FrameAbilityToggles::default_const()
        },
        ..LocomotionPolicy::default_const()
    });
    let p_volt_off = model.select(snap_volt, WorldTopology::Indoor, 50.0, 35.0, 5.0, false, &keybinds);
    assert_eq!(p_volt_off.family, LocomotionFamily::UniversalParkour);
    assert_eq!(p_volt_off.ability_cast, None);

    // 5. Re-enabling frames.volt via set_policy immediately restores VoltSpeed.
    model.set_policy(LocomotionPolicy::default_const());
    let p_volt_on = model.select(snap_volt, WorldTopology::Indoor, 50.0, 35.0, 5.0, false, &keybinds);
    assert_eq!(p_volt_on.family, LocomotionFamily::VoltSpeed);
    assert_eq!(p_volt_on.ability_cast, Some(2));
}

#[test]
fn landscape_degradation_chain_and_disallowed_vehicle_dismount() {
    let keybinds = KeybindsConfig::default();
    let snap_wukong = CapabilitySnapshot {
        frame: FrameKind::Wukong,
        vehicle: VehicleKind::None,
        archwing_gear_ready: true,
        kdrive_gear_ready: true,
        frame_energy: 100.0,
        ..CapabilitySnapshot::default()
    };

    // 1. Default policy in Landscape: Archwing first.
    let mut model = CapabilityModel::new();
    let p_aw = model.select(snap_wukong, WorldTopology::Landscape, 150.0, 120.0, 50.0, false, &keybinds);
    assert_eq!(p_aw.family, LocomotionFamily::Archwing);
    assert!(matches!(p_aw.vehicle_cmd, VehicleCommand::SummonArchwing { .. }));

    // 2. allow_archwing == false, allow_kdrive == true -> summons K-Drive even though archwing_gear_ready == true.
    model.set_policy(LocomotionPolicy {
        allow_archwing: false,
        allow_kdrive: true,
        ..LocomotionPolicy::default_const()
    });
    let p_kd = model.select(snap_wukong, WorldTopology::Landscape, 150.0, 120.0, 50.0, false, &keybinds);
    assert_eq!(p_kd.family, LocomotionFamily::KDrive);
    assert!(matches!(p_kd.vehicle_cmd, VehicleCommand::SummonKDrive { .. }));

    // 3. Already mounted in disallowed Archwing -> emits Dismount.
    let snap_in_aw = CapabilitySnapshot {
        vehicle: VehicleKind::Archwing,
        ..snap_wukong
    };
    let p_dismount_aw = model.select(snap_in_aw, WorldTopology::Landscape, 150.0, 120.0, 50.0, false, &keybinds);
    assert!(matches!(p_dismount_aw.vehicle_cmd, VehicleCommand::Dismount { .. }));

    // 4. Both vehicles disabled -> degrades to frame ability (WukongCloudWalker), and already-mounted K-Drive dismounts.
    model.set_policy(LocomotionPolicy {
        allow_archwing: false,
        allow_kdrive: false,
        ..LocomotionPolicy::default_const()
    });
    let snap_in_kd = CapabilitySnapshot {
        vehicle: VehicleKind::KDrive,
        ..snap_wukong
    };
    let p_dismount_kd = model.select(snap_in_kd, WorldTopology::Landscape, 150.0, 120.0, 50.0, false, &keybinds);
    assert!(matches!(p_dismount_kd.vehicle_cmd, VehicleCommand::Dismount { .. }));

    let p_ability = model.select(snap_wukong, WorldTopology::Landscape, 150.0, 120.0, 50.0, false, &keybinds);
    assert_eq!(p_ability.family, LocomotionFamily::WukongCloudWalker);
    assert_eq!(p_ability.ability_cast, Some(2));

    // 5. Both vehicles + frame abilities disabled -> degrades to UniversalParkour.
    model.set_policy(LocomotionPolicy {
        allow_archwing: false,
        allow_kdrive: false,
        frame_source: FrameSourceMode::AbilitiesOff,
        ..LocomotionPolicy::default_const()
    });
    let p_pk = model.select(snap_wukong, WorldTopology::Landscape, 150.0, 120.0, 50.0, false, &keybinds);
    assert_eq!(p_pk.family, LocomotionFamily::UniversalParkour);
    assert_eq!(p_pk.ability_cast, None);
    assert_eq!(p_pk.vehicle_cmd, VehicleCommand::None);
}

#[test]
fn titania_in_landscape_follows_archwing_then_kdrive_then_razorwing_degradation() {
    let keybinds = KeybindsConfig::default();
    let snap_titania = CapabilitySnapshot {
        frame: FrameKind::Titania,
        vehicle: VehicleKind::None,
        archwing_gear_ready: true,
        kdrive_gear_ready: true,
        frame_energy: 100.0,
        ..CapabilitySnapshot::default()
    };

    // 1. allow_archwing = true -> Archwing takes priority over Titania Razorwing in Landscape.
    let mut model = CapabilityModel::new();
    let p_aw = model.select(snap_titania, WorldTopology::Landscape, 150.0, 120.0, 50.0, false, &keybinds);
    assert_eq!(p_aw.family, LocomotionFamily::Archwing);
    assert!(matches!(p_aw.vehicle_cmd, VehicleCommand::SummonArchwing { .. }));

    // 2. allow_archwing = false, allow_kdrive = true -> K-Drive takes priority over Titania Razorwing.
    model.set_policy(LocomotionPolicy {
        allow_archwing: false,
        allow_kdrive: true,
        ..LocomotionPolicy::default_const()
    });
    let p_kd = model.select(snap_titania, WorldTopology::Landscape, 150.0, 120.0, 50.0, false, &keybinds);
    assert_eq!(p_kd.family, LocomotionFamily::KDrive);
    assert!(matches!(p_kd.vehicle_cmd, VehicleCommand::SummonKDrive { .. }));

    // 3. allow_archwing = false, allow_kdrive = false -> falls back to Titania Razorwing [4].
    model.set_policy(LocomotionPolicy {
        allow_archwing: false,
        allow_kdrive: false,
        ..LocomotionPolicy::default_const()
    });
    let p_rw = model.select(snap_titania, WorldTopology::Landscape, 150.0, 120.0, 50.0, false, &keybinds);
    assert_eq!(p_rw.family, LocomotionFamily::TitaniaRazorwing);
    assert_eq!(p_rw.ability_cast, Some(4));
}

#[test]
fn underwater_sharkwing_and_universal_parkour_remain_available_when_all_toggles_off() {
    let keybinds = KeybindsConfig::default();
    let policy = LocomotionPolicy {
        allow_operator: false,
        allow_archwing: false,
        allow_kdrive: false,
        frame_source: FrameSourceMode::AbilitiesOff,
        frames: FrameAbilityToggles {
            titania: false,
            wukong: false,
            nova: false,
            volt: false,
            gauss: false,
            zephyr: false,
            saryn: false,
        },
    };
    let mut model = CapabilityModel::new().with_policy(policy);
    let snap = CapabilitySnapshot {
        frame: FrameKind::Titania,
        frame_energy: 200.0,
        operator_energy: 100.0,
        ..CapabilitySnapshot::default()
    };

    // UniversalParkour always remains available.
    let p = model.select(snap, WorldTopology::Landscape, 160.0, 120.0, 50.0, false, &keybinds);
    assert_eq!(p.family, LocomotionFamily::UniversalParkour);
    assert!(p.parkour_step.is_some());

    // Underwater Sharkwing (LocomotionMedium::Water) remains active even with all policy toggles off.
    let mut mpc_cfg = TasMpcConfig::default();
    model.configure_mpc(&snap, &mut mpc_cfg);
    let mut st = AgentState::new_grounded([0.0, 2.0, 0.0]);
    st.in_water = true;
    st.grounded = false;
    assert_eq!(
        detect_medium(&st, MovementProfile::UniversalParkour),
        LocomotionMedium::Water
    );
    let af = AirField::build(
        st.pos,
        [0.0, 4.0, 25.0],
        MovementProfile::UniversalParkour,
        None,
        &[],
        &[],
    );
    let plan = plan_mpc(
        &st,
        MovementProfile::UniversalParkour,
        &TasPhysics::default(),
        &af,
        &TasWorldRef::default(),
        None,
        &mpc_cfg,
    );
    assert!(
        matches!(plan.action, TasAction::FlightThrust3D { .. }),
        "underwater Sharkwing must remain available when all policy toggles are off, got {:?}",
        plan.action
    );
}

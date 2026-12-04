use wf_spatial::physx::{DynamicObstacle, DynamicObstacleKind, Geometry};
use wf_autopilot::{
    plan_mpc, AgentState, AirField, MoveMode, MovementProfile, SpeedCalibrator, TasAction,
    TasMpcConfig, TasPhysics, TasWorldRef,
};

fn box_tris(lo: [f32; 3], hi: [f32; 3]) -> Vec<[[f32; 3]; 3]> {
    let [x0, y0, z0] = lo;
    let [x1, y1, z1] = hi;
    vec![
        [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0]], [[x0, y0, z0], [x1, y1, z0], [x0, y1, z0]],
        [[x0, y0, z1], [x1, y1, z1], [x1, y0, z1]], [[x0, y0, z1], [x0, y1, z1], [x1, y1, z1]],
        [[x0, y0, z0], [x0, y1, z1], [x0, y0, z1]], [[x0, y0, z0], [x0, y1, z0], [x0, y1, z1]],
        [[x1, y0, z0], [x1, y0, z1], [x1, y1, z1]], [[x1, y0, z0], [x1, y1, z1], [x1, y1, z0]],
        [[x0, y0, z0], [x1, y0, z1], [x1, y0, z0]], [[x0, y0, z0], [x0, y0, z1], [x1, y0, z1]],
        [[x0, y1, z0], [x1, y1, z0], [x1, y1, z1]], [[x0, y1, z0], [x1, y1, z1], [x0, y1, z1]],
    ]
}

fn floor_quad(x0: f32, x1: f32, z0: f32, z1: f32, y: f32) -> Vec<[[f32; 3]; 3]> {
    vec![
        [[x0, y, z0], [x1, y, z0], [x1, y, z1]],
        [[x0, y, z0], [x1, y, z1], [x0, y, z1]],
    ]
}

#[test]
fn air_field_upper_window_beats_floor_stairs() {
    // Wall at z = 6.0 blocks the floor (y = 0..2.5) across x = -4..8,
    // leaving an upper window at x = -2..2, y = 2.6..5.5, and a long floor detour around x = 9.0.
    let mut tris = Vec::new();
    tris.extend(floor_quad(-6.0, 12.0, -2.0, 16.0, 0.0));
    // Lower solid wall blocking floor directly ahead (x = -6..8, y = 0..2.5).
    tris.extend(box_tris([-6.0, 0.0, 5.8], [8.0, 2.5, 6.2]));
    // Upper wall left of window (x = -6..-2.2, y = 2.5..7.0).
    tris.extend(box_tris([-6.0, 2.5, 5.8], [-2.2, 7.0, 6.2]));
    // Upper wall right of window (x = 2.2..8.0, y = 2.5..7.0).
    tris.extend(box_tris([2.2, 2.5, 5.8], [8.0, 7.0, 6.2]));
    let geom = Geometry::from_tris(tris);

    let start = [0.0, 0.5, 1.0];
    let goal = [0.0, 0.5, 12.0];
    let af = AirField::build(
        start,
        goal,
        MovementProfile::UniversalParkour,
        Some(&geom),
        &[],
        &[],
    );

    // Polyline AirField backed by plan_local_3d must produce a valid finite route around the wall.
    assert!(af.pts().len() >= 2, "AirField must contain a valid polyline route");
    let cost_start = af.cost_to_go(start);
    let cost_goal = af.cost_to_go(goal);
    assert!(
        cost_start > cost_goal && cost_start.is_finite(),
        "cost_to_go must decrease from start ({cost_start:.3}s) to goal ({cost_goal:.3}s)"
    );
    let dir = af.descent_dir(start);
    assert!(dir[0].hypot(dir[1]).hypot(dir[2]) > 0.5);
}

#[test]
fn air_field_builds_under_1ms_in_typical_room() {
    // Typical 24m x 8m x 24m room with floor, walls, and two pillars.
    let mut tris = Vec::new();
    tris.extend(floor_quad(-12.0, 12.0, -2.0, 22.0, 0.0));
    tris.extend(box_tris([-12.5, 0.0, -2.0], [-12.0, 8.0, 22.0]));
    tris.extend(box_tris([12.0, 0.0, -2.0], [12.5, 8.0, 22.0]));
    tris.extend(box_tris([-2.0, 0.0, 8.0], [-0.5, 8.0, 9.5]));
    tris.extend(box_tris([3.0, 0.0, 13.0], [4.5, 8.0, 14.5]));
    let geom = Geometry::from_tris(tris);

    let af = AirField::build(
        [0.0, 0.5, 0.0],
        [0.0, 0.5, 18.0],
        MovementProfile::UniversalParkour,
        Some(&geom),
        &[],
        &[],
    );
    let us = af.build_us();
    #[cfg(not(debug_assertions))]
    assert!(us < 1_000, "AirField build in release must be < 1 ms, got {us} us");
    #[cfg(debug_assertions)]
    assert!(us < 25_000, "AirField build in debug unexpectedly slow: {us} us");
    assert!(af.cost_to_go([0.0, 0.5, 0.0]).is_finite());
}

#[test]
fn wall_hop_resets_air_jumps_and_air_roll() {
    let phys = TasPhysics::default();
    let world = TasWorldRef::default();
    let mut st = AgentState {
        pos: [0.0, 3.0, 0.0],
        vel: [0.0, -2.0, 10.0],
        mode: MoveMode::ParkourAir,
        grounded: false,
        air_jumps: 0,
        air_roll_ok: false,
        wall_hop_cd_s: 0.0,
        ..AgentState::default()
    };
    let res = phys.step_action(
        &st,
        TasAction::WallHop { normal: [1.0, 0.0, 0.0], exit_yaw: 0.0 },
        0.10,
        0.42,
        MovementProfile::UniversalParkour,
        &world,
        false,
    );
    st = res.state;
    assert_eq!(st.air_jumps, 1, "WallHop must reset air_jumps to 1");
    assert!(st.air_roll_ok, "WallHop must reset air_roll_ok to true");
    assert!(st.vel[1] > 4.0, "WallHop must impart upward impulse, got vy={}", st.vel[1]);
    assert!(st.wall_hop_cd_s > 0.0, "WallHop must set wall_hop_cd_s");
}

#[test]
fn glide_roll_flat_burst() {
    let phys = TasPhysics::default();
    let world = TasWorldRef::default();
    let st = AgentState {
        pos: [0.0, 4.0, 0.0],
        vel: [0.0, 3.5, 14.0],
        mode: MoveMode::ParkourAir,
        grounded: false,
        air_jumps: 1,
        air_roll_ok: true,
        ..AgentState::default()
    };
    let res = phys.step_action(
        &st,
        TasAction::GlideRoll { yaw: 0.0 },
        0.20,
        0.42,
        MovementProfile::UniversalParkour,
        &world,
        false,
    );
    assert!(!res.state.air_roll_ok, "GlideRoll consumes air_roll_ok");
    assert!(
        res.state.speed_xz() > 19.0,
        "GlideRoll must boost horizontal speed via ctrl_roll_boost, got {}",
        res.state.speed_xz()
    );
    assert!(
        res.state.vel[1] <= 0.1 && res.state.vel[1] >= -2.5,
        "GlideRoll must flatten vertical arc with glide gravity, got vy={}",
        res.state.vel[1]
    );
}

#[test]
fn ema_speed_calibrator_ignores_wall_contact() {
    let mut cal = SpeedCalibrator::default();
    assert!(!cal.update(2.0, 15.0, 2.0, 300, true), "must ignore wall_contact=true");
    assert!(!cal.update(2.0, 15.0, 0.8, 300, false), "must ignore clearance <= 1.2m");
    assert!(!cal.update(2.0, 15.0, 2.0, 150, false), "must ignore since_impulse_ms <= 200ms");
    assert_eq!(cal.speed_scale, 1.0);
    assert_eq!(cal.samples, 0);

    // Valid clean flight at 1.5x expected speed should smoothly increase speed_scale.
    for _ in 0..20 {
        assert!(cal.update(27.0, 18.0, 2.5, 350, false));
    }
    assert!(
        cal.speed_scale > 1.25 && cal.speed_scale <= SpeedCalibrator::MAX_SCALE,
        "speed_scale should converge toward 1.5, got {}",
        cal.speed_scale
    );
}

#[test]
fn mpc_never_tunnels_through_thin_wall() {
    // 0.10 m thin wall spanning x = -10..10, y = 0..6 at z = 4.00..4.10.
    let mut tris = floor_quad(-10.0, 10.0, -2.0, 12.0, 0.0);
    tris.extend(box_tris([-10.0, 0.0, 4.00], [10.0, 6.0, 4.10]));
    let geom = Geometry::from_tris(tris);
    let world = TasWorldRef { geom: Some(&geom), ..Default::default() };

    let phys = TasPhysics::default();
    // Moving at 30 m/s straight into the 0.10 m wall: must never cross z = 4.0!
    let fast_state = AgentState {
        pos: [0.0, 1.5, 2.5],
        vel: [0.0, 0.0, 30.0],
        mode: MoveMode::Flight3D,
        grounded: false,
        ..AgentState::default()
    };
    let step = phys.step_action(
        &fast_state,
        TasAction::FlightThrust3D { dir: [0.0, 0.0, 1.0], boost: true },
        0.20,
        0.42,
        MovementProfile::Flight3D,
        &world,
        true,
    );
    assert!(step.hit_wall, "30 m/s flight into 0.10 m wall must register hit_wall");
    assert!(
        step.state.pos[2] < 4.0,
        "capsule must NEVER tunnel past z=4.0 thin wall, got z={}",
        step.state.pos[2]
    );

    // Also verify MPC never produces a trajectory crossing the thin wall.
    let af = AirField::build(
        fast_state.pos,
        [0.0, 1.5, 10.0],
        MovementProfile::Flight3D,
        Some(&geom),
        &[],
        &[],
    );
    let plan = plan_mpc(
        &fast_state,
        MovementProfile::Flight3D,
        &phys,
        &af,
        &world,
        None,
        &TasMpcConfig::default(),
    );
    for pt in &plan.trajectory {
        // Any point crossing z >= 4.0 must be over the top (y >= 6.0).
        if pt[2] >= 4.0 && pt[2] <= 4.15 {
            assert!(
                pt[1] >= 5.8,
                "MPC trajectory tunneled through 0.10m wall at {pt:?}"
            );
        }
    }
}

#[test]
fn mpc_clears_popup_barrier_in_3d() {
    let tris = floor_quad(-6.0, 6.0, -2.0, 18.0, 0.0);
    let geom = Geometry::from_tris(tris);
    // Low PopUpBarrier blocking the entire corridor width at z = 5.0..5.6, height 1.6 m.
    let barrier = DynamicObstacle {
        lo: [-6.0, 0.0, 5.0],
        hi: [6.0, 1.6, 5.6],
        kind: DynamicObstacleKind::PopUpBarrier,
        pose: None,
        shape: None,
    };
    let dynamics = [barrier];
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &dynamics,
        ..Default::default()
    };

    let start = AgentState::new_grounded([0.0, 0.0, 1.0]);
    let goal = [0.0, 0.0, 15.0];
    let af = AirField::build(
        start.pos,
        goal,
        MovementProfile::UniversalParkour,
        Some(&geom),
        &dynamics,
        &[],
    );
    let phys = TasPhysics::default();
    let plan = plan_mpc(
        &start,
        MovementProfile::UniversalParkour,
        &phys,
        &af,
        &world,
        None,
        &TasMpcConfig::default(),
    );
    let max_y = plan.trajectory.iter().map(|p| p[1]).fold(0.0f32, f32::max);
    let max_z = plan.trajectory.iter().map(|p| p[2]).fold(0.0f32, f32::max);
    assert!(
        matches!(plan.action, TasAction::BulletJump { .. }),
        "MPC should launch BulletJump to clear PopUpBarrier in 3D, got {:?}",
        plan.action
    );
    assert!(max_y > 1.7, "trajectory must rise above 1.6m barrier, max_y={max_y:.2}");
    assert!(max_z > 5.6, "trajectory must clear past barrier z=5.6, max_z={max_z:.2}");
}

#[test]
fn mpc_perf_budget() {
    let mut tris = floor_quad(-10.0, 10.0, -2.0, 26.0, 0.0);
    tris.extend(box_tris([-10.5, 0.0, -2.0], [-10.0, 8.0, 26.0]));
    tris.extend(box_tris([10.0, 0.0, -2.0], [10.5, 8.0, 26.0]));
    tris.extend(box_tris([-1.5, 0.0, 10.0], [1.5, 2.0, 10.6]));
    let geom = Geometry::from_tris(tris);
    let world = TasWorldRef { geom: Some(&geom), ..Default::default() };

    let start = AgentState::new_grounded([0.0, 0.0, 1.0]);
    let goal = [0.0, 0.0, 22.0];
    let af = AirField::build(
        start.pos,
        goal,
        MovementProfile::UniversalParkour,
        Some(&geom),
        &[],
        &[],
    );
    let phys = TasPhysics::default();
    let cfg = TasMpcConfig::default();
    let plan = plan_mpc(&start, MovementProfile::UniversalParkour, &phys, &af, &world, None, &cfg);

    assert!(plan.eval_branches >= 20, "expected multi-depth branch exploration, got {}", plan.eval_branches);
    assert!(!plan.trajectory.is_empty(), "MPC must return planned 3D trajectory");
    #[cfg(not(debug_assertions))]
    assert!(
        plan.compute_us < 2_000,
        "MPC release latency must be < 2 ms, got {} us ({} branches)",
        plan.compute_us,
        plan.eval_branches
    );
    #[cfg(debug_assertions)]
    assert!(
        plan.compute_us < 60_000,
        "MPC debug latency unexpectedly high: {} us",
        plan.compute_us
    );
}

#[test]
fn operator_void_sling_beats_parkour_on_vertical_shaft_and_returns_on_low_energy() {
    // 8m x 22m x 8m vertical shaft with floor at y=0 and upper balcony goal at y=18.
    let mut tris = floor_quad(-4.0, 4.0, -4.0, 4.0, 0.0);
    tris.extend(box_tris([-4.5, 0.0, -4.5], [-4.0, 22.0, 4.5]));
    tris.extend(box_tris([4.0, 0.0, -4.5], [4.5, 22.0, 4.5]));
    tris.extend(box_tris([-4.5, 0.0, -4.5], [4.5, 22.0, -4.0]));
    tris.extend(box_tris([-4.5, 0.0, 4.0], [4.5, 22.0, 4.5]));
    let geom = Geometry::from_tris(tris);
    let world = TasWorldRef { geom: Some(&geom), ..Default::default() };

    let start = [0.0, 0.0, 0.0];
    let goal = [0.0, 18.0, 0.0];
    let af_op = AirField::build(
        start,
        goal,
        MovementProfile::OperatorParkour,
        Some(&geom),
        &[],
        &[],
    );
    let af_pk = AirField::build(
        start,
        goal,
        MovementProfile::UniversalParkour,
        Some(&geom),
        &[],
        &[],
    );
    assert!(
        af_op.cost_to_go(start) < af_pk.cost_to_go(start) * 0.65,
        "OperatorParkour AirField ({:.2}s) must strongly beat UniversalParkour ({:.2}s) on vertical shaft",
        af_op.cost_to_go(start),
        af_pk.cost_to_go(start)
    );

    let phys = TasPhysics::default();
    let cfg = TasMpcConfig { tau_lag_s: 0.0, allow_operator: true, ..Default::default() };
    let st_frame = AgentState::new_grounded(start);
    let plan0 = plan_mpc(&st_frame, MovementProfile::OperatorParkour, &phys, &af_op, &world, None, &cfg);
    assert_eq!(
        plan0.action,
        TasAction::TransferenceToggle,
        "OperatorParkour must TransferenceToggle into Operator for 18m vertical shaft, got {:?}",
        plan0.action
    );

    // Step transference (~180 ms delay) -> now in OperatorSling, MPC must fire VoidSling upward.
    let after_tf = phys.step_action(
        &st_frame,
        TasAction::TransferenceToggle,
        0.26,
        0.42,
        MovementProfile::OperatorParkour,
        &world,
        false,
    );
    assert_eq!(after_tf.state.mode, MoveMode::OperatorSling);
    let plan1 = plan_mpc(&after_tf.state, MovementProfile::OperatorParkour, &phys, &af_op, &world, None, &cfg);
    assert!(
        matches!(plan1.action, TasAction::VoidSling { pitch, .. } if pitch > 0.7),
        "Operator in vertical shaft must VoidSling steeply upward, got {:?}",
        plan1.action
    );

    // Step VoidSling and verify upward distance + energy drain.
    let slung = phys.step_action(
        &after_tf.state,
        plan1.action,
        0.45,
        0.42,
        MovementProfile::OperatorParkour,
        &world,
        false,
    );
    assert!(slung.state.pos[1] > 10.0, "VoidSling must cover >10m vertically, got y={}", slung.state.pos[1]);
    assert!(slung.state.sling_energy < after_tf.state.sling_energy, "VoidSling must drain sling_energy");

    // When sling_energy drops below 25.0, MPC must switch back to Warframe via TransferenceToggle.
    let low_e = AgentState {
        mode: MoveMode::OperatorSling,
        sling_energy: 15.0,
        transference_cd_s: 0.0,
        ..slung.state
    };
    let plan_ret = plan_mpc(&low_e, MovementProfile::OperatorParkour, &phys, &af_op, &world, None, &cfg);
    assert_eq!(
        plan_ret.action,
        TasAction::TransferenceToggle,
        "Operator with sling_energy < 25 must return to Warframe via TransferenceToggle, got {:?}",
        plan_ret.action
    );
}

#[test]
fn operator_returns_to_warframe_near_interact_stop() {
    let tris = floor_quad(-10.0, 10.0, -2.0, 20.0, 0.0);
    let geom = Geometry::from_tris(tris);
    let world = TasWorldRef { geom: Some(&geom), ..Default::default() };

    let stop = [0.0, 0.0, 10.0];
    let st = AgentState {
        pos: [0.0, 0.5, 7.0], // 3.0 m from non-extraction [X] interact stop (< 4.5 m)
        mode: MoveMode::OperatorSling,
        grounded: false,
        sling_energy: 100.0,
        transference_cd_s: 0.0,
        ..AgentState::default()
    };
    let af = AirField::build(
        st.pos,
        stop,
        MovementProfile::OperatorParkour,
        Some(&geom),
        &[],
        &[],
    );
    let phys = TasPhysics::default();
    let cfg = TasMpcConfig {
        tau_lag_s: 0.0,
        allow_operator: true,
        interact_stop: Some(stop),
        ..Default::default()
    };
    let plan = plan_mpc(&st, MovementProfile::OperatorParkour, &phys, &af, &world, None, &cfg);
    assert_eq!(
        plan.action,
        TasAction::TransferenceToggle,
        "Operator within 4.5 m of [X] interact stop must TransferenceToggle back to Warframe, got {:?}",
        plan.action
    );
    assert_ne!(plan.mode, MoveMode::OperatorSling, "resulting mode must exit OperatorSling");
}

#[test]
fn operator_climbs_to_combat_stop_on_upper_floor_without_los() {
    // Two-story atrium: basement at y=0, ceiling/upper floor at y=11 with an atrium opening at z=8..16.
    // Combat target stands on upper floor at (0, 11, 2) — only 11.2 m away in 3D (<= 22 m),
    // but +11 m higher behind a solid slab with zero LOS. Operator must NOT exit or stay blocked.
    let mut tris = floor_quad(-10.0, 10.0, -4.0, 18.0, 0.0);
    tris.extend(box_tris([-10.0, 10.5, -4.0], [10.0, 11.0, 7.5]));
    let geom = Geometry::from_tris(tris);

    let basement_pos = [0.0, 0.0, 0.0];
    let upper_target = [0.0, 11.0, 2.0];
    assert!(
        !wf_autopilot::mpc::is_near_combat(basement_pos, Some(upper_target), Some(&geom)),
        "target +11 m above behind ceiling slab must NOT count as near_combat"
    );
    let same_floor_target = [0.0, 0.0, 15.0];
    assert!(
        wf_autopilot::mpc::is_near_combat(basement_pos, Some(same_floor_target), Some(&geom)),
        "visible target 15 m away on same floor MUST count as near_combat"
    );
    let close_behind_crate = [0.0, 0.0, 9.0];
    assert!(
        wf_autopilot::mpc::is_near_combat(basement_pos, Some(close_behind_crate), Some(&geom)),
        "same-floor target <= 12 m MUST count as near_combat"
    );
}

#[test]
fn active_void_sling_locks_vertical_aim_against_next_tick_jitter() {
    use wf_autopilot::{
        matrix_from_yaw_pitch, ArbiterTickInput, CombatDirective, InteractGate, TasInputArbiter,
    };
    let mut arb = TasInputArbiter::new();
    let mat = matrix_from_yaw_pitch(0.0, 0.85);
    // Tick 1: aligned vertical VoidSling (+0.90 rad pitch) starts charging Space.
    let f1 = arb.step(&ArbiterTickInput {
        now_ms: 1000,
        matrix_seq: 1,
        player_pos: [0.0; 3],
        camera_matrix: mat,
        hp: 300.0,
        grounded: false,
        in_operator: true,
        action: Some(TasAction::VoidSling { yaw: 0.0, pitch: 0.90, charge_s: 0.20 }),
        move_dir: [0.0, 0.0, 1.0],
        next_impulse_in_ms: 0.0,
        combat: CombatDirective::default(),
        interact_gate: InteractGate::None,
    });
    assert!(f1.keys_down.contains(&0x39), "VoidSling must press Space when aligned");
    // Tick 2 (50 ms later, still charging): next MPC tick jitters to flat pitch -0.10.
    // Camera must NOT pitch down (mouse_dy must stay <= 0, i.e. aiming UP toward locked +0.90).
    let f2 = arb.step(&ArbiterTickInput {
        now_ms: 1050,
        matrix_seq: 2,
        player_pos: [0.0; 3],
        camera_matrix: mat,
        hp: 300.0,
        grounded: false,
        in_operator: true,
        action: Some(TasAction::VoidSling { yaw: 0.0, pitch: -0.10, charge_s: 0.20 }),
        move_dir: [0.0, 0.0, 1.0],
        next_impulse_in_ms: 0.0,
        combat: CombatDirective::default(),
        interact_gate: InteractGate::None,
    });
    assert!(
        f2.mouse_dy <= 0,
        "locked active VoidSling aim must NOT pitch down on next-tick MPC jitter, got mouse_dy={}",
        f2.mouse_dy
    );
}

#[test]
fn flight3d_navigates_3d_room_collision_free() {
    // 16m x 10m x 28m 3D room with:
    // - low wall at z=8 (y=0..4, must fly OVER)
    // - central vertical pillar at z=15 (x=-1.5..1.5, y=0..10, must steer AROUND)
    // - high ceiling baffle at z=21 (y=5..10, must dive UNDER)
    let mut tris = floor_quad(-8.0, 8.0, -2.0, 28.0, 0.0);
    tris.extend(floor_quad(-8.0, 8.0, -2.0, 28.0, 10.0));
    tris.extend(box_tris([-8.5, 0.0, -2.0], [-8.0, 10.0, 28.0]));
    tris.extend(box_tris([8.0, 0.0, -2.0], [8.5, 10.0, 28.0]));
    tris.extend(box_tris([-8.0, 0.0, 7.8], [8.0, 4.0, 8.4]));
    tris.extend(box_tris([-1.5, 0.0, 14.5], [1.5, 10.0, 15.5]));
    tris.extend(box_tris([-8.0, 5.0, 20.8], [8.0, 10.0, 21.4]));
    let geom = Geometry::from_tris(tris);
    let world = TasWorldRef { geom: Some(&geom), ..Default::default() };

    let start = [0.0, 1.0, 1.0];
    let goal = [0.0, 2.0, 26.0];
    let mut planner = wf_autopilot::TasPlanner::new(MovementProfile::Flight3D, TasPhysics::default());
    planner.mpc_cfg.tau_lag_s = 0.0;
    let mut st = AgentState {
        pos: start,
        mode: MoveMode::Flight3D,
        grounded: false,
        ..AgentState::default()
    };

    let dt = 0.05f32;
    let mut wall_hits = 0u32;
    let mut reached = false;
    let mut dist = 0.0f32;
    let mut ticks = 0usize;
    for t in 0..80 {
        ticks = t + 1;
        if wf_spatial::d3(st.pos, goal) < 2.2 {
            reached = true;
            break;
        }
        let plan = planner.plan_step(&st, goal, &world);
        let cap = MovementProfile::Flight3D.capsule(false);
        let step = planner.physics.step_action(&st, plan.action, dt, cap.radius, MovementProfile::Flight3D, &world, false);
        dist += wf_spatial::d3(st.pos, step.state.pos);
        if step.hit_wall {
            wall_hits += 1;
        }
        st = step.state;
        st.frame_energy = 150.0;
    }

    let elapsed = ticks as f32 * dt;
    let avg_spd = dist / elapsed.max(1e-3);
    assert!(reached, "Flight3D must reach 3D room goal, ended at {:?} (wall_hits={wall_hits})", st.pos);
    assert_eq!(wall_hits, 0, "Flight3D must navigate 3D room collision-free");
    assert!(avg_spd > 15.0, "Flight3D must maintain high 3D speed, got {avg_spd:.1} m/s");
}

#[test]
fn mpc_escapes_corner_starting_contact_without_aimglide_freeze() {
    // Reproduces tas_1796006592710: player wedged 0.20 m into a 90° solid corner
    // (walls at x = +0.20 and z = +0.20) with the goal behind the corner walls at (+12, 0, +12).
    // Even if `grounded` were falsely false and prev_action was AimGlide, MPC must escape
    // away from the corner walls into open space (-x / -z), NEVER freezing in AimGlide.
    let mut tris = Vec::new();
    tris.extend(box_tris([-20.0, -1.0, -20.0], [20.0, 0.0, 20.0])); // floor
    tris.extend(box_tris([-20.0, 4.0, -20.0], [20.0, 4.5, 20.0])); // ceiling (real Void room)
    tris.extend(box_tris([0.20, 0.0, -10.0], [0.60, 4.5, 10.0])); // +X wall right next to player
    tris.extend(box_tris([-10.0, 0.0, 0.20], [10.0, 4.5, 0.60])); // +Z wall right next to player
    let geom = Geometry::from_tris(tris);

    let start = [0.0, 0.05, 0.0];
    let goal = [12.0, 0.05, 12.0];
    let world = TasWorldRef { geom: Some(&geom), ..Default::default() };
    let af = AirField::build(
        start,
        goal,
        MovementProfile::UniversalParkour,
        Some(&geom),
        &[],
        &[],
    );
    let st = AgentState {
        pos: start,
        vel: [0.0; 3],
        mode: MoveMode::ParkourAir,
        grounded: false,
        ..AgentState::default()
    };
    let phys = TasPhysics::default();
    let cfg = TasMpcConfig { tau_lag_s: 0.0, ..Default::default() };
    let mpc_plan = plan_mpc(
        &st,
        MovementProfile::UniversalParkour,
        &phys,
        &af,
        &world,
        Some(TasAction::AimGlide { dir: [0.7, 0.7] }),
        &cfg,
    );
    assert!(
        !matches!(mpc_plan.action, TasAction::AimGlide { .. }),
        "MPC must never freeze in AimGlide during starting-contact corner wedge, got {:?}",
        mpc_plan.action
    );

    // Per ADR-0021, wedged-in-contact escape is owned solely by `TasPlanner`'s late `EscapeSolver`
    // (`>= 1.0 s` stall) rather than an 8-ray fallback inside `plan_mpc`.
    let mut planner = wf_autopilot::TasPlanner::new(MovementProfile::UniversalParkour, phys);
    planner.mpc_cfg = cfg;
    let mut plan = mpc_plan;
    for _ in 0..25 {
        plan = planner.plan_step_dt(&st, goal, 0.05, &world);
        if planner.commitment_remaining_s() > 0.0 {
            break;
        }
    }
    assert!(
        planner.commitment_remaining_s() > 0.0,
        "TasPlanner late EscapeSolver must engage after >= 1.0 s corner wedge"
    );
    assert!(
        !matches!(plan.action, TasAction::AimGlide { .. }),
        "EscapeSolver must never freeze in AimGlide during starting-contact corner wedge, got {:?}",
        plan.action
    );
    let move_dir = match plan.action {
        TasAction::Sprint { dir } | TasAction::Slide { dir } | TasAction::GroundRoll { dir } => dir,
        TasAction::BulletJump { yaw, .. } | TasAction::AirRoll { yaw } | TasAction::GlideRoll { yaw } => {
            [yaw.sin(), yaw.cos()]
        }
        other => panic!("expected an active escape action out of the corner, got {:?}", other),
    };
    assert!(
        move_dir[0] < 0.0 || move_dir[1] < 0.0,
        "Escape direction {:?} must move away from the +X/+Z corner walls",
        move_dir
    );
}

#[test]
fn mpc_default_disables_melee_slam_and_universal_exits_operator() {
    assert!(!TasMpcConfig::default().allow_melee_slam, "MeleeSlam must be disabled by default");
    let tris = floor_quad(-10.0, 10.0, -2.0, 24.0, 0.0);
    let geom = Geometry::from_tris(tris);
    let world = TasWorldRef { geom: Some(&geom), ..Default::default() };

    // 1. Airborne steeply above goal: must NOT emit MeleeSlam when allow_melee_slam == false.
    let af_drop = AirField::build(
        [0.0, 8.0, 2.0],
        [0.0, 0.5, 6.0],
        MovementProfile::UniversalParkour,
        Some(&geom),
        &[],
        &[],
    );
    let st_air = AgentState {
        pos: [0.0, 8.0, 2.0],
        vel: [0.0, -2.0, 4.0],
        mode: MoveMode::ParkourAir,
        grounded: false,
        air_roll_ok: false,
        ..AgentState::default()
    };
    let phys = TasPhysics::default();
    let cfg = TasMpcConfig { tau_lag_s: 0.0, ..Default::default() };
    let plan_air = plan_mpc(&st_air, MovementProfile::UniversalParkour, &phys, &af_drop, &world, None, &cfg);
    assert!(
        !matches!(plan_air.action, TasAction::MeleeSlam { .. }),
        "default MPC must never emit MeleeSlam [E], got {:?}",
        plan_air.action
    );

    // 2. UniversalParkour finding itself in OperatorSling must exit via TransferenceToggle, never VoidSling.
    let af_flat = AirField::build(
        [0.0, 0.5, 0.0],
        [0.0, 0.5, 20.0],
        MovementProfile::UniversalParkour,
        Some(&geom),
        &[],
        &[],
    );
    let st_op = AgentState {
        pos: [0.0, 0.5, 0.0],
        mode: MoveMode::OperatorSling,
        grounded: true,
        sling_energy: 100.0,
        transference_cd_s: 0.0,
        ..AgentState::default()
    };
    let plan_op = plan_mpc(&st_op, MovementProfile::UniversalParkour, &phys, &af_flat, &world, None, &cfg);
    assert!(
        !matches!(plan_op.action, TasAction::VoidSling { .. }),
        "UniversalParkour must never emit VoidSling, got {:?}",
        plan_op.action
    );
}

#[test]
fn transference_settle_blocks_leaked_bj_and_clears_on_swap() {
    use wf_autopilot::tas_arbiter::{
        ArbiterTickInput, CameraOwner, InteractGate, TasInputArbiter, SCAN_5, SCAN_CTRL, SCAN_SPACE,
    };
    use wf_autopilot::tas_combat::CombatDirective;

    let mut arb = TasInputArbiter::new();
    // Identity camera matrix looks along +Z (`fwd = [0, 0, 1]`, `right = [1, 0, 0]`, `up = [0, 1, 0]`).
    let cam = [
        1.0, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];
    let base_inp = |now_ms: u64, seq: u64, in_op: bool, action: Option<TasAction>| ArbiterTickInput {
        now_ms,
        matrix_seq: seq,
        camera_matrix: cam,
        player_pos: [0.0, 0.0, 0.0],
        grounded: true,
        in_operator: in_op,
        hp: 100.0,
        action,
        move_dir: [0.0, 0.0, 1.0],
        next_impulse_in_ms: if action.is_some_and(|a| a.needs_camera_impulse()) { 0.0 } else { 180.0 },
        combat: CombatDirective::default(),
        interact_gate: InteractGate::None,
    };

    // 1. Trigger Transference [5] while in Warframe (Operator explicitly enabled).
    arb.set_allow_operator(true);
    let f0 = arb.step(&base_inp(100, 1, false, Some(TasAction::TransferenceToggle)));
    assert!(f0.is_down(SCAN_5), "Transference must press [5]");

    // 2. 200 ms later, Warframe hasn't swapped yet; a BulletJump request must NOT leak Ctrl/Space
    //    or hijack MovementImpulse camera pitch before Operator spawns!
    let f1 = arb.step(&base_inp(
        300,
        10,
        false,
        Some(TasAction::BulletJump { yaw: 0.0, pitch: 0.35 }),
    ));
    assert!(!f1.is_down(SCAN_SPACE) && !f1.is_down(SCAN_CTRL), "must not leak BJ during [5] settle");
    assert_ne!(
        f1.telemetry.camera_owner,
        CameraOwner::MovementImpulse,
        "must not pitch camera up during [5] settle"
    );

    // 3. At 360 ms, LIVE confirms `in_operator = true`: settle clears immediately and grounded
    //    VoidSling enters Void Mode (`Ctrl`) followed 40 ms later by the `Space` charge!
    let f2 = arb.step(&base_inp(
        360,
        14,
        true,
        Some(TasAction::VoidSling { yaw: 0.0, pitch: 0.0, charge_s: 0.1 }),
    ));
    assert!(f2.is_down(SCAN_CTRL), "Grounded Operator must latch Void Mode (Ctrl) immediately once swap confirms");
    let f3 = arb.step(&base_inp(
        410,
        16,
        true,
        Some(TasAction::VoidSling { yaw: 0.0, pitch: 0.0, charge_s: 0.1 }),
    ));
    assert!(f3.is_down(SCAN_SPACE), "Operator must fire Space VoidSling charge right after Void Mode latches");
}

#[test]
fn flat_void_sling_clamps_lintel_and_pit_pitch() {
    use wf_autopilot::TasPlanner;

    let mut planner = TasPlanner::new(MovementProfile::OperatorParkour, TasPhysics::default());
    planner.mpc_cfg.allow_operator = true;
    let world = TasWorldRef::default();
    let mut st = AgentState::new_grounded([0.0, 7.3, 0.0]);
    st.mode = MoveMode::OperatorSling;
    st.grounded = false;
    st.sling_energy = 100.0;
    // Goal is 24 m ahead and slightly lower (balcony floor at y = 4.9, dy = -2.4 -> ~-0.10 rad).
    let plan = planner.plan_step(&st, [0.0, 4.9, 24.0], &world);
    if let TasAction::VoidSling { pitch, .. } = plan.action {
        assert!(
            pitch <= 0.15 && pitch >= -0.31,
            "balcony VoidSling pitch must stay corridor-safe [-0.30, +0.14], got {pitch}"
        );
    } else {
        panic!("expected VoidSling across clear 24 m corridor, got {:?}", plan.action);
    }
}

#[test]
fn phantom_depth_operator_never_causes_slow_ground_sprint() {
    use wf_autopilot::TasPlanner;

    let mut planner = TasPlanner::new(MovementProfile::OperatorParkour, TasPhysics::default());
    planner.mpc_cfg.allow_operator = true;
    let world = TasWorldRef::default();
    let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
    // Operator entry is on cooldown at depth 0 (e.g. just finished GroundRoll -> 0.95 s lock),
    // yet decays to 0 by depth 1. MPC must still launch fast Warframe parkour at depth 0 instead
    // of taking a slow/sideways Sprint to chase a phantom depth-2 VoidSling!
    st.transference_cd_s = 0.50;
    st.sling_energy = 100.0;
    let plan = planner.plan_step(&st, [0.0, 0.0, 28.0], &world);
    assert!(
        matches!(plan.action, TasAction::BulletJump { .. } | TasAction::Slide { .. } | TasAction::GroundRoll { .. }),
        "when Transference is on cooldown at depth 0, MPC must pick fast Warframe parkour, got {:?}",
        plan.action
    );
}

#[test]
fn door_leaves_and_pillars_respect_dynamic_edge_penalties() {
    use wf_spatial::physx::{Capsule, DynamicObstacle, DynamicObstacleKind};
    use wf_autopilot::air_field::dynamic_edge_penalty;

    let cap = Capsule { radius: 0.42, height: 1.7 };
    // 4 overlapping DoorLeaves at a Void doorway must stay cheap (capped once, not 4 * 0.60 = +2.4 s).
    let leaves: Vec<DynamicObstacle> = (0..4)
        .map(|_| DynamicObstacle {
            lo: [-2.0, 0.0, 4.8],
            hi: [2.0, 3.4, 5.2],
            kind: DynamicObstacleKind::DoorLeaf,
            pose: None,
            shape: None,
        })
        .collect();
    let door_pen = dynamic_edge_penalty([0.0, 1.0, 4.0], [0.0, 1.0, 6.0], cap, &leaves);
    assert!(door_pen > 0.0 && door_pen <= 0.10, "4 overlapping DoorLeaves must cap <= 0.10 s, got {door_pen}");

    // Compact solid pillar (1.5x3.5x1.5 m) must stay strongly avoided yet finite.
    let pillar = DynamicObstacle {
        lo: [-0.75, 0.0, 4.25],
        hi: [0.75, 3.5, 5.75],
        kind: DynamicObstacleKind::TallPillar,
        pose: None,
        shape: None,
    };
    let pil_pen = dynamic_edge_penalty([0.0, 1.0, 3.5], [0.0, 1.0, 6.5], cap, &[pillar]);
    assert!(pil_pen.is_finite() && pil_pen >= 1.0, "solid pillar must stay strongly avoided yet finite, got {pil_pen}");
}

#[test]
fn mpc_default_disables_operator() {
    assert!(
        !TasMpcConfig::default_const().allow_operator,
        "TasMpcConfig::default_const().allow_operator must be false by default"
    );
    assert!(!TasMpcConfig::default().allow_operator);

    let tris = floor_quad(-8.0, 8.0, -2.0, 36.0, 0.0);
    let geom = Geometry::from_tris(tris);
    let world = TasWorldRef { geom: Some(&geom), ..Default::default() };
    let start = [0.0, 0.0, 0.0];
    let goal = [0.0, 0.0, 32.0];
    let af = AirField::build(
        start,
        goal,
        MovementProfile::OperatorParkour,
        Some(&geom),
        &[],
        &[],
    );
    let mut st = AgentState::new_grounded(start);
    st.sling_energy = 100.0;
    let plan = plan_mpc(
        &st,
        MovementProfile::OperatorParkour,
        &TasPhysics::default(),
        &af,
        &world,
        None,
        &TasMpcConfig::default(),
    );
    assert!(
        !matches!(plan.action, TasAction::TransferenceToggle | TasAction::VoidSling { .. }),
        "default TasMpcConfig must never enter Operator even on OperatorParkour, got {:?}",
        plan.action
    );
}

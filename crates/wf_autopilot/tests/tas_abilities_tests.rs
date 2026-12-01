use wf_spatial::physx::{DynamicObstacle, DynamicObstacleKind, Geometry};
use wf_autopilot::abilities::{
    find_wormhole_target, AbilityBuildParams, DesyncCorrection, DesyncObserver,
};
use wf_autopilot::tas_arbiter::{SCAN_4, SCAN_X};
use wf_autopilot::{
    matrix_from_yaw_pitch, plan_mpc, AgentState, AirField, ArbiterTickInput, CombatAction,
    CombatCandidate, CombatDirective, CombatEvalInput, InteractGate, LoadoutPolicy, MoveMode,
    MovementProfile, TargetKind, TasAction, TasCombat, TasInputArbiter, TasMpcConfig, TasPhysics,
    TasWorldRef, WeaponSlot, WeaponState,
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

fn corridor_geom(len_z: f32) -> Geometry {
    let mut tris = Vec::new();
    tris.extend(floor_quad(-6.0, 6.0, -4.0, len_z + 6.0, 0.0));
    tris.extend(box_tris([-6.5, 0.0, -4.0], [-6.0, 8.0, len_z + 6.0]));
    tris.extend(box_tris([6.0, 0.0, -4.0], [6.5, 8.0, len_z + 6.0]));
    Geometry::from_tris(tris)
}

#[test]
fn titania_casts_razorwing_and_recovers_from_gravity_desync() {
    let geom = corridor_geom(45.0);
    let world = TasWorldRef { geom: Some(&geom), ..TasWorldRef::default() };
    let start = [0.0, 0.0, 0.0];
    let goal = [0.0, 3.0, 40.0];
    let af = AirField::build(
        start,
        goal,
        MovementProfile::TitaniaFlight,
        Some(&geom),
        None,
        None,
        None,
        &[],
        &[],
        &[],
    );

    let phys = TasPhysics::default();
    let cfg = TasMpcConfig::default();
    let mut st = AgentState::new_grounded(start);
    st.frame_energy = 100.0;

    let plan = plan_mpc(&st, MovementProfile::TitaniaFlight, &phys, &af, &world, None, &cfg);
    assert_eq!(
        plan.action,
        TasAction::AbilityCast(4),
        "TitaniaFlight with sufficient energy must cast Razorwing [4], got {:?}",
        plan.action
    );

    // Stepping AbilityCast(4) enters Flight3D with smaller Razorwing capsule (r = 0.26 m).
    let step = phys.step_action(&st, plan.action, 0.15, 0.26, MovementProfile::TitaniaFlight, &world, false);
    assert_eq!(step.state.mode, MoveMode::Flight3D);
    let cap = MovementProfile::TitaniaFlight.capsule_for(
        false,
        step.state.mode,
        phys.abilities.titania_capsule_radius,
    );
    assert!((cap.radius - 0.26).abs() < 1e-4);

    // Gravity-fall desync: falling vel.y < -3.0 for > 150 ms while holding ascend -> ResetToParkourAir.
    let mut obs = DesyncObserver::default();
    let c0 = obs.observe(1000, MovementProfile::TitaniaFlight, MoveMode::Flight3D, [0.0, -4.5, 0.0], false, 80.0, true, false);
    assert_eq!(c0, DesyncCorrection::None);
    let c1 = obs.observe(1100, MovementProfile::TitaniaFlight, MoveMode::Flight3D, [0.0, -5.0, 0.0], false, 79.5, true, false);
    assert_eq!(c1, DesyncCorrection::None);
    let c2 = obs.observe(1160, MovementProfile::TitaniaFlight, MoveMode::Flight3D, [0.0, -5.5, 0.0], false, 79.0, true, false);
    assert_eq!(c2, DesyncCorrection::ResetToParkourAir);

    // Razorwing energy-drain stall: airborne in Flight3D with flat energy for > 600 ms -> ResetToParkourAir.
    let mut obs_e = DesyncObserver::default();
    assert_eq!(
        obs_e.observe(2000, MovementProfile::TitaniaFlight, MoveMode::Flight3D, [0.0, 0.2, 5.0], false, 75.0, false, false),
        DesyncCorrection::None
    );
    assert_eq!(
        obs_e.observe(2400, MovementProfile::TitaniaFlight, MoveMode::Flight3D, [0.0, 0.2, 5.0], false, 75.0, false, false),
        DesyncCorrection::None
    );
    assert_eq!(
        obs_e.observe(2650, MovementProfile::TitaniaFlight, MoveMode::Flight3D, [0.0, 0.2, 5.0], false, 75.0, false, false),
        DesyncCorrection::ResetToParkourAir
    );
}

#[test]
fn titania_exits_flight_before_capture_interact() {
    // 1. DesyncObserver emits ExitFlightForInteract when hovering near an interact target.
    let mut obs = DesyncObserver::default();
    let corr = obs.observe(
        500,
        MovementProfile::TitaniaFlight,
        MoveMode::Flight3D,
        [0.0, 0.1, 0.0],
        false,
        90.0,
        false,
        true,
    );
    assert_eq!(corr, DesyncCorrection::ExitFlightForInteract);

    // 2. TasInputArbiter toggles [4] and blocks [X] while hovering, then taps [X] once grounded.
    let mut arbiter = TasInputArbiter::new();
    let cam = matrix_from_yaw_pitch(0.0, 0.0);
    let tick_hover = ArbiterTickInput {
        now_ms: 100,
        matrix_seq: 1,
        camera_matrix: cam,
        player_pos: [0.0, 1.8, 0.0],
        grounded: false,
        in_operator: false,
        hp: 100.0,
        action: None,
        move_dir: [0.0, 0.0, 1.0],
        next_impulse_in_ms: 500.0,
        combat: CombatDirective::default(),
        interact_gate: InteractGate::ExitFlightForInteract,
    };
    let f_exit = arbiter.step(&tick_hover);
    assert!(f_exit.is_down(SCAN_4), "must tap [4] to exit Razorwing before interact");
    assert!(!f_exit.is_down(SCAN_X), "must block [X] while still airborne in Razorwing");

    // Still falling (not yet grounded) with CaptureTarget gate: [X] stays blocked.
    let tick_falling = ArbiterTickInput {
        now_ms: 160,
        matrix_seq: 2,
        grounded: false,
        interact_gate: InteractGate::CaptureTarget,
        ..tick_hover
    };
    let f_fall = arbiter.step(&tick_falling);
    assert!(!f_fall.is_down(SCAN_X), "[X] must stay blocked until grounded == true");

    // Grounded == true: [X] now fires cleanly.
    let tick_grounded = ArbiterTickInput {
        now_ms: 220,
        matrix_seq: 3,
        grounded: true,
        interact_gate: InteractGate::CaptureTarget,
        ..tick_hover
    };
    let f_interact = arbiter.step(&tick_grounded);
    assert!(f_interact.is_down(SCAN_X), "[X] must fire once Titania is grounded");

    // 3. MPC also chooses AbilityCast(4) when approaching an interact_stop in Flight3D.
    let geom = corridor_geom(20.0);
    let world = TasWorldRef { geom: Some(&geom), ..TasWorldRef::default() };
    let pos = [0.0, 1.5, 8.0];
    let stop = [0.0, 0.0, 10.0];
    let af = AirField::build(pos, stop, MovementProfile::TitaniaFlight, Some(&geom), None, None, None, &[], &[], &[]);
    let mut st = AgentState::new_grounded(pos);
    st.mode = MoveMode::Flight3D;
    st.grounded = false;
    st.frame_energy = 100.0;
    let cfg = TasMpcConfig { interact_stop: Some(stop), ..TasMpcConfig::default() };
    let plan = plan_mpc(&st, MovementProfile::TitaniaFlight, &TasPhysics::default(), &af, &world, None, &cfg);
    assert_eq!(plan.action, TasAction::AbilityCast(4));
}

#[test]
fn wukong_cloud_walker_auto_recasts_and_ignores_trash_mobs() {
    let geom = corridor_geom(45.0);
    // Pop-up barrier across the corridor that Wukong Cloud Walker ghost flight ignores.
    let barrier = DynamicObstacle {
        kind: DynamicObstacleKind::PopUpBarrier,
        lo: [-5.5, 0.0, 10.0],
        hi: [5.5, 3.5, 11.0],
        pose: None,
        shape: None,
    };
    let dynamics = [barrier];
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &dynamics,
        ..TasWorldRef::default()
    };
    let start = [0.0, 0.0, 2.0];
    let goal = [0.0, 1.0, 38.0];
    let af = AirField::build(
        start,
        goal,
        MovementProfile::WukongCloud,
        Some(&geom),
        None,
        None,
        None,
        &[],
        &dynamics,
        &[],
    );

    let phys = TasPhysics::default();
    let cfg = TasMpcConfig::default();

    // 1. Not in cloud -> casts AbilityCast(2) Cloud Walker.
    let mut st = AgentState::new_grounded(start);
    st.frame_energy = 120.0;
    let plan_cast = plan_mpc(&st, MovementProfile::WukongCloud, &phys, &af, &world, None, &cfg);
    assert_eq!(plan_cast.action, TasAction::AbilityCast(2));

    let after_cast = phys.step_action(&st, plan_cast.action, 0.15, 0.38, MovementProfile::WukongCloud, &world, false);
    assert_eq!(after_cast.state.mode, MoveMode::Flight3D);
    assert!(after_cast.state.buff_remaining_s > 1.5);

    // 2. While in Cloud Walker ghost Flight3D, flies straight through the PopUpBarrier with zero wall hit.
    let mut cloud_st = after_cast.state;
    cloud_st.pos = [0.0, 1.2, 8.0];
    let fly = phys.step_action(
        &cloud_st,
        TasAction::FlightThrust3D { dir: [0.0, 0.0, 1.0], boost: true },
        0.40,
        0.38,
        MovementProfile::WukongCloud,
        &world,
        false,
    );
    assert!(!fly.hit_wall, "Wukong Cloud Walker ghost flight must ignore PopUpBarrier");
    assert!(fly.state.pos[2] > 11.5, "expected to pass through barrier at z=10..11, pos={:?}", fly.state.pos);

    // 3. After cloud expires (buff_remaining_s == 0), MPC auto-recasts AbilityCast(2) while energy suffices.
    let mut expired = fly.state;
    expired.pos = [0.0, 1.2, 12.0];
    expired.vel = [0.0, 0.0, 10.0];
    expired.buff_remaining_s = 0.0;
    expired.mode = MoveMode::ParkourAir;
    let plan_recast = plan_mpc(&expired, MovementProfile::WukongCloud, &phys, &af, &world, None, &cfg);
    assert_eq!(plan_recast.action, TasAction::AbilityCast(2), "Wukong must auto-recast [2] on cloud expiry");

    // 4. TasCombat ignores non-objective trash mobs in Wukong Cloud, but drops back for CaptureTarget.
    let combat = TasCombat::new(LoadoutPolicy::default());
    let trash = [CombatCandidate {
        id: 1,
        kind: TargetKind::HostileEnemy { is_objective: false },
        pos: [0.0, 0.0, 12.0],
        head: Some([0.0, 1.6, 12.0]),
        vel: [0.0; 3],
        alive: true,
    }];
    let dir_trash = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0, 1.2, 5.0],
        player_vel: [0.0, 0.0, 25.0],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::Flight3D,
        in_wukong_cloud: true,
        sight_geom: None,
        weapon: WeaponState { active_slot: WeaponSlot::Primary, ammo_in_clip: 30, clip_size: 30, reserve_ammo: 120 },
        candidates: &trash,
        allow_idle_reload: true,
    });
    assert_eq!(dir_trash.action, CombatAction::None);
    assert!(!dir_trash.need_warframe_weapons);

    let capture = [CombatCandidate {
        id: 2,
        kind: TargetKind::CaptureTarget,
        pos: [0.0, 0.0, 14.0],
        head: Some([0.0, 1.6, 14.0]),
        vel: [0.0; 3],
        alive: true,
    }];
    let dir_cap = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0, 1.2, 5.0],
        player_vel: [0.0, 0.0, 25.0],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::Flight3D,
        in_wukong_cloud: true,
        sight_geom: None,
        weapon: WeaponState { active_slot: WeaponSlot::Primary, ammo_in_clip: 30, clip_size: 30, reserve_ammo: 120 },
        candidates: &capture,
        allow_idle_reload: true,
    });
    assert!(dir_cap.need_warframe_weapons, "Wukong Cloud must drop back for CaptureTarget");
}

#[test]
fn volt_speed_and_gauss_rush_select_ability_on_clear_corridor() {
    let geom = corridor_geom(45.0);
    let world = TasWorldRef { geom: Some(&geom), ..TasWorldRef::default() };
    let start = [0.0, 0.0, 0.0];
    let goal = [0.0, 0.0, 40.0];
    let phys = TasPhysics::default();
    let cfg = TasMpcConfig::default();

    // 1. VoltSpeed casts [2] Speed on a clear corridor and applies 1.50x speed_multiplier in SpeedSprint.
    let af_volt = AirField::build(start, goal, MovementProfile::VoltSpeed, Some(&geom), None, None, None, &[], &[], &[]);
    let mut st_volt = AgentState::new_grounded(start);
    st_volt.frame_energy = 100.0;
    let plan_volt = plan_mpc(&st_volt, MovementProfile::VoltSpeed, &phys, &af_volt, &world, None, &cfg);
    assert_eq!(
        plan_volt.action,
        TasAction::AbilityCast(2),
        "VoltSpeed must select AbilityCast(2) on clear corridor, got {:?}",
        plan_volt.action
    );
    let buffed = phys.step_action(&st_volt, plan_volt.action, 0.15, 0.38, MovementProfile::VoltSpeed, &world, false);
    assert_eq!(buffed.state.mode, MoveMode::SpeedSprint);
    assert!(buffed.state.buff_remaining_s > 9.0);
    let sprint_buffed = phys.step_action(
        &buffed.state,
        TasAction::Sprint { dir: [0.0, 1.0] },
        0.50,
        0.38,
        MovementProfile::VoltSpeed,
        &world,
        false,
    );
    let sprint_base = phys.step_action(
        &st_volt,
        TasAction::Sprint { dir: [0.0, 1.0] },
        0.50,
        0.38,
        MovementProfile::UniversalParkour,
        &world,
        false,
    );
    assert!(
        sprint_buffed.state.speed_xz() > sprint_base.state.speed_xz() * 1.30,
        "Volt SpeedSprint ({:.2} m/s) must significantly beat base sprint ({:.2} m/s)",
        sprint_buffed.state.speed_xz(),
        sprint_base.state.speed_xz()
    );

    // 2. GaussRush casts [1] Mach Rush on a clear straight corridor (>= 12 m) and hits gauss_rush_speed.
    let af_gauss = AirField::build(start, goal, MovementProfile::GaussRush, Some(&geom), None, None, None, &[], &[], &[]);
    let mut st_gauss = AgentState::new_grounded(start);
    st_gauss.frame_energy = 100.0;
    let plan_gauss = plan_mpc(&st_gauss, MovementProfile::GaussRush, &phys, &af_gauss, &world, None, &cfg);
    assert_eq!(
        plan_gauss.action,
        TasAction::AbilityCast(1),
        "GaussRush must select AbilityCast(1) on clear straight corridor, got {:?}",
        plan_gauss.action
    );
    let rushing = phys.step_action(&st_gauss, plan_gauss.action, 0.15, 0.38, MovementProfile::GaussRush, &world, false);
    assert_eq!(rushing.state.mode, MoveMode::SpeedSprint);
    let rush_step = phys.step_action(
        &rushing.state,
        TasAction::Sprint { dir: [0.0, 1.0] },
        0.55,
        0.38,
        MovementProfile::GaussRush,
        &world,
        false,
    );
    assert!(
        rush_step.state.speed_xz() > 22.0,
        "Gauss Mach Rush must accelerate toward gauss_rush_speed (26 m/s), got {:.2}",
        rush_step.state.speed_xz()
    );
}

#[test]
fn nova_wormhole_selects_3d_los_portal_and_rejects_blocked_dest() {
    let params = AbilityBuildParams::default();
    let phys = TasPhysics::default().with_abilities(params);
    let cfg = TasMpcConfig::default();

    // 1. Clear 45 m corridor: find_wormhole_target finds a 3D LOS portal and MPC selects WormholeCast.
    let geom_open = corridor_geom(50.0);
    let world_open = TasWorldRef { geom: Some(&geom_open), ..TasWorldRef::default() };
    let start = [0.0, 0.0, 0.0];
    let goal = [0.0, 1.0, 44.0];
    let af_open = AirField::build(start, goal, MovementProfile::NovaPortal, Some(&geom_open), None, None, None, &[], &[], &[]);

    let tgt = find_wormhole_target(start, 120.0, &af_open, &world_open, 0.42, &params);
    assert!(tgt.is_some(), "expected clear 3D LOS wormhole target in open 45 m corridor");
    let dest = tgt.unwrap();
    assert!(dest[2] > 20.0, "expected long portal jump, got dest={dest:?}");

    let mut st = AgentState::new_grounded(start);
    st.frame_energy = 120.0;
    let plan = plan_mpc(&st, MovementProfile::NovaPortal, &phys, &af_open, &world_open, None, &cfg);
    assert!(
        matches!(plan.action, TasAction::WormholeCast { target } if target[2] > 20.0),
        "NovaPortal MPC must select WormholeCast on open corridor, got {:?}",
        plan.action
    );

    // 2. Blocked wall at z = 6.0 across the whole corridor: find_wormhole_target must return None.
    let mut tris = Vec::new();
    tris.extend(floor_quad(-6.0, 6.0, -4.0, 50.0, 0.0));
    tris.extend(box_tris([-6.5, 0.0, -4.0], [-6.0, 8.0, 50.0]));
    tris.extend(box_tris([6.0, 0.0, -4.0], [6.5, 8.0, 50.0]));
    tris.extend(box_tris([-6.0, 0.0, 5.8], [6.0, 8.0, 6.2]));
    let geom_blocked = Geometry::from_tris(tris);
    let world_blocked = TasWorldRef { geom: Some(&geom_blocked), ..TasWorldRef::default() };
    let af_blocked = AirField::build(start, goal, MovementProfile::NovaPortal, Some(&geom_blocked), None, None, None, &[], &[], &[]);

    let blocked_tgt = find_wormhole_target(start, 120.0, &af_blocked, &world_blocked, 0.42, &params);
    assert!(
        blocked_tgt.is_none(),
        "find_wormhole_target must reject blocked wall corridor, got {blocked_tgt:?}"
    );
}

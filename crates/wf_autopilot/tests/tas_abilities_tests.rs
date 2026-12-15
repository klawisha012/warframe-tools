use wf_spatial::physx::{DynamicObstacle, DynamicObstacleKind, Geometry};
use wf_autopilot::abilities::{
    clear_los_range_m, should_cancel_gauss_rush, step_archwing_6dof, step_kdrive_turn,
    AbilityBuildParams, DesyncCorrection, DesyncObserver,
};
use wf_autopilot::{
    AgentState, CombatAction, CombatCandidate, CombatEvalInput, LoadoutPolicy, MoveMode,
    MovementProfile, TargetKind, TasAction, TasCombat, TasPhysics, TasWorldRef, WeaponSlot,
    WeaponState,
};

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
fn titania_razorwing_capsule_and_desync_observer() {
    let geom = corridor_geom(45.0);
    let world = TasWorldRef {
        geom: Some(&geom),
        ..TasWorldRef::default()
    };
    let phys = TasPhysics::default();
    let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
    st.frame_energy = 100.0;

    let step = phys.step_action(
        &st,
        TasAction::AbilityCast(4),
        0.15,
        0.26,
        MovementProfile::TitaniaFlight,
        &world,
        false,
    );
    assert_eq!(step.state.mode, MoveMode::Flight3D);
    let cap = MovementProfile::TitaniaFlight.capsule_for(
        false,
        step.state.mode,
        phys.abilities.titania_capsule_radius,
    );
    assert!((cap.radius - 0.26).abs() < 1e-4);

    // Gravity-fall desync: falling vel.y < -3.0 for > 150 ms while holding ascend -> ResetToParkourAir.
    let mut obs = DesyncObserver::default();
    assert_eq!(
        obs.observe(1000, MovementProfile::TitaniaFlight, MoveMode::Flight3D, [0.0, -4.5, 0.0], false, 80.0, true, false),
        DesyncCorrection::None
    );
    assert_eq!(
        obs.observe(1100, MovementProfile::TitaniaFlight, MoveMode::Flight3D, [0.0, -5.0, 0.0], false, 79.5, true, false),
        DesyncCorrection::None
    );
    assert_eq!(
        obs.observe(1160, MovementProfile::TitaniaFlight, MoveMode::Flight3D, [0.0, -5.5, 0.0], false, 79.0, true, false),
        DesyncCorrection::ResetToParkourAir
    );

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

    // Interact [X] while hovering -> ExitFlightForInteract.
    let mut obs_x = DesyncObserver::default();
    assert_eq!(
        obs_x.observe(500, MovementProfile::TitaniaFlight, MoveMode::Flight3D, [0.0, 0.1, 0.0], false, 90.0, false, true),
        DesyncCorrection::ExitFlightForInteract
    );
}

#[test]
fn wukong_cloud_walker_ghost_flight_and_combat_filtering() {
    let geom = corridor_geom(45.0);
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
    let phys = TasPhysics::default();

    let mut st = AgentState::new_grounded([0.0, 0.0, 2.0]);
    st.frame_energy = 120.0;
    let after_cast = phys.step_action(
        &st,
        TasAction::AbilityCast(2),
        0.15,
        0.38,
        MovementProfile::WukongCloud,
        &world,
        false,
    );
    assert_eq!(after_cast.state.mode, MoveMode::Flight3D);
    assert!(after_cast.state.buff_remaining_s > 1.5);

    let mut cloud_st = after_cast.state;
    cloud_st.pos = [0.0, 1.2, 8.0];
    let fly = phys.step_action(
        &cloud_st,
        TasAction::FlightThrust3D {
            dir: [0.0, 0.0, 1.0],
            boost: true,
        },
        0.40,
        0.38,
        MovementProfile::WukongCloud,
        &world,
        false,
    );
    assert!(!fly.hit_wall, "Wukong Cloud Walker ghost flight must ignore PopUpBarrier");
    assert!(fly.state.pos[2] > 11.5);

    let combat = TasCombat::new(LoadoutPolicy::default());
    let trash = [CombatCandidate {
        id: 1,
        kind: TargetKind::HostileEnemy { is_objective: false },
        pos: [0.0, 0.0, 12.0],
        head: Some([0.0, 1.6, 12.0]),
        torso: None,
        weakpoints: [None; 4],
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
        coll_geom: None,
        los_origin: None,
        weapon: WeaponState {
            active_slot: WeaponSlot::Primary,
            ammo_in_clip: 30,
            clip_size: 30,
            reserve_ammo: 120,
        },
        candidates: &trash,
        allow_idle_reload: true,
        weakpoint_only: false,
    });
    assert_eq!(dir_trash.action, CombatAction::None);
    assert!(!dir_trash.need_warframe_weapons);

    let capture = [CombatCandidate {
        id: 2,
        kind: TargetKind::CaptureTarget,
        pos: [0.0, 0.0, 14.0],
        head: Some([0.0, 1.6, 14.0]),
        torso: None,
        weakpoints: [None; 4],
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
        coll_geom: None,
        los_origin: None,
        weapon: WeaponState {
            active_slot: WeaponSlot::Primary,
            ammo_in_clip: 30,
            clip_size: 30,
            reserve_ammo: 120,
        },
        candidates: &capture,
        allow_idle_reload: true,
        weakpoint_only: false,
    });
    assert!(dir_cap.need_warframe_weapons);
}

#[test]
fn volt_speed_gauss_rush_and_open_world_vehicle_kinematics() {
    let geom = corridor_geom(45.0);
    let world = TasWorldRef {
        geom: Some(&geom),
        ..TasWorldRef::default()
    };
    let params = AbilityBuildParams::default();
    let phys = TasPhysics::default().with_abilities(params);

    let mut st_volt = AgentState::new_grounded([0.0, 0.0, 0.0]);
    st_volt.frame_energy = 100.0;
    let buffed = phys.step_action(
        &st_volt,
        TasAction::AbilityCast(2),
        0.15,
        0.38,
        MovementProfile::VoltSpeed,
        &world,
        false,
    );
    assert_eq!(buffed.state.mode, MoveMode::SpeedSprint);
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
    assert!(sprint_buffed.state.speed_xz() > sprint_base.state.speed_xz() * 1.30);

    let rushing = phys.step_action(
        &st_volt,
        TasAction::AbilityCast(1),
        0.15,
        0.38,
        MovementProfile::GaussRush,
        &world,
        false,
    );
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
    assert!(rush_step.state.speed_xz() > 22.0);
    assert!(should_cancel_gauss_rush(5.0, 60.0, 26.0, &params));
    assert!(!should_cancel_gauss_rush(20.0, 10.0, 26.0, &params));

    assert!(clear_los_range_m([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 40.0, 0.45, &world) > 35.0);
    let (aw_pos, _, blinked) = step_archwing_6dof(
        [0.0, 20.0, 0.0],
        [0.0, 0.0, 20.0],
        [0.0, 0.0, 1.0],
        true,
        true,
        0.1,
        &TasWorldRef::default(),
        &params,
    );
    assert!(blinked && aw_pos[2] > 90.0);

    let (_, kd_vel, delta) =
        step_kdrive_turn([0.0, 0.0, 0.0], [0.0, 25.0], [1.0, 0.0], false, 0.1, &params);
    assert!(kd_vel[0] > 0.0 && delta > 0.0);
}

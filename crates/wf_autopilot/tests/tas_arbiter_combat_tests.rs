use wf_spatial::physx::Geometry;
use wf_autopilot::tas_arbiter::{SCAN_CTRL, SCAN_R, SCAN_SHIFT, SCAN_SPACE};
use wf_autopilot::tas_combat::Weakpoint;
use wf_autopilot::{
    compute_ground_wasd, CombatAction, CombatCandidate, CombatEvalInput, FireMode, KeySequencer,
    LoadoutPolicy, MoveMode, PxPerRadCalibrator, TargetKind, TasCombat, WeaponSlot, WeaponSpec,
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

#[test]
fn ground_wasd_rotates_with_sideways_camera() {
    let desired = [0.0, 1.0];
    assert_eq!(compute_ground_wasd(desired, [0.0, 1.0], [1.0, 0.0]), [true, false, false, false]);
    assert_eq!(compute_ground_wasd(desired, [1.0, 0.0], [0.0, -1.0]), [false, true, false, false]);
    assert_eq!(compute_ground_wasd(desired, [-1.0, 0.0], [0.0, 1.0]), [false, false, false, true]);
    assert_eq!(compute_ground_wasd(desired, [0.0, -1.0], [-1.0, 0.0]), [false, false, true, false]);
}

#[test]
fn keyboard_sequencer_enforces_frame_adaptive_phase_overlap() {
    let mut seq = KeySequencer::default();
    for i in 0..20u64 {
        seq.observe_live_frame(i + 1, 1000 + i * 8);
    }
    assert!((seq.frame_dt_ms - 8.0).abs() < 0.5, "got frame_dt_ms={}", seq.frame_dt_ms);
    assert!(
        (seq.phase_ms() - 18.0).abs() < 0.1,
        "120 FPS phase_ms must clamp to 18 ms, got {}",
        seq.phase_ms()
    );

    for i in 0..25u64 {
        seq.observe_live_frame(100 + i, 2000 + i * 25);
    }
    assert!((seq.frame_dt_ms - 25.0).abs() < 0.5, "got frame_dt_ms={}", seq.frame_dt_ms);
    assert!(
        (seq.phase_ms() - 40.0).abs() < 1.0,
        "40 FPS phase_ms should be ~40 ms, got {}",
        seq.phase_ms()
    );

    let mut seq60 = KeySequencer::default();
    let p = seq60.phase_ms().round() as u64;
    assert!((18..=42).contains(&p));
    seq60.schedule_bullet_jump(1000);

    let (mut keys, mut rmb) = (Vec::new(), false);
    seq60.sample(1000 + p / 2, &mut keys, &mut rmb);
    assert!(keys.contains(&SCAN_CTRL) && !keys.contains(&SCAN_SPACE));

    keys.clear();
    seq60.sample(1000 + p + p / 2, &mut keys, &mut rmb);
    assert!(keys.contains(&SCAN_CTRL) && keys.contains(&SCAN_SPACE));

    keys.clear();
    seq60.sample(1000 + 2 * p + 1, &mut keys, &mut rmb);
    assert!(keys.is_empty());

    seq60.schedule_glide_roll(2000);
    keys.clear();
    rmb = false;
    seq60.sample(2000 + p / 2, &mut keys, &mut rmb);
    assert!(rmb && !keys.contains(&SCAN_CTRL) && !keys.contains(&SCAN_SHIFT));

    keys.clear();
    rmb = false;
    seq60.sample(2000 + p + p / 2, &mut keys, &mut rmb);
    assert!(rmb && keys.contains(&SCAN_CTRL) && keys.contains(&SCAN_SHIFT));

    // Independent combo tags: reload tap never clobbers BulletJump combo tag.
    let mut seq_tags = KeySequencer::default();
    seq_tags.schedule_bullet_jump(1000);
    seq_tags.schedule_tap(SCAN_R, 16, 1004, None);
    assert!(seq_tags.is_combo_active(1, 1008));
    assert!(seq_tags.is_combo_active(16, 1008));
}

#[test]
fn px_per_rad_calibrator_converges_without_spike_divergence() {
    let mut cal = PxPerRadCalibrator::default();
    let true_x = 760.0_f32;
    let true_y = 610.0_f32;

    for _ in 0..25 {
        let dyaw = 0.25_f32;
        let dpitch = 0.18_f32;
        let sent_dx = (dyaw * true_x).round() as i32;
        let sent_dy = (-dpitch * true_y).round() as i32;
        let (ux, uy) = cal.observe_delta(sent_dx, sent_dy, dyaw, dpitch);
        assert!(ux && uy);
    }

    assert!((cal.px_per_rad_x - true_x).abs() < 25.0);
    assert!((cal.px_per_rad_y - true_y).abs() < 25.0);

    let before_x = cal.px_per_rad_x;
    let before_y = cal.px_per_rad_y;

    assert_eq!(cal.observe_delta(150, -100, -0.2, 0.2), (false, true));
    assert_eq!(cal.observe_delta(2000, -2000, 0.1, 0.1), (false, false));
    assert_eq!(cal.observe_delta(100, -100, f32::NAN, 0.001), (false, false));

    assert!((cal.px_per_rad_x - before_x).abs() < 1e-3);
    assert!((PxPerRadCalibrator::MIN_PX_PER_RAD..=PxPerRadCalibrator::MAX_PX_PER_RAD).contains(&cal.px_per_rad_x));
    assert!((PxPerRadCalibrator::MIN_PX_PER_RAD..=PxPerRadCalibrator::MAX_PX_PER_RAD).contains(&cal.px_per_rad_y));
    assert!((cal.px_per_rad_y - before_y).abs() < 25.0);
}

#[test]
fn combat_priority_and_non_weapon_mode_suppression() {
    let policy = LoadoutPolicy {
        primary: WeaponSpec {
            fire_mode: FireMode::Auto,
            proj_speed_m_s: 50.0,
            range_m: 45.0,
        },
        ..LoadoutPolicy::default()
    };
    let combat = TasCombat::new(policy);
    let sight = Geometry::from_tris(box_tris([-5.0, 0.0, 5.8], [-1.0, 4.0, 6.2]));

    let grate = CombatCandidate {
        id: 1,
        kind: TargetKind::DestructibleGrate,
        pos: [0.0, 1.5, 10.0],
        head: None,
        torso: None,
        vel: [0.0; 3],
        weakpoints: [None; 4],
        alive: true,
    };
    let capture = CombatCandidate {
        id: 2,
        kind: TargetKind::CaptureTarget,
        pos: [3.0, 0.0, 12.0],
        head: Some([3.0, 1.6, 12.0]),
        torso: None,
        vel: [0.0; 3],
        weakpoints: [None; 4],
        alive: true,
    };
    let hidden_enemy = CombatCandidate {
        id: 10,
        kind: TargetKind::HostileEnemy { is_objective: true },
        pos: [-3.0, 0.0, 9.0],
        head: Some([-3.0, 1.6, 9.0]),
        torso: None,
        vel: [0.0; 3],
        weakpoints: [None; 4],
        alive: true,
    };
    let moving_enemy = CombatCandidate {
        id: 3,
        kind: TargetKind::HostileEnemy { is_objective: false },
        pos: [4.0, 0.0, 20.0],
        head: Some([4.0, 1.6, 20.0]),
        torso: None,
        vel: [10.0, 0.0, 0.0],
        weakpoints: [None; 4],
        alive: true,
    };
    let weapon_ok = WeaponState {
        active_slot: WeaponSlot::Primary,
        ammo_in_clip: 20,
        clip_size: 30,
        reserve_ammo: 100,
    };

    let d1 = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0, 0.0, 15.0],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::ParkourAir,
        in_wukong_cloud: false,
        sight_geom: Some(&sight),
        coll_geom: None,
        los_origin: None,
        weapon: weapon_ok,
        candidates: &[moving_enemy, capture, grate],
        allow_idle_reload: false,
        weakpoint_only: false,
    });
    assert!(matches!(
        d1.action,
        CombatAction::Shoot {
            target_id: 1,
            kind: TargetKind::DestructibleGrate,
            ..
        }
    ));

    let d2 = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0, 0.0, 10.0],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::ParkourAir,
        in_wukong_cloud: false,
        sight_geom: Some(&sight),
        coll_geom: None,
        los_origin: None,
        weapon: weapon_ok,
        candidates: &[moving_enemy, capture],
        allow_idle_reload: false,
        weakpoint_only: false,
    });
    assert!(matches!(
        d2.action,
        CombatAction::Shoot {
            target_id: 2,
            kind: TargetKind::CaptureTarget,
            ..
        }
    ));

    let d3 = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0; 3],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::ParkourGround,
        in_wukong_cloud: false,
        sight_geom: Some(&sight),
        coll_geom: None,
        los_origin: None,
        weapon: weapon_ok,
        candidates: &[hidden_enemy, moving_enemy],
        allow_idle_reload: false,
        weakpoint_only: false,
    });
    match d3.action {
        CombatAction::Shoot {
            target_id: 3,
            aim_point,
            ..
        } => {
            assert!(aim_point[0] > 7.5 && aim_point[0] < 8.5);
            assert!((aim_point[1] - 1.6).abs() < 0.05);
        }
        other => panic!("expected Shoot on visible moving enemy #3, got {:?}", other),
    }

    let d_op_trash = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0, 0.0, 20.0],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::OperatorSling,
        in_wukong_cloud: false,
        sight_geom: Some(&sight),
        coll_geom: None,
        los_origin: None,
        weapon: weapon_ok,
        candidates: &[moving_enemy],
        allow_idle_reload: false,
        weakpoint_only: false,
    });
    assert_eq!(d_op_trash.action, CombatAction::None);
    assert!(!d_op_trash.need_warframe_weapons);

    let d_cloud_cap = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0, 0.0, 25.0],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::Flight3D,
        in_wukong_cloud: true,
        sight_geom: Some(&sight),
        coll_geom: None,
        los_origin: None,
        weapon: weapon_ok,
        candidates: &[moving_enemy, capture],
        allow_idle_reload: false,
        weakpoint_only: false,
    });
    assert_eq!(d_cloud_cap.action, CombatAction::None);
    assert!(d_cloud_cap.need_warframe_weapons);

    assert!(!LoadoutPolicy::default().allow_melee);
    let close_enemy = CombatCandidate {
        pos: [0.0, 0.0, 1.8],
        head: Some([0.0, 1.5, 1.8]),
        ..moving_enemy
    };
    let d_no_melee = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0; 3],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::ParkourGround,
        in_wukong_cloud: false,
        sight_geom: None,
        coll_geom: None,
        los_origin: None,
        weapon: WeaponState {
            active_slot: WeaponSlot::Primary,
            ammo_in_clip: 0,
            clip_size: 30,
            reserve_ammo: 0,
        },
        candidates: &[close_enemy],
        allow_idle_reload: false,
        weakpoint_only: false,
    });
    assert_eq!(d_no_melee.action, CombatAction::None);
    assert!(d_no_melee.request_weapon_swap);

    let d_held_melee = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0; 3],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::ParkourGround,
        in_wukong_cloud: false,
        sight_geom: None,
        coll_geom: None,
        los_origin: None,
        weapon: WeaponState {
            active_slot: WeaponSlot::Melee,
            ammo_in_clip: 0,
            clip_size: 0,
            reserve_ammo: 0,
        },
        candidates: &[close_enemy],
        allow_idle_reload: false,
        weakpoint_only: false,
    });
    assert_eq!(d_held_melee.action, CombatAction::None);
    assert!(d_held_melee.request_weapon_swap);

    let melee_combat = TasCombat::new(LoadoutPolicy {
        allow_melee: true,
        ..policy
    });
    let d_melee = melee_combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0; 3],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::ParkourGround,
        in_wukong_cloud: false,
        sight_geom: None,
        coll_geom: None,
        los_origin: None,
        weapon: WeaponState {
            active_slot: WeaponSlot::Primary,
            ammo_in_clip: 0,
            clip_size: 30,
            reserve_ammo: 0,
        },
        candidates: &[close_enemy],
        allow_idle_reload: false,
        weakpoint_only: false,
    });
    assert!(matches!(d_melee.action, CombatAction::Melee { target_id: 3, .. }));
    assert!(d_melee.request_weapon_swap);
}

#[test]
fn combat_does_not_shoot_through_balcony_fence_in_coll_geom() {
    let railing_coll = Geometry::from_tris(box_tris([-5.0, 4.8, 4.8], [5.0, 5.50, 5.2]));
    let combat = TasCombat::new(LoadoutPolicy::default());
    let weapon_ok = WeaponState {
        active_slot: WeaponSlot::Primary,
        ammo_in_clip: 20,
        clip_size: 30,
        reserve_ammo: 100,
    };
    let capture = CombatCandidate {
        id: 77,
        kind: TargetKind::CaptureTarget,
        pos: [0.0, 1.8, 20.0],
        head: Some([0.0, 3.3, 20.0]),
        torso: None,
        vel: [0.0; 3],
        weakpoints: [None; 4],
        alive: true,
    };

    let d_railing = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0, 5.1, 0.0],
        player_vel: [0.0; 3],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::ParkourGround,
        in_wukong_cloud: false,
        sight_geom: None,
        coll_geom: Some(&railing_coll),
        los_origin: None,
        weapon: weapon_ok,
        candidates: &[capture],
        allow_idle_reload: false,
        weakpoint_only: false,
    });
    assert_eq!(d_railing.action, CombatAction::None);

    let grate_coll = Geometry::from_tris(box_tris([-1.0, 0.5, 9.8], [1.0, 2.5, 10.2]));
    let grate = CombatCandidate {
        id: 88,
        kind: TargetKind::DestructibleGrate,
        pos: [0.0, 1.5, 10.0],
        head: None,
        torso: None,
        vel: [0.0; 3],
        weakpoints: [None; 4],
        alive: true,
    };
    let d_grate = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0, 0.0, 10.0],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::ParkourGround,
        in_wukong_cloud: false,
        sight_geom: None,
        coll_geom: Some(&grate_coll),
        los_origin: None,
        weapon: weapon_ok,
        candidates: &[grate],
        allow_idle_reload: false,
        weakpoint_only: false,
    });
    assert!(matches!(
        d_grate.action,
        CombatAction::Shoot {
            target_id: 88,
            kind: TargetKind::DestructibleGrate,
            ..
        }
    ));
}

#[test]
fn combat_los_origin_from_camera_sees_over_low_cover() {
    // Wall topping out at 1.6 m, 5 m ahead of the player.
    let wall = Geometry::from_tris(box_tris([-2.0, 0.0, 4.8], [2.0, 1.6, 5.2]));
    let combat = TasCombat::new(LoadoutPolicy::default());
    let weapon_ok = WeaponState {
        active_slot: WeaponSlot::Primary,
        ammo_in_clip: 20,
        clip_size: 30,
        reserve_ammo: 100,
    };
    let capture = CombatCandidate {
        id: 99,
        kind: TargetKind::CaptureTarget,
        pos: [0.0, 0.0, 10.0],
        head: Some([0.0, 1.55, 10.0]),
        torso: None,
        vel: [0.0; 3],
        weakpoints: [None; 4],
        alive: true,
    };
    let mut inp = CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0; 3],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::ParkourGround,
        in_wukong_cloud: false,
        sight_geom: Some(&wall),
        coll_geom: Some(&wall),
        los_origin: None,
        weapon: weapon_ok,
        candidates: &[capture],
        allow_idle_reload: false,
        weakpoint_only: false,
    };

    // Eye (1.45 m) ray and both body fallbacks cross the wall below its 1.6 m top.
    let d_eye = combat.evaluate(&inp);
    assert_eq!(d_eye.action, CombatAction::None);

    // Camera at 3.0 m looks over the wall: the head at 1.55 m becomes visible even though the
    // body-based muzzle (1.0 m) ray still hits it.
    inp.los_origin = Some([0.0, 3.0, 0.0]);
    let d_cam = combat.evaluate(&inp);
    assert!(matches!(d_cam.action, CombatAction::Shoot { target_id: 99, .. }));
}

#[test]
fn weakpoint_only_aims_at_max_multiplier_and_never_falls_back_to_body() {
    use wf_autopilot::tas_combat::Weakpoint;

    let combat = TasCombat::new(LoadoutPolicy::default());
    let weapon_ok = WeaponState {
        active_slot: WeaponSlot::Primary,
        ammo_in_clip: 20,
        clip_size: 30,
        reserve_ammo: 100,
    };

    // Enemy has two weakpoints: leg (2.0x, closer) and glowing vent (4.0x, slightly farther).
    let boss = CombatCandidate {
        id: 50,
        kind: TargetKind::HostileEnemy { is_objective: true },
        pos: [0.0, 0.0, 12.0],
        head: Some([0.0, 2.0, 12.0]),
        torso: None,
        weakpoints: [
            Some(Weakpoint { pos: [0.0, 0.6, 11.5], multiplier: 2.0 }),
            Some(Weakpoint { pos: [0.0, 2.4, 12.2], multiplier: 4.0 }),
            None,
            None,
        ],
        vel: [0.0; 3],
        alive: true,
    };

    let d_max = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0; 3],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::ParkourGround,
        in_wukong_cloud: false,
        sight_geom: None,
        coll_geom: None,
        los_origin: None,
        weapon: weapon_ok,
        candidates: &[boss],
        allow_idle_reload: false,
        weakpoint_only: true,
    });
    match d_max.action {
        CombatAction::Shoot { target_id: 50, aim_point, .. } => {
            assert!((aim_point[1] - 2.4).abs() < 0.01, "expected 4.0x weakpoint at y=2.4, got {:?}", aim_point);
        }
        other => panic!("expected Shoot on 4.0x weakpoint, got {:?}", other),
    }

    // Wall blocks y >= 1.8 (hides the 4.0x vent), leaves the 2.0x leg visible.
    let high_cover = Geometry::from_tris(box_tris([-3.0, 1.8, 5.8], [3.0, 4.0, 6.2]));
    let d_next_wp = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0; 3],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::ParkourGround,
        in_wukong_cloud: false,
        sight_geom: Some(&high_cover),
        coll_geom: None,
        los_origin: None,
        weapon: weapon_ok,
        candidates: &[boss],
        allow_idle_reload: false,
        weakpoint_only: true,
    });
    match d_next_wp.action {
        CombatAction::Shoot { target_id: 50, aim_point, .. } => {
            assert!((aim_point[1] - 0.6).abs() < 0.01, "expected fallback to visible 2.0x weakpoint at y=0.6, got {:?}", aim_point);
        }
        other => panic!("expected Shoot on 2.0x weakpoint, got {:?}", other),
    }

    // Enemy whose ONLY weakpoint (head at y=2.2) is occluded by high_cover; torso at y=0.95 is visible.
    let head_hidden = CombatCandidate {
        id: 51,
        kind: TargetKind::HostileEnemy { is_objective: false },
        pos: [0.0, 0.0, 12.0],
        head: Some([0.0, 2.2, 12.0]),
        torso: Some([0.0, 0.95, 12.0]),
        weakpoints: [Some(Weakpoint { pos: [0.0, 2.2, 12.0], multiplier: 3.0 }), None, None, None],
        vel: [0.0; 3],
        alive: true,
    };
    let d_strict = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0; 3],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::ParkourGround,
        in_wukong_cloud: false,
        sight_geom: Some(&high_cover),
        coll_geom: None,
        los_origin: None,
        weapon: weapon_ok,
        candidates: &[head_hidden],
        allow_idle_reload: false,
        weakpoint_only: true,
    });
    assert_eq!(d_strict.action, CombatAction::None, "weakpoint_only must never fall back to body");

    let d_normal = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0; 3],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::ParkourGround,
        in_wukong_cloud: false,
        sight_geom: Some(&high_cover),
        coll_geom: None,
        los_origin: None,
        weapon: weapon_ok,
        candidates: &[head_hidden],
        allow_idle_reload: false,
        weakpoint_only: false,
    });
    assert!(matches!(d_normal.action, CombatAction::Shoot { target_id: 51, .. }));
}

#[test]
fn destructible_loot_targets_bypass_weakpoint_only_and_compete_by_distance_with_regular_enemies() {
    let policy = LoadoutPolicy {
        allow_primary: true,
        allow_secondary: false,
        allow_melee: false,
        primary: WeaponSpec {
            fire_mode: FireMode::Auto,
            proj_speed_m_s: 0.0,
            range_m: 45.0,
        },
        ..LoadoutPolicy::default()
    };
    let combat = TasCombat::new(policy);
    let weapon_ok = WeaponState {
        active_slot: WeaponSlot::Primary,
        ammo_in_clip: 20,
        clip_size: 30,
        reserve_ammo: 100,
    };
    let loot_near = CombatCandidate {
        id: 70,
        kind: TargetKind::DestructibleLoot,
        pos: [0.0, 0.0, 5.0],
        head: Some([0.0, 0.4, 5.0]),
        torso: None,
        weakpoints: [None; 4],
        vel: [0.0; 3],
        alive: true,
    };
    let far_enemy = CombatCandidate {
        id: 71,
        kind: TargetKind::HostileEnemy { is_objective: false },
        pos: [0.0, 0.0, 25.0],
        head: Some([0.0, 1.6, 25.0]),
        torso: None,
        weakpoints: [Some(Weakpoint { pos: [0.0, 1.6, 25.0], multiplier: 3.0 }), None, None, None],
        vel: [0.0; 3],
        alive: true,
    };
    let priority_enemy = CombatCandidate {
        id: 72,
        kind: TargetKind::PriorityEnemy { is_objective: false },
        pos: [0.0, 0.0, 20.0],
        head: Some([0.0, 1.6, 20.0]),
        torso: None,
        weakpoints: [Some(Weakpoint { pos: [0.0, 1.6, 20.0], multiplier: 2.0 }), None, None, None],
        vel: [0.0; 3],
        alive: true,
    };

    // Even with `weakpoint_only = true`, a closer `DestructibleLoot` beats a distant trash enemy.
    let d1 = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0; 3],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::ParkourGround,
        in_wukong_cloud: false,
        sight_geom: None,
        coll_geom: None,
        los_origin: None,
        weapon: weapon_ok,
        candidates: &[far_enemy, loot_near],
        allow_idle_reload: false,
        weakpoint_only: true,
    });
    assert!(matches!(
        d1.action,
        CombatAction::Shoot {
            target_id: 70,
            kind: TargetKind::DestructibleLoot,
            aim_point,
            ..
        } if (aim_point[1] - 0.4).abs() < 0.01
    ));

    // PriorityEnemy outranks DestructibleLoot even when further away.
    let d2 = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0; 3],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::ParkourGround,
        in_wukong_cloud: false,
        sight_geom: None,
        coll_geom: None,
        los_origin: None,
        weapon: weapon_ok,
        candidates: &[loot_near, priority_enemy],
        allow_idle_reload: false,
        weakpoint_only: true,
    });
    assert!(matches!(d2.action, CombatAction::Shoot { target_id: 72, .. }));

    // OperatorSling / WukongCloud must not drop Warframe weapons for DestructibleLoot.
    let d3 = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0; 3],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::OperatorSling,
        in_wukong_cloud: false,
        sight_geom: None,
        coll_geom: None,
        los_origin: None,
        weapon: weapon_ok,
        candidates: &[loot_near],
        allow_idle_reload: false,
        weakpoint_only: true,
    });
    assert!(!d3.need_warframe_weapons);
    assert_eq!(d3.action, CombatAction::None);
}

#[test]
fn crawling_enemy_occluded_head_falls_back_to_animated_torso_not_standing_height() {
    let combat = TasCombat::new(LoadoutPolicy::default());
    let weapon_ok = WeaponState {
        active_slot: WeaponSlot::Primary,
        ammo_in_clip: 20,
        clip_size: 30,
        reserve_ammo: 100,
    };
    // Narrow post blocks the crawling head at x=0.8, y=0.22, z=10.0, while torso at x=0.0, y=0.28, z=10.0 is clear.
    let post = Geometry::from_tris(box_tris([0.4, 0.0, 5.8], [1.2, 2.0, 6.2]));
    let crawler = CombatCandidate {
        id: 99,
        kind: TargetKind::HostileEnemy { is_objective: false },
        pos: [0.0, 0.0, 10.0],
        head: Some([0.8, 0.22, 10.0]),
        torso: Some([0.0, 0.28, 10.0]),
        weakpoints: [Some(Weakpoint { pos: [0.8, 0.22, 10.0], multiplier: 2.0 }), None, None, None],
        vel: [0.0; 3],
        alive: true,
    };
    let d = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0; 3],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::ParkourGround,
        in_wukong_cloud: false,
        sight_geom: Some(&post),
        coll_geom: None,
        los_origin: None,
        weapon: weapon_ok,
        candidates: &[crawler],
        allow_idle_reload: false,
        weakpoint_only: false,
    });
    match d.action {
        CombatAction::Shoot { target_id: 99, aim_point, .. } => {
            assert!((aim_point[1] - 0.28).abs() < 0.01, "must aim at animated torso y=0.28, got {:?}", aim_point);
        }
        other => panic!("expected Shoot on crawling torso, got {:?}", other),
    }
}

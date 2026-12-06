use std::f32::consts::{FRAC_PI_2, PI};

use wf_spatial::physx::Geometry;
use wf_autopilot::tas_arbiter::{
    SCAN_5, SCAN_A, SCAN_CTRL, SCAN_D, SCAN_S, SCAN_SHIFT, SCAN_SPACE, SCAN_W, SCAN_X,
};
use wf_autopilot::{
    compute_ground_wasd, matrix_from_yaw_pitch, ArbiterTickInput, CameraOwner, CombatAction,
    CombatCandidate, CombatDirective, CombatEvalInput, FireMode, FlickState, InteractGate,
    KeySequencer, LoadoutPolicy, MoveMode, PxPerRadCalibrator, TargetKind, TasAction, TasCombat,
    TasInputArbiter, WeaponSlot, WeaponSpec, WeaponState,
};

fn base_tick(now_ms: u64, matrix_seq: u64, yaw: f32, pitch: f32) -> ArbiterTickInput {
    ArbiterTickInput {
        now_ms,
        matrix_seq,
        camera_matrix: matrix_from_yaw_pitch(yaw, pitch),
        player_pos: [0.0, 0.0, 0.0],
        grounded: true,
        in_operator: false,
        hp: 300.0,
        action: Some(TasAction::Sprint { dir: [0.0, 1.0] }),
        move_dir: [0.0, 0.0, 1.0],
        next_impulse_in_ms: 120.0,
        combat: CombatDirective::default(),
        interact_gate: InteractGate::None,
    }
}

fn shoot_directive(aim_point: [f32; 3]) -> CombatDirective {
    CombatDirective {
        action: CombatAction::Shoot {
            target_id: 1,
            kind: TargetKind::HostileEnemy { is_objective: false },
            aim_point,
            fire_mode: FireMode::Semi,
        },
        ..CombatDirective::default()
    }
}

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

#[test]
fn live_handshake_prevents_same_frame_flick_cancellation() {
    let mut arb = TasInputArbiter::new();
    // Target is 45° to the right (+X, +Z) at eye height.
    let target = [10.0, 1.45, 10.0];
    let target_yaw = 10.0_f32.atan2(10.0); // +45°

    // Tick 1 (matrix_seq = 1): emit flick +dx toward target, enter AimingTarget.
    let mut inp = base_tick(100, 1, 0.0, 0.0);
    inp.combat = shoot_directive(target);
    let f1 = arb.step(&inp);
    assert!(
        f1.mouse_dx > 0 && f1.mouse_dx <= 35,
        "expected positive S-curve slew dx (<= 75 rad/s^2, no snap whip), got {}",
        f1.mouse_dx
    );
    assert!(!f1.lmb, "must NOT fire before LIVE confirms camera rotation");
    assert_eq!(f1.telemetry.camera_owner, CameraOwner::CombatFreeFrame);
    assert!(matches!(f1.telemetry.flick_state, FlickState::AimingTarget { matrix_seq: 1, .. }));

    // Ticks 2 & 3 (still matrix_seq = 1, same 60 FPS game frame at 250 Hz):
    // Must emit ZERO mouse delta and NOT restore/cancel the flick!
    for t in [104, 108, 112] {
        let mut same_frame = base_tick(t, 1, 0.0, 0.0);
        same_frame.combat = shoot_directive(target);
        let f = arb.step(&same_frame);
        assert_eq!(f.mouse_dx, 0, "same-frame mouse_dx must be 0 to prevent +dx/-dx cancellation");
        assert_eq!(f.mouse_dy, 0);
        assert!(!f.lmb);
        assert!(matches!(f.telemetry.flick_state, FlickState::AimingTarget { matrix_seq: 1, .. }));
    }

    // Tick 4 (matrix_seq = 2): LIVE updates with camera rotated onto target (< 2° err).
    let mut confirmed = base_tick(116, 2, target_yaw, 0.0);
    confirmed.combat = shoot_directive(target);
    let f_fire1 = arb.step(&confirmed);
    assert!(f_fire1.lmb, "must fire once LIVE confirms < 2 deg error");
    assert_eq!(f_fire1.mouse_dx, 0);
    assert!(matches!(f_fire1.telemetry.flick_state, FlickState::Firing { matrix_seq: 2, .. }));

    // Another 250 Hz tick inside the same firing game frame (matrix_seq = 2): still holds LMB, no restore yet.
    let mut still_firing = base_tick(120, 2, target_yaw, 0.0);
    still_firing.combat = shoot_directive(target);
    let f_fire2 = arb.step(&still_firing);
    assert!(f_fire2.lmb);
    assert_eq!(f_fire2.mouse_dx, 0);

    // Tick 5 (matrix_seq = 3): Next game frame -> release LMB, emit restore -dx, enter Restoring.
    let mut restore_tick = base_tick(132, 3, target_yaw, 0.0);
    restore_tick.combat = shoot_directive(target);
    let f_restore = arb.step(&restore_tick);
    assert!(!f_restore.lmb, "must release LMB after 1 game frame of firing");
    assert!(
        f_restore.mouse_dx < 0 && f_restore.mouse_dx >= -35,
        "expected negative S-curve restore dx (<= 75 rad/s^2, no snap whip), got {}",
        f_restore.mouse_dx
    );
    assert!(matches!(f_restore.telemetry.flick_state, FlickState::Restoring { matrix_seq: 3, .. }));

    // Same frame (matrix_seq = 3): must NOT re-emit restore delta.
    let f_restore_wait = arb.step(&base_tick(136, 3, target_yaw, 0.0));
    assert_eq!(f_restore_wait.mouse_dx, 0);

    // Next game frame (matrix_seq = 4): camera back at yaw = 0 -> Idle.
    let f_idle = arb.step(&base_tick(148, 4, 0.0, 0.0));
    assert_eq!(f_idle.telemetry.flick_state, FlickState::Idle);

    // Verify 4-frame S-curve timeout abort when LIVE camera fails to converge onto target.
    let mut arb_to = TasInputArbiter::new();
    let mut t_inp = base_tick(200, 10, 0.0, 0.0);
    t_inp.combat = shoot_directive(target);
    let _ = arb_to.step(&t_inp); // seq 10 -> AimingTarget(frames_waited=0)
    for (seq, ms) in [(11, 216), (12, 232), (13, 248)] {
        t_inp.now_ms = ms;
        t_inp.matrix_seq = seq;
        let f_retry = arb_to.step(&t_inp);
        assert!(!f_retry.lmb);
        assert!(!f_retry.telemetry.flick_timed_out);
    }
    t_inp.now_ms = 264;
    t_inp.matrix_seq = 14; // 4th frame without convergence -> abort!
    let f_abort = arb_to.step(&t_inp);
    assert!(!f_abort.lmb);
    assert!(f_abort.telemetry.flick_timed_out, "must abort S-curve track after 4 game frames without convergence");
    assert!(matches!(f_abort.telemetry.flick_state, FlickState::Restoring { .. }));
}

#[test]
fn combat_flick_suppressed_within_two_frames_of_impulse() {
    let mut arb = TasInputArbiter::new();
    // Establish 16 ms frame_dt_ms -> 2 * frame_dt_ms = 32 ms threshold.
    let _ = arb.step(&base_tick(100, 1, 0.0, 0.0));
    let _ = arb.step(&base_tick(116, 2, 0.0, 0.0));

    let target = [10.0, 1.45, 10.0]; // 45° right (within 120°)

    // next_impulse_in_ms = 20 ms < 32 ms -> MUST suppress combat flick.
    let mut near_impulse = base_tick(120, 2, 0.0, 0.0);
    near_impulse.next_impulse_in_ms = 20.0;
    near_impulse.combat = shoot_directive(target);
    let f_sup = arb.step(&near_impulse);
    assert!(f_sup.telemetry.flick_suppressed_by_impulse);
    assert_eq!(f_sup.telemetry.flick_state, FlickState::Idle);
    assert!(!f_sup.lmb);

    // Target > 120° behind (e.g. 160° away) -> MUST also suppress even with ample free window.
    let mut behind = base_tick(124, 2, 0.0, 0.0);
    behind.next_impulse_in_ms = 200.0;
    behind.combat = shoot_directive([2.0, 1.45, -10.0]);
    let f_behind = arb.step(&behind);
    assert!(f_behind.telemetry.flick_suppressed_by_impulse);
    assert_eq!(f_behind.telemetry.flick_state, FlickState::Idle);

    // Ample free window (80 ms >= 32 ms) and 45° offset -> CombatFreeFrame allowed.
    let mut free = base_tick(128, 2, 0.0, 0.0);
    free.next_impulse_in_ms = 80.0;
    free.combat = shoot_directive(target);
    let f_free = arb.step(&free);
    assert!(!f_free.telemetry.flick_suppressed_by_impulse);
    assert_eq!(f_free.telemetry.camera_owner, CameraOwner::CombatFreeFrame);
    assert!(matches!(f_free.telemetry.flick_state, FlickState::AimingTarget { .. }));

    // Sudden Impulse Frame (BulletJump) preempts in-flight combat flick immediately!
    let mut impulse = base_tick(132, 3, 0.0, 0.0);
    impulse.action = Some(TasAction::BulletJump { yaw: 0.0, pitch: 0.4 });
    impulse.next_impulse_in_ms = 0.0;
    impulse.combat = shoot_directive(target);
    let f_imp = arb.step(&impulse);
    assert_eq!(f_imp.telemetry.camera_owner, CameraOwner::MovementImpulse);
    assert_eq!(f_imp.telemetry.flick_state, FlickState::Idle);
    assert!(!f_imp.lmb);
}

#[test]
fn ground_wasd_rotates_with_sideways_camera() {
    // Desired world movement: straight along +Z ([0, 1]).
    let desired = [0.0, 1.0];

    // Camera looking straight +Z (yaw = 0): W only.
    assert_eq!(compute_ground_wasd(desired, [0.0, 1.0], [1.0, 0.0]), [true, false, false, false]);

    // Camera looking 90° right (+X, right = -Z): A only (strafe left = +Z).
    assert_eq!(compute_ground_wasd(desired, [1.0, 0.0], [0.0, -1.0]), [false, true, false, false]);

    // Camera looking 90° left (-X, right = +Z): D only (strafe right = +Z).
    assert_eq!(compute_ground_wasd(desired, [-1.0, 0.0], [0.0, 1.0]), [false, false, false, true]);

    // Camera looking 180° behind (-Z, right = -X): S only (backpedal = +Z).
    assert_eq!(compute_ground_wasd(desired, [0.0, -1.0], [-1.0, 0.0]), [false, false, true, false]);

    // End-to-end check through TasInputArbiter::step with camera rotated 90° right and 180° behind.
    let mut arb = TasInputArbiter::new();
    let f_right = arb.step(&base_tick(100, 1, FRAC_PI_2, 0.0));
    assert!(f_right.is_down(SCAN_A) && !f_right.is_down(SCAN_W) && !f_right.is_down(SCAN_D));

    let f_back = arb.step(&base_tick(116, 2, PI, 0.0));
    assert!(f_back.is_down(SCAN_S) && !f_back.is_down(SCAN_W));
}

#[test]
fn keyboard_sequencer_enforces_frame_adaptive_phase_overlap() {
    // 1. Verify frame_dt_ms tracking and phase_ms = clamp(1.6 * frame_dt_ms, 18, 42).
    let mut seq = KeySequencer::default();
    // Drive 120 FPS (8 ms cadence) until converged.
    for i in 0..20u64 {
        seq.observe_live_frame(i + 1, 1000 + i * 8);
    }
    assert!((seq.frame_dt_ms - 8.0).abs() < 0.5, "got frame_dt_ms={}", seq.frame_dt_ms);
    assert!((seq.phase_ms() - 18.0).abs() < 0.1, "120 FPS phase_ms must clamp to 18 ms, got {}", seq.phase_ms());

    // Drive 40 FPS (25 ms cadence) until converged.
    for i in 0..25u64 {
        seq.observe_live_frame(100 + i, 2000 + i * 25);
    }
    assert!((seq.frame_dt_ms - 25.0).abs() < 0.5, "got frame_dt_ms={}", seq.frame_dt_ms);
    assert!((seq.phase_ms() - 40.0).abs() < 1.0, "40 FPS phase_ms should be ~40 ms, got {}", seq.phase_ms());

    // 2. Verify BulletJump (Ctrl -> Space) strict overlap at 60 FPS (default frame_dt_ms = 16 -> phase = 26 ms).
    let mut seq60 = KeySequencer::default();
    let p = seq60.phase_ms().round() as u64;
    assert!(p >= 18 && p <= 42);
    seq60.schedule_bullet_jump(1000);

    // Phase 1 [1000 .. 1000 + p): CTRL down, SPACE not yet down.
    let (mut keys, mut rmb) = (Vec::new(), false);
    seq60.sample(1000 + p / 2, &mut keys, &mut rmb);
    assert!(keys.contains(&SCAN_CTRL) && !keys.contains(&SCAN_SPACE));

    // Phase 2 [1000 + p .. 1000 + 2*p): BOTH CTRL and SPACE held together.
    keys.clear();
    seq60.sample(1000 + p + p / 2, &mut keys, &mut rmb);
    assert!(keys.contains(&SCAN_CTRL) && keys.contains(&SCAN_SPACE));

    // After 2*p: both released.
    keys.clear();
    seq60.sample(1000 + 2 * p + 1, &mut keys, &mut rmb);
    assert!(keys.is_empty());

    // 3. Verify GlideRoll (RMB -> Ctrl+Shift) overlap.
    seq60.schedule_glide_roll(2000);
    keys.clear();
    rmb = false;
    seq60.sample(2000 + p / 2, &mut keys, &mut rmb);
    assert!(rmb && !keys.contains(&SCAN_CTRL) && !keys.contains(&SCAN_SHIFT));

    keys.clear();
    rmb = false;
    seq60.sample(2000 + p + p / 2, &mut keys, &mut rmb);
    assert!(rmb && keys.contains(&SCAN_CTRL) && keys.contains(&SCAN_SHIFT));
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

    assert!((cal.px_per_rad_x - true_x).abs() < 25.0, "x failed to converge: {}", cal.px_per_rad_x);
    assert!((cal.px_per_rad_y - true_y).abs() < 25.0, "y failed to converge: {}", cal.px_per_rad_y);

    let before_x = cal.px_per_rad_x;
    let before_y = cal.px_per_rad_y;

    // Inject hostile spikes: wrong sign, 10x teleport spike, NaN, and sub-noise delta.
    assert_eq!(cal.observe_delta(150, -100, -0.2, 0.2), (false, true)); // X wrong sign rejected
    assert_eq!(cal.observe_delta(2000, -2000, 0.1, 0.1), (false, false)); // >2.5x spike rejected
    assert_eq!(cal.observe_delta(100, -100, f32::NAN, 0.001), (false, false)); // NaN / tiny noise rejected

    assert!((cal.px_per_rad_x - before_x).abs() < 1e-3, "spike corrupted px_per_rad_x");
    assert!(cal.px_per_rad_x >= PxPerRadCalibrator::MIN_PX_PER_RAD && cal.px_per_rad_x <= PxPerRadCalibrator::MAX_PX_PER_RAD);
    assert!(cal.px_per_rad_y >= PxPerRadCalibrator::MIN_PX_PER_RAD && cal.px_per_rad_y <= PxPerRadCalibrator::MAX_PX_PER_RAD);
    assert!((cal.px_per_rad_y - before_y).abs() < 25.0);
}

#[test]
fn combat_priority_and_non_weapon_mode_suppression() {
    let policy = LoadoutPolicy {
        primary: WeaponSpec { fire_mode: FireMode::Auto, proj_speed_m_s: 50.0, range_m: 45.0 },
        ..LoadoutPolicy::default()
    };
    let combat = TasCombat::new(policy);

    // Solid Sight Geometry wall at z = 6.0 blocking x = -5..-1 (hides enemy #10 behind wall).
    let sight = Geometry::from_tris(box_tris([-5.0, 0.0, 5.8], [-1.0, 4.0, 6.2]));

    let grate = CombatCandidate {
        id: 1,
        kind: TargetKind::DestructibleGrate,
        pos: [0.0, 1.5, 10.0],
        head: None,
        vel: [0.0; 3],
        alive: true,
    };
    let capture = CombatCandidate {
        id: 2,
        kind: TargetKind::CaptureTarget,
        pos: [3.0, 0.0, 12.0],
        head: Some([3.0, 1.6, 12.0]),
        vel: [0.0; 3],
        alive: true,
    };
    let hidden_enemy = CombatCandidate {
        id: 10,
        kind: TargetKind::HostileEnemy { is_objective: true },
        pos: [-3.0, 0.0, 9.0],
        head: Some([-3.0, 1.6, 9.0]),
        vel: [0.0; 3],
        alive: true,
    };
    let moving_enemy = CombatCandidate {
        id: 3,
        kind: TargetKind::HostileEnemy { is_objective: false },
        pos: [4.0, 0.0, 20.0],
        head: Some([4.0, 1.6, 20.0]),
        vel: [10.0, 0.0, 0.0],
        alive: true,
    };
    let weapon_ok = WeaponState { active_slot: WeaponSlot::Primary, ammo_in_clip: 20, clip_size: 30, reserve_ammo: 100 };

    // 1. Grate blocking next 15 m beats CaptureTarget and HostileEnemy.
    let d1 = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0, 0.0, 15.0],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::ParkourAir,
        in_wukong_cloud: false,
        sight_geom: Some(&sight),
        coll_geom: None,
        weapon: weapon_ok,
        candidates: &[moving_enemy, capture, grate],
        allow_idle_reload: false,
    });
    assert!(matches!(d1.action, CombatAction::Shoot { target_id: 1, kind: TargetKind::DestructibleGrate, .. }));

    // 2. Without grate, CaptureTarget beats HostileEnemy.
    let d2 = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0, 0.0, 10.0],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::ParkourAir,
        in_wukong_cloud: false,
        sight_geom: Some(&sight),
        coll_geom: None,
        weapon: weapon_ok,
        candidates: &[moving_enemy, capture],
        allow_idle_reload: false,
    });
    assert!(matches!(d2.action, CombatAction::Shoot { target_id: 2, kind: TargetKind::CaptureTarget, .. }));

    // 3. Sight LOS skips hidden objective enemy #10 and leads moving enemy #3's head by vel * dist / proj_speed.
    let d3 = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0; 3],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::ParkourGround,
        in_wukong_cloud: false,
        sight_geom: Some(&sight),
        coll_geom: None,
        weapon: weapon_ok,
        candidates: &[hidden_enemy, moving_enemy],
        allow_idle_reload: false,
    });
    match d3.action {
        CombatAction::Shoot { target_id: 3, aim_point, .. } => {
            assert!(aim_point[0] > 7.5 && aim_point[0] < 8.5, "expected velocity lead on X (~8.08), got {}", aim_point[0]);
            assert!((aim_point[1] - 1.6).abs() < 0.05, "must prefer head Y=1.6");
        }
        other => panic!("expected Shoot on visible moving enemy #3, got {:?}", other),
    }

    // 4. Non-weapon mode (OperatorSling / WukongCloud): ignore trash mob, drop to Warframe ONLY for objective/capture/grate.
    let d_op_trash = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0, 0.0, 20.0],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::OperatorSling,
        in_wukong_cloud: false,
        sight_geom: Some(&sight),
        coll_geom: None,
        weapon: weapon_ok,
        candidates: &[moving_enemy],
        allow_idle_reload: false,
    });
    assert_eq!(d_op_trash.action, CombatAction::None);
    assert!(!d_op_trash.need_warframe_weapons, "Operator must ignore non-objective trash mobs");

    let d_cloud_cap = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0, 0.0, 25.0],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::Flight3D,
        in_wukong_cloud: true,
        sight_geom: Some(&sight),
        coll_geom: None,
        weapon: weapon_ok,
        candidates: &[moving_enemy, capture],
        allow_idle_reload: false,
    });
    assert_eq!(d_cloud_cap.action, CombatAction::None);
    assert!(d_cloud_cap.need_warframe_weapons, "WukongCloud must drop to Warframe for CaptureTarget");

    // 5. Default policy forbids melee and requests [F] swap when ranged is empty or melee is held;
    //    explicitly enabling allow_melee allows close-range Melee [E].
    assert!(!LoadoutPolicy::default().allow_melee, "melee must be disabled by default");
    let close_enemy = CombatCandidate { pos: [0.0, 0.0, 1.8], head: Some([0.0, 1.5, 1.8]), ..moving_enemy };
    let d_no_melee = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0; 3],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::ParkourGround,
        in_wukong_cloud: false,
        sight_geom: None,
        coll_geom: None,
        weapon: WeaponState { active_slot: WeaponSlot::Primary, ammo_in_clip: 0, clip_size: 30, reserve_ammo: 0 },
        candidates: &[close_enemy],
        allow_idle_reload: false,
    });
    assert_eq!(d_no_melee.action, CombatAction::None, "default policy must not melee");
    assert!(d_no_melee.request_weapon_swap);

    let d_held_melee = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0; 3],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::ParkourGround,
        in_wukong_cloud: false,
        sight_geom: None,
        coll_geom: None,
        weapon: WeaponState { active_slot: WeaponSlot::Melee, ammo_in_clip: 0, clip_size: 0, reserve_ammo: 0 },
        candidates: &[close_enemy],
        allow_idle_reload: false,
    });
    assert_eq!(d_held_melee.action, CombatAction::None);
    assert!(d_held_melee.request_weapon_swap, "must swap [F] off forbidden melee slot");

    let melee_combat = TasCombat::new(LoadoutPolicy { allow_melee: true, ..policy });
    let d_melee = melee_combat.evaluate(&CombatEvalInput {
        player_pos: [0.0; 3],
        player_vel: [0.0; 3],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::ParkourGround,
        in_wukong_cloud: false,
        sight_geom: None,
        coll_geom: None,
        weapon: WeaponState { active_slot: WeaponSlot::Primary, ammo_in_clip: 0, clip_size: 30, reserve_ammo: 0 },
        candidates: &[close_enemy],
        allow_idle_reload: false,
    });
    assert!(matches!(d_melee.action, CombatAction::Melee { target_id: 3, .. }));
    assert!(d_melee.request_weapon_swap);
}

#[test]
fn arbiter_gates_mouse_once_per_live_frame_and_stabilizes_camera() {
    let mut arb = TasInputArbiter::new();

    // 1. Movement idle at 250 Hz (4 ms ticks) with unchanged matrix_seq = 1:
    //    Only the first tick may emit a damped mouse delta; subsequent same-frame ticks MUST emit 0.
    let mut inp = base_tick(100, 1, 0.0, 0.0);
    inp.move_dir = [1.0, -2.0, 0.0]; // 90 deg right + steep downward fall vector
    let f1 = arb.step(&inp);
    assert!(f1.mouse_dx > 0 && f1.mouse_dx <= 110, "idle yaw step must be damped & bounded, got {}", f1.mouse_dx);
    // Steep downward vector must be clamped to calm horizontal pitch (not -89 deg floor slam).
    assert!(f1.mouse_dy.abs() <= 70, "idle pitch must be clamped horizontally, got {}", f1.mouse_dy);
    for t in [104, 108, 112, 116] {
        inp.now_ms = t;
        let f = arb.step(&inp);
        assert_eq!(f.mouse_dx, 0, "same-frame idle mouse_dx must be 0 at t={t}");
        assert_eq!(f.mouse_dy, 0, "same-frame idle mouse_dy must be 0 at t={t}");
    }

    // 2. MovementImpulse (BulletJump) also gates mouse once per LIVE matrix_seq.
    let mut imp = base_tick(120, 2, 0.0, 0.0);
    imp.action = Some(TasAction::BulletJump { yaw: FRAC_PI_2, pitch: 0.35 });
    imp.next_impulse_in_ms = 0.0;
    let fi1 = arb.step(&imp);
    assert!(fi1.mouse_dx > 0 && fi1.mouse_dx <= 220, "impulse yaw step must be damped, got {}", fi1.mouse_dx);
    for t in [124, 128, 132] {
        imp.now_ms = t;
        let fi = arb.step(&imp);
        assert_eq!(fi.mouse_dx, 0, "same-frame impulse mouse_dx must be 0 at t={t}");
        assert_eq!(fi.mouse_dy, 0, "same-frame impulse mouse_dy must be 0 at t={t}");
    }

    // 3. KeySequencer independent tags: concurrent reload/swap tap must not clobber BulletJump combo.
    let mut seq = KeySequencer::default();
    seq.schedule_bullet_jump(1000);
    seq.schedule_tap(wf_autopilot::tas_arbiter::SCAN_R, 16, 1004, None);
    assert!(seq.is_combo_active(1, 1008), "BulletJump tag must stay active after reload tap");
    assert!(seq.is_combo_active(16, 1008), "reload tag must also stay active");
}

#[test]
fn revive_and_capture_interact_gates() {
    let mut arb = TasInputArbiter::new();

    // 1. Downed revive (`hp <= 0`): holds [X] continuously for 2200 ms, suppresses WASD and LMB.
    let mut dead = base_tick(1000, 1, 0.0, 0.0);
    dead.hp = 0.0;
    dead.combat = shoot_directive([0.0, 1.45, 5.0]);
    let f_start = arb.step(&dead);
    assert_eq!(f_start.telemetry.interact_gate, InteractGate::ReviveDowned);
    assert!(f_start.is_down(SCAN_X));
    assert!(!f_start.is_down(SCAN_W) && !f_start.lmb);

    // Mid-hold at +1500 ms: still holding [X].
    dead.now_ms = 2500;
    dead.matrix_seq = 50;
    let f_mid = arb.step(&dead);
    assert!(f_mid.is_down(SCAN_X));

    // Recovered (`hp > 0`) after 2200 ms elapsed: [X] released, normal movement resumes.
    let mut alive = base_tick(3250, 90, 0.0, 0.0);
    alive.hp = 300.0;
    let f_alive = arb.step(&alive);
    assert!(!f_alive.is_down(SCAN_X));
    assert!(f_alive.is_down(SCAN_W));

    // 2. Capture [X] interact: while in Operator (when enabled), first presses [5] (NOT [X]); once grounded Warframe, taps [X] with zero WASD.
    let mut arb_cap = TasInputArbiter::new();
    arb_cap.set_allow_operator(true);
    let mut cap_op = base_tick(5000, 1, 0.0, 0.0);
    cap_op.in_operator = true;
    cap_op.grounded = true;
    cap_op.interact_gate = InteractGate::CaptureTarget;
    let f_op = arb_cap.step(&cap_op);
    assert!(f_op.is_down(SCAN_5), "must exit Operator via [5] before Capture [X]");
    assert!(!f_op.is_down(SCAN_X));
    assert!(!f_op.is_down(SCAN_W));

    let mut cap_wf = base_tick(5100, 5, 0.0, 0.0);
    cap_wf.in_operator = false;
    cap_wf.grounded = true;
    cap_wf.interact_gate = InteractGate::CaptureTarget;
    let f_wf = arb_cap.step(&cap_wf);
    assert!(f_wf.is_down(SCAN_X), "must tap [X] once grounded in Warframe");
    assert!(!f_wf.is_down(SCAN_W));
}

#[test]
fn void_sling_holds_pure_w_never_stale_sideways_or_backward_wasd() {
    let mut arb = TasInputArbiter::new();
    // Camera faces +Z (yaw = 0.0) and VoidSling aims +Z (yaw = 0.0), while stale `move_dir`
    // points backwards (-Z) or sideways (-X). Directional VoidSling must NEVER hold S/A/D.
    let mut t1 = base_tick(1000, 1, 0.0, 0.0);
    t1.in_operator = true;
    t1.grounded = false;
    t1.move_dir = [0.0, 0.0, -1.0];
    t1.action = Some(TasAction::VoidSling { yaw: 0.0, pitch: 0.0, charge_s: 0.25 });
    let f1 = arb.step(&t1);
    assert!(f1.is_down(SCAN_SPACE), "aligned VoidSling must schedule Space charge");
    assert!(f1.is_down(SCAN_W), "VoidSling must hold W forward");
    assert!(
        !f1.is_down(SCAN_S) && !f1.is_down(SCAN_A) && !f1.is_down(SCAN_D),
        "VoidSling must never hold S/A/D from stale move_dir; got {:?}",
        f1.keys_down
    );

    // Next tick mid-charge: even if MPC briefly emits Sprint sideways, active VoidSling combo
    // (TAG 8) keeps pure W so Space release launches straight along the crosshair.
    let mut t2 = base_tick(1050, 2, 0.0, 0.0);
    t2.in_operator = true;
    t2.grounded = false;
    t2.move_dir = [-1.0, 0.0, 0.0];
    t2.action = Some(TasAction::Sprint { dir: [-1.0, 0.0] });
    let f2 = arb.step(&t2);
    assert!(f2.is_down(SCAN_W));
    assert!(
        !f2.is_down(SCAN_A) && !f2.is_down(SCAN_S) && !f2.is_down(SCAN_D),
        "active VoidSling combo must hold pure W; got {:?}",
        f2.keys_down
    );
}

#[test]
fn exterminate_objective_npc_uses_sustained_360_priority_tracking_and_fires() {
    // Repro: during Capture -> Exterminate conversion (`Зачистка`), objective `LotusNpcAvatar`
    // enemies behind or beside the player (e.g. 120 deg off camera) previously fell into the
    // 1-frame flick path (`MAX_COMBAT_FLICK_RAD` rejection + 200 FPS flick timeout) and never
    // got shot! With `HostileEnemy { is_objective: true }` in `is_priority_shoot`, the arbiter
    // smoothly slews 120 deg onto the NPC and fires LMB.
    let mut arb = TasInputArbiter::new();
    let mut cam_yaw = 0.0f32; // facing +Z
    let mut cam_pitch = 0.0f32;
    let target = [6.9, 1.3, -4.0]; // ~8 m away, ~120 deg right/behind camera
    let px_per_rad = 420.0f32;
    let mut fired = false;

    for i in 0..80u64 {
        let now_ms = 1000 + i * 16;
        let mut t = base_tick(now_ms, i + 1, cam_yaw, cam_pitch);
        t.action = Some(TasAction::BulletJump { yaw: 0.0, pitch: 0.05 });
        t.combat = CombatDirective {
            action: CombatAction::Shoot {
                target_id: 42,
                kind: TargetKind::HostileEnemy { is_objective: true },
                aim_point: target,
                fire_mode: FireMode::Auto,
            },
            ..Default::default()
        };
        let f = arb.step(&t);
        cam_yaw += f.mouse_dx as f32 / px_per_rad;
        cam_pitch = (cam_pitch - f.mouse_dy as f32 / px_per_rad).clamp(-1.45, 1.45);
        if f.lmb {
            fired = true;
            break;
        }
    }
    assert!(
        fired,
        "Exterminate objective NPC 120 deg off camera must be tracked smoothly and fired upon!"
    );
}

#[test]
fn combat_does_not_shoot_through_balcony_fence_in_coll_geom() {
    // Repro from live Ukko replay tas_1796592268736 (t=19.07..22.35s):
    // Player stands on a balcony at y=5.1 shooting down at CaptureTarget at y=1.8, z=20.
    // A railing at z=4.8..5.2, y=4.8..5.50 in Static World Collision (`coll_geom`) sits below
    // eye LOS (y=5.54..5.70 at z=5) but blocks the weapon muzzle ray (y=5.20..5.36 at z=5).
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
        vel: [0.0; 3],
        alive: true,
    };

    // 1. Eye ray clears the railing, muzzle ray hits coll_geom -> must NOT shoot into fence.
    let d_railing = combat.evaluate(&CombatEvalInput {
        player_pos: [0.0, 5.1, 0.0],
        player_vel: [0.0; 3],
        move_dir: [0.0, 0.0, 1.0],
        mode: MoveMode::ParkourGround,
        in_wukong_cloud: false,
        sight_geom: None,
        coll_geom: Some(&railing_coll),
        weapon: weapon_ok,
        candidates: &[capture],
        allow_idle_reload: false,
    });
    assert_eq!(
        d_railing.action,
        CombatAction::None,
        "must not shoot CaptureTarget when balcony railing in coll_geom blocks muzzle ray"
    );

    // 2. DestructibleGrate whose own collider lives in coll_geom must still be shot.
    let grate_coll = Geometry::from_tris(box_tris([-1.0, 0.5, 9.8], [1.0, 2.5, 10.2]));
    let grate = CombatCandidate {
        id: 88,
        kind: TargetKind::DestructibleGrate,
        pos: [0.0, 1.5, 10.0],
        head: None,
        vel: [0.0; 3],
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
        weapon: weapon_ok,
        candidates: &[grate],
        allow_idle_reload: false,
    });
    assert!(
        matches!(d_grate.action, CombatAction::Shoot { target_id: 88, kind: TargetKind::DestructibleGrate, .. }),
        "DestructibleGrate must still be shot even when its own collider is in coll_geom"
    );
}



use std::f32::consts::{FRAC_PI_2, FRAC_PI_6, PI};

use wf_autopilot::arbiter_scurve::{
    DirectionalImpulse, PreAlignGate, PreAlignState, SCurveCameraArbiter, SCurveConfig,
    TransitionGate, TransitionKind, TransitionStatus, HARD_MAX_ACCEL_RAD_S2,
};
use wf_autopilot::tas_arbiter::{
    SCAN_5, SCAN_A, SCAN_CTRL, SCAN_D, SCAN_S, SCAN_SHIFT, SCAN_SPACE, SCAN_W, SCAN_X,
};
use wf_autopilot::{
    matrix_from_yaw_pitch, ArbiterTickInput, CombatDirective, InteractGate, TasAction,
    TasInputArbiter,
};
use wf_proto::{CursorMode, FastPose};

fn pose_from_angles(yaw: f32, pitch: f32, in_operator: bool) -> FastPose {
    FastPose {
        seq: 1,
        timestamp_ms: 0,
        camera_matrix: matrix_from_yaw_pitch(yaw, pitch),
        in_operator,
        ..FastPose::default()
    }
}

#[test]
fn step_180_deg_turn_never_exceeds_75_rad_s2_and_converges() {
    let dt = 0.004_f32; // 250 Hz
    let steps = 150_usize; // 0.600 s
    let cases = [
        (30.0_f32.to_radians(), 0.0_f32),
        (0.0_f32, 30.0_f32.to_radians()),
        (90.0_f32.to_radians(), -20.0_f32.to_radians()),
        (PI, 0.0_f32),
        (-PI, 25.0_f32.to_radians()),
    ];

    for (target_yaw, target_pitch) in cases {
        let mut arb = SCurveCameraArbiter::new(SCurveConfig::default());
        let mut yaw = 0.0_f32;
        let mut pitch = 0.0_f32;
        let mut prev_wy = 0.0_f32;
        let mut prev_wp = 0.0_f32;
        let mut sum_dx: i32 = 0;
        let mut sum_dy: i32 = 0;
        let mut max_measured_accel = 0.0_f32;

        for tick in 0..steps {
            let err_yaw = target_yaw - yaw;
            let err_pitch = target_pitch - pitch;
            let out = arb.step_error(err_yaw, err_pitch, dt);

            let ay = (out.omega_yaw - prev_wy).abs() / dt;
            let ap = (out.omega_pitch - prev_wp).abs() / dt;
            let a2d = (out.omega_yaw - prev_wy).hypot(out.omega_pitch - prev_wp) / dt;
            max_measured_accel = max_measured_accel.max(a2d);

            assert!(
                ay <= HARD_MAX_ACCEL_RAD_S2 + 1e-4
                    && ap <= HARD_MAX_ACCEL_RAD_S2 + 1e-4
                    && a2d <= HARD_MAX_ACCEL_RAD_S2 + 1e-4,
                "tick {tick} case ({target_yaw:.3}, {target_pitch:.3}) exceeded 75 rad/s^2: ay={ay:.3}, ap={ap:.3}, a2d={a2d:.3}"
            );
            if tick == 0 {
                // Jerk-limited S-curve start must ramp acceleration smoothly, never bang-bang 72 rad/s^2 on tick 0.
                assert!(
                    a2d < 30.0,
                    "tick 0 must be jerk-limited (< 30 rad/s^2), got {a2d:.3}"
                );
            }

            yaw += out.dyaw_rad;
            pitch += out.dpitch_rad;
            prev_wy = out.omega_yaw;
            prev_wp = out.omega_pitch;
            sum_dx += out.mouse_dx;
            sum_dy += out.mouse_dy;

            // Zero-overshoot guard: must never cross past target by > 0.005 rad.
            if target_yaw.abs() > 0.01 {
                assert!(
                    (yaw - target_yaw) * target_yaw.signum() <= 0.005,
                    "yaw overshot target {target_yaw:.4} at tick {tick}: yaw={yaw:.4}"
                );
            }
            if target_pitch.abs() > 0.01 {
                assert!(
                    (pitch - target_pitch) * target_pitch.signum() <= 0.005,
                    "pitch overshot target {target_pitch:.4} at tick {tick}: pitch={pitch:.4}"
                );
            }
        }

        let final_err = (target_yaw - yaw).hypot(target_pitch - pitch);
        assert!(
            final_err < 0.01,
            "case ({target_yaw:.3}, {target_pitch:.3}) failed to converge in 0.6 s: err={final_err:.5} rad"
        );
        assert!(max_measured_accel > 20.0 && max_measured_accel <= HARD_MAX_ACCEL_RAD_S2 + 1e-4);

        // Sub-pixel fractional remainder accumulator must have zero drift over 150 ticks.
        let expected_dx = (yaw * arb.config().px_per_rad_x).round() as i32;
        let expected_dy = (-pitch * arb.config().px_per_rad_y).round() as i32;
        assert!(
            (sum_dx - expected_dx).abs() <= 1,
            "sub-pixel X drift: sum_dx={sum_dx}, expected={expected_dx}"
        );
        assert!(
            (sum_dy - expected_dy).abs() <= 1,
            "sub-pixel Y drift: sum_dy={sum_dy}, expected={expected_dy}"
        );
    }

    // Noisy moving target + sudden mid-flight reversal + variable dt (3..6 ms):
    let mut arb_moving = SCurveCameraArbiter::new(SCurveConfig::default());
    let mut yaw = 0.0_f32;
    let mut pitch = 0.0_f32;
    let mut prev_wy = 0.0_f32;
    let mut prev_wp = 0.0_f32;
    let mut t_s = 0.0_f32;
    let mut rng_state = 0x9E37_79B9_u32;

    for tick in 0..220_usize {
        let var_dt = if tick % 3 == 0 {
            0.003
        } else if tick % 3 == 1 {
            0.004
        } else {
            0.005
        };
        t_s += var_dt;
        rng_state = rng_state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = ((rng_state >> 16) as f32 / 32768.0 - 1.0) * 0.035;
        let (tgt_yaw, tgt_pitch) = if tick < 120 {
            (
                (2.4 * t_s).min(1.8) + noise,
                0.35 * (6.0 * t_s).sin() - 0.5 * noise,
            )
        } else {
            // Sudden reversal + settle with zero noise at end (tick >= 160) so we verify convergence too.
            let n = if tick < 160 { noise } else { 0.0 };
            (-0.6 + n, 0.20)
        };

        let out = arb_moving.step_error(tgt_yaw - yaw, tgt_pitch - pitch, var_dt);
        let a2d = (out.omega_yaw - prev_wy).hypot(out.omega_pitch - prev_wp) / var_dt;
        assert!(
            a2d <= HARD_MAX_ACCEL_RAD_S2 + 1e-4,
            "moving noisy target exceeded 75 rad/s^2 at tick {tick}: a2d={a2d:.3}"
        );
        yaw += out.dyaw_rad;
        pitch += out.dpitch_rad;
        prev_wy = out.omega_yaw;
        prev_wp = out.omega_pitch;
    }
    let moving_final_err = (-0.6 - yaw).hypot(0.20 - pitch);
    assert!(
        moving_final_err < 0.01,
        "moving target failed to settle after reversal: err={moving_final_err:.5}"
    );
}

#[test]
fn pre_align_gate_blocks_bullet_jump_until_camera_within_cone() {
    let mut gate = PreAlignGate::default();
    assert!(gate.cone_rad() <= 0.175, "default pre-align cone must be <= 0.175 rad (10 deg)");

    let mut arb = SCurveCameraArbiter::default();
    let mut yaw = 0.0_f32;
    let mut pitch = 0.0_f32;
    let target_yaw = FRAC_PI_2; // 90 deg right
    let target_pitch = FRAC_PI_6; // +30 deg up
    let bj = DirectionalImpulse::bullet_jump(target_yaw, target_pitch);

    let mut blocked_ticks = 0_usize;
    let mut aligned_at_tick = None;
    for tick in 0..120_usize {
        let pose = pose_from_angles(yaw, pitch, false);
        let dec = gate.evaluate(Some(bj), &pose);
        if dec.angular_error_rad > gate.cone_rad() {
            assert_eq!(dec.state, PreAlignState::PreAligning);
            assert!(!dec.allow_fire, "must block jump pulse while error={} > cone", dec.angular_error_rad);
            assert!(dec.hold_crouch, "BulletJump pre-align must hold crouch ready");
            blocked_ticks += 1;
        } else {
            assert_eq!(dec.state, PreAlignState::Aligned);
            assert!(dec.allow_fire, "must release immediately once within cone");
            aligned_at_tick = Some(tick);
            break;
        }
        let out = arb.step_toward_dir(&pose, bj.direction(), 0.004);
        yaw += out.dyaw_rad;
        pitch += out.dpitch_rad;
    }

    assert!(blocked_ticks > 20, "expected multi-tick pre-align block for 90 deg turn, got {blocked_ticks}");
    assert!(aligned_at_tick.is_some(), "camera failed to enter pre-align cone");

    // Immediate release when already aligned on tick 0:
    let aligned_pose = pose_from_angles(target_yaw, target_pitch, false);
    let immediate = gate.evaluate(Some(bj), &aligned_pose);
    assert_eq!(immediate.state, PreAlignState::Aligned);
    assert!(immediate.allow_fire);

    // VoidSling holds charge while unaligned; Wormhole & Blink suppress cast without crouch/charge:
    let unaligned_pose = pose_from_angles(0.0, 0.0, true);
    let sling_dec = gate.evaluate(Some(DirectionalImpulse::void_sling(1.0, 0.2)), &unaligned_pose);
    assert!(!sling_dec.allow_fire && sling_dec.hold_charge && !sling_dec.hold_crouch);

    let wormhole_dec = gate.evaluate(Some(DirectionalImpulse::wormhole([1.0, 0.0, 0.0])), &unaligned_pose);
    assert!(!wormhole_dec.allow_fire && !wormhole_dec.hold_crouch && !wormhole_dec.hold_charge);

    let blink_dec = gate.evaluate(Some(DirectionalImpulse::blink([-1.0, 0.0, 0.0])), &unaligned_pose);
    assert!(!blink_dec.allow_fire && !blink_dec.hold_crouch && !blink_dec.hold_charge);

    // End-to-end check via TasInputArbiter:
    // - Far off cone (90 deg): blocks SPACE without killing Sprint momentum via premature crouch.
    // - Near cone (<= 20 deg): holds preparatory CTRL without SPACE until aligned.
    let mut tas_arb = TasInputArbiter::new();
    let mut inp = ArbiterTickInput {
        now_ms: 100,
        matrix_seq: 1,
        camera_matrix: matrix_from_yaw_pitch(0.0, 0.0),
        player_pos: [0.0, 0.0, 0.0],
        grounded: true,
        in_operator: false,
        hp: 300.0,
        action: Some(TasAction::BulletJump { yaw: FRAC_PI_2, pitch: 0.35 }),
        move_dir: [1.0, 0.0, 0.0],
        next_impulse_in_ms: 0.0,
        combat: CombatDirective::default(),
        interact_gate: InteractGate::None,
    };
    for i in 0..5_u64 {
        inp.now_ms = 100 + i * 16;
        inp.matrix_seq = 1 + i;
        let f = tas_arb.step(&inp);
        assert!(!f.is_down(SCAN_SPACE), "TasInputArbiter must NOT fire SPACE while 90 deg off cone");
    }
    inp.camera_matrix = matrix_from_yaw_pitch(FRAC_PI_2 - 0.28, 0.33);
    for i in 0..3_u64 {
        inp.now_ms = 200 + i * 16;
        inp.matrix_seq = 10 + i;
        let f = tas_arb.step(&inp);
        assert!(f.is_down(SCAN_CTRL), "TasInputArbiter must hold preparatory CTRL just outside launch cone");
        assert!(!f.is_down(SCAN_SPACE), "TasInputArbiter must NOT fire SPACE outside pre-align cone");
    }
    // Once LIVE camera enters within <= 10 deg of launch vector, BulletJump schedules CTRL -> SPACE.
    inp.camera_matrix = matrix_from_yaw_pitch(FRAC_PI_2 - 0.05, 0.33);
    inp.now_ms = 300;
    inp.matrix_seq = 20;
    let _ = tas_arb.step(&inp);
    inp.now_ms = 335;
    inp.matrix_seq = 22;
    let f_jump = tas_arb.step(&inp);
    assert!(f_jump.is_down(SCAN_SPACE), "BulletJump must fire SPACE after entering pre-align cone");
}

#[test]
fn transference_gate_confirms_via_fast_pose_without_double_toggle() {
    let mut gate = TransitionGate::default();
    let req = Some(TransitionKind::Transference { target_in_operator: true });
    let mut pose = pose_from_angles(0.0, 0.0, false);

    // Simulate 480 ms host lag spike at 250 Hz (4 ms ticks) before `pose.in_operator` flips to `true`.
    let mut rising_edges = 0_u32;
    let mut prev_5_down = false;

    for tick in 0..180_u64 {
        let now_ms = tick * 4;
        if now_ms >= 480 {
            pose.in_operator = true;
        }
        pose.seq = tick + 1;
        pose.timestamp_ms = now_ms;

        let out = gate.step(req, &pose, false, now_ms);
        let down = out.key_down == Some(SCAN_5);
        if down && !prev_5_down {
            rising_edges += 1;
        }
        prev_5_down = down;

        if now_ms >= 480 {
            assert_eq!(out.status, TransitionStatus::Confirmed);
            assert_eq!(out.key_down, None, "must never press [5] after FastPose confirms Operator");
            assert_eq!(out.attempts, 1);
        }
    }
    assert_eq!(
        rising_edges, 1,
        "lag spike of 480 ms must emit exactly ONE [5] tap (zero double-toggle), got {rising_edges}"
    );

    // Bounded retry & timeout when input is genuinely dropped (pose never changes):
    let mut retry_gate = TransitionGate::new(50, 300, 3);
    let stuck_pose = pose_from_angles(0.0, 0.0, false);
    let mut retry_edges = 0_u32;
    let mut prev_down = false;
    let mut final_status = TransitionStatus::Idle;
    for tick in 0..300_u64 {
        let now_ms = tick * 4; // 0 .. 1200 ms
        let out = retry_gate.step(req, &stuck_pose, false, now_ms);
        let down = out.key_down == Some(SCAN_5);
        if down && !prev_down {
            retry_edges += 1;
        }
        prev_down = down;
        final_status = out.status;
    }
    assert_eq!(retry_edges, 3, "expected bounded 3 attempts before timeout, got {retry_edges}");
    assert_eq!(final_status, TransitionStatus::TimedOut);

    // Context [X] interaction gate confirms cleanly via external confirmation flag:
    let mut x_gate = TransitionGate::default();
    let x_req = Some(TransitionKind::Interact { scan_code: SCAN_X });
    let o1 = x_gate.step(x_req, &stuck_pose, false, 1000);
    assert_eq!(o1.key_down, Some(SCAN_X));
    assert_eq!(o1.status, TransitionStatus::PressingKey);
    let o2 = x_gate.step(x_req, &stuck_pose, true, 1120);
    assert_eq!(o2.status, TransitionStatus::Confirmed);
    assert_eq!(o2.key_down, None);
}

#[test]
fn ui_cursor_to_3d_camera_handoff_resets_velocity_with_zero_whip() {
    let dt = 0.004_f32;
    let mut arb = SCurveCameraArbiter::default();

    // 1. Build strong 3D angular momentum + fractional pixel remainder in Relative3DCamera.
    for _ in 0..38 {
        let _ = arb.step_cursor_mode(CursorMode::Relative3DCamera, 1.3, -0.45, dt);
    }
    let (wy_before, wp_before) = arb.omega();
    assert!(wy_before > 7.0 && wp_before < -2.0, "expected high 3D velocity before modal, got ({wy_before}, {wp_before})");

    // 2. Enter AbsoluteUiCursor: 3D relative deltas drop to 0 immediately; 2D cursor glides smoothly
    //    to (0.82, 0.28) and fires a SINGLE-SHOT left click once on target.
    let ui_target = CursorMode::AbsoluteUiCursor {
        norm_x: 0.82,
        norm_y: 0.28,
        click_left: true,
        click_right: false,
    };
    let mut left_clicks = 0_u32;
    let mut last_ui_pos = [0.5_f32, 0.5_f32];
    for _ in 0..100 {
        let step = arb.step_cursor_mode(ui_target, 1.3, -0.45, dt);
        assert_eq!(step.camera.mouse_dx, 0, "must emit zero 3D mouse_dx in AbsoluteUiCursor");
        assert_eq!(step.camera.mouse_dy, 0, "must emit zero 3D mouse_dy in AbsoluteUiCursor");
        assert_eq!(step.camera.omega_mag, 0.0);
        let pos = step.ui_norm_pos.expect("ui_norm_pos must be Some in AbsoluteUiCursor");
        assert!(
            (0.0..=1.0).contains(&pos[0]) && (0.0..=1.0).contains(&pos[1]),
            "UI cursor left [0..1]^2: {pos:?}"
        );
        if step.ui_click_left {
            left_clicks += 1;
            let dist = (pos[0] - 0.82).hypot(pos[1] - 0.28);
            assert!(dist <= 0.02, "clicked before reaching UI target: pos={pos:?}");
        }
        assert!(!step.ui_click_right);
        last_ui_pos = pos;
    }
    assert_eq!(left_clicks, 1, "AbsoluteUiCursor must emit single-shot left click, got {left_clicks}");
    assert!((last_ui_pos[0] - 0.82).hypot(last_ui_pos[1] - 0.28) < 0.005);

    // 3. Handoff back to Relative3DCamera with zero 3D error: ZERO residual velocity/accel/remainder whip!
    let back_zero = arb.step_cursor_mode(CursorMode::Relative3DCamera, 0.0, 0.0, dt);
    assert_eq!(back_zero.camera.omega_yaw, 0.0);
    assert_eq!(back_zero.camera.omega_pitch, 0.0);
    assert_eq!(back_zero.camera.alpha_yaw, 0.0);
    assert_eq!(back_zero.camera.alpha_pitch, 0.0);
    assert_eq!(back_zero.camera.mouse_dx, 0);
    assert_eq!(back_zero.camera.mouse_dy, 0);
    assert_eq!(arb.remainders(), (0.0, 0.0));
    assert_eq!(back_zero.ui_norm_pos, None);

    // 4. Handoff from AbsoluteUiCursor directly into a large 90 deg 3D target: starts from 0 rad/s
    //    without any false acceleration spike (> 75 rad/s^2).
    let _ = arb.step_cursor_mode(ui_target, 0.0, 0.0, dt);
    let back_turn = arb.step_cursor_mode(CursorMode::Relative3DCamera, FRAC_PI_2, 0.0, dt);
    let first_tick_accel = back_turn.camera.omega_mag / dt;
    assert!(
        first_tick_accel <= HARD_MAX_ACCEL_RAD_S2 + 1e-4 && first_tick_accel < 30.0,
        "post-UI 3D handoff must start smoothly from zero velocity, got accel={first_tick_accel}"
    );
}

#[test]
fn tas_arbiter_continuous_slew_and_cursor_mode_obey_75_rad_s2() {
    let mut arb = TasInputArbiter::new();
    let mut yaw = 0.0_f32;
    let mut pitch = 0.0_f32;
    let mut prev_omega = (0.0_f32, 0.0_f32);

    // Simulate 16 ms LIVE frames turning 180 deg via MovementImpulse BulletJump.
    for i in 0..40_u64 {
        let now_ms = 100 + i * 16;
        let inp = ArbiterTickInput {
            now_ms,
            matrix_seq: 1 + i,
            camera_matrix: matrix_from_yaw_pitch(yaw, pitch),
            player_pos: [0.0, 0.0, 0.0],
            grounded: true,
            in_operator: false,
            hp: 300.0,
            action: Some(TasAction::BulletJump { yaw: PI, pitch: 0.30 }),
            move_dir: [0.0, 0.0, -1.0],
            next_impulse_in_ms: 0.0,
            combat: CombatDirective::default(),
            interact_gate: InteractGate::None,
        };
        let f = arb.step(&inp);
        let cur_omega = arb.scurve.omega();
        let accel = (cur_omega.0 - prev_omega.0).hypot(cur_omega.1 - prev_omega.1) / 0.016;
        assert!(
            accel <= HARD_MAX_ACCEL_RAD_S2 + 1e-4,
            "TasInputArbiter frame {i} exceeded 75 rad/s^2: {accel:.3}"
        );
        yaw += f.mouse_dx as f32 / arb.calibrator.px_per_rad_x;
        pitch -= f.mouse_dy as f32 / arb.calibrator.px_per_rad_y;
        prev_omega = cur_omega;
    }

    // Switch TasInputArbiter into AbsoluteUiCursor and back to Relative3DCamera: zero whip!
    let ui_inp = ArbiterTickInput {
        now_ms: 800,
        matrix_seq: 50,
        camera_matrix: matrix_from_yaw_pitch(yaw, pitch),
        player_pos: [0.0, 0.0, 0.0],
        grounded: true,
        in_operator: false,
        hp: 300.0,
        action: None,
        move_dir: [0.0; 3],
        next_impulse_in_ms: 200.0,
        combat: CombatDirective::default(),
        interact_gate: InteractGate::None,
    };
    let (ui_frame, _) = arb.step_cursor_mode(
        &ui_inp,
        CursorMode::AbsoluteUiCursor {
            norm_x: 0.5,
            norm_y: 0.5,
            click_left: true,
            click_right: false,
        },
    );
    assert_eq!(ui_frame.mouse_dx, 0);
    assert!(ui_frame.lmb);
    assert_eq!(arb.scurve.omega(), (0.0, 0.0));

    let back_inp = ArbiterTickInput {
        now_ms: 816,
        matrix_seq: 51,
        ..ui_inp
    };
    let (back_frame, _) = arb.step_cursor_mode(&back_inp, CursorMode::Relative3DCamera);
    assert_eq!(back_frame.mouse_dx, 0);
    assert_eq!(back_frame.mouse_dy, 0);
    assert_eq!(arb.scurve.omega(), (0.0, 0.0));
}

#[test]
fn flat_bullet_jump_pre_align_cone_tightens_to_9_deg_and_6_deg_in_narrow_corridor() {
    let make_inp = |now_ms: u64, matrix_seq: u64, cam_yaw: f32| ArbiterTickInput {
        now_ms,
        matrix_seq,
        camera_matrix: matrix_from_yaw_pitch(cam_yaw, 0.05),
        player_pos: [0.0, 0.0, 0.0],
        grounded: true,
        in_operator: false,
        hp: 300.0,
        action: Some(TasAction::BulletJump { yaw: 0.0, pitch: 0.05 }),
        move_dir: [0.0, 0.0, 1.0],
        next_impulse_in_ms: 0.0,
        combat: CombatDirective::default(),
        interact_gate: InteractGate::None,
    };

    // Open corridor: holds in PreAligning at 12 deg yaw error, fires at 8 deg (<= 9 deg).
    let mut arb_open = TasInputArbiter::new();
    arb_open.set_pre_align_context(2.0, false);
    let _ = arb_open.step(&make_inp(100, 1, 12.0_f32.to_radians()));
    let f_12 = arb_open.step(&make_inp(135, 2, 12.0_f32.to_radians()));
    assert_eq!(arb_open.pre_align_gate.state(), PreAlignState::PreAligning);
    assert!(
        !f_12.is_down(SCAN_SPACE),
        "flat BulletJump must hold in PreAligning at 12 deg yaw error"
    );

    let _ = arb_open.step(&make_inp(200, 3, 8.0_f32.to_radians()));
    let f_8 = arb_open.step(&make_inp(235, 4, 8.0_f32.to_radians()));
    assert_eq!(arb_open.pre_align_gate.state(), PreAlignState::Aligned);
    assert!(
        f_8.is_down(SCAN_SPACE),
        "flat BulletJump must fire within 9 deg yaw cone in open corridor"
    );

    // Narrow corridor (local_clearance_m < 1.1 m): holds at 7.5 deg, fires at 5 deg (<= 6 deg).
    let mut arb_narrow = TasInputArbiter::new();
    arb_narrow.set_pre_align_context(0.9, false);
    let _ = arb_narrow.step(&make_inp(100, 1, 7.5_f32.to_radians()));
    let f_7_5 = arb_narrow.step(&make_inp(135, 2, 7.5_f32.to_radians()));
    assert_eq!(arb_narrow.pre_align_gate.state(), PreAlignState::PreAligning);
    assert!(
        !f_7_5.is_down(SCAN_SPACE),
        "flat BulletJump must hold in PreAligning at 7.5 deg in narrow corridor (< 1.1 m)"
    );

    let _ = arb_narrow.step(&make_inp(200, 3, 5.0_f32.to_radians()));
    let f_5 = arb_narrow.step(&make_inp(235, 4, 5.0_f32.to_radians()));
    assert_eq!(arb_narrow.pre_align_gate.state(), PreAlignState::Aligned);
    assert!(
        f_5.is_down(SCAN_SPACE),
        "flat BulletJump must fire within 6 deg yaw cone in narrow corridor"
    );
}

#[test]
fn pre_aligning_keeps_wasd_and_shift_on_open_ground_and_releases_both_at_close_wall() {
    let any_wasd = |f: &wf_autopilot::TasInputFrame| {
        f.is_down(SCAN_W) || f.is_down(SCAN_A) || f.is_down(SCAN_S) || f.is_down(SCAN_D)
    };
    let make_inp = |now_ms: u64, matrix_seq: u64, cam_yaw: f32| ArbiterTickInput {
        now_ms,
        matrix_seq,
        camera_matrix: matrix_from_yaw_pitch(cam_yaw, 0.05),
        player_pos: [0.0, 0.0, 0.0],
        grounded: true,
        in_operator: false,
        hp: 300.0,
        action: Some(TasAction::BulletJump { yaw: 0.0, pitch: 0.05 }),
        move_dir: [0.0, 0.0, 1.0],
        next_impulse_in_ms: 0.0,
        combat: CombatDirective::default(),
        interact_gate: InteractGate::None,
    };

    // Open ground (close_wall_ahead == false): WASD + Shift stay held continuously while PreAligning.
    let mut arb = TasInputArbiter::new();
    arb.set_pre_align_context(2.0, false);
    for i in 0..4_u64 {
        let f = arb.step(&make_inp(100 + i * 16, 1 + i, 20.0_f32.to_radians()));
        assert_eq!(arb.pre_align_gate.state(), PreAlignState::PreAligning);
        assert!(!f.is_down(SCAN_SPACE));
        assert!(any_wasd(&f), "open-ground PreAligning must keep WASD held on tick {i}");
        assert!(
            f.is_down(SCAN_SHIFT),
            "open-ground PreAligning must keep Shift held continuously on tick {i}"
        );
    }

    // Close wall ahead (close_wall_ahead == true): both WASD and Shift are released together.
    arb.set_pre_align_context(2.0, true);
    let f_wall = arb.step(&make_inp(200, 10, 20.0_f32.to_radians()));
    assert_eq!(arb.pre_align_gate.state(), PreAlignState::PreAligning);
    assert!(!f_wall.is_down(SCAN_SPACE));
    assert!(
        !any_wasd(&f_wall),
        "close-wall PreAligning must release WASD instead of sprinting into wall"
    );
    assert!(
        !f_wall.is_down(SCAN_SHIFT),
        "close-wall PreAligning must release Shift together with WASD"
    );

    // Once aligned, WASD + Shift and BulletJump launch resume cleanly.
    let f_aligned = arb.step(&make_inp(240, 11, 0.0));
    assert_eq!(arb.pre_align_gate.state(), PreAlignState::Aligned);
    assert!(any_wasd(&f_aligned));
    assert!(f_aligned.is_down(SCAN_SHIFT));
}



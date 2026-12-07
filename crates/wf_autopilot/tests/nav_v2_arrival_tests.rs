use wf_autopilot::nav_v2::{
    AheadWindow, ArrivalInput, ArrivalTargetKind, FlatInputOwner, PrecisionArrivalController,
    PredictiveArbiterInput, PredictiveInputArbiter, SkillContext, SkillDirective, SkillExtension,
    SkillState, SkillTickInput, TacticalSkillExecutor,
};
use wf_autopilot::tas_arbiter::{
    matrix_from_yaw_pitch, SCAN_A, SCAN_CTRL, SCAN_D, SCAN_S, SCAN_SHIFT, SCAN_SPACE, SCAN_W,
};
use wf_autopilot::{AgentState, MovementProfile, TasAction, TasPhysics};
use wf_spatial::landscape::LandscapeGeometryBuilder;
use wf_spatial::local_3d::Local3DPath;
use wf_spatial::navmesh::{CorridorEdgeKind, CorridorSegment};
use wf_spatial::physics::{
    Body, Floor, K_A, K_CTRL, K_D, K_RMB, K_S, K_SHIFT, K_SPACE, K_W,
};
use wf_spatial::physx::{DynamicObstacle, Geometry};

fn straight_path(start: [f32; 3], end: [f32; 3]) -> Local3DPath {
    Local3DPath {
        pts: vec![start, end],
        jumps: vec![false],
        segments: vec![CorridorSegment {
            portal_width_m: 6.0,
            ceiling_h_m: 4.5,
            turn_angle_rad: 0.0,
            edge_kind: CorridorEdgeKind::Walk,
            link_user_id: None,
        }],
        reached_goal: true,
        partial: false,
        expanded_nodes: 0,
        compute_us: 0,
    }
}

fn eval_single(
    ctrl: &mut PrecisionArrivalController,
    st: &AgentState,
    path: &Local3DPath,
    geom: Option<&Geometry>,
    dynamics: &[DynamicObstacle],
    inp: &ArrivalInput,
    dt_s: f32,
) -> Option<wf_autopilot::nav_v2::ArrivalDecision> {
    let ahead = AheadWindow::compute(st.pos, path, inp.stop_goal, 3.0, geom, dynamics);
    let tick = SkillTickInput {
        state: st,
        path,
        geom,
        dynamics,
        profile: MovementProfile::UniversalParkour,
        stop_goal: inp.stop_goal,
        dt_s,
        ahead: Some(ahead),
    };
    let ctx = SkillContext {
        input: &tick,
        ahead: &ahead,
        live_ceil_h: 4.5,
        live_clr: 1.4,
        t_air_s: if st.grounded { 0.0 } else { 0.1 },
        low_speed_s: 0.0,
        crouch_latched: false,
    };
    ctrl.evaluate(&ctx, inp)
}

#[test]
fn ignores_targets_on_different_floor_or_outside_engage_range() {
    let mut ctrl = PrecisionArrivalController::new();
    let st = AgentState::new_grounded([0.0, 0.0, 0.0]);

    // Higher balcony (+3.0 m > 2.2 m): must NOT hijack vertical climbing.
    let high_goal = [0.0, 3.0, 4.0];
    let path_high = straight_path(st.pos, high_goal);
    let dec_high = eval_single(
        &mut ctrl,
        &st,
        &path_high,
        None,
        &[],
        &ArrivalInput {
            stop_goal: Some(high_goal),
            target_kind: ArrivalTargetKind::InteractX,
            interact_radius_m: 1.6,
            combat_target: None,
            combat_owns_camera: false,
        },
        1.0 / 60.0,
    );
    assert!(
        dec_high.is_none(),
        "target +3.0 m above floor (|dy| > 2.2 m) must be ignored"
    );

    // Lower floor (-2.5 m > 2.2 m): must NOT hijack GuidedDrop.
    let low_goal = [0.0, -2.5, 3.0];
    let path_low = straight_path(st.pos, low_goal);
    let dec_low = eval_single(
        &mut ctrl,
        &st,
        &path_low,
        None,
        &[],
        &ArrivalInput {
            stop_goal: Some(low_goal),
            ..Default::default()
        },
        1.0 / 60.0,
    );
    assert!(
        dec_low.is_none(),
        "target -2.5 m below floor (|dy| > 2.2 m) must be ignored"
    );

    // Beyond 10 m same-floor engage range: let parkour run fast.
    let far_goal = [0.0, 0.0, 12.5];
    let path_far = straight_path(st.pos, far_goal);
    let dec_far = eval_single(
        &mut ctrl,
        &st,
        &path_far,
        None,
        &[],
        &ArrivalInput {
            stop_goal: Some(far_goal),
            ..Default::default()
        },
        1.0 / 60.0,
    );
    assert!(
        dec_far.is_none(),
        "target beyond 10 m must be ignored so parkour runs unimpeded"
    );
}

#[test]
fn inside_interact_radius_releases_keys_when_slow_and_brakes_when_fast() {
    let mut ctrl = PrecisionArrivalController::new();
    let goal = [0.0, 0.0, 10.0];
    let path = straight_path([0.0, 0.0, 0.0], goal);

    // Inside 1.6 m interact radius at rest/slow speed (<= 2.0 m/s): zero-motion hold & ready.
    let mut slow = AgentState::new_grounded([0.0, 0.0, 8.9]); // dist = 1.1 m
    slow.vel = [0.0, 0.0, 1.2];
    let dec_hold = eval_single(
        &mut ctrl,
        &slow,
        &path,
        None,
        &[],
        &ArrivalInput {
            stop_goal: Some(goal),
            target_kind: ArrivalTargetKind::InteractX,
            interact_radius_m: 1.6,
            combat_target: None,
            combat_owns_camera: false,
        },
        1.0 / 60.0,
    )
    .expect("must engage PrecisionArrival inside interact_radius_m");
    assert_eq!(dec_hold.directive.state, SkillState::PrecisionArrival);
    assert_eq!(dec_hold.directive.move_dir_xz, [0.0, 0.0]);
    assert!(dec_hold.hold_keys_released);
    assert!(dec_hold.ready_to_interact);
    assert!(!dec_hold.directive.pre_turn_camera);

    // Inside 1.6 m interact radius while still moving fast (> 2.0 m/s): counter-WASD brake.
    let mut fast = AgentState::new_grounded([0.0, 0.0, 8.9]);
    fast.vel = [0.0, 0.0, 5.5];
    let dec_brake = eval_single(
        &mut ctrl,
        &fast,
        &path,
        None,
        &[],
        &ArrivalInput {
            stop_goal: Some(goal),
            target_kind: ArrivalTargetKind::Console,
            interact_radius_m: 1.6,
            combat_target: None,
            combat_owns_camera: false,
        },
        1.0 / 60.0,
    )
    .expect("must brake fast entry inside interact_radius_m");
    assert_eq!(dec_brake.directive.state, SkillState::PrecisionArrival);
    assert!(
        dec_brake.directive.move_dir_xz[1] < -0.95,
        "expected counter-WASD brake along -Z, got {:?}",
        dec_brake.directive.move_dir_xz
    );
    assert!(matches!(dec_brake.directive.action, TasAction::Sprint { .. }));
    assert!(!dec_brake.hold_keys_released);
    assert!(!dec_brake.ready_to_interact);

    // ExtractionPad defaults to 0.65 m radius when interact_radius_m <= 0:
    // at 1.9 m it must keep walking inward, and at 0.55 m it must settle cleanly.
    let mut pad_far = AgentState::new_grounded([0.0, 0.0, 8.1]); // dist = 1.9 m (> 0.65 m)
    pad_far.vel = [0.0, 0.0, 0.8];
    let dec_pad_far = eval_single(
        &mut ctrl,
        &pad_far,
        &path,
        None,
        &[],
        &ArrivalInput {
            stop_goal: Some(goal),
            target_kind: ArrivalTargetKind::ExtractionPad,
            interact_radius_m: 0.0,
            combat_target: None,
            combat_owns_camera: false,
        },
        1.0 / 60.0,
    )
    .expect("ExtractionPad at 1.9 m must keep walking inward");
    assert!(
        dec_pad_far.directive.move_dir_xz[1] > 0.95,
        "ExtractionPad at 1.9 m must walk inward toward goal (+Z), got {:?}",
        dec_pad_far.directive.move_dir_xz
    );
    assert!(!dec_pad_far.hold_keys_released);
    assert!(!dec_pad_far.ready_to_interact);

    let mut pad_close = AgentState::new_grounded([0.0, 0.0, 9.45]); // dist = 0.55 m (<= 0.65 m)
    pad_close.vel = [0.0, 0.0, 0.4];
    let dec_pad = eval_single(
        &mut ctrl,
        &pad_close,
        &path,
        None,
        &[],
        &ArrivalInput {
            stop_goal: Some(goal),
            target_kind: ArrivalTargetKind::ExtractionPad,
            interact_radius_m: 0.0,
            combat_target: None,
            combat_owns_camera: false,
        },
        1.0 / 60.0,
    )
    .expect("ExtractionPad at 0.55 m must settle using 0.65 m default radius");
    assert_eq!(dec_pad.directive.move_dir_xz, [0.0, 0.0]);
    assert!(dec_pad.hold_keys_released);
    assert!(dec_pad.ready_to_interact);
}

fn frame_to_phys_keys(frame: &wf_autopilot::TasInputFrame) -> u32 {
    let mut k = 0u32;
    if frame.is_down(SCAN_W) {
        k |= K_W;
    }
    if frame.is_down(SCAN_A) {
        k |= K_A;
    }
    if frame.is_down(SCAN_S) {
        k |= K_S;
    }
    if frame.is_down(SCAN_D) {
        k |= K_D;
    }
    if frame.is_down(SCAN_SHIFT) {
        k |= K_SHIFT;
    }
    if frame.is_down(SCAN_CTRL) {
        k |= K_CTRL;
    }
    if frame.is_down(SCAN_SPACE) {
        k |= K_SPACE;
    }
    if frame.rmb {
        k |= K_RMB;
    }
    k
}

fn is_ballistic(act: TasAction) -> bool {
    matches!(
        act,
        TasAction::BulletJump { .. }
            | TasAction::GroundRoll { .. }
            | TasAction::Slide { .. }
            | TasAction::AirRoll { .. }
            | TasAction::GlideRoll { .. }
            | TasAction::VoidSling { .. }
    )
}

#[test]
fn grounded_approach_18_and_25_m_s_brakes_smoothly_with_zero_overshoot_and_zero_reversals() {
    let model = TasPhysics::default().model;
    let goal = [0.0, 0.0, 10.0];
    let path = straight_path([0.0, 0.0, 0.0], goal);

    for v0 in [18.0f32, 25.0f32] {
        let mut ctrl = PrecisionArrivalController::new();
        let mut arb = PredictiveInputArbiter::new();
        let mut body = Body {
            pos: [0.0, 0.0, 0.0],
            vel: [0.0, 0.0, v0],
            grounded: true,
            jumps_left: 1,
            air_roll_ok: true,
            roll_s: 0.0,
        };
        // Player arrives from corridor sprint/parkour with Shift already held (not a fresh roll tap).
        let mut prev_keys = K_W | K_SHIFT;
        let mut now_ms = 0u64;
        let mut seq = 1u64;
        let cam = matrix_from_yaw_pitch(0.0, 0.0);

        let mut settled_at_s: Option<f32> = None;
        let mut max_z = body.pos[2];
        let mut min_vz = body.vel[2];
        let mut saw_active_brake = false;

        // 60 Hz skill loop (16 ms), 250 Hz arbiter + Warframe PhysicsModel substeps (4 ms) for 1.5 s.
        for tick in 0..94usize {
            let st = AgentState {
                pos: body.pos,
                vel: body.vel,
                grounded: body.grounded,
                air_jumps: body.jumps_left,
                air_roll_ok: body.air_roll_ok,
                ..AgentState::default()
            };
            let dec = eval_single(
                &mut ctrl,
                &st,
                &path,
                None,
                &[],
                &ArrivalInput {
                    stop_goal: Some(goal),
                    target_kind: ArrivalTargetKind::InteractX,
                    interact_radius_m: 1.6,
                    combat_target: None,
                    combat_owns_camera: false,
                },
                0.016,
            )
            .expect("PrecisionArrival must remain active inside 10 m");

            assert_eq!(dec.directive.state, SkillState::PrecisionArrival);
            assert!(
                !is_ballistic(dec.directive.action),
                "v0={v0}: ballistic action {:?} forbidden in PrecisionArrival",
                dec.directive.action
            );
            assert!(!dec.directive.pre_turn_camera);

            if dec.directive.move_dir_xz[1] < -0.5 {
                saw_active_brake = true;
            }

            // 4 substeps of 4 ms (250 Hz) through PredictiveInputArbiter -> PhysicsModel::step.
            for _ in 0..4 {
                let out = arb.step(&PredictiveArbiterInput {
                    now_ms,
                    matrix_seq: seq,
                    camera_matrix: cam,
                    focused: true,
                    owner: FlatInputOwner::Locomotion,
                    directive: Some(dec.directive),
                    grounded: body.grounded,
                    ..Default::default()
                });
                let keys = frame_to_phys_keys(&out.frame);
                if dec.hold_keys_released {
                    assert_eq!(
                        keys & (K_W | K_A | K_S | K_D | K_SHIFT),
                        0,
                        "hold_keys_released must release all WASD/Shift keys"
                    );
                }
                model.step(
                    &mut body,
                    keys,
                    prev_keys,
                    0.0,
                    0.0,
                    Floor { ground: Some(0.0), wall: false },
                    0.004,
                );
                prev_keys = keys;
                now_ms += 4;
                seq += 1;

                max_z = max_z.max(body.pos[2]);
                min_vz = min_vz.min(body.vel[2]);
            }

            let dist = (goal[0] - body.pos[0]).hypot(goal[2] - body.pos[2]);
            let spd = body.vel[0].hypot(body.vel[2]);
            if dec.ready_to_interact && dec.hold_keys_released && dist < 1.6 && spd < 0.5 {
                settled_at_s.get_or_insert((tick + 1) as f32 * 0.016);
            }
        }

        assert!(saw_active_brake, "v0={v0}: expected active counter-WASD braking");
        let t_settle = settled_at_s.unwrap_or_else(|| {
            panic!(
                "v0={v0}: failed to settle inside 1.6 m within 1.5 s (final pos={:?}, vel={:?})",
                body.pos, body.vel
            )
        });
        assert!(
            t_settle < 1.5,
            "v0={v0}: expected settle < 1.5 s, got {t_settle:.3} s"
        );
        assert!(
            max_z <= goal[2] + 1e-3,
            "v0={v0}: overshot target z={} (max_z={max_z:.3})",
            goal[2]
        );
        assert!(
            min_vz >= -1e-3,
            "v0={v0}: ping-pong velocity sign reversal detected (min_vz={min_vz:.3})"
        );
        let final_dist = (goal[0] - body.pos[0]).hypot(goal[2] - body.pos[2]);
        assert!(
            final_dist < 1.6,
            "v0={v0}: final distance {final_dist:.3} m must remain inside interact radius"
        );
    }
}

#[test]
fn low_curb_between_player_and_target_triggers_single_hop_but_full_wall_does_not() {
    let goal = [0.0, 0.0, 3.2];
    let path = straight_path([0.0, 0.0, 0.0], goal);

    // Low 0.65 m railing at z = 1.0..1.3 m between player (z = 0.2) and goal (z = 3.2).
    let mut b_curb = LandscapeGeometryBuilder::new();
    b_curb.add_static_box([-4.0, -0.5, -1.0], [4.0, 0.0, 6.0]);
    b_curb.add_static_box([-2.0, 0.0, 1.0], [2.0, 0.65, 1.3]);
    let geom_curb = b_curb.build();

    let mut ctrl = PrecisionArrivalController::new();
    let mut st = AgentState::new_grounded([0.0, 0.0, 0.2]);
    st.vel = [0.0, 0.0, 1.8];
    let inp = ArrivalInput {
        stop_goal: Some(goal),
        target_kind: ArrivalTargetKind::Console,
        interact_radius_m: 1.6,
        combat_target: None,
        combat_owns_camera: false,
    };

    let dec1 = eval_single(&mut ctrl, &st, &path, Some(&geom_curb), &[], &inp, 1.0 / 60.0)
        .expect("must engage PrecisionArrival");
    assert!(
        matches!(dec1.directive.action, TasAction::DoubleJump { .. }),
        "low railing at knee height with slow speed & dist > 1.8 m must trigger single hop, got {:?}",
        dec1.directive.action
    );

    // Immediate next tick must NOT spam hop while hop cooldown is active.
    let dec2 = eval_single(&mut ctrl, &st, &path, Some(&geom_curb), &[], &inp, 1.0 / 60.0)
        .expect("must remain in PrecisionArrival");
    assert!(
        matches!(dec2.directive.action, TasAction::Sprint { .. }),
        "single hop cooldown must prevent repeated hop spam, got {:?}",
        dec2.directive.action
    );

    // Full 2.5 m wall blocks both knee (+0.40 m) and chest (+1.35 m) -> must NOT hop.
    let mut b_wall = LandscapeGeometryBuilder::new();
    b_wall.add_static_box([-4.0, -0.5, -1.0], [4.0, 0.0, 6.0]);
    b_wall.add_static_box([-2.0, 0.0, 1.0], [2.0, 2.5, 1.3]);
    let geom_wall = b_wall.build();

    let mut ctrl_wall = PrecisionArrivalController::new();
    let dec_wall = eval_single(&mut ctrl_wall, &st, &path, Some(&geom_wall), &[], &inp, 1.0 / 60.0)
        .expect("must engage PrecisionArrival");
    assert!(
        matches!(dec_wall.directive.action, TasAction::Sprint { .. }),
        "full wall blocking chest ray must NOT trigger curb hop, got {:?}",
        dec_wall.directive.action
    );
}

#[test]
fn airborne_arrival_at_22_m_s_uses_aim_glide_and_counter_wasd_brake_then_settles() {
    let model = TasPhysics::default().model;
    let goal = [0.0, 0.0, 10.0];
    let path = straight_path([0.0, 0.0, 0.0], goal);

    let mut ctrl = PrecisionArrivalController::new();
    let mut arb = PredictiveInputArbiter::new();
    let mut body = Body {
        pos: [0.0, 0.55, 0.0],
        vel: [0.0, -2.0, 22.0],
        grounded: false,
        jumps_left: 1,
        air_roll_ok: true,
        roll_s: 0.0,
    };
    let mut prev_keys = K_W | K_SHIFT;
    let mut now_ms = 0u64;
    let mut seq = 1u64;
    let cam = matrix_from_yaw_pitch(0.0, 0.0);

    let mut saw_air_glide_brake = false;
    let mut saw_rmb_and_s = false;
    let mut settled_at_s: Option<f32> = None;
    let mut max_z = body.pos[2];
    let mut min_vz = body.vel[2];

    for tick in 0..94usize {
        let st = AgentState {
            pos: body.pos,
            vel: body.vel,
            grounded: body.grounded,
            air_jumps: body.jumps_left,
            air_roll_ok: body.air_roll_ok,
            ..AgentState::default()
        };
        let dec = eval_single(
            &mut ctrl,
            &st,
            &path,
            None,
            &[],
            &ArrivalInput {
                stop_goal: Some(goal),
                target_kind: ArrivalTargetKind::InteractX,
                interact_radius_m: 1.6,
                combat_target: None,
                combat_owns_camera: false,
            },
            0.016,
        )
        .expect("PrecisionArrival must remain active during airborne hot arrival");

        assert_eq!(dec.directive.state, SkillState::PrecisionArrival);
        assert!(!is_ballistic(dec.directive.action));
        assert!(!dec.directive.pre_turn_camera);

        if !body.grounded && st.speed_xz() > 5.0 {
            assert!(
                matches!(dec.directive.action, TasAction::AimGlide { dir } if dir[1] < -0.95),
                "airborne hot approach (> 5 m/s) must emit AimGlide counter-brake, got {:?}",
                dec.directive.action
            );
            assert!(
                dec.directive.move_dir_xz[1] < -0.95,
                "airborne hot approach must counter-WASD along -vel_xz, got {:?}",
                dec.directive.move_dir_xz
            );
            assert!(!dec.ready_to_interact);
            saw_air_glide_brake = true;
        }

        for _ in 0..4 {
            let out = arb.step(&PredictiveArbiterInput {
                now_ms,
                matrix_seq: seq,
                camera_matrix: cam,
                focused: true,
                owner: FlatInputOwner::Locomotion,
                directive: Some(dec.directive),
                grounded: body.grounded,
                ..Default::default()
            });
            if !body.grounded && out.frame.rmb && out.frame.is_down(SCAN_S) {
                saw_rmb_and_s = true;
            }
            let keys = frame_to_phys_keys(&out.frame);
            model.step(
                &mut body,
                keys,
                prev_keys,
                0.0,
                0.0,
                Floor { ground: Some(0.0), wall: false },
                0.004,
            );
            prev_keys = keys;
            now_ms += 4;
            seq += 1;
            max_z = max_z.max(body.pos[2]);
            min_vz = min_vz.min(body.vel[2]);
        }

        let dist = (goal[0] - body.pos[0]).hypot(goal[2] - body.pos[2]);
        let spd = body.vel[0].hypot(body.vel[2]);
        if body.grounded && dec.ready_to_interact && dec.hold_keys_released && dist < 1.6 && spd < 0.5 {
            settled_at_s.get_or_insert((tick + 1) as f32 * 0.016);
        }
    }

    assert!(saw_air_glide_brake, "expected AimGlide + counter-WASD braking while airborne at 22 m/s");
    assert!(saw_rmb_and_s, "expected PredictiveInputArbiter to emit RMB + S during AimGlide brake");
    assert!(
        settled_at_s.is_some_and(|t| t < 1.5),
        "airborne 22 m/s arrival must touch down and settle < 1.5 s (settled={settled_at_s:?}, pos={:?}, vel={:?})",
        body.pos, body.vel
    );
    assert!(max_z <= goal[2] + 1e-3, "airborne arrival overshot target (max_z={max_z:.3})");
    assert!(min_vz >= -1e-3, "airborne arrival had velocity sign reversal (min_vz={min_vz:.3})");
}

#[test]
fn combat_standoff_keeps_5_to_8_m_ring_from_point_blank_and_far_starts_wasd_only() {
    let model = TasPhysics::default().model;
    let target = [0.0, 0.0, 12.0];
    let path = straight_path([0.0, 0.0, 0.0], target);

    // Start 1: point-blank 2.0 m (z = 10.0) -> must backstep into 5..=8 m ring.
    // Start 2: close-in 12.0 m (z = 0.0) -> must advance into 5..=8 m ring.
    for (label, start_z) in [("point_blank_2m", 10.0f32), ("close_in_12m", 0.0f32)] {
        let mut ctrl = PrecisionArrivalController::new();
        let mut body = Body {
            pos: [0.0, 0.0, start_z],
            vel: [0.0, 0.0, 0.0],
            grounded: true,
            jumps_left: 1,
            air_roll_ok: true,
            roll_s: 0.0,
        };
        let mut prev_keys = K_SHIFT;
        let mut entered_ring_at_s: Option<f32> = None;
        let mut saw_strafe = false;
        let mut max_ring_dist = 0.0f32;
        let mut min_ring_dist = f32::INFINITY;

        // 2.5 s closed-loop simulation at 60 Hz (with 4 ms physics substeps), camera owned by Combat System
        // tracking the target directly (WASD projected camera-relative against live aim yaw).
        for tick in 0..156usize {
            let st = AgentState {
                pos: body.pos,
                vel: body.vel,
                grounded: body.grounded,
                air_jumps: body.jumps_left,
                air_roll_ok: body.air_roll_ok,
                ..AgentState::default()
            };
            let inp = ArrivalInput {
                stop_goal: None,
                target_kind: ArrivalTargetKind::InteractX,
                interact_radius_m: 1.6,
                combat_target: Some(target),
                combat_owns_camera: true,
            };
            let dec = eval_single(&mut ctrl, &st, &path, None, &[], &inp, 0.016)
                .unwrap_or_else(|| panic!("{label}: combat standoff dropped at tick {tick}"));

            assert_eq!(dec.directive.state, SkillState::PrecisionArrival);
            assert!(
                !dec.directive.pre_turn_camera,
                "{label}: combat standoff must NEVER request pre_turn_camera"
            );
            assert!(
                !is_ballistic(dec.directive.action),
                "{label}: combat standoff must NEVER fire ballistic action {:?}",
                dec.directive.action
            );
            assert!(
                matches!(dec.directive.action, TasAction::Sprint { .. }),
                "{label}: combat standoff must be WASD-only Sprint, got {:?}",
                dec.directive.action
            );
            assert!(!dec.ready_to_interact);

            let dx = target[0] - body.pos[0];
            let dz = target[2] - body.pos[2];
            let dist = dx.hypot(dz);
            let to_t = [dx / dist.max(1e-4), dz / dist.max(1e-4)];
            let radial_dot = dec.directive.move_dir_xz[0] * to_t[0]
                + dec.directive.move_dir_xz[1] * to_t[1];
            if (5.0..=8.0).contains(&dist) && radial_dot.abs() < 0.25 && dec.directive.move_dir_xz[0].hypot(dec.directive.move_dir_xz[1]) > 0.5 {
                saw_strafe = true;
            }

            // Combat System aims camera at target; map directive.move_dir_xz into camera-relative WASD.
            let aim_yaw = dx.atan2(dz);
            let cam_fwd = [aim_yaw.sin(), aim_yaw.cos()];
            let cam_right = [cam_fwd[1], -cam_fwd[0]];
            let [w, a, s, d] =
                wf_autopilot::compute_ground_wasd(dec.directive.move_dir_xz, cam_fwd, cam_right);
            let mut keys = 0u32;
            if w {
                keys |= K_W;
            }
            if a {
                keys |= K_A;
            }
            if s {
                keys |= K_S;
            }
            if d {
                keys |= K_D;
            }
            if keys != 0 {
                keys |= K_SHIFT;
            }

            for _ in 0..4 {
                // Keep Shift bit in prev_keys so PhysicsModel treats Sprint hold as Sprint, not a roll tap.
                model.step(
                    &mut body,
                    keys,
                    prev_keys | K_SHIFT,
                    aim_yaw,
                    0.0,
                    Floor { ground: Some(0.0), wall: false },
                    0.004,
                );
                prev_keys = keys;
            }

            let post_dist = (target[0] - body.pos[0]).hypot(target[2] - body.pos[2]);
            if (5.0..=8.0).contains(&post_dist) {
                entered_ring_at_s.get_or_insert((tick + 1) as f32 * 0.016);
            }
            if entered_ring_at_s.is_some() {
                min_ring_dist = min_ring_dist.min(post_dist);
                max_ring_dist = max_ring_dist.max(post_dist);
            }
        }

        assert!(
            entered_ring_at_s.is_some_and(|t| t < 1.2),
            "{label}: must reach 5..=8 m standoff ring within 1.2 s (entered={entered_ring_at_s:?})"
        );
        assert!(saw_strafe, "{label}: expected perpendicular lateral strafe inside 5..=8 m ring");
        assert!(
            min_ring_dist >= 4.4 && max_ring_dist <= 8.6,
            "{label}: after entering ring, distance must stay smoothly in ~5..8 m band (got {min_ring_dist:.2}..{max_ring_dist:.2} m)"
        );
    }
}

#[test]
fn combat_standoff_wall_probe_flips_strafe_and_holds_when_boxed_in() {
    let target = [0.0, 0.0, 6.5];
    let path = straight_path([0.0, 0.0, 0.0], target);
    let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
    let inp = ArrivalInput {
        stop_goal: None,
        target_kind: ArrivalTargetKind::InteractX,
        interact_radius_m: 1.6,
        combat_target: Some(target),
        combat_owns_camera: true,
    };

    // Wall on the right (+X at x = 1.0 m) blocks right strafe; controller must flip to left (-X).
    let mut b_right_wall = LandscapeGeometryBuilder::new();
    b_right_wall.add_static_box([-10.0, -0.5, -2.0], [10.0, 0.0, 12.0]);
    b_right_wall.add_static_box([1.0, 0.0, -2.0], [2.0, 4.0, 12.0]);
    let geom_right = b_right_wall.build();

    let mut ctrl = PrecisionArrivalController::new();
    let dec = eval_single(&mut ctrl, &st, &path, Some(&geom_right), &[], &inp, 1.0 / 60.0)
        .expect("must engage combat standoff");
    assert!(
        dec.directive.move_dir_xz[0] < -0.95 && dec.directive.move_dir_xz[1].abs() < 0.05,
        "blocked right wall must flip strafe to clear left (-X), got {:?}",
        dec.directive.move_dir_xz
    );
    assert!(!dec.directive.pre_turn_camera);

    // Walls on BOTH sides (narrow 1.8 m doorway): hold still cleanly instead of grinding walls.
    let mut b_narrow = LandscapeGeometryBuilder::new();
    b_narrow.add_static_box([-10.0, -0.5, -2.0], [10.0, 0.0, 12.0]);
    b_narrow.add_static_box([0.9, 0.0, -2.0], [2.0, 4.0, 12.0]);
    b_narrow.add_static_box([-2.0, 0.0, -2.0], [-0.9, 4.0, 12.0]);
    let geom_narrow = b_narrow.build();

    let mut ctrl_narrow = PrecisionArrivalController::new();
    let dec_narrow =
        eval_single(&mut ctrl_narrow, &st, &path, Some(&geom_narrow), &[], &inp, 1.0 / 60.0)
            .expect("must engage combat standoff");
    assert_eq!(dec_narrow.directive.move_dir_xz, [0.0, 0.0]);
    assert!(dec_narrow.hold_keys_released);

    // When combat_owns_camera is false, combat standoff must NOT trigger.
    let dec_no_cam = eval_single(
        &mut ctrl_narrow,
        &st,
        &path,
        None,
        &[],
        &ArrivalInput {
            combat_owns_camera: false,
            ..inp
        },
        1.0 / 60.0,
    );
    assert!(dec_no_cam.is_none());
}

#[test]
fn tactical_skill_executor_extension_dispatches_precision_arrival_and_suppresses_ballistics() {
    struct ArrivalExt {
        ctrl: PrecisionArrivalController,
        inp: ArrivalInput,
    }
    impl SkillExtension for ArrivalExt {
        fn try_precision_arrival(&mut self, ctx: &SkillContext<'_>) -> Option<SkillDirective> {
            self.ctrl.try_precision_arrival(ctx, &self.inp)
        }
    }

    let goal = [0.0, 0.0, 7.5];
    let path = straight_path([0.0, 0.0, 0.0], [0.0, 0.0, 25.0]);
    let mut exec = TacticalSkillExecutor::new();
    let mut ext = ArrivalExt {
        ctrl: PrecisionArrivalController::new(),
        inp: ArrivalInput {
            stop_goal: Some(goal),
            target_kind: ArrivalTargetKind::InteractX,
            interact_radius_m: 1.6,
            combat_target: None,
            combat_owns_camera: false,
        },
    };

    // High-speed 18 m/s grounded entry at 7.5 m (stopping_dist = 8.1 m > 7.5 m): executor must
    // route into PrecisionArrival PD brake rather than ParkourLaunch/CornerSlideRoll.
    let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
    st.vel = [0.0, 0.0, 18.0];
    let dir = exec.tick_with_extension(
        &SkillTickInput {
            state: &st,
            path: &path,
            geom: None,
            dynamics: &[],
            profile: MovementProfile::UniversalParkour,
            stop_goal: Some(goal),
            dt_s: 1.0 / 60.0,
            ahead: None,
        },
        &mut ext,
    );
    assert_eq!(dir.state, SkillState::PrecisionArrival);
    assert_eq!(exec.state(), SkillState::PrecisionArrival);
    assert!(!is_ballistic(dir.action));
    assert!(dir.move_dir_xz[1] < -0.95);
    assert!(ext.ctrl.last_decision().is_some_and(|d| !d.ready_to_interact));

    // Settled inside interact radius: last_decision exposes hold_keys_released + ready_to_interact.
    let mut settled = AgentState::new_grounded([0.0, 0.0, 6.7]);
    settled.vel = [0.0, 0.0, 0.4];
    let dir_hold = exec.tick_with_extension(
        &SkillTickInput {
            state: &settled,
            path: &path,
            geom: None,
            dynamics: &[],
            profile: MovementProfile::UniversalParkour,
            stop_goal: Some(goal),
            dt_s: 1.0 / 60.0,
            ahead: None,
        },
        &mut ext,
    );
    assert_eq!(dir_hold.state, SkillState::PrecisionArrival);
    assert_eq!(dir_hold.move_dir_xz, [0.0, 0.0]);
    let dec = ext.ctrl.last_decision().expect("last_decision populated");
    assert!(dec.hold_keys_released && dec.ready_to_interact);
}

#[test]
fn extraction_pad_sweeps_after_3s_motionless_hold() {
    let mut ctrl = PrecisionArrivalController::new();
    let goal = [10.0, 0.0, 0.0];
    let path = straight_path([0.0, 0.0, 0.0], goal);
    let st = AgentState::new_grounded([9.7, 0.0, 0.0]);
    let inp = ArrivalInput {
        stop_goal: Some(goal),
        target_kind: ArrivalTargetKind::ExtractionPad,
        interact_radius_m: 0.60,
        combat_target: None,
        combat_owns_camera: false,
    };

    let mut saw_hold = false;
    let mut saw_sweep = false;
    for _ in 0..220 {
        let dec = eval_single(&mut ctrl, &st, &path, None, &[], &inp, 1.0 / 60.0)
            .expect("must stay active on extraction pad");
        if dec.directive.reason == "precision_interact_hold" {
            saw_hold = true;
        }
        if dec.directive.reason == "precision_extraction_sweep" {
            saw_sweep = true;
            assert!(dec.directive.move_dir_xz[0].hypot(dec.directive.move_dir_xz[1]) > 0.9);
            assert!(!dec.hold_keys_released);
            break;
        }
    }
    assert!(saw_hold, "must initially hold still on extraction pad");
    assert!(saw_sweep, "must micro-sweep after >= 3.0 s motionless on extraction pad");
}

#[test]
fn extraction_pad_walks_inward_from_1_9m_and_runs_monotonic_expanding_spiral_without_reset() {
    let mut ctrl = PrecisionArrivalController::new();
    let goal = [10.0, 0.0, 0.0];
    let path = straight_path([0.0, 0.0, 0.0], goal);
    let inp = ArrivalInput {
        stop_goal: Some(goal),
        target_kind: ArrivalTargetKind::ExtractionPad,
        interact_radius_m: 0.0, // uses tightened EXTRACTION_PAD_RADIUS_M = 0.65 m
        combat_target: None,
        combat_owns_camera: false,
    };

    // 1. At 1.9 m from extraction marker, controller walks inward (never freezes at old 2.2 m).
    let mut st = AgentState::new_grounded([8.1, 0.0, 0.0]);
    let dt = 1.0 / 60.0;
    for _ in 0..45 {
        let dec = eval_single(&mut ctrl, &st, &path, None, &[], &inp, dt)
            .expect("must stay active during extraction approach");
        let dist = (goal[0] - st.pos[0]).hypot(goal[2] - st.pos[2]);
        if dist > 0.65 {
            assert_eq!(dec.directive.reason, "precision_sprint_approach");
            assert!(dec.directive.move_dir_xz[0] > 0.95);
            assert!(!dec.hold_keys_released);
            st.pos[0] += dec.directive.move_dir_xz[0] * 4.0 * dt;
            st.pos[2] += dec.directive.move_dir_xz[1] * 4.0 * dt;
        } else {
            break;
        }
    }
    let settled_dist = (goal[0] - st.pos[0]).hypot(goal[2] - st.pos[2]);
    assert!(
        settled_dist <= 0.65,
        "must walk inward to <= 0.65 m, stopped at {settled_dist:.3} m"
    );

    // 2. Stationary inside 0.65 m for 1.5 s holds first, then triggers spiral sweep right around 1.5 s.
    st.vel = [0.0; 3];
    let mut sweep_started_s = None;
    for tick in 0..120 {
        let dec = eval_single(&mut ctrl, &st, &path, None, &[], &inp, dt)
            .expect("must remain active on extraction pad");
        if dec.directive.reason == "precision_extraction_sweep" {
            sweep_started_s = Some((tick + 1) as f32 * dt);
            break;
        }
        assert_eq!(dec.directive.reason, "precision_interact_hold");
    }
    let t_start = sweep_started_s.expect("spiral sweep must activate right after 1.5 s hold");
    assert!(
        (1.45..=1.65).contains(&t_start),
        "expected spiral sweep activation at ~1.5 s, got {t_start:.3} s"
    );

    // 3. Follow the emitted spiral sweep motion for 5.0 s: stepping past 0.65 m must NEVER reset
    //    the sweep, must cover all 4 quadrants around the marker, and must stay within ±2.5 m (+margin).
    let mut quadrants_visited = [false; 4];
    let mut max_radius_m = 0.0f32;
    let mut saw_past_065 = false;
    for tick in 0..300 {
        let dec = eval_single(&mut ctrl, &st, &path, None, &[], &inp, dt)
            .expect("must stay in active extraction sweep");
        assert_eq!(
            dec.directive.reason, "precision_extraction_sweep",
            "spiral sweep reset unexpectedly at tick {tick} (pos={:?})",
            st.pos
        );
        assert!(!dec.hold_keys_released);
        // Integrate walking speed (4.5 m/s) along commanded sweep direction.
        let step_v = 4.5f32;
        st.pos[0] += dec.directive.move_dir_xz[0] * step_v * dt;
        st.pos[2] += dec.directive.move_dir_xz[1] * step_v * dt;
        st.vel = [dec.directive.move_dir_xz[0] * step_v, 0.0, dec.directive.move_dir_xz[1] * step_v];

        let rx = st.pos[0] - goal[0];
        let rz = st.pos[2] - goal[2];
        let r = rx.hypot(rz);
        max_radius_m = max_radius_m.max(r);
        if r > 0.75 {
            saw_past_065 = true;
            let q = match (rx >= 0.0, rz >= 0.0) {
                (true, true) => 0,
                (false, true) => 1,
                (false, false) => 2,
                (true, false) => 3,
            };
            quadrants_visited[q] = true;
        }
        assert!(
            r <= 2.85,
            "spiral sweep drifted beyond ±2.5 m pad envelope (r={r:.3} m at tick {tick})"
        );
    }

    assert!(saw_past_065, "spiral sweep must step outward past 0.65 m");
    assert!(
        max_radius_m >= 1.8 && max_radius_m <= 2.85,
        "expanding spiral must reach ~2.0..2.5 m radius around marker, got max_r={max_radius_m:.2} m"
    );
    assert!(
        quadrants_visited.iter().all(|&v| v),
        "expanding spiral must sweep across all 4 quadrants monotonically, visited={quadrants_visited:?}"
    );
}

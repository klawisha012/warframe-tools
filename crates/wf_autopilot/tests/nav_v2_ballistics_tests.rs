use wf_autopilot::nav_v2::predict_impact_point;

#[test]
fn predict_impact_point_matches_exact_parabola_touchdown_and_rejects_unreachable() {
    let g = 19.6f32;

    // 1. Level ground arc: y0 = 0, vy = 9.8 => t = 2 * 9.8 / 19.6 = 1.0 s.
    let pred = predict_impact_point([2.0, 0.0, -3.0], [12.5, 9.8, 24.0], 0.0, g)
        .expect("upward arc from target_y must land back at target_y");
    assert!((pred.time_to_y_s - 1.0).abs() < 1e-4, "t={}", pred.time_to_y_s);
    assert!((pred.landing_xz[0] - 14.5).abs() < 1e-3, "x={}", pred.landing_xz[0]);
    assert!((pred.landing_xz[1] - 21.0).abs() < 1e-3, "z={}", pred.landing_xz[1]);

    // 2. Jumping up onto a higher ledge (target_y = 2.0): downward crossing is the later root.
    // y(t) = 0 + 10*t - 9.8*t^2 = 2.0 => t = (10 + sqrt(100 - 78.4)) / 19.6 = (10 + 4.64758) / 19.6 = 0.747326 s.
    let expected_t = (10.0f32 + (100.0f32 - 4.0 * 9.8 * 2.0).sqrt()) / g;
    let ledge = predict_impact_point([0.0, 0.0, 0.0], [0.0, 10.0, 20.0], 2.0, g)
        .expect("apex 2.55 m clears 2.0 m ledge");
    assert!((ledge.time_to_y_s - expected_t).abs() < 1e-4);
    assert!((ledge.landing_xz[1] - 20.0 * expected_t).abs() < 1e-3);

    // 3. Descending from elevated platform (no catastrophic cancellation for large negative vy).
    // y0 = 5.0, vy = -8.0, target_y = 0.0 => 9.8*t^2 + 8*t - 5 = 0 => t = (-8 + sqrt(64 + 196)) / 19.6.
    let expected_drop_t = (-8.0f32 + (64.0f32 + 196.0).sqrt()) / g;
    let drop = predict_impact_point([1.0, 5.0, 2.0], [6.0, -8.0, -4.0], 0.0, g)
        .expect("falling above target_y must intersect");
    assert!((drop.time_to_y_s - expected_drop_t).abs() < 1e-4);
    assert!((drop.landing_xz[0] - (1.0 + 6.0 * expected_drop_t)).abs() < 1e-3);
    assert!((drop.landing_xz[1] - (2.0 - 4.0 * expected_drop_t)).abs() < 1e-3);

    // 4. Unreachable higher ledge (apex 1.27 m < 3.0 m) and already below while falling -> None.
    assert!(predict_impact_point([0.0, 0.0, 0.0], [10.0, 5.0, 0.0], 3.0, g).is_none());
    assert!(predict_impact_point([0.0, -1.0, 0.0], [10.0, -3.0, 0.0], 0.0, g).is_none());
    assert!(predict_impact_point([0.0, 1.0, 0.0], [0.0, 0.0, 0.0], 0.0, 0.0).is_none());
}

use wf_autopilot::nav_v2::{ImpulseCalibrator, ImpulseKind, ImpulseObservation};
use wf_spatial::physics::PhysicsModel;

#[test]
fn impulse_calibrator_converges_in_five_clean_samples_and_filters_dirty_ones() {
    let base = PhysicsModel {
        bj_vh: 21.0,
        bj_vv: 5.2,
        bj_pitch_vv: 9.0,
        air_roll_boost: 5.5,
        ..PhysicsModel::default()
    };
    let mut cal = ImpulseCalibrator::new(base);
    assert_eq!(cal.sample_count(), 0);
    assert_eq!(cal.calibrated_model().bj_vh, 21.0);

    // Dirty samples (wall contact, updraft, narrow clearance, out-of-window elapsed_s) must be rejected.
    let target_vy0 = (2.0f32 * base.gravity * 4.8).sqrt(); // +4.8 m apex => 13.717 m/s
    let dt = 0.12f32;
    let clean_vh = 36.0 * (-base.air_drag * dt).exp();
    let clean_vy = target_vy0 - base.gravity * dt;

    let base_obs = ImpulseObservation {
        kind: ImpulseKind::BulletJump,
        pitch_rad: 0.04,
        elapsed_s: dt,
        measured_vh: clean_vh * 0.04f32.cos(),
        measured_vy: clean_vy,
        clearance_m: 1.4,
        wall_contact: false,
        in_updraft: false,
    };

    assert!(!cal.observe(ImpulseObservation { wall_contact: true, ..base_obs }));
    assert!(!cal.observe(ImpulseObservation { in_updraft: true, ..base_obs }));
    assert!(!cal.observe(ImpulseObservation { clearance_m: 0.50, ..base_obs }));
    assert!(!cal.observe(ImpulseObservation { elapsed_s: 0.03, ..base_obs }));
    assert!(!cal.observe(ImpulseObservation { elapsed_s: 0.30, ..base_obs }));
    assert_eq!(cal.sample_count(), 0);
    assert_eq!(cal.calibrated_model().bj_vh, 21.0);

    // Feed 5 clean observations from a 36 m/s, +4.8 m apex build.
    for _ in 0..5 {
        assert!(cal.observe(base_obs));
    }
    assert_eq!(cal.sample_count(), 5);
    let m = cal.calibrated_model();
    assert!(
        (m.bj_vh - 36.0).abs() < 0.75,
        "bj_vh must converge within 5 samples to ~36 m/s, got {}",
        m.bj_vh
    );
    let launch_v = m.bj_launch([0.0, 1.0], 0.04);
    let apex_h = launch_v[1] * launch_v[1] / (2.0 * m.gravity);
    assert!(
        (apex_h - 4.8).abs() < 0.25,
        "calibrated apex must converge to ~4.8 m within 5 samples, got {apex_h:.3} m (vy={:.2})",
        launch_v[1]
    );

    // Steep pitch observation identifies bj_pitch_vv, AirRoll updates air_roll_boost, reset restores base.
    let steep_pitch = 0.65f32;
    let steep_vy0 = m.bj_vv + 15.0 * steep_pitch.sin();
    for _ in 0..4 {
        assert!(cal.observe(ImpulseObservation {
            kind: ImpulseKind::BulletJump,
            pitch_rad: steep_pitch,
            elapsed_s: dt,
            measured_vh: 36.0 * steep_pitch.cos() * (-base.air_drag * dt).exp(),
            measured_vy: steep_vy0 - base.gravity * dt,
            clearance_m: 1.5,
            wall_contact: false,
            in_updraft: false,
        }));
    }
    assert!(
        cal.calibrated_model().bj_pitch_vv > 12.0,
        "steep observations should lift bj_pitch_vv, got {}",
        cal.calibrated_model().bj_pitch_vv
    );

    let roll_vh = (36.0 + 11.0) * (-base.air_drag * dt).exp();
    for _ in 0..3 {
        assert!(cal.observe(ImpulseObservation {
            kind: ImpulseKind::AirRoll,
            pitch_rad: 0.0,
            elapsed_s: dt,
            measured_vh: roll_vh,
            measured_vy: 0.0,
            clearance_m: 1.5,
            wall_contact: false,
            in_updraft: false,
        }));
    }
    assert!(
        cal.calibrated_model().air_roll_boost > 8.5,
        "air_roll_boost should adapt upward, got {}",
        cal.calibrated_model().air_roll_boost
    );

    // Extreme outlier gets clamped safely.
    assert!(cal.observe(ImpulseObservation {
        kind: ImpulseKind::BulletJump,
        pitch_rad: 0.0,
        elapsed_s: 0.10,
        measured_vh: 250.0,
        measured_vy: 100.0,
        clearance_m: 2.0,
        wall_contact: false,
        in_updraft: false,
    }));
    let clamped = cal.calibrated_model();
    assert!(clamped.bj_vh <= 46.0 && clamped.bj_vv <= 18.0);

    cal.reset(base);
    assert_eq!(cal.sample_count(), 0);
    assert_eq!(cal.calibrated_model(), base);
}

use wf_autopilot::nav_v2::{solve_ballistic_pitch, LintelConstraint};

fn eval_bj_height_at(dxz: f32, pitch: f32, model: &PhysicsModel) -> (f32, f32) {
    let v0 = model.bj_launch([0.0, 1.0], pitch);
    let vh = v0[2];
    let vy = v0[1];
    let t = dxz / vh;
    let y = vy * t - 0.5 * model.gravity * t * t;
    let apex = vy * vy / (2.0 * model.gravity);
    (y, apex)
}

#[test]
fn solve_ballistic_pitch_threads_doorway_lintel_and_rejects_impossible_arcs() {
    let std_model = PhysicsModel {
        bj_vh: 21.0,
        bj_vv: 5.2,
        bj_pitch_vv: 9.0,
        ..PhysicsModel::default()
    };
    let fast_model = PhysicsModel {
        bj_vh: 36.0,
        bj_vv: (2.0f32 * 19.6 * 4.8).sqrt(), // +4.8 m apex at flat pitch
        bj_pitch_vv: 9.0,
        ..PhysicsModel::default()
    };
    let doorway = LintelConstraint {
        dist_xz_m: 4.0,
        lintel_h_m: 2.4,
        capsule_head_margin_m: 1.25,
    };

    // 1. Standard 21 m/s build reaching 14 m flat through a 2.4 m doorway lintel 4 m ahead.
    let theta_std = solve_ballistic_pitch(14.0, 0.0, 4.0, Some(doorway), &std_model)
        .expect("standard build must thread 2.4 m doorway for 14 m target");
    let (y_end, apex_std) = eval_bj_height_at(14.0, theta_std, &std_model);
    let (y_door, _) = eval_bj_height_at(4.0, theta_std, &std_model);
    assert!(y_end.abs() < 1e-3, "y(14)={y_end}");
    assert!(y_door + doorway.capsule_head_margin_m <= doorway.lintel_h_m + 1e-3, "y_door={y_door}");
    assert!(apex_std + doorway.capsule_head_margin_m < 4.0, "apex={apex_std}");

    // 2. High-speed 36 m/s, +4.8 m apex build: flat pitch clips the 2.4 m lintel, so solver
    // must pick a negative pitch that threads the lintel and lands on (20.0, 0.0).
    let (y_door_flat, _) = eval_bj_height_at(4.0, 0.0, &fast_model);
    assert!(
        y_door_flat + doorway.capsule_head_margin_m > doorway.lintel_h_m,
        "sanity check: flat launch on fast build must clip 2.4 m lintel"
    );
    let theta_fast = solve_ballistic_pitch(20.0, 0.0, 4.0, Some(doorway), &fast_model)
        .expect("fast build must find negative pitch threading 2.4 m lintel");
    assert!(theta_fast < 0.0, "expected negative pitch, got {theta_fast}");
    let (y_end_fast, apex_fast) = eval_bj_height_at(20.0, theta_fast, &fast_model);
    let (y_door_fast, _) = eval_bj_height_at(4.0, theta_fast, &fast_model);
    assert!(y_end_fast.abs() < 1e-3, "y(20)={y_end_fast}");
    assert!(
        y_door_fast + doorway.capsule_head_margin_m <= doorway.lintel_h_m + 1e-3,
        "y_door={y_door_fast}"
    );
    assert!(apex_fast + doorway.capsule_head_margin_m < 4.0, "apex={apex_fast}");

    // 3. Elevated balcony climb (+3.0 m at 8.0 m ahead) under tall ceiling.
    let theta_up = solve_ballistic_pitch(8.0, 3.0, 8.0, None, &std_model)
        .expect("21 m/s build can climb +3 m ledge at 8 m");
    assert!(theta_up > 0.0);
    let (y_ledge, apex_up) = eval_bj_height_at(8.0, theta_up, &std_model);
    assert!((y_ledge - 3.0).abs() < 1e-3, "y(8)={y_ledge}");
    assert!(apex_up + 1.25 < 8.0);

    // 4. Short flat jump hitting the bj_launch vy=2.2 floor regime still solves cleanly.
    let theta_short = solve_ballistic_pitch(5.0, 0.0, 4.0, Some(doorway), &std_model)
        .expect("5 m flat arc in vy=2.2 floor regime must solve");
    assert!(theta_short < 0.0);
    let (y_short, _) = eval_bj_height_at(5.0, theta_short, &std_model);
    assert!(y_short.abs() < 1e-3, "y(5)={y_short}");

    // 5. Impossible arcs must return None.
    assert!(
        solve_ballistic_pitch(45.0, 0.0, 6.0, Some(doorway), &fast_model).is_none(),
        "45 m shot cannot stay under 2.4 m doorway lintel 4 m ahead"
    );
    assert!(
        solve_ballistic_pitch(12.0, 0.0, 1.85, None, &std_model).is_none(),
        "low 1.85 m vent ceiling rejects BJ"
    );
    assert!(
        solve_ballistic_pitch(8.0, 6.5, 10.0, None, &std_model).is_none(),
        "+6.5 m balcony exceeds 21 m/s max apex"
    );
    assert!(
        solve_ballistic_pitch(4.0, 0.0, 4.0, Some(doorway), &fast_model).is_none(),
        "4 m flat landing is shorter than minimum fast-build arc"
    );
}

use wf_autopilot::nav_v2::sweep_parabolic_tube;
use wf_spatial::landscape::LandscapeGeometryBuilder;
use wf_spatial::physx::{Capsule, DynamicObstacle, DynamicObstacleKind};

#[test]
fn sweep_parabolic_tube_catches_overhead_cornice_clears_ramp_and_respects_dynamics() {
    let std_model = PhysicsModel {
        bj_vh: 21.0,
        bj_vv: 5.2,
        bj_pitch_vv: 9.0,
        ..PhysicsModel::default()
    };
    let fast_model = PhysicsModel {
        bj_vh: 36.0,
        bj_vv: (2.0f32 * 19.6 * 4.8).sqrt(),
        bj_pitch_vv: 9.0,
        ..PhysicsModel::default()
    };

    // 1. Corridor with an overhead cornice at z in [5.5, 6.5], y in [2.35, 4.5]:
    //    a flat straight-line sweep at y = 0.0 (head 1.15 m) or y = 0.55 (head 1.70 m) misses it,
    //    but the fast parabolic arc rises into the cornice and MUST be caught.
    let mut cornice_b = LandscapeGeometryBuilder::new();
    cornice_b.add_static_box([-3.0, -0.5, -2.0], [3.0, 0.0, 20.0]); // floor
    cornice_b.add_static_box([-3.0, 4.5, -2.0], [3.0, 5.0, 20.0]); // tall ceiling
    cornice_b.add_static_box([-3.0, 2.35, 5.5], [3.0, 4.5, 6.5]); // overhead cornice / lintel
    let cornice_geom = cornice_b.build();

    let cap = Capsule { radius: 0.36, height: 1.15 };
    assert!(
        cornice_geom.capsule_sweep([0.0, 0.0, 0.0], [0.0, 0.0, 12.0], cap).is_none(),
        "sanity check: flat straight-line sweep misses the overhead cornice"
    );
    assert!(
        cornice_geom.capsule_sweep([0.0, 0.55, 0.0], [0.0, 0.55, 12.0], cap).is_none(),
        "sanity check: lifted flat sweep also misses the 2.35 m cornice"
    );

    let hit_cornice =
        sweep_parabolic_tube([0.0, 0.0, 0.0], 0.0, 0.05, &fast_model, 0.45, Some(&cornice_geom), &[]);
    assert!(!hit_cornice.clear, "parabolic tube must catch the overhead cornice");
    assert!(hit_cornice.hit_t_s.is_some());
    assert!(
        hit_cornice.clear_dist_xz_m < 5.6 && hit_cornice.clear_dist_xz_m > 2.5,
        "expected hit before cornice z=5.5, got clear_dist_xz_m={}",
        hit_cornice.clear_dist_xz_m
    );

    // Same cornice cleared by a low-pitch standard launch whose apex stays under 2.35 - 1.15 = 1.20 m.
    let clear_cornice =
        sweep_parabolic_tube([0.0, 0.0, 0.0], 0.0, -0.10, &std_model, 0.40, Some(&cornice_geom), &[]);
    assert!(
        clear_cornice.clear && clear_cornice.hit_t_s.is_none(),
        "low arc must thread under 2.35 m cornice, got {clear_cornice:?}"
    );
    assert!(clear_cornice.clear_dist_xz_m > 8.0);

    // 2. Gentle upward ramp from (z=2, y=0) to (z=10, y=1.1):
    //    a flat straight line clips the ramp, while the parabolic BulletJump vaults cleanly over it.
    let mut ramp_b = LandscapeGeometryBuilder::new();
    ramp_b.add_static_box([-3.0, -0.5, -2.0], [3.0, 0.0, 2.0]);
    ramp_b.add_static_mesh(vec![
        [[-3.0, 0.0, 2.0], [3.0, 0.0, 2.0], [3.0, 1.1, 10.0]],
        [[-3.0, 0.0, 2.0], [3.0, 1.1, 10.0], [-3.0, 1.1, 10.0]],
    ]);
    ramp_b.add_static_box([-3.0, 0.6, 10.0], [3.0, 1.1, 18.0]);
    let ramp_geom = ramp_b.build();

    assert!(
        ramp_geom.capsule_sweep([0.0, 0.0, 0.0], [0.0, 0.0, 10.0], cap).is_some(),
        "sanity check: flat straight line must clip the rising ramp"
    );
    let over_ramp =
        sweep_parabolic_tube([0.0, 0.0, 0.0], 0.0, 0.25, &std_model, 0.50, Some(&ramp_geom), &[]);
    assert!(
        over_ramp.clear && over_ramp.hit_t_s.is_none(),
        "parabolic tube must clear gentle ramp cleanly, got {over_ramp:?}"
    );
    assert!(over_ramp.clear_dist_xz_m > 9.5);
    assert!(over_ramp.apex_y_m > 1.2);

    // 3. Dynamic obstacles: DoorLeaf passable, TallPillar and PopUpBarrier blocking.
    let mut hall_b = LandscapeGeometryBuilder::new();
    hall_b.add_static_box([-3.0, -0.5, -2.0], [3.0, 0.0, 20.0]);
    hall_b.add_static_box([-3.0, 6.0, -2.0], [3.0, 6.5, 20.0]);
    let hall_geom = hall_b.build();

    let door = DynamicObstacle {
        lo: [-1.5, 0.0, 5.0],
        hi: [1.5, 2.8, 5.3],
        kind: DynamicObstacleKind::DoorLeaf,
        pose: None,
        shape: None,
    };
    let door_out =
        sweep_parabolic_tube([0.0, 0.0, 0.0], 0.0, 0.05, &std_model, 0.45, Some(&hall_geom), &[door]);
    assert!(door_out.clear && door_out.hit_t_s.is_none(), "DoorLeaf must be passable");

    let pillar = DynamicObstacle {
        lo: [-0.8, 0.0, 6.0],
        hi: [0.8, 4.5, 6.8],
        kind: DynamicObstacleKind::TallPillar,
        pose: None,
        shape: None,
    };
    let pillar_out = sweep_parabolic_tube(
        [0.0, 0.0, 0.0],
        0.0,
        0.05,
        &std_model,
        0.45,
        Some(&hall_geom),
        &[pillar],
    );
    assert!(!pillar_out.clear && pillar_out.hit_t_s.is_some());
    assert!(pillar_out.clear_dist_xz_m < 6.0);

    let barrier = DynamicObstacle {
        lo: [-1.0, 0.0, 2.5],
        hi: [1.0, 1.4, 3.0],
        kind: DynamicObstacleKind::PopUpBarrier,
        pose: None,
        shape: None,
    };
    let barrier_out = sweep_parabolic_tube(
        [0.0, 0.0, 0.0],
        0.0,
        0.0,
        &std_model,
        0.45,
        Some(&hall_geom),
        &[barrier],
    );
    assert!(
        !barrier_out.clear && barrier_out.hit_t_s.is_some() && barrier_out.clear_dist_xz_m < 2.6,
        "PopUpBarrier in low arc path must block, got {barrier_out:?}"
    );
}

#[test]
fn calibrated_build_composes_pitch_solver_parabolic_sweep_and_impact_prediction() {
    let base = PhysicsModel {
        bj_vh: 21.0,
        bj_vv: 5.2,
        bj_pitch_vv: 9.0,
        ..PhysicsModel::default()
    };
    let mut cal = ImpulseCalibrator::new(base);

    // Calibrate to a 36 m/s, +4.8 m apex build + boosted DoubleJump.
    let dt = 0.10f32;
    let vy0_fast = (2.0f32 * base.gravity * 4.8).sqrt();
    for _ in 0..5 {
        assert!(cal.observe(ImpulseObservation {
            kind: ImpulseKind::BulletJump,
            pitch_rad: 0.0,
            elapsed_s: dt,
            measured_vh: 36.0 * (-base.air_drag * dt).exp(),
            measured_vy: vy0_fast - base.gravity * dt,
            clearance_m: 1.5,
            wall_contact: false,
            in_updraft: false,
        }));
    }
    assert!(cal.observe(ImpulseObservation {
        kind: ImpulseKind::DoubleJump,
        pitch_rad: 0.0,
        elapsed_s: dt,
        measured_vh: 15.0,
        measured_vy: 11.0 - base.gravity * dt,
        clearance_m: 1.5,
        wall_contact: false,
        in_updraft: false,
    }));
    let calibrated = cal.calibrated_model();
    assert!(calibrated.double_jump_vv > 9.5);

    // Corridor along +X (yaw = +pi/2) with a 2.4 m doorway lintel 4 m ahead (x in [3.8, 4.2]).
    let yaw = std::f32::consts::FRAC_PI_2;
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -3.0], [26.0, 0.0, 3.0]); // floor
    b.add_static_box([-2.0, 4.2, -3.0], [26.0, 4.7, 3.0]); // ceiling
    b.add_static_box([3.8, 2.4, -3.0], [4.2, 4.2, 3.0]); // doorway lintel at x = 4.0 m
    let geom = b.build();

    let doorway = LintelConstraint {
        dist_xz_m: 4.0,
        lintel_h_m: 2.4,
        capsule_head_margin_m: 1.25,
    };
    let pitch = solve_ballistic_pitch(20.0, 0.0, 4.2, Some(doorway), &calibrated)
        .expect("calibrated fast build must solve doorway-threading pitch");
    assert!(pitch < 0.0);

    let launch_v = calibrated.bj_launch([yaw.sin(), yaw.cos()], pitch);
    let impact = predict_impact_point([0.0, 0.0, 0.0], launch_v, 0.0, calibrated.gravity)
        .expect("launch parabola must have a downward touchdown");
    assert!(
        (impact.landing_xz[0] - 20.0).abs() < 0.05 && impact.landing_xz[1].abs() < 1e-3,
        "impact landing must match solver target (20, 0), got {:?}",
        impact.landing_xz
    );

    // Sweep up to just before touchdown: must clear the doorway lintel at x = 4.0 m cleanly.
    let tube = sweep_parabolic_tube(
        [0.0, 0.0, 0.0],
        yaw,
        pitch,
        &calibrated,
        impact.time_to_y_s * 0.90,
        Some(&geom),
        &[],
    );
    assert!(
        tube.clear && tube.hit_t_s.is_none(),
        "solved pitch must thread the 3D doorway lintel in sweep_parabolic_tube, got {tube:?}"
    );
}

use std::f32::consts::FRAC_PI_2;

use wf_autopilot::nav_v2::{
    plan_parkour_chain, CorridorDpConfig, ParabolicArcChecker, ParkourPhase,
};
use wf_autopilot::{AgentState, TasAction};
use wf_spatial::local_3d::Local3DPath;
use wf_spatial::navmesh::{CorridorEdgeKind, CorridorSegment};
use wf_spatial::physics::PhysicsModel;

struct AlwaysClearChecker;

impl ParabolicArcChecker for AlwaysClearChecker {
    fn is_arc_clear(
        &self,
        _start: [f32; 3],
        _yaw: f32,
        _pitch: f32,
        _model: &PhysicsModel,
        _t_max_s: f32,
    ) -> bool {
        true
    }
}

fn make_path(pts: Vec<[f32; 3]>, segments: Vec<CorridorSegment>) -> Local3DPath {
    let jumps = segments
        .iter()
        .map(|s| matches!(s.edge_kind, CorridorEdgeKind::Parkour(_)))
        .collect();
    Local3DPath {
        pts,
        jumps,
        segments,
        reached_goal: true,
        partial: false,
        expanded_nodes: 0,
        compute_us: 0,
    }
}

fn seg_walk(width: f32, ceil_h: f32, turn_angle_rad: f32) -> CorridorSegment {
    CorridorSegment {
        portal_width_m: width,
        ceiling_h_m: ceil_h,
        turn_angle_rad,
        edge_kind: CorridorEdgeKind::Walk,
        link_user_id: None,
    }
}

#[test]
fn straight_hall_selects_bullet_jump_and_air_roll_chain_faster_than_sprint() {
    let path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 36.0]],
        vec![seg_walk(4.0, 4.0, 0.0)],
    );
    let mut state = AgentState::new_grounded([0.0, 0.0, 0.0]);
    state.vel = [0.0, 0.0, 7.5];
    let model = PhysicsModel::default();
    let cfg = CorridorDpConfig::default();

    let plan = plan_parkour_chain(
        &state,
        &path,
        0,
        &model,
        None,
        false,
        &AlwaysClearChecker,
        &cfg,
    )
    .expect("expected a parkour chain plan on a 36 m straight hall");

    assert!(!plan.steps.is_empty());
    assert!(
        plan.steps
            .iter()
            .any(|s| matches!(s.action, TasAction::BulletJump { .. })),
        "expected BulletJump in straight hall plan: {:?}",
        plan.steps
    );
    assert!(
        plan.steps
            .iter()
            .any(|s| matches!(s.action, TasAction::AirRoll { .. })),
        "expected AirRoll chain in straight hall plan: {:?}",
        plan.steps
    );
    let sprint_time = 36.0 / model.sprint_speed;
    assert!(
        plan.total_time_s < sprint_time * 0.55,
        "expected parkour chain ({:.2}s) much faster than sprint ({:.2}s)",
        plan.total_time_s,
        sprint_time
    );

    // Contiguous station coverage from 0 to 36 m.
    assert!((plan.steps[0].start_s_m - 0.0).abs() < 1e-4);
    assert!((plan.steps.last().unwrap().end_s_m - 36.0).abs() < 0.2);
    for w in plan.steps.windows(2) {
        assert!(
            (w[0].end_s_m - w[1].start_s_m).abs() < 1e-4,
            "non-contiguous steps: {:?} -> {:?}",
            w[0],
            w[1]
        );
        assert!(w[0].expected_dt_s > 0.0);
    }
    assert_eq!(plan.steps[0].next_phase, ParkourPhase::AirAfterBj);
}

/// Parabolic arc checker simulating a physical overhead lintel at `z in [z_lo, z_hi]` with
/// underside height `lintel_h_m`.
struct LintelArcChecker {
    z_lo: f32,
    z_hi: f32,
    lintel_h_m: f32,
}

impl ParabolicArcChecker for LintelArcChecker {
    fn is_arc_clear(
        &self,
        start: [f32; 3],
        yaw: f32,
        pitch: f32,
        model: &PhysicsModel,
        t_max_s: f32,
    ) -> bool {
        let dir = [yaw.sin(), yaw.cos()];
        let v0 = model.bj_launch(dir, pitch);
        let steps = 16;
        for s in 1..=steps {
            let t = t_max_s * (s as f32 / steps as f32);
            let z = start[2] + v0[2] * t;
            let y = start[1] + v0[1] * t - 0.5 * model.gravity * t * t;
            if z >= self.z_lo && z <= self.z_hi && y + 1.75 > self.lintel_h_m {
                return false;
            }
        }
        true
    }
}

#[test]
fn low_doorway_lintel_at_4m_selects_ground_roll_then_bullet_jump_air_roll() {
    let path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 4.0], [0.0, 0.0, 34.0]],
        vec![seg_walk(4.0, 4.0, 0.0), seg_walk(4.0, 4.0, 0.0)],
    );
    let mut state = AgentState::new_grounded([0.0, 0.0, 0.0]);
    state.vel = [0.0, 0.0, 7.5];
    let model = PhysicsModel::default();
    let cfg = CorridorDpConfig::default();
    let checker = LintelArcChecker {
        z_lo: 3.7,
        z_hi: 4.5,
        lintel_h_m: 2.00,
    };

    let plan = plan_parkour_chain(&state, &path, 0, &model, None, false, &checker, &cfg)
        .expect("expected valid plan under 4 m lintel");

    assert!(
        matches!(plan.steps[0].action, TasAction::GroundRoll { .. }),
        "expected GroundRoll under 4 m lintel, got steps: {:?}",
        plan.steps
    );
    assert!(
        !plan.steps.iter().any(|s| {
            matches!(s.action, TasAction::BulletJump { .. }) && s.start_s_m < 4.0
        }),
        "must not fire BulletJump into lintel at 4 m: {:?}",
        plan.steps
    );

    let bj_idx = plan
        .steps
        .iter()
        .position(|s| matches!(s.action, TasAction::BulletJump { .. }))
        .expect("expected BulletJump immediately after clearing lintel");
    assert_eq!(
        bj_idx, 1,
        "expected BulletJump immediately after GroundRoll, got {:?}",
        plan.steps
    );
    assert!(
        matches!(
            plan.steps.get(bj_idx + 1).map(|s| s.action),
            Some(TasAction::AirRoll { .. })
        ),
        "expected AirRoll chained immediately after BulletJump: {:?}",
        plan.steps
    );
}

#[test]
fn low_doorway_segment_metadata_selects_ground_roll_then_bullet_jump_air_roll() {
    let doorway = CorridorSegment {
        portal_width_m: 2.2,
        ceiling_h_m: 2.30,
        turn_angle_rad: 0.0,
        edge_kind: CorridorEdgeKind::Doorway,
        link_user_id: None,
    };
    let path = make_path(
        vec![
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 3.8],
            [0.0, 0.0, 4.4],
            [0.0, 0.0, 34.4],
        ],
        vec![seg_walk(4.0, 4.0, 0.0), doorway, seg_walk(4.0, 4.0, 0.0)],
    );
    let mut state = AgentState::new_grounded([0.0, 0.0, 0.0]);
    state.vel = [0.0, 0.0, 7.5];
    let model = PhysicsModel::default();
    let cfg = CorridorDpConfig::default();

    let plan = plan_parkour_chain(
        &state,
        &path,
        0,
        &model,
        None,
        false,
        &AlwaysClearChecker,
        &cfg,
    )
    .expect("expected valid plan through doorway metadata");

    assert!(
        matches!(plan.steps[0].action, TasAction::GroundRoll { .. }),
        "expected GroundRoll under doorway segment, got: {:?}",
        plan.steps
    );
    assert!(
        !plan.steps.iter().any(|s| {
            matches!(s.action, TasAction::BulletJump { .. }) && s.start_s_m < 4.0
        }),
        "must not fire BulletJump into doorway lintel: {:?}",
        plan.steps
    );
    let bj_idx = plan
        .steps
        .iter()
        .position(|s| matches!(s.action, TasAction::BulletJump { .. }))
        .expect("expected BulletJump after doorway");
    assert!(
        matches!(
            plan.steps.get(bj_idx + 1).map(|s| s.action),
            Some(TasAction::AirRoll { .. })
        ),
        "expected AirRoll chained after BulletJump: {:?}",
        plan.steps
    );
}

/// Simulates the outer far wall (`z >= far_wall_z`) of an L-corridor turning from +Z to +X.
struct LCornerWallChecker {
    far_wall_z: f32,
}

impl ParabolicArcChecker for LCornerWallChecker {
    fn is_arc_clear(
        &self,
        start: [f32; 3],
        yaw: f32,
        pitch: f32,
        model: &PhysicsModel,
        t_max_s: f32,
    ) -> bool {
        let dir = [yaw.sin(), yaw.cos()];
        let v0 = model.bj_launch(dir, pitch);
        let steps = 16;
        for s in 1..=steps {
            let t = t_max_s * (s as f32 / steps as f32);
            let drag = if model.air_drag > 1e-4 {
                (1.0 - (-model.air_drag * t).exp()) / model.air_drag
            } else {
                t
            };
            let z = start[2] + v0[2] * drag;
            if z >= self.far_wall_z {
                return false;
            }
        }
        true
    }
}

#[test]
fn calibrated_35ms_model_90deg_wide_corner_at_12m_redirects_with_double_jump_not_wall_slam() {
    let path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 12.0], [30.0, 0.0, 12.0]],
        vec![seg_walk(4.0, 4.0, FRAC_PI_2), seg_walk(4.0, 4.0, 0.0)],
    );
    let mut state = AgentState::new_grounded([0.0, 0.0, 0.0]);
    state.vel = [0.0, 0.0, 7.5];
    let model = PhysicsModel {
        bj_vh: 35.0,
        ..PhysicsModel::default()
    };
    let cfg = CorridorDpConfig::default();
    let checker = LCornerWallChecker { far_wall_z: 14.0 };

    let plan = plan_parkour_chain(&state, &path, 0, &model, None, false, &checker, &cfg)
        .expect("expected valid L-corner plan");

    // Must never launch an unredirected BulletJump straight through the 12 m corner into the far wall.
    for (idx, step) in plan.steps.iter().enumerate() {
        if matches!(step.action, TasAction::BulletJump { .. }) && step.start_s_m < 12.0 {
            assert!(
                step.end_s_m <= 12.1,
                "pre-corner BulletJump must not overshoot corner at 12 m: {:?}",
                plan.steps
            );
            assert!(
                matches!(
                    plan.steps.get(idx + 1).map(|s| s.action),
                    Some(TasAction::DoubleJump { dir }) if dir[0] > 0.85
                ),
                "pre-corner 35 m/s BulletJump must immediately redirect via DoubleJump into +X: {:?}",
                plan.steps
            );
        }
    }

    let has_dj_redirect = plan.steps.iter().any(|s| {
        matches!(s.action, TasAction::DoubleJump { dir } if dir[0] > 0.85)
            && s.start_s_m <= 12.5
            && s.end_s_m >= 12.0
    });
    let has_pre_corner_roll = plan
        .steps
        .iter()
        .any(|s| matches!(s.action, TasAction::GroundRoll { .. }) && s.start_s_m < 12.0);
    assert!(
        has_dj_redirect || has_pre_corner_roll,
        "expected DoubleJump corner redirect or pre-corner GroundRoll: {:?}",
        plan.steps
    );
}

#[test]
fn calibrated_35ms_model_90deg_tight_corner_at_12m_schedules_pre_corner_ground_roll() {
    let path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 12.0], [30.0, 0.0, 12.0]],
        vec![seg_walk(2.0, 4.0, FRAC_PI_2), seg_walk(2.0, 4.0, 0.0)],
    );
    let mut state = AgentState::new_grounded([0.0, 0.0, 0.0]);
    state.vel = [0.0, 0.0, 7.5];
    let model = PhysicsModel {
        bj_vh: 35.0,
        ..PhysicsModel::default()
    };
    let cfg = CorridorDpConfig::default();
    let checker = LCornerWallChecker { far_wall_z: 13.0 };

    let plan = plan_parkour_chain(&state, &path, 0, &model, None, false, &checker, &cfg)
        .expect("expected valid tight L-corner plan");

    assert!(
        !plan
            .steps
            .iter()
            .any(|s| matches!(s.action, TasAction::BulletJump { .. }) && s.start_s_m < 12.0),
        "must not fire 35 m/s BulletJump into tight 12 m corner: {:?}",
        plan.steps
    );
    assert!(
        plan.steps
            .iter()
            .any(|s| matches!(s.action, TasAction::GroundRoll { .. }) && s.start_s_m < 12.0),
        "expected pre-corner GroundRoll before tight 12 m corner: {:?}",
        plan.steps
    );
    assert!(
        plan.steps
            .iter()
            .any(|s| matches!(s.action, TasAction::BulletJump { .. }) && s.start_s_m >= 12.0),
        "expected BulletJump on post-corner straightaway: {:?}",
        plan.steps
    );
}

#[test]
fn parkour_suppressed_emits_zero_bullet_jumps_and_stays_grounded() {
    let path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 36.0]],
        vec![seg_walk(4.0, 4.0, 0.0)],
    );
    let mut state = AgentState::new_grounded([0.0, 0.0, 0.0]);
    state.vel = [0.0, 0.0, 7.5];
    let model = PhysicsModel::default();
    let cfg = CorridorDpConfig::default();

    let plan = plan_parkour_chain(
        &state,
        &path,
        0,
        &model,
        None,
        true,
        &AlwaysClearChecker,
        &cfg,
    )
    .expect("expected grounded fallback plan when parkour_suppressed == true");

    assert!(
        !plan.steps.iter().any(|s| matches!(
            s.action,
            TasAction::BulletJump { .. } | TasAction::AirRoll { .. } | TasAction::DoubleJump { .. }
        )),
        "parkour_suppressed must emit zero air parkour actions: {:?}",
        plan.steps
    );
    assert!(
        plan.steps
            .iter()
            .all(|s| s.next_phase == ParkourPhase::Ground),
        "all steps must stay in Ground phase when suppressed: {:?}",
        plan.steps
    );
}

#[test]
fn low_vent_ceiling_below_1_85m_emits_zero_bullet_jumps_and_uses_slide() {
    let low_vent = CorridorSegment {
        portal_width_m: 1.6,
        ceiling_h_m: 1.60,
        turn_angle_rad: 0.0,
        edge_kind: CorridorEdgeKind::LowVent,
        link_user_id: None,
    };
    let low_ceil_walk = seg_walk(2.0, 1.80, 0.0);
    let path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 15.0], [0.0, 0.0, 30.0]],
        vec![low_vent, low_ceil_walk],
    );
    let mut state = AgentState::new_grounded([0.0, 0.0, 0.0]);
    state.vel = [0.0, 0.0, 7.5];
    let model = PhysicsModel::default();
    let cfg = CorridorDpConfig::default();

    let plan = plan_parkour_chain(
        &state,
        &path,
        0,
        &model,
        None,
        false,
        &AlwaysClearChecker,
        &cfg,
    )
    .expect("expected valid crouched plan in LowVent");

    assert!(
        !plan
            .steps
            .iter()
            .any(|s| matches!(s.action, TasAction::BulletJump { .. })),
        "LowVent (< 1.85 m) must emit zero BulletJump steps: {:?}",
        plan.steps
    );
    assert!(
        plan.steps
            .iter()
            .any(|s| matches!(s.action, TasAction::Slide { .. })),
        "LowVent should prefer crouched Slide over slow crouch-walk: {:?}",
        plan.steps
    );
}

#[test]
fn stop_goal_enforces_braking_envelope_and_grounded_arrival() {
    let path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 20.0]],
        vec![seg_walk(4.0, 4.0, 0.0)],
    );
    let mut state = AgentState::new_grounded([0.0, 0.0, 0.0]);
    state.vel = [0.0, 0.0, 7.5];
    let model = PhysicsModel {
        bj_vh: 35.0,
        ..PhysicsModel::default()
    };
    let cfg = CorridorDpConfig::default();

    // Stop goal at 12 m: a 35 m/s BulletJump would overshoot by >8 m.
    let plan = plan_parkour_chain(
        &state,
        &path,
        0,
        &model,
        Some([0.0, 0.0, 12.0]),
        false,
        &AlwaysClearChecker,
        &cfg,
    )
    .expect("expected valid stop_goal braking plan");

    let last = plan.steps.last().unwrap();
    assert_eq!(last.next_phase, ParkourPhase::Ground);
    assert!(
        (last.end_s_m - 12.0).abs() < 0.25,
        "expected plan to terminate at stop_goal (12 m), got {}",
        last.end_s_m
    );
    assert!(
        last.expected_exit_speed <= 4.5,
        "expected low arrival speed at stop_goal, got {}",
        last.expected_exit_speed
    );
    assert!(
        !plan
            .steps
            .iter()
            .any(|s| matches!(s.action, TasAction::BulletJump { .. })),
        "must not fire 35 m/s BulletJump into a 12 m stop_goal: {:?}",
        plan.steps
    );
}

#[test]
fn full_45m_solve_is_deterministic_and_under_budget() {
    let doorway = CorridorSegment {
        portal_width_m: 2.2,
        ceiling_h_m: 2.30,
        turn_angle_rad: 0.0,
        edge_kind: CorridorEdgeKind::Doorway,
        link_user_id: None,
    };
    let path = make_path(
        vec![
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 4.0],
            [0.0, 0.0, 5.0],
            [0.0, 0.0, 24.0],
            [30.0, 0.0, 24.0],
        ],
        vec![
            seg_walk(4.0, 4.0, 0.0),
            doorway,
            seg_walk(4.0, 4.0, FRAC_PI_2),
            seg_walk(4.0, 4.0, 0.0),
        ],
    );
    let mut state = AgentState::new_grounded([0.0, 0.0, 0.0]);
    state.vel = [0.0, 0.0, 7.5];
    let model = PhysicsModel::default();
    let cfg = CorridorDpConfig::default();

    let baseline = plan_parkour_chain(
        &state,
        &path,
        0,
        &model,
        None,
        false,
        &AlwaysClearChecker,
        &cfg,
    )
    .expect("expected valid 45 m plan");

    assert!(
        (baseline.steps.last().unwrap().end_s_m - 45.0).abs() < 0.25,
        "expected plan clipped to 45 m horizon, got {}",
        baseline.steps.last().unwrap().end_s_m
    );

    let runs = 32usize;
    let t0 = std::time::Instant::now();
    for _ in 0..runs {
        let p = plan_parkour_chain(
            &state,
            &path,
            0,
            &model,
            None,
            false,
            &AlwaysClearChecker,
            &cfg,
        )
        .expect("expected deterministic 45 m plan");
        assert_eq!(p.steps, baseline.steps);
        assert_eq!(p.total_time_s, baseline.total_time_s);
    }
    let avg_us = t0.elapsed().as_micros() as f64 / runs as f64;
    let limit_us = if cfg!(debug_assertions) { 500.0 } else { 100.0 };
    assert!(
        avg_us < limit_us,
        "expected 45 m solve < {limit_us} us, measured {avg_us:.1} us"
    );
}

#[test]
fn mid_air_start_chains_air_roll_and_exhausted_air_lands_cleanly() {
    let path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 30.0]],
        vec![seg_walk(4.0, 4.0, 0.0)],
    );
    let model = PhysicsModel::default();
    let cfg = CorridorDpConfig::default();

    // Airborne after BulletJump: should immediately chain AirRoll.
    let mut air_bj = AgentState::new_grounded([0.0, 0.8, 0.0]);
    air_bj.grounded = false;
    air_bj.air_roll_ok = true;
    air_bj.air_jumps = 1;
    air_bj.vel = [0.0, 2.0, 17.0];

    let plan_air = plan_parkour_chain(
        &air_bj,
        &path,
        0,
        &model,
        None,
        false,
        &AlwaysClearChecker,
        &cfg,
    )
    .expect("expected valid mid-air continuation plan");
    assert!(
        matches!(plan_air.steps[0].action, TasAction::AirRoll { .. }),
        "expected AirRoll first from AirAfterBj start: {:?}",
        plan_air.steps
    );

    // Exhausted air charges: should LandingCancel to Ground then launch again.
    let mut air_spent = air_bj;
    air_spent.air_roll_ok = false;
    air_spent.air_jumps = 0;

    let plan_spent = plan_parkour_chain(
        &air_spent,
        &path,
        0,
        &model,
        None,
        false,
        &AlwaysClearChecker,
        &cfg,
    )
    .expect("expected valid landing plan from spent air state");
    assert!(
        matches!(plan_spent.steps[0].action, TasAction::LandingCancel { .. }),
        "expected LandingCancel first when air charges exhausted: {:?}",
        plan_spent.steps
    );
    assert_eq!(plan_spent.steps[0].next_phase, ParkourPhase::Ground);
}

#[test]
fn degenerate_and_empty_paths_return_none() {
    let state = AgentState::new_grounded([0.0, 0.0, 0.0]);
    let model = PhysicsModel::default();
    let cfg = CorridorDpConfig::default();

    let empty = make_path(vec![], vec![]);
    assert!(plan_parkour_chain(
        &state,
        &empty,
        0,
        &model,
        None,
        false,
        &AlwaysClearChecker,
        &cfg
    )
    .is_none());

    let single = make_path(vec![[0.0, 0.0, 0.0]], vec![]);
    assert!(plan_parkour_chain(
        &state,
        &single,
        0,
        &model,
        None,
        false,
        &AlwaysClearChecker,
        &cfg
    )
    .is_none());

    let tiny = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 0.05]],
        vec![seg_walk(4.0, 4.0, 0.0)],
    );
    assert!(plan_parkour_chain(
        &state,
        &tiny,
        0,
        &model,
        None,
        false,
        &AlwaysClearChecker,
        &cfg
    )
    .is_none());
}

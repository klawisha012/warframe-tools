use wf_autopilot::guards::{GuardOverrideAction, GuardVerdict};
use wf_autopilot::tas_arbiter::SCAN_5;
use wf_autopilot::{
    commitment_duration_s, AgentState, MoveMode, MovementCore, MovementProfile, MovementTickInput,
    RespawnPit, TasAction, TasPhysics, TasPlanner, TasWorldRef,
};
use wf_proto::{FastPose, LocomotionPolicy};
use wf_spatial::landscape::LandscapeGeometryBuilder;

fn open_corridor_geom() -> wf_spatial::physx::Geometry {
    let mut b = LandscapeGeometryBuilder::new();
    // Wide flat floor from z = -10 to z = 120.
    b.add_static_box([-10.0, -0.5, -10.0], [10.0, 0.0, 120.0]);
    b.build()
}

fn default_input<'a>(
    now_ms: u64,
    pos: [f32; 3],
    goal: [f32; 3],
    world: TasWorldRef<'a>,
) -> MovementTickInput<'a> {
    MovementTickInput {
        now_ms,
        dt_s: 0.05,
        pose: FastPose {
            timestamp_ms: now_ms,
            player_pos: pos,
            ..FastPose::default()
        },
        policy: LocomotionPolicy::default(),
        world,
        navmesh: None,
        goal,
        interact_stop: None,
        combat_stop: None,
        close_combat_active: false,
        focused: true,
        attached: true,
        downed: false,
        in_cinematic: false,
    }
}

#[test]
fn disallow_operator_masks_heuristic_in_operator_and_blocks_transference_and_scan5() {
    let geom = open_corridor_geom();
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let mut core = MovementCore::new(MovementProfile::OperatorParkour, TasPhysics::default());
    let mut policy = LocomotionPolicy::default();
    policy.allow_operator = false;

    // Run 30 ticks (1.5 s) stationary with heuristic `pose.in_operator = true` flicker
    // so both normal MPC and EscapeSolver would try to emit TransferenceToggle if unmasked.
    for tick in 0..30u64 {
        let now_ms = tick * 50;
        let mut inp = default_input(now_ms, [0.0, 0.0, 0.0], [0.0, 0.0, 60.0], world);
        inp.policy = policy;
        inp.pose.in_operator = true;
        let dir = core.tick(inp);

        assert!(
            !dir.allow_operator,
            "tick {tick}: directive must preserve allow_operator=false"
        );
        assert_ne!(
            dir.action,
            Some(TasAction::TransferenceToggle),
            "tick {tick}: must NEVER emit TransferenceToggle when allow_operator=false"
        );
        assert_ne!(
            dir.one_shot_scan,
            Some(SCAN_5),
            "tick {tick}: must NEVER emit SCAN_5 when allow_operator=false"
        );
        assert_ne!(
            dir.plan.mode,
            MoveMode::OperatorSling,
            "tick {tick}: heuristic in_operator must be masked so planner never enters OperatorSling"
        );
    }
}

#[test]
fn unfocused_and_detached_enforce_release_all_override() {
    let geom = open_corridor_geom();
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let mut core = MovementCore::new(MovementProfile::UniversalParkour, TasPhysics::default());

    let mut inp = default_input(0, [0.0, 0.0, 0.0], [0.0, 0.0, 60.0], world);
    inp.focused = false;
    let dir = core.tick(inp);
    assert!(!dir.active, "unfocused must set active=false");
    assert_eq!(dir.action, None, "unfocused must release all actions");
    assert_eq!(dir.one_shot_scan, None);
    assert_eq!(dir.hold_ability_scan, None);
    assert!(
        matches!(
            dir.guard_verdict,
            GuardVerdict::Override {
                action: GuardOverrideAction::ReleaseAll,
                ..
            }
        ),
        "expected ReleaseAll override when unfocused, got {:?}",
        dir.guard_verdict
    );

    let mut inp = default_input(50, [0.0, 0.0, 0.0], [0.0, 0.0, 60.0], world);
    inp.attached = false;
    let dir = core.tick(inp);
    assert!(!dir.active, "detached must set active=false");
    assert_eq!(dir.action, None, "detached must release all actions");
    assert!(
        matches!(
            dir.guard_verdict,
            GuardVerdict::Override {
                action: GuardOverrideAction::ReleaseAll,
                ..
            }
        ),
        "expected ReleaseAll override when detached, got {:?}",
        dir.guard_verdict
    );

    let inp = default_input(100, [0.0, 0.0, 0.0], [0.0, 0.0, 60.0], world);
    let dir = core.tick(inp);
    assert!(dir.active, "focused+attached must resume active=true");
    assert!(dir.action.is_some());
}

#[test]
fn respawn_pit_guard_denies_ballistic_and_downgrades_to_sprint_only() {
    let geom = open_corridor_geom();
    let open_world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };

    // Baseline: find the ballistic landing point chosen on an open corridor.
    let mut probe = MovementCore::new(MovementProfile::UniversalParkour, TasPhysics::default());
    let mut landing = None;
    for tick in 0..4u64 {
        let dir = probe.tick(default_input(
            tick * 50,
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 60.0],
            open_world,
        ));
        if matches!(
            dir.action,
            Some(
                TasAction::BulletJump { .. }
                    | TasAction::GroundRoll { .. }
                    | TasAction::AirRoll { .. }
                    | TasAction::GlideRoll { .. }
                    | TasAction::Slide { .. }
            )
        ) {
            landing = dir.plan.trajectory.last().copied();
            break;
        }
    }
    let _landing = landing.expect("baseline open corridor should propose a ballistic maneuver");

    // Place a RespawnPit covering the entire forward landing zone so RespawnPitGuard denies it.
    let pits = [RespawnPit {
        lo: [-50.0, -5.0, -50.0],
        hi: [50.0, 25.0, 120.0],
    }];
    let pit_world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &pits,
    };
    let mut core = MovementCore::new(MovementProfile::UniversalParkour, TasPhysics::default());
    let mut saw_deny_sprint = false;
    for tick in 0..4u64 {
        let dir = core.tick(default_input(
            tick * 50,
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 60.0],
            pit_world,
        ));
        if matches!(dir.guard_verdict, GuardVerdict::Deny { .. }) {
            assert!(
                matches!(dir.action, Some(TasAction::Sprint { .. })),
                "GuardVerdict::Deny must downgrade ballistic action to Sprint, got {:?}",
                dir.action
            );
            assert_eq!(dir.one_shot_scan, None);
            assert_eq!(dir.hold_ability_scan, None);
            saw_deny_sprint = true;
            break;
        }
    }
    assert!(
        saw_deny_sprint,
        "RespawnPitGuard should fire Deny and enforce SprintOnly downgrade"
    );
}

#[test]
fn stuck_guard_enforces_trigger_escape_override_inside_tick() {
    // Wall right in front of the player at z in [0.9, 1.3], open space to the sides.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-10.0, -0.5, -10.0], [10.0, 0.0, 60.0]);
    b.add_static_box([-2.5, 0.0, 0.9], [2.5, 4.0, 1.3]);
    let geom = b.build();
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };

    let mut core = MovementCore::new(MovementProfile::UniversalParkour, TasPhysics::default());
    let mut saw_trigger_escape = false;
    // 18 ticks * 0.05 s = 0.90 s: crosses StuckGuard's 0.85 s threshold before TasPlanner's 1.0 s.
    for tick in 0..19u64 {
        let dir = core.tick(default_input(
            tick * 50,
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 40.0],
            world,
        ));
        if matches!(
            dir.guard_verdict,
            GuardVerdict::Override {
                action: GuardOverrideAction::TriggerEscape,
                ..
            }
        ) {
            assert!(dir.active, "TriggerEscape must keep directive active");
            assert!(dir.action.is_some(), "TriggerEscape must emit an escape action");
            let has_escape_candidate = dir.plan.candidates.iter().any(|c| {
                c.chosen && (c.name.contains('@') || c.reject_reason.contains("escape"))
            });
            assert!(
                has_escape_candidate,
                "TriggerEscape must invoke EscapeSolver inside MovementCore::tick, candidates={:?}",
                dir.plan.candidates
            );
            saw_trigger_escape = true;
            break;
        }
    }
    assert!(
        saw_trigger_escape,
        "StuckGuard should fire TriggerEscape at >= 0.85 s stationary"
    );
}

fn is_ballistic_impulse(action: Option<TasAction>) -> bool {
    matches!(
        action,
        Some(
            TasAction::BulletJump { .. }
                | TasAction::GroundRoll { .. }
                | TasAction::AirRoll { .. }
                | TasAction::GlideRoll { .. }
        )
    )
}

#[test]
fn close_combat_triggers_350ms_post_combat_settle_window() {
    let geom = open_corridor_geom();
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let mut core = MovementCore::new(MovementProfile::UniversalParkour, TasPhysics::default());

    // Prime grounding at t = 950 ms, then trigger close combat at t = 1000 ms.
    let _ = core.tick(default_input(950, [0.0, 0.0, 0.0], [0.0, 0.0, 60.0], world));
    let mut combat_inp = default_input(1000, [0.0, 0.0, 0.5], [0.0, 0.0, 60.0], world);
    combat_inp.close_combat_active = true;
    let dir_combat = core.tick(combat_inp);
    assert!(
        !is_ballistic_impulse(dir_combat.action),
        "close_combat_active must suppress ballistic impulses, got {:?}",
        dir_combat.action
    );

    // Within 350 ms after t = 1000 ms (at 1100, 1250, 1349 ms), impulses remain suppressed.
    for &(t_ms, z) in &[(1100u64, 1.0f32), (1250, 1.5), (1349, 2.0)] {
        let dir = core.tick(default_input(t_ms, [0.0, 0.0, z], [0.0, 0.0, 60.0], world));
        assert!(
            !is_ballistic_impulse(dir.action),
            "at t={t_ms} ms (< 350 ms post-combat), ballistic impulse must be suppressed, got {:?}",
            dir.action
        );
    }

    // At t = 1350 ms (>= 350 ms after 1000 ms), ballistic impulses must resume on open corridor.
    let dir_after = core.tick(default_input(1350, [0.0, 0.0, 2.5], [0.0, 0.0, 60.0], world));
    assert!(
        is_ballistic_impulse(dir_after.action),
        "at t=1350 ms (350 ms post-combat elapsed), ballistic impulse should resume, got {:?}",
        dir_after.action
    );
}

#[test]
fn horizontal_escape_triggers_600ms_post_escape_impulse_suppression() {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-10.0, -0.5, -10.0], [10.0, 0.0, 80.0]);
    b.add_static_box([-2.5, 0.0, 0.9], [2.5, 4.0, 1.3]);
    let geom = b.build();
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };

    let mut core = MovementCore::new(MovementProfile::UniversalParkour, TasPhysics::default());
    let mut escape_ms = None;
    for tick in 0..25u64 {
        let now_ms = tick * 50;
        let dir = core.tick(default_input(now_ms, [0.0, 0.0, 0.0], [0.0, 0.0, 60.0], world));
        let is_horiz_escape = dir.plan.candidates.iter().any(|c| {
            c.chosen
                && !matches!(
                    c.reject_reason.as_str(),
                    "vertical_pit_escape" | "shaft_lip_exit"
                )
                && (c.reject_reason == "stuck_escape"
                    || c.reject_reason == "crouch_overhang_escape"
                    || c.name.contains('@'))
        });
        if is_horiz_escape {
            escape_ms = Some(now_ms);
            break;
        }
    }
    let escape_ms = escape_ms.expect("horizontal EscapeSolver must activate when stuck at wall");

    // Move clear of the wall into the open corridor (`d_xz >= 1.8 m` exits escape commitment).
    for &(dt_ms, z) in &[(100u64, 4.0f32), (350, 5.0), (599, 6.0)] {
        let now_ms = escape_ms + dt_ms;
        let dir = core.tick(default_input(now_ms, [4.0, 0.0, z], [4.0, 0.0, 60.0], world));
        assert!(
            !is_ballistic_impulse(dir.action),
            "at +{dt_ms} ms (< 600 ms post-escape), ballistic impulse must be suppressed, got {:?}",
            dir.action
        );
    }

    // At +600 ms, the 600 ms post-escape window expires and ballistic impulses resume.
    let dir_after = core.tick(default_input(
        escape_ms + 600,
        [4.0, 0.0, 7.0],
        [4.0, 0.0, 60.0],
        world,
    ));
    assert!(
        is_ballistic_impulse(dir_after.action),
        "at +600 ms post-escape, ballistic impulse should resume, got {:?}",
        dir_after.action
    );
}

#[test]
fn vertical_pit_escape_does_not_arm_600ms_horizontal_suppression() {
    // Narrow 4-sided enclosed pit ([-0.75, 0.75]^2, height 4.0 m) so all 64 wide-capsule
    // horizontal/angled sweeps hit the pit walls while straight-up headroom is clear,
    // triggering `vertical_pit_escape`, with an open upper deck at y = 4.0.
    let mut b = LandscapeGeometryBuilder::new();
    // Pit floor
    b.add_static_box([-2.0, -0.5, -2.0], [2.0, 0.0, 2.0]);
    // 4 tight pit walls surrounding [-0.55, 0.55] x [-0.55, 0.55] up to y = 4.0
    b.add_static_box([-2.0, 0.0, 0.55], [2.0, 4.0, 2.0]);
    b.add_static_box([-2.0, 0.0, -2.0], [2.0, 4.0, -0.55]);
    b.add_static_box([0.55, 0.0, -2.0], [2.0, 4.0, 2.0]);
    b.add_static_box([-2.0, 0.0, -2.0], [-0.55, 4.0, 2.0]);
    // Wide upper deck from z = 2.0 to z = 80 at y = 4.0
    b.add_static_box([-10.0, 3.5, 2.0], [10.0, 4.0, 80.0]);
    let geom = b.build();
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };

    let mut core = MovementCore::new(MovementProfile::UniversalParkour, TasPhysics::default());
    let mut pit_escape_ms = None;
    for tick in 0..30u64 {
        let now_ms = tick * 50;
        let dir = core.tick(default_input(now_ms, [0.0, 0.0, 0.0], [0.0, 4.0, 50.0], world));
        let is_vertical_pit = dir
            .plan
            .candidates
            .iter()
            .any(|c| c.chosen && c.reject_reason == "vertical_pit_escape");
        if is_vertical_pit {
            pit_escape_ms = Some(now_ms);
            break;
        }
    }
    let pit_escape_ms = pit_escape_ms.expect("enclosed pit should trigger vertical_pit_escape");

    // Immediately onto the open upper deck (+100 ms < 600 ms): ballistic impulses must NOT be suppressed.
    let _ = core.tick(default_input(
        pit_escape_ms + 50,
        [0.0, 4.0, 5.0],
        [0.0, 4.0, 50.0],
        world,
    ));
    let dir_after = core.tick(default_input(
        pit_escape_ms + 100,
        [0.0, 4.0, 6.0],
        [0.0, 4.0, 50.0],
        world,
    ));
    assert!(
        is_ballistic_impulse(dir_after.action),
        "vertical_pit_escape must NOT trigger 600 ms horizontal suppression, got {:?}",
        dir_after.action
    );
}

#[test]
fn elevator_ride_holds_position_inside_cabin_without_drifting_out() {
    use wf_autopilot::director::{DirectorConfig, DirectorObservation, MissionDirector, SensedEntity};
    use wf_autopilot::tas_arbiter::{
        matrix_from_yaw_pitch, ArbiterTickInput, InteractGate, TasInputArbiter, SCAN_A, SCAN_D,
        SCAN_S, SCAN_SHIFT, SCAN_W,
    };
    use wf_autopilot::tas_combat::CombatDirective;

    let mut b = LandscapeGeometryBuilder::new();
    // Elevator cabin + surrounding floor at y = -13.35 (matches `tas_1796558374703`).
    b.add_static_box([5.0, -13.85, 25.0], [30.0, -13.35, 55.0]);
    let geom = b.build();
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };

    let panel_pos = [16.85f32, -13.35, 39.45];
    let upper_panel_pos = [16.85f32, 10.0, 39.45];
    let player_pos = [16.62f32, -13.35, 40.44];

    let mut dir = MissionDirector::new();
    let dir_cfg = DirectorConfig::default();
    let mut core = MovementCore::new(MovementProfile::UniversalParkour, TasPhysics::default());
    let mut arbiter = TasInputArbiter::default();
    let cam_mat = matrix_from_yaw_pitch(0.0, 0.0);

    let mut entered_ride = false;
    let mut ride_ticks = 0usize;
    let mut wasd_or_shift_during_ride: Vec<(u64, Vec<u16>, Option<TasAction>, InteractGate)> =
        Vec::new();

    for tick in 0..50u64 {
        let now_ms = 81_000 + tick * 50;
        let now_s = now_ms as f64 / 1000.0;
        let obs = DirectorObservation {
            level_id: 777,
            now_s,
            player_pos,
            extraction_unlocked: true,
            hud_waypoint: Some([11.30, -11.75, 33.45]),
            entities: vec![
                SensedEntity {
                    kind: "ReplicatedHitSwitch".to_owned(),
                    pos: panel_pos,
                    categories: vec!["door_control".to_owned()],
                    ..SensedEntity::default()
                },
                SensedEntity {
                    kind: "ReplicatedHitSwitch".to_owned(),
                    pos: upper_panel_pos,
                    categories: vec!["door_control".to_owned()],
                    ..SensedEntity::default()
                },
                SensedEntity {
                    kind: "ExitMarkerInfo".to_owned(),
                    pos: [11.30, -11.75, 33.45],
                    categories: vec!["exit_pad".to_owned(), "objectives".to_owned()],
                    ..SensedEntity::default()
                },
            ],
            ..DirectorObservation::default()
        };

        let dec = dir.evaluate(&obs, &dir_cfg);
        let in_ride = dec.directive.phase_label == "Лифт: поездка";
        if in_ride {
            entered_ride = true;
            ride_ticks += 1;
        }

        // Exact `active_gate` logic from `apps/warframe-tas/src/tas/engine.rs:781-793`.
        let active_gate = match (
            dec.interact_gate,
            dec.directive.goal_pos,
            dec.directive.interact_radius_m,
        ) {
            (InteractGate::None, _, _) => InteractGate::None,
            (gate, Some(gp), Some(r)) => {
                let dxz_m = (player_pos[0] - gp[0]).hypot(player_pos[2] - gp[2]);
                let dy_m = (player_pos[1] - gp[1]).abs();
                if dxz_m <= r && dy_m <= 2.2 {
                    gate
                } else {
                    InteractGate::None
                }
            }
            (gate, _, _) => gate,
        };

        let goal = dec.directive.goal_pos.unwrap_or(panel_pos);
        let mut inp = default_input(now_ms, player_pos, goal, world);
        inp.pose.camera_matrix = cam_mat;
        inp.interact_stop = dec.interact_stop;
        let mdir = core.tick(inp);

        let frame = arbiter.step(&ArbiterTickInput {
            now_ms,
            matrix_seq: tick + 1,
            camera_matrix: cam_mat,
            player_pos,
            grounded: true,
            in_operator: false,
            hp: 100.0,
            action: mdir.action,
            move_dir: mdir.move_dir,
            next_impulse_in_ms: mdir.next_impulse_in_ms,
            combat: CombatDirective::default(),
            interact_gate: active_gate,
        });

        let has_move_or_shift = frame.is_down(SCAN_W)
            || frame.is_down(SCAN_A)
            || frame.is_down(SCAN_S)
            || frame.is_down(SCAN_D)
            || frame.is_down(SCAN_SHIFT);
        if in_ride && has_move_or_shift {
            wasd_or_shift_during_ride.push((
                now_ms,
                frame.keys_down.clone(),
                mdir.action,
                active_gate,
            ));
        }
    }

    assert!(entered_ride, "must enter 'Лифт: поездка' after pressing [X] for >= 0.7 s");
    assert!(
        wasd_or_shift_during_ride.is_empty(),
        "must NEVER press WASD/Shift while standing inside cabin during 'Лифт: поездка' \
         (1-tick Shift tap triggers a 6m Warframe Roll out of the shaft!); \
         ride_ticks={ride_ticks}, violations ({}): {:?}",
        wasd_or_shift_during_ride.len(),
        &wasd_or_shift_during_ride[..wasd_or_shift_during_ride.len().min(5)]
    );
}

#[test]
fn ballistic_parkour_commits_across_50ms_ticks_until_window_expires() {
    let geom = open_corridor_geom();
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    let goal = [0.0, 0.0, 60.0];

    let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
    let p0 = planner.plan_step_dt(&st, goal, 0.05, &world);
    assert!(
        is_ballistic_impulse(Some(p0.action)) || matches!(p0.action, TasAction::Slide { .. }),
        "open corridor should start a ballistic parkour maneuver, got {:?}",
        p0.action
    );
    assert!(p0.eval_branches > 0, "initial tick must evaluate MPC");

    let expected_commit_s = commitment_duration_s(p0.action) * planner.mpc_cfg.commit_scale;
    assert!(
        (planner.commitment_remaining_s() - expected_commit_s).abs() < 1e-4,
        "expected commitment_remaining_s={expected_commit_s}, got {}",
        planner.commitment_remaining_s()
    );

    // Subsequent 50 ms ticks within the commitment window must hold the started action
    // without re-evaluating MPC every tick.
    let hold_ticks = ((expected_commit_s / 0.05).floor() as usize).saturating_sub(1).max(1);
    for tick in 1..=hold_ticks {
        st.pos[2] = tick as f32 * 0.6;
        let p = planner.plan_step_dt(&st, goal, 0.05, &world);
        assert_eq!(
            p.action, p0.action,
            "tick {tick}: committed ballistic maneuver must persist without flapping"
        );
        assert_eq!(
            p.eval_branches, 0,
            "tick {tick}: committed tick must serve cached plan"
        );
        assert!(
            planner.commitment_remaining_s() > 0.0,
            "tick {tick}: commitment must remain active"
        );
    }

    // Advance past the commitment window: MPC must re-evaluate fresh.
    let mut reevaluated = false;
    for extra in 1..=4 {
        st.pos[2] += 0.6;
        let p = planner.plan_step_dt(&st, goal, 0.05, &world);
        if p.eval_branches > 0 {
            reevaluated = true;
            break;
        }
        assert!(extra < 4, "commitment should expire within expected window");
    }
    assert!(
        reevaluated,
        "MPC must re-evaluate once commitment window expires"
    );
}

#[test]
fn ballistic_commitment_aborts_immediately_on_close_block_and_wall_hit() {
    // 1. `close_block`: side wall at x in [4.0, 4.5] leaves forward +Z open, so moving within
    //    < 0.45 m of the side wall tests pure `close_block` abort.
    let mut b_side = LandscapeGeometryBuilder::new();
    b_side.add_static_box([-10.0, -0.5, -10.0], [10.0, 0.0, 120.0]);
    b_side.add_static_box([4.0, 0.0, -10.0], [4.5, 4.0, 120.0]);
    let geom_side = b_side.build();
    let world_side = TasWorldRef {
        geom: Some(&geom_side),
        dynamics: &[],
        pits: &[],
    };
    let mut planner_cb = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    let p0 = planner_cb.plan_step_dt(&AgentState::new_grounded([0.0, 0.0, 0.0]), [0.0, 0.0, 60.0], 0.05, &world_side);
    assert!(
        is_ballistic_impulse(Some(p0.action)) || matches!(p0.action, TasAction::Slide { .. }),
        "expected ballistic commitment on open corridor, got {:?}",
        p0.action
    );
    assert!(planner_cb.commitment_remaining_s() > 0.0);

    let p_cb = planner_cb.plan_step_dt(
        &AgentState::new_grounded([3.70, 0.0, 0.6]),
        [0.0, 0.0, 60.0],
        0.05,
        &world_side,
    );
    assert!(
        p_cb.eval_branches > 0,
        "close_block (local_clr < 0.45 m) must abort ballistic commitment immediately"
    );

    // 2. `wall_hit`: wall across z in [12.0, 12.5]; at z = 11.0, local_clr = 1.0 m (>= 0.45 m,
    //    not close_block) but forward sweep along committed heading hits the wall.
    let mut b_front = LandscapeGeometryBuilder::new();
    b_front.add_static_box([-10.0, -0.5, -10.0], [10.0, 0.0, 120.0]);
    b_front.add_static_box([-10.0, 0.0, 12.0], [10.0, 4.0, 12.5]);
    let geom_front = b_front.build();
    let world_front = TasWorldRef {
        geom: Some(&geom_front),
        dynamics: &[],
        pits: &[],
    };
    let open_geom = open_corridor_geom();
    let open_world = TasWorldRef {
        geom: Some(&open_geom),
        dynamics: &[],
        pits: &[],
    };
    let mut planner_wh = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    let p_open = planner_wh.plan_step_dt(
        &AgentState::new_grounded([0.0, 0.0, 0.0]),
        [0.0, 0.0, 60.0],
        0.05,
        &open_world,
    );
    assert!(
        is_ballistic_impulse(Some(p_open.action)) || matches!(p_open.action, TasAction::Slide { .. }),
        "expected ballistic commitment on open corridor, got {:?}",
        p_open.action
    );
    assert!(planner_wh.commitment_remaining_s() > 0.0);

    let p_wh = planner_wh.plan_step_dt(
        &AgentState::new_grounded([0.0, 0.0, 11.0]),
        [0.0, 0.0, 60.0],
        0.05,
        &world_front,
    );
    assert!(
        p_wh.eval_branches > 0,
        "forward wall_hit along committed maneuver heading must abort commitment immediately"
    );
}

#[test]
fn ballistic_commitment_aborts_on_medium_grounded_mismatch_and_interact_stop_shift() {
    let geom = open_corridor_geom();
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let goal = [0.0, 0.0, 60.0];

    // 1. Medium / grounded mismatch (Ground -> Air) aborts immediately.
    let mut planner_med = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    let st_g = AgentState::new_grounded([0.0, 0.0, 0.0]);
    let p0 = planner_med.plan_step_dt(&st_g, goal, 0.05, &world);
    assert!(
        is_ballistic_impulse(Some(p0.action)) || matches!(p0.action, TasAction::Slide { .. }),
        "expected ballistic commitment, got {:?}",
        p0.action
    );
    assert!(planner_med.commitment_remaining_s() > 0.0);

    let mut st_air = st_g;
    st_air.pos[2] = 0.6;
    st_air.pos[1] = 1.2;
    st_air.grounded = false;
    st_air.mode = MoveMode::ParkourAir;
    let p_air = planner_med.plan_step_dt(&st_air, goal, 0.05, &world);
    assert!(
        p_air.eval_branches > 0,
        "medium/grounded mismatch (Ground -> Air) must abort ballistic commitment immediately"
    );

    // 2. `interact_stop` shift (None -> Some) aborts immediately.
    let mut planner_int = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    let _ = planner_int.plan_step_dt(&st_g, goal, 0.05, &world);
    assert!(planner_int.commitment_remaining_s() > 0.0);

    planner_int.mpc_cfg.interact_stop = Some([0.0, 0.0, 5.0]);
    let p_int = planner_int.plan_step_dt(
        &AgentState::new_grounded([0.0, 0.0, 0.6]),
        goal,
        0.05,
        &world,
    );
    assert!(
        p_int.eval_branches > 0,
        "interact_stop change must abort ballistic commitment immediately"
    );

    // 3. Confirmed sharp goal shift aborts commitment before its 323 ms window expires
    //    (HudWaypointStabilizer confirms a forward jump after 3 ticks = 150 ms).
    let mut planner_goal = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    let _ = planner_goal.plan_step_dt(&st_g, goal, 0.05, &world);
    let initial_rem = planner_goal.commitment_remaining_s();
    assert!(initial_rem >= 0.25);

    let mut aborted_early = false;
    for tick in 1..=3u32 {
        let p_goal = planner_goal.plan_step_dt(
            &AgentState::new_grounded([0.0, 0.0, tick as f32 * 0.4]),
            [60.0, 0.0, 0.0],
            0.05,
            &world,
        );
        if p_goal.eval_branches > 0 {
            aborted_early = true;
            break;
        }
    }
    assert!(
        aborted_early,
        "confirmed sharp goal shift must abort ballistic commitment before window expiry"
    );
}

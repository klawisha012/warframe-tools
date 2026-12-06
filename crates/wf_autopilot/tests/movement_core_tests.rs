use wf_autopilot::guards::{GuardOverrideAction, GuardVerdict};
use wf_autopilot::tas_arbiter::SCAN_5;
use wf_autopilot::{
    MoveMode, MovementCore, MovementProfile, MovementTickInput, RespawnPit, TasAction, TasPhysics,
    TasWorldRef,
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

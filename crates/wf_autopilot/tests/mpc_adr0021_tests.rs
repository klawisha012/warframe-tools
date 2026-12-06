use wf_autopilot::{
    plan_mpc, AgentState, MoveMode, MovementProfile, NavigationCorridor, TasAction, TasMpcConfig,
    TasPhysics, TasWorldRef,
};
use wf_spatial::landscape::LandscapeGeometryBuilder;
use wf_spatial::physx::{DynamicObstacle, DynamicObstacleKind};

#[test]
fn mpc_default_config_uses_adr0021_short_horizon_and_beam_width() {
    let const_cfg = TasMpcConfig::default_const();
    assert_eq!(const_cfg.depth, 2, "ADR-0021 mandates short-horizon depth = 2");
    assert_eq!(const_cfg.beam_width, 8, "ADR-0021 mandates beam_width = 8");

    let def_cfg = TasMpcConfig::default();
    assert_eq!(def_cfg.depth, 2);
    assert_eq!(def_cfg.beam_width, 8);
}

#[test]
fn plan_mpc_strictly_prefers_collision_free_branch_over_faster_wall_hit() {
    // Switchback corridor separated by a thin solid wall at x in [2.1, 2.3].
    // Moving +X hits the wall at x ~ 1.7 and projects onto the return leg (x = 3.2),
    // yielding a raw score ~13 s (< clean +Z branch ~20 s even with +12 wall penalty).
    // ADR-0021 requires strictly preferring wall_hits == 0 whenever any clean branch exists.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-6.0, -0.5, -6.0], [10.0, 0.0, 160.0]);
    b.add_static_box([2.1, 0.0, -6.0], [2.3, 4.0, 148.0]);
    let geom = b.build();

    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let af = NavigationCorridor::from_pts(
        vec![
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 150.0],
            [3.2, 0.0, 150.0],
            [3.2, 0.0, 0.0],
        ],
        [3.2, 0.0, 0.0],
        MovementProfile::UniversalParkour,
        0,
    );
    let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
    st.grounded_ticks = 2;
    let phys = TasPhysics::default();
    let cfg = TasMpcConfig {
        tau_lag_s: 0.0,
        ..TasMpcConfig::default_const()
    };

    let plan = plan_mpc(
        &st,
        MovementProfile::UniversalParkour,
        &phys,
        &af,
        &world,
        None,
        &cfg,
    );

    assert!(
        plan.candidates.first().is_some_and(|c| c.feasible),
        "chosen candidate must be collision-free (wall_hits == 0), got action={:?} candidates={:?}",
        plan.action,
        plan.candidates
    );
    assert!(
        plan.candidates.iter().all(|c| c.feasible),
        "all wall_hits > 0 branches must be pruned when clean branches exist, got {:?}",
        plan.candidates
    );
    let end = *plan.trajectory.last().expect("trajectory must be non-empty");
    assert!(
        end[2] > 1.0 && end[0] < 1.5,
        "collision-free branch must advance along +Z leg without slamming +X wall, end={end:?}, action={:?}",
        plan.action
    );
}

#[test]
fn plan_mpc_removes_wedged_in_contact_escape_fallback() {
    // Tight 1.0 m x 1.0 m enclosure so every candidate collides at low speed.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -2.0], [2.0, 0.0, 2.0]);
    b.add_static_box([0.45, 0.0, -2.0], [1.0, 4.0, 2.0]);
    b.add_static_box([-1.0, 0.0, -2.0], [-0.45, 4.0, 2.0]);
    b.add_static_box([-2.0, 0.0, 0.45], [2.0, 4.0, 1.0]);
    b.add_static_box([-2.0, 0.0, -1.0], [2.0, 4.0, -0.45]);
    let geom = b.build();

    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let af = NavigationCorridor::from_pts(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 10.0]],
        [0.0, 0.0, 10.0],
        MovementProfile::UniversalParkour,
        0,
    );
    let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
    let phys = TasPhysics::default();
    let cfg = TasMpcConfig {
        tau_lag_s: 0.0,
        ..TasMpcConfig::default_const()
    };

    let plan = plan_mpc(
        &st,
        MovementProfile::UniversalParkour,
        &phys,
        &af,
        &world,
        None,
        &cfg,
    );

    assert!(
        !plan
            .candidates
            .iter()
            .any(|c| c.reject_reason == "escape_fallback"),
        "8-ray wedged_in_contact fallback must be removed, got candidates={:?}",
        plan.candidates
    );
    assert!(
        !matches!(plan.action, TasAction::MeleeSlam { .. }),
        "unexpected action {:?}",
        plan.action
    );
}

#[test]
fn plan_mpc_does_not_suppress_parkour_impulses_before_door_leaf() {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-8.0, -0.5, -2.0], [8.0, 0.0, 36.0]);
    let geom = b.build();

    let af = NavigationCorridor::from_pts(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 30.0]],
        [0.0, 0.0, 30.0],
        MovementProfile::UniversalParkour,
        0,
    );
    let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
    st.grounded_ticks = 2;
    let phys = TasPhysics::default();
    let cfg = TasMpcConfig {
        tau_lag_s: 0.0,
        ..TasMpcConfig::default_const()
    };

    let close_door = DynamicObstacle {
        lo: [-2.0, 0.0, 2.2],
        hi: [2.0, 2.6, 2.5],
        kind: DynamicObstacleKind::DoorLeaf,
        pose: None,
        shape: None,
    };
    let world_close = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[close_door],
        pits: &[],
    };
    let close_plan = plan_mpc(
        &st,
        MovementProfile::UniversalParkour,
        &phys,
        &af,
        &world_close,
        None,
        &cfg,
    );
    assert!(
        matches!(
            close_plan.action,
            TasAction::Sprint { .. } | TasAction::Slide { .. }
        ),
        "DoorLeaf within 6 m must prefer controlled Sprint/Slide over parkour impulses (#132), got {:?}",
        close_plan.action
    );
}

#[test]
fn plan_mpc_penalizes_grounded_sprint_and_roll_before_popup_barrier_within_2_5m() {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-4.0, -0.5, -2.0], [4.0, 0.0, 12.0]);
    b.add_static_box([-4.0, 0.0, -2.0], [-2.2, 4.0, 12.0]);
    b.add_static_box([2.2, 0.0, -2.0], [4.0, 4.0, 12.0]);
    let geom = b.build();

    // Corridor where a short grounded step stops just before the PopUpBarrier at z = 2.1..2.5
    // while the goal is right behind it at z = 3.8 m. Without the proactive PopUpBarrier
    // penalty, grounded Sprint/GroundRoll wins over vaulting because BulletJump overshoots.
    let corridor = NavigationCorridor::from_pts(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 3.8]],
        [0.0, 0.0, 3.8],
        MovementProfile::UniversalParkour,
        0,
    );
    let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
    st.grounded_ticks = 2;
    let phys = TasPhysics::default();
    let cfg = TasMpcConfig {
        depth: 1,
        step_dt: 0.22,
        tau_lag_s: 0.0,
        ..TasMpcConfig::default_const()
    };

    // PopUpBarrier at z = 2.1..2.5 (within 2.5 m ahead along +Z corridor, waist-high 0.95 m).
    let near_barrier = DynamicObstacle {
        lo: [-2.0, 0.0, 2.1],
        hi: [2.0, 0.95, 2.5],
        kind: DynamicObstacleKind::PopUpBarrier,
        pose: None,
        shape: None,
    };
    let world_near = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[near_barrier],
        pits: &[],
    };
    let plan_near = plan_mpc(
        &st,
        MovementProfile::UniversalParkour,
        &phys,
        &corridor,
        &world_near,
        Some(TasAction::Sprint { dir: [0.0, 1.0] }),
        &cfg,
    );
    assert!(
        matches!(plan_near.action, TasAction::BulletJump { .. }),
        "PopUpBarrier within 2.5 m ahead must penalize grounded Sprint/GroundRoll so MPC vaults instead, got {:?} (candidates={:?})",
        plan_near.action,
        plan_near.candidates
    );

    // PopUpBarrier > 2.5 m ahead (z = 3.2..3.6) must NOT apply the <= 2.5 m grounded penalty.
    let far_barrier = DynamicObstacle {
        lo: [-2.0, 0.0, 3.2],
        hi: [2.0, 0.95, 3.6],
        kind: DynamicObstacleKind::PopUpBarrier,
        pose: None,
        shape: None,
    };
    let world_far = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[far_barrier],
        pits: &[],
    };
    let st_grounded_only = AgentState::new_grounded([0.0, 0.0, 0.0]);
    let mut cfg_grounded = cfg;
    cfg_grounded.interact_stop = Some([0.0, 0.0, 6.0]);
    let grounded_near = plan_mpc(
        &st_grounded_only,
        MovementProfile::UniversalParkour,
        &phys,
        &corridor,
        &world_near,
        Some(TasAction::Sprint { dir: [0.0, 1.0] }),
        &cfg_grounded,
    );
    let grounded_far = plan_mpc(
        &st_grounded_only,
        MovementProfile::UniversalParkour,
        &phys,
        &corridor,
        &world_far,
        Some(TasAction::Sprint { dir: [0.0, 1.0] }),
        &cfg_grounded,
    );
    assert!(
        grounded_near.best_cost >= grounded_far.best_cost + 2.0,
        "grounded Sprint/GroundRoll/Slide must incur proactive penalty when PopUpBarrier is within 2.5 m (near_cost={:.2}, far_cost={:.2})",
        grounded_near.best_cost,
        grounded_far.best_cost
    );
}

#[test]
fn plan_mpc_reports_depth0_live_clearance_not_depth1_horizon_clearance() {
    // Wide open hall for z in [-2, 8] (clearance >= 3.5 m), narrowing to a tight doorway/chute
    // (x in [-0.42, 0.42], clearance ~ 0.42 m < 0.45 m) for z in [8, 22].
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-6.0, -0.5, -2.0], [6.0, 0.0, 24.0]);
    b.add_static_box([-6.0, 0.0, 8.0], [-0.42, 6.0, 22.0]);
    b.add_static_box([0.42, 0.0, 8.0], [6.0, 6.0, 22.0]);
    let geom = b.build();

    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let corridor = NavigationCorridor::from_pts(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 20.0]],
        [0.0, 0.0, 20.0],
        MovementProfile::UniversalParkour,
        0,
    );
    let phys = TasPhysics::default();
    let cfg = TasMpcConfig {
        depth: 2,
        step_dt: 0.45,
        tau_lag_s: 0.0,
        ..TasMpcConfig::default_const()
    };

    // Airborne player in the wide open hall flying at 14 m/s toward the distant narrow chute:
    // depth-0 ends around z ~ 6.3 m (still wide open, clearance > 1.5 m), while depth-1 enters
    // the chute (z ~ 12.0 m, clearance ~ 0.42 m < 0.45 m).
    let airborne_open = AgentState {
        pos: [0.0, 1.5, 0.0],
        vel: [0.0, 0.0, 14.0],
        mode: MoveMode::ParkourAir,
        grounded: false,
        air_roll_ok: false,
        air_jumps: 0,
        ..AgentState::default()
    };
    let open_plan = plan_mpc(
        &airborne_open,
        MovementProfile::UniversalParkour,
        &phys,
        &corridor,
        &world,
        None,
        &cfg,
    );
    assert!(
        open_plan.min_clearance >= 1.0,
        "airborne player in open hall must report live/depth-0 clearance (>= 1.0 m), not depth-1 chute clearance, got {:.3} m (traj_end={:?})",
        open_plan.min_clearance,
        open_plan.trajectory.last()
    );

    // Player actually inside the narrow chute (z = 10.0 m) must still report tight live clearance (< 0.45 m).
    let in_chute = AgentState {
        pos: [0.0, 1.0, 10.0],
        vel: [0.0, 0.0, 4.0],
        mode: MoveMode::ParkourAir,
        grounded: false,
        air_roll_ok: false,
        air_jumps: 0,
        ..AgentState::default()
    };
    let tight_plan = plan_mpc(
        &in_chute,
        MovementProfile::UniversalParkour,
        &phys,
        &corridor,
        &world,
        None,
        &cfg,
    );
    assert!(
        tight_plan.min_clearance < 0.45,
        "player inside tight chute must report live clearance < 0.45 m, got {:.3} m",
        tight_plan.min_clearance
    );
}

#[test]
fn vertical_climb_to_upper_balcony_prefers_bullet_jump_even_with_ground_door_leaf() {
    // Repro `tas_1796320798629` (`sec_2_-3`): player on lower floor (`y=0.0`), exit balcony at
    // `y=4.2` (`dy=+4.2 m`) with a ground-level `DoorLeaf` `< 3 m` ahead. Climbing vertically
    // must NOT be choked into flat `Sprint` by `filter_closed_door_cands` or `lower_score`.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-10.0, -0.5, -4.0], [10.0, 0.0, 14.0]); // lower floor
    b.add_static_box([-10.0, 3.7, 6.0], [10.0, 4.2, 18.0]); // upper balcony at y=4.2
    let geom = b.build();

    let corridor = NavigationCorridor::from_pts(
        vec![[0.0, 0.0, 0.0], [0.0, 4.2, 5.5], [0.0, 4.2, 14.0]],
        [0.0, 4.2, 14.0],
        MovementProfile::UniversalParkour,
        0,
    );
    let ground_door = DynamicObstacle {
        lo: [-2.0, 0.0, 2.2],
        hi: [2.0, 2.6, 2.5],
        kind: DynamicObstacleKind::DoorLeaf,
        pose: None,
        shape: None,
    };
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[ground_door],
        pits: &[],
    };
    let st = AgentState {
        pos: [0.0, 0.0, 0.0],
        vel: [0.0, 0.0, 2.0],
        mode: MoveMode::ParkourGround,
        grounded: true,
        air_roll_ok: true,
        air_jumps: 1,
        ..AgentState::default()
    };
    let phys = TasPhysics::default();
    let cfg = TasMpcConfig {
        tau_lag_s: 0.0,
        ..Default::default()
    };
    let plan = plan_mpc(
        &st,
        MovementProfile::UniversalParkour,
        &phys,
        &corridor,
        &world,
        None,
        &cfg,
    );
    assert!(
        matches!(plan.action, TasAction::BulletJump { pitch, .. } if pitch > 0.25),
        "climbing +4.2 m to upper balcony must pick upward BulletJump, got {:?}",
        plan.action
    );
}

#[test]
fn plan_mpc_approaches_downed_interact_stop_directly_without_orbiting() {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-12.0, -0.5, -12.0], [12.0, 0.0, 12.0]);
    let geom = b.build();
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let phys = TasPhysics::default();

    // Reproduce tas_1796322259982 (33.8s, dev=7.08m) & tas_1796324152684 (37.5s, dev=2.35m):
    // downed interact_stop is 3.4..3.6 m straight ahead (+Z) with clear LOS, while the active
    // NavigationCorridor is laterally offset (stale pre-down corridor / A* detour).
    // MPC MUST walk straight to interact_stop (+Z), NOT orbit sideways at +-77 deg toward the corridor!
    for (label, start_vel, corr_end, dist) in [
        ("aligned_3.3", [0.0, 0.0, 3.5], [0.0, 0.0, 3.3], 3.3f32),
        ("stale_corridor_east_7m", [0.0, 0.0, 0.5], [7.0, 0.0, 3.6], 3.6f32),
        ("stale_corridor_west_3m", [4.0, 0.0, 0.0], [-3.0, 0.0, 3.4], 3.4f32),
    ] {
        let target = [0.0, 0.0, dist];
        let corridor = NavigationCorridor::from_pts(
            vec![[0.0, 0.0, -4.0], corr_end],
            corr_end,
            MovementProfile::UniversalParkour,
            0,
        );
        let st = AgentState {
            pos: [0.0, 0.0, 0.0],
            vel: start_vel,
            mode: MoveMode::ParkourGround,
            grounded: true,
            grounded_ticks: 3,
            ..AgentState::default()
        };
        let cfg = TasMpcConfig {
            tau_lag_s: 0.0,
            interact_stop: Some(target),
            ..TasMpcConfig::default_const()
        };
        let plan = plan_mpc(
            &st,
            MovementProfile::UniversalParkour,
            &phys,
            &corridor,
            &world,
            None,
            &cfg,
        );
        match plan.action {
            TasAction::Sprint { dir } => {
                assert!(
                    dir[1] > 0.90,
                    "[{label}] at dist={dist:.1}m from interact_stop, Sprint must aim straight at target (+Z), not orbit! got dir={dir:?} cands={:?}",
                    plan.candidates
                );
            }
            other => panic!("[{label}] at dist={dist:.1}m from interact_stop, expected direct Sprint, got {other:?}"),
        }
    }
}

#[test]
fn extraction_curb_with_back_wall_high_speed_scale_must_not_retreat_or_reject_escape() {
    // Minimal extraction room geometry matching `tas_1796328098534` hotspot #2:
    // - Flat floor y=0 from z=-8..12.6, extraction pad at z=11.0
    // - Low 0.25 m step/curb at z=2.6..3.0 (blocks ground capsule sweep, clear above y=0.30)
    // - Back wall of extraction bay at z=12.6 (1.6 m behind extraction pad)
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-10.0, -0.5, -8.0], [10.0, 0.0, 12.6]);
    b.add_static_box([-10.0, 0.0, 2.6], [10.0, 0.25, 3.0]);
    b.add_static_box([-10.0, 0.0, 12.6], [10.0, 6.0, 13.6]);
    // Side walls of extraction alcove (width 8 m)
    b.add_static_box([-5.0, 0.0, -8.0], [-4.0, 6.0, 13.6]);
    b.add_static_box([4.0, 0.0, -8.0], [5.0, 6.0, 13.6]);
    let geom = b.build();

    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let goal = [0.0, 0.0, 11.0];
    let corridor = NavigationCorridor::from_pts(
        vec![[0.0, 0.0, 0.0], goal],
        goal,
        MovementProfile::UniversalParkour,
        0,
    );
    for &sc in &[1.4f32, 1.8, 2.2] {
        let mut phys = TasPhysics::default();
        phys.speed_scale = sc;
        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let cfg = TasMpcConfig {
            allow_operator: false,
            ..TasMpcConfig::default_const()
        };

        let plan = plan_mpc(
            &st,
            MovementProfile::UniversalParkour,
            &phys,
            &corridor,
            &world,
            None,
            &cfg,
        );
        let mut esc = wf_autopilot::escape::EscapeSolver::new();
        esc.allow_operator = false;
        let sol = esc.solve_with_field(
            &st,
            [0.0, 0.0, 1.0],
            goal,
            Some(&corridor),
            MovementProfile::UniversalParkour,
            &phys,
            &world,
        );
        let bj_ok = sol.as_ref().map_or(0, |s| {
            s.candidates
                .iter()
                .filter(|c| c.feasible && c.name.contains("BulletJump"))
                .count()
        });
        let forward_ok = match plan.action {
            TasAction::BulletJump { yaw, .. } => yaw.cos() > 0.5,
            TasAction::DoubleJump { dir }
            | TasAction::GroundRoll { dir }
            | TasAction::Slide { dir }
            | TasAction::Sprint { dir } => dir[1] > 0.5,
            _ => false,
        };
        assert!(
            forward_ok,
            "[sc={sc}] MPC must advance toward extraction (+Z) over 0.25m curb, not retreat/strafe! got {:?} cands={:?}",
            plan.action,
            plan.candidates
        );
        assert!(
            bj_ok > 0,
            "[sc={sc}] EscapeSolver must find at least one feasible BulletJump reaching extraction pad before back wall, got bj_ok={bj_ok} sol={:?}",
            sol.as_ref().map(|s| (s.action, s.maneuver, s.azimuth_idx))
        );
    }
}

#[test]
fn mpc_default_config_sets_adr0023_adaptive_tapered_beam_defaults() {
    let const_cfg = TasMpcConfig::default_const();
    assert_eq!(const_cfg.adaptive_depth_max, 3);
    assert_eq!(const_cfg.tapered_beam_d2, 5);
    assert_eq!(const_cfg.soft_budget_us, 1600);

    let def_cfg = TasMpcConfig::default();
    assert_eq!(def_cfg.adaptive_depth_max, 3);
    assert_eq!(def_cfg.tapered_beam_d2, 5);
    assert_eq!(def_cfg.soft_budget_us, 1600);
}

#[test]
fn adaptive_tapered_beam_stays_at_depth_2_on_flat_hallway() {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-6.0, -0.5, -2.0], [6.0, 0.0, 36.0]);
    let geom = b.build();
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let corridor = NavigationCorridor::from_pts(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 30.0]],
        [0.0, 0.0, 30.0],
        MovementProfile::UniversalParkour,
        0,
    );
    let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
    st.grounded_ticks = 2;
    let phys = TasPhysics::default();

    let cfg_adaptive = TasMpcConfig {
        tau_lag_s: 0.0,
        soft_budget_us: 100_000,
        ..TasMpcConfig::default_const()
    };
    let cfg_fixed_d2 = TasMpcConfig {
        adaptive_depth_max: 2,
        ..cfg_adaptive
    };
    let cfg_forced_d3 = TasMpcConfig {
        depth: 3,
        adaptive_depth_max: 3,
        ..cfg_adaptive
    };

    let plan_adaptive = plan_mpc(
        &st,
        MovementProfile::UniversalParkour,
        &phys,
        &corridor,
        &world,
        None,
        &cfg_adaptive,
    );
    let plan_d2 = plan_mpc(
        &st,
        MovementProfile::UniversalParkour,
        &phys,
        &corridor,
        &world,
        None,
        &cfg_fixed_d2,
    );
    let plan_d3 = plan_mpc(
        &st,
        MovementProfile::UniversalParkour,
        &phys,
        &corridor,
        &world,
        None,
        &cfg_forced_d3,
    );

    assert_eq!(
        plan_adaptive.eval_branches, plan_d2.eval_branches,
        "flat hallway must stay at depth = 2 without expanding d = 2 (adaptive={}, d2={})",
        plan_adaptive.eval_branches, plan_d2.eval_branches
    );
    assert!(
        plan_adaptive.eval_branches < plan_d3.eval_branches,
        "depth = 2 flat hallway must evaluate strictly fewer branches than forced depth = 3 ({} vs {})",
        plan_adaptive.eval_branches,
        plan_d3.eval_branches
    );
}

#[test]
fn adaptive_tapered_beam_expands_to_depth_3_on_elevated_balcony_with_railing() {
    // Lower floor y = 0, upper balcony at y = 5.8 m starting at z = 5.0 with a 1.2 m railing (y = 5.8..7.0).
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-10.0, -0.5, -4.0], [10.0, 0.0, 14.0]);
    b.add_static_box([-10.0, 5.3, 5.0], [10.0, 5.8, 18.0]);
    b.add_static_box([-10.0, 5.8, 5.0], [10.0, 7.0, 5.2]);
    let geom = b.build();
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let corridor = NavigationCorridor::from_pts(
        vec![[0.0, 0.0, 0.0], [0.0, 5.8, 6.2], [0.0, 5.8, 14.0]],
        [0.0, 5.8, 14.0],
        MovementProfile::UniversalParkour,
        0,
    );
    let st = AgentState {
        pos: [0.0, 0.0, 0.0],
        vel: [0.0, 0.0, 2.0],
        mode: MoveMode::ParkourGround,
        grounded: true,
        grounded_ticks: 2,
        air_roll_ok: true,
        air_jumps: 1,
        ..AgentState::default()
    };
    let phys = TasPhysics::default();

    let cfg_adaptive = TasMpcConfig {
        tau_lag_s: 0.0,
        soft_budget_us: 100_000,
        ..TasMpcConfig::default_const()
    };
    let cfg_d2 = TasMpcConfig {
        adaptive_depth_max: 2,
        ..cfg_adaptive
    };
    let cfg_untapered_d3 = TasMpcConfig {
        tapered_beam_d2: 8,
        ..cfg_adaptive
    };

    let plan_adaptive = plan_mpc(
        &st,
        MovementProfile::UniversalParkour,
        &phys,
        &corridor,
        &world,
        None,
        &cfg_adaptive,
    );
    let plan_d2 = plan_mpc(
        &st,
        MovementProfile::UniversalParkour,
        &phys,
        &corridor,
        &world,
        None,
        &cfg_d2,
    );
    let plan_untapered = plan_mpc(
        &st,
        MovementProfile::UniversalParkour,
        &phys,
        &corridor,
        &world,
        None,
        &cfg_untapered_d3,
    );

    assert!(
        plan_adaptive.eval_branches > plan_d2.eval_branches,
        "5.8 m balcony climb must trigger adaptive depth = 3 expansion (adaptive={}, d2={})",
        plan_adaptive.eval_branches,
        plan_d2.eval_branches
    );
    assert!(
        plan_adaptive.eval_branches < plan_untapered.eval_branches,
        "8 -> 5 beam tapering before d = 2 must evaluate fewer branches than untapered 8 -> 8 (tapered={}, untapered={})",
        plan_adaptive.eval_branches,
        plan_untapered.eval_branches
    );
    assert!(
        plan_adaptive.candidates.first().is_some_and(|c| c.feasible),
        "chosen climb plan must be collision-free, got {:?}",
        plan_adaptive.candidates
    );
    assert!(
        matches!(plan_adaptive.action, TasAction::BulletJump { pitch, .. } if pitch > 0.25),
        "5.8 m balcony with 1.2 m railing must initiate an upward BulletJump climb, got {:?}",
        plan_adaptive.action
    );
}

#[test]
fn adaptive_tapered_beam_soft_budget_zero_only_aborts_d2_and_preserves_depth_2() {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-10.0, -0.5, -4.0], [10.0, 0.0, 14.0]);
    b.add_static_box([-10.0, 5.3, 5.0], [10.0, 5.8, 18.0]);
    b.add_static_box([-10.0, 5.8, 5.0], [10.0, 7.0, 5.2]);
    let geom = b.build();
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let corridor = NavigationCorridor::from_pts(
        vec![[0.0, 0.0, 0.0], [0.0, 5.8, 6.2], [0.0, 5.8, 14.0]],
        [0.0, 5.8, 14.0],
        MovementProfile::UniversalParkour,
        0,
    );
    let st = AgentState {
        pos: [0.0, 0.0, 0.0],
        vel: [0.0, 0.0, 2.0],
        mode: MoveMode::ParkourGround,
        grounded: true,
        grounded_ticks: 2,
        air_roll_ok: true,
        air_jumps: 1,
        ..AgentState::default()
    };
    let phys = TasPhysics::default();

    let cfg_budget_zero = TasMpcConfig {
        tau_lag_s: 0.0,
        soft_budget_us: 0,
        ..TasMpcConfig::default_const()
    };
    let cfg_d2 = TasMpcConfig {
        adaptive_depth_max: 2,
        soft_budget_us: 100_000,
        ..cfg_budget_zero
    };

    let plan_zero = plan_mpc(
        &st,
        MovementProfile::UniversalParkour,
        &phys,
        &corridor,
        &world,
        None,
        &cfg_budget_zero,
    );
    let plan_d2 = plan_mpc(
        &st,
        MovementProfile::UniversalParkour,
        &phys,
        &corridor,
        &world,
        None,
        &cfg_d2,
    );

    assert_eq!(
        plan_zero.eval_branches, plan_d2.eval_branches,
        "soft_budget_us = 0 must finish d = 0 and d = 1 completely and abort only d = 2 (zero={}, d2={})",
        plan_zero.eval_branches, plan_d2.eval_branches
    );
    assert_eq!(
        plan_zero.action, plan_d2.action,
        "soft_budget_us = 0 must preserve the exact depth = 2 winning action"
    );
    assert!(
        plan_zero.candidates.first().is_some_and(|c| c.feasible),
        "soft_budget_us = 0 fallback plan must remain feasible, got {:?}",
        plan_zero.candidates
    );
}

#[test]
fn adaptive_tapered_beam_triggers_on_chasm_and_setup_actions() {
    // 1. Airborne over a chasm (no floor within 6.5 m below root_state.pos) on a flat trajectory.
    let mut b_chasm = LandscapeGeometryBuilder::new();
    b_chasm.add_static_box([-6.0, 3.5, -10.0], [6.0, 4.0, -4.0]);
    b_chasm.add_static_box([-6.0, 3.5, 10.0], [6.0, 4.0, 20.0]);
    let geom_chasm = b_chasm.build();
    let world_chasm = TasWorldRef {
        geom: Some(&geom_chasm),
        dynamics: &[],
        pits: &[],
    };
    let corr_chasm = NavigationCorridor::from_pts(
        vec![[0.0, 4.0, 0.0], [0.0, 4.0, 15.0]],
        [0.0, 4.0, 15.0],
        MovementProfile::UniversalParkour,
        0,
    );
    let st_chasm = AgentState {
        pos: [0.0, 4.0, 0.0],
        vel: [0.0, 0.0, 10.0],
        mode: MoveMode::ParkourAir,
        grounded: false,
        air_roll_ok: true,
        air_jumps: 1,
        ..AgentState::default()
    };
    let phys = TasPhysics::default();
    let cfg_adaptive = TasMpcConfig {
        tau_lag_s: 0.0,
        soft_budget_us: 100_000,
        ..TasMpcConfig::default_const()
    };
    let cfg_d2 = TasMpcConfig {
        adaptive_depth_max: 2,
        ..cfg_adaptive
    };

    let chasm_adaptive = plan_mpc(
        &st_chasm,
        MovementProfile::UniversalParkour,
        &phys,
        &corr_chasm,
        &world_chasm,
        None,
        &cfg_adaptive,
    );
    let chasm_d2 = plan_mpc(
        &st_chasm,
        MovementProfile::UniversalParkour,
        &phys,
        &corr_chasm,
        &world_chasm,
        None,
        &cfg_d2,
    );
    assert!(
        chasm_adaptive.eval_branches > chasm_d2.eval_branches,
        "airborne chasm crossing must trigger adaptive depth = 3 (adaptive={}, d2={})",
        chasm_adaptive.eval_branches,
        chasm_d2.eval_branches
    );

    // 2. Preserved setup action (WukongCloud AbilityCast(2)) on a flat hallway triggers depth = 3.
    let mut b_flat = LandscapeGeometryBuilder::new();
    b_flat.add_static_box([-6.0, -0.5, -2.0], [6.0, 0.0, 36.0]);
    let geom_flat = b_flat.build();
    let world_flat = TasWorldRef {
        geom: Some(&geom_flat),
        dynamics: &[],
        pits: &[],
    };
    let corr_flat = NavigationCorridor::from_pts(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 30.0]],
        [0.0, 0.0, 30.0],
        MovementProfile::WukongCloud,
        0,
    );
    let mut st_wukong = AgentState::new_grounded([0.0, 0.0, 0.0]);
    st_wukong.grounded_ticks = 2;
    st_wukong.frame_energy = 100.0;

    let setup_adaptive = plan_mpc(
        &st_wukong,
        MovementProfile::WukongCloud,
        &phys,
        &corr_flat,
        &world_flat,
        None,
        &cfg_adaptive,
    );
    let setup_d2 = plan_mpc(
        &st_wukong,
        MovementProfile::WukongCloud,
        &phys,
        &corr_flat,
        &world_flat,
        None,
        &cfg_d2,
    );
    assert!(
        setup_adaptive.eval_branches > setup_d2.eval_branches,
        "preserved setup action (AbilityCast) must trigger adaptive depth = 3 (adaptive={}, d2={})",
        setup_adaptive.eval_branches,
        setup_d2.eval_branches
    );
}

#[test]
fn repro_doorway_lintel_smash_from_11m_flat_corridor() {
    // Flat Orokin hallway with a 2.4 m tall doorway lintel at z = 11.0..12.0 (matching images 6, 8, 10).
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-4.0, -0.5, -2.0], [4.0, 0.0, 22.0]);  // floor
    b.add_static_box([-4.0, 6.0, -2.0], [4.0, 6.5, 22.0]);   // high hall ceiling (6 m)
    b.add_static_box([-4.0, 0.0, 11.0], [-1.2, 6.0, 12.0]);  // left doorframe
    b.add_static_box([1.2, 0.0, 11.0], [4.0, 6.0, 12.0]);    // right doorframe
    b.add_static_box([-1.2, 2.4, 11.0], [1.2, 6.0, 12.0]);   // 2.4 m doorway lintel/arch
    let geom = b.build();

    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let af = NavigationCorridor::from_pts(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 11.5], [0.0, 0.0, 20.0]],
        [0.0, 0.0, 20.0],
        MovementProfile::UniversalParkour,
        0,
    );
    let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
    st.grounded_ticks = 3;
    let phys = TasPhysics::default();
    let cfg = TasMpcConfig {
        tau_lag_s: 0.0,
        ..TasMpcConfig::default_const()
    };

    let plan = plan_mpc(
        &st,
        MovementProfile::UniversalParkour,
        &phys,
        &af,
        &world,
        None,
        &cfg,
    );
    // In live Warframe, a flat BulletJump rises +3.5..+4.5 m over 10-13 m and smashes straight
    // into a 2.4 m doorway lintel (images 6, 8, 10); MPC must choose low-profile Slide/Sprint/GroundRoll.
    assert!(
        !matches!(plan.action, TasAction::BulletJump { .. }),
        "must not fire BulletJump toward a 2.4 m doorway lintel 11 m ahead, got {:?}",
        plan.action
    );
}

#[test]
fn ballistic_carry_horizon_suppresses_flat_bullet_jump_before_corner_and_narrowing() {
    let phys = TasPhysics::default();
    let cfg = TasMpcConfig {
        tau_lag_s: 0.0,
        ..TasMpcConfig::default_const()
    };

    // Case A: 90 deg corner 10 m ahead (inside 7..13 m BJ carry horizon, outside 6 m in_passage).
    let mut b_corner = LandscapeGeometryBuilder::new();
    b_corner.add_static_box([-4.0, -0.5, -2.0], [24.0, 0.0, 14.0]); // floor
    b_corner.add_static_box([-4.0, 0.0, 12.2], [24.0, 4.0, 13.0]); // far wall closing L-turn
    let geom_corner = b_corner.build();
    let world_corner = TasWorldRef {
        geom: Some(&geom_corner),
        dynamics: &[],
        pits: &[],
    };
    let af_corner = NavigationCorridor::from_pts(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 10.0], [20.0, 0.0, 10.0]],
        [20.0, 0.0, 10.0],
        MovementProfile::UniversalParkour,
        0,
    );
    let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
    st.grounded_ticks = 3;
    let plan_corner = plan_mpc(
        &st,
        MovementProfile::UniversalParkour,
        &phys,
        &af_corner,
        &world_corner,
        None,
        &cfg,
    );
    assert!(
        !matches!(plan_corner.action, TasAction::BulletJump { .. }),
        "90 deg corner 10 m ahead (within 13 m BJ carry horizon) must suppress flat BulletJump, got {:?}",
        plan_corner.action
    );

    // Case B: < 0.70 m static narrowing 10 m ahead (clearance 0.60 m at z = 10.0..10.6).
    let mut b_narrow = LandscapeGeometryBuilder::new();
    b_narrow.add_static_box([-5.0, -0.5, -2.0], [5.0, 0.0, 26.0]);
    b_narrow.add_static_box([-5.0, 0.0, 10.0], [-0.60, 4.0, 10.6]);
    b_narrow.add_static_box([0.60, 0.0, 10.0], [5.0, 4.0, 10.6]);
    let geom_narrow = b_narrow.build();
    let world_narrow = TasWorldRef {
        geom: Some(&geom_narrow),
        dynamics: &[],
        pits: &[],
    };
    let af_narrow = NavigationCorridor::from_pts(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 10.3], [0.0, 0.0, 24.0]],
        [0.0, 0.0, 24.0],
        MovementProfile::UniversalParkour,
        0,
    );
    let plan_narrow = plan_mpc(
        &st,
        MovementProfile::UniversalParkour,
        &phys,
        &af_narrow,
        &world_narrow,
        None,
        &cfg,
    );
    assert!(
        !matches!(plan_narrow.action, TasAction::BulletJump { .. }),
        "< 0.70 m narrowing 10 m ahead (within 13 m BJ carry horizon) must suppress flat BulletJump, got {:?}",
        plan_narrow.action
    );

    // Case C: Short-goal corner (`d3(pos, lg) < 12 m`) must not slip through the `< 12 m` loophole,
    // and `sprint_procrast_pen` must be 0.0 (no +0.26 surcharge when carry horizon is blocked).
    let af_short_corner = NavigationCorridor::from_pts(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 8.0], [4.0, 0.0, 8.0]],
        [4.0, 0.0, 8.0],
        MovementProfile::UniversalParkour,
        0,
    );
    let plan_short = plan_mpc(
        &st,
        MovementProfile::UniversalParkour,
        &phys,
        &af_short_corner,
        &world_corner,
        None,
        &cfg,
    );
    assert!(
        !matches!(plan_short.action, TasAction::BulletJump { .. }),
        "8 m corner with d3(pos, lg) < 12 m must suppress flat BulletJump, got {:?}",
        plan_short.action
    );
    let cfg_d1 = TasMpcConfig {
        depth: 1,
        ..cfg
    };
    let plan_d1 = plan_mpc(
        &st,
        MovementProfile::UniversalParkour,
        &phys,
        &af_narrow,
        &world_narrow,
        None,
        &cfg_d1,
    );
    let expected_no_procrast = 0.35 + af_narrow.cost_to_go(*plan_d1.trajectory.last().unwrap());
    assert!(
        plan_d1.best_cost <= expected_no_procrast + 0.05,
        "carry-blocked corridor must drop +0.26 sprint_procrast_pen (best_cost={:.3}, expected<={:.3}, action={:?})",
        plan_d1.best_cost,
        expected_no_procrast + 0.05,
        plan_d1.action
    );
}

#[test]
fn roll_forward_clearance_rejects_ground_roll_and_low_speed_air_roll_under_5_5m() {
    // Wide corridor (`local_clr >= 2.0 m`) with a solid wall 4.8 m ahead (`< 5.5 m` ROLL_FORWARD_CLEAR_M),
    // beyond a single 0.36 s low-speed step so the MPC rollout alone won't collide, proving the
    // mandatory 5.5 m forward clearance gate itself rejects GroundRoll and low-speed AirRoll.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-6.0, -0.5, -2.0], [6.0, 0.0, 14.0]); // floor
    b.add_static_box([-1.0, 0.0, 4.8], [1.0, 3.0, 5.3]);    // pillar blocking forward 4.8 m ahead
    let geom = b.build();
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let af = NavigationCorridor::from_pts(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 12.0]],
        [0.0, 0.0, 12.0],
        MovementProfile::UniversalParkour,
        0,
    );
    let phys = TasPhysics::default();
    let cfg = TasMpcConfig {
        depth: 1,
        tau_lag_s: 0.0,
        ..TasMpcConfig::default_const()
    };

    // Case A: Grounded with 4.8 m forward clearance must NOT pick or emit GroundRoll.
    let mut st_ground = AgentState::new_grounded([0.0, 0.0, 0.0]);
    st_ground.grounded_ticks = 3;
    let plan_ground = plan_mpc(
        &st_ground,
        MovementProfile::UniversalParkour,
        &phys,
        &af,
        &world,
        None,
        &cfg,
    );
    assert!(
        !matches!(plan_ground.action, TasAction::GroundRoll { .. }),
        "GroundRoll must be rejected when forward clearance < 5.5 m, got {:?}",
        plan_ground.action
    );
    assert!(
        !plan_ground.candidates.iter().any(|c| c.name == "GroundRoll"),
        "GroundRoll must not be emitted when forward clearance < 5.5 m, got candidates={:?}",
        plan_ground.candidates
    );

    // Case B: Airborne with low horizontal speed (`vel_xz = 4.0 < 14.0`) and 4.8 m forward clearance
    // must NOT bypass forward clearance check and must reject AirRoll.
    let st_air = AgentState {
        pos: [0.0, 0.8, 0.0],
        vel: [0.0, 0.0, 4.0],
        mode: MoveMode::ParkourAir,
        grounded: false,
        air_roll_ok: true,
        air_jumps: 0,
        ..AgentState::default()
    };
    let plan_air = plan_mpc(
        &st_air,
        MovementProfile::UniversalParkour,
        &phys,
        &af,
        &world,
        None,
        &cfg,
    );
    assert!(
        !matches!(plan_air.action, TasAction::AirRoll { .. } | TasAction::GlideRoll { .. }),
        "AirRoll must be rejected when forward clearance < 5.5 m even at vel_xz < 14.0, got {:?}",
        plan_air.action
    );
    assert!(
        !plan_air.candidates.iter().any(|c| c.name == "AirRoll" || c.name == "GlideRoll"),
        "AirRoll/GlideRoll must not be emitted when forward clearance < 5.5 m at vel_xz < 14.0, got candidates={:?}",
        plan_air.candidates
    );
}





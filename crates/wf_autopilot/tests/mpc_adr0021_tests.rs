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
fn plan_mpc_selects_sprint_before_closed_door_leaf_within_3m() {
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

    // Baseline: closed DoorLeaf > 3.0 m away (4.2 m) does not block high-speed impulses.
    let far_door = DynamicObstacle {
        lo: [-2.0, 0.0, 4.2],
        hi: [2.0, 2.6, 4.5],
        kind: DynamicObstacleKind::DoorLeaf,
        pose: None,
        shape: None,
    };
    let world_far = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[far_door],
        pits: &[],
    };
    let far_plan = plan_mpc(
        &st,
        MovementProfile::UniversalParkour,
        &phys,
        &af,
        &world_far,
        None,
        &cfg,
    );
    assert!(
        matches!(
            far_plan.action,
            TasAction::BulletJump { .. } | TasAction::GroundRoll { .. } | TasAction::Slide { .. }
        ),
        "door > 3.0 m away must allow high-speed impulse, got {:?}",
        far_plan.action
    );

    // Closed DoorLeaf < 3.0 m ahead (height 2.6 >= 1.2) -> filter BJ/Roll/Slide, select Sprint.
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
        matches!(close_plan.action, TasAction::Sprint { .. }),
        "closed DoorLeaf < 3.0 m ahead must select Sprint, got {:?} (candidates={:?})",
        close_plan.action,
        close_plan.candidates
    );
    assert!(
        !close_plan.candidates.iter().any(|c| matches!(
            c.name.as_str(),
            "BulletJump" | "GroundRoll" | "AirRoll" | "GlideRoll" | "Slide"
        )),
        "high-speed impulse maneuvers must be filtered out before closed door, got {:?}",
        close_plan.candidates
    );

    // Short DoorLeaf (hi.y - lo.y < 1.2) is not a closed full-height door -> impulses allowed.
    let short_door = DynamicObstacle {
        lo: [-2.0, 0.0, 2.2],
        hi: [2.0, 0.8, 2.5],
        kind: DynamicObstacleKind::DoorLeaf,
        pose: None,
        shape: None,
    };
    let world_short = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[short_door],
        pits: &[],
    };
    let short_plan = plan_mpc(
        &st,
        MovementProfile::UniversalParkour,
        &phys,
        &af,
        &world_short,
        None,
        &cfg,
    );
    assert!(
        matches!(
            short_plan.action,
            TasAction::BulletJump { .. } | TasAction::GroundRoll { .. } | TasAction::Slide { .. }
        ),
        "DoorLeaf with height < 1.2 m must not suppress impulses, got {:?}",
        short_plan.action
    );
}

#[test]
fn plan_mpc_filters_air_rolls_before_closed_door_leaf_within_3m() {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-8.0, -0.5, -2.0], [8.0, 0.0, 36.0]);
    let geom = b.build();

    let af = NavigationCorridor::from_pts(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 30.0]],
        [0.0, 0.0, 30.0],
        MovementProfile::UniversalParkour,
        0,
    );
    let close_door = DynamicObstacle {
        lo: [-2.0, 0.0, 2.0],
        hi: [2.0, 2.6, 2.3],
        kind: DynamicObstacleKind::DoorLeaf,
        pose: None,
        shape: None,
    };
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[close_door],
        pits: &[],
    };
    let st = AgentState {
        pos: [0.0, 0.6, 0.0],
        vel: [0.0, 0.5, 6.0],
        mode: MoveMode::ParkourAir,
        grounded: false,
        air_roll_ok: true,
        air_jumps: 1,
        ..AgentState::default()
    };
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
        !matches!(
            plan.action,
            TasAction::BulletJump { .. }
                | TasAction::GroundRoll { .. }
                | TasAction::AirRoll { .. }
                | TasAction::GlideRoll { .. }
                | TasAction::Slide { .. }
        ),
        "airborne closed DoorLeaf < 3.0 m guard must filter AirRoll/GlideRoll, got {:?}",
        plan.action
    );
}

#[test]
fn plan_mpc_detects_sloped_ramp_door_and_filters_closed_door_at_depth_1() {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-8.0, -0.5, -2.0], [8.0, 0.0, 36.0]);
    let geom = b.build();

    let phys = TasPhysics::default();
    let cfg = TasMpcConfig {
        tau_lag_s: 0.0,
        ..TasMpcConfig::default_const()
    };

    // 1. Sloped ramp corridor (dy/dz = 0.5): a flat y = pos.y + 1.15 ray passes below lo.y = 1.4,
    //    while the 3D descent ray + 0.20 m AABB pad catches the closed DoorLeaf and forces Sprint.
    let ramp_corridor = NavigationCorridor::from_pts(
        vec![[0.0, 0.0, 0.0], [0.0, 3.0, 6.0], [0.0, 3.0, 24.0]],
        [0.0, 3.0, 24.0],
        MovementProfile::UniversalParkour,
        0,
    );
    let ramp_door = DynamicObstacle {
        lo: [-2.0, 1.4, 2.2],
        hi: [2.0, 4.0, 2.5],
        kind: DynamicObstacleKind::DoorLeaf,
        pose: None,
        shape: None,
    };
    let ramp_world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[ramp_door],
        pits: &[],
    };
    let mut st_ramp = AgentState::new_grounded([0.0, 0.0, 0.0]);
    st_ramp.grounded_ticks = 2;
    let ramp_plan = plan_mpc(
        &st_ramp,
        MovementProfile::UniversalParkour,
        &phys,
        &ramp_corridor,
        &ramp_world,
        None,
        &cfg,
    );
    assert!(
        matches!(ramp_plan.action, TasAction::Sprint { .. }),
        "sloped ramp closed DoorLeaf must select Sprint, got {:?} (candidates={:?})",
        ramp_plan.action,
        ramp_plan.candidates
    );

    // 2. Depth-1 filtering: start 3.4 m from closed DoorLeaf (padded lo.z = 3.2 > 3.0 at depth 0),
    //    touch down at z ~ 0.45 m (within < 3.0 m at depth 1) -> depth-1 impulses (BJ/Roll/Slide) must be suppressed.
    let flat_corridor = NavigationCorridor::from_pts(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 30.0]],
        [0.0, 0.0, 30.0],
        MovementProfile::UniversalParkour,
        0,
    );
    let d1_door = DynamicObstacle {
        lo: [-2.0, 0.0, 3.4],
        hi: [2.0, 2.6, 3.7],
        kind: DynamicObstacleKind::DoorLeaf,
        pose: None,
        shape: None,
    };
    let st_approach = AgentState {
        pos: [0.0, 0.4, 0.0],
        vel: [0.0, -4.0, 4.5],
        mode: MoveMode::ParkourAir,
        grounded: false,
        air_roll_ok: false,
        air_jumps: 0,
        ..AgentState::default()
    };
    let open_world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let door_world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[d1_door],
        pits: &[],
    };
    let open_plan = plan_mpc(
        &st_approach,
        MovementProfile::UniversalParkour,
        &phys,
        &flat_corridor,
        &open_world,
        None,
        &cfg,
    );
    let door_plan = plan_mpc(
        &st_approach,
        MovementProfile::UniversalParkour,
        &phys,
        &flat_corridor,
        &door_world,
        None,
        &cfg,
    );
    let open_end_z = open_plan.trajectory.last().unwrap()[2];
    let door_end_z = door_plan.trajectory.last().unwrap()[2];
    assert!(
        door_plan.eval_branches < open_plan.eval_branches && door_end_z + 1.0 < open_end_z,
        "depth-1 closed DoorLeaf at 3.5 m must filter depth-1 impulses: door(branches={}, end_z={:.2}, traj={:?}) vs open(branches={}, end_z={:.2})",
        door_plan.eval_branches,
        door_end_z,
        door_plan.trajectory,
        open_plan.eval_branches,
        open_end_z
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

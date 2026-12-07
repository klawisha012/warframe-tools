use wf_autopilot::nav_v2::{
    SkillState, SkillTickInput, TacticalSkillExecutor, VerticalAndRecoveryController,
    VerticalRecoveryContext, VAULT_PITCH_MAX_RAD, VAULT_PITCH_MIN_RAD,
};
use wf_autopilot::session_hazards::{HazardDetector, SessionHazardKind};
use wf_autopilot::{AgentState, MovementProfile, TasAction, TasPhysics, TasWorldRef};
use wf_spatial::landscape::LandscapeGeometryBuilder;
use wf_spatial::local_3d::Local3DPath;
use wf_spatial::navmesh::{
    plan_indoor_corridor, CorridorEdgeKind, CorridorSegment, IndoorCorridorQuery, IndoorNavMesh,
    NavMeshBakeConfig, NavMeshQueryBackend, ParkourLinkKind,
};
use wf_spatial::physx::{DynamicObstacle, DynamicObstacleKind};
use wf_spatial::reachability::ReachabilityTable;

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

fn seg_walk(width: f32, ceil_h: f32) -> CorridorSegment {
    CorridorSegment {
        portal_width_m: width,
        ceiling_h_m: ceil_h,
        turn_angle_rad: 0.0,
        edge_kind: CorridorEdgeKind::Walk,
        link_user_id: None,
    }
}

fn seg_parkour(kind: ParkourLinkKind, ceil_h: f32, uid: Option<u32>) -> CorridorSegment {
    CorridorSegment {
        portal_width_m: 3.0,
        ceiling_h_m: ceil_h,
        turn_angle_rad: 0.0,
        edge_kind: CorridorEdgeKind::Parkour(kind),
        link_user_id: uid,
    }
}

#[test]
fn guided_climb_vaults_popup_barrier_with_low_bj_and_uses_dj_under_low_ceiling() {
    // Straight corridor with a 1.35 m PopUpBarrier at z in [5.5, 6.0], tall 4.5 m ceiling.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-3.0, -0.5, -2.0], [3.0, 0.0, 14.0]);
    b.add_static_box([-3.0, 4.5, -2.0], [3.0, 5.0, 14.0]);
    let geom_tall = b.build();

    let barrier = DynamicObstacle {
        lo: [-2.5, 0.0, 5.5],
        hi: [2.5, 1.35, 6.0],
        kind: DynamicObstacleKind::PopUpBarrier,
        pose: None,
        shape: None,
    };
    let dynamics = [barrier];
    let world = TasWorldRef {
        geom: Some(&geom_tall),
        dynamics: &dynamics,
        pits: &[],
    };
    let phys = TasPhysics::default();

    let path = make_path(
        vec![[0.0, 0.0, -2.0], [0.0, 0.0, 1.5], [0.0, 0.0, 8.5], [0.0, 0.0, 12.0]],
        vec![
            seg_walk(4.0, 4.5),
            seg_parkour(ParkourLinkKind::Vault, 4.5, None),
            seg_walk(4.0, 4.5),
        ],
    );

    let mut exec = TacticalSkillExecutor::new();
    let mut ctrl = VerticalAndRecoveryController::new();
    // Start 2.7 m before launch pad so GuidedClimb walks cleanly to launch_pos first.
    let mut st = AgentState::new_grounded([0.0, 0.0, -1.2]);
    let dt = 1.0 / 60.0;

    let mut saw_approach = false;
    let mut saw_vault_bj = false;
    let mut hit_walls = 0usize;

    for i in 0..150 {
        let env = VerticalRecoveryContext {
            now_s: i as f32 * dt,
            ..VerticalRecoveryContext::default()
        };
        let dir = exec.tick_with_extension(
            &SkillTickInput {
                state: &st,
                path: &path,
                geom: Some(&geom_tall),
                dynamics: &dynamics,
                profile: MovementProfile::UniversalParkour,
                stop_goal: None,
                dt_s: dt,
                ahead: None,
            },
            &mut ctrl.as_extension(env),
        );
        if dir.state == SkillState::GuidedClimb {
            match dir.action {
                TasAction::Sprint { .. } if st.grounded && st.pos[2] < 0.3 => {
                    saw_approach = true;
                }
                TasAction::BulletJump { pitch, .. } => {
                    assert!(
                        (VAULT_PITCH_MIN_RAD..=VAULT_PITCH_MAX_RAD).contains(&pitch),
                        "Vault BulletJump pitch must be clamped to {VAULT_PITCH_MIN_RAD}..={VAULT_PITCH_MAX_RAD}, got {pitch}"
                    );
                    assert!(
                        (st.pos[2] - 1.5).abs() <= 1.25,
                        "Vault must walk within 1.2 m of launch pad z=1.5 before launching, launched at z={}",
                        st.pos[2]
                    );
                    saw_vault_bj = true;
                }
                _ => {}
            }
        }
        let res = phys.step_action(
            &st,
            dir.action,
            dt,
            0.36,
            MovementProfile::UniversalParkour,
            &world,
            false,
        );
        if res.hit_wall {
            hit_walls += 1;
        }
        st = res.state;
        if st.grounded && st.pos[2] > 8.0 {
            break;
        }
    }

    assert!(saw_approach, "expected GuidedClimb to walk cleanly to launch pad");
    assert!(saw_vault_bj, "expected low-pitch Vault BulletJump");
    assert_eq!(hit_walls, 0, "Vault over PopUpBarrier must not clip barrier");
    assert!(
        st.pos[2] > 7.5,
        "player must land cleanly past PopUpBarrier (z > 7.5), ended at {:?}",
        st.pos
    );

    // Low-ceiling (< 2.6 m) Vault must emit DoubleJump instead of BulletJump.
    let mut b_low = LandscapeGeometryBuilder::new();
    b_low.add_static_box([-3.0, -0.5, -2.0], [3.0, 0.0, 14.0]);
    b_low.add_static_box([-3.0, 2.35, -2.0], [3.0, 2.8, 14.0]);
    let geom_low = b_low.build();

    let low_path = make_path(
        vec![[0.0, 0.0, 4.4], [0.0, 0.0, 7.2]],
        vec![seg_parkour(ParkourLinkKind::Vault, 2.35, None)],
    );
    let mut exec_low = TacticalSkillExecutor::new();
    let mut ctrl_low = VerticalAndRecoveryController::new();
    let st_low = AgentState::new_grounded([0.0, 0.0, 4.4]);
    let dir_low = exec_low.tick_with_extension(
        &SkillTickInput {
            state: &st_low,
            path: &low_path,
            geom: Some(&geom_low),
            dynamics: &dynamics,
            profile: MovementProfile::UniversalParkour,
            stop_goal: None,
            dt_s: dt,
            ahead: None,
        },
        &mut ctrl_low.as_extension(VerticalRecoveryContext::default()),
    );
    assert_eq!(dir_low.state, SkillState::GuidedClimb);
    assert!(
        matches!(dir_low.action, TasAction::DoubleJump { .. }),
        "Vault under < 2.6 m ceiling must emit DoubleJump, got {:?}",
        dir_low.action
    );
}

#[test]
fn guided_climb_balcony_5_5m_chains_bj_apex_dj_and_air_roll_onto_landing_pad() {
    // Ground floor y = 0, solid balcony wall at z in [6.0, 6.5], raised balcony y = 5.5 at z in [6.0, 14.0].
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-4.0, -0.5, -2.0], [4.0, 0.0, 6.5]);
    b.add_static_box([-4.0, 0.0, 6.0], [4.0, 5.0, 6.5]);
    b.add_static_box([-4.0, 5.0, 6.0], [4.0, 5.5, 14.0]);
    b.add_static_box([-4.0, 10.5, -2.0], [4.0, 11.0, 14.0]);
    let geom = b.build();

    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let phys = TasPhysics::default();

    let path = make_path(
        vec![
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 3.0],
            [0.0, 5.5, 7.2],
            [0.0, 5.5, 13.0],
        ],
        vec![
            seg_walk(4.0, 10.5),
            seg_parkour(ParkourLinkKind::Climb, 10.5, None),
            seg_walk(4.0, 5.0),
        ],
    );

    let mut exec = TacticalSkillExecutor::new();
    let mut ctrl = VerticalAndRecoveryController::new();
    let mut st = AgentState::new_grounded([0.0, 0.0, 0.5]);
    let dt = 1.0 / 60.0;

    let mut saw_bj = false;
    let mut saw_apex_dj = false;
    let mut saw_air_roll = false;
    let mut hit_walls = 0usize;
    let mut max_y = 0.0f32;
    let mut bj_pitch = 0.0f32;
    let mut dj_pos = [0.0f32; 3];

    for i in 0..180 {
        let env = VerticalRecoveryContext {
            now_s: i as f32 * dt,
            ..VerticalRecoveryContext::default()
        };
        let dir = exec.tick_with_extension(
            &SkillTickInput {
                state: &st,
                path: &path,
                geom: Some(&geom),
                dynamics: &[],
                profile: MovementProfile::UniversalParkour,
                stop_goal: None,
                dt_s: dt,
                ahead: None,
            },
            &mut ctrl.as_extension(env),
        );
        if dir.state == SkillState::GuidedClimb {
            match dir.action {
                TasAction::BulletJump { pitch, .. } => {
                    bj_pitch = pitch;
                    assert!(
                        pitch > 0.60,
                        "+5.5 m balcony Climb must use reachability-pitched steep BulletJump, got pitch={pitch}"
                    );
                    saw_bj = true;
                }
                TasAction::DoubleJump { .. } if !st.grounded => {
                    dj_pos = st.pos;
                    assert!(saw_bj, "apex DoubleJump must follow BulletJump");
                    assert!(
                        st.vel[1] <= 2.05 && st.pos[1] < 6.05,
                        "apex DoubleJump should fire near apex (vy<=2.0, y<end+0.5), got y={} vy={}",
                        st.pos[1],
                        st.vel[1]
                    );
                    saw_apex_dj = true;
                }
                TasAction::AirRoll { .. } if !st.grounded => {
                    assert!(
                        st.pos[1] >= 5.2,
                        "AirRoll mantle must wait until y >= end.y - 0.3 (5.2), fired at y={}",
                        st.pos[1]
                    );
                    saw_air_roll = true;
                }
                _ => {}
            }
        }
        let res = phys.step_action(
            &st,
            dir.action,
            dt,
            0.36,
            MovementProfile::UniversalParkour,
            &world,
            false,
        );
        if res.hit_wall {
            hit_walls += 1;
        }
        st = res.state;
        max_y = max_y.max(st.pos[1]);
        if st.grounded && st.pos[1] >= 5.3 && st.pos[2] >= 6.2 {
            break;
        }
    }

    assert!(saw_bj, "expected reachability-pitched BulletJump on +5.5 m Climb");
    assert!(saw_apex_dj, "expected apex DoubleJump on +5.5 m Climb");
    assert!(
        saw_air_roll,
        "expected AirRoll onto +5.5 m landing pad (bj_pitch={bj_pitch}, dj_pos={dj_pos:?}, max_y={max_y}, hit_walls={hit_walls}, end_pos={:?}, grounded={})",
        st.pos,
        st.grounded
    );
    assert_eq!(hit_walls, 0, "+5.5 m balcony Climb must not clip front wall");
    assert!(
        st.grounded && (st.pos[1] - 5.5).abs() < 0.25 && st.pos[2] >= 6.2,
        "expected grounded arrival on +5.5 m balcony, ended at pos={:?} grounded={}",
        st.pos,
        st.grounded
    );
}

#[test]
fn guided_climb_wall_hop_shaft_14m_climbs_real_navmesh_shaft_and_mantles_top() {
    // +14 m vertical shaft:
    // - Lower deck at y = 0.0: x in [-2.0, 2.0], z in [-4.0, 2.0]
    // - Upper deck at y = 14.0: x in [-2.0, 2.0], z in [2.6, 9.0]
    // - Continuous climbable vertical shaft wall on +X at x in [2.0, 2.5], y in [0.0, 18.0]
    // - High ceiling at y = 18.0
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.0, -0.5, -4.0], [2.0, 0.0, 2.0]);
    b.add_static_box([-2.0, 13.5, 2.6], [2.0, 14.0, 9.0]);
    b.add_static_box([2.0, -0.5, -4.0], [2.5, 18.0, 9.0]);
    b.add_static_box([-2.5, -0.5, -4.0], [-2.0, 18.0, 9.0]);
    b.add_static_box([-2.5, 18.0, -4.0], [2.5, 18.5, 9.0]);
    let geom = b.build();

    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach)
        .expect("vertical shaft IndoorNavMesh must bake");

    let path = plan_indoor_corridor(&IndoorCorridorQuery {
        geom: &geom,
        navmesh: Some(&nav),
        start: [0.0, 0.0, -1.5],
        goal: [0.0, 14.0, 6.5],
        dynamics: &[],
        pits: &[],
        reach,
        allow_flight_los: false,
    })
    .expect("IndoorNavMesh must plan corridor up +14 m WallHopShaft");
    assert!(path.reached_goal, "corridor must reach +14 m shaft top");

    let shaft_uid = path
        .segments
        .iter()
        .find_map(|s| {
            (s.edge_kind == CorridorEdgeKind::Parkour(ParkourLinkKind::WallHopShaft))
                .then_some(s.link_user_id)
                .flatten()
        })
        .expect("corridor must include a real WallHopShaft off-mesh link");
    let shaft_spec = nav
        .link_meta(shaft_uid)
        .expect("IndoorNavMesh::link_meta must return WallHopShaft spec");
    assert!(shaft_spec.wall_pos.is_some() && shaft_spec.wall_normal_xz.is_some());

    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let phys = TasPhysics::default();
    let mut exec = TacticalSkillExecutor::new();
    let mut ctrl = VerticalAndRecoveryController::new();
    let mut st = AgentState::new_grounded([0.0, 0.0, -1.5]);
    let dt = 1.0 / 60.0;

    let mut saw_steep_bj = false;
    let mut wall_hop_count = 0usize;
    let mut saw_mantle_air_roll = false;

    for i in 0..360 {
        let env = VerticalRecoveryContext {
            now_s: i as f32 * dt,
            navmesh: Some(&nav),
            reach: Some(reach),
            ..VerticalRecoveryContext::default()
        };
        let dir = exec.tick_with_extension(
            &SkillTickInput {
                state: &st,
                path: &path,
                geom: Some(&geom),
                dynamics: &[],
                profile: MovementProfile::UniversalParkour,
                stop_goal: None,
                dt_s: dt,
                ahead: None,
            },
            &mut ctrl.as_extension(env),
        );
        if dir.state == SkillState::GuidedClimb {
            match dir.action {
                TasAction::BulletJump { pitch, .. } if pitch >= 0.75 => {
                    saw_steep_bj = true;
                }
                TasAction::WallHop { .. } => {
                    wall_hop_count += 1;
                }
                TasAction::AirRoll { .. } if st.pos[1] >= shaft_spec.end[1] - 0.35 => {
                    saw_mantle_air_roll = true;
                }
                _ => {}
            }
        }
        let res = phys.step_action(
            &st,
            dir.action,
            dt,
            0.36,
            MovementProfile::UniversalParkour,
            &world,
            false,
        );
        st = res.state;
        if st.grounded && st.pos[1] >= 13.5 && st.pos[2] >= 2.6 {
            break;
        }
    }

    assert!(saw_steep_bj, "expected steep BulletJump into WallHopShaft wall");
    assert!(
        wall_hop_count >= 3,
        "expected repeating WallHop ladder up +14 m shaft, got {wall_hop_count} hops (end pos={:?})",
        st.pos
    );
    assert!(
        saw_mantle_air_roll,
        "expected top mantle AirRoll onto +14 m landing pad (end pos={:?})",
        st.pos
    );
    assert!(
        st.grounded && (st.pos[1] - 14.0).abs() < 0.3 && st.pos[2] >= 2.6,
        "expected grounded arrival on +14 m shaft top, ended at pos={:?} grounded={}",
        st.pos,
        st.grounded
    );
}

#[test]
fn guided_climb_penalizes_link_after_two_misses_and_reroutes_onto_real_navmesh_stairs() {
    // Balcony room with:
    // - Direct +4.0 m Climb shortcut at x in [-1.1, 1.1], z = 5.5 -> 6.5 (walled off elsewhere)
    // - Walkable side staircase at x in [7.5, 11.0], z in [0.0, 6.0] rising 0.0 -> 4.0 m.
    let mut b = LandscapeGeometryBuilder::new();
    // Lower floor y = 0.0
    b.add_static_box([-4.0, -0.5, -4.0], [12.0, 0.0, 6.0]);
    // Upper balcony y = 4.0
    b.add_static_box([-4.0, 3.5, 6.0], [12.0, 4.0, 12.0]);
    // Ceiling y = 9.5
    b.add_static_box([-4.0, 9.5, -4.0], [12.0, 10.0, 12.0]);
    // Full-height walls blocking climb everywhere along z = 6.0 EXCEPT x in [-1.2, 1.2] and stairs x in [7.5, 11.0]
    b.add_static_box([-4.0, 0.0, 5.7], [-1.2, 9.5, 6.3]);
    b.add_static_box([1.2, 0.0, 5.7], [7.5, 9.5, 6.3]);
    b.add_static_box([11.0, 0.0, 5.7], [12.0, 9.5, 6.3]);
    // 10 walkable stair steps at x in [7.5, 11.0], z = 0.0..6.0 (0.4 m rise, 0.6 m tread)
    for step in 0..10 {
        let z0 = step as f32 * 0.6;
        let z1 = z0 + 0.65;
        let y_top = (step + 1) as f32 * 0.4;
        b.add_static_box([7.5, 0.0, z0], [11.0, y_top, z1]);
    }
    let geom = b.build();

    let reach = ReachabilityTable::default_calibrated();
    let nav = IndoorNavMesh::bake_all(&geom, NavMeshBakeConfig::default(), reach)
        .expect("balcony + stairs IndoorNavMesh must bake");

    let initial_path = plan_indoor_corridor(&IndoorCorridorQuery {
        geom: &geom,
        navmesh: Some(&nav),
        start: [0.0, 0.0, 2.0],
        goal: [0.0, 4.0, 9.0],
        dynamics: &[],
        pits: &[],
        reach,
        allow_flight_los: false,
    })
    .expect("initial corridor must plan");
    assert!(initial_path.reached_goal);

    let climb_uid = initial_path
        .segments
        .iter()
        .find_map(|s| {
            matches!(s.edge_kind, CorridorEdgeKind::Parkour(ParkourLinkKind::Climb))
                .then_some(s.link_user_id)
                .flatten()
        })
        .expect("initial shortest corridor must use direct Climb link");
    let spec = nav
        .link_meta(climb_uid)
        .expect("Climb link metadata must exist");

    let mut exec = TacticalSkillExecutor::new();
    let mut ctrl = VerticalAndRecoveryController::new();
    let dt = 1.0 / 60.0;

    // Simulate 2 missed climb attempts (launch -> airborne mid-climb -> land back below start.y + 1.0).
    for attempt in 1..=2 {
        let env = VerticalRecoveryContext {
            now_s: attempt as f32,
            navmesh: Some(&nav),
            reach: Some(reach),
            ..VerticalRecoveryContext::default()
        };
        // Grounded at launch pad -> launches BulletJump.
        let st_launch = AgentState::new_grounded(spec.start);
        let d_launch = exec.tick_with_extension(
            &SkillTickInput {
                state: &st_launch,
                path: &initial_path,
                geom: Some(&geom),
                dynamics: &[],
                profile: MovementProfile::UniversalParkour,
                stop_goal: None,
                dt_s: dt,
                ahead: None,
            },
            &mut ctrl.as_extension(env),
        );
        assert_eq!(d_launch.state, SkillState::GuidedClimb);
        assert!(matches!(d_launch.action, TasAction::BulletJump { .. }));

        // Airborne mid-attempt (failed to reach balcony top).
        let mut st_air = AgentState::new_grounded([spec.start[0], spec.start[1] + 2.0, spec.start[2]]);
        st_air.grounded = false;
        st_air.vel = [0.0, -2.0, 0.0];
        let _ = exec.tick_with_extension(
            &SkillTickInput {
                state: &st_air,
                path: &initial_path,
                geom: Some(&geom),
                dynamics: &[],
                profile: MovementProfile::UniversalParkour,
                stop_goal: None,
                dt_s: dt,
                ahead: None,
            },
            &mut ctrl.as_extension(env),
        );

        // Land back on lower floor below `spec.start[1] + 1.0` without reaching `spec.end[1] - 0.8`.
        let st_miss = AgentState::new_grounded([spec.start[0], spec.start[1] + 0.1, spec.start[2]]);
        let _ = exec.tick_with_extension(
            &SkillTickInput {
                state: &st_miss,
                path: &initial_path,
                geom: Some(&geom),
                dynamics: &[],
                profile: MovementProfile::UniversalParkour,
                stop_goal: None,
                dt_s: dt,
                ahead: None,
            },
            &mut ctrl.as_extension(env),
        );

        assert_eq!(ctrl.climb_miss_count(climb_uid), attempt as u8);
        if attempt == 1 {
            assert!(
                nav.link_penalty(climb_uid) <= 1.01,
                "first miss must allow a retry before penalizing"
            );
            assert!(!ctrl.request_replan());
        }
    }

    assert!(
        nav.link_penalty(climb_uid) >= 100.0,
        "2nd miss must call nav.penalize_link(uid, 100.0), got penalty={}",
        nav.link_penalty(climb_uid)
    );
    assert!(ctrl.request_replan(), "2nd miss must flag request_replan = true");
    assert_eq!(ctrl.signals().penalized_link_id, Some(climb_uid));

    // Re-query the SAME IndoorNavMesh: Detour must now reroute up the side staircase!
    let rerouted = plan_indoor_corridor(&IndoorCorridorQuery {
        geom: &geom,
        navmesh: Some(&nav),
        start: [0.0, 0.0, 2.0],
        goal: [0.0, 4.0, 9.0],
        dynamics: &[],
        pits: &[],
        reach,
        allow_flight_los: false,
    })
    .expect("rerouted corridor via stairs must succeed");
    assert!(rerouted.reached_goal);
    assert!(
        rerouted.segments.iter().all(|s| s.link_user_id != Some(climb_uid)),
        "rerouted corridor must avoid penalized Climb link {climb_uid}"
    );
    assert!(
        rerouted.pts.iter().any(|p| p[0] >= 6.5),
        "rerouted corridor must take the side staircase (x >= 6.5), got pts={:?}",
        rerouted.pts
    );
}

#[test]
fn guided_drop_avoids_respawn_pit_hops_railing_and_cancels_heavy_landing() {
    // 1. Pit avoidance: Drop landing inside stamped RespawnPit must abort and flag request_replan.
    let mut hazards = HazardDetector::new();
    hazards.stamp_hazard(
        SessionHazardKind::RespawnPit,
        [-2.0, -3.0, 3.0],
        [2.0, 2.0, 8.0],
        [0.0, 0.0, 5.5],
        2.5,
        None,
    );
    let drop_path = make_path(
        vec![[0.0, 6.0, 0.0], [0.0, 6.0, 3.6], [0.0, 0.0, 5.5], [10.0, 0.0, 5.5]],
        vec![
            seg_walk(4.0, 5.0),
            seg_parkour(ParkourLinkKind::Drop, 5.0, Some(77)),
            seg_walk(4.0, 5.0),
        ],
    );
    let mut exec_pit = TacticalSkillExecutor::new();
    let mut ctrl_pit = VerticalAndRecoveryController::new();
    let st_pit = AgentState::new_grounded([0.0, 6.0, 3.4]);
    let dir_pit = exec_pit.tick_with_extension(
        &SkillTickInput {
            state: &st_pit,
            path: &drop_path,
            geom: None,
            dynamics: &[],
            profile: MovementProfile::UniversalParkour,
            stop_goal: None,
            dt_s: 1.0 / 60.0,
            ahead: None,
        },
        &mut ctrl_pit.as_extension(VerticalRecoveryContext {
            now_s: 1.0,
            hazards: Some(&hazards),
            ..VerticalRecoveryContext::default()
        }),
    );
    assert_eq!(dir_pit.state, SkillState::GuidedDrop);
    assert!(
        ctrl_pit.request_replan(),
        "GuidedDrop into RespawnPit must abort and flag request_replan = true"
    );
    assert!(
        dir_pit.move_dir_xz[1] <= 0.0,
        "pit-aborted GuidedDrop must NOT run forward (+Z) off ledge, got {:?}",
        dir_pit.move_dir_xz
    );

    // 2. Railing hop: balcony with 1.0 m railing at z in [4.0, 4.2] hits knee ray (+0.40 m) -> DoubleJump.
    let mut b_rail = LandscapeGeometryBuilder::new();
    b_rail.add_static_box([-4.0, 5.5, -2.0], [4.0, 6.0, 4.2]);
    b_rail.add_static_box([-4.0, 6.0, 4.0], [4.0, 7.0, 4.2]); // 1.0 m railing
    b_rail.add_static_box([-4.0, -0.5, 4.2], [14.0, 0.0, 10.0]);
    let geom_rail = b_rail.build();

    let mut exec_rail = TacticalSkillExecutor::new();
    let mut ctrl_rail = VerticalAndRecoveryController::new();
    let st_rail = AgentState::new_grounded([0.0, 6.0, 3.4]);
    let dir_rail = exec_rail.tick_with_extension(
        &SkillTickInput {
            state: &st_rail,
            path: &drop_path,
            geom: Some(&geom_rail),
            dynamics: &[],
            profile: MovementProfile::UniversalParkour,
            stop_goal: None,
            dt_s: 1.0 / 60.0,
            ahead: None,
        },
        &mut ctrl_rail.as_extension(VerticalRecoveryContext::default()),
    );
    assert_eq!(dir_rail.state, SkillState::GuidedDrop);
    assert!(
        matches!(dir_rail.action, TasAction::DoubleJump { .. }),
        "knee ray hitting balcony railing must emit DoubleJump hop, got {:?}",
        dir_rail.action
    );

    // 3. Clean -6.0 m runoff drop (no railing) turning toward +X lower exit + LandingCancel (zero stagger).
    let mut b_drop = LandscapeGeometryBuilder::new();
    b_drop.add_static_box([-4.0, 5.5, -2.0], [4.0, 6.0, 4.0]);
    b_drop.add_static_box([-4.0, -0.5, 3.5], [14.0, 0.0, 10.0]);
    let geom_drop = b_drop.build();

    let world = TasWorldRef {
        geom: Some(&geom_drop),
        dynamics: &[],
        pits: &[],
    };
    let phys = TasPhysics::default();
    let mut exec_drop = TacticalSkillExecutor::new();
    let mut ctrl_drop = VerticalAndRecoveryController::new();
    let mut st = AgentState::new_grounded([0.0, 6.0, 2.8]);
    let dt = 1.0 / 60.0;

    let mut saw_air_orient_plus_x = false;
    let mut saw_landing_cancel = false;
    let mut landed = false;

    for i in 0..160 {
        let dir = exec_drop.tick_with_extension(
            &SkillTickInput {
                state: &st,
                path: &drop_path,
                geom: Some(&geom_drop),
                dynamics: &[],
                profile: MovementProfile::UniversalParkour,
                stop_goal: None,
                dt_s: dt,
                ahead: None,
            },
            &mut ctrl_drop.as_extension(VerticalRecoveryContext {
                now_s: i as f32 * dt,
                ..VerticalRecoveryContext::default()
            }),
        );
        if dir.state == SkillState::GuidedDrop && !st.grounded {
            if dir.look_dir[0] > 0.85 {
                saw_air_orient_plus_x = true;
            }
            if matches!(dir.action, TasAction::LandingCancel { .. }) {
                saw_landing_cancel = true;
            }
        }
        let res = phys.step_action(
            &st,
            dir.action,
            dt,
            0.36,
            MovementProfile::UniversalParkour,
            &world,
            false,
        );
        let was_air = !st.grounded;
        st = res.state;
        if was_air && st.grounded && st.pos[1] < 0.5 {
            landed = true;
            assert!(
                st.action_lock_s <= 1e-4,
                "LandingCancel must prevent heavy-landing stagger, got action_lock_s={}",
                st.action_lock_s
            );
            break;
        }
    }

    assert!(saw_air_orient_plus_x, "GuidedDrop must orient camera toward +X lower exit mid-air");
    assert!(saw_landing_cancel, "GuidedDrop must emit LandingCancel (Ctrl) before touchdown");
    assert!(landed, "expected clean landing on lower floor y=0.0, ended at {:?}", st.pos);
}

#[test]
fn hazard_recovery_exits_updraft_column_with_single_lateral_air_roll_and_zero_vertical_oscillation() {
    // Hall with walls blocking +Z (z >= 2.2) and -X (x <= -2.2), leaving +X wide open past r + 1.0 = 4.5 m.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-4.0, -0.5, -6.0], [14.0, 0.0, 4.0]);
    b.add_static_box([-4.0, 0.0, 2.2], [14.0, 25.0, 2.8]);  // blocks +Z inside updraft
    b.add_static_box([-2.8, 0.0, -6.0], [-2.2, 25.0, 4.0]); // blocks -X inside updraft
    let geom = b.build();

    let mut hazards = HazardDetector::new();
    hazards.stamp_hazard(
        SessionHazardKind::UpdraftCylinder,
        [-3.5, -6.0, -3.5],
        [3.5, 24.0, 3.5],
        [0.0, 0.0, 0.0],
        3.5,
        None,
    );

    // Goal lies in +X direction past the updraft.
    let path = make_path(
        vec![[0.0, 0.0, 0.0], [12.0, 0.0, 0.0]],
        vec![seg_walk(4.0, 12.0)],
    );

    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let phys = TasPhysics::default();
    let mut exec = TacticalSkillExecutor::new();
    let mut ctrl = VerticalAndRecoveryController::new();
    let mut st = AgentState::new_grounded([0.0, 4.0, 0.0]);
    st.grounded = false;
    st.vel = [0.0, 18.0, 0.0];
    st.air_roll_ok = true;
    st.air_jumps = 1;
    let dt = 1.0 / 60.0;

    let mut air_roll_count = 0usize;
    let mut saw_air_steer = false;

    for i in 0..90 {
        let now_s = 1.0 + i as f32 * dt;
        let dir = exec.tick_with_extension(
            &SkillTickInput {
                state: &st,
                path: &path,
                geom: Some(&geom),
                dynamics: &[],
                profile: MovementProfile::UniversalParkour,
                stop_goal: None,
                dt_s: dt,
                ahead: None,
            },
            &mut ctrl.as_extension(VerticalRecoveryContext {
                now_s,
                hazards: Some(&hazards),
                ..VerticalRecoveryContext::default()
            }),
        );

        if hazards.contains_updraft(st.pos, now_s).is_some() {
            assert_eq!(dir.state, SkillState::HazardRecovery);
            assert!(
                !matches!(
                    dir.action,
                    TasAction::BulletJump { .. }
                        | TasAction::DoubleJump { .. }
                        | TasAction::WallHop { .. }
                ),
                "updraft exit must emit ZERO vertical jump/oscillation actions, got {:?}",
                dir.action
            );
            assert!(
                dir.move_dir_xz[0] > 0.65,
                "clearest lateral exit out of updraft must point +X, got {:?}",
                dir.move_dir_xz
            );
            match dir.action {
                TasAction::AirRoll { .. } => air_roll_count += 1,
                TasAction::Sprint { .. } => saw_air_steer = true,
                other => panic!("unexpected updraft exit action {other:?}"),
            }
        }

        let res = phys.step_action(
            &st,
            dir.action,
            dt,
            0.36,
            MovementProfile::UniversalParkour,
            &world,
            false,
        );
        st = res.state;
        // Simulate continuous updraft lift while inside the cylinder (r = 3.5 m).
        if hazards.contains_updraft(st.pos, now_s).is_some() {
            st.vel[1] = st.vel[1].max(14.0);
        } else if st.pos[0] > 4.5 {
            break;
        }
    }

    assert_eq!(
        air_roll_count, 1,
        "expected exactly ONE lateral AirRoll out of updraft column"
    );
    assert!(saw_air_steer, "expected lateral Sprint air-steer follow-through after AirRoll");
    assert!(ctrl.request_replan(), "updraft entry must flag request_replan = true");
    assert!(
        st.pos[0] > 4.5,
        "player must escape outside updraft radius + 1.0 (x > 4.5), ended at {:?}",
        st.pos
    );
}

#[test]
fn hazard_recovery_escalates_locked_door_without_wall_banging_and_releases_on_alternate_route() {
    let mut hazards = HazardDetector::new();
    let door_center = [0.0, 1.5, 5.0];
    hazards.stamp_hazard(
        SessionHazardKind::LockedDoor,
        [-1.8, 0.0, 4.4],
        [1.8, 3.0, 5.6],
        door_center,
        1.9,
        Some(15.0),
    );

    let blocked_path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 12.0]],
        vec![seg_walk(3.0, 4.0)],
    );

    let mut exec = TacticalSkillExecutor::new();
    let mut ctrl = VerticalAndRecoveryController::new();
    let st = AgentState::new_grounded([0.0, 0.0, 3.6]); // 1.4 m before LockedDoor at z=5.0

    let dir = exec.tick_with_extension(
        &SkillTickInput {
            state: &st,
            path: &blocked_path,
            geom: None,
            dynamics: &[],
            profile: MovementProfile::UniversalParkour,
            stop_goal: None,
            dt_s: 1.0 / 60.0,
            ahead: None,
        },
        &mut ctrl.as_extension(VerticalRecoveryContext {
            now_s: 6.0,
            hazards: Some(&hazards),
            ..VerticalRecoveryContext::default()
        }),
    );

    assert_eq!(dir.state, SkillState::HazardRecovery);
    assert!(
        dir.move_dir_xz[1] <= 0.0,
        "must NOT wall-bang forward (+Z) into LockedDoor, got {:?}",
        dir.move_dir_xz
    );
    let sig = ctrl.take_signals();
    assert!(sig.request_replan, "LockedDoor must flag request_replan = true");
    assert!(
        sig.needs_door_console_escalation,
        "LockedDoor must flag needs_door_console_escalation = true"
    );
    assert_eq!(sig.locked_door_center, Some(door_center));

    // Once GoalRouter replans an alternate route leading AWAY from the locked door (-Z -> -X),
    // HazardRecovery must release so normal locomotion walks down the alternate corridor.
    let alt_path = make_path(
        vec![[0.0, 0.0, 3.6], [0.0, 0.0, 0.0], [-10.0, 0.0, 0.0]],
        vec![seg_walk(3.0, 4.0), seg_walk(3.0, 4.0)],
    );
    let dir_alt = exec.tick_with_extension(
        &SkillTickInput {
            state: &st,
            path: &alt_path,
            geom: None,
            dynamics: &[],
            profile: MovementProfile::UniversalParkour,
            stop_goal: None,
            dt_s: 1.0 / 60.0,
            ahead: None,
        },
        &mut ctrl.as_extension(VerticalRecoveryContext {
            now_s: 6.1,
            hazards: Some(&hazards),
            ..VerticalRecoveryContext::default()
        }),
    );
    assert_ne!(
        dir_alt.state,
        SkillState::HazardRecovery,
        "alternate route clear of LockedDoor must release HazardRecovery"
    );
    assert!(!ctrl.needs_door_console_escalation());
}

#[test]
fn hazard_recovery_static_pin_steps_out_via_clearance_gradient_with_cooldown_and_no_chaining() {
    // Open hall x in [-4.0, 2.0], solid wall on +X at x in [2.0, 2.6].
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-4.5, -0.5, -2.0], [2.6, 0.0, 22.0]);
    b.add_static_box([2.0, 0.0, -2.0], [2.6, 5.0, 22.0]);
    b.add_static_box([-4.5, 5.0, -2.0], [2.6, 5.5, 22.0]);
    let geom = b.build();

    let path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 20.0]],
        vec![seg_walk(4.0, 5.0)],
    );

    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let phys = TasPhysics::default();
    let mut exec = TacticalSkillExecutor::new();
    let mut ctrl = VerticalAndRecoveryController::new();
    let dt = 1.0 / 60.0;

    // Phase 1: Pin player against the +X wall (x = 1.55) with tiny jitter for 1.25 s (75 ticks).
    let mut triggered_tick: Option<usize> = None;
    let mut recovery_dir = [0.0f32; 2];
    let mut st = AgentState::new_grounded([1.55, 0.0, 4.0]);

    for tick in 1..=90 {
        let now_s = tick as f32 * dt;
        // Hold pinned until recovery fires, then simulate real TasPhysics step-out!
        if triggered_tick.is_none() {
            st.pos = [1.55, 0.0, 4.0 + (tick as f32 * 0.4).sin() * 0.12];
            st.vel = [0.0; 3];
            st.grounded = true;
        }
        let dir = exec.tick_with_extension(
            &SkillTickInput {
                state: &st,
                path: &path,
                geom: Some(&geom),
                dynamics: &[],
                profile: MovementProfile::UniversalParkour,
                stop_goal: None,
                dt_s: dt,
                ahead: None,
            },
            &mut ctrl.as_extension(VerticalRecoveryContext {
                now_s,
                ..VerticalRecoveryContext::default()
            }),
        );

        if triggered_tick.is_none() && dir.state == SkillState::HazardRecovery {
            triggered_tick = Some(tick);
            assert!(
                matches!(dir.action, TasAction::GroundRoll { .. }),
                "open-ceiling static pin must emit GroundRoll, got {:?}",
                dir.action
            );
            recovery_dir = dir.move_dir_xz;
        }

        if triggered_tick.is_some() {
            let res = phys.step_action(
                &st,
                dir.action,
                dt,
                0.36,
                MovementProfile::UniversalParkour,
                &world,
                false,
            );
            st = res.state;
            if ctrl.request_replan() {
                break;
            }
        }
    }

    let fired_at = triggered_tick.expect("static pin >= 1.2 s must trigger HazardRecovery");
    assert!(
        fired_at >= 71,
        "static pin must NOT fire before 1.2 s (~72 ticks at 60 Hz), fired at tick {fired_at}"
    );
    assert!(
        recovery_dir[0] < -0.75,
        "clearance_gradient_xz away from +X wall must step -X into open hall, got {recovery_dir:?}"
    );
    assert!(
        ctrl.request_replan(),
        "completed single-step static recovery must flag request_replan = true from open spot"
    );
    assert!(
        st.pos[0] <= -0.1,
        "single GroundRoll step (~2 m) must carry player cleanly off +X wall into open space, ended at {:?}",
        st.pos
    );
    assert!(
        ctrl.recovery_cooldown_remaining_s() >= 1.4,
        "must enforce 1.5 s post-recovery cooldown, got {}",
        ctrl.recovery_cooldown_remaining_s()
    );
    assert_eq!(ctrl.static_recovery_count(), 1);

    // Phase 2: Keep player continuously pinned for 4.0 full seconds after first recovery;
    // with 1.5 s cooldown + 1.2 s stall + 0.35 s step, at most 1 more recovery can fire in 4.0 s
    // (NEVER 5 chained escapes in 4 s!).
    let base_count = ctrl.static_recovery_count();
    let pinned_st = AgentState::new_grounded([1.55, 0.0, 4.0]);
    for i in 0..240 {
        let now_s = 2.0 + i as f32 * dt;
        let _ = exec.tick_with_extension(
            &SkillTickInput {
                state: &pinned_st,
                path: &path,
                geom: Some(&geom),
                dynamics: &[],
                profile: MovementProfile::UniversalParkour,
                stop_goal: None,
                dt_s: dt,
                ahead: None,
            },
            &mut ctrl.as_extension(VerticalRecoveryContext {
                now_s,
                ..VerticalRecoveryContext::default()
            }),
        );
    }
    let extra_recoveries = ctrl.static_recovery_count() - base_count;
    assert!(
        extra_recoveries <= 1,
        "1.5 s cooldown must prevent chained escapes over 4.0 s (expected <= 1, got {extra_recoveries})"
    );

    // Phase 3: Low ceiling (< 1.85 m) static pin uses Slide instead of GroundRoll.
    let mut b_low = LandscapeGeometryBuilder::new();
    b_low.add_static_box([-4.5, -0.5, -2.0], [2.6, 0.0, 22.0]);
    b_low.add_static_box([2.0, 0.0, -2.0], [2.6, 2.0, 22.0]);
    b_low.add_static_box([-4.5, 1.4, -2.0], [2.6, 2.0, 22.0]);
    let geom_low = b_low.build();
    let mut exec_low = TacticalSkillExecutor::new();
    let mut ctrl_low = VerticalAndRecoveryController::new();
    let mut low_action = None;
    for tick in 1..=80 {
        let dir = exec_low.tick_with_extension(
            &SkillTickInput {
                state: &pinned_st,
                path: &path,
                geom: Some(&geom_low),
                dynamics: &[],
                profile: MovementProfile::UniversalParkour,
                stop_goal: None,
                dt_s: dt,
                ahead: None,
            },
            &mut ctrl_low.as_extension(VerticalRecoveryContext {
                now_s: tick as f32 * dt,
                ..VerticalRecoveryContext::default()
            }),
        );
        if dir.state == SkillState::HazardRecovery {
            low_action = Some(dir.action);
            break;
        }
    }
    assert!(
        matches!(low_action, Some(TasAction::Slide { .. })),
        "low-ceiling static pin must recover via Slide, got {low_action:?}"
    );
}

#[test]
fn hazard_recovery_static_pin_exempts_stop_goal_interact_and_opening_door_under_1_2s() {
    let path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 12.0]],
        vec![seg_walk(4.0, 4.0)],
    );
    let dt = 1.0 / 60.0;
    let st = AgentState::new_grounded([0.0, 0.0, 2.0]);

    // 1. Near StopGoal (< 2.5 m) for 2.0 s -> exempt.
    let mut exec_sg = TacticalSkillExecutor::new();
    let mut ctrl_sg = VerticalAndRecoveryController::new();
    for tick in 1..=120 {
        let dir = exec_sg.tick_with_extension(
            &SkillTickInput {
                state: &st,
                path: &path,
                geom: None,
                dynamics: &[],
                profile: MovementProfile::UniversalParkour,
                stop_goal: Some([0.0, 0.0, 3.2]),
                dt_s: dt,
                ahead: None,
            },
            &mut ctrl_sg.as_extension(VerticalRecoveryContext {
                now_s: tick as f32 * dt,
                ..VerticalRecoveryContext::default()
            }),
        );
        assert_ne!(dir.state, SkillState::HazardRecovery, "StopGoal proximity must exempt static pin");
    }

    // 2. Active [X] interact for 2.0 s -> exempt.
    let mut exec_ix = TacticalSkillExecutor::new();
    let mut ctrl_ix = VerticalAndRecoveryController::new();
    for tick in 1..=120 {
        let dir = exec_ix.tick_with_extension(
            &SkillTickInput {
                state: &st,
                path: &path,
                geom: None,
                dynamics: &[],
                profile: MovementProfile::UniversalParkour,
                stop_goal: None,
                dt_s: dt,
                ahead: None,
            },
            &mut ctrl_ix.as_extension(VerticalRecoveryContext {
                now_s: tick as f32 * dt,
                interact_active: true,
                ..VerticalRecoveryContext::default()
            }),
        );
        assert_ne!(dir.state, SkillState::HazardRecovery, "[X] interact must exempt static pin");
    }

    // 3. Opening DoorLeaf directly ahead for 1.0 s (< 1.2 s) -> exempt.
    let door_leaf = [DynamicObstacle {
        lo: [-1.5, 0.0, 3.1],
        hi: [1.5, 2.8, 3.4],
        kind: DynamicObstacleKind::DoorLeaf,
        pose: None,
        shape: None,
    }];
    let mut exec_door = TacticalSkillExecutor::new();
    let mut ctrl_door = VerticalAndRecoveryController::new();
    for tick in 1..=60 {
        let dir = exec_door.tick_with_extension(
            &SkillTickInput {
                state: &st,
                path: &path,
                geom: None,
                dynamics: &door_leaf,
                profile: MovementProfile::UniversalParkour,
                stop_goal: None,
                dt_s: dt,
                ahead: None,
            },
            &mut ctrl_door.as_extension(VerticalRecoveryContext {
                now_s: tick as f32 * dt,
                ..VerticalRecoveryContext::default()
            }),
        );
        assert_ne!(
            dir.state,
            SkillState::HazardRecovery,
            "opening DoorLeaf < 1.2 s must exempt static pin"
        );
    }

    // 4. Explicit waiting_for_opening_door flag -> exempt.
    let mut exec_wait = TacticalSkillExecutor::new();
    let mut ctrl_wait = VerticalAndRecoveryController::new();
    for tick in 1..=100 {
        let dir = exec_wait.tick_with_extension(
            &SkillTickInput {
                state: &st,
                path: &path,
                geom: None,
                dynamics: &[],
                profile: MovementProfile::UniversalParkour,
                stop_goal: None,
                dt_s: dt,
                ahead: None,
            },
            &mut ctrl_wait.as_extension(VerticalRecoveryContext {
                now_s: tick as f32 * dt,
                waiting_for_opening_door: true,
                ..VerticalRecoveryContext::default()
            }),
        );
        assert_ne!(
            dir.state,
            SkillState::HazardRecovery,
            "waiting_for_opening_door must exempt static pin"
        );
    }
}

#[test]
fn guided_climb_gap_leap_crosses_chasm_without_premature_completion() {
    // Two platforms separated by a 6 m chasm (z in [3.0, 9.0]).
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-3.0, -0.5, -2.0], [3.0, 0.0, 3.0]);
    b.add_static_box([-3.0, -0.5, 9.0], [3.0, 0.0, 16.0]);
    let geom = b.build();

    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let phys = TasPhysics::default();
    let path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 2.5], [0.0, 0.0, 9.5], [0.0, 0.0, 15.0]],
        vec![
            seg_walk(4.0, 6.0),
            seg_parkour(ParkourLinkKind::GapLeap, 6.0, None),
            seg_walk(4.0, 6.0),
        ],
    );

    let mut exec = TacticalSkillExecutor::new();
    let mut ctrl = VerticalAndRecoveryController::new();
    let mut st = AgentState::new_grounded([0.0, 0.0, 1.0]);
    let dt = 1.0 / 60.0;
    let mut saw_bj = false;

    for i in 0..160 {
        let dir = exec.tick_with_extension(
            &SkillTickInput {
                state: &st,
                path: &path,
                geom: Some(&geom),
                dynamics: &[],
                profile: MovementProfile::UniversalParkour,
                stop_goal: None,
                dt_s: dt,
                ahead: None,
            },
            &mut ctrl.as_extension(VerticalRecoveryContext {
                now_s: i as f32 * dt,
                ..VerticalRecoveryContext::default()
            }),
        );
        if dir.state == SkillState::GuidedClimb && matches!(dir.action, TasAction::BulletJump { .. })
        {
            saw_bj = true;
        }
        let res = phys.step_action(
            &st,
            dir.action,
            dt,
            0.36,
            MovementProfile::UniversalParkour,
            &world,
            false,
        );
        st = res.state;
        if st.grounded && st.pos[2] >= 9.0 {
            break;
        }
    }

    assert!(saw_bj, "GapLeap must launch BulletJump across chasm");
    assert!(
        st.grounded && st.pos[2] >= 9.0 && st.pos[1].abs() < 0.2,
        "player must land cleanly on far side of chasm (z >= 9.0), ended at pos={:?} grounded={}",
        st.pos,
        st.grounded
    );
}

#[test]
fn guided_climb_refuses_to_latch_when_far_off_launch_floor() {
    let path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 5.5, 2.0], [0.0, 5.5, 16.0]],
        vec![
            seg_parkour(ParkourLinkKind::Climb, 8.0, None),
            seg_walk(4.0, 8.0),
        ],
    );
    let mut exec = TacticalSkillExecutor::new();
    let mut ctrl = VerticalAndRecoveryController::new();
    // Overshot onto a decorative catwalk +13 m above and 12.6 m away from `spec.start`.
    let st = AgentState::new_grounded([12.6, 13.0, 0.0]);
    let env = VerticalRecoveryContext {
        now_s: 1.0,
        ..Default::default()
    };
    let mut ext = ctrl.as_extension(env);
    let dir = exec.tick_with_extension(
        &SkillTickInput {
            state: &st,
            path: &path,
            geom: None,
            dynamics: &[],
            profile: MovementProfile::UniversalParkour,
            stop_goal: None,
            dt_s: 1.0 / 60.0,
            ahead: None,
        },
        &mut ext,
    );
    assert_ne!(
        dir.state,
        SkillState::GuidedClimb,
        "must not re-latch GuidedClimb when far off launch floor, got {:?}",
        dir
    );
    assert_eq!(ctrl.active_climb_link_id(), None);
}

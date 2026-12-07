use std::f32::consts::FRAC_PI_2;

use wf_autopilot::nav_v2::{AheadWindow, CorridorEvent};
use wf_spatial::landscape::LandscapeGeometryBuilder;
use wf_spatial::local_3d::Local3DPath;
use wf_spatial::navmesh::{CorridorEdgeKind, CorridorSegment, ParkourLinkKind};
use wf_spatial::physx::{DynamicObstacle, DynamicObstacleKind, Geometry};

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

/// 4 m wide L-corridor:
/// - Leg 1 (+Z): x in [-2, 2], z in [-2, 16]
/// - Leg 2 (+X): x in [-2, 24], z in [12, 16]
/// - Ceiling at y = 4.0 m, floor at y = 0.0 m.
fn build_wide_l_corridor(ceil_y: f32) -> Geometry {
    let mut b = LandscapeGeometryBuilder::new();
    // Floor
    b.add_static_box([-3.0, -0.5, -3.0], [25.0, 0.0, 17.0]);
    // Ceiling
    b.add_static_box([-3.0, ceil_y, -3.0], [25.0, ceil_y + 0.5, 17.0]);
    // Outer left wall (x <= -2)
    b.add_static_box([-3.0, 0.0, -3.0], [-2.0, ceil_y, 17.0]);
    // Outer far wall (z >= 16)
    b.add_static_box([-3.0, 0.0, 16.0], [25.0, ceil_y, 17.0]);
    // Inner corner wall (x >= 2, z <= 12)
    b.add_static_box([2.0, 0.0, -3.0], [25.0, ceil_y, 12.0]);
    b.build()
}

#[test]
fn ahead_window_detects_l_corner_post_corner_chord_and_signed_lateral_err() {
    let geom = build_wide_l_corridor(4.0);
    let path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 14.0], [22.0, 0.0, 14.0]],
        vec![seg_walk(4.0, 4.0, FRAC_PI_2), seg_walk(4.0, 4.0, 0.0)],
    );

    // Offset +0.8 m to the right (+X when walking +Z).
    let win = AheadWindow::compute([0.8, 0.0, 2.0], &path, None, 4.0, Some(&geom), &[]);
    assert_eq!(win.active_seg_idx, 0);
    assert_eq!(win.active_link_id, None);
    assert!(
        (win.straight_clear_m - 12.0).abs() < 0.35,
        "expected ~12 m straight clear to corner, got {}",
        win.straight_clear_m
    );
    assert!((win.min_ceil_h - 4.0).abs() < 0.05);
    assert!((win.min_width - 4.0).abs() < 0.05);
    assert!(
        (win.lateral_err_m - 0.8).abs() < 0.05,
        "expected +0.8 m signed right lateral err, got {}",
        win.lateral_err_m
    );
    assert!(win.chord_dir_xz[1] > 0.99 && win.chord_dir_xz[0].abs() < 0.05);
    assert!(
        win.post_corner_dir_xz[0] > 0.99 && win.post_corner_dir_xz[1].abs() < 0.05,
        "post_corner_dir_xz must point along +X leg, got {:?}",
        win.post_corner_dir_xz
    );
    assert!(
        matches!(
            win.next_event,
            CorridorEvent::Corner { angle_rad, dist_m }
                if (angle_rad - FRAC_PI_2).abs() < 0.05 && (dist_m - 12.0).abs() < 0.35
        ),
        "expected 90-deg Corner event at ~12 m, got {:?}",
        win.next_event
    );
    assert!(
        (win.lookahead_pt[2] - 6.0).abs() < 0.1 && win.lookahead_pt[0].abs() < 0.1,
        "lookahead_pt should lie 4 m ahead along centerline, got {:?}",
        win.lookahead_pt
    );
}

#[test]
fn ahead_window_capsule_sweep_blocks_tall_pillar_and_popup_barrier_but_allows_door_leaf() {
    let geom = build_wide_l_corridor(4.0);
    let path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 14.0]],
        vec![seg_walk(4.0, 4.0, 0.0)],
    );

    let door_leaf = DynamicObstacle {
        lo: [-1.5, 0.0, 5.0],
        hi: [1.5, 2.5, 5.3],
        kind: DynamicObstacleKind::DoorLeaf,
        pose: None,
        shape: None,
    };
    let win_door = AheadWindow::compute([0.0, 0.0, 0.0], &path, None, 4.0, Some(&geom), &[door_leaf]);
    assert!(
        win_door.straight_clear_m > 13.5,
        "DoorLeaf must remain passable, got straight_clear_m={}",
        win_door.straight_clear_m
    );

    let pillar = DynamicObstacle {
        lo: [-0.8, 0.0, 6.0],
        hi: [0.8, 3.5, 6.8],
        kind: DynamicObstacleKind::TallPillar,
        pose: None,
        shape: None,
    };
    let win_pillar = AheadWindow::compute([0.0, 0.0, 0.0], &path, None, 4.0, Some(&geom), &[pillar]);
    assert!(
        win_pillar.straight_clear_m < 6.0 && win_pillar.straight_clear_m > 4.5,
        "TallPillar at z=6 m must clamp straight_clear_m, got {}",
        win_pillar.straight_clear_m
    );

    let barrier = DynamicObstacle {
        lo: [-1.0, 0.0, 7.0],
        hi: [1.0, 1.4, 7.5],
        kind: DynamicObstacleKind::PopUpBarrier,
        pose: None,
        shape: None,
    };
    let win_barrier = AheadWindow::compute([0.0, 0.0, 0.0], &path, None, 4.0, Some(&geom), &[barrier]);
    assert!(
        win_barrier.straight_clear_m < 7.0 && win_barrier.straight_clear_m > 5.5,
        "PopUpBarrier at z=7 m must clamp straight_clear_m, got {}",
        win_barrier.straight_clear_m
    );
}

#[test]
fn ahead_window_stops_straight_clear_at_low_vent_narrow_width_parkour_edge_and_stop_goal() {
    // Low vent at z=11..19 m after an 11 m tall hall: at z=0, straight_clear=11 and min_ceil_h=4.0;
    // at z=9 (2 m before vent), min_ceil_h drops to 1.4 so CornerSlideRoll enters Slide smoothly.
    let vent_path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 11.0], [0.0, 0.0, 19.0]],
        vec![
            seg_walk(3.5, 4.0, 0.0),
            CorridorSegment {
                portal_width_m: 2.0,
                ceiling_h_m: 1.4,
                turn_angle_rad: 0.0,
                edge_kind: CorridorEdgeKind::LowVent,
                link_user_id: None,
            },
        ],
    );
    let far = AheadWindow::compute([0.0, 0.0, 0.0], &vent_path, None, 3.5, None, &[]);
    assert!((far.straight_clear_m - 11.0).abs() < 0.05);
    assert!(far.min_ceil_h >= 3.9, "distant vent must not poison current hall min_ceil_h");
    assert!(matches!(far.next_event, CorridorEvent::LowVent { dist_m, ceil_h_m } if (dist_m - 11.0).abs() < 0.1 && (ceil_h_m - 1.4).abs() < 0.05));

    let near = AheadWindow::compute([0.0, 0.0, 9.0], &vent_path, None, 3.5, None, &[]);
    assert!((near.straight_clear_m - 2.0).abs() < 0.05);
    assert!(near.min_ceil_h < 1.85, "imminent vent must report min_ceil_h < 1.85");

    // Parkour edge at z=8 m.
    let pk_path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 8.0], [0.0, 4.5, 10.0]],
        vec![
            seg_walk(3.5, 4.0, 0.0),
            CorridorSegment {
                portal_width_m: 3.0,
                ceiling_h_m: 6.0,
                turn_angle_rad: 0.0,
                edge_kind: CorridorEdgeKind::Parkour(ParkourLinkKind::Climb),
                link_user_id: Some(42),
            },
        ],
    );
    let pk = AheadWindow::compute([0.0, 0.0, 0.0], &pk_path, None, 3.5, None, &[]);
    assert!((pk.straight_clear_m - 8.0).abs() < 0.05);
    assert!(matches!(
        pk.next_event,
        CorridorEvent::ParkourEdge {
            kind: ParkourLinkKind::Climb,
            dist_m,
            link_user_id: Some(42),
        } if (dist_m - 8.0).abs() < 0.1
    ));

    // Narrow constriction (< 1.1 m) stops straight_clear_m.
    let narrow_path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 7.0], [0.0, 0.0, 15.0]],
        vec![seg_walk(3.5, 4.0, 0.0), seg_walk(0.95, 4.0, 0.0)],
    );
    let narrow = AheadWindow::compute([0.0, 0.0, 0.0], &narrow_path, None, 3.5, None, &[]);
    assert!((narrow.straight_clear_m - 7.0).abs() < 0.05);

    // StopGoal clamps straight_clear_m and emits StopGoal event.
    let sg_path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 25.0]],
        vec![seg_walk(4.0, 4.0, 0.0)],
    );
    let sg = AheadWindow::compute([0.0, 0.0, 0.0], &sg_path, Some([0.0, 0.0, 9.0]), 3.5, None, &[]);
    assert!((sg.straight_clear_m - 9.0).abs() < 0.05);
    assert!(matches!(sg.next_event, CorridorEvent::StopGoal { dist_m, .. } if (dist_m - 9.0).abs() < 0.05));
}

use wf_autopilot::nav_v2::{
    SkillContext, SkillDirective, SkillExtension, SkillState, SkillTickInput,
    TacticalSkillExecutor,
};
use wf_autopilot::{AgentState, MovementProfile, TasAction, TasPhysics, TasWorldRef};

/// 4 m wide L-corridor with a 14.5 m +Z leg (containing a 2.4 m doorway lintel at z=6.5..7.1)
/// and a 24 m +X leg at z in [12.5, 16.5] so BulletJump -> AirRoll -> DJ 90-deg corner -> LandingCancel
/// chains seamlessly in one airborne sequence under real `TasPhysics`.
fn build_parkour_chain_corridor() -> Geometry {
    let mut b = LandscapeGeometryBuilder::new();
    // Floor
    b.add_static_box([-3.0, -0.5, -3.0], [28.0, 0.0, 17.5]);
    // Main ceiling at y = 4.5 m
    b.add_static_box([-3.0, 4.5, -3.0], [28.0, 5.0, 17.5]);
    // Outer left wall (x <= -2)
    b.add_static_box([-3.0, 0.0, -3.0], [-2.0, 4.5, 17.5]);
    // Outer far wall (z >= 16.5)
    b.add_static_box([-3.0, 0.0, 16.5], [28.0, 4.5, 17.5]);
    // Inner corner wall (x >= 2, z <= 12.5)
    b.add_static_box([2.0, 0.0, -3.0], [28.0, 4.5, 12.5]);
    // 2.4 m doorway lintel across leg 1 at z in [6.5, 7.1] (open below y = 2.4 m)
    b.add_static_box([-2.0, 2.4, 6.5], [2.0, 4.5, 7.1]);
    b.build()
}

#[test]
fn full_parkour_chain_bj_air_roll_dj_90_deg_corner_landing_slide() {
    let geom = build_parkour_chain_corridor();
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let phys = TasPhysics::default();
    let path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 14.5], [26.0, 0.0, 14.5]],
        vec![seg_walk(4.0, 4.5, FRAC_PI_2), seg_walk(4.0, 4.5, 0.0)],
    );

    let mut exec = TacticalSkillExecutor::new();
    let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
    let dt = 1.0 / 60.0;

    let mut saw_bj_low_pitch = false;
    let mut saw_air_roll = false;
    let mut saw_dj_corner = false;
    let mut saw_landing_cancel = false;
    let mut hit_walls = 0usize;
    let mut hit_log: Vec<String> = Vec::new();

    for tick in 0..180 {
        let dir = exec.tick(&SkillTickInput {
            state: &st,
            path: &path,
            geom: Some(&geom),
            dynamics: &[],
            profile: MovementProfile::UniversalParkour,
            stop_goal: None,
            dt_s: dt,
            ahead: None,
        });

        match dir.action {
            TasAction::BulletJump { pitch, .. } if dir.state == SkillState::ParkourLaunch => {
                assert!(
                    (0.02..=0.08).contains(&pitch),
                    "ParkourLaunch BulletJump pitch must stay in 0.02..=0.08 rad, got {pitch}"
                );
                saw_bj_low_pitch = true;
            }
            TasAction::AirRoll { .. } if dir.state == SkillState::AirChain => {
                assert!(saw_bj_low_pitch, "AirRoll must follow BulletJump");
                saw_air_roll = true;
            }
            TasAction::DoubleJump { dir: dj_dir } if dir.state == SkillState::AirChain => {
                if dj_dir[0] > 0.70 {
                    saw_dj_corner = true;
                }
            }
            TasAction::LandingCancel { .. } if dir.state == SkillState::AirChain => {
                saw_landing_cancel = true;
            }
            _ => {}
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
            hit_log.push(format!(
                "tick={tick} pos={:?} vel={:?} act={:?} reason={} normal={:?}",
                st.pos, st.vel, dir.action, dir.reason, res.hit_normal
            ));
        }
        st = res.state;
        if st.grounded {
            st.air_jumps = 1;
            st.air_roll_ok = true;
            st.grounded_ticks = st.grounded_ticks.saturating_add(1);
        } else {
            st.grounded_ticks = 0;
        }
        if saw_bj_low_pitch && saw_air_roll && saw_dj_corner && saw_landing_cancel && st.pos[0] > 10.0
        {
            break;
        }
    }

    assert!(saw_bj_low_pitch, "expected low-pitch BulletJump launch");
    assert!(saw_air_roll, "expected mid-air AirRoll at t_air >= 0.18 s");
    assert!(saw_dj_corner, "expected DoubleJump 90-deg corner redirect into +X");
    assert!(saw_landing_cancel, "expected LandingCancel (Landing Slide) on fast descent");
    assert_eq!(
        hit_walls, 0,
        "clean parkour chain must not clip walls or 2.4 m lintel: {hit_log:?}"
    );
    assert!(
        st.pos[0] > 8.0,
        "expected strong progress down +X leg after cornering, ended at {:?}",
        st.pos
    );
}

#[test]
fn parkour_launch_respects_doorway_exit_threshold_and_stop_goal_guard() {
    let mut exec = TacticalSkillExecutor::new();
    let st = AgentState::new_grounded([0.0, 0.0, 2.0]);

    // 7.2 m clear corridor right after a Doorway segment: >= 6.5 m -> ParkourLaunch fires.
    let door_exit_path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 1.5], [0.0, 0.0, 9.2], [10.0, 0.0, 9.2]],
        vec![
            CorridorSegment {
                portal_width_m: 1.6,
                ceiling_h_m: 2.7,
                turn_angle_rad: 0.0,
                edge_kind: CorridorEdgeKind::Doorway,
                link_user_id: None,
            },
            seg_walk(3.5, 4.0, FRAC_PI_2),
            seg_walk(3.5, 4.0, 0.0),
        ],
    );
    let d_door = exec.tick(&SkillTickInput {
        state: &st,
        path: &door_exit_path,
        geom: None,
        dynamics: &[],
        profile: MovementProfile::UniversalParkour,
        stop_goal: None,
        dt_s: 1.0 / 60.0,
        ahead: None,
    });
    assert_eq!(d_door.state, SkillState::ParkourLaunch);
    assert!(matches!(d_door.action, TasAction::BulletJump { pitch, .. } if (0.02..=0.08).contains(&pitch)));

    // Same 7.2 m clear distance WITHOUT doorway exit: < 9.5 m -> CornerSlideRoll (GroundRoll).
    let plain_path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 9.2], [10.0, 0.0, 9.2]],
        vec![seg_walk(3.5, 4.0, FRAC_PI_2), seg_walk(3.5, 4.0, 0.0)],
    );
    let d_plain = exec.tick(&SkillTickInput {
        state: &st,
        path: &plain_path,
        geom: None,
        dynamics: &[],
        profile: MovementProfile::UniversalParkour,
        stop_goal: None,
        dt_s: 1.0 / 60.0,
        ahead: None,
    });
    assert_eq!(d_plain.state, SkillState::CornerSlideRoll);
    assert!(matches!(d_plain.action, TasAction::GroundRoll { .. }));

    // Long 20 m corridor with StopGoal 10 m ahead (< 12 m): must NOT BulletJump.
    let stop_path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 20.0]],
        vec![seg_walk(4.0, 4.0, 0.0)],
    );
    let d_stop = exec.tick(&SkillTickInput {
        state: &st,
        path: &stop_path,
        geom: None,
        dynamics: &[],
        profile: MovementProfile::UniversalParkour,
        stop_goal: Some([0.0, 0.0, 12.0]),
        dt_s: 1.0 / 60.0,
        ahead: None,
    });
    assert_ne!(
        d_stop.state,
        SkillState::ParkourLaunch,
        "StopGoal < 12 m ahead must suppress BulletJump"
    );
}

#[test]
fn air_chain_brakes_with_aim_glide_counter_wasd_on_wall_hit_or_fast_stop_goal() {
    // Wall 4.5 m ahead along +Z while flying at 22 m/s (vel * 0.35 = 7.7 m hits wall).
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-3.0, -0.5, -2.0], [3.0, 0.0, 6.0]);
    b.add_static_box([-3.0, 0.0, 4.5], [3.0, 4.0, 5.5]);
    let geom = b.build();

    let path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 4.0], [10.0, 0.0, 4.0]],
        vec![seg_walk(4.0, 4.0, FRAC_PI_2), seg_walk(4.0, 4.0, 0.0)],
    );
    let mut st = AgentState::new_grounded([0.0, 1.2, 0.0]);
    st.grounded = false;
    st.vel = [0.0, 0.5, 22.0];
    st.air_jumps = 0;
    st.air_roll_ok = false;

    let mut exec = TacticalSkillExecutor::new();
    let dir = exec.tick(&SkillTickInput {
        state: &st,
        path: &path,
        geom: Some(&geom),
        dynamics: &[],
        profile: MovementProfile::UniversalParkour,
        stop_goal: None,
        dt_s: 1.0 / 60.0,
        ahead: None,
    });
    assert_eq!(dir.state, SkillState::AirChain);
    assert!(
        matches!(dir.action, TasAction::AimGlide { dir: d } if d[1] < -0.7),
        "imminent wall hit must trigger AimGlide + counter-WASD brake, got {:?}",
        dir.action
    );

    // Fast approach toward StopGoal < 10 m ahead with open air -> AimGlide + counter-WASD.
    let open_path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 15.0]],
        vec![seg_walk(4.0, 4.0, 0.0)],
    );
    st.vel = [0.0, 0.0, 14.0];
    let dir_stop = exec.tick(&SkillTickInput {
        state: &st,
        path: &open_path,
        geom: None,
        dynamics: &[],
        profile: MovementProfile::UniversalParkour,
        stop_goal: Some([0.0, 0.0, 7.0]),
        dt_s: 1.0 / 60.0,
        ahead: None,
    });
    assert_eq!(dir_stop.state, SkillState::AirChain);
    assert!(
        matches!(dir_stop.action, TasAction::AimGlide { dir: d } if d[1] < -0.7),
        "fast StopGoal < 10 m approach must trigger AimGlide brake, got {:?}",
        dir_stop.action
    );
}

#[test]
fn low_vent_slide_holds_crouch_until_live_ceiling_clears_2_0_m() {
    // Straight corridor with a 1.4 m low vent roof spanning z in [4.0, 12.0].
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-2.5, -0.5, -2.0], [2.5, 0.0, 26.0]);
    b.add_static_box([-2.5, 4.0, -2.0], [2.5, 4.5, 4.0]);
    b.add_static_box([-2.5, 1.4, 4.0], [2.5, 4.5, 12.0]);
    b.add_static_box([-2.5, 4.0, 12.0], [2.5, 4.5, 26.0]);
    let geom = b.build();

    let path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 4.0], [0.0, 0.0, 12.0], [0.0, 0.0, 25.0]],
        vec![
            seg_walk(4.0, 4.0, 0.0),
            CorridorSegment {
                portal_width_m: 2.0,
                ceiling_h_m: 1.4,
                turn_angle_rad: 0.0,
                edge_kind: CorridorEdgeKind::LowVent,
                link_user_id: None,
            },
            seg_walk(4.0, 4.0, 0.0),
        ],
    );

    let mut exec = TacticalSkillExecutor::new();
    // Sweep across approach, entire low vent interior (including lip at z=11.9), and exit.
    for z in [2.0f32, 3.5, 4.5, 6.0, 8.0, 10.0, 11.9] {
        let mut st = AgentState::new_grounded([0.0, 0.0, z]);
        st.vel = [0.0, 0.0, 8.0];
        let dir = exec.tick(&SkillTickInput {
            state: &st,
            path: &path,
            geom: Some(&geom),
            dynamics: &[],
            profile: MovementProfile::UniversalParkour,
            stop_goal: None,
            dt_s: 1.0 / 60.0,
            ahead: None,
        });
        assert_eq!(dir.state, SkillState::CornerSlideRoll, "must stay in CornerSlideRoll at z={z}");
        assert!(
            matches!(dir.action, TasAction::Slide { .. }),
            "must hold Slide through low vent at z={z}, got {:?}",
            dir.action
        );
    }

    // Past the vent exit (z = 13.0, live_ceil_h = 4.0 >= 2.0, 12 m clear ahead): releases Slide!
    let mut st_out = AgentState::new_grounded([0.0, 0.0, 13.0]);
    st_out.vel = [0.0, 0.0, 8.0];
    let dir_out = exec.tick(&SkillTickInput {
        state: &st_out,
        path: &path,
        geom: Some(&geom),
        dynamics: &[],
        profile: MovementProfile::UniversalParkour,
        stop_goal: None,
        dt_s: 1.0 / 60.0,
        ahead: None,
    });
    assert!(
        !matches!(dir_out.action, TasAction::Slide { .. }),
        "must exit Slide once live ceiling clears >= 2.0 m, got {:?}",
        dir_out.action
    );
}

#[test]
fn curb_step_auto_hop_fires_at_0_25_s_on_1m_step_and_not_on_full_wall() {
    // +1.0 m raised platform starting at z = 0.7 m (knee +0.40 m hits, chest +1.35 m is clear).
    let mut b_step = LandscapeGeometryBuilder::new();
    b_step.add_static_box([-3.0, -0.5, -2.0], [3.0, 0.0, 6.0]);
    b_step.add_static_box([-3.0, 0.0, 0.7], [3.0, 1.0, 6.0]);
    let geom_step = b_step.build();

    let path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 1.0, 4.0]],
        vec![seg_walk(4.0, 4.0, 0.0)],
    );
    let mut st = AgentState::new_grounded([0.0, 0.0, 0.0]);
    st.vel = [0.0, 0.0, 0.4];

    let mut exec = TacticalSkillExecutor::new();
    let dt = 1.0 / 60.0;
    let mut hop_tick: Option<usize> = None;
    for tick in 1..=20 {
        let dir = exec.tick(&SkillTickInput {
            state: &st,
            path: &path,
            geom: Some(&geom_step),
            dynamics: &[],
            profile: MovementProfile::UniversalParkour,
            stop_goal: None,
            dt_s: dt,
            ahead: None,
        });
        if matches!(dir.action, TasAction::DoubleJump { .. }) && dir.reason == "curb_step_auto_hop" {
            hop_tick = Some(tick);
            break;
        }
    }
    let fired_at = hop_tick.expect("expected 0.25 s curb/step auto-hop DoubleJump");
    assert!(
        (15..=16).contains(&fired_at),
        "curb auto-hop should fire at ~0.25 s (tick 15-16 at 60 Hz), fired at tick {fired_at}"
    );

    // Full-height solid wall at z = 0.7 m (both knee +0.40 m and chest +1.35 m hit): NEVER hop!
    let mut b_wall = LandscapeGeometryBuilder::new();
    b_wall.add_static_box([-3.0, -0.5, -2.0], [3.0, 0.0, 6.0]);
    b_wall.add_static_box([-3.0, 0.0, 0.7], [3.0, 4.0, 1.5]);
    let geom_wall = b_wall.build();
    let mut exec_wall = TacticalSkillExecutor::new();
    for _ in 0..35 {
        let dir = exec_wall.tick(&SkillTickInput {
            state: &st,
            path: &path,
            geom: Some(&geom_wall),
            dynamics: &[],
            profile: MovementProfile::UniversalParkour,
            stop_goal: None,
            dt_s: dt,
            ahead: None,
        });
        assert_ne!(
            dir.reason, "curb_step_auto_hop",
            "solid full-height wall must NOT trigger curb auto-hop"
        );
    }
}

#[test]
fn zero_180_deg_sprint_oscillation_across_100_ticks_against_corner_and_step() {
    let geom = build_wide_l_corridor(4.0);
    let path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 14.0], [22.0, 0.0, 14.0]],
        vec![seg_walk(4.0, 4.0, FRAC_PI_2), seg_walk(4.0, 4.0, 0.0)],
    );
    let mut exec = TacticalSkillExecutor::new();
    let mut prev_dir: Option<[f32; 2]> = None;
    let mut saw_pre_turn = false;

    for tick in 0..100 {
        // Simulate subtle corner-bump jitter around z = 11.2 (2.8 m before the 90-deg corner).
        let jx = ((tick as f32 * 0.7).sin()) * 0.35;
        let jz = ((tick as f32 * 1.1).cos()) * 0.25;
        let mut st = AgentState::new_grounded([jx, 0.0, 11.2 + jz]);
        st.vel = [0.0, 0.0, 4.5];
        let dir = exec.tick(&SkillTickInput {
            state: &st,
            path: &path,
            geom: Some(&geom),
            dynamics: &[],
            profile: MovementProfile::UniversalParkour,
            stop_goal: None,
            dt_s: 1.0 / 60.0,
            ahead: None,
        });
        assert_eq!(dir.state, SkillState::CornerSlideRoll);
        if dir.pre_turn_camera && dir.look_dir[0] > 0.9 {
            saw_pre_turn = true;
        }
        if let Some(prev) = prev_dir {
            let dot = prev[0] * dir.move_dir_xz[0] + prev[1] * dir.move_dir_xz[1];
            assert!(
                dot > 0.0,
                "180-deg oscillation detected at tick {tick}: prev={prev:?}, cur={:?}, dot={dot}",
                dir.move_dir_xz
            );
        }
        prev_dir = Some(dir.move_dir_xz);
    }
    assert!(
        saw_pre_turn,
        "CornerSlideRoll must set pre_turn_camera=true pointing look_dir at post_corner_dir_xz"
    );

    // Also verify zero 180-deg oscillation across 100 ticks pushed up against a +1 m step lip.
    let mut b_step = LandscapeGeometryBuilder::new();
    b_step.add_static_box([-3.0, -0.5, -2.0], [3.0, 0.0, 8.0]);
    b_step.add_static_box([-3.0, 0.0, 1.0], [3.0, 1.0, 8.0]);
    let geom_step = b_step.build();
    let step_path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 1.0, 6.0]],
        vec![seg_walk(4.0, 4.0, 0.0)],
    );
    let mut exec_step = TacticalSkillExecutor::new();
    let mut prev_step_dir: Option<[f32; 2]> = None;
    for tick in 0..100 {
        let jz = ((tick as f32 * 0.9).sin()) * 0.15;
        let mut st = AgentState::new_grounded([0.0, 0.0, 0.55 + jz]);
        st.vel = [0.0, 0.0, 3.0];
        let dir = exec_step.tick(&SkillTickInput {
            state: &st,
            path: &step_path,
            geom: Some(&geom_step),
            dynamics: &[],
            profile: MovementProfile::UniversalParkour,
            stop_goal: None,
            dt_s: 1.0 / 60.0,
            ahead: None,
        });
        if let Some(prev) = prev_step_dir {
            let dot = prev[0] * dir.move_dir_xz[0] + prev[1] * dir.move_dir_xz[1];
            assert!(
                dot > 0.0,
                "180-deg step oscillation at tick {tick}: prev={prev:?}, cur={:?}",
                dir.move_dir_xz
            );
        }
        prev_step_dir = Some(dir.move_dir_xz);
    }

    // Also verify mid-air DoubleJump triggers when |lateral_err_m| > 1.2 m with air_jumps > 0.
    let straight_path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 20.0]],
        vec![seg_walk(4.0, 4.0, 0.0)],
    );
    let mut air_drift = AgentState::new_grounded([1.5, 1.5, 4.0]);
    air_drift.grounded = false;
    air_drift.vel = [0.0, 0.5, 12.0];
    air_drift.air_jumps = 1;
    let mut exec_air = TacticalSkillExecutor::new();
    let dir_drift = exec_air.tick(&SkillTickInput {
        state: &air_drift,
        path: &straight_path,
        geom: None,
        dynamics: &[],
        profile: MovementProfile::UniversalParkour,
        stop_goal: None,
        dt_s: 1.0 / 60.0,
        ahead: None,
    });
    assert_eq!(dir_drift.state, SkillState::AirChain);
    assert!(
        matches!(dir_drift.action, TasAction::DoubleJump { dir: d } if d[0] < -0.15 && d[1] > 0.5),
        "lateral drift |err| > 1.2 m must trigger centerline-correcting DoubleJump, got {:?}",
        dir_drift.action
    );
}

#[test]
fn skill_extension_hook_cleanly_dispatches_wave3_states() {
    struct MockWave3Ext;
    impl SkillExtension for MockWave3Ext {
        fn try_precision_arrival(&mut self, ctx: &SkillContext<'_>) -> Option<SkillDirective> {
            if matches!(ctx.ahead.next_event, CorridorEvent::StopGoal { dist_m, .. } if dist_m < 3.0)
            {
                return Some(SkillDirective {
                    state: SkillState::PrecisionArrival,
                    action: TasAction::Sprint { dir: [0.0, 0.0] },
                    move_dir_xz: [0.0, 0.0],
                    look_dir: [0.0, 0.0, 1.0],
                    pre_turn_camera: false,
                    reason: "wave3_precision_arrival",
                });
            }
            None
        }
    }

    let path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 2.0]],
        vec![seg_walk(4.0, 4.0, 0.0)],
    );
    let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
    let mut exec = TacticalSkillExecutor::new();
    let mut ext = MockWave3Ext;
    let dir = exec.tick_with_extension(
        &SkillTickInput {
            state: &st,
            path: &path,
            geom: None,
            dynamics: &[],
            profile: MovementProfile::UniversalParkour,
            stop_goal: Some([0.0, 0.0, 2.0]),
            dt_s: 1.0 / 60.0,
            ahead: None,
        },
        &mut ext,
    );
    assert_eq!(dir.state, SkillState::PrecisionArrival);
    assert_eq!(dir.reason, "wave3_precision_arrival");
}

use wf_autopilot::nav_v2::{
    FlatInputOwner, PredictiveArbiterInput, PredictiveInputArbiter, HARD_CAM_ACCEL_RAD_S2,
    NOMINAL_CAM_ACCEL_RAD_S2,
};
use wf_autopilot::tas_arbiter::{
    matrix_from_yaw_pitch, SCAN_A, SCAN_CTRL, SCAN_SHIFT, SCAN_SPACE, SCAN_W, SCAN_X,
};

#[test]
fn predictive_corner_pre_turn_aligns_within_5_deg_under_75_rad_s2_and_fires_bj_with_0_ms_pause() {
    let geom = build_wide_l_corridor(4.0);
    // Corner at z = 14.0 turning 90 deg right to +X (x = 0 -> 24 m).
    let path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 14.0], [24.0, 0.0, 14.0]],
        vec![seg_walk(4.0, 4.0, FRAC_PI_2), seg_walk(4.0, 4.0, 0.0)],
    );

    let mut exec = TacticalSkillExecutor::new();
    let mut arb = PredictiveInputArbiter::new();
    let mut yaw = 0.0f32; // facing +Z initially
    let mut pitch = 0.0f32;
    let mut pos = [0.0f32, 0.0, 8.2]; // 5.8 m before the 90-deg corner
    let speed = 7.6f32;

    let mut max_alpha = 0.0f32;
    let mut max_preturn_alpha = 0.0f32;
    let mut saw_strafe_a_during_preturn = false;
    let mut first_bj_exit_err_rad: Option<f32> = None;
    let mut first_bj_fired_immediately = false;
    let mut cur_dir = exec.tick(&SkillTickInput {
        state: &AgentState {
            pos,
            vel: [0.0, 0.0, speed],
            ..AgentState::new_grounded(pos)
        },
        path: &path,
        geom: Some(&geom),
        dynamics: &[],
        profile: MovementProfile::UniversalParkour,
        stop_goal: None,
        dt_s: 1.0 / 60.0,
        ahead: None,
    });

    for step_idx in 0..400u64 {
        let now_ms = step_idx * 4;
        let seq = step_idx + 1;

        // Refresh 60 Hz tactical skill every 4th 250 Hz tick (~16 ms).
        if step_idx % 4 == 0 {
            let mut st = AgentState::new_grounded(pos);
            st.vel = [cur_dir.move_dir_xz[0] * speed, 0.0, cur_dir.move_dir_xz[1] * speed];
            cur_dir = exec.tick(&SkillTickInput {
                state: &st,
                path: &path,
                geom: Some(&geom),
                dynamics: &[],
                profile: MovementProfile::UniversalParkour,
                stop_goal: None,
                dt_s: 0.016,
                ahead: None,
            });
        }

        let cam = matrix_from_yaw_pitch(yaw, pitch);
        let out = arb.step(&PredictiveArbiterInput {
            now_ms,
            matrix_seq: seq,
            camera_matrix: cam,
            focused: true,
            owner: FlatInputOwner::Locomotion,
            directive: Some(cur_dir),
            combat_aim_dir: None,
            combat_fire: false,
            interact_scan: None,
            grounded: true,
            owner_keys: &[],
        });

        max_alpha = max_alpha.max(out.camera_step.alpha_mag);
        if cur_dir.pre_turn_camera {
            max_preturn_alpha = max_preturn_alpha.max(out.camera_step.alpha_mag);
            if out.frame.is_down(SCAN_A) {
                saw_strafe_a_during_preturn = true;
            }
        }

        // Integrate synthetic camera from emitted quantized mouse deltas.
        let (px_x, px_y) = arb.px_per_rad();
        yaw += out.frame.mouse_dx as f32 / px_x;
        pitch = (pitch - out.frame.mouse_dy as f32 / px_y).clamp(-1.4, 1.4);

        if cur_dir.state == SkillState::ParkourLaunch && first_bj_exit_err_rad.is_none() {
            first_bj_exit_err_rad = Some(out.camera_err_rad);
            first_bj_fired_immediately =
                out.impulse_fired && !out.pre_align_waiting && out.frame.is_down(SCAN_CTRL);
            break;
        }

        // Advance grounded position smoothly along commanded WASD movement direction.
        pos[0] += cur_dir.move_dir_xz[0] * speed * 0.004;
        pos[2] += cur_dir.move_dir_xz[1] * speed * 0.004;
    }

    assert!(
        max_alpha <= HARD_CAM_ACCEL_RAD_S2 + 1e-2,
        "camera angular acceleration must never exceed 75 rad/s^2 hard cap, got {max_alpha}"
    );
    assert!(
        max_preturn_alpha <= NOMINAL_CAM_ACCEL_RAD_S2 + 1e-2,
        "predictive corner pre-turn acceleration must stay <= 45 rad/s^2 nominal, got {max_preturn_alpha}"
    );
    assert!(
        saw_strafe_a_during_preturn,
        "camera-relative WASD must engage A strafe while pre-turning right around the corner"
    );
    let exit_err = first_bj_exit_err_rad.expect("expected ParkourLaunch upon exiting corner onto +X leg");
    assert!(
        exit_err < 5.0_f32.to_radians(),
        "predictive pre-turn must leave < 5 deg camera error at corner exit, got {:.2} deg",
        exit_err.to_degrees()
    );
    assert!(
        first_bj_fired_immediately,
        "ParkourLaunch must fire on tick 0 with 0 ms pre-align pause upon corner exit"
    );
}

#[test]
fn predictive_arbiter_holds_ctrl_through_low_vent_slide_and_emits_space_on_curb_hop() {
    let mut arb = PredictiveInputArbiter::new();
    let slide_dir = SkillDirective {
        state: SkillState::CornerSlideRoll,
        action: TasAction::Slide { dir: [0.0, 1.0] },
        move_dir_xz: [0.0, 1.0],
        look_dir: [0.0, 0.0, 1.0],
        pre_turn_camera: false,
        reason: "low_vent_slide",
    };

    // 150 ticks at 250 Hz (600 ms): Ctrl must stay held on EVERY single tick inside the vent.
    for i in 0..150u64 {
        let out = arb.step(&PredictiveArbiterInput {
            now_ms: i * 4,
            matrix_seq: i + 1,
            directive: Some(slide_dir),
            ..Default::default()
        });
        assert!(
            out.frame.is_down(SCAN_CTRL),
            "low-vent Slide must hold SCAN_CTRL continuously without dropping at tick {i}"
        );
        assert!(out.frame.is_down(SCAN_W));
    }

    // Curb auto-hop DoubleJump emits SCAN_SPACE tap.
    let hop_dir = SkillDirective {
        state: SkillState::CornerSlideRoll,
        action: TasAction::DoubleJump { dir: [0.0, 1.0] },
        move_dir_xz: [0.0, 1.0],
        look_dir: [0.0, 0.0, 1.0],
        pre_turn_camera: false,
        reason: "curb_step_auto_hop",
    };
    let out_hop = arb.step(&PredictiveArbiterInput {
        now_ms: 604,
        matrix_seq: 152,
        directive: Some(hop_dir),
        ..Default::default()
    });
    assert!(
        out_hop.frame.is_down(SCAN_SPACE),
        "curb auto-hop DoubleJump must emit SCAN_SPACE"
    );
}

#[test]
fn flat_input_owner_handoff_and_focus_guard_atomically_release_all_held_keys() {
    let mut arb = PredictiveInputArbiter::new();
    let glide_dir = SkillDirective {
        state: SkillState::AirChain,
        action: TasAction::AimGlide { dir: [0.0, 1.0] },
        move_dir_xz: [0.0, 1.0],
        look_dir: [1.0, 0.0, 0.0], // also drives active S-curve camera rotation
        pre_turn_camera: true,
        reason: "air_wall_brake",
    };

    // Tick 1 & 2: Locomotion holds W + Shift + RMB and starts slewing camera.
    let f1 = arb.step(&PredictiveArbiterInput {
        now_ms: 0,
        matrix_seq: 1,
        directive: Some(glide_dir),
        ..Default::default()
    });
    assert!(f1.frame.is_down(SCAN_W) && f1.frame.is_down(SCAN_SHIFT) && f1.frame.rmb);
    assert!(!f1.atomic_release);

    // Handoff Locomotion -> Interact: must atomically release ALL keys/buttons on handoff tick.
    let handoff = arb.step(&PredictiveArbiterInput {
        now_ms: 4,
        matrix_seq: 2,
        owner: FlatInputOwner::Interact,
        directive: Some(glide_dir),
        ..Default::default()
    });
    assert!(handoff.atomic_release, "owner change must trigger atomic_release");
    assert!(handoff.frame.keys_down.is_empty(), "all keys must be released on owner change");
    assert!(!handoff.frame.lmb && !handoff.frame.rmb);
    assert_eq!(handoff.frame.mouse_dx, 0);
    assert_eq!(handoff.frame.mouse_dy, 0);
    assert_eq!(handoff.active_owner, FlatInputOwner::Interact);

    // Next tick under Interact presses SCAN_X cleanly with zero residual Locomotion keys.
    let interact_tick = arb.step(&PredictiveArbiterInput {
        now_ms: 8,
        matrix_seq: 3,
        owner: FlatInputOwner::Interact,
        directive: Some(glide_dir),
        ..Default::default()
    });
    assert!(!interact_tick.atomic_release);
    assert!(interact_tick.frame.is_down(SCAN_X));
    assert!(!interact_tick.frame.is_down(SCAN_W) && !interact_tick.frame.rmb);

    // Handoff Interact -> UiModal -> Minigame -> CombatAim -> Locomotion each release atomically.
    let mut ts = 12u64;
    let mut seq = 4u64;
    for next_owner in [
        FlatInputOwner::UiModal,
        FlatInputOwner::Minigame,
        FlatInputOwner::CombatAim,
        FlatInputOwner::Locomotion,
    ] {
        let rel = arb.step(&PredictiveArbiterInput {
            now_ms: ts,
            matrix_seq: seq,
            owner: next_owner,
            directive: Some(glide_dir),
            combat_aim_dir: Some([0.0, 0.0, 1.0]),
            combat_fire: true,
            owner_keys: &[SCAN_SPACE],
            ..Default::default()
        });
        assert!(rel.atomic_release, "handoff to {next_owner:?} must atomically release");
        assert!(rel.frame.keys_down.is_empty());
        assert!(!rel.frame.lmb && !rel.frame.rmb);
        assert_eq!((rel.frame.mouse_dx, rel.frame.mouse_dy), (0, 0));
        ts += 4;
        seq += 1;
    }

    // Re-engage Locomotion so keys + RMB are held, then drop window focus (`focused = false`).
    let active = arb.step(&PredictiveArbiterInput {
        now_ms: ts,
        matrix_seq: seq,
        owner: FlatInputOwner::Locomotion,
        directive: Some(glide_dir),
        ..Default::default()
    });
    assert!(active.frame.is_down(SCAN_W) && active.frame.rmb);

    let unfocused = arb.step(&PredictiveArbiterInput {
        now_ms: ts + 4,
        matrix_seq: seq + 1,
        focused: false,
        owner: FlatInputOwner::Locomotion,
        directive: Some(glide_dir),
        ..Default::default()
    });
    assert!(unfocused.atomic_release, "Focus Guard loss must trigger atomic_release");
    assert!(unfocused.frame.keys_down.is_empty());
    assert!(!unfocused.frame.lmb && !unfocused.frame.rmb);
    assert_eq!((unfocused.frame.mouse_dx, unfocused.frame.mouse_dy), (0, 0));
    assert_eq!(arb.scurve().omega(), (0.0, 0.0), "Focus Guard must zero S-curve velocity");
}

#[test]
fn air_chain_brakes_high_speed_wall_slam_even_with_air_jump_remaining() {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-4.0, -0.5, -2.0], [4.0, 0.0, 20.0]);
    // Dead-end wall at z = 14.0 m blocking a 26 m/s airborne bullet-jump+roll.
    b.add_static_box([-4.0, 0.0, 14.0], [4.0, 5.0, 15.0]);
    let geom = b.build();

    let path = make_path(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 13.5]],
        vec![seg_walk(4.0, 5.0, 0.0)],
    );
    let mut exec = TacticalSkillExecutor::new();
    let mut st = AgentState::new_grounded([0.0, 1.5, 11.2]);
    st.grounded = false;
    st.air_jumps = 1;
    st.air_roll_ok = false;
    st.vel = [0.0, -1.0, 26.0];

    let dir = exec.tick(&SkillTickInput {
        state: &st,
        path: &path,
        geom: Some(&geom),
        dynamics: &[],
        profile: MovementProfile::UniversalParkour,
        stop_goal: None,
        dt_s: 1.0 / 60.0,
        ahead: None,
    });
    assert_eq!(dir.state, SkillState::AirChain);
    assert!(
        matches!(dir.action, TasAction::AimGlide { .. }),
        "26 m/s airborne approach into wall < 3.5 m ahead must brake with AimGlide even when air_jumps > 0, got {:?}",
        dir
    );
}

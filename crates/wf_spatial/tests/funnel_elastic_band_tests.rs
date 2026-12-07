use wf_spatial::dxz;
use wf_spatial::landscape::LandscapeGeometryBuilder;
use wf_spatial::local_3d::{audit_corridor_clips, seg_hits_aabb};
use wf_spatial::navmesh::funnel::{
    funnel_portal_corridor, funnel_portal_corridor_with_config, ElasticBandConfig,
};
use wf_spatial::navmesh::{
    CorridorEdgeKind, CorridorPortal, ParkourLinkKind, ParkourLinkSpec, PortalCorridor,
    AREA_WALKABLE,
};
use wf_spatial::physx::{Capsule, DynamicObstacle, DynamicObstacleKind};

fn make_portal(left: [f32; 3], right: [f32; 3]) -> CorridorPortal {
    CorridorPortal {
        left,
        right,
        area: AREA_WALKABLE,
        is_offmesh_link: false,
        link_user_id: 0,
        poly_ref: 0,
    }
}

fn max_turn_angle(pts: &[[f32; 3]]) -> f32 {
    let mut best = 0.0f32;
    for w in pts.windows(3) {
        let d0x = w[1][0] - w[0][0];
        let d0z = w[1][2] - w[0][2];
        let d1x = w[2][0] - w[1][0];
        let d1z = w[2][2] - w[1][2];
        let l0 = d0x.hypot(d0z);
        let l1 = d1x.hypot(d1z);
        if l0 > 1e-4 && l1 > 1e-4 {
            let cos = ((d0x * d1x + d0z * d1z) / (l0 * l1)).clamp(-1.0, 1.0);
            best = best.max(cos.acos());
        }
    }
    best
}

/// Sum of squared unit-tangent turns (`sum ||t_{i+} - t_{i-}||^2`), measuring total discrete curvature.
fn total_discrete_curvature(pts: &[[f32; 3]]) -> f32 {
    let mut sum = 0.0f32;
    for w in pts.windows(3) {
        let d0x = w[1][0] - w[0][0];
        let d0z = w[1][2] - w[0][2];
        let d1x = w[2][0] - w[1][0];
        let d1z = w[2][2] - w[1][2];
        let l0 = d0x.hypot(d0z);
        let l1 = d1x.hypot(d1z);
        if l0 > 1e-4 && l1 > 1e-4 {
            let tx = d1x / l1 - d0x / l0;
            let tz = d1z / l1 - d0z / l0;
            sum += tx * tx + tz * tz;
        }
    }
    sum
}

/// Longest contiguous run length along `pts` unbroken by any turn sharper than `max_turn_rad`.
fn longest_uninterrupted_straight_run(pts: &[[f32; 3]], max_turn_rad: f32) -> f32 {
    if pts.len() < 2 {
        return 0.0;
    }
    let mut best = 0.0f32;
    let mut cur = dxz(pts[0], pts[1]);
    for i in 1..pts.len() - 1 {
        let turn = max_turn_angle(&pts[i - 1..=i + 1]);
        let seg = dxz(pts[i], pts[i + 1]);
        if turn <= max_turn_rad {
            cur += seg;
        } else {
            best = best.max(cur);
            cur = seg;
        }
    }
    best.max(cur)
}

#[test]
fn elastic_band_config_defaults_match_frozen_contract() {
    let cfg = ElasticBandConfig::default();
    assert_eq!(cfg.iterations, 8);
    assert!((cfg.min_wall_margin_m - 0.55).abs() < 1e-6);
    assert!((cfg.max_portal_pull_ratio - 0.45).abs() < 1e-6);
}

#[test]
fn wide_90_deg_corridor_reduces_max_turn_angle_with_zero_clips_and_recomputed_metadata() {
    // 6 m wide L-corridor: east wing x in [0, 15], z in [-3, 3]; north wing x in [9, 15], z in [-3, 18].
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-1.0, -0.5, -3.5], [15.5, 0.0, 3.5]); // east wing floor
    b.add_static_box([8.5, -0.5, 3.0], [15.5, 0.0, 18.5]); // north wing floor
    b.add_static_box([-1.0, 0.0, -3.5], [15.5, 5.0, -3.0]); // south wall
    b.add_static_box([-1.0, 0.0, 3.0], [9.0, 5.0, 3.5]); // north wall of east wing (inner corner at x=9, z=3)
    b.add_static_box([8.5, 0.0, 3.0], [9.0, 5.0, 18.5]); // west wall of north wing
    b.add_static_box([15.0, 0.0, -3.5], [15.5, 5.0, 18.5]); // east outer wall
    let geom = b.build();

    let corridor = PortalCorridor {
        start_pos: [1.0, 0.0, 0.0],
        end_pos: [12.0, 0.0, 15.0],
        portals: vec![
            make_portal([5.0, 0.0, 3.0], [5.0, 0.0, -3.0]),
            make_portal([9.0, 0.0, 3.0], [9.0, 0.0, -3.0]),
            make_portal([9.0, 0.0, 3.0], [15.0, 0.0, -3.0]),
            make_portal([9.0, 0.0, 3.0], [15.0, 0.0, 3.0]),
            make_portal([9.0, 0.0, 7.0], [15.0, 0.0, 7.0]),
            make_portal([9.0, 0.0, 11.0], [15.0, 0.0, 11.0]),
        ],
        poly_count: 7,
        reached_goal: true,
    };

    let raw_cfg = ElasticBandConfig {
        iterations: 0,
        ..ElasticBandConfig::default()
    };
    let (raw_pts, raw_jumps, _raw_segs) =
        funnel_portal_corridor_with_config(&corridor, &geom, &[], &|_| None, raw_cfg);
    let (smooth_pts, smooth_jumps, smooth_segs) =
        funnel_portal_corridor(&corridor, &geom, &[], &|_| None);

    assert!(
        audit_corridor_clips(&geom, &raw_pts, &raw_jumps).is_empty(),
        "raw SSFA baseline should have 0 clips"
    );
    let clips = audit_corridor_clips(&geom, &smooth_pts, &smooth_jumps);
    assert!(
        clips.is_empty(),
        "smoothed L-corridor must have 0 static wall clips: clips={clips:?} pts={smooth_pts:?}"
    );

    let raw_max_turn = max_turn_angle(&raw_pts);
    let smooth_max_turn = max_turn_angle(&smooth_pts);
    assert!(
        smooth_max_turn < raw_max_turn - 0.05,
        "Elastic Band must reduce max discrete turn angle: raw={raw_max_turn:.3} rad vs smooth={smooth_max_turn:.3} rad (raw={raw_pts:?}, smooth={smooth_pts:?})"
    );

    // Metadata must match the final smoothed polyline geometry exactly.
    assert_eq!(smooth_segs.len(), smooth_pts.len() - 1);
    assert_eq!(smooth_segs.last().unwrap().turn_angle_rad, 0.0);
    for (i, seg) in smooth_segs.iter().enumerate() {
        assert!(seg.portal_width_m.is_finite() && seg.portal_width_m > 0.0);
        assert!(seg.ceiling_h_m.is_finite() && seg.ceiling_h_m > 0.0);
        if i + 2 < smooth_pts.len() {
            let expected = max_turn_angle(&smooth_pts[i..=i + 2]);
            assert!(
                (seg.turn_angle_rad - expected).abs() < 1e-3,
                "segment {i} turn_angle_rad={} must match smoothed vertices expected={expected}",
                seg.turn_angle_rad
            );
        }
    }
    // Must not collapse start or end anchors.
    assert!(dxz(smooth_pts[0], corridor.start_pos) < 0.05);
    assert!(dxz(*smooth_pts.last().unwrap(), corridor.end_pos) < 0.05);
}

#[test]
fn wide_s_curve_corridor_reduces_curvature_and_increases_uninterrupted_straight_chord_length() {
    // 6 m wide S-curve chicane:
    //   Wing 1: x in [0, 12], z in [-3, 3]
    //   Connector: x in [6, 12], z in [-3, 14]
    //   Wing 2: x in [6, 22], z in [8, 14]
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-1.0, -0.5, -3.5], [12.5, 0.0, 3.5]); // wing 1 floor
    b.add_static_box([5.5, -0.5, -3.5], [12.5, 0.0, 14.5]); // connector floor
    b.add_static_box([5.5, -0.5, 7.5], [22.5, 0.0, 14.5]); // wing 2 floor
    // Outer and inner walls (5 m tall)
    b.add_static_box([-1.0, 0.0, -3.5], [12.5, 5.0, -3.0]); // south wall wing 1
    b.add_static_box([-1.0, 0.0, 3.0], [6.0, 5.0, 3.5]); // north wall wing 1 (inner corner 1 at x=6, z=3)
    b.add_static_box([5.5, 0.0, 3.0], [6.0, 5.0, 14.5]); // west wall connector
    b.add_static_box([12.0, 0.0, -3.5], [12.5, 5.0, 8.0]); // east wall connector (inner corner 2 at x=12, z=8)
    b.add_static_box([12.0, 0.0, 7.5], [22.5, 5.0, 8.0]); // south wall wing 2
    b.add_static_box([5.5, 0.0, 14.0], [22.5, 5.0, 14.5]); // north wall wing 2
    let geom = b.build();

    let corridor = PortalCorridor {
        start_pos: [1.0, 0.0, 0.0],
        end_pos: [21.0, 0.0, 11.0],
        portals: vec![
            make_portal([6.0, 0.0, 3.0], [6.0, 0.0, -3.0]),
            make_portal([6.0, 0.0, 3.0], [12.0, 0.0, -3.0]),
            make_portal([6.0, 0.0, 3.0], [12.0, 0.0, 3.0]),
            make_portal([6.0, 0.0, 5.5], [12.0, 0.0, 5.5]),
            make_portal([6.0, 0.0, 8.0], [12.0, 0.0, 8.0]),
            make_portal([6.0, 0.0, 14.0], [12.0, 0.0, 8.0]),
            make_portal([12.0, 0.0, 14.0], [12.0, 0.0, 8.0]),
        ],
        poly_count: 8,
        reached_goal: true,
    };

    let raw_cfg = ElasticBandConfig {
        iterations: 0,
        ..ElasticBandConfig::default()
    };
    let (raw_pts, raw_jumps, _raw_segs) =
        funnel_portal_corridor_with_config(&corridor, &geom, &[], &|_| None, raw_cfg);
    let (smooth_pts, smooth_jumps, smooth_segs) =
        funnel_portal_corridor(&corridor, &geom, &[], &|_| None);

    assert!(audit_corridor_clips(&geom, &raw_pts, &raw_jumps).is_empty());
    let clips = audit_corridor_clips(&geom, &smooth_pts, &smooth_jumps);
    assert!(
        clips.is_empty(),
        "smoothed S-curve must have 0 static wall clips: clips={clips:?} pts={smooth_pts:?}"
    );

    let raw_turn = max_turn_angle(&raw_pts);
    let smooth_turn = max_turn_angle(&smooth_pts);
    assert!(
        smooth_turn < raw_turn - 0.15,
        "S-curve Elastic Band must markedly reduce max turn angle: raw={raw_turn:.3} vs smooth={smooth_turn:.3}"
    );

    let raw_curv = total_discrete_curvature(&raw_pts);
    let smooth_curv = total_discrete_curvature(&smooth_pts);
    assert!(
        smooth_curv < raw_curv * 0.75,
        "S-curve Elastic Band must reduce total discrete curvature: raw={raw_curv:.3} vs smooth={smooth_curv:.3}"
    );

    // Sprint/bullet-jump uninterrupted chord length (no turn sharper than 0.45 rad ~ 25.8 deg)
    // and longest single segment chord must both improve vs raw SSFA.
    let raw_run = longest_uninterrupted_straight_run(&raw_pts, 0.45);
    let smooth_run = longest_uninterrupted_straight_run(&smooth_pts, 0.45);
    assert!(
        smooth_run > raw_run + 2.0,
        "S-curve must increase uninterrupted straight run: raw={raw_run:.2} m vs smooth={smooth_run:.2} m"
    );

    let raw_max_seg = raw_pts.windows(2).map(|w| dxz(w[0], w[1])).fold(0.0f32, f32::max);
    let smooth_max_seg = smooth_pts.windows(2).map(|w| dxz(w[0], w[1])).fold(0.0f32, f32::max);
    assert!(
        smooth_max_seg >= raw_max_seg,
        "S-curve longest straight chord should not shrink: raw={raw_max_seg:.2} m vs smooth={smooth_max_seg:.2} m"
    );
    assert_eq!(smooth_segs.len(), smooth_pts.len() - 1);
}

#[test]
fn narrow_doorway_low_vent_and_offmesh_link_anchors_stay_centered_and_exact() {
    // Wide entry room (x in [0, 8], z in [-3, 3]) -> narrow 1.2 m doorway at x=8 (z in [-0.6, +0.6])
    // -> wide room (x in [8, 16], z in [-3, 3]) with 1.40 m LowVent ceiling over x in [12, 16]
    // -> off-mesh parkour climb link from [16, 0, 0] to [18, 3.0, 0] -> upper platform x in [17, 24].
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-1.0, -0.5, -3.5], [17.0, 0.0, 3.5]); // lower floor
    b.add_static_box([17.0, 2.5, -3.5], [25.0, 3.0, 3.5]); // upper balcony floor (y=3.0)
    b.add_static_box([-1.0, 0.0, -3.5], [25.0, 6.0, -3.0]); // south wall
    b.add_static_box([-1.0, 0.0, 3.0], [25.0, 6.0, 3.5]); // north wall
    // 1.2 m doorway jambs at x in [7.8, 8.2], leaving z in [-0.6, +0.6] open.
    b.add_static_box([7.8, 0.0, -3.0], [8.2, 6.0, -0.6]);
    b.add_static_box([7.8, 0.0, 0.6], [8.2, 6.0, 3.0]);
    // Low crouch vent ceiling at y=1.40 over x in [12.0, 15.5], z in [-3.0, 3.0].
    b.add_static_box([12.0, 1.40, -3.0], [15.5, 6.0, 3.0]);
    let geom = b.build();

    let takeoff = [16.2, 0.0, 0.0];
    let landing = [18.5, 3.0, 0.0];
    let climb_uid = 77u32;
    let climb_spec = ParkourLinkSpec {
        start: takeoff,
        end: landing,
        dy: 3.0,
        dxz: 2.3,
        kind: ParkourLinkKind::Climb,
        bidirectional: false,
        user_id: climb_uid,
        apex_y_m: 3.5,
        ceiling_h_m: 6.0,
        launch_pitch_rad: 0.95,
        wall_pos: None,
        wall_normal_xz: None,
    };

    let corridor = PortalCorridor {
        // Enter angled from z=-2.0 so Elastic Band would pull the doorway off-center if unlocked.
        start_pos: [1.0, 0.0, -2.0],
        end_pos: [23.0, 3.0, 1.5],
        portals: vec![
            make_portal([4.0, 0.0, 3.0], [4.0, 0.0, -3.0]),
            make_portal([8.0, 0.0, 0.6], [8.0, 0.0, -0.6]), // 1.2 m doorway
            make_portal([10.0, 0.0, 3.0], [10.0, 0.0, -3.0]),
            make_portal([12.5, 0.0, 3.0], [12.5, 0.0, -3.0]), // inside LowVent
            make_portal([15.0, 0.0, 3.0], [15.0, 0.0, -3.0]), // inside LowVent
            CorridorPortal {
                left: takeoff,
                right: takeoff,
                area: AREA_WALKABLE,
                is_offmesh_link: true,
                link_user_id: climb_uid,
                poly_ref: 0,
            },
            CorridorPortal {
                left: landing,
                right: landing,
                area: AREA_WALKABLE,
                is_offmesh_link: false,
                link_user_id: climb_uid,
                poly_ref: 0,
            },
            make_portal([20.5, 3.0, 3.0], [20.5, 3.0, -3.0]),
        ],
        poly_count: 9,
        reached_goal: true,
    };

    let link_meta = |uid: u32| (uid == climb_uid).then_some(climb_spec);
    let (pts, jumps, segs) = funnel_portal_corridor(&corridor, &geom, &[], &link_meta);

    // 1. All non-LowVent walking segments must pass standing audit_corridor_clips == 0.
    let clips = audit_corridor_clips(&geom, &pts, &jumps);
    let non_vent_clips: Vec<_> = clips
        .into_iter()
        .filter(|&(idx, _, _)| segs[idx].edge_kind != CorridorEdgeKind::LowVent)
        .collect();
    assert!(
        non_vent_clips.is_empty(),
        "narrow doorway + room must have 0 static wall clips: {non_vent_clips:?} pts={pts:?}"
    );

    // 2. Narrow 1.2 m doorway crossing at x=8.0 must stay centered near z=0.0.
    let mut crossed_door = false;
    for w in pts.windows(2) {
        if (w[0][0] <= 8.0 && w[1][0] >= 8.0) || (w[0][0] >= 8.0 && w[1][0] <= 8.0) {
            let t = (8.0 - w[0][0]) / (w[1][0] - w[0][0]).max(1e-4);
            let z_at_door = w[0][2] + (w[1][2] - w[0][2]) * t;
            assert!(
                z_at_door.abs() <= 0.15,
                "1.2 m doorway crossing must stay dead-center near z=0, got z={z_at_door:.3} (pts={pts:?})"
            );
            crossed_door = true;
        }
    }
    assert!(crossed_door, "path must cross doorway plane x=8.0");
    assert!(
        segs.iter()
            .any(|s| s.edge_kind == CorridorEdgeKind::Doorway && s.portal_width_m <= 1.3),
        "must emit Doorway metadata for 1.2 m doorway: {segs:?}"
    );

    // 3. LowVent segments must be detected and pass crouch capsule sweep without ceiling/wall clips.
    let mut saw_low_vent = false;
    let crouch = Capsule {
        radius: 0.36,
        height: 0.75,
    };
    for (idx, seg) in segs.iter().enumerate() {
        if seg.edge_kind == CorridorEdgeKind::LowVent {
            saw_low_vent = true;
            assert!(seg.ceiling_h_m < 1.85);
            let a = pts[idx];
            let b = pts[idx + 1];
            assert!(
                geom.capsule_sweep([a[0], a[1] + 0.25, a[2]], [b[0], b[1] + 0.25, b[2]], crouch)
                    .is_none(),
                "LowVent segment {idx} must be crouch-clear: {a:?} -> {b:?}"
            );
        }
    }
    assert!(saw_low_vent, "must emit LowVent segment: {segs:?}");

    // 4. Off-mesh climb link anchors must stay exact with Parkour(Climb) metadata.
    assert!(
        pts.iter().any(|&p| dxz(p, takeoff) < 0.05 && (p[1] - takeoff[1]).abs() < 0.10),
        "off-mesh takeoff anchor must remain exact: {pts:?}"
    );
    assert!(
        pts.iter().any(|&p| dxz(p, landing) < 0.05 && (p[1] - landing[1]).abs() < 0.10),
        "off-mesh landing anchor must remain exact: {pts:?}"
    );
    assert!(
        segs.iter()
            .zip(jumps.iter())
            .any(|(s, &j)| j && s.edge_kind == CorridorEdgeKind::Parkour(ParkourLinkKind::Climb) && s.link_user_id == Some(climb_uid)),
        "must emit Parkour(Climb) segment for off-mesh link: segs={segs:?} jumps={jumps:?}"
    );
}

#[test]
fn static_pillar_and_blocking_dynamic_obstacle_trigger_chord_rollback_while_door_leaf_passes() {
    // 6 m wide 90-deg L-corridor with a static pillar right inside the corner racing line.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-1.0, -0.5, -3.5], [15.5, 0.0, 3.5]);
    b.add_static_box([8.5, -0.5, 3.0], [15.5, 0.0, 18.5]);
    b.add_static_box([-1.0, 0.0, -3.5], [15.5, 5.0, -3.0]);
    b.add_static_box([-1.0, 0.0, 3.0], [9.0, 5.0, 3.5]);
    b.add_static_box([8.5, 0.0, 3.0], [9.0, 5.0, 18.5]);
    b.add_static_box([15.0, 0.0, -3.5], [15.5, 5.0, 18.5]);
    // Static pillar positioned on the outer-apex curve to force Elastic Band rollback.
    b.add_static_box([10.5, 0.0, 0.4], [11.5, 5.0, 1.4]);
    let geom_pillar = b.build();

    let corridor = PortalCorridor {
        start_pos: [1.0, 0.0, 0.0],
        end_pos: [12.0, 0.0, 15.0],
        portals: vec![
            make_portal([5.0, 0.0, 3.0], [5.0, 0.0, -3.0]),
            make_portal([9.0, 0.0, 3.0], [9.0, 0.0, -3.0]),
            make_portal([9.0, 0.0, 3.0], [15.0, 0.0, -3.0]),
            make_portal([9.0, 0.0, 3.0], [15.0, 0.0, 3.0]),
            make_portal([9.0, 0.0, 7.0], [15.0, 0.0, 7.0]),
            make_portal([9.0, 0.0, 11.0], [15.0, 0.0, 11.0]),
        ],
        poly_count: 7,
        reached_goal: true,
    };

    let (pts_static, jumps_static, _) =
        funnel_portal_corridor(&corridor, &geom_pillar, &[], &|_| None);
    let static_clips = audit_corridor_clips(&geom_pillar, &pts_static, &jumps_static);
    assert!(
        static_clips.is_empty(),
        "Elastic Band must revert any portal move that clips a static pillar: {static_clips:?} pts={pts_static:?}"
    );

    // Now remove the static pillar and place a blocking dynamic TallPillar on the smoothed path,
    // plus a passable DoorLeaf across the straight exit leg.
    let mut b2 = LandscapeGeometryBuilder::new();
    b2.add_static_box([-1.0, -0.5, -3.5], [15.5, 0.0, 3.5]);
    b2.add_static_box([8.5, -0.5, 3.0], [15.5, 0.0, 18.5]);
    b2.add_static_box([-1.0, 0.0, -3.5], [15.5, 5.0, -3.0]);
    b2.add_static_box([-1.0, 0.0, 3.0], [9.0, 5.0, 3.5]);
    b2.add_static_box([8.5, 0.0, 3.0], [9.0, 5.0, 18.5]);
    b2.add_static_box([15.0, 0.0, -3.5], [15.5, 5.0, 18.5]);
    let geom_open = b2.build();

    let tall_pillar = DynamicObstacle {
        lo: [10.4, 0.0, 4.5],
        hi: [11.6, 4.0, 5.7],
        kind: DynamicObstacleKind::TallPillar,
        pose: None,
        shape: None,
    };
    let door_leaf = DynamicObstacle {
        lo: [9.0, 0.0, 12.8],
        hi: [15.0, 3.0, 13.1],
        kind: DynamicObstacleKind::DoorLeaf,
        pose: None,
        shape: None,
    };

    let dynamics = [tall_pillar, door_leaf];
    let (pts_dyn, jumps_dyn, _) = funnel_portal_corridor(&corridor, &geom_open, &dynamics, &|_| None);
    assert!(
        audit_corridor_clips(&geom_open, &pts_dyn, &jumps_dyn).is_empty(),
        "dynamic rollback/detour must keep 0 static clips: {pts_dyn:?}"
    );
    for w in pts_dyn.windows(2) {
        let a = [w[0][0], w[0][1] + 0.90, w[0][2]];
        let b = [w[1][0], w[1][1] + 0.90, w[1][2]];
        assert!(
            !seg_hits_aabb(a, b, dynamics[0].lo, dynamics[0].hi),
            "smoothed corridor must never clip blocking TallPillar: seg {:?} -> {:?} (pts={pts_dyn:?})",
            w[0],
            w[1]
        );
    }
    // DoorLeaf must remain passable (path still reaches end_pos through z=13).
    assert!(dxz(*pts_dyn.last().unwrap(), corridor.end_pos) < 0.05);
}



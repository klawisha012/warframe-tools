use wf_autopilot::abilities::AbilityBuildParams;
use wf_autopilot::air_field::{AirField, NavigationCorridor};
use wf_autopilot::planners::generate_for_medium;
use wf_autopilot::{AgentState, MovementProfile, TasAction, TasMpcConfig, TasWorldRef};
use wf_spatial::landscape::LandscapeGeometryBuilder;
use wf_spatial::physx::Geometry;

/// 2.0 m wide 90-degree L-corridor:
/// - Leg 1 (+Z): x in [-1, 1], z in [-1, 5]
/// - Leg 2 (+X): x in [-1, 11], z in [3, 5]
/// - Inner corner wall occupies x in [1, 11], z in [-1, 3], y in [0, 4]
fn build_l_corridor_geometry() -> Geometry {
    let mut b = LandscapeGeometryBuilder::new();
    // Floor
    b.add_static_box([-2.0, -0.5, -2.0], [12.0, 0.0, 6.0]);
    // Outer left wall (x <= -1)
    b.add_static_box([-2.0, 0.0, -2.0], [-1.0, 4.0, 6.0]);
    // Outer far wall (z >= 5)
    b.add_static_box([-2.0, 0.0, 5.0], [12.0, 4.0, 6.0]);
    // Inner corner wall blocking diagonal corner-cut (x >= 1, z <= 3)
    b.add_static_box([1.0, 0.0, -2.0], [12.0, 4.0, 3.0]);
    b.build()
}

#[test]
fn l_turn_90_deg_does_not_cut_through_corner_wall() {
    assert_eq!(NavigationCorridor::LOS_LOOKAHEAD_MAX_M, 6.0);
    assert_eq!(NavigationCorridor::LOS_SWEEP_RADIUS_M, 0.50);

    let geom = build_l_corridor_geometry();
    let pts = vec![[0.0, 0.0, 0.0], [0.0, 0.0, 4.0], [10.0, 0.0, 4.0]];
    let corridor =
        NavigationCorridor::from_pts(pts, [10.0, 0.0, 4.0], MovementProfile::OperatorParkour, 0);
    // Compatibility alias `AirField` must refer to the exact same type.
    let alias: AirField = corridor.clone();

    // 3.0 m before the 90-degree corner: blind 6.0 m lookahead cuts diagonally into the inner wall,
    // while LOS-bounded lookahead must stay clear of the corner wall with 0.50 m capsule margin.
    let p = [0.0, 0.0, 1.0];
    let blind_dir = alias.descent_dir(p);
    assert!(
        blind_dir[0] > 0.60,
        "geometry-free 6m lookahead should point diagonally across the corner; got {blind_dir:?}"
    );

    let los_dir = corridor.descent_dir_los(p, Some(&geom));
    assert!(
        los_dir[2] > 0.90 && los_dir[0] < 0.35,
        "LOS lookahead must not cut across the 90-deg corner wall; got {los_dir:?}"
    );
    let step_end = [p[0] + los_dir[0] * 3.0, p[1] + los_dir[1] * 3.0, p[2] + los_dir[2] * 3.0];
    assert!(
        geom.corridor_sweep(p, step_end, NavigationCorridor::LOS_SWEEP_RADIUS_M).is_none(),
        "3m step along LOS descent_dir must clear the corner wall with 0.50m sweep; dir={los_dir:?}"
    );

    // 1.2 m before the corner: blind 6 m lookahead cuts hard into the inner wall at (1.0, 3.0),
    // while LOS lookahead begins turning only as far as a 0.50 m capsule clears the corner.
    let p_near = [0.0, 0.0, 2.8];
    let blind_near = corridor.descent_dir(p_near);
    let blind_step = [
        p_near[0] + blind_near[0] * 1.5,
        p_near[1] + blind_near[1] * 1.5,
        p_near[2] + blind_near[2] * 1.5,
    ];
    assert!(
        geom.corridor_sweep(p_near, blind_step, NavigationCorridor::LOS_SWEEP_RADIUS_M).is_some(),
        "blind lookahead should clip the inner corner wall; blind_near={blind_near:?}"
    );
    let dir_near = corridor.descent_dir_los(p_near, Some(&geom));
    let step_near = [
        p_near[0] + dir_near[0] * 1.5,
        p_near[1] + dir_near[1] * 1.5,
        p_near[2] + dir_near[2] * 1.5,
    ];
    assert!(
        geom.corridor_sweep(p_near, step_near, NavigationCorridor::LOS_SWEEP_RADIUS_M).is_none(),
        "near-corner LOS descent_dir must clear corner wall; dir={dir_near:?}"
    );
    assert!(
        dir_near[2] > 0.70,
        "near-corner LOS descent_dir must not cut prematurely into the inner wall; got {dir_near:?}"
    );

    // At the corner apex: full +X leg is visible.
    let p_apex = [0.0, 0.0, 4.0];
    let dir_apex = corridor.descent_dir_los(p_apex, Some(&geom));
    assert!(
        dir_apex[0] > 0.99 && dir_apex[2].abs() < 0.05,
        "at corner apex LOS lookahead must steer straight along +X leg; got {dir_apex:?}"
    );

    // Grazing the outer left wall (< 0.50 m clearance so every sweep fails at t=0):
    // fallback must aim at the nearest corner waypoint, never diagonally across the inner wall.
    let p_grazing = [-0.65, 0.0, 1.0];
    let dir_grazing = corridor.descent_dir_los(p_grazing, Some(&geom));
    assert!(
        dir_grazing[2] > 0.90 && dir_grazing[0] > 0.0 && dir_grazing[0] < 0.35,
        "wall-grazing fallback must aim toward corner waypoint without cutting inner wall; got {dir_grazing:?}"
    );
}

#[test]
fn straight_hallway_uses_full_6m_lookahead_and_preserves_vertical_climb_guard() {
    // Wide straight 20 m hallway (x in [-3, 3], z in [-2, 22]) with clear LOS.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-4.0, -0.5, -2.0], [4.0, 0.0, 22.0]);
    b.add_static_box([-4.0, 0.0, -2.0], [-3.0, 4.0, 22.0]);
    b.add_static_box([3.0, 0.0, -2.0], [4.0, 4.0, 22.0]);
    let geom = b.build();

    let corridor = NavigationCorridor::from_pts(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 20.0]],
        [0.0, 0.0, 20.0],
        MovementProfile::OperatorParkour,
        0,
    );

    // Off-center query `p = [-1.0, 0.0, 0.0]` projects to `[0, 0, 0]`; exact 6.0 m lookahead
    // targets `[0.0, 0.0, 6.0]`, giving direction `normalize([1.0, 0.0, 6.0])`.
    let p = [-1.0, 0.0, 0.0];
    let la = NavigationCorridor::LOS_LOOKAHEAD_MAX_M;
    let len = (1.0f32 + la * la).sqrt();
    let expected = [1.0 / len, 0.0, la / len];

    let los = corridor.descent_dir_los(p, Some(&geom));
    let no_geom = corridor.descent_dir_los(p, None);
    let delegated = corridor.descent_dir(p);

    assert_eq!(
        delegated, no_geom,
        "descent_dir must delegate identically to descent_dir_los(p, None)"
    );
    for ax in 0..3 {
        assert!(
            (los[ax] - expected[ax]).abs() < 1e-3,
            "straight clear hallway must use full 6.0 m lookahead: axis {ax} los={los:?} expected={expected:?}"
        );
        assert!(
            (no_geom[ax] - expected[ax]).abs() < 1e-3,
            "geometry-free lookahead must use full 6.0 m: axis {ax} no_geom={no_geom:?} expected={expected:?}"
        );
    }

    // Near-vertical climb shaft with +X exit lip at y = 5.0 m: when LOS stops at the top of the
    // vertical segment (blocking wall/ceiling before the lip), the climb guard must preserve
    // horizontal heading toward +X rather than collapsing to arbitrary +Z.
    let mut b_shaft = LandscapeGeometryBuilder::new();
    b_shaft.add_static_box([-2.0, -0.5, -2.0], [8.0, 0.0, 2.0]);
    // Shaft wall on +X below the climb lip (y = 0..4.5) blocks diagonal LOS to [6, 5, 0].
    b_shaft.add_static_box([1.0, 0.0, -2.0], [8.0, 4.5, 2.0]);
    let shaft_geom = b_shaft.build();

    let shaft = NavigationCorridor::from_pts(
        vec![[0.0, 0.0, 0.0], [0.0, 5.0, 0.0], [6.0, 5.0, 0.0]],
        [6.0, 5.0, 0.0],
        MovementProfile::OperatorParkour,
        0,
    );
    let climb_dir = shaft.descent_dir_los([0.0, 0.5, 0.0], Some(&shaft_geom));
    assert!(
        climb_dir[0] > 0.30 && climb_dir[1] > 0.50 && climb_dir[2].abs() < 0.05,
        "near-vertical climb guard must preserve +X lip heading; got {climb_dir:?}"
    );
}

#[test]
fn generate_for_medium_uses_los_lookahead_at_90_deg_turn() {
    let geom = build_l_corridor_geometry();
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let corridor = NavigationCorridor::from_pts(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 4.0], [10.0, 0.0, 4.0]],
        [10.0, 0.0, 4.0],
        MovementProfile::OperatorParkour,
        0,
    );
    let st = AgentState::new_grounded([0.0, 0.0, 1.0]);
    let mut cands = Vec::new();
    generate_for_medium(
        &st,
        MovementProfile::OperatorParkour,
        &AbilityBuildParams::default(),
        &corridor,
        &world,
        &TasMpcConfig::default(),
        0.35,
        true,
        &mut cands,
    );

    // Primary forward Sprint direction must match LOS-bounded direction down leg 1 (+Z),
    // NOT the blind diagonal ([0.707, 0.707]) straight into the inner corner wall.
    let first_sprint_dir = cands
        .iter()
        .find_map(|a| match *a {
            TasAction::Sprint { dir } => Some(dir),
            _ => None,
        })
        .expect("ground planner must emit a forward Sprint candidate");

    assert!(
        first_sprint_dir[1] > 0.90 && first_sprint_dir[0] < 0.35,
        "generate_for_medium Sprint dir must follow LOS corridor (+Z), not cut corner wall; dir={first_sprint_dir:?}"
    );
}

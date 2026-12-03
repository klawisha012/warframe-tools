use wf_autopilot::abilities::AbilityBuildParams;
use wf_autopilot::air_field::AirField;
use wf_autopilot::mpc::TasMpcConfig;
use wf_autopilot::physics::TasWorldRef;
use wf_autopilot::planners::generate_for_medium;
use wf_autopilot::state::{AgentState, MoveMode, MovementProfile, TasAction};
use wf_spatial::landscape::LandscapeGeometryBuilder;

fn flat_floor_geom() -> wf_spatial::physx::Geometry {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-10.0, -0.5, -10.0], [10.0, 0.0, 40.0]);
    b.build()
}

fn bj_pitches(actions: &[TasAction]) -> Vec<f32> {
    actions
        .iter()
        .filter_map(|a| match *a {
            TasAction::BulletJump { pitch, .. } => Some(pitch),
            _ => None,
        })
        .collect()
}

#[test]
fn ground_emits_steep_lut_bullet_jump_for_high_balcony_with_clear_headroom() {
    let geom = flat_floor_geom();
    let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
    let goal = [0.0, 5.5, 2.2];
    let af = AirField::from_pts(vec![[0.0, 0.0, 0.0], goal], goal, MovementProfile::UniversalParkour, 0);
    let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
    let ab = AbilityBuildParams::default();
    let cfg = TasMpcConfig::default();

    for is_root in [true, false] {
        let mut out = Vec::new();
        generate_for_medium(&st, MovementProfile::UniversalParkour, &ab, &af, &world, &cfg, 0.35, is_root, &mut out);
        let pitches = bj_pitches(&out);
        let max_pitch = pitches.iter().copied().fold(0.0f32, f32::max);
        assert!(
            max_pitch >= 70.0f32.to_radians() && max_pitch <= 85.0f32.to_radians() + 1e-3,
            "is_root={is_root}: expected steep 70-85 deg BJ for 5.5 m balcony; got pitches={pitches:?}"
        );
        assert!(
            pitches.iter().all(|&p| p <= 1.48 + 1e-4),
            "is_root={is_root}: BJ pitch must not exceed 1.48 rad (85 deg); got {pitches:?}"
        );
    }
}

#[test]
fn ground_uses_45cm_railing_fallback_and_clamps_to_85_deg_for_6_5m_balcony() {
    let geom = flat_floor_geom();
    let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
    let ab = AbilityBuildParams::default();
    let cfg = TasMpcConfig::default();
    let st = AgentState::new_grounded([0.0, 0.0, 0.0]);

    // 6.0 m balcony: dy + 1.2 exceeds default max_climb (~6.69 m), so 0.45 m fallback applies.
    let goal_6m = [0.0, 6.0, 2.0];
    let af_6m = AirField::from_pts(vec![[0.0, 0.0, 0.0], goal_6m], goal_6m, MovementProfile::UniversalParkour, 0);
    let mut out_6m = Vec::new();
    generate_for_medium(&st, MovementProfile::UniversalParkour, &ab, &af_6m, &world, &cfg, 0.35, false, &mut out_6m);
    let p_6m = bj_pitches(&out_6m);
    assert!(
        p_6m.len() >= 2 && p_6m[0] >= 70.0f32.to_radians() && p_6m[1] > p_6m[0] && p_6m[1] <= 1.48 + 1e-4,
        "expected [opt_pitch, (opt_pitch + 0.15).min(1.48)] in 70-85 deg for 6.0 m balcony; got {p_6m:?}"
    );

    // 6.5 m balcony at 1.5 m XZ: both LUT margins miss, ctx.pitch fallback clamps safely to <= 1.48 rad.
    let goal_65m = [0.0, 6.5, 1.5];
    let af_65m = AirField::from_pts(vec![[0.0, 0.0, 0.0], goal_65m], goal_65m, MovementProfile::UniversalParkour, 0);
    let mut out_65m = Vec::new();
    generate_for_medium(&st, MovementProfile::UniversalParkour, &ab, &af_65m, &world, &cfg, 0.35, false, &mut out_65m);
    let p_65m = bj_pitches(&out_65m);
    assert!(
        p_65m.len() >= 2 && p_65m[0] >= 70.0f32.to_radians() && (p_65m[1] - 1.48).abs() < 1e-3,
        "expected ctx.pitch fallback clamped to 1.48 rad for 6.5 m balcony; got {p_65m:?}"
    );
}

#[test]
fn ground_suppresses_steep_bullet_jump_under_low_overhang() {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-10.0, -0.5, -10.0], [10.0, 0.0, 20.0]);
    // Low 2.0 m overhang directly above the player.
    b.add_static_box([-4.0, 2.0, -4.0], [4.0, 2.4, 4.0]);
    let geom = b.build();
    let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
    let goal = [0.0, 5.5, 2.5];
    let af = AirField::from_pts(vec![[0.0, 0.0, 0.0], goal], goal, MovementProfile::UniversalParkour, 0);
    let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
    let mut out = Vec::new();
    generate_for_medium(
        &st,
        MovementProfile::UniversalParkour,
        &AbilityBuildParams::default(),
        &af,
        &world,
        &TasMpcConfig::default(),
        0.35,
        true,
        &mut out,
    );
    let pitches = bj_pitches(&out);
    assert!(
        pitches.iter().all(|&p| p <= 0.24),
        "must not emit steep upward BJ under a < 2.5 m overhang; got pitches={pitches:?}"
    );
}

#[test]
fn ground_preserves_flat_corridor_bullet_jump_stability_gates() {
    let ab = AbilityBuildParams::default();
    let cfg = TasMpcConfig::default();
    let st = AgentState::new_grounded([0.0, 0.0, 0.0]);

    // Wall 3.0 m ahead (< bj_min_clear): flat BulletJump must be suppressed.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-6.0, -0.5, -2.0], [6.0, 0.0, 10.0]);
    b.add_static_box([-6.0, 0.0, 3.0], [6.0, 4.0, 3.5]);
    let blocked_geom = b.build();
    let blocked_world = TasWorldRef { geom: Some(&blocked_geom), dynamics: &[], pits: &[] };
    let blocked_af = AirField::from_pts(vec![[0.0, 0.0, 0.0], [0.0, 0.0, 20.0]], [0.0, 0.0, 20.0], MovementProfile::UniversalParkour, 0);
    let mut blocked_out = Vec::new();
    generate_for_medium(&st, MovementProfile::UniversalParkour, &ab, &blocked_af, &blocked_world, &cfg, 0.35, true, &mut blocked_out);
    assert!(
        bj_pitches(&blocked_out).is_empty(),
        "flat corridor with wall 3 m ahead must suppress BulletJump; got {blocked_out:?}"
    );

    // Open 30 m flat corridor: BulletJump emitted with flat pitch <= 0.06 rad.
    let open_geom = flat_floor_geom();
    let open_world = TasWorldRef { geom: Some(&open_geom), dynamics: &[], pits: &[] };
    let open_af = AirField::from_pts(vec![[0.0, 0.0, 0.0], [0.0, 0.0, 30.0]], [0.0, 0.0, 30.0], MovementProfile::UniversalParkour, 0);
    let mut open_out = Vec::new();
    generate_for_medium(&st, MovementProfile::UniversalParkour, &ab, &open_af, &open_world, &cfg, 0.35, false, &mut open_out);
    let open_pitches = bj_pitches(&open_out);
    assert!(
        !open_pitches.is_empty() && open_pitches.iter().all(|&p| p <= 0.06 + 1e-4),
        "open flat corridor must emit only flat BJ (<= 0.06 rad); got {open_pitches:?}"
    );
}

#[test]
fn air_suppresses_roll_and_double_jump_while_rising_below_ledge_lip() {
    let geom = flat_floor_geom();
    let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
    let goal = [0.0, 5.5, 3.0];
    let af = AirField::from_pts(vec![[0.0, 0.0, 0.0], goal], goal, MovementProfile::UniversalParkour, 0);

    let mut st = AgentState::new_grounded([0.0, 1.5, 0.5]);
    st.grounded = false;
    st.mode = MoveMode::ParkourAir;
    st.vel = [0.0, 8.0, 4.0];
    st.air_jumps = 1;
    st.air_roll_ok = true;

    let mut out = Vec::new();
    generate_for_medium(
        &st,
        MovementProfile::UniversalParkour,
        &AbilityBuildParams::default(),
        &af,
        &world,
        &TasMpcConfig::default(),
        0.35,
        true,
        &mut out,
    );
    assert!(
        !out.iter().any(|a| matches!(a, TasAction::AirRoll { .. } | TasAction::GlideRoll { .. })),
        "must suppress AirRoll/GlideRoll while rising (vy=8.0) below ledge lip; got {out:?}"
    );
    assert!(
        !out.iter().any(|a| matches!(a, TasAction::DoubleJump { .. })),
        "must suppress DoubleJump while rising fast (vy=8.0 > 2.5) on climb; got {out:?}"
    );
}

#[test]
fn air_allows_double_jump_near_apex_and_roll_near_apex_or_above_lip() {
    let geom = flat_floor_geom();
    let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
    let goal = [0.0, 5.5, 3.0];
    let af = AirField::from_pts(vec![[0.0, 0.0, 0.0], goal], goal, MovementProfile::UniversalParkour, 0);
    let ab = AbilityBuildParams::default();
    let cfg = TasMpcConfig::default();

    // Case A: vy = 2.0 (between 1.5 and 2.5), below lip -> DoubleJump allowed, AirRoll/GlideRoll suppressed.
    let mut st_a = AgentState::new_grounded([0.0, 3.5, 1.5]);
    st_a.grounded = false;
    st_a.mode = MoveMode::ParkourAir;
    st_a.vel = [0.0, 2.0, 4.0];
    st_a.air_jumps = 1;
    st_a.air_roll_ok = true;
    let mut out_a = Vec::new();
    generate_for_medium(&st_a, MovementProfile::UniversalParkour, &ab, &af, &world, &cfg, 0.35, true, &mut out_a);
    assert!(
        out_a.iter().any(|a| matches!(a, TasAction::DoubleJump { .. })),
        "DoubleJump must be allowed near apex (vy=2.0 <= 2.5); got {out_a:?}"
    );
    assert!(
        !out_a.iter().any(|a| matches!(a, TasAction::AirRoll { .. } | TasAction::GlideRoll { .. })),
        "AirRoll/GlideRoll must stay suppressed when vy=2.0 > 1.5 below lip; got {out_a:?}"
    );

    // Case B: vy = 1.0 <= 1.5 -> DoubleJump, AirRoll, and GlideRoll all allowed.
    let mut st_b = st_a;
    st_b.pos = [0.0, 4.5, 2.0];
    st_b.vel = [0.0, 1.0, 4.0];
    let mut out_b = Vec::new();
    generate_for_medium(&st_b, MovementProfile::UniversalParkour, &ab, &af, &world, &cfg, 0.35, true, &mut out_b);
    assert!(
        out_b.iter().any(|a| matches!(a, TasAction::DoubleJump { .. }))
            && out_b.iter().any(|a| matches!(a, TasAction::AirRoll { .. }))
            && out_b.iter().any(|a| matches!(a, TasAction::GlideRoll { .. })),
        "near apex (vy=1.0 <= 1.5), DoubleJump/AirRoll/GlideRoll must all be emitted; got {out_b:?}"
    );

    // Case C: above ledge lip (pos.y = 5.8 >= lg.y + 0.2 = 5.7) even while vy = 4.0 -> AirRoll allowed.
    let mut st_c = st_a;
    st_c.pos = [0.0, 5.8, 2.5];
    st_c.vel = [0.0, 4.0, 4.0];
    let mut out_c = Vec::new();
    generate_for_medium(&st_c, MovementProfile::UniversalParkour, &ab, &af, &world, &cfg, 0.35, true, &mut out_c);
    assert!(
        out_c.iter().any(|a| matches!(a, TasAction::AirRoll { .. })),
        "above ledge lip (pos.y >= lg.y + 0.2), AirRoll must be allowed to vault onto deck; got {out_c:?}"
    );
}

#[test]
fn air_preserves_chasm_recovery_and_flat_corridor_roll() {
    let ab = AbilityBuildParams::default();
    let cfg = TasMpcConfig::default();

    // Chasm recovery: no floor below, falling toward a higher ledge -> AirRoll, GlideRoll, DoubleJump all active.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-4.0, -0.5, -6.0], [4.0, 0.0, -2.0]);
    let chasm_geom = b.build();
    let chasm_world = TasWorldRef { geom: Some(&chasm_geom), dynamics: &[], pits: &[] };
    let chasm_goal = [0.0, 4.0, 8.0];
    let chasm_af = AirField::from_pts(vec![[0.0, 0.0, 0.0], chasm_goal], chasm_goal, MovementProfile::UniversalParkour, 0);
    let mut st_chasm = AgentState::new_grounded([0.0, 1.0, 2.0]);
    st_chasm.grounded = false;
    st_chasm.mode = MoveMode::ParkourAir;
    st_chasm.vel = [0.0, -2.0, 6.0];
    st_chasm.air_jumps = 1;
    st_chasm.air_roll_ok = true;
    let mut out_chasm = Vec::new();
    generate_for_medium(&st_chasm, MovementProfile::UniversalParkour, &ab, &chasm_af, &chasm_world, &cfg, 0.35, true, &mut out_chasm);
    assert!(
        out_chasm.iter().any(|a| matches!(a, TasAction::AirRoll { .. }))
            && out_chasm.iter().any(|a| matches!(a, TasAction::GlideRoll { .. }))
            && out_chasm.iter().any(|a| matches!(a, TasAction::DoubleJump { .. })),
        "over_chasm recovery must keep AirRoll/GlideRoll/DoubleJump intact; got {out_chasm:?}"
    );

    // Flat corridor air cruise with vy = 3.0 > 1.5 -> AirRoll remains enabled.
    let flat_geom = flat_floor_geom();
    let flat_world = TasWorldRef { geom: Some(&flat_geom), dynamics: &[], pits: &[] };
    let flat_goal = [0.0, 0.0, 25.0];
    let flat_af = AirField::from_pts(vec![[0.0, 0.0, 0.0], flat_goal], flat_goal, MovementProfile::UniversalParkour, 0);
    let mut st_flat = AgentState::new_grounded([0.0, 1.5, 2.0]);
    st_flat.grounded = false;
    st_flat.mode = MoveMode::ParkourAir;
    st_flat.vel = [0.0, 3.0, 12.0];
    st_flat.air_roll_ok = true;
    let mut out_flat = Vec::new();
    generate_for_medium(&st_flat, MovementProfile::UniversalParkour, &ab, &flat_af, &flat_world, &cfg, 0.35, true, &mut out_flat);
    assert!(
        out_flat.iter().any(|a| matches!(a, TasAction::AirRoll { .. })),
        "flat corridor air cruise must keep AirRoll intact; got {out_flat:?}"
    );
}

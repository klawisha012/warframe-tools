use std::mem::size_of;
use std::time::Instant;

use wf_spatial::physics::PhysicsModel;
use wf_spatial::reachability::{
    ReachCombo, ReachEntry, ReachabilityCapabilities, ReachabilityTable, DXZ_COLS, DXZ_MAX,
    DY_MAX, DY_MIN, DY_ROWS, GRID_STEP,
};

fn calibrated_parkour_model() -> PhysicsModel {
    PhysicsModel {
        sprint_speed: 7.6,
        slide_speed: 11.4,
        ground_roll_speed: 14.5,
        bj_vh: 21.0,
        ground_accel: 14.0,
        ..PhysicsModel::default()
    }
}

#[test]
fn table_memory_footprint_determinism_and_build_speed() {
    assert_eq!(DY_ROWS, 33);
    assert_eq!(DXZ_COLS, 57);
    let bytes = size_of::<ReachEntry>() * DY_ROWS * DXZ_COLS;
    assert!(
        bytes <= 36 * 1024,
        "LUT cell buffer must fit in <= 36 KB (L1 cache), got {bytes} bytes"
    );

    let model = PhysicsModel::default();
    let caps = ReachabilityCapabilities::default();
    let a = ReachabilityTable::build(&model, caps);
    let b = ReachabilityTable::build(&model, caps);

    for r in 0..DY_ROWS {
        let dy = DY_MIN + r as f32 * GRID_STEP;
        for c in 0..DXZ_COLS {
            let dxz = c as f32 * GRID_STEP;
            assert_eq!(
                a.lookup(dy, dxz),
                b.lookup(dy, dxz),
                "build must be deterministic at (dy={dy}, dxz={dxz})"
            );
        }
    }

    // Warm up then time 20 builds.
    let _ = ReachabilityTable::build(&model, caps);
    let runs = 20u32;
    let t0 = Instant::now();
    for _ in 0..runs {
        let tbl = ReachabilityTable::build(&model, caps);
        std::hint::black_box(tbl);
    }
    let avg_us = t0.elapsed().as_micros() as f64 / runs as f64;
    #[cfg(not(debug_assertions))]
    assert!(
        avg_us < 500.0,
        "release build must complete in < 0.5 ms, got {avg_us:.1} us"
    );
    #[cfg(debug_assertions)]
    assert!(
        avg_us < 25_000.0,
        "debug build should stay fast (< 25 ms), got {avg_us:.1} us"
    );
}

#[test]
fn parkour_envelope_covers_bj_air_roll_and_double_jump_accurately() {
    let model = calibrated_parkour_model();
    let caps = ReachabilityCapabilities::default();
    let table = ReachabilityTable::build(&model, caps);

    // Max climb height: BJ ~5.1 m, BJ+DoubleJump ~6.7 m.
    assert!(
        (table.max_climb_y() - 6.67).abs() < 0.35,
        "expected max_climb_y ~6.7 m, got {:.2}",
        table.max_climb_y()
    );

    // Pure BJ covers ~5.0 m height (below ~5.1 m apex) and ~18.0 m flat (verified directly
    // when air_roll_boost = 0, and chosen directly on short climbs where BJ is fastest).
    let bj_short = table.lookup(1.0, 5.0).expect("BJ should reach (1.0, 5.0)");
    assert_eq!(
        bj_short.combo,
        ReachCombo::BulletJump,
        "(1.0, 5.0) should be reachable by BulletJump, got {:?}",
        bj_short.combo
    );
    let bj_only_model = PhysicsModel {
        air_roll_boost: 0.0,
        double_jump_vv: 0.0,
        ..model
    };
    let bj_only = ReachabilityTable::build(&bj_only_model, caps);
    assert!(
        bj_only.lookup(0.0, 17.5).is_some(),
        "pure BJ should reach ~18 m flat"
    );
    assert!(
        bj_only.lookup(5.0, 4.0).is_some(),
        "pure BJ should reach ~5.0 m height"
    );
    assert!(
        bj_only.lookup(5.5, 4.0).is_none(),
        "pure BJ must not exceed ~5.1 m ceiling"
    );

    // BJ+Shift extends flat range past BJ (~21.4 m flat).
    let bj_roll_flat = table
        .lookup(0.0, 20.5)
        .expect("BJ+Shift should reach 20.5 m flat");
    assert!(
        matches!(
            bj_roll_flat.combo,
            ReachCombo::BjAirRoll | ReachCombo::BjDoubleJump | ReachCombo::BjDoubleJumpAirRoll
        ),
        "20.5 m flat should require air roll or combo, got {:?}",
        bj_roll_flat.combo
    );
    assert!(
        table.lookup(0.0, 21.0).is_some(),
        "BJ+Shift should reach ~21.0 m flat"
    );

    // BJ+Jump reaches ~6.5 m height (above BJ's ~5.1 m ceiling).
    let high = table
        .lookup(6.5, 4.5)
        .expect("BJ+Jump should reach 6.5 m height");
    assert!(
        matches!(
            high.combo,
            ReachCombo::BjDoubleJump | ReachCombo::BjDoubleJumpAirRoll
        ),
        "6.5 m height must require DoubleJump, got {:?}",
        high.combo
    );
    assert!(
        high.apex_y_m >= 6.45,
        "apex_y_m should reflect >= 6.5 m peak, got {:.2}",
        high.apex_y_m
    );

    // Heights well above BJ+Jump ceiling (~6.7 m) must be unreachable in pure parkour.
    assert!(
        table.lookup(8.0, 4.0).is_none(),
        "8.0 m height must be unreachable with parkour only"
    );
    assert!(
        table.lookup(9.5, 2.0).is_none(),
        "9.5 m height must be unreachable with parkour only"
    );
}

#[test]
fn best_pitch_for_high_balconies_reaches_steep_pitch_and_rejects_unreachable() {
    let model = calibrated_parkour_model();
    let table = ReachabilityTable::build(&model, ReachabilityCapabilities::default());

    // High balcony with 1.2 m railing: dy=3.5 + 1.2 = 4.7 m at dxz=3.5 m requires steep pitch > 50.4 deg (0.88 rad).
    let pitch = table
        .best_pitch_for(3.5, 3.5, 1.2)
        .expect("3.5 m balcony + 1.2 m railing at 3.5 m should be reachable");
    assert!(
        pitch > 0.90 && pitch <= 1.485,
        "expected steep pitch in (0.90, 1.48] rad, got {pitch:.3}"
    );

    // Very high balcony near BJ+Jump apex: dy=5.5 + 1.0 = 6.5 m.
    let steep = table
        .best_pitch_for(5.5, 4.5, 1.0)
        .expect("5.5 m balcony + 1.0 m railing should be reachable via steep BJ+Jump");
    assert!(
        steep > 1.15 && steep <= 1.485,
        "expected very steep pitch (> 1.15 rad), got {steep:.3}"
    );

    // Unreachable balcony returns None.
    assert!(table.best_pitch_for(7.5, 3.0, 1.0).is_none());
    assert!(table.best_pitch_for(DY_MAX + 1.0, 2.0, 0.0).is_none());
    assert!(table.lookup(DY_MIN - 0.5, 2.0).is_none());
    assert!(table.lookup(0.0, -0.5).is_none());
    assert!(table.lookup(0.0, DXZ_MAX + 0.5).is_none());
}

#[test]
fn needs_rebuild_triggers_on_speed_delta_and_capability_toggle() {
    let model = PhysicsModel::default();
    let base = ReachabilityCapabilities::default();
    let table = ReachabilityTable::build(&model, base);

    // Small speed_scale drift (<= 0.05) does not trigger rebuild.
    let small_delta = ReachabilityCapabilities {
        speed_scale: 1.04,
        ..base
    };
    assert!(!table.needs_rebuild(small_delta));

    // Larger speed_scale drift (> 0.05) triggers rebuild.
    let big_delta = ReachabilityCapabilities {
        speed_scale: 1.06,
        ..base
    };
    assert!(table.needs_rebuild(big_delta));

    // Capability toggles trigger rebuild.
    assert!(table.needs_rebuild(ReachabilityCapabilities {
        allow_void_sling: true,
        ..base
    }));
    assert!(table.needs_rebuild(ReachabilityCapabilities {
        allow_flight_3d: true,
        ..base
    }));

    // Higher speed_scale increases ground_speed_eff and max_climb_y.
    let fast = ReachabilityTable::build(
        &model,
        ReachabilityCapabilities {
            speed_scale: 1.4,
            ..base
        },
    );
    assert!(fast.ground_speed_eff() > table.ground_speed_eff() * 1.3);
    assert!(fast.max_climb_y() > table.max_climb_y());
}

#[test]
fn analytical_void_sling_and_flight_3d_populate_high_cells() {
    let model = PhysicsModel::default();

    let sling_caps = ReachabilityCapabilities {
        allow_void_sling: true,
        sling_range_m: 18.0,
        ..Default::default()
    };
    let sling_tbl = ReachabilityTable::build(&model, sling_caps);
    let hit = sling_tbl
        .lookup(8.5, 10.0)
        .expect("VoidSling should reach (8.5, 10.0) within 18 m");
    assert_eq!(hit.combo, ReachCombo::VoidSling);
    let expected_t = 0.24 + 0.015 * 10.0_f32.hypot(8.5);
    assert!(
        (hit.min_time_s - expected_t).abs() < 0.05,
        "VoidSling time expected ~{expected_t:.3}, got {:.3}",
        hit.min_time_s
    );
    assert!(
        sling_tbl.lookup(9.0, 20.0).is_none(),
        "dist ~21.9 m > 18 m sling range and > parkour ceiling must be None"
    );

    let flight_caps = ReachabilityCapabilities {
        allow_flight_3d: true,
        flight_speed_m_s: 20.0,
        ..Default::default()
    };
    let flight_tbl = ReachabilityTable::build(&model, flight_caps);
    let fl = flight_tbl
        .lookup(9.5, 15.0)
        .expect("Flight3D should reach (9.5, 15.0)");
    assert_eq!(fl.combo, ReachCombo::Flight3D);
    let expected_ft = 15.0_f32.hypot(9.5) / 20.0;
    assert!(
        (fl.min_time_s - expected_ft).abs() < 0.05,
        "Flight3D time expected ~{expected_ft:.3}, got {:.3}",
        fl.min_time_s
    );
}

#[test]
fn simple_jump_prefers_bullet_jump_with_valid_apex() {
    let model = PhysicsModel::default();
    let table = ReachabilityTable::build(&model, ReachabilityCapabilities::default());
    let e = table
        .lookup(1.0, 6.0)
        .expect("(1.0, 6.0) should be easily reachable");
    assert_eq!(e.combo, ReachCombo::BulletJump);
    assert!(e.min_time_s > 0.0 && e.min_time_s < 1.5);
    assert!(e.apex_y_m >= 1.0);
}

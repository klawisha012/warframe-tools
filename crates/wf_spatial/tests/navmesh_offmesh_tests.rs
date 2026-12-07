use wf_spatial::landscape::LandscapeGeometryBuilder;
use wf_spatial::navmesh::offmesh_links::{generate_parkour_links, price_parkour_link};
use wf_spatial::navmesh::types::{BorderEdge, ParkourLinkKind, ParkourLinkPricer, ParkourLinkSpec};
use wf_spatial::physics::PhysicsModel;
use wf_spatial::reachability::{ReachabilityCapabilities, ReachabilityTable};

fn sample_link(kind: ParkourLinkKind, dy: f32, dxz: f32) -> ParkourLinkSpec {
    ParkourLinkSpec {
        start: [0.0, 0.0, 0.0],
        end: [dxz, dy, 0.0],
        dy,
        dxz,
        kind,
        bidirectional: false,
        user_id: 1,
        apex_y_m: dy.max(0.0) + 0.45,
        ceiling_h_m: dy.max(0.0) + 4.0,
        launch_pitch_rad: 0.5,
        wall_pos: None,
        wall_normal_xz: None,
    }
}

#[test]
fn price_parkour_link_matches_contract_fn_signature_and_gates_high_climb() {
    let pricer: ParkourLinkPricer = price_parkour_link;
    let base_reach = ReachabilityTable::build(&PhysicsModel::default(), ReachabilityCapabilities::default());
    let shaft = sample_link(ParkourLinkKind::HighClimbOrFlight, 15.0, 2.0);

    assert_eq!(
        pricer(&shaft, &base_reach),
        None,
        "HighClimbOrFlight must be unpassable when both allow_flight_3d and allow_void_sling are false"
    );

    let flight_reach = ReachabilityTable::build(
        &PhysicsModel::default(),
        ReachabilityCapabilities {
            allow_flight_3d: true,
            flight_speed_m_s: 20.0,
            ..Default::default()
        },
    );
    let fast_flight_reach = ReachabilityTable::build(
        &PhysicsModel::default(),
        ReachabilityCapabilities {
            allow_flight_3d: true,
            flight_speed_m_s: 35.0,
            ..Default::default()
        },
    );
    let t_flight = pricer(&shaft, &flight_reach).expect("Flight3D must price HighClimbOrFlight");
    let t_fast = pricer(&shaft, &fast_flight_reach).expect("faster Flight3D must price HighClimbOrFlight");
    assert!(t_flight > 0.1 && t_flight < 5.0, "unexpected flight time {t_flight}");
    assert!(t_fast < t_flight, "faster flight speed must lower link cost: {t_fast} vs {t_flight}");

    let sling_reach = ReachabilityTable::build(
        &PhysicsModel::default(),
        ReachabilityCapabilities {
            allow_void_sling: true,
            sling_range_m: 20.0,
            ..Default::default()
        },
    );
    let t_sling = pricer(&shaft, &sling_reach).expect("VoidSling must price HighClimbOrFlight");
    assert!(t_sling > 0.1 && t_sling < 5.0, "unexpected sling time {t_sling}");
}

#[test]
fn price_parkour_link_scales_with_speed_scale_for_climb_drop_vault_and_gap() {
    let slow = ReachabilityTable::build(
        &PhysicsModel::default(),
        ReachabilityCapabilities { speed_scale: 1.0, ..Default::default() },
    );
    let fast = ReachabilityTable::build(
        &PhysicsModel::default(),
        ReachabilityCapabilities { speed_scale: 1.6, ..Default::default() },
    );

    for link in [
        sample_link(ParkourLinkKind::Climb, 4.0, 3.0),
        sample_link(ParkourLinkKind::Drop, -6.0, 3.0),
        sample_link(ParkourLinkKind::GapLeap, 0.0, 6.0),
        sample_link(ParkourLinkKind::Vault, 0.0, 4.0),
    ] {
        let t_slow = price_parkour_link(&link, &slow).expect("slow reach must price link");
        let t_fast = price_parkour_link(&link, &fast).expect("fast reach must price link");
        assert!(t_slow > 0.0 && t_fast > 0.0);
        assert!(
            t_fast < t_slow,
            "speed_scale=1.6 must reduce time for {:?}: fast={t_fast} vs slow={t_slow}",
            link.kind
        );
    }
}

#[test]
fn balcony_with_railing_generates_climb_and_rejects_low_ceiling() {
    let mut b = LandscapeGeometryBuilder::new();
    // Ground floor: x in [0, 8], z in [-4, 4], top at y = 0.0
    b.add_static_box([0.0, -0.5, -4.0], [8.0, 0.0, 4.0]);
    // Raised balcony: x in [6.0, 12.0], z in [-4, 4], top at y = 3.5
    b.add_static_box([6.0, 3.0, -4.0], [12.0, 3.5, 4.0]);
    // 1.1 m Void-style railing along balcony lip x in [6.0, 6.2], y in [3.5, 4.6]
    b.add_static_box([6.0, 3.5, -4.0], [6.2, 4.6, 4.0]);
    let geom_open = b.build();

    let ground_edge = BorderEdge {
        a: [5.0, 0.0, -3.0],
        b: [5.0, 0.0, 3.0],
        outward_xz: [1.0, 0.0],
        poly_ref: 10,
    };
    let balcony_edge = BorderEdge {
        a: [6.7, 3.5, -3.0],
        b: [6.7, 3.5, 3.0],
        outward_xz: [-1.0, 0.0],
        poly_ref: 20,
    };

    let reach = ReachabilityTable::default_calibrated();
    let links = generate_parkour_links(&geom_open, &[ground_edge, balcony_edge], &[], reach, 20.0);

    let climbs: Vec<_> = links
        .iter()
        .filter(|l| l.kind == ParkourLinkKind::Climb)
        .collect();
    assert!(
        !climbs.is_empty(),
        "must generate Climb link over 1.1 m balcony railing via Tier 2 (+1.45 m), got {links:?}"
    );
    for c in &climbs {
        assert!((c.dy - 3.5).abs() < 0.2, "expected dy ~ 3.5, got {}", c.dy);
        assert!(c.user_id != 0);
        assert!(price_parkour_link(c, reach).is_some());
    }

    let drops: Vec<_> = links
        .iter()
        .filter(|l| l.kind == ParkourLinkKind::Drop)
        .collect();
    assert!(
        !drops.is_empty(),
        "must generate Drop link from balcony back to ground, got {links:?}"
    );

    // Now add a low ceiling at y = 5.4 m (clears standing on balcony 3.5+1.15=4.65,
    // but blocks Tier 2 apex 3.5+1.45+1.15 = 6.10 m while railing at 4.6 blocks Tier 1 3.95 m).
    let mut b_low = LandscapeGeometryBuilder::new();
    b_low.add_static_box([0.0, -0.5, -4.0], [8.0, 0.0, 4.0]);
    b_low.add_static_box([6.0, 3.0, -4.0], [12.0, 3.5, 4.0]);
    b_low.add_static_box([6.0, 3.5, -4.0], [6.2, 4.6, 4.0]);
    b_low.add_static_box([0.0, 5.4, -4.0], [12.0, 6.0, 4.0]);
    let geom_low = b_low.build();

    let links_low = generate_parkour_links(&geom_low, &[ground_edge], &[balcony_edge], reach, 20.0);
    assert!(
        links_low.iter().all(|l| l.kind != ParkourLinkKind::Climb),
        "low ceiling must reject railing Climb link, got {links_low:?}"
    );
}

#[test]
fn chasm_generates_gap_leap_and_flat_floor_does_not() {
    let mut b = LandscapeGeometryBuilder::new();
    // Platform A: x in [0, 4], top at y = 0.0
    b.add_static_box([0.0, -0.5, -3.0], [4.0, 0.0, 3.0]);
    // 5 m chasm at x in [4, 9]
    // Platform B: x in [9, 13], top at y = 0.0
    b.add_static_box([9.0, -0.5, -3.0], [13.0, 0.0, 3.0]);
    let geom_chasm = b.build();

    let edge_a = BorderEdge {
        a: [3.8, 0.0, -2.0],
        b: [3.8, 0.0, 2.0],
        outward_xz: [1.0, 0.0],
        poly_ref: 1,
    };
    let edge_b = BorderEdge {
        a: [9.2, 0.0, -2.0],
        b: [9.2, 0.0, 2.0],
        outward_xz: [-1.0, 0.0],
        poly_ref: 2,
    };

    let reach = ReachabilityTable::default_calibrated();
    let links = generate_parkour_links(&geom_chasm, &[edge_a], &[edge_b], reach, 20.0);
    assert!(
        links.iter().any(|l| l.kind == ParkourLinkKind::GapLeap),
        "must generate GapLeap across 5 m chasm, got {links:?}"
    );

    // Same border edges on a continuous solid floor -> must NOT generate GapLeap.
    let mut b_solid = LandscapeGeometryBuilder::new();
    b_solid.add_static_box([0.0, -0.5, -3.0], [13.0, 0.0, 3.0]);
    let geom_solid = b_solid.build();
    let links_solid = generate_parkour_links(&geom_solid, &[edge_a], &[edge_b], reach, 20.0);
    assert!(
        links_solid.iter().all(|l| l.kind != ParkourLinkKind::GapLeap),
        "solid floor must not generate GapLeap, got {links_solid:?}"
    );
}

#[test]
fn vertical_shaft_generates_high_climb_or_flight() {
    let mut b = LandscapeGeometryBuilder::new();
    // Bottom deck at y = 0.0
    b.add_static_box([0.0, -0.5, -3.0], [6.0, 0.0, 3.0]);
    // Upper shaft landing at y = 15.0 (above default parkour max_climb_y ~ 9 m, within 20 m)
    b.add_static_box([4.0, 14.5, -3.0], [10.0, 15.0, 3.0]);
    let geom = b.build();

    let bot_edge = BorderEdge {
        a: [3.0, 0.0, -1.5],
        b: [3.0, 0.0, 1.5],
        outward_xz: [1.0, 0.0],
        poly_ref: 100,
    };
    let top_edge = BorderEdge {
        a: [4.5, 15.0, -1.5],
        b: [4.5, 15.0, 1.5],
        outward_xz: [-1.0, 0.0],
        poly_ref: 200,
    };

    let reach = ReachabilityTable::default_calibrated();
    let links = generate_parkour_links(&geom, &[bot_edge], &[top_edge], reach, 20.0);
    let high: Vec<_> = links
        .iter()
        .filter(|l| l.kind == ParkourLinkKind::HighClimbOrFlight)
        .collect();
    assert!(
        !high.is_empty(),
        "must generate HighClimbOrFlight for +15 m vertical shaft, got {links:?}"
    );
    assert!((high[0].dy - 15.0).abs() < 0.2);
}

#[test]
fn vault_generated_over_low_wall_and_rejected_over_tall_wall() {
    let mut b_low = LandscapeGeometryBuilder::new();
    b_low.add_static_box([0.0, -0.5, -3.0], [10.0, 0.0, 3.0]);
    // 2.2 m low partition wall at x in [4.8, 5.2]
    b_low.add_static_box([4.8, 0.0, -3.0], [5.2, 2.2, 3.0]);
    let geom_low = b_low.build();

    let left_edge = BorderEdge {
        a: [4.2, 0.0, -1.5],
        b: [4.2, 0.0, 1.5],
        outward_xz: [1.0, 0.0],
        poly_ref: 30,
    };
    let right_edge = BorderEdge {
        a: [5.8, 0.0, -1.5],
        b: [5.8, 0.0, 1.5],
        outward_xz: [-1.0, 0.0],
        poly_ref: 31,
    };

    let reach = ReachabilityTable::default_calibrated();
    let links_low = generate_parkour_links(&geom_low, &[left_edge], &[right_edge], reach, 20.0);
    assert!(
        links_low.iter().any(|l| l.kind == ParkourLinkKind::Vault),
        "must generate Vault over 2.2 m wall, got {links_low:?}"
    );

    // 6.0 m solid wall (> 4.5 m vault limit) -> rejected.
    let mut b_tall = LandscapeGeometryBuilder::new();
    b_tall.add_static_box([0.0, -0.5, -3.0], [10.0, 0.0, 3.0]);
    b_tall.add_static_box([4.8, 0.0, -3.0], [5.2, 6.0, 3.0]);
    let geom_tall = b_tall.build();

    let links_tall = generate_parkour_links(&geom_tall, &[left_edge], &[right_edge], reach, 20.0);
    assert!(
        links_tall.is_empty(),
        "6.0 m wall must reject Vault links, got {links_tall:?}"
    );
}

#[test]
fn generate_parkour_links_deduplicates_dense_edges_and_is_deterministic() {
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([0.0, -0.5, -6.0], [4.0, 0.0, 6.0]);
    b.add_static_box([8.0, -0.5, -6.0], [12.0, 0.0, 6.0]);
    let geom = b.build();

    let edge_a = BorderEdge {
        a: [3.8, 0.0, -5.0],
        b: [3.8, 0.0, 5.0],
        outward_xz: [1.0, 0.0],
        poly_ref: 1,
    };
    let edge_b = BorderEdge {
        a: [8.2, 0.0, -5.0],
        b: [8.2, 0.0, 5.0],
        outward_xz: [-1.0, 0.0],
        poly_ref: 2,
    };

    let reach = ReachabilityTable::default_calibrated();
    let run1 = generate_parkour_links(&geom, &[edge_a], &[edge_b], reach, 20.0);
    let run2 = generate_parkour_links(&geom, &[edge_a], &[edge_b], reach, 20.0);

    assert!(!run1.is_empty());
    // 10 m edge sampled every ~1.5 m -> ~7 samples -> 49 raw pairs; dedup must keep <= 8 clean links.
    assert!(
        run1.len() <= 8,
        "expected dense diagonal pairs to be deduplicated, got {} links",
        run1.len()
    );
    assert_eq!(run1, run2, "link generation and user_id assignment must be deterministic");
    let mut ids: Vec<u32> = run1.iter().map(|l| l.user_id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), run1.len(), "every emitted link must have a unique user_id");
}

#[test]
fn floor_opening_above_wide_interior_room_generates_drop_and_climb_links() {
    // Wide lower room floor at y = 0.0 (no lower border edges near x=0, z=0),
    // and an upper floor at y = 4.0 with a 3.0 m x 3.0 m floor opening centered at (0, 0).
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-12.0, -0.5, -12.0], [12.0, 0.0, 12.0]); // wide lower floor
    b.add_static_box([-10.0, 3.6, -10.0], [-1.5, 4.0, 10.0]); // upper floor west of opening
    b.add_static_box([1.5, 3.6, -10.0], [10.0, 4.0, 10.0]);   // upper floor east of opening
    b.add_static_box([-1.5, 3.6, -10.0], [1.5, 4.0, -1.5]);   // upper floor south of opening
    b.add_static_box([-1.5, 3.6, 1.5], [1.5, 4.0, 10.0]);     // upper floor north of opening
    let geom = b.build();

    // Only the upper floor opening's west rim border edge exists; NO lower border edges exist under the hole!
    let opening_rim = BorderEdge {
        a: [-1.5, 4.0, -1.2],
        b: [-1.5, 4.0, 1.2],
        outward_xz: [1.0, 0.0],
        poly_ref: 10,
    };

    let reach = ReachabilityTable::default_calibrated();
    let links = generate_parkour_links(&geom, &[opening_rim], &[], reach, 20.0);

    assert!(
        links.iter().any(|l| l.kind == ParkourLinkKind::Drop && l.dy <= -3.5),
        "floor opening above wide interior lower room must generate a Drop link, got {links:?}"
    );
    assert!(
        links.iter().any(|l| l.kind == ParkourLinkKind::Climb && l.dy >= 3.5),
        "floor opening above wide interior lower room must also generate a return Climb link, got {links:?}"
    );
}

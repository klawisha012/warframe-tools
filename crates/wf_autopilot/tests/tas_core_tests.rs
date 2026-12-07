use wf_spatial::physx::Geometry;
use wf_autopilot::{
    AgentState, MoveMode, MovementProfile, SpeedCalibrator, TasAction, TasPhysics, TasWorldRef,
};

fn box_tris(lo: [f32; 3], hi: [f32; 3]) -> Vec<[[f32; 3]; 3]> {
    let [x0, y0, z0] = lo;
    let [x1, y1, z1] = hi;
    vec![
        [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0]],
        [[x0, y0, z0], [x1, y1, z0], [x0, y1, z0]],
        [[x0, y0, z1], [x1, y1, z1], [x1, y0, z1]],
        [[x0, y0, z1], [x0, y1, z1], [x1, y1, z1]],
        [[x0, y0, z0], [x0, y1, z1], [x0, y0, z1]],
        [[x0, y0, z0], [x0, y1, z0], [x0, y1, z1]],
        [[x1, y0, z0], [x1, y0, z1], [x1, y1, z1]],
        [[x1, y0, z0], [x1, y1, z1], [x1, y1, z0]],
        [[x0, y0, z0], [x1, y0, z1], [x1, y0, z0]],
        [[x0, y0, z0], [x0, y0, z1], [x1, y0, z1]],
        [[x0, y1, z0], [x1, y1, z0], [x1, y1, z1]],
        [[x0, y1, z0], [x1, y1, z1], [x0, y1, z1]],
    ]
}

fn floor_quad(x0: f32, x1: f32, z0: f32, z1: f32, y: f32) -> Vec<[[f32; 3]; 3]> {
    vec![
        [[x0, y, z0], [x1, y, z0], [x1, y, z1]],
        [[x0, y, z0], [x1, y, z1], [x0, y, z1]],
    ]
}

#[test]
fn wall_hop_resets_air_jumps_and_air_roll() {
    let phys = TasPhysics::default();
    let world = TasWorldRef::default();
    let mut st = AgentState {
        pos: [0.0, 3.0, 0.0],
        vel: [0.0, -2.0, 10.0],
        mode: MoveMode::ParkourAir,
        grounded: false,
        air_jumps: 0,
        air_roll_ok: false,
        wall_hop_cd_s: 0.0,
        ..AgentState::default()
    };
    let res = phys.step_action(
        &st,
        TasAction::WallHop {
            normal: [1.0, 0.0, 0.0],
            exit_yaw: 0.0,
        },
        0.10,
        0.42,
        MovementProfile::UniversalParkour,
        &world,
        false,
    );
    st = res.state;
    assert_eq!(st.air_jumps, 1, "WallHop must reset air_jumps to 1");
    assert!(st.air_roll_ok, "WallHop must reset air_roll_ok to true");
    assert!(st.vel[1] > 4.0, "WallHop must impart upward impulse, got vy={}", st.vel[1]);
    assert!(st.wall_hop_cd_s > 0.0, "WallHop must set wall_hop_cd_s");
}

#[test]
fn glide_roll_flat_burst() {
    let phys = TasPhysics::default();
    let world = TasWorldRef::default();
    let st = AgentState {
        pos: [0.0, 4.0, 0.0],
        vel: [0.0, 3.5, 14.0],
        mode: MoveMode::ParkourAir,
        grounded: false,
        air_jumps: 1,
        air_roll_ok: true,
        ..AgentState::default()
    };
    let res = phys.step_action(
        &st,
        TasAction::GlideRoll { yaw: 0.0 },
        0.20,
        0.42,
        MovementProfile::UniversalParkour,
        &world,
        false,
    );
    assert!(!res.state.air_roll_ok, "GlideRoll consumes air_roll_ok");
    assert!(
        res.state.speed_xz() > 19.0,
        "GlideRoll must boost horizontal speed via ctrl_roll_boost, got {}",
        res.state.speed_xz()
    );
    assert!(
        res.state.vel[1] <= 0.1 && res.state.vel[1] >= -2.5,
        "GlideRoll must flatten vertical arc with glide gravity, got vy={}",
        res.state.vel[1]
    );
}

#[test]
fn ema_speed_calibrator_ignores_wall_contact() {
    let mut cal = SpeedCalibrator::default();
    assert!(!cal.update(2.0, 15.0, 2.0, 300, true), "must ignore wall_contact=true");
    assert!(!cal.update(2.0, 15.0, 0.8, 300, false), "must ignore clearance <= 1.2m");
    assert!(!cal.update(2.0, 15.0, 2.0, 150, false), "must ignore since_impulse_ms <= 200ms");
    assert_eq!(cal.speed_scale, 1.0);
    assert_eq!(cal.samples, 0);

    for _ in 0..20 {
        assert!(cal.update(27.0, 18.0, 2.5, 350, false));
    }
    assert!(
        cal.speed_scale > 1.25 && cal.speed_scale <= SpeedCalibrator::MAX_SCALE,
        "speed_scale should converge toward 1.5, got {}",
        cal.speed_scale
    );
}

#[test]
fn physics_never_tunnels_through_thin_wall() {
    let mut tris = floor_quad(-10.0, 10.0, -2.0, 12.0, 0.0);
    tris.extend(box_tris([-10.0, 0.0, 4.00], [10.0, 6.0, 4.10]));
    let geom = Geometry::from_tris(tris);
    let world = TasWorldRef {
        geom: Some(&geom),
        ..Default::default()
    };

    let phys = TasPhysics::default();
    let fast_state = AgentState {
        pos: [0.0, 1.5, 2.5],
        vel: [0.0, 0.0, 30.0],
        mode: MoveMode::Flight3D,
        grounded: false,
        ..AgentState::default()
    };
    let step = phys.step_action(
        &fast_state,
        TasAction::FlightThrust3D {
            dir: [0.0, 0.0, 1.0],
            boost: true,
        },
        0.35,
        0.42,
        MovementProfile::Flight3D,
        &world,
        false,
    );
    assert!(step.hit_wall, "30 m/s flight into thin wall must register hit_wall");
    assert!(
        step.state.pos[2] < 4.0,
        "capsule sweep must never tunnel past z=4.0 thin wall, got z={}",
        step.state.pos[2]
    );
}

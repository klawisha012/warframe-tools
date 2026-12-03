//! Phase 1 diagnosis & regression harness for universal 3D movement mechanics.
//!
//! Exercises the real `TasPlanner` + `TasPhysics` + `TasInputArbiter` pipeline in closed-loop
//! deterministic simulations modeling actual Warframe physics (Slide decay to crouch-walk,
//! PreAlignGate camera slew latency, BulletJump/AirRoll/DoubleJump chaining, heavy landing stagger,
//! 1.1m overhang corner wedges, vertical shaft climbs, and low-obstacle escapes).

use wf_autopilot::{
    matrix_from_yaw_pitch, AgentState, ArbiterTickInput, CombatDirective, InteractGate, MoveMode,
    MovementProfile, TasAction, TasInputArbiter, TasPhysics, TasPlanner, TasWorldRef,
};
use wf_spatial::d3;
use wf_spatial::landscape::LandscapeGeometryBuilder;
use wf_spatial::physx::Geometry;

const DT: f32 = 0.05; // 20 Hz planner cadence

/// Realistic closed-loop Warframe kinematics stepper for diagnosing planner/physics mismatches.
/// Specifically models real in-game mechanics that `TasPhysics` simplified:
/// - Holding `Slide` continuously > 0.35 s decays to 2.8 m/s crouch-walk (observed in `tas_1796227048317` 65.3..66.3s).
/// - Grounded `BulletJump` requires camera yaw/pitch alignment (slew via `TasInputArbiter`), and launches at real ~22 m/s horizontal.
/// - Heavy landing (`vy < -8.5`) without `LandingCancel` triggers a 1.15 s stagger lock.
struct LiveSim {
    st: AgentState,
    arbiter: TasInputArbiter,
    cam_yaw: f32,
    cam_pitch: f32,
    slide_held_s: f32,
    crouch_crawl_ticks: usize,
    hard_landings: usize,
    wall_hits: usize,
    max_cam_accel: f32,
    prev_cam_vel: f32,
    now_ms: u64,
    matrix_seq: u64,
}

impl LiveSim {
    fn new(start: [f32; 3], cam_yaw: f32) -> Self {
        Self {
            st: AgentState::new_grounded(start),
            arbiter: TasInputArbiter::new(),
            cam_yaw,
            cam_pitch: 0.0,
            slide_held_s: 0.0,
            crouch_crawl_ticks: 0,
            hard_landings: 0,
            wall_hits: 0,
            max_cam_accel: 0.0,
            prev_cam_vel: 0.0,
            now_ms: 0,
            matrix_seq: 1,
        }
    }

    fn step(
        &mut self,
        planner: &mut TasPlanner,
        action: TasAction,
        move_dir: [f32; 3],
        world: &TasWorldRef<'_>,
    ) {
        // Step 250 Hz arbiter (12 sub-ticks per 50 ms planner frame) to measure real camera slew & PreAlignGate.
        let prev_yaw = self.cam_yaw;
        let prev_pitch = self.cam_pitch;
        let mut fired_bj = false;
        let mut holding_ctrl = false;
        let mut pre_align_blocked_bj = false;
        let px_per_rad = 420.0f32;

        for sub in 0..12 {
            self.now_ms += 4;
            if sub % 2 == 0 {
                self.matrix_seq += 1;
            }
            let mat = matrix_from_yaw_pitch(self.cam_yaw, self.cam_pitch);
            let inp = ArbiterTickInput {
                now_ms: self.now_ms,
                matrix_seq: self.matrix_seq,
                camera_matrix: mat,
                player_pos: self.st.pos,
                grounded: self.st.grounded,
                in_operator: false,
                hp: 100.0,
                action: Some(action),
                move_dir,
                next_impulse_in_ms: if action.needs_camera_impulse() { 0.0 } else { 180.0 },
                combat: CombatDirective::default(),
                interact_gate: InteractGate::None,
            };
            let frame = self.arbiter.step(&inp);
            self.cam_yaw += frame.mouse_dx as f32 / px_per_rad;
            self.cam_pitch = (self.cam_pitch - frame.mouse_dy as f32 / px_per_rad).clamp(-1.45, 1.45);
            if matches!(action, TasAction::BulletJump { .. }) {
                if frame.is_down(wf_autopilot::tas_arbiter::SCAN_SPACE)
                    && frame.is_down(wf_autopilot::tas_arbiter::SCAN_CTRL)
                {
                    fired_bj = true;
                } else if frame.is_down(wf_autopilot::tas_arbiter::SCAN_CTRL) {
                    pre_align_blocked_bj = true;
                }
            }
            if frame.is_down(wf_autopilot::tas_arbiter::SCAN_CTRL) {
                holding_ctrl = true;
            }
        }

        // Measure 20 Hz camera acceleration like `engine.rs`.
        let dyaw = (self.cam_yaw - prev_yaw).abs();
        let dpitch = (self.cam_pitch - prev_pitch).abs();
        let cam_vel = dyaw.hypot(dpitch) / DT;
        let cam_accel = ((cam_vel - self.prev_cam_vel) / DT).abs();
        self.prev_cam_vel = cam_vel;
        self.max_cam_accel = self.max_cam_accel.max(cam_accel);

        // Realistic Slide decay: holding Slide continuously slows to 2.8 m/s crouch-walk.
        if matches!(action, TasAction::Slide { .. }) && self.st.grounded {
            self.slide_held_s += DT;
        } else {
            self.slide_held_s = 0.0;
        }

        // Determine effective action executed by Warframe after PreAlignGate & crouch decay.
        let eff_action = match action {
            TasAction::BulletJump { yaw, .. } if !fired_bj && pre_align_blocked_bj => {
                // PreAlignGate held Ctrl without Space -> Warframe crouched/slowed instead of jumping!
                let dir = [yaw.sin(), yaw.cos()];
                TasAction::Slide { dir }
            }
            TasAction::BulletJump { .. } if fired_bj => {
                // Launch along actual camera yaw/pitch when Space+Ctrl triggered.
                TasAction::BulletJump {
                    yaw: self.cam_yaw,
                    pitch: self.cam_pitch,
                }
            }
            other => other,
        };

        // Use real Warframe calibrated launch speed for BulletJump (~21 m/s horizontal),
        // while keeping `TasPhysics` default for collision & floor checks.
        let mut live_phys = TasPhysics::default();
        live_phys.model.bj_vh = 21.0;

        let was_grounded = self.st.grounded;
        let prev_vy = self.st.vel[1];

        let mut res = live_phys.step_action(
            &self.st,
            eff_action,
            DT,
            0.36,
            planner.profile,
            world,
            false,
        );

        // Enforce realistic Slide crouch-crawl decay after 0.35 s of continuous Slide.
        if self.slide_held_s > 0.35 && res.state.grounded {
            let decay = ((self.slide_held_s - 0.35) / 0.45).clamp(0.0, 1.0);
            let cap_spd = 11.4 * (1.0 - decay) + 2.8 * decay;
            let spd = res.state.speed_xz();
            if spd > cap_spd && spd > 1e-3 {
                let k = cap_spd / spd;
                res.state.vel[0] *= k;
                res.state.vel[2] *= k;
                // Recompute position delta for decayed velocity.
                res.state.pos[0] = self.st.pos[0] + res.state.vel[0] * DT;
                res.state.pos[2] = self.st.pos[2] + res.state.vel[2] * DT;
            }
            if res.state.speed_xz() < 4.5 {
                self.crouch_crawl_ticks += 1;
            }
        }

        // Enforce PreAlignGate crouch braking when BJ was blocked by camera alignment.
        if pre_align_blocked_bj && !fired_bj && res.state.grounded {
            res.state.vel[0] *= 0.65;
            res.state.vel[2] *= 0.65;
        }

        if !was_grounded && res.state.grounded && prev_vy < -8.5 && !holding_ctrl && res.state.action_lock_s > 0.5 {
            self.hard_landings += 1;
        }
        if res.hit_wall {
            self.wall_hits += 1;
        }

        // Sync grounded_ticks & air charges just like `engine.rs`.
        if res.state.grounded {
            res.state.grounded_ticks = self.st.grounded_ticks.saturating_add(1);
            res.state.air_jumps = 1;
            res.state.air_roll_ok = true;
        } else {
            res.state.grounded_ticks = 0;
        }
        self.st = res.state;
    }
}

fn build_void_corridor_with_doorways() -> (Geometry, [f32; 3], [f32; 3]) {
    // L-shaped 120 m corridor (72 m along +Z, then 48 m along +X) with 2.4 m tall, 3.6 m wide doorways.
    let mut b = LandscapeGeometryBuilder::new();
    // Leg 1 floor & ceiling: x in [-4, 4], z in [-4, 76], y floor = 0, ceiling = 5.0
    b.add_static_box([-4.5, -0.5, -4.0], [4.5, 0.0, 76.0]);
    b.add_static_box([-4.5, 5.0, -4.0], [4.5, 5.5, 76.0]);
    // Leg 1 side walls (leave opening on +X at z in [68..75] for 90 deg turn)
    b.add_static_box([-4.5, 0.0, -4.0], [-4.0, 5.0, 76.0]);
    b.add_static_box([4.0, 0.0, -4.0], [4.5, 5.0, 68.0]);
    b.add_static_box([-4.5, 0.0, 75.5], [52.0, 5.0, 76.0]);

    // Standard 2.4 m tall Orokin doorways along Leg 1 at z = 20, 44, 64
    for &dz in &[20.0f32, 44.0, 64.0] {
        // Left & right jambs leaving x in [-1.8, 1.8]
        b.add_static_box([-4.0, 0.0, dz], [-1.8, 5.0, dz + 0.8]);
        b.add_static_box([1.8, 0.0, dz], [4.0, 5.0, dz + 0.8]);
        // 2.4 m doorway lintel
        b.add_static_box([-1.8, 2.4, dz], [1.8, 5.0, dz + 0.8]);
    }

    // Leg 2 floor, ceiling, walls: x in [4, 52], z in [68, 76]
    b.add_static_box([4.0, -0.5, 68.0], [52.0, 0.0, 76.0]);
    b.add_static_box([4.0, 5.0, 68.0], [52.0, 5.5, 76.0]);
    b.add_static_box([4.0, 0.0, 67.5], [52.0, 5.0, 68.0]);
    b.add_static_box([51.5, 0.0, 68.0], [52.0, 5.0, 76.0]);
    // Doorway along Leg 2 at x = 26
    b.add_static_box([26.0, 0.0, 68.0], [26.8, 5.0, 70.2]);
    b.add_static_box([26.0, 0.0, 73.8], [26.8, 5.0, 76.0]);
    b.add_static_box([26.0, 2.4, 70.2], [26.8, 5.0, 73.8]);

    (b.build(), [0.0, 0.0, 0.0], [48.0, 0.0, 72.0])
}

#[test]
fn diag_1_corridor_parkour_speed_and_chaining() {
    let (geom, start, goal) = build_void_corridor_with_doorways();
    let world = TasWorldRef {
        geom: Some(&geom),
        dynamics: &[],
        pits: &[],
    };
    let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    planner.mpc_cfg.allow_operator = false;

    let mut sim = LiveSim::new(start, 0.0);
    let mut sprint_ticks = 0usize;
    let mut bj_ticks = 0usize;
    let mut air_roll_ticks = 0usize;
    let mut slide_ticks = 0usize;
    let mut total_ticks = 0usize;
    let mut reached = false;

    // 14 s max budget for 120 m L-corridor.
    for _ in 0..280 {
        if d3(sim.st.pos, goal) <= 3.0 {
            reached = true;
            break;
        }
        let plan = planner.plan_step_dt(&sim.st, goal, DT, &world);
        let move_dir = planner
            .air_field()
            .map_or([0.0, 0.0, 1.0], |af| af.descent_dir(sim.st.pos));
        match plan.action {
            TasAction::Sprint { .. } if sim.st.grounded => sprint_ticks += 1,
            TasAction::BulletJump { .. } => bj_ticks += 1,
            TasAction::AirRoll { .. } | TasAction::GlideRoll { .. } => air_roll_ticks += 1,
            TasAction::Slide { .. } => slide_ticks += 1,
            _ => {}
        }
        total_ticks += 1;
        sim.step(&mut planner, plan.action, move_dir, &world);
    }

    let elapsed_s = total_ticks as f32 * DT;
    let avg_spd = 120.0 / elapsed_s.max(0.1);
    let sprint_pct = 100.0 * sprint_ticks as f32 / total_ticks.max(1) as f32;
    println!(
        "[DIAG-1] reached={reached} t={elapsed_s:.2}s avg_spd={avg_spd:.2}m/s sprint={sprint_pct:.1}% bj={bj_ticks} air_roll={air_roll_ticks} slide={slide_ticks} crouch_crawl={} wh={} cam_amax={:.1} rebuilds={} final_dist={:.1}m",
        sim.crouch_crawl_ticks,
        sim.wall_hits,
        sim.max_cam_accel,
        planner.air_field_gen(),
        d3(sim.st.pos, goal),
    );
    assert!(reached, "must complete 120 m L-corridor within 14 s (dist left {:.1}m)", d3(sim.st.pos, goal));
    assert!(avg_spd >= 16.0, "pure UniversalParkour avg speed must be >= 16.0 m/s, got {avg_spd:.2} m/s");
    assert!(sprint_pct <= 45.0, "Sprint share too high ({sprint_pct:.1}% > 45%) — parkour chaining underutilized");
    assert_eq!(sim.crouch_crawl_ticks, 0, "Slide decayed into crouch-crawl ({} ticks)", sim.crouch_crawl_ticks);
    assert!(sim.max_cam_accel <= 75.0, "cam_accel_max {:.1} exceeded 75 rad/s²", sim.max_cam_accel);
}

#[test]
fn diag_2_high_drop_landing_cancel_no_stagger() {
    // Repro of `tas_1796227048317` t=0.26..3.26s: drop 16 m from y=23 to y=7 into a corridor.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-5.0, 22.5, -5.0], [5.0, 23.0, 2.0]);
    b.add_static_box([-5.0, 6.5, -2.0], [5.0, 7.0, 40.0]);
    b.add_static_box([-5.5, 7.0, -2.0], [-5.0, 28.0, 40.0]);
    b.add_static_box([5.0, 7.0, -2.0], [5.5, 28.0, 40.0]);
    let geom = b.build();
    let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
    let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    planner.mpc_cfg.allow_operator = false;

    let mut sim = LiveSim::new([0.0, 23.0, 1.5], 0.0);
    sim.st.vel = [0.0, -1.0, 12.0];
    sim.st.grounded = false;
    sim.st.mode = MoveMode::ParkourAir;
    let goal = [0.0, 7.0, 35.0];

    for _ in 0..70 {
        let plan = planner.plan_step_dt(&sim.st, goal, DT, &world);
        let move_dir = planner.air_field().map_or([0.0, 0.0, 1.0], |af| af.descent_dir(sim.st.pos));
        sim.step(&mut planner, plan.action, move_dir, &world);
    }

    println!(
        "[DIAG-2] final_pos={:?} hard_landings={} dist_left={:.1}m",
        sim.st.pos,
        sim.hard_landings,
        d3(sim.st.pos, goal)
    );
    assert_eq!(sim.hard_landings, 0, "16 m drop must be landing-cancelled with 0 hard-landing staggers");
    assert!(sim.st.pos[2] >= 25.0, "must preserve momentum past landing (z={:.1})", sim.st.pos[2]);
}

#[test]
fn diag_3_wedged_under_1_1m_overhang_escapes() {
    // Repro of `tas_1796208246377` 61.1 s stuck_timeout: static=0.20 m wall, ceil=1.10 m overhang.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-4.0, -0.5, -6.0], [30.0, 0.0, 6.0]);
    // Wall 0.20 m to the left (-X) and behind (-Z)
    b.add_static_box([-0.7, 0.0, -6.0], [-0.20, 4.0, 6.0]);
    b.add_static_box([-0.7, 0.0, -1.5], [4.0, 4.0, -0.35]);
    // Low 1.10 m overhang directly over player covering x in [-0.2..1.6], z in [-0.4..1.6]
    b.add_static_box([-0.2, 1.10, -0.4], [1.6, 2.2, 1.6]);
    let geom = b.build();
    let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
    let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    planner.mpc_cfg.allow_operator = false;

    let mut sim = LiveSim::new([0.0, 0.0, 0.0], std::f32::consts::FRAC_PI_2);
    let goal = [24.0, 0.0, 0.0];

    // Note: Warframe crouched capsule is ~0.82 m tall and PhysX allows moving AWAY from a wall
    // at 0.20 m contact (`raycast` clear along `dir`), whereas standing Sprint wedges under 1.10 m!
    let mut slide_actions = 0usize;
    for tick in 0..100 {
        let plan = planner.plan_step_dt(&sim.st, goal, DT, &world);
        let move_dir = planner.air_field().map_or([1.0, 0.0, 0.0], |af| af.descent_dir(sim.st.pos));
        if tick == 0 || tick == 15 {
            println!("[DIAG-3 tick={tick}] pos={:?} act={:?}", sim.st.pos, plan.action);
        }
        // Under a 1.10 m overhang, Slide/GroundRoll crouch height fits (0.82 m), standing Sprint wedges!
        if matches!(plan.action, TasAction::Slide { .. } | TasAction::GroundRoll { .. }) {
            slide_actions += 1;
            let dir = match plan.action {
                TasAction::Slide { dir } | TasAction::GroundRoll { dir } => dir,
                _ => [1.0, 0.0],
            };
            let next = [sim.st.pos[0] + dir[0] * 0.55, sim.st.pos[1], sim.st.pos[2] + dir[1] * 0.55];
            let waist_clear = geom.raycast(
                [sim.st.pos[0], sim.st.pos[1] + 0.55, sim.st.pos[2]],
                [next[0], next[1] + 0.55, next[2]],
            ).is_none();
            let head_clear = geom.raycast(
                [next[0], next[1] + 0.15, next[2]],
                [next[0], next[1] + 0.95, next[2]],
            ).is_none();
            if waist_clear && head_clear {
                sim.st.pos = next;
                sim.st.vel = [dir[0] * 11.0, 0.0, dir[1] * 11.0];
                sim.st.grounded = true;
                continue;
            }
        }
        sim.step(&mut planner, plan.action, move_dir, &world);
    }

    println!("[DIAG-3] final_pos={:?} slide_actions={slide_actions} dist_left={:.1}m", sim.st.pos, d3(sim.st.pos, goal));
    assert!(slide_actions > 0, "planner must emit crouched Slide/Roll under 1.10 m overhang");
    assert!(sim.st.pos[0] >= 10.0, "must escape 1.10 m overhang wedge within 5 s, stuck at {:?}", sim.st.pos);
}

#[test]
fn diag_4_vertical_shaft_climb_reaches_upper_ledge() {
    // Repro of `tas_1796196053472` t=140..145s & `tas_1796227048317` hotspot #1:
    // Lower floor y=0, upper balcony y=6.2 starting at z=2.5, high ceiling at y=12.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-5.0, -0.5, -5.0], [5.0, 0.0, 4.0]);
    // Back wall of shaft under upper balcony
    b.add_static_box([-5.0, 0.0, 2.5], [5.0, 6.2, 3.2]);
    // Upper balcony floor y=6.2 from z=2.5..26.0
    b.add_static_box([-5.0, 5.7, 2.5], [5.0, 6.2, 26.0]);
    // Side walls & high ceiling
    b.add_static_box([-5.5, 0.0, -5.0], [-5.0, 12.0, 26.0]);
    b.add_static_box([5.0, 0.0, -5.0], [5.5, 12.0, 26.0]);
    b.add_static_box([-5.5, 12.0, -5.0], [5.5, 12.5, 26.0]);
    let geom = b.build();
    let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
    let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    planner.mpc_cfg.allow_operator = false;

    let mut sim = LiveSim::new([0.0, 0.0, 0.0], 0.0);
    let goal = [0.0, 6.2, 22.0];

    let mut max_y = 0.0f32;
    for _ in 0..160 {
        if d3(sim.st.pos, goal) <= 3.0 {
            break;
        }
        let plan = planner.plan_step_dt(&sim.st, goal, DT, &world);
        let move_dir = planner.air_field().map_or([0.0, 1.0, 0.0], |af| af.descent_dir(sim.st.pos));
        sim.step(&mut planner, plan.action, move_dir, &world);
        max_y = max_y.max(sim.st.pos[1]);
    }

    println!(
        "[DIAG-4] final_pos={:?} max_y={max_y:.2} dist_left={:.1}m",
        sim.st.pos,
        d3(sim.st.pos, goal)
    );
    assert!(
        sim.st.pos[1] >= 5.8 && sim.st.pos[2] >= 10.0,
        "must climb 6.2 m shaft onto upper ledge without falling back (pos={:?}, max_y={max_y:.2})",
        sim.st.pos
    );
}

#[test]
fn diag_5_escape_over_low_obstacle_without_roll_loop() {
    // Repro of `tas_1796215682261` 49.02s: 0.85 m high barrier across corridor blocks GroundRoll,
    // clear space above for LowBulletJump vault.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-3.0, -0.5, -4.0], [3.0, 0.0, 30.0]);
    b.add_static_box([-3.5, 0.0, -4.0], [-3.0, 5.0, 30.0]);
    b.add_static_box([3.0, 0.0, -4.0], [3.5, 5.0, 30.0]);
    // Full-width 0.85 m high obstacle at z = 1.1..1.7 (waist high, blocks ground roll!)
    b.add_static_box([-3.0, 0.0, 1.1], [3.0, 0.85, 1.7]);
    let geom = b.build();
    let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
    let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    planner.mpc_cfg.allow_operator = false;

    let mut sim = LiveSim::new([0.0, 0.0, 0.3], 0.0);
    let goal = [0.0, 0.0, 25.0];

    for _ in 0..80 {
        if d3(sim.st.pos, goal) <= 3.0 {
            break;
        }
        let plan = planner.plan_step_dt(&sim.st, goal, DT, &world);
        let move_dir = planner.air_field().map_or([0.0, 0.0, 1.0], |af| af.descent_dir(sim.st.pos));
        sim.step(&mut planner, plan.action, move_dir, &world);
    }

    println!("[DIAG-5] final_pos={:?} dist_left={:.1}m", sim.st.pos, d3(sim.st.pos, goal));
    assert!(sim.st.pos[2] >= 12.0, "must vault 0.85 m obstacle cleanly (stuck at {:?})", sim.st.pos);
}

#[test]
fn diag_6_interact_approach_no_overshoot_pingpong() {
    // Repro of `tas_1796227048317` 28.5..38.5s: approaching a downed CaptureTarget [X] at high speed.
    // When entering interact_radius (<= 2.6 m), InteractGate releases WASD; if speed is still 18 m/s,
    // player coasts 10 m past the target and ping-pongs for 9+ seconds!
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-15.0, -0.5, -15.0], [15.0, 0.0, 45.0]);
    let geom = b.build();
    let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
    let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    planner.mpc_cfg.allow_operator = false;
    let target = [0.0, 0.0, 20.0];
    planner.mpc_cfg.interact_stop = Some(target);

    let mut sim = LiveSim::new([0.0, 0.0, 0.0], 0.0);
    sim.st.vel = [0.0, 0.0, 18.0]; // arriving hot!

    let mut settled_at_tick: Option<usize> = None;
    let mut max_overshoot_z = 0.0f32;
    for tick in 0..80 {
        let dist = d3(sim.st.pos, target);
        max_overshoot_z = max_overshoot_z.max(sim.st.pos[2] - target[2]);
        if dist <= 2.2 && sim.st.grounded && sim.st.speed_xz() <= 5.0 {
            settled_at_tick = Some(tick);
            break;
        }
        let plan = planner.plan_step_dt(&sim.st, target, DT, &world);
        let move_dir = planner.air_field().map_or([0.0, 0.0, 1.0], |af| af.descent_dir(sim.st.pos));
        sim.step(&mut planner, plan.action, move_dir, &world);
    }

    println!(
        "[DIAG-6] settled_at={settled_at_tick:?} max_overshoot={max_overshoot_z:.2}m final_pos={:?} spd={:.1}",
        sim.st.pos,
        sim.st.speed_xz()
    );
    assert!(
        settled_at_tick.is_some_and(|t| t <= 55),
        "must arrive and settle at [X] within 2.75 s without overshoot ping-pong (settled={settled_at_tick:?}, max_overshoot={max_overshoot_z:.2}m)"
    );
    assert!(
        max_overshoot_z <= 3.0,
        "overshot [X] target by {max_overshoot_z:.2} m (> 3.0 m)"
    );
}

#[test]
fn diag_7_landing_cancel_near_wall_does_not_eat_stagger() {
    // Repro of `tas_1796227048317` 2.51s: falling at vy = -15 m/s with a wall 3.5 m ahead.
    // Previously `LandingCancel` slid into the wall (`wall_hits=1`, +12 penalty) so MPC chose `Sprint`
    // and ate a 1.15 s heavy-landing stagger (`spd=0.0` for 0.8 s)!
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-6.0, -0.5, -6.0], [20.0, 0.0, 10.0]);
    // Wall 3.5 m ahead in +Z; open corridor goes right (+X)!
    b.add_static_box([-6.0, 0.0, 3.5], [20.0, 12.0, 4.2]);
    let geom = b.build();
    let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
    let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    planner.mpc_cfg.allow_operator = false;

    let mut sim = LiveSim::new([0.0, 2.5, 0.0], 0.0);
    sim.st.grounded = false;
    sim.st.mode = MoveMode::ParkourAir;
    sim.st.vel = [0.0, -14.0, 12.0];
    let goal = [16.0, 0.0, 0.0];

    for _ in 0..30 {
        let plan = planner.plan_step_dt(&sim.st, goal, DT, &world);
        let move_dir = planner.air_field().map_or([1.0, 0.0, 0.0], |af| af.descent_dir(sim.st.pos));
        sim.step(&mut planner, plan.action, move_dir, &world);
    }

    println!(
        "[DIAG-7] hard_landings={} final_pos={:?} spd={:.1}",
        sim.hard_landings,
        sim.st.pos,
        sim.st.speed_xz()
    );
    assert_eq!(sim.hard_landings, 0, "must cancel heavy landing even near a wall");
    assert!(sim.st.pos[0] >= 8.0, "must turn right and keep moving without stagger (x={:.1})", sim.st.pos[0]);
}

#[test]
fn diag_8_pre_align_gate_never_fires_bullet_jump_35deg_into_wall() {
    // Repro of `tas_arbiter.rs:872` firing BJ at 0.62 rad (35.5 deg) off target after 160 ms timeout!
    // Start with camera facing 90 deg left (-X), request BulletJump straight ahead (+Z) down a narrow hallway.
    let mut arbiter = TasInputArbiter::new();
    let mut cam_yaw = -std::f32::consts::FRAC_PI_2; // facing -X
    let mut cam_pitch = 0.0f32;
    let target_yaw = 0.0f32; // +Z
    let target_pitch = 0.12f32;
    let px_per_rad = 420.0f32;
    let action = TasAction::BulletJump { yaw: target_yaw, pitch: target_pitch };
    let mut launch_err_rad: Option<f32> = None;
    let mut crouch_hold_ms = 0u64;

    for i in 0..125u64 {
        let now_ms = i * 4;
        let mat = matrix_from_yaw_pitch(cam_yaw, cam_pitch);
        let inp = ArbiterTickInput {
            now_ms,
            matrix_seq: i / 2 + 1,
            camera_matrix: mat,
            player_pos: [0.0, 0.0, 0.0],
            grounded: true,
            in_operator: false,
            hp: 100.0,
            action: Some(action),
            move_dir: [0.0, 0.0, 1.0],
            next_impulse_in_ms: 0.0,
            combat: CombatDirective::default(),
            interact_gate: InteractGate::None,
        };
        let frame = arbiter.step(&inp);
        cam_yaw += frame.mouse_dx as f32 / px_per_rad;
        cam_pitch = (cam_pitch - frame.mouse_dy as f32 / px_per_rad).clamp(-1.45, 1.45);
        let ctrl = frame.is_down(wf_autopilot::tas_arbiter::SCAN_CTRL);
        let space = frame.is_down(wf_autopilot::tas_arbiter::SCAN_SPACE);
        if ctrl && !space {
            crouch_hold_ms += 4;
        }
        if ctrl && space {
            launch_err_rad = Some((cam_yaw - target_yaw).hypot(cam_pitch - target_pitch));
            break;
        }
    }

    println!(
        "[DIAG-8] launch_err_deg={:?} crouch_hold_ms={crouch_hold_ms}",
        launch_err_rad.map(|r| r.to_degrees())
    );
    let err = launch_err_rad.expect("BulletJump must eventually fire after aligning");
    assert!(
        err <= 0.24,
        "BulletJump fired {:.1} deg off target (> 13.7 deg) — slams straight into doorway jambs!",
        err.to_degrees()
    );
    assert!(
        crouch_hold_ms <= 60,
        "PreAlignGate crouched for {crouch_hold_ms} ms (> 60 ms), killing Sprint momentum before launch!"
    );
}

#[test]
fn diag_9_ascending_and_descending_stairs_no_capsule_hit() {
    // Repro of `tas_1796227048317` `88..92s` Orokin staircase (`rej=capsule_hit` storm):
    // 14 ascending steps (+0.30 m high, 0.70 m deep each -> +4.2 m climb over 9.8 m), flat top,
    // then 14 descending steps back to y=0.
    let mut b = LandscapeGeometryBuilder::new();
    b.add_static_box([-4.0, -0.5, -4.0], [4.0, 0.0, 2.0]);
    for k in 0..14 {
        let z0 = 2.0 + k as f32 * 0.70;
        let y_top = (k + 1) as f32 * 0.30;
        b.add_static_box([-4.0, -0.5, z0], [4.0, y_top, z0 + 0.72]);
    }
    let top_z = 2.0 + 14.0 * 0.70;
    let top_y = 14.0 * 0.30;
    b.add_static_box([-4.0, -0.5, top_z], [4.0, top_y, top_z + 6.0]);
    for k in 0..14 {
        let z0 = top_z + 6.0 + k as f32 * 0.70;
        let y_top = top_y - (k + 1) as f32 * 0.30;
        b.add_static_box([-4.0, -0.5, z0], [4.0, y_top.max(0.0), z0 + 0.72]);
    }
    let end_z = top_z + 6.0 + 14.0 * 0.70;
    b.add_static_box([-4.0, -0.5, end_z], [4.0, 0.0, end_z + 10.0]);
    // Low 2.5 m ceiling over the stairs so player must walk/roll/slide up stairs, not fly over.
    b.add_static_box([-4.0, top_y + 2.6, -4.0], [4.0, top_y + 3.2, end_z + 10.0]);

    let geom = b.build();
    let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
    let phys = TasPhysics::default();

    // Direct step_action test: sprinting up the ascending staircase must NOT report hit_wall!
    let mut st = AgentState::new_grounded([0.0, 0.0, 1.5]);
    st.vel = [0.0, 0.0, 10.0];
    let mut stair_wall_hits = 0usize;
    for _ in 0..25 {
        let res = phys.step_action(
            &st,
            TasAction::Sprint { dir: [0.0, 1.0] },
            0.05,
            0.36,
            MovementProfile::UniversalParkour,
            &world,
            false,
        );
        if res.hit_wall {
            stair_wall_hits += 1;
        }
        st = res.state;
        if st.pos[2] >= top_z + 1.0 {
            break;
        }
    }
    println!(
        "[DIAG-9] stairs climbed pos=[{:.2},{:.2},{:.2}] wall_hits={stair_wall_hits} grd={}",
        st.pos[0], st.pos[1], st.pos[2], st.grounded
    );
    assert_eq!(stair_wall_hits, 0, "sprinting up normal 0.30m/0.70m stairs must have 0 wall hits!");
    assert!(st.pos[1] >= top_y - 0.35, "must climb stairs to top_y={top_y:.2}, got {:.2}", st.pos[1]);
}

#[test]
fn diag_10_portal_doorway_passthrough_never_orbits_threshold() {
    // Repro of `tas_1796234978720` `t=39.4..64.6s` (-25.1s):
    // Intermediate HUD portal waypoint sits ON the doorway threshold (`z = 12.0`), while the
    // final extraction pad is 340 m ahead (`z = 350.0`). Warframe only advances the portal
    // marker once the player crosses `z >= 14.5` into the next room!
    let mut b = LandscapeGeometryBuilder::new();
    // Floor across both rooms through the doorway.
    b.add_static_box([-5.0, -0.5, -2.0], [5.0, 0.0, 30.0]);
    // Dividing wall at z = 12.0 with a 3.0 m wide doorway centered at x = 0.
    b.add_static_box([-5.0, 0.0, 11.7], [-1.5, 5.0, 12.3]);
    b.add_static_box([1.5, 0.0, 11.7], [5.0, 5.0, 12.3]);
    b.add_static_box([-1.5, 2.8, 11.7], [1.5, 5.0, 12.3]);
    let geom = b.build();
    let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };

    let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    planner.mpc_cfg.allow_operator = false;
    let mut passthrough = wf_autopilot::PortalPassthrough::new();
    let mut sim = LiveSim::new([0.0, 0.0, 2.0], 0.0);

    let portal_wp = [0.0, 1.0, 12.0];
    let final_goal = [0.0, 0.0, 350.0];
    let mut crossed_at: Option<usize> = None;

    for tick in 0..80 {
        let eff_wp = passthrough.project(sim.st.pos, portal_wp, final_goal, DT, Some(&geom));
        let plan = planner.plan_step_hud_dt(&sim.st, Some(eff_wp), DT, &world);
        let move_dir = planner.air_field().map_or([0.0, 0.0, 1.0], |af| af.descent_dir(sim.st.pos));
        sim.step(&mut planner, plan.action, move_dir, &world);
        if sim.st.pos[2] >= 14.5 {
            crossed_at = Some(tick);
            break;
        }
    }

    println!(
        "[DIAG-10] crossed_at={crossed_at:?} final_pos={:?} spd={:.1}",
        sim.st.pos,
        sim.st.speed_xz()
    );
    assert!(
        crossed_at.is_some_and(|t| t <= 40),
        "must blaze straight through doorway portal (z >= 14.5) in <= 2.0 s without orbiting z=12.0! pos={:?}",
        sim.st.pos
    );
}

#[test]
fn diag_11_multi_level_room_uses_climbable_tiers_not_impossible_12m_jump() {
    // Repro of `tas_1796236142271` `sec_-2_-3` (-88.6 s):
    // Lower floor at y = 0, upper exit balcony at y = +11.2 (z = 16..26), with a real intermediate
    // tier platform at y = +5.2 (x = 4..10, z = 10..18). Previously `max_parkour_up_m = 18.0`
    // planned a single impossible `+11.2 m` vertical jump straight up from y = 0 -> +11.2!
    let mut b = LandscapeGeometryBuilder::new();
    // Lower room floor y = 0.
    b.add_static_box([-10.0, -0.5, -4.0], [12.0, 0.0, 20.0]);
    // Intermediate tier platform at y = +5.2 on the right (+X).
    b.add_static_box([3.0, 4.7, 8.0], [10.0, 5.2, 18.0]);
    // Upper exit balcony at y = +11.2 (unreachable in a single Warframe jump from y = 0,
    // reachable in 2 clean hops: 0 -> 5.2 -> 11.2!).
    b.add_static_box([-8.0, 10.7, 16.0], [10.0, 11.2, 28.0]);
    let geom = b.build();
    let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };

    let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    planner.mpc_cfg.allow_operator = false;

    let st = AgentState::new_grounded([0.0, 0.0, 4.0]);
    let goal = [0.0, 11.2, 24.0];
    let _ = planner.plan_step_dt(&st, goal, DT, &world);
    let path = planner.last_local_3d_path().expect("local 3d path must exist");
    let max_single_dy = path
        .pts
        .windows(2)
        .map(|w| w[1][1] - w[0][1])
        .fold(0.0f32, f32::max);
    println!(
        "[DIAG-11] reached={} pts={} max_single_dy={:.2}m pts={:?}",
        path.reached_goal,
        path.pts.len(),
        max_single_dy,
        path.pts
    );
    assert!(path.reached_goal, "must reach upper balcony via intermediate tier!");
    assert!(
        max_single_dy <= 7.8,
        "UniversalParkour route must NEVER plan an impossible {:.1} m single open-air jump!",
        max_single_dy
    );
}

#[test]
fn diag_12_airborne_over_shaft_top_lands_on_upper_deck_never_drops_15m() {
    // Repro of `tas_1796240106390` `R3-TOP v=242` (100+ s bouncing at top of wind-tunnel shaft):
    // Player is airborne at `[0, 9.5, 0]` above a 6 m wide vertical shaft whose floor is 17 m
    // below (`y = -7.5`). The upper exit balcony starts 4.5 m away (`z = 4.5..20, y = 10.5`).
    // Previously `plan_local_3d` only probed 1.5 m from airborne start, so it dropped `-17 m`
    // back to the shaft floor instead of leaping onto the upper balcony!
    let mut b = LandscapeGeometryBuilder::new();
    // Shaft bottom floor at y = -7.5.
    b.add_static_box([-4.0, -8.0, -4.0], [4.0, -7.5, 4.0]);
    // Upper exit deck starting at z = 4.5, y = 10.5.
    b.add_static_box([-5.0, 10.0, 4.5], [5.0, 10.5, 22.0]);
    let geom = b.build();

    let cfg = wf_spatial::local_3d::Local3DConfig::default();
    let start = [0.0, 9.5, 0.0];
    let goal = [0.0, 10.5, 18.0];
    let path = wf_spatial::local_3d::plan_local_3d(&geom, start, goal, &[], &[], &cfg)
        .expect("must find upper-deck landing path from airborne shaft top");
    let min_y = path.pts.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
    println!(
        "[DIAG-12] reached={} min_y={:.2} pts={:?}",
        path.reached_goal, min_y, path.pts
    );
    assert!(path.reached_goal, "must reach upper exit cleanly from airborne shaft top");
    assert!(
        min_y >= 5.0,
        "must NEVER drop back down to shaft bottom (min_y={:.2}) when already at upper deck!",
        min_y
    );
}

#[test]
fn diag_13_portal_passthrough_never_flips_180_after_crossing() {
    // Repro of `tas_1796241217045` `44.7..73.8s` (-29.1 s):
    // Player approaches portal `wp = [0, 0, 12]` from `z = 6` (+Z) and crosses 3.5 m PAST it
    // (`z = 15.5`) while Warframe hasn't updated the portal marker yet. Previously `approach_dir`
    // overwrote to `-Z`, yanking the player BACK through the doorway in a 29 s ping-pong loop!
    let mut pt = wf_autopilot::PortalPassthrough::new();
    let wp = [0.0, 0.0, 12.0];
    let final_goal = [0.0, 0.0, 300.0];
    let before = pt.project([0.0, 0.0, 6.0], wp, final_goal, DT, None);
    let at_door = pt.project([0.0, 0.0, 11.5], wp, final_goal, DT, None);
    let after_cross = pt.project([0.0, 0.0, 15.5], wp, final_goal, DT, None);
    let deep_past = pt.project([0.0, 0.0, 18.0], wp, final_goal, DT, None);
    println!(
        "[DIAG-13] before={before:?} at_door={at_door:?} after_cross={after_cross:?} deep_past={deep_past:?}"
    );
    assert!(before[2] > 15.0, "must project forward past doorway on approach");
    assert!(at_door[2] > 15.0, "must stay projected forward at doorway threshold");
    assert!(
        after_cross[2] > 15.0 && deep_past[2] > 15.0,
        "must NEVER flip 180 deg backwards after crossing 3.5..6.0 m past doorway! got {after_cross:?}, {deep_past:?}"
    );
}







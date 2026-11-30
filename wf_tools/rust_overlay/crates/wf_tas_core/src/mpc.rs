//! Layer 2: Receding-Horizon Beam Search Kinodynamic MPC (`< 2 ms` budget, Tube-MPC lag margin).

use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::air_field::AirField;
use crate::physics::{norm2, norm3, TasPhysics, TasWorldRef};
use crate::state::{AgentState, MoveMode, MovementProfile, TasAction};

/// Hyperparameters for the receding-horizon beam-search MPC.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TasMpcConfig {
    /// Search depth (number of sequential motion primitives; default `3`).
    pub depth: usize,
    /// Duration per MPC step in seconds (`depth * step_dt` = `1.5..2.5 s` horizon).
    pub step_dt: f32,
    /// Beam width `K` retained after each depth (`16..20`).
    pub beam_width: usize,
    /// Transport / actuation lag compensated before branching (`~28 ms`).
    pub tau_lag_s: f32,
    /// Soft clearance comfort threshold (m).
    pub r_comfort: f32,
    pub w_clear: f32,
    pub w_energy: f32,
    pub w_switch: f32,
    pub hysteresis_bonus: f32,
}

impl Default for TasMpcConfig {
    fn default() -> Self {
        Self {
            depth: 3,
            step_dt: 0.55,
            beam_width: 16,
            tau_lag_s: 0.028,
            r_comfort: 0.95,
            w_clear: 0.85,
            w_energy: 0.012,
            w_switch: 0.14,
            hysteresis_bonus: 0.08,
        }
    }
}

/// Output of one MPC planning tick.
#[derive(Clone, Debug)]
pub struct TasMpcPlan {
    pub action: TasAction,
    pub trajectory: Vec<[f32; 3]>,
    pub compute_us: u64,
    pub eval_branches: usize,
    pub min_clearance: f32,
    pub mode: MoveMode,
    pub best_cost: f32,
}

#[derive(Clone)]
struct BeamNode {
    state: AgentState,
    first_action: TasAction,
    t_elapsed: f32,
    clear_pen: f32,
    energy_sum: f32,
    switch_pen: f32,
    wall_hits: u32,
    min_clearance: f32,
    score: f32,
    actions: [TasAction; 4],
    depth: usize,
}

/// Runs receding-horizon Beam Search Kinodynamic MPC from `state` using `air_field` and `world`.
pub fn plan_mpc(
    state: &AgentState,
    profile: MovementProfile,
    physics: &TasPhysics,
    air_field: &AirField,
    world: &TasWorldRef<'_>,
    prev_action: Option<TasAction>,
    cfg: &TasMpcConfig,
) -> TasMpcPlan {
    let t0 = Instant::now();
    let depth = cfg.depth.clamp(1, 4);
    let base_cap = profile.capsule(state.grounded);
    // Tube-MPC safety radius inflation scaled by velocity * transport lag.
    let r_eff = base_cap.radius + (state.speed_3d() * cfg.tau_lag_s).clamp(0.05, 0.35);

    // 1. Forward-propagate state by transport lag `tau_lag_s`.
    let root_state = physics.propagate_lag(state, cfg.tau_lag_s, r_eff, world);
    let prev_kind = prev_action.map(TasAction::kind_id);

    let mut beam: Vec<BeamNode> = Vec::with_capacity(cfg.beam_width * 2);
    let mut next_beam: Vec<BeamNode> = Vec::with_capacity(cfg.beam_width * 8);
    let mut cands: Vec<TasAction> = Vec::with_capacity(16);
    let mut eval_branches = 0usize;

    // Depth 0 expansion from lag-compensated root.
    generate_candidates(&root_state, profile, air_field, world, true, &mut cands);
    for &act in &cands {
        eval_branches += 1;
        let res = physics.step_action(&root_state, act, cfg.step_dt, r_eff, profile, world, false);
        let clear_pen = (cfg.r_comfort - res.min_clearance).max(0.0) * cfg.step_dt;
        let switch_pen = if res.state.mode != root_state.mode { 1.0 } else { 0.0 };
        let hyst = if prev_kind == Some(act.kind_id()) { cfg.hysteresis_bonus } else { 0.0 };
        let wall_hits = u32::from(res.hit_wall);
        let score = cfg.step_dt
            + air_field.cost_to_go(res.state.pos)
            + cfg.w_clear * clear_pen
            + cfg.w_energy * res.energy_used
            + cfg.w_switch * switch_pen
            + (wall_hits as f32) * 12.0
            - hyst;
        let mut actions = [act; 4];
        actions[0] = act;
        beam.push(BeamNode {
            state: res.state,
            first_action: act,
            t_elapsed: cfg.step_dt,
            clear_pen,
            energy_sum: res.energy_used,
            switch_pen,
            wall_hits,
            min_clearance: res.min_clearance,
            score,
            actions,
            depth: 1,
        });
    }
    trim_beam(&mut beam, cfg.beam_width);

    // Depths 1..depth.
    for d in 1..depth {
        next_beam.clear();
        for node in &beam {
            // Do not waste budget expanding dead wall-hit branches if clean branches exist.
            if node.wall_hits > 0 && beam[0].wall_hits == 0 {
                continue;
            }
            cands.clear();
            generate_candidates(&node.state, profile, air_field, world, false, &mut cands);
            for &act in &cands {
                eval_branches += 1;
                let res = physics.step_action(&node.state, act, cfg.step_dt, r_eff, profile, world, false);
                let t_elapsed = node.t_elapsed + cfg.step_dt;
                let clear_pen = node.clear_pen + (cfg.r_comfort - res.min_clearance).max(0.0) * cfg.step_dt;
                let energy_sum = node.energy_sum + res.energy_used;
                let switch_pen = node.switch_pen + if res.state.mode != node.state.mode { 1.0 } else { 0.0 };
                let wall_hits = node.wall_hits + u32::from(res.hit_wall);
                let hyst = if prev_kind == Some(node.first_action.kind_id()) {
                    cfg.hysteresis_bonus
                } else {
                    0.0
                };
                let score = t_elapsed
                    + air_field.cost_to_go(res.state.pos)
                    + cfg.w_clear * clear_pen
                    + cfg.w_energy * energy_sum
                    + cfg.w_switch * switch_pen
                    + (wall_hits as f32) * 12.0
                    - hyst;
                let mut actions = node.actions;
                actions[d] = act;
                next_beam.push(BeamNode {
                    state: res.state,
                    first_action: node.first_action,
                    t_elapsed,
                    clear_pen,
                    energy_sum,
                    switch_pen,
                    wall_hits,
                    min_clearance: node.min_clearance.min(res.min_clearance),
                    score,
                    actions,
                    depth: d + 1,
                });
            }
        }
        if next_beam.is_empty() {
            break;
        }
        trim_beam(&mut next_beam, cfg.beam_width);
        std::mem::swap(&mut beam, &mut next_beam);
    }

    let best = beam.into_iter().next().unwrap_or_else(|| {
        let dir = air_field.descent_dir(root_state.pos);
        let fallback = TasAction::Sprint { dir: norm2([dir[0], dir[2]]) };
        BeamNode {
            state: root_state,
            first_action: fallback,
            t_elapsed: cfg.step_dt,
            clear_pen: 0.0,
            energy_sum: 0.0,
            switch_pen: 0.0,
            wall_hits: 0,
            min_clearance: TasPhysics::sample_clearance(root_state.pos, world),
            score: air_field.cost_to_go(root_state.pos),
            actions: [fallback; 4],
            depth: 1,
        }
    });

    // Reconstruct full 3D trajectory points for the winning sequence (for HUD & wf-replay).
    let mut traj = Vec::with_capacity(best.depth * 12 + 1);
    let mut cur = root_state;
    traj.push(cur.pos);
    for i in 0..best.depth {
        let res = physics.step_action(&cur, best.actions[i], cfg.step_dt, r_eff, profile, world, true);
        if res.points.len() > 1 {
            traj.extend_from_slice(&res.points[1..]);
        }
        cur = res.state;
    }

    TasMpcPlan {
        action: best.first_action,
        trajectory: traj,
        compute_us: t0.elapsed().as_micros() as u64,
        eval_branches,
        min_clearance: best.min_clearance,
        mode: best.state.mode,
        best_cost: best.score,
    }
}

fn trim_beam(nodes: &mut Vec<BeamNode>, k: usize) {
    if nodes.len() > k {
        nodes.select_nth_unstable_by(k, |a, b| a.score.total_cmp(&b.score));
        nodes.truncate(k);
    }
    nodes.sort_unstable_by(|a, b| a.score.total_cmp(&b.score));
}

fn generate_candidates(
    st: &AgentState,
    profile: MovementProfile,
    air_field: &AirField,
    world: &TasWorldRef<'_>,
    is_root: bool,
    out: &mut Vec<TasAction>,
) {
    let desc = air_field.descent_dir(st.pos);
    let dir_xz = norm2([desc[0], desc[2]]);
    let yaw = dir_xz[0].atan2(dir_xz[1]);
    let pitch = desc[1].clamp(-0.95, 0.95).asin();

    if matches!(profile, MovementProfile::Flight3D | MovementProfile::TitaniaFlight | MovementProfile::WukongCloud) {
        out.push(TasAction::FlightThrust3D { dir: desc, boost: true });
        out.push(TasAction::FlightThrust3D { dir: desc, boost: false });
        for &dy in &[-0.45f32, 0.45] {
            let y2 = yaw + dy;
            out.push(TasAction::FlightThrust3D {
                dir: norm3([y2.sin() * pitch.cos(), pitch.sin(), y2.cos() * pitch.cos()]),
                boost: true,
            });
        }
        if is_root {
            out.push(TasAction::FlightThrust3D {
                dir: norm3([dir_xz[0], (desc[1] + 0.5).clamp(-0.9, 0.95), dir_xz[1]]),
                boost: true,
            });
        }
        return;
    }

    if st.grounded {
        // Bullet Jump fan: flat-fast, mid-arc, and high-arc (clears PopUpBarriers & upper windows).
        let base_p = pitch.clamp(0.14, 0.85);
        out.push(TasAction::BulletJump { yaw, pitch: base_p.max(0.20) });
        out.push(TasAction::BulletJump { yaw, pitch: (base_p + 0.34).min(0.95) });
        if is_root {
            out.push(TasAction::BulletJump { yaw: yaw + 0.38, pitch: 0.24 });
            out.push(TasAction::BulletJump { yaw: yaw - 0.38, pitch: 0.24 });
            out.push(TasAction::BulletJump { yaw, pitch: 0.78 });
            out.push(TasAction::GroundRoll { dir: dir_xz });
            out.push(TasAction::Slide { dir: dir_xz });
            out.push(TasAction::Sprint { dir: dir_xz });
            // Side-step Sprint options when immediately facing a pillar or corner.
            for &dy in &[-0.75f32, 0.75] {
                let y2 = yaw + dy;
                out.push(TasAction::Sprint { dir: [y2.sin(), y2.cos()] });
            }
        } else {
            out.push(TasAction::GroundRoll { dir: dir_xz });
            out.push(TasAction::Sprint { dir: dir_xz });
        }
    } else {
        // Airborne parkour chaining.
        if st.air_roll_ok {
            out.push(TasAction::GlideRoll { yaw });
            if is_root {
                out.push(TasAction::AirRoll { yaw });
            }
        }
        if st.air_jumps > 0 {
            out.push(TasAction::DoubleJump { dir: dir_xz });
            if is_root {
                out.push(TasAction::BrakeDoubleJump);
            }
        }
        out.push(TasAction::AimGlide { dir: dir_xz });
        if is_root {
            for &dy in &[-0.50f32, 0.50] {
                let y2 = yaw + dy;
                out.push(TasAction::AimGlide { dir: [y2.sin(), y2.cos()] });
            }
        }
        if desc[1] < -0.35 {
            out.push(TasAction::MeleeSlam { dir: dir_xz });
        }
        if st.wall_hop_cd_s <= 0.0 && (is_root || TasPhysics::sample_clearance(st.pos, world) < 1.35) {
            if let Some(normal) = TasPhysics::find_wall_hop_normal(st.pos, world.geom, 1.25) {
                out.push(TasAction::WallHop { normal, exit_yaw: yaw });
            }
        }
    }

    if profile == MovementProfile::OperatorParkour && st.sling_energy >= 25.0 {
        out.push(TasAction::VoidSling { yaw, pitch: pitch.clamp(-0.6, 0.85), charge_s: 0.15 });
    }
}

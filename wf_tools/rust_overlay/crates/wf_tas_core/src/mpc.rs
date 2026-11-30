//! Layer 2: Receding-Horizon Beam Search Kinodynamic MPC (`< 2 ms` budget, Tube-MPC lag margin).

use std::time::Instant;

use serde::{Deserialize, Serialize};
use wf_nav::d3;

use crate::abilities::{find_wormhole_target, AbilityBuildParams};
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
    /// Optional non-extraction `[X]` interact stop (e.g. downed Capture target or console).
    /// When within `4.5 m`, Operator auto-switches back to Warframe.
    pub interact_stop: Option<[f32; 3]>,
}

impl Default for TasMpcConfig {
    fn default() -> Self {
        Self {
            depth: 3,
            step_dt: 0.55,
            beam_width: 12,
            tau_lag_s: 0.028,
            r_comfort: 0.95,
            w_clear: 0.85,
            w_energy: 0.012,
            w_switch: 0.14,
            hysteresis_bonus: 0.08,
            interact_stop: None,
        }
    }
}

/// Coarse locomotion family so `w_switch` penalizes Warframe <-> Operator <-> Flight3D
/// transitions rather than normal `ParkourGround <-> ParkourAir` chaining.
#[inline]
fn mode_family(m: MoveMode) -> u8 {
    match m {
        MoveMode::ParkourGround | MoveMode::ParkourAir | MoveMode::WallLatch | MoveMode::SpeedSprint => 0,
        MoveMode::OperatorSling => 1,
        MoveMode::Flight3D => 2,
    }
}

#[inline]
fn allows_operator(profile: MovementProfile) -> bool {
    matches!(
        profile,
        MovementProfile::OperatorParkour
            | MovementProfile::WukongCloud
            | MovementProfile::VoltSpeed
            | MovementProfile::GaussRush
            | MovementProfile::NovaPortal
    )
}

#[inline]
fn action_dt(act: TasAction, cfg: &TasMpcConfig) -> f32 {
    match act {
        TasAction::TransferenceToggle => 0.20,
        TasAction::AbilityCast(_) => 0.15,
        TasAction::WormholeCast { .. } => 0.25,
        _ => cfg.step_dt,
    }
}

#[inline]
fn terminal_buff_credit(
    profile: MovementProfile,
    mode: MoveMode,
    buff_remaining_s: f32,
    v_end: f32,
    ab: &AbilityBuildParams,
) -> f32 {
    if profile == MovementProfile::VoltSpeed && buff_remaining_s > 1.0 {
        let mult = ab.speed_multiplier.clamp(1.0, 2.5);
        v_end.min(buff_remaining_s) * (1.0 - 1.0 / mult) * 0.5
    } else if profile == MovementProfile::GaussRush && mode == MoveMode::SpeedSprint && buff_remaining_s > 0.2 {
        let mult = (ab.gauss_rush_speed / 14.0).clamp(1.0, 2.5);
        v_end.min(buff_remaining_s) * (1.0 - 1.0 / mult) * 0.65
    } else {
        0.0
    }
}

#[inline]
fn interact_penalty(profile: MovementProfile, mode: MoveMode, pos: [f32; 3], cfg: &TasMpcConfig) -> f32 {
    let blocked_mode = mode == MoveMode::OperatorSling
        || (profile == MovementProfile::TitaniaFlight && mode == MoveMode::Flight3D);
    if blocked_mode && cfg.interact_stop.is_some_and(|stop| d3(pos, stop) <= 4.5) {
        4.0
    } else {
        0.0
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
    let base_cap = profile.capsule_for(state.grounded, state.mode, physics.abilities.titania_capsule_radius);
    // Tube-MPC safety radius inflation: always >= base_cap.radius (never clips real geometry),
    // and smoothly narrows toward base_cap.radius in tight doorways so escape branches stay open.
    let raw_r_eff = base_cap.radius + (state.speed_3d() * cfg.tau_lag_s * 0.5).clamp(0.03, 0.16);
    let local_clr = TasPhysics::sample_clearance(state.pos, world);
    let r_eff = raw_r_eff.min((local_clr - 0.02).max(base_cap.radius)).max(base_cap.radius);

    // 1. Forward-propagate state by transport lag `tau_lag_s`.
    let root_state = physics.propagate_lag(state, cfg.tau_lag_s, r_eff, world);
    let prev_kind = prev_action.map(TasAction::kind_id);

    let mut beam: Vec<BeamNode> = Vec::with_capacity(cfg.beam_width * 2);
    let mut next_beam: Vec<BeamNode> = Vec::with_capacity(cfg.beam_width * 8);
    let mut cands: Vec<TasAction> = Vec::with_capacity(20);
    let mut eval_branches = 0usize;

    // Depth 0 expansion from lag-compensated root. If inflated Tube-MPC radius rejects every
    // candidate (agent is already within margin of a wall/doorframe), retry with exact capsule radius
    // (never smaller than real capsule, or MPC would plan clips); if still blocked, use 8-ray escape.
    let mut active_r_eff = r_eff;
    for attempt in 0..2 {
        beam.clear();
        cands.clear();
        generate_candidates(
            &root_state,
            profile,
            &physics.abilities,
            air_field,
            world,
            cfg,
            active_r_eff,
            true,
            &mut cands,
        );
        for &act in &cands {
            eval_branches += 1;
            let act_dt = action_dt(act, cfg);
            let res = physics.step_action(&root_state, act, act_dt, active_r_eff, profile, world, false);
            let eff_comfort = if res.state.grounded { cfg.r_comfort.min(0.55) } else { cfg.r_comfort };
            let clear_pen = (eff_comfort - res.min_clearance).max(0.0) * act_dt;
            let switch_pen = if mode_family(res.state.mode) != mode_family(root_state.mode) { 1.0 } else { 0.0 };
            let interact_pen = interact_penalty(profile, res.state.mode, res.state.pos, cfg);
            let hyst = if prev_kind == Some(act.kind_id()) { cfg.hysteresis_bonus } else { 0.0 };
            let wall_hits = u32::from(res.hit_wall);
            let v_end = air_field.cost_to_go(res.state.pos);
            let buff_credit = terminal_buff_credit(profile, res.state.mode, res.state.buff_remaining_s, v_end, &physics.abilities);
            let score = act_dt
                + v_end
                + cfg.w_clear * clear_pen
                + cfg.w_energy * res.energy_used
                + cfg.w_switch * switch_pen
                + interact_pen
                + (wall_hits as f32) * 12.0
                - buff_credit
                - hyst;
            let mut actions = [act; 4];
            actions[0] = act;
            beam.push(BeamNode {
                state: res.state,
                first_action: act,
                t_elapsed: act_dt,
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
        // Keep clean setup actions (AbilityCast / TransferenceToggle) alive past depth 0
        // so depth 1..depth evaluates their multi-step speed/flight payoff.
        let preserved: Vec<BeamNode> = beam
            .iter()
            .filter(|n| {
                n.wall_hits == 0
                    && matches!(
                        n.first_action,
                        TasAction::AbilityCast(_) | TasAction::TransferenceToggle | TasAction::WormholeCast { .. }
                    )
            })
            .cloned()
            .collect();
        trim_beam(&mut beam, cfg.beam_width);
        for p in preserved {
            if !beam.iter().any(|n| n.first_action.kind_id() == p.first_action.kind_id()) {
                beam.push(p);
            }
        }
        if attempt == 0 && beam.first().is_some_and(|n| n.wall_hits > 0) && active_r_eff > base_cap.radius {
            active_r_eff = base_cap.radius;
            continue;
        }
        break;
    }
    let r_eff = active_r_eff;

    // Starting-contact corner escape: only when EVERY candidate collided with near-zero displacement
    // (truly wedged in a corner), probe 8 horizontal directions at both knee and chest height and
    // Sprint toward the clearest direction that also descends V(x) — never freezing in AimGlide.
    let wedged_in_contact = beam
        .first()
        .map_or(true, |n| n.wall_hits > 0 && d3(n.state.pos, root_state.pos) < 0.12);
    if wedged_in_contact && root_state.mode != MoveMode::Flight3D {
        let knee = [root_state.pos[0], root_state.pos[1] + 0.45, root_state.pos[2]];
        let chest = [root_state.pos[0], root_state.pos[1] + 1.05, root_state.pos[2]];
        let mut best_dir = [0.0f32, 1.0f32];
        let mut best_score = f32::NEG_INFINITY;
        let mut max_open_dir = [0.0f32, 1.0f32];
        let mut max_open_m = -1.0f32;
        for k in 0..8 {
            let ang = (k as f32) * std::f32::consts::FRAC_PI_4;
            let dx = ang.sin();
            let dz = ang.cos();
            let open_chest = world
                .geom
                .and_then(|g| g.raycast_normal(chest, [chest[0] + dx * 4.5, chest[1], chest[2] + dz * 4.5]).map(|(t, _)| t * 4.5))
                .unwrap_or(4.5);
            let open_knee = world
                .geom
                .and_then(|g| g.raycast_normal(knee, [knee[0] + dx * 4.5, knee[1], knee[2] + dz * 4.5]).map(|(t, _)| t * 4.5))
                .unwrap_or(4.5);
            let open_m = open_chest.min(open_knee);
            if open_m > max_open_m {
                max_open_m = open_m;
                max_open_dir = [dx, dz];
            }
            if open_m < 1.2 {
                continue;
            }
            let step_m = (open_m - 0.45).clamp(0.0, 3.5);
            let end_pt = [root_state.pos[0] + dx * step_m, root_state.pos[1], root_state.pos[2] + dz * step_m];
            let v_end = air_field.cost_to_go(end_pt);
            let score = open_m - 0.85 * v_end;
            if score > best_score {
                best_score = score;
                best_dir = [dx, dz];
            }
        }
        if best_score == f32::NEG_INFINITY {
            best_dir = max_open_dir;
        }
        let act = TasAction::Sprint { dir: best_dir };
        let end_pt = [root_state.pos[0] + best_dir[0] * 2.5, root_state.pos[1], root_state.pos[2] + best_dir[1] * 2.5];
        return TasMpcPlan {
            action: act,
            mode: if root_state.grounded { MoveMode::ParkourGround } else { root_state.mode },
            best_cost: 0.0,
            min_clearance: local_clr,
            trajectory: vec![state.pos, end_pt],
            compute_us: t0.elapsed().as_micros() as u64,
            eval_branches,
        };
    }

    // Depths 1..depth.
    let local_goal = air_field.local_goal();
    for d in 1..depth {
        next_beam.clear();
        for node in &beam {
            // Do not waste budget expanding dead wall-hit branches if clean branches exist.
            if node.wall_hits > 0 && beam[0].wall_hits == 0 {
                continue;
            }
            // Absorbing terminal state: once a branch reaches local_goal, carry it forward without
            // forcing extra steps that overshoot the goal and inflate t_elapsed.
            if d3(node.state.pos, local_goal) <= 2.5 {
                next_beam.push(node.clone());
                continue;
            }
            cands.clear();
            generate_candidates(
                &node.state,
                profile,
                &physics.abilities,
                air_field,
                world,
                cfg,
                r_eff,
                false,
                &mut cands,
            );
            for &act in &cands {
                eval_branches += 1;
                let mut act_dt = action_dt(act, cfg);
                if matches!(act, TasAction::FlightThrust3D { .. }) {
                    let dist_g = d3(node.state.pos, local_goal);
                    if dist_g < 14.0 {
                        act_dt = (dist_g / 28.0).clamp(0.12, act_dt);
                    }
                }
                let res = physics.step_action(&node.state, act, act_dt, r_eff, profile, world, false);
                let t_elapsed = node.t_elapsed + act_dt;
                let eff_comfort = if res.state.grounded { cfg.r_comfort.min(0.55) } else { cfg.r_comfort };
                let clear_pen = node.clear_pen + (eff_comfort - res.min_clearance).max(0.0) * act_dt;
                let energy_sum = node.energy_sum + res.energy_used;
                let switch_pen = node.switch_pen
                    + if mode_family(res.state.mode) != mode_family(node.state.mode) { 1.0 } else { 0.0 };
                let interact_pen = interact_penalty(profile, res.state.mode, res.state.pos, cfg);
                let wall_hits = node.wall_hits + u32::from(res.hit_wall);
                let hyst = if prev_kind == Some(node.first_action.kind_id()) {
                    cfg.hysteresis_bonus
                } else {
                    0.0
                };
                let v_end = air_field.cost_to_go(res.state.pos);
                let buff_credit = terminal_buff_credit(profile, res.state.mode, res.state.buff_remaining_s, v_end, &physics.abilities);
                let score = t_elapsed
                    + v_end
                    + cfg.w_clear * clear_pen
                    + cfg.w_energy * energy_sum
                    + cfg.w_switch * switch_pen
                    + interact_pen
                    + (wall_hits as f32) * 12.0
                    - buff_credit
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
        let act_dt = action_dt(best.actions[i], cfg);
        let res = physics.step_action(&cur, best.actions[i], act_dt, r_eff, profile, world, true);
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

fn push_flight_cone(
    desc: [f32; 3],
    goal_dir: [f32; 3],
    yaw: f32,
    pitch: f32,
    is_root: bool,
    out: &mut Vec<TasAction>,
) {
    out.push(TasAction::FlightThrust3D { dir: desc, boost: true });
    out.push(TasAction::FlightThrust3D { dir: desc, boost: false });
    // Direct line toward local_goal avoids 1.5 m AirField gradient quantization hitting floor/walls.
    out.push(TasAction::FlightThrust3D { dir: goal_dir, boost: true });
    out.push(TasAction::FlightThrust3D { dir: goal_dir, boost: false });
    for &dy in &[-0.45f32, 0.45] {
        let y2 = yaw + dy;
        let cp = pitch.cos();
        let d = norm3([y2.sin() * cp, pitch.sin(), y2.cos() * cp]);
        out.push(TasAction::FlightThrust3D { dir: d, boost: true });
        if is_root {
            out.push(TasAction::FlightThrust3D { dir: d, boost: false });
        }
    }
    for &dp in &[-0.45f32, 0.45] {
        let p2 = (pitch + dp).clamp(-1.35, 1.35);
        let cp = p2.cos();
        let d = norm3([yaw.sin() * cp, p2.sin(), yaw.cos() * cp]);
        out.push(TasAction::FlightThrust3D { dir: d, boost: true });
    }
    if is_root {
        for &dy in &[-0.90f32, 0.90] {
            let y2 = yaw + dy;
            let cp = pitch.cos();
            out.push(TasAction::FlightThrust3D {
                dir: norm3([y2.sin() * cp, pitch.sin(), y2.cos() * cp]),
                boost: false,
            });
        }
        for &dp in &[-0.85f32, 0.85] {
            let p2 = (pitch + dp).clamp(-1.45, 1.45);
            let cp = p2.cos();
            out.push(TasAction::FlightThrust3D {
                dir: norm3([yaw.sin() * cp, p2.sin(), yaw.cos() * cp]),
                boost: false,
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn generate_candidates(
    st: &AgentState,
    profile: MovementProfile,
    ab: &AbilityBuildParams,
    air_field: &AirField,
    world: &TasWorldRef<'_>,
    cfg: &TasMpcConfig,
    r_eff: f32,
    is_root: bool,
    out: &mut Vec<TasAction>,
) {
    let desc = air_field.descent_dir(st.pos);
    let lg = air_field.local_goal();
    let goal_dir = norm3([lg[0] - st.pos[0], lg[1] - st.pos[1], lg[2] - st.pos[2]]);
    let goal_dir_xz = norm2([lg[0] - st.pos[0], lg[2] - st.pos[2]]);
    let dir_xz = norm2([desc[0], desc[2]]);
    let yaw = dir_xz[0].atan2(dir_xz[1]);
    let pitch = desc[1].clamp(-0.999, 0.999).asin();
    let near_interact = cfg.interact_stop.is_some_and(|stop| d3(st.pos, stop) <= 4.5);

    // 1. Generic 3D Flight profile.
    if profile == MovementProfile::Flight3D {
        push_flight_cone(desc, goal_dir, yaw, pitch, is_root, out);
        return;
    }

    // 2. Titania Razorwing ([4]): enter Flight3D when energy >= titania_energy_min, exit near interact or low energy.
    if profile == MovementProfile::TitaniaFlight {
        if st.mode == MoveMode::Flight3D {
            if near_interact || st.frame_energy < 5.0 {
                out.push(TasAction::AbilityCast(4));
                out.push(TasAction::FlightThrust3D { dir: desc, boost: false });
                return;
            }
            push_flight_cone(desc, goal_dir, yaw, pitch, is_root, out);
            return;
        }
        if !near_interact && st.frame_energy >= ab.titania_energy_min {
            out.push(TasAction::AbilityCast(4));
        }
    }

    // 3. Wukong Cloud Walker ([2]): timed ghost Flight3D, auto-recast on expiry while energy suffices.
    if profile == MovementProfile::WukongCloud {
        if st.mode == MoveMode::Flight3D && st.buff_remaining_s > 0.05 {
            push_flight_cone(desc, goal_dir, yaw, pitch, is_root, out);
            return;
        }
        if !near_interact && st.mode != MoveMode::OperatorSling && st.frame_energy >= ab.cloud_energy_cost {
            out.push(TasAction::AbilityCast(2));
        }
    }

    let op_allowed = allows_operator(profile);

    // Operator mode: chain VoidSling while energy >= 25 and not near an [X] interact stop;
    // otherwise auto-switch back to Warframe via TransferenceToggle.
    if st.mode == MoveMode::OperatorSling {
        if near_interact || st.sling_energy < 25.0 {
            if st.transference_cd_s <= 0.0 {
                out.push(TasAction::TransferenceToggle);
            }
            // Also include safe local step in case transference is on cooldown.
            out.push(TasAction::Sprint { dir: dir_xz });
            return;
        }
        let goal_dist = d3(st.pos, air_field.local_goal());
        let min_clear = 10.0f32.min((goal_dist * 0.75).max(4.5));
        let mut added_sling = false;
        let sling_offsets: &[(f32, f32, f32)] = if is_root {
            &[
                (0.0, 0.0, 0.25),
                (0.0, 0.0, 0.08),
                (0.32, 0.0, 0.20),
                (-0.32, 0.0, 0.20),
                (0.0, 0.35, 0.25),
                (0.0, -0.30, 0.15),
            ]
        } else {
            &[(0.0, 0.0, 0.25), (0.30, 0.0, 0.15), (-0.30, 0.0, 0.15), (0.0, 0.35, 0.25)]
        };
        for &(dy, dp, ch) in sling_offsets {
            let y2 = yaw + dy;
            let p2 = (pitch + dp).clamp(-1.48, 1.54);
            let cp = p2.cos();
            let dir3 = [y2.sin() * cp, p2.sin(), y2.cos() * cp];
            let clear = TasPhysics::sling_clear_dist(st.pos, dir3, 24.0, r_eff, st.grounded, world);
            if clear > min_clear {
                out.push(TasAction::VoidSling { yaw: y2, pitch: p2, charge_s: ch });
                added_sling = true;
            }
        }
        // Always offer TransferenceToggle back to Warframe when parkour is better or corridor is tight.
        if st.transference_cd_s <= 0.0 {
            out.push(TasAction::TransferenceToggle);
        }
        if !added_sling {
            out.push(TasAction::Sprint { dir: dir_xz });
        }
        return;
    }

    if st.grounded {
        // Bullet Jump fan: fast low-ceiling arc, standard mid-arc, and high-arc (clears PopUpBarriers & upper windows).
        let base_p = pitch.clamp(0.14, 0.85);
        out.push(TasAction::BulletJump { yaw, pitch: base_p.max(0.20) });
        out.push(TasAction::BulletJump { yaw, pitch: (base_p + 0.36).min(0.95) });
        if is_root {
            out.push(TasAction::BulletJump { yaw, pitch: 0.08 });
            out.push(TasAction::BulletJump { yaw: yaw + 0.36, pitch: 0.14 });
            out.push(TasAction::BulletJump { yaw: yaw - 0.36, pitch: 0.14 });
            out.push(TasAction::BulletJump { yaw, pitch: 0.82 });
            out.push(TasAction::BulletJump { yaw, pitch: 1.25 });
            if pitch > 0.20 {
                out.push(TasAction::BulletJump { yaw: yaw + 0.70, pitch: 1.25 });
                out.push(TasAction::BulletJump { yaw: yaw - 0.70, pitch: 1.25 });
            }
            out.push(TasAction::GroundRoll { dir: dir_xz });
            out.push(TasAction::Slide { dir: dir_xz });
            out.push(TasAction::Sprint { dir: dir_xz });
            // Side-step Sprint options when immediately facing a pillar, wall, or corner.
            for &dy in &[-0.75f32, 0.75, -1.45, 1.45] {
                let y2 = yaw + dy;
                out.push(TasAction::Sprint { dir: [y2.sin(), y2.cos()] });
            }
        } else {
            out.push(TasAction::GroundRoll { dir: dir_xz });
            if st.mode == MoveMode::SpeedSprint {
                out.push(TasAction::Slide { dir: goal_dir_xz });
                out.push(TasAction::GroundRoll { dir: goal_dir_xz });
                out.push(TasAction::Sprint { dir: goal_dir_xz });
                let goal_yaw = goal_dir_xz[0].atan2(goal_dir_xz[1]);
                out.push(TasAction::BulletJump { yaw: goal_yaw, pitch: 0.25 });
            }
            out.push(TasAction::Sprint { dir: dir_xz });
        }
    } else {
        // Airborne parkour chaining: reward BulletJump -> GlideRoll / AirRoll -> AimGlide chains.
        if st.air_roll_ok {
            out.push(TasAction::GlideRoll { yaw });
            if is_root {
                out.push(TasAction::AirRoll { yaw });
                out.push(TasAction::GlideRoll { yaw: yaw + 0.45 });
                out.push(TasAction::GlideRoll { yaw: yaw - 0.45 });
            }
        }
        if st.air_jumps > 0 && st.vel[1] < 5.5 {
            out.push(TasAction::DoubleJump { dir: dir_xz });
            if is_root {
                out.push(TasAction::BrakeDoubleJump);
            }
        }
        if st.speed_3d() >= 2.5 {
            out.push(TasAction::AimGlide { dir: dir_xz });
        }
        // Normal-gravity air fall lets MPC land promptly to re-chain BulletJump instead of floating slow in AimGlide.
        if is_root || (!st.air_roll_ok && st.speed_xz() < 10.0) || st.speed_3d() < 2.5 {
            out.push(TasAction::Sprint { dir: dir_xz });
        }
        if is_root {
            if st.speed_3d() >= 2.5 {
                for &dy in &[-0.45f32, 0.45] {
                    let y2 = yaw + dy;
                    out.push(TasAction::AimGlide { dir: [y2.sin(), y2.cos()] });
                }
            }
            if st.speed_3d() < 2.5 {
                for &dy in &[-0.75f32, 0.75, -1.45, 1.45, std::f32::consts::PI] {
                    let y2 = yaw + dy;
                    out.push(TasAction::Sprint { dir: [y2.sin(), y2.cos()] });
                }
            }
        }
        if desc[1] < -0.35 || (!st.air_roll_ok && st.speed_xz() < 9.0) {
            out.push(TasAction::MeleeSlam { dir: dir_xz });
        }
        if st.wall_hop_cd_s <= 0.0 && (is_root || TasPhysics::sample_clearance(st.pos, world) < 1.35) {
            if let Some(normal) = TasPhysics::find_wall_hop_normal(st.pos, world.geom, 1.25) {
                out.push(TasAction::WallHop { normal, exit_yaw: yaw });
            }
        }
    }

    // Speed-frame Warframe ability triggers (VoltSpeed [2], GaussRush [1], NovaPortal [3]).
    let mut has_wormhole = false;
    if !near_interact {
        match profile {
            MovementProfile::VoltSpeed
                if st.buff_remaining_s <= 0.5 && st.frame_energy >= ab.speed_energy_cost =>
            {
                let clear = TasPhysics::sling_clear_dist(
                    st.pos,
                    [dir_xz[0], 0.05, dir_xz[1]],
                    14.0,
                    r_eff,
                    st.grounded,
                    world,
                );
                if clear >= 10.0 {
                    out.push(TasAction::AbilityCast(2));
                }
            }
            MovementProfile::GaussRush
                if st.grounded
                    && st.mode != MoveMode::SpeedSprint
                    && st.frame_energy >= ab.gauss_energy_cost
                    && goal_dir[1].abs() < 0.25 =>
            {
                let clear = TasPhysics::sling_clear_dist(
                    st.pos,
                    [goal_dir_xz[0], 0.05, goal_dir_xz[1]],
                    16.0,
                    r_eff,
                    st.grounded,
                    world,
                );
                if clear >= 12.0 {
                    out.push(TasAction::AbilityCast(1));
                }
            }
            MovementProfile::NovaPortal if st.frame_energy >= ab.wormhole_energy_cost => {
                if let Some(target) = find_wormhole_target(st.pos, st.frame_energy, air_field, world, r_eff, ab) {
                    out.push(TasAction::WormholeCast { target });
                    has_wormhole = true;
                }
            }
            _ => {}
        }
    }

    // Offer TransferenceToggle into Operator when a 3D Void Sling ray along -∇V(x) clears > 10 m,
    // without overriding active speed-frame corridor abilities on flat tiles.
    let offer_operator = match profile {
        MovementProfile::OperatorParkour => true,
        MovementProfile::WukongCloud => st.frame_energy < ab.cloud_energy_cost,
        MovementProfile::VoltSpeed => st.frame_energy < ab.speed_energy_cost || desc[1] > 0.25,
        MovementProfile::GaussRush => st.frame_energy < ab.gauss_energy_cost || desc[1] > 0.25 || !st.grounded,
        MovementProfile::NovaPortal => !has_wormhole,
        _ => false,
    };
    if op_allowed && offer_operator && !near_interact && st.sling_energy >= 25.0 && st.transference_cd_s <= 0.0 {
        let clear = TasPhysics::sling_clear_dist(st.pos, desc, 24.0, r_eff, st.grounded, world);
        if clear > 10.0 {
            out.push(TasAction::TransferenceToggle);
        }
    }
}

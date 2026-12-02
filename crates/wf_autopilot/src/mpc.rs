//! Layer 2: Receding-Horizon Beam Search Kinodynamic MPC (`< 2 ms` budget, Tube-MPC lag margin).

use std::time::Instant;

use serde::{Deserialize, Serialize};
use wf_proto::VehicleKind;
use wf_spatial::d3;

use crate::abilities::{
    clear_los_range_m, should_cancel_gauss_rush, step_archwing_6dof, step_kdrive_turn,
    AbilityBuildParams,
};
use crate::air_field::AirField;
use crate::physics::{norm2, norm3, StepResult, TasPhysics, TasWorldRef};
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
    /// Optional live combat objective position (e.g. active CaptureTarget): suppresses switching
    /// INTO Operator within `22 m` so Warframe arrives with Primary weapon ready to fire.
    pub combat_stop: Option<[f32; 3]>,
    /// Allow `MeleeSlam` (`[E]`) air-drop primitive (disabled by default when melee is forbidden).
    pub allow_melee_slam: bool,
    /// Per-feature movement toggles (can disable Operator or frame abilities independently of profile).
    pub allow_operator: bool,
    pub allow_titania: bool,
    pub allow_wukong: bool,
    pub allow_volt: bool,
    pub allow_gauss: bool,
    pub allow_nova: bool,
    /// Stability gate: min clear forward corridor (m) for flat `BulletJump` (ADR-0016).
    #[serde(default = "default_bj_min_clear")]
    pub bj_min_clear: f32,
    /// Stability gate: min torso clearance (m) for `BulletJump` and high-speed `AirRoll`.
    #[serde(default = "default_bj_min_clr")]
    pub bj_min_clr: f32,
    /// Multiplier on **Maneuver Commitment** hold durations (default `1.0`).
    #[serde(default = "default_commit_scale")]
    pub commit_scale: f32,
    /// Active non-Warframe vehicle (`Archwing` / `KDrive` / `Operator`) for vehicle MPC dynamics (#65).
    #[serde(default)]
    pub active_vehicle: VehicleKind,
    /// True when Open-World `Archwing` `Blink` cooldown (`3.0 s`) is ready (#65).
    #[serde(default)]
    pub archwing_blink_ready: bool,
    /// Toggle for `Zephyr` `TailWind` (`[1]`) open-air dash (#65).
    #[serde(default = "default_allow_true")]
    pub allow_zephyr: bool,
}

fn default_bj_min_clear() -> f32 { 5.2 }
fn default_bj_min_clr() -> f32 { 0.36 }
fn default_commit_scale() -> f32 { 0.85 }
fn default_allow_true() -> bool { true }

impl TasMpcConfig {
    pub const fn default_const() -> Self {
        Self {
            depth: 3,
            step_dt: 0.45,
            beam_width: 12,
            tau_lag_s: 0.028,
            r_comfort: 0.52,
            w_clear: 0.28,
            w_energy: 0.012,
            w_switch: 0.055,
            hysteresis_bonus: 0.025,
            interact_stop: None,
            combat_stop: None,
            allow_melee_slam: false,
            allow_operator: false,
            allow_titania: true,
            allow_wukong: true,
            allow_volt: true,
            allow_gauss: true,
            allow_nova: true,
            bj_min_clear: 5.2,
            bj_min_clr: 0.36,
            commit_scale: 0.85,
            active_vehicle: VehicleKind::None,
            archwing_blink_ready: false,
            allow_zephyr: true,
        }
    }
}

impl Default for TasMpcConfig {
    fn default() -> Self {
        Self::default_const()
    }
}

fn action_dir_xz(act: TasAction) -> Option<[f32; 2]> {
    match act {
        TasAction::Sprint { dir }
        | TasAction::Slide { dir }
        | TasAction::LandingCancel { dir }
        | TasAction::GroundRoll { dir }
        | TasAction::DoubleJump { dir }
        | TasAction::AimGlide { dir }
        | TasAction::MeleeSlam { dir } => Some(norm2(dir)),
        TasAction::BulletJump { yaw, .. }
        | TasAction::GlideRoll { yaw }
        | TasAction::AirRoll { yaw }
        | TasAction::WallHop { exit_yaw: yaw, .. }
        | TasAction::VoidSling { yaw, .. } => Some([yaw.sin(), yaw.cos()]),
        TasAction::FlightThrust3D { dir, .. } => {
            (dir[0].hypot(dir[2]) > 1e-3).then(|| norm2([dir[0], dir[2]]))
        }
        _ => None,
    }
}

/// True when `act` belongs to the same primitive family as `prev` AND stays locked onto the
/// same direction (`<= 20°`), preventing ±30° VoidSling yaw oscillation across consecutive ticks.
fn action_matches_prev(act: TasAction, prev: Option<TasAction>) -> bool {
    let Some(p) = prev else { return false };
    if act.kind_id() != p.kind_id() {
        return false;
    }
    match (action_dir_xz(act), action_dir_xz(p)) {
        (Some(a), Some(b)) => a[0] * b[0] + a[1] * b[1] > 0.94,
        _ => true,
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
fn action_dt(act: TasAction, cfg: &TasMpcConfig) -> f32 {
    match act {
        TasAction::TransferenceToggle => 0.22,
        TasAction::VoidSling { charge_s, .. } => (0.24 + charge_s.clamp(0.0, 0.35) * 0.50).clamp(0.24, 0.42),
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
        let horizon = if ab.gauss_hold_rush { buff_remaining_s.max(2.6) } else { buff_remaining_s };
        v_end.min(horizon) * (1.0 - 1.0 / mult) * 0.85
    } else {
        0.0
    }
}

#[inline]
fn interact_penalty(
    profile: MovementProfile,
    mode: MoveMode,
    pos: [f32; 3],
    cfg: &TasMpcConfig,
    ab: &AbilityBuildParams,
) -> f32 {
    if matches!(cfg.active_vehicle, VehicleKind::Archwing | VehicleKind::KDrive)
        && cfg
            .interact_stop
            .is_some_and(|stop| d3(pos, stop) <= ab.vehicle_dismount_dist_m)
        && mode == MoveMode::Flight3D
    {
        return 5.0;
    }
    let blocked_mode = mode == MoveMode::OperatorSling
        || (profile == MovementProfile::TitaniaFlight && mode == MoveMode::Flight3D);
    if blocked_mode && cfg.interact_stop.is_some_and(|stop| d3(pos, stop) <= 4.5) {
        4.0
    } else {
        0.0
    }
}

/// Detects whether Gauss `MachRush` is within the `0.25 s` / `7 m` pre-turn cancel window
/// before a `> 38 deg` corner along current velocity.
fn gauss_needs_pre_turn_cancel(
    st: &AgentState,
    local_goal: [f32; 3],
    air_field: &AirField,
    world: &TasWorldRef<'_>,
    ab: &AbilityBuildParams,
) -> bool {
    let spd = st.speed_xz();
    let fwd = if spd > 3.0 {
        norm2([st.vel[0], st.vel[2]])
    } else {
        let d = air_field.descent_dir(st.pos);
        norm2([d[0], d[2]])
    };
    let chest = [st.pos[0], st.pos[1] + 1.15, st.pos[2]];
    let probe_len = 24.0;
    let end = [
        chest[0] + fwd[0] * probe_len,
        chest[1],
        chest[2] + fwd[1] * probe_len,
    ];
    let clear_m = world
        .geom
        .and_then(|g| g.raycast_normal(chest, end).map(|(t, _)| t * probe_len))
        .unwrap_or(probe_len);
    let goal_xz = norm2([local_goal[0] - st.pos[0], local_goal[2] - st.pos[2]]);
    let desc = air_field.descent_dir(st.pos);
    let desc_xz = norm2([desc[0], desc[2]]);
    let dot_goal = (fwd[0] * goal_xz[0] + fwd[1] * goal_xz[1]).clamp(-1.0, 1.0);
    let dot_desc = (fwd[0] * desc_xz[0] + fwd[1] * desc_xz[1]).clamp(-1.0, 1.0);
    let turn_deg = dot_goal.min(dot_desc).acos().to_degrees();
    should_cancel_gauss_rush(clear_m, turn_deg, spd, ab)
}

/// Steps one MPC action accounting for `Archwing` 6-DoF high-speed damping + `Blink` and
/// `K-Drive` minimum turn-radius kinematics when a vehicle is active.
#[allow(clippy::too_many_arguments)]
fn step_mpc_branch(
    physics: &TasPhysics,
    st: &AgentState,
    act: TasAction,
    act_dt: f32,
    r_eff: f32,
    profile: MovementProfile,
    local_goal: [f32; 3],
    cfg: &TasMpcConfig,
    world: &TasWorldRef<'_>,
    is_root: bool,
) -> (StepResult, f32) {
    match cfg.active_vehicle {
        VehicleKind::Archwing => {
            if let TasAction::FlightThrust3D { dir, boost } = act {
                let blink = is_root
                    && cfg.archwing_blink_ready
                    && boost
                    && d3(st.pos, local_goal) >= physics.abilities.archwing_blink_min_los_m;
                let (next_pos, next_vel, _blinked) = step_archwing_6dof(
                    st.pos,
                    st.vel,
                    dir,
                    boost,
                    blink,
                    act_dt,
                    world,
                    &physics.abilities,
                );
                let mut next_st = *st;
                next_st.pos = next_pos;
                next_st.vel = next_vel;
                next_st.grounded = false;
                next_st.mode = MoveMode::Flight3D;
                let clr = TasPhysics::sample_clearance(next_pos, world);
                return (
                    StepResult {
                        state: next_st,
                        hit_wall: clr <= 0.15,
                        hit_normal: None,
                        min_clearance: clr,
                        energy_used: 0.0,
                        points: Vec::new(),
                    },
                    0.0,
                );
            }
        }
        VehicleKind::KDrive => {
            if let Some(wish_xz) = action_dir_xz(act) {
                let jump = matches!(act, TasAction::DoubleJump { .. } | TasAction::BulletJump { .. });
                let (next_pos, next_vel, applied_yaw) = step_kdrive_turn(
                    st.pos,
                    [st.vel[0], st.vel[2]],
                    wish_xz,
                    jump,
                    act_dt,
                    &physics.abilities,
                );
                let mut next_st = *st;
                next_st.pos = next_pos;
                next_st.vel = next_vel;
                next_st.grounded = !jump;
                next_st.mode = if jump { MoveMode::ParkourAir } else { MoveMode::ParkourGround };
                let hit = TasPhysics::sweep_segment(st.pos, next_pos, r_eff, 1.6, true, world).is_some();
                let clr = TasPhysics::sample_clearance(next_pos, world);
                let cur_spd = st.speed_xz();
                let turn_pen = if cur_spd > 4.0 {
                    let cur_dir = norm2([st.vel[0], st.vel[2]]);
                    let req_turn = (cur_dir[0] * wish_xz[0] + cur_dir[1] * wish_xz[1])
                        .clamp(-1.0, 1.0)
                        .acos();
                    (req_turn - applied_yaw.abs()).max(0.0) * 0.35
                } else {
                    0.0
                };
                return (
                    StepResult {
                        state: next_st,
                        hit_wall: hit,
                        hit_normal: None,
                        min_clearance: clr,
                        energy_used: 0.0,
                        points: Vec::new(),
                    },
                    turn_pen,
                );
            }
        }
        _ => {}
    }
    (
        physics.step_action(st, act, act_dt, r_eff, profile, world, false),
        0.0,
    )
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
    /// Top-5 evaluated candidates (chosen + top rejected alternatives with scores/reasons, ADR-0015).
    pub candidates: Vec<wf_spatial::telemetry::ManeuverCandidate>,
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
    let local_goal = air_field.local_goal();
    let gauss_cancel_root = profile == MovementProfile::GaussRush
        && gauss_needs_pre_turn_cancel(&root_state, local_goal, air_field, world, &physics.abilities);
    // Only apply chasm-landing avoidance when the level actually has floor geometry beneath `local_goal`.
    let goal_has_floor = world.geom.is_some_and(|g| {
        g.raycast(
            [local_goal[0], local_goal[1] + 0.5, local_goal[2]],
            [local_goal[0], local_goal[1] - 6.5, local_goal[2]],
        )
        .is_some()
    });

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
        crate::planners::generate_for_medium(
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
        if cfg.active_vehicle == VehicleKind::Archwing && cfg.archwing_blink_ready {
            let g_dir = norm3([
                local_goal[0] - root_state.pos[0],
                local_goal[1] - root_state.pos[1],
                local_goal[2] - root_state.pos[2],
            ]);
            if d3(root_state.pos, local_goal) >= physics.abilities.archwing_blink_min_los_m
                && clear_los_range_m(
                    root_state.pos,
                    g_dir,
                    physics.abilities.archwing_blink_range_m,
                    active_r_eff,
                    world,
                ) >= physics.abilities.archwing_blink_min_los_m
            {
                cands.push(TasAction::FlightThrust3D {
                    dir: g_dir,
                    boost: true,
                });
            }
        }
        for &act in &cands {
            eval_branches += 1;
            let mut act_dt = action_dt(act, cfg);
            if matches!(act, TasAction::FlightThrust3D { .. }) {
                act_dt = act_dt.min(0.42);
                let dist_g = d3(root_state.pos, local_goal);
                if cfg.active_vehicle == VehicleKind::Archwing && dist_g < 26.0 {
                    act_dt = (dist_g / physics.abilities.archwing_afterburner_speed.max(34.0))
                        .clamp(0.08, act_dt);
                } else if dist_g < 14.0 {
                    act_dt = (dist_g / 28.0).clamp(0.12, act_dt);
                }
            }
            let (res, veh_pen) = step_mpc_branch(
                physics,
                &root_state,
                act,
                act_dt,
                active_r_eff,
                profile,
                local_goal,
                cfg,
                world,
                true,
            );
            let eff_comfort = if res.state.mode == MoveMode::Flight3D { cfg.r_comfort } else { cfg.r_comfort.min(0.55) };
            let eff_w_clear = if res.state.mode == MoveMode::Flight3D { cfg.w_clear.max(0.55) } else { cfg.w_clear };
            let clear_pen = (eff_comfort - res.min_clearance).max(0.0) * act_dt;
            let switch_pen = if mode_family(res.state.mode) != mode_family(root_state.mode) { 1.0 } else { 0.0 };
            let interact_pen = interact_penalty(profile, res.state.mode, res.state.pos, cfg, &physics.abilities);
            let chasm_pen = if goal_has_floor {
                chasm_penalty(&res.state, local_goal, world)
            } else {
                0.0
            };
            let gauss_turn_pen = if gauss_cancel_root && res.state.mode == MoveMode::SpeedSprint {
                4.5
            } else {
                0.0
            };
            let hyst = if action_matches_prev(act, prev_action) { cfg.hysteresis_bonus } else { 0.0 };
            let wall_hits = u32::from(res.hit_wall);
            let v_end = air_field.cost_to_go(res.state.pos);
            let buff_credit = if gauss_cancel_root {
                0.0
            } else {
                terminal_buff_credit(profile, res.state.mode, res.state.buff_remaining_s, v_end, &physics.abilities)
            };
            let score = act_dt
                + v_end
                + eff_w_clear * clear_pen
                + cfg.w_energy * res.energy_used
                + cfg.w_switch * switch_pen
                + interact_pen
                + chasm_pen
                + veh_pen
                + gauss_turn_pen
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

    // Starting-contact corner escape: ONLY when genuinely pinned at low live speed (`< 3.5 m/s`,
    // never from `propagate_lag`'s `vel *= 0.2` damping inside non-solid trigger volumes!) and
    // the best candidate collided with < 0.18 m horizontal progress.
    let wedged_in_contact = state.speed_3d() < 3.5
        && beam.first().map_or(true, |n| {
            n.wall_hits > 0
                && (n.state.pos[0] - root_state.pos[0]).hypot(n.state.pos[2] - root_state.pos[2]) < 0.18
        });
    if wedged_in_contact && root_state.mode != MoveMode::Flight3D {
        let knee = [root_state.pos[0], root_state.pos[1] + 0.45, root_state.pos[2]];
        let chest = [root_state.pos[0], root_state.pos[1] + 1.15, root_state.pos[2]];
        // Lift capsule sweep origin by +0.35 m so floor curbs/trims don't return `t=0` in all 8 dirs.
        let cap_start = [root_state.pos[0], root_state.pos[1] + 0.35, root_state.pos[2]];
        let desc = air_field.descent_dir(root_state.pos);
        let desc_len = desc[0].hypot(desc[2]);
        let desc_dir = if desc_len > 1e-4 { [desc[0] / desc_len, desc[2] / desc_len] } else { [0.0, 1.0] };
        let mut best_dir = desc_dir;
        let mut best_score = f32::NEG_INFINITY;
        let mut best_ray_dir: Option<[f32; 2]> = None;
        let mut best_ray_score = f32::NEG_INFINITY;
        let mut max_open_dir = desc_dir;
        let mut max_open_score = f32::NEG_INFINITY;
        let mut best_vault_dir: Option<[f32; 2]> = None;
        let mut best_vault_score = f32::NEG_INFINITY;
        let prev_dir = prev_action.and_then(action_dir_xz);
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
            let open_ray = open_chest.min(open_knee);
            let mut open_m = open_ray;
            // Verify actual capsule sweep clearance so an embedded capsule never picks a zero-radius
            // ray that grazes the wall it's wedged against!
            let probe_end = [cap_start[0] + dx * 1.8, cap_start[1], cap_start[2] + dz * 1.8];
            if let Some(t_cap) = TasPhysics::sweep_segment(
                cap_start,
                probe_end,
                base_cap.radius,
                (base_cap.height - 0.35).max(0.8),
                root_state.grounded,
                world,
            ) {
                open_m = open_m.min(t_cap * 1.8);
            }
            let align_bonus = prev_dir.map_or(0.0, |p| 0.65 * (dx * p[0] + dz * p[1]));
            let probe_pt = [root_state.pos[0] + dx * 2.0, root_state.pos[1], root_state.pos[2] + dz * 2.0];
            let v_probe = air_field.cost_to_go(probe_pt);
            let open_tie = open_m * 3.0 + open_ray - 0.5 * v_probe + align_bonus;
            if open_tie > max_open_score {
                max_open_score = open_tie;
                max_open_dir = [dx, dz];
            }
            if root_state.grounded && open_knee < 1.2 && open_chest >= 2.2 {
                let end_pt = [root_state.pos[0] + dx * 3.0, root_state.pos[1] + 1.2, root_state.pos[2] + dz * 3.0];
                let v_end = air_field.cost_to_go(end_pt);
                let s_v = open_chest - 0.85 * v_end;
                if s_v > best_vault_score {
                    best_vault_score = s_v;
                    best_vault_dir = Some([dx, dz]);
                }
            }
            if open_ray >= 1.2 {
                let r_step = (open_ray - 0.45).clamp(0.0, 3.5);
                let r_end = [root_state.pos[0] + dx * r_step, root_state.pos[1], root_state.pos[2] + dz * r_step];
                let s_r = open_ray - 0.85 * air_field.cost_to_go(r_end) + align_bonus;
                if s_r > best_ray_score {
                    best_ray_score = s_r;
                    best_ray_dir = Some([dx, dz]);
                }
            }
            if open_m < 1.2 {
                continue;
            }
            let step_m = (open_m - 0.45).clamp(0.0, 3.5);
            let end_pt = [root_state.pos[0] + dx * step_m, root_state.pos[1], root_state.pos[2] + dz * step_m];
            let v_end = air_field.cost_to_go(end_pt);
            let score = open_m - 0.85 * v_end + align_bonus;
            if score > best_score {
                best_score = score;
                best_dir = [dx, dz];
            }
        }
        let low_ceiling = root_state.grounded
            && world.geom.is_some_and(|g| {
                g.raycast(
                    [root_state.pos[0], root_state.pos[1] + 0.35, root_state.pos[2]],
                    [root_state.pos[0], root_state.pos[1] + 1.55, root_state.pos[2]],
                )
                .is_some()
            });
        let ground_escape_act = |d: [f32; 2]| {
            if low_ceiling {
                TasAction::Slide { dir: d }
            } else {
                TasAction::Sprint { dir: d }
            }
        };
        let (act, end_pt) = if best_score == f32::NEG_INFINITY {
            if let Some(vd) = best_vault_dir {
                let vyaw = vd[0].atan2(vd[1]);
                (
                    TasAction::BulletJump { yaw: vyaw, pitch: 0.52 },
                    [root_state.pos[0] + vd[0] * 3.0, root_state.pos[1] + 1.4, root_state.pos[2] + vd[1] * 3.0],
                )
            } else if let Some(rd) = best_ray_dir {
                (
                    ground_escape_act(rd),
                    [root_state.pos[0] + rd[0] * 2.5, root_state.pos[1], root_state.pos[2] + rd[1] * 2.5],
                )
            } else {
                best_dir = max_open_dir;
                (
                    ground_escape_act(best_dir),
                    [root_state.pos[0] + best_dir[0] * 2.5, root_state.pos[1], root_state.pos[2] + best_dir[1] * 2.5],
                )
            }
        } else {
            (
                ground_escape_act(best_dir),
                [root_state.pos[0] + best_dir[0] * 2.5, root_state.pos[1], root_state.pos[2] + best_dir[1] * 2.5],
            )
        };
        return TasMpcPlan {
            action: act,
            mode: if root_state.grounded { MoveMode::ParkourGround } else { root_state.mode },
            best_cost: 0.0,
            min_clearance: local_clr,
            trajectory: vec![state.pos, end_pt],
            compute_us: t0.elapsed().as_micros() as u64,
            eval_branches,
            candidates: vec![wf_spatial::telemetry::ManeuverCandidate {
                name: act.short_name().to_owned(),
                feasible: true,
                reject_reason: "escape_fallback".to_owned(),
                progress_rate: 0.0,
                chosen: true,
            }],
        };
    }

    // Depths 1..depth.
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
            crate::planners::generate_for_medium(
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
                    act_dt = act_dt.min(0.42);
                    let dist_g = d3(node.state.pos, local_goal);
                    if cfg.active_vehicle == VehicleKind::Archwing && dist_g < 26.0 {
                        act_dt = (dist_g / physics.abilities.archwing_afterburner_speed.max(34.0))
                            .clamp(0.08, act_dt);
                    } else if dist_g < 14.0 {
                        act_dt = (dist_g / 28.0).clamp(0.12, act_dt);
                    }
                }
                let (res, veh_pen) = step_mpc_branch(
                    physics,
                    &node.state,
                    act,
                    act_dt,
                    r_eff,
                    profile,
                    local_goal,
                    cfg,
                    world,
                    false,
                );
                let t_elapsed = node.t_elapsed + act_dt;
                let eff_comfort = if res.state.mode == MoveMode::Flight3D { cfg.r_comfort } else { cfg.r_comfort.min(0.55) };
                let eff_w_clear = if res.state.mode == MoveMode::Flight3D { cfg.w_clear.max(0.55) } else { cfg.w_clear };
                let clear_pen = node.clear_pen + (eff_comfort - res.min_clearance).max(0.0) * act_dt;
                let energy_sum = node.energy_sum + res.energy_used;
                let switch_pen = node.switch_pen
                    + if mode_family(res.state.mode) != mode_family(node.state.mode) { 1.0 } else { 0.0 };
                let interact_pen = interact_penalty(profile, res.state.mode, res.state.pos, cfg, &physics.abilities);
                let chasm_pen = if goal_has_floor {
                    chasm_penalty(&res.state, local_goal, world)
                } else {
                    0.0
                };
                let gauss_cancel_node = gauss_cancel_root
                    || (profile == MovementProfile::GaussRush
                        && gauss_needs_pre_turn_cancel(&node.state, local_goal, air_field, world, &physics.abilities));
                let gauss_turn_pen = if gauss_cancel_node && res.state.mode == MoveMode::SpeedSprint {
                    4.5
                } else {
                    0.0
                };
                let wall_hits = node.wall_hits + u32::from(res.hit_wall);
                let hyst = if action_matches_prev(node.first_action, prev_action) {
                    cfg.hysteresis_bonus
                } else {
                    0.0
                };
                let v_end = air_field.cost_to_go(res.state.pos);
                let buff_credit = if gauss_cancel_node {
                    0.0
                } else {
                    terminal_buff_credit(profile, res.state.mode, res.state.buff_remaining_s, v_end, &physics.abilities)
                };
                let score = t_elapsed
                    + v_end
                    + eff_w_clear * clear_pen
                    + cfg.w_energy * energy_sum
                    + cfg.w_switch * switch_pen
                    + interact_pen
                    + chasm_pen
                    + veh_pen
                    + gauss_turn_pen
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

    let root_v = air_field.cost_to_go(root_state.pos);
    let mut top_candidates: Vec<wf_spatial::telemetry::ManeuverCandidate> = Vec::with_capacity(5);
    let mut seen_kinds: Vec<u8> = Vec::with_capacity(5);
    for (idx, node) in beam.iter().enumerate() {
        let kid = node.first_action.kind_id();
        if idx > 0 && seen_kinds.contains(&kid) {
            continue;
        }
        seen_kinds.push(kid);
        let chosen = idx == 0;
        let feasible = node.wall_hits == 0;
        let reject_reason = if chosen {
            String::new()
        } else if node.wall_hits > 0 {
            "wall_clip".to_owned()
        } else if node.min_clearance < cfg.r_comfort * 0.5 {
            "low_clearance".to_owned()
        } else if node.switch_pen > 0.0 {
            "mode_switch_cost".to_owned()
        } else {
            "lower_score".to_owned()
        };
        let progress = (root_v - air_field.cost_to_go(node.state.pos)) / node.t_elapsed.max(0.1);
        top_candidates.push(wf_spatial::telemetry::ManeuverCandidate {
            name: node.first_action.short_name().to_owned(),
            feasible,
            reject_reason,
            progress_rate: progress,
            chosen,
        });
        if top_candidates.len() >= 5 {
            break;
        }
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
        let mut act_dt = action_dt(best.actions[i], cfg);
        if matches!(best.actions[i], TasAction::FlightThrust3D { .. }) {
            let dist_g = d3(cur.pos, local_goal);
            if dist_g < 14.0 {
                act_dt = (dist_g / 28.0).clamp(0.12, act_dt);
            }
        }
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
        candidates: top_candidates,
    }
}

/// Penalizes terminating an airborne maneuver or running low on sling energy directly above a
/// bottomless chasm (`> 7.5 m` with no floor below) so Operator/Warframe lands on walkways
/// instead of falling into out-of-bounds respawn pits that teleport 50+ m backwards.
fn chasm_penalty(st: &AgentState, local_goal: [f32; 3], world: &TasWorldRef<'_>) -> f32 {
    if world.pits.iter().any(|p| p.contains(st.pos)) {
        return 12.0;
    }
    if st.grounded || st.mode == MoveMode::Flight3D || st.pos[1] > local_goal[1] + 2.0 {
        return 0.0;
    }
    let Some(g) = world.geom else {
        return 0.0;
    };
    let a = [st.pos[0], st.pos[1] + 0.35, st.pos[2]];
    let b = [st.pos[0], st.pos[1] - 7.5, st.pos[2]];
    if g.raycast(a, b).is_some() {
        return 0.0;
    }
    if st.mode == MoveMode::OperatorSling && st.sling_energy < 35.0 {
        6.0
    } else if st.vel[1] < -2.0 {
        4.0
    } else {
        2.5
    }
}

fn trim_beam(nodes: &mut Vec<BeamNode>, k: usize) {
    if nodes.len() > k {
        nodes.select_nth_unstable_by(k, |a, b| a.score.total_cmp(&b.score));
        nodes.truncate(k);
    }
    nodes.sort_unstable_by(|a, b| a.score.total_cmp(&b.score));
}

/// True when a combat target (`CaptureTarget` or Exterminate enemy) is actually in Warframe
/// shooting reach — either close on the same floor (`<= 12 m`, `|dy| <= 3.5 m`) or within `22 m`
/// with unobstructed collision LOS (`|dy| <= 8.0 m`). Targets on a different floor behind a solid
/// ceiling/floor slab return `false` so Operator Void Sling can climb straight up to them.
pub fn is_near_combat(
    pos: [f32; 3],
    combat_stop: Option<[f32; 3]>,
    geom: Option<&wf_spatial::physx::Geometry>,
) -> bool {
    let Some(stop) = combat_stop else { return false };
    let dist = d3(pos, stop);
    if dist > 18.0 {
        return false;
    }
    let dy = (stop[1] - pos[1]).abs();
    let same_floor = dy <= 3.5;
    if dist <= 10.0 && same_floor {
        return true;
    }
    if dy > 8.0 {
        return false;
    }
    let eye = [pos[0], pos[1] + 1.45, pos[2]];
    let tgt = [stop[0], stop[1] + 1.15, stop[2]];
    geom.map_or(same_floor, |g| g.raycast(eye, tgt).is_none())
}


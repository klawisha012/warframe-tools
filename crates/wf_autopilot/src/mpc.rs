//! Layer 2: Receding-Horizon Beam Search Kinodynamic MPC (`< 2 ms` budget, Tube-MPC lag margin).

use std::time::Instant;

use serde::{Deserialize, Serialize};
use wf_proto::VehicleKind;
use wf_spatial::d3;

use crate::abilities::{
    clear_los_range_m, should_cancel_gauss_rush, step_archwing_6dof, step_kdrive_turn,
    AbilityBuildParams,
};
use crate::air_field::{AirField, NavigationCorridor};
use crate::physics::{norm2, norm3, StepResult, TasPhysics, TasWorldRef};
use crate::state::{AgentState, MoveMode, MovementProfile, TasAction};

/// Hyperparameters for the receding-horizon beam-search MPC.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TasMpcConfig {
    /// Search depth (number of sequential motion primitives; default `2`).
    pub depth: usize,
    /// Duration per MPC step in seconds (`depth * step_dt` = `~0.9 s` horizon).
    pub step_dt: f32,
    /// Beam width `K` retained after each depth (default `8`).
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
    /// Maximum search depth under Adaptive Tapered Beam expansion (ADR-0023, default `3`).
    #[serde(default = "default_adaptive_depth_max")]
    pub adaptive_depth_max: usize,
    /// Tapered beam width retained before expanding depth `d >= 2` (ADR-0023, default `5`).
    #[serde(default = "default_tapered_beam_d2")]
    pub tapered_beam_d2: usize,
    /// Soft time guard in microseconds for `d >= 2` expansion only (ADR-0023, default `1600`).
    #[serde(default = "default_soft_budget_us")]
    pub soft_budget_us: u64,
    /// Dynamic runtime gate: suppresses ballistic impulses (`BulletJump`/`AirRoll`/`GroundRoll`)
    /// while firing at a nearby capture target (`<= 12 m`) or during the `0.35 s` post-combat settle.
    #[serde(default)]
    pub suppress_ballistic_impulse: bool,
}

fn default_bj_min_clear() -> f32 { 4.4 }
fn default_bj_min_clr() -> f32 { 0.36 }
fn default_commit_scale() -> f32 { 0.85 }
fn default_allow_true() -> bool { true }
fn default_adaptive_depth_max() -> usize { 3 }
fn default_tapered_beam_d2() -> usize { 5 }
fn default_soft_budget_us() -> u64 { 1600 }

impl TasMpcConfig {
    pub const fn default_const() -> Self {
        Self {
            depth: 2,
            step_dt: 0.45,
            beam_width: 8,
            tau_lag_s: 0.028,
            r_comfort: 0.52,
            w_clear: 0.28,
            w_energy: 0.012,
            w_switch: 0.055,
            hysteresis_bonus: 0.010,
            interact_stop: None,
            combat_stop: None,
            allow_melee_slam: false,
            allow_operator: false,
            allow_titania: true,
            allow_wukong: true,
            allow_volt: true,
            allow_gauss: true,
            allow_nova: true,
            bj_min_clear: 4.4,
            bj_min_clr: 0.36,
            commit_scale: 0.85,
            active_vehicle: VehicleKind::None,
            archwing_blink_ready: false,
            allow_zephyr: true,
            adaptive_depth_max: 3,
            tapered_beam_d2: 5,
            soft_budget_us: 1600,
            suppress_ballistic_impulse: false,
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
fn action_dt(act: TasAction, profile: MovementProfile, cfg: &TasMpcConfig) -> f32 {
    let fast_parkour = cfg.interact_stop.is_none()
        && !matches!(profile, MovementProfile::TitaniaFlight | MovementProfile::WukongCloud);
    match act {
        TasAction::TransferenceToggle => 0.22,
        TasAction::VoidSling { charge_s, .. } => (0.24 + charge_s.clamp(0.0, 0.35) * 0.50).clamp(0.24, 0.42),
        // On open parkour corridors (no `[X]` interact brake and non-flight frame), match flat/ramp
        // Warframe parkour step durations to real impulse/turn cadence so a 0.45 s `step_dt` never
        // stretches `BulletJump -> AirRoll` to 25+ m and causes `Sprint(D0) -> BulletJump(D1)`
        // horizon procrastination on standard 12-22 m Void rooms. Keep full `cfg.step_dt` on steep
        // climbs (`pitch > 0.28`, full apex reach) and near `[X]` stops (full overshoot lookahead).
        TasAction::BulletJump { pitch, .. } if fast_parkour && pitch <= 0.28 => cfg.step_dt.min(0.30),
        TasAction::AirRoll { .. } | TasAction::GlideRoll { .. } if fast_parkour => cfg.step_dt.min(0.36),
        TasAction::DoubleJump { .. } | TasAction::BrakeDoubleJump if fast_parkour => cfg.step_dt.min(0.32),
        TasAction::GroundRoll { .. } => cfg.step_dt.min(0.34),
        TasAction::Slide { .. } if fast_parkour => cfg.step_dt.min(0.32),
        TasAction::Sprint { .. } if fast_parkour => cfg.step_dt.min(0.35),
        TasAction::AbilityCast(_) => 0.15,
        TasAction::WormholeCast { .. } => 0.25,
        _ => cfg.step_dt,
    }
}

/// Clamps `act_dt` near `eval_goal` so high-`speed_scale` sprints/slides stop at extraction/interact
/// goals instead of overshooting into a dead-end back wall on depth 0/1.
#[inline]
#[allow(clippy::too_many_arguments)]
fn clamped_action_dt(
    act: TasAction,
    profile: MovementProfile,
    pos: [f32; 3],
    eval_goal: [f32; 3],
    local_goal: [f32; 3],
    direct_interact_target: Option<[f32; 3]>,
    physics: &TasPhysics,
    cfg: &TasMpcConfig,
) -> f32 {
    let mut act_dt = action_dt(act, profile, cfg);
    if matches!(act, TasAction::Sprint { .. } | TasAction::Slide { .. }) {
        let target = direct_interact_target.unwrap_or(eval_goal);
        let eff_spd = if direct_interact_target.is_some() {
            8.5
        } else {
            (physics.model.sprint_speed * physics.speed_scale).max(8.5)
        };
        let dist_g = d3(pos, target);
        if dist_g < eff_spd * act_dt {
            act_dt = (dist_g / eff_spd).clamp(0.10, act_dt);
        }
    } else if matches!(act, TasAction::FlightThrust3D { .. }) {
        act_dt = act_dt.min(0.42);
        let dist_g = d3(pos, local_goal);
        if cfg.active_vehicle == VehicleKind::Archwing && dist_g < 26.0 {
            act_dt = (dist_g / physics.abilities.archwing_afterburner_speed.max(34.0))
                .clamp(0.08, act_dt);
        } else if dist_g < 14.0 {
            act_dt = (dist_g / 28.0).clamp(0.12, act_dt);
        }
    }
    act_dt
}

#[inline]
fn terminal_buff_credit(
    profile: MovementProfile,
    mode: MoveMode,
    buff_remaining_s: f32,
    sling_energy: f32,
    has_interact_stop: bool,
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
    } else if profile == MovementProfile::WukongCloud && mode == MoveMode::Flight3D && buff_remaining_s > 0.2 {
        let mult = (profile.air_speed_m_s() / 14.0).clamp(1.0, 2.5);
        v_end.min(buff_remaining_s) * (1.0 - 1.0 / mult) * 0.5
    } else if profile == MovementProfile::TitaniaFlight && mode == MoveMode::Flight3D {
        let mult = (profile.air_speed_m_s() / 14.0).clamp(1.0, 2.5);
        v_end.min(4.0) * (1.0 - 1.0 / mult) * 0.45
    } else if mode == MoveMode::OperatorSling && sling_energy >= 25.0 && !has_interact_stop {
        // Credit remaining Operator Void Sling charges beyond the short MPC horizon (including
        // when this room's doorway was absorbed into `v_end = 0.0`) so open corridors decisively
        // enter 35+ m/s Operator Void Sling instead of looping slower 15 m/s BulletJump+AirRoll.
        let slings_left = (sling_energy / 25.0).floor().min(3.0);
        slings_left * 0.28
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

/// Maximum waist-ray lookahead (m) for penalizing grounded moves before a `PopUpBarrier`.
const POPUP_BARRIER_VAULT_DIST_M: f32 = 2.5;
/// Lateral padding (m) around `PopUpBarrier` AABBs (matches Warframe capsule radius).
const POPUP_BARRIER_AABB_PAD_M: f32 = 0.35;
/// Score penalty applied to grounded `Sprint`/`GroundRoll`/`Slide` when a `PopUpBarrier`
/// sits within `2.5 m` ahead along the corridor so `TasMpc` proactively vaults over it.
const POPUP_BARRIER_GROUND_PEN: f32 = 2.5;

/// True when any dynamic obstacle matching `pred` (padded by `pad_xz` / `pad_y`) intersects
/// a ray of length `dist_m` starting at `pos + (0, ray_y_offset, 0)` along the 3D corridor descent.
fn dynamic_obstacle_ahead(
    pos: [f32; 3],
    corridor: &NavigationCorridor,
    world: &TasWorldRef<'_>,
    ray_y_offset: f32,
    dist_m: f32,
    pad_xz: f32,
    pad_y: f32,
    pred: impl Fn(&wf_spatial::physx::DynamicObstacle) -> bool,
) -> bool {
    let desc = corridor.descent_dir_los(pos, world.geom);
    let len3 = (desc[0] * desc[0] + desc[1] * desc[1] + desc[2] * desc[2]).sqrt();
    if len3 <= 1e-4 {
        return false;
    }
    let dir = [desc[0] / len3, desc[1] / len3, desc[2] / len3];
    let ray_a = [pos[0], pos[1] + ray_y_offset, pos[2]];
    let ray_b = [
        ray_a[0] + dir[0] * dist_m,
        ray_a[1] + dir[1] * dist_m,
        ray_a[2] + dir[2] * dist_m,
    ];
    world.dynamics.iter().any(|d| {
        if !pred(d) {
            return false;
        }
        let lo = [d.lo[0] - pad_xz, d.lo[1] - pad_y, d.lo[2] - pad_xz];
        let hi = [d.hi[0] + pad_xz, d.hi[1] + pad_y, d.hi[2] + pad_xz];
        crate::air_field::seg_aabb_hit(ray_a, ray_b, lo, hi).is_some()
    })
}

/// True when a `PopUpBarrier` blocks a `<= 2.5 m` waist-height ray along the 3D corridor descent.
fn popup_barrier_ahead(
    pos: [f32; 3],
    corridor: &NavigationCorridor,
    world: &TasWorldRef<'_>,
) -> bool {
    dynamic_obstacle_ahead(
        pos,
        corridor,
        world,
        0.75,
        POPUP_BARRIER_VAULT_DIST_M,
        POPUP_BARRIER_AABB_PAD_M,
        0.15,
        |d| d.kind == wf_spatial::physx::DynamicObstacleKind::PopUpBarrier,
    )
}

/// True when a narrow static doorway (`Wall Clearance < 0.70 m`), a dynamic `DoorLeaf`, or a
/// sharp corridor turn (`> 35 deg`) sits within `6 m` ahead along the navigation corridor.
fn passage_ahead(
    pos: [f32; 3],
    corridor: &NavigationCorridor,
    world: &TasWorldRef<'_>,
) -> bool {
    let dir_near = corridor.descent_dir_los_range(pos, world.geom, 2.5);
    let dir_far = corridor.descent_dir_los_range(pos, world.geom, 6.0);
    let nl = dir_near[0].hypot(dir_near[2]);
    let fl = dir_far[0].hypot(dir_far[2]);
    let sharp_turn = nl > 1e-3
        && fl > 1e-3
        && ((dir_near[0] * dir_far[0] + dir_near[2] * dir_far[2]) / (nl * fl)) < 0.819;
    if sharp_turn {
        return true;
    }
    let tight_static = world.geom.is_some_and(|g| {
        [1.5f32, 3.0, 4.5, 5.8].iter().any(|&dist| {
            let p = [
                pos[0] + dir_near[0] * dist,
                pos[1] + dir_near[1] * dist + 1.15,
                pos[2] + dir_near[2] * dist,
            ];
            g.point_distance(p, 1.0) < 0.70
        })
    });
    if tight_static {
        return true;
    }
    dynamic_obstacle_ahead(
        pos,
        corridor,
        world,
        1.0,
        6.0,
        0.55,
        0.25,
        |d| d.kind == wf_spatial::physx::DynamicObstacleKind::DoorLeaf,
    )
}

#[inline]
fn is_horiz_parkour_impulse(act: TasAction, climb_dy: f32) -> bool {
    match act {
        TasAction::BulletJump { pitch, .. } => climb_dy <= 1.5 && pitch <= 0.35,
        TasAction::DoubleJump { .. }
        | TasAction::BrakeDoubleJump
        | TasAction::AirRoll { .. }
        | TasAction::GlideRoll { .. }
        | TasAction::GroundRoll { .. } => climb_dy <= 1.5,
        _ => false,
    }
}

/// Suppresses horizontal parkour impulses inside passage zones or when a continuous
/// `r = 0.52 m` capsule sweep clips a thin doorframe; preserves vertical climbs (`dy > 1.5 m`)
/// and planned chasm crossings (`over_chasm`).
#[allow(clippy::too_many_arguments)]
fn horiz_impulse_passage_penalty(
    act: TasAction,
    start_pos: [f32; 3],
    res: &StepResult,
    local_goal: [f32; 3],
    in_passage: bool,
    over_chasm: bool,
    sweep_thin_frame: bool,
    world: &TasWorldRef<'_>,
) -> f32 {
    if over_chasm || res.hit_wall {
        return 0.0;
    }
    let climb_dy = local_goal[1] - start_pos[1];
    if !is_horiz_parkour_impulse(act, climb_dy) {
        return 0.0;
    }
    let tight_frame = in_passage
        || res.min_clearance < 0.52
        || (sweep_thin_frame
            && world.geom.is_some_and(|g| {
                let cap = wf_spatial::physx::Capsule { radius: 0.52, height: 1.15 };
                let mid = if res.points.len() >= 3 {
                    res.points[res.points.len() / 2]
                } else {
                    [
                        0.5 * (start_pos[0] + res.state.pos[0]),
                        0.5 * (start_pos[1] + res.state.pos[1]),
                        0.5 * (start_pos[2] + res.state.pos[2]),
                    ]
                };
                let lift = |p: [f32; 3]| [p[0], p[1] + 0.40, p[2]];
                g.capsule_sweep(lift(start_pos), lift(mid), cap).is_some()
                    || g.capsule_sweep(lift(mid), lift(res.state.pos), cap).is_some()
            }));
    if tight_frame { 4.0 } else { 0.0 }
}

/// Weighted lateral clearance penalty for one MPC step, with a strong ramp below `0.50 m`
/// on horizontal travel (`climb_dy <= 1.5 m`) so trajectories stay off walls instead of skimming `0.41..0.44 m`.
#[inline]
fn step_clearance_penalty(
    min_clearance: f32,
    eff_comfort: f32,
    eff_w_clear: f32,
    dt: f32,
    climb_dy: f32,
) -> f32 {
    let soft = eff_w_clear * (eff_comfort - min_clearance).max(0.0) * dt;
    if climb_dy > 1.5 {
        return soft;
    }
    let tight = (0.50 - min_clearance).max(0.0);
    soft + (tight * 4.5 + tight * tight * 35.0) * dt
}

#[inline]
fn is_grounded_barrier_move(act: TasAction) -> bool {
    matches!(
        act,
        TasAction::Sprint { .. } | TasAction::GroundRoll { .. } | TasAction::Slide { .. }
    )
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
    /// Live / depth-0 wall clearance (m), decoupled from depth-1..3 horizon rollout touches.
    pub min_clearance: f32,
    pub mode: MoveMode,
    pub best_cost: f32,
    /// Top-5 evaluated candidates (chosen + top rejected alternatives with scores/reasons, ADR-0015).
    pub candidates: Vec<wf_spatial::telemetry::ManeuverCandidate>,
}

/// Closest-approach fraction `u in [0, 1]` along segment `a -> b` when the trajectory passes
/// within `radius` of a fly-through waypoint `goal`.
#[inline]
fn segment_goal_hit_u(a: [f32; 3], b: [f32; 3], goal: [f32; 3], radius: f32) -> Option<f32> {
    // Doorway portals span ~2.6 m vertically above floor level; use XZ projection + doorway
    // height cylinder (`dy ∈ [-0.85, +2.60]`) so high-speed airborne BulletJump -> AirRoll and
    // VoidSling flying 1.5-2.4 m above the doorway threshold absorb cleanly instead of losing to Sprint.
    let dx = b[0] - a[0];
    let dz = b[2] - a[2];
    let len_xz2 = dx * dx + dz * dz;
    let u = if len_xz2 > 1e-6 {
        (((goal[0] - a[0]) * dx + (goal[2] - a[2]) * dz) / len_xz2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cx = a[0] + dx * u;
    let cy = a[1] + (b[1] - a[1]) * u;
    let cz = a[2] + dz * u;
    let err_xz = (cx - goal[0]).hypot(cz - goal[2]);
    let dy = cy - goal[1];
    (err_xz <= radius && (-0.85..=2.60).contains(&dy)).then_some(u)
}

#[derive(Clone)]
struct BeamNode {
    state: AgentState,
    first_action: TasAction,
    t_elapsed: f32,
    clear_pen: f32,
    barrier_pen: f32,
    sprint_pen: f32,
    energy_sum: f32,
    switch_pen: f32,
    climb_credit: f32,
    wall_hits: u32,
    reached_goal: bool,
    depth0_clearance: f32,
    horizon_min_clearance: f32,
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
    plan_mpc_with_reachability(
        state,
        profile,
        physics,
        air_field,
        world,
        prev_action,
        cfg,
        crate::planners::default_parkour_reachability(),
    )
}

/// Runs receding-horizon Beam Search Kinodynamic MPC with an explicit live `ReachabilityTable`.
#[allow(clippy::too_many_arguments)]
pub fn plan_mpc_with_reachability(
    state: &AgentState,
    profile: MovementProfile,
    physics: &TasPhysics,
    air_field: &AirField,
    world: &TasWorldRef<'_>,
    prev_action: Option<TasAction>,
    cfg: &TasMpcConfig,
    reachability: &wf_spatial::reachability::ReachabilityTable,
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
    // When within 8 m on the same floor with clear eye-level LOS to `[X]` interact_stop, score
    // directly against `interact_stop` so a stale pre-kill corridor never pulls Sprint into orbiting.
    let direct_interact_target = cfg.interact_stop.filter(|&stop| {
        d3(root_state.pos, stop) <= 8.0
            && (stop[1] - root_state.pos[1]).abs() <= 2.2
            && world.geom.map_or(true, |g| {
                let eye = [root_state.pos[0], root_state.pos[1] + 1.15, root_state.pos[2]];
                let stop_eye = [stop[0], stop[1] + 1.15, stop[2]];
                g.raycast(eye, stop_eye).is_none()
            })
    });
    let eval_goal = direct_interact_target.unwrap_or(local_goal);
    let v_nom_direct = profile.air_speed_m_s().max(1.0);
    let cost_to_go = |p: [f32; 3]| -> f32 {
        if let Some(stop) = direct_interact_target {
            d3(p, stop) / v_nom_direct
        } else {
            air_field.cost_to_go(p)
        }
    };
    let popup_barrier_root = root_state.grounded && popup_barrier_ahead(root_state.pos, air_field, world);
    let gauss_cancel_root = profile == MovementProfile::GaussRush
        && gauss_needs_pre_turn_cancel(&root_state, local_goal, air_field, world, &physics.abilities);
    let tight_or_sharp_ahead = passage_ahead(root_state.pos, air_field, world);
    let near_interact_precision = cfg.interact_stop.is_some_and(|stop| {
        d3(root_state.pos, stop) <= 10.0 && (stop[1] - root_state.pos[1]).abs() <= 2.5
    });
    let suppress_impulse = near_interact_precision || cfg.suppress_ballistic_impulse;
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

    // Depth 0 expansion from lag-compensated root with exact Tube-MPC `r_eff`
    // (no capsule-shrinking retry and no 8-ray `wedged_in_contact` fallback, ADR-0021).
    crate::planners::generate_for_medium_with_reachability(
        &root_state,
        profile,
        &physics.abilities,
        air_field,
        world,
        cfg,
        r_eff,
        true,
        reachability,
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
                r_eff,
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
        let act_dt = clamped_action_dt(act, profile, root_state.pos, eval_goal, local_goal, direct_interact_target, physics, cfg);
        let (res, veh_pen) = step_mpc_branch(
            physics,
            &root_state,
            act,
            act_dt,
            r_eff,
            profile,
            local_goal,
            cfg,
            world,
            true,
        );
        let climb_dy = local_goal[1] - root_state.pos[1];
        let eff_comfort = if res.state.mode == MoveMode::Flight3D { cfg.r_comfort } else { cfg.r_comfort.min(0.55) };
        let eff_w_clear = if res.state.mode == MoveMode::Flight3D { cfg.w_clear.max(0.55) } else { cfg.w_clear };
        let clear_pen = step_clearance_penalty(res.min_clearance, eff_comfort, eff_w_clear, act_dt, climb_dy);
        let mut barrier_pen = if popup_barrier_root && is_grounded_barrier_move(act) {
            POPUP_BARRIER_GROUND_PEN
        } else {
            0.0
        };
        let switch_pen = if mode_family(res.state.mode) != mode_family(root_state.mode) { 1.0 } else { 0.0 };
        let interact_pen =
            interact_penalty(profile, res.state.mode, res.state.pos, cfg, &physics.abilities);
        // Prevent overshooting or jumping off a target platform within 14 m of `interact_stop`
        // (capture target / console / pressure plate). Persisted in `barrier_pen` across depths.
        if let Some(stop) = cfg.interact_stop {
            if d3(root_state.pos, stop) <= 14.0
                && root_state.pos[1] >= stop[1] - 0.8
                && res.state.pos[1] < stop[1] - 1.0
            {
                barrier_pen += 18.0;
            }
        }
        let is_ballistic_impulse = matches!(
            act,
            TasAction::BulletJump { .. }
                | TasAction::AirRoll { .. }
                | TasAction::GlideRoll { .. }
                | TasAction::GroundRoll { .. }
        );
        if suppress_impulse && is_ballistic_impulse {
            barrier_pen += 20.0;
        }
        let root_over_chasm = air_field.is_jump_segment(root_state.pos);
        barrier_pen += horiz_impulse_passage_penalty(
            act,
            root_state.pos,
            &res,
            local_goal,
            tight_or_sharp_ahead,
            root_over_chasm,
            true,
            world,
        );
        let chasm_pen = if goal_has_floor {
            chasm_penalty(&res.state, local_goal, air_field.is_jump_segment(root_state.pos), world)
        } else {
            0.0
        };
        let gauss_turn_pen = if gauss_cancel_root && res.state.mode == MoveMode::SpeedSprint {
            4.5
        } else {
            0.0
        };
        let falling_fast = !root_state.grounded && root_state.vel[1] < -5.2;
        let hyst = if falling_fast && matches!(act, TasAction::LandingCancel { .. }) {
            // Never let `Sprint` win a tie-breaker over `LandingCancel` via hysteresis on a fast
            // descent (eating Warframe's 1.5 s heavy-landing stagger after a 34 m/s AirRoll!).
            cfg.hysteresis_bonus.max(0.06)
        } else if falling_fast && matches!(act, TasAction::Sprint { .. }) {
            0.0
        } else if action_matches_prev(act, prev_action) {
            if matches!(act, TasAction::BulletJump { .. }) {
                cfg.hysteresis_bonus.max(0.045)
            } else {
                cfg.hysteresis_bonus
            }
        } else {
            0.0
        };
        let wall_hits = u32::from(res.hit_wall);
        // Fly-through portal absorption: when passing cleanly within 1.65 m of a non-interact
        // doorway waypoint (`<= 18 m` away, collision-free, `min_clearance >= 0.40 m`) AND the
        // step's actual endpoint does NOT overshoot > 4.5 m past the portal into a dead-end far
        // wall, credit exact crossing time `u * act_dt` with `v_end = 0`. Preventing >4.5 m
        // overshoot absorption stops 35 m/s AirRoll & 22 m VoidSling from rocketing 15-25 m past
        // 90-deg doorway turns (`tas_1796394195114` 8.8s, 44.8s, 57.3s boomerang loops).
        let hit_u = (cfg.interact_stop.is_none()
            && wall_hits == 0
            && res.min_clearance >= 0.40
            && d3(root_state.pos, eval_goal) <= 18.0
            && d3(res.state.pos, eval_goal) <= 4.5)
            .then(|| segment_goal_hit_u(root_state.pos, res.state.pos, eval_goal, 1.65))
            .flatten();
        let reached_goal = hit_u.is_some();
        let step_t = hit_u.map_or(act_dt, |u| (u * act_dt).max(0.05));
        let v_end = if reached_goal { 0.0 } else { cost_to_go(res.state.pos) };
        let buff_credit = if gauss_cancel_root {
            0.0
        } else {
            terminal_buff_credit(profile, res.state.mode, res.state.buff_remaining_s, res.state.sling_energy, cfg.interact_stop.is_some(), v_end, &physics.abilities)
        };
        // Operator Void Sling energy regenerates for free at ~30/s; weight it lightly (0.05x)
        // so `w_energy` stays a tie-breaker instead of adding a fake +0.30 s penalty that blocks
        // legitimate 20 m Void Slings in favor of slower Warframe Sprint/BulletJump.
        let eff_energy = if res.state.mode == MoveMode::OperatorSling {
            res.energy_used * 0.05
        } else {
            res.energy_used
        };
        let climb_credit = if climb_dy > 2.2 && res.state.pos[1] > root_state.pos[1] + 0.6 {
            ((res.state.pos[1] - root_state.pos[1]).min(climb_dy) * 0.09).clamp(0.0, 0.35)
        } else {
            0.0
        };
        let sprint_procrast_pen = if root_state.grounded
            && cfg.interact_stop.is_none()
            && !suppress_impulse
            && !tight_or_sharp_ahead
            && !is_near_combat(root_state.pos, cfg.combat_stop, world.geom)
            && matches!(act, TasAction::Sprint { .. })
            && d3(root_state.pos, eval_goal) > 4.5
            && climb_dy <= 1.8
            && local_clr >= 0.70
        {
            0.26
        } else {
            0.0
        };
        let score = step_t
            + v_end
            + clear_pen
            + barrier_pen
            + sprint_procrast_pen
            + cfg.w_energy * eff_energy
            + cfg.w_switch * switch_pen
            + interact_pen
            + chasm_pen
            + veh_pen
            + gauss_turn_pen
            + (wall_hits as f32) * 12.0
            - buff_credit
            - climb_credit
            - hyst;
        let mut actions = [act; 4];
        actions[0] = act;
        beam.push(BeamNode {
            state: res.state,
            first_action: act,
            t_elapsed: step_t,
            clear_pen,
            barrier_pen,
            sprint_pen: sprint_procrast_pen,
            energy_sum: eff_energy,
            switch_pen,
            climb_credit,
            wall_hits,
            reached_goal,
            depth0_clearance: local_clr.min(res.min_clearance),
            horizon_min_clearance: res.min_clearance,
            score,
            actions,
            depth: 1,
        });
    }
    // Keep clean setup actions (AbilityCast / TransferenceToggle) alive past depth 0
    // so depth 1..eff_depth evaluates their multi-step speed/flight payoff.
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
    let root_climb_dy = local_goal[1] - root_state.pos[1];
    let root_over_chasm = !root_state.grounded
        && world.geom.is_some()
        && TasPhysics::find_floor_below(root_state.pos, world.geom, 0.4, 6.5).is_none();
    let root_desc = air_field.descent_dir_los(root_state.pos, world.geom);
    let root_jump_seg = air_field.is_jump_segment(root_state.pos);
    // Expand to `adaptive_depth_max` on grounded climbs/jump segments (`BJ -> DJ -> AirRoll` = 3 steps),
    // airborne chasm crossings, or setup actions; airborne climbs only have 2 air impulses left.
    let adaptive_trigger = (root_state.grounded && (root_climb_dy > 1.5 || root_desc[1] > 0.24 || root_jump_seg))
        || root_over_chasm
        || !preserved.is_empty();
    let eff_depth = if adaptive_trigger {
        cfg.adaptive_depth_max.clamp(depth, 4)
    } else {
        depth
    };
    trim_beam(&mut beam, cfg.beam_width);
    if eff_depth > 1 {
        for p in preserved {
            if !beam.iter().any(|n| n.first_action.kind_id() == p.first_action.kind_id()) {
                beam.push(p);
            }
        }
    }

    // Depths 1..eff_depth (tapered to `tapered_beam_d2` before `d >= 2`, guarded by `soft_budget_us`).
    for d in 1..eff_depth {
        next_beam.clear();
        let mut budget_exceeded = false;
        for node in &beam {
            if d >= 2 && t0.elapsed().as_micros() as u64 >= cfg.soft_budget_us {
                budget_exceeded = true;
                break;
            }
            // Do not waste budget expanding dead wall-hit branches if clean branches exist.
            if node.wall_hits > 0 && beam[0].wall_hits == 0 {
                continue;
            }
            // Absorbing terminal state: once a branch reaches local_goal, carry it forward without
            // forcing extra steps that overshoot the goal and inflate t_elapsed.
            let terminal_r = if direct_interact_target.is_some() { 1.5 } else { 2.5 };
            if node.reached_goal || d3(node.state.pos, eval_goal) <= terminal_r {
                next_beam.push(node.clone());
                continue;
            }
            cands.clear();
            crate::planners::generate_for_medium_with_reachability(
                &node.state,
                profile,
                &physics.abilities,
                air_field,
                world,
                cfg,
                r_eff,
                false,
                reachability,
                &mut cands,
            );
            let popup_barrier_node = node.state.grounded && popup_barrier_ahead(node.state.pos, air_field, world);
            let passage_node = passage_ahead(node.state.pos, air_field, world);
            for &act in &cands {
                eval_branches += 1;
                let act_dt = clamped_action_dt(act, profile, node.state.pos, eval_goal, local_goal, direct_interact_target, physics, cfg);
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
                let wall_hits = node.wall_hits + u32::from(res.hit_wall);
                let hit_u = (cfg.interact_stop.is_none()
                    && wall_hits == 0
                    && res.min_clearance >= 0.40
                    && d3(node.state.pos, eval_goal) <= 18.0
                    && d3(res.state.pos, eval_goal) <= 4.5)
                    .then(|| segment_goal_hit_u(node.state.pos, res.state.pos, eval_goal, 1.65))
                    .flatten();
                let reached_goal = hit_u.is_some();
                let step_t = hit_u.map_or(act_dt, |u| (u * act_dt).max(0.05));
                let t_elapsed = node.t_elapsed + step_t;
                let eff_comfort = if res.state.mode == MoveMode::Flight3D { cfg.r_comfort } else { cfg.r_comfort.min(0.55) };
                let eff_w_clear = if res.state.mode == MoveMode::Flight3D { cfg.w_clear.max(0.55) } else { cfg.w_clear };
                let climb_dy_node = local_goal[1] - node.state.pos[1];
                let clear_pen = node.clear_pen
                    + step_clearance_penalty(res.min_clearance, eff_comfort, eff_w_clear, step_t, climb_dy_node);
                let mut barrier_pen = node.barrier_pen
                    + if popup_barrier_node && is_grounded_barrier_move(act) {
                        POPUP_BARRIER_GROUND_PEN
                    } else {
                        0.0
                    };
                if suppress_impulse
                    && matches!(
                        act,
                        TasAction::BulletJump { .. }
                            | TasAction::AirRoll { .. }
                            | TasAction::GlideRoll { .. }
                            | TasAction::GroundRoll { .. }
                    )
                {
                    barrier_pen += 20.0;
                }
                barrier_pen += horiz_impulse_passage_penalty(
                    act,
                    node.state.pos,
                    &res,
                    local_goal,
                    passage_node,
                    root_jump_seg || air_field.is_jump_segment(node.state.pos),
                    false,
                    world,
                );
                let eff_step_energy = if res.state.mode == MoveMode::OperatorSling {
                    res.energy_used * 0.05
                } else {
                    res.energy_used
                };
                let energy_sum = node.energy_sum + eff_step_energy;
                let switch_pen = node.switch_pen
                    + if mode_family(res.state.mode) != mode_family(node.state.mode) { 1.0 } else { 0.0 };
                let interact_pen = interact_penalty(profile, res.state.mode, res.state.pos, cfg, &physics.abilities);
                let chasm_pen = if goal_has_floor {
                    chasm_penalty(&res.state, local_goal, root_jump_seg, world)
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
                let hyst = if action_matches_prev(node.first_action, prev_action) {
                    if matches!(node.first_action, TasAction::BulletJump { .. }) {
                        cfg.hysteresis_bonus.max(0.045)
                    } else {
                        cfg.hysteresis_bonus
                    }
                } else {
                    0.0
                };
                let v_end = if reached_goal { 0.0 } else { cost_to_go(res.state.pos) };
                let buff_credit = if gauss_cancel_node {
                    0.0
                } else {
                    terminal_buff_credit(profile, res.state.mode, res.state.buff_remaining_s, res.state.sling_energy, cfg.interact_stop.is_some(), v_end, &physics.abilities)
                };
                let score = t_elapsed
                    + v_end
                    + clear_pen
                    + barrier_pen
                    + node.sprint_pen
                    + cfg.w_energy * energy_sum
                    + cfg.w_switch * switch_pen
                    + interact_pen
                    + chasm_pen
                    + veh_pen
                    + gauss_turn_pen
                    + (wall_hits as f32) * 12.0
                    - buff_credit
                    - node.climb_credit
                    - hyst;
                let mut actions = node.actions;
                actions[d] = act;
                next_beam.push(BeamNode {
                    state: res.state,
                    first_action: node.first_action,
                    t_elapsed,
                    clear_pen,
                    barrier_pen,
                    sprint_pen: node.sprint_pen,
                    energy_sum,
                    switch_pen,
                    climb_credit: node.climb_credit,
                    wall_hits,
                    reached_goal,
                    depth0_clearance: node.depth0_clearance,
                    horizon_min_clearance: node.horizon_min_clearance.min(res.min_clearance),
                    score,
                    actions,
                    depth: d + 1,
                });
            }
        }
        if budget_exceeded || next_beam.is_empty() {
            break;
        }
        // Never trade a collision-free depth-d beam for a depth-(d+1) beam where every continuation hits a wall.
        if beam.first().is_some_and(|n| n.wall_hits == 0)
            && !next_beam.iter().any(|n| n.wall_hits == 0)
        {
            break;
        }
        let keep_k = if d + 1 >= 2 && d + 1 < eff_depth {
            cfg.tapered_beam_d2.max(1)
        } else {
            cfg.beam_width
        };
        trim_beam(&mut next_beam, keep_k);
        std::mem::swap(&mut beam, &mut next_beam);
    }

    let root_v = cost_to_go(root_state.pos);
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
        } else if node.horizon_min_clearance < cfg.r_comfort * 0.5 {
            "low_clearance".to_owned()
        } else if node.switch_pen > 0.0 {
            "mode_switch_cost".to_owned()
        } else {
            "lower_score".to_owned()
        };
        let end_v = if node.reached_goal { 0.0 } else { cost_to_go(node.state.pos) };
        let progress = (root_v - end_v) / node.t_elapsed.max(0.1);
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
        let dir = air_field.descent_dir_los(root_state.pos, world.geom);
        let fallback = TasAction::Sprint { dir: norm2([dir[0], dir[2]]) };
        BeamNode {
            state: root_state,
            first_action: fallback,
            t_elapsed: cfg.step_dt,
            clear_pen: 0.0,
            barrier_pen: 0.0,
            sprint_pen: 0.0,
            energy_sum: 0.0,
            switch_pen: 0.0,
            climb_credit: 0.0,
            wall_hits: 0,
            reached_goal: false,
            depth0_clearance: local_clr.min(TasPhysics::sample_clearance(root_state.pos, world)),
            horizon_min_clearance: TasPhysics::sample_clearance(root_state.pos, world),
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
        let act_dt = clamped_action_dt(best.actions[i], profile, cur.pos, eval_goal, local_goal, direct_interact_target, physics, cfg);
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
        min_clearance: local_clr,
        mode: best.state.mode,
        best_cost: best.score,
        candidates: top_candidates,
    }
}

/// Penalizes terminating an airborne maneuver or running low on sling energy directly above a
/// bottomless chasm (`> 7.5 m` with no floor below) so Operator/Warframe lands on walkways
/// instead of falling into out-of-bounds respawn pits that teleport 50+ m backwards.
fn chasm_penalty(
    st: &AgentState,
    local_goal: [f32; 3],
    on_jump_seg: bool,
    world: &TasWorldRef<'_>,
) -> f32 {
    if world.pits.iter().any(|p| p.contains(st.pos)) {
        return 12.0;
    }
    if st.grounded || st.mode == MoveMode::Flight3D {
        return 0.0;
    }
    let Some(g) = world.geom else {
        return 0.0;
    };
    let probe_drop = (st.pos[1] - local_goal[1] + 4.0).clamp(7.5, 22.0);
    let a = [st.pos[0], st.pos[1] + 0.35, st.pos[2]];
    let b = [st.pos[0], st.pos[1] - probe_drop, st.pos[2]];
    if g.raycast_normal(a, b).is_some_and(|(_, n)| n[1] >= 0.55) {
        return 0.0;
    }
    // Mid-flight across a planned horizontal jump/gap-leap segment or carrying high horizontal
    // momentum (e.g. BulletJump / AirRoll / AimGlide with controlled descent vy > -3.0) toward a
    // verified walkable floor (`n.y >= 0.55`, never a vertical pit wall!) 6..12 m ahead:
    let spd_xz = st.speed_xz();
    if st.vel[1] > -3.0 && spd_xz >= 14.0 && st.pos[1] >= local_goal[1] - 2.0 {
        if on_jump_seg {
            return 0.0;
        }
        let ux = st.vel[0] / spd_xz;
        let uz = st.vel[2] / spd_xz;
        for ahead in [6.0f32, 11.5] {
            let fx = st.pos[0] + ux * ahead;
            let fz = st.pos[2] + uz * ahead;
            if g.raycast_normal([fx, st.pos[1] + 1.0, fz], [fx, st.pos[1] - probe_drop, fz])
                .is_some_and(|(_, n)| n[1] >= 0.55)
            {
                return 0.0;
            }
        }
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
    if nodes.iter().any(|n| n.wall_hits == 0) {
        nodes.retain(|n| n.wall_hits == 0);
    }
    let cmp = |a: &BeamNode, b: &BeamNode| {
        a.wall_hits
            .cmp(&b.wall_hits)
            .then_with(|| a.score.total_cmp(&b.score))
    };
    if nodes.len() > k {
        nodes.select_nth_unstable_by(k, cmp);
        nodes.truncate(k);
    }
    nodes.sort_unstable_by(cmp);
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
    if dist > 16.0 {
        return false;
    }
    let dy = (stop[1] - pos[1]).abs();
    let same_floor = dy <= 3.5;
    if dist <= 9.0 && same_floor {
        return true;
    }
    if dy > 8.0 {
        return false;
    }
    let eye = [pos[0], pos[1] + 1.45, pos[2]];
    let tgt = [stop[0], stop[1] + 1.15, stop[2]];
    geom.map_or(same_floor, |g| g.raycast(eye, tgt).is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fly_through_doorway_prefers_bullet_jump_while_interact_stop_brakes() {
        let physics = TasPhysics::default();
        let goal = [0.0, 0.0, 8.0];
        let af = NavigationCorridor::from_pts(
            vec![[0.0, 0.0, 0.0], goal],
            goal,
            MovementProfile::UniversalParkour,
            0,
        );
        let st = AgentState {
            pos: [0.0, 0.0, 0.0],
            vel: [0.0, 0.0, 6.0],
            grounded: true,
            grounded_ticks: 4,
            mode: MoveMode::ParkourGround,
            air_jumps: 1,
            air_roll_ok: true,
            ..AgentState::default()
        };
        let world = TasWorldRef::default();

        // Non-interact doorway waypoint 8 m ahead: BulletJump crosses in ~0.35 s and beats Sprint/GroundRoll.
        let cfg_open = TasMpcConfig::default();
        let plan_open = plan_mpc(
            &st,
            MovementProfile::UniversalParkour,
            &physics,
            &af,
            &world,
            None,
            &cfg_open,
        );
        assert!(
            matches!(plan_open.action, TasAction::BulletJump { .. }),
            "expected BulletJump through open 8 m doorway waypoint, got {:?}",
            plan_open.action
        );

        // `[X]` interact stop 8 m ahead: must NOT rocket past with BulletJump.
        let mut cfg_stop = TasMpcConfig::default();
        cfg_stop.interact_stop = Some(goal);
        let plan_stop = plan_mpc(
            &st,
            MovementProfile::UniversalParkour,
            &physics,
            &af,
            &world,
            None,
            &cfg_stop,
        );
        assert!(
            !matches!(plan_stop.action, TasAction::BulletJump { .. }),
            "expected precision approach before [X] stop, got {:?}",
            plan_stop.action
        );
    }

    #[test]
    fn thin_doorframe_prefers_controlled_sprint_over_bullet_jump() {
        // 0.96 m narrow doorway frame at z = 3.0 (jambs at x = ±0.48 m -> max clearance 0.48 m < 0.52 m).
        let mut b = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        b.add_static_box([-5.0, -0.5, -2.0], [5.0, 0.0, 14.0]); // floor
        b.add_static_box([-5.0, 0.0, 2.8], [-0.48, 3.5, 3.2]);  // thin left doorframe
        b.add_static_box([0.48, 0.0, 2.8], [5.0, 3.5, 3.2]);    // thin right doorframe
        let geom = b.build();

        let physics = TasPhysics::default();
        let goal = [0.0, 0.0, 10.0];
        let af = NavigationCorridor::from_pts(
            vec![[0.0, 0.0, 0.0], [0.0, 0.0, 3.0], goal],
            goal,
            MovementProfile::UniversalParkour,
            0,
        );
        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let world = TasWorldRef {
            geom: Some(&geom),
            dynamics: &[],
            pits: &[],
        };
        let cfg = TasMpcConfig::default();
        let plan = plan_mpc(
            &st,
            MovementProfile::UniversalParkour,
            &physics,
            &af,
            &world,
            None,
            &cfg,
        );
        assert!(
            matches!(plan.action, TasAction::Sprint { .. } | TasAction::Slide { .. }),
            "thin 0.96 m doorframe must prefer controlled Sprint/Slide over high-speed impulse, got {:?}",
            plan.action
        );
    }

    #[test]
    fn suppress_ballistic_impulse_blocks_jumps_during_post_combat_settle() {
        let physics = TasPhysics::default();
        let goal = [0.0, 0.0, 10.0];
        let af = NavigationCorridor::from_pts(
            vec![[0.0, 0.0, 0.0], goal],
            goal,
            MovementProfile::UniversalParkour,
            0,
        );
        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let world = TasWorldRef::default();
        let mut cfg = TasMpcConfig::default();
        cfg.suppress_ballistic_impulse = true;
        let plan = plan_mpc(
            &st,
            MovementProfile::UniversalParkour,
            &physics,
            &af,
            &world,
            None,
            &cfg,
        );
        assert!(
            !matches!(
                plan.action,
                TasAction::BulletJump { .. }
                    | TasAction::AirRoll { .. }
                    | TasAction::GlideRoll { .. }
                    | TasAction::GroundRoll { .. }
            ),
            "post-combat settle must suppress ballistic impulses, got {:?}",
            plan.action
        );
    }

    #[test]
    fn door_leaf_and_narrow_doorway_suppress_parkour_impulses_at_d0_and_d1() {
        let physics = TasPhysics::default();
        let cfg = TasMpcConfig::default();

        // Case A: Dynamic DoorLeaf within 6 m ahead (open floor, no narrow static jambs).
        let mut b_floor = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        b_floor.add_static_box([-6.0, -0.5, -2.0], [6.0, 0.0, 18.0]);
        let floor_geom = b_floor.build();
        let door_leaf = wf_spatial::physx::DynamicObstacle {
            lo: [-1.2, 0.0, 4.4],
            hi: [1.2, 2.6, 4.7],
            kind: wf_spatial::physx::DynamicObstacleKind::DoorLeaf,
            pose: None,
            shape: None,
        };
        let goal = [0.0, 0.0, 14.0];
        let af_door = NavigationCorridor::from_pts(
            vec![[0.0, 0.0, 0.0], [0.0, 0.0, 4.5], goal],
            goal,
            MovementProfile::UniversalParkour,
            0,
        );
        let world_door = TasWorldRef {
            geom: Some(&floor_geom),
            dynamics: std::slice::from_ref(&door_leaf),
            pits: &[],
        };
        let st0 = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let plan_d0 = plan_mpc(
            &st0,
            MovementProfile::UniversalParkour,
            &physics,
            &af_door,
            &world_door,
            None,
            &cfg,
        );
        assert!(
            matches!(plan_d0.action, TasAction::Sprint { .. } | TasAction::Slide { .. }),
            "DoorLeaf 4.5 m ahead must select Sprint/Slide at D0, got {:?}",
            plan_d0.action
        );
        let max_y_d0_d1 = plan_d0
            .trajectory
            .iter()
            .map(|p| p[1])
            .fold(0.0f32, f32::max);
        assert!(
            max_y_d0_d1 < 0.35,
            "DoorLeaf ahead must suppress D1 airborne parkour in 2-step trajectory (max_y={max_y_d0_d1:.2} m)"
        );

        // Step one action forward (~D1 position ~2.5 m before DoorLeaf) and replan.
        let step1 = physics.step_action(
            &st0,
            plan_d0.action,
            0.35,
            0.35,
            MovementProfile::UniversalParkour,
            &world_door,
            false,
        );
        let plan_d1 = plan_mpc(
            &step1.state,
            MovementProfile::UniversalParkour,
            &physics,
            &af_door,
            &world_door,
            Some(plan_d0.action),
            &cfg,
        );
        assert!(
            matches!(plan_d1.action, TasAction::Sprint { .. } | TasAction::Slide { .. }),
            "DoorLeaf ahead must still select Sprint/Slide at D1, got {:?}",
            plan_d1.action
        );

        // Case B: Airborne approaching narrow 0.96 m doorway frame — must NOT AirRoll, GlideRoll, or DoubleJump.
        let mut b_frame = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        b_frame.add_static_box([-5.0, -0.5, -2.0], [5.0, 0.0, 14.0]);
        b_frame.add_static_box([-5.0, 0.0, 2.8], [-0.48, 3.5, 3.2]);
        b_frame.add_static_box([0.48, 0.0, 2.8], [5.0, 3.5, 3.2]);
        let frame_geom = b_frame.build();
        let af_frame = NavigationCorridor::from_pts(
            vec![[0.0, 0.0, 0.0], [0.0, 0.0, 3.0], [0.0, 0.0, 10.0]],
            [0.0, 0.0, 10.0],
            MovementProfile::UniversalParkour,
            0,
        );
        let world_frame = TasWorldRef {
            geom: Some(&frame_geom),
            dynamics: &[],
            pits: &[],
        };
        let st_air = AgentState {
            pos: [0.0, 0.45, 0.6],
            vel: [0.0, 0.0, 3.5],
            grounded: false,
            grounded_ticks: 0,
            mode: MoveMode::ParkourAir,
            air_jumps: 1,
            air_roll_ok: true,
            ..AgentState::default()
        };
        let plan_air = plan_mpc(
            &st_air,
            MovementProfile::UniversalParkour,
            &physics,
            &af_frame,
            &world_frame,
            None,
            &cfg,
        );
        assert!(
            !matches!(
                plan_air.action,
                TasAction::AirRoll { .. }
                    | TasAction::GlideRoll { .. }
                    | TasAction::DoubleJump { .. }
                    | TasAction::BrakeDoubleJump
                    | TasAction::BulletJump { .. }
                    | TasAction::GroundRoll { .. }
            ),
            "airborne approach to 0.96 m doorway must suppress AirRoll/GlideRoll/DoubleJump, got {:?}",
            plan_air.action
        );
    }

    #[test]
    fn wall_margin_penalty_prefers_centered_corridor_over_wall_skimming() {
        // Left wall at x = 0.0, right wall at x = 3.0; agent starts skimming left wall at x = 0.43 m.
        let mut b = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        b.add_static_box([-1.0, -0.5, -2.0], [4.0, 0.0, 18.0]); // floor
        b.add_static_box([-1.0, 0.0, -2.0], [0.0, 4.0, 18.0]);  // left wall
        b.add_static_box([3.0, 0.0, -2.0], [4.0, 4.0, 18.0]);   // right wall
        let geom = b.build();

        let physics = TasPhysics::default();
        let goal = [1.5, 0.0, 14.0];
        let af = NavigationCorridor::from_pts(
            vec![[0.43, 0.0, 0.0], [0.43, 0.0, 6.0], goal],
            goal,
            MovementProfile::UniversalParkour,
            0,
        );
        let st = AgentState::new_grounded([0.43, 0.0, 0.0]);
        let world = TasWorldRef {
            geom: Some(&geom),
            dynamics: &[],
            pits: &[],
        };
        let cfg = TasMpcConfig::default();
        let plan = plan_mpc(
            &st,
            MovementProfile::UniversalParkour,
            &physics,
            &af,
            &world,
            None,
            &cfg,
        );
        let end_x = plan.trajectory.last().map_or(st.pos[0], |p| p[0]);
        assert!(
            end_x > 0.55,
            "strong < 0.50 m wall-margin penalty should steer away from wall-skimming x=0.43, got end_x={end_x:.2} action={:?}",
            plan.action
        );
    }

    #[test]
    fn vertical_balcony_climb_preserved_despite_tight_passage() {
        // Narrow shaft/corridor (width 1.30 m -> clearance 0.65 m < 0.70 m) climbing to y = 4.0 m.
        let mut b = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        b.add_static_box([-2.0, -0.5, -2.0], [2.0, 0.0, 10.0]);   // lower floor
        b.add_static_box([-2.0, 3.5, 4.0], [2.0, 4.0, 10.0]);     // raised balcony
        b.add_static_box([-2.0, 0.0, -2.0], [-0.65, 8.0, 10.0]);  // left wall (clr = 0.65 m)
        b.add_static_box([0.65, 0.0, -2.0], [2.0, 8.0, 10.0]);    // right wall (clr = 0.65 m)
        let geom = b.build();

        let physics = TasPhysics::default();
        let goal = [0.0, 4.0, 5.5];
        let af = NavigationCorridor::from_pts(
            vec![[0.0, 0.0, 0.0], [0.0, 2.0, 2.5], goal],
            goal,
            MovementProfile::UniversalParkour,
            0,
        );
        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let world = TasWorldRef {
            geom: Some(&geom),
            dynamics: &[],
            pits: &[],
        };
        let cfg = TasMpcConfig::default();
        let plan = plan_mpc(
            &st,
            MovementProfile::UniversalParkour,
            &physics,
            &af,
            &world,
            None,
            &cfg,
        );
        assert!(
            matches!(plan.action, TasAction::BulletJump { pitch, .. } if pitch > 0.35),
            "vertical climb (dy > 1.5 m) must preserve steep BulletJump even with clearance < 0.70 m, got {:?}",
            plan.action
        );
    }
}



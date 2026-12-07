//! 1D time-optimal corridor velocity & parkour chain DP (`#172`).

use std::time::Instant;

use wf_spatial::d3;
use wf_spatial::local_3d::Local3DPath;
use wf_spatial::navmesh::{CorridorEdgeKind, CorridorSegment, ParkourLinkKind};
use wf_spatial::physics::PhysicsModel;

use crate::nav_v2::ahead::{LOW_VENT_CEIL_H_M, STRAIGHT_MIN_CEIL_H_M};
use crate::state::{AgentState, TasAction};

const MAX_STATIONS: usize = 65;
const MAX_RAW_SEGS: usize = 128;

const BJ_PITCH_FLAT_RAD: f32 = 0.04;
const BJ_MIN_CHAIN_T_S: f32 = 0.21;
const BJ_STARTUP_PENALTY_S: f32 = 0.02;
const SLIDE_STARTUP_PENALTY_S: f32 = 0.03;
const DJ_REDIRECT_PENALTY_S: f32 = 0.03;
const LANDING_SETTLE_PENALTY_S: f32 = 0.04;

const WALK_HEAD_MARGIN_M: f32 = 1.35;
const DOORWAY_HEAD_MARGIN_M: f32 = 1.95;

const CORNER_CAP_MIN_TURN_RAD: f32 = 12.0 * std::f32::consts::PI / 180.0;
const AIR_ROLL_MAX_TURN_RAD: f32 = 25.0 * std::f32::consts::PI / 180.0;
const BJ_MAX_TURN_RAD: f32 = 30.0 * std::f32::consts::PI / 180.0;
const DJ_TRIGGER_TURN_RAD: f32 = 25.0 * std::f32::consts::PI / 180.0;
const LANDING_MAX_TURN_RAD: f32 = 45.0 * std::f32::consts::PI / 180.0;
const GROUND_ROLL_MAX_TURN_RAD: f32 = 55.0 * std::f32::consts::PI / 180.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParkourPhase {
    Ground,
    AirAfterBj,
    AirAfterRoll,
    AirAfterDj,
}

impl ParkourPhase {
    #[inline]
    const fn idx(self) -> usize {
        match self {
            Self::Ground => 0,
            Self::AirAfterBj => 1,
            Self::AirAfterRoll => 2,
            Self::AirAfterDj => 3,
        }
    }

    #[inline]
    const fn from_idx(i: usize) -> Self {
        match i {
            0 => Self::Ground,
            1 => Self::AirAfterBj,
            2 => Self::AirAfterRoll,
            _ => Self::AirAfterDj,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CorridorDpConfig {
    pub horizon_m: f32,
    pub step_m: f32,
    pub corner_lat_accel: f32,
    pub max_budget_us: u64,
}

impl Default for CorridorDpConfig {
    fn default() -> Self {
        Self {
            horizon_m: 45.0,
            step_m: 1.5,
            corner_lat_accel: 18.0,
            max_budget_us: 150,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CorridorDpStep {
    pub action: TasAction,
    pub start_s_m: f32,
    pub end_s_m: f32,
    pub expected_dt_s: f32,
    pub expected_exit_speed: f32,
    pub next_phase: ParkourPhase,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CorridorDpPlan {
    pub steps: Vec<CorridorDpStep>,
    pub total_time_s: f32,
    pub compute_us: u64,
}

pub trait ParabolicArcChecker {
    fn is_arc_clear(
        &self,
        start: [f32; 3],
        yaw: f32,
        pitch: f32,
        model: &PhysicsModel,
        t_max_s: f32,
    ) -> bool;
}

#[derive(Clone, Copy)]
struct RawSeg {
    s0: f32,
    s1: f32,
    p0: [f32; 3],
    p1: [f32; 3],
    dir_xz: [f32; 2],
    ceil_h: f32,
    portal_width: f32,
    turn_at_end: f32,
    edge_kind: CorridorEdgeKind,
}

impl Default for RawSeg {
    fn default() -> Self {
        Self {
            s0: 0.0,
            s1: 0.0,
            p0: [0.0; 3],
            p1: [0.0; 3],
            dir_xz: [0.0, 1.0],
            ceil_h: 4.0,
            portal_width: 4.0,
            turn_at_end: 0.0,
            edge_kind: CorridorEdgeKind::Walk,
        }
    }
}

#[derive(Clone, Copy)]
struct Station {
    s: f32,
    pos: [f32; 3],
    dir_xz: [f32; 2],
    yaw: f32,
    /// Minimum ceiling height across interval `[s_i, s_{i+1}]`.
    min_ceil_h: f32,
    /// Minimum portal width across interval `[s_i, s_{i+1}]`.
    min_width: f32,
    /// Maximum turn angle at station vertex `i` (turning from incoming `(i-1..i]` to outgoing).
    turn_at_vertex: f32,
    is_low_vent: bool,
    is_doorway: bool,
    v_max: f32,
    v_stop_max: f32,
}

impl Default for Station {
    fn default() -> Self {
        Self {
            s: 0.0,
            pos: [0.0; 3],
            dir_xz: [0.0, 1.0],
            yaw: 0.0,
            min_ceil_h: 4.0,
            min_width: 4.0,
            turn_at_vertex: 0.0,
            is_low_vent: false,
            is_doorway: false,
            v_max: 60.0,
            v_stop_max: 60.0,
        }
    }
}

#[derive(Clone, Copy)]
struct DpNode {
    cost_s: f32,
    speed: f32,
    prev_i: u8,
    prev_p: u8,
    action: Option<TasAction>,
    step_dt_s: f32,
}

impl Default for DpNode {
    fn default() -> Self {
        Self {
            cost_s: f32::INFINITY,
            speed: 0.0,
            prev_i: 0,
            prev_p: 0,
            action: None,
            step_dt_s: 0.0,
        }
    }
}

/// Plans a globally time-optimal 1D parkour chain over the next `cfg.horizon_m` of `path`.
#[allow(clippy::too_many_arguments)]
pub fn plan_parkour_chain(
    state: &AgentState,
    path: &Local3DPath,
    active_seg_idx: usize,
    model: &PhysicsModel,
    stop_goal: Option<[f32; 3]>,
    parkour_suppressed: bool,
    checker: &dyn ParabolicArcChecker,
    cfg: &CorridorDpConfig,
) -> Option<CorridorDpPlan> {
    let t0 = Instant::now();
    if path.pts.len() < 2 {
        return None;
    }

    let horizon_m = if cfg.horizon_m.is_finite() && cfg.horizon_m > 0.2 {
        cfg.horizon_m
    } else {
        45.0
    };
    let req_step_m = if cfg.step_m.is_finite() && cfg.step_m > 0.1 {
        cfg.step_m
    } else {
        1.5
    };
    let corner_lat_accel =
        if cfg.corner_lat_accel.is_finite() && cfg.corner_lat_accel > 0.5 {
            cfg.corner_lat_accel
        } else {
            18.0
        };

    // 1. Extract flattened corridor segments ahead from `state.pos` projected onto `active_seg_idx`.
    let num_segs = path.pts.len() - 1;
    let mut start_seg = active_seg_idx.min(num_segs - 1);
    let mut start_pt = project_onto_seg(state.pos, path.pts[start_seg], path.pts[start_seg + 1]);
    while start_seg + 1 < num_segs && d3(start_pt, path.pts[start_seg + 1]) < 0.15 {
        start_seg += 1;
        start_pt = path.pts[start_seg];
    }

    let mut raw_segs = [RawSeg::default(); MAX_RAW_SEGS];
    let mut raw_len = 0usize;
    let mut accum_s = 0.0f32;
    let mut cur_pt = start_pt;
    let mut fallback_dir = [0.0f32, 1.0f32];

    for seg_idx in start_seg..num_segs {
        if accum_s >= horizon_m || raw_len >= MAX_RAW_SEGS {
            break;
        }
        let next_pt = path.pts[seg_idx + 1];
        let seg_len = d3(cur_pt, next_pt);
        if seg_len < 1e-4 {
            cur_pt = next_pt;
            continue;
        }
        let meta = segment_meta(path, seg_idx);
        let dir_xz = norm_xz([next_pt[0] - cur_pt[0], next_pt[2] - cur_pt[2]])
            .unwrap_or(fallback_dir);
        fallback_dir = dir_xz;

        let rem = horizon_m - accum_s;
        let (end_pt, take_len, truncated) = if seg_len > rem {
            let k = rem / seg_len;
            (
                [
                    cur_pt[0] + (next_pt[0] - cur_pt[0]) * k,
                    cur_pt[1] + (next_pt[1] - cur_pt[1]) * k,
                    cur_pt[2] + (next_pt[2] - cur_pt[2]) * k,
                ],
                rem,
                true,
            )
        } else {
            (next_pt, seg_len, false)
        };

        let turn_at_end = if truncated || seg_idx + 1 >= num_segs {
            0.0
        } else {
            seg_turn_angle(path, seg_idx, meta.turn_angle_rad)
        };

        raw_segs[raw_len] = RawSeg {
            s0: accum_s,
            s1: accum_s + take_len,
            p0: cur_pt,
            p1: end_pt,
            dir_xz,
            ceil_h: if meta.ceiling_h_m.is_finite() && meta.ceiling_h_m > 0.1 {
                meta.ceiling_h_m
            } else {
                4.0
            },
            portal_width: if meta.portal_width_m.is_finite() && meta.portal_width_m > 0.2 {
                meta.portal_width_m
            } else {
                4.0
            },
            turn_at_end,
            edge_kind: meta.edge_kind,
        };
        raw_len += 1;
        accum_s += take_len;
        cur_pt = end_pt;
    }

    if raw_len == 0 || accum_s < 0.25 {
        return None;
    }

    // Resolve stop_goal arc-length along the extracted corridor.
    let stop_s_m = stop_goal.map(|sg| resolve_stop_goal_s(sg, &raw_segs[..raw_len], accum_s));
    let total_len = match stop_s_m {
        Some(ss) if ss >= 0.25 && ss < accum_s => ss,
        _ => accum_s,
    };

    // 2. Discretize `0..=total_len` into stations with step `eff_step_m`.
    let raw_steps = (total_len / req_step_m).ceil().max(1.0) as usize;
    let n_steps = raw_steps.min(MAX_STATIONS - 1);
    let eff_step_m = if raw_steps > n_steps {
        total_len / n_steps as f32
    } else {
        req_step_m
    };

    let mut stations = [Station::default(); MAX_STATIONS];
    for i in 0..=n_steps {
        let s = if i == n_steps {
            total_len
        } else {
            (i as f32 * eff_step_m).min(total_len)
        };
        let (pos, dir_xz) = sample_raw_corridor(&raw_segs[..raw_len], s);
        stations[i].s = s;
        stations[i].pos = pos;
        stations[i].dir_xz = dir_xz;
        stations[i].yaw = yaw_from_xz(dir_xz);
    }

    // Aggregate per-interval ceiling, width, edge flags, and per-vertex turns so short doorways
    // or bevel segments are never skipped by the discrete grid.
    for i in 0..=n_steps {
        let s_lo = stations[i].s;
        let s_hi = if i < n_steps { stations[i + 1].s } else { s_lo };
        let mut min_ceil = f32::INFINITY;
        let mut min_width = f32::INFINITY;
        let mut is_low_vent = false;
        let mut is_doorway = false;

        for seg in &raw_segs[..raw_len] {
            let overlaps = if i < n_steps {
                seg.s1 > s_lo + 1e-4 && seg.s0 < s_hi - 1e-4
            } else {
                s_lo >= seg.s0 - 1e-4 && s_lo <= seg.s1 + 1e-4
            };
            if overlaps {
                min_ceil = min_ceil.min(seg.ceil_h);
                min_width = min_width.min(seg.portal_width);
                if matches!(seg.edge_kind, CorridorEdgeKind::LowVent)
                    || seg.ceil_h < LOW_VENT_CEIL_H_M
                {
                    is_low_vent = true;
                }
                if matches!(seg.edge_kind, CorridorEdgeKind::Doorway) {
                    is_doorway = true;
                }
            }
        }
        stations[i].min_ceil_h = if min_ceil.is_finite() { min_ceil } else { 4.0 };
        stations[i].min_width = if min_width.is_finite() { min_width } else { 4.0 };
        stations[i].is_low_vent = is_low_vent;
        stations[i].is_doorway = is_doorway;

        if i > 0 {
            let prev_s = stations[i - 1].s;
            let mut max_turn = 0.0f32;
            for seg in &raw_segs[..raw_len] {
                if seg.turn_at_end > 0.0 && seg.s1 > prev_s + 1e-3 && seg.s1 <= s_lo + 1e-3 {
                    max_turn = max_turn.max(seg.turn_at_end);
                }
            }
            stations[i].turn_at_vertex = max_turn;
        }
    }

    // 3. Compute per-station speed caps `v_max(s)` and backward braking envelope.
    let v_free = (model.bj_vh + model.air_roll_boost + model.ctrl_roll_boost).max(55.0);
    let a_brake = (corner_lat_accel * 1.25).clamp(12.0, 28.0);
    let suppressed_cap = model
        .ground_roll_speed
        .max(model.slide_speed)
        .max(model.sprint_speed);
    let vent_cap = model.slide_speed.max(model.walk_speed);

    for i in 0..=n_steps {
        let mut vmax = v_free;
        let mut vstop = v_free;

        if stations[i].is_low_vent {
            vmax = vmax.min(vent_cap);
        }
        if parkour_suppressed {
            vmax = vmax.min(suppressed_cap);
        }
        if stations[i].turn_at_vertex > CORNER_CAP_MIN_TURN_RAD {
            let w = stations[i].min_width.min(if i > 0 {
                stations[i - 1].min_width
            } else {
                stations[i].min_width
            });
            let v_corner = corner_speed_cap(w, stations[i].turn_at_vertex, model, corner_lat_accel);
            vmax = vmax.min(v_corner);
        }
        if let Some(s_stop) = stop_s_m {
            let rem = (s_stop - stations[i].s).max(0.0);
            let vs = (2.0 * a_brake * rem + 4.0).sqrt();
            vstop = vstop.min(vs);
            vmax = vmax.min(vs);
        }

        stations[i].v_max = vmax;
        stations[i].v_stop_max = vstop;
    }

    for i in (0..n_steps).rev() {
        let ds = (stations[i + 1].s - stations[i].s).max(0.0);
        let vb = (stations[i + 1].v_max * stations[i + 1].v_max + 2.0 * a_brake * ds).sqrt();
        stations[i].v_max = stations[i].v_max.min(vb);
        let vsb =
            (stations[i + 1].v_stop_max * stations[i + 1].v_stop_max + 2.0 * a_brake * ds).sqrt();
        stations[i].v_stop_max = stations[i].v_stop_max.min(vsb);
    }

    // 4. Forward 1D monotonic DAG DP over `(station, phase)`.
    let mut dp = [[DpNode::default(); 4]; MAX_STATIONS];
    let init_phase = initial_phase(state);
    dp[0][init_phase.idx()].cost_s = 0.0;
    dp[0][init_phase.idx()].speed = state.speed_xz().max(0.0);

    let mut farthest_i = 0usize;
    let roll_dur = model.ground_roll_s.clamp(0.25, 0.70);
    let _ = cfg.max_budget_us; // bounded deterministically by `MAX_STATIONS` (zero wall-clock branching)

    for i in 0..n_steps {

        // Phase 0: Ground
        let gnode = dp[i][ParkourPhase::Ground.idx()];
        if gnode.cost_s.is_finite() {
            farthest_i = farthest_i.max(i);
            let v_in = gnode.speed;
            let st_i = stations[i];

            // 4a. Sprint (i -> i + 1): always-connected safe baseline.
            {
                let j = i + 1;
                let ds = (stations[j].s - st_i.s).max(1e-3);
                let base_target = if st_i.is_low_vent {
                    model.walk_speed * 0.70
                } else {
                    model.sprint_speed
                };
                let v_cap = stations[j].v_max;
                let (dt, v_exit) = ground_step_time(v_in, base_target, v_cap, ds, model, a_brake);
                relax(
                    &mut dp,
                    i,
                    ParkourPhase::Ground,
                    j,
                    ParkourPhase::Ground,
                    gnode.cost_s + dt,
                    dt,
                    v_exit,
                    TasAction::Sprint { dir: st_i.dir_xz },
                );
                farthest_i = farthest_i.max(j);
            }

            // 4b. Slide (i -> i + 1..=i + 2): allowed in LowVent and parkour_suppressed.
            {
                let max_j = (i + 2).min(n_steps);
                for j in (i + 1)..=max_j {
                    if has_interior_turn(&stations, i, j, LANDING_MAX_TURN_RAD) {
                        break;
                    }
                    let ds = (stations[j].s - st_i.s).max(1e-3);
                    let v_cap = stations[j].v_max;
                    let v_target = model.slide_speed.max(v_in * 0.90);
                    if v_target > v_cap + 1.0 && !st_i.is_low_vent {
                        continue;
                    }
                    let (base_dt, v_exit) =
                        ground_step_time(v_in, v_target, v_cap, ds, model, a_brake);
                    let dt = base_dt + SLIDE_STARTUP_PENALTY_S;
                    relax(
                        &mut dp,
                        i,
                        ParkourPhase::Ground,
                        j,
                        ParkourPhase::Ground,
                        gnode.cost_s + dt,
                        dt,
                        v_exit,
                        TasAction::Slide { dir: st_i.dir_xz },
                    );
                    farthest_i = farthest_i.max(j);
                }
            }

            // 4c. GroundRoll (i -> j): fast low-profile ground move; forbidden in LowVent.
            // GroundRoll caps horizontal velocity to `ground_roll_speed` (does not preserve 22+ m/s
            // airborne momentum) and carries a brief recovery cadence so BulletJump + AirRoll always
            // wins on open straightaways while GroundRoll still wins under low lintels & tight turns.
            if !st_i.is_low_vent {
                const GROUND_ROLL_RECOVERY_S: f32 = 0.08;
                let roll_speed = model
                    .ground_roll_speed
                    .max(model.sprint_speed);
                let roll_dist = (roll_speed * roll_dur).max(2.5);
                let min_d = roll_dist * 0.78;
                let max_d = roll_dist * 1.15;
                for j in (i + 1)..=n_steps {
                    if stations[j - 1].is_low_vent {
                        break;
                    }
                    if has_interior_turn(&stations, i, j, GROUND_ROLL_MAX_TURN_RAD) {
                        break;
                    }
                    let ds = stations[j].s - st_i.s;
                    if ds > max_d {
                        break;
                    }
                    if ds < min_d && j < n_steps {
                        continue;
                    }
                    if roll_speed > stations[j].v_max + 1.5 {
                        continue;
                    }
                    let dt = (ds / roll_speed).max(roll_dur * 0.85) + GROUND_ROLL_RECOVERY_S;
                    let v_exit = roll_speed.min(stations[j].v_max);
                    relax(
                        &mut dp,
                        i,
                        ParkourPhase::Ground,
                        j,
                        ParkourPhase::Ground,
                        gnode.cost_s + dt,
                        dt,
                        v_exit,
                        TasAction::GroundRoll { dir: st_i.dir_xz },
                    );
                    farthest_i = farthest_i.max(j);
                }
            }

            // 4d. BulletJump (Ground -> AirAfterBj): forbidden when parkour_suppressed, LowVent,
            // or inside the StopGoal precision-braking buffer (where mid-flight AimGlide floats
            // past the stop pad).
            let stop_bj_guard_m = 16.0 * (model.bj_vh.clamp(12.0, 50.0) / 21.0).max(1.0);
            let clear_of_stop_goal =
                stop_s_m.is_none_or(|ss| ss - st_i.s >= stop_bj_guard_m);
            if !parkour_suppressed && !st_i.is_low_vent && clear_of_stop_goal {
                // Solve analytical ballistic pitch against any upcoming low ceiling / doorway lintel,
                // falling back to flat `BJ_PITCH_FLAT_RAD` on open high-ceiling straights.
                let mut near_lintel: Option<crate::nav_v2::ballistics::LintelConstraint> = None;
                let mut local_min_ceil = st_i.min_ceil_h;
                for st_k in &stations[i..=n_steps] {
                    let dk = st_k.s - st_i.s;
                    if dk > 10.0 {
                        break;
                    }
                    local_min_ceil = local_min_ceil.min(st_k.min_ceil_h);
                    if dk >= 0.6 && st_k.min_ceil_h < 3.6 && near_lintel.is_none() {
                        near_lintel = Some(crate::nav_v2::ballistics::LintelConstraint {
                            dist_xz_m: dk,
                            lintel_h_m: st_k.min_ceil_h,
                            capsule_head_margin_m: 1.25,
                        });
                    }
                }
                let pitch = if near_lintel.is_some() || local_min_ceil < 3.8 {
                    crate::nav_v2::ballistics::solve_ballistic_pitch(
                        12.0,
                        0.0,
                        local_min_ceil,
                        near_lintel,
                        model,
                    )
                    .map(|p| p.clamp(0.0, 0.35))
                    .unwrap_or(BJ_PITCH_FLAT_RAD)
                } else {
                    BJ_PITCH_FLAT_RAD
                };
                let launch = model.bj_launch(st_i.dir_xz, pitch);
                let vh0 = launch[0].hypot(launch[2]).max(1.0);
                let vy0 = launch[1];
                let g = model.gravity.max(1.0);
                let t_land = (2.0 * vy0 / g).clamp(0.35, 1.50);
                let min_bj_dist = air_dist(vh0, model.air_drag, BJ_MIN_CHAIN_T_S).max(3.0);
                let max_bj_dist = air_dist(vh0, model.air_drag, t_land * 0.95).max(min_bj_dist);

                let stop_overshoot = stop_s_m.is_some_and(|ss| ss - st_i.s < max_bj_dist * 0.78);
                if !stop_overshoot {
                    let candidates = pick_bj_targets(
                        &stations,
                        i,
                        n_steps,
                        min_bj_dist,
                        max_bj_dist,
                        air_dist(vh0, model.air_drag, t_land * 0.72),
                    );
                    for j in candidates.into_iter().flatten() {
                        let ds = stations[j].s - st_i.s;
                        let t_seg = air_time_for_dist(ds, vh0, model.air_drag);
                        if t_seg < BJ_MIN_CHAIN_T_S * 0.90 || t_seg > t_land {
                            continue;
                        }
                        if has_interior_turn(&stations, i, j, BJ_MAX_TURN_RAD) {
                            continue;
                        }
                        if !chord_aligned(st_i.pos, stations[j].pos, st_i.dir_xz, 0.44) {
                            continue;
                        }
                        if !bj_ceiling_clear(&stations, i, j, vh0, vy0, g, model.air_drag) {
                            continue;
                        }
                        let v_exit = air_speed(vh0, model.air_drag, t_seg);
                        if v_exit > stations[j].v_stop_max + 1.5 {
                            continue;
                        }
                        if !checker.is_arc_clear(st_i.pos, st_i.yaw, pitch, model, t_seg) {
                            continue;
                        }
                        let dt = t_seg + BJ_STARTUP_PENALTY_S;
                        relax(
                            &mut dp,
                            i,
                            ParkourPhase::Ground,
                            j,
                            ParkourPhase::AirAfterBj,
                            gnode.cost_s + dt,
                            dt,
                            v_exit,
                            TasAction::BulletJump {
                                yaw: st_i.yaw,
                                pitch,
                            },
                        );
                        farthest_i = farthest_i.max(j);
                    }
                }
            }
        }

        // Phase 1: AirAfterBj -> AirRoll, DoubleJump, LandingCancel
        let bj_node = dp[i][ParkourPhase::AirAfterBj.idx()];
        if bj_node.cost_s.is_finite() {
            farthest_i = farthest_i.max(i);
            let v_in = bj_node.speed;
            let st_i = stations[i];

            if !parkour_suppressed && !st_i.is_low_vent {
                // AirRoll: only if not sitting right on a sharp corner vertex.
                if st_i.turn_at_vertex <= AIR_ROLL_MAX_TURN_RAD {
                    expand_air_roll(
                        &mut dp,
                        &stations,
                        i,
                        n_steps,
                        bj_node.cost_s,
                        v_in,
                        model,
                        checker,
                        &mut farthest_i,
                    );
                }

                // DoubleJump corner redirect (or airborne redirection).
                expand_double_jump(
                    &mut dp,
                    &stations,
                    i,
                    n_steps,
                    ParkourPhase::AirAfterBj,
                    bj_node.cost_s,
                    v_in,
                    model,
                    checker,
                    &mut farthest_i,
                );
            }

            expand_landing_cancel(
                &mut dp,
                &stations,
                i,
                n_steps,
                ParkourPhase::AirAfterBj,
                bj_node.cost_s,
                v_in,
                model,
                !state.grounded && i == 0,
                &mut farthest_i,
            );
        }

        // Phase 2: AirAfterRoll -> DoubleJump, LandingCancel
        let roll_node = dp[i][ParkourPhase::AirAfterRoll.idx()];
        if roll_node.cost_s.is_finite() {
            farthest_i = farthest_i.max(i);
            let v_in = roll_node.speed;
            if !parkour_suppressed && !stations[i].is_low_vent {
                expand_double_jump(
                    &mut dp,
                    &stations,
                    i,
                    n_steps,
                    ParkourPhase::AirAfterRoll,
                    roll_node.cost_s,
                    v_in,
                    model,
                    checker,
                    &mut farthest_i,
                );
            }
            expand_landing_cancel(
                &mut dp,
                &stations,
                i,
                n_steps,
                ParkourPhase::AirAfterRoll,
                roll_node.cost_s,
                v_in,
                model,
                !state.grounded && i == 0,
                &mut farthest_i,
            );
        }

        // Phase 3: AirAfterDj -> LandingCancel
        let dj_node = dp[i][ParkourPhase::AirAfterDj.idx()];
        if dj_node.cost_s.is_finite() {
            farthest_i = farthest_i.max(i);
            expand_landing_cancel(
                &mut dp,
                &stations,
                i,
                n_steps,
                ParkourPhase::AirAfterDj,
                dj_node.cost_s,
                dj_node.speed,
                model,
                !state.grounded && i == 0,
                &mut farthest_i,
            );
        }
    }

    // 5. Select optimal terminal phase at the farthest reached station and reconstruct path.
    let end_i = farthest_i.min(n_steps);
    if end_i == 0 {
        return None;
    }

    let must_end_ground = stop_s_m.is_some_and(|ss| ss <= stations[end_i].s + 2.0);
    let end_is_corner = stations[end_i].turn_at_vertex > BJ_MAX_TURN_RAD;

    let mut best_p: Option<usize> = None;
    let mut best_cost = f32::INFINITY;
    for p in 0..4 {
        let node = dp[end_i][p];
        if !node.cost_s.is_finite() {
            continue;
        }
        if must_end_ground && p != ParkourPhase::Ground.idx() {
            continue;
        }
        if end_is_corner && p != ParkourPhase::Ground.idx() && node.speed > stations[end_i].v_max + 1.5
        {
            continue;
        }
        if node.cost_s < best_cost {
            best_cost = node.cost_s;
            best_p = Some(p);
        }
    }
    // Fallback if strict ground-only filter found nothing (e.g. tight budget stopped mid-air).
    if best_p.is_none() {
        for p in 0..4 {
            let node = dp[end_i][p];
            if node.cost_s < best_cost {
                best_cost = node.cost_s;
                best_p = Some(p);
            }
        }
    }
    let mut cur_p = best_p?;
    let mut cur_i = end_i;

    let mut steps = Vec::with_capacity(end_i);
    while cur_i > 0 {
        let node = dp[cur_i][cur_p];
        let action = node.action?;
        let prev_i = node.prev_i as usize;
        let prev_p = node.prev_p as usize;
        steps.push(CorridorDpStep {
            action,
            start_s_m: stations[prev_i].s,
            end_s_m: stations[cur_i].s,
            expected_dt_s: node.step_dt_s,
            expected_exit_speed: node.speed,
            next_phase: ParkourPhase::from_idx(cur_p),
        });
        cur_i = prev_i;
        cur_p = prev_p;
    }
    steps.reverse();
    if steps.is_empty() {
        return None;
    }

    let total_time_s = steps.iter().map(|s| s.expected_dt_s).sum();
    Some(CorridorDpPlan {
        steps,
        total_time_s,
        compute_us: t0.elapsed().as_micros() as u64,
    })
}

#[allow(clippy::too_many_arguments)]
fn expand_air_roll(
    dp: &mut [[DpNode; 4]; MAX_STATIONS],
    stations: &[Station; MAX_STATIONS],
    i: usize,
    n_steps: usize,
    base_cost: f32,
    v_in: f32,
    model: &PhysicsModel,
    checker: &dyn ParabolicArcChecker,
    farthest_i: &mut usize,
) {
    let st_i = stations[i];
    let v_roll = (v_in + model.air_roll_boost).max(model.ground_roll_speed);
    let d_short = air_dist(v_roll, model.air_drag, 0.30).max(3.0);
    let d_long = air_dist(v_roll, model.air_drag, 0.52).max(d_short);

    let targets = pick_two_targets(stations, i, n_steps, d_short, d_long);
    let roll_model = PhysicsModel {
        bj_vh: v_roll,
        bj_vv: model.air_roll_vy.max(0.5),
        bj_pitch_vv: 0.0,
        ..*model
    };

    for j in targets.into_iter().flatten() {
        if has_interior_turn(stations, i, j, AIR_ROLL_MAX_TURN_RAD) {
            continue;
        }
        if !chord_aligned(st_i.pos, stations[j].pos, st_i.dir_xz, 0.40) {
            continue;
        }
        if !air_roll_ceiling_clear(stations, i, j) {
            continue;
        }
        let ds = stations[j].s - st_i.s;
        let dt = air_time_for_dist(ds, v_roll, model.air_drag);
        let v_exit = air_speed(v_roll, model.air_drag, dt);
        if v_exit > stations[j].v_stop_max + 1.5 {
            continue;
        }
        if !checker.is_arc_clear(st_i.pos, st_i.yaw, 0.0, &roll_model, dt) {
            continue;
        }
        relax(
            dp,
            i,
            ParkourPhase::AirAfterBj,
            j,
            ParkourPhase::AirAfterRoll,
            base_cost + dt,
            dt,
            v_exit,
            TasAction::AirRoll { yaw: st_i.yaw },
        );
        *farthest_i = (*farthest_i).max(j);
    }
}

#[allow(clippy::too_many_arguments)]
fn expand_double_jump(
    dp: &mut [[DpNode; 4]; MAX_STATIONS],
    stations: &[Station; MAX_STATIONS],
    i: usize,
    n_steps: usize,
    from_phase: ParkourPhase,
    base_cost: f32,
    v_in: f32,
    model: &PhysicsModel,
    checker: &dyn ParabolicArcChecker,
    farthest_i: &mut usize,
) {
    // Locate a corner at `i`, `i + 1`, or `i + 2` within ~3 m so DoubleJump redirects cleanly.
    let mut corner_k = None;
    for k in i..=(i + 2).min(n_steps) {
        if stations[k].s - stations[i].s > 3.2 {
            break;
        }
        if stations[k].turn_at_vertex > DJ_TRIGGER_TURN_RAD {
            corner_k = Some(k);
            break;
        }
    }
    let Some(ck) = corner_k else {
        return;
    };
    if ck >= n_steps {
        return;
    }

    // Carryover check: Warframe DoubleJump keeps ~20% of pre-jump momentum along the incoming axis.
    let corner_width = stations[ck].min_width.min(stations[i].min_width);
    let lateral_carryover_m = 0.20 * v_in * 0.30;
    let allowed_outer_m = (corner_width * 0.5 - model.radius + 0.85).max(0.45);
    if lateral_carryover_m > allowed_outer_m {
        return;
    }

    let v_dj = (v_in * 0.85).max(model.sprint_speed * 1.4);
    let dj_model = PhysicsModel {
        bj_vh: v_dj,
        bj_vv: model.double_jump_vv * 0.65,
        bj_pitch_vv: 0.0,
        ..*model
    };

    let min_j = (ck + 1).min(n_steps);
    let max_j = (ck + 3).min(n_steps);
    for j in min_j..=max_j {
        if has_interior_turn(stations, ck, j, AIR_ROLL_MAX_TURN_RAD) {
            break;
        }
        if !dj_ceiling_clear(stations, i, j) {
            continue;
        }
        let dir_post = stations[j].dir_xz;
        let yaw_post = yaw_from_xz(dir_post);
        let ds = (stations[j].s - stations[i].s).max(1.0);
        let t_seg = air_time_for_dist(ds, v_dj, model.air_drag);
        let v_exit = air_speed(v_dj, model.air_drag, t_seg);
        if v_exit > stations[j].v_stop_max + 1.5 {
            continue;
        }
        if !checker.is_arc_clear(stations[i].pos, yaw_post, 0.05, &dj_model, t_seg) {
            continue;
        }
        let dt = t_seg + DJ_REDIRECT_PENALTY_S;
        relax(
            dp,
            i,
            from_phase,
            j,
            ParkourPhase::AirAfterDj,
            base_cost + dt,
            dt,
            v_exit,
            TasAction::DoubleJump { dir: dir_post },
        );
        *farthest_i = (*farthest_i).max(j);
    }
}

#[allow(clippy::too_many_arguments)]
fn expand_landing_cancel(
    dp: &mut [[DpNode; 4]; MAX_STATIONS],
    stations: &[Station; MAX_STATIONS],
    i: usize,
    n_steps: usize,
    from_phase: ParkourPhase,
    base_cost: f32,
    v_in: f32,
    model: &PhysicsModel,
    allow_overspeed_fallback: bool,
    farthest_i: &mut usize,
) {
    if stations[i].turn_at_vertex > LANDING_MAX_TURN_RAD && !allow_overspeed_fallback {
        return;
    }
    let max_j = (i + 2).min(n_steps);
    for j in (i + 1)..=max_j {
        if has_interior_turn(stations, i, j, LANDING_MAX_TURN_RAD) {
            break;
        }
        let v_land = (v_in * model.landing_keep).max(model.walk_speed);
        let v_cap = stations[i].v_max.min(stations[j].v_max);
        let overspeed = (v_land - v_cap).max(0.0);
        if overspeed > 1.5 && !(allow_overspeed_fallback && j == i + 1) {
            continue;
        }
        let ds = (stations[j].s - stations[i].s).max(1e-3);
        let v_exit = v_land.min(v_cap);
        let v_avg = (0.5 * (v_in + v_exit)).max(1.5);
        let penalty = if overspeed > 1.5 {
            overspeed * 0.15
        } else {
            0.0
        };
        let dt = ds / v_avg + LANDING_SETTLE_PENALTY_S + penalty;
        relax(
            dp,
            i,
            from_phase,
            j,
            ParkourPhase::Ground,
            base_cost + dt,
            dt,
            v_exit,
            TasAction::LandingCancel {
                dir: stations[j].dir_xz,
            },
        );
        *farthest_i = (*farthest_i).max(j);
    }
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn relax(
    dp: &mut [[DpNode; 4]; MAX_STATIONS],
    from_i: usize,
    from_p: ParkourPhase,
    to_i: usize,
    to_p: ParkourPhase,
    new_cost: f32,
    step_dt_s: f32,
    exit_speed: f32,
    action: TasAction,
) {
    let dst = &mut dp[to_i][to_p.idx()];
    if new_cost + 1e-6 < dst.cost_s {
        dst.cost_s = new_cost;
        dst.speed = exit_speed;
        dst.prev_i = from_i as u8;
        dst.prev_p = from_p.idx() as u8;
        dst.action = Some(action);
        dst.step_dt_s = step_dt_s;
    }
}

fn initial_phase(state: &AgentState) -> ParkourPhase {
    if state.grounded {
        ParkourPhase::Ground
    } else if state.air_roll_ok && state.air_jumps > 0 {
        ParkourPhase::AirAfterBj
    } else if state.air_jumps > 0 {
        ParkourPhase::AirAfterRoll
    } else {
        ParkourPhase::AirAfterDj
    }
}

fn corner_speed_cap(
    portal_width: f32,
    turn_rad: f32,
    model: &PhysicsModel,
    corner_lat_accel: f32,
) -> f32 {
    let half_clearance = (portal_width * 0.5 - model.radius).max(0.45);
    let half_theta = (turn_rad * 0.5).clamp(0.05, 1.45);
    let sec_minus_1 = (1.0 / half_theta.cos() - 1.0).max(0.01);
    let r_eff = half_clearance / sec_minus_1;
    (corner_lat_accel * r_eff)
        .sqrt()
        .max(model.walk_speed.min(4.5))
}

fn ground_step_time(
    v_in: f32,
    v_target: f32,
    v_cap: f32,
    ds: f32,
    model: &PhysicsModel,
    a_brake: f32,
) -> (f32, f32) {
    let v_goal = v_target.min(v_cap).max(1.0);
    let rate = if v_in > v_goal {
        model.ground_friction
    } else {
        model.ground_accel
    };
    let dt_est = ds / ((v_in + v_goal) * 0.5).max(1.0);
    let blend = 1.0 - (-rate * dt_est).exp();
    let mut v_exit = v_in + (v_goal - v_in) * blend;
    let v_min_brake = (v_in * v_in - 2.0 * a_brake * ds).max(0.0).sqrt();
    let overspeed = (v_min_brake - v_cap).max(0.0);
    v_exit = v_exit.min(v_cap);
    let v_avg = (0.35 * v_in + 0.65 * v_exit).max(1.0);
    let dt = ds / v_avg + overspeed * 0.12;
    (dt, v_exit)
}

fn pick_bj_targets(
    stations: &[Station; MAX_STATIONS],
    i: usize,
    n_steps: usize,
    min_d: f32,
    max_d: f32,
    long_d: f32,
) -> [Option<usize>; 3] {
    let s0 = stations[i].s;
    let mut short_j = None;
    let mut corner_j = None;
    let mut long_j = None;

    for j in (i + 1)..=n_steps {
        let ds = stations[j].s - s0;
        if ds > max_d {
            break;
        }
        if ds >= min_d {
            if short_j.is_none() {
                short_j = Some(j);
            }
            if corner_j.is_none()
                && j < n_steps
                && (stations[j].turn_at_vertex > DJ_TRIGGER_TURN_RAD
                    || stations[j + 1].turn_at_vertex > DJ_TRIGGER_TURN_RAD)
            {
                corner_j = Some(j);
            }
            if ds <= long_d || long_j.is_none() {
                long_j = Some(j);
            }
        }
    }

    let mut out = [None; 3];
    let mut count = 0usize;
    for cand in [short_j, corner_j, long_j].into_iter().flatten() {
        if !out[..count].contains(&Some(cand)) {
            out[count] = Some(cand);
            count += 1;
        }
    }
    out
}

fn pick_two_targets(
    stations: &[Station; MAX_STATIONS],
    i: usize,
    n_steps: usize,
    d_short: f32,
    d_long: f32,
) -> [Option<usize>; 2] {
    let s0 = stations[i].s;
    let mut j_short = None;
    let mut j_long = None;
    for j in (i + 1)..=n_steps {
        let ds = stations[j].s - s0;
        if ds >= d_short && j_short.is_none() {
            j_short = Some(j);
        }
        if ds <= d_long {
            j_long = Some(j);
        } else {
            break;
        }
    }
    if j_short.is_none() && i < n_steps {
        j_short = Some(n_steps);
    }
    if j_long == j_short {
        j_long = None;
    }
    [j_short, j_long]
}

fn has_interior_turn(
    stations: &[Station; MAX_STATIONS],
    i: usize,
    j: usize,
    max_turn_rad: f32,
) -> bool {
    for k in (i + 1)..j {
        if stations[k].turn_at_vertex > max_turn_rad {
            return true;
        }
    }
    false
}

fn bj_ceiling_clear(
    stations: &[Station; MAX_STATIONS],
    i: usize,
    j: usize,
    vh0: f32,
    vy0: f32,
    gravity: f32,
    air_drag: f32,
) -> bool {
    let s0 = stations[i].s;
    let t_apex = vy0 / gravity;
    let y_at = |t: f32| (vy0 * t - 0.5 * gravity * t * t).max(0.0);
    for k in i..j {
        if stations[k].is_low_vent {
            return false;
        }
        let ds_lo = (stations[k].s - s0).max(0.0);
        let ds_hi = (stations[k + 1].s - s0).max(ds_lo);
        let t_lo = air_time_for_dist(ds_lo, vh0, air_drag);
        let t_hi = air_time_for_dist(ds_hi, vh0, air_drag);
        let mut y_max = y_at(t_lo).max(y_at(t_hi));
        if t_apex >= t_lo && t_apex <= t_hi {
            y_max = y_max.max(y_at(t_apex));
        }
        let margin = if stations[k].is_doorway {
            DOORWAY_HEAD_MARGIN_M
        } else {
            WALK_HEAD_MARGIN_M
        };
        if y_max + margin > stations[k].min_ceil_h {
            return false;
        }
    }
    !stations[j].is_low_vent
}

fn air_roll_ceiling_clear(stations: &[Station; MAX_STATIONS], i: usize, j: usize) -> bool {
    for k in i..=j {
        if stations[k].is_low_vent {
            return false;
        }
        let min_req = if stations[k].is_doorway {
            2.45
        } else {
            STRAIGHT_MIN_CEIL_H_M
        };
        if stations[k].min_ceil_h < min_req {
            return false;
        }
    }
    true
}

fn dj_ceiling_clear(stations: &[Station; MAX_STATIONS], i: usize, j: usize) -> bool {
    for k in i..=j {
        if stations[k].is_low_vent || stations[k].min_ceil_h < 2.40 {
            return false;
        }
    }
    true
}

#[inline]
fn air_dist(v0: f32, drag: f32, t: f32) -> f32 {
    if drag > 1e-4 {
        v0 * (1.0 - (-drag * t).exp()) / drag
    } else {
        v0 * t
    }
}

#[inline]
fn air_speed(v0: f32, drag: f32, t: f32) -> f32 {
    if drag > 1e-4 {
        v0 * (-drag * t).exp()
    } else {
        v0
    }
}

#[inline]
fn air_time_for_dist(ds: f32, v0: f32, drag: f32) -> f32 {
    let v0 = v0.max(1.0);
    if drag > 1e-4 {
        let ratio = (ds * drag / v0).clamp(0.0, 0.92);
        -(1.0 - ratio).ln() / drag
    } else {
        ds / v0
    }
}

fn chord_aligned(a: [f32; 3], b: [f32; 3], dir_xz: [f32; 2], max_angle_rad: f32) -> bool {
    let Some(chord) = norm_xz([b[0] - a[0], b[2] - a[2]]) else {
        return true;
    };
    angle_between_xz(chord, dir_xz) <= max_angle_rad
}

fn resolve_stop_goal_s(sg: [f32; 3], raw_segs: &[RawSeg], accum_s: f32) -> f32 {
    let mut best_d2 = f32::INFINITY;
    let mut best_s = accum_s;
    for seg in raw_segs {
        let d = [
            seg.p1[0] - seg.p0[0],
            seg.p1[1] - seg.p0[1],
            seg.p1[2] - seg.p0[2],
        ];
        let l2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        let t = if l2 > 1e-6 {
            (((sg[0] - seg.p0[0]) * d[0]
                + (sg[1] - seg.p0[1]) * d[1]
                + (sg[2] - seg.p0[2]) * d[2])
                / l2)
                .clamp(0.0, 1.0)
        } else {
            0.0
        };
        let proj = [
            seg.p0[0] + d[0] * t,
            seg.p0[1] + d[1] * t,
            seg.p0[2] + d[2] * t,
        ];
        let dx = sg[0] - proj[0];
        let dy = sg[1] - proj[1];
        let dz = sg[2] - proj[2];
        let d2 = dx * dx + dy * dy + dz * dz;
        if d2 < best_d2 {
            best_d2 = d2;
            best_s = seg.s0 + (seg.s1 - seg.s0) * t;
        }
    }
    if best_d2 <= 3.5 * 3.5 {
        best_s
    } else {
        let last_pt = raw_segs.last().map_or([0.0; 3], |s| s.p1);
        accum_s + d3(last_pt, sg)
    }
}

fn sample_raw_corridor(raw_segs: &[RawSeg], s: f32) -> ([f32; 3], [f32; 2]) {
    for seg in raw_segs {
        if s <= seg.s1 + 1e-4 {
            let len = (seg.s1 - seg.s0).max(1e-5);
            let t = ((s - seg.s0) / len).clamp(0.0, 1.0);
            let pos = [
                seg.p0[0] + (seg.p1[0] - seg.p0[0]) * t,
                seg.p0[1] + (seg.p1[1] - seg.p0[1]) * t,
                seg.p0[2] + (seg.p1[2] - seg.p0[2]) * t,
            ];
            return (pos, seg.dir_xz);
        }
    }
    let last = raw_segs.last().unwrap();
    (last.p1, last.dir_xz)
}

fn project_onto_seg(pos: [f32; 3], a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let l2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
    let t = if l2 > 1e-6 {
        (((pos[0] - a[0]) * d[0] + (pos[1] - a[1]) * d[1] + (pos[2] - a[2]) * d[2]) / l2)
            .clamp(0.0, 1.0)
    } else {
        0.0
    };
    [a[0] + d[0] * t, a[1] + d[1] * t, a[2] + d[2] * t]
}

fn segment_meta(path: &Local3DPath, idx: usize) -> CorridorSegment {
    if let Some(&seg) = path.segments.get(idx) {
        return seg;
    }
    let a = path.pts[idx];
    let b = path.pts[idx + 1];
    let is_jump = path.jumps.get(idx).copied().unwrap_or(false);
    let edge_kind = if is_jump {
        let dy = b[1] - a[1];
        if dy > 0.5 {
            CorridorEdgeKind::Parkour(ParkourLinkKind::Climb)
        } else if dy < -0.5 {
            CorridorEdgeKind::Parkour(ParkourLinkKind::Drop)
        } else {
            CorridorEdgeKind::Parkour(ParkourLinkKind::Vault)
        }
    } else {
        CorridorEdgeKind::Walk
    };
    CorridorSegment {
        portal_width_m: 4.0,
        ceiling_h_m: 4.0,
        turn_angle_rad: geom_turn_angle(&path.pts, idx),
        edge_kind,
        link_user_id: None,
    }
}

fn geom_turn_angle(pts: &[[f32; 3]], idx: usize) -> f32 {
    if idx + 2 >= pts.len() {
        return 0.0;
    }
    let d0 = norm_xz([pts[idx + 1][0] - pts[idx][0], pts[idx + 1][2] - pts[idx][2]]);
    let d1 = norm_xz([
        pts[idx + 2][0] - pts[idx + 1][0],
        pts[idx + 2][2] - pts[idx + 1][2],
    ]);
    match (d0, d1) {
        (Some(a), Some(b)) => angle_between_xz(a, b),
        _ => 0.0,
    }
}

fn seg_turn_angle(path: &Local3DPath, idx: usize, meta_turn: f32) -> f32 {
    let g = geom_turn_angle(&path.pts, idx);
    if meta_turn.is_finite() && meta_turn > 0.0 {
        meta_turn.max(g)
    } else {
        g
    }
}

#[inline]
fn norm_xz(v: [f32; 2]) -> Option<[f32; 2]> {
    let n = v[0].hypot(v[1]);
    if n.is_finite() && n > 1e-4 {
        Some([v[0] / n, v[1] / n])
    } else {
        None
    }
}

#[inline]
fn angle_between_xz(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] * b[0] + a[1] * b[1]).clamp(-1.0, 1.0).acos()
}

#[inline]
fn yaw_from_xz(dir: [f32; 2]) -> f32 {
    dir[0].atan2(dir[1])
}

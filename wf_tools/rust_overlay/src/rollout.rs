//! Движок **Counterfactual Rollout** (ADR-0009): детерминированный офлайн-прогон `WalkEngine`
//! с произвольного `DecisionFrame` на 50 Гц поверх сохранённого мира (`Nav` + `Geometry`).
#![allow(dead_code)]

use crate::dev_proto::TuneParams;
use crate::geometry::Geometry;
use crate::nav::Nav;
use crate::replay::{CounterfactualRollout, DecisionFrame, LoadedReplay, RouteSnapshot};
use crate::walk_core::{self, right_xz, CameraArbiter, TickInput, TickOutput, WalkEngine};
use wf_nav::flow_field::LocalFlowField;
use wf_nav::physics::PhysicsModel;

pub const GATE_MAX_CAM_ACCEL: f32 = 75.0;
pub const GATE_MAX_STUCK_EP_S: f32 = 60.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RoutePlanMode {
    #[default]
    ReplanCurrent,
    Recorded,
}

impl RoutePlanMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReplanCurrent => "replan",
            Self::Recorded => "recorded",
        }
    }
}

/// Проверка Optimization Gate (ADR-0010): `wall_clips == 0`, `cam_accel_max <= 75 rad/s²`,
/// достижение цели (`reached`) и отсутствие `stuck_timeout` (`max_stuck_ep_s < 60 с`).
pub fn check_optimization_gate(
    wall_clips: usize,
    cam_accel_max: f32,
    reached: bool,
    max_stuck_ep_s: f32,
) -> (bool, Vec<String>) {
    let mut notes = Vec::new();
    if wall_clips > 0 {
        notes.push(format!("wall_clips={wall_clips} (>0)"));
    }
    if cam_accel_max > GATE_MAX_CAM_ACCEL {
        notes.push(format!("cam_accel_max={cam_accel_max:.1} (>{GATE_MAX_CAM_ACCEL:.0})"));
    }
    if !reached {
        notes.push("goal_not_reached".into());
    }
    if max_stuck_ep_s >= GATE_MAX_STUCK_EP_S {
        notes.push(format!("stuck_timeout={max_stuck_ep_s:.1}s (>={GATE_MAX_STUCK_EP_S:.0}s)"));
    }
    (notes.is_empty(), notes)
}

fn polyline_length_m(pts: &[[f32; 3]]) -> f32 {
    pts.windows(2)
        .map(|w| {
            let dx = w[1][0] - w[0][0];
            let dy = w[1][1] - w[0][1];
            let dz = w[1][2] - w[0][2];
            (dx * dx + dy * dy + dz * dz).sqrt()
        })
        .sum()
}

fn count_route_wall_clips(pts: &[[f32; 3]], jumps: &[bool], geom: Option<&Geometry>) -> usize {
    let Some(g) = geom else { return 0 };
    let cap = wf_nav::physx::Capsule { radius: 0.45, height: 1.75 };
    let mut clips = 0usize;
    for (i, w) in pts.windows(2).enumerate() {
        if jumps.get(i).copied().unwrap_or(false) {
            continue;
        }
        if g.capsule_sweep(w[0], w[1], cap).is_some() {
            clips += 1;
        }
    }
    clips
}

/// Перестраивает маршрут текущим алгоритмом навигации (`Nav` + `Geometry`) от `start` до `goal`.
pub fn replan_route(
    nav: &Nav,
    geom: Option<&Geometry>,
    start: [f32; 3],
    goal: [f32; 3],
) -> Option<(Vec<[f32; 3]>, Vec<bool>, usize)> {
    let st = nav.locate_player(start).or_else(|| nav.locate(start))?;
    let gt = nav.locate(goal).or_else(|| nav.locate_player(goal))?;
    let s = nav.search_avoiding_portal_ex(st, start, &[], 0.0, 0.0, None, None, None, Some((gt, goal)));
    let (_, end_tri) = nav.cost(&s, gt, goal)?;
    let raw = nav.path_raw(&s, end_tri, goal);
    let opt = nav.optimize_path_avoiding(&raw, geom, None, &[], 0.0).0;
    if opt.pts.len() < 2 {
        return None;
    }
    let clips = count_route_wall_clips(&opt.pts, &opt.jumps, geom);
    Some((opt.pts, opt.jumps, clips))
}

pub(crate) const SIM_DT: f32 = 0.02;
const SIM_TICK_MS: u64 = 20;

/// Скольжение горизонтального перемещения `(hdx, hdz)` вдоль нормалей PhysX (до 2 итераций).
pub(crate) fn slide_horizontal(
    g: &Geometry,
    pos: [f32; 3],
    mut hdx: f32,
    mut hdz: f32,
    vel: &mut [f32; 3],
    radius: f32,
) -> [f32; 2] {
    let (mut cx, mut cz) = (pos[0], pos[2]);
    for _ in 0..2 {
        let hlen = hdx.hypot(hdz);
        if hlen <= 1e-4 {
            break;
        }
        let probe_d = hlen + radius;
        let dx = hdx / hlen * probe_d;
        let dz = hdz / hlen * probe_d;
        let a = [cx, pos[1] + 1.0, cz];
        if let Some((hit_t, norm)) = g.raycast_normal(a, [a[0] + dx, a[1], a[2] + dz]) {
            let hit_dist = hit_t * probe_d;
            let allowed = (hit_dist - radius).max(0.0);
            cx += hdx / hlen * allowed;
            cz += hdz / hlen * allowed;
            let rem = (hlen - allowed).max(0.0);
            let nlen = norm[0].hypot(norm[2]);
            if nlen > 0.15 {
                let (mut nx, mut nz) = (norm[0] / nlen, norm[2] / nlen);
                if nx * dx + nz * dz > 0.0 {
                    nx = -nx;
                    nz = -nz;
                }
                // Если точка уже вплотную к стене (< radius), слегка выталкиваем наружу по нормали, чтобы не залипнуть.
                if hit_dist < radius {
                    let push = (radius - hit_dist).min(0.08);
                    cx += nx * push;
                    cz += nz * push;
                }
                let rdx = hdx / hlen * rem;
                let rdz = hdz / hlen * rem;
                let vn = vel[0] * nx + vel[2] * nz;
                if vn < 0.0 {
                    vel[0] = (vel[0] - nx * vn) * 0.88;
                    vel[2] = (vel[2] - nz * vn) * 0.88;
                }
                let dn = rdx * nx + rdz * nz;
                hdx = (rdx - nx * dn) * 0.92;
                hdz = (rdz - nz * dn) * 0.92;
            } else {
                vel[0] *= 0.25;
                vel[2] *= 0.25;
                break;
            }
        } else {
            cx += hdx;
            cz += hdz;
            break;
        }
    }
    [cx, cz]
}

/// Кинематика тела симуляции (позиция, скорость, таймер переката, курс и опора).
#[derive(Clone, Copy, Debug)]
pub(crate) struct SimBody {
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub roll_timer: f32,
    pub yaw: f32,
    pub grounded: bool,
}

/// Один шаг 50 Гц физики тела (импульсы паркура, ускорение, гравитация, коллизия стен/потолка и опора).
pub(crate) fn step_physics(
    body: &mut SimBody,
    out: &TickOutput,
    phys: &PhysicsModel,
    nav: &Nav,
    geom: Option<&Geometry>,
    dt: f32,
) -> [f32; 3] {
    let pos = body.pos;
    let vel = &mut body.vel;
    let roll_timer = &mut body.roll_timer;
    let yaw = body.yaw;
    let grounded = body.grounded;
    let fwd = [yaw.sin(), yaw.cos()];
    let rgt = right_xz(fwd);
    let mut wish = [0.0f32, 0.0f32];
    if out.keys[0] {
        wish[0] += fwd[0];
        wish[1] += fwd[1];
    }
    if out.keys[2] {
        wish[0] -= fwd[0];
        wish[1] -= fwd[1];
    }
    if out.keys[3] {
        wish[0] += rgt[0];
        wish[1] += rgt[1];
    }
    if out.keys[1] {
        wish[0] -= rgt[0];
        wish[1] -= rgt[1];
    }
    let wlen = wish[0].hypot(wish[1]);
    if wlen > 1e-3 {
        wish = [wish[0] / wlen, wish[1] / wlen];
    }

    if out.do_bj {
        let lxz = out.look_dir[0].hypot(out.look_dir[2]).max(1e-3);
        let bj_pitch = out.look_dir[1].clamp(-1.0, 1.0).asin();
        *vel = phys.bj_launch([out.look_dir[0] / lxz, out.look_dir[2] / lxz], bj_pitch);
    } else if out.do_glide_roll {
        vel[0] += fwd[0] * phys.ctrl_roll_boost;
        vel[2] += fwd[1] * phys.ctrl_roll_boost;
        vel[1] = vel[1].min(phys.ctrl_roll_vy);
    } else if out.do_air_roll {
        vel[0] += fwd[0] * phys.air_roll_boost;
        vel[2] += fwd[1] * phys.air_roll_boost;
        vel[1] = vel[1].min(phys.air_roll_vy);
    } else if out.do_brake_dj {
        vel[0] *= 0.25;
        vel[2] *= 0.25;
        vel[1] = phys.double_jump_vv * 0.65;
    } else if out.do_slam {
        vel[0] *= 0.25;
        vel[2] *= 0.25;
        vel[1] = phys.slam_vy;
    } else if out.do_wall_hop {
        vel[1] = phys.wall_hop_vv;
        let dir = if wlen > 1e-3 { wish } else { fwd };
        vel[0] = dir[0] * phys.wall_hop_vh;
        vel[2] = dir[1] * phys.wall_hop_vh;
    } else if out.do_double_jump {
        vel[1] = phys.double_jump_vv;
        if wlen > 1e-3 {
            vel[0] = wish[0] * phys.sprint_speed * 1.15;
            vel[2] = wish[1] * phys.sprint_speed * 1.15;
        }
    } else if out.do_jump {
        vel[1] = phys.jump_vv;
        if wlen > 1e-3 {
            vel[0] = wish[0] * phys.sprint_speed;
            vel[2] = wish[1] * phys.sprint_speed;
        }
    } else if out.do_ground_roll {
        *roll_timer = phys.ground_roll_s;
        let dir = if wlen > 1e-3 { wish } else { fwd };
        vel[0] = dir[0] * phys.ground_roll_speed;
        vel[2] = dir[1] * phys.ground_roll_speed;
    } else if grounded {
        if *roll_timer > 0.0 {
            *roll_timer -= dt;
        } else {
            let target_spd = if out.crouch_slide {
                phys.slide_speed
            } else if out.keys[4] {
                phys.sprint_speed
            } else {
                phys.walk_speed
            };
            let tx = wish[0] * target_spd;
            let tz = wish[1] * target_spd;
            let blend = (phys.ground_accel * dt).min(1.0);
            vel[0] += (tx - vel[0]) * blend;
            vel[2] += (tz - vel[2]) * blend;
        }
    } else {
        let drag = (1.0 - phys.air_drag * dt).max(0.0);
        vel[0] *= drag;
        vel[2] *= drag;
        vel[0] += wish[0] * phys.air_control * dt;
        vel[2] += wish[1] * phys.air_control * dt;
    }

    if !grounded || vel[1] > 0.0 {
        let g_eff = if out.aim_glide {
            phys.gravity * phys.glide_gravity_scale
        } else {
            phys.gravity
        };
        vel[1] -= g_eff * dt;
    }

    let mut next = [pos[0] + vel[0] * dt, pos[1] + vel[1] * dt, pos[2] + vel[2] * dt];
    if let Some(g) = geom {
        let [nx, nz] = slide_horizontal(g, pos, vel[0] * dt, vel[2] * dt, vel, phys.radius);
        next[0] = nx;
        next[2] = nz;
        let head_h = if out.crouch_slide { 1.0 } else { 1.75 };
        if vel[1] > 0.0
            && g.blocked(
                [pos[0], pos[1] + 0.85, pos[2]],
                [pos[0], next[1] + head_h, pos[2]],
            )
        {
            next[1] = pos[1];
            vel[1] = 0.0;
        }
    }

    let mut landed = false;
    if let Some(gy) = nav.ground(next[0], next[2], next[1]) {
        if next[1] <= gy + 0.05 && next[1] >= gy - 1.5 && vel[1] <= 0.0 {
            next[1] = gy;
            vel[1] = 0.0;
            landed = true;
        }
    }
    // Если игрок вне `Navigation Mesh` (например, в яме или на бортике), опора берётся по `Static World Collision`.
    if !landed && vel[1] <= 0.0 {
        if let Some(g) = geom {
            let top_y = pos[1] + 0.6;
            let bot_y = next[1] - 0.15;
            if top_y > bot_y {
                if let Some(t) = g.raycast([next[0], top_y, next[2]], [next[0], bot_y, next[2]]) {
                    next[1] = top_y + (bot_y - top_y) * t;
                    vel[1] = 0.0;
                }
            }
        }
    }
    next
}

struct SimContext<'a> {
    nav: &'a Nav,
    geom: Option<&'a Geometry>,
    dyn_obs: &'a [crate::geometry::DynamicObstacle],
    barriers: &'a [walk_core::InteractiveBarrier],
    tp: TuneParams,
    phys: PhysicsModel,
    route_mode: RoutePlanMode,
    tile_ref: &'a [([f32; 3], String)],
}

fn nearest_recorded_tile(tile_ref: &[([f32; 3], String)], pos: [f32; 3]) -> String {
    tile_ref
        .iter()
        .min_by(|a, b| {
            let da = (a.0[0] - pos[0]).hypot(a.0[2] - pos[2]);
            let db = (b.0[0] - pos[0]).hypot(b.0[2] - pos[2]);
            da.total_cmp(&db)
        })
        .map(|(_, id)| id.clone())
        .unwrap_or_default()
}

fn normalize_route_jumps(pts_len: usize, jumps: &mut Vec<bool>) {
    jumps.resize(pts_len.saturating_sub(1), false);
}

fn wrap_pi(a: f32) -> f32 {
    if !a.is_finite() {
        return 0.0;
    }
    (a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

fn resolve_leg_route(
    nav: &Nav,
    geom: Option<&Geometry>,
    mode: RoutePlanMode,
    start: [f32; 3],
    goal: [f32; 3],
    rec_pts: &[[f32; 3]],
    rec_jumps: &[bool],
) -> (Vec<[f32; 3]>, Vec<bool>, usize) {
    if mode == RoutePlanMode::ReplanCurrent {
        if let Some((pts, mut jumps, clips)) = replan_route(nav, geom, start, goal) {
            normalize_route_jumps(pts.len(), &mut jumps);
            return (pts, jumps, clips);
        }
    }
    let mut jumps = rec_jumps.to_vec();
    normalize_route_jumps(rec_pts.len(), &mut jumps);
    let clips = count_route_wall_clips(rec_pts, &jumps, geom);
    (rec_pts.to_vec(), jumps, clips)
}

struct MissionLeg<'a> {
    start: [f32; 3],
    goal: [f32; 3],
    extracting: bool,
    phase_name: &'a str,
    rec_route: Option<&'a RouteSnapshot>,
}

struct LegParams<'a> {
    start_pos: [f32; 3],
    start_vel: [f32; 3],
    start_yaw: f32,
    start_pitch: f32,
    start_grounded: bool,
    stop: [f32; 3],
    extracting: bool,
    phase_name: &'a str,
    tile_id: &'a str,
    world_version: u32,
    route_version: u32,
    base_ts_ms: u64,
    time_offset_ms: u64,
    max_duration_s: f32,
    route_pts: Vec<[f32; 3]>,
    route_jumps: Vec<bool>,
}

struct LegOutcome {
    frames: Vec<DecisionFrame>,
    reached: bool,
    stuck_s: f32,
    slow_s: f32,
    max_stuck_ep_s: f32,
    cam_accel_max: f32,
    dist_m: f32,
    end_t_ms: u64,
}

fn simulate_leg(ctx: &SimContext<'_>, mut p: LegParams<'_>) -> LegOutcome {
    normalize_route_jumps(p.route_pts.len(), &mut p.route_jumps);
    let mut eng = WalkEngine::new();
    eng.physics = ctx.phys;
    let mut cam = CameraArbiter::default();
    if let Some(gt) = ctx.nav.locate(p.stop) {
        let ff = LocalFlowField::build(ctx.nav, gt, p.stop, None, 35.0, None, &[], 0.0);
        eng.set_flow_field(Some(std::sync::Arc::new(ff)));
    }

    let mut pos = p.start_pos;
    let mut vel = p.start_vel;
    let mut yaw = p.start_yaw;
    let mut pitch = p.start_pitch;
    let mut grounded = p.start_grounded;
    let mut roll_timer = 0.0f32;
    let mut prev_yaw_vel = 0.0f32;
    let mut avoid_zones: Vec<[f32; 3]> = Vec::new();
    let mut last_safe = pos;
    let mut stuck_s = 0.0f32;
    let mut slow_s = 0.0f32;
    let mut cur_stuck_ep_s = 0.0f32;
    let mut max_stuck_ep_s = 0.0f32;
    let mut cam_accel_max = 0.0f32;
    let mut dist_m = 0.0f32;
    let mut reached = false;

    let max_ticks = (p.max_duration_s.max(0.0) / SIM_DT).round() as u64;
    let mut frames = Vec::with_capacity(max_ticks.min(4096) as usize);
    let mut end_t_ms = p.time_offset_ms;

    for tick in 0..max_ticks {
        let now_ms = tick * SIM_TICK_MS;
        let ground_y = ctx.nav.ground(pos[0], pos[2], pos[1]);
        if tick > 0 {
            grounded = walk_core::is_grounded(ctx.geom, ground_y, pos, vel[1]);
        }
        if grounded && ctx.nav.locate(pos).is_some() {
            last_safe = pos;
        } else if pos[1] < last_safe[1] - 8.0
            && ground_y.is_none()
            && ctx.geom.is_none_or(|g| g.raycast(pos, [pos[0], pos[1] - 60.0, pos[2]]).is_none())
        {
            pos = last_safe;
            vel = [0.0; 3];
        }

        let inp = TickInput {
            now_ms,
            player: pos,
            vel,
            cam_forward: [yaw.sin(), yaw.cos()],
            grounded,
            nav: Some(ctx.nav),
            geom: ctx.geom,
            clearance: None,
            dynamic_obstacles: ctx.dyn_obs,
            interactive_barriers: ctx.barriers,
            route_pts: &p.route_pts,
            route_jumps: &p.route_jumps,
            stop: p.stop,
            extracting: p.extracting,
            parkour_on: true,
            sprint_on: true,
            aiming: false,
            hold_progress: false,
            aligned_override: None,
            vitals: None,
            combat_hint: walk_core::CombatMovementHint::default(),
            tp: ctx.tp,
        };
        let out = eng.tick(&inp);

        // В режиме `RoutePlanMode::Recorded` маршрут жёстко зафиксирован (изолируем Movement Core).
        if ctx.route_mode == RoutePlanMode::ReplanCurrent {
            let ban = out.forward_blocked.or(out.banned_link);
            if let Some(ban_pt) = ban {
                avoid_zones.push(ban_pt);
                if avoid_zones.len() > 8 {
                    avoid_zones.remove(0);
                }
            }
            if ban.is_some() || out.replan {
                if let (Some(st), Some(gt)) = (ctx.nav.locate_player(pos), ctx.nav.locate(p.stop)) {
                    let s = ctx.nav.search_avoiding_portal_ex(
                        st, pos, &avoid_zones, 2.6, 250.0, None, None, None, Some((gt, p.stop)),
                    );
                    if let Some((_, end_tri)) = ctx.nav.cost(&s, gt, p.stop) {
                        let raw = ctx.nav.path_raw(&s, end_tri, p.stop);
                        let opt = ctx.nav.optimize_path_avoiding(&raw, ctx.geom, None, &avoid_zones, 2.6).0;
                        if opt.pts.len() >= 2 {
                            p.route_pts = opt.pts;
                            p.route_jumps = opt.jumps;
                            normalize_route_jumps(p.route_pts.len(), &mut p.route_jumps);
                            eng.reset_leg();
                        }
                    }
                }
            }
        }

        let target_yaw = out.look_dir[0].atan2(out.look_dir[2]);
        let dyaw = wrap_pi(target_yaw - yaw);
        let target_pitch = out.look_dir[1].clamp(-0.99, 0.99).asin();
        let dpitch = target_pitch - pitch;
        let cs = cam.step(dyaw, dpitch, SIM_DT, now_ms, 1080.0, out.critical_camera);
        let yaw_vel = cs.dyaw_rad / SIM_DT;
        let cam_accel = (yaw_vel - prev_yaw_vel).abs() / SIM_DT;
        cam_accel_max = cam_accel_max.max(cam_accel);
        prev_yaw_vel = yaw_vel;
        yaw += cs.dyaw_rad;
        pitch = (pitch + cs.dpitch_rad).clamp(-1.35, 1.35);

        let spd = vel[0].hypot(vel[2]);
        if spd < 4.0 { slow_s += SIM_DT; }
        if spd < 1.0 {
            stuck_s += SIM_DT;
            cur_stuck_ep_s += SIM_DT;
            max_stuck_ep_s = max_stuck_ep_s.max(cur_stuck_ep_s);
        } else {
            cur_stuck_ep_s = 0.0;
        }

        let tile_id = if !p.tile_id.is_empty() {
            p.tile_id.to_owned()
        } else {
            nearest_recorded_tile(ctx.tile_ref, pos)
        };
        let global_t_ms = p.time_offset_ms + now_ms;
        end_t_ms = global_t_ms + SIM_TICK_MS;
        frames.push(DecisionFrame {
            idx: tick as u32,
            t_ms: global_t_ms as u32,
            ts_ms: p.base_ts_ms.saturating_add(global_t_ms),
            world_version: p.world_version,
            route_version: p.route_version,
            player: pos,
            vel,
            eye: [pos[0], pos[1] + 1.5, pos[2]],
            yaw,
            pitch,
            speed: spd,
            grounded,
            keys: out.keys,
            action: out.action.to_owned(),
            phase: p.phase_name.to_owned(),
            tile_id,
            maneuver_phase: out.maneuver_phase.to_owned(),
            candidates: out.candidates.clone(),
            camera_owner: if out.critical_camera { "CriticalParkour".into() } else { "Navigation".into() },
            camera_reason: out.action.to_owned(),
            cam_vel: yaw_vel.abs(),
            cam_accel,
            active_barrier: ctx.barriers.first().copied(),
            arc_probes: out.arc_probes.clone(),
            stuck: out.deadend_attempts > 0 || out.backtracking,
            backtracking: out.backtracking,
            close_block: out.close_block,
            ceil_ok: out.ceil_ok,
            arc_ok: out.arc_ok,
            bj_clear: out.bj_clear,
            roll_clear: out.roll_clear,
            stop_dist: (p.stop[0] - pos[0]).hypot(p.stop[2] - pos[2]),
            goal_angle_deg: out.goal_angle_deg,
            leg_idx: out.leg_idx,
            bj_reject: out.bj_reject.to_owned(),
            ..Default::default()
        });

        if out.arrived {
            reached = true;
            break;
        }
        if cur_stuck_ep_s >= GATE_MAX_STUCK_EP_S {
            break;
        }

        let mut body = SimBody { pos, vel, roll_timer, yaw, grounded };
        let next = step_physics(&mut body, &out, &ctx.phys, ctx.nav, ctx.geom, SIM_DT);
        dist_m += (next[0] - pos[0]).hypot(next[2] - pos[2]);
        pos = next;
        vel = body.vel;
        roll_timer = body.roll_timer;
    }

    LegOutcome {
        frames,
        reached,
        stuck_s,
        slow_s,
        max_stuck_ep_s,
        cam_accel_max,
        dist_m,
        end_t_ms,
    }
}

/// Запускает детерминированный **Counterfactual Rollout** от `replay.frames[start_frame_idx]`
/// на 50 Гц (`dt = 0.02 с`) до `max_duration_s` или достижения цели (`out.arrived`).
pub fn run_counterfactual_rollout(
    replay: &LoadedReplay,
    start_frame_idx: usize,
    max_duration_s: f32,
) -> Result<CounterfactualRollout, String> {
    run_counterfactual_rollout_ex(
        replay,
        start_frame_idx,
        max_duration_s,
        RoutePlanMode::ReplanCurrent,
        TuneParams::default(),
        PhysicsModel::default(),
    )
}

pub fn run_counterfactual_rollout_ex(
    replay: &LoadedReplay,
    start_frame_idx: usize,
    max_duration_s: f32,
    mode: RoutePlanMode,
    tp: TuneParams,
    phys: PhysicsModel,
) -> Result<CounterfactualRollout, String> {
    let start_frame = replay.frames.get(start_frame_idx).ok_or_else(|| {
        format!("start_frame_idx {start_frame_idx} out of range (frames={})", replay.frames.len())
    })?;
    let world = replay
        .worlds
        .get(start_frame.world_version as usize)
        .or_else(|| replay.worlds.first())
        .ok_or_else(|| "replay has no world snapshot".to_owned())?;

    let nav = Nav::from_snap(world.nav.clone());
    let geom = world.collision.clone().map(Geometry::from_snap_simulation);
    let route_snap = replay
        .routes
        .get(start_frame.route_version as usize)
        .filter(|r| !r.pts.is_empty());
    let rec_pts = route_snap.map(|r| r.pts.clone()).unwrap_or_else(|| world.route_pts.clone());
    let rec_jumps = route_snap.map(|r| r.jumps.clone()).unwrap_or_else(|| world.route_jumps.clone());
    let stop = route_snap
        .and_then(|r| r.stop)
        .or(world.stop)
        .or_else(|| rec_pts.last().copied())
        .unwrap_or(start_frame.player);

    let (route_pts, route_jumps, clips) =
        resolve_leg_route(&nav, geom.as_ref(), mode, start_frame.player, stop, &rec_pts, &rec_jumps);
    let planned_route = RouteSnapshot {
        version: 0,
        generation: 1,
        mode: mode.as_str().to_owned(),
        rebuild_reason: format!("rollout_{}", mode.as_str()),
        committed_prefix_len: route_pts.len(),
        pts: route_pts.clone(),
        jumps: route_jumps.clone(),
        stop: Some(stop),
    };
    let dyn_obs = if !start_frame.dynamic_obstacles.is_empty() {
        &start_frame.dynamic_obstacles[..]
    } else {
        &world.dynamic_obstacles[..]
    };
    let barrier_fallback: Vec<_> = start_frame.active_barrier.into_iter().collect();
    let barriers = if !world.interactive_barriers.is_empty() {
        &world.interactive_barriers[..]
    } else {
        &barrier_fallback[..]
    };

    let ctx = SimContext {
        nav: &nav,
        geom: geom.as_ref(),
        dyn_obs,
        barriers,
        tp,
        phys,
        route_mode: mode,
        tile_ref: &[],
    };
    let leg = simulate_leg(
        &ctx,
        LegParams {
            start_pos: start_frame.player,
            start_vel: start_frame.vel,
            start_yaw: start_frame.yaw,
            start_pitch: start_frame.pitch,
            start_grounded: start_frame.grounded,
            stop,
            extracting: start_frame.phase.contains("Эвакуац") || start_frame.phase.contains("эвакуац"),
            phase_name: &start_frame.phase,
            tile_id: &start_frame.tile_id,
            world_version: start_frame.world_version,
            route_version: 0,
            base_ts_ms: start_frame.ts_ms,
            time_offset_ms: 0,
            max_duration_s,
            route_pts: route_pts.clone(),
            route_jumps: route_jumps.clone(),
        },
    );

    let duration_s = leg.frames.last().map_or(0.0, |f| f.t_ms as f32 / 1000.0);
    let net_speed = if duration_s > 0.05 { leg.dist_m / duration_s } else { 0.0 };
    let (gate_passed, gate_notes) =
        check_optimization_gate(clips, leg.cam_accel_max, leg.reached, leg.max_stuck_ep_s);

    Ok(CounterfactualRollout {
        name: String::new(),
        route_mode: mode.as_str().to_owned(),
        start_frame_idx,
        start_t_ms: start_frame.t_ms,
        planned_routes: vec![planned_route],
        frames: leg.frames,
        reached: leg.reached,
        duration_s,
        overhead_s: 0.0,
        total_gameplay_s: duration_s,
        recorded_gameplay_s: replay.meta.duration_s,
        route_length_m: polyline_length_m(&route_pts),
        recorded_route_length_m: polyline_length_m(&rec_pts),
        route_jumps: route_jumps.iter().filter(|&&j| j).count(),
        recorded_route_jumps: rec_jumps.iter().filter(|&&j| j).count(),
        wall_clips: clips,
        stuck_s: leg.stuck_s,
        slow_s: leg.slow_s,
        cam_accel_max: leg.cam_accel_max,
        net_speed,
        gate_passed,
        gate_notes,
    })
}

/// Сквозной многофазный **Mission Benchmark Rollout** (ADR-0010):
/// симулирует `Start → Capture` (+ записанный оверхед кнелинга/боя) → `Extraction`
/// поверх финальной геометрии **Run Replay** и проверяет Optimization Gate.
pub fn run_mission_benchmark_rollout(
    replay: &LoadedReplay,
    mode: RoutePlanMode,
    tp: TuneParams,
    phys: PhysicsModel,
) -> Result<CounterfactualRollout, String> {
    if replay.frames.is_empty() {
        return Err("replay has 0 frames".into());
    }
    let world = replay
        .worlds
        .last()
        .ok_or_else(|| "replay has no world snapshot".to_owned())?;
    let nav = Nav::from_snap(world.nav.clone());
    let geom = world.collision.clone().map(Geometry::from_snap_simulation);

    // Прореженная таблица `(pos, tile_id)` из записи для атрибуции медленных тайлов в симуляции.
    let tile_ref: Vec<([f32; 3], String)> = replay
        .frames
        .iter()
        .step_by(8)
        .filter(|f| !f.tile_id.is_empty())
        .map(|f| (f.player, f.tile_id.clone()))
        .collect();

    let capture_idx = replay
        .frames
        .iter()
        .position(|f| f.phase.contains("захватить") || f.action.contains("Захват [X]"));
    let extract_start_idx = replay
        .frames
        .iter()
        .position(|f| f.phase.contains("эвакуац") || f.phase.contains("Эвакуац"));

    let mut overhead_s = 0.0f32;
    let legs: Vec<MissionLeg<'_>> =
        if let (Some(ci), Some(ei)) = (capture_idx, extract_start_idx) {
            if ci > 5 && ei > ci && ei + 5 < replay.frames.len() {
                let kneel_ms = replay.frames[ei].t_ms.saturating_sub(replay.frames[ci].t_ms);
                let aim_ms: u32 = replay.frames[..ci]
                    .windows(2)
                    .filter(|w| w[0].aiming)
                    .map(|w| w[1].t_ms.saturating_sub(w[0].t_ms))
                    .sum();
                overhead_s = ((kneel_ms + aim_ms) as f32 / 1000.0).clamp(4.0, 18.0);
                vec![
                    MissionLeg {
                        start: replay.frames[0].player,
                        goal: replay.frames[ci].player,
                        extracting: false,
                        phase_name: "Захват: цель",
                        rec_route: replay.routes.get(replay.frames[0].route_version as usize),
                    },
                    MissionLeg {
                        start: replay.frames[ci].player,
                        goal: replay.frames.last().unwrap().player,
                        extracting: true,
                        phase_name: "Захват: эвакуация",
                        rec_route: replay.routes.get(replay.frames[ei].route_version as usize),
                    },
                ]
            } else {
                vec![MissionLeg {
                    start: replay.frames[0].player,
                    goal: replay.frames.last().unwrap().player,
                    extracting: true,
                    phase_name: replay.frames[0].phase.as_str(),
                    rec_route: replay.routes.get(replay.frames[0].route_version as usize),
                }]
            }
        } else {
            let goal = replay
                .routes
                .first()
                .and_then(|r| r.stop)
                .or(world.stop)
                .unwrap_or_else(|| replay.frames.last().unwrap().player);
            vec![MissionLeg {
                start: replay.frames[0].player,
                goal,
                extracting: true,
                phase_name: replay.frames[0].phase.as_str(),
                rec_route: replay.routes.get(replay.frames[0].route_version as usize),
            }]
        };

    let ctx = SimContext {
        nav: &nav,
        geom: geom.as_ref(),
        dyn_obs: &world.dynamic_obstacles,
        barriers: &world.interactive_barriers,
        tp,
        phys,
        route_mode: mode,
        tile_ref: &tile_ref,
    };

    let mut all_frames = Vec::new();
    let mut planned_routes = Vec::new();
    let mut total_route_len = 0.0f32;
    let mut total_rec_len = 0.0f32;
    let mut total_jumps = 0usize;
    let mut total_rec_jumps = 0usize;
    let mut total_clips = 0usize;
    let mut total_stuck_s = 0.0f32;
    let mut total_slow_s = 0.0f32;
    let mut max_stuck_ep_s = 0.0f32;
    let mut cam_accel_max = 0.0f32;
    let mut total_dist_m = 0.0f32;
    let mut all_reached = true;
    let mut time_offset_ms = 0u64;
    let base_ts = replay.frames[0].ts_ms;
    let world_ver = replay.worlds.len().saturating_sub(1) as u32;

    for (leg_i, leg_spec) in legs.iter().enumerate() {
        let rec_pts = leg_spec.rec_route.map(|r| r.pts.clone()).unwrap_or_else(|| vec![leg_spec.start, leg_spec.goal]);
        let rec_jumps = leg_spec.rec_route.map(|r| r.jumps.clone()).unwrap_or_else(|| vec![false]);
        total_rec_len += polyline_length_m(&rec_pts);
        total_rec_jumps += rec_jumps.iter().filter(|&&j| j).count();

        let (route_pts, route_jumps, leg_clips) = resolve_leg_route(
            &nav, geom.as_ref(), mode, leg_spec.start, leg_spec.goal, &rec_pts, &rec_jumps,
        );
        total_clips += leg_clips;
        total_route_len += polyline_length_m(&route_pts);
        total_jumps += route_jumps.iter().filter(|&&j| j).count();
        planned_routes.push(RouteSnapshot {
            version: leg_i as u32,
            generation: (leg_i + 1) as u64,
            mode: mode.as_str().to_owned(),
            rebuild_reason: format!("{}:{}", mode.as_str(), leg_spec.phase_name),
            committed_prefix_len: route_pts.len(),
            pts: route_pts.clone(),
            jumps: route_jumps.clone(),
            stop: Some(leg_spec.goal),
        });

        let yaw0 = (leg_spec.goal[0] - leg_spec.start[0]).atan2(leg_spec.goal[2] - leg_spec.start[2]);
        let outcome = simulate_leg(
            &ctx,
            LegParams {
                start_pos: leg_spec.start,
                start_vel: [0.0; 3],
                start_yaw: yaw0,
                start_pitch: 0.0,
                start_grounded: true,
                stop: leg_spec.goal,
                extracting: leg_spec.extracting,
                phase_name: leg_spec.phase_name,
                tile_id: "",
                world_version: world_ver,
                route_version: leg_i as u32,
                base_ts_ms: base_ts,
                time_offset_ms,
                max_duration_s: 180.0,
                route_pts,
                route_jumps,
            },
        );
        if !outcome.reached {
            all_reached = false;
        }
        total_stuck_s += outcome.stuck_s;
        total_slow_s += outcome.slow_s;
        max_stuck_ep_s = max_stuck_ep_s.max(outcome.max_stuck_ep_s);
        cam_accel_max = cam_accel_max.max(outcome.cam_accel_max);
        total_dist_m += outcome.dist_m;
        time_offset_ms = outcome.end_t_ms;
        for mut fr in outcome.frames {
            fr.idx = all_frames.len() as u32;
            all_frames.push(fr);
        }
        if leg_i == 0 && legs.len() > 1 {
            time_offset_ms += (overhead_s * 1000.0).round() as u64;
        }
    }

    let move_s = all_frames.len() as f32 * SIM_DT;
    let total_gameplay_s = move_s + overhead_s;
    let net_speed = if move_s > 0.05 { total_dist_m / move_s } else { 0.0 };
    let (gate_passed, gate_notes) =
        check_optimization_gate(total_clips, cam_accel_max, all_reached, max_stuck_ep_s);

    Ok(CounterfactualRollout {
        name: String::new(),
        route_mode: mode.as_str().to_owned(),
        start_frame_idx: 0,
        start_t_ms: replay.frames[0].t_ms,
        planned_routes,
        frames: all_frames,
        reached: all_reached,
        duration_s: move_s,
        overhead_s,
        total_gameplay_s,
        recorded_gameplay_s: replay.meta.duration_s,
        route_length_m: total_route_len,
        recorded_route_length_m: total_rec_len,
        route_jumps: total_jumps,
        recorded_route_jumps: total_rec_jumps,
        wall_clips: total_clips,
        stuck_s: total_stuck_s,
        slow_s: total_slow_s,
        cam_accel_max,
        net_speed,
        gate_passed,
        gate_notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    #[test]
    fn wrap_pi_handles_non_finite_and_extreme_angles() {
        assert_eq!(wrap_pi(f32::NAN), 0.0);
        assert_eq!(wrap_pi(f32::INFINITY), 0.0);
        assert_eq!(wrap_pi(f32::NEG_INFINITY), 0.0);

        let large = wrap_pi(1.0e9);
        assert!(large.is_finite() && (-PI..=PI).contains(&large), "large={large}");
        let neg_large = wrap_pi(-1.0e9);
        assert!(neg_large.is_finite() && (-PI..=PI).contains(&neg_large), "neg_large={neg_large}");

        assert!((wrap_pi(0.5) - 0.5).abs() < 1e-6);
        assert!((wrap_pi(-0.5) + 0.5).abs() < 1e-6);
        assert!((wrap_pi(3.0 * PI - 0.25) - (PI - 0.25)).abs() < 1e-5);
    }

    #[test]
    fn normalize_route_jumps_matches_segment_count() {
        let mut short = vec![true];
        normalize_route_jumps(5, &mut short);
        assert_eq!(short, vec![true, false, false, false]);

        let mut long = vec![true, false, true, true, false];
        normalize_route_jumps(3, &mut long);
        assert_eq!(long, vec![true, false]);

        let mut empty = vec![true, true];
        normalize_route_jumps(0, &mut empty);
        assert!(empty.is_empty());

        let mut single = vec![true];
        normalize_route_jumps(1, &mut single);
        assert!(single.is_empty());
    }
}

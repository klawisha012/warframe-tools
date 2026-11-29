//! Движок **Counterfactual Rollout** (ADR-0009): детерминированный офлайн-прогон `WalkEngine`
//! с произвольного `DecisionFrame` на 50 Гц поверх сохранённого мира (`Nav` + `Geometry`).
#![allow(dead_code)]

use crate::dev_proto::TuneParams;
use crate::geometry::Geometry;
use crate::nav::Nav;
use crate::replay::{CounterfactualRollout, DecisionFrame, LoadedReplay};
use crate::walk_core::{self, right_xz, CameraArbiter, TickInput, TickOutput, WalkEngine};
use wf_nav::flow_field::LocalFlowField;
use wf_nav::physics::PhysicsModel;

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

/// Запускает детерминированный **Counterfactual Rollout** от `replay.frames[start_frame_idx]`
/// на 50 Гц (`dt = 0.02 с`) до `max_duration_s` или достижения цели (`out.arrived`).
/// Одинаково работает для полных **Run Replays** и legacy `.wfscene`.
pub fn run_counterfactual_rollout(
    replay: &LoadedReplay,
    start_frame_idx: usize,
    max_duration_s: f32,
) -> Result<CounterfactualRollout, String> {
    let start_frame = replay.frames.get(start_frame_idx).ok_or_else(|| {
        format!(
            "start_frame_idx {start_frame_idx} out of range (frames={})",
            replay.frames.len()
        )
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
    let mut route_pts = route_snap
        .map(|r| r.pts.clone())
        .unwrap_or_else(|| world.route_pts.clone());
    let mut route_jumps = route_snap
        .map(|r| r.jumps.clone())
        .unwrap_or_else(|| world.route_jumps.clone());
    let stop = route_snap
        .and_then(|r| r.stop)
        .or(world.stop)
        .or_else(|| route_pts.last().copied())
        .unwrap_or(start_frame.player);

    let phys = PhysicsModel::default();
    let tp = TuneParams::default();
    let mut eng = WalkEngine::new();
    let mut cam = CameraArbiter::default();
    if let Some(gt) = nav.locate(stop) {
        let ff = LocalFlowField::build(&nav, gt, stop, None, 35.0, None, &[], 0.0);
        eng.set_flow_field(Some(std::sync::Arc::new(ff)));
    }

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

    let mut pos = start_frame.player;
    let mut vel = start_frame.vel;
    let mut yaw = start_frame.yaw;
    let mut pitch = start_frame.pitch;
    let mut grounded = start_frame.grounded;
    let mut roll_timer = 0.0f32;
    let mut prev_yaw_vel = 0.0f32;
    let mut avoid_zones: Vec<[f32; 3]> = Vec::new();
    let mut last_safe = pos;

    let max_ticks = (max_duration_s.max(0.0) / SIM_DT).round() as u64;
    let mut frames = Vec::with_capacity(max_ticks.min(4096) as usize);
    let mut reached = false;

    for tick in 0..max_ticks {
        let now_ms = tick * SIM_TICK_MS;
        let ground_y = nav.ground(pos[0], pos[2], pos[1]);
        if tick > 0 {
            grounded = walk_core::is_grounded(geom.as_ref(), ground_y, pos, vel[1]);
        }
        if grounded && nav.locate(pos).is_some() {
            last_safe = pos;
        } else if pos[1] < last_safe[1] - 8.0
            && ground_y.is_none()
            && geom
                .as_ref()
                .is_none_or(|g| g.raycast(pos, [pos[0], pos[1] - 60.0, pos[2]]).is_none())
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
            nav: Some(&nav),
            geom: geom.as_ref(),
            clearance: None,
            dynamic_obstacles: dyn_obs,
            interactive_barriers: barriers,
            route_pts: &route_pts,
            route_jumps: &route_jumps,
            stop,
            extracting: true,
            parkour_on: true,
            sprint_on: true,
            aiming: false,
            hold_progress: false,
            aligned_override: None,
            vitals: None,
            combat_hint: walk_core::CombatMovementHint::default(),
            tp,
        };
        let out = eng.tick(&inp);

        let ban = out.forward_blocked.or(out.banned_link);
        if let Some(ban_pt) = ban {
            avoid_zones.push(ban_pt);
            if avoid_zones.len() > 8 {
                avoid_zones.remove(0);
            }
        }
        if ban.is_some() || out.replan {
            if let (Some(st), Some(gt)) = (nav.locate_player(pos), nav.locate(stop)) {
                let s = nav.search_avoiding_portal_ex(
                    st,
                    pos,
                    &avoid_zones,
                    2.6,
                    250.0,
                    None,
                    None,
                    None,
                    Some((gt, stop)),
                );
                if let Some((_, end_tri)) = nav.cost(&s, gt, stop) {
                    let raw = nav.path_raw(&s, end_tri, stop);
                    let opt = nav
                        .optimize_path_avoiding(&raw, geom.as_ref(), None, &avoid_zones, 2.6)
                        .0;
                    if opt.pts.len() >= 2 {
                        route_pts = opt.pts;
                        route_jumps = opt.jumps;
                        eng.reset_leg();
                    }
                }
            }
        }

        let target_yaw = out.look_dir[0].atan2(out.look_dir[2]);
        let mut dyaw = target_yaw - yaw;
        while dyaw > std::f32::consts::PI {
            dyaw -= std::f32::consts::TAU;
        }
        while dyaw < -std::f32::consts::PI {
            dyaw += std::f32::consts::TAU;
        }
        let target_pitch = out.look_dir[1].clamp(-0.99, 0.99).asin();
        let dpitch = target_pitch - pitch;
        let cs = cam.step(dyaw, dpitch, SIM_DT, now_ms, 1080.0, out.critical_camera);
        let yaw_vel = cs.dyaw_rad / SIM_DT;
        let cam_accel = (yaw_vel - prev_yaw_vel).abs() / SIM_DT;
        prev_yaw_vel = yaw_vel;
        yaw += cs.dyaw_rad;
        pitch = (pitch + cs.dpitch_rad).clamp(-1.35, 1.35);

        let camera_owner = if out.critical_camera {
            "CriticalParkour"
        } else {
            "Navigation"
        };
        frames.push(DecisionFrame {
            idx: tick as u32,
            t_ms: now_ms as u32,
            ts_ms: start_frame.ts_ms.saturating_add(now_ms),
            world_version: start_frame.world_version,
            route_version: start_frame.route_version,
            player: pos,
            vel,
            eye: [pos[0], pos[1] + 1.5, pos[2]],
            yaw,
            pitch,
            speed: vel[0].hypot(vel[2]),
            grounded,
            keys: out.keys,
            action: out.action.to_owned(),
            phase: start_frame.phase.clone(),
            tile_id: start_frame.tile_id.clone(),
            maneuver_phase: out.maneuver_phase.to_owned(),
            candidates: out.candidates.clone(),
            camera_owner: camera_owner.to_owned(),
            camera_reason: out.action.to_owned(),
            cam_vel: yaw_vel,
            cam_accel,
            active_barrier: barriers.first().copied(),
            arc_probes: out.arc_probes.clone(),
            dynamic_obstacles: dyn_obs.to_vec(),
            stuck: out.deadend_attempts > 0 || out.backtracking,
            backtracking: out.backtracking,
            close_block: out.close_block,
            ceil_ok: out.ceil_ok,
            arc_ok: out.arc_ok,
            bj_clear: out.bj_clear,
            roll_clear: out.roll_clear,
            stop_dist: (stop[0] - pos[0]).hypot(stop[2] - pos[2]),
            goal_angle_deg: out.goal_angle_deg,
            leg_idx: out.leg_idx,
            bj_reject: out.bj_reject.to_owned(),
            ..Default::default()
        });

        if out.arrived {
            reached = true;
            break;
        }

        let mut body = SimBody { pos, vel, roll_timer, yaw, grounded };
        pos = step_physics(&mut body, &out, &phys, &nav, geom.as_ref(), SIM_DT);
        vel = body.vel;
        roll_timer = body.roll_timer;
    }

    let duration_s = frames.last().map_or(0.0, |f| f.t_ms as f32 / 1000.0);
    Ok(CounterfactualRollout {
        start_frame_idx,
        start_t_ms: start_frame.t_ms,
        frames,
        reached,
        duration_s,
    })
}

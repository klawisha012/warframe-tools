//! Ground (`LocomotionMedium::Ground`) planner with corridor stability gates (ADR-0016).
//!
//! Prioritizes clean, predictable ground locomotion:
//! - Precision `[X]` approach within `18 m` (zero overshooting).
//! - `BulletJump` stability gate: 2-tick grounded confirmation, `>= 0.45 m` clearance, `>= 6.5 m`
//!   clear forward arc (unless climbing / vaulting a railing or PopUpBarrier), and `< 45°` turn.
//! - Smooth `GroundRoll` / `Slide` / `Sprint` through narrow doorways and sharp corners.

use wf_spatial::d3;

use crate::abilities::find_wormhole_target;
use crate::physics::{norm2, TasPhysics};
use crate::planners::PlanContext;
use crate::state::{MoveMode, MovementProfile, TasAction};

pub fn generate(ctx: &PlanContext<'_>, out: &mut Vec<TasAction>) {
    let st = ctx.st;

    // Flight-capable frame entry from ground (Titania [4], Wukong [2]).
    if ctx.profile == MovementProfile::TitaniaFlight
        && ctx.cfg.allow_titania
        && !ctx.near_interact
        && st.frame_energy >= ctx.ab.titania_energy_min
    {
        out.push(TasAction::AbilityCast(4));
    }
    if ctx.profile == MovementProfile::WukongCloud
        && ctx.cfg.allow_wukong
        && !ctx.near_interact
        && st.frame_energy >= ctx.ab.cloud_energy_cost
    {
        out.push(TasAction::AbilityCast(2));
    }

    // Precision approach when nearing a downed CaptureTarget / console (`<= 10.5 m`).
    // Never fire high-speed impulses (BulletJump, GroundRoll, Slide) right next to `[X]` — they overshoot
    // when InteractGate releases movement keys and cause multi-second ping-pong loops.
    let close_interact = ctx.dist_interact.is_some_and(|d| d <= 10.5) && ctx.interact_same_floor;
    if (ctx.approach_interact || close_interact) && ctx.interact_same_floor {
        let mut ap_dir = ctx.dir_xz;
        let mut ap_yaw = ctx.yaw;
        let mut railing_between = false;
        let mut high_ledge = false;
        if let Some(stop) = ctx.cfg.interact_stop {
            let dy_stop = stop[1] - st.pos[1];
            high_ledge = dy_stop > 1.8 && ctx.dist_interact.is_some_and(|d| d <= 8.0);
            if ctx.dist_interact.is_some_and(|d| d <= 8.0) {
                let knee = [st.pos[0], st.pos[1] + 0.45, st.pos[2]];
                let stop_knee = [stop[0], stop[1] + 0.45, stop[2]];
                let eye = [st.pos[0], st.pos[1] + 1.15, st.pos[2]];
                let stop_eye = [stop[0], stop[1] + 1.15, stop[2]];
                if ctx.world.geom.map_or(true, |g| g.raycast(eye, stop_eye).is_none()) {
                    ap_dir = norm2([stop[0] - st.pos[0], stop[2] - st.pos[2]]);
                    ap_yaw = ap_dir[0].atan2(ap_dir[1]);
                    // Downed CaptureTarget torso sits ~0.6-0.8 m above floor; only hop an actual
                    // railing/curb/PopUpBarrier when slowed down (< 6 m/s) and > 1.8 m away so
                    // arriving hot at 18+ m/s never launches a DoubleJump 12 m over the target's head.
                    let popup_between = ctx.world.dynamics.iter().any(|d| {
                        d.kind == wf_spatial::physx::DynamicObstacleKind::PopUpBarrier
                            && crate::air_field::seg_aabb_hit(
                                knee,
                                stop_knee,
                                [d.lo[0] - 0.25, d.lo[1] - 0.20, d.lo[2] - 0.25],
                                [d.hi[0] + 0.25, d.hi[1] + 0.20, d.hi[2] + 0.25],
                            )
                            .is_some()
                    });
                    railing_between = st.speed_xz() < 6.0
                        && ctx.dist_interact.is_some_and(|d| d > 1.8)
                        && (ctx
                            .world
                            .geom
                            .is_some_and(|g| g.raycast(knee, stop_knee).is_some())
                            || popup_between
                            || dy_stop > 0.95);
                }
            }
        }
        if railing_between {
            out.push(TasAction::DoubleJump { dir: ap_dir });
        }
        if high_ledge {
            // Steep near-vertical climb BJ (`72 deg`) reaches raised balconies without a 20 m overshoot.
            out.push(TasAction::BulletJump { yaw: ap_yaw, pitch: 1.25 });
        }
        // Arriving hot (`> 5.5 m/s`) within braking distance of `[X]`: offer active counter-steer
        // braking so momentum bleeds off before entering InteractGate instead of coasting 10 m past.
        let spd_xz = st.speed_xz();
        if spd_xz > 5.5 && ctx.dist_interact.is_some_and(|d| d <= 10.0) {
            let brake_dir = [-st.vel[0] / spd_xz, -st.vel[2] / spd_xz];
            out.push(TasAction::Sprint { dir: brake_dir });
        }
        out.push(TasAction::Sprint { dir: ap_dir });
        if ctx.is_root {
            for &dy in &[-0.65f32, 0.65, -1.35, 1.35] {
                let y2 = ap_yaw + dy;
                out.push(TasAction::Sprint { dir: [y2.sin(), y2.cos()] });
            }
        }
        return;
    }

    // Only fire steep high-arc BulletJumps when the *local* corridor climbs (`desc[1] > 0.24`)
    // or a raised goal is right ahead (`dy > 1.8 m` within `<= 14 m`); never launch 45 deg into a
    // doorway header on a flat hallway just because a distant `local_goal` 50 m away sits higher.
    let need_high_arc = ctx.desc[1] > 0.24
        || ((ctx.lg[1] - st.pos[1]) > 1.8 && d3(st.pos, ctx.lg) <= 14.0)
        || (ctx.air_field.is_jump_segment(st.pos) && (ctx.lg[1] - st.pos[1]) > 1.0);
    // Measure overhead ceiling clearance up to 6.5 m across ALL MPC depths so
    // `Sprint(D0) -> BulletJump(D1)` cannot cheat past low balcony overhangs and procrastinate.
    let ceil_h = ctx.world.geom.map_or(6.5, |g| {
        let probe = |x: f32, z: f32| {
            let y0 = st.pos[1] + 0.5;
            let y1 = st.pos[1] + 6.5;
            g.raycast([x, y0, z], [x, y1, z])
                .map_or(6.5, |t| 0.5 + 6.0 * t)
        };
        let c0 = probe(st.pos[0], st.pos[2]);
        if ctx.is_root {
            let c1 = probe(st.pos[0] + ctx.dir_xz[0] * 1.1, st.pos[2] + ctx.dir_xz[1] * 1.1);
            if need_high_arc {
                // Steep climb BulletJumps travel 2-3 m horizontally while rising; also probe 2.4 m
                // ahead so we never launch straight into an overhanging balcony lip and fall back.
                let c2 = probe(st.pos[0] + ctx.dir_xz[0] * 2.4, st.pos[2] + ctx.dir_xz[1] * 2.4);
                c0.min(c1).min(c2)
            } else {
                c0.min(c1)
            }
        } else {
            c0
        }
    });
    let has_climb_headroom = ctx.local_clr >= 0.22 && ceil_h >= 2.8;
    let max_climb_pitch = if ceil_h >= 6.4 {
        1.48f32
    } else {
        let usable_h = (ceil_h - 1.35).max(0.4);
        let vy_max = (2.0 * 19.6 * usable_h).sqrt();
        ((vy_max - 5.2) / 9.0).clamp(0.0, 1.0).asin().clamp(0.24, 1.48)
    };
    let g_spd = st.speed_xz();

    // Detect ankle/waist-high Void curbs, railings, or PopUpBarriers that need a vault BulletJump.
    let (low_railing, near_dynamic) = if ctx.is_root {
        let ankle = [st.pos[0], st.pos[1] + 0.28, st.pos[2]];
        let knee = [st.pos[0], st.pos[1] + 0.45, st.pos[2]];
        let chest = [st.pos[0], st.pos[1] + 1.35, st.pos[2]];
        let lr = st.speed_3d() < 4.5
            && ctx.world.geom.is_some_and(|g| {
                let k_end = [knee[0] + ctx.dir_xz[0] * 1.6, knee[1], knee[2] + ctx.dir_xz[1] * 1.6];
                let a_end = [ankle[0] + ctx.dir_xz[0] * 1.4, ankle[1], ankle[2] + ctx.dir_xz[1] * 1.4];
                let c_end = [chest[0] + ctx.dir_xz[0] * 2.2, chest[1], chest[2] + ctx.dir_xz[1] * 2.2];
                let low_hit = g.raycast(knee, k_end).is_some()
                    || (st.speed_3d() < 1.5 && g.raycast(ankle, a_end).is_some());
                low_hit && g.raycast(chest, c_end).is_none()
            });
        let nd = ctx.world.dynamics.iter().any(|d| {
            if d.kind != wf_spatial::physx::DynamicObstacleKind::PopUpBarrier {
                return false;
            }
            let cx = st.pos[0].clamp(d.lo[0], d.hi[0]);
            let cy = st.pos[1].clamp(d.lo[1], d.hi[1]);
            let cz = st.pos[2].clamp(d.lo[2], d.hi[2]);
            d3(st.pos, [cx, cy, cz]) < 5.5
        });
        (lr, nd)
    } else {
        (false, false)
    };

    // Allow immediate BulletJump chaining on touchdown (including sharp 90-180 deg direction
    // changes: real Warframe BulletJump completely overwrites horizontal momentum!).
    let confirmed_ground = !ctx.is_root || st.grounded;
    // Suppress flat ballistic BulletJump ONLY when flying 11 m straight along the corridor slope
    // genuinely overshoots a sharp corner (`+0.22 s` cost regression); gentle hallway bends stay
    // BJ-steerable mid-air via AirRoll/DoubleJump.
    let bj_slope = ctx.desc[1].clamp(-0.18, 0.24);
    let ballistic_overshoot = !need_high_arc
        && !low_railing
        && !near_dynamic
        && d3(st.pos, ctx.lg) >= 12.0
        && {
            let p_mid = [
                st.pos[0] + ctx.dir_xz[0] * 6.0,
                st.pos[1] + bj_slope * 6.0,
                st.pos[2] + ctx.dir_xz[1] * 6.0,
            ];
            let p_far = [
                st.pos[0] + ctx.dir_xz[0] * 11.0,
                st.pos[1] + bj_slope * 11.0,
                st.pos[2] + ctx.dir_xz[1] * 11.0,
            ];
            ctx.air_field.cost_to_go(p_far) > ctx.air_field.cost_to_go(p_mid) + 0.22
        };
    // When stepping back out from under a nearby raised/lowered balcony (`<= 18 m`), never fire
    // a 30 m flat BulletJump 180 deg backwards down the hallway; step/roll cleanly out instead.
    let under_balcony_backout = ctx.is_root
        && !need_high_arc
        && d3(st.pos, ctx.lg) <= 18.0
        && (ctx.lg[1] - st.pos[1]).abs() > 2.5
        && (ctx.dir_xz[0] * ctx.goal_dir_xz[0] + ctx.dir_xz[1] * ctx.goal_dir_xz[1]) < -0.50;
    // Evaluate `door_ahead_bj` across all MPC depths so `Sprint(D0) -> BulletJump(D1)` cannot
    // procrastinate in front of a closing/opening DoorLeaf.
    let door_ahead_bj = !need_high_arc && {
        let ray_a = [st.pos[0], st.pos[1] + 0.90, st.pos[2]];
        let ray_b = [st.pos[0] + ctx.dir_xz[0] * 2.8, st.pos[1] + 0.90, st.pos[2] + ctx.dir_xz[1] * 2.8];
        ctx.world.dynamics.iter().any(|d| {
            if d.kind != wf_spatial::physx::DynamicObstacleKind::DoorLeaf
                || (d.hi[1] - d.lo[1]) < 1.2
            {
                return false;
            }
            let lo = [d.lo[0] - 0.15, d.lo[1] - 0.15, d.lo[2] - 0.15];
            let hi = [d.hi[0] + 0.15, d.hi[1] + 0.15, d.hi[2] + 0.15];
            crate::air_field::seg_aabb_hit(ray_a, ray_b, lo, hi).is_some()
        })
    };
    // Enforce `bj_forward_clear` across ALL MPC depths along the actual corridor slope OR the
    // 12.5 m capsule-verified LOS chord (`far_desc`), so a single grid-hugging ray grazing a
    // doorway jamb never kills all 6 BulletJump candidates (including clear `far_yaw` & ±14 deg fan).
    let far_desc_opt = (ctx.is_root && !need_high_arc)
        .then(|| ctx.air_field.descent_dir_los_range(st.pos, ctx.world.geom, 12.5));
    let bj_forward_clear = if need_high_arc || low_railing || near_dynamic {
        true
    } else {
        let sweep_y = if bj_slope.abs() > 0.06 { bj_slope } else { 0.08 };
        let fwd3 = [ctx.dir_xz[0], sweep_y, ctx.dir_xz[1]];
        let max_d = (ctx.cfg.bj_min_clear + 1.5).max(8.0);
        let dir_clear = TasPhysics::bj_clear_dist(st.pos, fwd3, max_d, ctx.r_eff, ctx.world)
            >= ctx.cfg.bj_min_clear;
        dir_clear
            || far_desc_opt.is_some_and(|fd| {
                let fxz = norm2([fd[0], fd[2]]);
                let f_slope = fd[1].clamp(-0.18, 0.24);
                let fy = if f_slope.abs() > 0.06 { f_slope } else { 0.08 };
                TasPhysics::bj_clear_dist(st.pos, [fxz[0], fy, fxz[1]], max_d, ctx.r_eff, ctx.world)
                    >= ctx.cfg.bj_min_clear
            })
            || (ctx.is_root
                && ctx.local_clr >= 0.42
                && [-0.24f32, 0.24].iter().any(|&dy| {
                    let y2 = ctx.yaw + dy;
                    TasPhysics::bj_clear_dist(
                        st.pos,
                        [y2.sin(), sweep_y, y2.cos()],
                        max_d,
                        ctx.r_eff,
                        ctx.world,
                    ) >= ctx.cfg.bj_min_clear
                }))
    };
    // Suppress flat ballistic BulletJump (`~20–25 m` carry) when approaching a same-floor `[X]`
    // interact stop (`<= 22 m`) OR actively fighting a nearby CaptureTarget (`near_combat`) so
    // Warframe kills and interacts in ~1 s instead of rocketing 11 m past the target twice.
    let interact_bj_suppress = ctx.interact_same_floor
        && !need_high_arc
        && ctx.dist_interact.is_some_and(|d| d <= 14.5);
    let combat_bj_suppress = ctx.near_combat && !need_high_arc;
    // In live Warframe, a flat BulletJump rises +3.0..+4.5 m over 6..13 m and smashes straight
    // into 2.4 m Orokin doorway lintels/arches if launched from a tall hall; suppress flat BJ
    // when a vertical lintel face (`|n.y| < 0.50`) sits at `y + 2.55 m` within 12.5 m ahead
    // WITH open doorway space underneath at chest height (`y + 1.15 m`).
    let lintel_ahead_bj = !need_high_arc
        && !low_railing
        && !near_dynamic
        && ceil_h >= 3.2
        && ctx.world.geom.is_some_and(|g| {
            let ha = [st.pos[0], st.pos[1] + 2.55, st.pos[2]];
            let hb = [
                st.pos[0] + ctx.dir_xz[0] * 12.5,
                st.pos[1] + 2.55,
                st.pos[2] + ctx.dir_xz[1] * 12.5,
            ];
            let Some((t_hi, n)) = g.raycast_normal(ha, hb) else {
                return false;
            };
            let d_hi = t_hi * 12.5;
            if d_hi < 1.5 || n[1].abs() >= 0.50 {
                return false;
            }
            let ca = [st.pos[0], st.pos[1] + 1.15, st.pos[2]];
            let cb = [
                st.pos[0] + ctx.dir_xz[0] * (d_hi + 0.6),
                st.pos[1] + 1.15,
                st.pos[2] + ctx.dir_xz[1] * (d_hi + 0.6),
            ];
            g.raycast(ca, cb).is_none()
        });
    let allow_bj = confirmed_ground
        && (!ctx.is_root || st.action_lock_s <= 0.14)
        && !door_ahead_bj
        && !lintel_ahead_bj
        && !under_balcony_backout
        && !ballistic_overshoot
        && !interact_bj_suppress
        && !combat_bj_suppress
        && ((need_high_arc && has_climb_headroom)
            || low_railing
            || near_dynamic
            || (ctx.local_clr >= ctx.cfg.bj_min_clr && bj_forward_clear));

    if allow_bj {
        if need_high_arc && has_climb_headroom {
            let lg_dy = ctx.lg[1] - st.pos[1];
            let desc_xz = ctx.desc[0].hypot(ctx.desc[2]);
            let (target_dy, target_dxz) = if lg_dy > 0.5 {
                let lg_dxz = wf_spatial::dxz(st.pos, ctx.lg);
                let dxz = if ctx.desc[1] > 0.24 {
                    // Use the steeper of local corridor tangent and direct-to-goal run so a far
                    // upper-deck `local_goal` does not flatten the shaft climb pitch.
                    lg_dxz.min(lg_dy * (desc_xz / ctx.desc[1]))
                } else {
                    lg_dxz
                };
                (lg_dy, dxz)
            } else {
                // Local climb over a partition toward a same-level goal: project 4 m along `ctx.desc`.
                let lookahead = 4.0;
                ((ctx.desc[1] * lookahead).max(0.5), (desc_xz * lookahead).max(1.0))
            };
            let opt_pitch = ctx
                .reachability
                .best_pitch_for(target_dy, target_dxz, 1.2)
                .or_else(|| ctx.reachability.best_pitch_for(target_dy, target_dxz, 0.45))
                .unwrap_or_else(|| ctx.pitch.clamp(0.24, max_climb_pitch))
                .clamp(0.24, max_climb_pitch);
            out.push(TasAction::BulletJump {
                yaw: ctx.yaw,
                pitch: opt_pitch,
            });
            out.push(TasAction::BulletJump {
                yaw: ctx.yaw,
                pitch: (opt_pitch + 0.15).min(max_climb_pitch),
            });
        } else {
            // Keep flat/ramp corridor BulletJumps low (`0.0..0.14 rad`) so flat rooms stay below
            // 2.4 m doorway lintels while gentle uphill ramps/stairs ride cleanly over steps.
            let base_p = ctx.pitch.clamp(0.0, 0.14);
            out.push(TasAction::BulletJump {
                yaw: ctx.yaw,
                pitch: base_p,
            });
            out.push(TasAction::BulletJump {
                yaw: ctx.yaw,
                pitch: (base_p + 0.02).min(0.16),
            });
        }
        if ctx.is_root {
            out.push(TasAction::BulletJump { yaw: ctx.yaw, pitch: 0.0 });
            if let Some(far_desc) = far_desc_opt {
                // Aim down long straight rooms/doorways using a 12.5 m capsule-verified LOS chord
                // instead of hugging 6 m A* grid kinks.
                let far_xz = norm2([far_desc[0], far_desc[2]]);
                if (ctx.dir_xz[0] * far_xz[0] + ctx.dir_xz[1] * far_xz[1]) < 0.997 {
                    let far_yaw = far_xz[0].atan2(far_xz[1]);
                    out.push(TasAction::BulletJump { yaw: far_yaw, pitch: 0.0 });
                }
            }
            if !need_high_arc && ctx.local_clr >= 0.42 {
                // Slight ±14 deg flat BJ fan steers cleanly around mid-corridor pillars & door jambs.
                out.push(TasAction::BulletJump { yaw: ctx.yaw + 0.24, pitch: 0.0 });
                out.push(TasAction::BulletJump { yaw: ctx.yaw - 0.24, pitch: 0.0 });
            }
            if !need_high_arc && (ctx.lg[1] - st.pos[1]).abs() <= 2.2 {
                let goal_yaw = ctx.goal_dir_xz[0].atan2(ctx.goal_dir_xz[1]);
                if (ctx.dir_xz[0] * ctx.goal_dir_xz[0] + ctx.dir_xz[1] * ctx.goal_dir_xz[1]) < 0.985 {
                    out.push(TasAction::BulletJump { yaw: goal_yaw, pitch: 0.02 });
                }
            }
            if (need_high_arc && has_climb_headroom) || near_dynamic {
                out.push(TasAction::BulletJump { yaw: ctx.yaw, pitch: 0.48 });
            }
            if near_dynamic {
                out.push(TasAction::BulletJump { yaw: ctx.yaw, pitch: 0.68 });
            }
            if low_railing || near_dynamic {
                // Low curbs/railings & PopUpBarriers (`~1.0-1.1 m`) in standard 2.8 m corridors
                // vault cleanly at 0.24..0.38 rad (+2.5..3.5 m apex) without slamming ceilings.
                out.push(TasAction::BulletJump { yaw: ctx.yaw, pitch: 0.24 });
                out.push(TasAction::BulletJump { yaw: ctx.yaw, pitch: 0.38 });
            }
            if need_high_arc && has_climb_headroom {
                out.push(TasAction::BulletJump { yaw: ctx.yaw, pitch: 0.78 });
                let steep_climb = ctx.desc[1] > 0.55
                    || ((ctx.lg[1] - st.pos[1]) > 2.2 && d3(st.pos, ctx.lg) <= 14.0);
                if steep_climb {
                    out.push(TasAction::BulletJump { yaw: ctx.yaw, pitch: 1.05 });
                    out.push(TasAction::BulletJump { yaw: ctx.yaw, pitch: 1.26 });
                    out.push(TasAction::BulletJump { yaw: ctx.yaw + 0.65, pitch: 0.96 });
                    out.push(TasAction::BulletJump { yaw: ctx.yaw - 0.65, pitch: 0.96 });
                }
            }
        }
    }

    let near_interact_brake = ctx.interact_same_floor && ctx.dist_interact.is_some_and(|d| d <= 8.5);
    if ctx.is_root {
        // Gate GroundRoll on `local_clr >= 0.48` so short rooms & sharp corners roll at 14-22 m/s
        // without rolling directly into a 0.38 m doorframe jamb and pinning against the wall.
        let allow_combat_close_roll = ctx.near_combat
            && ctx.cfg.combat_stop.is_some_and(|c| d3(st.pos, c) > 11.0);
        if (!ctx.skip_roll_for_op || (!allow_bj && !ctx.can_enter_op_now))
            && !(ctx.can_enter_op_now && allow_bj)
            && !near_interact_brake
            && (!ctx.near_combat || allow_combat_close_roll)
            && ctx.local_clr >= 0.48
        {
            out.push(TasAction::GroundRoll { dir: ctx.dir_xz });
        }
        // Only offer Slide once moving (`>= 2.8 m/s`) so pressing Ctrl boosts slow walk/sprint
        // into 11-16 m/s Slide without triggering crouch-walk from a standstill.
        if !near_interact_brake && !ctx.near_combat && g_spd >= 2.8 {
            out.push(TasAction::Slide { dir: ctx.dir_xz });
        }
        // When fighting an alive CaptureTarget at point-blank (`< 3.2 m`) with ranged weapons
        // (e.g. AoE Kuva Ogris), backstep gently instead of walking to 0.7 m self-stagger/parallax.
        let point_blank_combat = ctx.near_combat
            && ctx.cfg.interact_stop.is_none()
            && ctx.cfg.combat_stop.is_some_and(|c| d3(st.pos, c) < 3.2);
        if point_blank_combat {
            let back = [-ctx.dir_xz[0], -ctx.dir_xz[1]];
            out.push(TasAction::Sprint { dir: back });
            for &dy in &[-0.85f32, 0.85] {
                let y2 = ctx.yaw + std::f32::consts::PI + dy;
                out.push(TasAction::Sprint { dir: [y2.sin(), y2.cos()] });
            }
        } else {
            out.push(TasAction::Sprint { dir: ctx.dir_xz });
            for &dy in &[-0.75f32, 0.75, -1.45, 1.45, std::f32::consts::PI] {
                let y2 = ctx.yaw + dy;
                out.push(TasAction::Sprint { dir: [y2.sin(), y2.cos()] });
            }
        }
    } else {
        if !ctx.skip_roll_for_op && !near_interact_brake && ctx.local_clr >= 0.48 {
            out.push(TasAction::GroundRoll { dir: ctx.dir_xz });
        }
        if st.mode == MoveMode::SpeedSprint {
            out.push(TasAction::Slide { dir: ctx.goal_dir_xz });
            if !near_interact_brake && ctx.local_clr >= 0.48 {
                out.push(TasAction::GroundRoll { dir: ctx.goal_dir_xz });
            }
            out.push(TasAction::Sprint { dir: ctx.goal_dir_xz });
            let goal_yaw = ctx.goal_dir_xz[0].atan2(ctx.goal_dir_xz[1]);
            out.push(TasAction::BulletJump { yaw: goal_yaw, pitch: 0.24 });
        }
        out.push(TasAction::Sprint { dir: ctx.dir_xz });
    }

    // Speed-frame ability triggers (VoltSpeed [2], GaussRush [1], NovaPortal [3]).
    let mut has_wormhole = false;
    if !ctx.near_interact {
        match ctx.profile {
            MovementProfile::VoltSpeed
                if ctx.is_root
                    && ctx.cfg.allow_volt
                    && st.buff_remaining_s <= 0.5
                    && st.frame_energy >= ctx.ab.speed_energy_cost =>
            {
                let clear = TasPhysics::sling_clear_dist(
                    st.pos,
                    [ctx.dir_xz[0], 0.05, ctx.dir_xz[1]],
                    14.0,
                    ctx.r_eff,
                    true,
                    ctx.world,
                );
                if clear >= 10.0 {
                    out.push(TasAction::AbilityCast(2));
                }
            }
            MovementProfile::GaussRush
                if ctx.cfg.allow_gauss
                    && st.mode != MoveMode::SpeedSprint
                    && st.frame_energy >= ctx.ab.gauss_energy_cost
                    && ctx.goal_dir[1].abs() < 0.25 =>
            {
                let clear = TasPhysics::sling_clear_dist(
                    st.pos,
                    [ctx.goal_dir_xz[0], 0.05, ctx.goal_dir_xz[1]],
                    16.0,
                    ctx.r_eff,
                    true,
                    ctx.world,
                );
                if clear >= 12.0 {
                    out.push(TasAction::AbilityCast(1));
                }
            }
            MovementProfile::NovaPortal if ctx.cfg.allow_nova && st.frame_energy >= ctx.ab.wormhole_energy_cost => {
                if let Some(target) = find_wormhole_target(st.pos, st.frame_energy, ctx.air_field, ctx.world, ctx.r_eff, ctx.ab) {
                    out.push(TasAction::WormholeCast { target });
                    has_wormhole = true;
                }
            }
            _ => {}
        }
    }

    if ctx.can_enter_op_now && (ctx.profile != MovementProfile::NovaPortal || !has_wormhole) {
        out.push(TasAction::TransferenceToggle);
    }
}

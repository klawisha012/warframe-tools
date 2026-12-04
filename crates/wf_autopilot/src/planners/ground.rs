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

    // Precision approach when nearing a downed CaptureTarget / console (`<= 7.5 m`).
    // Never fire high-speed impulses (BulletJump, GroundRoll, Slide) right next to `[X]` — they overshoot
    // when InteractGate releases movement keys and cause multi-second ping-pong loops.
    let close_interact = ctx.dist_interact.is_some_and(|d| d <= 7.5) && ctx.interact_same_floor;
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
                    // railing/curb when still > 1.8 m away so we never leap over the target itself.
                    railing_between = ctx.dist_interact.is_some_and(|d| d > 1.8)
                        && (ctx
                            .world
                            .geom
                            .is_some_and(|g| g.raycast(knee, stop_knee).is_some())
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
        if spd_xz > 5.5 && ctx.dist_interact.is_some_and(|d| d <= 6.5) {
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
    // Measure overhead ceiling clearance up to 6.5 m (at feet and 1.0 m forward) so we never
    // launch a steep 75–85 deg BulletJump straight into a 2.6 m balcony overhang.
    let ceil_h = if !ctx.is_root {
        6.5f32
    } else {
        ctx.world.geom.map_or(6.5, |g| {
            let probe = |x: f32, z: f32| {
                let y0 = st.pos[1] + 0.5;
                let y1 = st.pos[1] + 6.5;
                g.raycast([x, y0, z], [x, y1, z])
                    .map_or(6.5, |t| 0.5 + 6.0 * t)
            };
            probe(st.pos[0], st.pos[2])
                .min(probe(st.pos[0] + ctx.dir_xz[0] * 1.0, st.pos[2] + ctx.dir_xz[1] * 1.0))
        })
    };
    let has_climb_headroom = !ctx.is_root || (ctx.local_clr >= 0.22 && ceil_h >= 2.8);
    let max_climb_pitch = if ceil_h >= 6.4 {
        1.48f32
    } else {
        let usable_h = (ceil_h - 1.35).max(0.4);
        let vy_max = (2.0 * 19.6 * usable_h).sqrt();
        ((vy_max - 5.2) / 9.0).clamp(0.0, 1.0).asin().clamp(0.24, 1.48)
    };
    let g_spd = st.speed_xz();
    let g_align = if g_spd > 1.0 {
        (st.vel[0] * ctx.dir_xz[0] + st.vel[2] * ctx.dir_xz[1]) / g_spd
    } else {
        1.0
    };

    // Detect waist-high railings / PopUpBarriers that legitimately need a vault BulletJump.
    let (low_railing, near_dynamic) = if ctx.is_root {
        let knee = [st.pos[0], st.pos[1] + 0.45, st.pos[2]];
        let chest = [st.pos[0], st.pos[1] + 1.35, st.pos[2]];
        let lr = st.speed_3d() < 4.5
            && ctx.world.geom.is_some_and(|g| {
                let k_end = [knee[0] + ctx.dir_xz[0] * 1.6, knee[1], knee[2] + ctx.dir_xz[1] * 1.6];
                let c_end = [chest[0] + ctx.dir_xz[0] * 2.2, chest[1], chest[2] + ctx.dir_xz[1] * 2.2];
                g.raycast(knee, k_end).is_some() && g.raycast(chest, c_end).is_none()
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

    // Allow immediate BulletJump chaining on touchdown (no artificial 50 ms dead Sprint tick
    // on every landing) while keeping clearance, doorway, and overshoot stability gates active.
    let confirmed_ground = !ctx.is_root || st.grounded;
    let sharp_turn = g_spd > 11.0 && g_align < 0.35;
    // Suppress flat ballistic BulletJump (`~14-20 m` straight carry) ONLY when flying 14 m straight
    // ahead would actually overshoot a turn (`cost_to_go(14 m) > cost_to_go(7 m) + 0.05`). Applied
    // across all MPC depths so `Sprint(D0) -> BulletJump(D1)` cannot cheat past `GroundRoll`/`Slide`.
    let ballistic_overshoot = !need_high_arc
        && !low_railing
        && !near_dynamic
        && d3(st.pos, ctx.lg) >= 14.0
        && {
            let p_mid = [st.pos[0] + ctx.dir_xz[0] * 7.0, st.pos[1], st.pos[2] + ctx.dir_xz[1] * 7.0];
            let p_far = [st.pos[0] + ctx.dir_xz[0] * 14.0, st.pos[1], st.pos[2] + ctx.dir_xz[1] * 14.0];
            ctx.air_field.cost_to_go(p_far) > ctx.air_field.cost_to_go(p_mid) + 0.05
        };
    // When stepping back out from under a nearby raised/lowered balcony (`<= 18 m`), never fire
    // a 30 m flat BulletJump 180 deg backwards down the hallway; step/roll cleanly out instead.
    let under_balcony_backout = ctx.is_root
        && !need_high_arc
        && d3(st.pos, ctx.lg) <= 18.0
        && (ctx.lg[1] - st.pos[1]).abs() > 2.5
        && (ctx.dir_xz[0] * ctx.goal_dir_xz[0] + ctx.dir_xz[1] * ctx.goal_dir_xz[1]) < -0.50;
    let door_ahead_bj = ctx.is_root && !need_high_arc && {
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
    // Enforce `bj_forward_clear` across ALL MPC depths (same as `ballistic_overshoot`) so
    // `Sprint(D0) -> BulletJump(D1)` cannot cheat past `GroundRoll(D0)`/`Slide(D0)` and procrastinate
    // in slow `Sprint` when a wall or corner sits < `bj_min_clear` ahead.
    let bj_forward_clear = if need_high_arc || low_railing || near_dynamic {
        true
    } else {
        let fwd3 = [ctx.dir_xz[0], 0.08, ctx.dir_xz[1]];
        TasPhysics::bj_clear_dist(st.pos, fwd3, (ctx.cfg.bj_min_clear + 1.5).max(8.0), ctx.r_eff, ctx.world)
            >= ctx.cfg.bj_min_clear
    };
    // Suppress flat ballistic BulletJump (`~20–25 m` carry) when approaching a same-floor `[X]`
    // interact stop (`<= 22 m`) so we don't rocket 10 m past a downed CaptureTarget or console.
    let interact_bj_suppress = ctx.interact_same_floor
        && !need_high_arc
        && ctx.dist_interact.is_some_and(|d| d <= 22.0);
    let allow_bj = confirmed_ground
        && !door_ahead_bj
        && !under_balcony_backout
        && !ballistic_overshoot
        && !interact_bj_suppress
        && ((need_high_arc && has_climb_headroom)
            || low_railing
            || near_dynamic
            || (ctx.local_clr >= ctx.cfg.bj_min_clr && !sharp_turn && bj_forward_clear));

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
            let base_p = ctx.pitch.clamp(0.0, 0.04);
            out.push(TasAction::BulletJump {
                yaw: ctx.yaw,
                pitch: base_p,
            });
            out.push(TasAction::BulletJump {
                yaw: ctx.yaw,
                pitch: (base_p + 0.03).min(0.06),
            });
        }
        if ctx.is_root {
            out.push(TasAction::BulletJump { yaw: ctx.yaw, pitch: 0.0 });
            if !need_high_arc && (ctx.lg[1] - st.pos[1]).abs() <= 2.2 {
                let goal_yaw = ctx.goal_dir_xz[0].atan2(ctx.goal_dir_xz[1]);
                if (ctx.dir_xz[0] * ctx.goal_dir_xz[0] + ctx.dir_xz[1] * ctx.goal_dir_xz[1]) < 0.985 {
                    out.push(TasAction::BulletJump { yaw: goal_yaw, pitch: 0.02 });
                }
            }
            if (need_high_arc && has_climb_headroom) || low_railing || near_dynamic {
                out.push(TasAction::BulletJump { yaw: ctx.yaw, pitch: 0.48 });
            }
            if low_railing || near_dynamic {
                out.push(TasAction::BulletJump { yaw: ctx.yaw, pitch: 0.72 });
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

    if ctx.is_root {
        if !ctx.skip_roll_for_op && (g_spd < 1.0 || g_align >= 0.45) {
            out.push(TasAction::GroundRoll { dir: ctx.dir_xz });
        }
        out.push(TasAction::Slide { dir: ctx.dir_xz });
        out.push(TasAction::Sprint { dir: ctx.dir_xz });
        for &dy in &[-0.75f32, 0.75, -1.45, 1.45, std::f32::consts::PI] {
            let y2 = ctx.yaw + dy;
            out.push(TasAction::Sprint { dir: [y2.sin(), y2.cos()] });
        }
    } else {
        if !ctx.skip_roll_for_op {
            out.push(TasAction::GroundRoll { dir: ctx.dir_xz });
        }
        if st.mode == MoveMode::SpeedSprint {
            out.push(TasAction::Slide { dir: ctx.goal_dir_xz });
            out.push(TasAction::GroundRoll { dir: ctx.goal_dir_xz });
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

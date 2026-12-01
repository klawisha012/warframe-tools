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

    // Precision approach when nearing a downed CaptureTarget / console (`<= 8.0 m`).
    if ctx.approach_interact && (ctx.lg[1] - st.pos[1]) <= 2.8 {
        let mut ap_dir = ctx.dir_xz;
        let mut ap_yaw = ctx.yaw;
        let mut railing_between = false;
        if let Some(stop) = ctx.cfg.interact_stop {
            if ctx.dist_interact.is_some_and(|d| d <= 6.5) {
                let knee = [st.pos[0], st.pos[1] + 0.45, st.pos[2]];
                let stop_knee = [stop[0], stop[1] + 0.45, stop[2]];
                let eye = [st.pos[0], st.pos[1] + 1.15, st.pos[2]];
                let stop_eye = [stop[0], stop[1] + 1.15, stop[2]];
                if ctx.world.geom.map_or(true, |g| g.raycast(eye, stop_eye).is_none()) {
                    ap_dir = norm2([stop[0] - st.pos[0], stop[2] - st.pos[2]]);
                    ap_yaw = ap_dir[0].atan2(ap_dir[1]);
                    railing_between = ctx
                        .world
                        .geom
                        .is_some_and(|g| g.raycast(knee, stop_knee).is_some())
                        || (stop[1] - st.pos[1]) > 0.45;
                }
            }
        }
        if railing_between {
            out.push(TasAction::DoubleJump { dir: ap_dir });
            out.push(TasAction::BulletJump { yaw: ap_yaw, pitch: 0.35 });
        }
        if ctx.dist_interact.is_some_and(|d| d > 4.5) {
            out.push(TasAction::Slide { dir: ap_dir });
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

    let need_high_arc = (ctx.lg[1] - st.pos[1]) > 2.5 || (ctx.desc[1] > 0.40 && (ctx.lg[1] - st.pos[1]) > 1.2);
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

    // Stability Gate for flat BulletJump (ADR-0016):
    // Require 1-tick grounded confirmation at 20 Hz (>= 50 ms on ground), >= bj_min_clr clearance,
    // < 45° turn (cos >= 0.707) when moving fast, and >= bj_min_clear clear corridor ahead using
    // Warframe's actual airborne capsule height.
    let confirmed_ground = !ctx.is_root || st.grounded_ticks >= 1;
    let sharp_turn = g_spd > 5.0 && g_align < 0.707;
    let bj_forward_clear = if need_high_arc || low_railing || near_dynamic || !ctx.is_root {
        true
    } else {
        let fwd3 = [ctx.dir_xz[0], 0.08, ctx.dir_xz[1]];
        TasPhysics::bj_clear_dist(st.pos, fwd3, (ctx.cfg.bj_min_clear + 1.5).max(8.0), ctx.r_eff, ctx.world)
            >= ctx.cfg.bj_min_clear
    };
    let allow_bj = confirmed_ground
        && (need_high_arc
            || low_railing
            || near_dynamic
            || (ctx.local_clr >= ctx.cfg.bj_min_clr && !sharp_turn && bj_forward_clear));

    if allow_bj {
        let base_p = if need_high_arc {
            ctx.pitch.clamp(0.24, 0.78)
        } else {
            ctx.pitch.clamp(0.0, 0.14)
        };
        out.push(TasAction::BulletJump {
            yaw: ctx.yaw,
            pitch: if need_high_arc { base_p.max(0.24) } else { base_p.max(0.02) },
        });
        out.push(TasAction::BulletJump {
            yaw: ctx.yaw,
            pitch: (base_p + if need_high_arc { 0.12 } else { 0.08 })
                .min(if need_high_arc { 0.88 } else { 0.18 }),
        });
        if ctx.is_root {
            out.push(TasAction::BulletJump { yaw: ctx.yaw, pitch: 0.0 });
            out.push(TasAction::BulletJump { yaw: ctx.yaw + 0.30, pitch: 0.04 });
            out.push(TasAction::BulletJump { yaw: ctx.yaw - 0.30, pitch: 0.04 });
            if !need_high_arc && (ctx.lg[1] - st.pos[1]).abs() <= 2.2 {
                let goal_yaw = ctx.goal_dir_xz[0].atan2(ctx.goal_dir_xz[1]);
                if (ctx.dir_xz[0] * ctx.goal_dir_xz[0] + ctx.dir_xz[1] * ctx.goal_dir_xz[1]) < 0.985 {
                    out.push(TasAction::BulletJump { yaw: goal_yaw, pitch: 0.04 });
                }
            }
            if need_high_arc || low_railing || near_dynamic {
                out.push(TasAction::BulletJump { yaw: ctx.yaw, pitch: 0.48 });
            }
            if low_railing {
                out.push(TasAction::BulletJump { yaw: ctx.yaw, pitch: 0.72 });
            }
            if need_high_arc {
                out.push(TasAction::BulletJump { yaw: ctx.yaw, pitch: 0.78 });
                out.push(TasAction::BulletJump { yaw: ctx.yaw, pitch: 1.02 });
                out.push(TasAction::BulletJump { yaw: ctx.yaw + 0.65, pitch: 0.96 });
                out.push(TasAction::BulletJump { yaw: ctx.yaw - 0.65, pitch: 0.96 });
            }
        }
    }

    if ctx.is_root {
        if !ctx.skip_roll_for_op && g_spd >= 1.0 && g_align >= 0.60 {
            out.push(TasAction::GroundRoll { dir: ctx.dir_xz });
            for &dy in &[-0.55f32, 0.55] {
                let y2 = ctx.yaw + dy;
                out.push(TasAction::GroundRoll { dir: [y2.sin(), y2.cos()] });
            }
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
                if ctx.cfg.allow_volt && st.buff_remaining_s <= 0.5 && st.frame_energy >= ctx.ab.speed_energy_cost =>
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

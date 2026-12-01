//! Airborne (`LocomotionMedium::Air`) planner with wall-safe roll & landing-cancel stability gates (ADR-0016).

use wf_spatial::d3;

use crate::abilities::find_wormhole_target;
use crate::physics::{norm2, TasPhysics};
use crate::planners::PlanContext;
use crate::state::{MovementProfile, TasAction};

pub fn generate(ctx: &PlanContext<'_>, out: &mut Vec<TasAction>) {
    let st = ctx.st;

    // Flight-capable frame entry from air (Titania [4], Wukong [2]).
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

    // Precision airborne approach when nearing a downed CaptureTarget / console (`<= 18.0 m`).
    if ctx.approach_interact && (ctx.lg[1] - st.pos[1]) <= 2.8 {
        let ap_dir = ctx
            .cfg
            .interact_stop
            .filter(|_| ctx.dist_interact.is_some_and(|d| d <= 6.5))
            .map_or(ctx.dir_xz, |stop| norm2([stop[0] - st.pos[0], stop[2] - st.pos[2]]));
        if st.air_jumps > 0 && st.speed_xz() > 5.0 {
            out.push(TasAction::BrakeDoubleJump);
        }
        if ctx.dist_interact.is_some_and(|d| d <= 8.0) {
            out.push(TasAction::LandingCancel { dir: ap_dir });
        }
        out.push(TasAction::Sprint { dir: ap_dir });
        return;
    }

    let vel_xz_spd = st.speed_xz();
    let vel_align = if vel_xz_spd > 1.0 {
        (st.vel[0] * ctx.dir_xz[0] + st.vel[2] * ctx.dir_xz[1]) / vel_xz_spd
    } else {
        1.0
    };

    // Priority 1: Cancel Warframe's 1.5 s heavy-landing stagger on steep falls (`vy < -5.5 m/s`).
    if st.vel[1] < -5.5 {
        out.push(TasAction::LandingCancel { dir: ctx.dir_xz });
    }

    // Priority 2: Wall-safe AirRoll / GlideRoll (blocked at speed when grazing a wall
    // `local_clr < bj_min_clr` or flying fast perpendicular to a 90° doorway).
    let wall_safe_roll = !ctx.is_root || ctx.local_clr >= ctx.cfg.bj_min_clr || vel_xz_spd < 4.0;
    if st.air_roll_ok
        && !ctx.skip_roll_for_op
        && wall_safe_roll
        && (vel_xz_spd < 10.0 || vel_align >= 0.35)
    {
        out.push(TasAction::AirRoll { yaw: ctx.yaw });
        if vel_xz_spd >= 3.0 && (vel_xz_spd < 8.0 || vel_align >= 0.45) {
            out.push(TasAction::GlideRoll { yaw: ctx.yaw });
        }
        if ctx.is_root {
            out.push(TasAction::AirRoll { yaw: ctx.yaw + 0.42 });
            out.push(TasAction::AirRoll { yaw: ctx.yaw - 0.42 });
            if vel_xz_spd >= 3.0 && (vel_xz_spd < 8.0 || vel_align >= 0.45) {
                out.push(TasAction::GlideRoll { yaw: ctx.yaw + 0.42 });
                out.push(TasAction::GlideRoll { yaw: ctx.yaw - 0.42 });
            }
        }
    }

    // Priority 3: DoubleJump / BrakeDoubleJump on sharp turns or overshoots.
    let descending_door = ctx.desc[1] < -0.22 || (ctx.lg[1] - st.pos[1]) < -2.2;
    if st.air_jumps > 0 && st.vel[1] < 5.5 && !descending_door {
        out.push(TasAction::DoubleJump { dir: ctx.dir_xz });
        if ctx.is_root && vel_xz_spd > 9.5 && (vel_align < 0.50 || d3(st.pos, ctx.lg) < 7.0) {
            out.push(TasAction::BrakeDoubleJump);
        }
    }

    // Priority 4: High-speed aligned AimGlide across wide gaps.
    let allow_glide = vel_xz_spd >= 13.0 && vel_align > 0.65 && ctx.desc[1] >= -0.25;
    if allow_glide {
        out.push(TasAction::AimGlide { dir: ctx.dir_xz });
    }

    // Priority 5: Normal-gravity air fall so Warframe lands cleanly for the next ground burst.
    out.push(TasAction::Sprint { dir: ctx.dir_xz });
    if ctx.is_root {
        if allow_glide {
            for &dy in &[-0.45f32, 0.45] {
                let y2 = ctx.yaw + dy;
                out.push(TasAction::AimGlide { dir: [y2.sin(), y2.cos()] });
            }
        }
        if st.speed_3d() < 3.0 {
            for &dy in &[-0.75f32, 0.75, -1.45, 1.45, std::f32::consts::PI] {
                let y2 = ctx.yaw + dy;
                out.push(TasAction::Sprint { dir: [y2.sin(), y2.cos()] });
            }
        }
    }

    if ctx.cfg.allow_melee_slam && (ctx.desc[1] < -0.35 || (!st.air_roll_ok && vel_xz_spd < 9.0)) {
        out.push(TasAction::MeleeSlam { dir: ctx.dir_xz });
    }
    if !descending_door && st.wall_hop_cd_s <= 0.0 && (ctx.is_root || ctx.local_clr < 1.35) {
        if let Some(normal) = TasPhysics::find_wall_hop_normal(st.pos, ctx.world.geom, 1.25) {
            out.push(TasAction::WallHop { normal, exit_yaw: ctx.yaw });
        }
    }

    // Mid-air speed-frame ability triggers (VoltSpeed [2], NovaPortal [3]) & Operator entry.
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
                    false,
                    ctx.world,
                );
                if clear >= 10.0 {
                    out.push(TasAction::AbilityCast(2));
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

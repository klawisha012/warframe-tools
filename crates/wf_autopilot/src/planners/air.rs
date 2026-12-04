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

    // Precision airborne approach when nearing a downed CaptureTarget / console (`<= 10.5 m`).
    if ctx.approach_interact && (ctx.lg[1] - st.pos[1]) <= 5.5 {
        let ap_dir = ctx
            .cfg
            .interact_stop
            .filter(|_| ctx.dist_interact.is_some_and(|d| d <= 7.0))
            .map_or(ctx.dir_xz, |stop| norm2([stop[0] - st.pos[0], stop[2] - st.pos[2]]));
        if st.air_jumps > 0 && st.speed_xz() > 4.0 {
            out.push(TasAction::BrakeDoubleJump);
        }
        if ctx.dist_interact.is_some_and(|d| d <= 10.0) && st.vel[1] < -2.0 {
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
    let floor_below = TasPhysics::find_floor_below(st.pos, ctx.world.geom, 0.4, 6.5);
    let over_chasm = floor_below.is_none() && st.vel[1] < -0.5;
    let dist_to_floor = floor_below.map(|fy| (st.pos[1] - fy).max(0.0));

    // Priority 1: Cancel Warframe's 1.5 s heavy-landing stagger when approaching ground at high
    // downward speed — including the final 2.6 m at vy < -4.5 so Ctrl is never released 1 frame
    // before impact after a 34 m/s BulletJump -> AirRoll.
    if (st.vel[1] < -6.0 && (dist_to_floor.is_some_and(|h| h <= 6.0) || st.vel[1] < -10.5))
        || (st.vel[1] < -4.5 && dist_to_floor.is_some_and(|h| h <= 2.6))
    {
        out.push(TasAction::LandingCancel { dir: ctx.dir_xz });
    }

    // Priority 2: Wall-safe AirRoll / GlideRoll — also always enabled for chasm recovery and
    // vertical ledge-lip vaulting so the Warframe lands ON the upper deck instead of falling back!
    // On climbs (`climbing_ledge && !over_chasm`), gate until near apex (`vy <= 1.5`) or above the
    // ledge lip (`pos.y >= lg.y + 0.2`) so Shift never clamps upward velocity to `1.0 m/s` early.
    let descending_door = ctx.desc[1] < -0.22 || (ctx.lg[1] - st.pos[1]) < -2.2;
    let climbing_ledge = ctx.desc[1] > 0.25
        || ((ctx.lg[1] - st.pos[1]) > 1.5 && d3(st.pos, ctx.lg) <= 14.0);
    let min_roll_clr = if vel_xz_spd >= 14.0 { 0.42 } else { 0.28 };
    let wall_safe_roll = !ctx.is_root || ctx.local_clr >= min_roll_clr || vel_xz_spd < 4.0 || over_chasm || climbing_ledge;
    let roll_apex_ok = !(climbing_ledge && !over_chasm)
        || st.vel[1] <= 1.5
        || st.pos[1] >= ctx.lg[1] + 0.2;
    // High-speed AirRoll stacks on BulletJump to 27-38 m/s (~20 m flight): verify >= 10.5 m clear
    // AND non-regressing cost along either the local corridor slope OR the 12.5 m capsule-verified
    // LOS chord (`far_desc`), so grid kinks near doorways never starve AirRoll chaining.
    let far_desc_air = (ctx.is_root && !climbing_ledge)
        .then(|| ctx.air_field.descent_dir_los_range(st.pos, ctx.world.geom, 12.5));
    let roll_forward_ok = !ctx.is_root
        || over_chasm
        || climbing_ledge
        || vel_xz_spd < 14.0
        || ({
            let check_lane = |dxz: [f32; 2], slope: f32| -> bool {
                let clear = TasPhysics::bj_clear_dist(
                    st.pos,
                    [dxz[0], slope, dxz[1]],
                    14.0,
                    ctx.r_eff,
                    ctx.world,
                );
                if clear < 10.5 {
                    return false;
                }
                let p_mid = [
                    st.pos[0] + dxz[0] * 6.0,
                    st.pos[1] + slope * 6.0,
                    st.pos[2] + dxz[1] * 6.0,
                ];
                let p_far = [
                    st.pos[0] + dxz[0] * 12.0,
                    st.pos[1] + slope * 12.0,
                    st.pos[2] + dxz[1] * 12.0,
                ];
                let dist_lg = d3(st.pos, ctx.lg);
                let straight_ok = (dist_lg >= 11.0
                    && ctx.air_field.cost_to_go(p_far) <= ctx.air_field.cost_to_go(p_mid) + 0.22)
                    || (dist_lg >= 9.0 && clear >= 12.5);
                straight_ok
            };
            let local_ok = check_lane(ctx.dir_xz, ctx.desc[1].clamp(-0.22, 0.25));
            let far_ok = far_desc_air.is_some_and(|fd| {
                check_lane(norm2([fd[0], fd[2]]), fd[1].clamp(-0.22, 0.25))
            });
            local_ok || far_ok
        });
    if st.air_roll_ok
        && !ctx.near_combat
        && !ctx.skip_roll_for_op
        && !ctx.skip_air_roll_for_op
        && wall_safe_roll
        && roll_apex_ok
        && roll_forward_ok
        && (vel_xz_spd < 10.0 || vel_align >= 0.35 || over_chasm || climbing_ledge)
    {
        out.push(TasAction::AirRoll { yaw: ctx.yaw });
        if let Some(far_desc) = far_desc_air {
            let far_xz = norm2([far_desc[0], far_desc[2]]);
            if (ctx.dir_xz[0] * far_xz[0] + ctx.dir_xz[1] * far_xz[1]) < 0.997 {
                out.push(TasAction::AirRoll { yaw: far_xz[0].atan2(far_xz[1]) });
            }
        }
        // Restrict floaty GlideRoll (0.21x gravity) to chasm crossings, ledge climbs, or slow
        // post-climb lip vaults (`vel_xz < 10 m/s`) so high-speed flat BJ rockets stay crisp.
        if (over_chasm || climbing_ledge || vel_xz_spd < 10.0)
            && vel_xz_spd >= 3.0
            && (vel_xz_spd < 8.0 || vel_align >= 0.45 || over_chasm)
        {
            out.push(TasAction::GlideRoll { yaw: ctx.yaw });
        }
    }

    // Priority 3: DoubleJump / BrakeDoubleJump on vertical climbs, chasm recovery, sharp turns,
    // or low-altitude air spans. Never skyrocket > 2 m above flat hallways into doorway lintels,
    // and on climbs wait until near apex (`vy <= 2.5`) so DoubleJump adds its full `+1.55 m`.
    if st.air_jumps > 0 && (st.vel[1] < 5.5 || climbing_ledge || over_chasm) && (!descending_door || over_chasm) {
        let low_flat_dj = st.vel[1] <= 1.5
            && dist_to_floor.is_none_or(|h| h <= 2.0)
            && (vel_xz_spd < 13.0
                || vel_align < 0.65
                || st.vel[1] < -2.5
                || (!st.air_roll_ok
                    && st.vel[1] <= -1.5
                    && vel_align >= 0.70
                    && ctx.dist_interact.is_none_or(|d| d > 22.0)));
        let climb_dj_ok = climbing_ledge && (over_chasm || st.vel[1] <= 2.5);
        if climb_dj_ok || over_chasm || low_flat_dj {
            out.push(TasAction::DoubleJump { dir: ctx.dir_xz });
        }
        if (ctx.is_root
            && (!climbing_ledge || over_chasm || (st.vel[1] <= 2.5 && st.vel[1] >= -3.0))
            && vel_xz_spd > 9.5
            && (vel_align < 0.50 || d3(st.pos, ctx.lg) < 7.0))
            || (climbing_ledge && st.vel[1] <= 2.5 && st.vel[1] >= -3.0)
        {
            out.push(TasAction::BrakeDoubleJump);
        }
    }

    // Priority 4: AimGlide strictly across wide chasms or vertical ledge climbs; over flat
    // solid floors, let gravity land cleanly for the next BulletJump instead of floating at 9 m/s.
    let allow_glide = vel_align > 0.60
        && ctx.desc[1] >= -0.25
        && ((over_chasm && vel_xz_spd >= 8.0) || (climbing_ledge && vel_xz_spd >= 10.0));
    if allow_glide {
        out.push(TasAction::AimGlide { dir: ctx.dir_xz });
    }

    // Priority 5: Normal-gravity air fall so Warframe lands cleanly for the next ground burst.
    out.push(TasAction::Sprint { dir: ctx.dir_xz });
    if ctx.is_root && st.speed_3d() < 3.0 {
        for &dy in &[-0.75f32, 0.75, -1.45, 1.45, std::f32::consts::PI] {
            let y2 = ctx.yaw + dy;
            out.push(TasAction::Sprint { dir: [y2.sin(), y2.cos()] });
        }
    }

    if ctx.cfg.allow_melee_slam && (ctx.desc[1] < -0.35 || (!st.air_roll_ok && vel_xz_spd < 9.0)) {
        out.push(TasAction::MeleeSlam { dir: ctx.dir_xz });
    }
    // Restrict WallHop strictly to genuine vertical shafts/climbs (`desc[1] > 0.42`), nearby
    // upper ledges (`<= 12 m`), or bottomless chasm recovery — never flat-wall bounce loops.
    let climbing_wall = (ctx.desc[1] > 0.42 && st.pos[1] < ctx.lg[1] - 0.5)
        || ((ctx.lg[1] - st.pos[1]) > 2.2 && d3(st.pos, ctx.lg) <= 12.0);
    let near_interact_any_y = ctx.dist_interact.is_some_and(|d| d <= 8.0);
    let wall_hop_allowed = over_chasm
        || (climbing_wall && (vel_xz_spd >= 1.5 || ctx.desc[1] > 0.55));
    if !descending_door
        && !near_interact_any_y
        && wall_hop_allowed
        && st.wall_hop_cd_s <= 0.0
        && (vel_xz_spd < 11.0 || climbing_wall)
        && (ctx.is_root || ctx.local_clr < 1.35 || climbing_wall)
    {
        if let Some(normal) = TasPhysics::find_wall_hop_normal(st.pos, ctx.world.geom, 1.35) {
            // Allow side-wall hops during cruise AND front-wall climb hops whenever climbing a ledge.
            let n_dot = normal[0] * ctx.dir_xz[0] + normal[2] * ctx.dir_xz[1];
            if n_dot > -0.35 || climbing_wall {
                out.push(TasAction::WallHop { normal, exit_yaw: ctx.yaw });
            }
        }
    }

    // Mid-air speed-frame ability triggers (VoltSpeed [2], NovaPortal [3]) & Operator entry.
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

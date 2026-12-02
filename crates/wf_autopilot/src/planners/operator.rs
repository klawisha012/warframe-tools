//! Operator (`LocomotionMedium::Operator`) planner: distance-matched `VoidSling` and clean `[5]` exit.

use wf_spatial::d3;

use crate::physics::TasPhysics;
use crate::planners::PlanContext;
use crate::state::TasAction;

pub fn generate(ctx: &PlanContext<'_>, out: &mut Vec<TasAction>) {
    let st = ctx.st;
    if !ctx.op_allowed || ctx.approach_interact || ctx.near_combat || st.sling_energy < 25.0 {
        if st.transference_cd_s <= 0.0 {
            out.push(TasAction::TransferenceToggle);
            return;
        }
        out.push(TasAction::Sprint { dir: ctx.dir_xz });
        if ctx.is_root && st.transference_cd_s > 0.0 {
            for &dy in &[-0.75f32, 0.75] {
                let y2 = ctx.yaw + dy;
                out.push(TasAction::Sprint { dir: [y2.sin(), y2.cos()] });
            }
        }
        return;
    }

    let goal_dist = d3(st.pos, ctx.lg);
    let dy_goal = ctx.lg[1] - st.pos[1];
    let dh_goal = (ctx.lg[0] - st.pos[0]).hypot(ctx.lg[2] - st.pos[2]).max(1.0);
    let goal_pitch = (dy_goal + 0.4).atan2(dh_goal);
    let climbing_up = dy_goal > 3.2;
    let steep_drop = dy_goal < -4.0 && goal_pitch < -0.28;

    let base_cost = ctx.air_field.cost_to_go(st.pos);
    let min_clear = if climbing_up {
        5.5f32.min((goal_dist * 0.7).max(4.5))
    } else {
        5.5f32
    };
    // Allow VoidSling along any verified 3D AirField corridor (even when `local_goal` is around a
    // 90 deg corner), while requiring every candidate endpoint to reduce `AirField::cost_to_go` so
    // sideways/dead-end wall slams are mathematically excluded.
    let allow_flat_sling = climbing_up || goal_dist >= 6.5;
    let mut added_sling = false;

    let max_sling_pitch = if climbing_up {
        1.48
    } else {
        (goal_pitch + 0.08).clamp(0.06, 0.14)
    };
    let min_sling_pitch = if steep_drop {
        -0.95
    } else {
        (goal_pitch - 0.10).clamp(-0.30, -0.06)
    };
    let sling_offsets: &[(f32, f32)] = match (ctx.is_root, climbing_up) {
        (true, true) => &[(0.0, 0.0), (0.22, 0.0), (-0.22, 0.0), (0.0, 0.25), (0.0, -0.20)],
        (true, false) => &[(0.0, 0.0), (0.20, 0.0), (-0.20, 0.0), (0.0, 0.08), (0.0, -0.10)],
        (false, true) => &[(0.0, 0.0), (0.24, 0.0), (-0.24, 0.0), (0.0, 0.25)],
        (false, false) => &[(0.0, 0.0), (0.22, 0.0), (-0.22, 0.0)],
    };

    if allow_flat_sling {
        for &(dy, dp) in sling_offsets {
            let y2 = ctx.yaw + dy;
            let p2 = (ctx.pitch + dp).clamp(min_sling_pitch, max_sling_pitch);
            let cp = p2.cos();
            let dir3 = [y2.sin() * cp, p2.sin(), y2.cos() * cp];
            let clear = TasPhysics::sling_clear_dist(st.pos, dir3, 25.0, ctx.r_eff, st.grounded, ctx.world);
            if clear > min_clear {
                let safe_dist = (clear - 1.8).min(goal_dist + 1.0).clamp(12.5, 23.5);
                let end_p = [
                    st.pos[0] + dir3[0] * safe_dist.min(clear - 1.0).max(5.0),
                    st.pos[1] + dir3[1] * safe_dist.min(clear - 1.0).max(5.0),
                    st.pos[2] + dir3[2] * safe_dist.min(clear - 1.0).max(5.0),
                ];
                if climbing_up || ctx.air_field.cost_to_go(end_p) + 0.08 < base_cost {
                    let safe_ch = (((safe_dist - 12.5) / 11.5) * 0.35).clamp(0.0, 0.35);
                    out.push(TasAction::VoidSling { yaw: y2, pitch: p2, charge_s: safe_ch });
                    if ctx.is_root && dy == 0.0 && dp == 0.0 && safe_dist > 16.5 {
                        out.push(TasAction::VoidSling { yaw: y2, pitch: p2, charge_s: 0.0 });
                    }
                    added_sling = true;
                }
            }
        }
        let goal_clear = TasPhysics::sling_clear_dist(st.pos, ctx.goal_dir, 25.0, ctx.r_eff, st.grounded, ctx.world);
        if goal_clear > min_clear {
            let gy = ctx.goal_dir[0].atan2(ctx.goal_dir[2]);
            let gp = ctx.goal_dir[1].clamp(-0.999, 0.999).asin().clamp(min_sling_pitch, max_sling_pitch);
            let safe_dist = (goal_clear - 1.8).min(goal_dist + 1.0).clamp(12.5, 23.5);
            let end_p = [
                st.pos[0] + ctx.goal_dir[0] * safe_dist.min(goal_clear - 1.0).max(5.0),
                st.pos[1] + ctx.goal_dir[1] * safe_dist.min(goal_clear - 1.0).max(5.0),
                st.pos[2] + ctx.goal_dir[2] * safe_dist.min(goal_clear - 1.0).max(5.0),
            ];
            if climbing_up || ctx.air_field.cost_to_go(end_p) + 0.08 < base_cost {
                let goal_charge = (((safe_dist - 12.5) / 11.5) * 0.35).clamp(0.0, 0.35);
                out.push(TasAction::VoidSling { yaw: gy, pitch: gp, charge_s: goal_charge });
                added_sling = true;
            }
        }
    }

    if !added_sling {
        // Exit back to Warframe immediately whenever no valid forward VoidSling corridor exists
        // so the bot never lingers in slow Operator Sprint bouncing off walls.
        if st.transference_cd_s <= 0.0 {
            out.push(TasAction::TransferenceToggle);
        }
        out.push(TasAction::Sprint { dir: ctx.dir_xz });
        if ctx.is_root {
            for &dy in &[-0.75f32, 0.75, -1.45, 1.45] {
                let y2 = ctx.yaw + dy;
                out.push(TasAction::Sprint { dir: [y2.sin(), y2.cos()] });
            }
        }
    }
}

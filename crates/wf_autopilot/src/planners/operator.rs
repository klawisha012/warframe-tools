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
    let steep_climb = dy_goal > 3.2 && dh_goal < 14.0;
    let steep_drop = dy_goal < -4.0 && goal_pitch < -0.28;

    let base_cost = ctx.air_field.cost_to_go(st.pos);
    let min_clear = if steep_climb {
        6.2f32.min((goal_dist * 0.75).max(5.0))
    } else if ctx.is_root {
        4.5f32
    } else {
        5.5f32
    };
    // Allow VoidSling along any verified 3D AirField corridor when `local_goal` is at least
    // `11.5 m` away (a minimum 12.5-17 m VoidSling overshoots < 11.5 m L-turn doorways by 10+ m
    // and triggers 3x boomerang loops), requiring genuine forward `AirField::cost_to_go` progress.
    let allow_flat_sling = climbing_up || goal_dist >= 11.5;
    let mut added_sling = false;

    let max_sling_pitch = if steep_climb {
        1.48
    } else if climbing_up {
        (goal_pitch + 0.30).clamp(0.22, 0.72)
    } else if dy_goal > 0.8 {
        // Gentle uphill stairs/ramps need up to +0.13 rad so VoidSling clears steps instead of
        // slamming into the riser, while still staying under tall stair-hall lintels.
        (goal_pitch + 0.04).clamp(-0.02, 0.13)
    } else {
        // Keep flat corridor VoidSling level (`<= +0.06 rad`): VoidSling already arcs slightly up
        // from eye height (+1.5 m), so +0.08..0.14 rad slams straight into 2.8 m Orokin lintels.
        (goal_pitch + 0.03).clamp(-0.02, 0.06)
    };
    let min_sling_pitch = if steep_drop {
        -0.95
    } else {
        (goal_pitch - 0.10).clamp(-0.30, -0.06)
    };
    let sling_offsets: &[(f32, f32)] = match (ctx.is_root, steep_climb) {
        (true, true) => &[(0.0, 0.0), (0.22, 0.0), (-0.22, 0.0), (0.42, 0.0), (-0.42, 0.0), (0.0, 0.25), (0.0, -0.20)],
        (true, false) => &[(0.0, 0.0), (0.20, 0.0), (-0.20, 0.0), (0.42, 0.0), (-0.42, 0.0), (0.0, 0.04), (0.0, -0.08)],
        (false, true) => &[(0.0, 0.0), (0.24, 0.0), (-0.24, 0.0), (0.0, 0.25)],
        (false, false) => &[(0.0, 0.0), (0.22, 0.0), (-0.22, 0.0)],
    };

    let progress_ok = |end_p: [f32; 3]| -> bool {
        let min_gain = if steep_climb { 0.08 } else { 0.30 };
        ctx.air_field.cost_to_go(end_p) + min_gain < base_cost
            || (steep_climb && end_p[1] > st.pos[1] + 2.0 && end_p[1] <= ctx.lg[1] + 3.0)
    };

    if allow_flat_sling {
        for &(dy, dp) in sling_offsets {
            let y2 = ctx.yaw + dy;
            let p2 = (ctx.pitch + dp).clamp(min_sling_pitch, max_sling_pitch);
            let cp = p2.cos();
            let dir3 = [y2.sin() * cp, p2.sin(), y2.cos() * cp];
            let clear = TasPhysics::sling_clear_dist(st.pos, dir3, 30.0, ctx.r_eff, st.grounded, ctx.world);
            if clear > min_clear {
                let safe_dist = (clear - 1.8).min(goal_dist + 1.0).clamp(12.5, 28.0);
                let end_p = [
                    st.pos[0] + dir3[0] * safe_dist.min(clear - 1.0).max(4.0),
                    st.pos[1] + dir3[1] * safe_dist.min(clear - 1.0).max(4.0),
                    st.pos[2] + dir3[2] * safe_dist.min(clear - 1.0).max(4.0),
                ];
                if progress_ok(end_p) {
                    let safe_ch = if !steep_climb && clear < 16.0 {
                        0.0
                    } else {
                        (((safe_dist - 12.5) / 15.5) * 0.35).clamp(0.0, 0.35)
                    };
                    out.push(TasAction::VoidSling { yaw: y2, pitch: p2, charge_s: safe_ch });
                    added_sling = true;
                }
            }
        }
        // If landing right beside a doorway/corner blocked straight offsets, scan +/- 41..63 deg
        // before paying an 850 ms Transference exit animation with 50-75 energy remaining.
        if ctx.is_root && !added_sling {
            for &dy in &[0.72f32, -0.72, 1.10, -1.10] {
                let y2 = ctx.yaw + dy;
                let p2 = ctx.pitch.clamp(min_sling_pitch, max_sling_pitch);
                let cp = p2.cos();
                let dir3 = [y2.sin() * cp, p2.sin(), y2.cos() * cp];
                let clear = TasPhysics::sling_clear_dist(st.pos, dir3, 30.0, ctx.r_eff, st.grounded, ctx.world);
                if clear > min_clear {
                    let safe_dist = (clear - 1.8).min(goal_dist + 1.0).clamp(12.5, 28.0);
                    let end_p = [
                        st.pos[0] + dir3[0] * safe_dist.min(clear - 1.0).max(4.0),
                        st.pos[1] + dir3[1] * safe_dist.min(clear - 1.0).max(4.0),
                        st.pos[2] + dir3[2] * safe_dist.min(clear - 1.0).max(4.0),
                    ];
                    if progress_ok(end_p) {
                        let safe_ch = if clear < 7.0 {
                            0.0
                        } else {
                            (((safe_dist - 12.5) / 15.5) * 0.35).clamp(0.0, 0.35)
                        };
                        out.push(TasAction::VoidSling { yaw: y2, pitch: p2, charge_s: safe_ch });
                        added_sling = true;
                    }
                }
            }
        }
        let far_desc = ctx.air_field.descent_dir_los_range(st.pos, ctx.world.geom, 14.0);
        let far_clear = TasPhysics::sling_clear_dist(st.pos, far_desc, 30.0, ctx.r_eff, st.grounded, ctx.world);
        if far_clear > min_clear {
            let fy = far_desc[0].atan2(far_desc[2]);
            let fp = far_desc[1].clamp(-0.999, 0.999).asin().clamp(min_sling_pitch, max_sling_pitch);
            let safe_dist = (far_clear - 1.8).min(goal_dist + 1.0).clamp(12.5, 28.0);
            let end_p = [
                st.pos[0] + far_desc[0] * safe_dist.min(far_clear - 1.0).max(5.0),
                st.pos[1] + far_desc[1] * safe_dist.min(far_clear - 1.0).max(5.0),
                st.pos[2] + far_desc[2] * safe_dist.min(far_clear - 1.0).max(5.0),
            ];
            if progress_ok(end_p) {
                let far_ch = (((safe_dist - 12.5) / 15.5) * 0.35).clamp(0.0, 0.35);
                out.push(TasAction::VoidSling { yaw: fy, pitch: fp, charge_s: far_ch });
                added_sling = true;
            }
        }
        let goal_clear = TasPhysics::sling_clear_dist(st.pos, ctx.goal_dir, 30.0, ctx.r_eff, st.grounded, ctx.world);
        if goal_clear > min_clear {
            let gy = ctx.goal_dir[0].atan2(ctx.goal_dir[2]);
            let gp = ctx.goal_dir[1].clamp(-0.999, 0.999).asin().clamp(min_sling_pitch, max_sling_pitch);
            let safe_dist = (goal_clear - 1.8).min(goal_dist + 1.0).clamp(12.5, 28.0);
            let end_p = [
                st.pos[0] + ctx.goal_dir[0] * safe_dist.min(goal_clear - 1.0).max(5.0),
                st.pos[1] + ctx.goal_dir[1] * safe_dist.min(goal_clear - 1.0).max(5.0),
                st.pos[2] + ctx.goal_dir[2] * safe_dist.min(goal_clear - 1.0).max(5.0),
            ];
            if progress_ok(end_p) {
                let goal_charge = (((safe_dist - 12.5) / 15.5) * 0.35).clamp(0.0, 0.35);
                out.push(TasAction::VoidSling { yaw: gy, pitch: gp, charge_s: goal_charge });
                added_sling = true;
            }
        }
    }

    if !added_sling {
        // When an automatic `DoorLeaf` right ahead (`<= 4.5 m`) is still sliding open (~0.25 s),
        // stay in Operator and step through instead of burning 0.50 s exit + 0.90 s cooldown.
        let door_opening_ahead = {
            let ray_a = [st.pos[0], st.pos[1] + 0.90, st.pos[2]];
            let ray_b = [
                st.pos[0] + ctx.dir_xz[0] * 4.5,
                st.pos[1] + 0.90,
                st.pos[2] + ctx.dir_xz[1] * 4.5,
            ];
            ctx.world.dynamics.iter().any(|d| {
                d.kind == wf_spatial::physx::DynamicObstacleKind::DoorLeaf
                    && (d.hi[1] - d.lo[1]) >= 1.2
                    && crate::air_field::seg_aabb_hit(
                        ray_a,
                        ray_b,
                        [d.lo[0] - 0.25, d.lo[1] - 0.20, d.lo[2] - 0.25],
                        [d.hi[0] + 0.25, d.hi[1] + 0.20, d.hi[2] + 0.25],
                    )
                    .is_some()
            })
        };
        // Multi-room Operator chaining: if landing 1-2 m before a doorway or 90-deg corner with
        // >= 45 energy (2+ slings) remaining and stepping 2.2 m along the corridor opens a >= 9 m
        // VoidSling runway, stay in Operator for that brief step instead of paying a 1.0 s exit
        // tax with 50-75 energy unspent (guarded live by `op_no_burst_s` against Zeno's paradox).
        let sling_after_step = ctx.is_root
            && st.sling_energy >= 45.0
            && !door_opening_ahead
            && {
                let step_p = [
                    st.pos[0] + ctx.dir_xz[0] * 2.2,
                    st.pos[1],
                    st.pos[2] + ctx.dir_xz[1] * 2.2,
                ];
                let step_ok = TasPhysics::sweep_segment(
                    st.pos,
                    step_p,
                    ctx.r_eff.min(0.32),
                    1.05,
                    true,
                    ctx.world,
                )
                .is_none();
                if step_ok {
                    let step_desc = ctx.air_field.descent_dir_los(step_p, ctx.world.geom);
                    let step_far = ctx.air_field.descent_dir_los_range(step_p, ctx.world.geom, 14.0);
                    TasPhysics::sling_clear_dist(step_p, step_desc, 20.0, ctx.r_eff, true, ctx.world)
                        .max(TasPhysics::sling_clear_dist(step_p, step_far, 20.0, ctx.r_eff, true, ctx.world))
                        >= 13.0
                } else {
                    false
                }
            };
        // Exit back to Warframe immediately whenever no valid forward VoidSling corridor exists
        // (unless waiting for a sliding DoorLeaf or stepping 2.2 m around a corner into a >= 9 m
        // runway with >= 2 slings left). Return without pushing Sprint when exiting so simulated
        // 7.6 m/s Sprint never beats TransferenceToggle (Zeno's paradox on Depth 0/1).
        if st.transference_cd_s <= 0.0 && !door_opening_ahead && !sling_after_step {
            out.push(TasAction::TransferenceToggle);
            return;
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

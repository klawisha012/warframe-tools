//! Unified corridor safety envelope for Maneuver Planner candidate generation and MPC scoring.
//!
//! Single threshold source for narrow passages (`< 0.70 m`), sharp turns (`> 35 deg`),
//! dynamic `DoorLeaf`, `2.4 m` overhead doorway lintels, `PopUpBarrier`, `interact_stop`,
//! and `combat_stop`. Evaluated once per beam node and consumed uniformly by
//! `planners/{mod,ground,air,operator}.rs` and `mpc.rs`.

use wf_spatial::d3;
use wf_spatial::physx::{DynamicObstacle, DynamicObstacleKind, Geometry};

use crate::air_field::{seg_aabb_hit, NavigationCorridor};
use crate::mpc::TasMpcConfig;
use crate::physics::{TasPhysics, TasWorldRef};

/// Narrow static corridor clearance threshold (m).
pub(crate) const PASSAGE_CLEARANCE_M: f32 = 0.70;
/// `cos(35 deg)` threshold for sharp corridor turns ahead.
pub(crate) const PASSAGE_SHARP_TURN_COS: f32 = 0.819;
/// Lookahead carry horizon (m) for flat `BulletJump` turn/narrowing suppression (ADR-0025).
pub(crate) const BJ_CARRY_HORIZON_M: f32 = 13.0;
/// Lookahead carry horizon (m) for `GroundRoll`/`AirRoll` turn/narrowing suppression (ADR-0025).
pub(crate) const ROLL_CARRY_HORIZON_M: f32 = 6.5;
/// Mandatory forward sweep clearance (m) for `GroundRoll`/`AirRoll` (ADR-0025).
pub(crate) const ROLL_FORWARD_CLEAR_M: f32 = 5.5;
/// Unified lookahead distance (m) for dynamic `DoorLeaf` obstacles.
pub(crate) const DOOR_LEAF_LOOKAHEAD_M: f32 = 6.0;
/// Minimum height (m) for a `DoorLeaf` obstacle to count as a doorway leaf.
pub(crate) const DOOR_LEAF_MIN_HEIGHT_M: f32 = 1.2;
/// Lookahead distance (m) for `2.4 m` overhead doorway lintel detection.
pub(crate) const LINTEL_LOOKAHEAD_M: f32 = 12.5;
/// Ray height (m) above feet for detecting `2.4 m` doorway lintel faces.
pub(crate) const LINTEL_RAY_HEIGHT_M: f32 = 2.55;
/// Secondary ray height (m) above feet for detecting tall `3.2 m` Orokin doorway headers.
pub(crate) const LINTEL_HIGH_RAY_HEIGHT_M: f32 = 3.45;
/// Minimum local ceiling height (m) for tall-hall-to-2.4m-lintel transition check.
pub(crate) const LINTEL_MIN_CEIL_H_M: f32 = 3.2;
/// Minimum immediate overhead ceiling clearance (m) for flat `BulletJump`.
pub(crate) const BJ_MIN_CEIL_H_M: f32 = 2.85;
/// Minimum forward arc ceiling clearance (m) along `0..5.8 m` for flat `BulletJump` / flat `DoubleJump`.
pub(crate) const BJ_ARC_CEIL_H_M: f32 = 3.10;
/// Hard minimum ceiling clearance (m) even for `low_railing` / `PopUpBarrier` vault `BulletJump`.
pub(crate) const VAULT_MIN_CEIL_H_M: f32 = 2.60;
/// Minimum overhead ceiling clearance (m) above current `pos.y` for `DoubleJump`, `BrakeDoubleJump`, and `WallHop`
/// (`double_jump_vv = 7.8 m/s` -> `+1.55 m` rise + `1.15 m` airborne capsule = `2.70 m`).
pub(crate) const DJ_MIN_CEIL_H_M: f32 = 2.75;
/// Maximum waist-ray lookahead (m) for proactively vaulting a `PopUpBarrier`.
pub(crate) const POPUP_BARRIER_VAULT_DIST_M: f32 = 5.5;
/// Lateral padding (m) around `PopUpBarrier` AABBs (matches Warframe capsule radius).
pub(crate) const POPUP_BARRIER_AABB_PAD_M: f32 = 0.35;
/// Score penalty applied to grounded `Sprint`/`GroundRoll`/`Slide` before a `PopUpBarrier`.
pub(crate) const POPUP_BARRIER_GROUND_PEN: f32 = 2.5;
/// Unified `[X]` interact precision approach distance (m) — suppresses ballistic impulses
/// (`15-20 m` BulletJump carry) consistently across generators and MPC scoring.
pub(crate) const INTERACT_PRECISION_DIST_M: f32 = 14.5;
/// Close `[X]` interact distance (m) suppressing frame flight/speed ability casts.
pub(crate) const INTERACT_NEAR_DIST_M: f32 = 5.5;
/// Vertical same-floor tolerance (m) for `[X]` interact stops.
pub(crate) const INTERACT_SAME_FLOOR_DY_M: f32 = 2.2;

const COMBAT_MAX_DIST_M: f32 = 16.0;
const COMBAT_CLOSE_DIST_M: f32 = 9.0;
const COMBAT_SAME_FLOOR_DY_M: f32 = 3.5;
const COMBAT_LOS_MAX_DY_M: f32 = 8.0;

/// True when a combat target (`CaptureTarget` or Exterminate enemy) is in Warframe shooting reach.
pub(crate) fn is_near_combat(
    pos: [f32; 3],
    combat_stop: Option<[f32; 3]>,
    geom: Option<&Geometry>,
) -> bool {
    let Some(stop) = combat_stop else { return false };
    let dist = d3(pos, stop);
    if dist > COMBAT_MAX_DIST_M {
        return false;
    }
    let dy = (stop[1] - pos[1]).abs();
    let same_floor = dy <= COMBAT_SAME_FLOOR_DY_M;
    if dist <= COMBAT_CLOSE_DIST_M && same_floor {
        return true;
    }
    if dy > COMBAT_LOS_MAX_DY_M {
        return false;
    }
    let eye = [pos[0], pos[1] + 1.45, pos[2]];
    let tgt = [stop[0], stop[1] + 1.15, stop[2]];
    geom.map_or(same_floor, |g| g.raycast(eye, tgt).is_none())
}

/// True when any dynamic obstacle matching `pred` intersects a ray of length `dist_m`
/// starting at `pos + (0, ray_y_offset, 0)` along the precomputed 3D corridor descent `desc`.
fn dynamic_obstacle_ahead(
    pos: [f32; 3],
    desc: [f32; 3],
    world: &TasWorldRef<'_>,
    ray_y_offset: f32,
    dist_m: f32,
    pad_xz: f32,
    pad_y: f32,
    pred: impl Fn(&DynamicObstacle) -> bool,
) -> bool {
    if world.dynamics.is_empty() {
        return false;
    }
    let len3 = (desc[0] * desc[0] + desc[1] * desc[1] + desc[2] * desc[2]).sqrt();
    if len3 <= 1e-4 {
        return false;
    }
    let dir = [desc[0] / len3, desc[1] / len3, desc[2] / len3];
    let ray_a = [pos[0], pos[1] + ray_y_offset, pos[2]];
    let ray_b = [
        ray_a[0] + dir[0] * dist_m,
        ray_a[1] + dir[1] * dist_m,
        ray_a[2] + dir[2] * dist_m,
    ];
    world.dynamics.iter().any(|d| {
        if !pred(d) {
            return false;
        }
        let lo = [d.lo[0] - pad_xz, d.lo[1] - pad_y, d.lo[2] - pad_xz];
        let hi = [d.hi[0] + pad_xz, d.hi[1] + pad_y, d.hi[2] + pad_xz];
        seg_aabb_hit(ray_a, ray_b, lo, hi).is_some()
    })
}

/// Projects `pos` onto `pts` and returns `(seg_idx, closest_point)`.
fn project_polyline(pts: &[[f32; 3]], pos: [f32; 3]) -> (usize, [f32; 3]) {
    let mut best_seg = 0usize;
    let mut best_pt = pts[0];
    let mut best_d2 = f32::INFINITY;
    for i in 0..pts.len() - 1 {
        let a = pts[i];
        let b = pts[i + 1];
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let len2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
        let t = if len2 > 1e-6 {
            (((pos[0] - a[0]) * ab[0] + (pos[1] - a[1]) * ab[1] + (pos[2] - a[2]) * ab[2]) / len2)
                .clamp(0.0, 1.0)
        } else {
            0.0
        };
        let p = [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t];
        let dx = pos[0] - p[0];
        let dy = pos[1] - p[1];
        let dz = pos[2] - p[2];
        let d2 = dx * dx + dy * dy + dz * dz;
        if d2 < best_d2 {
            best_d2 = d2;
            best_seg = i;
            best_pt = p;
        }
    }
    (best_seg, best_pt)
}

/// Samples a point `dist_m` forward along `pts` starting from `(seg, proj)`.
fn sample_polyline(pts: &[[f32; 3]], seg: usize, proj: [f32; 3], dist_m: f32) -> [f32; 3] {
    let mut rem = dist_m.max(0.0);
    let mut cur = proj;
    for &next in &pts[(seg + 1)..] {
        let seg_len = d3(cur, next);
        if seg_len >= rem && seg_len > 1e-4 {
            let k = rem / seg_len;
            return [
                cur[0] + (next[0] - cur[0]) * k,
                cur[1] + (next[1] - cur[1]) * k,
                cur[2] + (next[2] - cur[2]) * k,
            ];
        }
        rem -= seg_len;
        cur = next;
    }
    *pts.last().unwrap_or(&proj)
}

/// True when a `> 35 deg` corridor corner or `< 0.70 m` static narrowing lies in `[start_m, horizon_m]`.
fn corridor_hazard_in_band(
    pos: [f32; 3],
    dir_near: [f32; 3],
    corridor: &NavigationCorridor,
    geom: Option<&Geometry>,
    start_m: f32,
    horizon_m: f32,
) -> bool {
    let pts = corridor.pts();
    let proj_opt = (pts.len() >= 2).then(|| project_polyline(pts, pos));
    // Measure corridor curvature against the corridor's own initial tangent (not an off-path
    // rejoin vector) so being laterally offset from a straight hallway never triggers a false turn.
    let dir0_xz = if let Some((seg, proj)) = proj_opt {
        let q0 = sample_polyline(pts, seg, proj, 0.0);
        let q1 = sample_polyline(pts, seg, proj, 1.5);
        let qx = q1[0] - q0[0];
        let qz = q1[2] - q0[2];
        let ql = qx.hypot(qz);
        if ql > 0.25 {
            [qx / ql, qz / ql]
        } else {
            let nl = dir_near[0].hypot(dir_near[2]);
            if nl > 1e-3 { [dir_near[0] / nl, dir_near[2] / nl] } else { [0.0, 0.0] }
        }
    } else {
        let nl = dir_near[0].hypot(dir_near[2]);
        if nl > 1e-3 { [dir_near[0] / nl, dir_near[2] / nl] } else { [0.0, 0.0] }
    };
    let has_dir0 = dir0_xz[0].hypot(dir0_xz[1]) > 0.5;

    let mut s = start_m.max(1.0);
    loop {
        let p0 = if let Some((seg, proj)) = proj_opt {
            sample_polyline(pts, seg, proj, s)
        } else {
            [
                pos[0] + dir_near[0] * s,
                pos[1] + dir_near[1] * s,
                pos[2] + dir_near[2] * s,
            ]
        };
        if let Some((seg, proj)) = proj_opt {
            let s_prev = (s - 0.5).max(0.0);
            if has_dir0 && s - s_prev > 0.25 {
                let p_prev = sample_polyline(pts, seg, proj, s_prev);
                let dx = p0[0] - p_prev[0];
                let dz = p0[2] - p_prev[2];
                let len = dx.hypot(dz);
                if len > 0.25 && (dir0_xz[0] * dx + dir0_xz[1] * dz) / len < PASSAGE_SHARP_TURN_COS {
                    return true;
                }
            }
        }
        if let Some(g) = geom {
            if g.point_distance([p0[0], p0[1] + 1.15, p0[2]], 1.0) < PASSAGE_CLEARANCE_M {
                return true;
            }
        }
        if s >= horizon_m - 1e-3 {
            break;
        }
        s = (s + 1.0).min(horizon_m);
    }
    false
}

/// Precomputed per-node safety predicates shared by candidate generators and MPC scoring.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CorridorSafetyEnvelope {
    pub in_passage: bool,
    pub door_leaf_ahead: bool,
    pub lintel_ahead: bool,
    pub popup_barrier_ahead: bool,
    pub near_interact_precision: bool,
    pub near_combat: bool,
    pub suppress_horiz_impulses: bool,
    pub ballistic_bj_blocked: bool,
    pub ballistic_roll_blocked: bool,
    pub local_clr: f32,
    pub ceil_h: f32,
    /// Minimum vertical ceiling clearance (m) along `0..5.8 m` forward along the corridor.
    pub arc_ceil_h: f32,
}

impl CorridorSafetyEnvelope {
    /// True when immediate ceiling, forward arc ceiling, or a doorway lintel ahead blocks flat `BulletJump`.
    #[inline]
    pub(crate) fn low_ceiling_for_flat_bj(&self) -> bool {
        self.lintel_ahead || self.ceil_h < BJ_MIN_CEIL_H_M || self.arc_ceil_h < BJ_ARC_CEIL_H_M
    }

    pub(crate) fn evaluate(
        pos: [f32; 3],
        desc: [f32; 3],
        dir_xz: [f32; 2],
        corridor: &NavigationCorridor,
        world: &TasWorldRef<'_>,
        cfg: &TasMpcConfig,
    ) -> Self {
        let local_clr = TasPhysics::sample_clearance(pos, world);
        let pts = corridor.pts();
        let proj_opt = (pts.len() >= 2).then(|| project_polyline(pts, pos));
        let (ceil_h, arc_ceil_h) = world.geom.map_or((6.5, 6.5), |g| {
            let probe = |x: f32, base_y: f32, z: f32| {
                let y0 = base_y + 0.5;
                let y1 = base_y + 6.5;
                g.raycast([x, y0, z], [x, y1, z])
                    .map_or(6.5, |t| 0.5 + 6.0 * t)
            };
            let c0 = probe(pos[0], pos[1], pos[2]);
            let c1 = probe(pos[0] + dir_xz[0] * 1.1, pos[1], pos[2] + dir_xz[1] * 1.1);
            let immediate = c0.min(c1);
            let mut arc = immediate;
            let mut prev_chest = [pos[0], pos[1] + 1.15, pos[2]];
            for &dist in &[2.4f32, 4.0, 5.8] {
                let p0 = if let Some((seg, proj)) = proj_opt {
                    sample_polyline(pts, seg, proj, dist)
                } else {
                    [
                        pos[0] + dir_xz[0] * dist,
                        pos[1],
                        pos[2] + dir_xz[1] * dist,
                    ]
                };
                let next_chest = [p0[0], p0[1].max(pos[1]) + 1.15, p0[2]];
                // Stop forward ceiling sampling at solid walls so we never probe into adjacent rooms.
                if g.raycast(prev_chest, next_chest).is_some() {
                    break;
                }
                prev_chest = next_chest;
                let ref_y = p0[1].max(pos[1]);
                arc = arc.min(probe(p0[0], ref_y, p0[2]));
            }
            (immediate, arc)
        });

        let door_leaf_ahead = dynamic_obstacle_ahead(
            pos,
            desc,
            world,
            1.0,
            DOOR_LEAF_LOOKAHEAD_M,
            0.55,
            0.25,
            |d| d.kind == DynamicObstacleKind::DoorLeaf && (d.hi[1] - d.lo[1]) >= DOOR_LEAF_MIN_HEIGHT_M,
        );

        let popup_barrier_ahead = dynamic_obstacle_ahead(
            pos,
            desc,
            world,
            0.75,
            POPUP_BARRIER_VAULT_DIST_M,
            POPUP_BARRIER_AABB_PAD_M,
            0.15,
            |d| d.kind == DynamicObstacleKind::PopUpBarrier,
        );

        let dir_near = corridor.descent_dir_los_range(pos, world.geom, 2.5);
        let dir_far = corridor.descent_dir_los_range(pos, world.geom, 6.0);
        let nl = dir_near[0].hypot(dir_near[2]);
        let fl = dir_far[0].hypot(dir_far[2]);
        let sharp_turn = nl > 1e-3
            && fl > 1e-3
            && ((dir_near[0] * dir_far[0] + dir_near[2] * dir_far[2]) / (nl * fl))
                < PASSAGE_SHARP_TURN_COS;
        let tight_static = !sharp_turn
            && !door_leaf_ahead
            && world.geom.is_some_and(|g| {
                let pts = corridor.pts();
                let proj_opt = (pts.len() >= 2).then(|| project_polyline(pts, pos));
                [1.5f32, 3.0, 4.5, 5.8].iter().any(|&dist| {
                    let p0 = if let Some((seg, proj)) = proj_opt {
                        sample_polyline(pts, seg, proj, dist)
                    } else {
                        [
                            pos[0] + dir_near[0] * dist,
                            pos[1] + dir_near[1] * dist,
                            pos[2] + dir_near[2] * dist,
                        ]
                    };
                    g.point_distance([p0[0], p0[1] + 1.15, p0[2]], 1.0) < PASSAGE_CLEARANCE_M
                })
            });
        let in_passage = sharp_turn || tight_static || door_leaf_ahead;
        let ballistic_roll_blocked = in_passage
            || corridor_hazard_in_band(pos, dir_near, corridor, world.geom, 1.5, ROLL_CARRY_HORIZON_M);
        let ballistic_bj_blocked = ballistic_roll_blocked
            || corridor_hazard_in_band(
                pos,
                dir_near,
                corridor,
                world.geom,
                ROLL_CARRY_HORIZON_M,
                BJ_CARRY_HORIZON_M,
            );

        let lintel_ahead = ceil_h >= LINTEL_MIN_CEIL_H_M
            && world.geom.is_some_and(|g| {
                let check_lintel = |ray_h: f32| -> bool {
                    let ha = [pos[0], pos[1] + ray_h, pos[2]];
                    let hb = [
                        pos[0] + dir_xz[0] * LINTEL_LOOKAHEAD_M,
                        pos[1] + ray_h,
                        pos[2] + dir_xz[1] * LINTEL_LOOKAHEAD_M,
                    ];
                    let Some((t_hi, n)) = g.raycast_normal(ha, hb) else {
                        return false;
                    };
                    let d_hi = t_hi * LINTEL_LOOKAHEAD_M;
                    // Ignore upward-facing ramps/floors (`n[1] >= 0.50`), but catch both vertical
                    // doorway headers and downward-facing vaulted arches/sloped ceilings (`n[1] < 0.50`).
                    if d_hi < 1.5 || n[1] >= 0.50 {
                        return false;
                    }
                    let ca = [pos[0], pos[1] + 1.15, pos[2]];
                    let cb = [
                        pos[0] + dir_xz[0] * (d_hi + 0.6),
                        pos[1] + 1.15,
                        pos[2] + dir_xz[1] * (d_hi + 0.6),
                    ];
                    g.raycast(ca, cb).is_none()
                };
                check_lintel(LINTEL_RAY_HEIGHT_M)
                    || (ceil_h >= 3.8 && check_lintel(LINTEL_HIGH_RAY_HEIGHT_M))
            });

        let near_interact_precision = cfg.interact_stop.is_some_and(|stop| {
            (stop[1] - pos[1]) <= INTERACT_SAME_FLOOR_DY_M
                && (pos[1] - stop[1]) <= 4.5
                && d3(pos, stop) <= INTERACT_PRECISION_DIST_M
        });
        let near_combat = is_near_combat(pos, cfg.combat_stop, world.geom);
        let suppress_horiz_impulses =
            near_interact_precision || cfg.suppress_ballistic_impulse || in_passage;

        Self {
            in_passage,
            door_leaf_ahead,
            lintel_ahead,
            popup_barrier_ahead,
            near_interact_precision,
            near_combat,
            suppress_horiz_impulses,
            ballistic_bj_blocked,
            ballistic_roll_blocked,
            local_clr,
            ceil_h,
            arc_ceil_h,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abilities::AbilityBuildParams;
    use crate::mpc::plan_mpc_with_reachability;
    use crate::physics::TasPhysics;
    use crate::planners::{default_parkour_reachability, generate_for_medium};
    use crate::state::{AgentState, MovementProfile, TasAction};
    use wf_spatial::landscape::LandscapeGeometryBuilder;
    use wf_spatial::physx::{DynamicObstacle, DynamicObstacleKind};

    #[test]
    fn door_leaf_threshold_is_consistent_between_envelope_generators_and_mpc() {
        let mut b = LandscapeGeometryBuilder::new();
        b.add_static_box([-6.0, -0.5, -2.0], [6.0, 0.0, 18.0]);
        let geom = b.build();
        let door_leaf = DynamicObstacle {
            lo: [-1.2, 0.0, 4.4],
            hi: [1.2, 2.6, 4.7],
            kind: DynamicObstacleKind::DoorLeaf,
            pose: None,
            shape: None,
        };
        let goal = [0.0, 0.0, 14.0];
        let af = NavigationCorridor::from_pts(
            vec![[0.0, 0.0, 0.0], [0.0, 0.0, 4.5], goal],
            goal,
            MovementProfile::UniversalParkour,
            0,
        );
        let world = TasWorldRef {
            geom: Some(&geom),
            dynamics: std::slice::from_ref(&door_leaf),
            pits: &[],
        };
        let cfg = TasMpcConfig::default();
        let env = CorridorSafetyEnvelope::evaluate([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0], &af, &world, &cfg);
        assert!(env.door_leaf_ahead, "DoorLeaf at 4.5 m must set door_leaf_ahead");
        assert!(env.in_passage, "DoorLeaf at 4.5 m must set in_passage");

        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let mut cands = Vec::new();
        generate_for_medium(
            &st,
            MovementProfile::UniversalParkour,
            &AbilityBuildParams::default(),
            &af,
            &world,
            &cfg,
            0.35,
            true,
            &mut cands,
        );
        assert!(
            !cands.iter().any(|a| matches!(a, TasAction::BulletJump { .. })),
            "ground generator must use same 6.0 m DoorLeaf threshold and suppress BulletJump; got {cands:?}"
        );

        let plan = plan_mpc_with_reachability(
            &st,
            MovementProfile::UniversalParkour,
            &TasPhysics::default(),
            &af,
            &world,
            None,
            &cfg,
            default_parkour_reachability(),
        );
        assert!(
            matches!(plan.action, TasAction::Sprint { .. } | TasAction::Slide { .. }),
            "MPC must agree with generator and choose Sprint/Slide before DoorLeaf; got {:?}",
            plan.action
        );
    }

    #[test]
    fn lintel_2_4m_threshold_suppresses_flat_bullet_jump_consistently() {
        let mut b = LandscapeGeometryBuilder::new();
        b.add_static_box([-4.0, -0.5, -2.0], [4.0, 0.0, 24.0]);
        b.add_static_box([-4.0, 2.4, 6.0], [4.0, 5.0, 7.0]);
        let geom = b.build();
        let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
        let goal = [0.0, 0.0, 20.0];
        let af = NavigationCorridor::from_pts(
            vec![[0.0, 0.0, 0.0], goal],
            goal,
            MovementProfile::UniversalParkour,
            0,
        );
        let cfg = TasMpcConfig::default();
        let env = CorridorSafetyEnvelope::evaluate([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0], &af, &world, &cfg);
        assert!(env.lintel_ahead, "2.4 m doorway lintel 6 m ahead must set lintel_ahead");

        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let mut cands = Vec::new();
        generate_for_medium(
            &st,
            MovementProfile::UniversalParkour,
            &AbilityBuildParams::default(),
            &af,
            &world,
            &cfg,
            0.35,
            true,
            &mut cands,
        );
        assert!(
            !cands.iter().any(|a| matches!(a, TasAction::BulletJump { .. })),
            "ground generator must suppress flat BulletJump before 2.4 m lintel; got {cands:?}"
        );
    }

    #[test]
    fn interact_stop_precision_threshold_is_consistent_at_14_5m_and_beyond() {
        let mut b = LandscapeGeometryBuilder::new();
        b.add_static_box([-10.0, -0.5, -2.0], [10.0, 0.0, 26.0]);
        let geom = b.build();
        let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };

        // 12.0 m: inside unified 14.5 m interact_stop precision zone (previously drifted 10.0 vs 10.5 vs 14.5 m).
        let stop_near = [0.0, 0.0, 12.0];
        let af_near = NavigationCorridor::from_pts(
            vec![[0.0, 0.0, 0.0], stop_near],
            stop_near,
            MovementProfile::UniversalParkour,
            0,
        );
        let cfg_near = TasMpcConfig { interact_stop: Some(stop_near), ..TasMpcConfig::default() };
        let env_near = CorridorSafetyEnvelope::evaluate([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0], &af_near, &world, &cfg_near);
        assert!(env_near.near_interact_precision, "12.0 m must be inside 14.5 m interact precision zone");
        assert!(env_near.suppress_horiz_impulses, "interact precision zone must set suppress_horiz_impulses");

        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let plan_near = plan_mpc_with_reachability(
            &st,
            MovementProfile::UniversalParkour,
            &TasPhysics::default(),
            &af_near,
            &world,
            None,
            &cfg_near,
            default_parkour_reachability(),
        );
        assert!(
            !matches!(
                plan_near.action,
                TasAction::BulletJump { .. } | TasAction::GroundRoll { .. }
            ),
            "12.0 m interact_stop must suppress ballistic impulses in MPC; got {:?}",
            plan_near.action
        );

        // 16.5 m: outside unified 14.5 m interact_stop precision zone.
        let stop_far = [0.0, 0.0, 16.5];
        let af_far = NavigationCorridor::from_pts(
            vec![[0.0, 0.0, 0.0], stop_far],
            stop_far,
            MovementProfile::UniversalParkour,
            0,
        );
        let cfg_far = TasMpcConfig { interact_stop: Some(stop_far), ..TasMpcConfig::default() };
        let env_far = CorridorSafetyEnvelope::evaluate([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0], &af_far, &world, &cfg_far);
        assert!(!env_far.near_interact_precision, "16.5 m must be outside 14.5 m interact precision zone");
        let mut cands_far = Vec::new();
        generate_for_medium(
            &st,
            MovementProfile::UniversalParkour,
            &AbilityBuildParams::default(),
            &af_far,
            &world,
            &cfg_far,
            0.35,
            true,
            &mut cands_far,
        );
        assert!(
            cands_far.iter().any(|a| matches!(a, TasAction::BulletJump { .. })),
            "16.5 m interact_stop outside 14.5 m zone must allow BulletJump consistently; got {cands_far:?}"
        );
    }

    #[test]
    fn popup_barrier_narrow_passage_sharp_turn_and_combat_stop_envelope() {
        // 1. PopUpBarrier within 2.5 m ahead.
        let mut b = LandscapeGeometryBuilder::new();
        b.add_static_box([-6.0, -0.5, -2.0], [6.0, 0.0, 18.0]);
        let geom = b.build();
        let barrier = DynamicObstacle {
            lo: [-1.0, 0.0, 1.8],
            hi: [1.0, 1.1, 2.2],
            kind: DynamicObstacleKind::PopUpBarrier,
            pose: None,
            shape: None,
        };
        let af = NavigationCorridor::from_pts(
            vec![[0.0, 0.0, 0.0], [0.0, 0.0, 14.0]],
            [0.0, 0.0, 14.0],
            MovementProfile::UniversalParkour,
            0,
        );
        let world_barrier = TasWorldRef {
            geom: Some(&geom),
            dynamics: std::slice::from_ref(&barrier),
            pits: &[],
        };
        let cfg = TasMpcConfig::default();
        let env_barrier = CorridorSafetyEnvelope::evaluate([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0], &af, &world_barrier, &cfg);
        assert!(env_barrier.popup_barrier_ahead, "PopUpBarrier at 2.0 m must set popup_barrier_ahead");

        // 2. Narrow static passage (< 0.70 m clearance) ahead.
        let mut b_narrow = LandscapeGeometryBuilder::new();
        b_narrow.add_static_box([-4.0, -0.5, -2.0], [4.0, 0.0, 14.0]);
        b_narrow.add_static_box([-4.0, 0.0, 2.8], [-0.60, 3.5, 3.2]);
        b_narrow.add_static_box([0.60, 0.0, 2.8], [4.0, 3.5, 3.2]);
        let geom_narrow = b_narrow.build();
        let world_narrow = TasWorldRef { geom: Some(&geom_narrow), dynamics: &[], pits: &[] };
        let env_narrow = CorridorSafetyEnvelope::evaluate([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0], &af, &world_narrow, &cfg);
        assert!(env_narrow.in_passage, "0.60 m clearance doorway ahead must set in_passage");

        // 3. Sharp 90 deg corridor turn within 6 m.
        let af_turn = NavigationCorridor::from_pts(
            vec![[0.0, 0.0, 0.0], [0.0, 0.0, 3.0], [10.0, 0.0, 3.0]],
            [10.0, 0.0, 3.0],
            MovementProfile::UniversalParkour,
            0,
        );
        let world_open = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
        let env_turn = CorridorSafetyEnvelope::evaluate([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0], &af_turn, &world_open, &cfg);
        assert!(env_turn.in_passage, "90 deg turn within 6 m must set in_passage");

        // 4. Combat stop within shooting reach on same floor.
        let cfg_combat = TasMpcConfig { combat_stop: Some([0.0, 0.0, 8.0]), ..TasMpcConfig::default() };
        let env_combat = CorridorSafetyEnvelope::evaluate([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0], &af, &world_open, &cfg_combat);
        assert!(env_combat.near_combat, "same-floor combat_stop at 8 m must set near_combat");
    }

    #[test]
    fn carry_horizon_separates_roll_6_5m_and_bj_13m_bands() {
        let mut b = LandscapeGeometryBuilder::new();
        b.add_static_box([-6.0, -0.5, -2.0], [26.0, 0.0, 26.0]);
        let geom = b.build();
        let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
        let cfg = TasMpcConfig::default();

        // 10 m corner: inside 13 m BJ carry horizon, outside 6.5 m Roll carry horizon.
        let af_10m = NavigationCorridor::from_pts(
            vec![[0.0, 0.0, 0.0], [0.0, 0.0, 10.0], [20.0, 0.0, 10.0]],
            [20.0, 0.0, 10.0],
            MovementProfile::UniversalParkour,
            0,
        );
        let env_10m = CorridorSafetyEnvelope::evaluate([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0], &af_10m, &world, &cfg);
        assert!(env_10m.ballistic_bj_blocked, "10 m corner must set ballistic_bj_blocked");
        assert!(!env_10m.ballistic_roll_blocked, "10 m corner must NOT set ballistic_roll_blocked");

        // 6.2 m corner: inside both 6.5 m Roll and 13 m BJ carry horizons.
        let af_6m = NavigationCorridor::from_pts(
            vec![[0.0, 0.0, 0.0], [0.0, 0.0, 6.2], [20.0, 0.0, 6.2]],
            [20.0, 0.0, 6.2],
            MovementProfile::UniversalParkour,
            0,
        );
        let env_6m = CorridorSafetyEnvelope::evaluate([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0], &af_6m, &world, &cfg);
        assert!(env_6m.ballistic_roll_blocked, "6.2 m corner must set ballistic_roll_blocked");
        assert!(env_6m.ballistic_bj_blocked, "6.2 m corner must set ballistic_bj_blocked");

        // 16 m corner: outside both carry horizons.
        let af_16m = NavigationCorridor::from_pts(
            vec![[0.0, 0.0, 0.0], [0.0, 0.0, 16.0], [26.0, 0.0, 16.0]],
            [26.0, 0.0, 16.0],
            MovementProfile::UniversalParkour,
            0,
        );
        let env_16m = CorridorSafetyEnvelope::evaluate([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0], &af_16m, &world, &cfg);
        assert!(!env_16m.ballistic_roll_blocked, "16 m corner must not block Roll");
        assert!(!env_16m.ballistic_bj_blocked, "16 m corner must not block BJ");
    }

    #[test]
    fn low_ceiling_and_forward_overhang_suppress_flat_bj_double_jump_and_wall_hop() {
        let cfg = TasMpcConfig::default();
        let goal = [0.0, 0.0, 18.0];
        let af = NavigationCorridor::from_pts(
            vec![[0.0, 0.0, 0.0], goal],
            goal,
            MovementProfile::UniversalParkour,
            0,
        );

        // 1. Directly under a 2.5 m ceiling with a low 0.7 m curb ahead (`low_railing` must NOT bypass ceiling!).
        let mut b1 = LandscapeGeometryBuilder::new();
        b1.add_static_box([-4.0, -0.5, -2.0], [4.0, 0.0, 22.0]);
        b1.add_static_box([-4.0, 2.5, -2.0], [4.0, 3.0, 22.0]);
        b1.add_static_box([-4.0, 0.0, 1.0], [4.0, 0.7, 1.2]);
        let g1 = b1.build();
        let w1 = TasWorldRef { geom: Some(&g1), dynamics: &[], pits: &[] };
        let env1 = CorridorSafetyEnvelope::evaluate([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0], &af, &w1, &cfg);
        assert!(env1.low_ceiling_for_flat_bj(), "2.5 m overhead ceiling must block flat BJ");
        let st_g1 = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let mut cands1 = Vec::new();
        generate_for_medium(&st_g1, MovementProfile::UniversalParkour, &AbilityBuildParams::default(), &af, &w1, &cfg, 0.35, true, &mut cands1);
        assert!(
            !cands1.iter().any(|a| matches!(a, TasAction::BulletJump { .. })),
            "2.5 m ceiling must suppress BulletJump even with low curb ahead; got {cands1:?}"
        );

        // 2. Standing in a 6 m hall with a 2.7 m ceiling overhang 4 m ahead -> `arc_ceil_h` catches it.
        let mut b2 = LandscapeGeometryBuilder::new();
        b2.add_static_box([-4.0, -0.5, -2.0], [4.0, 0.0, 22.0]);
        b2.add_static_box([-4.0, 2.7, 3.5], [4.0, 4.0, 10.0]);
        let g2 = b2.build();
        let w2 = TasWorldRef { geom: Some(&g2), dynamics: &[], pits: &[] };
        let env2 = CorridorSafetyEnvelope::evaluate([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0], &af, &w2, &cfg);
        assert!(env2.ceil_h > 5.0 && env2.arc_ceil_h <= 2.75, "arc_ceil_h must detect 2.7 m overhang 4 m ahead: ceil={} arc={}", env2.ceil_h, env2.arc_ceil_h);
        assert!(env2.low_ceiling_for_flat_bj());
        let mut cands2 = Vec::new();
        generate_for_medium(&st_g1, MovementProfile::UniversalParkour, &AbilityBuildParams::default(), &af, &w2, &cfg, 0.35, true, &mut cands2);
        assert!(
            !cands2.iter().any(|a| matches!(a, TasAction::BulletJump { .. })),
            "forward 2.7 m overhang at 4 m must suppress flat BulletJump; got {cands2:?}"
        );

        // 3. Airborne under 1.72 m ceiling next to a wall (Hotspot #4 repro): suppress DoubleJump and WallHop.
        let mut b3 = LandscapeGeometryBuilder::new();
        b3.add_static_box([-4.0, -0.5, -2.0], [4.0, 0.0, 22.0]);
        b3.add_static_box([-4.0, 2.22, -2.0], [4.0, 3.0, 22.0]); // 1.72 m above airborne pos y=0.5
        b3.add_static_box([0.8, 0.0, -2.0], [1.4, 3.0, 22.0]);   // adjacent wall for WallHop
        let g3 = b3.build();
        let w3 = TasWorldRef { geom: Some(&g3), dynamics: &[], pits: &[] };
        let mut st_air = AgentState::new_grounded([0.0, 0.5, 0.0]);
        st_air.grounded = false;
        st_air.vel = [0.0, 0.5, 4.0];
        st_air.air_jumps = 1;
        let climb_goal = [0.0, 4.0, 6.0];
        let af_climb = NavigationCorridor::from_pts(
            vec![[0.0, 0.5, 0.0], climb_goal],
            climb_goal,
            MovementProfile::UniversalParkour,
            0,
        );
        let mut cands3 = Vec::new();
        generate_for_medium(&st_air, MovementProfile::UniversalParkour, &AbilityBuildParams::default(), &af_climb, &w3, &cfg, 0.35, true, &mut cands3);
        assert!(
            !cands3.iter().any(|a| matches!(a, TasAction::DoubleJump { .. } | TasAction::BrakeDoubleJump | TasAction::WallHop { .. })),
            "1.72 m overhead ceiling must suppress DoubleJump, BrakeDoubleJump, and WallHop; got {cands3:?}"
        );
    }

    #[test]
    fn lintel_3_2m_orokin_doorway_suppresses_flat_bullet_jump() {
        // Repro of `tas_1796576907391` t=77.33s: 6 m hall narrowing to a 3.2 m tall Orokin
        // doorway header 11.4 m ahead (previously missed by the single 2.55 m lintel ray).
        let mut b = LandscapeGeometryBuilder::new();
        b.add_static_box([-4.0, -0.5, -2.0], [4.0, 0.0, 24.0]);
        b.add_static_box([-4.0, 6.0, -2.0], [4.0, 6.5, 24.0]);
        b.add_static_box([-4.0, 3.2, 11.0], [4.0, 6.0, 12.0]);
        let geom = b.build();
        let world = TasWorldRef { geom: Some(&geom), dynamics: &[], pits: &[] };
        let goal = [0.0, 0.0, 20.0];
        let af = NavigationCorridor::from_pts(
            vec![[0.0, 0.0, 0.0], goal],
            goal,
            MovementProfile::UniversalParkour,
            0,
        );
        let cfg = TasMpcConfig::default();
        let env = CorridorSafetyEnvelope::evaluate([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0], &af, &world, &cfg);
        assert!(env.lintel_ahead, "3.2 m Orokin doorway header 11 m ahead must set lintel_ahead");

        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let mut cands = Vec::new();
        generate_for_medium(&st, MovementProfile::UniversalParkour, &AbilityBuildParams::default(), &af, &world, &cfg, 0.35, true, &mut cands);
        assert!(
            !cands.iter().any(|a| matches!(a, TasAction::BulletJump { .. })),
            "3.2 m Orokin doorway header must suppress flat BulletJump; got {cands:?}"
        );
    }
}

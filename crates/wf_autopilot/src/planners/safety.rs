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
/// Unified lookahead distance (m) for dynamic `DoorLeaf` obstacles.
pub(crate) const DOOR_LEAF_LOOKAHEAD_M: f32 = 6.0;
/// Minimum height (m) for a `DoorLeaf` obstacle to count as a doorway leaf.
pub(crate) const DOOR_LEAF_MIN_HEIGHT_M: f32 = 1.2;
/// Lookahead distance (m) for `2.4 m` overhead doorway lintel detection.
pub(crate) const LINTEL_LOOKAHEAD_M: f32 = 12.5;
/// Ray height (m) above feet for detecting `2.4 m` doorway lintel faces.
pub(crate) const LINTEL_RAY_HEIGHT_M: f32 = 2.55;
/// Minimum local ceiling height (m) for tall-hall-to-2.4m-lintel transition check.
pub(crate) const LINTEL_MIN_CEIL_H_M: f32 = 3.2;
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
    pub local_clr: f32,
    pub ceil_h: f32,
}

impl CorridorSafetyEnvelope {
    pub(crate) fn evaluate(
        pos: [f32; 3],
        desc: [f32; 3],
        dir_xz: [f32; 2],
        corridor: &NavigationCorridor,
        world: &TasWorldRef<'_>,
        cfg: &TasMpcConfig,
    ) -> Self {
        let local_clr = TasPhysics::sample_clearance(pos, world);
        let ceil_h = world.geom.map_or(6.5, |g| {
            let probe = |x: f32, z: f32| {
                let y0 = pos[1] + 0.5;
                let y1 = pos[1] + 6.5;
                g.raycast([x, y0, z], [x, y1, z])
                    .map_or(6.5, |t| 0.5 + 6.0 * t)
            };
            let c0 = probe(pos[0], pos[2]);
            let c1 = probe(pos[0] + dir_xz[0] * 1.1, pos[2] + dir_xz[1] * 1.1);
            c0.min(c1)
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
                [1.5f32, 3.0, 4.5, 5.8].iter().any(|&dist| {
                    let p = [
                        pos[0] + dir_near[0] * dist,
                        pos[1] + dir_near[1] * dist + 1.15,
                        pos[2] + dir_near[2] * dist,
                    ];
                    g.point_distance(p, 1.0) < PASSAGE_CLEARANCE_M
                })
            });
        let in_passage = sharp_turn || tight_static || door_leaf_ahead;

        let lintel_ahead = ceil_h >= LINTEL_MIN_CEIL_H_M
            && world.geom.is_some_and(|g| {
                let ha = [pos[0], pos[1] + LINTEL_RAY_HEIGHT_M, pos[2]];
                let hb = [
                    pos[0] + dir_xz[0] * LINTEL_LOOKAHEAD_M,
                    pos[1] + LINTEL_RAY_HEIGHT_M,
                    pos[2] + dir_xz[1] * LINTEL_LOOKAHEAD_M,
                ];
                let Some((t_hi, n)) = g.raycast_normal(ha, hb) else {
                    return false;
                };
                let d_hi = t_hi * LINTEL_LOOKAHEAD_M;
                if d_hi < 1.5 || n[1].abs() >= 0.50 {
                    return false;
                }
                let ca = [pos[0], pos[1] + 1.15, pos[2]];
                let cb = [
                    pos[0] + dir_xz[0] * (d_hi + 0.6),
                    pos[1] + 1.15,
                    pos[2] + dir_xz[1] * (d_hi + 0.6),
                ];
                g.raycast(ca, cb).is_none()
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
            local_clr,
            ceil_h,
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
}

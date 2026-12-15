//! Integrated mid-flight combat evaluator (`TasCombat`).
//!
//! Pure, deterministic target selection and weapon policy evaluator using `wf_spatial::physx::Geometry`
//! (`Sight Geometry`) for line-of-sight checks. Zero Win32 calls.

use serde::{Deserialize, Serialize};
use wf_spatial::d3;
use wf_spatial::physx::Geometry;

use crate::state::MoveMode;

/// Standard Warframe camera/eye height above feet (meters).
pub const EYE_HEIGHT_M: f32 = 1.45;
/// Approximate Warframe weapon muzzle / chest height above feet (meters).
pub const MUZZLE_HEIGHT_M: f32 = 1.00;
/// Default melee engagement radius (meters).
pub const DEFAULT_MELEE_RANGE_M: f32 = 2.6;
/// Default forward distance to auto-break `DestructibleGrate` barriers (meters).
pub const DEFAULT_GRATE_RANGE_M: f32 = 15.0;
/// Lateral corridor half-width when testing whether a grate blocks the trajectory (meters).
const GRATE_CORRIDOR_HALF_W_M: f32 = 2.5;

/// Weapon trigger behavior.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FireMode {
    #[default]
    Auto,
    Semi,
    Burst,
    Charge,
}

/// Active weapon slot reported by memory vitals.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WeaponSlot {
    #[default]
    Primary,
    Secondary,
    Melee,
}

/// Ballistic and range profile of one ranged weapon slot.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WeaponSpec {
    pub fire_mode: FireMode,
    /// Projectile velocity in m/s (`0.0` or `>= 10_000.0` = hitscan, no velocity lead).
    pub proj_speed_m_s: f32,
    /// Maximum engagement range in meters.
    pub range_m: f32,
}

impl Default for WeaponSpec {
    fn default() -> Self {
        Self { fire_mode: FireMode::Auto, proj_speed_m_s: 0.0, range_m: 45.0 }
    }
}

/// Loadout rules governing which slots may fire, swap, or melee.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoadoutPolicy {
    pub allow_primary: bool,
    pub allow_secondary: bool,
    pub allow_melee: bool,
    pub primary: WeaponSpec,
    pub secondary: WeaponSpec,
    pub melee_range_m: f32,
    pub grate_range_m: f32,
}

impl Default for LoadoutPolicy {
    fn default() -> Self {
        Self {
            allow_primary: true,
            allow_secondary: true,
            allow_melee: false,
            primary: WeaponSpec::default(),
            secondary: WeaponSpec::default(),
            melee_range_m: DEFAULT_MELEE_RANGE_M,
            grate_range_m: DEFAULT_GRATE_RANGE_M,
        }
    }
}

impl LoadoutPolicy {
    pub fn spec_for(&self, slot: WeaponSlot) -> Option<WeaponSpec> {
        match slot {
            WeaponSlot::Primary if self.allow_primary => Some(self.primary),
            WeaponSlot::Secondary if self.allow_secondary => Some(self.secondary),
            _ => None,
        }
    }

    pub fn has_alternate_ranged(&self, active: WeaponSlot) -> bool {
        match active {
            WeaponSlot::Primary => self.allow_secondary,
            WeaponSlot::Secondary => self.allow_primary,
            WeaponSlot::Melee => self.allow_primary || self.allow_secondary,
        }
    }
}

/// Current weapon ammo state synced from memory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeaponState {
    pub active_slot: WeaponSlot,
    pub ammo_in_clip: u32,
    pub clip_size: u32,
    pub reserve_ammo: u32,
}

/// Priority class of a combat target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TargetKind {
    DestructibleGrate,
    CaptureTarget,
    /// High-priority support target (e.g. Arbitration Shield Drone shielding nearby enemies).
    PriorityEnemy { is_objective: bool },
    HostileEnemy { is_objective: bool },
    /// Destructible object yielding mission/loot drops when destroyed.
    DestructibleLoot,
}

/// Maximum number of tracked vulnerable hit locations per candidate (inline, zero-alloc).
pub const MAX_WEAKPOINTS: usize = 4;

/// A single vulnerable hit location on a target with its damage multiplier.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Weakpoint {
    pub pos: [f32; 3],
    pub multiplier: f32,
}

/// Single candidate entity evaluated by `TasCombat`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CombatCandidate {
    pub id: u64,
    pub kind: TargetKind,
    pub pos: [f32; 3],
    pub head: Option<[f32; 3]>,
    #[serde(default)]
    pub torso: Option<[f32; 3]>,
    pub weakpoints: [Option<Weakpoint>; MAX_WEAKPOINTS],
    pub vel: [f32; 3],
    pub alive: bool,
}

/// Per-tick snapshot fed into `TasCombat::evaluate`.
pub struct CombatEvalInput<'a> {
    pub player_pos: [f32; 3],
    pub player_vel: [f32; 3],
    /// Desired movement trajectory direction (world-space); falls back to `player_vel` if zero.
    pub move_dir: [f32; 3],
    pub mode: MoveMode,
    /// True while Wukong Cloud Walker (`[2]`) is active (non-weapon ghost flight).
    pub in_wukong_cloud: bool,
    pub sight_geom: Option<&'a Geometry>,
    /// Static world collision geometry (fences, railings, walls) for muzzle/eye occlusion.
    pub coll_geom: Option<&'a Geometry>,
    /// Camera line-of-sight mode: every ray starts at the camera and no body muzzle is checked
    /// (the game fires from the camera); `None` = player eye + muzzle.
    pub los_origin: Option<[f32; 3]>,
    pub weapon: WeaponState,
    pub candidates: &'a [CombatCandidate],
    /// True during Free Frames / between rooms when topping up a partial magazine is safe.
    pub allow_idle_reload: bool,
    /// When true, aim strictly at visible weakpoints with the highest damage multiplier (no body fallback).
    pub weakpoint_only: bool,
}

/// Concrete offensive action chosen by `TasCombat`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum CombatAction {
    #[default]
    None,
    Shoot {
        target_id: u64,
        kind: TargetKind,
        aim_point: [f32; 3],
        fire_mode: FireMode,
    },
    Melee {
        target_id: u64,
        kind: TargetKind,
        aim_point: [f32; 3],
    },
}

/// Output directive consumed by `TasInputArbiter`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CombatDirective {
    pub action: CombatAction,
    /// Request `[R]` reload during Free Frames.
    pub request_reload: bool,
    /// Request `[F]` weapon swap when active clip + reserve are both empty.
    pub request_weapon_swap: bool,
    /// True in non-weapon modes (`OperatorSling` / `WukongCloud`) ONLY when a mission target
    /// (`CaptureTarget`, objective `HostileEnemy`, or blocking `DestructibleGrate`) requires
    /// dropping back to Warframe weapons.
    pub need_warframe_weapons: bool,
}

/// Stateless/policy-driven mid-flight combat evaluator.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TasCombat {
    pub policy: LoadoutPolicy,
}

impl TasCombat {
    pub fn new(policy: LoadoutPolicy) -> Self {
        Self { policy }
    }

    /// Evaluates candidates in strict priority order:
    /// 1. `DestructibleGrate` blocking the next 15 m of trajectory (+ Sight LOS).
    /// 2. Alive `CaptureTarget` in weapon range (+ Sight LOS).
    /// 3. Alive `HostileEnemy` in weapon range (+ Sight LOS, objective enemies first, velocity-led head).
    pub fn evaluate(&self, inp: &CombatEvalInput<'_>) -> CombatDirective {
        let mut out = CombatDirective::default();
        let eye = [inp.player_pos[0], inp.player_pos[1] + EYE_HEIGHT_M, inp.player_pos[2]];
        let muzzle = [inp.player_pos[0], inp.player_pos[1] + MUZZLE_HEIGHT_M, inp.player_pos[2]];
        let los_eye = inp.los_origin.unwrap_or(eye);
        // Camera mode: the game fires from the camera, so the body muzzle is not checked at all.
        let muzzle = inp.los_origin.map_or(Some(muzzle), |_| None);
        let non_weapon_mode = inp.mode == MoveMode::OperatorSling || inp.in_wukong_cloud;

        let active_spec = self.policy.spec_for(inp.weapon.active_slot);
        let melee_cap = if self.policy.allow_melee { self.policy.melee_range_m } else { 0.0 };
        let max_range = active_spec
            .map(|s| s.range_m.max(melee_cap))
            .unwrap_or(melee_cap);

        let traj_dir = normalize3_or(inp.move_dir, inp.player_vel);

        // Select best candidate by (priority_rank, distance asc):
        // rank 0: DestructibleGrate blocking next grate_range_m
        // rank 1: CaptureTarget in range + LOS
        // rank 2: PriorityEnemy (e.g. Arbitration Shield Drone) in range + LOS
        // rank 3: HostileEnemy in range + LOS (closest enemy always targeted first)
        let mut best: Option<(u8, f32, &CombatCandidate, [f32; 3])> = None;

        for c in inp.candidates {
            if !c.alive {
                continue;
            }
            let base_aim = target_base_aim(c);
            let dist = d3(eye, base_aim);

            let rank = match c.kind {
                TargetKind::DestructibleGrate => {
                    if dist > self.policy.grate_range_m {
                        continue;
                    }
                    if !grate_blocks_trajectory(eye, base_aim, traj_dir, self.policy.grate_range_m) {
                        continue;
                    }
                    0u8
                }
                TargetKind::CaptureTarget => {
                    if dist > max_range {
                        continue;
                    }
                    1u8
                }
                TargetKind::PriorityEnemy { is_objective } => {
                    if non_weapon_mode && !is_objective {
                        continue;
                    }
                    if dist > max_range {
                        continue;
                    }
                    2u8
                }
                TargetKind::HostileEnemy { is_objective } => {
                    if non_weapon_mode && !is_objective {
                        continue;
                    }
                    if dist > max_range {
                        continue;
                    }
                    3u8
                }
                TargetKind::DestructibleLoot => {
                    if non_weapon_mode || dist > max_range {
                        continue;
                    }
                    3u8
                }
            };

            // Skip LOS raycast if a strictly better-ranked or closer same-rank candidate already exists.
            if let Some((best_rank, best_dist, _, _)) = best {
                if rank > best_rank || (rank == best_rank && dist >= best_dist + 0.5) {
                    continue;
                }
            }

            let clear_aim = if inp.weakpoint_only
                && !matches!(
                    c.kind,
                    TargetKind::DestructibleGrate | TargetKind::DestructibleLoot
                )
            {
                let Some(wp) = select_best_weakpoint(inp.sight_geom, inp.coll_geom, los_eye, muzzle, c) else {
                    continue;
                };
                wp.pos
            } else {
                // Multi-point LOS check (head + center-mass torso + low torso) from both eye and muzzle
                // so we neither skip enemies behind low cover nor fire into balcony railings/fences.
                let Some(pt) = select_clear_aim_point(
                    inp.sight_geom,
                    inp.coll_geom,
                    los_eye,
                    muzzle,
                    c,
                    base_aim,
                ) else {
                    continue;
                };
                pt
            };

            let aim_dist = d3(eye, clear_aim);
            if let Some((best_rank, best_dist, _, _)) = best {
                if rank == best_rank && aim_dist >= best_dist {
                    continue;
                }
            }

            let aim_point = match (c.kind, active_spec) {
                (TargetKind::DestructibleGrate | TargetKind::DestructibleLoot, _) => clear_aim,
                (_, Some(spec)) => lead_aim_point(clear_aim, c.vel, aim_dist, spec.proj_speed_m_s),
                (_, None) => clear_aim,
            };
            best = Some((rank, aim_dist, c, aim_point));
        }

        // Handle non-weapon mode rule (`OperatorSling` / `WukongCloud`).
        if non_weapon_mode {
            if let Some((rank, _, _, _)) = best {
                // Only ranks 0..=3 (DestructibleGrate, CaptureTarget, Objective Priority/HostileEnemy)
                // reach here because non-objective enemies were filtered above.
                debug_assert!(rank <= 3);
                out.need_warframe_weapons = true;
            }
            return out;
        }

        // Weapon ammo & forbidden-slot management (`[F]` swap out of forbidden melee or empty clip+reserve; `[R]` reload).
        let forbidden_active_slot = active_spec.is_none()
            && (inp.weapon.active_slot != WeaponSlot::Melee || !self.policy.allow_melee);
        let ranged_empty_total =
            active_spec.is_some() && inp.weapon.ammo_in_clip == 0 && inp.weapon.reserve_ammo == 0;
        if (forbidden_active_slot || ranged_empty_total) && self.policy.has_alternate_ranged(inp.weapon.active_slot) {
            out.request_weapon_swap = true;
        } else if active_spec.is_some() && inp.weapon.ammo_in_clip == 0 && inp.weapon.reserve_ammo > 0 {
            out.request_reload = true;
        }

        if let Some((_, dist, c, aim_point)) = best {
            if dist < self.policy.melee_range_m && self.policy.allow_melee {
                out.action = CombatAction::Melee { target_id: c.id, kind: c.kind, aim_point };
            } else if let Some(spec) = active_spec {
                if inp.weapon.ammo_in_clip > 0 && dist <= spec.range_m {
                    out.action = CombatAction::Shoot {
                        target_id: c.id,
                        kind: c.kind,
                        aim_point,
                        fire_mode: spec.fire_mode,
                    };
                } else if self.policy.allow_melee && dist <= self.policy.melee_range_m * 1.5 {
                    out.action = CombatAction::Melee { target_id: c.id, kind: c.kind, aim_point };
                }
            }
        } else if inp.allow_idle_reload
            && active_spec.is_some()
            && inp.weapon.clip_size > 0
            && inp.weapon.ammo_in_clip < inp.weapon.clip_size
            && inp.weapon.reserve_ammo > 0
        {
            out.request_reload = true;
        }

        out
    }
}

fn target_base_aim(c: &CombatCandidate) -> [f32; 3] {
    match c.kind {
        TargetKind::DestructibleGrate => c.pos,
        TargetKind::DestructibleLoot => c.head.unwrap_or(c.pos),
        TargetKind::CaptureTarget => c.head.unwrap_or([c.pos[0], c.pos[1] + 1.50, c.pos[2]]),
        TargetKind::PriorityEnemy { .. } | TargetKind::HostileEnemy { .. } => c
            .head
            .or_else(|| c.weakpoints.iter().flatten().next().map(|w| w.pos))
            .unwrap_or([c.pos[0], c.pos[1] + 1.55, c.pos[2]]),
    }
}

fn lead_aim_point(base: [f32; 3], vel: [f32; 3], dist: f32, proj_speed_m_s: f32) -> [f32; 3] {
    if !proj_speed_m_s.is_finite() || proj_speed_m_s <= 1.0 || proj_speed_m_s >= 10_000.0 {
        return base;
    }
    let tof = (dist / proj_speed_m_s).clamp(0.0, 1.5);
    [base[0] + vel[0] * tof, base[1] + vel[1] * tof, base[2] + vel[2] * tof]
}

fn grate_blocks_trajectory(eye: [f32; 3], grate: [f32; 3], dir: Option<[f32; 3]>, max_range: f32) -> bool {
    let Some(d) = dir else {
        return true;
    };
    let to = [grate[0] - eye[0], grate[1] - eye[1], grate[2] - eye[2]];
    let along = to[0] * d[0] + to[1] * d[1] + to[2] * d[2];
    if along <= 0.0 || along > max_range {
        return false;
    }
    let px = to[0] - d[0] * along;
    let py = to[1] - d[1] * along;
    let pz = to[2] - d[2] * along;
    (px * px + py * py + pz * pz).sqrt() <= GRATE_CORRIDOR_HALF_W_M
}

fn los_clear(
    sight_geom: Option<&Geometry>,
    coll_geom: Option<&Geometry>,
    kind: TargetKind,
    eye: [f32; 3],
    muzzle: Option<[f32; 3]>,
    target: [f32; 3],
) -> bool {
    if sight_geom.is_some_and(|g| g.blocked(eye, target)) {
        return false;
    }
    // DestructibleGrate/DestructibleLoot may have a collider around their own center; only check
    // coll_geom (eye + muzzle rays) for live targets so fences/railings below eye level block fire.
    if !matches!(kind, TargetKind::DestructibleGrate | TargetKind::DestructibleLoot)
        && coll_geom.is_some_and(|g| {
            g.blocked(eye, target) || muzzle.is_some_and(|m| g.blocked(m, target))
        })
    {
        return false;
    }
    true
}

fn select_best_weakpoint(
    sight_geom: Option<&Geometry>,
    coll_geom: Option<&Geometry>,
    eye: [f32; 3],
    muzzle: Option<[f32; 3]>,
    c: &CombatCandidate,
) -> Option<Weakpoint> {
    let mut best: Option<(Weakpoint, f32)> = None;
    let mut has_explicit = false;
    for wp in c.weakpoints.into_iter().flatten() {
        has_explicit = true;
        if !wp.multiplier.is_finite() || wp.multiplier <= 1.0 {
            continue;
        }
        if !los_clear(sight_geom, coll_geom, c.kind, eye, muzzle, wp.pos) {
            continue;
        }
        let dist = d3(eye, wp.pos);
        let better = match best {
            None => true,
            Some((b, b_dist)) => {
                wp.multiplier > b.multiplier + 1e-3
                    || ((wp.multiplier - b.multiplier).abs() <= 1e-3 && dist < b_dist)
            }
        };
        if better {
            best = Some((wp, dist));
        }
    }
    if best.is_some() || has_explicit {
        return best.map(|(wp, _)| wp);
    }
    // Legacy fallback when caller only populated `head` without `weakpoints`.
    c.head
        .filter(|&h| los_clear(sight_geom, coll_geom, c.kind, eye, muzzle, h))
        .map(|pos| Weakpoint { pos, multiplier: 2.0 })
}

fn select_clear_aim_point(
    sight_geom: Option<&Geometry>,
    coll_geom: Option<&Geometry>,
    eye: [f32; 3],
    muzzle: Option<[f32; 3]>,
    c: &CombatCandidate,
    base_aim: [f32; 3],
) -> Option<[f32; 3]> {
    if los_clear(sight_geom, coll_geom, c.kind, eye, muzzle, base_aim) {
        return Some(base_aim);
    }
    if matches!(c.kind, TargetKind::DestructibleGrate | TargetKind::DestructibleLoot) {
        return None;
    }
    if let Some(torso) = c.torso {
        if los_clear(sight_geom, coll_geom, c.kind, eye, muzzle, torso) {
            return Some(torso);
        }
    }
    // Scale body fallbacks to the enemy's live posture so occluded heads on crawling/bent enemies
    // never jump up to standing chest height (+1.40 m) in empty air.
    let fallbacks = if c.head.is_some() {
        let lerp = |t: f32| {
            [
                c.pos[0] + (base_aim[0] - c.pos[0]) * t,
                c.pos[1] + (base_aim[1] - c.pos[1]) * t,
                c.pos[2] + (base_aim[2] - c.pos[2]) * t,
            ]
        };
        [lerp(0.65), lerp(0.40)]
    } else {
        [
            [c.pos[0], c.pos[1] + 1.40, c.pos[2]],
            [c.pos[0], c.pos[1] + 1.20, c.pos[2]],
        ]
    };
    fallbacks
        .into_iter()
        .find(|&pt| los_clear(sight_geom, coll_geom, c.kind, eye, muzzle, pt))
}

fn normalize3_or(primary: [f32; 3], fallback: [f32; 3]) -> Option<[f32; 3]> {
    for v in [primary, fallback] {
        let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if n > 1e-3 && n.is_finite() {
            return Some([v[0] / n, v[1] / n, v[2] / n]);
        }
    }
    None
}

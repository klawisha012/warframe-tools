//! Unified Off-Mesh Link domain types (Parkour Links, teleports, elevators, Interactive Barriers).

use serde::{Deserialize, Serialize};
use crate::physics::{Body, Floor, PhysicsModel, K_CTRL, K_SHIFT, K_SPACE, K_W};
use crate::physx::{Capsule, Geometry};

/// Canonical Off-Mesh Link classification (GLOSSARY.md).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OffMeshKind {
    /// Synthetic 3D Warframe parkour maneuver (drop-down, balcony climb, window pass-through, air bridge).
    Parkour,
    /// Zero-distance teleport transition (portal/zip/pad).
    Teleport,
    /// Vertical elevator or platform transition.
    Elevator,
    /// Interactive barrier passage (destructible grate or console-activated door).
    InteractiveBarrier,
}

/// Maneuver chain for a ballistically validated Parkour Link (ADR-0013), ordered fastest-first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ParkourManeuver {
    Drop,
    BulletJump,
    BulletJumpAirRoll,
    BulletJumpDoubleJump,
    BulletJumpDoubleJumpAirRoll,
}

impl ParkourManeuver {
    pub fn to_u8(self) -> u8 {
        match self {
            Self::Drop => 0,
            Self::BulletJump => 1,
            Self::BulletJumpAirRoll => 2,
            Self::BulletJumpDoubleJump => 3,
            Self::BulletJumpDoubleJumpAirRoll => 4,
        }
    }

    pub fn from_u8(v: u8) -> Option<Self> {
        Some(match v {
            0 => Self::Drop,
            1 => Self::BulletJump,
            2 => Self::BulletJumpAirRoll,
            3 => Self::BulletJumpDoubleJump,
            4 => Self::BulletJumpDoubleJumpAirRoll,
            _ => return None,
        })
    }

    pub fn has_double_jump(self) -> bool {
        matches!(self, Self::BulletJumpDoubleJump | Self::BulletJumpDoubleJumpAirRoll)
    }

    pub fn has_air_roll(self) -> bool {
        matches!(self, Self::BulletJumpAirRoll | Self::BulletJumpDoubleJumpAirRoll)
    }
}

/// Ballistically validated launch plan stored on a Parkour Link (ADR-0013).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BallisticPlan {
    pub maneuver: ParkourManeuver,
    /// Launch yaw in radians (`atan2(dx, dz)`, matching `PhysicsModel::step`).
    pub launch_yaw: f32,
    /// Launch pitch in radians (+ up).
    pub launch_pitch: f32,
    /// Optional mid-air redirect time (s) when launching at a lateral ±yaw offset around an obstacle.
    #[serde(default)]
    pub redirect_t: Option<f32>,
    /// Simulated flight duration from Takeoff Point to landing node (s).
    pub flight_time_s: f32,
}

impl BallisticPlan {
    /// A* edge weight in meters-equivalent: true maneuver time × sprint speed + small risk margin,
    /// clamped to `>= dist_3d + 0.5` so the 3D Euclidean A* heuristic stays admissible.
    pub fn edge_cost(self, dist_3d: f32, rise: f32, sprint_speed: f32) -> f32 {
        let risk = match self.maneuver {
            ParkourManeuver::Drop => 1.2,
            ParkourManeuver::BulletJump => 2.0,
            ParkourManeuver::BulletJumpAirRoll => 2.6,
            ParkourManeuver::BulletJumpDoubleJump => 3.2,
            ParkourManeuver::BulletJumpDoubleJumpAirRoll => 3.8,
        } + if self.redirect_t.is_some() { 0.8 } else { 0.0 }
            + rise.max(0.0) * 0.65;
        (self.flight_time_s * sprint_speed + risk).max(dist_3d + 0.5)
    }
}

/// Directed off-mesh edge metadata with optional ballistic launch plan (ADR-0013).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct OffMeshLink {
    pub from_node: u32,
    pub to_node: u32,
    pub kind: OffMeshKind,
    pub cost: f32,
    /// Ballistically validated launch plan for Parkour Links.
    #[serde(default)]
    pub plan: Option<BallisticPlan>,
}

impl OffMeshLink {
    /// Returns true if any-angle line-of-sight shortcuts must stop at this link's endpoints.
    #[inline]
    pub fn is_los_barrier(self) -> bool {
        true
    }
}

const SIM_DT: f32 = 0.05;
const MAX_SIM_STEPS: usize = 52;
const LAND_TOL_XZ: f32 = 1.40;

#[inline]
fn dxz(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[2] - b[2])
}

/// Simulates a `BallisticPlan` from `from` toward `to` using `PhysicsModel::step`, returning the
/// sampled 3D foot trajectory and whether it landed within tolerance of `to` (plus landing time).
fn simulate_plan_inner(
    from: [f32; 3],
    to: [f32; 3],
    maneuver: ParkourManeuver,
    launch_yaw: f32,
    launch_pitch: f32,
    redirect_t: Option<f32>,
    physics: &PhysicsModel,
) -> Option<(Vec<[f32; 3]>, f32)> {
    let h_dist = dxz(from, to);
    let mut pts = Vec::with_capacity(28);
    pts.push(from);

    if maneuver == ParkourManeuver::Drop {
        let fall = from[1] - to[1];
        if fall < 0.8 {
            return None;
        }
        let t_fall = (2.0 * fall / physics.gravity).sqrt();
        if h_dist > physics.sprint_speed * t_fall + 1.8 {
            return None;
        }
        let v_h = (h_dist / t_fall.max(0.15)).clamp(2.5, physics.sprint_speed);
        let mut body = Body {
            pos: from,
            vel: [launch_yaw.sin() * v_h, 2.2, launch_yaw.cos() * v_h],
            grounded: false,
            jumps_left: 1,
            air_roll_ok: true,
            roll_s: 0.0,
        };
        for step in 1..=MAX_SIM_STEPS {
            let prev = body.pos;
            let rem_xz = dxz(body.pos, to);
            let steer_yaw = if rem_xz > 0.25 {
                (to[0] - body.pos[0]).atan2(to[2] - body.pos[2])
            } else {
                launch_yaw
            };
            let keys = if rem_xz > 0.35 { K_W } else { 0 };
            physics.step(&mut body, keys, keys, steer_yaw, 0.0, Floor::default(), SIM_DT);
            let cur = body.pos;
            if prev[1] >= to[1] - 0.35 && cur[1] <= to[1] + 0.35 {
                let frac = if (prev[1] - cur[1]).abs() > 1e-4 {
                    ((prev[1] - to[1]) / (prev[1] - cur[1])).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let p_land = [
                    prev[0] + (cur[0] - prev[0]) * frac,
                    prev[1] + (cur[1] - prev[1]) * frac,
                    prev[2] + (cur[2] - prev[2]) * frac,
                ];
                if dxz(p_land, to) <= LAND_TOL_XZ {
                    pts.push(p_land);
                    if dxz(p_land, to) > 0.1 {
                        pts.push(to);
                    }
                    return Some((pts, (step as f32 - 1.0 + frac) * SIM_DT));
                }
                return None;
            }
            pts.push(cur);
            if cur[1] < to[1] - 1.0 {
                return None;
            }
        }
        return None;
    }

    let want_dj = maneuver.has_double_jump();
    let want_ar = maneuver.has_air_roll();
    let dy_total = to[1] - from[1];

    let mut body = Body {
        pos: from,
        vel: [0.0; 3],
        grounded: true,
        jumps_left: 1,
        air_roll_ok: true,
        roll_s: 0.0,
    };
    let mut prev_keys = K_CTRL | K_W;
    let init_keys = K_CTRL | K_SPACE | K_W;
    physics.step(
        &mut body,
        init_keys,
        prev_keys,
        launch_yaw,
        launch_pitch,
        Floor { ground: Some(from[1]), wall: false },
        SIM_DT,
    );
    prev_keys = init_keys;
    pts.push(body.pos);

    let mut did_dj = false;
    let mut did_ar = false;
    let mut dj_time = 0.0f32;
    let floor_abort_y = from[1].min(to[1]) - 1.8;

    for step in 2..=MAX_SIM_STEPS {
        let t = step as f32 * SIM_DT;
        let prev = body.pos;
        let d_rem = dxz(body.pos, to);
        let steer_yaw = if redirect_t.is_some_and(|rt| t < rt) || d_rem <= 0.25 {
            launch_yaw
        } else {
            (to[0] - body.pos[0]).atan2(to[2] - body.pos[2])
        };

        let mut keys = K_W;
        if want_dj && !did_dj {
            let trigger = if let Some(rt) = redirect_t {
                t >= rt && (body.vel[1] <= 3.5 || body.pos[1] < to[1] + 0.5)
            } else if dy_total > 4.5 {
                // Near BJ apex to maximize vertical climb on tall shafts/balconies.
                t >= 0.25 && body.vel[1] <= 0.8
            } else {
                t >= 0.20 && (body.vel[1] <= 1.2 || (body.pos[1] < to[1] + 0.8 && body.vel[1] <= 2.5))
            };
            if trigger {
                keys |= K_SPACE;
                prev_keys &= !K_SPACE;
                did_dj = true;
                dj_time = t;
            }
        }
        if want_ar && !did_ar {
            let trigger = if want_dj {
                did_dj && t >= dj_time + 0.12 && body.vel[1] <= 2.2
            } else {
                let min_t = redirect_t.unwrap_or(0.20);
                t >= min_t && (redirect_t.is_some() || body.vel[1] <= 2.2)
            };
            if trigger {
                keys |= K_SHIFT;
                prev_keys &= !K_SHIFT;
                did_ar = true;
            }
        }

        physics.step(&mut body, keys, prev_keys, steer_yaw, 0.0, Floor::default(), SIM_DT);
        prev_keys = keys;
        let cur = body.pos;
        let cur_dxz = dxz(cur, to);

        // 1. Descending crossing of target elevation `to[1]`.
        if body.vel[1] <= 0.5 && prev[1] >= to[1] - 0.55 && cur[1] <= to[1] + 0.45 {
            let frac = if (prev[1] - cur[1]).abs() > 1e-4 {
                ((prev[1] - to[1]) / (prev[1] - cur[1])).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let p_land = [
                prev[0] + (cur[0] - prev[0]) * frac,
                prev[1] + (cur[1] - prev[1]) * frac,
                prev[2] + (cur[2] - prev[2]) * frac,
            ];
            if dxz(p_land, to) <= LAND_TOL_XZ {
                pts.push(p_land);
                if dxz(p_land, to) > 0.1 {
                    pts.push(to);
                }
                return Some((pts, (step as f32 - 1.0 + frac) * SIM_DT));
            }
        }

        // 2. Direct overhead arrival (drop/mantle onto target ledge or landing after clearing window sill).
        // Tall BJ+DJ climbs allow Warframe's upper-body ledge mantle (up to ~1.9 m above feet) once DJ has fired;
        // `trajectory_clear` still verifies `Capsule::AIRBORNE` all the way from `cur` to `to`.
        let max_overhead = if to[1] <= from[1] + 0.5 { 2.0 } else { 1.15 };
        let mantle_below = if want_dj && did_dj && dy_total > 4.5 { 1.90 } else { 0.45 };
        if t >= 0.12 && cur_dxz <= 1.25 && cur[1] >= to[1] - mantle_below && cur[1] <= to[1] + max_overhead {
            pts.push(cur);
            if dxz(cur, to) > 0.1 || (cur[1] - to[1]).abs() > 0.1 {
                pts.push(to);
            }
            let vert_t = (cur[1] - to[1]).abs() / 8.0;
            return Some((pts, t + vert_t));
        }

        pts.push(cur);

        if cur[1] < floor_abort_y && body.vel[1] < 0.0 && (!want_dj || did_dj) {
            break;
        }
        if cur_dxz > h_dist + 6.5 {
            break;
        }
    }
    None
}

/// Simulates a `BallisticPlan` from `from` toward `to` using `PhysicsModel::step`, returning the
/// sampled 3D foot trajectory or `None` if the plan fails to land within tolerance of `to`.
pub fn simulate_ballistic_arc(
    from: [f32; 3],
    to: [f32; 3],
    plan: BallisticPlan,
    phys: &PhysicsModel,
) -> Option<Vec<[f32; 3]>> {
    simulate_plan_inner(
        from,
        to,
        plan.maneuver,
        plan.launch_yaw,
        plan.launch_pitch,
        plan.redirect_t,
        phys,
    )
    .map(|(pts, _)| pts)
}

/// Samples a validated `BallisticPlan` into 3D trajectory waypoints for visualization.
pub fn sample_ballistic_arc(
    from: [f32; 3],
    to: [f32; 3],
    plan: BallisticPlan,
    physics: &PhysicsModel,
) -> Vec<[f32; 3]> {
    simulate_ballistic_arc(from, to, plan, physics).unwrap_or_else(|| vec![from, to])
}

/// Checks full-flight `Capsule::AIRBORNE` clearance along sampled trajectory waypoints.
fn trajectory_clear(geom: Option<&Geometry>, pts: &[[f32; 3]]) -> bool {
    let Some(g) = geom else { return true };
    if pts.len() < 2 {
        return true;
    }
    let cap = Capsule::AIRBORNE;
    let last = pts.len() - 1;
    let lifted = |idx: usize| -> [f32; 3] {
        let p = pts[idx];
        let lift = if idx == 0 || idx == last { 0.15 } else { 0.0 };
        [p[0], p[1] + lift, p[2]]
    };
    let mut i = 0usize;
    while i < last {
        let next = (i + 3).min(last);
        if g.capsule_blocked(lifted(i), lifted(next), cap) {
            return false;
        }
        i = next;
    }
    true
}

/// Evaluates all 5 Warframe parkour maneuver chains in fastest-first order (plus lateral ±yaw
/// launch offsets with mid-air redirect when straight-ahead is blocked) using `PhysicsModel` and
/// `Capsule::AIRBORNE` against `Static World Collision`.
///
/// Returns the fastest collision-free `BallisticPlan`.
pub fn validate_parkour_link(
    geom: Option<&Geometry>,
    from: [f32; 3],
    to: [f32; 3],
    physics: &PhysicsModel,
) -> Option<BallisticPlan> {
    validate_parkour_link_ex(geom, from, to, physics, true, None)
}

/// Extended validator allowing callers (e.g. window/flat air-bridge builders) to cap trajectory
/// apex above `max(from.y, to.y)` and disable lateral room-edge bypasses.
pub fn validate_parkour_link_ex(
    geom: Option<&Geometry>,
    from: [f32; 3],
    to: [f32; 3],
    physics: &PhysicsModel,
    allow_lateral: bool,
    max_apex_over_top: Option<f32>,
) -> Option<BallisticPlan> {
    let dx = to[0] - from[0];
    let dz = to[2] - from[2];
    let h = dx.hypot(dz);
    let dy = to[1] - from[1];
    let top_y = from[1].max(to[1]);
    let base_yaw = if h > 1e-3 { dx.atan2(dz) } else { 0.0 };

    let try_one = |maneuver: ParkourManeuver,
                   yaw: f32,
                   pitch: f32,
                   redirect_t: Option<f32>|
     -> Option<BallisticPlan> {
        let (pts, flight_time_s) =
            simulate_plan_inner(from, to, maneuver, yaw, pitch, redirect_t, physics)?;
        if let Some(cap_h) = max_apex_over_top {
            if pts.iter().any(|p| p[1] > top_y + cap_h) {
                return None;
            }
        }
        if !trajectory_clear(geom, &pts) {
            return None;
        }
        Some(BallisticPlan {
            maneuver,
            launch_yaw: yaw,
            launch_pitch: pitch,
            redirect_t,
            flight_time_s: flight_time_s.max(0.05),
        })
    };

    // 1. Drop (fastest for downward ledges).
    if dy <= -0.8 {
        if let Some(res) = try_one(ParkourManeuver::Drop, base_yaw, 0.0, None) {
            return Some(res);
        }
    }

    let flat_pitches: &[f32] = if max_apex_over_top.is_some() {
        &[0.12, 0.30, 0.48, 0.65]
    } else {
        &[0.12, 0.35, 0.62, 0.92]
    };
    let climb_pitches: &[f32] = &[0.55, 0.85, 1.15, 1.38];
    let dj_pitches: &[f32] = if dy > 4.5 {
        &[1.15, 1.35, 1.45]
    } else {
        &[0.65, 0.95, 1.22, 1.42]
    };
    let bj_pitches = if dy > 0.6 { climb_pitches } else { flat_pitches };

    // 2. Pure BulletJump (straight-ahead).
    for &pitch in bj_pitches {
        if let Some(res) = try_one(ParkourManeuver::BulletJump, base_yaw, pitch, None) {
            return Some(res);
        }
    }

    // 3. BulletJump + AirRoll (wide horizontal gaps / fast air-bridges).
    if h >= 3.5 {
        for &pitch in bj_pitches {
            if let Some(res) = try_one(ParkourManeuver::BulletJumpAirRoll, base_yaw, pitch, None) {
                return Some(res);
            }
        }
    }

    // 4. BulletJump + DoubleJump (tall balconies / vertical shafts / high railings).
    if dy >= 0.8 {
        for &pitch in dj_pitches {
            if let Some(res) = try_one(ParkourManeuver::BulletJumpDoubleJump, base_yaw, pitch, None) {
                return Some(res);
            }
        }
    }

    // 5. BulletJump + DoubleJump + AirRoll (max height + distance).
    if dy >= 0.8 || h >= 7.0 {
        for &pitch in dj_pitches {
            if let Some(res) = try_one(
                ParkourManeuver::BulletJumpDoubleJumpAirRoll,
                base_yaw,
                pitch,
                None,
            ) {
                return Some(res);
            }
        }
    }

    // 6. Lateral ±yaw (±12.6° and ±22.9° within ±12°..±25°) with mid-air redirect around obstacles/pillars.
    if allow_lateral && geom.is_some() && h >= 1.8 {
        let rt = (h / 18.0).clamp(0.18, 0.45);
        let lat_pitches: &[f32] = if dy > 4.5 {
            &[1.35]
        } else if dy > 0.6 {
            &[1.15]
        } else {
            &[0.35]
        };
        let lat_chains: &[ParkourManeuver] = if dy > 0.6 {
            &[ParkourManeuver::BulletJumpDoubleJump, ParkourManeuver::BulletJumpDoubleJumpAirRoll]
        } else {
            &[ParkourManeuver::BulletJumpAirRoll, ParkourManeuver::BulletJumpDoubleJump]
        };
        for &m in lat_chains {
            for &pitch in lat_pitches {
                for &yaw_off in &[0.22f32, -0.22, 0.40, -0.40] {
                    if let Some(res) = try_one(m, base_yaw + yaw_off, pitch, Some(rt)) {
                        return Some(res);
                    }
                }
            }
        }
    }

    None
}

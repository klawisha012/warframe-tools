//! Чистое, не зависящее от глобалов и Win32 ядро принятия решений автохода/паркура (`WalkEngine::tick`).
//! Используется 3D-симулятором `wf-sim` и регрессионными тестами поверх реальных дампов `SceneDump`.
#![allow(dead_code)]

use crate::dev_proto::{TuneParams, WalkCounters};
use crate::geometry::Geometry;
use crate::nav::Nav;
use serde::{Deserialize, Serialize};

/// Интерактивная преграда/воздействие на маршруте (`Interactive Barrier`): разрушаемая решётка (`Hatch`),
/// консоль `[X]` или силовой поток/ловушка (водопад, струя, вентилятор, лазер, лёд, батут).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InteractiveBarrierKind {
    DestructibleGrate,
    ConsoleX,
    ForceHazard,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct InteractiveBarrier {
    pub pos: [f32; 3],
    pub kind: InteractiveBarrierKind,
}

pub const SECTOR: f32 = 0.383;
pub const AT_JUMP: f32 = 1.2;
pub const EDGE_OUT: f32 = 1.5;
pub const NEAR_SCAN: f32 = 15.0;
pub const FLY_DY: f32 = 5.5;
pub const BACKTRACK_TOL: f32 = 1.5;
pub const GROUND_DY: f32 = 0.48;
pub const FEEL_DIST: f32 = 2.6;
pub const SHOULDER: f32 = 0.42;
pub const LOOK_AHEAD: f32 = 12.0;
pub const LOOKAHEAD_SPEED_K: f32 = 0.30;
pub const ARRIVE: f32 = 2.2;
pub const ARRIVE_DY: f32 = 3.0;
pub const DECEL_STOP: f32 = 2.5;
pub const HEAD: f32 = 1.6;
pub const STUCK_BJ_MS: u64 = 1200;

/// Точная проверка опоры под ногами: `Static World Collision` (`+0,30 -> -0,50 м`), живые `MovingPlatform`
/// из `Dynamic Obstacle` при `|vy| < 1,5`, либо пол `Navigation Mesh` в пределах `GROUND_DY` при `|vy| < 2,2`.
pub fn is_grounded(geom: Option<&Geometry>, nav_ground: Option<f32>, player: [f32; 3], vy: f32) -> bool {
    is_grounded_with_dynamic(geom, &[], nav_ground, player, vy)
}

pub fn is_grounded_with_dynamic(
    geom: Option<&Geometry>,
    dynamic_obstacles: &[crate::geometry::DynamicObstacle],
    nav_ground: Option<f32>,
    player: [f32; 3],
    vy: f32,
) -> bool {
    if vy > 2.2 {
        return false;
    }
    let on_platform = vy.abs() < 1.8 && dynamic_obstacles.iter().any(|o| {
        o.kind == crate::geometry::DynamicObstacleKind::MovingPlatform
            && player[0] >= o.lo[0] - 0.35 && player[0] <= o.hi[0] + 0.35
            && player[2] >= o.lo[2] - 0.35 && player[2] <= o.hi[2] + 0.35
            && (player[1] - o.hi[1]).abs() < 0.55
    });
    if on_platform {
        return true;
    }
    let phys_floor = geom.is_some_and(|g| {
        g.blocked(
            [player[0], player[1] + 0.30, player[2]],
            [player[0], player[1] - 0.50, player[2]],
        )
    });
    if phys_floor && vy.abs() < 1.5 {
        return true;
    }
    match nav_ground {
        Some(g) => (player[1] - g).abs() < GROUND_DY && vy.abs() < 2.2,
        None => vy.abs() < 0.6,
    }
}

pub fn dxz(a: [f32; 3], b: [f32; 3]) -> f32 { (a[0] - b[0]).hypot(a[2] - b[2]) }
pub fn d3(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}
pub fn right_xz(dir: [f32; 2]) -> [f32; 2] { [dir[1], -dir[0]] }
pub fn rot_right(dir: [f32; 2], deg: f32) -> [f32; 2] {
    let (s, c) = deg.to_radians().sin_cos();
    [dir[0] * c + dir[1] * s, -dir[0] * s + dir[1] * c]
}

pub fn keys_for(v: [f32; 2]) -> [bool; 4] {
    let len = v[0].hypot(v[1]);
    if len < 0.2 { return [false; 4]; }
    [v[1] > SECTOR * len, v[0] < -SECTOR * len, v[1] < -SECTOR * len, v[0] > SECTOR * len]
}

pub fn adaptive_lookahead(speed: f32, tp: TuneParams) -> f32 {
    let lo = tp.lookahead_min.max(1.0);
    let hi = tp.lookahead_max.max(lo);
    (lo + LOOKAHEAD_SPEED_K * speed.max(0.0)).clamp(lo, hi)
}

pub fn tail_lengths(pts: &[[f32; 3]]) -> Vec<f32> {
    let mut tail = vec![0.0f32; pts.len()];
    for i in (0..pts.len().saturating_sub(1)).rev() {
        tail[i] = tail[i + 1] + dxz(pts[i], pts[i + 1]);
    }
    tail
}

pub fn nearest_forward(pts: &[[f32; 3]], p: [f32; 3], max_tail: Option<f32>) -> Option<(usize, f32, f32)> {
    let tail = tail_lengths(pts);
    let ref_tail = max_tail.unwrap_or_else(|| tail.first().copied().unwrap_or(0.0));
    let mut cands = Vec::new();
    for s in 0..pts.len().saturating_sub(1) {
        let seg_len = dxz(pts[s], pts[s + 1]);
        let (a, b) = (pts[s], pts[s + 1]);
        let (dx, dz) = (b[0] - a[0], b[2] - a[2]);
        let l2 = dx * dx + dz * dz;
        let t = if l2 > 1e-9 { (((p[0] - a[0]) * dx + (p[2] - a[2]) * dz) / l2).clamp(0.0, 1.0) } else { 0.0 };
        let y_lo = a[1].min(b[1]) - FLY_DY;
        let y_hi = a[1].max(b[1]) + FLY_DY;
        if p[1] < y_lo || p[1] > y_hi { continue; }
        let dist = (p[0] - a[0] - t * dx).hypot(p[2] - a[2] - t * dz);
        let rem = tail[s + 1] + (1.0 - t) * seg_len;
        cands.push((dist, s, t, rem));
    }
    let pick_window = || {
        cands.iter().copied()
            .filter(|&(_, _, _, rem)| rem <= ref_tail + BACKTRACK_TOL && rem >= ref_tail - NEAR_SCAN)
            .min_by(|x, y| x.0.total_cmp(&y.0))
            .map(|(_, s, t, rem)| (s, t, rem))
    };
    let pick_fwd = || {
        cands.iter().copied()
            .filter(|&(_, _, _, rem)| max_tail.is_none_or(|mt| rem <= mt + BACKTRACK_TOL))
            .min_by(|x, y| x.0.total_cmp(&y.0))
            .map(|(_, s, t, rem)| (s, t, rem))
    };
    let pick_any = || cands.iter().copied().min_by(|x, y| x.0.total_cmp(&y.0)).map(|(_, s, t, rem)| (s, t, rem));
    pick_window().or_else(pick_fwd).or_else(pick_any)
}

pub fn segment(pts: &[[f32; 3]], jumps: &[bool], p: [f32; 3], max_tail: Option<f32>) -> (usize, f32, f32) {
    let (s, t, rem) = nearest_forward(pts, p, max_tail).unwrap_or((0, 0.0, tail_lengths(pts).first().copied().unwrap_or(0.0)));
    if !jumps[s] {
        let max_j = (s + 4).min(jumps.len());
        for j in (s + 1)..max_j {
            if !jumps[j] || j + 1 >= pts.len() { continue; }
            let edge = pts[j];
            let land = pts[j + 1];
            let near_edge = dxz(p, edge) < AT_JUMP;
            let past_edge = (p[0] - edge[0]) * (land[0] - edge[0]) + (p[2] - edge[2]) * (land[2] - edge[2]) > 0.0
                && dxz(p, edge) < 4.5;
            if near_edge || past_edge {
                let tail = tail_lengths(pts);
                return (j, 0.0, tail[j]);
            }
            break;
        }
    }
    (s, t, rem)
}

pub fn ahead(pts: &[[f32; 3]], jumps: &[bool], s: usize, t: f32, dist: f32) -> [f32; 3] {
    if jumps[s] { return pts[s + 1]; }
    let lerp = |a: [f32; 3], b: [f32; 3], u: f32| [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * u);
    let (mut cur, mut k, mut left) = (lerp(pts[s], pts[s + 1], t), s, dist);
    loop {
        let d = dxz(cur, pts[k + 1]);
        if d >= left { return lerp(cur, pts[k + 1], left / d); }
        (left, cur, k) = (left - d, pts[k + 1], k + 1);
        if k + 1 >= pts.len() || jumps[k] { return cur; }
    }
}

pub fn past_edge(pts: &[[f32; 3]], s: usize, player: [f32; 3]) -> [f32; 3] {
    let (a, b) = (pts[s], pts[s + 1]);
    let from = if dxz(a, b) > 0.3 { a } else if s > 0 { pts[s - 1] } else { player };
    let (dx, dz) = (b[0] - from[0], b[2] - from[2]);
    let l = dx.hypot(dz).max(1e-3);
    [b[0] + dx / l * EDGE_OUT, b[1], b[2] + dz / l * EDGE_OUT]
}

pub fn straight_run(pts: &[[f32; 3]], jumps: &[bool], s: usize, t: f32) -> (f32, [f32; 2], f32) {
    if jumps[s] || s + 1 >= pts.len() { return (0.0, [0.0, 0.0], 0.0); }
    let lerp = |a: [f32; 3], b: [f32; 3], u: f32| [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * u);
    let cur = lerp(pts[s], pts[s + 1], t);
    let first = [pts[s + 1][0] - cur[0], pts[s + 1][2] - cur[2]];
    let flen = first[0].hypot(first[1]);
    if flen < 1e-3 { return (0.0, [0.0, 0.0], 0.0); }
    let mut base_dir = [first[0] / flen, first[1] / flen];
    let mut total = flen;
    let mut end_y = pts[s + 1][1];
    let mut k = s + 1;
    // H9.1: если до следующей точки остался короткий огрызок (< 2.0 м) перед плавным изгибом (<= 55°),
    // переякориваем `base_dir` на хорду через неё — снижает лишний `Sprint (turn)` на плавных дугах.
    if flen < 2.0 && k + 1 < pts.len() && !jumps[k] {
        let next = [pts[k + 1][0] - pts[k][0], pts[k + 1][2] - pts[k][2]];
        let nlen = next[0].hypot(next[1]);
        if nlen >= 1e-3 && (next[0] * base_dir[0] + next[1] * base_dir[1]) / nlen >= 0.57 {
            let chord = [pts[k + 1][0] - cur[0], pts[k + 1][2] - cur[2]];
            let clen = chord[0].hypot(chord[1]);
            if clen >= 1e-3 {
                base_dir = [chord[0] / clen, chord[1] / clen];
                total = clen;
                end_y = pts[k + 1][1];
                k += 1;
            }
        }
    }
    while k + 1 < pts.len() && !jumps[k] {
        let seg = [pts[k + 1][0] - pts[k][0], pts[k + 1][2] - pts[k][2]];
        let slen = seg[0].hypot(seg[1]);
        if slen < 1e-3 { k += 1; continue; }
        let cos = (seg[0] * base_dir[0] + seg[1] * base_dir[1]) / slen;
        let dy = (pts[k + 1][1] - pts[k][1]).abs();
        if cos < 0.766 || dy > 3.5 { break; }
        total += slen;
        end_y = pts[k + 1][1];
        k += 1;
    }
    let slope = if total > 0.5 { (end_y - cur[1]) / total } else { 0.0 };
    (total, base_dir, slope)
}

pub fn corridor_clearance(geom: Option<&Geometry>, player: [f32; 3], dir: [f32; 2], slope: f32, max_dist: f32, tp: TuneParams) -> (f32, f32, bool) {
    let Some(g) = geom else { return (max_dist, max_dist, true); };
    let dist = max_dist.clamp(0.5, 24.0);
    let slope = slope.clamp(-0.6, 0.6);
    let right = right_xz(dir);
    let cast = |ox: f32, oz: f32, y0: f32, y1_extra: f32, d: f32| -> f32 {
        let a = [player[0] + ox, player[1] + y0, player[2] + oz];
        let b = [a[0] + dir[0] * d, player[1] + y1_extra + slope * d, a[2] + dir[1] * d];
        g.raycast(a, b).map_or(d, |t| t * d)
    };
    let center = cast(0.0, 0.0, 1.15, 1.15, dist);
    let roll_clear = center
        .min(cast(right[0] * SHOULDER, right[1] * SHOULDER, 1.15, 1.15, dist))
        .min(cast(-right[0] * SHOULDER, -right[1] * SHOULDER, 1.15, 1.15, dist));
    let bj_clear = roll_clear
        .min(cast(right[0] * tp.bj_shoulder, right[1] * tp.bj_shoulder, 1.15, 1.15, dist))
        .min(cast(-right[0] * tp.bj_shoulder, -right[1] * tp.bj_shoulder, 1.15, 1.15, dist))
        .min(cast(0.0, 0.0, 1.45, 1.45, dist));
    let head_dist = dist.min(3.0);
    let lintel_dist = dist.min(3.2);
    let ceil_ok = cast(0.0, 0.0, 1.35, tp.ceil_min_clear, head_dist) >= head_dist * 0.82
        && cast(0.0, 0.0, 1.40, 1.52, lintel_dist) >= lintel_dist * 0.82;
    (roll_clear, bj_clear, ceil_ok)
}

pub fn avoid_obstacles(
    geom: Option<&Geometry>,
    player: [f32; 3],
    goal_xz: [f32; 2],
    airborne: bool,
    bj_shoulder: f32,
    wall_strafe_gain: f32,
    prev_steer: &mut f32,
) -> ([f32; 2], bool) {
    let len = goal_xz[0].hypot(goal_xz[1]);
    if len < 1.2 { *prev_steer = 0.0; return (goal_xz, false); }
    let Some(g) = geom else { *prev_steer = 0.0; return (goal_xz, false) };
    let dir = [goal_xz[0] / len, goal_xz[1] / len];
    let right = right_xz(dir);
    let feel = if airborne { FEEL_DIST * 1.45 } else { FEEL_DIST };
    let probe = |deg: f32| -> f32 {
        let d = rot_right(dir, deg);
        let a = [player[0], player[1] + 1.0, player[2]];
        let b = [a[0] + d[0] * feel, a[1], a[2] + d[1] * feel];
        g.raycast(a, b).unwrap_or(1.0)
    };
    let shoulder = |side: f32| -> f32 {
        let w = if airborne { bj_shoulder } else { SHOULDER };
        let a = [player[0] + right[0] * side * w, player[1] + 1.0, player[2] + right[1] * side * w];
        let b = [a[0] + dir[0] * feel, a[1], a[2] + dir[1] * feel];
        g.raycast(a, b).unwrap_or(1.0)
    };
    let (c0, sl, sr) = (probe(0.0), shoulder(-1.0), shoulder(1.0));
    let thresh = if airborne { 0.85 } else { 0.78 };
    if c0 > thresh && sl > thresh - 0.06 && sr > thresh - 0.06 {
        *prev_steer = 0.0;
        return (goal_xz, false);
    }
    let (l25, r25) = (probe(-25.0), probe(25.0));
    let (l55, r55) = (probe(-55.0), probe(55.0));
    let (l80, r80) = (probe(-80.0), probe(80.0));
    let left_open = l25 * 0.50 + l55 * 0.25 + l80 * 0.10 + sl * 0.15;
    let right_open = r25 * 0.50 + r55 * 0.25 + r80 * 0.10 + sr * 0.15;
    let diff = right_open - left_open;
    let min_hit = c0.min(sl).min(sr);
    let blocked = (1.0 - min_hit).clamp(0.0, 1.0);
    // Гистерезис стороны обхода: выбрав сторону огибания колонны/косяка, держим её до выхода,
    // пока противоположная сторона не свободнее минимум на 0.22 — убирает дерганье A <-> D.
    let steer = if *prev_steer != 0.0 {
        if diff * *prev_steer < -0.22 {
            -*prev_steer
        } else {
            *prev_steer
        }
    } else if diff.abs() > 0.03 {
        diff.signum()
    } else if r55 >= l55 {
        1.0
    } else {
        -1.0
    };
    *prev_steer = steer;
    let lateral = steer * if min_hit < 0.45 && !airborne {
        wall_strafe_gain + (wall_strafe_gain + 0.05) * blocked
    } else if airborne {
        0.45 + 0.65 * blocked
    } else {
        0.35 + 0.55 * blocked
    };
    let out = [dir[0] + right[0] * lateral, dir[1] + right[1] * lateral];
    let olen = out[0].hypot(out[1]).max(1e-4);
    ([out[0] / olen * len, out[1] / olen * len], c0 < 0.24)
}

/// Определяет низкое препятствие/перила (`low_step_ahead`) и возможность запрыга (`vault_ahead`).
pub fn low_step_and_vault(
    geom: Option<&Geometry>,
    player: [f32; 3],
    raw_xz: [f32; 2],
    goal_dy: f32,
    climb: bool,
    ceil_above: bool,
) -> (bool, bool) {
    geom.map_or((false, false), |g| {
        let len = raw_xz[0].hypot(raw_xz[1]);
        if len < 0.2 { return (false, false); }
        let (dx, dz) = (raw_xz[0] / len * 1.35, raw_xz[1] / len * 1.35);
        let knee = g.blocked([player[0], player[1] + 0.45, player[2]], [player[0] + dx, player[1] + 0.45, player[2] + dz]);
        let waist = g.blocked([player[0], player[1] + 0.85, player[2]], [player[0] + dx * 0.9, player[1] + 0.85, player[2] + dz * 0.9]);
        let high = g.blocked([player[0], player[1] + 1.65, player[2]], [player[0] + dx, player[1] + 1.65, player[2] + dz]);
        let upper_open = !g.blocked([player[0], player[1] + 2.55, player[2]], [player[0] + dx * 1.4, player[1] + 2.55, player[2] + dz * 1.4]);
        let vault = !ceil_above && (climb || (goal_dy > 0.65 && (upper_open || !high)));
        ((knee || waist) && !high, vault)
    })
}

/// Угол в градусах между направлением взгляда камеры (`cam_forward`) и вектором цели (`raw_xz`): 0° — точно прямо.
pub fn goal_angle_deg(cam_forward: [f32; 2], raw_xz: [f32; 2]) -> f32 {
    let cl = cam_forward[0].hypot(cam_forward[1]);
    let rl = raw_xz[0].hypot(raw_xz[1]);
    if cl < 1e-4 || rl < 1e-4 { return 0.0; }
    let rgt = right_xz([cam_forward[0] / cl, cam_forward[1] / cl]);
    let fwd = [cam_forward[0] / cl, cam_forward[1] / cl];
    let x = (raw_xz[0] * rgt[0] + raw_xz[1] * rgt[1]) / rl;
    let z = (raw_xz[0] * fwd[0] + raw_xz[1] * fwd[1]) / rl;
    x.atan2(z).to_degrees()
}

/// Точная причина, почему на текущем тике не сработал Bullet Jump (для диагностики без угадывания).
#[allow(clippy::too_many_arguments)]
pub fn bj_reject_reason(
    parkour_on: bool,
    aiming: bool,
    grounded: bool,
    aligned: bool,
    blocked_ceiling: bool,
    cooldown_ok: bool,
    climb: bool,
    ceil_above: bool,
    bj_clear: f32,
    bj_min: f32,
    ceil_ok: bool,
    stop_dist: f32,
    bj_stop: f32,
) -> &'static str {
    if !parkour_on { return "parkour_off"; }
    if aiming { return "aiming"; }
    if !grounded { return "airborne"; }
    if !aligned { return "unaligned"; }
    if blocked_ceiling || (climb && ceil_above) { return "ceil_above"; }
    if !cooldown_ok { return "cooldown"; }
    if climb { return ""; }
    if stop_dist < bj_stop { return "near_stop"; }
    if !ceil_ok { return "ceil_low"; }
    if bj_clear < bj_min { return "bj_clear"; }
    ""
}

/// Самокалибрующийся по фактическому `vel` профиль баллистики варфрейма (ADR-0003).
#[derive(Clone, Copy, Debug)]
pub struct BallisticProfile {
    pub bj_vh: f32,
    pub bj_vv: f32,
    pub gravity: f32,
}

impl Default for BallisticProfile {
    fn default() -> Self {
        Self { bj_vh: 17.5, bj_vv: 5.2, gravity: 19.6 }
    }
}

impl BallisticProfile {
    /// Плавная EMA-подстройка начальных скоростей прыжка под текущего варфрейма, моды и баффы.
    pub fn observe_launch(&mut self, observed_vh: f32, observed_vv: f32) {
        let alpha = 0.25f32;
        if observed_vh.is_finite() && observed_vh > 6.0 {
            let vh = observed_vh.clamp(11.0, 32.0);
            self.bj_vh = self.bj_vh * (1.0 - alpha) + vh * alpha;
        }
        if observed_vv.is_finite() && observed_vv > 2.5 {
            let vv = observed_vv.clamp(3.8, 13.0);
            self.bj_vv = self.bj_vv * (1.0 - alpha) + vv * alpha;
        }
    }
}

fn capsule_hits_dynamic_ex(
    a: [f32; 3],
    b: [f32; 3],
    cap: crate::geometry::Capsule,
    obs: &[crate::geometry::DynamicObstacle],
    ignore_doors: bool,
) -> bool {
    if obs.is_empty() { return false; }
    let r = cap.radius;
    let lo_x = a[0].min(b[0]) - r;
    let hi_x = a[0].max(b[0]) + r;
    let lo_y = a[1].min(b[1]);
    let hi_y = a[1].max(b[1]) + cap.height;
    let lo_z = a[2].min(b[2]) - r;
    let hi_z = a[2].max(b[2]) + r;
    obs.iter().any(|o| {
        o.kind != crate::geometry::DynamicObstacleKind::MovingPlatform
            && (!ignore_doors || o.kind != crate::geometry::DynamicObstacleKind::DoorLeaf)
            && o.hi[0] >= lo_x && o.lo[0] <= hi_x
            && o.hi[1] >= lo_y && o.lo[1] <= hi_y
            && o.hi[2] >= lo_z && o.lo[2] <= hi_z
    })
}

fn capsule_hits_dynamic(a: [f32; 3], b: [f32; 3], cap: crate::geometry::Capsule, obs: &[crate::geometry::DynamicObstacle]) -> bool {
    capsule_hits_dynamic_ex(a, b, cap, obs, false)
}

/// Предиктивная 3D-проверка баллистической дуги капсулой (`Ballistic Arc Check`) на `duration_s` вперёд
/// по `Static World Collision` и `Dynamic Obstacle`.
pub fn ballistic_arc_check(
    geom: &Geometry,
    start: [f32; 3],
    dir_xz: [f32; 2],
    pitch_rad: f32,
    duration_s: f32,
    profile: BallisticProfile,
) -> bool {
    ballistic_arc_check_with_dynamic(geom, &[], start, dir_xz, pitch_rad, duration_s, profile)
}

pub fn ballistic_arc_check_with_dynamic(
    geom: &Geometry,
    dynamic_obstacles: &[crate::geometry::DynamicObstacle],
    start: [f32; 3],
    dir_xz: [f32; 2],
    pitch_rad: f32,
    duration_s: f32,
    profile: BallisticProfile,
) -> bool {
    let dlen = dir_xz[0].hypot(dir_xz[1]);
    if dlen < 1e-4 { return true; }
    let (dx, dz) = (dir_xz[0] / dlen, dir_xz[1] / dlen);
    let cp = pitch_rad.cos().max(0.25);
    let sp = pitch_rad.sin();
    let vx = dx * profile.bj_vh * cp;
    let vz = dz * profile.bj_vh * cp;
    let vy = (profile.bj_vv + sp * 9.0).max(2.2);
    let cap = crate::geometry::Capsule { radius: 0.36, height: 1.05 };
    let steps = 5usize;
    let dt = duration_s.clamp(0.18, 0.45) / steps as f32;
    let mut prev = [start[0], start[1] + 0.34, start[2]];
    for i in 1..=steps {
        let t = i as f32 * dt;
        let next = [
            start[0] + vx * t,
            start[1] + 0.34 + vy * t - 0.5 * profile.gravity * t * t,
            start[2] + vz * t,
        ];
        // Приземление обратно на пол в конце плоской дуги — не препятствие, прекращаем проверку.
        if i >= 3 && next[1] < start[1] + 0.25 && vy - profile.gravity * t < 0.0 {
            break;
        }
        if geom.capsule_blocked(prev, next, cap) || capsule_hits_dynamic_ex(prev, next, cap, dynamic_obstacles, true) {
            return false;
        }
        prev = next;
    }
    true
}

/// Подбирает чистый угол возвышения `pitch_rad` для дуги `Ballistic Arc Check` (базовый или слегка скорректированный).
pub fn pick_clear_pitch(
    geom: &Geometry,
    dynamic_obstacles: &[crate::geometry::DynamicObstacle],
    start: [f32; 3],
    dir_xz: [f32; 2],
    base_pitch: f32,
    duration_s: f32,
    profile: BallisticProfile,
) -> Option<f32> {
    for delta in [0.0f32, -0.14, 0.14, -0.26, 0.26, 0.38] {
        let p = (base_pitch + delta).clamp(-0.35, 0.95);
        if ballistic_arc_check_with_dynamic(geom, dynamic_obstacles, start, dir_xz, p, duration_s, profile) {
            return Some(p);
        }
    }
    None
}

fn quant_key(p: [f32; 3]) -> [i32; 3] {
    [(p[0] * 2.0).round() as i32, (p[1] * 2.0).round() as i32, (p[2] * 2.0).round() as i32]
}

const LINK_BAN_TTL_MS: u64 = 30_000;
const RETRY_STEP_BACK_MS: u64 = 350;
const RETRY_PITCH_BOOST_RAD: f32 = 0.175; // ~+10°

/// Выход одного тика `Camera Arbiter`: угловой шаг (для симулятора) и пиксельный шаг (для Win32-ввода).
#[derive(Clone, Copy, Debug, Default)]
pub struct CameraStep {
    pub dyaw_rad: f32,
    pub dpitch_rad: f32,
    pub dx_px: i32,
    pub dy_px: i32,
}

/// Угловая ошибка `(err_yaw, err_pitch)` в радианах от текущей матрицы камеры `m` до мировой точки `target_pt`.
/// `err_yaw > 0` — повернуть вправо, `err_pitch > 0` — поднять взгляд вверх. Работает на полные ±180°.
pub fn angular_error_from_matrix(m: &[f32; 16], eye: [f32; 3], target_pt: [f32; 3]) -> Option<(f32, f32)> {
    let fwd3 = [m[3], m[7], m[11]];
    let f3_len = (fwd3[0] * fwd3[0] + fwd3[1] * fwd3[1] + fwd3[2] * fwd3[2]).sqrt();
    if f3_len < 1e-4 { return None; }
    let f3 = [fwd3[0] / f3_len, fwd3[1] / f3_len, fwd3[2] / f3_len];
    let r_len = m[0].hypot(m[8]);
    let f_len = m[3].hypot(m[11]);
    if r_len < 1e-4 || f_len < 1e-4 { return None; }
    let r_xz = [m[0] / r_len, m[8] / r_len];
    let f_xz = [m[3] / f_len, m[11] / f_len];

    let dx = target_pt[0] - eye[0];
    let dy = target_pt[1] - eye[1];
    let dz = target_pt[2] - eye[2];
    let dist3 = (dx * dx + dy * dy + dz * dz).sqrt();
    if dist3 < 1e-3 { return Some((0.0, 0.0)); }
    let hlen = dx.hypot(dz);
    let err_yaw = if hlen > 1e-3 {
        let dir_x = dx / hlen;
        let dir_z = dz / hlen;
        let side = dir_x * r_xz[0] + dir_z * r_xz[1];
        let fwd = dir_x * f_xz[0] + dir_z * f_xz[1];
        side.atan2(fwd)
    } else {
        0.0
    };
    let cur_pitch = f3[1].clamp(-0.99, 0.99).asin();
    let tgt_pitch = (dy / dist3).clamp(-0.99, 0.99).asin();
    let err_pitch = (tgt_pitch - cur_pitch).clamp(-1.35, 1.35);
    Some((err_yaw, err_pitch))
}

/// Единый угловой контроллер камеры (`Camera Arbiter`, ADR-0004):
/// критически демпфированный spring-damper в углах `(yaw, pitch)`, ограничение скорости и ускорения (slew-rate),
/// мёртвая зона, sub-pixel аккумулятор, плавный бленд возврата от `aim.rs` и краткий приоритет на критический паркур.
#[derive(Clone, Debug)]
pub struct CameraArbiter {
    vel_yaw: f32,
    vel_pitch: f32,
    acc_px_x: f32,
    acc_px_y: f32,
    last_aim_ms: Option<u64>,
    critical_until_ms: u64,
}

impl Default for CameraArbiter {
    fn default() -> Self { Self::new() }
}

impl CameraArbiter {
    const HANDOFF_MS: u64 = 180;
    const CRITICAL_PRIORITY_MS: u64 = 420;
    const PX_PER_RAD_1080: f32 = 420.0;

    pub fn new() -> Self {
        Self {
            vel_yaw: 0.0,
            vel_pitch: 0.0,
            acc_px_x: 0.0,
            acc_px_y: 0.0,
            last_aim_ms: None,
            critical_until_ms: 0,
        }
    }

    pub fn reset(&mut self) {
        self.vel_yaw = 0.0;
        self.vel_pitch = 0.0;
        self.acc_px_x = 0.0;
        self.acc_px_y = 0.0;
    }

    /// Фиксирует активность `aim.rs`: сбрасывает инерцию навигации и включает плавный бленд при возврате.
    pub fn on_aim_active(&mut self, now_ms: u64) {
        self.last_aim_ms = Some(now_ms);
        self.vel_yaw *= 0.25;
        self.vel_pitch *= 0.25;
        self.acc_px_x = 0.0;
        self.acc_px_y = 0.0;
    }

    /// Запрашивает краткий высший приоритет навигации на критический паркур-прыжок (окно, балкон, выход из ямы).
    pub fn request_critical_priority(&mut self, now_ms: u64) {
        self.critical_until_ms = self.critical_until_ms.max(now_ms.saturating_add(Self::CRITICAL_PRIORITY_MS));
    }

    pub fn has_critical_priority(&self, now_ms: u64) -> bool {
        now_ms < self.critical_until_ms
    }

    /// Текущее состояние `Camera Arbiter` для диагностики (`wf-dev world` / `trace summary`).
    pub fn snapshot(&self, now_ms: u64) -> (f32, f32, bool, bool) {
        let handoff = self.last_aim_ms.is_some_and(|t| now_ms.saturating_sub(t) < Self::HANDOFF_MS);
        (self.vel_yaw, self.vel_pitch, self.has_critical_priority(now_ms), handoff)
    }

    /// Шаг сглаженного углового контроллера по ошибке `(err_yaw, err_pitch)` в радианах (дефолтные параметры).
    pub fn step(
        &mut self,
        err_yaw: f32,
        err_pitch: f32,
        dt: f32,
        now_ms: u64,
        win_h: f32,
        critical: bool,
    ) -> CameraStep {
        self.step_tuned(err_yaw, err_pitch, dt, now_ms, win_h, critical, TuneParams::default())
    }

    /// Шаг сглаженного углового контроллера с живыми параметрами `TuneParams`.
    pub fn step_tuned(
        &mut self,
        err_yaw: f32,
        err_pitch: f32,
        dt: f32,
        now_ms: u64,
        win_h: f32,
        critical: bool,
        tp: TuneParams,
    ) -> CameraStep {
        let dt = dt.clamp(0.005, 0.05);
        // Плавная интерполяция профиля скорости по величине угла без ступеньки на пороге.
        let fast_k = if critical { 1.0 } else { ((err_yaw.abs() - 0.5) / 1.0).clamp(0.0, 1.0) };
        let base_omega = tp.cam_omega.clamp(4.0, 30.0);
        let base_vel = tp.cam_max_vel.clamp(2.0, 14.0);
        let base_accel = tp.cam_max_accel.clamp(12.0, 120.0);
        let omega = base_omega + 6.0 * fast_k;
        let max_vel = base_vel + 3.3 * fast_k;
        let max_accel = (base_accel + 18.0 * fast_k).min(66.0);
        let deadzone = 0.022 - 0.007 * fast_k;

        let blend = if critical {
            1.0
        } else if let Some(t_aim) = self.last_aim_ms {
            let elapsed = now_ms.saturating_sub(t_aim);
            if elapsed < Self::HANDOFF_MS {
                0.15 + 0.85 * (elapsed as f32 / Self::HANDOFF_MS as f32)
            } else {
                1.0
            }
        } else {
            1.0
        };

        let prev_vy = self.vel_yaw;
        let prev_vp = self.vel_pitch;
        let update_axis = |err: f32, vel: &mut f32| {
            let prev = *vel;
            if err.abs() < deadzone {
                let target_v: f32 = 0.0;
                *vel = target_v.clamp(prev - max_accel * dt, prev + max_accel * dt);
                if vel.abs() < 0.05 { *vel = 0.0; }
                return;
            }
            let desired_a = omega * omega * err - 2.0 * omega * prev;
            let a = desired_a.clamp(-max_accel, max_accel);
            let next_v = (prev + a * dt).clamp(-max_vel, max_vel);
            *vel = next_v.clamp(prev - max_accel * dt, prev + max_accel * dt);
            let step = (*vel * blend) * dt;
            if step.abs() > err.abs() && step * err > 0.0 {
                *vel = (err / dt).clamp(prev - max_accel * dt, prev + max_accel * dt);
            }
        };

        update_axis(err_yaw, &mut self.vel_yaw);
        update_axis(err_pitch, &mut self.vel_pitch);
        // Ограничиваем совместную 2D-норму ускорения `|(Δvy, Δvp)| / dt <= max_accel`,
        // чтобы одновременный поворот по yaw и pitch не пробивал лимит `75 rad/s²`.
        let dvy = self.vel_yaw - prev_vy;
        let dvp = self.vel_pitch - prev_vp;
        let dv_norm = dvy.hypot(dvp);
        let max_dv = max_accel * dt;
        if dv_norm > max_dv && dv_norm > 1e-6 {
            let k = max_dv / dv_norm;
            self.vel_yaw = prev_vy + dvy * k;
            self.vel_pitch = prev_vp + dvp * k;
        }
        let dyaw_rad = (self.vel_yaw * blend) * dt;
        let dpitch_rad = (self.vel_pitch * blend) * dt;

        let px_per_rad = tp.cam_px_per_rad.clamp(120.0, 1200.0);
        let scale = px_per_rad * (win_h.max(480.0) / 1080.0);
        self.acc_px_x += dyaw_rad * scale;
        // В экранных координатах мыши вверх (err_pitch > 0) = отрицательный dy.
        self.acc_px_y += -dpitch_rad * scale;

        let dx_px = self.acc_px_x.trunc() as i32;
        let dy_px = self.acc_px_y.trunc() as i32;
        self.acc_px_x -= dx_px as f32;
        self.acc_px_y -= dy_px as f32;

        CameraStep { dyaw_rad, dpitch_rad, dx_px, dy_px }
    }

    /// Удобная обёртка для живого оверлея: вычисляет угловую ошибку по матрице камеры и делает плавный шаг.
    pub fn step_toward_point(
        &mut self,
        matrix: &[f32; 16],
        eye: [f32; 3],
        target_pt: [f32; 3],
        dt: f32,
        now_ms: u64,
        win_h: f32,
        critical: bool,
    ) -> (CameraStep, bool) {
        self.step_toward_point_tuned(matrix, eye, target_pt, dt, now_ms, win_h, critical, TuneParams::default())
    }

    pub fn step_toward_point_tuned(
        &mut self,
        matrix: &[f32; 16],
        eye: [f32; 3],
        target_pt: [f32; 3],
        dt: f32,
        now_ms: u64,
        win_h: f32,
        critical: bool,
        tp: TuneParams,
    ) -> (CameraStep, bool) {
        let Some((ey, ep)) = angular_error_from_matrix(matrix, eye, target_pt) else {
            return (CameraStep::default(), false);
        };
        let step = self.step_tuned(ey, ep, dt, now_ms, win_h, critical, tp);
        let aligned = ey.abs() < 0.24 && ep.abs() < 0.34;
        (step, aligned)
    }
}

pub struct TickInput<'a> {
    pub now_ms: u64,
    pub player: [f32; 3],
    pub vel: [f32; 3],
    pub cam_forward: [f32; 2],
    pub grounded: bool,
    pub nav: Option<&'a Nav>,
    pub geom: Option<&'a Geometry>,
    pub dynamic_obstacles: &'a [crate::geometry::DynamicObstacle],
    pub interactive_barriers: &'a [InteractiveBarrier],
    pub route_pts: &'a [[f32; 3]],
    pub route_jumps: &'a [bool],
    pub stop: [f32; 3],
    pub extracting: bool,
    pub parkour_on: bool,
    pub sprint_on: bool,
    pub aiming: bool,
    pub stuck: bool,
    pub stuck_for_ms: u64,
    pub aligned_override: Option<bool>,
    pub tp: TuneParams,
}

#[derive(Clone, Debug, Default)]
pub struct TickOutput {
    pub arrived: bool,
    pub keys: [bool; 5],
    pub look_pt: [f32; 3],
    pub look_dir: [f32; 3],
    pub goal: [f32; 3],
    pub straight_dir: Option<[f32; 2]>,
    pub leg_idx: usize,
    pub rem: f32,
    pub do_bj: bool,
    pub do_double_jump: bool,
    pub do_air_roll: bool,
    pub do_ground_roll: bool,
    pub do_landing_slide: bool,
    pub do_jump: bool,
    pub do_melee: bool,
    pub do_interact_x: bool,
    pub interactive_target: Option<[f32; 3]>,
    pub close_block: bool,
    pub wall_ahead_air: bool,
    pub ceil_ok: bool,
    pub arc_ok: bool,
    pub ceil_above: bool,
    pub aligned: bool,
    pub climb: bool,
    pub climb_dy: f32,
    pub down: bool,
    pub pit_escape: bool,
    pub critical_camera: bool,
    pub waiting_door: bool,
    pub door_wait_ms: u64,
    pub vault_dynamic: bool,
    pub banned_link: Option<[f32; 3]>,
    pub goal_angle_deg: f32,
    pub bj_clear: f32,
    pub roll_clear: f32,
    pub bj_reject: &'static str,
    pub action: &'static str,
}

/// Явная фаза `Maneuver Commitment` (ADR-0007).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ManeuverPhase {
    #[default]
    Grounded,
    Launching { started_ms: u64, climb: bool, want_air_roll: bool, want_double_jump: bool },
    Airborne { launched_ms: u64, climb: bool, want_air_roll: bool, want_double_jump: bool, did_air_roll: bool },
    Recovery { until_ms: u64 },
}

/// Единое чистое ядро `Movement Core` для живого оверлея и офлайн 3D-симулятора `wf-sim`.
pub struct WalkEngine {
    pub min_tail: Option<f32>,
    pub last_bj_ms: u64,
    pub last_roll_ms: u64,
    pub last_jump_ms: u64,
    pub last_wall_hit_ms: u64,
    last_air_redirect_ms: u64,
    air_redirected: bool,
    pub double_at_ms: Option<u64>,
    pub can_double_jump: bool,
    pub was_grounded: bool,
    pub air_peak_y: f32,
    pub prev_speed: f32,
    pub prev_steer: f32,
    pub ballistic: BallisticProfile,
    bj_calibrated: bool,
    maneuver: ManeuverPhase,
    grounded_ticks: u8,
    landing_slide_fired: bool,
    active_link_key: Option<([i32; 3], [i32; 3])>,
    active_link_attempts: u8,
    active_link_bj_ms: Option<u64>,
    retry_step_back_until_ms: u64,
    retry_pitch_boost: f32,
    banned_links: Vec<([i32; 3], [i32; 3], u64)>,
    door_wait_since_ms: Option<u64>,
    last_melee_ms: u64,
    last_interact_ms: u64,
    console_attempts: Vec<([i32; 3], u8, u64)>,
    pub counters: WalkCounters,
}

impl WalkEngine {
    pub fn new() -> Self {
        Self {
            min_tail: None,
            last_bj_ms: 0,
            last_roll_ms: 0,
            last_jump_ms: 0,
            last_wall_hit_ms: 0,
            last_air_redirect_ms: 0,
            air_redirected: false,
            double_at_ms: None,
            can_double_jump: true,
            was_grounded: true,
            air_peak_y: 0.0,
            prev_speed: 0.0,
            prev_steer: 0.0,
            ballistic: BallisticProfile::default(),
            bj_calibrated: true,
            maneuver: ManeuverPhase::Grounded,
            grounded_ticks: 2,
            landing_slide_fired: false,
            active_link_key: None,
            active_link_attempts: 0,
            active_link_bj_ms: None,
            retry_step_back_until_ms: 0,
            retry_pitch_boost: 0.0,
            banned_links: Vec::new(),
            door_wait_since_ms: None,
            last_melee_ms: 0,
            last_interact_ms: 0,
            console_attempts: Vec::new(),
            counters: WalkCounters::default(),
        }
    }

    pub fn retry_pitch_boost_rad(&self) -> f32 { self.retry_pitch_boost }

    pub fn in_retry_step_back(&self, now_ms: u64) -> bool {
        now_ms < self.retry_step_back_until_ms
    }

    pub fn is_link_banned(&self, a: [f32; 3], b: [f32; 3], now_ms: u64) -> bool {
        let (ka, kb) = (quant_key(a), quant_key(b));
        self.banned_links.iter().any(|&(ea, eb, until)| ea == ka && eb == kb && now_ms < until)
    }

    /// Политика отката при срыве `Parkour Link`:
    /// 1-я неудача — шаг назад (`350 мс`) и `+10°` к углу запуска;
    /// 2-я неудача подряд на том же ребре — бан на `30 с` и возврат середины ребра для мгновенного обхода.
    pub fn report_parkour_link_failure(&mut self, a: [f32; 3], b: [f32; 3], now_ms: u64) -> Option<[f32; 3]> {
        let key = (quant_key(a), quant_key(b));
        if self.active_link_key != Some(key) {
            self.active_link_key = Some(key);
            self.active_link_attempts = 0;
        }
        self.active_link_attempts = self.active_link_attempts.saturating_add(1);
        self.active_link_bj_ms = None;
        if self.active_link_attempts == 1 {
            self.retry_step_back_until_ms = now_ms.saturating_add(RETRY_STEP_BACK_MS);
            self.retry_pitch_boost = RETRY_PITCH_BOOST_RAD;
            None
        } else {
            self.banned_links.retain(|&(_, _, until)| now_ms < until);
            self.banned_links.push((key.0, key.1, now_ms.saturating_add(LINK_BAN_TTL_MS)));
            self.active_link_key = None;
            self.active_link_attempts = 0;
            self.retry_step_back_until_ms = 0;
            self.retry_pitch_boost = 0.0;
            Some([(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5, (a[2] + b[2]) * 0.5])
        }
    }

    pub fn reset_all(&mut self) {
        self.min_tail = None;
        self.double_at_ms = None;
        self.can_double_jump = true;
        self.air_redirected = false;
        self.was_grounded = true;
        self.air_peak_y = 0.0;
        self.prev_speed = 0.0;
        self.prev_steer = 0.0;
        self.maneuver = ManeuverPhase::Grounded;
        self.grounded_ticks = 2;
        self.landing_slide_fired = false;
    }

    pub fn reset_leg(&mut self) {
        self.min_tail = None;
        self.double_at_ms = None;
        self.maneuver = ManeuverPhase::Grounded;
    }

    pub fn reset_for_backtrack(&mut self, preserve_double_jump: bool) {
        self.min_tail = None;
        self.prev_steer = 0.0;
        self.maneuver = ManeuverPhase::Grounded;
        if !preserve_double_jump {
            self.double_at_ms = None;
        }
    }

    /// Фиксирует вертикальный Bullet Jump выхода из ямы и планирует Double Jump через `double_after_ms`.
    pub fn trigger_pit_escape_bj(&mut self, now_ms: u64, tp: TuneParams) {
        self.counters.bullet_jumps += 1;
        self.last_bj_ms = now_ms;
        self.can_double_jump = true;
        self.double_at_ms = Some(now_ms + tp.double_after_ms.max(80));
        self.maneuver = ManeuverPhase::Launching {
            started_ms: now_ms,
            climb: true,
            want_air_roll: false,
            want_double_jump: true,
        };
    }

    /// Забирает запланированный Double Jump (для возврата/выхода из ямы), если время настало.
    pub fn take_scheduled_double_jump(&mut self, now_ms: u64) -> bool {
        if self.double_at_ms.is_some_and(|t| now_ms >= t) {
            self.double_at_ms = None;
            if self.can_double_jump {
                self.can_double_jump = false;
                self.counters.double_jumps += 1;
                return true;
            }
        }
        false
    }

    pub fn on_backtrack_grounded(&mut self, now_ms: u64) {
        if now_ms.saturating_sub(self.last_bj_ms) > 220 {
            self.double_at_ms = None;
            self.can_double_jump = true;
        }
    }

    pub fn record_external_roll(&mut self, now_ms: u64) {
        self.counters.ground_rolls += 1;
        self.last_roll_ms = now_ms;
    }

    pub fn record_external_jump(&mut self, now_ms: u64) {
        self.counters.jumps += 1;
        self.last_jump_ms = now_ms;
    }

    pub fn tick(&mut self, inp: &TickInput<'_>) -> TickOutput {
        let mut out = TickOutput {
            action: if inp.parkour_on { "бег" } else { "бег (паркур выкл)" },
            ..Default::default()
        };
        if inp.route_pts.len() < 2 { return out; }
        let stop_dist = dxz(inp.stop, inp.player);
        let stop_dy = (inp.stop[1] - inp.player[1]).abs();
        // В фазе эвакуации (и wf-sim) достаточно ARRIVE (2.5 м), а для захвата цели [X] нужно подойти вплотную (~1.1 м).
        let arrive = if inp.extracting { ARRIVE } else { 1.1 };
        if stop_dist < arrive && stop_dy < ARRIVE_DY {
            out.arrived = true;
            return out;
        }

        let speed = inp.vel[0].hypot(inp.vel[2]);
        let (s, t, rem) = segment(inp.route_pts, inp.route_jumps, inp.player, self.min_tail);
        let seg_above_player = inp.route_pts[s][1] > inp.player[1] + 1.15
            || inp.route_pts[s + 1][1] > inp.player[1] + 1.15;
        // Мгновенный `Pit Escape`: если игрок оказался на опоре ниже своего маршрута вне `Navigation Mesh`
        // (яма/карман) и реально замедлился (`speed < 4.5`), сразу строим 3D-дугу на ближайший край пола.
        if inp.grounded && inp.parkour_on && speed < 4.5 && seg_above_player {
            if let Some((edge, portal)) = inp.nav.and_then(|n| n.find_pit_escape(inp.player, inp.geom)) {
                out.pit_escape = true;
                out.climb = true;
                out.climb_dy = (edge[1] - inp.player[1]).max(0.0);
                out.critical_camera = true;
                out.goal = edge;
                out.look_pt = portal;
                let ldx = portal[0] - inp.player[0];
                let ldy = portal[1] - (inp.player[1] + HEAD);
                let ldz = portal[2] - inp.player[2];
                let lnorm = (ldx * ldx + ldy * ldy + ldz * ldz).sqrt().max(1e-4);
                out.look_dir = [ldx / lnorm, ldy / lnorm, ldz / lnorm];
                let raw_xz = [edge[0] - inp.player[0], edge[2] - inp.player[2]];
                out.goal_angle_deg = goal_angle_deg(inp.cam_forward, raw_xz);
                let cam_r = right_xz(inp.cam_forward);
                let rel_x = raw_xz[0] * cam_r[0] + raw_xz[1] * cam_r[1];
                let rel_z = raw_xz[0] * inp.cam_forward[0] + raw_xz[1] * inp.cam_forward[1];
                let [w, a, s_, d] = keys_for([rel_x, rel_z]);
                out.keys = [w, a, s_, d, inp.sprint_on];
                let look_xz_len = ldx.hypot(ldz).max(1e-4);
                let align_cos = (ldx * inp.cam_forward[0] + ldz * inp.cam_forward[1]) / look_xz_len;
                let aligned = inp.aligned_override.unwrap_or(align_cos > 0.85);
                out.aligned = aligned;
                let bj_every = inp.tp.bj_every_ms.max(120);
                if aligned && (self.last_bj_ms == 0 || inp.now_ms.saturating_sub(self.last_bj_ms) > bj_every) {
                    out.do_bj = true;
                    self.trigger_pit_escape_bj(inp.now_ms, inp.tp);
                    out.action = "Pit Escape BJ";
                } else {
                    out.action = "Pit Escape (наведение)";
                }
                self.was_grounded = inp.grounded;
                return out;
            }
        }
        let vel_dir = (speed > 0.4).then(|| [inp.vel[0] / speed, inp.vel[2] / speed]);
        // EMA-самокалибровка баллистического профиля по фактическому `vel` вскоре после реального Bullet Jump
        // (пропускаем, если персонажа подбросил внешний поток/водопад).
        let external_lift = !inp.grounded && inp.vel[1] > 4.5
            && inp.now_ms.saturating_sub(self.last_bj_ms) > 500
            && inp.now_ms.saturating_sub(self.last_jump_ms) > 500;
        if !inp.grounded && !self.bj_calibrated && !external_lift {
            let dt_bj = inp.now_ms.saturating_sub(self.last_bj_ms);
            if (80..=200).contains(&dt_bj) && speed > 6.0 {
                self.ballistic.observe_launch(speed, inp.vel[1]);
                self.bj_calibrated = true;
            }
        }
        self.min_tail = Some(self.min_tail.map_or(rem, |m| m.min(rem)));
        out.leg_idx = s;
        out.rem = rem;

        let end = inp.route_pts[s + 1];
        // Отслеживание срыва активного `Parkour Link` (и вертикальных балконов, и плоских окон):
        // если после прыжка приземлились обратно, не пройдя сегмент, — 1 ретрай, затем бан на 30 с.
        if inp.route_jumps[s] && !inp.route_pts[s].iter().zip(end.iter()).all(|(a, b)| (a - b).abs() < 0.1) {
            let key = (quant_key(inp.route_pts[s]), quant_key(end));
            if self.active_link_key != Some(key) {
                self.active_link_key = Some(key);
                self.active_link_attempts = 0;
                self.active_link_bj_ms = None;
                self.retry_pitch_boost = 0.0;
            }
            if let Some(t_bj) = self.active_link_bj_ms {
                let failed_climb = end[1] > inp.player[1] + 0.8;
                let failed_window = dxz(inp.player, end) > 2.2 && dxz(inp.player, inp.route_pts[s]) < dxz(inp.route_pts[s], end) * 0.85;
                if inp.grounded && inp.now_ms.saturating_sub(t_bj) > 500 && (failed_climb || failed_window) {
                    out.banned_link = self.report_parkour_link_failure(inp.route_pts[s], end, inp.now_ms);
                }
            }
        } else if !inp.route_jumps[s] {
            self.active_link_bj_ms = None;
            self.retry_pitch_boost = 0.0;
        }
        let down = (inp.route_jumps[s] && end[1] < inp.player[1] - 0.7)
            || (end[1] < inp.player[1] - 2.0 && dxz(inp.player, end) < 8.0);
        let la = adaptive_lookahead(speed, inp.tp);
        let mut goal = if down { past_edge(inp.route_pts, s, inp.player) } else { ahead(inp.route_pts, inp.route_jumps, s, t, la) };
        // H8.10a: если lookahead ушёл за угол/дверной косяк (капсула r=0.42 к `goal` режет стену), держим цель на ближайшем углу `end`.
        if !down && !inp.route_jumps[s] && dxz(goal, end) > 0.25
            && inp.geom.is_some_and(|g| g.corridor_sweep(inp.player, goal, 0.42).is_some())
        {
            goal = end;
        }
        out.goal = goal;
        out.down = down;

        let ceil_above = inp.geom.is_some_and(|g| {
            g.blocked([inp.player[0], inp.player[1] + 1.2, inp.player[2]], [inp.player[0], inp.player[1] + 2.55, inp.player[2]])
        });
        out.ceil_above = ceil_above;

        let end_dxz = dxz(inp.player, end);
        let end_dy = end[1] - inp.player[1];
        let goal_dxz = dxz(inp.player, goal);
        let goal_dy = goal[1] - inp.player[1];
        let raw_xz = [goal[0] - inp.player[0], goal[2] - inp.player[2]];
        out.goal_angle_deg = goal_angle_deg(inp.cam_forward, raw_xz);

        let chest_wall = inp.geom.is_some_and(|g| {
            let len = raw_xz[0].hypot(raw_xz[1]);
            if len < 0.2 { return false; }
            let d = len.min(2.8);
            g.blocked(
                [inp.player[0], inp.player[1] + 1.05, inp.player[2]],
                [inp.player[0] + raw_xz[0] / len * d, inp.player[1] + 1.05, inp.player[2] + raw_xz[1] / len * d],
            )
        });
        let ledge_climb = !down && (
            (end_dy > 0.85 && end_dxz < 8.5 && (chest_wall || end_dy / end_dxz.max(0.5) > 0.35))
            || (goal_dy > 1.1 && goal_dxz < 7.0 && chest_wall)
        );
        let climb = (inp.route_jumps[s] && !down && end_dy > 0.75) || ledge_climb;
        let flat_gap_jump = inp.route_jumps[s] && !down && end_dy <= 0.75;
        let climb_dy = end_dy.max(goal_dy).max(0.0);
        out.climb = climb;
        out.climb_dy = climb_dy;
        out.critical_camera = climb && !ceil_above && inp.grounded;

        let (mut steered_xz, close_block) = if self.in_retry_step_back(inp.now_ms) || (climb && ceil_above && end_dxz < 5.0) {
            let away = [inp.player[0] - end[0], inp.player[2] - end[2]];
            let alen = away[0].hypot(away[1]);
            let back_v = if alen > 0.2 { [away[0] / alen * 3.0, away[1] / alen * 3.0] } else { [-raw_xz[0], -raw_xz[1]] };
            avoid_obstacles(inp.geom, inp.player, back_v, !inp.grounded, inp.tp.bj_shoulder, inp.tp.wall_strafe_gain, &mut self.prev_steer)
        } else if climb || inp.route_jumps[s] || (!inp.extracting && stop_dist < 4.5) {
            self.prev_steer = 0.0;
            (raw_xz, false)
        } else {
            avoid_obstacles(inp.geom, inp.player, raw_xz, !inp.grounded, inp.tp.bj_shoulder, inp.tp.wall_strafe_gain, &mut self.prev_steer)
        };

        // Классификация живых `Dynamic Obstacle` прямо на пути (выдвигаемые барьеры, колонны, двери).
        let mut dyn_door_ahead = false;
        let mut door_in_bj_range = false;
        let mut dyn_vault_top: Option<f32> = None;
        let rlen = raw_xz[0].hypot(raw_xz[1]);
        if rlen > 0.2 && !inp.dynamic_obstacles.is_empty() {
            let fdir = [raw_xz[0] / rlen, raw_xz[1] / rlen];
            let rdir = right_xz(fdir);
            let mut nearest_d = f32::MAX;
            let mut nearest_obs: Option<crate::geometry::DynamicObstacle> = None;
            for &obs in inp.dynamic_obstacles {
                if obs.hi[1] < inp.player[1] + 0.25 || obs.lo[1] > inp.player[1] + 2.0 { continue; }
                let cx = 0.5 * (obs.lo[0] + obs.hi[0]);
                let cz = 0.5 * (obs.lo[2] + obs.hi[2]);
                let half_x = 0.5 * (obs.hi[0] - obs.lo[0]);
                let half_z = 0.5 * (obs.hi[2] - obs.lo[2]);
                let rel_x = cx - inp.player[0];
                let rel_z = cz - inp.player[2];
                let along = rel_x * fdir[0] + rel_z * fdir[1];
                let lat = rel_x * rdir[0] + rel_z * rdir[1];
                let proj_along = half_x * fdir[0].abs() + half_z * fdir[1].abs();
                let proj_lat = half_x * rdir[0].abs() + half_z * rdir[1].abs();
                let gap = along - proj_along;
                let door_gap = inp.tp.door_wait_gap_m.clamp(0.8, 5.0);
                if obs.kind == crate::geometry::DynamicObstacleKind::DoorLeaf
                    && gap > -0.3 && gap < 5.5 && lat.abs() < proj_lat + 0.45
                {
                    door_in_bj_range = true;
                }
                let max_gap = match obs.kind {
                    crate::geometry::DynamicObstacleKind::DoorLeaf => door_gap,
                    crate::geometry::DynamicObstacleKind::PopUpBarrier => 5.2,
                    _ => 4.2,
                };
                let lat_pad = if obs.kind == crate::geometry::DynamicObstacleKind::DoorLeaf { 0.15 } else { 0.52 };
                if gap > -0.3 && gap < max_gap && lat.abs() < proj_lat + lat_pad && gap < nearest_d {
                    nearest_d = gap;
                    nearest_obs = Some(obs);
                }
            }
            if let Some(obs) = nearest_obs {
                match obs.kind {
                    crate::geometry::DynamicObstacleKind::DoorLeaf => {
                        // Если перед лицом уже статическая стена косяка (`close_block`), не путаем её с открывающейся створкой.
                        if !close_block {
                            dyn_door_ahead = true;
                        }
                    }
                    crate::geometry::DynamicObstacleKind::PopUpBarrier => {
                        let top = obs.hi[1];
                        let over_ok = !ceil_above && inp.geom.is_none_or(|g| {
                            !g.capsule_blocked(
                                [inp.player[0], top + 0.15, inp.player[2]],
                                [inp.player[0] + fdir[0] * (nearest_d + 1.8), top + 0.15, inp.player[2] + fdir[1] * (nearest_d + 1.8)],
                                crate::geometry::Capsule::AIRBORNE,
                            )
                        });
                        if over_ok {
                            dyn_vault_top = Some(top);
                            out.vault_dynamic = true;
                        } else {
                            let cx = 0.5 * (obs.lo[0] + obs.hi[0]);
                            let cz = 0.5 * (obs.lo[2] + obs.hi[2]);
                            let lat = (cx - inp.player[0]) * rdir[0] + (cz - inp.player[2]) * rdir[1];
                            let side = if lat >= 0.0 { -1.0 } else { 1.0 };
                            steered_xz = [fdir[0] * rlen + rdir[0] * side * rlen * 1.15, fdir[1] * rlen + rdir[1] * side * rlen * 1.15];
                        }
                    }
                    crate::geometry::DynamicObstacleKind::TallPillar => {
                        let cx = 0.5 * (obs.lo[0] + obs.hi[0]);
                        let cz = 0.5 * (obs.lo[2] + obs.hi[2]);
                        let lat = (cx - inp.player[0]) * rdir[0] + (cz - inp.player[2]) * rdir[1];
                        // Обходим с той стороны, где колонна смещена меньше (где больше свободного прохода).
                        let side = if lat >= 0.0 { -1.0 } else { 1.0 };
                        steered_xz = [fdir[0] * rlen + rdir[0] * side * rlen * 1.25, fdir[1] * rlen + rdir[1] * side * rlen * 1.25];
                    }
                    crate::geometry::DynamicObstacleKind::MovingPlatform => {}
                }
            }
        }
        let mut hazard_ahead = false;
        if rlen > 0.2 && !inp.interactive_barriers.is_empty() {
            let fdir = [raw_xz[0] / rlen, raw_xz[1] / rlen];
            let rdir = right_xz(fdir);
            let mut closest_haz: Option<(f32, f32)> = None;
            for b in inp.interactive_barriers.iter().filter(|b| b.kind == InteractiveBarrierKind::ForceHazard) {
                if (b.pos[1] - inp.player[1]).abs() > 4.5 { continue; }
                let rx = b.pos[0] - inp.player[0];
                let rz = b.pos[2] - inp.player[2];
                let along = rx * fdir[0] + rz * fdir[1];
                let lat = rx * rdir[0] + rz * rdir[1];
                if along > -1.0 && along < 5.5 && lat.abs() < 2.2 {
                    hazard_ahead = true;
                    if along > -0.2 && along < 3.0 && lat.abs() < 1.35 && closest_haz.is_none_or(|c| along < c.0) {
                        closest_haz = Some((along, lat));
                    }
                }
            }
            if let Some((_, lat)) = closest_haz {
                let side = if lat >= 0.0 { -1.0 } else { 1.0 };
                steered_xz = [fdir[0] * rlen + rdir[0] * side * rlen * 0.75, fdir[1] * rlen + rdir[1] * side * rlen * 0.75];
            }
        }
        if dyn_door_ahead {
            let start_ms = *self.door_wait_since_ms.get_or_insert(inp.now_ms);
            out.waiting_door = true;
            out.door_wait_ms = inp.now_ms.saturating_sub(start_ms);
        } else {
            self.door_wait_since_ms = None;
        }
        if inp.stuck && inp.stuck_for_ms >= 900 && !dyn_door_ahead {
            let slen = steered_xz[0].hypot(steered_xz[1]);
            if slen > 0.2 {
                let sdir = [steered_xz[0] / slen, steered_xz[1] / slen];
                let alt = if (inp.stuck_for_ms / 900) % 2 == 0 { 65.0 } else { -65.0 };
                let probe = |deg: f32| {
                    let d = rot_right(sdir, deg);
                    inp.geom.map_or(3.0, |g| {
                        let a = [inp.player[0], inp.player[1] + 0.85, inp.player[2]];
                        g.raycast(a, [a[0] + d[0] * 3.0, a[1], a[2] + d[1] * 3.0]).map_or(3.0, |u| u * 3.0)
                    })
                };
                let (c_pos, c_neg) = (probe(65.0), probe(-65.0));
                let deg = if (c_pos - c_neg).abs() > 0.4 {
                    if c_pos >= c_neg { 65.0 } else { -65.0 }
                } else {
                    alt
                };
                let d = rot_right(sdir, deg);
                steered_xz = [d[0] * slen, d[1] * slen];
            }
        }
        out.close_block = close_block;

        let cam_r = right_xz(inp.cam_forward);
        let rel_x = steered_xz[0] * cam_r[0] + steered_xz[1] * cam_r[1];
        let rel_z = steered_xz[0] * inp.cam_forward[0] + steered_xz[1] * inp.cam_forward[1];
        let [w, a, s_, d] = keys_for([rel_x, rel_z]);
        let sprint = inp.sprint_on && (inp.extracting || stop_dist >= DECEL_STOP) && !close_block;
        out.keys = [w, a, s_, d, sprint];
        let moving_forward = w && !s_;

        let (path_straight, straight_dir, slope) = straight_run(inp.route_pts, inp.route_jumps, s, t);
        out.straight_dir = (path_straight >= inp.tp.roll_min && !climb).then_some(straight_dir);
        let (roll_clear, mut bj_clear, ceil_ok) = if path_straight >= inp.tp.roll_min && !climb {
            let (rc, bc, ok) = corridor_clearance(inp.geom, inp.player, straight_dir, slope, path_straight.min(24.0), inp.tp);
            ((rc - 0.3).max(0.0).min(path_straight), (bc - 0.3).max(0.0).min(path_straight), ok)
        } else {
            (0.0, 0.0, !ceil_above)
        };
        // Сохраняем чистоту коридора вдоль `straight_dir` до клампа по `cam_forward`, чтобы на повороте (`!aligned`)
        // `Ground Roll` не воровал слот у `Bullet Jump`, пока камера ещё докручивается от стены.
        let bj_clear_corridor = bj_clear;
        if bj_clear >= inp.tp.bj_min {
            let (cam_roll, _, cam_ceil) = corridor_clearance(inp.geom, inp.player, inp.cam_forward, slope, bj_clear.min(16.0), inp.tp);
            if !cam_ceil { bj_clear = 0.0; } else { bj_clear = bj_clear.min(cam_roll); }
        }
        out.bj_clear = bj_clear;
        out.roll_clear = roll_clear;
        out.ceil_ok = ceil_ok;

        let wall_ahead_air = !inp.grounded && !climb && speed > 9.0
            && inp.now_ms.saturating_sub(self.last_bj_ms) > inp.tp.air_redirect_delay_ms.clamp(80, 600)
            && {
                let cap = crate::geometry::Capsule::AIRBORNE;
                let p_start = [inp.player[0], inp.player[1] + 0.70, inp.player[2]];
                // Горизонтальная проверка вперёд на 0.10 с на уровне пояса: не цепляем ступени, пороги и притолоки на скорости 20 м/с.
                let p_next = [
                    inp.player[0] + inp.vel[0] * 0.10,
                    inp.player[1] + 0.70,
                    inp.player[2] + inp.vel[2] * 0.10,
                ];
                let dyn_hit = capsule_hits_dynamic_ex(p_start, p_next, cap, inp.dynamic_obstacles, true);
                let static_hit = inp.geom.is_some_and(|g| {
                    let Some(vd) = vel_dir else { return false };
                    let a = [inp.player[0], inp.player[1] + 1.05, inp.player[2]];
                    g.capsule_blocked(p_start, p_next, cap)
                        && g.blocked(a, [a[0] + vd[0] * 1.15, a[1], a[2] + vd[1] * 1.15])
                });
                dyn_hit || static_hit
            };
        out.wall_ahead_air = wall_ahead_air;

        if self.prev_speed > 7.5 && speed < 3.0 && (close_block || wall_ahead_air)
            && !(inp.extracting && stop_dist < 5.5)
            && inp.now_ms.saturating_sub(self.last_wall_hit_ms) > 700
        {
            self.counters.wall_hits += 1;
            self.last_wall_hit_ms = inp.now_ms;
        }
        self.prev_speed = speed;

        let portal_override = if inp.route_jumps[s] {
            inp.nav.and_then(|n| n.portal_for_segment(inp.route_pts[s], end))
        } else {
            None
        };
        if let Some(portal) = portal_override {
            if capsule_hits_dynamic(inp.player, portal, crate::geometry::Capsule::AIRBORNE, inp.dynamic_obstacles) {
                if out.banned_link.is_none() {
                    out.banned_link = Some([(inp.route_pts[s][0] + end[0]) * 0.5, (inp.route_pts[s][1] + end[1]) * 0.5, (inp.route_pts[s][2] + end[2]) * 0.5]);
                }
            } else if !down && inp.grounded {
                out.critical_camera = true;
            }
        }
        let mut look_pt = if let Some(portal) = portal_override {
            portal
        } else if climb {
            let target_pt = if end_dy > 0.75 { end } else { goal };
            let window_lintel = inp.geom.is_some_and(|g| {
                g.blocked([target_pt[0], target_pt[1] + 0.6, target_pt[2]], [target_pt[0], target_pt[1] + 2.6, target_pt[2]])
            });
            let up = if window_lintel {
                0.95
            } else if !ceil_above {
                (inp.tp.look_up_climb + climb_dy * 0.25).clamp(1.45, 3.2)
            } else {
                0.85
            };
            [target_pt[0], target_pt[1] + up, target_pt[2]]
        } else if flat_gap_jump {
            let up = if ceil_ok { inp.tp.look_up_flat } else { -0.10 };
            [end[0], end[1].max(inp.player[1]) + HEAD + up, end[2]]
        } else if ((!inp.grounded && end_dxz < 4.5) || (end_dxz < 2.8 && path_straight < inp.tp.roll_min))
            && !down && !climb && s + 2 < inp.route_pts.len() && !inp.route_jumps[s + 1]
        {
            // H5.3 + H8.2: заранее разворачиваем камеру на следующий сегмент в полёте и не дёргаем её назад при приземлении у угла.
            let next_pt = inp.route_pts[s + 2];
            let up = if ceil_ok { inp.tp.look_up_flat } else { -0.15 };
            [next_pt[0], next_pt[1].max(inp.player[1]) + HEAD + up, next_pt[2]]
        } else if !down && path_straight >= inp.tp.roll_min {
            let d_aim = path_straight.min(LOOK_AHEAD);
            let up = if ceil_ok { inp.tp.look_up_flat } else { -0.15 };
            [inp.player[0] + straight_dir[0] * d_aim, inp.player[1] + slope * d_aim + HEAD + up, inp.player[2] + straight_dir[1] * d_aim]
        } else {
            let q = if down { goal } else { ahead(inp.route_pts, inp.route_jumps, s, t, LOOK_AHEAD) };
            let up = if ceil_ok { inp.tp.look_up_flat } else { -0.15 };
            [q[0], q[1].max(inp.player[1]) + HEAD + up, q[2]]
        };
        if let Some(top) = dyn_vault_top {
            look_pt[1] = look_pt[1].max(top + 0.95);
        }
        if climb && self.retry_pitch_boost > 0.01 {
            let dist_xz = (look_pt[0] - inp.player[0]).hypot(look_pt[2] - inp.player[2]).max(1.5);
            look_pt[1] += dist_xz * self.retry_pitch_boost.tan();
        }
        out.look_pt = look_pt;
        let ldx = look_pt[0] - inp.player[0];
        let ldy = look_pt[1] - (inp.player[1] + HEAD);
        let ldz = look_pt[2] - inp.player[2];
        let lnorm = (ldx * ldx + ldy * ldy + ldz * ldz).sqrt().max(1e-4);
        out.look_dir = [ldx / lnorm, ldy / lnorm, ldz / lnorm];

        let look_xz_len = ldx.hypot(ldz).max(1e-4);
        let align_cos = (ldx * inp.cam_forward[0] + ldz * inp.cam_forward[1]) / look_xz_len;
        let align_thresh = if climb { 0.88 } else if bj_clear >= 10.0 && !down { 0.72 } else { 0.80 };
        let aligned = inp.aligned_override.unwrap_or(align_cos > align_thresh);
        out.aligned = aligned;

        let bj_every = inp.tp.bj_every_ms.max(120);
        let roll_every = inp.tp.roll_every_ms.max(120);
        let double_after = inp.tp.double_after_ms.max(80);
        let air_roll_after = inp.tp.air_roll_after_ms.max(70);

        // Трекинг пика падения, подтверждения опоры (2 тика = 40 мс) и `Landing Slide` (отмена оглушения).
        let trigger_landing_slide = if !inp.grounded {
            if self.was_grounded {
                self.air_peak_y = inp.player[1];
                self.landing_slide_fired = false;
            } else {
                self.air_peak_y = self.air_peak_y.max(inp.player[1]);
            }
            self.grounded_ticks = 0;
            let drop_so_far = self.air_peak_y - inp.player[1];
            if inp.parkour_on && !self.landing_slide_fired && drop_so_far > 4.5 && inp.vel[1] < -3.0 {
                let nav_d = inp.nav.and_then(|n| n.ground(inp.player[0], inp.player[2], inp.player[1]))
                    .map(|gy| (inp.player[1] - gy).max(0.0));
                let phys_d = inp.geom.and_then(|g| {
                    g.raycast([inp.player[0], inp.player[1] + 0.2, inp.player[2]], [inp.player[0], inp.player[1] - 2.2, inp.player[2]])
                        .map(|u| (u * 2.4 - 0.2).max(0.0))
                });
                let floor_dist = match (nav_d, phys_d) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                };
                floor_dist.is_some_and(|d| d < 1.8)
            } else {
                false
            }
        } else {
            self.grounded_ticks = self.grounded_ticks.saturating_add(1);
            !self.was_grounded && inp.parkour_on && !self.landing_slide_fired && self.air_peak_y - inp.player[1] > 4.5
        };
        self.was_grounded = inp.grounded;
        if trigger_landing_slide {
            out.do_landing_slide = true;
            self.landing_slide_fired = true;
            self.maneuver = ManeuverPhase::Recovery { until_ms: inp.now_ms + 160 };
            out.action = "Landing Slide";
            return out;
        }

        // Переходы фаз `Maneuver Commitment` (`Grounded` → `Launching` → `Airborne` → `Recovery`).
        match self.maneuver {
            ManeuverPhase::Grounded => {
                if !inp.grounded {
                    self.maneuver = ManeuverPhase::Airborne {
                        launched_ms: inp.now_ms,
                        climb: false,
                        want_air_roll: false,
                        want_double_jump: false,
                        did_air_roll: false,
                    };
                }
            }
            ManeuverPhase::Launching { started_ms, climb: m_climb, want_air_roll, want_double_jump } => {
                if !inp.grounded {
                    self.maneuver = ManeuverPhase::Airborne {
                        launched_ms: started_ms,
                        climb: m_climb,
                        want_air_roll: want_air_roll && !inp.aiming,
                        want_double_jump: want_double_jump && !inp.aiming,
                        did_air_roll: inp.aiming,
                    };
                } else if inp.now_ms.saturating_sub(started_ms) >= 180 {
                    self.maneuver = ManeuverPhase::Grounded;
                }
            }
            ManeuverPhase::Airborne { launched_ms, climb: m_climb, want_air_roll, want_double_jump, did_air_roll } => {
                if inp.grounded && inp.now_ms.saturating_sub(launched_ms) >= 180 {
                    // `grounded_ticks >= 2` already enforces landing stability; skip extra 40ms Recovery wait.
                    self.maneuver = ManeuverPhase::Grounded;
                    self.double_at_ms = None;
                    self.can_double_jump = true;
                    self.air_redirected = false;
                } else if inp.aiming && (want_air_roll || want_double_jump || !did_air_roll) {
                    // Жёсткое прерывание #3: перехват боя `aim.rs` навсегда отменяет отложенные воздушные продолжения в этом прыжке.
                    self.maneuver = ManeuverPhase::Airborne {
                        launched_ms,
                        climb: m_climb,
                        want_air_roll: false,
                        want_double_jump: false,
                        did_air_roll: true,
                    };
                    self.double_at_ms = None;
                }
            }
            ManeuverPhase::Recovery { until_ms } => {
                if !inp.grounded && !self.landing_slide_fired {
                    self.maneuver = ManeuverPhase::Airborne {
                        launched_ms: inp.now_ms,
                        climb: false,
                        want_air_roll: false,
                        want_double_jump: false,
                        did_air_roll: false,
                    };
                } else if inp.grounded && inp.now_ms >= until_ms {
                    self.maneuver = ManeuverPhase::Grounded;
                    self.landing_slide_fired = false;
                }
            }
        }

        if inp.grounded && inp.now_ms.saturating_sub(self.last_bj_ms) > 220 {
            self.double_at_ms = None;
            self.can_double_jump = true;
            self.air_redirected = false;
        }

        let steer = inp.parkour_on && !inp.aiming;
        let blocked_ceiling = ceil_above && (climb || (stop_dist < 4.0 && stop_dy > 3.5));
        let bj_stop = if inp.extracting { 4.5 } else { inp.tp.bj_stop };
        let roll_stop = if inp.extracting { 2.5 } else { inp.tp.roll_stop };
        let bj_min_eff = if speed > 26.0 { inp.tp.bj_min.max(10.0) } else { inp.tp.bj_min };
        let base_pitch = (out.look_dir[1]).clamp(-0.6, 0.9).asin();
        let clear_pitch = if climb {
            Some(base_pitch)
        } else if bj_clear >= bj_min_eff {
            if let Some(g) = inp.geom {
                let arc_max = inp.tp.arc_max_dist_m.clamp(3.2, 12.0);
                let check_dist = (bj_clear - 0.8).clamp(3.0, arc_max);
                let check_dur = (check_dist / self.ballistic.bj_vh.max(12.0)).clamp(0.20, 0.48);
                pick_clear_pitch(g, inp.dynamic_obstacles, inp.player, straight_dir, base_pitch, check_dur, self.ballistic)
            } else {
                Some(base_pitch)
            }
        } else {
            Some(base_pitch)
        };
        let arc_ok = clear_pitch.is_some();
        out.arc_ok = arc_ok;
        if let Some(cp) = clear_pitch {
            if !climb && (cp - base_pitch).abs() > 0.05 {
                let d_xz = (out.look_pt[0] - inp.player[0]).hypot(out.look_pt[2] - inp.player[2]).max(2.0);
                out.look_pt[1] = inp.player[1] + HEAD + d_xz * cp.tan();
            }
        }
        // H1.3: в лифте (`MovingPlatform`) подавляем BJ и прыжки, чтобы не застревать в потолке шахты.
        let on_elevator = inp.dynamic_obstacles.iter().any(|o| {
            o.kind == crate::geometry::DynamicObstacleKind::MovingPlatform
                && inp.player[0] >= o.lo[0] - 0.5 && inp.player[0] <= o.hi[0] + 0.5
                && inp.player[2] >= o.lo[2] - 0.5 && inp.player[2] <= o.hi[2] + 0.5
                && (inp.player[1] - o.hi[1]).abs() < 1.2
        });
        // H3.2: рядом с целью захвата/интерактивной точкой на одном этаже не прыгаем и не перекатываемся вокруг неё.
        // H1.4a: не запускаем высокий BJ в закрытую дверь `< 5.5 м` (иначе врезаемся в верхнюю арку двери).
        let near_target = !inp.extracting && !climb && stop_dist < 4.5 && stop_dy < 1.5;
        let bj_straight = bj_clear >= bj_min_eff && ceil_ok && arc_ok && stop_dist >= bj_stop && !near_target && !door_in_bj_range && !on_elevator;
        let roll_straight = roll_clear >= inp.tp.roll_min && stop_dist >= roll_stop && !down && (!inp.aiming || moving_forward) && (!near_target || stop_dist >= 4.0);
        let (low_step_ahead, vault_ahead) = low_step_and_vault(inp.geom, inp.player, raw_xz, goal_dy, climb, ceil_above);
        let bj_cd_ok = (self.last_bj_ms == 0 || inp.now_ms.saturating_sub(self.last_bj_ms) > bj_every) && !self.in_retry_step_back(inp.now_ms);
        out.bj_reject = bj_reject_reason(
            inp.parkour_on, inp.aiming, inp.grounded, aligned, blocked_ceiling, bj_cd_ok,
            climb, ceil_above, bj_clear, bj_min_eff, ceil_ok && arc_ok, stop_dist, bj_stop,
        );

        // Обработка `Interactive Barrier`:
        // 1. Разрушаемая решётка (`Hatch`) на пути -> удар ближнего боя [E] с наведением на решётку.
        if rlen > 0.2 && !inp.interactive_barriers.is_empty() {
            let fdir = [raw_xz[0] / rlen, raw_xz[1] / rlen];
            let rdir = right_xz(fdir);
            if let Some(grate) = inp.interactive_barriers.iter()
                .filter(|b| b.kind == InteractiveBarrierKind::DestructibleGrate)
                .filter(|b| (b.pos[1] - inp.player[1]).abs() < 2.2)
                .filter_map(|b| {
                    let rx = b.pos[0] - inp.player[0];
                    let rz = b.pos[2] - inp.player[2];
                    let along = rx * fdir[0] + rz * fdir[1];
                    let lat = (rx * rdir[0] + rz * rdir[1]).abs();
                    (along > -0.3 && along < 3.6 && lat < 1.35).then_some((along, b.pos))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
            {
                out.interactive_target = Some(grate.1);
                out.look_pt = [grate.1[0], grate.1[1] + 0.5, grate.1[2]];
                if grate.0 < 2.6 && inp.now_ms.saturating_sub(self.last_melee_ms) > 450 {
                    out.do_melee = true;
                    self.last_melee_ms = inp.now_ms;
                    out.action = "Сломать решётку [E]";
                    return out;
                }
            }
        }

        // 2. Закрытая дверь: в первые 1000 мс ждём открытия; дольше — эскалация к ближайшей консоли [X] (не более 2 попыток).
        if dyn_door_ahead {
            out.keys[4] = false;
            if out.door_wait_ms >= 1000 && !inp.interactive_barriers.is_empty() {
                self.console_attempts.retain(|&(_, _, until)| inp.now_ms < until);
                let best_console = inp.interactive_barriers.iter()
                    .filter(|b| b.kind == InteractiveBarrierKind::ConsoleX)
                    .filter(|b| (b.pos[1] - inp.player[1]).abs() < 3.0)
                    .filter(|b| {
                        let k = quant_key(b.pos);
                        self.console_attempts.iter().find(|&&(ck, _, _)| ck == k).is_none_or(|&(_, cnt, _)| cnt < 2)
                    })
                    .filter_map(|b| {
                        let d = dxz(inp.player, b.pos);
                        (d < 15.0).then_some((d, b.pos))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((cdist, cpos)) = best_console {
                    out.interactive_target = Some(cpos);
                    out.look_pt = [cpos[0], cpos[1] + HEAD * 0.7, cpos[2]];
                    if cdist < 2.2 {
                        out.keys = [false; 5];
                        if inp.now_ms.saturating_sub(self.last_interact_ms) >= 400 {
                            out.do_interact_x = true;
                            self.last_interact_ms = inp.now_ms;
                            let k = quant_key(cpos);
                            if let Some(entry) = self.console_attempts.iter_mut().find(|(ck, _, _)| *ck == k) {
                                entry.1 = entry.1.saturating_add(1);
                                entry.2 = inp.now_ms.saturating_add(45_000);
                            } else {
                                self.console_attempts.push((k, 1, inp.now_ms.saturating_add(45_000)));
                            }
                            out.action = "Консоль двери [X]";
                        }
                    } else {
                        let to_c = [cpos[0] - inp.player[0], cpos[2] - inp.player[2]];
                        let rel_cx = to_c[0] * cam_r[0] + to_c[1] * cam_r[1];
                        let rel_cz = to_c[0] * inp.cam_forward[0] + to_c[1] * inp.cam_forward[1];
                        let [cw, ca, cs, cd] = keys_for([rel_cx, rel_cz]);
                        out.keys = [cw, ca, cs, cd, inp.sprint_on && cdist > 2.5];
                        out.action = "К консоли [X]";
                    }
                    return out;
                }
            }
            out.action = "Дверь (ожидание)";
            return out;
        }

        // Фаза полёта (`Airborne`): выход из внешнего потока (водопад/струя/батут), `Air Redirect` и цепочки.
        if let ManeuverPhase::Airborne { launched_ms, climb: m_climb, want_air_roll, want_double_jump, did_air_roll } = self.maneuver {
            let dt_flight = inp.now_ms.saturating_sub(launched_ms);
            if external_lift && !climb {
                // Персонажа поднимает внешний поток/водопад: гасим Double Jump и вылетаем горизонтальным AirRoll.
                self.double_at_ms = None;
                if !did_air_roll && (!inp.aiming || moving_forward) && inp.now_ms.saturating_sub(self.last_roll_ms) > roll_every {
                    out.do_air_roll = true;
                    self.counters.air_rolls += 1;
                    self.last_roll_ms = inp.now_ms;
                    self.maneuver = ManeuverPhase::Airborne {
                        launched_ms,
                        climb: m_climb,
                        want_air_roll: false,
                        want_double_jump: false,
                        did_air_roll: true,
                    };
                    out.action = "Выход из потока (Roll)";
                } else {
                    self.maneuver = ManeuverPhase::Airborne {
                        launched_ms,
                        climb: m_climb,
                        want_air_roll: false,
                        want_double_jump: false,
                        did_air_roll,
                    };
                    out.action = "Поток (выход)";
                }
                return out;
            }
            if wall_ahead_air && !self.air_redirected && inp.now_ms.saturating_sub(self.last_air_redirect_ms) > 500 {
                self.double_at_ms = None;
                self.maneuver = ManeuverPhase::Airborne {
                    launched_ms,
                    climb: m_climb,
                    want_air_roll: false,
                    want_double_jump: false,
                    did_air_roll: true,
                };
                if !did_air_roll && (!inp.aiming || moving_forward) && inp.now_ms.saturating_sub(self.last_roll_ms) > roll_every {
                    out.do_air_roll = true;
                    self.counters.air_redirects += 1;
                    self.last_roll_ms = inp.now_ms;
                    self.air_redirected = true;
                    self.last_air_redirect_ms = inp.now_ms;
                    out.action = "Air Redirect (Roll)";
                } else if self.can_double_jump && inp.now_ms.saturating_sub(self.last_bj_ms) > 160 && roll_clear >= 4.0 && out.goal_angle_deg.abs() > 30.0 {
                    out.do_double_jump = true;
                    self.counters.air_redirects += 1;
                    self.can_double_jump = false;
                    self.air_redirected = true;
                    self.last_air_redirect_ms = inp.now_ms;
                    out.action = "Air Redirect";
                }
            } else if want_double_jump && self.can_double_jump && !inp.aiming
                && dt_flight >= double_after
                && (inp.vel[1] <= (if climb_dy > 2.2 { 3.0 } else { 1.5 }) || dt_flight >= double_after + 140)
                && end[1] - inp.player[1] > 0.6
            {
                out.do_double_jump = true;
                self.counters.double_jumps += 1;
                self.can_double_jump = false;
                self.double_at_ms = None;
                self.maneuver = ManeuverPhase::Airborne {
                    launched_ms,
                    climb: m_climb,
                    want_air_roll,
                    want_double_jump: false,
                    did_air_roll,
                };
                out.action = "Double Jump";
            } else if want_air_roll && !did_air_roll && !inp.aiming && dt_flight >= air_roll_after {
                let roll_need = inp.tp.bj_roll.min(3.0).max(2.6);
                // Горизонтальная проверка 3D-капсулы Air Roll (3.0 м вперёд на уровне тела).
                let air_arc_clear = {
                    let cap = crate::geometry::Capsule::AIRBORNE;
                    let p0 = [inp.player[0], inp.player[1] + 0.55, inp.player[2]];
                    let p1 = [p0[0] + inp.cam_forward[0] * 3.0, p0[1], p0[2] + inp.cam_forward[1] * 3.0];
                    !capsule_hits_dynamic_ex(p0, p1, cap, inp.dynamic_obstacles, true)
                        && inp.geom.is_none_or(|g| !g.capsule_blocked(p0, p1, cap))
                };
                if dt_flight > 360 {
                    // Окно прошло, коридор не открылся — спокойно долетаем без мусорного нажатия.
                    self.maneuver = ManeuverPhase::Airborne {
                        launched_ms,
                        climb: m_climb,
                        want_air_roll: false,
                        want_double_jump,
                        did_air_roll: false,
                    };
                    out.action = "Полёт";
                } else if (m_climb || roll_clear >= roll_need) && air_arc_clear && stop_dist >= roll_stop && !wall_ahead_air {
                    out.do_air_roll = true;
                    self.counters.air_rolls += 1;
                    self.last_roll_ms = inp.now_ms;
                    self.maneuver = ManeuverPhase::Airborne {
                        launched_ms,
                        climb: m_climb,
                        want_air_roll: false,
                        want_double_jump,
                        did_air_roll: true,
                    };
                    out.action = "Air Roll";
                } else {
                    out.action = "Полёт";
                }
            } else {
                out.action = "Полёт";
            }
            return out;
        }

        // Фазы `Launching` и `Recovery`: соблюдаем `Maneuver Commitment`, не дёргаем новые кнопки.
        if !matches!(self.maneuver, ManeuverPhase::Grounded) {
            out.action = if matches!(self.maneuver, ManeuverPhase::Launching { .. }) { "Старт BJ" } else { "Восстановление" };
            return out;
        }

        // Двухступенчатый `Maneuver Planner` на земле (мгновенный старт на первом подтверждённом тике опоры).
        let grounded_ready = self.grounded_ticks >= 1;
        let urgent_bj = (climb && !ceil_above)
            || (flat_gap_jump && !ceil_above)
            || dyn_vault_top.is_some()
            || (!near_target && inp.stuck_for_ms > STUCK_BJ_MS && (low_step_ahead || vault_ahead || bj_clear >= 3.0) && !ceil_above);

        // Запрет «воровства слота»: используем чистоту коридора по `straight_dir` (`bj_clear_corridor`),
        // чтобы на выходе из поворота (камера ещё смотрит в стену) `Ground Roll` не воровал слот у `BJ`.
        let bj_waiting_align = steer && !aligned && !blocked_ceiling && bj_cd_ok
            && bj_clear_corridor >= bj_min_eff && ceil_ok && stop_dist >= bj_stop && !climb && !down;

        #[derive(Clone, Copy, PartialEq, Eq)]
        enum PlannedMove {
            Sprint,
            GroundRoll,
            BulletJump { air_roll: bool, double_jump: bool, action: &'static str },
            Jump,
        }

        let mut chosen = PlannedMove::Sprint;
        if grounded_ready && steer && aligned && !blocked_ceiling && bj_cd_ok && urgent_bj {
            let climbing_up = climb || vault_ahead || dyn_vault_top.is_some();
            chosen = PlannedMove::BulletJump {
                air_roll: (climbing_up && climb_dy > 4.0) || (!climbing_up && flat_gap_jump),
                double_jump: climbing_up && climb_dy > 1.1,
                action: if dyn_vault_top.is_some() {
                    "Барьер BJ"
                } else if climbing_up {
                    "Балкон BJ"
                } else {
                    "Bullet Jump"
                },
            };
        } else if grounded_ready && inp.parkour_on && !inp.stuck && !climb {
            // Стадия 1 (физические гейты) + Стадия 2 (скоринг эффективного прогресса Δs / Δt).
            let mut best_score = speed.max(8.5);
            let roll_cd_ok = (self.last_roll_ms == 0 || inp.now_ms.saturating_sub(self.last_roll_ms) > roll_every)
                && (self.last_bj_ms == 0 || inp.now_ms.saturating_sub(self.last_bj_ms) > 220);

            if roll_straight && !bj_waiting_align && roll_cd_ok && (!ceil_ok || bj_clear < bj_min_eff || inp.aiming || hazard_ahead) {
                let d_roll = roll_clear.min(6.0);
                let score_roll = if (roll_clear >= 4.0 && speed < 13.5) || hazard_ahead {
                    (d_roll / 0.42).max(14.5)
                } else {
                    d_roll / 0.45
                };
                if score_roll > best_score {
                    best_score = score_roll;
                    chosen = PlannedMove::GroundRoll;
                }
            }
            if !hazard_ahead && steer && aligned && !blocked_ceiling && bj_cd_ok && bj_straight {
                let d_bj = bj_clear.min(10.5);
                let score_bj = d_bj / 0.62;
                if score_bj > best_score {
                    best_score = score_bj;
                    chosen = PlannedMove::BulletJump {
                        air_roll: false,
                        double_jump: false,
                        action: "Bullet Jump",
                    };
                }
                let combo_min = 8.0f32.max(bj_min_eff + 1.5);
                if bj_clear >= combo_min && roll_clear >= combo_min && stop_dist >= bj_stop + 2.0 {
                    // AirRoll fires mid-BJ flight, boosting effective corridor speed (~20 m/s) over plain BJ (~16 m/s).
                    let d_combo = bj_clear.min(15.5);
                    let score_combo = d_combo / 0.52;
                    if score_combo > best_score {
                        chosen = PlannedMove::BulletJump {
                            air_roll: true,
                            double_jump: false,
                            action: "BJ -> AirRoll",
                        };
                    }
                }
            }
        }

        if matches!(chosen, PlannedMove::Sprint)
            && grounded_ready
            && !near_target
            && !on_elevator
            && ((climb && !steer)
                || (low_step_ahead && (inp.stuck || speed < 4.5))
                || (inp.stuck && vault_ahead)
                || (down && (close_block || chest_wall) && speed < 6.5 && !ceil_above)
                || (inp.stuck && inp.stuck_for_ms >= 450 && !ceil_above))
            && !blocked_ceiling
            && inp.now_ms.saturating_sub(self.last_jump_ms) > 420
        {
            chosen = PlannedMove::Jump;
        } else if matches!(chosen, PlannedMove::Sprint)
            && grounded_ready
            && !near_target
            && inp.parkour_on
            && inp.stuck
            && inp.stuck_for_ms >= 900
            && (!inp.aiming || moving_forward)
            && (self.last_roll_ms == 0 || inp.now_ms.saturating_sub(self.last_roll_ms) > roll_every.max(350))
        {
            chosen = PlannedMove::GroundRoll;
        }

        match chosen {
            PlannedMove::BulletJump { air_roll, double_jump, action } => {
                out.do_bj = true;
                self.counters.bullet_jumps += 1;
                self.last_bj_ms = inp.now_ms;
                self.bj_calibrated = false;
                self.air_redirected = false;
                if inp.route_jumps[s] && end[1] > inp.player[1] + 0.8 {
                    self.active_link_bj_ms = Some(inp.now_ms);
                }
                self.double_at_ms = double_jump.then(|| inp.now_ms + double_after);
                self.maneuver = ManeuverPhase::Launching {
                    started_ms: inp.now_ms,
                    climb: climb || vault_ahead || dyn_vault_top.is_some(),
                    want_air_roll: air_roll,
                    want_double_jump: double_jump,
                };
                out.action = action;
            }
            PlannedMove::GroundRoll => {
                out.do_ground_roll = true;
                self.counters.ground_rolls += 1;
                self.last_roll_ms = inp.now_ms;
                self.maneuver = ManeuverPhase::Recovery { until_ms: inp.now_ms + 80 };
                out.action = "Перекат";
            }
            PlannedMove::Jump => {
                out.do_jump = true;
                self.counters.jumps += 1;
                self.last_jump_ms = inp.now_ms;
                out.action = "Прыжок";
            }
            PlannedMove::Sprint => {
                if bj_waiting_align {
                    out.action = "Sprint (align BJ)";
                } else if inp.parkour_on && path_straight < inp.tp.roll_min && !climb && !down {
                    out.action = "Sprint (turn)";
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pit_escape_bj_schedules_double_jump_that_survives_backtrack_reset() {
        let mut eng = WalkEngine::new();
        let tp = TuneParams::default();
        eng.trigger_pit_escape_bj(1_000, tp);
        eng.reset_for_backtrack(true);
        assert!(!eng.take_scheduled_double_jump(1_100), "Double Jump must wait for double_after_ms");
        assert!(eng.take_scheduled_double_jump(1_200), "Double Jump must fire after pit-escape BJ even after backtrack reset");
        assert!(!eng.take_scheduled_double_jump(1_400), "Double Jump fires once per launch");
        assert_eq!(eng.counters.bullet_jumps, 1);
        assert_eq!(eng.counters.double_jumps, 1);
    }

    #[test]
    fn is_grounded_detects_physx_floor_off_navmesh_and_clears_on_launch() {
        let floor = Geometry::from_tris(vec![
            [[-5.0, 0.0, -5.0], [5.0, 0.0, -5.0], [5.0, 0.0, 5.0]],
            [[-5.0, 0.0, -5.0], [5.0, 0.0, 5.0], [-5.0, 0.0, 5.0]],
        ]);
        assert!(is_grounded(Some(&floor), None, [0.0, 0.05, 0.0], 0.0), "pit floor off navmesh reads grounded");
        assert!(!is_grounded(Some(&floor), None, [0.0, 0.05, 0.0], 6.5), "upward launch clears grounded immediately");
        assert!(!is_grounded(Some(&floor), Some(0.0), [0.0, 0.85, 0.0], 0.0), "mid-air above GROUND_DY is not grounded");
    }

    #[test]
    fn hard_landing_triggers_landing_slide_and_aiming_allows_forward_roll_only() {
        let mut eng = WalkEngine::new();
        let tp = TuneParams::default();
        let pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 30.0]];
        let jumps = [false];
        // Airborne peak at y=7.0 -> land at y=0.0 triggers Landing Slide (heavy-landing cancel).
        let air = TickInput {
            now_ms: 100, player: [0.0, 7.0, 0.0], vel: [0.0, -3.0, 5.0],
            cam_forward: [0.0, 1.0], grounded: false, nav: None, geom: None,
            dynamic_obstacles: &[], interactive_barriers: &[], route_pts: &pts, route_jumps: &jumps, stop: [0.0, 0.0, 30.0],
            extracting: false, parkour_on: true, sprint_on: true, aiming: false,
            stuck: false, stuck_for_ms: 0, aligned_override: None, tp,
        };
        let _ = eng.tick(&air);
        let land = TickInput { now_ms: 500, player: [0.0, 0.0, 2.0], vel: [0.0, 0.0, 5.0], grounded: true, ..air };
        let out_land = eng.tick(&land);
        assert!(out_land.do_landing_slide, "hard landing (>4.5m drop) should trigger Landing Slide");
        assert!(!out_land.do_ground_roll, "Landing Slide replaces Hard Landing Roll");

        // After recovery + 2 grounded ticks, aiming while moving forward suppresses BJ and allows Ground Roll,
        // and the next tick respects Recovery commitment without double-firing.
        let out_aim = eng.tick(&TickInput { now_ms: 700, aiming: true, ..land });
        assert!(!out_aim.do_bj, "aiming must suppress Bullet Jump");
        assert!(out_aim.do_ground_roll, "aiming while moving forward allows Ground Roll");
        assert_eq!(out_aim.bj_reject, "aiming");
        let out_rec = eng.tick(&TickInput { now_ms: 740, aiming: true, ..land });
        assert!(!out_rec.do_ground_roll, "Recovery commitment prevents immediate double roll");
    }

    #[test]
    fn maneuver_planner_downgrades_before_turns_blocks_roll_slot_stealing_and_chains_in_flight() {
        let tp = TuneParams::default();
        fn make_inp<'a>(
            now_ms: u64,
            pts: &'a [[f32; 3]],
            jumps: &'a [bool],
            stop: [f32; 3],
            grounded: bool,
            vel: [f32; 3],
            aligned: Option<bool>,
            aiming: bool,
            tp: TuneParams,
        ) -> TickInput<'a> {
            TickInput {
                now_ms, player: [0.0, 0.0, 0.0], vel, cam_forward: [0.0, 1.0], grounded,
                nav: None, geom: None, dynamic_obstacles: &[], interactive_barriers: &[],
                route_pts: pts, route_jumps: jumps, stop, extracting: false,
                parkour_on: true, sprint_on: true, aiming, stuck: false, stuck_for_ms: 0,
                aligned_override: aligned, tp,
            }
        }

        // 1. >= 14m straight -> BJ -> AirRoll; 9m before 90° turn -> BJ only; 5.5m -> Ground Roll; 3m -> Sprint (turn).
        let long_pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 20.0]];
        let mut eng_long = WalkEngine::new();
        let o_long = eng_long.tick(&make_inp(100, &long_pts, &[false], [0.0, 0.0, 20.0], true, [0.0, 0.0, 6.0], Some(true), false, tp));
        assert!(o_long.do_bj && o_long.action == "BJ -> AirRoll", "long straight picks BJ -> AirRoll, got {}", o_long.action);

        // Flight-state Air Roll fires in 140..360ms window after liftoff when corridor stays clear.
        let o_air_early = eng_long.tick(&make_inp(180, &long_pts, &[false], [0.0, 0.0, 20.0], false, [0.0, 5.0, 16.0], Some(true), false, tp));
        assert!(!o_air_early.do_air_roll, "Air Roll must wait for flight window >= 140ms");
        let o_air_ok = eng_long.tick(&make_inp(260, &long_pts, &[false], [0.0, 0.0, 20.0], false, [0.0, 2.0, 16.0], Some(true), false, tp));
        assert!(o_air_ok.do_air_roll, "Air Roll fires inside flight window when clear");

        let med_pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 6.5], [15.0, 0.0, 6.5]];
        let mut eng_med = WalkEngine::new();
        let o_med = eng_med.tick(&make_inp(100, &med_pts, &[false, false], [15.0, 0.0, 6.5], true, [0.0, 0.0, 6.0], Some(true), false, tp));
        assert!(o_med.do_bj && o_med.action == "Bullet Jump", "6.5m before turn picks clean BJ without AirRoll, got {}", o_med.action);

        let short_pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 5.0], [15.0, 0.0, 5.0]];
        let mut eng_short = WalkEngine::new();
        let o_short = eng_short.tick(&make_inp(100, &short_pts, &[false, false], [15.0, 0.0, 5.0], true, [0.0, 0.0, 6.0], Some(true), false, tp));
        assert!(o_short.do_ground_roll && !o_short.do_bj, "5.0m before turn downgrades to Ground Roll");

        let tight_pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 3.2], [15.0, 0.0, 3.2]];
        let mut eng_tight = WalkEngine::new();
        let o_tight = eng_tight.tick(&make_inp(100, &tight_pts, &[false, false], [15.0, 0.0, 3.2], true, [0.0, 0.0, 6.0], Some(true), false, tp));
        assert!(!o_tight.do_bj && !o_tight.do_ground_roll && o_tight.action == "Sprint (turn)", "3.2m before turn stays Sprint");

        // 2. Slot-stealing guard: clear BJ straight while camera is still turning (!aligned) must NOT fire Ground Roll.
        let mut eng_align = WalkEngine::new();
        let o_align = eng_align.tick(&make_inp(100, &long_pts, &[false], [0.0, 0.0, 20.0], true, [0.0, 0.0, 6.0], Some(false), false, tp));
        assert!(!o_align.do_ground_roll && !o_align.do_bj && o_align.action == "Sprint (align BJ)", "must not steal BJ slot with Ground Roll");

        // 3. Hard interrupt #3: aiming takeover in flight cancels pending Air Roll cleanly.
        let mut eng_int = WalkEngine::new();
        let _ = eng_int.tick(&make_inp(100, &long_pts, &[false], [0.0, 0.0, 20.0], true, [0.0, 0.0, 6.0], Some(true), false, tp));
        let _ = eng_int.tick(&make_inp(160, &long_pts, &[false], [0.0, 0.0, 20.0], false, [0.0, 5.0, 16.0], Some(true), true, tp));
        let o_after = eng_int.tick(&make_inp(260, &long_pts, &[false], [0.0, 0.0, 20.0], false, [0.0, 2.0, 16.0], Some(true), false, tp));
        assert!(!o_after.do_air_roll, "aiming takeover must cancel pending Air Roll permanently for that jump");

        // 4. Slot-stealing guard with real PhysX wall along cam_forward (rounding corner onto clear +Z straight).
        let side_wall = Geometry::from_tris(vec![
            [[1.2, 0.0, -2.0], [1.2, 0.0, 4.0], [1.2, 3.0, 4.0]],
            [[1.2, 0.0, -2.0], [1.2, 3.0, 4.0], [1.2, 3.0, -2.0]],
        ]);
        let mut eng_corner = WalkEngine::new();
        let o_corner = eng_corner.tick(&TickInput {
            now_ms: 100, player: [0.0, 0.0, 0.0], vel: [0.0, 0.0, 6.0], cam_forward: [1.0, 0.0],
            grounded: true, nav: None, geom: Some(&side_wall), dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &long_pts, route_jumps: &[false], stop: [0.0, 0.0, 20.0], extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, stuck: false, stuck_for_ms: 0,
            aligned_override: Some(false), tp,
        });
        assert!(!o_corner.do_ground_roll && o_corner.action == "Sprint (align BJ)", "cam_forward wall must not let Roll steal BJ slot, got {}", o_corner.action);

        // 5. Pre-touchdown Landing Slide in mid-air stays in Recovery on touchdown (never flips back to Airborne).
        let floor = Geometry::from_tris(vec![
            [[-5.0, 0.0, -5.0], [5.0, 0.0, -5.0], [5.0, 0.0, 5.0]],
            [[-5.0, 0.0, -5.0], [5.0, 0.0, 5.0], [-5.0, 0.0, 5.0]],
        ]);
        let mut eng_drop = WalkEngine::new();
        let _ = eng_drop.tick(&TickInput {
            now_ms: 100, player: [0.0, 7.0, 0.0], vel: [0.0, -2.0, 4.0], cam_forward: [0.0, 1.0],
            grounded: false, nav: None, geom: Some(&floor), dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &long_pts, route_jumps: &[false], stop: [0.0, 0.0, 20.0], extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, stuck: false, stuck_for_ms: 0,
            aligned_override: Some(true), tp,
        });
        let o_pre = eng_drop.tick(&TickInput {
            now_ms: 400, player: [0.0, 1.2, 1.0], vel: [0.0, -6.0, 4.0], cam_forward: [0.0, 1.0],
            grounded: false, nav: None, geom: Some(&floor), dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &long_pts, route_jumps: &[false], stop: [0.0, 0.0, 20.0], extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, stuck: false, stuck_for_ms: 0,
            aligned_override: Some(true), tp,
        });
        assert!(o_pre.do_landing_slide, "pre-touchdown drop >4.5m triggers Landing Slide");
        let o_touch = eng_drop.tick(&TickInput {
            now_ms: 440, player: [0.0, 0.0, 1.2], vel: [0.0, 0.0, 4.0], cam_forward: [0.0, 1.0],
            grounded: true, nav: None, geom: Some(&floor), dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &long_pts, route_jumps: &[false], stop: [0.0, 0.0, 20.0], extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, stuck: false, stuck_for_ms: 0,
            aligned_override: Some(true), tp,
        });
        assert_eq!(o_touch.action, "Восстановление", "touchdown after pre-touchdown Landing Slide must stay in Recovery, not Airborne");
    }

    #[test]
    fn camera_arbiter_stays_silent_inside_deadzone_and_bounds_angular_acceleration() {
        let mut cam = CameraArbiter::new();
        // Inside deadzone (< 0.015 rad): zero mouse output, no micro-jitter.
        let s_small = cam.step(0.01, -0.008, 0.02, 100, 1080.0, false);
        assert_eq!((s_small.dx_px, s_small.dy_px), (0, 0), "must stay silent inside deadzone");

        // Sudden 180-degree target flip: converges smoothly with bounded acceleration and no overshoot spike.
        let mut yaw = 0.0f32;
        let target = std::f32::consts::PI;
        let mut prev_vel = 0.0f32;
        let mut max_accel = 0.0f32;
        for step in 0..60 {
            let mut err = target - yaw;
            while err > std::f32::consts::PI { err -= std::f32::consts::TAU; }
            while err < -std::f32::consts::PI { err += std::f32::consts::TAU; }
            let out = cam.step(err, 0.0, 0.02, 200 + step * 20, 1080.0, false);
            let vel = out.dyaw_rad / 0.02;
            let accel = (vel - prev_vel).abs() / 0.02;
            max_accel = max_accel.max(accel);
            prev_vel = vel;
            yaw += out.dyaw_rad;
        }
        assert!(max_accel <= 75.0, "angular acceleration must be slew-rate bounded, got {max_accel}");
        assert!((target - yaw).abs() < 0.08, "must converge cleanly within 1.2s, remaining err={}", (target - yaw).abs());
    }

    #[test]
    fn camera_arbiter_blends_after_aim_handoff_and_grants_brief_critical_priority() {
        let mut cam = CameraArbiter::new();
        cam.on_aim_active(1_000);
        assert!(!cam.has_critical_priority(1_000));
        // Immediately after aim releases (1_020 ms), navigation turn starts blended/soft.
        let early = cam.step(1.0, 0.0, 0.02, 1_020, 1080.0, false);
        let mut cam_fresh = CameraArbiter::new();
        let full = cam_fresh.step(1.0, 0.0, 0.02, 1_020, 1080.0, false);
        assert!(early.dyaw_rad.abs() < full.dyaw_rad.abs() * 0.5, "handoff must ramp smoothly: early={} vs full={}", early.dyaw_rad, full.dyaw_rad);

        // Critical parkour alignment takes brief priority (~420 ms) and expires cleanly.
        cam.request_critical_priority(2_000);
        assert!(cam.has_critical_priority(2_200));
        assert!(!cam.has_critical_priority(2_600));
    }

    #[test]
    fn pit_escape_launches_immediately_on_first_grounded_tick_without_stuck_timer() {
        // Валидный пол на y=3.0 (x=0..8, z=2..10), игрок упал в яму на y=0.0 у z=0.5 (вне NavMesh).
        let mut verts = Vec::new();
        let mut edges = Vec::new();
        let (nx, nz) = (8usize, 8usize);
        for iz in 0..=nz {
            for ix in 0..=nx {
                verts.push([ix as f32, 3.0, 2.0 + iz as f32]);
            }
        }
        let idx = |ix: usize, iz: usize| (iz * (nx + 1) + ix) as u16;
        let mut edge_map = std::collections::HashMap::<(u16, u16), Vec<u16>>::new();
        let mut pid = 0u16;
        for iz in 0..nz {
            for ix in 0..nx {
                let (a, b, c, d) = (idx(ix, iz), idx(ix + 1, iz), idx(ix + 1, iz + 1), idx(ix, iz + 1));
                for tri in [[a, b, c], [a, c, d]] {
                    for e in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
                        let k = if e.0 < e.1 { e } else { (e.1, e.0) };
                        edge_map.entry(k).or_default().push(pid);
                    }
                    pid += 1;
                }
            }
        }
        for ((a, b), ps) in edge_map {
            edges.push([a, b, ps[0], *ps.get(1).unwrap_or(&0xFFFF)]);
        }
        let nav = Nav::build_linked_geom(&[crate::nav::RawMesh { verts, edges }], &[], None);
        let mut eng = WalkEngine::new();
        let pts = [[4.0, 3.0, 3.0], [4.0, 3.0, 9.0]];
        let jumps = [false];
        let inp = TickInput {
            now_ms: 500,
            player: [4.0, 0.0, 0.5],
            vel: [0.0; 3],
            cam_forward: [0.0, 1.0],
            grounded: true,
            nav: Some(&nav),
            geom: None,
            dynamic_obstacles: &[],
            interactive_barriers: &[],
            route_pts: &pts,
            route_jumps: &jumps,
            stop: [4.0, 3.0, 9.0],
            extracting: false,
            parkour_on: true,
            sprint_on: true,
            aiming: false,
            stuck: false,
            stuck_for_ms: 0,
            aligned_override: Some(true),
            tp: TuneParams::default(),
        };
        let out = eng.tick(&inp);
        assert!(out.pit_escape, "must recognize off-navmesh pit immediately");
        assert!(out.do_bj, "must fire Pit Escape Bullet Jump on first grounded tick without stuck timer");
        assert!(out.critical_camera, "Pit Escape must request critical Camera Arbiter priority");
        assert!(out.look_pt[1] > 3.5, "must aim upward toward valid floor portal, got {:?}", out.look_pt);
    }

    #[test]
    fn ballistic_arc_check_adapts_via_ema_and_rejects_blocked_parabola() {
        let mut prof = BallisticProfile::default();
        let base_vh = prof.bj_vh;
        // Fast modded Warframe launches at 26 m/s horizontally: EMA should pull estimate upward smoothly.
        for _ in 0..4 {
            prof.observe_launch(26.0, 9.5);
        }
        assert!(prof.bj_vh > base_vh + 3.0 && prof.bj_vh <= 26.5, "EMA should adapt vh upward, got {}", prof.bj_vh);
        assert!(prof.bj_vv > 8.0, "EMA should adapt vv upward, got {}", prof.bj_vv);

        // Low ceiling beam at z=4.0, y=2.1..3.0 blocks a high-pitched arc, while flat/lower pitch passes.
        let beam = Geometry::from_tris(vec![
            [[-2.0, 2.1, 3.8], [2.0, 2.1, 3.8], [2.0, 3.0, 3.8]],
            [[-2.0, 2.1, 3.8], [2.0, 3.0, 3.8], [-2.0, 3.0, 3.8]],
        ]);
        assert!(!ballistic_arc_check(&beam, [0.0, 0.0, 0.0], [0.0, 1.0], 0.45, 0.55, BallisticProfile::default()), "high arc into ceiling beam must be rejected");
        assert!(ballistic_arc_check(&beam, [0.0, 0.0, 0.0], [0.0, 1.0], -0.10, 0.35, BallisticProfile::default()), "low flat arc under beam must pass");
    }

    #[test]
    fn parkour_link_failure_retries_once_with_step_back_and_pitch_boost_then_bans_for_30s() {
        let mut eng = WalkEngine::new();
        let edge_a = [0.0, 0.0, 0.0];
        let edge_b = [0.0, 4.0, 2.5];
        // Failure #1: triggers step-back retry + +10 deg pitch boost, does NOT ban yet.
        let r1 = eng.report_parkour_link_failure(edge_a, edge_b, 1_000);
        assert!(r1.is_none(), "first failure must retry instead of banning");
        assert!(eng.retry_pitch_boost_rad() > 0.12, "first failure must boost launch pitch");
        assert!(eng.in_retry_step_back(1_100), "first failure must step back briefly");

        // Failure #2 on same link: bans edge for 30s and returns midpoint for immediate reroute.
        let r2 = eng.report_parkour_link_failure(edge_a, edge_b, 3_000);
        assert!(r2.is_some(), "second consecutive failure must ban link and return midpoint");
        assert!(eng.is_link_banned(edge_a, edge_b, 10_000), "link must stay banned within 30s");
        assert!(!eng.is_link_banned(edge_a, edge_b, 35_000), "link ban must expire after 30s");
    }

    #[test]
    fn movement_core_vaults_pop_up_barrier_steers_around_tall_pillar_and_waits_for_door() {
        let pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 20.0]];
        let jumps = [false];
        let tp = TuneParams::default();

        // 1. Выдвигаемый из пола барьер высотой 1.3 м на z=2.0: бот перепрыгивает его.
        let mut eng = WalkEngine::new();
        let pop_up = [crate::geometry::DynamicObstacle {
            lo: [-1.5, 0.0, 1.8],
            hi: [1.5, 1.3, 2.3],
            kind: crate::geometry::DynamicObstacleKind::PopUpBarrier,
        }];
        let out_pop = eng.tick(&TickInput {
            now_ms: 500, player: [0.0, 0.0, 0.0], vel: [0.0, 0.0, 6.0],
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: None,
            dynamic_obstacles: &pop_up, interactive_barriers: &[], route_pts: &pts, route_jumps: &jumps,
            stop: [0.0, 0.0, 20.0], extracting: false, parkour_on: true, sprint_on: true,
            aiming: false, stuck: false, stuck_for_ms: 0, aligned_override: Some(true), tp,
        });
        assert!(out_pop.vault_dynamic, "must detect pop-up floor barrier");
        assert!(out_pop.do_bj || out_pop.do_jump, "must vault/jump over pop-up barrier");

        // 2. Высокая колонна прямо по центру (x in [-0.4..0.8], z=2.0): плавный обход влево (клавиша A).
        let mut eng2 = WalkEngine::new();
        let pillar = [crate::geometry::DynamicObstacle {
            lo: [-0.4, 0.0, 1.8],
            hi: [0.8, 3.2, 2.4],
            kind: crate::geometry::DynamicObstacleKind::TallPillar,
        }];
        let out_pil = eng2.tick(&TickInput {
            now_ms: 500, player: [0.0, 0.0, 0.0], vel: [0.0, 0.0, 6.0],
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: None,
            dynamic_obstacles: &pillar, interactive_barriers: &[], route_pts: &pts, route_jumps: &jumps,
            stop: [0.0, 0.0, 20.0], extracting: false, parkour_on: true, sprint_on: true,
            aiming: false, stuck: false, stuck_for_ms: 0, aligned_override: Some(true), tp,
        });
        assert!(out_pil.keys[1] || out_pil.keys[3], "must steer laterally around tall dynamic pillar, keys={:?}", out_pil.keys);

        // 3. Закрытая/открывающаяся створка двери: ждём открытия, не включаем ложный прыжок/backtrack.
        let mut eng3 = WalkEngine::new();
        let door = [crate::geometry::DynamicObstacle {
            lo: [-1.8, 0.0, 1.8],
            hi: [1.8, 2.8, 2.2],
            kind: crate::geometry::DynamicObstacleKind::DoorLeaf,
        }];
        let out_door = eng3.tick(&TickInput {
            now_ms: 500, player: [0.0, 0.0, 0.0], vel: [0.0, 0.0, 3.0],
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: None,
            dynamic_obstacles: &door, interactive_barriers: &[], route_pts: &pts, route_jumps: &jumps,
            stop: [0.0, 0.0, 20.0], extracting: false, parkour_on: true, sprint_on: true,
            aiming: false, stuck: false, stuck_for_ms: 0, aligned_override: Some(true), tp,
        });
        assert!(out_door.waiting_door, "must recognize door leaf and wait smoothly");
        assert!(!out_door.do_bj, "must not Bullet Jump into a closed door leaf");
    }

    #[test]
    fn interactive_barrier_melees_destructible_grate_and_escalates_locked_door_to_console_x_with_retry_cap() {
        let pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 20.0]];
        let jumps = [false];
        let tp = TuneParams::default();

        // 1. Разрушаемая решётка (Hatch) на пути в 1.8 м впереди -> удар ближнего боя [E].
        let mut eng = WalkEngine::new();
        let grate = [InteractiveBarrier { pos: [0.0, 0.5, 1.8], kind: InteractiveBarrierKind::DestructibleGrate }];
        let out_g = eng.tick(&TickInput {
            now_ms: 500, player: [0.0, 0.0, 0.0], vel: [0.0, 0.0, 4.0],
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: None,
            dynamic_obstacles: &[], interactive_barriers: &grate, route_pts: &pts, route_jumps: &jumps,
            stop: [0.0, 0.0, 20.0], extracting: false, parkour_on: true, sprint_on: true,
            aiming: false, stuck: false, stuck_for_ms: 0, aligned_override: Some(true), tp,
        });
        assert!(out_g.do_melee, "destructible grate blocking route must trigger melee [E]");

        // 2. Закрытая дверь дольше 1000 мс -> эскалация к ближайшей консоли [X] с ограничением числа попыток.
        let mut eng2 = WalkEngine::new();
        let door = [crate::geometry::DynamicObstacle {
            lo: [-1.8, 0.0, 1.8],
            hi: [1.8, 2.8, 2.2],
            kind: crate::geometry::DynamicObstacleKind::DoorLeaf,
        }];
        let console = [InteractiveBarrier { pos: [1.2, 0.0, 0.8], kind: InteractiveBarrierKind::ConsoleX }];
        let base_in = TickInput {
            now_ms: 1_000, player: [0.0, 0.0, 0.0], vel: [0.0; 3],
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: None,
            dynamic_obstacles: &door, interactive_barriers: &console, route_pts: &pts, route_jumps: &jumps,
            stop: [0.0, 0.0, 20.0], extracting: false, parkour_on: true, sprint_on: true,
            aiming: false, stuck: false, stuck_for_ms: 0, aligned_override: Some(true), tp,
        };
        let o0 = eng2.tick(&base_in);
        assert!(o0.waiting_door && !o0.do_interact_x, "before 1000ms wait timeout, do not trigger console yet");
        let o1 = eng2.tick(&TickInput { now_ms: 2_100, ..base_in });
        assert!(o1.do_interact_x, "after door wait timeout, nearby console must fire [X]");
        let o2 = eng2.tick(&TickInput { now_ms: 2_600, ..base_in });
        assert!(o2.do_interact_x, "second attempt fires [X]");
        let o3 = eng2.tick(&TickInput { now_ms: 3_100, ..base_in });
        assert!(!o3.do_interact_x, "must stop retrying unresponsive console after 2 attempts");
    }

    #[test]
    fn force_hazard_suppresses_bj_and_external_updraft_exits_with_air_roll() {
        let pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 20.0]];
        let jumps = [false];
        let tp = TuneParams::default();
        let mut eng = WalkEngine::new();
        let hazard = [InteractiveBarrier { pos: [0.0, 0.0, 2.5], kind: InteractiveBarrierKind::ForceHazard }];
        let out_g = eng.tick(&TickInput {
            now_ms: 1_000, player: [0.0, 0.0, 0.0], vel: [0.0, 0.0, 8.0],
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: None,
            dynamic_obstacles: &[], interactive_barriers: &hazard, route_pts: &pts, route_jumps: &jumps,
            stop: [0.0, 0.0, 20.0], extracting: false, parkour_on: true, sprint_on: true,
            aiming: false, stuck: false, stuck_for_ms: 0, aligned_override: Some(true), tp,
        });
        assert!(!out_g.do_bj && out_g.do_ground_roll, "updraft/waterfall ahead must suppress BJ and use low GroundRoll");

        // Внезапный подброс вверх без нашего BJ (водопад/струя/батут) -> выход горизонтальным AirRoll без Double Jump.
        let mut eng2 = WalkEngine::new();
        let out_air = eng2.tick(&TickInput {
            now_ms: 1_500, player: [0.0, 2.5, 3.0], vel: [0.0, 5.5, 6.0],
            cam_forward: [0.0, 1.0], grounded: false, nav: None, geom: None,
            dynamic_obstacles: &[], interactive_barriers: &[], route_pts: &pts, route_jumps: &jumps,
            stop: [0.0, 0.0, 20.0], extracting: false, parkour_on: true, sprint_on: true,
            aiming: false, stuck: false, stuck_for_ms: 0, aligned_override: Some(true), tp,
        });
        assert!(out_air.do_air_roll && !out_air.do_double_jump, "external upward lift must exit horizontally via AirRoll");
    }

    #[test]
    fn near_capture_target_suppresses_jumps_and_corner_clamps_goal_before_wall() {
        let tp = TuneParams::default();
        // 1) H3.2: у цели захвата (stop_dist=2.0m, same floor, stuck) не прыгаем, не делаем BJ и не перекатываемся.
        let pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 2.0]];
        let jumps = [false];
        let mut eng = WalkEngine::new();
        let out_cap = eng.tick(&TickInput {
            now_ms: 1_000, player: [0.0, 0.0, 0.0], vel: [0.0, 0.0, 0.0],
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: None,
            dynamic_obstacles: &[], interactive_barriers: &[], route_pts: &pts, route_jumps: &jumps,
            stop: [0.0, 0.0, 2.0], extracting: false, parkour_on: true, sprint_on: true,
            aiming: false, stuck: true, stuck_for_ms: 1_500, aligned_override: Some(true), tp,
        });
        assert!(!out_cap.do_jump && !out_cap.do_bj && !out_cap.do_ground_roll,
            "near non-extract target must not jump, BJ, or roll around it");

        // 2) H8.10: перед 90° поворотом за стену lookahead не должен уводить цель сквозь угол стены.
        let corner_wall = Geometry::from_tris(vec![
            [[1.0, 0.0, 0.0], [1.0, 3.0, 0.0], [1.0, 3.0, 3.0]],
            [[1.0, 0.0, 0.0], [1.0, 3.0, 3.0], [1.0, 0.0, 3.0]],
        ]);
        let corner_pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 3.0], [8.0, 0.0, 3.0]];
        let corner_jumps = [false, false];
        let mut eng2 = WalkEngine::new();
        let out_c = eng2.tick(&TickInput {
            now_ms: 1_000, player: [0.0, 0.0, 0.5], vel: [0.0, 0.0, 10.0],
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: Some(&corner_wall),
            dynamic_obstacles: &[], interactive_barriers: &[], route_pts: &corner_pts, route_jumps: &corner_jumps,
            stop: [8.0, 0.0, 3.0], extracting: true, parkour_on: true, sprint_on: true,
            aiming: false, stuck: false, stuck_for_ms: 0, aligned_override: Some(true), tp,
        });
        assert!(dxz(out_c.goal, corner_pts[1]) < 0.05, "blocked lookahead must clamp to doorway corner waypoint, got {:?}", out_c.goal);
    }
}

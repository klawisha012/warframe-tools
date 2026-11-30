//! Чистое, не зависящее от глобалов и Win32 ядро принятия решений автохода/паркура (`WalkEngine::tick`).
//! Используется 3D-симулятором `wf-sim` и регрессионными тестами поверх реальных дампов `SceneDump`.
#![allow(dead_code)]

use crate::dev_proto::{TuneParams, WalkCounters};
use crate::geometry::{Geometry, WorldClearance};
use crate::nav::Nav;
use crate::vitals::PlayerVitals;

#[allow(unused_imports)]
pub use wf_nav::{
    d3, dxz, nearest_forward_geom, right_xz, segment_geom, tail_lengths,
    CombatMovementHint,
};
use wf_nav::off_mesh::{
    sample_ballistic_arc, simulate_ballistic_arc, validate_parkour_link, BallisticPlan,
    ParkourManeuver,
};
use wf_nav::physics::PhysicsModel;
pub use wf_nav::telemetry::{
    ArcProbe, InteractiveBarrier, InteractiveBarrierKind, ManeuverCandidate,
};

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
            [player[0], player[1] + 0.35, player[2]],
            [player[0], player[1] - 0.58, player[2]],
        )
    });
    if phys_floor && vy.abs() < 2.2 {
        return true;
    }
    match nav_ground {
        Some(g) => (player[1] - g).abs() < GROUND_DY && vy.abs() < 2.2,
        None => vy.abs() < 0.6,
    }
}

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

pub fn nearest_forward(pts: &[[f32; 3]], p: [f32; 3], max_tail: Option<f32>) -> Option<(usize, f32, f32)> {
    nearest_forward_geom(pts, p, max_tail, None)
}

pub fn segment(pts: &[[f32; 3]], jumps: &[bool], p: [f32; 3], max_tail: Option<f32>) -> (usize, f32, f32) {
    segment_geom(pts, jumps, p, max_tail, None)
}

pub fn ahead(pts: &[[f32; 3]], jumps: &[bool], s: usize, t: f32, dist: f32) -> [f32; 3] {
    if jumps.get(s).copied().unwrap_or(false) { return pts[s + 1]; }
    let lerp = |a: [f32; 3], b: [f32; 3], u: f32| [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * u);
    let (mut cur, mut k, mut left) = (lerp(pts[s], pts[s + 1], t), s, dist);
    loop {
        let d = dxz(cur, pts[k + 1]);
        if d >= left { return lerp(cur, pts[k + 1], left / d); }
        (left, cur, k) = (left - d, pts[k + 1], k + 1);
        if k + 1 >= pts.len() || jumps.get(k).copied().unwrap_or(false) { return cur; }
    }
}

pub fn past_edge(pts: &[[f32; 3]], s: usize, player: [f32; 3]) -> [f32; 3] {
    let (a, b) = (pts[s], pts[s + 1]);
    let from = if dxz(a, b) > 0.3 { a } else if s > 0 { pts[s - 1] } else { player };
    let (dx, dz) = (b[0] - from[0], b[2] - from[2]);
    let l = dx.hypot(dz).max(1e-3);
    [b[0] + dx / l * EDGE_OUT, b[1], b[2] + dz / l * EDGE_OUT]
}

/// Возвращает вектор возврата `(dx, dz)` к ближайшей точке на активном отрезке `[a, b]` и боковое отклонение (м).
pub fn cross_track_to_segment(player: [f32; 3], a: [f32; 3], b: [f32; 3]) -> ([f32; 2], f32) {
    let dx = b[0] - a[0];
    let dz = b[2] - a[2];
    let len2 = dx * dx + dz * dz;
    let u = if len2 > 1e-6 {
        (((player[0] - a[0]) * dx + (player[2] - a[2]) * dz) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let rx = a[0] + dx * u - player[0];
    let rz = a[2] + dz * u - player[2];
    ([rx, rz], rx.hypot(rz))
}

pub fn straight_run(pts: &[[f32; 3]], jumps: &[bool], s: usize, t: f32) -> (f32, [f32; 2], f32) {
    if jumps.get(s).copied().unwrap_or(false) || s + 1 >= pts.len() { return (0.0, [0.0, 0.0], 0.0); }
    let lerp = |a: [f32; 3], b: [f32; 3], u: f32| [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * u);
    let cur = lerp(pts[s], pts[s + 1], t);
    let first = [pts[s + 1][0] - cur[0], pts[s + 1][2] - cur[2]];
    let flen = first[0].hypot(first[1]);
    if flen < 1e-3 { return (0.0, [0.0, 0.0], 0.0); }
    let mut base_dir = [first[0] / flen, first[1] / flen];
    let mut total = flen;
    let mut end_y = pts[s + 1][1];
    let mut k = s + 1;
    // Переякориваем короткий огрызок (< 4.5 м) только при плавном изгибе (<= 30°, cos >= 0.86),
    // чтобы не склеивать повороты в «ложную прямую» и не прыгать поперёк угла.
    for _ in 0..2 {
        if total >= 4.5 || k + 1 >= pts.len() || jumps.get(k).copied().unwrap_or(false) { break; }
        let next = [pts[k + 1][0] - pts[k][0], pts[k + 1][2] - pts[k][2]];
        let nlen = next[0].hypot(next[1]);
        if nlen >= 1e-3 && (next[0] * base_dir[0] + next[1] * base_dir[1]) / nlen >= 0.86 {
            let chord = [pts[k + 1][0] - cur[0], pts[k + 1][2] - cur[2]];
            let clen = chord[0].hypot(chord[1]);
            if clen >= 1e-3 {
                base_dir = [chord[0] / clen, chord[1] / clen];
                total = clen;
                end_y = pts[k + 1][1];
                k += 1;
                continue;
            }
        }
        break;
    }
    while k + 1 < pts.len() && !jumps.get(k).copied().unwrap_or(false) {
        let seg = [pts[k + 1][0] - pts[k][0], pts[k + 1][2] - pts[k][2]];
        let slen = seg[0].hypot(seg[1]);
        if slen < 1e-3 { k += 1; continue; }
        let cos = (seg[0] * base_dir[0] + seg[1] * base_dir[1]) / slen;
        let dy = (pts[k + 1][1] - pts[k][1]).abs();
        if dy > 3.5 { break; }
        // Продолжаем прямую при отклонении <= ~37° (cos >= 0.80);
        // игнорируем только мелкие зубцы навмеша (< 2.0 м) в пределах 0.55 м от оси.
        if cos < 0.80 {
            let rel = [pts[k + 1][0] - cur[0], pts[k + 1][2] - cur[2]];
            let fwd = rel[0] * base_dir[0] + rel[1] * base_dir[1];
            let lat = (rel[0] * base_dir[1] - rel[1] * base_dir[0]).abs();
            if !(slen < 2.0 && cos > 0.35 && fwd > total - 0.1 && lat <= 0.55) {
                break;
            }
        }
        total += slen;
        end_y = pts[k + 1][1];
        k += 1;
    }
    let slope = if total > 0.5 { (end_y - cur[1]) / total } else { 0.0 };
    (total, base_dir, slope)
}

pub fn corridor_clearance(geom: Option<&Geometry>, player: [f32; 3], dir: [f32; 2], slope: f32, max_dist: f32, tp: TuneParams) -> (f32, f32, bool) {
    corridor_clearance_profile(geom, player, dir, slope, slope, max_dist, max_dist, tp)
}

/// Проверяет чистоту коридора с учётом перелома уклона (лестница/пандус → ровный зал):
/// если начальный сегмент длиной `seg_len` имеет другой уклон `seg_slope` (`|seg_slope - slope| > 0.06`),
/// луч строится из двух звеньев по фактическому Y-профилю, не врезаясь в верхнюю ступеньку.
pub fn corridor_clearance_profile(
    geom: Option<&Geometry>,
    player: [f32; 3],
    dir: [f32; 2],
    slope: f32,
    seg_slope: f32,
    seg_len: f32,
    max_dist: f32,
    tp: TuneParams,
) -> (f32, f32, bool) {
    let Some(g) = geom else { return (max_dist, max_dist, true); };
    let dist = max_dist.clamp(0.5, 24.0);
    let slope = slope.clamp(-0.6, 0.6);
    let seg_slope = seg_slope.clamp(-0.6, 0.6);
    let split = if (seg_slope - slope).abs() > 0.06 && seg_len > 0.8 && seg_len < dist - 0.5 {
        Some(seg_len)
    } else {
        None
    };
    let right = right_xz(dir);
    let cast = |ox: f32, oz: f32, y0: f32, y1_extra: f32, d: f32| -> f32 {
        let a = [player[0] + ox, player[1] + y0, player[2] + oz];
        if let Some(mid_d) = split.filter(|&m| m < d - 0.3) {
            let y_mid = player[1] + y0 + seg_slope * mid_d;
            let mid = [a[0] + dir[0] * mid_d, y_mid, a[2] + dir[1] * mid_d];
            if let Some(t1) = g.raycast(a, mid) {
                return t1 * mid_d;
            }
            let rem_d = d - mid_d;
            let y_end = (player[1] + y1_extra + slope * d).max(y_mid - 0.6 * rem_d);
            let b = [a[0] + dir[0] * d, y_end, a[2] + dir[1] * d];
            return g.raycast(mid, b).map_or(d, |t2| mid_d + t2 * rem_d);
        }
        let eff_slope = if split.is_some() { seg_slope } else { slope };
        let b = [a[0] + dir[0] * d, player[1] + y1_extra + eff_slope * d, a[2] + dir[1] * d];
        g.raycast(a, b).map_or(d, |t| t * d)
    };
    let center = cast(0.0, 0.0, 1.15, 1.15, dist);
    let roll_clear = center
        .min(cast(right[0] * SHOULDER, right[1] * SHOULDER, 1.15, 1.15, dist))
        .min(cast(-right[0] * SHOULDER, -right[1] * SHOULDER, 1.15, 1.15, dist));
    let bj_sh = tp.bj_shoulder.max(0.32);
    let bj_clear = center
        .min(cast(right[0] * bj_sh, right[1] * bj_sh, 1.15, 1.15, dist))
        .min(cast(-right[0] * bj_sh, -right[1] * bj_sh, 1.15, 1.15, dist))
        .min(cast(0.0, 0.0, 1.32, 1.32, dist));
    let head_dist = dist.min(3.0);
    let lintel_dist = dist.min(3.2);
    let ceil_ok = cast(0.0, 0.0, 1.35, tp.ceil_min_clear, head_dist) >= head_dist * 0.82
        && cast(0.0, 0.0, 1.40, 1.52, lintel_dist) >= lintel_dist * 0.82;
    (roll_clear, bj_clear, ceil_ok)
}

const REVIVE_COOLDOWN_MS: u64 = 14_000;
const FORWARD_REPLAN_COOLDOWN_MS: u64 = 1_500;

/// Минимальная защита при `t=0` контакте со стеной (например, после отбрасывания врагом):
/// если зазор `WorldClearance < 0.42 м` или короткий `corridor_sweep(0.25 м)` бьёт в `t <= 0.01`,
/// мягко выталкиваем курс по нормали/градиенту от стены без лучевого веера и без конфликта с `look_pt`.
pub fn depenetrate_if_touching(
    geom: Option<&Geometry>,
    clearance: Option<&WorldClearance>,
    player: [f32; 3],
    goal_xz: [f32; 2],
    airborne: bool,
) -> ([f32; 2], bool) {
    depenetrate_if_touching_ex(geom, clearance, player, goal_xz, airborne, 0.0)
}

pub fn depenetrate_if_touching_ex(
    geom: Option<&Geometry>,
    clearance: Option<&WorldClearance>,
    player: [f32; 3],
    goal_xz: [f32; 2],
    airborne: bool,
    speed: f32,
) -> ([f32; 2], bool) {
    let len = goal_xz[0].hypot(goal_xz[1]);
    if len < 0.4 {
        return (goal_xz, false);
    }
    let dir = [goal_xz[0] / len, goal_xz[1] / len];

    let mut c_min = f32::MAX;
    let mut grad = [0.0f32; 2];
    let mut grad_n = 0u32;
    if let Some(wc) = clearance {
        for dy in [1.05f32, 1.55] {
            let p = [player[0], player[1] + dy, player[2]];
            if let Some(c) = wc.clearance(p) {
                c_min = c_min.min(c);
            }
            if let Some(g) = wc.gradient_xz(p) {
                grad[0] += g[0];
                grad[1] += g[1];
                grad_n += 1;
            }
        }
    }
    if grad_n > 0 {
        grad[0] /= grad_n as f32;
        grad[1] /= grad_n as f32;
    }
    let glen = grad[0].hypot(grad[1]);
    let grad_dir = (glen > 1e-3).then(|| [grad[0] / glen, grad[1] / glen]);

    let in_contact = c_min < 0.42
        || geom.is_some_and(|g| {
            let r = if airborne { 0.38 } else { 0.44 };
            let step = [player[0] + dir[0] * 0.25, player[1], player[2] + dir[1] * 0.25];
            let sweep_hit = g.corridor_sweep(player, step, r).is_some_and(|t| t <= 0.01);
            // При остановке вплотную к косяку/перилам (`speed < 2.2`) сразу соскальзываем по касательной,
            // не дожидаясь 1.25 с `stuck` на скорости 0.0 м/с и не давая ложного `close_block` на бегу.
            let stalled_wall = !airborne && speed < 2.2 && g.blocked(
                [player[0], player[1] + 1.05, player[2]],
                [player[0] + dir[0] * 0.72, player[1] + 1.05, player[2] + dir[1] * 0.72],
            );
            sweep_hit || stalled_wall
        });
    if !in_contact {
        return (goal_xz, false);
    }

    let push_dir = grad_dir.or_else(|| {
        let g = geom?;
        let rgt = right_xz(dir);
        let o = [player[0], player[1] + 1.05, player[2]];
        let d45 = std::f32::consts::FRAC_1_SQRT_2;
        let probes = [
            dir,
            rgt,
            [-rgt[0], -rgt[1]],
            [-dir[0], -dir[1]],
            [(dir[0] + rgt[0]) * d45, (dir[1] + rgt[1]) * d45],
            [(dir[0] - rgt[0]) * d45, (dir[1] - rgt[1]) * d45],
            [(-dir[0] + rgt[0]) * d45, (-dir[1] + rgt[1]) * d45],
            [(-dir[0] - rgt[0]) * d45, (-dir[1] - rgt[1]) * d45],
        ];
        // Суммируем внешние нормали от ВСЕХ ближайших стен (с весом `1 - t`), чтобы в L-углу
        // (две стены сразу, как в 05_stuck_52d914af) отталкивать по биссектрисе наружу, а не в боковую стену.
        let mut sum = [0.0f32; 2];
        for probe in probes {
            if let Some((t, norm)) = g.raycast_normal(o, [o[0] + probe[0] * 0.65, o[1], o[2] + probe[1] * 0.65]) {
                let nl = norm[0].hypot(norm[2]);
                if nl > 0.2 {
                    let mut nx = norm[0] / nl;
                    let mut nz = norm[2] / nl;
                    // Гарантируем направление нормали ОТ стены (против луча), даже для двусторонних тонких перил.
                    if nx * probe[0] + nz * probe[1] > 0.0 {
                        nx = -nx;
                        nz = -nz;
                    }
                    let w = (1.15 - t).max(0.15);
                    sum[0] += nx * w;
                    sum[1] += nz * w;
                }
            }
        }
        let sl = sum[0].hypot(sum[1]);
        (sl > 1e-3).then(|| [sum[0] / sl, sum[1] / sl])
    });
    if let Some(pd) = push_dir {
        let o = [player[0], player[1] + 1.05, player[2]];
        let is_clear = |v: [f32; 2]| -> bool {
            let vl = v[0].hypot(v[1]);
            if vl < 1e-3 { return false; }
            geom.is_none_or(|g| !g.blocked(o, [o[0] + v[0] / vl * 0.85, o[1], o[2] + v[1] / vl * 0.85]))
        };
        let front_blocked = !is_clear(dir);
        let out = if front_blocked {
            // При лобовом утыкании пробуем касательную к цели; если она упирается в боковую стену (L-угол),
            // пробуем противоположную касательную или чистый выход по суммарной внешней нормали `pd`.
            let dot = dir[0] * pd[0] + dir[1] * pd[1];
            let tx = dir[0] - dot * pd[0];
            let tz = dir[1] - dot * pd[1];
            let tlen = tx.hypot(tz);
            let (cand_a, cand_b) = if tlen > 0.15 {
                let (ux, uz) = (tx / tlen, tz / tlen);
                ([ux * 0.85 + pd[0] * 0.50, uz * 0.85 + pd[1] * 0.50],
                 [-ux * 0.85 + pd[0] * 0.50, -uz * 0.85 + pd[1] * 0.50])
            } else {
                let rgt = right_xz(pd);
                ([rgt[0] * 0.75 + pd[0] * 0.65, rgt[1] * 0.75 + pd[1] * 0.65],
                 [-rgt[0] * 0.75 + pd[0] * 0.65, -rgt[1] * 0.75 + pd[1] * 0.65])
            };
            if is_clear(cand_a) {
                cand_a
            } else if is_clear(cand_b) {
                cand_b
            } else {
                pd
            }
        } else {
            [dir[0] * 0.80 + pd[0] * 0.45, dir[1] * 0.80 + pd[1] * 0.45]
        };
        let olen = out[0].hypot(out[1]).max(1e-4);
        return ([out[0] / olen * len, out[1] / olen * len], true);
    }
    (goal_xz, true)
}

/// 2-ступенчатая проверка приземления: проверяет свободный выбег за прогнозируемой точкой посадки,
/// чтобы `BJ -> AirRoll` (длинный перелёт) не влетал в стену на повороте.
/// Для обычного `Bullet Jump` дуга уже проверена `bj_clear >= bj_min` и `ballistic_arc_check`,
/// поэтому проверяем выбег только если `bj_clear` заметно длиннее реального прыжка (`>= 9.5 м`) или для `AirRoll`.
pub fn landing_runway_clear(
    geom: Option<&Geometry>,
    player: [f32; 3],
    straight_dir: [f32; 2],
    slope: f32,
    bj_clear: f32,
    path_straight: f32,
    air_roll: bool,
) -> bool {
    landing_runway_clear_at_speed(None, geom, player, straight_dir, slope, bj_clear, path_straight, air_roll, 18.0)
}

/// То же с учётом скорости; с навмешем — ещё и опора в точке приземления (не прыгаем в яму).
#[allow(clippy::too_many_arguments)]
pub fn landing_runway_clear_at_speed(
    nav: Option<&Nav>,
    geom: Option<&Geometry>,
    player: [f32; 3],
    straight_dir: [f32; 2],
    slope: f32,
    bj_clear: f32,
    path_straight: f32,
    air_roll: bool,
    speed: f32,
) -> bool {
    let spd_scale = (speed / 18.0).clamp(1.0, 1.55);
    let target_dist = (if air_roll { 10.5 } else { 5.8 }) * spd_scale;
    let runway = if air_roll { 2.0f32 } else { 1.0f32 };
    let land_dist = target_dist.min(bj_clear.max(3.0));
    let at = |d: f32| [player[0] + straight_dir[0] * d, player[1] + slope * d, player[2] + straight_dir[1] * d];
    if !floor_under(nav, geom, at(land_dist)) || !floor_under(nav, geom, at(land_dist + runway)) {
        return false;
    }
    if bj_clear < target_dist + runway {
        return !air_roll;
    }
    let land_dist = target_dist;
    if let Some(g) = geom {
        let land_pt = [
            player[0] + straight_dir[0] * land_dist,
            player[1] + slope * land_dist,
            player[2] + straight_dir[1] * land_dist,
        ];
        let after_pt = [
            land_pt[0] + straight_dir[0] * runway,
            land_pt[1] + slope * runway,
            land_pt[2] + straight_dir[1] * runway,
        ];
        let a = [land_pt[0], land_pt[1] + 1.05, land_pt[2]];
        let b = [after_pt[0], after_pt[1] + 1.05, after_pt[2]];
        if g.blocked(a, b) || g.corridor_sweep(land_pt, after_pt, 0.36).is_some() {
            return false;
        }
    } else if air_roll && path_straight - land_dist < runway {
        return false;
    }
    true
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
    arc_ok: bool,
    arc_off_route: bool,
    stop_dist: f32,
    bj_stop: f32,
) -> &'static str {
    if !parkour_on { return "parkour_off"; }
    if aiming { return "aiming"; }
    if !grounded { return "airborne"; }
    if !aligned { return "unaligned"; }
    if blocked_ceiling || (climb && ceil_above) { return "ceil_above"; }
    if !cooldown_ok { return "cooldown"; }
    if climb {
        if !arc_ok { return if arc_off_route { "arc_off_route" } else { "arc_blocked" }; }
        return "";
    }
    if stop_dist < bj_stop { return "near_stop"; }
    if !arc_ok {
        return if arc_off_route { "arc_off_route" } else { "arc_blocked" };
    }
    if !ceil_ok { return "ceil_low"; }
    if bj_clear < bj_min { return "bj_clear"; }
    ""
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

/// Расстояние по горизонтальному лучу до ближайшего динамического препятствия (двери/барьера, кроме лифтов).
fn dynamic_ray_dist(
    origin: [f32; 3],
    dir_xz: [f32; 2],
    max_dist: f32,
    obs: &[crate::geometry::DynamicObstacle],
) -> f32 {
    let mut best = max_dist;
    for o in obs {
        if o.kind == crate::geometry::DynamicObstacleKind::MovingPlatform {
            continue;
        }
        if origin[1] + 1.45 < o.lo[1] || origin[1] + 0.25 > o.hi[1] {
            continue;
        }
        let pad = 0.32f32;
        let (x0, x1) = (o.lo[0] - pad, o.hi[0] + pad);
        let (z0, z1) = (o.lo[2] - pad, o.hi[2] + pad);
        let (mut tmin, mut tmax) = (0.0f32, best);
        for (orig, d, b0, b1) in [
            (origin[0], dir_xz[0], x0, x1),
            (origin[2], dir_xz[1], z0, z1),
        ] {
            if d.abs() < 1e-6 {
                if orig < b0 || orig > b1 {
                    tmin = 1.0;
                    tmax = 0.0;
                    break;
                }
            } else {
                let mut t1 = (b0 - orig) / d;
                let mut t2 = (b1 - orig) / d;
                if t1 > t2 { std::mem::swap(&mut t1, &mut t2); }
                tmin = tmin.max(t1);
                tmax = tmax.min(t2);
                if tmin > tmax { break; }
            }
        }
        if tmin <= tmax && tmax >= 0.0 {
            best = best.min(tmin.max(0.0));
        }
    }
    best
}

/// Предиктивная 3D-проверка баллистической дуги капсулой (`Ballistic Arc Check`) на `duration_s` вперёд
/// по `Static World Collision` и `Dynamic Obstacle`.
pub fn ballistic_arc_check(
    geom: &Geometry,
    start: [f32; 3],
    dir_xz: [f32; 2],
    pitch_rad: f32,
    duration_s: f32,
    profile: PhysicsModel,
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
    profile: PhysicsModel,
) -> bool {
    let dlen = dir_xz[0].hypot(dir_xz[1]);
    if dlen < 1e-4 { return true; }
    let (dx, dz) = (dir_xz[0] / dlen, dir_xz[1] / dlen);
    let [vx, vy, vz] = profile.bj_launch([dx, dz], pitch_rad);
    let cap = crate::geometry::Capsule { radius: 0.36, height: 1.05 };
    let steps = 8usize;
    let dt = duration_s.clamp(0.18, 0.75) / steps as f32;
    let mut prev = [start[0], start[1] + 0.48, start[2]];
    for i in 1..=steps {
        let t = i as f32 * dt;
        let vy_cur = vy - profile.gravity * t;
        let next = [
            start[0] + vx * t,
            start[1] + 0.48 + vy * t - 0.5 * profile.gravity * t * t,
            start[2] + vz * t,
        ];
        // Приземление обратно на пол в конце плоской дуги — не препятствие, прекращаем проверку.
        if i >= 2 && next[1] <= start[1] + 0.25 && vy_cur < 0.0 {
            break;
        }
        if geom.capsule_blocked(prev, next, cap) || capsule_hits_dynamic_ex(prev, next, cap, dynamic_obstacles, true) {
            return false;
        }
        prev = next;
    }
    true
}

/// Проецирует точку `p` на оставшуюся полилинию `route_pts[seg..]` (до ~32 м вперёд):
/// возвращает `(cross_track_m, along_m)` от `route_pts[seg]`.
fn project_onto_route(route_pts: &[[f32; 3]], seg: usize, p: [f32; 3]) -> (f32, f32) {
    if seg + 1 >= route_pts.len() {
        return (0.0, 0.0);
    }
    let mut best_ct = f32::MAX;
    let mut best_along = 0.0f32;
    let mut cum = 0.0f32;
    for k in seg..route_pts.len() - 1 {
        let a = route_pts[k];
        let b = route_pts[k + 1];
        let dx = b[0] - a[0];
        let dz = b[2] - a[2];
        let slen = dx.hypot(dz);
        let u = if slen > 1e-4 {
            (((p[0] - a[0]) * dx + (p[2] - a[2]) * dz) / (slen * slen)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let px = a[0] + dx * u;
        let pz = a[2] + dz * u;
        let ct = (p[0] - px).hypot(p[2] - pz);
        if ct < best_ct {
            best_ct = ct;
            best_along = cum + slen * u;
        }
        cum += slen;
        if cum > 32.0 {
            break;
        }
    }
    (best_ct, best_along)
}

/// Результат полной 3D-проверки одной баллистической дуги (ADR-0012).
#[derive(Clone, Debug)]
pub struct RouteBoundArcEval {
    pub dir_xz: [f32; 2],
    pub pitch_rad: f32,
    pub yaw_offset_deg: f32,
    pub points: Vec<[f32; 3]>,
    pub hit_pos: Option<[f32; 3]>,
    pub geom_clear: bool,
    pub route_ok: bool,
    pub landing_ok: bool,
    pub progress_m: f32,
}

impl RouteBoundArcEval {
    pub fn accepted(&self) -> bool {
        self.geom_clear && self.route_ok && self.landing_ok
    }

    pub fn into_probe(self) -> ArcProbe {
        if self.accepted() {
            ArcProbe { kind: "bj".into(), points: self.points, clear: true, hit_pos: None }
        } else if self.geom_clear {
            ArcProbe { kind: "bj_off_route".into(), points: self.points, clear: false, hit_pos: None }
        } else {
            ArcProbe { kind: "bj".into(), points: self.points, clear: false, hit_pos: self.hit_pos }
        }
    }
}

/// Полная проверка одной дуги `Ballistic Arc Check` (ADR-0012):
/// 1) 3D-капсула (`r=0.36, h=1.05`) по `Static World Collision` + `Dynamic Obstacles` (8 шагов до `0.70 с`);
/// 2) Route-Bound коридор вдоль `route_pts[seg..]` (`progress_m > 0.5`, `cross_track_m <= 2.2`);
/// 3) Безопасность посадки (пол `<= 4.0 м` под точкой приземления и отсутствие в `avoid_zones`).
#[allow(clippy::too_many_arguments)]
pub fn evaluate_route_bound_arc(
    geom: Option<&Geometry>,
    nav: Option<&Nav>,
    dynamic_obstacles: &[crate::geometry::DynamicObstacle],
    avoid_zones: &[([f32; 3], f32)],
    route_pts: &[[f32; 3]],
    seg: usize,
    start: [f32; 3],
    dir_xz: [f32; 2],
    yaw_offset_deg: f32,
    pitch_rad: f32,
    duration_s: f32,
    profile: PhysicsModel,
    check_route: bool,
    check_landing: bool,
    start_has_floor: bool,
) -> RouteBoundArcEval {
    let dlen = dir_xz[0].hypot(dir_xz[1]);
    let mut points = Vec::with_capacity(9);
    let p0 = [start[0], start[1] + 0.48, start[2]];
    points.push(p0);
    if dlen < 1e-4 {
        return RouteBoundArcEval {
            dir_xz: [0.0, 1.0],
            pitch_rad,
            yaw_offset_deg,
            points,
            hit_pos: None,
            geom_clear: true,
            route_ok: true,
            landing_ok: true,
            progress_m: 0.0,
        };
    }
    let dir = [dir_xz[0] / dlen, dir_xz[1] / dlen];
    let [vx, vy, vz] = profile.bj_launch(dir, pitch_rad);
    let cap = crate::geometry::Capsule { radius: 0.36, height: 1.05 };
    let steps = 8usize;
    let dt = duration_s.clamp(0.20, 0.75) / steps as f32;
    let mut prev = p0;
    for i in 1..=steps {
        let t = i as f32 * dt;
        let vy_cur = vy - profile.gravity * t;
        let next = [
            start[0] + vx * t,
            start[1] + 0.48 + vy * t - 0.5 * profile.gravity * t * t,
            start[2] + vz * t,
        ];
        if i >= 2 && next[1] <= start[1] + 0.25 && vy_cur < 0.0 {
            let floor_y = start[1] + 0.25;
            let frac = ((prev[1] - floor_y) / (prev[1] - next[1]).max(1e-4)).clamp(0.0, 1.0);
            let land = [
                prev[0] + (next[0] - prev[0]) * frac,
                floor_y,
                prev[2] + (next[2] - prev[2]) * frac,
            ];
            points.push(land);
            break;
        }
        let hit = geom.is_some_and(|g| g.capsule_blocked(prev, next, cap))
            || capsule_hits_dynamic_ex(prev, next, cap, dynamic_obstacles, true);
        points.push(next);
        if hit {
            return RouteBoundArcEval {
                dir_xz: dir,
                pitch_rad,
                yaw_offset_deg,
                points,
                hit_pos: Some(next),
                geom_clear: false,
                route_ok: false,
                landing_ok: false,
                progress_m: 0.0,
            };
        }
        prev = next;
    }

    let land = *points.last().unwrap_or(&p0);
    let (route_ok, progress_m) = if check_route && seg + 1 < route_pts.len() {
        let (_, start_along) = project_onto_route(route_pts, seg, start);
        let mut all_in_corridor = true;
        for &pt in &points[1..] {
            let (ct, _) = project_onto_route(route_pts, seg, pt);
            if ct > 2.2 {
                all_in_corridor = false;
                break;
            }
        }
        let (land_ct, land_along) = project_onto_route(route_pts, seg, land);
        let prog = land_along - start_along;
        (all_in_corridor && land_ct <= 2.2 && prog > 0.5, prog)
    } else {
        (true, dxz(start, land))
    };

    let landing_ok = if check_landing {
        let in_avoid = avoid_zones.iter().any(|&(az, r)| dxz(land, az) < r && (land[1] - az[1]).abs() < 3.0);
        let floor_ok = if let Some(g) = geom {
            if start_has_floor || nav.is_some() {
                g.raycast([land[0], land[1] + 0.5, land[2]], [land[0], land[1] - 4.0, land[2]]).is_some()
                    || nav.is_some_and(|n| n.ground(land[0], land[2], land[1]).is_some_and(|gy| land[1] - gy <= 4.0))
            } else {
                true
            }
        } else if let Some(n) = nav {
            n.ground(land[0], land[2], land[1]).is_some_and(|gy| land[1] - gy <= 4.0)
        } else {
            true
        };
        !in_avoid && floor_ok
    } else {
        true
    };

    RouteBoundArcEval {
        dir_xz: dir,
        pitch_rad,
        yaw_offset_deg,
        points,
        hit_pos: None,
        geom_clear: true,
        route_ok,
        landing_ok,
        progress_m,
    }
}

/// Компактный веер `yaw × pitch` (`yaw_offset ∈ [0°, ±7°, ±14°]`, `pitch_delta ∈ [0, -0.14, 0.14, -0.26, -0.35, 0.26]`):
/// выбирает чистую Route-Bound дугу с максимальным продвижением вдоль маршрута.
#[allow(clippy::too_many_arguments)]
pub fn pick_route_bound_arc_fan(
    geom: Option<&Geometry>,
    nav: Option<&Nav>,
    dynamic_obstacles: &[crate::geometry::DynamicObstacle],
    avoid_zones: &[([f32; 3], f32)],
    route_pts: &[[f32; 3]],
    seg: usize,
    start: [f32; 3],
    base_dir: [f32; 2],
    seed_pitch: f32,
    duration_s: f32,
    profile: PhysicsModel,
    check_route: bool,
    check_landing: bool,
) -> (Option<RouteBoundArcEval>, RouteBoundArcEval) {
    let start_has_floor = geom.is_some_and(|g| {
        g.raycast([start[0], start[1] + 0.5, start[2]], [start[0], start[1] - 2.0, start[2]]).is_some()
    });
    let mut best_accepted: Option<RouteBoundArcEval> = None;
    let mut best_off_route: Option<RouteBoundArcEval> = None;
    let mut base_eval: Option<RouteBoundArcEval> = None;

    for yaw_deg in [0.0f32, 7.0, -7.0, 14.0, -14.0] {
        let dir = if yaw_deg == 0.0 { base_dir } else { rot_right(base_dir, yaw_deg) };
        for pitch_delta in [0.0f32, -0.14, 0.14, -0.26, -0.35, 0.26] {
            let p = (seed_pitch + pitch_delta).clamp(-0.38, 0.95);
            let ev = evaluate_route_bound_arc(
                geom, nav, dynamic_obstacles, avoid_zones, route_pts, seg,
                start, dir, yaw_deg, p, duration_s, profile,
                check_route, check_landing, start_has_floor,
            );
            if base_eval.is_none() {
                base_eval = Some(ev.clone());
            }
            if ev.accepted() {
                let better = best_accepted.as_ref().is_none_or(|b| {
                    ev.progress_m > b.progress_m + 0.15
                        || ((ev.progress_m - b.progress_m).abs() <= 0.15 && ev.yaw_offset_deg.abs() < b.yaw_offset_deg.abs())
                });
                if better {
                    best_accepted = Some(ev);
                }
            } else if ev.geom_clear {
                let better = best_off_route.as_ref().is_none_or(|b| ev.progress_m > b.progress_m);
                if better {
                    best_off_route = Some(ev);
                }
            }
        }
    }

    let probe_eval = best_accepted
        .clone()
        .or(best_off_route)
        .or(base_eval)
        .unwrap_or_else(|| RouteBoundArcEval {
            dir_xz: base_dir,
            pitch_rad: seed_pitch,
            yaw_offset_deg: 0.0,
            points: vec![[start[0], start[1] + 0.48, start[2]]],
            hit_pos: None,
            geom_clear: false,
            route_ok: false,
            landing_ok: false,
            progress_m: 0.0,
        });
    (best_accepted, probe_eval)
}

fn ballistic_arc_probe(
    geom: Option<&Geometry>,
    dynamic_obstacles: &[crate::geometry::DynamicObstacle],
    start: [f32; 3],
    dir_xz: [f32; 2],
    pitch_rad: f32,
    duration_s: f32,
    profile: PhysicsModel,
) -> ArcProbe {
    evaluate_route_bound_arc(
        geom, None, dynamic_obstacles, &[], &[], 0,
        start, dir_xz, 0.0, pitch_rad, duration_s, profile,
        false, false, false,
    )
    .into_probe()
}

fn finalize_candidates(out: &mut TickOutput, sprint_speed: f32) {
    for c in &mut out.candidates {
        if !c.feasible && c.reject_reason.is_empty() {
            c.reject_reason = "rejected".into();
        }
    }
    let chosen_count = out.candidates.iter().filter(|c| c.chosen).count();
    if chosen_count == 0 {
        let name = if out.action.is_empty() { "Sprint" } else { out.action };
        out.candidates.push(ManeuverCandidate {
            name: name.to_owned(),
            feasible: true,
            reject_reason: String::new(),
            progress_rate: sprint_speed.clamp(7.5, 11.5),
            chosen: true,
        });
    } else if chosen_count > 1 {
        let mut seen = false;
        for c in &mut out.candidates {
            if c.chosen {
                if seen {
                    c.chosen = false;
                } else {
                    seen = true;
                }
            }
        }
    }
}

/// Подбирает чистый угол возвышения `pitch_rad` для дуги `Ballistic Arc Check` (базовый или слегка скорректированный).
pub fn pick_clear_pitch(
    geom: &Geometry,
    dynamic_obstacles: &[crate::geometry::DynamicObstacle],
    start: [f32; 3],
    dir_xz: [f32; 2],
    base_pitch: f32,
    duration_s: f32,
    profile: PhysicsModel,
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
const TAKEOFF_BJ_SUPPRESS_M: f32 = 6.0;
const TAKEOFF_ZONE_R: f32 = 1.5;
const EARLY_LAUNCH_MAX_R: f32 = 3.0;

/// Checks `Capsule::AIRBORNE` clearance of a sampled ballistic trajectory against static + dynamic obstacles.
fn ballistic_trajectory_clear(
    geom: Option<&Geometry>,
    dynamic_obstacles: &[crate::geometry::DynamicObstacle],
    from: [f32; 3],
    to: [f32; 3],
    plan: BallisticPlan,
    physics: PhysicsModel,
) -> bool {
    let Some(pts) = simulate_ballistic_arc(from, to, plan, &physics) else {
        return false;
    };
    if pts.len() < 2 {
        return false;
    }
    let cap = crate::geometry::Capsule::AIRBORNE;
    let last = pts.len() - 1;
    let lifted = |idx: usize| -> [f32; 3] {
        let p = pts[idx];
        let lift = if idx == 0 || idx == last { 0.15 } else { 0.0 };
        [p[0], p[1] + lift, p[2]]
    };
    let mut i = 0usize;
    while i < last {
        let next = (i + 3).min(last);
        let a = lifted(i);
        let b = lifted(next);
        if geom.is_some_and(|g| g.capsule_blocked(a, b, cap))
            || capsule_hits_dynamic_ex(a, b, cap, dynamic_obstacles, true)
        {
            return false;
        }
        i = next;
    }
    true
}

/// Computes `look_pt` 5 m ahead from eye height along `(yaw, pitch)` where `yaw = atan2(dx, dz)`.
fn look_point_for_angles(player: [f32; 3], yaw: f32, pitch: f32) -> [f32; 3] {
    let d = 5.0f32;
    let p = pitch.clamp(-0.65, 1.38);
    [
        player[0] + yaw.sin() * d,
        player[1] + HEAD + d * p.tan(),
        player[2] + yaw.cos() * d,
    ]
}

/// Returns `(jump_seg_idx, dist_m)` for the nearest upcoming `Parkour Link` Takeoff Point along `pts`
/// within `max_dist_m` ahead of `player` on segment `s`.
fn upcoming_takeoff_within(pts: &[[f32; 3]], jumps: &[bool], s: usize, player: [f32; 3], max_dist_m: f32) -> Option<(usize, f32)> {
    if s + 1 >= pts.len() {
        return None;
    }
    let mut dist = dxz(player, pts[s + 1]);
    for k in (s + 1)..pts.len().saturating_sub(1) {
        if dist > max_dist_m {
            break;
        }
        if jumps.get(k).copied().unwrap_or(false) {
            return Some((k, dist));
        }
        dist += dxz(pts[k], pts[k + 1]);
    }
    None
}

/// Пороги ступеней лестницы восстановления (мс без прогресса с начала цикла):
/// 1 — перепланировать от текущей позы; 2 — манёвр выхода по геометрии PhysX (BJ/прыжок/шаг вбок);
/// 3 — отойти от контакта и вернуться по пройденному пути; 4 — запретная зона + глобальное перепланирование.
const LADDER_STEP_MS: [u64; 4] = [900, 1400, 2000, 2800];
/// Прогресс — уменьшение остатка маршрута хотя бы на столько метров.
const PROGRESS_M: f32 = 1.0;
/// Хлебные крошки пройденного пути (шаг и глубина) и откат назад по ним на ступени 3.
const CRUMB_M: f32 = 1.0;
const CRUMBS: usize = 40;
const RETREAT_M: f32 = 3.0;

/// Манёвр выхода ступени 2, выбранный по геометрии в момент входа на ступень.
#[derive(Clone, Copy, Debug)]
enum Escape {
    /// Bullet Jump вверх к точке (край ямы / цель выше нас).
    Bj { look: [f32; 3], fired: bool },
    /// Прыжок вперёд через порог/барьер.
    Hop { dir: [f32; 2] },
    /// Шаг в самое открытое направление (с подскоком, если стоим).
    Side { dir: [f32; 2] },
}

/// Этап 5: единственный монитор прогресса (остаток маршрута за окно) и единственная лестница восстановления.
#[derive(Clone, Debug, Default)]
struct Recovery {
    armed: bool,
    /// Последний реальный прогресс (сбрасывается только им): общее время застоя.
    last_progress_ms: u64,
    /// Начало текущего цикла лестницы (прогресс или ступень 4).
    cycle_ms: u64,
    best_rem: f32,
    route_sig: Option<([i32; 3], [i32; 3], usize)>,
    step: u8,
    origin: [f32; 3],
    escape: Option<Escape>,
    last_escape_dir: Option<[f32; 2]>,
    retreat_to: Option<[f32; 3]>,
    crumbs: Vec<[f32; 3]>,
    /// Поза, время и маршрут прошлого тика: откат-телепорт игрой назад (яма возрождения).
    last: Option<([f32; 3], u64)>,
}

impl Recovery {
    fn hold(&mut self, now_ms: u64) {
        self.last_progress_ms = now_ms;
        self.cycle_ms = now_ms;
        self.step = 0;
        self.escape = None;
        self.retreat_to = None;
    }

    /// Монитор: прогресс = остаток маршрута уменьшился на `PROGRESS_M` относительно лучшего в цикле.
    /// Новый маршрут сбрасывает базу остатка, но не таймер: застой меряется временем, а не перестроениями.
    fn observe(&mut self, now_ms: u64, player: [f32; 3], grounded: bool, rem: Option<f32>, sig: Option<([i32; 3], [i32; 3], usize)>, hold: bool) {
        let base = rem.unwrap_or(f32::MAX);
        if !self.armed || hold {
            self.armed = true;
            self.best_rem = base;
            self.route_sig = sig;
            self.hold(now_ms);
        } else if self.route_sig != sig {
            self.route_sig = sig;
            self.best_rem = base;
        } else if base < self.best_rem - PROGRESS_M {
            self.best_rem = base;
            self.hold(now_ms);
        }
        if grounded && self.step == 0 && self.crumbs.last().is_none_or(|c| d3(*c, player) >= CRUMB_M) {
            self.crumbs.push(player);
            if self.crumbs.len() > CRUMBS {
                self.crumbs.remove(0);
            }
        }
    }
}

/// Самое открытое горизонтальное направление вокруг `base_dir` по лучам PhysX (голова/пояс/колени + капсула)
/// и динамическим препятствиям; `avoid` штрафует направление прошлого неудачного выхода.
fn most_open_dir(inp: &TickInput<'_>, base_dir: [f32; 2], ceil_above: bool, avoid: Option<[f32; 2]>) -> Option<[f32; 2]> {
    let p = inp.player;
    let (o_head, o_hi, o_lo, o_knee) = (
        [p[0], p[1] + 1.65, p[2]],
        [p[0], p[1] + 1.05, p[2]],
        [p[0], p[1] + 0.55, p[2]],
        [p[0], p[1] + 0.32, p[2]],
    );
    [45.0f32, -45.0, 90.0, -90.0, 135.0, -135.0, 180.0].iter().map(|&deg| {
        let d = rot_right(base_dir, deg);
        let ray = |o: [f32; 3], len: f32| inp.geom.and_then(|g| g.raycast(o, [o[0] + d[0] * len, o[1], o[2] + d[1] * len])).map_or(6.0, |u| u * len);
        let blocked_now = inp.geom.is_some_and(|g| g.corridor_sweep(p, [p[0] + d[0] * 1.2, p[1], p[2] + d[1] * 1.2], 0.34).is_some());
        let hi = if ceil_above { 6.0 } else { ray(o_hi, 6.0).min(ray(o_head, 6.0)) };
        let dist = hi.min(ray(o_lo, 6.0)).min(ray(o_knee, 2.5))
            .min(if blocked_now { 0.3 } else { 6.0 })
            .min(dynamic_ray_dist(p, d, 6.0, inp.dynamic_obstacles));
        let repeat = avoid.is_some_and(|a| a[0] * d[0] + a[1] * d[1] > 0.7);
        (dist - deg.abs() * 0.02 - if repeat { 2.5 } else { 0.0 }, dist, d)
    }).max_by(|a, b| a.0.total_cmp(&b.0)).filter(|c| c.1 > 0.6).map(|c| c.2)
}

/// Опора под точкой: пол навмеша или PhysX от +0.6 до -2.5 м. Без навмеша (юнит-тесты) — всегда есть.
fn floor_under(nav: Option<&Nav>, geom: Option<&Geometry>, p: [f32; 3]) -> bool {
    let Some(n) = nav else { return true };
    n.ground(p[0], p[2], p[1]).is_some_and(|g| g <= p[1] + 0.6 && p[1] - g < 2.5)
        || geom.is_some_and(|g| g.raycast([p[0], p[1] + 0.6, p[2]], [p[0], p[1] - 2.5, p[2]]).is_some())
}

/// Клавиши к горизонтальному направлению `dir` относительно камеры и взгляд на `look`.
fn drive_toward(inp: &TickInput<'_>, out: &mut TickOutput, dir: [f32; 2], look: [f32; 3]) {
    let cam_r = right_xz(inp.cam_forward);
    let [w, a, s, d] = keys_for([dir[0] * cam_r[0] + dir[1] * cam_r[1], dir[0] * inp.cam_forward[0] + dir[1] * inp.cam_forward[1]]);
    out.keys = [w, a, s, d, inp.sprint_on];
    out.look_pt = look;
    let l = [look[0] - inp.player[0], look[1] - (inp.player[1] + HEAD), look[2] - inp.player[2]];
    let n = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt().max(1e-4);
    out.look_dir = [l[0] / n, l[1] / n, l[2] / n];
}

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
        let err_yaw = if err_yaw.is_finite() { err_yaw } else { 0.0 };
        let err_pitch = if err_pitch.is_finite() { err_pitch } else { 0.0 };
        let dt = if dt.is_finite() { dt.clamp(0.002, 0.05) } else { 0.02 };
        let win_h = if win_h.is_finite() { win_h.max(480.0) } else { 1080.0 };
        if !self.vel_yaw.is_finite() { self.vel_yaw = 0.0; }
        if !self.vel_pitch.is_finite() { self.vel_pitch = 0.0; }
        if !self.acc_px_x.is_finite() { self.acc_px_x = 0.0; }
        if !self.acc_px_y.is_finite() { self.acc_px_y = 0.0; }
        // Плавная интерполяция профиля скорости по величине угла без ступеньки на пороге.
        let fast_k = if critical { 1.0 } else { ((err_yaw.abs() - 0.5) / 1.0).clamp(0.0, 1.0) };
        let base_omega = tp.cam_omega.clamp(4.0, 30.0);
        let base_vel = tp.cam_max_vel.clamp(2.0, 14.0);
        let base_accel = tp.cam_max_accel.clamp(12.0, 120.0);
        let omega = (base_omega + 6.0 * fast_k).min(0.62 / dt);
        let max_vel = base_vel + 3.3 * fast_k;
        let max_accel = (base_accel + 18.0 * fast_k).min(72.0);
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
            if !vel.is_finite() { *vel = 0.0; }
            let prev = *vel;
            if err.abs() < deadzone {
                let target_v: f32 = 0.0;
                *vel = target_v.clamp(prev - max_accel * dt, prev + max_accel * dt);
                if vel.abs() < 0.05 { *vel = 0.0; }
                return;
            }
            // Time-optimal sqrt braking envelope: guarantees zero slew-rate-induced overshoot
            // and eliminates limit-cycle ringing under real-game mouse transport delay (~25-40 ms).
            let v_brake = (2.0 * (max_accel * 0.72) * err.abs()).sqrt();
            let v_cap = max_vel.min(v_brake);
            let target_v = (omega * err).clamp(-v_cap, v_cap);
            let desired_a = (target_v - prev) / dt;
            let a = desired_a.clamp(-max_accel, max_accel);
            *vel = (prev + a * dt).clamp(-max_vel, max_vel);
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
    pub clearance: Option<&'a WorldClearance>,
    pub dynamic_obstacles: &'a [crate::geometry::DynamicObstacle],
    pub interactive_barriers: &'a [InteractiveBarrier],
    pub route_pts: &'a [[f32; 3]],
    pub route_jumps: &'a [bool],
    pub stop: [f32; 3],
    pub extracting: bool,
    pub parkour_on: bool,
    pub sprint_on: bool,
    pub aiming: bool,
    /// Сценарий держит игрока на месте (захват [X], катсцена, полёт Sling, стрельба): монитор прогресса на паузе.
    pub hold_progress: bool,
    pub aligned_override: Option<bool>,
    pub vitals: Option<PlayerVitals>,
    pub combat_hint: CombatMovementHint,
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
    pub do_glide_roll: bool,
    pub do_brake_dj: bool,
    pub do_slam: bool,
    pub do_ground_roll: bool,
    pub do_landing_slide: bool,
    pub do_jump: bool,
    pub do_melee: bool,
    pub do_interact_x: bool,
    pub crouch_slide: bool,
    pub aim_glide: bool,
    pub do_wall_hop: bool,
    pub do_revive_hold: bool,
    pub backtracking: bool,
    pub deadend_attempts: u8,
    pub forward_blocked: Option<[f32; 3]>,
    /// Ступень 1 лестницы: перестроить маршрут от текущей позы (без запретной зоны).
    pub replan: bool,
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
    pub maneuver_phase: &'static str,
    pub candidates: Vec<ManeuverCandidate>,
    pub arc_probes: Vec<ArcProbe>,
}

/// Active ballistic Parkour Link flight state tracked inside `Maneuver Commitment` (ADR-0013).
#[derive(Clone, Copy, Debug, PartialEq)]
struct BallisticFlight {
    landing: [f32; 3],
    launch_yaw: f32,
    redirect_after_ms: Option<u64>,
    dj_at_ms: Option<u64>,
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

impl ManeuverPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Grounded => "Grounded",
            Self::Launching { .. } => "Launching",
            Self::Airborne { .. } => "Airborne",
            Self::Recovery { .. } => "Recovery",
        }
    }
}

/// Единое чистое ядро `Movement Core` для живого оверлея и офлайн 3D-симулятора `wf-sim` (без backtracking).
pub struct WalkEngine {
    pub min_tail: Option<f32>,
    pub last_bj_ms: u64,
    pub last_roll_ms: u64,
    pub last_jump_ms: u64,
    pub last_wall_hop_ms: u64,
    pub last_wall_hit_ms: u64,
    last_air_redirect_ms: u64,
    air_redirected: bool,
    pub double_at_ms: Option<u64>,
    pub can_double_jump: bool,
    pub was_grounded: bool,
    pub air_peak_y: f32,
    pub prev_speed: f32,
    /// Единая модель физики (профиль текущего фрейма; оверлей подставляет откалиброванный).
    pub physics: PhysicsModel,
    mpc_plan: Option<crate::mpc::MpcPlan>,
    last_mpc_first: Option<crate::mpc::MpcAction>,
    maneuver: ManeuverPhase,
    active_flight: Option<BallisticFlight>,
    last_forward_replan_ms: u64,
    last_revive_ms: Option<u64>,
    grounded_ticks: u8,
    landing_slide_fired: bool,
    active_link_key: Option<([i32; 3], [i32; 3])>,
    active_link_attempts: u8,
    active_link_bj_ms: Option<u64>,
    retry_takeoff: Option<[f32; 3]>,
    retry_step_back_until_ms: u64,
    retry_pitch_boost: f32,
    banned_links: Vec<([i32; 3], [i32; 3], u64)>,
    door_wait_since_ms: Option<u64>,
    door_last_seen_ms: u64,
    last_melee_ms: u64,
    last_interact_ms: u64,
    console_attempts: Vec<([i32; 3], u8, u64)>,
    flow_field: Option<std::sync::Arc<wf_nav::flow_field::LocalFlowField>>,
    rec: Recovery,
    recent_bans: Vec<([i32; 3], u64)>,
    pub counters: WalkCounters,
}

impl WalkEngine {
    pub fn new() -> Self {
        Self {
            min_tail: None,
            last_bj_ms: 0,
            last_roll_ms: 0,
            last_jump_ms: 0,
            last_wall_hop_ms: 0,
            last_wall_hit_ms: 0,
            last_air_redirect_ms: 0,
            air_redirected: false,
            double_at_ms: None,
            can_double_jump: true,
            was_grounded: true,
            air_peak_y: 0.0,
            prev_speed: 0.0,
            physics: PhysicsModel::default(),
            mpc_plan: None,
            last_mpc_first: None,
            maneuver: ManeuverPhase::Grounded,
            active_flight: None,
            last_forward_replan_ms: 0,
            last_revive_ms: None,
            grounded_ticks: 2,
            landing_slide_fired: false,
            active_link_key: None,
            active_link_attempts: 0,
            active_link_bj_ms: None,
            retry_takeoff: None,
            retry_step_back_until_ms: 0,
            retry_pitch_boost: 0.0,
            banned_links: Vec::new(),
            door_wait_since_ms: None,
            door_last_seen_ms: 0,
            last_melee_ms: 0,
            last_interact_ms: 0,
            console_attempts: Vec::new(),
            flow_field: None,
            rec: Recovery::default(),
            recent_bans: Vec::new(),
            counters: WalkCounters::default(),
        }
    }

    pub fn set_flow_field(&mut self, ff: Option<std::sync::Arc<wf_nav::flow_field::LocalFlowField>>) {
        self.flow_field = ff;
    }

    pub fn retry_pitch_boost_rad(&self) -> f32 { self.retry_pitch_boost }

    pub fn set_mpc_plan(&mut self, plan: Option<crate::mpc::MpcPlan>) {
        self.mpc_plan = plan;
    }

    pub fn last_mpc_first(&self) -> Option<crate::mpc::MpcAction> {
        self.last_mpc_first
    }

    pub fn can_air_roll_now(&self) -> bool {
        match self.maneuver {
            ManeuverPhase::Airborne { did_air_roll, .. } => !did_air_roll,
            _ => true,
        }
    }

    pub fn bj_cd_ok_now(&self, now_ms: u64, tp: TuneParams) -> bool {
        let bj_every = tp.bj_every_ms.max(120);
        (self.last_bj_ms == 0 || now_ms.saturating_sub(self.last_bj_ms) > bj_every)
            && !self.in_retry_step_back(now_ms)
    }

    pub fn roll_cd_ok_now(&self, now_ms: u64, tp: TuneParams) -> bool {
        let roll_every = tp.roll_every_ms.max(120);
        (self.last_roll_ms == 0 || now_ms.saturating_sub(self.last_roll_ms) > roll_every)
            && (self.last_bj_ms == 0 || now_ms.saturating_sub(self.last_bj_ms) > 220)
    }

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
            self.retry_takeoff = Some(a);
            self.retry_step_back_until_ms = now_ms.saturating_add(RETRY_STEP_BACK_MS);
            self.retry_pitch_boost = RETRY_PITCH_BOOST_RAD;
            None
        } else {
            self.banned_links.retain(|&(_, _, until)| now_ms < until);
            self.banned_links.push((key.0, key.1, now_ms.saturating_add(LINK_BAN_TTL_MS)));
            self.active_link_key = None;
            self.active_link_attempts = 0;
            self.retry_takeoff = None;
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
        self.maneuver = ManeuverPhase::Grounded;
        self.active_flight = None;
        self.retry_takeoff = None;
        self.last_forward_replan_ms = 0;
        self.last_revive_ms = None;
        self.last_wall_hop_ms = 0;
        self.grounded_ticks = 2;
        self.landing_slide_fired = false;
        self.mpc_plan = None;
        self.last_mpc_first = None;
        self.rec = Recovery::default();
        self.recent_bans.clear();
    }

    /// Застой (мс без прогресса), пока работает лестница восстановления; 0 — движемся нормально.
    pub fn stuck_ms(&self, now_ms: u64) -> u64 {
        if self.rec.step > 0 { now_ms.saturating_sub(self.rec.last_progress_ms) } else { 0 }
    }

    pub fn recovering(&self) -> bool {
        self.rec.step > 0
    }

    /// Oscillation-safe ForwardBlocked ban point: avoids re-banning the exact same quantized cell within 8 s
    /// by offsetting toward the player when a repeated pocket is hit.
    fn record_recovery_ban(&mut self, base_pt: [f32; 3], player: [f32; 3], now_ms: u64) -> [f32; 3] {
        self.recent_bans.retain(|&(_, until)| now_ms < until);
        let k = quant_key(base_pt);
        let repeated = self.recent_bans.iter().any(|&(rk, _)| rk == k);
        let chosen = if repeated {
            [0.5 * (base_pt[0] + player[0]), player[1], 0.5 * (base_pt[2] + player[2])]
        } else {
            base_pt
        };
        self.recent_bans.push((quant_key(chosen), now_ms.saturating_add(8_000)));
        if self.recent_bans.len() > 12 {
            self.recent_bans.remove(0);
        }
        chosen
    }

    pub fn reset_leg(&mut self) {
        self.min_tail = None;
        self.double_at_ms = None;
        self.maneuver = ManeuverPhase::Grounded;
        self.active_flight = None;
        self.retry_takeoff = None;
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

    pub fn record_external_roll(&mut self, now_ms: u64) {
        self.counters.ground_rolls += 1;
        self.last_roll_ms = now_ms;
    }

    pub fn record_external_jump(&mut self, now_ms: u64) {
        self.counters.jumps += 1;
        self.last_jump_ms = now_ms;
    }

    /// Ступень 2: манёвр выхода по геометрии — BJ к краю ямы / к цели выше, прыжок через порог, иначе шаг
    /// в самое открытое направление. BJ пробуется через цикл, чтобы не биться им в одну и ту же стену.
    fn choose_escape(&self, inp: &TickInput<'_>, base_dir: [f32; 2], climb_to: Option<[f32; 3]>, hop_ahead: bool, ceil_above: bool) -> Escape {
        if inp.parkour_on && !ceil_above {
            let off_mesh = inp.nav.is_some_and(|n| n.locate(inp.player).is_none());
            let pit = if off_mesh { inp.nav.and_then(|n| n.find_pit_escape(inp.player, inp.geom)).map(|(_, portal)| portal) } else { None };
            // Прошлый цикл уже пробовал BJ (escape не сбрасывается до прогресса) — теперь шаг вбок.
            let bj_turn = !matches!(self.rec.escape, Some(Escape::Bj { .. }));
            if let Some(look) = pit.or(climb_to.map(|t| [t[0], inp.player[1] + 4.8, t[2]])).filter(|_| bj_turn) {
                return Escape::Bj { look, fired: false };
            }
            if hop_ahead {
                return Escape::Hop { dir: base_dir };
            }
        }
        Escape::Side { dir: most_open_dir(inp, base_dir, ceil_above, self.rec.last_escape_dir).unwrap_or([-base_dir[0], -base_dir[1]]) }
    }

    /// Лестница восстановления: эскалация по таймеру монитора (только на земле — в полёте ступени ждут
    /// приземления) и исполнение ступеней 2–3. Возвращает `true`, если тик забран лестницей.
    #[allow(clippy::too_many_arguments)]
    fn ladder(
        &mut self,
        inp: &TickInput<'_>,
        out: &mut TickOutput,
        base_dir: [f32; 2],
        climb_to: Option<[f32; 3]>,
        hop_ahead: bool,
        ceil_above: bool,
        may_ban: bool,
    ) -> bool {
        if !inp.grounded {
            return false;
        }
        let now = inp.now_ms;
        let speed = inp.vel[0].hypot(inp.vel[2]);
        let step = self.rec.step as usize;
        let elapsed = now.saturating_sub(self.rec.cycle_ms);
        // Не входим на ступень 1 на полном ходу (приземление после BJ/GlideRoll на 15–27 м/с), пока скорость не упадёт < 2.2 м/с
        // (или нет прогресса дольше 2.4 с — защита от бега по кругу).
        let can_enter = step > 0 || speed < 2.2 || elapsed >= 2400;
        if step < LADDER_STEP_MS.len() && elapsed >= LADDER_STEP_MS[step] && can_enter {
            self.rec.step += 1;
            match self.rec.step {
                1 => {
                    self.counters.stuck_events += 1;
                    self.rec.origin = inp.player;
                    self.min_tail = None;
                    out.replan = true;
                    out.action = "Перестроение от позы";
                }
                2 => {
                    let esc = self.choose_escape(inp, base_dir, climb_to, hop_ahead, ceil_above);
                    self.rec.last_escape_dir = Some(match esc {
                        Escape::Bj { look, .. } => [look[0] - inp.player[0], look[2] - inp.player[2]],
                        Escape::Hop { dir } | Escape::Side { dir } => dir,
                    });
                    self.rec.escape = Some(esc);
                }
                3 => {
                    let o = self.rec.origin;
                    self.rec.retreat_to = Some(
                        self.rec.crumbs.iter().rev().find(|c| dxz(**c, o) >= RETREAT_M).copied()
                            .unwrap_or([o[0] - base_dir[0] * RETREAT_M, o[1], o[2] - base_dir[1] * RETREAT_M]),
                    );
                }
                _ => {
                    let o = self.rec.origin;
                    if may_ban {
                        let ban = [o[0] + base_dir[0] * 1.2, o[1], o[2] + base_dir[1] * 1.2];
                        out.forward_blocked = Some(self.record_recovery_ban(ban, inp.player, now));
                    } else {
                        out.replan = true;
                    }
                    self.rec.cycle_ms = now;
                    self.rec.step = 0;
                    self.rec.retreat_to = None;
                    out.action = "Запретная зона + перестроение";
                    return true;
                }
            }
        }
        let p = inp.player;
        match (self.rec.step, self.rec.escape) {
            (2, Some(Escape::Bj { look, fired })) => {
                let d = [look[0] - p[0], look[2] - p[2]];
                let len = d[0].hypot(d[1]);
                let dir = if len > 0.5 { [d[0] / len, d[1] / len] } else { base_dir };
                drive_toward(inp, out, dir, look);
                out.critical_camera = true;
                out.climb = true;
                let aligned = inp.aligned_override.unwrap_or(dir[0] * inp.cam_forward[0] + dir[1] * inp.cam_forward[1] > 0.85);
                if !fired && aligned && self.bj_cd_ok_now(now, inp.tp) {
                    out.do_bj = true;
                    self.trigger_pit_escape_bj(now, inp.tp);
                    self.rec.escape = Some(Escape::Bj { look, fired: true });
                }
                out.action = "Выход: BJ вверх";
            }
            (2, Some(Escape::Hop { dir })) => {
                drive_toward(inp, out, dir, [p[0] + dir[0] * 4.5, p[1] + HEAD, p[2] + dir[1] * 4.5]);
                if inp.parkour_on && now.saturating_sub(self.last_jump_ms) > 420 {
                    out.do_jump = true;
                    self.record_external_jump(now);
                }
                out.action = "Выход: прыжок";
            }
            (2, Some(Escape::Side { dir })) => {
                drive_toward(inp, out, dir, [p[0] + dir[0] * 4.5, p[1] + HEAD, p[2] + dir[1] * 4.5]);
                out.crouch_slide = ceil_above;
                // Подскок при полном упоре: бордюры и перила.
                if inp.parkour_on && !ceil_above && speed < 0.5 && now.saturating_sub(self.last_jump_ms) > 550 {
                    out.do_jump = true;
                    self.record_external_jump(now);
                }
                out.action = "Выход: шаг вбок";
            }
            (3, _) => {
                let to = self.rec.retreat_to.unwrap_or(self.rec.origin);
                let v = [to[0] - p[0], to[2] - p[2]];
                let vlen = v[0].hypot(v[1]);
                if vlen < 0.6 {
                    out.keys = [false; 5];
                    out.action = "Откат: ждём перестроения";
                } else {
                    let (st, _) = depenetrate_if_touching_ex(inp.geom, inp.clearance, p, v, false, speed);
                    let slen = st[0].hypot(st[1]).max(1e-4);
                    drive_toward(inp, out, [st[0] / slen, st[1] / slen], [to[0], to[1] + HEAD, to[2]]);
                    out.action = "Откат по пройденному пути";
                }
            }
            _ => return false,
        }
        true
    }

    pub fn tick(&mut self, inp: &TickInput<'_>) -> TickOutput {
        let mut out = self.tick_inner(inp);
        out.maneuver_phase = self.maneuver.as_str();
        finalize_candidates(&mut out, self.physics.sprint_speed);
        out
    }

    fn tick_inner(&mut self, inp: &TickInput<'_>) -> TickOutput {
        let mut out = TickOutput {
            action: if inp.parkour_on { "бег" } else { "бег (паркур выкл)" },
            ..Default::default()
        };
        let dead_by_vitals = inp.vitals.is_some_and(|v| v.dead == Some(true) || v.hp.is_some_and(|hp| hp <= 0));
        let dead_by_immobile = self.stuck_ms(inp.now_ms) >= 5500 && inp.vel[0].hypot(inp.vel[2]) < 0.15;
        if (dead_by_vitals || dead_by_immobile)
            && self.last_revive_ms.is_none_or(|t| inp.now_ms.saturating_sub(t) >= REVIVE_COOLDOWN_MS)
        {
            out.do_revive_hold = true;
            self.last_revive_ms = Some(inp.now_ms);
            out.action = "Оживление [X]";
            return out;
        }
        if inp.route_pts.len() < 2 {
            // Без маршрута (островок навмеша, маршрут ещё не построен): та же лестница по камере и крошкам.
            self.rec.observe(inp.now_ms, inp.player, inp.grounded, None, None, inp.hold_progress);
            self.ladder(inp, &mut out, inp.cam_forward, None, false, false, false);
            return out;
        }
        let stop_dist = dxz(inp.stop, inp.player);
        let stop_dy = (inp.stop[1] - inp.player[1]).abs();
        // В фазе эвакуации (и wf-sim) достаточно ARRIVE (2.5 м), а для захвата цели [X] нужно подойти вплотную (~1.1 м).
        let arrive = if inp.extracting { ARRIVE } else { 1.1 };
        if stop_dist < arrive && stop_dy < ARRIVE_DY {
            out.arrived = true;
            return out;
        }

        let speed = inp.vel[0].hypot(inp.vel[2]);
        let (s, t, rem) = segment_geom(inp.route_pts, inp.route_jumps, inp.player, self.min_tail, inp.geom);
        // Монитор прогресса (единственный). Яма возрождения: игра телепортировала назад по маршруту (> 8 м за тик,
        // остаток вырос) — запретная зона над местом падения. Телепорты/Sling вперёд остаток уменьшают и не считаются.
        let sig = Some((quant_key(inp.route_pts[0]), quant_key(inp.route_pts[inp.route_pts.len() - 1]), inp.route_pts.len()));
        if let Some((p0, t0)) = self.rec.last {
            let jump = d3(p0, inp.player);
            let rem_at = |p| nearest_forward(inp.route_pts, p, None).map_or(f32::MAX, |(_, _, r)| r);
            if !inp.hold_progress && self.rec.route_sig == sig && inp.now_ms.saturating_sub(t0) < 350
                && jump > 8.0 && jump < 120.0 && rem_at(inp.player) > rem_at(p0) + 4.0
            {
                let y = self.rec.crumbs.last().map_or(inp.player[1], |c| c[1]);
                out.banned_link = Some([p0[0], y, p0[2]]);
                self.min_tail = None;
            }
        }
        self.rec.last = Some((inp.player, inp.now_ms));
        let standoff_hold = inp.combat_hint.hold_standoff_from.is_some_and(|(tgt, sd)| sd > 0.1 && dxz(inp.player, tgt) < sd);
        // У цели захвата/врага на том же этаже не «застреваем»: там работают проверки сценария.
        let near_target_hold = !inp.extracting && stop_dist < 4.5 && stop_dy < 1.5;
        self.rec.observe(inp.now_ms, inp.player, inp.grounded, Some(rem), sig, inp.hold_progress || standoff_hold || near_target_hold);
        let seg_above_player = inp.route_pts[s][1] > inp.player[1] + 1.15
            || inp.route_pts[s + 1][1] > inp.player[1] + 1.15;
        // Мгновенный `Pit Escape`: только если игрок реально ВНЕ `Navigation Mesh` (яма/карман ниже маршрута);
        // со ступени 2 лестницы выход из ямы выбирает она.
        if inp.grounded && inp.parkour_on && speed < 4.5 && seg_above_player
            && self.rec.step < 2
            && inp.nav.is_some_and(|n| n.locate(inp.player).is_none())
        {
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
        // Персонажа подбросил внешний поток/водопад, а не наш прыжок.
        let external_lift = !inp.grounded && inp.vel[1] > 5.0
            && inp.now_ms.saturating_sub(self.last_bj_ms) > 900
            && inp.now_ms.saturating_sub(self.last_jump_ms) > 900
            && inp.nav.is_none_or(|n| {
                n.ground(inp.player[0], inp.player[2], inp.player[1])
                    .is_none_or(|gy| inp.player[1] - gy > 1.2)
            });
        let fresh_mpc = self
            .mpc_plan
            .filter(|p| p.is_fresh(inp.now_ms, inp.player, 0));
        self.min_tail = Some(self.min_tail.map_or(rem, |m| m.min(rem)));
        out.leg_idx = s;
        out.rem = rem;

        let end = inp.route_pts[s + 1];
        let cur_jump = inp.route_jumps.get(s).copied().unwrap_or(false);
        let next_jump = inp.route_jumps.get(s + 1).copied().unwrap_or(false);
        let upcoming_takeoff = if !cur_jump {
            upcoming_takeoff_within(inp.route_pts, inp.route_jumps, s, inp.player, TAKEOFF_BJ_SUPPRESS_M)
        } else {
            None
        };
        let near_upcoming_takeoff = upcoming_takeoff.is_some();
        // Active or imminent ballistic Parkour Link (on current jump segment or immediately approaching its Takeoff Point).
        let active_link: Option<([f32; 3], [f32; 3], Option<BallisticPlan>)> = if cur_jump {
            let plan = inp.nav.and_then(|n| n.ballistic_plan_for_segment(inp.route_pts[s], end));
            Some((inp.route_pts[s], end, plan))
        } else if let Some((k, _)) = upcoming_takeoff {
            if k == s + 1 && k + 1 < inp.route_pts.len() {
                let plan = inp.nav.and_then(|n| n.ballistic_plan_for_segment(inp.route_pts[k], inp.route_pts[k + 1]));
                Some((inp.route_pts[k], inp.route_pts[k + 1], plan))
            } else {
                None
            }
        } else {
            None
        };
        // Отслеживание срыва активного `Parkour Link` (вертикальных балконов, окон и пролётов):
        // 1-я неудача — возврат к Takeoff Point для 1 ретрая; 2-я неудача — бан на 30 с + A* reroute.
        if let Some((takeoff, landing, _)) = active_link {
            if !takeoff.iter().zip(landing.iter()).all(|(a, b)| (a - b).abs() < 0.1) {
                let key = (quant_key(takeoff), quant_key(landing));
                if self.active_link_key != Some(key) {
                    self.active_link_key = Some(key);
                    self.active_link_attempts = 0;
                    self.active_link_bj_ms = None;
                    self.retry_takeoff = None;
                    self.retry_pitch_boost = 0.0;
                }
                if let Some(t_bj) = self.active_link_bj_ms {
                    let failed_climb = landing[1] > inp.player[1] + 0.8;
                    let failed_short = dxz(inp.player, landing) > 2.2
                        && dxz(inp.player, takeoff) < dxz(takeoff, landing) * 0.85;
                    if inp.grounded && inp.now_ms.saturating_sub(t_bj) > 500 && (failed_climb || failed_short) {
                        if let Some(mid) = self.report_parkour_link_failure(takeoff, landing, inp.now_ms) {
                            out.banned_link = Some(mid);
                            out.replan = true;
                        }
                    }
                }
            }
        } else if !cur_jump {
            self.active_link_bj_ms = None;
            self.retry_takeoff = None;
            self.retry_pitch_boost = 0.0;
        }
        // Check whether we are currently walking back to the Takeoff Point for our 1 retry.
        let mut retry_walk_back_target: Option<[f32; 3]> = None;
        if let Some(rt_pos) = self.retry_takeoff {
            let dist_rt = dxz(inp.player, rt_pos);
            let stored_clear_retry = dist_rt <= TAKEOFF_ZONE_R
                && active_link.is_none_or(|(_, landing, plan_opt)| {
                    plan_opt.is_none_or(|p| {
                        p.maneuver == ParkourManeuver::Drop
                            || ballistic_trajectory_clear(inp.geom, inp.dynamic_obstacles, inp.player, landing, p, self.physics)
                    })
                });
            let live_clear_retry = !self.in_retry_step_back(inp.now_ms)
                && dist_rt <= EARLY_LAUNCH_MAX_R
                && active_link.is_some_and(|(_, landing, _)| {
                    validate_parkour_link(inp.geom, inp.player, landing, &self.physics)
                        .is_some_and(|p| {
                            p.maneuver != ParkourManeuver::Drop
                                && ballistic_trajectory_clear(inp.geom, inp.dynamic_obstacles, inp.player, landing, p, self.physics)
                        })
                });
            if !self.in_retry_step_back(inp.now_ms) && (stored_clear_retry || live_clear_retry) {
                self.retry_takeoff = None;
            } else {
                retry_walk_back_target = Some(rt_pos);
            }
        }
        let down = (cur_jump && end[1] < inp.player[1] - 0.7)
            || (end[1] < inp.player[1] - 2.0 && dxz(inp.player, end) < 8.0);
        let (path_straight, straight_dir_raw, slope) = straight_run(inp.route_pts, inp.route_jumps, s, t);
        let (to_axis_xz, cross_track_m) = cross_track_to_segment(inp.player, inp.route_pts[s], end);
        let la_base = adaptive_lookahead(speed, inp.tp);
        let la = if !down && !cur_jump && path_straight < 8.0 {
            la_base.min(path_straight.max(2.2))
        } else {
            la_base
        };
        let mut goal = if down { past_edge(inp.route_pts, s, inp.player) } else { ahead(inp.route_pts, inp.route_jumps, s, t, la) };
        // H8.10a: если lookahead ушёл за угол/дверной косяк (капсула r=0.42 к `goal` режет стену), держим цель на ближайшем углу `end`.
        if !down && !cur_jump && dxz(goal, end) > 0.25 {
            if let Some(g) = inp.geom {
                if let Some(hit) = g.corridor_sweep(inp.player, goal, 0.42) {
                    // Контакт в начале sweep у самой вершины поворота. Выходим с угла по следующему отрезку.
                    let can_leave_corner = inp.grounded && hit <= 0.01 && dxz(inp.player, end) < 0.45
                        && !g.blocked([inp.player[0], inp.player[1] + 1.05, inp.player[2]],
                            [goal[0], goal[1] + 1.05, goal[2]]);
                    if !can_leave_corner { goal = end; }
                }
            }
        }
        out.goal = goal;
        out.down = down;

        let ceil_p0 = [inp.player[0], inp.player[1] + 1.2, inp.player[2]];
        let ceil_p1 = [inp.player[0], inp.player[1] + 2.55, inp.player[2]];
        let ceil_hit_u = inp.geom.and_then(|g| g.raycast(ceil_p0, ceil_p1));
        let ceil_above = ceil_hit_u.is_some();
        out.ceil_above = ceil_above;
        let ceil_hit = ceil_hit_u.map(|u| [ceil_p0[0], ceil_p0[1] + (ceil_p1[1] - ceil_p0[1]) * u, ceil_p0[2]]);
        out.arc_probes.push(ArcProbe {
            kind: "ceiling".into(),
            points: vec![ceil_p0, ceil_hit.unwrap_or(ceil_p1)],
            clear: !ceil_above,
            hit_pos: ceil_hit,
        });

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
            || (end_dy > 1.2 && end_dxz < 12.0 && (chest_wall || self.rec.step > 0))
            || (goal_dy > 1.1 && goal_dxz < 7.0 && chest_wall)
        );
        let climb = (cur_jump && !down && end_dy > 0.75) || ledge_climb;
        let flat_gap_jump = cur_jump && !down && end_dy <= 0.75;
        let climb_dy = end_dy.max(goal_dy).max(0.0);
        out.climb = climb;
        out.climb_dy = climb_dy;
        out.critical_camera = climb && !ceil_above && inp.grounded;

        let axis_clear = inp.geom.is_none_or(|g| {
            let y = inp.player[1] + 0.95;
            !g.blocked(
                [inp.player[0], y, inp.player[2]],
                [inp.player[0] + to_axis_xz[0], y, inp.player[2] + to_axis_xz[1]],
            )
        });
        let track_xz = if self.rec.step == 0 && !down && !climb && !cur_jump && cross_track_m > 0.35 && axis_clear {
            let r_len = raw_xz[0].hypot(raw_xz[1]).max(1e-4);
            let ax_dir = [to_axis_xz[0] / cross_track_m, to_axis_xz[1] / cross_track_m];
            let fwd_dir = [raw_xz[0] / r_len, raw_xz[1] / r_len];
            // Плавный возврат на ось маршрута (Stanley-компонента): тянет обратно при смещении 0.35..2.5 м,
            // работает и на земле, и при воздушном подруливании WASD (только если путь к оси не перекрыт стеной).
            let pull = ((cross_track_m - 0.35) / 2.15).clamp(0.0, 1.0) * 0.65;
            let bx = fwd_dir[0] * (1.0 - pull * 0.35) + ax_dir[0] * pull;
            let bz = fwd_dir[1] * (1.0 - pull * 0.35) + ax_dir[1] * pull;
            let blen = bx.hypot(bz).max(1e-4);
            [bx / blen * r_len, bz / blen * r_len]
        } else {
            raw_xz
        };

        let (mut steered_xz, close_block) = if let Some(rt_pos) = retry_walk_back_target {
            let to_rt = [rt_pos[0] - inp.player[0], rt_pos[2] - inp.player[2]];
            let rlen_rt = to_rt[0].hypot(to_rt[1]);
            let back_v = if rlen_rt > 0.2 {
                [to_rt[0] / rlen_rt * 3.0, to_rt[1] / rlen_rt * 3.0]
            } else {
                [-raw_xz[0], -raw_xz[1]]
            };
            depenetrate_if_touching_ex(inp.geom, inp.clearance, inp.player, back_v, !inp.grounded, speed)
        } else if self.in_retry_step_back(inp.now_ms) || (climb && ceil_above && end_dxz < 5.0) {
            let away = [inp.player[0] - end[0], inp.player[2] - end[2]];
            let alen = away[0].hypot(away[1]);
            let back_v = if alen > 0.2 { [away[0] / alen * 3.0, away[1] / alen * 3.0] } else { [-raw_xz[0], -raw_xz[1]] };
            depenetrate_if_touching_ex(inp.geom, inp.clearance, inp.player, back_v, !inp.grounded, speed)
        } else if climb || cur_jump || (!inp.extracting && stop_dist < 4.5) {
            (raw_xz, false)
        } else {
            // WANS Local Planner: курс A*+Funnel с возвратом на ось (`track_xz`) + PhysX/Clearance депенетрация.
            depenetrate_if_touching_ex(inp.geom, inp.clearance, inp.player, track_xz, !inp.grounded, speed)
        };
        // Край без опоры (ни навмеша, ни пола PhysX) по ходу движения, а маршрут не прыжок и не спуск:
        // не сходим с края, а возвращаемся на линию маршрута (яма дороже любого застревания).
        if inp.grounded && inp.nav.is_some() && !down && !climb && !cur_jump && speed > 1.0 {
            let la = (speed * 0.15).clamp(0.5, 1.5);
            let probe = [inp.player[0] + inp.vel[0] / speed * la, inp.player[1], inp.player[2] + inp.vel[2] / speed * la];
            let back = ahead(inp.route_pts, inp.route_jumps, s, t, 1.5);
            if !floor_under(inp.nav, inp.geom, probe) && floor_under(inp.nav, inp.geom, back) {
                steered_xz = [back[0] - inp.player[0], back[2] - inp.player[2]];
            }
        }

        // Боевая дистанция (AoE / Charge): удерживаем `>= safe_dist` от цели, уходя вбок/назад.
        let mut standoff_active = false;
        if let Some((tgt, safe_dist)) = inp.combat_hint.hold_standoff_from {
            let d_tgt = dxz(inp.player, tgt);
            if safe_dist > 0.1 && d_tgt < safe_dist {
                standoff_active = true;
                let away = if d_tgt > 1e-3 {
                    [(inp.player[0] - tgt[0]) / d_tgt, (inp.player[2] - tgt[2]) / d_tgt]
                } else {
                    [-inp.cam_forward[0], -inp.cam_forward[1]]
                };
                let lat = right_xz(away);
                let desired = [
                    (away[0] * 0.85 + lat[0] * 0.35) * 4.0,
                    (away[1] * 0.85 + lat[1] * 0.35) * 4.0,
                ];
                let (st, _) = depenetrate_if_touching(inp.geom, inp.clearance, inp.player, desired, !inp.grounded);
                steered_xz = st;
            }
        }

        // Классификация живых `Dynamic Obstacle` прямо на пути (выдвигаемые барьеры, колонны, двери).
        let mut dyn_door_ahead = false;
        let mut door_in_bj_range = false;
        let mut dyn_vault_top: Option<f32> = None;
        let rlen = raw_xz[0].hypot(raw_xz[1]);
        if rlen > 0.2 && !inp.dynamic_obstacles.is_empty() {
            let fdir = [raw_xz[0] / rlen, raw_xz[1] / rlen];
            let rdir = right_xz(fdir);
            let mut nearest_d = f32::MAX;
            let mut nearest_obs: Option<&crate::geometry::DynamicObstacle> = None;
            for obs in inp.dynamic_obstacles {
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
                    && gap > -0.2 && gap < 3.6 && lat.abs() < (proj_lat * 0.78).max(0.45)
                {
                    door_in_bj_range = true;
                }
                let max_gap = match obs.kind {
                    crate::geometry::DynamicObstacleKind::DoorLeaf => door_gap,
                    crate::geometry::DynamicObstacleKind::PopUpBarrier => 5.2,
                    _ => 4.2,
                };
                let lat_limit = if obs.kind == crate::geometry::DynamicObstacleKind::DoorLeaf {
                    (proj_lat * 0.72).max(0.45)
                } else {
                    proj_lat + 0.52
                };
                if gap > -0.3 && gap < max_gap && lat.abs() < lat_limit && gap < nearest_d {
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
            self.door_last_seen_ms = inp.now_ms;
            out.waiting_door = true;
            out.door_wait_ms = inp.now_ms.saturating_sub(start_ms);
            // Если дверь не открывается > 0.9 с, игрок мог упереться в косяк сбоку — смещаемся к центру `DoorLeaf`.
            if out.door_wait_ms > 900 {
                if let Some(door) = inp.dynamic_obstacles.iter()
                    .filter(|o| o.kind == crate::geometry::DynamicObstacleKind::DoorLeaf)
                    .min_by(|a, b| {
                        let da = dxz(inp.player, [0.5 * (a.lo[0] + a.hi[0]), inp.player[1], 0.5 * (a.lo[2] + a.hi[2])]);
                        let db = dxz(inp.player, [0.5 * (b.lo[0] + b.hi[0]), inp.player[1], 0.5 * (b.lo[2] + b.hi[2])]);
                        da.total_cmp(&db)
                    })
                {
                    let cx = 0.5 * (door.lo[0] + door.hi[0]);
                    let cz = 0.5 * (door.lo[2] + door.hi[2]);
                    let dcx = cx - inp.player[0];
                    let dcz = cz - inp.player[2];
                    if dcx.hypot(dcz) > 0.35 {
                        steered_xz = [dcx, dcz];
                    }
                }
            }
        } else if inp.now_ms.saturating_sub(self.door_last_seen_ms) > 350 {
            self.door_wait_since_ms = None;
        }
        out.close_block = close_block;

        let cam_r = right_xz(inp.cam_forward);
        let rel_x = steered_xz[0] * cam_r[0] + steered_xz[1] * cam_r[1];
        let rel_z = steered_xz[0] * inp.cam_forward[0] + steered_xz[1] * inp.cam_forward[1];
        let [w, a, s_, d] = keys_for([rel_x, rel_z]);
        let sprint = inp.sprint_on && (inp.extracting || stop_dist >= DECEL_STOP) && (!close_block || !chest_wall);
        out.keys = [w, a, s_, d, sprint];
        let moving_forward = w && !s_;

        let seg_len = dxz(inp.player, end).max(0.1);
        let seg_slope = ((end[1] - inp.player[1]) / seg_len).clamp(-0.6, 0.6);
        // При смещении от оси коридора (после приземления у стены/колонны) строим луч и прицел к осевой точке
        // `center_target = ahead(d_aim)`, чтобы BJ автоматически возвращал персонажа в центр проёма, а не летел вдоль стены.
        let center_target = ahead(inp.route_pts, inp.route_jumps, s, t, path_straight.min(LOOK_AHEAD));
        let ct_dx = center_target[0] - inp.player[0];
        let ct_dz = center_target[2] - inp.player[2];
        let ct_len = ct_dx.hypot(ct_dz);
        let center_dir = (ct_len > 1.2).then(|| [ct_dx / ct_len, ct_dz / ct_len])
            .filter(|cd| cd[0] * straight_dir_raw[0] + cd[1] * straight_dir_raw[1] > 0.70);
        let mut straight_dir = straight_dir_raw;
        let (roll_clear, mut bj_clear, ceil_ok) = if path_straight >= inp.tp.roll_min.min(2.2) && !climb {
            let (rc0, bc0, ok0) = corridor_clearance_profile(
                inp.geom, inp.player, straight_dir_raw, slope, seg_slope, seg_len, path_straight.min(24.0), inp.tp,
            );
            let (rc, bc, ok) = if let Some(cd) = center_dir {
                let (rc1, bc1, ok1) = corridor_clearance_profile(
                    inp.geom, inp.player, cd, slope, seg_slope, seg_len, path_straight.min(24.0), inp.tp,
                );
                if bc1 > bc0 + 0.35 || (bc1 >= bc0 - 0.2 && rc1 >= rc0) {
                    straight_dir = cd;
                    (rc1, bc1, ok1)
                } else {
                    (rc0, bc0, ok0)
                }
            } else {
                (rc0, bc0, ok0)
            };
            ((rc - 0.3).max(0.0).min(path_straight), (bc - 0.3).max(0.0).min(path_straight), ok)
        } else {
            (0.0, 0.0, !ceil_above)
        };
        out.straight_dir = (path_straight >= inp.tp.roll_min && !climb).then_some(straight_dir);
        // Сохраняем чистоту коридора вдоль `straight_dir` до клампа по `cam_forward`, чтобы на повороте (`!aligned`)
        // `Ground Roll` не воровал слот у `Bullet Jump`, пока камера ещё докручивается от стены.
        let bj_clear_corridor = bj_clear;
        if bj_clear >= inp.tp.bj_min {
            // Проверяем только ближний вылет по `cam_forward` (до 4.5 м); не обнуляем `bj_clear` из-за
            // дверной перемычки (`!cam_ceil`), т.к. 3D `Ballistic Arc Check` ниже подберёт плоский pitch.
            let (cam_roll, _, _cam_ceil) = corridor_clearance_profile(
                inp.geom, inp.player, inp.cam_forward, slope, seg_slope, seg_len, 4.5, inp.tp,
            );
            if cam_roll < 3.4 {
                bj_clear = bj_clear.min(cam_roll);
            }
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

        // Evaluate Rolling Launch for an active or imminent ballistic Parkour Link (ADR-0013):
        // fire without braking inside `TAKEOFF_ZONE_R`, or earlier when a live Ballistic Arc Check to landing is clear.
        let mut rolling_launch: Option<([f32; 3], [f32; 3], BallisticPlan)> = None;
        if let Some((takeoff, landing, Some(plan))) = active_link {
            if plan.maneuver != ParkourManeuver::Drop
                && inp.grounded
                && !ceil_above
                && !self.is_link_banned(takeoff, landing, inp.now_ms)
                && !self.in_retry_step_back(inp.now_ms)
                && retry_walk_back_target.is_none()
            {
                let dist_to_takeoff = dxz(inp.player, takeoff);
                if dist_to_takeoff <= TAKEOFF_ZONE_R {
                    let mut p = plan;
                    if self.retry_pitch_boost > 0.01 {
                        p.launch_pitch = (p.launch_pitch + self.retry_pitch_boost).min(1.38);
                    }
                    if ballistic_trajectory_clear(inp.geom, inp.dynamic_obstacles, inp.player, landing, p, self.physics) {
                        rolling_launch = Some((takeoff, landing, p));
                        out.critical_camera = true;
                    }
                } else if dist_to_takeoff <= EARLY_LAUNCH_MAX_R {
                    if let Some(early_plan) = validate_parkour_link(inp.geom, inp.player, landing, &self.physics) {
                        if early_plan.maneuver != ParkourManeuver::Drop
                            && ballistic_trajectory_clear(inp.geom, inp.dynamic_obstacles, inp.player, landing, early_plan, self.physics)
                        {
                            rolling_launch = Some((takeoff, landing, early_plan));
                            out.critical_camera = true;
                        }
                    }
                }
            }
        }
        let air_roll_pending = matches!(self.maneuver, ManeuverPhase::Airborne { want_air_roll: true, did_air_roll: false, .. });
        let air_preturn_d = if air_roll_pending { 4.8 } else { (speed * 0.35).clamp(5.0, 9.5) };
        let flight_elapsed_ms = match self.maneuver {
            ManeuverPhase::Airborne { launched_ms, .. } => inp.now_ms.saturating_sub(launched_ms),
            ManeuverPhase::Launching { started_ms, .. } => inp.now_ms.saturating_sub(started_ms),
            _ => 0,
        };
        let mut look_pt = if let Some((_, _, plan)) = rolling_launch {
            look_point_for_angles(inp.player, plan.launch_yaw, plan.launch_pitch)
        } else if !inp.grounded && self.active_flight.is_some_and(|f| f.redirect_after_ms.is_some()) {
            let fl = self.active_flight.unwrap();
            let rt_ms = fl.redirect_after_ms.unwrap();
            if flight_elapsed_ms < rt_ms {
                look_point_for_angles(inp.player, fl.launch_yaw, 0.15)
            } else {
                [fl.landing[0], fl.landing[1] + HEAD * 0.5, fl.landing[2]]
            }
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
        } else if ((!inp.grounded && end_dxz < air_preturn_d) || (inp.grounded && end_dxz < 1.8 && path_straight < inp.tp.bj_min && !close_block))
            && !down && !climb && s + 2 < inp.route_pts.len() && !next_jump
        {
            // H5.3 + H8.2 + WANS: доворачиваем камеру на следующий сегмент заранее в полёте (до 9.5 м при 22 м/с)
            // или на подходе к углу (< 2.6 м), чтобы при касании пола камера уже была выровнена для мгновенного BJ!
            let next_pt = inp.route_pts[s + 2];
            let up = if ceil_ok { inp.tp.look_up_flat } else { -0.15 };
            [next_pt[0], next_pt[1].max(inp.player[1]) + HEAD + up, next_pt[2]]
        } else if !down && path_straight >= inp.tp.roll_min && bj_clear >= 2.5 && {
            let g_len = raw_xz[0].hypot(raw_xz[1]).max(1e-4);
            (raw_xz[0] * straight_dir[0] + raw_xz[1] * straight_dir[1]) / g_len > 0.90
        } {
            let d_aim = path_straight.min(LOOK_AHEAD);
            // Низкая настильная дуга (+0.08 / -0.05 м): быстрее касаемся пола (~480 мс вместо 710 мс зависания)
            // и сразу запускаем следующий BJ->AirRoll без ударов в верхние притолоки.
            let up = if ceil_ok && !ceil_above && bj_clear >= 10.0 {
                0.08
            } else if ceil_ok && !ceil_above && bj_clear >= inp.tp.bj_min {
                -0.05
            } else if ceil_ok {
                inp.tp.look_up_flat
            } else {
                -0.15
            };
            [inp.player[0] + straight_dir[0] * d_aim, inp.player[1] + slope * d_aim + HEAD + up, inp.player[2] + straight_dir[1] * d_aim]
        } else {
            // Используем lookahead 7.5 м: смотрим ровно в ближайший проём/поворот, не уводя камеру на 14 м сквозь стену.
            let q = if down {
                goal
            } else {
                ahead(inp.route_pts, inp.route_jumps, s, t, LOOK_AHEAD.min(7.5))
            };
            let up = if ceil_ok { inp.tp.look_up_flat } else { -0.15 };
            [q[0], q[1].max(inp.player[1]) + HEAD + up, q[2]]
        };
        if let Some(top) = dyn_vault_top {
            look_pt[1] = look_pt[1].max(top + 0.95);
        }
        if climb && rolling_launch.is_none() && self.retry_pitch_boost > 0.01 {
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
        // 0.82 (~35°) на широком прямом коридоре (`bj_clear >= 10.0`), 0.86 (~31°) иначе; 0.90 для BJ->AirRoll.
        let align_thresh = if climb {
            0.86
        } else if bj_clear >= 10.0 {
            0.82
        } else {
            0.86
        };
        let aligned = inp.aligned_override.unwrap_or(align_cos > align_thresh);
        let aligned_combo = inp.aligned_override.unwrap_or(align_cos > 0.90);
        out.aligned = aligned;

        let bj_every = inp.tp.bj_every_ms.max(90);
        let roll_every = inp.tp.roll_every_ms.max(100);
        let double_after = inp.tp.double_after_ms.max(80);
        let air_roll_after = inp.tp.air_roll_after_ms.max(65);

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
            self.maneuver = ManeuverPhase::Recovery { until_ms: inp.now_ms + 70 };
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
                } else if inp.now_ms.saturating_sub(started_ms) >= 140 {
                    self.maneuver = ManeuverPhase::Grounded;
                    self.active_flight = None;
                }
            }
            ManeuverPhase::Airborne { launched_ms, climb: m_climb, want_air_roll, want_double_jump, did_air_roll } => {
                if inp.grounded && inp.now_ms.saturating_sub(launched_ms) >= 130 {
                    // `grounded_ticks >= 2` already enforces landing stability; skip extra 40ms Recovery wait.
                    self.maneuver = ManeuverPhase::Grounded;
                    self.active_flight = None;
                    self.double_at_ms = None;
                    self.can_double_jump = true;
                    self.air_redirected = false;
                } else if inp.aiming && !inp.combat_hint.want_aim_glide && (want_air_roll || want_double_jump || !did_air_roll) {
                    // При AimGlide воздушный паркур сохраняет импульс; без AimGlide боевой перехват гасит отложенные прыжки.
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
        let bj_min_eff = if speed > 32.0 { inp.tp.bj_min.max(10.0) } else { inp.tp.bj_min };
        let base_pitch = (out.look_dir[1]).clamp(-0.6, 0.9).asin();
        let urgent_arc = climb || flat_gap_jump;
        let avoid_zones: Vec<([f32; 3], f32)> = self
            .recent_bans
            .iter()
            .filter(|&&(_, until)| inp.now_ms < until)
            .map(|&(k, _)| ([k[0] as f32 * 0.5, k[1] as f32 * 0.5, k[2] as f32 * 0.5], inp.tp.avoid_radius))
            .collect();
        let fan_base_dir = if straight_dir[0].hypot(straight_dir[1]) > 0.5 {
            straight_dir
        } else if rlen > 0.2 {
            [raw_xz[0] / rlen, raw_xz[1] / rlen]
        } else {
            inp.cam_forward
        };
        let (selected_arc, arc_ok, arc_off_route, bj_probe) = if let Some((_, landing, plan)) = rolling_launch {
            let pts = sample_ballistic_arc(inp.player, landing, plan, &self.physics);
            (None, true, false, ArcProbe { kind: "bj".into(), points: pts, clear: true, hit_pos: None })
        } else if dyn_vault_top.is_some() {
            // For a pop-up vault the clearance above its top was checked when selecting the maneuver.
            let probe = ballistic_arc_probe(
                inp.geom, inp.dynamic_obstacles, inp.player, inp.cam_forward, base_pitch, 0.45, self.physics,
            );
            (None, true, false, ArcProbe { clear: true, hit_pos: None, ..probe })
        } else if urgent_arc {
            let duration = (look_xz_len / self.physics.bj_vh.max(1.0)).clamp(0.25, 0.70);
            let start_has_floor = inp.geom.is_some_and(|g| {
                g.raycast([inp.player[0], inp.player[1] + 0.5, inp.player[2]], [inp.player[0], inp.player[1] - 2.0, inp.player[2]]).is_some()
            });
            let ev = evaluate_route_bound_arc(
                inp.geom, inp.nav, inp.dynamic_obstacles, &avoid_zones,
                inp.route_pts, s, inp.player, inp.cam_forward, 0.0, base_pitch, duration,
                self.physics, false, !climb, start_has_floor,
            );
            let ok = ev.accepted();
            let off_r = !ok && ev.geom_clear;
            let sel = ok.then(|| ev.clone());
            (sel, ok, off_r, ev.into_probe())
        } else if !down && (path_straight >= bj_min_eff || bj_clear >= bj_min_eff) {
            // При низкой перемычке (`!ceil_ok`) стартуем веер с плоского угла `-0.16 rad`,
            // чтобы 3D `Ballistic Arc Check` пропускал чистые горизонтальные BJ сквозь дверные арки.
            let seed_pitch = if ceil_ok { base_pitch } else { base_pitch.min(-0.16) };
            let (best, probe_ev) = pick_route_bound_arc_fan(
                inp.geom, inp.nav, inp.dynamic_obstacles, &avoid_zones,
                inp.route_pts, s, inp.player, fan_base_dir, seed_pitch, 0.70,
                self.physics, true, true,
            );
            let ok = best.is_some();
            let off_r = !ok && probe_ev.geom_clear;
            if let Some(ref b) = best {
                // Если дверной косяк подрезал прямой `0°` луч, но веер `±7°/±14°` нашёл чистую Route-Bound дугу —
                // засчитываем прогресс найденной дуги в `bj_clear`, чтобы BJ не отбрасывался ложным `bj_clear`.
                if b.yaw_offset_deg != 0.0 && bj_clear < bj_min_eff {
                    bj_clear = bj_clear.max(b.progress_m.min(path_straight));
                    out.bj_clear = bj_clear;
                }
            }
            (best, ok, off_r, probe_ev.into_probe())
        } else {
            let start_has_floor = inp.geom.is_some_and(|g| {
                g.raycast([inp.player[0], inp.player[1] + 0.5, inp.player[2]], [inp.player[0], inp.player[1] - 2.0, inp.player[2]]).is_some()
            });
            let ev = evaluate_route_bound_arc(
                inp.geom, inp.nav, inp.dynamic_obstacles, &avoid_zones,
                inp.route_pts, s, inp.player, fan_base_dir, 0.0, base_pitch, 0.70,
                self.physics, !down, !down, start_has_floor,
            );
            let ok = ev.accepted();
            let off_r = !ok && ev.geom_clear;
            (ok.then(|| ev.clone()), ok, off_r, ev.into_probe())
        };
        out.arc_ok = arc_ok;
        // Записываем 3D-зонды (`bj`/`bj_off_route`, `roll`) для визуализации в Run Replay (ADR-0012).
        out.arc_probes.push(bj_probe);
        let roll_p0 = [inp.player[0], inp.player[1] + 0.55, inp.player[2]];
        let roll_len = roll_clear.clamp(1.0, 6.0);
        let roll_p1 = [roll_p0[0] + straight_dir[0] * roll_len, roll_p0[1] + slope * roll_len, roll_p0[2] + straight_dir[1] * roll_len];
        let roll_ok_probe = roll_clear >= inp.tp.roll_min;
        out.arc_probes.push(ArcProbe {
            kind: "roll".into(),
            points: vec![roll_p0, roll_p1],
            clear: roll_ok_probe,
            hit_pos: (!roll_ok_probe).then_some(roll_p1),
        });
        // H1.3: в лифте (`MovingPlatform`) подавляем BJ и прыжки, чтобы не застревать в потолке шахты.
        let on_elevator = inp.dynamic_obstacles.iter().any(|o| {
            o.kind == crate::geometry::DynamicObstacleKind::MovingPlatform
                && inp.player[0] >= o.lo[0] - 0.5 && inp.player[0] <= o.hi[0] + 0.5
                && inp.player[2] >= o.lo[2] - 0.5 && inp.player[2] <= o.hi[2] + 0.5
                && (inp.player[1] - o.hi[1]).abs() < 1.2
        });
        // H3.2: рядом с целью захвата/интерактивной точкой на одном этаже не прыгаем и не перекатываемся вокруг неё.
        // WANS: если 3D `Ballistic Arc Check` подтвердил чистую низкую дугу (`arc_ok && !ceil_above`),
        // плоский Bullet Jump разрешён даже через дверные перемычки (`!ceil_ok`).
        let flat_doorway_bj_ok = !ceil_above && arc_ok && inp.geom.is_some();
        let effective_ceil_ok = ceil_ok || flat_doorway_bj_ok;
        let near_target = !inp.extracting && !climb && stop_dist < 2.2 && stop_dy < 1.5;
        let straight_r = right_xz(straight_dir);
        let lat_speed = (inp.vel[0] * straight_r[0] + inp.vel[2] * straight_r[1]).abs();
        let bj_off_axis = cross_track_m > if bj_clear >= 10.0 { 2.2 } else { 1.6 };
        let bj_lat_drift = lat_speed > if bj_clear >= 10.0 { 4.8 } else { 3.5 };
        let bj_axis_ok = path_straight >= bj_min_eff && !bj_off_axis && !bj_lat_drift;
        let combo_min = 12.5f32.max(bj_min_eff + 3.5);
        let bj_straight = bj_clear >= bj_min_eff && bj_axis_ok
            && effective_ceil_ok && arc_ok && stop_dist >= bj_stop
            && !near_target && !door_in_bj_range && !on_elevator
            && !near_upcoming_takeoff && !cur_jump;
        let roll_straight = roll_clear >= inp.tp.roll_min && path_straight >= inp.tp.roll_min
            && cross_track_m <= 1.8 && stop_dist >= roll_stop && !down
            && (!inp.aiming || moving_forward) && (!near_target || stop_dist >= 4.0);
        let (low_step_ahead, vault_ahead) = low_step_and_vault(inp.geom, inp.player, raw_xz, goal_dy, climb, ceil_above);
        let bj_cd_ok = (self.last_bj_ms == 0 || inp.now_ms.saturating_sub(self.last_bj_ms) > bj_every) && !self.in_retry_step_back(inp.now_ms);
        out.bj_reject = bj_reject_reason(
            inp.parkour_on, inp.aiming, inp.grounded, aligned, blocked_ceiling, bj_cd_ok,
            climb, ceil_above, bj_clear, bj_min_eff, effective_ceil_ok, arc_ok, arc_off_route, stop_dist, bj_stop,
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
                // Решётка и дверь — проверки сценария, а не застревание: монитор прогресса на паузе.
                self.rec.hold(inp.now_ms);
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
            self.rec.hold(inp.now_ms);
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
            // Если дверь без доступной консоли не открылась за 1.4 с (глухая/сокровищница/нажимная плита),
            // баним её через `forward_blocked` (r=4.2м, 60с) и строим маршрут в обход через открытый проём.
            if out.door_wait_ms >= 1400 && inp.now_ms.saturating_sub(self.last_forward_replan_ms) >= 1200 {
                self.last_forward_replan_ms = inp.now_ms;
                self.door_wait_since_ms = None;
                let ban_pt = inp.dynamic_obstacles.iter()
                    .filter(|o| o.kind == crate::geometry::DynamicObstacleKind::DoorLeaf)
                    .map(|o| [0.5 * (o.lo[0] + o.hi[0]), inp.player[1], 0.5 * (o.lo[2] + o.hi[2])])
                    .min_by(|a, b| dxz(inp.player, *a).total_cmp(&dxz(inp.player, *b)))
                    .unwrap_or_else(|| {
                        let bdir = if rlen > 0.2 { [raw_xz[0] / rlen, raw_xz[1] / rlen] } else { inp.cam_forward };
                        [inp.player[0] + bdir[0] * 1.5, inp.player[1], inp.player[2] + bdir[1] * 1.5]
                    });
                out.forward_blocked = Some(ban_pt);
                out.action = "Дверь заперта (обход)";
                return out;
            }
            out.action = "Дверь (ожидание)";
            return out;
        }

        // Этап 5: единственная лестница восстановления (монитор прогресса обновлён в начале тика).
        let base_dir = if rlen > 0.2 { [raw_xz[0] / rlen, raw_xz[1] / rlen] } else { inp.cam_forward };
        let climb_to = (climb || end_dy > 1.0).then_some(end);
        if self.ladder(inp, &mut out, base_dir, climb_to, low_step_ahead || vault_ahead, ceil_above, !(inp.extracting && stop_dist < 5.5)) {
            return out;
        }

        // AimGlide (`RMB` в воздухе): только для боевой стрельбы в полёте или перелёта широкого провала (> 8 м).
        // Не держим AimGlide по MPC на обычных коридорах, чтобы быстрее касаться пола и запускать следующий BJ!
        let wide_gap_glide = (flat_gap_jump || (cur_jump && (end[1] - inp.route_pts[s][1]).abs() <= 1.2))
            && end_dxz > 8.0 && inp.vel[1] < 0.5;
        let flight_ms = match self.maneuver {
            ManeuverPhase::Airborne { launched_ms, .. } => inp.now_ms.saturating_sub(launched_ms),
            _ => 0,
        };
        let combat_glide = inp.combat_hint.want_aim_glide && flight_ms <= 650 && (speed > 6.5 || speed == 0.0);
        if !inp.grounded && (combat_glide || wide_gap_glide) {
            out.aim_glide = true;
        }

        // Фаза полёта (`Airborne`): выход из внешнего потока (водопад/струя/батут), `Air Redirect`, `WallHop` и цепочки.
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
                if !did_air_roll && aligned && roll_clear >= 4.2 && (!inp.aiming || moving_forward) && inp.now_ms.saturating_sub(self.last_roll_ms) > roll_every {
                    out.do_air_roll = true;
                    self.counters.air_redirects += 1;
                    self.last_roll_ms = inp.now_ms;
                    self.air_redirected = true;
                    self.last_air_redirect_ms = inp.now_ms;
                    out.action = "Air Redirect (Roll)";
                } else if self.can_double_jump && speed > 7.5 && inp.now_ms.saturating_sub(self.last_bj_ms) > 120 {
                    // Впереди стена/поворот на высокой скорости: гасим инерцию обратным двойным прыжком (тормоз).
                    out.do_brake_dj = true;
                    self.counters.air_redirects += 1;
                    self.can_double_jump = false;
                    self.air_redirected = true;
                    self.last_air_redirect_ms = inp.now_ms;
                    out.action = "Brake DJ";
                } else {
                    // Впереди стена, двойной прыжок уже потрачен: тормозим в воздухе [S].
                    out.keys[0] = false;
                    out.keys[2] = true;
                    out.keys[4] = false;
                    self.air_redirected = true;
                    self.last_air_redirect_ms = inp.now_ms;
                    out.action = "Air Brake";
                }
            } else if fresh_mpc.is_some_and(|p| matches!(p.first(), Some(crate::mpc::MpcAction::BrakeDoubleJump)))
                && self.can_double_jump && speed > 13.0 && out.goal_angle_deg.abs() > 60.0 && !inp.aiming
            {
                out.do_brake_dj = true;
                self.counters.double_jumps += 1;
                self.can_double_jump = false;
                self.double_at_ms = None;
                out.action = "MPC Brake DJ";
            } else if down && !m_climb && end[1] < inp.player[1] - 4.5 && end_dxz < 4.5
                && inp.vel[1] < -2.0 && !wall_ahead_air && !inp.aiming
                && inp.now_ms.saturating_sub(self.last_bj_ms) > 250
                && inp.now_ms.saturating_sub(self.last_melee_ms) > 1200
            {
                // Быстрый спуск вниз слэмом ближнего боя только на крутом вертикальном дропе (> 4.5 м) и не чаще раза за прыжок.
                out.do_slam = true;
                self.last_melee_ms = inp.now_ms;
                out.look_pt = [end[0], end[1] - 1.5, end[2]];
                out.action = "Melee Slam";
            } else if want_double_jump && self.can_double_jump && !inp.aiming
                && if let Some(fl) = self.active_flight {
                    if let Some(rt_ms) = fl.redirect_after_ms {
                        dt_flight >= rt_ms && (inp.vel[1] <= 3.5 || inp.player[1] < fl.landing[1] + 0.5)
                    } else {
                        dt_flight >= double_after.max(200)
                            && (inp.vel[1] <= 1.2 || (inp.player[1] < fl.landing[1] + 0.8 && inp.vel[1] <= 2.5) || dt_flight >= double_after + 140)
                    }
                } else {
                    dt_flight >= double_after
                        && m_climb && (inp.vel[1] <= (if climb_dy > 2.2 { 3.0 } else { 1.5 }) || dt_flight >= double_after + 140) && end[1] - inp.player[1] > 0.6
                }
            {
                out.do_double_jump = true;
                self.counters.double_jumps += 1;
                self.can_double_jump = false;
                self.double_at_ms = None;
                if let Some(ref mut fl) = self.active_flight {
                    fl.dj_at_ms = Some(inp.now_ms);
                }
                self.maneuver = ManeuverPhase::Airborne {
                    launched_ms,
                    climb: m_climb,
                    want_air_roll,
                    want_double_jump: false,
                    did_air_roll,
                };
                out.action = "Double Jump";
            } else if {
                let ballistic_ar_ready = self.active_flight.is_some_and(|fl| {
                    want_air_roll && !want_double_jump && if let Some(dj_t) = fl.dj_at_ms {
                        let since_dj = inp.now_ms.saturating_sub(dj_t);
                        since_dj >= 120 && (inp.vel[1] <= 2.2 || since_dj >= 260)
                    } else {
                        let min_t = fl.redirect_after_ms.unwrap_or(air_roll_after.max(200));
                        dt_flight >= min_t && (fl.redirect_after_ms.is_some() || inp.vel[1] <= 2.2)
                    }
                });
                let normal_ar_ready = self.active_flight.is_none()
                    && (want_air_roll
                        || (m_climb && !want_double_jump && !self.can_double_jump && aligned && inp.player[1] >= end[1] - 0.45 && dt_flight >= 220)
                        || (!m_climb && aligned_combo && out.goal_angle_deg.abs() < 26.0 && roll_clear >= 7.5 && bj_clear >= 7.5
                            && stop_dist >= roll_stop + 2.0 && dt_flight >= air_roll_after + 25
                            && landing_runway_clear_at_speed(inp.nav, inp.geom, inp.player, straight_dir, slope, bj_clear, path_straight, true, speed))
                        || (!m_climb && aligned && out.goal_angle_deg.abs() < 26.0 && speed < 5.5 && roll_clear >= 3.2 && stop_dist >= roll_stop && dt_flight >= 140)
                        || (!m_climb && aligned && out.goal_angle_deg.abs() < 26.0 && speed < 3.2 && roll_clear >= 4.0 && stop_dist >= roll_stop && dt_flight >= 40)
                        || fresh_mpc.is_some_and(|p| matches!(p.first(), Some(crate::mpc::MpcAction::AirRoll | crate::mpc::MpcAction::GlideRoll)) && out.goal_angle_deg.abs() < 26.0))
                    && (dt_flight >= air_roll_after || (speed < 3.2 && dt_flight >= 40 && aligned && roll_clear >= 4.0));
                (ballistic_ar_ready || normal_ar_ready) && !did_air_roll && !inp.aiming
            } {
                let roll_need = inp.tp.bj_roll.min(3.5).max(3.0);
                // Горизонтальная проверка 3D-капсулы Air Roll (4.5 м вперёд на уровне тела — без влёта в стену).
                let air_arc_clear = {
                    let cap = crate::geometry::Capsule::AIRBORNE;
                    let p0 = [inp.player[0], inp.player[1] + 0.55, inp.player[2]];
                    let p1 = [p0[0] + inp.cam_forward[0] * 4.5, p0[1], p0[2] + inp.cam_forward[1] * 4.5];
                    !capsule_hits_dynamic_ex(p0, p1, cap, inp.dynamic_obstacles, true)
                        && inp.geom.is_none_or(|g| !g.capsule_blocked(p0, p1, cap))
                };
                if self.active_flight.is_none() && dt_flight > 360 {
                    // Окно прошло, коридор не открылся — спокойно долетаем без мусорного нажатия.
                    self.maneuver = ManeuverPhase::Airborne {
                        launched_ms,
                        climb: m_climb,
                        want_air_roll: false,
                        want_double_jump,
                        did_air_roll: false,
                    };
                    out.action = "Полёт";
                } else if (self.active_flight.is_some() || m_climb || roll_clear >= roll_need) && air_arc_clear && (self.active_flight.is_some() || stop_dist >= roll_stop) && !wall_ahead_air {
                    // На плоских коридорах: ПКМ-отмена анимации + Ctrl+Shift перекат (выше скорость и ниже дуга).
                    if m_climb || self.active_flight.is_some() {
                        out.do_air_roll = true;
                        out.action = "Air Roll";
                    } else {
                        out.do_glide_roll = true;
                        out.action = "Glide Roll";
                    }
                    self.counters.air_rolls += 1;
                    self.last_roll_ms = inp.now_ms;
                    self.maneuver = ManeuverPhase::Airborne {
                        launched_ms,
                        climb: m_climb,
                        want_air_roll: false,
                        want_double_jump,
                        did_air_roll: true,
                    };
                } else {
                    out.action = "Полёт";
                }
            } else if !inp.grounded && inp.parkour_on && !inp.aiming && !ceil_above
                && inp.now_ms.saturating_sub(self.last_jump_ms) > 320
                && inp.now_ms.saturating_sub(self.last_wall_hop_ms) > 320
                && (climb || end_dy > 1.0)
                && inp.geom.is_some_and(|g| {
                    let o = [inp.player[0], inp.player[1] + 1.05, inp.player[2]];
                    let wall_near = [cam_r, [-cam_r[0], -cam_r[1]]].iter().any(|&d| {
                        g.raycast(o, [o[0] + d[0] * 0.85, o[1], o[2] + d[1] * 0.85]).is_some()
                    });
                    if !wall_near {
                        return false;
                    }
                    let hop_end = [
                        inp.player[0] + inp.cam_forward[0] * 1.1,
                        inp.player[1] + 1.35,
                        inp.player[2] + inp.cam_forward[1] * 1.1,
                    ];
                    let cap_clear = !g.capsule_blocked(
                        [inp.player[0], inp.player[1] + 0.35, inp.player[2]],
                        hop_end,
                        crate::geometry::Capsule::AIRBORNE,
                    );
                    let cf_clear = inp.clearance.is_none_or(|wc| {
                        wc.clearance([hop_end[0], hop_end[1] + 0.3, hop_end[2]]).unwrap_or(1.0) >= 0.45
                    });
                    cap_clear && cf_clear
                })
            {
                out.do_wall_hop = true;
                self.last_wall_hop_ms = inp.now_ms;
                self.last_jump_ms = inp.now_ms;
                self.can_double_jump = true;
                out.action = "Wall Hop";
            } else {
                // Pre-landing Slide-Cancel: только на чистой прямой (`roll_clear >= 5.5`), чтобы не влетать подкатом в поворот.
                if inp.parkour_on && !inp.aiming && !m_climb && !down && !wall_ahead_air && did_air_roll
                    && roll_clear >= 5.5 && path_straight >= 5.5
                    && inp.vel[1] < -2.2 && speed >= 10.0 && out.goal_angle_deg.abs() < 22.0
                {
                    let floor_d = inp.nav
                        .and_then(|n| n.ground(inp.player[0], inp.player[2], inp.player[1]))
                        .map(|gy| (inp.player[1] - gy).max(0.0))
                        .or_else(|| {
                            inp.geom.and_then(|g| {
                                g.raycast([inp.player[0], inp.player[1] + 0.15, inp.player[2]], [inp.player[0], inp.player[1] - 1.4, inp.player[2]])
                                    .map(|u| (u * 1.55 - 0.15).max(0.0))
                            })
                        });
                    if floor_d.is_some_and(|d| d < 1.15) {
                        out.crouch_slide = true;
                    }
                }
                out.action = if out.aim_glide { "Aim Glide" } else { "Полёт" };
            }
            let air_speed = speed.max(self.physics.sprint_speed);
            let air_roll_chosen = out.do_air_roll || out.do_glide_roll;
            let dj_chosen = out.do_double_jump;
            let brake_chosen = out.do_brake_dj;
            let slam_chosen = out.do_slam;
            let hop_chosen = out.do_wall_hop;
            let flight_chosen = !(air_roll_chosen || dj_chosen || brake_chosen || slam_chosen || hop_chosen);
            out.candidates.push(ManeuverCandidate {
                name: if out.aim_glide { "Aim Glide".into() } else { "Flight".into() },
                feasible: true,
                reject_reason: String::new(),
                progress_rate: air_speed,
                chosen: flight_chosen,
            });
            out.candidates.push(ManeuverCandidate {
                name: if out.do_glide_roll { "Glide Roll".into() } else { "Air Roll".into() },
                feasible: air_roll_chosen || (!did_air_roll && !inp.aiming && roll_clear >= 3.0),
                reject_reason: if air_roll_chosen {
                    String::new()
                } else if did_air_roll {
                    "already_rolled".into()
                } else if inp.aiming {
                    "aiming".into()
                } else if dt_flight < air_roll_after {
                    "wait_window".into()
                } else if wall_ahead_air {
                    "wall_ahead".into()
                } else {
                    "roll_clear".into()
                },
                progress_rate: (roll_clear.min(12.0) / 0.36).max(air_speed),
                chosen: air_roll_chosen,
            });
            out.candidates.push(ManeuverCandidate {
                name: "Double Jump".into(),
                feasible: dj_chosen || (self.can_double_jump && m_climb && !inp.aiming),
                reject_reason: if dj_chosen {
                    String::new()
                } else if !self.can_double_jump {
                    "used".into()
                } else if !m_climb {
                    "not_climb".into()
                } else if inp.aiming {
                    "aiming".into()
                } else {
                    "wait_apex".into()
                },
                progress_rate: air_speed * 0.9,
                chosen: dj_chosen,
            });
            if brake_chosen || wall_ahead_air {
                out.candidates.push(ManeuverCandidate {
                    name: "Air Redirect / Brake".into(),
                    feasible: brake_chosen || self.can_double_jump,
                    reject_reason: if brake_chosen { String::new() } else { "no_dj".into() },
                    progress_rate: 0.0,
                    chosen: brake_chosen,
                });
            }
            if hop_chosen {
                out.candidates.push(ManeuverCandidate {
                    name: "Wall Hop".into(),
                    feasible: true,
                    reject_reason: String::new(),
                    progress_rate: air_speed,
                    chosen: true,
                });
            }
            if slam_chosen {
                out.candidates.push(ManeuverCandidate {
                    name: "Melee Slam".into(),
                    feasible: true,
                    reject_reason: String::new(),
                    progress_rate: air_speed,
                    chosen: true,
                });
            }
            return out;
        }

        // Фазы `Launching` и `Recovery`: соблюдаем `Maneuver Commitment`, не дёргаем новые кнопки.
        if !matches!(self.maneuver, ManeuverPhase::Grounded) {
            out.action = if matches!(self.maneuver, ManeuverPhase::Launching { .. }) { "Старт BJ" } else { "Восстановление" };
            return out;
        }

        // Двухступенчатый `Maneuver Planner` на земле:
        // срочные подъёмы/ямы и перекат стартуют на 1-м тике опоры; горизонтальный `BJ` после прыжка ждёт 2 тика (40 мс).
        let grounded_ready = self.grounded_ticks >= 1;
        let bj_grounded_ok = self.grounded_ticks >= 2 || self.last_bj_ms == 0;
        let active_has_plan = active_link.is_some_and(|(_, _, p)| p.is_some());
        let urgent_bj = if active_has_plan {
            rolling_launch.is_some() || dyn_vault_top.is_some()
        } else {
            (climb && !ceil_above && retry_walk_back_target.is_none())
                || (flat_gap_jump && !ceil_above && retry_walk_back_target.is_none())
                || dyn_vault_top.is_some()
        };

        // Запрет «воровства слота»: используем чистоту коридора по `straight_dir` (`bj_clear_corridor`),
        // чтобы на выходе из поворота (камера ещё смотрит в стену) `Ground Roll` не воровал слот у `BJ`.
        let bj_waiting_align = steer && !aligned && !blocked_ceiling && bj_cd_ok
            && bj_clear_corridor >= bj_min_eff && bj_axis_ok
            && ceil_ok && stop_dist >= bj_stop && !climb && !down;

        #[derive(Clone, Copy, PartialEq, Eq)]
        enum PlannedMove {
            Sprint,
            GroundRoll,
            BulletJump { air_roll: bool, double_jump: bool, action: &'static str },
            Jump,
        }

        // CrouchSlide (`Ctrl` hold): низкий потолок/притолока (1.05..1.65 м) при свободных коленях (+0.45 м) и поясе (+0.85 м)
        // (отсекает лестницы и пандусы, идущие вверх перед игроком).
        let low_lintel_ahead = inp.grounded && moving_forward && !climb && !standoff_active && inp.geom.is_some_and(|g| {
            let d = rlen.min(2.2);
            let head_blocked = g.blocked(
                [inp.player[0], inp.player[1] + 1.05, inp.player[2]],
                [inp.player[0], inp.player[1] + 1.55, inp.player[2]],
            ) || (d >= 0.4 && g.blocked(
                [inp.player[0], inp.player[1] + 1.38, inp.player[2]],
                [inp.player[0] + raw_xz[0] / rlen * d, inp.player[1] + 1.38, inp.player[2] + raw_xz[1] / rlen * d],
            ));
            let lower_clear = d < 0.4 || (
                !g.blocked(
                    [inp.player[0], inp.player[1] + 0.45, inp.player[2]],
                    [inp.player[0] + raw_xz[0] / rlen * d, inp.player[1] + 0.45, inp.player[2] + raw_xz[1] / rlen * d],
                ) && !g.blocked(
                    [inp.player[0], inp.player[1] + 0.85, inp.player[2]],
                    [inp.player[0] + raw_xz[0] / rlen * d, inp.player[1] + 0.85, inp.player[2] + raw_xz[1] / rlen * d],
                )
            );
            head_blocked && lower_clear
        });

        let mut chosen = PlannedMove::Sprint;
        let mut mpc_wants_slide = false;
        let knee_blocked_slow = low_step_ahead && !climb && !vault_ahead && dyn_vault_top.is_none()
            && speed < 2.2 && !ceil_above && !blocked_ceiling;
        if grounded_ready && !standoff_active && !low_lintel_ahead && steer && aligned && !blocked_ceiling && bj_cd_ok && urgent_bj
            && arc_ok && !door_in_bj_range && !on_elevator
        {
            if let Some((_, _, plan)) = rolling_launch {
                chosen = PlannedMove::BulletJump {
                    air_roll: plan.maneuver.has_air_roll(),
                    double_jump: plan.maneuver.has_double_jump(),
                    action: match plan.maneuver {
                        ParkourManeuver::BulletJumpDoubleJumpAirRoll => "Parkour BJ->DJ->Roll",
                        ParkourManeuver::BulletJumpDoubleJump => "Parkour BJ->DJ",
                        ParkourManeuver::BulletJumpAirRoll => "Parkour BJ->Roll",
                        _ => "Parkour BJ",
                    },
                };
            } else {
                let climbing_up = climb || vault_ahead || dyn_vault_top.is_some();
                chosen = PlannedMove::BulletJump {
                    // При вертикальном подъёме (`climbing_up`) НЕ делаем ранний Air Roll: он гасит vy до Double Jump
                    // и вбивает в козырёк балкона (`01_stuck_1e709a3e`). Доводящий Air Roll сработает уже НАД краем.
                    air_roll: !climbing_up && flat_gap_jump,
                    double_jump: climbing_up && climb_dy > 1.1,
                    action: if dyn_vault_top.is_some() {
                        "Барьер BJ"
                    } else if climbing_up {
                        "Балкон BJ"
                    } else {
                        "Bullet Jump"
                    },
                };
            }
        } else if grounded_ready && !standoff_active && !near_target && !on_elevator && knee_blocked_slow
            && inp.now_ms.saturating_sub(self.last_jump_ms) > 420
        {
            chosen = PlannedMove::Jump;
        } else if grounded_ready && !standoff_active && !low_lintel_ahead && inp.parkour_on && self.rec.step == 0 && !climb {
            let roll_cd_ok = (self.last_roll_ms == 0 || inp.now_ms.saturating_sub(self.last_roll_ms) > roll_every)
                && (self.last_bj_ms == 0 || inp.now_ms.saturating_sub(self.last_bj_ms) > 140);

            let mut mpc_decided = false;
            if let Some(plan) = fresh_mpc {
                use crate::mpc::MpcAction;
                self.last_mpc_first = plan.first();
                match plan.first() {
                    Some(MpcAction::BulletJump { pitch_rad })
                        if bj_grounded_ok && !hazard_ahead && steer && aligned && !blocked_ceiling && bj_cd_ok && bj_straight =>
                    {
                        let want_ar = aligned_combo
                            && path_straight >= combo_min
                            && bj_clear >= combo_min
                            && plan.has_step(|a| matches!(a, MpcAction::AirRoll | MpcAction::GlideRoll))
                            && landing_runway_clear_at_speed(inp.nav, inp.geom, inp.player, straight_dir, slope, bj_clear, path_straight, true, speed)
                            && stop_dist >= bj_stop + 2.0;
                        let want_dj = plan.has_step(|a| matches!(a, MpcAction::DoubleJump));
                        if landing_runway_clear_at_speed(inp.nav, inp.geom, inp.player, straight_dir, slope, bj_clear, path_straight, false, speed) {
                            let d_xz = (out.look_pt[0] - inp.player[0]).hypot(out.look_pt[2] - inp.player[2]).max(2.0);
                            let min_p = if ceil_ok && !ceil_above && bj_clear >= 8.5 { -0.04 } else { -0.20 };
                            out.look_pt[1] = inp.player[1] + HEAD + d_xz * pitch_rad.clamp(min_p, 0.75).tan();
                            chosen = PlannedMove::BulletJump {
                                air_roll: want_ar,
                                double_jump: want_dj,
                                action: if plan.combat_glide_s > 0.1 {
                                    "MPC BJ->Glide"
                                } else if want_ar {
                                    "MPC BJ->AirRoll"
                                } else {
                                    "MPC BulletJump"
                                },
                            };
                            mpc_decided = true;
                        } else if roll_straight && roll_cd_ok && speed < 12.0 {
                            chosen = PlannedMove::GroundRoll;
                            mpc_decided = true;
                        }
                    }
                    Some(MpcAction::GroundRoll)
                        if roll_straight && (aligned || inp.aiming) && !bj_waiting_align && roll_cd_ok
                            && !(bj_grounded_ok && !hazard_ahead && steer && aligned && !blocked_ceiling && bj_cd_ok && bj_straight) =>
                    {
                        chosen = PlannedMove::GroundRoll;
                        mpc_decided = true;
                    }
                    Some(MpcAction::Slide) => {
                        mpc_wants_slide = true;
                    }
                    _ => {}
                }
            }
            if !mpc_decided {
                // Синхронный 2-ступенчатый Maneuver Planner: сравниваем с устойчивой скоростью бега (`sprint_speed`),
                // а не с мгновенным инерционным `speed` после приземления — чтобы цепочка BJ->AirRoll->BJ не тормозилась об пол.
                let mut best_score = self.physics.sprint_speed.clamp(7.5, 11.5);
                if roll_straight && (aligned || inp.aiming || roll_clear >= 4.5) && !bj_waiting_align && roll_cd_ok
                    && (!effective_ceil_ok || bj_clear < bj_min_eff || !aligned || inp.aiming || hazard_ahead)
                    && (speed < 17.5 || hazard_ahead || inp.aiming)
                {
                    let d_roll = roll_clear.min(6.0);
                    let score_roll = if (roll_clear >= 4.5 && speed < 17.5) || hazard_ahead {
                        (d_roll / 0.38).max(12.5)
                    } else {
                        d_roll / 0.48
                    };
                    if score_roll > best_score {
                        best_score = score_roll;
                        chosen = PlannedMove::GroundRoll;
                    }
                }
                if bj_grounded_ok && !hazard_ahead && steer && aligned && !blocked_ceiling && bj_cd_ok && bj_straight {
                    let bj_land_ok = landing_runway_clear_at_speed(inp.nav, inp.geom, inp.player, straight_dir, slope, bj_clear, path_straight, false, speed);
                    let combo_land_ok = landing_runway_clear_at_speed(inp.nav, inp.geom, inp.player, straight_dir, slope, bj_clear, path_straight, true, speed);
                    if bj_land_ok {
                        let d_bj = bj_clear.min(10.5);
                        let score_bj = d_bj / 0.52;
                        if score_bj > best_score {
                            best_score = score_bj;
                            chosen = PlannedMove::BulletJump {
                                air_roll: false,
                                double_jump: false,
                                action: "Bullet Jump",
                            };
                        }
                        if aligned_combo && combo_land_ok && path_straight >= combo_min && bj_clear >= combo_min && roll_clear >= combo_min && stop_dist >= bj_stop + 2.0 {
                            let d_combo = bj_clear.min(15.5);
                            let score_combo = d_combo / 0.38;
                            if score_combo > best_score {
                                chosen = PlannedMove::BulletJump {
                                    air_roll: true,
                                    double_jump: false,
                                    action: "BJ -> AirRoll",
                                };
                            }
                        }
                    } else if roll_straight && roll_cd_ok && speed < 12.5 {
                        chosen = PlannedMove::GroundRoll;
                    }
                }
            }
        }

        if matches!(chosen, PlannedMove::Sprint)
            && grounded_ready
            && !standoff_active
            && !near_target
            && !on_elevator
            && ((climb && !steer)
                || (dyn_vault_top.is_some() && !ceil_above)
                || (low_step_ahead && speed < 2.2)
                || (down && (close_block || chest_wall) && speed < 3.5 && !ceil_above))
            && !blocked_ceiling
            && inp.now_ms.saturating_sub(self.last_jump_ms) > 420
        {
            chosen = PlannedMove::Jump;
        }

        match chosen {
            PlannedMove::BulletJump { air_roll, double_jump, action } => {
                // ADR-0012: корректируем `look_pt` (yaw × pitch из веера) ТОЛЬКО при фактическом запуске BJ,
                // не искажая камеру во время обычного Sprint.
                if !climb && dyn_vault_top.is_none() {
                    if let Some(ref best) = selected_arc {
                        if best.yaw_offset_deg != 0.0 || (best.pitch_rad - base_pitch).abs() > 0.05 {
                            let d_xz = (out.look_pt[0] - inp.player[0]).hypot(out.look_pt[2] - inp.player[2]).max(4.0);
                            out.look_pt = [
                                inp.player[0] + best.dir_xz[0] * d_xz,
                                inp.player[1] + HEAD + d_xz * best.pitch_rad.tan(),
                                inp.player[2] + best.dir_xz[1] * d_xz,
                            ];
                            let ldx = out.look_pt[0] - inp.player[0];
                            let ldy = out.look_pt[1] - (inp.player[1] + HEAD);
                            let ldz = out.look_pt[2] - inp.player[2];
                            let lnorm = (ldx * ldx + ldy * ldy + ldz * ldz).sqrt().max(1e-4);
                            out.look_dir = [ldx / lnorm, ldy / lnorm, ldz / lnorm];
                        }
                    }
                }
                out.do_bj = true;
                self.counters.bullet_jumps += 1;
                self.last_bj_ms = inp.now_ms;
                self.air_redirected = false;
                if let Some((takeoff, landing, plan)) = rolling_launch {
                    let key = (quant_key(takeoff), quant_key(landing));
                    if self.active_link_key != Some(key) {
                        self.active_link_key = Some(key);
                        self.active_link_attempts = 0;
                        self.retry_pitch_boost = 0.0;
                    }
                    self.active_link_bj_ms = Some(inp.now_ms);
                    self.active_flight = Some(BallisticFlight {
                        landing,
                        launch_yaw: plan.launch_yaw,
                        redirect_after_ms: plan.redirect_t.map(|t| (t * 1000.0).round().max(0.0) as u64),
                        dj_at_ms: None,
                    });
                } else {
                    self.active_flight = None;
                    if cur_jump && end[1] > inp.player[1] + 0.8 {
                        self.active_link_bj_ms = Some(inp.now_ms);
                    }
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
                self.maneuver = ManeuverPhase::Recovery { until_ms: inp.now_ms + 35 };
                out.action = "Перекат";
            }
            PlannedMove::Jump => {
                out.do_jump = true;
                self.counters.jumps += 1;
                self.last_jump_ms = inp.now_ms;
                out.action = "Прыжок";
            }
            PlannedMove::Sprint => {
                if standoff_active {
                    out.action = "Дистанция (AoE)";
                } else if low_lintel_ahead {
                    out.crouch_slide = true;
                    out.action = "Подкат";
                } else {
                    // H11.13 + H11.16: синхронизированный с приземлением Slide-Landing (первые 8 тиков после касания
                    // при speed >= 8.0 м/с сохраняют импульс BJ->AirRoll без торможения об пол) + ритмичный Speed-Slide.
                    let can_slide = inp.parkour_on
                        && inp.grounded
                        && moving_forward
                        && sprint
                        && !close_block
                        && !near_target
                        && !climb
                        && !down
                        && !inp.aiming
                        && self.rec.step == 0;
                    let landing_momentum_slide = can_slide
                        && roll_clear >= 5.5
                        && path_straight >= 5.5
                        && self.grounded_ticks <= 6
                        && speed >= 7.5
                        && out.goal_angle_deg.abs() < 22.0;
                    let speed_slide = landing_momentum_slide
                        || (can_slide && roll_clear >= 4.5 && path_straight >= 4.5 && mpc_wants_slide && speed < 13.0 && out.goal_angle_deg.abs() < 24.0)
                        || (can_slide && roll_clear >= 4.5 && path_straight >= 4.5 && out.goal_angle_deg.abs() < 24.0 && speed >= 4.0 && speed < 13.5 && (inp.now_ms % 360) < 150);
                    if speed_slide {
                        out.crouch_slide = true;
                    }
                    if bj_waiting_align {
                        out.action = "Sprint (align BJ)";
                    } else if inp.parkour_on && path_straight < inp.tp.roll_min && !climb && !down {
                        out.action = "Sprint (turn)";
                    } else if speed_slide {
                        out.action = "Подкат (уск.)";
                    }
                }
            }
        }

        // Телеметрия кандидатов `Maneuver Planner` для Decision Inspector (Ticket #32).
        let sprint_rate = self.physics.sprint_speed.clamp(7.5, 11.5);
        let roll_cd_eval = (self.last_roll_ms == 0 || inp.now_ms.saturating_sub(self.last_roll_ms) > roll_every)
            && (self.last_bj_ms == 0 || inp.now_ms.saturating_sub(self.last_bj_ms) > 140);
        let roll_chosen = matches!(chosen, PlannedMove::GroundRoll);
        let bj_plain_chosen = matches!(chosen, PlannedMove::BulletJump { air_roll: false, double_jump: false, .. });
        let bj_combo_chosen = matches!(chosen, PlannedMove::BulletJump { air_roll: true, .. });
        let bj_climb_chosen = matches!(chosen, PlannedMove::BulletJump { double_jump: true, .. });
        let jump_chosen = matches!(chosen, PlannedMove::Jump);
        let sprint_chosen = matches!(chosen, PlannedMove::Sprint);

        out.candidates.push(ManeuverCandidate {
            name: if out.crouch_slide { "Sprint + Slide".into() } else { "Sprint".into() },
            feasible: true,
            reject_reason: String::new(),
            progress_rate: sprint_rate,
            chosen: sprint_chosen,
        });

        let roll_reason = if roll_chosen {
            ""
        } else if !inp.parkour_on {
            "parkour_off"
        } else if standoff_active {
            "standoff"
        } else if low_lintel_ahead {
            "low_lintel"
        } else if climb {
            "climb"
        } else if bj_waiting_align {
            "wait_align_bj"
        } else if !roll_cd_eval {
            "roll_cd"
        } else if !roll_straight {
            if roll_clear < inp.tp.roll_min || path_straight < inp.tp.roll_min {
                "roll_clear"
            } else if cross_track_m > 1.8 {
                "off_axis"
            } else if stop_dist < roll_stop {
                "stop_near"
            } else {
                "roll_blocked"
            }
        } else if speed >= 17.5 && !hazard_ahead && !inp.aiming {
            "speed_high"
        } else {
            ""
        };
        let roll_feasible = roll_chosen || roll_reason.is_empty();
        let d_roll = roll_clear.min(6.0);
        let roll_rate = if (roll_clear >= 4.5 && speed < 17.5) || hazard_ahead {
            (d_roll / 0.38).max(12.5)
        } else {
            d_roll / 0.48
        };
        out.candidates.push(ManeuverCandidate {
            name: "Ground Roll".into(),
            feasible: roll_feasible,
            reject_reason: roll_reason.into(),
            progress_rate: if roll_feasible { roll_rate } else { 0.0 },
            chosen: roll_chosen,
        });

        let bj_reason = if bj_plain_chosen || bj_combo_chosen {
            ""
        } else if standoff_active {
            "standoff"
        } else if low_lintel_ahead {
            "low_lintel"
        } else if hazard_ahead {
            "hazard"
        } else if door_in_bj_range {
            "door_ahead"
        } else if on_elevator {
            "elevator"
        } else if bj_off_axis {
            "off_axis"
        } else if bj_lat_drift {
            "lat_drift"
        } else if !out.bj_reject.is_empty() {
            out.bj_reject
        } else if !bj_straight {
            "bj_clear"
        } else {
            ""
        };
        let bj_feasible = bj_plain_chosen || bj_combo_chosen || bj_reason.is_empty();
        out.candidates.push(ManeuverCandidate {
            name: "Bullet Jump".into(),
            feasible: bj_feasible,
            reject_reason: bj_reason.into(),
            progress_rate: if bj_feasible { bj_clear.min(10.5) / 0.52 } else { 0.0 },
            chosen: bj_plain_chosen,
        });

        let combo_reason = if bj_combo_chosen {
            ""
        } else if !bj_reason.is_empty() {
            bj_reason
        } else if !aligned_combo {
            "align_combo"
        } else if path_straight < combo_min || bj_clear < combo_min || roll_clear < combo_min {
            "combo_clear"
        } else if stop_dist < bj_stop + 2.0 {
            "stop_near"
        } else {
            ""
        };
        let combo_feasible = bj_combo_chosen || combo_reason.is_empty();
        out.candidates.push(ManeuverCandidate {
            name: "BJ + Air Roll".into(),
            feasible: combo_feasible,
            reject_reason: combo_reason.into(),
            progress_rate: if combo_feasible { bj_clear.min(15.5) / 0.38 } else { 0.0 },
            chosen: bj_combo_chosen,
        });

        let climb_reason = if bj_climb_chosen {
            ""
        } else if !urgent_bj {
            "no_climb"
        } else if !steer {
            "parkour_off"
        } else if !aligned {
            "align"
        } else if blocked_ceiling {
            "ceiling"
        } else if !arc_ok {
            "arc_blocked"
        } else if !bj_cd_ok {
            "bj_cd"
        } else if on_elevator {
            "elevator"
        } else if door_in_bj_range {
            "door_ahead"
        } else {
            ""
        };
        let climb_feasible = bj_climb_chosen || climb_reason.is_empty();
        out.candidates.push(ManeuverCandidate {
            name: "Climb BJ + DJ".into(),
            feasible: climb_feasible,
            reject_reason: climb_reason.into(),
            progress_rate: if climb_feasible { (climb_dy + 6.0) / 0.55 } else { 0.0 },
            chosen: bj_climb_chosen,
        });

        let jump_reason = if jump_chosen {
            ""
        } else if on_elevator {
            "elevator"
        } else if blocked_ceiling {
            "ceiling"
        } else if standoff_active || near_target {
            "near_target"
        } else if inp.now_ms.saturating_sub(self.last_jump_ms) <= 420 {
            "jump_cd"
        } else if !knee_blocked_slow && !(climb && !steer) && !(down && (close_block || chest_wall) && speed < 3.5 && !ceil_above) {
            "no_step"
        } else {
            ""
        };
        let jump_feasible = jump_chosen || jump_reason.is_empty();
        out.candidates.push(ManeuverCandidate {
            name: "Jump".into(),
            feasible: jump_feasible,
            reject_reason: jump_reason.into(),
            progress_rate: if jump_feasible { sprint_rate * 0.9 } else { 0.0 },
            chosen: jump_chosen,
        });

        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pit_escape_bj_schedules_double_jump_in_launching_phase() {
        let mut eng = WalkEngine::new();
        let tp = TuneParams::default();
        eng.trigger_pit_escape_bj(1_000, tp);
        assert!(eng.double_at_ms.is_some());
        assert_eq!(eng.counters.bullet_jumps, 1);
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
            cam_forward: [0.0, 1.0], grounded: false, nav: None, geom: None, clearance: None,
            dynamic_obstacles: &[], interactive_barriers: &[], route_pts: &pts, route_jumps: &jumps, stop: [0.0, 0.0, 30.0],
            extracting: false, parkour_on: true, sprint_on: true, aiming: false,
            hold_progress: false, aligned_override: None, vitals: None, combat_hint: CombatMovementHint::default(), tp,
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
                nav: None, geom: None, clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
                route_pts: pts, route_jumps: jumps, stop, extracting: false,
                parkour_on: true, sprint_on: true, aiming, hold_progress: false,
                aligned_override: aligned, vitals: None, combat_hint: CombatMovementHint::default(), tp,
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
        assert!(o_air_ok.do_glide_roll, "flat corridor fires Glide Roll (RMB cancel + Ctrl+Shift) inside flight window");

        let med_pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 9.0], [18.0, 0.0, 9.0]];
        let mut eng_med = WalkEngine::new();
        let o_med = eng_med.tick(&make_inp(100, &med_pts, &[false, false], [18.0, 0.0, 9.0], true, [0.0, 0.0, 6.0], Some(true), false, tp));
        assert!(o_med.do_bj && o_med.action == "Bullet Jump", "9.0m before turn picks clean BJ without AirRoll, got {}", o_med.action);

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
            grounded: true, nav: None, geom: Some(&side_wall), clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &long_pts, route_jumps: &[false], stop: [0.0, 0.0, 20.0], extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override: Some(false), vitals: None, combat_hint: CombatMovementHint::default(), tp,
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
            grounded: false, nav: None, geom: Some(&floor), clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &long_pts, route_jumps: &[false], stop: [0.0, 0.0, 20.0], extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override: Some(true), vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        let o_pre = eng_drop.tick(&TickInput {
            now_ms: 400, player: [0.0, 1.2, 1.0], vel: [0.0, -6.0, 4.0], cam_forward: [0.0, 1.0],
            grounded: false, nav: None, geom: Some(&floor), clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &long_pts, route_jumps: &[false], stop: [0.0, 0.0, 20.0], extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override: Some(true), vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(o_pre.do_landing_slide, "pre-touchdown drop >4.5m triggers Landing Slide");
        let o_touch = eng_drop.tick(&TickInput {
            now_ms: 440, player: [0.0, 0.0, 1.2], vel: [0.0, 0.0, 4.0], cam_forward: [0.0, 1.0],
            grounded: true, nav: None, geom: Some(&floor), clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &long_pts, route_jumps: &[false], stop: [0.0, 0.0, 20.0], extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override: Some(true), vitals: None, combat_hint: CombatMovementHint::default(), tp,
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
    fn camera_arbiter_has_no_ringing_under_real_game_transport_delay() {
        // Simulates 250 Hz controller with 32 ms (8-tick) SendInput -> game matrix transport lag on a 120° turn.
        let mut cam = CameraArbiter::new();
        let target = 2.1f32;
        let dt = 0.004f32;
        let mut true_yaw = 0.0f32;
        let mut delay_buf = std::collections::VecDeque::from([0.0f32; 8]);
        let mut max_overshoot = 0.0f32;
        for step in 0..250u64 {
            let observed_yaw = delay_buf.pop_front().unwrap();
            let out = cam.step(target - observed_yaw, 0.0, dt, 100 + step * 4, 1080.0, false);
            true_yaw += out.dyaw_rad;
            delay_buf.push_back(true_yaw);
            if true_yaw > target {
                max_overshoot = max_overshoot.max(true_yaw - target);
            }
        }
        assert!(max_overshoot < 0.14, "120° turn under 32ms transport lag must not ring, got overshoot={max_overshoot:.3} rad");
        assert!((target - true_yaw).abs() < 0.05, "must settle within 1s, remaining err={}", (target - true_yaw).abs());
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
        let mut edge_map = std::collections::BTreeMap::<(u16, u16), Vec<u16>>::new();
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
            clearance: None,
            dynamic_obstacles: &[],
            interactive_barriers: &[],
            route_pts: &pts,
            route_jumps: &jumps,
            stop: [4.0, 3.0, 9.0],
            extracting: false,
            parkour_on: true,
            sprint_on: true,
            aiming: false,
            hold_progress: false,
            aligned_override: Some(true),
            vitals: None,
            combat_hint: CombatMovementHint::default(),
            tp: TuneParams::default(),
        };
        let out = eng.tick(&inp);
        assert!(out.pit_escape, "must recognize off-navmesh pit immediately");
        assert!(out.do_bj, "must fire Pit Escape Bullet Jump on first grounded tick without stuck timer");
        assert!(out.critical_camera, "Pit Escape must request critical Camera Arbiter priority");
        assert!(out.look_pt[1] > 3.5, "must aim upward toward valid floor portal, got {:?}", out.look_pt);
    }

    #[test]
    fn urgent_climb_checks_the_launch_arc_under_a_lintel() {
        let pts = [[0.0, 0.0, 0.0], [0.0, 2.0, 5.0], [0.0, 2.0, 12.0]];
        let inp = TickInput {
            now_ms: 1000, player: pts[0], vel: [0.0; 3], cam_forward: [0.0, 1.0],
            grounded: true, nav: None, geom: None, clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &pts, route_jumps: &[true, false], stop: pts[2], extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override: Some(true), vitals: None, combat_hint: CombatMovementHint::default(), tp: TuneParams::default(),
        };
        assert!(WalkEngine::new().tick(&inp).do_bj);
        let beam = Geometry::from_tris(vec![
            [[-2.0, 1.6, 1.8], [2.0, 1.6, 1.8], [2.0, 3.0, 1.8]],
            [[-2.0, 1.6, 1.8], [2.0, 3.0, 1.8], [-2.0, 3.0, 1.8]],
        ]);
        let out = WalkEngine::new().tick(&TickInput { geom: Some(&beam), ..inp });
        assert!(out.climb && !out.ceil_above);
        assert!(!out.arc_ok && !out.do_bj);
    }

    #[test]
    fn ballistic_arc_check_rejects_blocked_parabola() {
        // Low ceiling beam at z=4.0, y=2.1..3.0 blocks a high-pitched arc, while flat/lower pitch passes.
        let beam = Geometry::from_tris(vec![
            [[-2.0, 2.1, 3.8], [2.0, 2.1, 3.8], [2.0, 3.0, 3.8]],
            [[-2.0, 2.1, 3.8], [2.0, 3.0, 3.8], [-2.0, 3.0, 3.8]],
        ]);
        assert!(!ballistic_arc_check(&beam, [0.0, 0.0, 0.0], [0.0, 1.0], 0.45, 0.55, PhysicsModel::default()), "high arc into ceiling beam must be rejected");
        assert!(ballistic_arc_check(&beam, [0.0, 0.0, 0.0], [0.0, 1.0], -0.10, 0.35, PhysicsModel::default()), "low flat arc under beam must pass");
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
            pose: None,
            shape: None,
        }];
        let out_pop = eng.tick(&TickInput {
            now_ms: 500, player: [0.0, 0.0, 0.0], vel: [0.0, 0.0, 6.0],
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: None, clearance: None,
            dynamic_obstacles: &pop_up, interactive_barriers: &[], route_pts: &pts, route_jumps: &jumps,
            stop: [0.0, 0.0, 20.0], extracting: false, parkour_on: true, sprint_on: true,
            aiming: false, hold_progress: false, aligned_override: Some(true),
            vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(out_pop.vault_dynamic, "must detect pop-up floor barrier");
        assert!(out_pop.do_bj || out_pop.do_jump, "must vault/jump over pop-up barrier");

        // 2. Высокая колонна прямо по центру (x in [-0.4..0.8], z=2.0): плавный обход влево (клавиша A).
        let mut eng2 = WalkEngine::new();
        let pillar = [crate::geometry::DynamicObstacle {
            lo: [-0.4, 0.0, 1.8],
            hi: [0.8, 3.2, 2.4],
            kind: crate::geometry::DynamicObstacleKind::TallPillar,
            pose: None,
            shape: None,
        }];
        let out_pil = eng2.tick(&TickInput {
            now_ms: 500, player: [0.0, 0.0, 0.0], vel: [0.0, 0.0, 6.0],
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: None, clearance: None,
            dynamic_obstacles: &pillar, interactive_barriers: &[], route_pts: &pts, route_jumps: &jumps,
            stop: [0.0, 0.0, 20.0], extracting: false, parkour_on: true, sprint_on: true,
            aiming: false, hold_progress: false, aligned_override: Some(true),
            vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(out_pil.keys[1] || out_pil.keys[3], "must steer laterally around tall dynamic pillar, keys={:?}", out_pil.keys);

        // 3. Закрытая/открывающаяся створка двери: ждём открытия, не включаем ложный прыжок/backtrack.
        let mut eng3 = WalkEngine::new();
        let door = [crate::geometry::DynamicObstacle {
            lo: [-1.8, 0.0, 1.8],
            hi: [1.8, 2.8, 2.2],
            kind: crate::geometry::DynamicObstacleKind::DoorLeaf,
            pose: None,
            shape: None,
        }];
        let out_door = eng3.tick(&TickInput {
            now_ms: 500, player: [0.0, 0.0, 0.0], vel: [0.0, 0.0, 3.0],
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: None, clearance: None,
            dynamic_obstacles: &door, interactive_barriers: &[], route_pts: &pts, route_jumps: &jumps,
            stop: [0.0, 0.0, 20.0], extracting: false, parkour_on: true, sprint_on: true,
            aiming: false, hold_progress: false, aligned_override: Some(true),
            vitals: None, combat_hint: CombatMovementHint::default(), tp,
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
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: None, clearance: None,
            dynamic_obstacles: &[], interactive_barriers: &grate, route_pts: &pts, route_jumps: &jumps,
            stop: [0.0, 0.0, 20.0], extracting: false, parkour_on: true, sprint_on: true,
            aiming: false, hold_progress: false, aligned_override: Some(true),
            vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(out_g.do_melee, "destructible grate blocking route must trigger melee [E]");

        // 2. Закрытая дверь дольше 1000 мс -> эскалация к ближайшей консоли [X] с ограничением числа попыток.
        let mut eng2 = WalkEngine::new();
        let door = [crate::geometry::DynamicObstacle {
            lo: [-1.8, 0.0, 1.8],
            hi: [1.8, 2.8, 2.2],
            kind: crate::geometry::DynamicObstacleKind::DoorLeaf,
            pose: None,
            shape: None,
        }];
        let console = [InteractiveBarrier { pos: [1.2, 0.0, 0.8], kind: InteractiveBarrierKind::ConsoleX }];
        let base_in = TickInput {
            now_ms: 1_000, player: [0.0, 0.0, 0.0], vel: [0.0; 3],
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: None, clearance: None,
            dynamic_obstacles: &door, interactive_barriers: &console, route_pts: &pts, route_jumps: &jumps,
            stop: [0.0, 0.0, 20.0], extracting: false, parkour_on: true, sprint_on: true,
            aiming: false, hold_progress: false, aligned_override: Some(true),
            vitals: None, combat_hint: CombatMovementHint::default(), tp,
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
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: None, clearance: None,
            dynamic_obstacles: &[], interactive_barriers: &hazard, route_pts: &pts, route_jumps: &jumps,
            stop: [0.0, 0.0, 20.0], extracting: false, parkour_on: true, sprint_on: true,
            aiming: false, hold_progress: false, aligned_override: Some(true),
            vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(!out_g.do_bj && out_g.do_ground_roll, "updraft/waterfall ahead must suppress BJ and use low GroundRoll");

        // Внезапный подброс вверх без нашего BJ (водопад/струя/батут) -> выход горизонтальным AirRoll без Double Jump.
        let mut eng2 = WalkEngine::new();
        let out_air = eng2.tick(&TickInput {
            now_ms: 1_500, player: [0.0, 2.5, 3.0], vel: [0.0, 5.5, 6.0],
            cam_forward: [0.0, 1.0], grounded: false, nav: None, geom: None, clearance: None,
            dynamic_obstacles: &[], interactive_barriers: &[], route_pts: &pts, route_jumps: &jumps,
            stop: [0.0, 0.0, 20.0], extracting: false, parkour_on: true, sprint_on: true,
            aiming: false, hold_progress: false, aligned_override: Some(true),
            vitals: None, combat_hint: CombatMovementHint::default(), tp,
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
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: None, clearance: None,
            dynamic_obstacles: &[], interactive_barriers: &[], route_pts: &pts, route_jumps: &jumps,
            stop: [0.0, 0.0, 2.0], extracting: false, parkour_on: true, sprint_on: true,
            aiming: false, hold_progress: false, aligned_override: Some(true),
            vitals: None, combat_hint: CombatMovementHint::default(), tp,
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
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: Some(&corner_wall), clearance: None,
            dynamic_obstacles: &[], interactive_barriers: &[], route_pts: &corner_pts, route_jumps: &corner_jumps,
            stop: [8.0, 0.0, 3.0], extracting: true, parkour_on: true, sprint_on: true,
            aiming: false, hold_progress: false, aligned_override: Some(true),
            vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(dxz(out_c.goal, corner_pts[1]) < 0.05, "blocked lookahead must clamp to doorway corner waypoint, got {:?}", out_c.goal);
    }

    #[test]
    fn crouch_slide_under_low_lintel_and_aim_glide_in_combat_and_wide_gap() {
        let tp = TuneParams::default();
        let pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 20.0]];
        let jumps = [false];
        // Low lintel at y=1.35..2.2 across z=1.5: waist (+0.85) is clear, head (+1.45) is blocked.
        let lintel = Geometry::from_tris(vec![
            [[-2.0, 1.35, 1.5], [2.0, 1.35, 1.5], [2.0, 2.2, 1.5]],
            [[-2.0, 1.35, 1.5], [2.0, 2.2, 1.5], [-2.0, 2.2, 1.5]],
        ]);
        let mut eng = WalkEngine::new();
        let o_slide = eng.tick(&TickInput {
            now_ms: 500, player: [0.0, 0.0, 0.0], vel: [0.0, 0.0, 6.0],
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: Some(&lintel), clearance: None,
            dynamic_obstacles: &[], interactive_barriers: &[], route_pts: &pts, route_jumps: &jumps,
            stop: [0.0, 0.0, 20.0], extracting: true, parkour_on: true, sprint_on: true,
            aiming: false, hold_progress: false, aligned_override: Some(true),
            vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(o_slide.crouch_slide, "low lintel with clear waist must trigger CrouchSlide, action={}", o_slide.action);

        // AimGlide #1: airborne combat hint.
        let mut eng2 = WalkEngine::new();
        let o_ag_combat = eng2.tick(&TickInput {
            now_ms: 600, player: [0.0, 2.0, 2.0], vel: [0.0, -1.0, 8.0],
            cam_forward: [0.0, 1.0], grounded: false, nav: None, geom: None, clearance: None,
            dynamic_obstacles: &[], interactive_barriers: &[], route_pts: &pts, route_jumps: &jumps,
            stop: [0.0, 0.0, 20.0], extracting: true, parkour_on: true, sprint_on: true,
            aiming: true, hold_progress: false, aligned_override: Some(true),
            vitals: None, combat_hint: CombatMovementHint { want_aim_glide: true, ..Default::default() }, tp,
        });
        assert!(o_ag_combat.aim_glide, "airborne combat want_aim_glide must enable AimGlide");

        // AimGlide #2: wide horizontal flat_gap_jump (>6.5m, vy < 0.5).
        let gap_pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 12.0]];
        let mut eng3 = WalkEngine::new();
        let o_ag_gap = eng3.tick(&TickInput {
            now_ms: 700, player: [0.0, 1.5, 2.0], vel: [0.0, -0.5, 10.0],
            cam_forward: [0.0, 1.0], grounded: false, nav: None, geom: None, clearance: None,
            dynamic_obstacles: &[], interactive_barriers: &[], route_pts: &gap_pts, route_jumps: &[true],
            stop: [0.0, 0.0, 12.0], extracting: true, parkour_on: true, sprint_on: true,
            aiming: false, hold_progress: false, aligned_override: Some(true),
            vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(o_ag_gap.aim_glide, "wide flat_gap_jump while descending must enable AimGlide");
    }

    #[test]
    fn wall_hop_fires_off_side_wall_during_airborne_climb() {
        let tp = TuneParams::default();
        let pts = [[0.0, 0.0, 0.0], [0.0, 5.0, 4.0]];
        // Vertical wall at x = 0.65 (within 0.85m laterally).
        let side_wall = Geometry::from_tris(vec![
            [[0.65, 0.0, -2.0], [0.65, 0.0, 6.0], [0.65, 6.0, 6.0]],
            [[0.65, 0.0, -2.0], [0.65, 6.0, 6.0], [0.65, 6.0, -2.0]],
        ]);
        let mut eng = WalkEngine::new();
        let out = eng.tick(&TickInput {
            now_ms: 1_000, player: [0.0, 2.0, 1.0], vel: [0.0, 0.5, 4.0],
            cam_forward: [0.0, 1.0], grounded: false, nav: None, geom: Some(&side_wall), clearance: None,
            dynamic_obstacles: &[], interactive_barriers: &[], route_pts: &pts, route_jumps: &[true],
            stop: [0.0, 5.0, 4.0], extracting: true, parkour_on: true, sprint_on: true,
            aiming: false, hold_progress: false, aligned_override: Some(true),
            vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(out.do_wall_hop, "airborne climb near vertical side wall must emit WallHop, action={}", out.action);
    }

    #[test]
    fn two_step_landing_check_downgrades_bj_air_roll_before_wall() {
        let tp = TuneParams::default();
        let pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 18.0]];
        // Wall at z=12.5: plain BJ lands at 9.5m (3.0m clear >= 2.5m -> OK),
        // while BJ->AirRoll lands at ~11.9m (0.6m clear < 2.5m -> downgraded to plain Bullet Jump).
        let wall = Geometry::from_tris(vec![
            [[-3.0, 0.0, 12.5], [3.0, 0.0, 12.5], [3.0, 4.0, 12.5]],
            [[-3.0, 0.0, 12.5], [3.0, 4.0, 12.5], [-3.0, 4.0, 12.5]],
        ]);
        let mut eng = WalkEngine::new();
        let out = eng.tick(&TickInput {
            now_ms: 500, player: [0.0, 0.0, 0.0], vel: [0.0, 0.0, 6.0],
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: Some(&wall), clearance: None,
            dynamic_obstacles: &[], interactive_barriers: &[], route_pts: &pts, route_jumps: &[false],
            stop: [0.0, 0.0, 18.0], extracting: true, parkour_on: true, sprint_on: true,
            aiming: false, hold_progress: false, aligned_override: Some(true),
            vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(out.do_bj && out.action == "Bullet Jump",
            "wall at 12.5m must downgrade BJ->AirRoll to plain Bullet Jump, got {}", out.action);
    }

    #[test]
    fn aoe_standoff_steers_away_and_dead_vitals_triggers_immediate_revive() {
        let tp = TuneParams::default();
        let pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 20.0]];

        // 1. AoE standoff: target is 3m ahead with safe_dist=6m -> steer back (S key) and suppress forward BJ.
        let mut eng = WalkEngine::new();
        let o_standoff = eng.tick(&TickInput {
            now_ms: 500, player: [0.0, 0.0, 0.0], vel: [0.0, 0.0, 6.0],
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: None, clearance: None,
            dynamic_obstacles: &[], interactive_barriers: &[], route_pts: &pts, route_jumps: &[false],
            stop: [0.0, 0.0, 20.0], extracting: true, parkour_on: true, sprint_on: true,
            aiming: false, hold_progress: false, aligned_override: Some(true),
            vitals: None,
            combat_hint: CombatMovementHint { hold_standoff_from: Some(([0.0, 0.0, 3.0], 6.0)), ..Default::default() },
            tp,
        });
        assert!(o_standoff.keys[2], "must back away (S key) when inside AoE safe_dist, keys={:?}", o_standoff.keys);
        assert!(!o_standoff.do_bj && !o_standoff.do_ground_roll, "must suppress forward BJ/Roll during AoE standoff");

        // 2. Dead vitals -> immediate non-blocking do_revive_hold with 14s cooldown.
        let o_dead1 = eng.tick(&TickInput {
            now_ms: 1_000, player: [0.0, 0.0, 0.0], vel: [0.0; 3],
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: None, clearance: None,
            dynamic_obstacles: &[], interactive_barriers: &[], route_pts: &pts, route_jumps: &[false],
            stop: [0.0, 0.0, 20.0], extracting: true, parkour_on: true, sprint_on: true,
            aiming: false, hold_progress: false, aligned_override: Some(true),
            vitals: Some(PlayerVitals { dead: Some(true), ..Default::default() }),
            combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(o_dead1.do_revive_hold, "vitals.dead == Some(true) must emit do_revive_hold immediately");
        let o_dead2 = eng.tick(&TickInput {
            now_ms: 5_000, player: [0.0, 0.0, 0.0], vel: [0.0; 3],
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: None, clearance: None,
            dynamic_obstacles: &[], interactive_barriers: &[], route_pts: &pts, route_jumps: &[false],
            stop: [0.0, 0.0, 20.0], extracting: true, parkour_on: true, sprint_on: true,
            aiming: false, hold_progress: false, aligned_override: Some(true),
            vitals: Some(PlayerVitals { dead: Some(true), ..Default::default() }),
            combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(!o_dead2.do_revive_hold, "revive must respect 14s cooldown");
    }

    #[test]
    fn zero_backtrack_emits_forward_blocked_replan_and_depentrates_wall_contact() {
        // 1. t=0 wall contact on right (x=0.30) pushes steering gently to -X without reversing.
        let right_wall = Geometry::from_tris(vec![
            [[0.30, 0.0, -2.0], [0.30, 0.0, 6.0], [0.30, 3.0, 6.0]],
            [[0.30, 0.0, -2.0], [0.30, 3.0, 6.0], [0.30, 3.0, -2.0]],
        ]);
        let (steered, touching) = depenetrate_if_touching(Some(&right_wall), None, [0.0, 0.0, 0.0], [0.0, 4.0], false);
        assert!(touching, "wall at x=0.30 must be detected as t=0 contact");
        assert!(steered[0] < -0.1 && steered[1] > 0.0, "must push left away from wall while staying forward, got {steered:?}");

        // 2. Лестница восстановления у глухой стены: 1 — перепланирование (~0.5 с), 2 — выход (шаг вбок),
        // 3 — откат по пройденному пути, 4 — запретная зона (~2.2 с); ни перекатов в стену, ни backtracking.
        let tp = TuneParams::default();
        let pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 25.0]];
        let dead_wall = Geometry::from_tris(vec![
            [[-5.0, 0.0, 7.5], [5.0, 0.0, 7.5], [5.0, 3.0, 7.5]],
            [[-5.0, 0.0, 7.5], [5.0, 3.0, 7.5], [-5.0, 3.0, 7.5]],
        ]);
        let base = TickInput {
            now_ms: 0, player: [0.0, 0.0, 6.5], vel: [0.0; 3],
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: Some(&dead_wall), clearance: None,
            dynamic_obstacles: &[], interactive_barriers: &[], route_pts: &pts, route_jumps: &[false],
            stop: [0.0, 0.0, 25.0], extracting: true, parkour_on: true, sprint_on: true,
            aiming: false, hold_progress: false, aligned_override: Some(true),
            vitals: None, combat_hint: CombatMovementHint::default(), tp,
        };
        let mut eng = WalkEngine::new();
        let outs: Vec<(u64, TickOutput)> = (1_000..=5_000u64).step_by(20)
            .map(|t| (t - 1_000, eng.tick(&TickInput { now_ms: t, ..base })))
            .collect();
        let first = |pred: &dyn Fn(&TickOutput) -> bool| outs.iter().find(|(_, o)| pred(o)).map(|(t, _)| *t);
        let replan = first(&|o| o.replan).expect("ступень 1: перепланирование от позы");
        let side = first(&|o| o.action == "Выход: шаг вбок").expect("ступень 2: шаг в открытую сторону");
        let back = first(&|o| o.action.starts_with("Откат")).expect("ступень 3: откат по пройденному пути");
        let ban = first(&|o| o.forward_blocked.is_some()).expect("ступень 4: запретная зона");
        assert!((850..=1_000).contains(&replan) && replan < side && side < back && back < ban && (2_700..=2_950).contains(&ban),
            "ступени по порядку и вовремя: replan={replan} side={side} back={back} ban={ban}");
        assert!(outs.iter().all(|(_, o)| !o.backtracking && !o.do_ground_roll), "ни backtracking, ни перекатов в стену");
        assert!(eng.recovering() && eng.stuck_ms(5_000) >= 3_900, "застой копится через циклы лестницы");
        // Реальный прогресс по маршруту сбрасывает лестницу.
        let _ = eng.tick(&TickInput { now_ms: 5_020, player: [0.0, 0.0, 10.0], ..base });
        assert!(!eng.recovering() && eng.stuck_ms(5_020) == 0);
    }

    #[test]
    fn respawn_pit_teleport_back_bans_fall_spot_but_forward_teleport_does_not() {
        let line = [[0.0, 0.0, 0.0], [0.0, 0.0, 60.0]];
        let base = TickInput {
            now_ms: 1_000, player: [0.0, 0.0, 30.0], vel: [0.0; 3],
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: None, clearance: None,
            dynamic_obstacles: &[], interactive_barriers: &[], route_pts: &line, route_jumps: &[false],
            stop: [0.0, 0.0, 60.0], extracting: true, parkour_on: true, sprint_on: true,
            aiming: false, hold_progress: false, aligned_override: Some(true),
            vitals: None, combat_hint: CombatMovementHint::default(), tp: TuneParams::default(),
        };
        let mut eng = WalkEngine::new();
        let _ = eng.tick(&base);
        let _ = eng.tick(&TickInput { now_ms: 1_020, player: [0.0, -12.0, 31.0], grounded: false, ..base });
        let o = eng.tick(&TickInput { now_ms: 1_040, player: [0.0, 0.0, 5.0], ..base });
        let ban = o.banned_link.expect("откат-телепорт назад по маршруту = яма возрождения");
        assert!(dxz(ban, [0.0, 0.0, 31.0]) < 0.1 && ban[1].abs() < 0.1, "зона над местом падения на уровне пола: {ban:?}");

        let mut eng2 = WalkEngine::new();
        let _ = eng2.tick(&TickInput { player: [0.0, 0.0, 5.0], ..base });
        let o2 = eng2.tick(&TickInput { now_ms: 1_020, player: [0.0, 0.0, 30.0], ..base });
        assert!(o2.banned_link.is_none(), "телепорт/Sling вперёд по маршруту — не яма");
    }

    #[test]
    fn recovery_fsm_never_spams_rolls_into_solid_wall_and_stale_mpc_does_not_block_bj() {
        let tp = TuneParams::default();
        let pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 25.0]];
        let dead_wall = Geometry::from_tris(vec![
            [[-5.0, 0.0, 7.2], [5.0, 0.0, 7.2], [5.0, 3.0, 7.2]],
            [[-5.0, 0.0, 7.2], [5.0, 3.0, 7.2], [-5.0, 3.0, 7.2]],
        ]);
        let mut eng = WalkEngine::new();
        for now in (2_000..10_000u64).step_by(40) {
            let o = eng.tick(&TickInput {
                now_ms: now, player: [0.0, 0.0, 6.5], vel: [0.0; 3],
                cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: Some(&dead_wall), clearance: None,
                dynamic_obstacles: &[], interactive_barriers: &[], route_pts: &pts, route_jumps: &[false],
                stop: [0.0, 0.0, 25.0], extracting: true, parkour_on: true, sprint_on: true,
                aiming: false, hold_progress: false, aligned_override: Some(true),
                vitals: None, combat_hint: CombatMovementHint::default(), tp,
            });
            assert!(!o.do_ground_roll, "must never roll into solid wall at {now}");
        }
        assert_eq!(eng.counters.ground_rolls, 0, "wall stuck must trigger 0 ground rolls");

        // Stale MPC Sprint plan from an unaligned corner must NOT suppress an immediately feasible Bullet Jump.
        let mut eng_bj = WalkEngine::new();
        eng_bj.set_mpc_plan(Some(crate::mpc::MpcPlan {
            steps: [Some(crate::mpc::MpcAction::Sprint), None, None],
            len: 1,
            score: 9.0,
            effective_speed: 9.0,
            min_clearance: 1.5,
            horizon_s: 0.4,
            combat_glide_s: 0.0,
            best_pitch_rad: None,
            origin: [0.0, 0.0, 0.0],
            created_ms: 950,
            route_gen: 1,
            compute_us: 100,
            eval_branches: 4,
        }));
        let o_bj = eng_bj.tick(&TickInput {
            now_ms: 1_000, player: [0.0, 0.0, 0.0], vel: [0.0, 0.0, 8.0],
            cam_forward: [0.0, 1.0], grounded: true, nav: None, geom: None, clearance: None,
            dynamic_obstacles: &[], interactive_barriers: &[], route_pts: &pts, route_jumps: &[false],
            stop: [0.0, 0.0, 25.0], extracting: true, parkour_on: true, sprint_on: true,
            aiming: false, hold_progress: false, aligned_override: Some(true),
            vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(o_bj.do_bj, "aligned straight must launch BJ even if stale MPC proposed Sprint, got {}", o_bj.action);
    }

    #[test]
    fn depenetrate_escapes_inside_l_corner_and_ramp_profile_keeps_bj_clear() {
        // Воспроизводим L-угол из 05_stuck_52d914af: стена на z = 18.7 и боковая стена на x = 37.7.
        let l_corner = Geometry::from_tris(vec![
            [[34.0, 7.0, 18.7], [38.0, 7.0, 18.7], [38.0, 13.0, 18.7]],
            [[34.0, 7.0, 18.7], [38.0, 13.0, 18.7], [34.0, 13.0, 18.7]],
            [[37.7, 7.0, 18.0], [37.7, 7.0, 22.0], [37.7, 13.0, 22.0]],
            [[37.7, 7.0, 18.0], [37.7, 13.0, 22.0], [37.7, 13.0, 18.0]],
        ]);
        let player = [37.3, 7.8, 19.1];
        // Цель на юго-восток (+X, -Z) сквозь угол: depenetrate обязан увести ВЛЕВО/НАЗАД (-X или +Z), а не в x=37.7!
        let (steered, cb) = depenetrate_if_touching(Some(&l_corner), None, player, [2.0, -3.0], false);
        assert!(cb, "L-corner must report contact");
        assert!(
            steered[0] < -0.2 || steered[1] > 0.2,
            "L-corner escape must move away from both walls (x=37.7 & z=18.7), got steered={steered:?}"
        );
        assert!(
            !(steered[0] > 0.3 && steered[1] < 0.3),
            "must NOT push into side wall x=37.7, got steered={steered:?}"
        );

        // Пандус вверх (+2.5м на 5м) + ровный коридор (15м): усреднённый уклон 0.125 врезается в верхнюю ступеньку,
        // а `corridor_clearance_profile` с `seg_slope = 0.50` сохраняет чистый пролёт > 14м.
        let ramp_and_flat = Geometry::from_tris(vec![
            [[-3.0, 0.0, 0.0], [3.0, 0.0, 0.0], [3.0, 2.5, 5.0]],
            [[-3.0, 0.0, 0.0], [3.0, 2.5, 5.0], [-3.0, 2.5, 5.0]],
            [[-3.0, 2.5, 5.0], [3.0, 2.5, 5.0], [3.0, 2.5, 22.0]],
            [[-3.0, 2.5, 5.0], [3.0, 2.5, 22.0], [-3.0, 2.5, 22.0]],
        ]);
        let tp = TuneParams::default();
        let (_, bc_profile, ceil_ok) = corridor_clearance_profile(
            Some(&ramp_and_flat), [0.0, 0.0, 0.0], [0.0, 1.0], 2.5 / 20.0, 0.50, 5.0, 20.0, tp,
        );
        assert!(ceil_ok && bc_profile >= 18.0, "ramp+flat piecewise clearance must stay clear: bc={bc_profile}");
    }

    #[test]
    fn ladder_side_escape_avoids_closed_dynamic_barrier() {
        // Воспроизводим зависание в `662d9782`: закрытая створка `DoorLeaf` перекрывает путь на z = 2.0,
        // статической стены там нет, персонаж застрял (`stuck_for_ms = 2400, speed = 0.0`).
        let mut eng = WalkEngine::new();
        let tp = TuneParams::default();
        let pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 18.0]];
        let door = crate::geometry::DynamicObstacle {
            kind: crate::geometry::DynamicObstacleKind::DoorLeaf,
            lo: [-2.5, 0.0, 1.8],
            hi: [2.5, 3.0, 2.2],
            pose: None,
            shape: None,
        };
        let barrier = crate::geometry::DynamicObstacle {
            kind: crate::geometry::DynamicObstacleKind::PopUpBarrier,
            lo: [-2.5, 0.0, 1.8],
            hi: [2.5, 3.0, 2.2],
            pose: None,
            shape: None,
        };
        let base = TickInput {
            now_ms: 0, player: [0.0, 0.0, 1.3], vel: [0.0; 3], cam_forward: [0.0, 1.0], grounded: true,
            nav: None, geom: None, clearance: None, dynamic_obstacles: &[barrier], interactive_barriers: &[],
            route_pts: &pts, route_jumps: &[false], stop: [0.0, 0.0, 18.0], extracting: true,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false, aligned_override: None,
            vitals: None, combat_hint: CombatMovementHint::default(), tp,
        };
        let out = (5_000..=6_600u64).step_by(20)
            .map(|t| eng.tick(&TickInput { now_ms: t, ..base }))
            .find(|o| o.action == "Выход: шаг вбок")
            .expect("ступень 2 лестницы: шаг в открытую сторону");
        let d_fwd = dynamic_ray_dist([0.0, 0.0, 1.3], [0.0, 1.0], 6.0, &[door.clone()]);
        let d_back = dynamic_ray_dist([0.0, 0.0, 1.3], [0.0, -1.0], 6.0, &[door]);
        assert!(d_fwd < 0.3, "ray into closed DoorLeaf must hit immediately, got {d_fwd}");
        assert!((d_back - 6.0).abs() < 1e-3, "ray away from DoorLeaf must stay open, got {d_back}");
        assert!(out.look_pt[2] < 1.3 || out.look_pt[0].abs() > 1.5, "escape must steer away from barrier, got look_pt={:?}", out.look_pt);
    }

    #[test]
    fn straight_run_stops_at_45_degree_turn() {
        // Короткий отрезок 3 м + поворот на 45° + ещё 15 м: не должен склеиваться в 18 м «прямую».
        let pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 3.0], [10.6, 0.0, 13.6]];
        let jumps = [false, false];
        let (len, _, _) = straight_run(&pts, &jumps, 0, 0.0);
        assert!(len < 4.0, "45-degree turn must break straight_run, got {len}");
    }

    #[test]
    fn horizontal_bj_blocked_when_off_axis_drifting_or_misaligned() {
        let tp = TuneParams::default();
        let pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 25.0]];
        let jumps = [false];
        let base = |player: [f32; 3], vel: [f32; 3], cam_forward: [f32; 2], aligned_override: Option<bool>| TickInput {
            now_ms: 100, player, vel, cam_forward, grounded: true,
            nav: None, geom: None, clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &pts, route_jumps: &jumps, stop: [0.0, 0.0, 25.0], extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override, vitals: None, combat_hint: CombatMovementHint::default(), tp,
        };

        // 1. Боковое смещение 2.5 м от оси -> off_axis блокирует BJ (порог 2.2 м при bj_clear >= 10 м)
        let mut eng_off = WalkEngine::new();
        let o_off = eng_off.tick(&base([2.5, 0.0, 1.0], [0.0, 0.0, 6.0], [0.0, 1.0], Some(true)));
        assert!(!o_off.do_bj, "off-axis player (>2.2m) must not launch horizontal BJ");
        assert!(
            o_off.candidates.iter().any(|c| c.name == "Bullet Jump" && c.reject_reason == "off_axis"),
            "expected off_axis reject reason, got {:?}", o_off.candidates
        );

        // 2. Сильный боковой снос 5.2 м/с -> lat_drift блокирует BJ (порог 4.8 м/с при bj_clear >= 10 м)
        let mut eng_drift = WalkEngine::new();
        let o_drift = eng_drift.tick(&base([0.2, 0.0, 1.0], [5.2, 0.0, 6.0], [0.0, 1.0], Some(true)));
        assert!(!o_drift.do_bj, "high lateral drift must block horizontal BJ");
        assert!(
            o_drift.candidates.iter().any(|c| c.name == "Bullet Jump" && c.reject_reason == "lat_drift"),
            "expected lat_drift reject reason, got {:?}", o_drift.candidates
        );

        // 3. Камера повёрнута на 40° от маршрута -> align (< 0.82) блокирует BJ
        let rad40 = 40.0_f32.to_radians();
        let mut eng_ang = WalkEngine::new();
        let o_ang = eng_ang.tick(&base([0.0, 0.0, 1.0], [0.0, 0.0, 6.0], [rad40.sin(), rad40.cos()], None));
        assert!(!o_ang.do_bj, "40-degree camera misalignment must block horizontal BJ");
    }

    #[test]
    fn route_bound_arc_rejects_90_deg_turn_overshoot_and_accepts_straight_corridor() {
        let tp = TuneParams::default();
        let phys = PhysicsModel::default();
        // 1. 90° turn at z = 2.5 m: full-flight BJ along +Z overshoots into open space (cross_track_m > 2.2) -> arc_off_route.
        let turn_pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 2.5], [15.0, 0.0, 2.5]];
        let (best_turn, probe_turn) = pick_route_bound_arc_fan(
            None, None, &[], &[], &turn_pts, 0, [0.0, 0.0, 0.0], [0.0, 1.0], 0.0, 0.70, phys, true, true,
        );
        assert!(best_turn.is_none(), "BJ across immediate 90-deg turn must be rejected as off-route");
        let turn_arc_probe = probe_turn.into_probe();
        assert_eq!(turn_arc_probe.kind, "bj_off_route");
        assert!(!turn_arc_probe.clear);

        let mut eng_turn = WalkEngine::new();
        let out_turn = eng_turn.tick(&TickInput {
            now_ms: 100, player: [0.0, 0.0, 0.0], vel: [0.0, 0.0, 6.0], cam_forward: [0.0, 1.0], grounded: true,
            nav: None, geom: None, clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &turn_pts, route_jumps: &[false, false], stop: [15.0, 0.0, 2.5], extracting: true,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override: Some(true), vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(!out_turn.do_bj && !out_turn.arc_ok && out_turn.bj_reject == "arc_off_route",
            "expected arc_off_route on 90-deg turn, got do_bj={} arc_ok={} reject={}",
            out_turn.do_bj, out_turn.arc_ok, out_turn.bj_reject);
        assert!(out_turn.arc_probes.iter().any(|p| p.kind == "bj_off_route" && !p.clear));

        // 2. Straight 20 m corridor: full-flight BJ stays within route corridor -> clear == true.
        let straight_pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 20.0]];
        let (best_str, probe_str) = pick_route_bound_arc_fan(
            None, None, &[], &[], &straight_pts, 0, [0.0, 0.0, 0.0], [0.0, 1.0], 0.0, 0.70, phys, true, true,
        );
        let accepted = best_str.expect("straight corridor must produce a clear route-bound BJ arc");
        assert!(accepted.progress_m > 5.0);
        let str_arc_probe = probe_str.into_probe();
        assert_eq!(str_arc_probe.kind, "bj");
        assert!(str_arc_probe.clear);
    }

    #[test]
    fn yaw_pitch_fan_steers_around_doorframe_clip_and_finds_clear_route_bound_arc() {
        // Right doorframe jamb protruding to x = 0.15 at z = 4.0 (blocks 0° straight_dir capsule r=0.36),
        // while -7° yaw steers cleanly past the jamb and stays within cross_track <= 2.2 m on the 20 m route.
        let jamb = Geometry::from_tris(vec![
            [[0.15, 0.0, 3.9], [2.5, 0.0, 3.9], [2.5, 3.5, 3.9]],
            [[0.15, 0.0, 3.9], [2.5, 3.5, 3.9], [0.15, 3.5, 3.9]],
            [[-4.0, -0.05, -2.0], [4.0, -0.05, -2.0], [4.0, -0.05, 22.0]],
            [[-4.0, -0.05, -2.0], [4.0, -0.05, 22.0], [-4.0, -0.05, 22.0]],
        ]);
        let pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 20.0]];
        let phys = PhysicsModel::default();
        // Verify 0° is blocked by the doorframe jamb.
        let center_eval = evaluate_route_bound_arc(
            Some(&jamb), None, &[], &[], &pts, 0, [0.0, 0.0, 0.0], [0.0, 1.0], 0.0, 0.0, 0.70, phys, true, true, true,
        );
        assert!(!center_eval.geom_clear, "0-deg arc must be clipped by doorframe jamb");

        let (best, probe_ev) = pick_route_bound_arc_fan(
            Some(&jamb), None, &[], &[], &pts, 0, [0.0, 0.0, 0.0], [0.0, 1.0], 0.0, 0.70, phys, true, true,
        );
        let win = best.expect("yaw x pitch fan must steer around slight doorframe clip");
        assert!(win.yaw_offset_deg < 0.0, "must steer left (-7°/-14°) around right jamb, got {}°", win.yaw_offset_deg);
        assert!(win.progress_m > 5.0);
        let probe = probe_ev.into_probe();
        assert_eq!(probe.kind, "bj");
        assert!(probe.clear);
    }

    #[test]
    fn camera_arbiter_step_tuned_handles_nan_inputs_without_panicking() {
        let mut cam = CameraArbiter::new();
        let tp = TuneParams::default();
        let s1 = cam.step_tuned(f32::NAN, f32::NAN, f32::NAN, 100, f32::NAN, false, tp);
        assert!(s1.dyaw_rad.is_finite() && s1.dpitch_rad.is_finite());
        assert_eq!((s1.dx_px, s1.dy_px), (0, 0));
        let s2 = cam.step_tuned(f32::INFINITY, f32::NEG_INFINITY, 0.02, 120, 1080.0, true, tp);
        assert!(s2.dyaw_rad.is_finite() && s2.dpitch_rad.is_finite());
        // Recovery on subsequent valid input works cleanly.
        let s3 = cam.step_tuned(0.5, 0.1, 0.02, 140, 1080.0, false, tp);
        assert!(s3.dyaw_rad > 0.0 && s3.dpitch_rad > 0.0);
    }

    #[test]
    fn cross_track_axis_correction_steers_back_to_route() {
        let tp = TuneParams::default();
        let pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 25.0]];
        let jumps = [false];
        // Игрок смещён на +2.0 м вправо (+X) при взгляде строго вдоль +Z -> должен нажать A (влево к оси) + W.
        let mut eng = WalkEngine::new();
        let out = eng.tick(&TickInput {
            now_ms: 100, player: [2.0, 0.0, 2.0], vel: [0.0, 0.0, 6.0], cam_forward: [0.0, 1.0], grounded: true,
            nav: None, geom: None, clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &pts, route_jumps: &jumps, stop: [0.0, 0.0, 25.0], extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override: None, vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(out.keys[0] && out.keys[1], "displaced +X must press W+A to return to axis, got keys={:?}", out.keys);
    }

    #[test]
    fn corridor_bj_suppressed_within_6m_of_upcoming_takeoff_point_but_allowed_farther_back() {
        let mut tp = TuneParams::default();
        tp.bj_min = 4.0;
        let pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 14.0], [0.0, 3.5, 18.0], [0.0, 3.5, 28.0]];
        let jumps = [false, true, false];

        // 5.0 m before Takeoff Point (z = 9.0 -> takeoff z = 14.0): opportunistic corridor BJ must be suppressed.
        let mut eng_near = WalkEngine::new();
        let out_near = eng_near.tick(&TickInput {
            now_ms: 500, player: [0.0, 0.0, 9.0], vel: [0.0, 0.0, 7.0], cam_forward: [0.0, 1.0],
            grounded: true, nav: None, geom: None, clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &pts, route_jumps: &jumps, stop: pts[3], extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override: Some(true), vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(!out_near.do_bj, "corridor BJ must be suppressed within 6 m of upcoming Takeoff Point, action={}", out_near.action);

        // 11.0 m before Takeoff Point (z = 3.0 -> takeoff z = 14.0): corridor BJ is allowed.
        let mut eng_far = WalkEngine::new();
        let out_far = eng_far.tick(&TickInput {
            now_ms: 500, player: [0.0, 0.0, 3.0], vel: [0.0, 0.0, 7.0], cam_forward: [0.0, 1.0],
            grounded: true, nav: None, geom: None, clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &pts, route_jumps: &jumps, stop: pts[3], extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override: Some(true), vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(out_far.do_bj, "corridor BJ must remain enabled outside 6 m of upcoming Takeoff Point, reject={}", out_far.bj_reject);
    }

    fn make_grid_mesh(x0: f32, z0: f32, nx: usize, nz: usize, y: f32) -> crate::nav::RawMesh {
        let mut verts = Vec::new();
        for iz in 0..=nz {
            for ix in 0..=nx {
                verts.push([x0 + ix as f32, y, z0 + iz as f32]);
            }
        }
        let idx = |ix: usize, iz: usize| (iz * (nx + 1) + ix) as u16;
        let mut edge_map = std::collections::BTreeMap::<(u16, u16), Vec<u16>>::new();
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
        let edges = edge_map
            .into_iter()
            .map(|((a, b), ps)| [a, b, ps[0], *ps.get(1).unwrap_or(&0xFFFF)])
            .collect();
        crate::nav::RawMesh { verts, edges }
    }

    #[test]
    fn rolling_launch_fires_in_takeoff_zone_or_earlier_on_clear_live_arc_without_braking() {
        let lower = make_grid_mesh(0.0, 0.0, 8, 8, 0.0);
        let upper = make_grid_mesh(0.0, 8.6, 8, 8, 4.5);
        let nav = Nav::build_linked_geom(&[lower, upper], &[], None);
        let start = [4.0, 0.0, 1.0];
        let goal = [4.0, 4.5, 13.0];
        let start_tri = nav.locate(start).expect("locate lower floor");
        let search = nav.search(start_tri, start);
        let end_tri = nav.locate(goal).expect("locate upper balcony");
        let (_, end_node) = nav.cost(&search, end_tri, goal).expect("balcony must be reachable");
        let path = nav.path(&search, end_node, goal);
        let jump_idx = path.jumps.iter().position(|&j| j).unwrap_or_else(|| {
            panic!("balcony path must contain a Parkour Link: pts={:?} jumps={:?} links={}", path.pts, path.jumps, nav.off_mesh_links().len())
        });
        let plan = path.ballistic_plan(&nav, jump_idx).expect("Parkour Link must have a BallisticPlan");
        let takeoff = path.pts[jump_idx];
        let landing = path.pts[jump_idx + 1];
        assert!(jump_idx >= 1, "approach segment must precede Takeoff Point");
        let tp = TuneParams::default();

        // 1. Inside Takeoff Point zone (1.0 m before takeoff while sprinting on approach segment):
        //    Rolling launch fires immediately without braking, aiming along BallisticPlan.
        let approach_in_zone = [takeoff[0], takeoff[1], takeoff[2] - 1.0];
        let mut eng_zone = WalkEngine::new();
        let out_zone = eng_zone.tick(&TickInput {
            now_ms: 500, player: approach_in_zone, vel: [0.0, 0.0, 7.5], cam_forward: [0.0, 1.0],
            grounded: true, nav: Some(&nav), geom: None, clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &path.pts, route_jumps: &path.jumps, stop: *path.pts.last().unwrap(), extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override: Some(true), vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(out_zone.do_bj, "must fire rolling launch inside Takeoff Point zone (1.0 m), action={}", out_zone.action);
        assert!(out_zone.keys[0], "rolling launch must keep moving forward without braking, keys={:?}", out_zone.keys);
        let look_pitch = out_zone.look_dir[1].asin();
        assert!(
            (look_pitch - plan.launch_pitch).abs() < 0.20,
            "rolling launch pitch ({look_pitch:.2}) should follow BallisticPlan ({:.2})",
            plan.launch_pitch
        );

        // 2. Earlier (2.2 m before takeoff): fires early when live Ballistic Arc Check to landing is clear,
        //    but holds off and sprints cleanly when a low overhang blocks the early launch spot.
        let approach_early = [takeoff[0], takeoff[1], takeoff[2] - 2.2];
        let mut eng_early_clear = WalkEngine::new();
        let out_early = eng_early_clear.tick(&TickInput {
            now_ms: 500, player: approach_early, vel: [0.0, 0.0, 7.5], cam_forward: [0.0, 1.0],
            grounded: true, nav: Some(&nav), geom: None, clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &path.pts, route_jumps: &path.jumps, stop: *path.pts.last().unwrap(), extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override: Some(true), vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(out_early.do_bj, "must fire early rolling launch at 2.2 m when live Ballistic Arc Check to {:?} is clear, action={}", landing, out_early.action);

        // Low ceiling slab directly above the early spot (z = approach_early.z - 0.5 .. approach_early.z + 1.0, y = 2.1):
        // blocks early launch, so bot must suppress and keep sprinting to the open-sky Takeoff Point.
        let early_roof = Geometry::from_tris(vec![
            [[-2.0, 2.1, approach_early[2] - 0.5], [8.0, 2.1, approach_early[2] - 0.5], [8.0, 2.1, approach_early[2] + 1.0]],
            [[-2.0, 2.1, approach_early[2] - 0.5], [8.0, 2.1, approach_early[2] + 1.0], [-2.0, 2.1, approach_early[2] + 1.0]],
        ]);
        let mut eng_early_blocked = WalkEngine::new();
        let out_blocked = eng_early_blocked.tick(&TickInput {
            now_ms: 500, player: approach_early, vel: [0.0, 0.0, 7.5], cam_forward: [0.0, 1.0],
            grounded: true, nav: Some(&nav), geom: Some(&early_roof), clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &path.pts, route_jumps: &path.jumps, stop: *path.pts.last().unwrap(), extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override: Some(true), vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(!out_blocked.do_bj, "must not early-launch under a low ceiling slab, action={}", out_blocked.action);
        assert!(out_blocked.keys[0], "must keep sprinting toward Takeoff Point, keys={:?}", out_blocked.keys);
    }

    #[test]
    fn ballistic_plan_executes_drop_multistage_dj_airroll_and_timed_lateral_redirect() {
        let tp = TuneParams::default();

        // 1. Drop link: upper floor (y=4.0) -> lower floor (y=0.0) must NOT fire Bullet Jump.
        let lower_d = make_grid_mesh(0.0, 0.0, 8, 8, 0.0);
        let upper_d = make_grid_mesh(0.0, 8.6, 8, 8, 4.0);
        let nav_d = Nav::build_linked_geom(&[lower_d, upper_d], &[], None);
        let s_drop = [4.0, 4.0, 14.0];
        let g_drop = [4.0, 0.0, 2.0];
        let st_d = nav_d.locate(s_drop).unwrap();
        let et_d = nav_d.locate(g_drop).unwrap();
        let srch_d = nav_d.search(st_d, s_drop);
        let (_, en_d) = nav_d.cost(&srch_d, et_d, g_drop).unwrap();
        let path_d = nav_d.path(&srch_d, en_d, g_drop);
        let j_d = path_d.jumps.iter().position(|&j| j).expect("drop path must have a Parkour Link");
        let plan_d = path_d.ballistic_plan(&nav_d, j_d).expect("drop must have BallisticPlan");
        assert_eq!(plan_d.maneuver, ParkourManeuver::Drop);
        let mut eng_d = WalkEngine::new();
        let out_d = eng_d.tick(&TickInput {
            now_ms: 500, player: path_d.pts[j_d], vel: [0.0, 0.0, -6.0], cam_forward: [0.0, -1.0],
            grounded: true, nav: Some(&nav_d), geom: None, clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &path_d.pts, route_jumps: &path_d.jumps, stop: g_drop, extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override: Some(true), vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(!out_d.do_bj, "Drop Parkour Link must not fire Bullet Jump, action={}", out_d.action);

        // 2. Elevated + far ledge (3.0m high, ~20.5m far) linked via LinkBox -> BulletJumpDoubleJumpAirRoll.
        //    Verify sequential BJ -> DJ -> AirRoll execution inside Maneuver Commitment even past 360ms and with roll_clear==0.
        let pad_a = make_grid_mesh(0.0, 0.0, 6, 4, 0.0);
        let pad_b = make_grid_mesh(0.0, 23.5, 6, 4, 3.0);
        let jump_box = crate::nav::LinkBox {
            kind: crate::nav::LinkKind::JumpAcross,
            lo: [2.0, -0.5, 2.0],
            hi: [4.0, 4.0, 25.5],
        };
        let nav_djar = Nav::build_linked_geom(&[pad_a, pad_b], &[jump_box], None);
        let s_djar = [3.0, 0.0, 1.0];
        let g_djar = [3.0, 3.0, 26.5];
        let st_j = nav_djar.locate(s_djar).unwrap();
        let et_j = nav_djar.locate(g_djar).unwrap();
        let srch_j = nav_djar.search(st_j, s_djar);
        let (_, en_j) = nav_djar.cost(&srch_j, et_j, g_djar).expect("elevated far ledge must be reachable");
        let path_j = nav_djar.path(&srch_j, en_j, g_djar);
        let j_idx = path_j.jumps.iter().position(|&j| j).expect("path must contain Parkour Link");
        let plan_j = path_j.ballistic_plan(&nav_djar, j_idx).expect("link must have BallisticPlan");
        assert_eq!(plan_j.maneuver, ParkourManeuver::BulletJumpDoubleJumpAirRoll, "expected BJ+DJ+AirRoll plan, got {plan_j:?}");
        let takeoff_f = path_j.pts[j_idx];
        let landing_f = path_j.pts[j_idx + 1];
        let mut eng_f = WalkEngine::new();
        // Tick 1: Launch at Takeoff Point.
        let out_f1 = eng_f.tick(&TickInput {
            now_ms: 1000, player: takeoff_f, vel: [0.0, 0.0, 7.0], cam_forward: [0.0, 1.0],
            grounded: true, nav: Some(&nav_djar), geom: None, clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &path_j.pts, route_jumps: &path_j.jumps, stop: g_djar, extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override: Some(true), vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(out_f1.do_bj, "BJ+DJ+AirRoll must launch BJ");
        // Tick 2: Transition to Airborne.
        let mid_air = [takeoff_f[0], takeoff_f[1] + 1.8, takeoff_f[2] + 3.0];
        let _ = eng_f.tick(&TickInput {
            now_ms: 1060, player: mid_air, vel: [0.0, 4.0, 16.0], cam_forward: [0.0, 1.0],
            grounded: false, nav: Some(&nav_djar), geom: None, clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &path_j.pts, route_jumps: &path_j.jumps, stop: g_djar, extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override: Some(true), vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        // Verify DJ fires first, then AirRoll fires after DJ (even past 360ms!).
        let mut dj_at: Option<u64> = None;
        let mut ar_at: Option<u64> = None;
        for step in 1..=14u64 {
            let now = 1060 + step * 50;
            let z = takeoff_f[2] + 3.0 + step as f32 * 1.0;
            let o = eng_f.tick(&TickInput {
                now_ms: now, player: [takeoff_f[0], takeoff_f[1] + 2.0, z.min(landing_f[2] - 1.0)],
                vel: [0.0, 1.0, 14.0], cam_forward: [0.0, 1.0],
                grounded: false, nav: Some(&nav_djar), geom: None, clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
                route_pts: &path_j.pts, route_jumps: &path_j.jumps, stop: g_djar, extracting: false,
                parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
                aligned_override: Some(true), vitals: None, combat_hint: CombatMovementHint::default(), tp,
            });
            if o.do_double_jump && dj_at.is_none() { dj_at = Some(now); }
            if (o.do_air_roll || o.do_glide_roll) && ar_at.is_none() { ar_at = Some(now); }
        }
        let dj_ms = dj_at.expect("BJ+DJ+AirRoll must fire DoubleJump in Airborne phase");
        let ar_ms = ar_at.expect("BJ+DJ+AirRoll must fire AirRoll after DoubleJump even past 360ms");
        assert!(ar_ms > dj_ms, "AirRoll ({ar_ms}) must fire AFTER DoubleJump ({dj_ms})");

        // 3. Lateral ±yaw redirect_t: narrow pads behind a central pillar force lateral launch + mid-air redirect.
        let low_p = make_grid_mesh(4.0, 0.0, 2, 4, 0.0);
        let high_p = make_grid_mesh(4.0, 9.0, 2, 4, 3.0);
        let p_box = crate::nav::LinkBox {
            kind: crate::nav::LinkKind::JumpAcross,
            lo: [4.2, -0.5, 2.5],
            hi: [5.8, 4.0, 10.5],
        };
        // Pillar directly blocking straight azimuth around x in [4.6..5.4], z in [5.5..6.5], y in [0..7].
        let pillar = Geometry::from_tris(vec![
            [[4.6, 0.0, 5.5], [5.4, 0.0, 5.5], [5.4, 7.0, 5.5]],
            [[4.6, 0.0, 5.5], [5.4, 7.0, 5.5], [4.6, 7.0, 5.5]],
            [[4.6, 0.0, 6.5], [5.4, 0.0, 6.5], [5.4, 7.0, 6.5]],
            [[4.6, 0.0, 6.5], [5.4, 7.0, 6.5], [4.6, 7.0, 6.5]],
        ]);
        let nav_p = Nav::build_linked_geom(&[low_p, high_p], &[p_box], Some(&pillar));
        let ps = [5.0, 0.0, 1.0];
        let pg = [5.0, 3.0, 12.0];
        let pst = nav_p.locate(ps).unwrap();
        let pet = nav_p.locate(pg).unwrap();
        let psrch = nav_p.search(pst, ps);
        let (_, pen) = nav_p.cost(&psrch, pet, pg).expect("pillar bypass path must exist");
        let ppath = nav_p.path(&psrch, pen, pg);
        let pj = ppath.jumps.iter().position(|&j| j).expect("pillar bypass path must have Parkour Link");
        let lat_plan = ppath.ballistic_plan(&nav_p, pj).expect("pillar link must have BallisticPlan");
        let rt_ms = (lat_plan.redirect_t.expect("pillar link must have lateral redirect_t") * 1000.0) as u64;
        let from_p = ppath.pts[pj];
        let to_p = ppath.pts[pj + 1];
        let pts_p = [from_p, to_p];
        let jumps_p = [true];
        let mut eng_p = WalkEngine::new();
        let o_launch = eng_p.tick(&TickInput {
            now_ms: 2000, player: from_p, vel: [0.0, 0.0, 6.0],
            cam_forward: [lat_plan.launch_yaw.sin(), lat_plan.launch_yaw.cos()],
            grounded: true, nav: Some(&nav_p), geom: Some(&pillar), clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &pts_p, route_jumps: &jumps_p, stop: to_p, extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override: Some(true), vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(o_launch.do_bj, "lateral link must launch BJ");
        // Before redirect_t: look_dir must still hold launch_yaw.
        let pre_pos = [from_p[0] + lat_plan.launch_yaw.sin() * 1.5, from_p[1] + 1.5, from_p[2] + lat_plan.launch_yaw.cos() * 1.5];
        let o_pre = eng_p.tick(&TickInput {
            now_ms: 2000 + (rt_ms / 2).max(40), player: pre_pos, vel: [lat_plan.launch_yaw.sin() * 12.0, 4.0, lat_plan.launch_yaw.cos() * 12.0],
            cam_forward: [lat_plan.launch_yaw.sin(), lat_plan.launch_yaw.cos()],
            grounded: false, nav: Some(&nav_p), geom: Some(&pillar), clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &pts_p, route_jumps: &jumps_p, stop: to_p, extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override: Some(true), vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        let pre_yaw = o_pre.look_dir[0].atan2(o_pre.look_dir[2]);
        assert!((pre_yaw - lat_plan.launch_yaw).abs() < 0.15, "before redirect_t must hold launch_yaw ({:.2}), got {:.2}", lat_plan.launch_yaw, pre_yaw);
        // After redirect_t: look_dir must redirect onto landing `to_p`.
        let post_pos = [from_p[0] + lat_plan.launch_yaw.sin() * 3.5, from_p[1] + 2.8, from_p[2] + lat_plan.launch_yaw.cos() * 3.5];
        let o_post = eng_p.tick(&TickInput {
            now_ms: 2000 + rt_ms + 60, player: post_pos, vel: [lat_plan.launch_yaw.sin() * 12.0, 1.0, lat_plan.launch_yaw.cos() * 12.0],
            cam_forward: [lat_plan.launch_yaw.sin(), lat_plan.launch_yaw.cos()],
            grounded: false, nav: Some(&nav_p), geom: Some(&pillar), clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &pts_p, route_jumps: &jumps_p, stop: to_p, extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override: Some(true), vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        let post_yaw = o_post.look_dir[0].atan2(o_post.look_dir[2]);
        let want_yaw = (to_p[0] - post_pos[0]).atan2(to_p[2] - post_pos[2]);
        assert!((post_yaw - want_yaw).abs() < 0.20, "after redirect_t must redirect onto landing ({:.2}), got {:.2}", want_yaw, post_yaw);
    }

    #[test]
    fn failed_parkour_link_walks_back_to_takeoff_for_one_retry_then_bans_30s_and_reroutes() {
        let lower = make_grid_mesh(0.0, 0.0, 8, 8, 0.0);
        let upper = make_grid_mesh(0.0, 8.6, 8, 8, 4.5);
        // Overhang slab at y=2.6 over z=5.5..8.6 so Takeoff Point is stepped back (<=5.0) and landing short at z=7.4 is deep under it.
        let overhang = Geometry::from_tris(vec![
            [[0.0, 2.6, 5.5], [8.0, 2.6, 5.5], [8.0, 2.6, 8.6]],
            [[0.0, 2.6, 5.5], [8.0, 2.6, 8.6], [0.0, 2.6, 8.6]],
        ]);
        let nav = Nav::build_linked_geom(&[lower, upper], &[], Some(&overhang));
        let start = [4.0, 0.0, 1.0];
        let goal = [4.0, 4.5, 13.0];
        let st = nav.locate(start).unwrap();
        let et = nav.locate(goal).unwrap();
        let srch = nav.search(st, start);
        let (_, en) = nav.cost(&srch, et, goal).expect("balcony reachable from open-sky Takeoff Point");
        let path = nav.path(&srch, en, goal);
        let j = path.jumps.iter().position(|&x| x).expect("path must have Parkour Link");
        let takeoff = path.pts[j];
        let landing = path.pts[j + 1];
        let tp = TuneParams::default();
        let mut eng = WalkEngine::new();

        // Attempt 1: Launch from Takeoff Point.
        let o1 = eng.tick(&TickInput {
            now_ms: 1000, player: takeoff, vel: [0.0, 0.0, 7.0], cam_forward: [0.0, 1.0],
            grounded: true, nav: Some(&nav), geom: Some(&overhang), clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &path.pts, route_jumps: &path.jumps, stop: goal, extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override: Some(true), vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(o1.do_bj, "attempt 1 must launch from Takeoff Point");

        // Failure #1: Land short under the overhang (z = 7.4, > 1.5m past Takeoff Point, below landing).
        let short_pos = [takeoff[0], 0.0, 7.4];
        let o_fail1 = eng.tick(&TickInput {
            now_ms: 1700, player: short_pos, vel: [0.0; 3], cam_forward: [0.0, 1.0],
            grounded: true, nav: Some(&nav), geom: Some(&overhang), clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &path.pts, route_jumps: &path.jumps, stop: goal, extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override: Some(true), vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(o_fail1.banned_link.is_none(), "first failure must NOT ban link yet");
        assert!(!o_fail1.do_bj, "first failure must not relaunch from short position");
        assert!(o_fail1.keys[2], "must walk back toward Takeoff Point (-Z => S key), keys={:?}", o_fail1.keys);

        // Even after RETRY_STEP_BACK_MS (350ms) elapses, still at short_pos (>1.5m from takeoff under overhang):
        // must keep walking back to Takeoff Point, NOT give up or launch.
        let o_walkback = eng.tick(&TickInput {
            now_ms: 2200, player: short_pos, vel: [0.0, 0.0, -4.0], cam_forward: [0.0, 1.0],
            grounded: true, nav: Some(&nav), geom: Some(&overhang), clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &path.pts, route_jumps: &path.jumps, stop: goal, extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override: Some(true), vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(!o_walkback.do_bj, "must not launch before returning to Takeoff Point");
        assert!(o_walkback.keys[2], "must keep walking back to Takeoff Point after 350ms, keys={:?}", o_walkback.keys);

        // Arrive back at Takeoff Point: fires 1 retry.
        let o_retry = eng.tick(&TickInput {
            now_ms: 2600, player: takeoff, vel: [0.0, 0.0, 6.0], cam_forward: [0.0, 1.0],
            grounded: true, nav: Some(&nav), geom: Some(&overhang), clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &path.pts, route_jumps: &path.jumps, stop: goal, extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override: Some(true), vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(o_retry.do_bj, "must fire 1 retry upon returning to Takeoff Point, action={}", o_retry.action);

        // Failure #2: Land short again -> bans edge for 30s and requests A* reroute.
        let o_fail2 = eng.tick(&TickInput {
            now_ms: 3300, player: short_pos, vel: [0.0; 3], cam_forward: [0.0, 1.0],
            grounded: true, nav: Some(&nav), geom: Some(&overhang), clearance: None, dynamic_obstacles: &[], interactive_barriers: &[],
            route_pts: &path.pts, route_jumps: &path.jumps, stop: goal, extracting: false,
            parkour_on: true, sprint_on: true, aiming: false, hold_progress: false,
            aligned_override: Some(true), vitals: None, combat_hint: CombatMovementHint::default(), tp,
        });
        assert!(o_fail2.banned_link.is_some(), "second consecutive failure must ban link");
        assert!(o_fail2.replan, "second consecutive failure must trigger A* reroute");
        assert!(eng.is_link_banned(takeoff, landing, 10_000), "link must stay banned within 30s");
        assert!(!eng.is_link_banned(takeoff, landing, 35_000), "link ban must expire after 30s");
    }

    #[test]
    fn ballistic_trajectory_clear_rejects_unlandable_and_overhang_blocked_plans() {
        let phys = PhysicsModel::default();
        let from = [0.0, 0.0, 0.0];
        let to = [0.0, 4.0, 5.0];

        // 1. Unlandable plan (shallow flat pitch cannot reach +4 m ledge) must return false
        //    even with no obstacles — never fall back to sweeping a 2-point chord.
        let unlandable = BallisticPlan {
            maneuver: ParkourManeuver::BulletJump,
            launch_yaw: 0.0,
            launch_pitch: 0.05,
            redirect_t: None,
            flight_time_s: 0.8,
        };
        assert!(
            !ballistic_trajectory_clear(None, &[], from, to, unlandable, phys),
            "unlandable BallisticPlan must be rejected instead of falling back to a 2-point chord"
        );

        // 2. Valid open-sky plan must pass with no obstacles and fail when an overhang blocks the arc.
        let valid_plan = validate_parkour_link(None, from, to, &phys)
            .expect("open-sky 4m climb must validate");
        assert!(
            ballistic_trajectory_clear(None, &[], from, to, valid_plan, phys),
            "valid open-sky plan must be clear"
        );
        let overhang = Geometry::from_tris(vec![
            [[-3.0, 3.0, 0.5], [3.0, 3.0, 0.5], [3.0, 3.0, 4.5]],
            [[-3.0, 3.0, 0.5], [3.0, 3.0, 4.5], [-3.0, 3.0, 4.5]],
        ]);
        assert!(
            !ballistic_trajectory_clear(Some(&overhang), &[], from, to, valid_plan, phys),
            "overhang-blocked BallisticPlan must be rejected"
        );
    }
}

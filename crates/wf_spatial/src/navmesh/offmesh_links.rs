//! Parkour Off-Mesh Link generator and dynamic ADR-0023 pricer (Contract 4, ADR-0024 / #129).

use std::collections::{HashMap, HashSet};

use crate::navmesh::types::{BorderEdge, ParkourLinkKind, ParkourLinkSpec};
use crate::physx::{Capsule, Geometry};
use crate::reachability::{ReachCombo, ReachabilityTable, DY_MAX};
use crate::{d3, dxz};

const SAMPLE_SPACING_M: f32 = 2.5;
const GRID_CELL_M: f32 = 4.0;
const EDGE_INSET_M: f32 = 0.25;
const MIN_DXZ_M: f32 = 0.5;
const MAX_DXZ_M: f32 = 14.0;
const MIN_DROP_DY_M: f32 = -22.5;
const STEP_UP_THRESHOLD_M: f32 = 1.2;
const GAP_LEAP_MIN_DXZ_M: f32 = 0.8;
const MAX_VAULT_WALL_M: f32 = 4.5;
const WALL_HOP_SHAFT_MIN_DY_M: f32 = 7.0;
const WALL_HOP_SHAFT_MAX_DY_M: f32 = 22.0;
const WALL_HOP_MAX_DXZ_M: f32 = 10.0;
const WALL_HOP_WALL_SEARCH_M: f32 = 3.0;
const WALL_HOP_STANDOFF_M: f32 = 0.55;
const DEDUP_RADIUS_M: f32 = 1.8;
const LINK_CAPSULE_RADIUS_M: f32 = 0.36;

const AIRBORNE_LINK_CAP: Capsule = Capsule {
    radius: LINK_CAPSULE_RADIUS_M,
    height: Capsule::AIRBORNE.height,
};

#[derive(Clone, Copy)]
struct BorderSample {
    pos: [f32; 3],
    outward_xz: [f32; 2],
    poly_ref: u64,
}

#[inline]
fn combo_risk_margin_s(combo: ReachCombo) -> f32 {
    match combo {
        ReachCombo::BulletJump | ReachCombo::BjAirRoll => 0.15,
        ReachCombo::BjDoubleJump | ReachCombo::BjDoubleJumpAirRoll => 0.30,
        ReachCombo::VoidSling | ReachCombo::Flight3D => 0.10,
        ReachCombo::None => 0.30,
    }
}

fn aerial_caps(reach: &ReachabilityTable) -> (Option<f32>, bool) {
    let caps = reach.capabilities();
    let flight_speed = caps.allow_flight_3d.then(|| caps.flight_speed_m_s.max(1.0));
    (flight_speed, caps.allow_void_sling)
}

fn price_aerial(dy: f32, dxz: f32, flight_speed: Option<f32>, has_void_sling: bool) -> Option<f32> {
    let dist = dxz.hypot(dy);
    let t_flight =
        flight_speed.map(|spd| (dist / spd).max(0.05) + combo_risk_margin_s(ReachCombo::Flight3D));
    let t_sling =
        has_void_sling.then(|| 0.24 + 0.015 * dist + combo_risk_margin_s(ReachCombo::VoidSling));
    match (t_flight, t_sling) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

fn sample_borders(edges: &[BorderEdge]) -> Vec<BorderSample> {
    let mut out = Vec::with_capacity(edges.len() * 2);
    for e in edges {
        let len = d3(e.a, e.b);
        let count = if len < 0.05 {
            1usize
        } else {
            ((len / SAMPLE_SPACING_M).ceil() as usize).max(1)
        };
        let n_len = e.outward_xz[0].hypot(e.outward_xz[1]);
        let (nx, nz, ix, iz) = if n_len > 1e-4 {
            let ux = e.outward_xz[0] / n_len;
            let uz = e.outward_xz[1] / n_len;
            (ux, uz, -ux * EDGE_INSET_M, -uz * EDGE_INSET_M)
        } else {
            (0.0, 0.0, 0.0, 0.0)
        };
        for i in 0..count {
            let t = (i as f32 + 0.5) / count as f32;
            out.push(BorderSample {
                pos: [
                    e.a[0] + (e.b[0] - e.a[0]) * t + ix,
                    e.a[1] + (e.b[1] - e.a[1]) * t,
                    e.a[2] + (e.b[2] - e.a[2]) * t + iz,
                ],
                outward_xz: [nx, nz],
                poly_ref: e.poly_ref,
            });
        }
    }
    out
}

#[inline]
fn ceiling_y(geom: &Geometry, p: [f32; 3], max_above: f32) -> f32 {
    let top = p[1] + max_above;
    let start_y = p[1] + 0.40;
    if top <= start_y {
        return top;
    }
    geom.raycast([p[0], start_y, p[2]], [p[0], top, p[2]])
        .map_or(top, |t| start_y + (top - start_y) * t)
}

/// 3-segment capsule-clear arch matching `local_3d.rs` (ADR-0023): lift, cross, descend.
fn verify_parkour_arch(
    geom: &Geometry,
    from: [f32; 3],
    to: [f32; 3],
    apex_y: f32,
    cap: Capsule,
) -> bool {
    let lift_a = [from[0], from[1] + 0.35, from[2]];
    let lift_b = [from[0], apex_y, from[2]];
    let across_b = [to[0], apex_y, to[2]];
    let land_b = [to[0], to[1] + 0.35, to[2]];
    let mid_y = apex_y + 0.65;
    if geom
        .raycast([from[0], mid_y, from[2]], [to[0], mid_y, to[2]])
        .is_some()
        || geom
            .raycast([to[0], mid_y, to[2]], [to[0], to[1] + 0.90, to[2]])
            .is_some()
        || geom
            .raycast([from[0], from[1] + 0.90, from[2]], [from[0], mid_y, from[2]])
            .is_some()
    {
        return false;
    }
    geom.capsule_sweep(lift_a, lift_b, cap).is_none()
        && geom.capsule_sweep(lift_b, across_b, cap).is_none()
        && geom.capsule_sweep(across_b, land_b, cap).is_none()
}

/// Two-tier railing clearance (`+0.45 m`, fallback `+1.45 m`) bounded by ceiling and `max_apex_m`.
/// Returns the verified world-space `apex_y` when capsule-clear.
fn verify_two_tier_climb(
    geom: &Geometry,
    from: [f32; 3],
    to: [f32; 3],
    ceil_y: f32,
    max_apex_m: f32,
    cap: Capsule,
) -> Option<f32> {
    let ceil_cap = ceil_y - cap.height - 0.05;
    let apex1 = (to[1] + 0.45).min(ceil_cap);
    if apex1 >= to[1] + 0.10 && verify_parkour_arch(geom, from, to, apex1, cap) {
        return Some(apex1);
    }
    let apex2 = (to[1] + 1.45).min(ceil_cap).min(from[1] + max_apex_m);
    if apex2 > apex1 + 0.15 && verify_parkour_arch(geom, from, to, apex2, cap) {
        return Some(apex2);
    }
    None
}

/// Verifies a downward drop either as a walk-off (`needs_arch = false`) or railing-clearing arch
/// (`needs_arch = true`), returning `(world_apex_y, needs_arch)`.
fn verify_vertical_drop(
    geom: &Geometry,
    from: [f32; 3],
    to: [f32; 3],
    ceil_y: f32,
    cap: Capsule,
) -> Option<(f32, bool)> {
    if geom
        .raycast([to[0], from[1] + 0.90, to[2]], [to[0], to[1] + 0.90, to[2]])
        .is_some()
    {
        return None;
    }
    let ledge = [to[0], from[1], to[2]];
    let drop_a = [to[0], from[1] + 0.35, to[2]];
    let drop_b = [to[0], to[1] + 0.35, to[2]];
    if geom
        .raycast(
            [from[0], from[1] + 0.90, from[2]],
            [to[0], from[1] + 0.90, to[2]],
        )
        .is_none()
        && geom.corridor_sweep(from, ledge, cap.radius).is_none()
        && geom.capsule_sweep(drop_a, drop_b, cap).is_none()
    {
        return Some((from[1] + 0.35, false));
    }
    let ceil_cap = ceil_y - cap.height - 0.05;
    let apex = (from[1] + 1.45).min(ceil_cap);
    if apex >= from[1] + 0.35 && verify_parkour_arch(geom, from, to, apex, cap) {
        return Some((apex, true));
    }
    None
}

#[derive(Clone, Copy)]
struct VerifiedLink {
    kind: ParkourLinkKind,
    apex_y_m: f32,
    ceiling_h_m: f32,
    launch_pitch_rad: f32,
    wall_pos: Option<[f32; 3]>,
    wall_normal_xz: Option<[f32; 2]>,
}

#[inline]
fn resolve_launch_pitch(
    reach: &ReachabilityTable,
    dy: f32,
    horiz: f32,
    apex_y_m: f32,
) -> f32 {
    let margin = (apex_y_m - dy).max(0.0);
    reach
        .best_pitch_for(dy, horiz, margin)
        .or_else(|| reach.best_pitch_for(dy, horiz, 0.0))
        .unwrap_or_else(|| apex_y_m.max(dy).atan2(horiz.max(0.5)).clamp(0.0, 1.48))
}

/// Capsule-verified multi-tier `WallHopShaft` check (`+7..+22 m` vertical rise):
/// locates a solid climbable vertical wall within `<= 3.0 m` horizontally of the shaft and
/// verifies both the vertical wall-climb corridor and top mantle lip are capsule-clear.
fn verify_wall_hop_shaft(
    geom: &Geometry,
    from: [f32; 3],
    to: [f32; 3],
    dy: f32,
    horiz: f32,
    reach: &ReachabilityTable,
) -> Option<VerifiedLink> {
    if dy > WALL_HOP_SHAFT_MAX_DY_M || horiz > WALL_HOP_MAX_DXZ_M {
        return None;
    }
    let inv_h = 1.0 / horiz.max(1e-4);
    let ux = (to[0] - from[0]) * inv_h;
    let uz = (to[2] - from[2]) * inv_h;
    let px = -uz;
    let pz = ux;
    const S: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let dirs: [[f32; 2]; 8] = [
        [ux, uz],
        [px, pz],
        [-px, -pz],
        [(ux + px) * S, (uz + pz) * S],
        [(ux - px) * S, (uz - pz) * S],
        [-ux, -uz],
        [(-ux + px) * S, (-uz + pz) * S],
        [(-ux - px) * S, (-uz - pz) * S],
    ];

    let y_min = from[1] + 1.4;
    let y_max = (to[1] - 0.65).max(y_min + 0.5);
    let (sample_ys, sample_count): ([f32; 4], usize) = if dy > 14.0 {
        (
            [
                (from[1] + dy * 0.20).clamp(y_min, y_max),
                (from[1] + dy * 0.42).clamp(y_min, y_max),
                (from[1] + dy * 0.64).clamp(y_min, y_max),
                (from[1] + dy * 0.85).clamp(y_min, y_max),
            ],
            4,
        )
    } else {
        (
            [
                (from[1] + dy * 0.25).clamp(y_min, y_max),
                (from[1] + dy * 0.52).clamp(y_min, y_max),
                (from[1] + dy * 0.80).clamp(y_min, y_max),
                0.0,
            ],
            3,
        )
    };
    let ys = &sample_ys[..sample_count];
    let mid_y = ys[sample_count / 2];

    let mut anchors: [[f32; 2]; 2] = [[from[0], from[2]]; 2];
    let anchor_count = if horiz > 1.8 {
        anchors[1] = [to[0] - ux * 1.1, to[2] - uz * 1.1];
        2
    } else {
        1
    };

    for &[ax, az] in &anchors[..anchor_count] {
        for &[dx, dz] in &dirs {
            let Some((t_mid, n_mid)) = geom.raycast_normal(
                [ax, mid_y, az],
                [ax + dx * WALL_HOP_WALL_SEARCH_M, mid_y, az + dz * WALL_HOP_WALL_SEARCH_M],
            ) else {
                continue;
            };
            if n_mid[1].abs() > 0.25 {
                continue;
            }
            let n_len = n_mid[0].hypot(n_mid[2]);
            if n_len < 0.85 {
                continue;
            }
            let wn = [n_mid[0] / n_len, n_mid[2] / n_len];
            // Normal must face back toward the climber inside the shaft.
            if wn[0] * dx + wn[1] * dz > -0.5 {
                continue;
            }
            let d_ref = t_mid * WALL_HOP_WALL_SEARCH_M;
            let mut d_min = d_ref;
            let mut continuous = true;
            for &sy in ys {
                if (sy - mid_y).abs() < 1e-3 {
                    continue;
                }
                let Some((tk, nk)) = geom.raycast_normal(
                    [ax, sy, az],
                    [ax + dx * WALL_HOP_WALL_SEARCH_M, sy, az + dz * WALL_HOP_WALL_SEARCH_M],
                ) else {
                    continuous = false;
                    break;
                };
                let nk_len = nk[0].hypot(nk[2]);
                if nk[1].abs() > 0.25 || nk_len < 0.85 {
                    continuous = false;
                    break;
                }
                let wnk = [nk[0] / nk_len, nk[2] / nk_len];
                let dk = tk * WALL_HOP_WALL_SEARCH_M;
                if wnk[0] * wn[0] + wnk[1] * wn[1] < 0.70 || (dk - d_ref).abs() > 1.20 {
                    continuous = false;
                    break;
                }
                d_min = d_min.min(dk);
            }
            if !continuous {
                continue;
            }

            let wall_x = ax + dx * d_min;
            let wall_z = az + dz * d_min;
            let wall_pos = [wall_x, from[1] + 0.5 * dy, wall_z];
            let col_x = wall_x + wn[0] * WALL_HOP_STANDOFF_M;
            let col_z = wall_z + wn[1] * WALL_HOP_STANDOFF_M;

            // Keep wall climb column within realistic BulletJump launch and top-mantle reach.
            if dxz(from, [col_x, from[1], col_z]) > 4.5 || dxz([col_x, to[1], col_z], to) > 3.5 {
                continue;
            }

            let ceil_y = ceiling_y(geom, [col_x, from[1], col_z], dy + 3.5);
            let ceil_cap = ceil_y - AIRBORNE_LINK_CAP.height - 0.05;
            if ceil_cap < to[1] + 0.10 {
                continue;
            }

            let apex1 = (to[1] + 0.45).min(ceil_cap);
            let apex2 = (to[1] + 1.45).min(ceil_cap);
            let mut verified_apex: Option<f32> = None;
            for apex_y in [apex1, apex2] {
                if apex_y < to[1] + 0.10 {
                    continue;
                }
                if verified_apex.is_some() {
                    break;
                }
                let start_air = [from[0], from[1] + 0.35, from[2]];
                let col_bot = [
                    col_x,
                    (from[1] + 1.40).min(apex_y - 0.40).max(from[1] + 0.35),
                    col_z,
                ];
                let col_top = [col_x, apex_y, col_z];
                let land_top = [to[0], apex_y, to[2]];
                let land_bot = [to[0], to[1] + 0.35, to[2]];
                let mid_y_top = apex_y + 0.65;

                let clear = geom
                    .raycast([col_x, from[1] + 0.90, col_z], [col_x, mid_y_top, col_z])
                    .is_none()
                    && geom
                        .raycast([col_x, mid_y_top, col_z], [to[0], mid_y_top, to[2]])
                        .is_none()
                    && geom
                        .raycast([to[0], mid_y_top, to[2]], [to[0], to[1] + 0.90, to[2]])
                        .is_none()
                    && geom
                        .capsule_sweep(start_air, col_bot, AIRBORNE_LINK_CAP)
                        .is_none()
                    && geom
                        .capsule_sweep(col_bot, col_top, AIRBORNE_LINK_CAP)
                        .is_none()
                    && geom
                        .capsule_sweep(col_top, land_top, AIRBORNE_LINK_CAP)
                        .is_none()
                    && geom
                        .capsule_sweep(land_top, land_bot, AIRBORNE_LINK_CAP)
                        .is_none();
                if clear {
                    verified_apex = Some(apex_y);
                }
            }

            if let Some(apex_y) = verified_apex {
                let apex_y_m = (apex_y - from[1]).max(dy + 0.10);
                let wall_horiz = dxz(from, wall_pos).max(0.5);
                let pitch_dy = reach.max_climb_y().min(DY_MAX - 0.5).max(1.0);
                let launch_pitch_rad = reach
                    .best_pitch_for(pitch_dy, wall_horiz, 0.0)
                    .unwrap_or_else(|| dy.atan2(wall_horiz))
                    .clamp(0.75, 1.48);
                return Some(VerifiedLink {
                    kind: ParkourLinkKind::WallHopShaft,
                    apex_y_m,
                    ceiling_h_m: (ceil_y - from[1]).max(0.0),
                    launch_pitch_rad,
                    wall_pos: Some(wall_pos),
                    wall_normal_xz: Some(wn),
                });
            }
        }
    }

    None
}

fn classify_and_verify(
    geom: &Geometry,
    from: [f32; 3],
    to: [f32; 3],
    dy: f32,
    horiz: f32,
    reach: &ReachabilityTable,
    max_flight_shaft_dy_m: f32,
) -> Option<VerifiedLink> {
    let parkour_climb_cap = reach.max_climb_y().min(DY_MAX);

    if dy > STEP_UP_THRESHOLD_M {
        if dy <= parkour_climb_cap {
            if let Some(entry) = reach.lookup(dy, horiz) {
                let tier2 = reach.lookup(dy + 1.45, horiz);
                let max_apex_m = tier2
                    .map_or(entry.apex_y_m, |e| e.apex_y_m.max(dy + 1.45))
                    .min(reach.max_climb_y());
                let ceil_y = ceiling_y(geom, from, (parkour_climb_cap + 2.5).max(8.0));
                if let Some(apex_y) =
                    verify_two_tier_climb(geom, from, to, ceil_y, max_apex_m, AIRBORNE_LINK_CAP)
                {
                    let apex_y_m = (apex_y - from[1]).max(dy + 0.10);
                    return Some(VerifiedLink {
                        kind: ParkourLinkKind::Climb,
                        apex_y_m,
                        ceiling_h_m: (ceil_y - from[1]).max(0.0),
                        launch_pitch_rad: resolve_launch_pitch(reach, dy, horiz, apex_y_m),
                        wall_pos: None,
                        wall_normal_xz: None,
                    });
                }
            }
        }
        let shaft_min_dy = parkour_climb_cap.min(WALL_HOP_SHAFT_MIN_DY_M);
        if dy >= shaft_min_dy && dy <= WALL_HOP_SHAFT_MAX_DY_M.min(max_flight_shaft_dy_m) {
            if let Some(shaft) = verify_wall_hop_shaft(geom, from, to, dy, horiz, reach) {
                return Some(shaft);
            }
        }
        if dy > parkour_climb_cap && dy <= max_flight_shaft_dy_m {
            let ceil_y = ceiling_y(geom, from, dy + 3.5);
            let apex_y = verify_two_tier_climb(
                geom,
                from,
                to,
                ceil_y,
                dy + 2.0,
                AIRBORNE_LINK_CAP,
            )?;
            let apex_y_m = (apex_y - from[1]).max(dy + 0.10);
            return Some(VerifiedLink {
                kind: ParkourLinkKind::HighClimbOrFlight,
                apex_y_m,
                ceiling_h_m: (ceil_y - from[1]).max(0.0),
                launch_pitch_rad: dy.atan2(horiz.max(0.5)).clamp(0.0, 1.48),
                wall_pos: None,
                wall_normal_xz: None,
            });
        }
        return None;
    }

    if dy < -STEP_UP_THRESHOLD_M {
        let ceil_y = ceiling_y(geom, from, 8.0);
        let (apex_y, needs_arch) = verify_vertical_drop(geom, from, to, ceil_y, AIRBORNE_LINK_CAP)?;
        let apex_y_m = (apex_y - from[1]).max(0.35);
        let launch_pitch_rad = if needs_arch {
            resolve_launch_pitch(reach, 0.0, horiz, apex_y_m)
        } else {
            0.0
        };
        return Some(VerifiedLink {
            kind: ParkourLinkKind::Drop,
            apex_y_m,
            ceiling_h_m: (ceil_y - from[1]).max(0.0),
            launch_pitch_rad,
            wall_pos: None,
            wall_normal_xz: None,
        });
    }

    // Same-elevation (`|dy| <= 1.2 m`): Vault over low barrier (`<= 4.5 m`) or GapLeap over chasm.
    reach.lookup(dy, horiz)?;
    let base_y = from[1].max(to[1]);
    let min_y = from[1].min(to[1]);
    let waist_a = [from[0], from[1] + 0.90, from[2]];
    let waist_b = [to[0], to[1] + 0.90, to[2]];
    let ceil_y = ceiling_y(geom, from, (MAX_VAULT_WALL_M + 2.5).max(8.0));
    let ceil_cap = ceil_y - AIRBORNE_LINK_CAP.height - 0.05;

    if let Some(t_hit) = geom.raycast(waist_a, waist_b) {
        let ux = (to[0] - from[0]) / horiz;
        let uz = (to[2] - from[2]) / horiz;
        let hx = waist_a[0] + (waist_b[0] - waist_a[0]) * t_hit + ux * 0.15;
        let hz = waist_a[2] + (waist_b[2] - waist_a[2]) * t_hit + uz * 0.15;
        let probe_top = base_y + MAX_VAULT_WALL_M + 0.30;
        let probe_bot = base_y + 0.20;
        let td = geom.raycast([hx, probe_top, hz], [hx, probe_bot, hz])?;
        if td <= 1e-4 {
            return None;
        }
        let bar_top = probe_top + (probe_bot - probe_top) * td;
        if bar_top > base_y + MAX_VAULT_WALL_M {
            return None;
        }
        let apex_y = (bar_top + 0.45).min(ceil_cap);
        if apex_y < bar_top + 0.10 || apex_y - from[1] > reach.max_climb_y() {
            return None;
        }
        if !verify_parkour_arch(geom, from, to, apex_y, AIRBORNE_LINK_CAP) {
            return None;
        }
        let apex_y_m = (apex_y - from[1]).max(0.10);
        return Some(VerifiedLink {
            kind: ParkourLinkKind::Vault,
            apex_y_m,
            ceiling_h_m: (ceil_y - from[1]).max(0.0),
            launch_pitch_rad: resolve_launch_pitch(reach, dy, horiz, apex_y_m),
            wall_pos: None,
            wall_normal_xz: None,
        });
    }

    if horiz < GAP_LEAP_MIN_DXZ_M {
        return None;
    }
    let mid_x = 0.5 * (from[0] + to[0]);
    let mid_z = 0.5 * (from[2] + to[2]);
    // Must actually cross an open gap/chasm (no floor within 1.5 m below midpoint).
    if geom
        .raycast([mid_x, base_y + 0.40, mid_z], [mid_x, min_y - 1.50, mid_z])
        .is_some()
    {
        return None;
    }
    let apex_y = (base_y + 0.55).min(ceil_cap);
    if apex_y < base_y + 0.10 {
        return None;
    }
    if !verify_parkour_arch(geom, from, to, apex_y, AIRBORNE_LINK_CAP) {
        return None;
    }
    let apex_y_m = (apex_y - from[1]).max(0.10);
    Some(VerifiedLink {
        kind: ParkourLinkKind::GapLeap,
        apex_y_m,
        ceiling_h_m: (ceil_y - from[1]).max(0.0),
        launch_pitch_rad: resolve_launch_pitch(reach, dy, horiz, apex_y_m),
        wall_pos: None,
        wall_normal_xz: None,
    })
}

#[inline]
fn quant_cm(v: f32) -> i32 {
    (v * 100.0).round() as i32
}

fn stable_link_id(start: [f32; 3], end: [f32; 3], kind: ParkourLinkKind) -> u32 {
    let mut h: u32 = 2_166_136_261;
    let mut mix = |bytes: [u8; 4]| {
        for b in bytes {
            h ^= b as u32;
            h = h.wrapping_mul(16_777_619);
        }
    };
    for v in start {
        mix(quant_cm(v).to_le_bytes());
    }
    for v in end {
        mix(quant_cm(v).to_le_bytes());
    }
    h ^= kind as u32;
    h = h.wrapping_mul(16_777_619);
    if h == 0 { 1 } else { h }
}

pub fn generate_parkour_links(
    geom: &Geometry,
    borders: &[BorderEdge],
    neighbor_borders: &[BorderEdge],
    reach: &ReachabilityTable,
    max_flight_shaft_dy_m: f32,
) -> Vec<ParkourLinkSpec> {
    let primary = sample_borders(borders);
    if primary.is_empty() {
        return Vec::new();
    }
    let mut targets = primary.clone();
    targets.extend(sample_borders(neighbor_borders));

    // 2D XZ spatial grid over targets to avoid O(N^2) pair scans across 9 tiles.
    let cell_of = |p: [f32; 3]| -> (i32, i32) {
        (
            (p[0] / GRID_CELL_M).floor() as i32,
            (p[2] / GRID_CELL_M).floor() as i32,
        )
    };
    let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::with_capacity(targets.len());
    for (idx, t) in targets.iter().enumerate() {
        grid.entry(cell_of(t.pos)).or_default().push(idx);
    }
    let cell_r = (MAX_DXZ_M / GRID_CELL_M).ceil() as i32;

    let mut candidates: Vec<ParkourLinkSpec> = Vec::new();
    for src in &primary {
        let (cx, cz) = cell_of(src.pos);
        for gx in (cx - cell_r)..=(cx + cell_r) {
            for gz in (cz - cell_r)..=(cz + cell_r) {
                let Some(bucket) = grid.get(&(gx, gz)) else {
                    continue;
                };
                for &t_idx in bucket {
                    let dst = &targets[t_idx];
                    if src.poly_ref != 0 && src.poly_ref == dst.poly_ref {
                        continue;
                    }
                    let dy = dst.pos[1] - src.pos[1];
                    if dy < MIN_DROP_DY_M || dy > max_flight_shaft_dy_m {
                        continue;
                    }
                    let horiz = dxz(src.pos, dst.pos);
                    if horiz < MIN_DXZ_M || horiz > MAX_DXZ_M {
                        continue;
                    }
                    // Skip pairs shooting backward into the source polygon interior.
                    let n_len2 =
                        src.outward_xz[0] * src.outward_xz[0] + src.outward_xz[1] * src.outward_xz[1];
                    if n_len2 > 0.25 {
                        let dot = ((dst.pos[0] - src.pos[0]) * src.outward_xz[0]
                            + (dst.pos[2] - src.pos[2]) * src.outward_xz[1])
                            / horiz;
                        if dot < -0.25 {
                            continue;
                        }
                    }
                    let Some(ver) = classify_and_verify(
                        geom,
                        src.pos,
                        dst.pos,
                        dy,
                        horiz,
                        reach,
                        max_flight_shaft_dy_m,
                    ) else {
                        continue;
                    };
                    candidates.push(ParkourLinkSpec {
                        start: src.pos,
                        end: dst.pos,
                        dy,
                        dxz: horiz,
                        kind: ver.kind,
                        bidirectional: false,
                        user_id: 0,
                        apex_y_m: ver.apex_y_m,
                        ceiling_h_m: ver.ceiling_h_m,
                        launch_pitch_rad: ver.launch_pitch_rad,
                        wall_pos: ver.wall_pos,
                        wall_normal_xz: ver.wall_normal_xz,
                    });
                }
            }
        }
    }

    // Probe outward from every border edge straight down onto interior lower floors
    // (floor openings, hatches, stairwells, and open balconies above wide room interiors
    // that have no lower BorderEdge directly beneath the opening).
    let max_probe_drop = max_flight_shaft_dy_m.max(-MIN_DROP_DY_M);
    for src in &primary {
        let n_len2 = src.outward_xz[0] * src.outward_xz[0] + src.outward_xz[1] * src.outward_xz[1];
        if n_len2 < 0.25 {
            continue;
        }
        for &offset in &[0.85f32, 1.45] {
            let px = src.pos[0] + src.outward_xz[0] * offset;
            let pz = src.pos[2] + src.outward_xz[1] * offset;
            let top_y = src.pos[1] + 0.35;
            let bot_y = src.pos[1] - max_probe_drop;
            let Some((t, n)) = geom.raycast_normal([px, top_y, pz], [px, bot_y, pz]) else {
                continue;
            };
            if n[1] < 0.55 {
                continue;
            }
            let drop_y = top_y + (bot_y - top_y) * t;
            let dy = drop_y - src.pos[1];
            if !((-max_probe_drop)..=-STEP_UP_THRESHOLD_M).contains(&dy) {
                continue;
            }
            let dst = [px, drop_y, pz];
            let ceil_y = ceiling_y(geom, src.pos, 8.0);
            let Some((drop_apex_y, drop_needs_arch)) =
                verify_vertical_drop(geom, src.pos, dst, ceil_y, AIRBORNE_LINK_CAP)
            else {
                continue;
            };
            let drop_apex_m = (drop_apex_y - src.pos[1]).max(0.35);
            let drop_pitch = if drop_needs_arch {
                resolve_launch_pitch(reach, 0.0, offset, drop_apex_m)
            } else {
                0.0
            };
            candidates.push(ParkourLinkSpec {
                start: src.pos,
                end: dst,
                dy,
                dxz: offset,
                kind: ParkourLinkKind::Drop,
                bidirectional: false,
                user_id: 0,
                apex_y_m: drop_apex_m,
                ceiling_h_m: (ceil_y - src.pos[1]).max(0.0),
                launch_pitch_rad: drop_pitch,
                wall_pos: None,
                wall_normal_xz: None,
            });
            // Also emit the reverse Climb from the lower interior floor back up through the opening
            // when physically reachable & clear, so vertical hatches/stairwells work both ways.
            if let Some(climb) = classify_and_verify(
                geom,
                dst,
                src.pos,
                -dy,
                offset,
                reach,
                max_flight_shaft_dy_m,
            ) {
                candidates.push(ParkourLinkSpec {
                    start: dst,
                    end: src.pos,
                    dy: -dy,
                    dxz: offset,
                    kind: climb.kind,
                    bidirectional: false,
                    user_id: 0,
                    apex_y_m: climb.apex_y_m,
                    ceiling_h_m: climb.ceiling_h_m,
                    launch_pitch_rad: climb.launch_pitch_rad,
                    wall_pos: climb.wall_pos,
                    wall_normal_xz: climb.wall_normal_xz,
                });
            }
            break;
        }
    }

    // Sort deterministically: prefer shorter horizontal span first so perpendicular links win dedup.
    candidates.sort_by(|a, b| {
        (a.kind as u8)
            .cmp(&(b.kind as u8))
            .then_with(|| a.dxz.total_cmp(&b.dxz))
            .then_with(|| quant_cm(a.start[0]).cmp(&quant_cm(b.start[0])))
            .then_with(|| quant_cm(a.start[1]).cmp(&quant_cm(b.start[1])))
            .then_with(|| quant_cm(a.start[2]).cmp(&quant_cm(b.start[2])))
            .then_with(|| quant_cm(a.end[0]).cmp(&quant_cm(b.end[0])))
            .then_with(|| quant_cm(a.end[1]).cmp(&quant_cm(b.end[1])))
            .then_with(|| quant_cm(a.end[2]).cmp(&quant_cm(b.end[2])))
    });

    let mut out: Vec<ParkourLinkSpec> = Vec::new();
    let mut used_ids: HashSet<u32> = HashSet::new();
    for mut cand in candidates {
        let c_ux = (cand.end[0] - cand.start[0]) / cand.dxz.max(1e-4);
        let c_uz = (cand.end[2] - cand.start[2]) / cand.dxz.max(1e-4);
        let duplicate = out.iter().any(|kept| {
            if kept.kind != cand.kind || d3(kept.start, cand.start) >= DEDUP_RADIUS_M {
                return false;
            }
            if d3(kept.end, cand.end) < DEDUP_RADIUS_M {
                return true;
            }
            // Suppress redundant diagonal fan-out from the same start cluster toward the same ledge.
            let k_ux = (kept.end[0] - kept.start[0]) / kept.dxz.max(1e-4);
            let k_uz = (kept.end[2] - kept.start[2]) / kept.dxz.max(1e-4);
            (kept.dy - cand.dy).abs() < 1.5 && (k_ux * c_ux + k_uz * c_uz) > 0.25
        });
        if duplicate {
            continue;
        }
        let mut id = stable_link_id(cand.start, cand.end, cand.kind);
        while !used_ids.insert(id) {
            id = id.wrapping_add(1);
            if id == 0 {
                id = 1;
            }
        }
        cand.user_id = id;
        out.push(cand);
    }

    out
}

pub fn price_parkour_link(
    spec: &ParkourLinkSpec,
    reach: &ReachabilityTable,
) -> Option<f32> {
    let (flight_speed, has_void_sling) = aerial_caps(reach);
    match spec.kind {
        ParkourLinkKind::HighClimbOrFlight => {
            price_aerial(spec.dy, spec.dxz, flight_speed, has_void_sling)
        }
        ParkourLinkKind::WallHopShaft => {
            let climb_h = spec.dy.max(0.0);
            let spd_scale = reach.capabilities().speed_scale.clamp(0.7, 2.5);
            let t_wall_hop = climb_h / (5.5 * spd_scale.min(1.35)) + 0.6 + spec.dxz * 0.04;
            if let Some(t_air) = price_aerial(spec.dy, spec.dxz, flight_speed, has_void_sling) {
                Some(t_wall_hop.min(t_air))
            } else {
                Some(t_wall_hop)
            }
        }
        ParkourLinkKind::Drop => {
            let drop_h = (-spec.dy).max(0.0);
            let t_drop = spec.dxz / reach.ground_speed_eff().max(4.0)
                + (2.0 * drop_h / 19.6).sqrt()
                + 0.15;
            if let Some(t_air) = price_aerial(spec.dy, spec.dxz, flight_speed, has_void_sling) {
                Some(t_drop.min(t_air))
            } else {
                Some(t_drop)
            }
        }
        ParkourLinkKind::Climb | ParkourLinkKind::Vault | ParkourLinkKind::GapLeap => {
            if let Some(e) = reach.lookup(spec.dy, spec.dxz) {
                Some(e.min_time_s + combo_risk_margin_s(e.combo))
            } else if spec.kind == ParkourLinkKind::Climb && spec.dy > DY_MAX {
                price_aerial(spec.dy, spec.dxz, flight_speed, has_void_sling)
            } else {
                None
            }
        }
    }
}

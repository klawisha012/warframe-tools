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
const MIN_DROP_DY_M: f32 = -16.0;
const STEP_UP_THRESHOLD_M: f32 = 1.2;
const GAP_LEAP_MIN_DXZ_M: f32 = 2.0;
const MAX_VAULT_WALL_M: f32 = 4.5;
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
fn verify_two_tier_climb(
    geom: &Geometry,
    from: [f32; 3],
    to: [f32; 3],
    ceil_y: f32,
    max_apex_m: f32,
    cap: Capsule,
) -> bool {
    let ceil_cap = ceil_y - cap.height - 0.05;
    let apex1 = (to[1] + 0.45).min(ceil_cap);
    if apex1 >= to[1] + 0.10 && verify_parkour_arch(geom, from, to, apex1, cap) {
        return true;
    }
    let apex2 = (to[1] + 1.45).min(ceil_cap).min(from[1] + max_apex_m);
    apex2 > apex1 + 0.15 && verify_parkour_arch(geom, from, to, apex2, cap)
}

fn verify_vertical_drop(
    geom: &Geometry,
    from: [f32; 3],
    to: [f32; 3],
    ceil_y: f32,
    cap: Capsule,
) -> bool {
    if geom
        .raycast([to[0], from[1] + 0.90, to[2]], [to[0], to[1] + 0.90, to[2]])
        .is_some()
    {
        return false;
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
        return true;
    }
    let ceil_cap = ceil_y - cap.height - 0.05;
    let apex = (from[1] + 1.45).min(ceil_cap);
    apex >= from[1] + 0.35 && verify_parkour_arch(geom, from, to, apex, cap)
}

fn classify_and_verify(
    geom: &Geometry,
    from: [f32; 3],
    to: [f32; 3],
    dy: f32,
    horiz: f32,
    reach: &ReachabilityTable,
    max_flight_shaft_dy_m: f32,
) -> Option<ParkourLinkKind> {
    let parkour_climb_cap = reach.max_climb_y().min(DY_MAX);

    if dy > STEP_UP_THRESHOLD_M {
        if dy <= parkour_climb_cap {
            let entry = reach.lookup(dy, horiz)?;
            let tier2 = reach.lookup(dy + 1.45, horiz);
            let max_apex_m = tier2
                .map_or(entry.apex_y_m, |e| e.apex_y_m.max(dy + 1.45))
                .min(reach.max_climb_y());
            let ceil_y = ceiling_y(geom, from, parkour_climb_cap + 2.5);
            return verify_two_tier_climb(geom, from, to, ceil_y, max_apex_m, AIRBORNE_LINK_CAP)
                .then_some(ParkourLinkKind::Climb);
        }
        if dy <= max_flight_shaft_dy_m {
            let ceil_y = ceiling_y(geom, from, dy + 3.0);
            return verify_two_tier_climb(
                geom,
                from,
                to,
                ceil_y,
                dy + 2.0,
                AIRBORNE_LINK_CAP,
            )
            .then_some(ParkourLinkKind::HighClimbOrFlight);
        }
        return None;
    }

    if dy < -STEP_UP_THRESHOLD_M {
        let ceil_y = ceiling_y(geom, from, 3.0);
        return verify_vertical_drop(geom, from, to, ceil_y, AIRBORNE_LINK_CAP)
            .then_some(ParkourLinkKind::Drop);
    }

    // Same-elevation (`|dy| <= 1.2 m`): Vault over low barrier (`<= 4.5 m`) or GapLeap over chasm.
    reach.lookup(dy, horiz)?;
    let base_y = from[1].max(to[1]);
    let min_y = from[1].min(to[1]);
    let waist_a = [from[0], from[1] + 0.90, from[2]];
    let waist_b = [to[0], to[1] + 0.90, to[2]];
    let ceil_y = ceiling_y(geom, from, MAX_VAULT_WALL_M + 2.5);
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
        return verify_parkour_arch(geom, from, to, apex_y, AIRBORNE_LINK_CAP)
            .then_some(ParkourLinkKind::Vault);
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
    verify_parkour_arch(geom, from, to, apex_y, AIRBORNE_LINK_CAP)
        .then_some(ParkourLinkKind::GapLeap)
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
                    let Some(kind) = classify_and_verify(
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
                        kind,
                        bidirectional: false,
                        user_id: 0,
                    });
                }
            }
        }
    }

    // Probe outward from every border edge straight down onto interior lower floors
    // (floor openings, hatches, stairwells, and open balconies above wide room interiors
    // that have no lower BorderEdge directly beneath the opening).
    for src in &primary {
        let n_len2 = src.outward_xz[0] * src.outward_xz[0] + src.outward_xz[1] * src.outward_xz[1];
        if n_len2 < 0.25 {
            continue;
        }
        for &offset in &[0.85f32, 1.45] {
            let px = src.pos[0] + src.outward_xz[0] * offset;
            let pz = src.pos[2] + src.outward_xz[1] * offset;
            let top_y = src.pos[1] + 0.35;
            let bot_y = src.pos[1] + MIN_DROP_DY_M;
            let Some((t, n)) = geom.raycast_normal([px, top_y, pz], [px, bot_y, pz]) else {
                continue;
            };
            if n[1] < 0.55 {
                continue;
            }
            let drop_y = top_y + (bot_y - top_y) * t;
            let dy = drop_y - src.pos[1];
            if !(MIN_DROP_DY_M..=-STEP_UP_THRESHOLD_M).contains(&dy) {
                continue;
            }
            let dst = [px, drop_y, pz];
            let ceil_y = ceiling_y(geom, src.pos, 3.0);
            if !verify_vertical_drop(geom, src.pos, dst, ceil_y, AIRBORNE_LINK_CAP) {
                continue;
            }
            candidates.push(ParkourLinkSpec {
                start: src.pos,
                end: dst,
                dy,
                dxz: offset,
                kind: ParkourLinkKind::Drop,
                bidirectional: false,
                user_id: 0,
            });
            // Also emit the reverse Climb from the lower interior floor back up through the opening
            // when physically reachable & clear, so vertical hatches/stairwells work both ways.
            if let Some(climb_kind) = classify_and_verify(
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
                    kind: climb_kind,
                    bidirectional: false,
                    user_id: 0,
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

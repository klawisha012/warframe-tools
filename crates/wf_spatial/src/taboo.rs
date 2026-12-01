//! Oriented 3D `TabooMemory` & pre-landing `Respawn Pit` guard seam (owned by Ticket #62).

use serde::{Deserialize, Serialize};

use crate::dxz;
use crate::navmesh::Nav;
use crate::physx::Geometry;
use crate::telemetry::ArcProbe;

pub const BASE_TABOO_RADIUS_M: f32 = 2.8;
pub const RADIUS_GROWTH_PER_STRIKE_M: f32 = 2.2;
pub const MAX_TABOO_RADIUS_M: f32 = 6.8;
pub const DEFAULT_TABOO_TTL_S: f32 = 25.0;
pub const DEFAULT_TABOO_HALF_HEIGHT_M: f32 = 1.6;
pub const BASE_PORTAL_EDGE_PENALTY: f32 = 160.0;
pub const DEFAULT_MAX_DROP_M: f32 = 6.0;
pub const TABOO_ARC_PROBE_PREFIX: &str = "taboo";

#[inline]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn norm3_or_z(v: [f32; 3]) -> [f32; 3] {
    let len = dot3(v, v).sqrt();
    if len > 1e-5 && len.is_finite() {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 0.0, 1.0]
    }
}

#[inline]
fn same_portal_edge(a: Option<(usize, usize)>, b: Option<(usize, usize)>) -> bool {
    match (a, b) {
        (Some((u0, v0)), Some((u1, v1))) => (u0 == u1 && v0 == v1) || (u0 == v1 && v0 == u1),
        _ => false,
    }
}

/// Exact segment vs finite vertical cylinder `[center.y - half_h, center.y + half_h]`, radius `r`.
pub fn seg_hits_cylinder(a: [f32; 3], b: [f32; 3], center: [f32; 3], r: f32, half_h: f32) -> bool {
    let y_lo = center[1] - half_h;
    let y_hi = center[1] + half_h;
    let dy = b[1] - a[1];
    let (t0, t1) = if dy.abs() < 1e-6 {
        if a[1] < y_lo || a[1] > y_hi {
            return false;
        }
        (0.0f32, 1.0f32)
    } else {
        let inv = 1.0 / dy;
        let ta = (y_lo - a[1]) * inv;
        let tb = (y_hi - a[1]) * inv;
        let lo = ta.min(tb).max(0.0);
        let hi = ta.max(tb).min(1.0);
        if lo > hi {
            return false;
        }
        (lo, hi)
    };
    let dx = b[0] - a[0];
    let dz = b[2] - a[2];
    let ox = a[0] - center[0];
    let oz = a[2] - center[2];
    let l2 = dx * dx + dz * dz;
    let t_best = if l2 > 1e-8 {
        (-(ox * dx + oz * dz) / l2).clamp(t0, t1)
    } else {
        t0
    };
    let px = ox + dx * t_best;
    let pz = oz + dz * t_best;
    px * px + pz * pz <= r * r
}

#[inline]
fn point_in_aabb(p: [f32; 3], lo: [f32; 3], hi: [f32; 3]) -> bool {
    p[0] >= lo[0]
        && p[0] <= hi[0]
        && p[1] >= lo[1]
        && p[1] <= hi[1]
        && p[2] >= lo[2]
        && p[2] <= hi[2]
}

pub fn seg_hits_aabb(a: [f32; 3], b: [f32; 3], lo: [f32; 3], hi: [f32; 3]) -> bool {
    if point_in_aabb(a, lo, hi) || point_in_aabb(b, lo, hi) {
        return true;
    }
    let mut tmin = 0.0f32;
    let mut tmax = 1.0f32;
    for k in 0..3 {
        let d = b[k] - a[k];
        if d.abs() < 1e-7 {
            if a[k] < lo[k] || a[k] > hi[k] {
                return false;
            }
        } else {
            let inv = 1.0 / d;
            let mut t1 = (lo[k] - a[k]) * inv;
            let mut t2 = (hi[k] - a[k]) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return false;
            }
        }
    }
    true
}

/// Oriented 3D taboo exclusion cylinder recorded at a stall hotspot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabooVolume {
    pub center: [f32; 3],
    pub forward_dir: [f32; 3],
    pub radius_m: f32,
    pub half_height_m: f32,
    pub created_at_s: f64,
    pub ttl_s: f32,
    pub strikes: u8,
    pub portal_edge: Option<(usize, usize)>,
}

pub type TabooEntry = TabooVolume;

impl TabooVolume {
    pub fn new(
        center: [f32; 3],
        forward_dir: [f32; 3],
        created_at_s: f64,
        portal_edge: Option<(usize, usize)>,
    ) -> Self {
        Self {
            center,
            forward_dir: norm3_or_z(forward_dir),
            radius_m: BASE_TABOO_RADIUS_M,
            half_height_m: DEFAULT_TABOO_HALF_HEIGHT_M,
            created_at_s,
            ttl_s: DEFAULT_TABOO_TTL_S,
            strikes: 1,
            portal_edge,
        }
    }

    #[inline]
    pub fn is_active_at(&self, now_s: f64) -> bool {
        now_s < self.created_at_s + self.ttl_s.max(0.0) as f64
    }

    #[inline]
    pub fn remaining_ttl_s(&self, now_s: f64) -> f32 {
        ((self.created_at_s + self.ttl_s.max(0.0) as f64) - now_s).max(0.0) as f32
    }

    #[inline]
    pub fn contains_point(&self, p: [f32; 3]) -> bool {
        dxz(p, self.center) <= self.radius_m && (p[1] - self.center[1]).abs() <= self.half_height_m
    }

    #[inline]
    pub fn escalated_penalty(&self) -> f32 {
        let s = self.strikes.max(1) as f32;
        BASE_PORTAL_EDGE_PENALTY * s * s
    }
}

/// Serializable snapshot of an active `TabooVolume` for 2D/3D `wf-replay` rendering.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabooZoneRender {
    pub center: [f32; 3],
    pub forward_dir: [f32; 3],
    pub radius_m: f32,
    pub half_height_m: f32,
    pub remaining_ttl_s: f32,
    pub strikes: u8,
    pub portal_edge: Option<(usize, usize)>,
}

impl TabooZoneRender {
    pub fn to_arc_probe(&self) -> ArcProbe {
        let dir = norm3_or_z(self.forward_dir);
        let r = self.radius_m.max(0.5);
        let edge_tag = match self.portal_edge {
            Some((u, v)) => format!("{u}-{v}"),
            None => "none".to_owned(),
        };
        let tip = [
            self.center[0] + dir[0] * r,
            self.center[1] + dir[1] * r,
            self.center[2] + dir[2] * r,
        ];
        ArcProbe {
            kind: format!(
                "{TABOO_ARC_PROBE_PREFIX}:r={:.3},hh={:.3},ttl={:.2},s={},e={edge_tag}",
                r, self.half_height_m, self.remaining_ttl_s, self.strikes
            ),
            points: vec![self.center, tip],
            clear: false,
            hit_pos: Some(self.center),
        }
    }

    pub fn from_arc_probe(probe: &ArcProbe) -> Option<Self> {
        let rest = probe.kind.strip_prefix(TABOO_ARC_PROBE_PREFIX)?;
        if !rest.is_empty() && !rest.starts_with(':') {
            return None;
        }
        let center = probe.points.first().copied().or(probe.hit_pos)?;
        let mut radius_m = BASE_TABOO_RADIUS_M;
        let mut half_height_m = DEFAULT_TABOO_HALF_HEIGHT_M;
        let mut remaining_ttl_s = DEFAULT_TABOO_TTL_S;
        let mut strikes = 1u8;
        let mut portal_edge = None;

        if let Some(kv_list) = rest.strip_prefix(':') {
            for kv in kv_list.split(',') {
                let Some((k, v)) = kv.split_once('=') else { continue };
                match k {
                    "r" => {
                        if let Ok(val) = v.parse::<f32>() {
                            radius_m = val.max(0.2);
                        }
                    }
                    "hh" => {
                        if let Ok(val) = v.parse::<f32>() {
                            half_height_m = val.max(0.2);
                        }
                    }
                    "ttl" => {
                        if let Ok(val) = v.parse::<f32>() {
                            remaining_ttl_s = val.max(0.0);
                        }
                    }
                    "s" => {
                        if let Ok(val) = v.parse::<u8>() {
                            strikes = val.max(1);
                        }
                    }
                    "e" if v != "none" => {
                        if let Some((u, w)) = v.split_once('-') {
                            if let (Ok(ui), Ok(wi)) = (u.parse::<usize>(), w.parse::<usize>()) {
                                portal_edge = Some((ui, wi));
                            }
                        }
                    }
                    _ => {}
                }
            }
        } else if let Some(&tip) = probe.points.get(1) {
            let d = ((tip[0] - center[0]).powi(2)
                + (tip[1] - center[1]).powi(2)
                + (tip[2] - center[2]).powi(2))
            .sqrt();
            if d > 0.2 {
                radius_m = d;
            }
        }

        let forward_dir = probe
            .points
            .get(1)
            .map(|&tip| norm3_or_z([tip[0] - center[0], tip[1] - center[1], tip[2] - center[2]]))
            .unwrap_or([0.0, 0.0, 1.0]);

        Some(Self {
            center,
            forward_dir,
            radius_m,
            half_height_m,
            remaining_ttl_s,
            strikes,
            portal_edge,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LandingTargetKind {
    #[default]
    Standard,
    ElevatorShaft,
    ExtractionPad,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LandingReject {
    RespawnPit,
    Floorless,
}

/// Oriented 3D taboo memory tracking stall hotspots, escalating radii, and penalized portal edges.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TabooMemory {
    entries: Vec<TabooVolume>,
}

impl TabooMemory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn prune_expired(&mut self, now_s: f64) {
        self.entries.retain(|e| e.is_active_at(now_s));
    }

    pub fn active_entries(&self, now_s: f64) -> impl Iterator<Item = &TabooVolume> {
        self.entries.iter().filter(move |e| e.is_active_at(now_s))
    }

    pub fn len_active(&self, now_s: f64) -> usize {
        self.active_entries(now_s).count()
    }

    /// Records a stall at `center` along `forward_dir`, merging & escalating if an active volume overlaps.
    pub fn record_stall(
        &mut self,
        center: [f32; 3],
        forward_dir: [f32; 3],
        portal_edge: Option<(usize, usize)>,
        now_s: f64,
    ) -> &TabooVolume {
        self.prune_expired(now_s);
        let dir = norm3_or_z(forward_dir);
        let existing_idx = self.entries.iter().position(|e| {
            let near_spot = dxz(center, e.center) <= e.radius_m.max(BASE_TABOO_RADIUS_M)
                && (center[1] - e.center[1]).abs() <= e.half_height_m + 1.0;
            near_spot || (portal_edge.is_some() && same_portal_edge(e.portal_edge, portal_edge))
        });

        if let Some(idx) = existing_idx {
            let e = &mut self.entries[idx];
            e.strikes = e.strikes.saturating_add(1);
            e.radius_m = (BASE_TABOO_RADIUS_M
                + RADIUS_GROWTH_PER_STRIKE_M * (e.strikes.saturating_sub(1) as f32))
                .min(MAX_TABOO_RADIUS_M);
            e.half_height_m = (DEFAULT_TABOO_HALF_HEIGHT_M
                + 0.25 * (e.strikes.saturating_sub(1) as f32))
                .min(3.2);
            e.created_at_s = now_s;
            e.ttl_s = e.ttl_s.max(DEFAULT_TABOO_TTL_S);
            e.forward_dir = dir;
            e.center = [
                0.5 * (e.center[0] + center[0]),
                0.5 * (e.center[1] + center[1]),
                0.5 * (e.center[2] + center[2]),
            ];
            if portal_edge.is_some() {
                e.portal_edge = portal_edge;
            }
            &self.entries[idx]
        } else {
            self.entries
                .push(TabooVolume::new(center, dir, now_s, portal_edge));
            self.entries.last().expect("just pushed TabooVolume")
        }
    }

    /// True if `edge` (or its 3D doorway segment `a -> b`) is marked taboo by any active entry.
    pub fn is_edge_taboo(
        &self,
        edge: (usize, usize),
        a: [f32; 3],
        b: [f32; 3],
        now_s: f64,
    ) -> bool {
        self.active_entries(now_s).any(|e| {
            same_portal_edge(e.portal_edge, Some(edge))
                || seg_hits_cylinder(a, b, e.center, e.radius_m, e.half_height_m)
        })
    }

    /// Cumulative routing penalty on `edge` (`a -> b`) across active taboo volumes.
    pub fn portal_edge_penalty(
        &self,
        edge: (usize, usize),
        a: [f32; 3],
        b: [f32; 3],
        now_s: f64,
    ) -> f32 {
        self.active_entries(now_s)
            .filter(|e| {
                same_portal_edge(e.portal_edge, Some(edge))
                    || seg_hits_cylinder(a, b, e.center, e.radius_m, e.half_height_m)
            })
            .map(TabooVolume::escalated_penalty)
            .sum()
    }

    /// Oriented escape exclusion:
    /// - External taboo volumes reject any trajectory passing through or landing inside their cylinder.
    /// - A volume containing `start` blocks re-pushing along `forward_dir` while permitting backward/lateral escape.
    pub fn blocks_escape(&self, start: [f32; 3], end: [f32; 3], now_s: f64) -> bool {
        let disp = [end[0] - start[0], end[1] - start[1], end[2] - start[2]];
        let move_dir = norm3_or_z(disp);
        for e in self.active_entries(now_s) {
            if !e.contains_point(start) {
                if e.contains_point(end)
                    || seg_hits_cylinder(start, end, e.center, e.radius_m, e.half_height_m)
                {
                    return true;
                }
            } else {
                // Starting inside a stall hotspot:
                // - Forbid pushing into the forward stalled corridor unless laterally detoured
                //   around the obstacle (`>= 1.25 m` inside cylinder, `>= max(1.25 m, 0.55 * r)` outside).
                let rel_end = [
                    end[0] - e.center[0],
                    end[1] - e.center[1],
                    end[2] - e.center[2],
                ];
                let along = dot3(rel_end, e.forward_dir);
                let lat_sq = (dot3(rel_end, rel_end) - along * along).max(0.0);
                if e.contains_point(end) {
                    let min_detour_in = 1.25_f32;
                    if (dot3(move_dir, e.forward_dir) > 0.30 || along > 0.15)
                        && lat_sq < min_detour_in * min_detour_in
                    {
                        return true;
                    }
                } else if along > 0.0 {
                    let min_detour = (e.radius_m * 0.55).max(1.25);
                    if lat_sq < min_detour * min_detour {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Smooth 3D repulsion vector deflecting local steering away from active taboo volumes and overhangs.
    pub fn repulsion_gradient(&self, pos: [f32; 3], now_s: f64) -> [f32; 3] {
        let mut out = [0.0f32; 3];
        for e in self.active_entries(now_s) {
            if (pos[1] - e.center[1]).abs() > e.half_height_m + 1.0 {
                continue;
            }
            let r_outer = e.radius_m + 1.0;
            let d_xz = dxz(pos, e.center);
            if d_xz > r_outer {
                continue;
            }
            let weight = (1.0 - d_xz / r_outer).clamp(0.0, 1.0) * (e.strikes.max(1) as f32);
            let radial = if d_xz > 0.15 {
                [(pos[0] - e.center[0]) / d_xz, 0.0, (pos[2] - e.center[2]) / d_xz]
            } else {
                [0.0; 3]
            };
            // Push away from center AND opposite the blocked forward_dir.
            out[0] += (radial[0] * 0.6 - e.forward_dir[0] * 1.0) * weight;
            out[1] += (-e.forward_dir[1] * 0.5) * weight;
            out[2] += (radial[2] * 0.6 - e.forward_dir[2] * 1.0) * weight;
        }
        out
    }

    pub fn snapshot_render(&self, now_s: f64) -> Vec<TabooZoneRender> {
        self.active_entries(now_s)
            .map(|e| TabooZoneRender {
                center: e.center,
                forward_dir: e.forward_dir,
                radius_m: e.radius_m,
                half_height_m: e.half_height_m,
                remaining_ttl_s: e.remaining_ttl_s(now_s),
                strikes: e.strikes,
                portal_edge: e.portal_edge,
            })
            .collect()
    }

    pub fn snapshot_arc_probes(&self, now_s: f64) -> Vec<ArcProbe> {
        self.snapshot_render(now_s)
            .iter()
            .map(TabooZoneRender::to_arc_probe)
            .collect()
    }
}

/// Pre-landing Floorless / `Respawn Pit` Guard:
/// Rejects any trajectory or landing point entering a known pit AABB or lacking walkable floor
/// within `max_drop_m` (default `6.0 m`), unless explicitly targeting an elevator shaft or extraction pad.
pub fn validate_landing_zone(
    trajectory: &[[f32; 3]],
    landing_pt: [f32; 3],
    geom: Option<&Geometry>,
    nav: Option<&Nav>,
    pit_aabbs: &[([f32; 3], [f32; 3])],
    max_drop_m: f32,
    target_kind: LandingTargetKind,
) -> Result<f32, LandingReject> {
    for &(lo, hi) in pit_aabbs {
        if point_in_aabb(landing_pt, lo, hi) {
            return Err(LandingReject::RespawnPit);
        }
        for w in trajectory.windows(2) {
            if seg_hits_aabb(w[0], w[1], lo, hi) {
                return Err(LandingReject::RespawnPit);
            }
        }
        if let Some(&last) = trajectory.last() {
            if seg_hits_aabb(last, landing_pt, lo, hi) {
                return Err(LandingReject::RespawnPit);
            }
        }
    }

    let drop = if max_drop_m > 0.0 && max_drop_m.is_finite() {
        max_drop_m
    } else {
        DEFAULT_MAX_DROP_M
    };

    if let Some(g) = geom {
        let top = [landing_pt[0], landing_pt[1] + 0.45, landing_pt[2]];
        let bot = [landing_pt[0], landing_pt[1] - drop, landing_pt[2]];
        if let Some((t, n)) = g.raycast_normal(top, bot) {
            if n[1] >= 0.55 {
                let floor_y = top[1] + (bot[1] - top[1]) * t;
                return Ok(floor_y);
            }
        }
    }

    if let Some(n) = nav {
        if let Some(tri) = n.locate_floor_below(landing_pt, 0.65, drop, 0.25) {
            let tri_y = n.tri_center(tri).map_or(landing_pt[1], |c| c[1]);
            let ceiling_between = geom.is_some_and(|g| {
                landing_pt[1] > tri_y + 0.6
                    && g.blocked(
                        [landing_pt[0], landing_pt[1] + 0.25, landing_pt[2]],
                        [landing_pt[0], tri_y + 0.15, landing_pt[2]],
                    )
            });
            if !ceiling_between {
                return Ok(tri_y);
            }
        }
    }

    if matches!(
        target_kind,
        LandingTargetKind::ElevatorShaft | LandingTargetKind::ExtractionPad
    ) {
        return Ok(landing_pt[1]);
    }

    Err(LandingReject::Floorless)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::navmesh::RawMesh;

    #[test]
    fn taboo_memory_escalates_radius_and_edge_penalty_and_expires_after_ttl() {
        let mut mem = TabooMemory::new();
        let e1 = mem
            .record_stall([10.0, 1.0, 5.0], [0.0, 0.0, 2.0], Some((2, 3)), 100.0)
            .clone();
        assert!((e1.radius_m - BASE_TABOO_RADIUS_M).abs() < 1e-5);
        assert!((e1.ttl_s - DEFAULT_TABOO_TTL_S).abs() < 1e-5);
        assert_eq!(e1.strikes, 1);
        assert_eq!(e1.portal_edge, Some((2, 3)));
        assert!((e1.forward_dir[2] - 1.0).abs() < 1e-5);

        let p1 = mem.portal_edge_penalty((2, 3), [10.0, 1.0, 4.5], [10.0, 1.0, 5.5], 105.0);
        assert!(p1 > 0.0);
        assert!(mem.is_edge_taboo((2, 3), [10.0, 1.0, 4.5], [10.0, 1.0, 5.5], 105.0));
        // Symmetric reverse portal edge is also recognized as taboo.
        assert!(mem.is_edge_taboo((3, 2), [10.0, 1.0, 5.5], [10.0, 1.0, 4.5], 105.0));

        // Repeat stall near same spot escalates strikes, radius, and edge penalty.
        let e2 = mem
            .record_stall([10.6, 1.1, 5.2], [0.0, 0.0, 1.0], Some((2, 3)), 108.0)
            .clone();
        assert_eq!(e2.strikes, 2);
        assert!(e2.radius_m > e1.radius_m + 0.5);
        let p2 = mem.portal_edge_penalty((2, 3), [10.0, 1.0, 4.5], [10.0, 1.0, 5.5], 110.0);
        assert!(p2 > p1 * 1.5, "penalty must escalate on repeat strike: {p2} vs {p1}");

        // Oriented escape check: from inside the stall zone, moving forward (+Z) is blocked,
        // while stepping backward (-Z) or laterally (+X) out of the forward wedge is allowed.
        assert!(mem.blocks_escape([10.5, 1.0, 5.1], [10.5, 1.0, 6.8], 110.0));
        assert!(!mem.blocks_escape([10.5, 1.0, 5.1], [10.5, 1.0, 3.3], 110.0));
        assert!(!mem.blocks_escape([10.5, 1.0, 5.1], [12.3, 1.0, 5.1], 110.0));

        // External trajectory trying to enter or cut through the taboo cylinder is blocked.
        assert!(mem.blocks_escape([10.3, 1.0, 0.0], [10.3, 1.0, 10.0], 110.0));

        // Repulsion gradient pushes away from the forward obstacle (-Z).
        let rep = mem.repulsion_gradient([10.6, 1.1, 5.2], 110.0);
        assert!(rep[2] < -0.1, "expected repulsion against +Z stall dir, got {rep:?}");

        // Snapshot render and ArcProbe roundtrip.
        let snaps = mem.snapshot_render(110.0);
        assert_eq!(snaps.len(), 1);
        assert_eq!(snaps[0].strikes, 2);
        let probe = snaps[0].to_arc_probe();
        let decoded = TabooZoneRender::from_arc_probe(&probe).expect("decode taboo ArcProbe");
        assert!((decoded.radius_m - snaps[0].radius_m).abs() < 1e-2);
        assert_eq!(decoded.strikes, 2);
        assert_eq!(decoded.portal_edge, Some((2, 3)));

        // Expires cleanly after TTL (108.0 + 25.0 = 133.0).
        assert!(mem.snapshot_render(134.0).is_empty());
        assert!(!mem.is_edge_taboo((2, 3), [10.0, 1.0, 4.5], [10.0, 1.0, 5.5], 134.0));
    }

    #[test]
    fn validate_landing_zone_rejects_pits_and_missing_floor_unless_exempt() {
        let floor_tris = vec![
            [[-5.0, 0.0, -5.0], [5.0, 0.0, -5.0], [5.0, 0.0, 5.0]],
            [[-5.0, 0.0, -5.0], [5.0, 0.0, 5.0], [-5.0, 0.0, 5.0]],
        ];
        let geom = Geometry::from_tris(floor_tris);
        let nav = Nav::build(&[RawMesh {
            verts: vec![[-5.0, 0.0, -5.0], [5.0, 0.0, -5.0], [5.0, 0.0, 5.0], [-5.0, 0.0, 5.0]],
            edges: vec![
                [0, 1, 0, 0xFFFF],
                [1, 2, 0, 0xFFFF],
                [2, 0, 0, 1],
                [2, 3, 1, 0xFFFF],
                [3, 0, 1, 0xFFFF],
            ],
        }]);

        // 1. Valid walkable landing within 6.0 m drop -> Ok(0.0).
        let ok = validate_landing_zone(
            &[[0.0, 1.0, 0.0], [2.0, 3.5, 2.0]],
            [2.0, 3.5, 2.0],
            Some(&geom),
            Some(&nav),
            &[],
            DEFAULT_MAX_DROP_M,
            LandingTargetKind::Standard,
        );
        let floor_y = ok.expect("valid walkable floor");
        assert!(floor_y.abs() < 1e-4, "expected floor at y=0, got {floor_y}");

        // 2. Trajectory or landing entering known RespawnPit AABB -> Err(RespawnPit).
        let pit = ([1.0, -4.0, 1.0], [3.5, 2.0, 3.5]);
        let hit_pit = validate_landing_zone(
            &[[0.0, 0.5, 0.0], [2.0, 0.5, 2.0]],
            [2.0, 0.5, 2.0],
            Some(&geom),
            Some(&nav),
            &[pit],
            DEFAULT_MAX_DROP_M,
            LandingTargetKind::Standard,
        );
        assert_eq!(hit_pit, Err(LandingReject::RespawnPit));

        // Mid-flight arc passing through RespawnPit AABB -> Err(RespawnPit) even if landing is safe.
        let arc_through_pit = validate_landing_zone(
            &[[0.0, 0.5, 0.0], [2.2, 0.5, 2.2], [4.2, 0.5, 4.2]],
            [4.2, 0.5, 4.2],
            Some(&geom),
            Some(&nav),
            &[pit],
            DEFAULT_MAX_DROP_M,
            LandingTargetKind::Standard,
        );
        assert_eq!(arc_through_pit, Err(LandingReject::RespawnPit));

        // 3. Landing over floorless void (or > 6.0 m above floor) -> Err(Floorless).
        let over_void = validate_landing_zone(
            &[[0.0, 1.0, 0.0], [15.0, 1.0, 15.0]],
            [15.0, 1.0, 15.0],
            Some(&geom),
            Some(&nav),
            &[],
            DEFAULT_MAX_DROP_M,
            LandingTargetKind::Standard,
        );
        assert_eq!(over_void, Err(LandingReject::Floorless));

        let too_high = validate_landing_zone(
            &[[0.0, 8.0, 0.0], [1.0, 7.5, 1.0]],
            [1.0, 7.5, 1.0],
            Some(&geom),
            Some(&nav),
            &[],
            DEFAULT_MAX_DROP_M,
            LandingTargetKind::Standard,
        );
        assert_eq!(too_high, Err(LandingReject::Floorless));

        // 4. Explicit ElevatorShaft / ExtractionPad exemption allows > 6.0 m shaft / pad edge,
        //    while still rejecting known RespawnPit AABBs.
        assert!(validate_landing_zone(
            &[[0.0, 8.0, 0.0], [1.0, 7.5, 1.0]],
            [1.0, 7.5, 1.0],
            Some(&geom),
            Some(&nav),
            &[],
            DEFAULT_MAX_DROP_M,
            LandingTargetKind::ElevatorShaft,
        )
        .is_ok());
        assert!(validate_landing_zone(
            &[[0.0, 1.0, 0.0], [15.0, 1.0, 15.0]],
            [15.0, 1.0, 15.0],
            Some(&geom),
            Some(&nav),
            &[],
            DEFAULT_MAX_DROP_M,
            LandingTargetKind::ExtractionPad,
        )
        .is_ok());
        assert_eq!(
            validate_landing_zone(
                &[[0.0, 0.5, 0.0], [2.0, 0.5, 2.0]],
                [2.0, 0.5, 2.0],
                Some(&geom),
                Some(&nav),
                &[pit],
                DEFAULT_MAX_DROP_M,
                LandingTargetKind::ElevatorShaft,
            ),
            Err(LandingReject::RespawnPit)
        );
    }
}

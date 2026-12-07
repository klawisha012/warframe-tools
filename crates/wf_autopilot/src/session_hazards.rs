//! Online physics-residual `SessionHazard` detector (`#160`).
//!
//! Pure deterministic detector that identifies in-session environmental hazards directly from
//! kinematic residuals and live `DynamicObstacle` motion without any OS, memory, or I/O
//! dependencies:
//! - Updrafts / wind tunnels (`UpdraftCylinder`, NO upper `vy` cap)
//! - Fade-to-black fall teleports (`RespawnPit`)
//! - Stuck-closed sliding doors (`LockedDoor`, expiring after `10 s` or cleared on console unlock)

use serde::{Deserialize, Serialize};
use wf_spatial::{d3, dxz};
use wf_spatial::navmesh::{DynamicCostBox, NavMeshQueryBackend, AREA_HAZARD, AREA_PIT};
use wf_spatial::physx::{DynamicObstacle, DynamicObstacleKind};

use crate::physics::seg_aabb_hit;

/// Radius of a stamped `UpdraftCylinder` (meters).
pub const UPDRAFT_RADIUS_M: f32 = 3.5;
/// Vertical extent below detection position for an `UpdraftCylinder` (meters).
pub const UPDRAFT_Y_BELOW_M: f32 = 6.0;
/// Vertical extent above detection position for an `UpdraftCylinder` (meters).
pub const UPDRAFT_Y_ABOVE_M: f32 = 24.0;
/// Horizontal deduplication distance for merging overlapping `UpdraftCylinder` detections.
const UPDRAFT_DEDUP_XZ_M: f32 = 4.5;
/// Consecutive anomalous ticks required to stamp an `UpdraftCylinder`.
const UPDRAFT_CONFIRM_TICKS: u8 = 2;
/// Minimum absolute upward velocity (`m/s`) or excess above `expected_vy` (`+8 m/s`) for updrafts.
const UPDRAFT_MIN_VY_M_S: f32 = 12.0;
const UPDRAFT_EXCESS_VY_M_S: f32 = 8.0;

/// Single-tick teleport displacement threshold (meters) indicating a fade-to-black respawn pit reset.
const PIT_TELEPORT_DISP_M: f32 = 15.0;
/// Prior-tick downward speed threshold (`vy < -4.0 m/s`) confirming the player fell before teleport.
const PIT_FALL_VY_THRESH_M_S: f32 = -4.0;
const PIT_RADIUS_M: f32 = 3.0;
const PIT_Y_BELOW_M: f32 = 6.0;
const PIT_Y_ABOVE_M: f32 = 4.0;
const PIT_DEDUP_XZ_M: f32 = 3.5;

/// Proximity/contact range along `desired_dir_xz` for tracking closed `DoorLeaf` approach.
const DOOR_APPROACH_RANGE_M: f32 = 1.8;
/// Center displacement above which a `DoorLeaf` is considered actively opening.
const DOOR_OPEN_MOVE_M: f32 = 0.30;
/// Approach/stall duration before stamping a `DoorLeaf` as `LockedDoor`.
const DOOR_STUCK_TIMEOUT_S: f32 = 1.2;
/// Lifetime of a stamped `LockedDoor` hazard before expiry (seconds).
pub const LOCKED_DOOR_TTL_S: f32 = 10.0;
const DOOR_MATCH_RADIUS_M: f32 = 1.5;
const DOOR_TRACK_STALE_S: f32 = 0.35;

const MAX_SESSION_HAZARDS: usize = 64;

/// Cluster radius (meters) for grouping repeated local navigation failures.
pub const FAILURE_CLUSTER_RADIUS_M: f32 = 3.5;
/// Parkour suppression TTL (seconds) on 1st failure in a cluster.
pub const FAILURE_SUPPRESS_TTL_S: f32 = 12.0;
/// Detour cost box TTL (seconds) on 2nd+ failure in a cluster.
pub const FAILURE_DETOUR_TTL_S: f32 = 25.0;
/// Detour cost multiplier stamped on 2nd+ failure in a cluster.
pub const FAILURE_DETOUR_COST_MULT: f32 = 50.0;
const FAILURE_DETOUR_HALF_XZ_M: f32 = 2.0;
const FAILURE_DETOUR_Y_BELOW_M: f32 = 1.0;
const FAILURE_DETOUR_Y_ABOVE_M: f32 = 2.5;
const MAX_FAILURE_CLUSTERS: usize = 32;

/// Cause of a local navigation failure recorded into [`SpatialFailureMemory`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureReason {
    StaticPin,
    HardWallSlam,
    FailedJump,
}

/// Escalation action emitted by [`SpatialFailureMemory::record_failure`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FailureEscalation {
    SuppressParkour {
        center: [f32; 3],
        radius_m: f32,
        expires_at_s: f32,
    },
    StampDetourBox {
        center: [f32; 3],
        box_: DynamicCostBox,
        hit_count: u8,
    },
}

#[derive(Clone, Copy, Debug)]
struct FailureCluster {
    center: [f32; 3],
    radius_m: f32,
    hit_count: u8,
    suppress_expires_at_s: f32,
    detour_expires_at_s: Option<f32>,
    detour_box: Option<DynamicCostBox>,
}

impl FailureCluster {
    #[inline]
    fn is_active(&self, now_s: f32) -> bool {
        now_s < self.suppress_expires_at_s
            || self.detour_expires_at_s.is_some_and(|exp| now_s < exp)
    }

    #[inline]
    fn active_detour_box(&self, now_s: f32) -> Option<DynamicCostBox> {
        self.detour_expires_at_s
            .filter(|&exp| now_s < exp)
            .and(self.detour_box)
    }
}

/// RAM-only TTL ring/cluster memory tracking repeated local navigation failures (zero disk I/O).
#[derive(Clone, Debug, Default)]
pub struct SpatialFailureMemory {
    clusters: Vec<FailureCluster>,
}

impl SpatialFailureMemory {
    pub fn new() -> Self {
        Self {
            clusters: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        self.clusters.clear();
    }

    /// Records a failure at `pos` and escalates clusters within `3.5 m`:
    /// - 1st hit -> `SuppressParkour` (`r = 3.5 m`, TTL `12 s`)
    /// - 2nd+ hit -> `StampDetourBox` (`cost_mult = 50.0`, TTL `25 s`)
    pub fn record_failure(
        &mut self,
        pos: [f32; 3],
        _reason: FailureReason,
        now_s: f32,
    ) -> FailureEscalation {
        self.clusters.retain(|c| c.is_active(now_s));

        let existing_idx = self
            .clusters
            .iter()
            .enumerate()
            .filter(|(_, c)| d3(c.center, pos) <= FAILURE_CLUSTER_RADIUS_M)
            .min_by(|(_, a), (_, b)| d3(a.center, pos).total_cmp(&d3(b.center, pos)))
            .map(|(i, _)| i);

        if let Some(idx) = existing_idx {
            let c = &mut self.clusters[idx];
            c.hit_count = c.hit_count.saturating_add(1);
            c.suppress_expires_at_s = c.suppress_expires_at_s.max(now_s + FAILURE_SUPPRESS_TTL_S);
            c.detour_expires_at_s = Some(now_s + FAILURE_DETOUR_TTL_S);
            let box_ = DynamicCostBox {
                lo: [
                    c.center[0] - FAILURE_DETOUR_HALF_XZ_M,
                    c.center[1] - FAILURE_DETOUR_Y_BELOW_M,
                    c.center[2] - FAILURE_DETOUR_HALF_XZ_M,
                ],
                hi: [
                    c.center[0] + FAILURE_DETOUR_HALF_XZ_M,
                    c.center[1] + FAILURE_DETOUR_Y_ABOVE_M,
                    c.center[2] + FAILURE_DETOUR_HALF_XZ_M,
                ],
                cost_mult: FAILURE_DETOUR_COST_MULT,
            };
            c.detour_box = Some(box_);
            return FailureEscalation::StampDetourBox {
                center: c.center,
                box_,
                hit_count: c.hit_count,
            };
        }

        if self.clusters.len() >= MAX_FAILURE_CLUSTERS {
            self.clusters.remove(0);
        }
        let expires_at_s = now_s + FAILURE_SUPPRESS_TTL_S;
        self.clusters.push(FailureCluster {
            center: pos,
            radius_m: FAILURE_CLUSTER_RADIUS_M,
            hit_count: 1,
            suppress_expires_at_s: expires_at_s,
            detour_expires_at_s: None,
            detour_box: None,
        });
        FailureEscalation::SuppressParkour {
            center: pos,
            radius_m: FAILURE_CLUSTER_RADIUS_M,
            expires_at_s,
        }
    }

    pub fn is_parkour_suppressed(&self, pos: [f32; 3], now_s: f32) -> bool {
        self.clusters
            .iter()
            .any(|c| now_s < c.suppress_expires_at_s && d3(c.center, pos) <= c.radius_m)
    }

    pub fn to_dynamic_cost_boxes(&self, now_s: f32) -> Vec<DynamicCostBox> {
        self.clusters
            .iter()
            .filter_map(|c| c.active_detour_box(now_s))
            .collect()
    }
}

/// Category of an online-detected in-session environmental hazard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SessionHazardKind {
    UpdraftCylinder,
    RespawnPit,
    LockedDoor,
}

/// Persistent or temporary 3D hazard volume stamped into `Indoor NavMesh` query filtering.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionHazard {
    pub id: u32,
    pub kind: SessionHazardKind,
    pub lo: [f32; 3],
    pub hi: [f32; 3],
    pub center: [f32; 3],
    pub radius_m: f32,
    pub expires_at_s: Option<f32>,
}

impl SessionHazard {
    #[inline]
    pub fn is_active(&self, now_s: f32) -> bool {
        self.expires_at_s.is_none_or(|exp| now_s < exp)
    }

    #[inline]
    pub fn contains(&self, pos: [f32; 3]) -> bool {
        if pos[1] < self.lo[1] || pos[1] > self.hi[1] {
            return false;
        }
        match self.kind {
            SessionHazardKind::UpdraftCylinder => dxz(pos, self.center) <= self.radius_m,
            SessionHazardKind::RespawnPit | SessionHazardKind::LockedDoor => {
                pos[0] >= self.lo[0]
                    && pos[0] <= self.hi[0]
                    && pos[2] >= self.lo[2]
                    && pos[2] <= self.hi[2]
            }
        }
    }

    /// Converts this hazard into a read-only Detour [`DynamicCostBox`] (`cost_mult = 0.0` triggers
    /// Detour's hard `+5000` avoidance penalty while keeping single-exit graphs solvable).
    #[inline]
    pub fn to_dynamic_cost_box(&self) -> DynamicCostBox {
        DynamicCostBox {
            lo: self.lo,
            hi: self.hi,
            cost_mult: 0.0,
        }
    }
}

/// Per-tick kinematics and live obstacle snapshot fed into [`HazardDetector::update`].
#[derive(Clone, Copy, Debug)]
pub struct HazardTickInput<'a> {
    pub now_s: f32,
    pub dt_s: f32,
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub grounded: bool,
    /// Expected vertical velocity (`m/s`) from commanded movement/gravity/jump kinematics.
    pub expected_vy: f32,
    /// Desired horizontal movement direction (`[0, 0]` when stationary/holding).
    pub desired_dir_xz: [f32; 2],
    /// Suppresses fall-teleport pit stamping during deliberate transference or scripted teleports.
    pub suppress_teleport: bool,
    /// Nearby live `DynamicObstacle`s for stuck-closed `DoorLeaf` detection.
    pub dynamics: &'a [DynamicObstacle],
}

#[derive(Clone, Copy, Debug)]
struct DoorApproachTrack {
    initial_center: [f32; 3],
    last_center: [f32; 3],
    approach_s: f32,
    last_seen_s: f32,
}

/// Pure deterministic physics-residual detector maintaining in-session [`SessionHazard`]s.
#[derive(Clone, Debug, Default)]
pub struct HazardDetector {
    hazards: Vec<SessionHazard>,
    next_id: u32,
    updraft_streak: Option<([f32; 3], f32, u8)>,
    prev_pos: Option<[f32; 3]>,
    prev_vy: f32,
    prev_grounded: bool,
    door_tracks: Vec<DoorApproachTrack>,
    failure_memory: SpatialFailureMemory,
}

impl HazardDetector {
    pub fn new() -> Self {
        Self {
            hazards: Vec::new(),
            next_id: 1,
            updraft_streak: None,
            prev_pos: None,
            prev_vy: 0.0,
            prev_grounded: true,
            door_tracks: Vec::new(),
            failure_memory: SpatialFailureMemory::new(),
        }
    }

    /// Resets all hazards and tracking state (call on level/mission change).
    pub fn reset(&mut self) {
        self.hazards.clear();
        self.updraft_streak = None;
        self.prev_pos = None;
        self.prev_vy = 0.0;
        self.prev_grounded = true;
        self.door_tracks.clear();
        self.failure_memory.reset();
    }

    /// Updates residual anomaly trackers for one tick and returns any newly stamped hazards.
    pub fn update(&mut self, inp: &HazardTickInput<'_>) -> Vec<SessionHazard> {
        self.hazards.retain(|h| h.is_active(inp.now_s));
        let dt = inp.dt_s.clamp(0.0, 0.25);
        let mut stamped = Vec::new();

        // 1. Respawn pit detection: single-tick displacement > 15 m right after falling.
        let mut pit_teleported = false;
        if !inp.suppress_teleport {
            if let Some(pp) = self.prev_pos {
                if !self.prev_grounded
                    && self.prev_vy < PIT_FALL_VY_THRESH_M_S
                    && d3(inp.pos, pp) > PIT_TELEPORT_DISP_M
                {
                    pit_teleported = true;
                    // Teleport velocity diffs are synthetic — never let them seed an updraft streak.
                    self.updraft_streak = None;
                    if let Some(h) = self.stamp_respawn_pit(pp) {
                        stamped.push(h);
                    }
                }
            }
        }

        // 2. Updraft / wind-tunnel detection (strictly NO upper `vy` cap).
        if !pit_teleported {
            let updraft_thresh = (inp.expected_vy + UPDRAFT_EXCESS_VY_M_S).max(UPDRAFT_MIN_VY_M_S);
            let is_updraft_tick = !inp.grounded
                && inp.vel[1].is_finite()
                && inp.expected_vy.is_finite()
                && inp.vel[1] > updraft_thresh;

            if is_updraft_tick {
                let count = match self.updraft_streak {
                    Some((prev_p, prev_t, c))
                        if dxz(inp.pos, prev_p) <= UPDRAFT_DEDUP_XZ_M
                            && inp.now_s >= prev_t
                            && (inp.now_s - prev_t) <= 0.30 =>
                    {
                        c.saturating_add(1)
                    }
                    _ => 1,
                };
                self.updraft_streak = Some((inp.pos, inp.now_s, count));
                if count >= UPDRAFT_CONFIRM_TICKS {
                    if let Some(h) = self.stamp_updraft(inp.pos) {
                        stamped.push(h);
                    }
                }
            } else {
                self.updraft_streak = None;
            }
        }

        // 3. Stuck-closed `DoorLeaf` detection (< 1.8 m along desired dir, static for >= 1.2 s).
        self.update_door_tracks(inp, dt, &mut stamped);

        self.prev_pos = Some(inp.pos);
        self.prev_vy = inp.vel[1];
        self.prev_grounded = inp.grounded;

        stamped
    }

    fn update_door_tracks(
        &mut self,
        inp: &HazardTickInput<'_>,
        dt: f32,
        stamped: &mut Vec<SessionHazard>,
    ) {
        let dir_len = inp.desired_dir_xz[0].hypot(inp.desired_dir_xz[1]);
        if dir_len > 1e-3 && dt > 0.0 {
            let ux = inp.desired_dir_xz[0] / dir_len;
            let uz = inp.desired_dir_xz[1] / dir_len;
            let ray_a = [inp.pos[0], inp.pos[1] + 1.0, inp.pos[2]];
            let ray_b = [
                inp.pos[0] + ux * DOOR_APPROACH_RANGE_M,
                inp.pos[1] + 1.0,
                inp.pos[2] + uz * DOOR_APPROACH_RANGE_M,
            ];

            for d in inp.dynamics {
                if d.kind != DynamicObstacleKind::DoorLeaf || !d.has_valid_bounds() {
                    continue;
                }
                if d.hi[1] < inp.pos[1] - 0.25 || d.lo[1] > inp.pos[1] + 1.85 {
                    continue;
                }
                let center = [
                    0.5 * (d.lo[0] + d.hi[0]),
                    0.5 * (d.lo[1] + d.hi[1]),
                    0.5 * (d.lo[2] + d.hi[2]),
                ];
                let qx = inp.pos[0].clamp(d.lo[0], d.hi[0]);
                let qz = inp.pos[2].clamp(d.lo[2], d.hi[2]);
                let surf_dist_xz = (inp.pos[0] - qx).hypot(inp.pos[2] - qz);
                let fwd_dot = (center[0] - inp.pos[0]) * ux + (center[2] - inp.pos[2]) * uz;
                let inflated_lo = [d.lo[0] - 0.35, d.lo[1] - 0.25, d.lo[2] - 0.35];
                let inflated_hi = [d.hi[0] + 0.35, d.hi[1] + 0.25, d.hi[2] + 0.35];
                let ahead_contact = seg_aabb_hit(ray_a, ray_b, inflated_lo, inflated_hi).is_some()
                    || (surf_dist_xz < DOOR_APPROACH_RANGE_M && fwd_dot > 0.15);
                if !ahead_contact {
                    continue;
                }

                let existing_idx = self
                    .door_tracks
                    .iter()
                    .enumerate()
                    .filter(|(_, tr)| d3(tr.last_center, center) <= DOOR_MATCH_RADIUS_M)
                    .min_by(|(_, a), (_, b)| {
                        d3(a.last_center, center).total_cmp(&d3(b.last_center, center))
                    })
                    .map(|(i, _)| i);

                let approach_s = if let Some(idx) = existing_idx {
                    let tr = &mut self.door_tracks[idx];
                    tr.last_center = center;
                    tr.last_seen_s = inp.now_s;
                    if d3(center, tr.initial_center) > DOOR_OPEN_MOVE_M {
                        tr.initial_center = center;
                        tr.approach_s = 0.0;
                    } else {
                        tr.approach_s += dt;
                    }
                    tr.approach_s
                } else {
                    self.door_tracks.push(DoorApproachTrack {
                        initial_center: center,
                        last_center: center,
                        approach_s: dt,
                        last_seen_s: inp.now_s,
                    });
                    dt
                };

                if approach_s + 1e-4 >= DOOR_STUCK_TIMEOUT_S {
                    if let Some(h) = self.stamp_locked_door(d.lo, d.hi, center, inp.now_s) {
                        stamped.push(h);
                    }
                }
            }
        }

        self.door_tracks
            .retain(|tr| inp.now_s >= tr.last_seen_s && (inp.now_s - tr.last_seen_s) <= DOOR_TRACK_STALE_S);
    }

    fn stamp_updraft(&mut self, pos: [f32; 3]) -> Option<SessionHazard> {
        let lo = [
            pos[0] - UPDRAFT_RADIUS_M,
            pos[1] - UPDRAFT_Y_BELOW_M,
            pos[2] - UPDRAFT_RADIUS_M,
        ];
        let hi = [
            pos[0] + UPDRAFT_RADIUS_M,
            pos[1] + UPDRAFT_Y_ABOVE_M,
            pos[2] + UPDRAFT_RADIUS_M,
        ];
        for h in &mut self.hazards {
            if h.kind == SessionHazardKind::UpdraftCylinder
                && dxz(h.center, pos) < UPDRAFT_DEDUP_XZ_M
                && pos[1] >= h.lo[1] - 4.0
                && pos[1] <= h.hi[1] + 4.0
            {
                h.lo[1] = h.lo[1].min(lo[1]);
                h.hi[1] = h.hi[1].max(hi[1]);
                return None;
            }
        }
        if self.hazards.len() >= MAX_SESSION_HAZARDS {
            return None;
        }
        let id = self.alloc_id();
        let h = SessionHazard {
            id,
            kind: SessionHazardKind::UpdraftCylinder,
            lo,
            hi,
            center: pos,
            radius_m: UPDRAFT_RADIUS_M,
            expires_at_s: None,
        };
        self.hazards.push(h);
        Some(h)
    }

    fn stamp_respawn_pit(&mut self, pit_pos: [f32; 3]) -> Option<SessionHazard> {
        for h in &self.hazards {
            if h.kind == SessionHazardKind::RespawnPit
                && dxz(h.center, pit_pos) < PIT_DEDUP_XZ_M
                && (h.center[1] - pit_pos[1]).abs() < 6.0
            {
                return None;
            }
        }
        if self.hazards.len() >= MAX_SESSION_HAZARDS {
            return None;
        }
        let id = self.alloc_id();
        let h = SessionHazard {
            id,
            kind: SessionHazardKind::RespawnPit,
            lo: [
                pit_pos[0] - PIT_RADIUS_M,
                pit_pos[1] - PIT_Y_BELOW_M,
                pit_pos[2] - PIT_RADIUS_M,
            ],
            hi: [
                pit_pos[0] + PIT_RADIUS_M,
                pit_pos[1] + PIT_Y_ABOVE_M,
                pit_pos[2] + PIT_RADIUS_M,
            ],
            center: pit_pos,
            radius_m: PIT_RADIUS_M,
            expires_at_s: None,
        };
        self.hazards.push(h);
        Some(h)
    }

    fn stamp_locked_door(
        &mut self,
        door_lo: [f32; 3],
        door_hi: [f32; 3],
        center: [f32; 3],
        now_s: f32,
    ) -> Option<SessionHazard> {
        let expires_at_s = Some(now_s + LOCKED_DOOR_TTL_S);
        for h in &mut self.hazards {
            if h.kind == SessionHazardKind::LockedDoor
                && h.is_active(now_s)
                && d3(h.center, center) < DOOR_MATCH_RADIUS_M
            {
                h.expires_at_s = expires_at_s;
                return None;
            }
        }
        if self.hazards.len() >= MAX_SESSION_HAZARDS {
            return None;
        }
        let lo = [door_lo[0] - 0.50, door_lo[1] - 0.25, door_lo[2] - 0.50];
        let hi = [door_hi[0] + 0.50, door_hi[1] + 0.50, door_hi[2] + 0.50];
        let radius_m = (0.5 * (hi[0] - lo[0])).hypot(0.5 * (hi[2] - lo[2]));
        let id = self.alloc_id();
        let h = SessionHazard {
            id,
            kind: SessionHazardKind::LockedDoor,
            lo,
            hi,
            center,
            radius_m,
            expires_at_s,
        };
        self.hazards.push(h);
        Some(h)
    }

    fn alloc_id(&mut self) -> u32 {
        let id = self.next_id.max(1);
        self.next_id = id.wrapping_add(1).max(1);
        id
    }

    /// Manually stamps a hazard volume (useful for tests or external barrier workers).
    pub fn stamp_hazard(
        &mut self,
        kind: SessionHazardKind,
        lo: [f32; 3],
        hi: [f32; 3],
        center: [f32; 3],
        radius_m: f32,
        expires_at_s: Option<f32>,
    ) -> SessionHazard {
        let id = self.alloc_id();
        let h = SessionHazard {
            id,
            kind,
            lo,
            hi,
            center,
            radius_m,
            expires_at_s,
        };
        self.hazards.push(h);
        h
    }

    /// Clears all temporary `LockedDoor` hazards (call after console hack or pressure-plate trigger).
    pub fn clear_door_hazards(&mut self) {
        self.hazards.retain(|h| h.kind != SessionHazardKind::LockedDoor);
        self.door_tracks.clear();
    }

    /// Returns all currently active hazards at `now_s`.
    pub fn active_hazards(&self, now_s: f32) -> Vec<SessionHazard> {
        self.hazards
            .iter()
            .copied()
            .filter(|h| h.is_active(now_s))
            .collect()
    }

    /// Returns the active `UpdraftCylinder` containing `pos` at `now_s`, if any.
    pub fn contains_updraft(&self, pos: [f32; 3], now_s: f32) -> Option<&SessionHazard> {
        self.hazards.iter().find(|h| {
            h.kind == SessionHazardKind::UpdraftCylinder
                && h.is_active(now_s)
                && h.contains(pos)
        })
    }

    /// Records a local navigation failure into RAM-only [`SpatialFailureMemory`].
    pub fn record_failure(
        &mut self,
        pos: [f32; 3],
        reason: FailureReason,
        now_s: f32,
    ) -> FailureEscalation {
        self.failure_memory.record_failure(pos, reason, now_s)
    }

    /// Returns `true` when parkour maneuvers are temporarily suppressed near `pos`.
    pub fn is_parkour_suppressed(&self, pos: [f32; 3], now_s: f32) -> bool {
        self.failure_memory.is_parkour_suppressed(pos, now_s)
    }

    pub fn failure_memory(&self) -> &SpatialFailureMemory {
        &self.failure_memory
    }

    pub fn failure_memory_mut(&mut self) -> &mut SpatialFailureMemory {
        &mut self.failure_memory
    }

    /// Exports all active hazards and escalated failure detour boxes as read-only Detour
    /// [`DynamicCostBox`]es.
    pub fn to_dynamic_cost_boxes(&self, now_s: f32) -> Vec<DynamicCostBox> {
        let mut out: Vec<DynamicCostBox> = self
            .hazards
            .iter()
            .filter(|h| h.is_active(now_s))
            .map(SessionHazard::to_dynamic_cost_box)
            .collect();
        out.extend(self.failure_memory.to_dynamic_cost_boxes(now_s));
        out
    }

    /// Exports persistent `RespawnPit` AABBs (for `AREA_PIT` marking and sweep guards).
    pub fn to_pit_aabbs(&self) -> Vec<([f32; 3], [f32; 3])> {
        self.hazards
            .iter()
            .filter(|h| h.kind == SessionHazardKind::RespawnPit)
            .map(|h| (h.lo, h.hi))
            .collect()
    }

    /// Exports active non-pit `AREA_HAZARD` AABBs (`UpdraftCylinder` + `LockedDoor`) at `now_s`.
    pub fn to_hazard_aabbs(&self, now_s: f32) -> Vec<([f32; 3], [f32; 3])> {
        self.hazards
            .iter()
            .filter(|h| h.kind != SessionHazardKind::RespawnPit && h.is_active(now_s))
            .map(|h| (h.lo, h.hi))
            .collect()
    }

    /// Marks persistent pits (`AREA_PIT`) and active hazards (`AREA_HAZARD`) on a mutable backend.
    pub fn mark_on_backend<B: NavMeshQueryBackend>(&self, backend: &mut B, now_s: f32) {
        for (lo, hi) in self.to_pit_aabbs() {
            backend.mark_box_area(lo, hi, AREA_PIT);
        }
        for (lo, hi) in self.to_hazard_aabbs(now_s) {
            backend.mark_box_area(lo, hi, AREA_HAZARD);
        }
    }

    /// Returns `true` when any active hazard at `now_s` intersects the corridor polyline `pts`.
    pub fn intersects_corridor(&self, pts: &[[f32; 3]], now_s: f32) -> bool {
        self.hazards
            .iter()
            .any(|h| h.is_active(now_s) && polyline_intersects_hazard(pts, h))
    }

    /// Returns active hazard IDs intersecting `pts` at `now_s`.
    pub(crate) fn intersecting_hazard_ids(&self, pts: &[[f32; 3]], now_s: f32) -> Vec<u32> {
        self.hazards
            .iter()
            .filter(|h| h.is_active(now_s) && polyline_intersects_hazard(pts, h))
            .map(|h| h.id)
            .collect()
    }
}

pub(crate) fn polyline_intersects_hazard(pts: &[[f32; 3]], h: &SessionHazard) -> bool {
    if pts.is_empty() {
        return false;
    }
    if pts.len() == 1 {
        return h.contains(pts[0]);
    }
    pts.windows(2).any(|w| seg_intersects_hazard(w[0], w[1], h))
}

fn seg_intersects_hazard(a: [f32; 3], b: [f32; 3], h: &SessionHazard) -> bool {
    match h.kind {
        SessionHazardKind::UpdraftCylinder => {
            let y_min = a[1].min(b[1]);
            let y_max = a[1].max(b[1]) + 1.0;
            if y_max < h.lo[1] || y_min > h.hi[1] {
                return false;
            }
            seg_dist_xz(a, b, h.center) <= h.radius_m
        }
        SessionHazardKind::RespawnPit | SessionHazardKind::LockedDoor => {
            if seg_aabb_hit(a, b, h.lo, h.hi).is_some() {
                return true;
            }
            let a_torso = [a[0], a[1] + 0.85, a[2]];
            let b_torso = [b[0], b[1] + 0.85, b[2]];
            seg_aabb_hit(a_torso, b_torso, h.lo, h.hi).is_some()
        }
    }
}

#[inline]
fn seg_dist_xz(a: [f32; 3], b: [f32; 3], p: [f32; 3]) -> f32 {
    let dx = b[0] - a[0];
    let dz = b[2] - a[2];
    let l2 = dx * dx + dz * dz;
    let t = if l2 > 1e-6 {
        (((p[0] - a[0]) * dx + (p[2] - a[2]) * dz) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let qx = a[0] + dx * t;
    let qz = a[2] + dz * t;
    (p[0] - qx).hypot(p[2] - qz)
}

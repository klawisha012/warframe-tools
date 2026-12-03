//! Hysteresis & inertia stabilizer for live HUD doorway waypoints (Issue #72).
//!
//! - Holds the last valid doorway waypoint across short HUD dropouts (`1.0–3.0 s`, default `2.5 s`).
//! - Filters single-frame glitch jumps and sudden backward flips until confirmed across `confirm_ticks`.
//! - Tracks stall / no-progress toward the stabilized waypoint so `Movement Core` can escalate to
//!   `EscapeSolver`.

use serde::{Deserialize, Serialize};
use wf_spatial::d3;
use wf_spatial::physx::Geometry;

/// Configuration for [`HudWaypointStabilizer`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HudWaypointConfig {
    /// How long to hold the last valid waypoint when the HUD signal drops out (`1.0–3.0 s`).
    pub dropout_hold_s: f32,
    /// Distance jump (meters) treated as a potential glitch when far from the current waypoint.
    pub glitch_jump_m: f32,
    /// Consecutive consistent ticks required to accept a sudden forward jump.
    pub confirm_ticks: u8,
    /// Consecutive consistent ticks required to accept a backward flip (`0.5 s` @ 20 Hz).
    pub back_flip_confirm_ticks: u8,
    /// Spatial clustering radius (meters) for confirming a candidate jump across ticks.
    pub confirm_radius_m: f32,
    /// Proximity to the current waypoint where a forward doorway transition is accepted immediately.
    pub arrival_radius_m: f32,
    /// Minimum distance reduction (meters) toward the stabilized waypoint to reset the stall timer.
    pub stall_progress_m: f32,
    /// Seconds without progress before flagging `stalled = true`.
    pub stall_timeout_s: f32,
}

impl Default for HudWaypointConfig {
    fn default() -> Self {
        Self {
            dropout_hold_s: 2.5,
            glitch_jump_m: 12.0,
            confirm_ticks: 3,
            back_flip_confirm_ticks: 10,
            confirm_radius_m: 3.5,
            arrival_radius_m: 3.0,
            stall_progress_m: 1.5,
            stall_timeout_s: 1.2,
        }
    }
}

/// Stabilized HUD doorway waypoint output for a single planner tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StabilizedWaypoint {
    pub pos: [f32; 3],
    /// True when the incoming HUD waypoint was missing and we are holding inertia on the last valid one.
    pub holding_inertia: bool,
    pub dropout_elapsed_s: f32,
    /// True when an incoming single-frame glitch jump or back-flip was rejected on this tick.
    pub rejected_glitch: bool,
    /// True when the player has made no meaningful progress toward `pos` for `>= stall_timeout_s`.
    pub stalled: bool,
    pub stall_s: f32,
}

/// Stateful hysteresis & inertia filter for HUD doorway waypoints.
#[derive(Clone, Debug)]
pub struct HudWaypointStabilizer {
    pub cfg: HudWaypointConfig,
    held: Option<[f32; 3]>,
    dropout_elapsed_s: f32,
    pending: Option<([f32; 3], u8)>,
    best_dist_m: f32,
    stall_s: f32,
}

impl Default for HudWaypointStabilizer {
    fn default() -> Self {
        Self::new(HudWaypointConfig::default())
    }
}

impl HudWaypointStabilizer {
    pub fn new(cfg: HudWaypointConfig) -> Self {
        Self {
            cfg,
            held: None,
            dropout_elapsed_s: 0.0,
            pending: None,
            best_dist_m: f32::INFINITY,
            stall_s: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.held = None;
        self.dropout_elapsed_s = 0.0;
        self.pending = None;
        self.best_dist_m = f32::INFINITY;
        self.stall_s = 0.0;
    }

    pub fn current(&self) -> Option<[f32; 3]> {
        self.held
    }

    /// Updates the stabilizer with the latest raw HUD doorway waypoint (`None` during dropout/flicker).
    pub fn update(
        &mut self,
        raw_waypoint: Option<[f32; 3]>,
        player_pos: [f32; 3],
        dt_s: f32,
    ) -> Option<StabilizedWaypoint> {
        let dt = dt_s.clamp(0.001, 0.5);
        let raw = raw_waypoint.filter(|p| p.iter().all(|v| v.is_finite()));

        let mut holding_inertia = false;
        let mut rejected_glitch = false;

        match raw {
            None => {
                let held = self.held?;
                let next_drop = self.dropout_elapsed_s + dt;
                if next_drop > self.cfg.dropout_hold_s.max(0.1) {
                    self.reset();
                    return None;
                }
                self.dropout_elapsed_s = next_drop;
                self.pending = None;
                holding_inertia = true;
                self.update_stall(player_pos, held, dt);
                Some(StabilizedWaypoint {
                    pos: held,
                    holding_inertia,
                    dropout_elapsed_s: self.dropout_elapsed_s,
                    rejected_glitch: false,
                    stalled: self.stall_s >= self.cfg.stall_timeout_s,
                    stall_s: self.stall_s,
                })
            }
            Some(wp) => {
                self.dropout_elapsed_s = 0.0;
                if let Some(held) = self.held {
                    let dist_to_held = d3(player_pos, held);
                    let jump_dist = d3(wp, held);
                    let far_from_held = dist_to_held > self.cfg.arrival_radius_m;
                    let is_back_flip = far_from_held && jump_dist > 4.0 && is_reversed(player_pos, held, wp);
                    let is_big_jump = far_from_held && jump_dist > self.cfg.glitch_jump_m;

                    if is_big_jump || is_back_flip {
                        let req = if is_back_flip {
                            self.cfg.back_flip_confirm_ticks.max(1)
                        } else {
                            self.cfg.confirm_ticks.max(1)
                        };
                        let count = match self.pending {
                            Some((p_pos, c)) if d3(wp, p_pos) <= self.cfg.confirm_radius_m => {
                                c.saturating_add(1)
                            }
                            _ => 1,
                        };
                        if count >= req {
                            self.held = Some(wp);
                            self.pending = None;
                            self.reset_stall(player_pos, wp);
                        } else {
                            self.pending = Some((wp, count));
                            rejected_glitch = true;
                        }
                    } else {
                        self.held = Some(wp);
                        self.pending = None;
                        if jump_dist > 2.0 {
                            self.reset_stall(player_pos, wp);
                        }
                    }
                } else {
                    self.held = Some(wp);
                    self.pending = None;
                    self.reset_stall(player_pos, wp);
                }

                let active = self.held?;
                self.update_stall(player_pos, active, dt);
                Some(StabilizedWaypoint {
                    pos: active,
                    holding_inertia,
                    dropout_elapsed_s: 0.0,
                    rejected_glitch,
                    stalled: self.stall_s >= self.cfg.stall_timeout_s,
                    stall_s: self.stall_s,
                })
            }
        }
    }

    fn reset_stall(&mut self, player_pos: [f32; 3], target: [f32; 3]) {
        self.best_dist_m = d3(player_pos, target);
        self.stall_s = 0.0;
    }

    fn update_stall(&mut self, player_pos: [f32; 3], target: [f32; 3], dt: f32) {
        let cur_dist = d3(player_pos, target);
        if cur_dist <= self.cfg.arrival_radius_m {
            self.best_dist_m = cur_dist;
            self.stall_s = 0.0;
        } else if cur_dist + self.cfg.stall_progress_m <= self.best_dist_m {
            self.best_dist_m = cur_dist;
            self.stall_s = 0.0;
        } else {
            self.best_dist_m = self.best_dist_m.min(cur_dist);
            self.stall_s += dt;
        }
    }
}

#[inline]
fn is_reversed(origin: [f32; 3], a: [f32; 3], b: [f32; 3]) -> bool {
    let va = [a[0] - origin[0], a[1] - origin[1], a[2] - origin[2]];
    let vb = [b[0] - origin[0], b[1] - origin[1], b[2] - origin[2]];
    let la = (va[0] * va[0] + va[1] * va[1] + va[2] * va[2]).sqrt();
    let lb = (vb[0] * vb[0] + vb[1] * vb[1] + vb[2] * vb[2]).sqrt();
    if la < 1e-3 || lb < 1e-3 {
        return false;
    }
    let dot = (va[0] * vb[0] + va[1] * vb[1] + va[2] * vb[2]) / (la * lb);
    dot < -0.35
}

/// Projects intermediate HUD doorway portal waypoints (`d3(wp, final_goal) > 12 m`) cleanly
/// THROUGH the doorway into the next tile (`+2.5..6.0 m` along the verified open corridor axis).
///
/// Prevents the agent from braking and orbiting on the doorway threshold (`d3(player, wp) < 1.35 m`),
/// where `near_goal` would otherwise reset `stuck_s = 0` and keep the player outside Warframe's
/// tile-portal advance trigger volume.
#[derive(Clone, Debug, Default)]
pub struct PortalPassthrough {
    tracked_wp: Option<[f32; 3]>,
    approach_dir: Option<[f32; 2]>,
    projected_pos: Option<[f32; 3]>,
    dwell_reprojected: bool,
    dwell_s: f32,
}

impl PortalPassthrough {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.tracked_wp = None;
        self.approach_dir = None;
        self.projected_pos = None;
        self.dwell_reprojected = false;
        self.dwell_s = 0.0;
    }

    pub fn project(
        &mut self,
        player: [f32; 3],
        wp: [f32; 3],
        final_goal: [f32; 3],
        dt_s: f32,
        geom: Option<&Geometry>,
    ) -> [f32; 3] {
        // Final objective / extraction pad: navigate directly to the exact point without overshoot.
        if d3(wp, final_goal) <= 12.0 {
            self.reset();
            return wp;
        }

        if self.tracked_wp.is_none_or(|prev| d3(prev, wp) > 3.0) {
            self.tracked_wp = Some(wp);
            self.approach_dir = None;
            self.projected_pos = None;
            self.dwell_reprojected = false;
            self.dwell_s = 0.0;
        }

        // Do not project across different vertical floors (elevators, shafts, multi-tier rooms),
        // with hysteresis once cached so normal BulletJump vertical arcs never toggle projection.
        let y_limit = if self.projected_pos.is_some() { 8.5 } else { 5.0 };
        if (player[1] - wp[1]).abs() > y_limit {
            return wp;
        }

        let dx = wp[0] - player[0];
        let dz = wp[2] - player[2];
        let dist_xz = dx.hypot(dz);
        if self.approach_dir.is_none() && dist_xz >= 2.5 {
            self.approach_dir = Some([dx / dist_xz, dz / dist_xz]);
        }

        if dist_xz <= 4.5 {
            self.dwell_s += dt_s.clamp(0.001, 0.5);
        }

        // Reuse the cached portal projection for this doorway so approaching it never jitters
        // `local_target` and triggers redundant `target_shifted` corridor rebuilds.
        let need_dwell_reproject = self.dwell_s >= 1.5 && !self.dwell_reprojected;
        if !need_dwell_reproject {
            if let Some(cached) = self.projected_pos {
                return cached;
            }
        }

        let goal_dx = final_goal[0] - wp[0];
        let goal_dz = final_goal[2] - wp[2];
        let goal_len = goal_dx.hypot(goal_dz);
        let goal_dir = if goal_len > 1e-3 {
            [goal_dx / goal_len, goal_dz / goal_len]
        } else {
            [0.0, 1.0]
        };
        let fwd = self.approach_dir.unwrap_or(goal_dir);

        let mut cands: Vec<[f32; 2]> = Vec::with_capacity(14);
        let base_yaw = fwd[0].atan2(fwd[1]);
        for &deg in &[0.0f32, 22.0, -22.0, 44.0, -44.0] {
            let y = base_yaw + deg.to_radians();
            cands.push([y.sin(), y.cos()]);
        }
        cands.push(goal_dir);
        if self.dwell_s >= 1.5 {
            for k in 0..8 {
                let y = (k as f32) * std::f32::consts::FRAC_PI_4;
                let d = [y.sin(), y.cos()];
                // Exclude retreating straight back into the room we came from.
                if d[0] * (-fwd[0]) + d[1] * (-fwd[1]) < 0.55 {
                    cands.push(d);
                }
            }
        }

        let origin = [wp[0], wp[1] + 0.65, wp[2]];
        let probe_len = 11.0f32;
        let mut best_dir = fwd;
        let mut best_clear = 0.0f32;
        let mut best_score = f32::NEG_INFINITY;

        for d in cands {
            let clear = geom.map_or(probe_len, |g| {
                let end = [origin[0] + d[0] * probe_len, origin[1], origin[2] + d[1] * probe_len];
                g.raycast(origin, end).map_or(probe_len, |t| t * probe_len)
            });
            if clear < 1.8 {
                continue;
            }
            let check_d = (clear - 0.5).clamp(1.5, 4.0);
            let floor_ok = geom.map_or(true, |g| {
                let px = wp[0] + d[0] * check_d;
                let pz = wp[2] + d[1] * check_d;
                g.raycast([px, wp[1] + 1.2, pz], [px, wp[1] - 4.5, pz]).is_some()
            });
            let align_fwd = d[0] * fwd[0] + d[1] * fwd[1];
            let align_goal = d[0] * goal_dir[0] + d[1] * goal_dir[1];
            let floor_bonus = if floor_ok { 2.0 } else { 0.0 };
            let score = clear * (0.45 + 0.55 * align_fwd.max(-0.2)) + 0.35 * align_goal + floor_bonus;
            if score > best_score {
                best_score = score;
                best_dir = d;
                best_clear = clear;
            }
        }

        if need_dwell_reproject {
            self.dwell_reprojected = true;
        }
        let projected = if best_score == f32::NEG_INFINITY {
            wp
        } else {
            let push = (best_clear - 0.6).clamp(3.5, 9.0);
            [wp[0] + best_dir[0] * push, wp[1], wp[2] + best_dir[1] * push]
        };
        self.projected_pos = Some(projected);
        projected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_passthrough_caches_projection_across_approach() {
        let mut pp = PortalPassthrough::new();
        let wp = [0.0, 0.0, 20.0];
        let goal = [0.0, 0.0, 80.0];
        let p0 = pp.project([0.0, 0.0, 0.0], wp, goal, 0.05, None);
        let p1 = pp.project([2.5, 0.0, 12.0], wp, goal, 0.05, None);
        let p2 = pp.project([-2.5, 0.0, 17.0], wp, goal, 0.05, None);
        assert!(p0[2] > wp[2] + 3.0, "must project past doorway threshold: {p0:?}");
        assert_eq!(p0, p1, "cached projection must not jitter on approach");
        assert_eq!(p0, p2, "cached projection must stay stable until dwell or wp change");
    }

    #[test]
    fn portal_passthrough_does_not_project_across_vertical_floors() {
        let mut pp = PortalPassthrough::new();
        let wp = [0.0, 10.0, 20.0];
        let goal = [0.0, 10.0, 80.0];

        // Doorway > 5.0 m above player: must not project across floors.
        let p_below = pp.project([0.0, 4.0, 10.0], wp, goal, 0.05, None);
        assert_eq!(p_below, wp, "doorway > 5.0 m above player must not be projected");

        // Doorway > 5.0 m below player: must not project across floors.
        let p_above = pp.project([0.0, 16.0, 10.0], wp, goal, 0.05, None);
        assert_eq!(p_above, wp, "doorway > 5.0 m below player must not be projected");

        // Once on the same floor (|dy| <= 5.0 m), doorway projects immediately regardless of horizontal distance.
        let p_same = pp.project([0.0, 9.5, -15.0], wp, goal, 0.05, None);
        assert!(
            p_same[2] > wp[2] + 3.0,
            "same-floor doorway must project past threshold even from > 24 m away: {p_same:?}"
        );
    }

    #[test]
    fn back_flip_requires_ten_ticks_while_forward_jump_confirms_in_three() {
        let mut stab = HudWaypointStabilizer::default();
        let player = [0.0, 0.0, 0.0];
        let wp_fwd = [0.0, 0.0, 45.0];
        let wp_back = [0.0, 0.0, -7.0];

        let init = stab.update(Some(wp_fwd), player, 0.05).unwrap();
        assert_eq!(init.pos, wp_fwd);

        // 9 consecutive back-flip ticks must all be rejected (holding forward waypoint).
        for tick in 1..=9 {
            let out = stab.update(Some(wp_back), player, 0.05).unwrap();
            assert!(
                out.rejected_glitch,
                "back-flip tick {tick}/10 must still be rejected"
            );
            assert_eq!(
                out.pos, wp_fwd,
                "back-flip tick {tick}/10 must hold forward waypoint"
            );
        }
        // 10th consecutive back-flip tick confirms the reversal.
        let confirm = stab.update(Some(wp_back), player, 0.05).unwrap();
        assert!(!confirm.rejected_glitch, "10th back-flip tick must confirm");
        assert_eq!(confirm.pos, wp_back);

        // Forward jump (> glitch_jump_m, not reversed) still confirms quickly in 3 ticks.
        let mut fwd_stab = HudWaypointStabilizer::default();
        let _ = fwd_stab.update(Some([0.0, 0.0, 20.0]), player, 0.05).unwrap();
        let wp_next = [0.0, 0.0, 60.0];
        assert!(fwd_stab.update(Some(wp_next), player, 0.05).unwrap().rejected_glitch);
        assert!(fwd_stab.update(Some(wp_next), player, 0.05).unwrap().rejected_glitch);
        let fwd_confirm = fwd_stab.update(Some(wp_next), player, 0.05).unwrap();
        assert!(!fwd_confirm.rejected_glitch, "forward jump must confirm on 3rd tick");
        assert_eq!(fwd_confirm.pos, wp_next);
    }
}


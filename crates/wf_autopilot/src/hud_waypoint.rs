//! Hysteresis & inertia stabilizer for live HUD doorway waypoints (Issue #72).
//!
//! - Holds the last valid doorway waypoint across short HUD dropouts (`1.0–3.0 s`, default `2.5 s`).
//! - Filters single-frame glitch jumps and sudden backward flips until confirmed across `confirm_ticks`.
//! - Tracks stall / no-progress toward the stabilized waypoint so `Movement Core` can escalate to
//!   `EscapeSolver` + `TabooMemory`.

use serde::{Deserialize, Serialize};
use wf_spatial::d3;

/// Configuration for [`HudWaypointStabilizer`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HudWaypointConfig {
    /// How long to hold the last valid waypoint when the HUD signal drops out (`1.0–3.0 s`).
    pub dropout_hold_s: f32,
    /// Distance jump (meters) treated as a potential glitch when far from the current waypoint.
    pub glitch_jump_m: f32,
    /// Consecutive consistent ticks required to accept a sudden jump or back-flip.
    pub confirm_ticks: u8,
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
                        let req = self.cfg.confirm_ticks.max(1);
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

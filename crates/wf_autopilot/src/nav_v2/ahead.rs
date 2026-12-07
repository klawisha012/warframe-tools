//! 30 m corridor `AheadWindow` with single forward 3D capsule sweep confirmation (`#161`).

use wf_spatial::d3;
use wf_spatial::local_3d::Local3DPath;
use wf_spatial::navmesh::{CorridorEdgeKind, CorridorSegment, ParkourLinkKind};
use wf_spatial::physx::{Capsule, DynamicObstacle, DynamicObstacleKind, Geometry};

use crate::physics::seg_aabb_hit;

pub const LOOKAHEAD_HORIZON_M: f32 = 30.0;
pub const STRAIGHT_TURN_LIMIT_RAD: f32 = 25.0 * std::f32::consts::PI / 180.0;
pub const STRAIGHT_MIN_WIDTH_M: f32 = 1.1;
pub const STRAIGHT_MIN_CEIL_H_M: f32 = 2.25;
pub const LOW_VENT_CEIL_H_M: f32 = 1.85;
pub const DOORWAY_LINTEL_DEFAULT_H_M: f32 = 2.40;

const NEAR_ENVELOPE_M: f32 = 3.5;
const SWEEP_LIFT_M: f32 = 0.55;
const SWEEP_CAP_R_M: f32 = 0.36;
const SWEEP_CAP_H_M: f32 = 1.15;
const DOORWAY_WIDTH_M: f32 = 2.20;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CorridorEvent {
    Clear,
    Corner { angle_rad: f32, dist_m: f32 },
    Doorway { dist_m: f32, lintel_h_m: f32 },
    LowVent { dist_m: f32, ceil_h_m: f32 },
    ParkourEdge { kind: ParkourLinkKind, dist_m: f32, link_user_id: Option<u32> },
    StopGoal { pos: [f32; 3], dist_m: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AheadWindow {
    pub straight_clear_m: f32,
    pub min_ceil_h: f32,
    pub min_width: f32,
    pub next_event: CorridorEvent,
    pub lateral_err_m: f32,
    pub chord_dir_xz: [f32; 2],
    pub post_corner_dir_xz: [f32; 2],
    pub lookahead_pt: [f32; 3],
    pub active_seg_idx: usize,
    pub active_link_id: Option<u32>,
    pub dist_to_goal_m: f32,
    pub open_doorway_exit: bool,
    pub doorway_ahead: bool,
    pub projected_pt: [f32; 3],
}

impl AheadWindow {
    /// Summarizes up to `30 m` ahead along `path` in `< 0.05 ms`, confirmed by a single forward
    /// 3D capsule sweep against static `Geometry` and blocking `DynamicObstacle`s (`TallPillar`
    /// and `PopUpBarrier`; `DoorLeaf` stays passable).
    pub fn compute(
        pos: [f32; 3],
        path: &Local3DPath,
        stop_goal: Option<[f32; 3]>,
        lookahead_dist_m: f32,
        geom: Option<&Geometry>,
        dynamics: &[DynamicObstacle],
    ) -> Self {
        Self::compute_inner(pos, path, None, stop_goal, lookahead_dist_m, geom, dynamics)
    }

    /// Windowed variant of [`AheadWindow::compute`] that projects onto a local segment window
    /// around `hint_seg_idx` first (preventing multi-floor loop jumps and full-path scans),
    /// falling back to a full scan only when `pos` is off-corridor.
    pub fn compute_with_hint(
        pos: [f32; 3],
        path: &Local3DPath,
        hint_seg_idx: usize,
        stop_goal: Option<[f32; 3]>,
        lookahead_dist_m: f32,
        geom: Option<&Geometry>,
        dynamics: &[DynamicObstacle],
    ) -> Self {
        Self::compute_inner(
            pos,
            path,
            Some(hint_seg_idx),
            stop_goal,
            lookahead_dist_m,
            geom,
            dynamics,
        )
    }

    fn compute_inner(
        pos: [f32; 3],
        path: &Local3DPath,
        hint_seg_idx: Option<usize>,
        stop_goal: Option<[f32; 3]>,
        lookahead_dist_m: f32,
        geom: Option<&Geometry>,
        dynamics: &[DynamicObstacle],
    ) -> Self {
        if path.pts.len() < 2 {
            let target = stop_goal.or_else(|| path.pts.first().copied()).unwrap_or(pos);
            let dir = norm_xz_or([target[0] - pos[0], target[2] - pos[2]], [0.0, 1.0]);
            let dist = d3(pos, target);
            let next_event = match stop_goal {
                Some(sg) if dist <= LOOKAHEAD_HORIZON_M => {
                    CorridorEvent::StopGoal { pos: sg, dist_m: dist }
                }
                _ => CorridorEvent::Clear,
            };
            return Self {
                straight_clear_m: 0.0,
                min_ceil_h: 4.0,
                min_width: 4.0,
                next_event,
                lateral_err_m: 0.0,
                chord_dir_xz: dir,
                post_corner_dir_xz: dir,
                lookahead_pt: target,
                active_seg_idx: 0,
                active_link_id: None,
                dist_to_goal_m: dist,
                open_doorway_exit: false,
                doorway_ahead: false,
                projected_pt: target,
            };
        }

        let num_segs = path.pts.len() - 1;
        let (mut active_seg_idx, mut best_t, mut proj) = match hint_seg_idx {
            Some(hint) => project_onto_polyline_windowed(pos, &path.pts, hint),
            None => project_onto_polyline(pos, &path.pts),
        };

        // Advance cleanly onto the next leg when sitting right on a corner/junction vertex so
        // `chord_dir_xz` points down the new leg instead of the exhausted previous one.
        while active_seg_idx + 1 < num_segs
            && d3(proj, path.pts[active_seg_idx + 1]) < 0.20
        {
            active_seg_idx += 1;
            best_t = 0.0;
            proj = path.pts[active_seg_idx];
        }

        let active_meta = segment_meta(path, active_seg_idx);
        let active_link_id = active_meta.link_user_id;

        // Compute remaining polyline distance to the path end.
        let mut dist_to_goal_m = d3(proj, path.pts[active_seg_idx + 1]);
        for i in (active_seg_idx + 1)..num_segs {
            dist_to_goal_m += d3(path.pts[i], path.pts[i + 1]);
        }

        // Compute forward lookahead point along the centerline, clamping back toward the active
        // corridor vertex if pure pursuit would cut through an inner corner wall.
        let clamped_la = lookahead_dist_m.clamp(1.0, LOOKAHEAD_HORIZON_M);
        let mut lookahead_pt = walk_lookahead(&path.pts, active_seg_idx, proj, clamped_la);
        if let Some(g) = geom {
            let a = [pos[0], pos[1] + SWEEP_LIFT_M, pos[2]];
            let b = [lookahead_pt[0], lookahead_pt[1] + SWEEP_LIFT_M, lookahead_pt[2]];
            let cap = Capsule {
                radius: SWEEP_CAP_R_M,
                height: SWEEP_CAP_H_M,
            };
            if g.capsule_sweep(a, b, cap).is_some() {
                let next_v = path.pts[active_seg_idx + 1];
                let seg_rem = d3(proj, next_v);
                if seg_rem > 0.25 {
                    let b_next = [next_v[0], next_v[1] + SWEEP_LIFT_M, next_v[2]];
                    if g.capsule_sweep(a, b_next, cap).is_none() {
                        lookahead_pt = next_v;
                    } else {
                        lookahead_pt = walk_lookahead(
                            &path.pts,
                            active_seg_idx,
                            proj,
                            (seg_rem * 0.5).max(0.5),
                        );
                    }
                }
            }
        }

        // Compute initial forward tangent and clearance-centered straight chord direction.
        let base_dir_xz = initial_corridor_dir_xz(path, active_seg_idx, proj)
            .unwrap_or([0.0, 1.0]);
        let chord_dir_xz = compute_straight_chord_dir(path, active_seg_idx, proj, base_dir_xz);

        // Signed lateral offset (+ right of chord_dir_xz, - left), exact magnitude = dxz(pos, proj).
        let right_xz = [chord_dir_xz[1], -chord_dir_xz[0]];
        let off_x = pos[0] - proj[0];
        let off_z = pos[2] - proj[2];
        let off_mag = off_x.hypot(off_z);
        let side = off_x * right_xz[0] + off_z * right_xz[1];
        let lateral_err_m = if off_mag <= 1e-5 {
            0.0
        } else if side.abs() > 1e-5 {
            off_mag.copysign(side)
        } else {
            off_mag
        };

        // Check if we are currently inside or just exited a Doorway segment.
        let dist_from_seg_start = d3(path.pts[active_seg_idx], proj);
        let prev_is_doorway = active_seg_idx > 0
            && dist_from_seg_start <= 3.0
            && matches!(segment_meta(path, active_seg_idx - 1).edge_kind, CorridorEdgeKind::Doorway);
        let mut open_doorway_exit =
            matches!(active_meta.edge_kind, CorridorEdgeKind::Doorway) || prev_is_doorway;
        let mut doorway_ahead = matches!(active_meta.edge_kind, CorridorEdgeKind::Doorway);

        // Walk up to 30 m ahead along the corridor to gather straight_clear_m, min_ceil_h,
        // min_width, nearest event, and post_corner_dir_xz.
        let mut traveled_m = 0.0f32;
        let mut straight_clear_m = 0.0f32;
        let mut straight_broken = false;
        let mut straight_end_y = proj[1];
        let mut straight_peak_y = proj[1];
        let mut min_ceil_h = f32::INFINITY;
        let mut min_width = f32::INFINITY;
        let mut post_corner_dir_xz: Option<[f32; 2]> = None;

        // (dist_m, priority_rank_lower_is_higher, event)
        let mut best_event: Option<(f32, u8, CorridorEvent)> = None;
        let mut offer_event = |dist: f32, prio: u8, ev: CorridorEvent| {
            if dist > LOOKAHEAD_HORIZON_M {
                return;
            }
            let replace = match best_event {
                None => true,
                Some((bd, bp, _)) => dist + 0.05 < bd || ((dist - bd).abs() <= 0.05 && prio < bp),
            };
            if replace {
                best_event = Some((dist, prio, ev));
            }
        };

        let mut cur_pt = proj;
        for i in active_seg_idx..num_segs {
            if traveled_m >= LOOKAHEAD_HORIZON_M {
                break;
            }
            let seg_start_dist = traveled_m;
            let next_pt = path.pts[i + 1];
            let seg_len = d3(cur_pt, next_pt);
            let meta = segment_meta(path, i);

            // Check segment-entry events & straight-clear blockers.
            let is_parkour = matches!(meta.edge_kind, CorridorEdgeKind::Parkour(_));
            let is_low_vent =
                matches!(meta.edge_kind, CorridorEdgeKind::LowVent) || meta.ceiling_h_m < LOW_VENT_CEIL_H_M;
            let is_doorway = matches!(meta.edge_kind, CorridorEdgeKind::Doorway)
                || (!is_parkour && !is_low_vent && meta.portal_width_m < DOORWAY_WIDTH_M);

            let seg_dir = norm_xz([next_pt[0] - cur_pt[0], next_pt[2] - cur_pt[2]]);
            let seg_horiz = (next_pt[0] - cur_pt[0]).hypot(next_pt[2] - cur_pt[2]);
            let is_micro_jog = !is_parkour && seg_horiz < 0.90 && i + 1 < num_segs;
            let cum_angle = if is_micro_jog {
                let sustain = walk_lookahead(&path.pts, i + 1, next_pt, 2.0);
                norm_xz([sustain[0] - cur_pt[0], sustain[2] - cur_pt[2]])
                    .map_or(0.0, |d| angle_between_xz(chord_dir_xz, d))
            } else {
                seg_dir.map_or(0.0, |d| angle_between_xz(chord_dir_xz, d))
            };

            if let CorridorEdgeKind::Parkour(kind) = meta.edge_kind {
                offer_event(
                    seg_start_dist,
                    1,
                    CorridorEvent::ParkourEdge {
                        kind,
                        dist_m: seg_start_dist,
                        link_user_id: meta.link_user_id,
                    },
                );
            } else if is_low_vent {
                offer_event(
                    seg_start_dist,
                    2,
                    CorridorEvent::LowVent {
                        dist_m: seg_start_dist,
                        ceil_h_m: meta.ceiling_h_m,
                    },
                );
            } else if is_doorway {
                offer_event(
                    seg_start_dist,
                    3,
                    CorridorEvent::Doorway {
                        dist_m: seg_start_dist,
                        lintel_h_m: if meta.ceiling_h_m.is_finite() && meta.ceiling_h_m > 0.0 {
                            meta.ceiling_h_m
                        } else {
                            DOORWAY_LINTEL_DEFAULT_H_M
                        },
                    },
                );
                if seg_start_dist <= 3.0 {
                    open_doorway_exit = true;
                }
                if !straight_broken {
                    doorway_ahead = true;
                }
            }

            let seg_breaks_straight = is_parkour
                || meta.portal_width_m < STRAIGHT_MIN_WIDTH_M
                || meta.ceiling_h_m < STRAIGHT_MIN_CEIL_H_M
                || (i > active_seg_idx && cum_angle > STRAIGHT_TURN_LIMIT_RAD);

            // Include segment clearance/ceiling in the active envelope if it is the current
            // segment, part of the unbroken straightaway, or within the near entry horizon.
            if i == active_seg_idx || !seg_breaks_straight && !straight_broken || seg_start_dist < NEAR_ENVELOPE_M {
                min_ceil_h = min_ceil_h.min(meta.ceiling_h_m);
                min_width = min_width.min(meta.portal_width_m);
            }

            if seg_breaks_straight {
                straight_broken = true;
            }

            let step_len = seg_len.min(LOOKAHEAD_HORIZON_M - traveled_m);
            let frac = if seg_len > 1e-4 { step_len / seg_len } else { 1.0 };
            let reached_pt = [
                cur_pt[0] + (next_pt[0] - cur_pt[0]) * frac,
                cur_pt[1] + (next_pt[1] - cur_pt[1]) * frac,
                cur_pt[2] + (next_pt[2] - cur_pt[2]) * frac,
            ];
            traveled_m += step_len;

            if !straight_broken {
                straight_clear_m = traveled_m;
                straight_end_y = reached_pt[1];
                straight_peak_y = straight_peak_y.max(reached_pt[1]);
            }

            // Check corner turn at the end of segment `i` (into `i + 1`).
            if i + 1 < num_segs && frac >= 0.999 {
                let next_seg_p2 = path.pts[i + 2];
                let next_horiz = (next_seg_p2[0] - next_pt[0]).hypot(next_seg_p2[2] - next_pt[2]);
                let next_meta = segment_meta(path, i + 1);
                let next_is_micro_jog = !matches!(next_meta.edge_kind, CorridorEdgeKind::Parkour(_))
                    && next_horiz < 0.90
                    && i + 2 < num_segs;
                let eff_turn = if next_is_micro_jog {
                    // Doorway-threshold micro-chamfer (< 0.9 m): only treat as a corner if the
                    // sustained 2.0 m corridor heading past the bevel turns > 25 deg.
                    let sustain = walk_lookahead(&path.pts, i + 1, next_pt, 2.0);
                    norm_xz([sustain[0] - next_pt[0], sustain[2] - next_pt[2]])
                        .map_or(0.0, |d| angle_between_xz(chord_dir_xz, d))
                } else {
                    let turn_rad = seg_turn_angle(path, i, meta.turn_angle_rad);
                    let next_dir = norm_xz([
                        next_seg_p2[0] - next_pt[0],
                        next_seg_p2[2] - next_pt[2],
                    ]);
                    let next_cum = next_dir.map_or(0.0, |d| angle_between_xz(chord_dir_xz, d));
                    turn_rad.max(next_cum)
                };
                if eff_turn > STRAIGHT_TURN_LIMIT_RAD {
                    offer_event(
                        traveled_m,
                        4,
                        CorridorEvent::Corner {
                            angle_rad: eff_turn,
                            dist_m: traveled_m,
                        },
                    );
                    if post_corner_dir_xz.is_none() {
                        post_corner_dir_xz =
                            Some(compute_post_corner_dir(path, i + 1, chord_dir_xz));
                    }
                    straight_broken = true;
                }
            }

            cur_pt = next_pt;
        }

        // Factor in explicit StopGoal (precision arrival / interact target).
        if let Some(sg) = stop_goal {
            let path_end = *path.pts.last().unwrap();
            let stop_dist = if d3(path_end, sg) < 2.0 {
                dist_to_goal_m
            } else {
                d3(pos, sg)
            };
            straight_clear_m = straight_clear_m.min(stop_dist);
            offer_event(
                stop_dist,
                0,
                CorridorEvent::StopGoal {
                    pos: sg,
                    dist_m: stop_dist,
                },
            );
        }

        // Single forward 3D capsule sweep confirmation against Geometry + blocking Dynamics.
        // Aim toward the corridor centerline `sweep_len` ahead (not a wall-parallel ray from an
        // off-center `pos`) and lift over intermediate stair/ramp crests so doorways & ramps keep
        // full straight clearance while pillars/barriers on the path still clamp immediately.
        // If a long (> 6.5 m) chord clips early on a gentle bend or distant stair riser, confirm
        // a shorter <= 8.0 m chord along the centerline so medium straights still fire GroundRoll/AirRoll.
        if straight_clear_m > 0.25 && (geom.is_some() || !dynamics.is_empty()) {
            let sweep_len = straight_clear_m.min(18.0);
            let sweep_target = walk_lookahead(&path.pts, active_seg_idx, proj, sweep_len);
            let start_y = pos[1].max(proj[1] + SWEEP_LIFT_M);
            let target_y = sweep_target[1].max(straight_end_y).max(straight_peak_y);
            let end_y = (target_y + SWEEP_LIFT_M)
                .clamp(start_y - sweep_len * 0.35, start_y + sweep_len * 0.35);
            let sweep_a = [pos[0], start_y, pos[2]];
            let sweep_b = [sweep_target[0], end_y, sweep_target[2]];
            if let Some(t) = sweep_corridor_forward(sweep_a, sweep_b, geom, dynamics) {
                let actual_len = d3(sweep_a, sweep_b).max(0.1);
                let mut clear = (t * actual_len - SWEEP_CAP_R_M).max(0.0);
                if sweep_len > 6.5 && clear < 6.5 {
                    // Cap fallback below `BJ_MIN_STRAIGHT_M` (7.5 m) so curves/stairs whose 18 m
                    // sweep clipped recover fast GroundRoll (>= 4.5 m) without launching blind BJs
                    // into walls. If slightly off-center near a jamb, shift start <= 0.25 m toward
                    // `proj` (raycast-verified) so doorway grazes don't zero out GroundRoll.
                    let mut short_a = sweep_a;
                    if lateral_err_m.abs() > 0.30 {
                        let to_proj_x = proj[0] - pos[0];
                        let to_proj_z = proj[2] - pos[2];
                        let to_proj_len = to_proj_x.hypot(to_proj_z);
                        if to_proj_len > 0.10 {
                            let step = to_proj_len.min(0.25);
                            let cand = [
                                pos[0] + (to_proj_x / to_proj_len) * step,
                                start_y,
                                pos[2] + (to_proj_z / to_proj_len) * step,
                            ];
                            if geom.is_none_or(|g| g.raycast(sweep_a, cand).is_none()) {
                                short_a = cand;
                            }
                        }
                    }
                    let short_len = straight_clear_m.min(6.8);
                    let short_target = walk_lookahead(&path.pts, active_seg_idx, proj, short_len);
                    let short_end_y = (short_target[1] + SWEEP_LIFT_M)
                        .clamp(start_y - short_len * 0.35, start_y + short_len * 0.35);
                    let short_b = [short_target[0], short_end_y, short_target[2]];
                    let short_clear = match sweep_corridor_forward(short_a, short_b, geom, dynamics) {
                        None => short_len,
                        Some(ts) => (ts * d3(short_a, short_b).max(0.1) - SWEEP_CAP_R_M).max(0.0),
                    };
                    clear = clear.max(short_clear);
                }
                straight_clear_m = straight_clear_m.min(clear);
            }
        }

        let _ = best_t;
        Self {
            straight_clear_m,
            min_ceil_h: if min_ceil_h.is_finite() { min_ceil_h } else { 4.0 },
            min_width: if min_width.is_finite() { min_width } else { 4.0 },
            next_event: best_event.map_or(CorridorEvent::Clear, |(_, _, e)| e),
            lateral_err_m,
            chord_dir_xz,
            post_corner_dir_xz: post_corner_dir_xz.unwrap_or(chord_dir_xz),
            lookahead_pt,
            active_seg_idx,
            active_link_id,
            dist_to_goal_m,
            open_doorway_exit,
            doorway_ahead,
            projected_pt: proj,
        }
    }
}

/// Single forward airborne-profile 3D capsule sweep against static `Geometry` + blocking
/// `DynamicObstacle`s (`TallPillar` and `PopUpBarrier`; `DoorLeaf` & `MovingPlatform` passable).
pub(crate) fn sweep_corridor_forward(
    a: [f32; 3],
    b: [f32; 3],
    geom: Option<&Geometry>,
    dynamics: &[DynamicObstacle],
) -> Option<f32> {
    let mut best_t: Option<f32> = None;

    for obs in dynamics {
        if !obs.has_valid_bounds()
            || !matches!(
                obs.kind,
                DynamicObstacleKind::TallPillar | DynamicObstacleKind::PopUpBarrier
            )
        {
            continue;
        }
        let lo = [
            obs.lo[0] - SWEEP_CAP_R_M,
            obs.lo[1] - SWEEP_CAP_H_M,
            obs.lo[2] - SWEEP_CAP_R_M,
        ];
        let hi = [
            obs.hi[0] + SWEEP_CAP_R_M,
            obs.hi[1],
            obs.hi[2] + SWEEP_CAP_R_M,
        ];
        let starts_inside = a[0] >= lo[0]
            && a[0] <= hi[0]
            && a[1] >= lo[1]
            && a[1] <= hi[1]
            && a[2] >= lo[2]
            && a[2] <= hi[2];
        if starts_inside {
            let cx = 0.5 * (obs.lo[0] + obs.hi[0]);
            let cz = 0.5 * (obs.lo[2] + obs.hi[2]);
            let da = (a[0] - cx).hypot(a[2] - cz);
            let db = (b[0] - cx).hypot(b[2] - cz);
            if db > da + 0.02 {
                continue;
            }
        }
        if let Some(t) = seg_aabb_hit(a, b, lo, hi) {
            best_t = Some(best_t.map_or(t, |bt| bt.min(t)));
        }
    }

    if let Some(g) = geom {
        let cap = Capsule {
            radius: SWEEP_CAP_R_M,
            height: SWEEP_CAP_H_M,
        };
        if let Some(t) = g.capsule_sweep(a, b, cap) {
            best_t = Some(best_t.map_or(t, |bt| bt.min(t)));
        }
    }

    best_t
}

fn project_onto_polyline(pos: [f32; 3], pts: &[[f32; 3]]) -> (usize, f32, [f32; 3]) {
    let (seg, t, proj, _) = project_onto_polyline_range(pos, pts, 0, pts.len() - 1);
    (seg, t, proj)
}

fn project_onto_polyline_windowed(
    pos: [f32; 3],
    pts: &[[f32; 3]],
    hint_seg_idx: usize,
) -> (usize, f32, [f32; 3]) {
    const WINDOW_BACK: usize = 2;
    const WINDOW_FWD: usize = 6;
    const OFF_CORRIDOR_FALLBACK_M2: f32 = 4.5 * 4.5;

    let num_segs = pts.len() - 1;
    let hint = hint_seg_idx.min(num_segs - 1);
    let lo = hint.saturating_sub(WINDOW_BACK);
    let hi_excl = (hint + WINDOW_FWD + 1).min(num_segs);
    let (seg, t, proj, d2) = project_onto_polyline_range(pos, pts, lo, hi_excl);

    // Fall back to a full scan only if off-corridor or clipped past the forward window edge.
    let hit_fwd_edge = seg + 1 == hi_excl && hi_excl < num_segs && t >= 0.999 && d2 > 0.25;
    if d2 <= OFF_CORRIDOR_FALLBACK_M2 && !hit_fwd_edge {
        (seg, t, proj)
    } else {
        project_onto_polyline(pos, pts)
    }
}

fn project_onto_polyline_range(
    pos: [f32; 3],
    pts: &[[f32; 3]],
    start_seg: usize,
    end_seg_excl: usize,
) -> (usize, f32, [f32; 3], f32) {
    let mut best_seg = start_seg;
    let mut best_t = 0.0f32;
    let mut best_proj = pts[start_seg];
    let mut best_d2 = f32::INFINITY;
    for i in start_seg..end_seg_excl {
        let a = pts[i];
        let b = pts[i + 1];
        let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let l2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        let t = if l2 > 1e-6 {
            (((pos[0] - a[0]) * d[0] + (pos[1] - a[1]) * d[1] + (pos[2] - a[2]) * d[2]) / l2)
                .clamp(0.0, 1.0)
        } else {
            0.0
        };
        let proj = [a[0] + d[0] * t, a[1] + d[1] * t, a[2] + d[2] * t];
        let dx = pos[0] - proj[0];
        let dy = pos[1] - proj[1];
        let dz = pos[2] - proj[2];
        let d2 = dx * dx + dy * dy + dz * dz;
        if d2 < best_d2 {
            best_d2 = d2;
            best_seg = i;
            best_t = t;
            best_proj = proj;
        }
    }
    (best_seg, best_t, best_proj, best_d2)
}

fn walk_lookahead(pts: &[[f32; 3]], start_seg: usize, start_pt: [f32; 3], dist_m: f32) -> [f32; 3] {
    let mut rem = dist_m;
    let mut cur = start_pt;
    for i in start_seg..pts.len() - 1 {
        let next = pts[i + 1];
        let seg = d3(cur, next);
        if seg >= rem && seg > 1e-4 {
            let k = rem / seg;
            return [
                cur[0] + (next[0] - cur[0]) * k,
                cur[1] + (next[1] - cur[1]) * k,
                cur[2] + (next[2] - cur[2]) * k,
            ];
        }
        rem -= seg;
        cur = next;
    }
    *pts.last().unwrap()
}

fn segment_meta(path: &Local3DPath, idx: usize) -> CorridorSegment {
    if let Some(&seg) = path.segments.get(idx) {
        return seg;
    }
    let a = path.pts[idx];
    let b = path.pts[idx + 1];
    let is_jump = path.jumps.get(idx).copied().unwrap_or(false);
    let edge_kind = if is_jump {
        let dy = b[1] - a[1];
        if dy > 0.5 {
            CorridorEdgeKind::Parkour(ParkourLinkKind::Climb)
        } else if dy < -0.5 {
            CorridorEdgeKind::Parkour(ParkourLinkKind::Drop)
        } else {
            CorridorEdgeKind::Parkour(ParkourLinkKind::Vault)
        }
    } else {
        CorridorEdgeKind::Walk
    };
    let turn_angle_rad = geom_turn_angle(&path.pts, idx);
    CorridorSegment {
        portal_width_m: 4.0,
        ceiling_h_m: 4.0,
        turn_angle_rad,
        edge_kind,
        link_user_id: None,
    }
}

fn geom_turn_angle(pts: &[[f32; 3]], idx: usize) -> f32 {
    if idx + 2 >= pts.len() {
        return 0.0;
    }
    let d0 = norm_xz([pts[idx + 1][0] - pts[idx][0], pts[idx + 1][2] - pts[idx][2]]);
    let d1 = norm_xz([pts[idx + 2][0] - pts[idx + 1][0], pts[idx + 2][2] - pts[idx + 1][2]]);
    match (d0, d1) {
        (Some(a), Some(b)) => angle_between_xz(a, b),
        _ => 0.0,
    }
}

fn seg_turn_angle(path: &Local3DPath, idx: usize, meta_turn: f32) -> f32 {
    let g = geom_turn_angle(&path.pts, idx);
    if meta_turn.is_finite() && meta_turn > 0.0 {
        meta_turn.max(g)
    } else {
        g
    }
}

fn initial_corridor_dir_xz(
    path: &Local3DPath,
    start_seg: usize,
    start_pt: [f32; 3],
) -> Option<[f32; 2]> {
    let num_segs = path.pts.len().saturating_sub(1);
    let mut cur = start_pt;
    let mut fallback = None;
    for i in start_seg..num_segs {
        let next = path.pts[i + 1];
        let horiz = (next[0] - cur[0]).hypot(next[2] - cur[2]);
        let meta = segment_meta(path, i);
        let is_parkour = matches!(meta.edge_kind, CorridorEdgeKind::Parkour(_));
        if let Some(d) = norm_xz([next[0] - cur[0], next[2] - cur[2]]) {
            if fallback.is_none() {
                fallback = Some(d);
            }
            // Skip tiny (< 0.85 m) funnel bevel micro-segments when starting on a doorway/corner
            // jog so `chord_dir_xz` aligns with the true hall immediately beyond it.
            let full_seg_horiz =
                (path.pts[i + 1][0] - path.pts[i][0]).hypot(path.pts[i + 1][2] - path.pts[i][2]);
            if is_parkour || full_seg_horiz >= 0.85 || horiz >= 0.85 || i + 1 == num_segs {
                return Some(d);
            }
        }
        cur = next;
    }
    fallback
}

fn first_nonzero_dir_xz(pts: &[[f32; 3]], start_seg: usize, start_pt: [f32; 3]) -> Option<[f32; 2]> {
    let mut cur = start_pt;
    for i in start_seg..pts.len() - 1 {
        let next = pts[i + 1];
        if let Some(d) = norm_xz([next[0] - cur[0], next[2] - cur[2]]) {
            return Some(d);
        }
        cur = next;
    }
    None
}

fn compute_straight_chord_dir(
    path: &Local3DPath,
    start_seg: usize,
    start_pt: [f32; 3],
    base_dir: [f32; 2],
) -> [f32; 2] {
    let num_segs = path.pts.len() - 1;
    let mut cur = start_pt;
    let mut end_pt = start_pt;
    let mut acc = 0.0f32;

    for i in start_seg..num_segs {
        let next = path.pts[i + 1];
        let meta = segment_meta(path, i);
        if i > start_seg
            && (matches!(meta.edge_kind, CorridorEdgeKind::Parkour(_) | CorridorEdgeKind::LowVent)
                || meta.portal_width_m < STRAIGHT_MIN_WIDTH_M
                || meta.ceiling_h_m < STRAIGHT_MIN_CEIL_H_M)
        {
            break;
        }
        let Some(seg_dir) = norm_xz([next[0] - cur[0], next[2] - cur[2]]) else {
            cur = next;
            continue;
        };
        let len = (next[0] - cur[0]).hypot(next[2] - cur[2]);
        let is_micro_jog = len < 0.90 && i + 1 < num_segs;
        let eff_dir = if is_micro_jog {
            let sustain = walk_lookahead(&path.pts, i + 1, next, 2.0);
            norm_xz([sustain[0] - cur[0], sustain[2] - cur[2]]).unwrap_or(seg_dir)
        } else {
            seg_dir
        };
        if i > start_seg && angle_between_xz(base_dir, eff_dir) > 15.0_f32.to_radians() {
            break;
        }
        let take = len.min(12.0 - acc);
        let frac = if len > 1e-4 { take / len } else { 1.0 };
        end_pt = [
            cur[0] + (next[0] - cur[0]) * frac,
            cur[1] + (next[1] - cur[1]) * frac,
            cur[2] + (next[2] - cur[2]) * frac,
        ];
        acc += take;
        if acc >= 12.0 {
            break;
        }
        if !is_micro_jog && seg_turn_angle(path, i, meta.turn_angle_rad) > STRAIGHT_TURN_LIMIT_RAD {
            let next_is_micro = i + 2 < path.pts.len()
                && (path.pts[i + 2][0] - next[0]).hypot(path.pts[i + 2][2] - next[2]) < 0.90;
            if !next_is_micro {
                break;
            }
            let sustain = walk_lookahead(&path.pts, i + 1, next, 2.0);
            if norm_xz([sustain[0] - next[0], sustain[2] - next[2]])
                .is_some_and(|d| angle_between_xz(base_dir, d) > STRAIGHT_TURN_LIMIT_RAD)
            {
                break;
            }
        }
        cur = next;
    }

    let dx = end_pt[0] - start_pt[0];
    let dz = end_pt[2] - start_pt[2];
    if dx.hypot(dz) > 0.25 {
        norm_xz_or([dx, dz], base_dir)
    } else {
        base_dir
    }
}

fn compute_post_corner_dir(path: &Local3DPath, corner_seg: usize, pre_dir: [f32; 2]) -> [f32; 2] {
    let num_segs = path.pts.len() - 1;
    if corner_seg >= num_segs {
        return pre_dir;
    }
    let a = path.pts[corner_seg];
    let b = path.pts[corner_seg + 1];
    let first_len = (b[0] - a[0]).hypot(b[2] - a[2]);
    let Some(first_dir) = norm_xz([b[0] - a[0], b[2] - a[2]]) else {
        return first_nonzero_dir_xz(&path.pts, corner_seg + 1, b).unwrap_or(pre_dir);
    };

    // Unwrap short chamfered corner facets (< 3 m) that continue turning in the same direction
    // into the actual post-corner straightaway.
    let mut start_idx = corner_seg;
    let mut anchor = a;
    let mut base = first_dir;
    if first_len < 3.0 && corner_seg + 1 < num_segs {
        let c = path.pts[corner_seg + 2];
        if let Some(second_dir) = norm_xz([c[0] - b[0], c[2] - b[2]]) {
            let cross1 = pre_dir[0] * first_dir[1] - pre_dir[1] * first_dir[0];
            let cross2 = first_dir[0] * second_dir[1] - first_dir[1] * second_dir[0];
            let step_ang = angle_between_xz(first_dir, second_dir);
            let total_ang = angle_between_xz(pre_dir, second_dir);
            if cross1 * cross2 > 0.0
                && step_ang <= 75.0_f32.to_radians()
                && total_ang <= 130.0_f32.to_radians()
            {
                start_idx = corner_seg + 1;
                anchor = b;
                base = second_dir;
            }
        }
    }

    compute_straight_chord_dir(path, start_idx, anchor, base)
}

#[inline]
pub(crate) fn norm_xz(v: [f32; 2]) -> Option<[f32; 2]> {
    let len = v[0].hypot(v[1]);
    if len.is_finite() && len > 1e-4 {
        Some([v[0] / len, v[1] / len])
    } else {
        None
    }
}

#[inline]
pub(crate) fn norm_xz_or(v: [f32; 2], fallback: [f32; 2]) -> [f32; 2] {
    norm_xz(v).unwrap_or(fallback)
}

#[inline]
pub(crate) fn angle_between_xz(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] * b[0] + a[1] * b[1]).clamp(-1.0, 1.0).acos()
}

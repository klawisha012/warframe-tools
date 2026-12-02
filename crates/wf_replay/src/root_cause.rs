//! Deterministic 10-class 3D root-cause classification for `Stall Hotspot`s and `Run Replay`s.

use crate::geometry_audit::HotspotGeometryContext;
use crate::replay::{normalize_action_name, sector_id_for_pos, DecisionFrame, RouteSnapshot};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Priority-ordered deterministic 3D root-cause classes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RootCauseKind {
    AttachGap,
    WallClip,
    DoorOrBarrier,
    HudWaypointLost,
    VerticalStall,
    LowClearanceReject,
    ReplanThrash,
    CameraInstability,
    CombatAimStall,
    #[default]
    UnknownStall,
}

impl RootCauseKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AttachGap => "attach_gap",
            Self::WallClip => "wall_clip",
            Self::DoorOrBarrier => "door_or_barrier",
            Self::HudWaypointLost => "hud_waypoint_lost",
            Self::VerticalStall => "vertical_stall",
            Self::LowClearanceReject => "low_clearance_reject",
            Self::ReplanThrash => "replan_thrash",
            Self::CameraInstability => "camera_instability",
            Self::CombatAimStall => "combat_aim_stall",
            Self::UnknownStall => "unknown_stall",
        }
    }
}

/// Concrete frame and `WFS3` geometry evidence supporting a hotspot's root-cause diagnosis.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RootCauseEvidence {
    pub kind: RootCauseKind,
    pub summary: String,
    pub max_dt_ms: Option<u32>,
    pub wall_clips: Option<usize>,
    pub min_clearance_m: Option<f32>,
    pub nearest_static_m: Option<f32>,
    pub nearest_dynamic_kind: Option<String>,
    pub active_barrier_kind: Option<String>,
    pub hud_wp_valid_pct: Option<f32>,
    pub hud_wp_max_age_ms: Option<u64>,
    pub stop_dy_m: Option<f32>,
    pub route_rebuilds: Option<usize>,
    pub cam_accel_max: Option<f32>,
    pub top_reject: Option<String>,
}

fn aabb_dist(p: [f32; 3], lo: [f32; 3], hi: [f32; 3]) -> f32 {
    let dx = (lo[0] - p[0]).max(0.0).max(p[0] - hi[0]);
    let dy = (lo[1] - p[1]).max(0.0).max(p[1] - hi[1]);
    let dz = (lo[2] - p[2]).max(0.0).max(p[2] - hi[2]);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn is_door_or_barrier_kind(k: &str) -> bool {
    let kl = k.to_ascii_lowercase();
    kl.contains("doorleaf")
        || kl.contains("door_leaf")
        || kl.contains("popupbarrier")
        || kl.contains("pop_up_barrier")
}

/// Deterministic 10-class 3D root-cause classifier evaluated in strict priority order.
pub fn classify_hotspot(
    slice: &[DecisionFrame],
    routes: &[RouteSnapshot],
    geo: Option<&HotspotGeometryContext>,
    max_dt_ms: u32,
    route_rebuilds: usize,
) -> RootCauseEvidence {
    if slice.is_empty() {
        return RootCauseEvidence {
            kind: RootCauseKind::UnknownStall,
            summary: "empty hotspot slice".into(),
            max_dt_ms: Some(max_dt_ms),
            route_rebuilds: Some(route_rebuilds),
            ..Default::default()
        };
    }

    let n = slice.len();
    let first = &slice[0];
    let last = &slice[n - 1];
    let mid = &slice[n / 2];

    let mut active_barrier_kind: Option<String> = None;
    let mut slice_nearest_dyn: Option<(f32, String)> = None;
    let mut hud_n = 0usize;
    let mut hud_valid_n = 0usize;
    let mut hud_max_age_ms = 0u64;
    let mut no_route_n = 0usize;
    let mut stop_dy_m: Option<f32> = None;
    let mut max_abs_vy = 0.0f32;
    let mut min_bj_clear: Option<f32> = None;
    let mut arc_telemetry_n = 0usize;
    let mut arc_bad_n = 0usize;
    let mut bj_reject_n = 0usize;
    let mut close_block_n = 0usize;
    let mut cam_accel_max = 0.0f32;
    let mut cam_handoffs = 0usize;
    let mut aiming_n = 0usize;
    let mut combat_target_n = 0usize;
    let mut acts: HashMap<String, usize> = HashMap::new();
    let mut rejs: HashMap<String, usize> = HashMap::new();
    let mut sector_votes: HashMap<&str, usize> = HashMap::new();

    for (i, f) in slice.iter().enumerate() {
        if active_barrier_kind.is_none() {
            if let Some(b) = f.active_barrier {
                active_barrier_kind = Some(format!("{:?}", b.kind));
            }
        }
        for d in &f.dynamic_obstacles {
            let dist = aabb_dist(f.player, d.lo, d.hi);
            if slice_nearest_dyn.as_ref().is_none_or(|(bd, _)| dist < *bd) {
                slice_nearest_dyn = Some((dist, format!("{:?}", d.kind)));
            }
        }
        if let Some(hw) = &f.hud_waypoint {
            hud_n += 1;
            if hw.valid {
                hud_valid_n += 1;
            }
            hud_max_age_ms = hud_max_age_ms.max(hw.age_ms);
        }
        if routes
            .get(f.route_version as usize)
            .is_some_and(|r| r.pts.is_empty())
        {
            no_route_n += 1;
        }
        if let Some(stop) = routes.get(f.route_version as usize).and_then(|r| r.stop) {
            let dy = stop[1] - f.player[1];
            if stop_dy_m.is_none_or(|prev| dy.abs() > prev.abs()) {
                stop_dy_m = Some(dy);
            }
        }
        max_abs_vy = max_abs_vy.max(f.vel[1].abs());

        if f.bj_clear > 0.0 {
            min_bj_clear = Some(min_bj_clear.map_or(f.bj_clear, |m| m.min(f.bj_clear)));
        }
        let has_arc_telemetry =
            f.ceil_ok || f.bj_clear > 0.0 || !f.arc_probes.is_empty() || f.close_block;
        if has_arc_telemetry {
            arc_telemetry_n += 1;
            if !f.arc_ok {
                arc_bad_n += 1;
            }
        }
        if !f.bj_reject.is_empty() {
            bj_reject_n += 1;
            *rejs.entry(f.bj_reject.clone()).or_default() += 1;
        }
        for c in &f.candidates {
            if !c.chosen && !c.reject_reason.is_empty() {
                *rejs.entry(c.reject_reason.clone()).or_default() += 1;
            }
        }
        if f.close_block {
            close_block_n += 1;
        }
        cam_accel_max = cam_accel_max.max(f.cam_accel.abs());
        if i > 0 {
            let prev = &slice[i - 1];
            let owner_changed = !f.camera_owner.is_empty()
                && !prev.camera_owner.is_empty()
                && f.camera_owner != prev.camera_owner;
            let reason_changed = !f.camera_reason.is_empty()
                && !prev.camera_reason.is_empty()
                && f.camera_reason != prev.camera_reason;
            if owner_changed || reason_changed {
                cam_handoffs += 1;
            }
        }
        if f.aiming {
            aiming_n += 1;
        }
        if f.combat_target.is_some() {
            combat_target_n += 1;
        }
        *acts.entry(normalize_action_name(&f.action)).or_default() += 1;
        if !f.sector_id.is_empty() {
            *sector_votes.entry(f.sector_id.as_str()).or_default() += 1;
        }
    }

    if active_barrier_kind.is_none() {
        active_barrier_kind = geo.and_then(|g| g.active_barrier_kind.clone());
    }
    let nearest_static_m = geo.and_then(|g| g.nearest_static_m);
    let wall_clips = geo.map(|g| g.wall_clips_in_window);
    let (nearest_dynamic_m, nearest_dynamic_kind) = match geo.and_then(|g| {
        g.nearest_dynamic_m
            .map(|d| (d, g.nearest_dynamic_kind.clone()))
    }) {
        Some((d, k)) => (Some(d), k),
        None => match slice_nearest_dyn {
            Some((d, k)) => (Some(d), Some(k)),
            None => (None, geo.and_then(|g| g.nearest_dynamic_kind.clone())),
        },
    };
    let min_clearance_m = min_bj_clear.or(nearest_static_m);
    let hud_wp_valid_pct = (hud_n > 0).then(|| (hud_valid_n as f32 / hud_n as f32) * 100.0);
    let hud_wp_max_age_ms = (hud_n > 0).then_some(hud_max_age_ms);
    let top_action = acts
        .into_iter()
        .max_by_key(|(_, v)| *v)
        .map(|(k, _)| k)
        .unwrap_or_else(|| "None".into());
    let top_reject = rejs
        .into_iter()
        .max_by_key(|(_, v)| *v)
        .map(|(k, _)| k);
    let sector = sector_votes
        .into_iter()
        .max_by_key(|&(_, v)| v)
        .map(|(k, _)| k.to_owned())
        .unwrap_or_else(|| sector_id_for_pos(mid.player));

    let horiz_disp = (last.player[0] - first.player[0]).hypot(last.player[2] - first.player[2]);
    let has_door_or_barrier = active_barrier_kind.is_some()
        || (nearest_dynamic_m.is_some_and(|d| d <= 3.5)
            && nearest_dynamic_kind
                .as_deref()
                .is_some_and(is_door_or_barrier_kind));
    let hud_lost = (hud_n > 0
        && ((hud_n - hud_valid_n) * 2 >= hud_n
            || hud_max_age_ms > 1500
            || (no_route_n * 2 >= n && hud_valid_n < hud_n)))
        || (hud_n == 0 && no_route_n * 2 >= n && !routes.is_empty());
    let vertical_stall = (stop_dy_m.is_some_and(|dy| dy.abs() > 2.5) && horiz_disp < 3.0)
        || (max_abs_vy > 4.0 && horiz_disp < 1.5);
    let arc_bad_majority = arc_telemetry_n > 0 && arc_bad_n * 2 >= n;
    let repeated_bj_reject = bj_reject_n >= 2 && (bj_reject_n * 4 >= n || bj_reject_n >= 3);
    let low_clearance = min_clearance_m.is_some_and(|c| c < 0.75)
        || arc_bad_majority
        || repeated_bj_reject
        || close_block_n * 2 >= n;
    let camera_instability = cam_accel_max > 75.0 || cam_handoffs >= 4;
    let combat_aim = aiming_n * 2 >= n || aiming_n * 5 >= n * 2 || combat_target_n * 2 >= n;

    let (kind, summary) = if max_dt_ms >= 350 {
        (
            RootCauseKind::AttachGap,
            format!("attach gap max_dt={max_dt_ms}ms in {sector}"),
        )
    } else if geo.is_some_and(|g| g.wall_clips_in_window > 0)
        || nearest_static_m.is_some_and(|d| d < 0.45)
    {
        (
            RootCauseKind::WallClip,
            format!(
                "wall clip clips={} nearest_static={}",
                wall_clips.unwrap_or(0),
                nearest_static_m.map_or_else(|| "-".into(), |d| format!("{d:.2}m"))
            ),
        )
    } else if has_door_or_barrier {
        let what = active_barrier_kind
            .as_deref()
            .or(nearest_dynamic_kind.as_deref())
            .unwrap_or("barrier");
        let dist_s = nearest_dynamic_m.map_or_else(String::new, |d| format!(" @{d:.2}m"));
        (
            RootCauseKind::DoorOrBarrier,
            format!("blocked by {what}{dist_s} in {sector}"),
        )
    } else if hud_lost {
        (
            RootCauseKind::HudWaypointLost,
            format!(
                "hud waypoint lost valid={:.0}% max_age={}ms",
                hud_wp_valid_pct.unwrap_or(0.0),
                hud_max_age_ms
            ),
        )
    } else if vertical_stall {
        (
            RootCauseKind::VerticalStall,
            format!(
                "vertical stall stop_dy={} max_vy={:.1}m/s horiz={:.1}m",
                stop_dy_m.map_or_else(|| "-".into(), |dy| format!("{dy:+.1}m")),
                max_abs_vy,
                horiz_disp
            ),
        )
    } else if low_clearance {
        (
            RootCauseKind::LowClearanceReject,
            format!(
                "low clearance min={} arc_bad={}/{} rej={}",
                min_clearance_m.map_or_else(|| "-".into(), |c| format!("{c:.2}m")),
                arc_bad_n,
                n,
                top_reject.as_deref().unwrap_or("-")
            ),
        )
    } else if route_rebuilds >= 3 {
        (
            RootCauseKind::ReplanThrash,
            format!("replan thrash rebuilds={route_rebuilds} in {sector}"),
        )
    } else if camera_instability {
        (
            RootCauseKind::CameraInstability,
            format!("camera instability accel_max={cam_accel_max:.1} handoffs={cam_handoffs}"),
        )
    } else if combat_aim {
        (
            RootCauseKind::CombatAimStall,
            format!("combat aim stall aiming={aiming_n}/{n} targets={combat_target_n}/{n}"),
        )
    } else {
        (
            RootCauseKind::UnknownStall,
            format!(
                "pos=({:.1},{:.1},{:.1}) sector={} act={} rej={} static={}",
                mid.player[0],
                mid.player[1],
                mid.player[2],
                sector,
                top_action,
                top_reject.as_deref().unwrap_or("-"),
                nearest_static_m.map_or_else(|| "-".into(), |d| format!("{d:.2}m"))
            ),
        )
    };

    RootCauseEvidence {
        kind,
        summary,
        max_dt_ms: Some(max_dt_ms),
        wall_clips,
        min_clearance_m,
        nearest_static_m,
        nearest_dynamic_kind,
        active_barrier_kind,
        hud_wp_valid_pct,
        hud_wp_max_age_ms,
        stop_dy_m,
        route_rebuilds: Some(route_rebuilds),
        cam_accel_max: (cam_accel_max > 0.0).then_some(cam_accel_max),
        top_reject,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dev_proto::{HudWaypointKind, HudWaypointTelemetry};
    use crate::geometry::{DynamicObstacle, DynamicObstacleKind};
    use wf_spatial::telemetry::{InteractiveBarrier, InteractiveBarrierKind};

    fn stall_slice(n: usize, f: impl Fn(usize, &mut DecisionFrame)) -> Vec<DecisionFrame> {
        (0..n)
            .map(|i| {
                let mut fr = DecisionFrame {
                    idx: i as u32,
                    t_ms: i as u32 * 100,
                    player: [10.0, 0.0, 20.0],
                    speed: 0.3,
                    sector_id: "sec_0_0".into(),
                    action: "Sprint".into(),
                    ..Default::default()
                };
                f(i, &mut fr);
                fr
            })
            .collect()
    }

    #[test]
    fn classifies_all_ten_root_cause_classes_in_priority_order() {
        // 1. AttachGap
        let base = stall_slice(10, |_, _| {});
        let ev = classify_hotspot(&base, &[], None, 420, 0);
        assert_eq!(ev.kind, RootCauseKind::AttachGap);
        assert_eq!(ev.max_dt_ms, Some(420));

        // 2. WallClip (via wall_clips_in_window and via nearest_static_m < 0.45)
        let geo_clip = HotspotGeometryContext {
            hotspot_idx: 1,
            pos: [10.0, 0.0, 20.0],
            nearest_static_m: Some(0.32),
            wall_clips_in_window: 2,
            ..Default::default()
        };
        let ev = classify_hotspot(&base, &[], Some(&geo_clip), 100, 0);
        assert_eq!(ev.kind, RootCauseKind::WallClip);
        assert_eq!(ev.wall_clips, Some(2));
        assert_eq!(ev.nearest_static_m, Some(0.32));

        // 3. DoorOrBarrier (active_barrier and geo DoorLeaf <= 3.5m)
        let barrier_slice = stall_slice(10, |_, fr| {
            fr.active_barrier = Some(InteractiveBarrier {
                pos: [11.0, 0.0, 20.0],
                kind: InteractiveBarrierKind::ConsoleX,
            });
        });
        let ev = classify_hotspot(&barrier_slice, &[], None, 100, 0);
        assert_eq!(ev.kind, RootCauseKind::DoorOrBarrier);
        assert_eq!(ev.active_barrier_kind.as_deref(), Some("ConsoleX"));

        let geo_door = HotspotGeometryContext {
            hotspot_idx: 1,
            pos: [10.0, 0.0, 20.0],
            nearest_static_m: Some(1.5),
            nearest_dynamic_m: Some(2.1),
            nearest_dynamic_kind: Some("DoorLeaf".into()),
            ..Default::default()
        };
        let ev = classify_hotspot(&base, &[], Some(&geo_door), 100, 0);
        assert_eq!(ev.kind, RootCauseKind::DoorOrBarrier);
        assert_eq!(ev.nearest_dynamic_kind.as_deref(), Some("DoorLeaf"));

        // Also via slice dynamic_obstacles PopUpBarrier within 3.5 m
        let dyn_slice = stall_slice(10, |_, fr| {
            fr.dynamic_obstacles.push(DynamicObstacle {
                lo: [11.5, 0.0, 19.5],
                hi: [12.5, 2.0, 20.5],
                kind: DynamicObstacleKind::PopUpBarrier,
                pose: None,
                shape: None,
            });
        });
        let ev = classify_hotspot(&dyn_slice, &[], None, 100, 0);
        assert_eq!(ev.kind, RootCauseKind::DoorOrBarrier);

        // 4. HudWaypointLost
        let hud_slice = stall_slice(10, |_, fr| {
            fr.hud_waypoint = Some(HudWaypointTelemetry {
                pos: [50.0, 0.0, 20.0],
                kind: HudWaypointKind::Objective,
                age_ms: 2100,
                valid: false,
                source: "mem".into(),
            });
        });
        let ev = classify_hotspot(&hud_slice, &[], None, 100, 0);
        assert_eq!(ev.kind, RootCauseKind::HudWaypointLost);
        assert_eq!(ev.hud_wp_valid_pct, Some(0.0));
        assert_eq!(ev.hud_wp_max_age_ms, Some(2100));

        // 5. VerticalStall
        let routes = vec![RouteSnapshot {
            pts: vec![[10.0, 0.0, 20.0], [10.5, 5.5, 20.0]],
            stop: Some([10.5, 5.5, 20.0]),
            ..Default::default()
        }];
        let ev = classify_hotspot(&base, &routes, None, 100, 0);
        assert_eq!(ev.kind, RootCauseKind::VerticalStall);
        assert!(ev.stop_dy_m.is_some_and(|dy| (dy - 5.5).abs() < 0.01));

        // 6. LowClearanceReject
        let low_clr_slice = stall_slice(10, |_, fr| {
            fr.bj_clear = 0.45;
            fr.ceil_ok = true;
            fr.arc_ok = false;
            fr.bj_reject = "low_ceiling".into();
        });
        let ev = classify_hotspot(&low_clr_slice, &[], None, 100, 0);
        assert_eq!(ev.kind, RootCauseKind::LowClearanceReject);
        assert_eq!(ev.min_clearance_m, Some(0.45));
        assert_eq!(ev.top_reject.as_deref(), Some("low_ceiling"));

        // 7. ReplanThrash
        let ev = classify_hotspot(&base, &[], None, 100, 4);
        assert_eq!(ev.kind, RootCauseKind::ReplanThrash);
        assert_eq!(ev.route_rebuilds, Some(4));

        // 8. CameraInstability
        let cam_slice = stall_slice(10, |i, fr| {
            fr.cam_accel = if i == 5 { 92.0 } else { 10.0 };
        });
        let ev = classify_hotspot(&cam_slice, &[], None, 100, 0);
        assert_eq!(ev.kind, RootCauseKind::CameraInstability);
        assert_eq!(ev.cam_accel_max, Some(92.0));

        // 9. CombatAimStall
        let aim_slice = stall_slice(10, |_, fr| {
            fr.aiming = true;
            fr.combat_target = Some([15.0, 1.0, 20.0]);
        });
        let ev = classify_hotspot(&aim_slice, &[], None, 100, 0);
        assert_eq!(ev.kind, RootCauseKind::CombatAimStall);

        // 10. UnknownStall
        let geo_clear = HotspotGeometryContext {
            hotspot_idx: 1,
            pos: [10.0, 0.0, 20.0],
            nearest_static_m: Some(2.4),
            ..Default::default()
        };
        let ev = classify_hotspot(&base, &[], Some(&geo_clear), 100, 0);
        assert_eq!(ev.kind, RootCauseKind::UnknownStall);
        assert!(ev.summary.contains("sec_0_0"));
        assert!(ev.summary.contains("Sprint"));
        assert!(ev.summary.contains("2.40m"));

        // Priority check: AttachGap beats WallClip + DoorOrBarrier + CombatAimStall
        let ev = classify_hotspot(&barrier_slice, &routes, Some(&geo_clip), 500, 5);
        assert_eq!(ev.kind, RootCauseKind::AttachGap);
    }
}

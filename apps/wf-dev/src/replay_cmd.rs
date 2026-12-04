//! Offline `Run Replay` CLI suite (`wf-dev replay ...`, ADR-0015).

use crate::replay;
use crate::replay_geo;
use std::io::Write;

pub fn handle_replay_cmd(args: &[String], json_mode: bool) -> Result<(), String> {
    handle_replay_cmd_with_store(&replay::ReplayStore::default_store(), args, json_mode)
}

pub fn handle_replay_cmd_with_store(
    store: &replay::ReplayStore,
    args: &[String],
    json_mode: bool,
) -> Result<(), String> {
    let sub = args.first().map(String::as_str).unwrap_or("list");
    match sub {
        "audit" => return replay_geo::handle_replay_audit(store, &args[1..], json_mode),
        "raycast" => return replay_geo::handle_replay_raycast(store, &args[1..], json_mode),
        "plan" => return replay_geo::handle_replay_plan(store, &args[1..], json_mode),
        _ => {}
    }
    let mut stdout = std::io::stdout().lock();
    run_replay_cmd_with_writer(store, args, json_mode, &mut stdout)
}

fn dyn_obs_near(f: &replay::DecisionFrame) -> usize {
    f.dynamic_obstacles
        .iter()
        .filter(|d| {
            let p = f.player;
            let dx = (d.lo[0] - p[0]).max(0.0).max(p[0] - d.hi[0]);
            let dy = (d.lo[1] - p[1]).max(0.0).max(p[1] - d.hi[1]);
            let dz = (d.lo[2] - p[2]).max(0.0).max(p[2] - d.hi[2]);
            (dx * dx + dy * dy + dz * dz).sqrt() <= 6.0
        })
        .count()
}

fn fmt_keys(keys: [bool; 5]) -> String {
    const LABELS: [char; 5] = ['W', 'A', 'S', 'D', 'J'];
    keys.iter()
        .zip(LABELS)
        .map(|(&on, ch)| if on { ch } else { '.' })
        .collect()
}

fn fmt_opt_m(v: Option<f32>) -> String {
    v.map_or_else(|| "-".into(), |x| format!("{x:.2}m"))
}

fn run_replay_cmd_with_writer(
    store: &replay::ReplayStore,
    args: &[String],
    json_mode: bool,
    out: &mut dyn Write,
) -> Result<(), String> {
    let sub = args.first().map(String::as_str).unwrap_or("list");

    let parse_filters = |slice: &[String]| -> (Option<usize>, Option<String>, bool, Option<String>) {
        let mut last_n: Option<usize> = None;
        let mut mission: Option<String> = None;
        let mut anomaly_only = false;
        let mut since_rev: Option<String> = None;
        let mut i = 0;
        while i < slice.len() {
            match slice[i].as_str() {
                "--last" | "--limit" if i + 1 < slice.len() => {
                    last_n = slice[i + 1].parse::<usize>().ok();
                    i += 2;
                }
                "--mission" if i + 1 < slice.len() => {
                    mission = Some(slice[i + 1].to_ascii_lowercase());
                    i += 2;
                }
                "--anomaly" => {
                    anomaly_only = true;
                    i += 1;
                }
                "--since-rev" if i + 1 < slice.len() => {
                    since_rev = Some(slice[i + 1].clone());
                    i += 2;
                }
                _ => i += 1,
            }
        }
        (last_n, mission, anomaly_only, since_rev)
    };

    let filter_entries = |entries: Vec<replay::ReplayEntry>,
                          last_n: Option<usize>,
                          mission: Option<&str>,
                          anomaly_only: bool,
                          since_rev: Option<&str>|
     -> Vec<replay::ReplayEntry> {
        let mut out_entries: Vec<replay::ReplayEntry> = entries
            .into_iter()
            .filter(|e| {
                if let Some(m) = mission {
                    if !e.meta.mission.eq_ignore_ascii_case(m) {
                        return false;
                    }
                }
                if anomaly_only
                    && !e.meta.anomaly
                    && !replay::is_anomaly_run(&e.meta.stop_reason, &[])
                {
                    return false;
                }
                if let Some(rev) = since_rev {
                    if !e.meta.git_rev.starts_with(rev) {
                        return false;
                    }
                }
                true
            })
            .collect();
        if let Some(n) = last_n {
            out_entries.truncate(n);
        }
        out_entries
    };

    match sub {
        "list" => {
            let (last_n, mission, anomaly_only, since_rev) = parse_filters(&args[1..]);
            let entries = filter_entries(
                store.list(),
                last_n,
                mission.as_deref(),
                anomaly_only,
                since_rev.as_deref(),
            );
            if json_mode {
                let items: Vec<serde_json::Value> = entries
                    .iter()
                    .map(|e| {
                        serde_json::json!({
                            "id": e.meta.id,
                            "mission": e.meta.mission,
                            "duration_s": e.meta.duration_s,
                            "gameplay_s": e.meta.gameplay_s,
                            "frames": e.meta.frames,
                            "stop_reason": e.meta.stop_reason,
                            "anomaly": e.meta.anomaly,
                            "pinned": e.meta.pinned,
                            "git_rev": e.meta.git_rev,
                            "size_mb": (e.size_bytes as f64) / (1024.0 * 1024.0),
                        })
                    })
                    .collect();
                let _ = writeln!(out, "{}", serde_json::to_string_pretty(&items).unwrap());
                return Ok(());
            }
            let _ = writeln!(
                out,
                "{:<20} {:>6} {:>6} {:>6} {:<14} {:<10} {:<8} {}",
                "ID", "Dur", "Frm", "MB", "Stop", "Mission", "Rev", "Flags"
            );
            for e in &entries {
                let flags = format!(
                    "{}{}",
                    if e.meta.pinned { "[PIN] " } else { "" },
                    if e.meta.anomaly { "[ANOM]" } else { "" }
                );
                let _ = writeln!(
                    out,
                    "{:<20} {:5.1}s {:6} {:5.1}M {:<14} {:<10} {:<8} {}",
                    e.meta.id,
                    e.meta.duration_s,
                    e.meta.frames,
                    e.size_bytes as f64 / (1024.0 * 1024.0),
                    e.meta.stop_reason,
                    if e.meta.mission.is_empty() { "-" } else { &e.meta.mission },
                    if e.meta.git_rev.is_empty() { "-" } else { &e.meta.git_rev },
                    flags
                );
            }
        }
        "events" => {
            let (target_arg, flag_start) = match args.get(1).map(String::as_str) {
                Some(s) if s.starts_with("--") => (None, 1),
                other => (other, 2),
            };
            let target = store.resolve_target(target_arg)?;
            let (meta, frames, routes) = replay::load_frames_only(&target)?;
            let incidents = replay::load_incidents(&target);
            let mut kind_filter: Option<String> = None;
            let mut i = flag_start;
            while i < args.len() {
                if args[i] == "--kind" && i + 1 < args.len() {
                    kind_filter = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    i += 1;
                }
            }
            let mut events = replay::merge_timeline_and_incidents(&frames, &routes, &incidents);
            if let Some(ref kf) = kind_filter {
                let kl = kf.to_ascii_lowercase();
                events.retain(|e| {
                    e.kind.eq_ignore_ascii_case(kf) || e.kind.to_ascii_lowercase().contains(&kl)
                });
            }
            if json_mode {
                let _ = writeln!(
                    out,
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "id": meta.id,
                        "total": events.len(),
                        "incidents": incidents.len(),
                        "events": events,
                    }))
                    .unwrap()
                );
                return Ok(());
            }
            let _ = writeln!(
                out,
                "События {} ({} шт., incidents={}):",
                meta.id,
                events.len(),
                incidents.len()
            );
            for e in &events {
                let _ = writeln!(
                    out,
                    "  {:6.2}s [#{:<5}] {:<22} {}",
                    e.t_ms as f32 / 1000.0,
                    e.frame_idx,
                    e.kind,
                    e.detail
                );
            }
        }
        "report" => {
            let no_geo = args[1..].iter().any(|a| a == "--no-geometry");
            let target_arg = args[1..].iter().find(|a| !a.starts_with("--")).map(String::as_str);
            let target = store.resolve_target(target_arg)?;
            let (meta, rep) = replay::analyze_replay_dir_with_geometry(&target, !no_geo)?;
            if json_mode {
                let _ = writeln!(
                    out,
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({ "meta": meta, "report": rep }))
                        .unwrap()
                );
                return Ok(());
            }
            let _ = writeln!(
                out,
                "Run Replay {} [stop={} mission={} rev={}]: {:.1}s ({} frm, {:.1} fps, {} rts, {} reb) · {:.0}m · avg {:.1} m/s (net {:.1}) · air {:.0}% · slow {:.1}s · stuck {:.1}s · wh={} · inc={} · gaps={} (max_dt={}ms)",
                meta.id,
                meta.stop_reason,
                if meta.mission.is_empty() { "-" } else { &meta.mission },
                if meta.git_rev.is_empty() { "-" } else { &meta.git_rev },
                rep.duration_s,
                rep.frames,
                rep.fps,
                rep.routes,
                rep.route_rebuilds,
                rep.distance_m,
                rep.avg_speed,
                rep.net_speed,
                rep.airborne_pct,
                rep.slow_s,
                rep.stuck_s,
                rep.wall_hits,
                rep.incidents_count,
                rep.attach_gaps,
                rep.max_dt_ms
            );
            let _ = writeln!(
                out,
                "  clr(min/p5/p50)={}/{}/{} · cam_vel p50={:.1} p95={:.1} · cam_accel p50={:.1} p95={:.1} max={:.1} · hud_wp={}",
                fmt_opt_m(rep.clearance_min),
                fmt_opt_m(rep.clearance_p5),
                fmt_opt_m(rep.clearance_p50),
                rep.cam_vel_p50,
                rep.cam_vel_p95,
                rep.cam_accel_p50,
                rep.cam_accel_p95,
                rep.cam_accel_max,
                rep.hud_wp_valid_pct
                    .map_or_else(|| "-".into(), |p| format!("{p:.0}%"))
            );
            if let Some(ref geo) = rep.geometry {
                if geo.available {
                    let _ = writeln!(
                        out,
                        "  WFS3 ({} worlds, {} rts): wall_clips={} · route_clr(clip={} tight={} min={}) · trail_clr(clip={} tight={} min={}) · dev(avg={} max={})",
                        geo.worlds_loaded,
                        geo.routes_audited,
                        geo.total_wall_clips,
                        geo.route_clearance.clip_count,
                        geo.route_clearance.tight_count,
                        fmt_opt_m(geo.route_clearance.min_clearance_m),
                        geo.trail_clearance.clip_count,
                        geo.trail_clearance.tight_count,
                        fmt_opt_m(geo.trail_clearance.min_clearance_m),
                        fmt_opt_m(geo.avg_path_deviation_m),
                        fmt_opt_m(geo.max_path_deviation_m),
                    );
                }
            }
            if !rep.root_causes.is_empty() {
                let rc: Vec<String> = rep.root_causes.iter().map(|(k, v)| format!("{k}={v}")).collect();
                let _ = writeln!(out, "  Root causes: {}", rc.join(", "));
            }
            if !rep.locomotion_modes.is_empty() {
                let lm: Vec<String> = rep
                    .locomotion_modes
                    .iter()
                    .take(6)
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect();
                let _ = writeln!(out, "  Режимы: {}", lm.join(", "));
            }
            if !rep.rebuild_reasons.is_empty() {
                let rr: Vec<String> = rep
                    .rebuild_reasons
                    .iter()
                    .take(6)
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect();
                let _ = writeln!(out, "  Rebuilds: {}", rr.join(", "));
            }
            if !rep.phases.is_empty() {
                let _ = writeln!(out, "  Фазы:");
                for p in &rep.phases {
                    let _ = writeln!(
                        out,
                        "    {:<26} {:5.1}s · {:6.0}m · {:4.1} m/s",
                        p.phase, p.duration_s, p.distance_m, p.avg_speed
                    );
                }
            }
            if !rep.hotspots.is_empty() {
                let _ = writeln!(out, "  Stall Hotspots (топ-5):");
                for h in rep.hotspots.iter().take(5) {
                    let _ = writeln!(
                        out,
                        "    #{} {:.1}..{:.1}s (-{:.1}s) [{}] sector={} phase='{}' act={} rej={} :: {}",
                        h.idx,
                        h.t_start_s,
                        h.t_end_s,
                        h.lost_s,
                        h.dominant_reason,
                        &h.sector_id[..h.sector_id.len().min(12)],
                        h.phase,
                        h.top_action,
                        if h.top_reject.is_empty() { "-" } else { &h.top_reject },
                        h.root_cause.summary
                    );
                }
            }
            if !rep.actions.is_empty() {
                let top_a: Vec<String> = rep.actions.iter().take(6).map(|(k, v)| format!("{k}={v}")).collect();
                let _ = writeln!(out, "  Действия: {}", top_a.join(", "));
            }
            if !rep.top_rejects.is_empty() {
                let top_r: Vec<String> = rep.top_rejects.iter().take(6).map(|(k, v)| format!("{k}={v}")).collect();
                let _ = writeln!(out, "  Rejects: {}", top_r.join(", "));
            }
        }
        "hotspots" => {
            let no_geo = args[1..].iter().any(|a| a == "--no-geometry");
            let target_arg = args[1..].iter().find(|a| !a.starts_with("--")).map(String::as_str);
            let target = store.resolve_target(target_arg)?;
            let (meta, rep) = replay::analyze_replay_dir_with_geometry(&target, !no_geo)?;
            if json_mode {
                let _ = writeln!(
                    out,
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "id": meta.id,
                        "root_causes": rep.root_causes,
                        "hotspots": rep.hotspots,
                    }))
                    .unwrap()
                );
                return Ok(());
            }
            let _ = writeln!(
                out,
                "Stall Hotspots для {} ({} шт., всего -{:.1}s):",
                meta.id,
                rep.hotspots.len(),
                rep.stuck_s
            );
            for h in &rep.hotspots {
                let _ = writeln!(
                    out,
                    "  #{} {:5.1}..{:5.1}s (-{:4.1}s) [{:<20}] sector={:<12} pos=({:.1},{:.1},{:.1}) phase='{}' act={} rej={} :: {}",
                    h.idx,
                    h.t_start_s,
                    h.t_end_s,
                    h.lost_s,
                    h.dominant_reason,
                    &h.sector_id[..h.sector_id.len().min(12)],
                    h.pos[0],
                    h.pos[1],
                    h.pos[2],
                    h.phase,
                    h.top_action,
                    if h.top_reject.is_empty() { "-" } else { &h.top_reject },
                    h.root_cause.summary
                );
            }
        }
        "slice" => {
            if args.iter().any(|a| a == "--map") {
                return Err("флаг --map удалён (2D-карты не поддерживаются; используй 3D-просмотрщик `wf-replay`)".into());
            }
            let (target_arg, flag_start) = match args.get(1).map(String::as_str) {
                Some(s) if s.starts_with("--") => (None, 1),
                other => (other, 2),
            };
            let target = store.resolve_target(target_arg)?;
            let (meta, frames, routes) = replay::load_frames_only(&target)?;
            let mut t_range: Option<(f32, f32)> = None;
            let mut hotspot_idx: Option<usize> = None;
            let mut stride = 5usize;
            let mut include_probes = false;
            let mut include_candidates = false;
            let mut i = flag_start;
            while i < args.len() {
                match args[i].as_str() {
                    "--t" if i + 1 < args.len() => {
                        if let Some((a, b)) = args[i + 1].split_once("..") {
                            if let (Ok(ta), Ok(tb)) = (a.parse::<f32>(), b.parse::<f32>()) {
                                t_range = Some((ta, tb));
                            }
                        }
                        i += 2;
                    }
                    "--hotspot" if i + 1 < args.len() => {
                        hotspot_idx = args[i + 1].parse::<usize>().ok();
                        i += 2;
                    }
                    "--stride" if i + 1 < args.len() => {
                        stride = args[i + 1].parse::<usize>().unwrap_or(5).max(1);
                        i += 2;
                    }
                    "--probes" => {
                        include_probes = true;
                        i += 1;
                    }
                    "--candidates" => {
                        include_candidates = true;
                        i += 1;
                    }
                    _ => i += 1,
                }
            }
            let (t_a, t_b) = if let Some(h_idx) = hotspot_idx {
                let rep = replay::analyze_frames(&frames, &routes);
                let h = rep
                    .hotspots
                    .get(h_idx.saturating_sub(1))
                    .ok_or_else(|| format!("hotspot #{h_idx} не найден (всего {})", rep.hotspots.len()))?;
                ((h.t_start_s - 1.5).max(0.0), h.t_end_s + 1.5)
            } else {
                t_range.unwrap_or((0.0, 5.0))
            };
            let ta_ms = (t_a * 1000.0) as u32;
            let tb_ms = (t_b * 1000.0) as u32;
            let slice_frames: Vec<&replay::DecisionFrame> = frames
                .iter()
                .filter(|f| f.t_ms >= ta_ms && f.t_ms <= tb_ms)
                .collect();
            if slice_frames.is_empty() {
                return Err(format!("нет кадров в окне {t_a:.1}..{t_b:.1}s"));
            }

            let sampled: Vec<serde_json::Value> = slice_frames
                .iter()
                .step_by(stride)
                .map(|f| {
                    let mut obj = serde_json::json!({
                        "t_s": f.t_ms as f32 / 1000.0,
                        "pos": f.player,
                        "vy": f.vel[1],
                        "speed": f.speed,
                        "grounded": f.grounded,
                        "stop_dist": f.stop_dist,
                        "bj_clear": f.bj_clear,
                        "arc_ok": f.arc_ok,
                        "action": replay::normalize_action_name(&f.action),
                        "phase": f.phase,
                        "maneuver_phase": f.maneuver_phase,
                        "sector_id": f.sector_id,
                        "active_barrier": f.active_barrier,
                        "dyn_obs_near": dyn_obs_near(f),
                        "camera_owner": f.camera_owner,
                        "camera_reason": f.camera_reason,
                        "cam_vel": f.cam_vel,
                        "cam_accel": f.cam_accel,
                        "close_block": f.close_block,
                        "keys": f.keys,
                        "hud_waypoint": f.hud_waypoint,
                        "bj_reject": f.bj_reject,
                        "active_worker": f.active_worker,
                        "input_lease": f.input_lease,
                        "guard_verdict": f.guard_verdict,
                        "transition_state": f.transition_state,
                    });
                    if include_candidates {
                        obj["candidates"] =
                            serde_json::to_value(&f.candidates).unwrap_or(serde_json::Value::Null);
                    }
                    if include_probes {
                        obj["arc_probes"] =
                            serde_json::to_value(&f.arc_probes).unwrap_or(serde_json::Value::Null);
                        obj["dynamic_obstacles"] =
                            serde_json::to_value(&f.dynamic_obstacles).unwrap_or(serde_json::Value::Null);
                    }
                    obj
                })
                .collect();
            if json_mode {
                let _ = writeln!(
                    out,
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "id": meta.id,
                        "window_s": [t_a, t_b],
                        "total_frames_in_window": slice_frames.len(),
                        "frames": sampled,
                    }))
                    .unwrap()
                );
                return Ok(());
            }
            let _ = writeln!(
                out,
                "Срез {} [{:.1}..{:.1}s] ({} кадров, шаг {}):",
                meta.id,
                t_a,
                t_b,
                slice_frames.len(),
                stride
            );
            for f in slice_frames.iter().step_by(stride) {
                let bar = f
                    .active_barrier
                    .map_or_else(|| "-".into(), |b| format!("{:?}", b.kind));
                let hwp = f.hud_waypoint.as_ref().map_or_else(
                    || "-".into(),
                    |w| format!("{}:{}ms", if w.valid { "ok" } else { "inv" }, w.age_ms),
                );
                let mut orch_suffix = String::new();
                if let Some(worker) = f.active_worker {
                    orch_suffix.push_str(&format!(" worker={worker:?}"));
                }
                if f.input_lease != wf_proto::workers::InputLeaseOwner::None {
                    orch_suffix.push_str(&format!(" lease={:?}", f.input_lease));
                }
                if let Some(ref guard) = f.guard_verdict {
                    if !guard.is_empty() {
                        orch_suffix.push_str(&format!(" guard={guard}"));
                    }
                }
                if f.transition_state != wf_proto::workers::TransitionPhase::Idle {
                    orch_suffix.push_str(&format!(" trans={:?}", f.transition_state));
                }
                let _ = writeln!(
                    out,
                    "  {:5.2}s pos=({:6.1},{:5.1},{:6.1}) spd={:4.1} vy={:+4.1} g={} stop={:4.1} clr={:4.2} arc={} blk={} dyn={} bar={} keys={} mode={} act={:<12} cam={}/{} hwp={} rej={}{}",
                    f.t_ms as f32 / 1000.0,
                    f.player[0],
                    f.player[1],
                    f.player[2],
                    f.speed,
                    f.vel[1],
                    u8::from(f.grounded),
                    f.stop_dist,
                    f.bj_clear,
                    u8::from(f.arc_ok),
                    u8::from(f.close_block),
                    dyn_obs_near(f),
                    bar,
                    fmt_keys(f.keys),
                    if f.maneuver_phase.is_empty() { "-" } else { &f.maneuver_phase },
                    replay::normalize_action_name(&f.action),
                    if f.camera_owner.is_empty() { "-" } else { &f.camera_owner },
                    if f.camera_reason.is_empty() { "-" } else { &f.camera_reason },
                    hwp,
                    if f.bj_reject.is_empty() { "-" } else { &f.bj_reject },
                    orch_suffix
                );
                if include_candidates && !f.candidates.is_empty() {
                    let cs: Vec<String> = f
                        .candidates
                        .iter()
                        .map(|c| {
                            format!(
                                "{}{}(rate={:.1}{})",
                                if c.chosen { "*" } else { "" },
                                c.name,
                                c.progress_rate,
                                if c.reject_reason.is_empty() {
                                    String::new()
                                } else {
                                    format!(" rej={}", c.reject_reason)
                                }
                            )
                        })
                        .collect();
                    let _ = writeln!(out, "    candidates: {}", cs.join(", "));
                }
                if include_probes && !f.arc_probes.is_empty() {
                    let ps: Vec<String> = f
                        .arc_probes
                        .iter()
                        .map(|p| {
                            format!(
                                "{}(pts={} clear={})",
                                p.kind,
                                p.points.len(),
                                u8::from(p.clear)
                            )
                        })
                        .collect();
                    let _ = writeln!(out, "    probes: {}", ps.join(", "));
                }
            }
        }
        "diff" => {
            let no_geo = args[1..].iter().any(|a| a == "--no-geometry");
            let pos_args: Vec<&str> = args[1..]
                .iter()
                .filter(|a| !a.starts_with("--"))
                .map(String::as_str)
                .collect();
            let a_path = store.resolve_target(pos_args.first().copied())?;
            let b_path = store.resolve_target(pos_args.get(1).copied())?;
            let (ma, ra) = replay::analyze_replay_dir_with_geometry(&a_path, !no_geo)?;
            let (mb, rb) = replay::analyze_replay_dir_with_geometry(&b_path, !no_geo)?;
            let clr_min_delta = match (ra.clearance_min, rb.clearance_min) {
                (Some(a), Some(b)) => Some(b - a),
                _ => None,
            };
            let clr_p5_delta = match (ra.clearance_p5, rb.clearance_p5) {
                (Some(a), Some(b)) => Some(b - a),
                _ => None,
            };
            let hud_wp_delta = match (ra.hud_wp_valid_pct, rb.hud_wp_valid_pct) {
                (Some(a), Some(b)) => Some(b - a),
                _ => None,
            };
            let clips_a = ra.geometry.as_ref().filter(|g| g.available).map(|g| g.total_wall_clips);
            let clips_b = rb.geometry.as_ref().filter(|g| g.available).map(|g| g.total_wall_clips);
            let clips_delta = match (clips_a, clips_b) {
                (Some(a), Some(b)) => Some(b as i64 - a as i64),
                _ => None,
            };
            let mut rc_delta = serde_json::Map::new();
            for (k, v) in &ra.root_causes {
                rc_delta.insert(k.clone(), serde_json::json!(-(*v as i64)));
            }
            for (k, v) in &rb.root_causes {
                let prev = rc_delta.get(k).and_then(|x| x.as_i64()).unwrap_or(0);
                rc_delta.insert(k.clone(), serde_json::json!(prev + *v as i64));
            }
            if json_mode {
                let _ = writeln!(
                    out,
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "a": { "meta": ma, "report": ra },
                        "b": { "meta": mb, "report": rb },
                        "delta": {
                            "duration_s": rb.duration_s - ra.duration_s,
                            "avg_speed": rb.avg_speed - ra.avg_speed,
                            "net_speed": rb.net_speed - ra.net_speed,
                            "airborne_pct": rb.airborne_pct - ra.airborne_pct,
                            "min_clearance_m": clr_min_delta,
                            "clearance_p5": clr_p5_delta,
                            "wall_clips": clips_delta,
                            "cam_accel_p95": rb.cam_accel_p95 - ra.cam_accel_p95,
                            "cam_accel_max": rb.cam_accel_max - ra.cam_accel_max,
                            "hud_wp_valid_pct": hud_wp_delta,
                            "route_rebuilds": rb.route_rebuilds as i64 - ra.route_rebuilds as i64,
                            "incidents_count": rb.incidents_count as i64 - ra.incidents_count as i64,
                            "stuck_s": rb.stuck_s - ra.stuck_s,
                            "slow_s": rb.slow_s - ra.slow_s,
                            "wall_hits": rb.wall_hits as i64 - ra.wall_hits as i64,
                            "hotspots": rb.hotspots.len() as i64 - ra.hotspots.len() as i64,
                            "root_causes": rc_delta,
                        }
                    }))
                    .unwrap()
                );
                return Ok(());
            }
            let _ = writeln!(out, "{:<18} {:>18} {:>18} {:>12}", "Метрика", ma.id, mb.id, "Δ (B - A)");
            let _ = writeln!(out, "{:<18} {:>17.1}s {:>17.1}s {:>+11.1}s", "duration_s", ra.duration_s, rb.duration_s, rb.duration_s - ra.duration_s);
            let _ = writeln!(out, "{:<18} {:>18.1} {:>18.1} {:>+12.1}", "avg_speed", ra.avg_speed, rb.avg_speed, rb.avg_speed - ra.avg_speed);
            let _ = writeln!(out, "{:<18} {:>18.1} {:>18.1} {:>+12.1}", "net_speed", ra.net_speed, rb.net_speed, rb.net_speed - ra.net_speed);
            let _ = writeln!(out, "{:<18} {:>17.1}% {:>17.1}% {:>+11.1}%", "airborne_pct", ra.airborne_pct, rb.airborne_pct, rb.airborne_pct - ra.airborne_pct);
            let _ = writeln!(
                out,
                "{:<18} {:>18} {:>18} {:>12}",
                "min_clearance_m",
                fmt_opt_m(ra.clearance_min),
                fmt_opt_m(rb.clearance_min),
                clr_min_delta.map_or_else(|| "-".into(), |d| format!("{d:+.2}m"))
            );
            let _ = writeln!(
                out,
                "{:<18} {:>18} {:>18} {:>12}",
                "clearance_p5",
                fmt_opt_m(ra.clearance_p5),
                fmt_opt_m(rb.clearance_p5),
                clr_p5_delta.map_or_else(|| "-".into(), |d| format!("{d:+.2}m"))
            );
            let _ = writeln!(out, "{:<18} {:>18.1} {:>18.1} {:>+12.1}", "cam_accel_p95", ra.cam_accel_p95, rb.cam_accel_p95, rb.cam_accel_p95 - ra.cam_accel_p95);
            let _ = writeln!(out, "{:<18} {:>18.1} {:>18.1} {:>+12.1}", "cam_accel_max", ra.cam_accel_max, rb.cam_accel_max, rb.cam_accel_max - ra.cam_accel_max);
            let _ = writeln!(
                out,
                "{:<18} {:>18} {:>18} {:>12}",
                "hud_wp_valid_pct",
                ra.hud_wp_valid_pct.map_or_else(|| "-".into(), |v| format!("{v:.0}%")),
                rb.hud_wp_valid_pct.map_or_else(|| "-".into(), |v| format!("{v:.0}%")),
                hud_wp_delta.map_or_else(|| "-".into(), |d| format!("{d:+.0}%"))
            );
            let _ = writeln!(out, "{:<18} {:>18} {:>18} {:>+12}", "route_rebuilds", ra.route_rebuilds, rb.route_rebuilds, rb.route_rebuilds as i64 - ra.route_rebuilds as i64);
            let _ = writeln!(out, "{:<18} {:>18} {:>18} {:>+12}", "incidents", ra.incidents_count, rb.incidents_count, rb.incidents_count as i64 - ra.incidents_count as i64);
            let _ = writeln!(out, "{:<18} {:>17.1}s {:>17.1}s {:>+11.1}s", "stuck_s", ra.stuck_s, rb.stuck_s, rb.stuck_s - ra.stuck_s);
            let _ = writeln!(out, "{:<18} {:>17.1}s {:>17.1}s {:>+11.1}s", "slow_s", ra.slow_s, rb.slow_s, rb.slow_s - ra.slow_s);
            let _ = writeln!(out, "{:<18} {:>18} {:>18} {:>+12}", "wall_hits", ra.wall_hits, rb.wall_hits, rb.wall_hits as i64 - ra.wall_hits as i64);
            if clips_a.is_some() || clips_b.is_some() {
                let _ = writeln!(
                    out,
                    "{:<18} {:>18} {:>18} {:>12}",
                    "wall_clips",
                    clips_a.map_or_else(|| "-".into(), |v| v.to_string()),
                    clips_b.map_or_else(|| "-".into(), |v| v.to_string()),
                    clips_delta.map_or_else(|| "-".into(), |d| format!("{d:+}"))
                );
            }
            let _ = writeln!(out, "{:<18} {:>18} {:>18} {:>+12}", "hotspots", ra.hotspots.len(), rb.hotspots.len(), rb.hotspots.len() as i64 - ra.hotspots.len() as i64);
            if !ra.root_causes.is_empty() || !rb.root_causes.is_empty() {
                let fmt_rc = |xs: &[(String, usize)]| -> String {
                    if xs.is_empty() {
                        "-".into()
                    } else {
                        xs.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(", ")
                    }
                };
                let _ = writeln!(out, "  root_causes A: {}", fmt_rc(&ra.root_causes));
                let _ = writeln!(out, "  root_causes B: {}", fmt_rc(&rb.root_causes));
            }
        }
        "batch" => {
            let include_geo = args[1..].iter().any(|a| a == "--geometry");
            let (last_n, mission, anomaly_only, since_rev) = parse_filters(&args[1..]);
            let entries = filter_entries(
                store.list(),
                last_n,
                mission.as_deref(),
                anomaly_only,
                since_rev.as_deref(),
            );
            let mut analyzed = Vec::with_capacity(entries.len());
            for e in &entries {
                if let Ok(pair) = replay::analyze_replay_dir_with_geometry(&e.path, include_geo) {
                    analyzed.push(pair);
                }
            }
            let batch = replay::aggregate_batch(&analyzed);
            if json_mode {
                let _ = writeln!(out, "{}", serde_json::to_string_pretty(&batch).unwrap());
                return Ok(());
            }
            let _ = writeln!(
                out,
                "Batch по {} прогонам: completed={} anomalies={} · avg_dur={:.1}s · avg_spd={:.1} m/s · total_lost={:.1}s · attach_gaps={}{}",
                batch.runs_analyzed,
                batch.completed,
                batch.anomalies,
                batch.avg_duration_s,
                batch.avg_speed,
                batch.total_lost_s,
                batch.total_attach_gaps,
                if batch.geometry_runs > 0 {
                    format!(" · wfs3_runs={} wall_clips={}", batch.geometry_runs, batch.total_wall_clips)
                } else {
                    String::new()
                }
            );
            let sr: Vec<String> = batch.stop_reasons.iter().map(|(k, v)| format!("{k}={v}")).collect();
            let _ = writeln!(out, "  stop_reasons: {}", sr.join(", "));
            if !batch.root_causes.is_empty() {
                let rc: Vec<String> = batch.root_causes.iter().map(|(k, v)| format!("{k}={v}")).collect();
                let _ = writeln!(out, "  root_causes: {}", rc.join(", "));
            }
            if !batch.worst_sectors.is_empty() {
                let _ = writeln!(out, "  Топ худших 3D-секторов по Stall Hotspots:");
                for (i, t) in batch.worst_sectors.iter().take(12).enumerate() {
                    let _ = writeln!(
                        out,
                        "    #{:<2} {:<14} -{:<6.1}s · runs={:<2} · hs={:<2} · reason={:<20} · sample={}",
                        i + 1,
                        &t.sector_id[..t.sector_id.len().min(14)],
                        t.total_lost_s,
                        t.runs_affected,
                        t.hotspot_count,
                        t.dominant_reason,
                        t.sample_run_id
                    );
                }
            }
        }
        "pin" | "unpin" => {
            let id = args.get(1).ok_or("usage: wf-dev replay pin|unpin <run_id>")?;
            let pin = sub == "pin";
            store.set_pinned(id, pin)?;
            if json_mode {
                let _ = writeln!(out, "{}", serde_json::json!({ "ok": true, "id": id, "pinned": pin }));
            } else {
                let _ = writeln!(out, "Run Replay {id}: pinned={pin}");
            }
        }
        "open" => {
            let target = args.get(1).map(String::as_str);
            let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf()));
            let replay_bin = exe_dir
                .as_ref()
                .map(|d| d.join(if cfg!(windows) { "wf-replay.exe" } else { "wf-replay" }))
                .filter(|p| p.exists())
                .unwrap_or_else(|| {
                    std::path::PathBuf::from(if cfg!(windows) { "wf-replay.exe" } else { "wf-replay" })
                });
            let mut cmd = std::process::Command::new(&replay_bin);
            if let Some(t) = target {
                cmd.arg(t);
            }
            cmd.spawn()
                .map_err(|e| format!("не удалось запустить {}: {e} (собери `cargo build --bin wf-replay`)", replay_bin.display()))?;
            let _ = writeln!(out, "Запущен {} {}", replay_bin.display(), target.unwrap_or("last"));
        }
        _ => return Err(format!("неизвестная подкоманда replay: {sub}")),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use wf_proto::{HudWaypointKind, HudWaypointTelemetry};
    use wf_replay::{
        ArcProbe, DecisionFrame, InteractiveBarrier, InteractiveBarrierKind, ManeuverCandidate,
        ReplayStore, ReplayWriter, RouteSnapshot,
    };

    static SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_store(tag: &str) -> (std::path::PathBuf, ReplayStore) {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "wf_dev_replay_cmd_{tag}_{}_{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = ReplayStore::new(dir.clone());
        (dir, store)
    }

    fn args(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|s| (*s).to_owned()).collect()
    }

    fn run_str(store: &ReplayStore, cmd: &[&str], json: bool) -> String {
        let mut buf = Vec::new();
        run_replay_cmd_with_writer(store, &args(cmd), json, &mut buf).expect("cmd ok");
        String::from_utf8(buf).unwrap()
    }

    fn write_sample_run(root: &std::path::Path, id: &str, with_incidents: bool) {
        let mut w = ReplayWriter::create(root, id, "test", "tas").unwrap();
        w.push_route(RouteSnapshot {
            rebuild_reason: "init".into(),
            mode: "Parkour".into(),
            pts: vec![[0.0, 0.0, 0.0], [50.0, 0.0, 0.0]],
            stop: Some([50.0, 0.0, 0.0]),
            ..Default::default()
        })
        .unwrap();
        w.push_route(RouteSnapshot {
            rebuild_reason: "corridor_replan".into(),
            mode: "Parkour".into(),
            pts: vec![[10.0, 0.0, 0.0], [50.0, 0.0, 0.0]],
            stop: Some([50.0, 0.0, 0.0]),
            ..Default::default()
        })
        .unwrap();
        for i in 0..45u32 {
            let rv = if i < 10 { 0 } else { 1 };
            w.push_frame(DecisionFrame {
                idx: i,
                t_ms: i * 100,
                ts_ms: 1000 + i as u64 * 100,
                route_version: rv,
                player: [10.0, 0.0, 0.0],
                vel: [0.1, 1.2, 0.0],
                speed: 0.3,
                grounded: i % 2 == 0,
                keys: [true, false, false, false, true],
                action: "Sprint".into(),
                phase: "Захват: эвакуация".into(),
                sector_id: "sec_0_0".into(),
                maneuver_phase: "Parkour".into(),
                camera_owner: "Travel".into(),
                camera_reason: "Steady".into(),
                cam_vel: 4.0,
                cam_accel: 12.0,
                active_barrier: Some(InteractiveBarrier {
                    pos: [11.0, 0.0, 0.0],
                    kind: InteractiveBarrierKind::ConsoleX,
                }),
                bj_clear: 0.65,
                ceil_ok: true,
                arc_ok: false,
                stop_dist: 40.0,
                bj_reject: "low_ceiling".into(),
                hud_waypoint: Some(HudWaypointTelemetry {
                    pos: [50.0, 0.0, 0.0],
                    kind: HudWaypointKind::Extraction,
                    age_ms: 120,
                    valid: true,
                    source: "mem".into(),
                }),
                candidates: vec![ManeuverCandidate {
                    name: "BulletJump".into(),
                    feasible: false,
                    reject_reason: "low_ceiling".into(),
                    progress_rate: 0.0,
                    chosen: false,
                }],
                arc_probes: vec![ArcProbe {
                    kind: "bj".into(),
                    points: vec![[10.0, 0.0, 0.0], [11.0, 1.0, 0.0]],
                    clear: false,
                    hit_pos: Some([10.5, 0.8, 0.0]),
                }],
                ..Default::default()
            })
            .unwrap();
        }
        if with_incidents {
            std::fs::write(
                w.dir().join("incidents.jsonl"),
                "{\"idx\":0,\"t_ms\":1500,\"kind\":\"door_stuck\",\"detail\":\"locked\",\"player\":[10.0,0.0,0.0]}\n",
            )
            .unwrap();
        }
        w.finish("mission_complete").unwrap();
    }

    #[test]
    fn replay_events_merges_incidents_and_filters_by_kind() {
        let (dir, store) = temp_store("events");
        write_sample_run(&dir, "run_a", true);

        let json_all = run_str(&store, &["events", "run_a"], true);
        let v: serde_json::Value = serde_json::from_str(&json_all).unwrap();
        assert_eq!(v["incidents"], 1);
        let evs = v["events"].as_array().unwrap();
        assert!(evs.iter().any(|e| e["kind"] == "route_rebuild"));
        assert!(evs.iter().any(|e| e["kind"] == "incident:door_stuck"));

        let json_inc = run_str(&store, &["events", "run_a", "--kind", "door_stuck"], true);
        let v_inc: serde_json::Value = serde_json::from_str(&json_inc).unwrap();
        assert_eq!(v_inc["total"], 1);

        let text = run_str(&store, &["events", "run_a"], false);
        assert!(text.contains("incident:door_stuck"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn replay_slice_omits_candidates_and_probes_by_default_and_includes_on_flag() {
        let (dir, store) = temp_store("slice");
        write_sample_run(&dir, "run_s", false);

        let def_json = run_str(&store, &["slice", "run_s", "--t", "0..2", "--stride", "5"], true);
        let v_def: serde_json::Value = serde_json::from_str(&def_json).unwrap();
        let f0 = &v_def["frames"][0];
        assert!(f0.get("candidates").is_none());
        assert!(f0.get("arc_probes").is_none());
        assert_eq!(f0["maneuver_phase"], "Parkour");
        assert_eq!(f0["camera_reason"], "Steady");
        assert!(f0["active_barrier"].is_object());
        assert!(f0["hud_waypoint"].is_object());
        assert!(f0["vy"].is_number());
        assert!(f0["stop_dist"].is_number());

        let full_json = run_str(
            &store,
            &["slice", "run_s", "--t", "0..2", "--stride", "5", "--candidates", "--probes"],
            true,
        );
        let v_full: serde_json::Value = serde_json::from_str(&full_json).unwrap();
        assert!(v_full["frames"][0]["candidates"].is_array());
        assert!(v_full["frames"][0]["arc_probes"].is_array());

        let text = run_str(&store, &["slice", "run_s", "--t", "0..1", "--candidates", "--probes"], false);
        assert!(text.contains("vy=+1.2"));
        assert!(text.contains("candidates:"));
        assert!(text.contains("probes:"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn replay_report_hotspots_diff_and_batch_include_root_causes_and_3d_metrics() {
        let (dir, store) = temp_store("suite");
        write_sample_run(&dir, "run_1", true);
        write_sample_run(&dir, "run_2", false);

        // Smoke public seam directly.
        handle_replay_cmd_with_store(&store, &args(&["report", "run_1"]), false).unwrap();

        let rep_json = run_str(&store, &["report", "run_1"], true);
        let vr: serde_json::Value = serde_json::from_str(&rep_json).unwrap();
        assert_eq!(vr["report"]["incidents_count"], 1);
        assert_eq!(vr["report"]["route_rebuilds"], 1);
        assert_eq!(vr["report"]["root_causes"][0][0], "door_or_barrier");
        assert_eq!(vr["report"]["hotspots"][0]["dominant_reason"], "door_or_barrier");

        let hs_text = run_str(&store, &["hotspots", "run_1"], false);
        assert!(hs_text.contains("door_or_barrier"));
        assert!(hs_text.contains("ConsoleX"));

        let diff_json = run_str(&store, &["diff", "run_1", "run_2"], true);
        let vd: serde_json::Value = serde_json::from_str(&diff_json).unwrap();
        assert_eq!(vd["delta"]["incidents_count"], -1);
        assert!(vd["delta"].get("airborne_pct").is_some());

        let batch_json = run_str(&store, &["batch"], true);
        let vb: serde_json::Value = serde_json::from_str(&batch_json).unwrap();
        assert_eq!(vb["runs_analyzed"], 2);
        assert_eq!(vb["root_causes"][0][0], "door_or_barrier");
        assert_eq!(vb["root_causes"][0][1], 2);

        let batch_text = run_str(&store, &["batch"], false);
        assert!(batch_text.contains("root_causes: door_or_barrier=2"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn replay_report_loads_wfs3_by_default_and_respects_geometry_flags() {
        use wf_replay::geometry::Geometry;
        use wf_replay::scene::SceneDump;

        let (dir, store) = temp_store("wfs3_default");
        let mut w = replay::ReplayWriter::create(&dir, "run_clip", "hepit", "Volt").unwrap();
        let wall_tris = vec![
            [[4.8, 0.0, -3.0], [4.8, 3.0, -3.0], [4.8, 3.0, 3.0]],
            [[4.8, 0.0, -3.0], [4.8, 3.0, 3.0], [4.8, 0.0, 3.0]],
        ];
        let mut coll_val = serde_json::to_value(Geometry::from_tris(wall_tris).export_snap()).unwrap();
        for s in coll_val["shapes"].as_array_mut().unwrap() {
            s["info"]["flags"] = serde_json::json!(3);
        }
        let coll_snap = serde_json::from_value(coll_val).unwrap();
        let dump = SceneDump {
            name: "world".into(),
            sector_id: Some("sec_0_0".into()),
            incident_kind: None,
            ts_ms: 1000,
            player: [0.0, 0.0, 0.0],
            matrix: [0.0; 16],
            phase: "move".into(),
            collision: Some(coll_snap),
            view: None,
            visual: None,
            route_pts: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
            route_jumps: vec![false, false],
            stop: Some([10.0, 0.0, 0.0]),
            trace_samples: Vec::new(),
            dynamic_obstacles: Vec::new(),
            interactive_barriers: Vec::new(),
        };
        w.write_world(&dump).unwrap();
        w.push_route(replay::RouteSnapshot {
            generation: 1,
            mode: "hud_local_3d".into(),
            rebuild_reason: "initial".into(),
            pts: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
            jumps: vec![false, false],
            stop: Some([10.0, 0.0, 0.0]),
            ..Default::default()
        })
        .unwrap();
        for i in 0..35u32 {
            w.push_frame(replay::DecisionFrame {
                t_ms: i * 100,
                ts_ms: 1000 + i as u64 * 100,
                world_version: 0,
                route_version: 0,
                player: [4.2, 0.0, 0.0],
                speed: 0.2,
                grounded: true,
                stuck: true,
                action: "Sprint".into(),
                phase: "move".into(),
                sector_id: "sec_0_0".into(),
                ..Default::default()
            })
            .unwrap();
        }
        w.finish("stuck_timeout").unwrap();

        // Default report loads WFS3 and classifies wall_clip.
        let rep_default = run_str(&store, &["report", "run_clip"], true);
        let vd: serde_json::Value = serde_json::from_str(&rep_default).unwrap();
        assert_eq!(vd["report"]["geometry"]["available"], true);
        assert!(vd["report"]["geometry"]["total_wall_clips"].as_u64().unwrap() >= 1);
        assert_eq!(vd["report"]["hotspots"][0]["dominant_reason"], "wall_clip");

        // --no-geometry skips WFS3.
        let rep_nogeo = run_str(&store, &["report", "run_clip", "--no-geometry"], true);
        let vn: serde_json::Value = serde_json::from_str(&rep_nogeo).unwrap();
        assert!(vn["report"]["geometry"].is_null());

        // batch skips WFS3 by default, includes it with --geometry.
        let b_fast: serde_json::Value =
            serde_json::from_str(&run_str(&store, &["batch"], true)).unwrap();
        assert_eq!(b_fast["geometry_runs"], 0);
        let b_geo: serde_json::Value =
            serde_json::from_str(&run_str(&store, &["batch", "--geometry"], true)).unwrap();
        assert_eq!(b_geo["geometry_runs"], 1);
        assert!(b_geo["total_wall_clips"].as_u64().unwrap() >= 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn replay_slice_renders_non_empty_worker_guard_lease_and_transition_fields() {
        use wf_proto::workers::{InputLeaseOwner, TransitionPhase, WorkerId};

        let (dir, store) = temp_store("slice_workers");
        let mut w = replay::ReplayWriter::create(&dir, "run_w", "ukko", "Gauss").unwrap();
        w.push_frame(replay::DecisionFrame {
            t_ms: 0,
            ts_ms: 1000,
            player: [0.0, 0.0, 0.0],
            action: "Sprint".into(),
            ..Default::default()
        })
        .unwrap();
        w.push_frame(replay::DecisionFrame {
            t_ms: 500,
            ts_ms: 1500,
            player: [5.0, 0.0, 0.0],
            action: "MachRush".into(),
            active_worker: Some(WorkerId::Gauss),
            input_lease: InputLeaseOwner::Gameplay,
            guard_verdict: Some("Constrain(LowCeilingGuard)".into()),
            transition_state: TransitionPhase::WaitingConfirm,
            ..Default::default()
        })
        .unwrap();
        w.finish("ok").unwrap();

        let text = run_str(&store, &["slice", "run_w", "--t", "0..1", "--stride", "1"], false);
        let lines: Vec<&str> = text.lines().collect();
        let line0 = lines.iter().find(|l| l.contains("0.00s")).expect("frame 0 line");
        assert!(!line0.contains("worker="), "default frame should omit worker: {line0}");
        assert!(!line0.contains("lease="), "default frame should omit lease: {line0}");
        assert!(!line0.contains("guard="), "default frame should omit guard: {line0}");
        assert!(!line0.contains("trans="), "default frame should omit trans: {line0}");

        let line1 = lines.iter().find(|l| l.contains("0.50s")).expect("frame 1 line");
        assert!(line1.contains("worker=Gauss"), "expected worker=Gauss in: {line1}");
        assert!(line1.contains("lease=Gameplay"), "expected lease=Gameplay in: {line1}");
        assert!(
            line1.contains("guard=Constrain(LowCeilingGuard)"),
            "expected guard verdict in: {line1}"
        );
        assert!(
            line1.contains("trans=WaitingConfirm"),
            "expected trans=WaitingConfirm in: {line1}"
        );

        let json_out = run_str(&store, &["slice", "run_w", "--t", "0..1", "--stride", "1"], true);
        let v: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        let f1 = &v["frames"][1];
        assert_eq!(f1["active_worker"], "Gauss");
        assert_eq!(f1["input_lease"], "Gameplay");
        assert_eq!(f1["guard_verdict"], "Constrain(LowCeilingGuard)");
        assert_eq!(f1["transition_state"], "WaitingConfirm");

        let _ = std::fs::remove_dir_all(&dir);
    }
}

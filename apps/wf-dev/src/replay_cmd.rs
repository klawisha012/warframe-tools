//! Offline `Run Replay` CLI suite (`wf-dev replay ...`, ADR-0015).

use crate::replay;
use crate::replay_geo;

pub fn handle_replay_cmd(args: &[String], json_mode: bool) -> Result<(), String> {
    handle_replay_cmd_with_store(&replay::ReplayStore::default_store(), args, json_mode)
}

pub fn handle_replay_cmd_with_store(
    store: &replay::ReplayStore,
    args: &[String],
    json_mode: bool,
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
        let mut out: Vec<replay::ReplayEntry> = entries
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
            out.truncate(n);
        }
        out
    };

    match sub {
        "audit" => replay_geo::handle_replay_audit(store, &args[1..], json_mode)?,
        "raycast" => replay_geo::handle_replay_raycast(store, &args[1..], json_mode)?,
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
                println!("{}", serde_json::to_string_pretty(&items).unwrap());
                return Ok(());
            }
            println!(
                "{:<20} {:>6} {:>6} {:>6} {:<14} {:<10} {:<8} {}",
                "ID", "Dur", "Frm", "MB", "Stop", "Mission", "Rev", "Flags"
            );
            for e in &entries {
                let flags = format!(
                    "{}{}",
                    if e.meta.pinned { "[PIN] " } else { "" },
                    if e.meta.anomaly { "[ANOM]" } else { "" }
                );
                println!(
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
        "report" => {
            let target = store.resolve_target(args.get(1).map(String::as_str))?;
            let (meta, rep) = replay::analyze_replay_dir(&target)?;
            if json_mode {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({ "meta": meta, "report": rep }))
                        .unwrap()
                );
                return Ok(());
            }
            println!(
                "Run Replay {} [stop={} mission={} rev={}]: {:.1}s ({} frm, {:.1} fps, {} rts) · {:.0}m · avg {:.1} m/s (net {:.1}) · slow {:.1}s · stuck {:.1}s · wh={} · gaps={} (max_dt={}ms)",
                meta.id,
                meta.stop_reason,
                if meta.mission.is_empty() { "-" } else { &meta.mission },
                if meta.git_rev.is_empty() { "-" } else { &meta.git_rev },
                rep.duration_s,
                rep.frames,
                rep.fps,
                rep.routes,
                rep.distance_m,
                rep.avg_speed,
                rep.net_speed,
                rep.slow_s,
                rep.stuck_s,
                rep.wall_hits,
                rep.attach_gaps,
                rep.max_dt_ms
            );
            println!(
                "  cam_vel p95={:.1} · cam_accel p95={:.1} max={:.1}",
                rep.cam_vel_p95, rep.cam_accel_p95, rep.cam_accel_max
            );
            if !rep.phases.is_empty() {
                println!("  Фазы:");
                for p in &rep.phases {
                    println!(
                        "    {:<26} {:5.1}s · {:6.0}m · {:4.1} m/s",
                        p.phase, p.duration_s, p.distance_m, p.avg_speed
                    );
                }
            }
            if !rep.hotspots.is_empty() {
                println!("  Stall Hotspots (топ-5):");
                for h in rep.hotspots.iter().take(5) {
                    println!(
                        "    #{} {:.1}..{:.1}s (-{:.1}s) [{}] sector={} phase='{}' act={} rej={}",
                        h.idx,
                        h.t_start_s,
                        h.t_end_s,
                        h.lost_s,
                        h.dominant_reason,
                        &h.sector_id[..h.sector_id.len().min(12)],
                        h.phase,
                        h.top_action,
                        if h.top_reject.is_empty() { "-" } else { &h.top_reject }
                    );
                }
            }
            if !rep.actions.is_empty() {
                let top_a: Vec<String> = rep.actions.iter().take(6).map(|(k, v)| format!("{k}={v}")).collect();
                println!("  Действия: {}", top_a.join(", "));
            }
            if !rep.top_rejects.is_empty() {
                let top_r: Vec<String> = rep.top_rejects.iter().take(6).map(|(k, v)| format!("{k}={v}")).collect();
                println!("  Rejects: {}", top_r.join(", "));
            }
        }
        "hotspots" => {
            let target = store.resolve_target(args.get(1).map(String::as_str))?;
            let (meta, rep) = replay::analyze_replay_dir(&target)?;
            if json_mode {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({ "id": meta.id, "hotspots": rep.hotspots }))
                        .unwrap()
                );
                return Ok(());
            }
            println!(
                "Stall Hotspots для {} ({} шт., всего -{:.1}s):",
                meta.id,
                rep.hotspots.len(),
                rep.stuck_s
            );
            for h in &rep.hotspots {
                println!(
                    "  #{} {:5.1}..{:5.1}s (-{:4.1}s) [{:<11}] sector={:<12} pos=({:.1},{:.1},{:.1}) phase='{}' act={} rej={}",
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
                    if h.top_reject.is_empty() { "-" } else { &h.top_reject }
                );
            }
        }
        "slice" => {
            if args.iter().any(|a| a == "--map") {
                return Err("флаг --map удалён (2D-карты не поддерживаются; используй 3D-просмотрщик `wf-replay`)".into());
            }
            let target = store.resolve_target(args.get(1).map(String::as_str))?;
            let (meta, frames, routes) = replay::load_frames_only(&target)?;
            let mut t_range: Option<(f32, f32)> = None;
            let mut hotspot_idx: Option<usize> = None;
            let mut stride = 5usize;
            let mut i = 2;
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
                    serde_json::json!({
                        "t_s": f.t_ms as f32 / 1000.0,
                        "pos": f.player,
                        "speed": f.speed,
                        "grounded": f.grounded,
                        "action": replay::normalize_action_name(&f.action),
                        "phase": f.phase,
                        "sector_id": f.sector_id,
                        "camera_owner": f.camera_owner,
                        "cam_vel": f.cam_vel,
                        "cam_accel": f.cam_accel,
                        "close_block": f.close_block,
                        "bj_clear": f.bj_clear,
                        "bj_reject": f.bj_reject,
                        "candidates": f.candidates,
                    })
                })
                .collect();
            if json_mode {
                println!(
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
            println!(
                "Срез {} [{:.1}..{:.1}s] ({} кадров, шаг {}):",
                meta.id,
                t_a,
                t_b,
                slice_frames.len(),
                stride
            );
            for f in slice_frames.iter().step_by(stride) {
                println!(
                    "  {:5.2}s pos=({:6.1},{:5.1},{:6.1}) spd={:4.1} g={} blk={} act={:<14} cam={:<15} rej={}",
                    f.t_ms as f32 / 1000.0,
                    f.player[0],
                    f.player[1],
                    f.player[2],
                    f.speed,
                    u8::from(f.grounded),
                    u8::from(f.close_block),
                    replay::normalize_action_name(&f.action),
                    f.camera_owner,
                    if f.bj_reject.is_empty() { "-" } else { &f.bj_reject }
                );
            }
        }
        "diff" => {
            let a_path = store.resolve_target(args.get(1).map(String::as_str))?;
            let b_path = store.resolve_target(args.get(2).map(String::as_str))?;
            let (ma, ra) = replay::analyze_replay_dir(&a_path)?;
            let (mb, rb) = replay::analyze_replay_dir(&b_path)?;
            if json_mode {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "a": { "meta": ma, "report": ra },
                        "b": { "meta": mb, "report": rb },
                        "delta": {
                            "duration_s": rb.duration_s - ra.duration_s,
                            "avg_speed": rb.avg_speed - ra.avg_speed,
                            "net_speed": rb.net_speed - ra.net_speed,
                            "stuck_s": rb.stuck_s - ra.stuck_s,
                            "slow_s": rb.slow_s - ra.slow_s,
                            "wall_hits": rb.wall_hits as i64 - ra.wall_hits as i64,
                            "hotspots": rb.hotspots.len() as i64 - ra.hotspots.len() as i64,
                        }
                    }))
                    .unwrap()
                );
                return Ok(());
            }
            println!("{:<18} {:>18} {:>18} {:>12}", "Метрика", ma.id, mb.id, "Δ (B - A)");
            println!("{:<18} {:>17.1}s {:>17.1}s {:>+11.1}s", "duration_s", ra.duration_s, rb.duration_s, rb.duration_s - ra.duration_s);
            println!("{:<18} {:>18.1} {:>18.1} {:>+12.1}", "avg_speed", ra.avg_speed, rb.avg_speed, rb.avg_speed - ra.avg_speed);
            println!("{:<18} {:>18.1} {:>18.1} {:>+12.1}", "net_speed", ra.net_speed, rb.net_speed, rb.net_speed - ra.net_speed);
            println!("{:<18} {:>17.1}s {:>17.1}s {:>+11.1}s", "stuck_s", ra.stuck_s, rb.stuck_s, rb.stuck_s - ra.stuck_s);
            println!("{:<18} {:>17.1}s {:>17.1}s {:>+11.1}s", "slow_s", ra.slow_s, rb.slow_s, rb.slow_s - ra.slow_s);
            println!("{:<18} {:>18} {:>18} {:>+12}", "wall_hits", ra.wall_hits, rb.wall_hits, rb.wall_hits as i64 - ra.wall_hits as i64);
            println!("{:<18} {:>18} {:>18} {:>+12}", "hotspots", ra.hotspots.len(), rb.hotspots.len(), rb.hotspots.len() as i64 - ra.hotspots.len() as i64);
        }
        "batch" => {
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
                if let Ok(pair) = replay::analyze_replay_dir(&e.path) {
                    analyzed.push(pair);
                }
            }
            let batch = replay::aggregate_batch(&analyzed);
            if json_mode {
                println!("{}", serde_json::to_string_pretty(&batch).unwrap());
                return Ok(());
            }
            println!(
                "Batch по {} прогонам: completed={} anomalies={} · avg_dur={:.1}s · avg_spd={:.1} m/s · total_lost={:.1}s · attach_gaps={}",
                batch.runs_analyzed,
                batch.completed,
                batch.anomalies,
                batch.avg_duration_s,
                batch.avg_speed,
                batch.total_lost_s,
                batch.total_attach_gaps
            );
            let sr: Vec<String> = batch.stop_reasons.iter().map(|(k, v)| format!("{k}={v}")).collect();
            println!("  stop_reasons: {}", sr.join(", "));
            if !batch.worst_sectors.is_empty() {
                println!("  Топ худших 3D-секторов по Stall Hotspots:");
                for (i, t) in batch.worst_sectors.iter().take(12).enumerate() {
                    println!(
                        "    #{:<2} {:<14} -{:<6.1}s · runs={:<2} · hs={:<2} · reason={:<11} · sample={}",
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
                println!("{}", serde_json::json!({ "ok": true, "id": id, "pinned": pin }));
            } else {
                println!("Run Replay {id}: pinned={pin}");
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
            println!("Запущен {} {}", replay_bin.display(), target.unwrap_or("last"));
        }
        _ => return Err(format!("неизвестная подкоманда replay: {sub}")),
    }
    Ok(())
}

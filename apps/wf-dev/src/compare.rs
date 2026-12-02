//! `runs.jsonl` logging and `wf-dev compare` implementation.

use crate::dev_proto::{RunResponse, TraceSummaryResponse};
use crate::replay;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

pub fn runs_log_file() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("warframe-tools");
    let _ = std::fs::create_dir_all(&base);
    base.join("runs.jsonl")
}

pub fn best_logged_duration(path: &Path, mission: &str) -> Option<f32> {
    let text = std::fs::read_to_string(path).ok()?;
    text.lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|v| {
            v.get("mission").and_then(|x| x.as_str()) == Some(mission)
                && v.get("stop_reason").and_then(|x| x.as_str()) == Some("mission_complete")
        })
        .filter_map(|v| v.get("duration_s").and_then(|x| x.as_f64()).map(|d| d as f32))
        .fold(None, |acc, d| Some(acc.map_or(d, |b: f32| b.min(d))))
}

pub fn run_elapsed(res: &RunResponse) -> f32 {
    if res.elapsed_s > 0.0 {
        res.elapsed_s as f32
    } else {
        res.report.duration_s
    }
}

pub fn append_run_log(
    path: &Path,
    mission: &str,
    res: &RunResponse,
    summary: Option<&TraceSummaryResponse>,
) {
    let ts_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let wall_clips = summary.map(|s| s.wall_clips_seen);
    let min_clearance_m: Option<f32> = None;
    let cam_accel_p95 = summary.map(|s| s.cam_accel_p95);
    let cam_accel_max = summary.map(|s| s.cam_accel_max);
    let route_rebuilds = summary
        .map(|s| s.route_rebuilds as u64)
        .unwrap_or(res.report.counters.route_refreshes);
    let hud_wp = summary
        .and_then(|s| s.hud_waypoint.as_ref())
        .or(res.report.hud_waypoint.as_ref());
    let hud_wp_valid_pct = hud_wp.map(|w| if w.valid { 100.0f32 } else { 0.0f32 });
    let top_root_causes: Vec<String> = if !res.report.hotspots.is_empty() {
        let mut by_reason: BTreeMap<&str, f32> = BTreeMap::new();
        for h in &res.report.hotspots {
            if !h.dominant_reason.is_empty() {
                *by_reason.entry(h.dominant_reason.as_str()).or_insert(0.0) += h.lost_s;
            }
        }
        let mut ranked: Vec<(&str, f32)> = by_reason.into_iter().collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        ranked.into_iter().take(3).map(|(k, _)| k.to_owned()).collect()
    } else if let Some(sum) = summary {
        sum.slow_breakdown.iter().take(3).map(|(k, _)| k.clone()).collect()
    } else {
        Vec::new()
    };

    let rec = serde_json::json!({
        "ts_ms": ts_ms,
        "mission": mission,
        "replay_id": res.replay_id,
        "git_rev": replay::current_git_rev(),
        "stop_reason": res.stop_reason,
        "duration_s": run_elapsed(res),
        "trace_duration_s": res.report.duration_s,
        "gameplay_s": res.gameplay_s,
        "elapsed_s": res.elapsed_s,
        "distance_m": res.report.distance_m,
        "avg_speed": res.report.avg_speed,
        "net_speed": res.report.net_speed,
        "stuck_s": res.report.stuck_s,
        "slow_s": res.report.time_loss.slow_s,
        "wall_hits": res.report.counters.wall_hits,
        "wall_clips": wall_clips,
        "min_clearance_m": min_clearance_m,
        "cam_accel_p95": cam_accel_p95,
        "cam_accel_max": cam_accel_max,
        "route_rebuilds": route_rebuilds,
        "hud_wp_valid_pct": hud_wp_valid_pct,
        "top_root_causes": top_root_causes,
        "backtracks": res.report.counters.backtracks,
        "route_refreshes": res.report.counters.route_refreshes,
        "phases": res.report.phases,
        "time_loss": res.report.time_loss,
        "hotspots": res.report.hotspots,
    });
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{rec}");
    }
}

pub fn handle_compare_cmd(args: &[String], json_mode: bool) -> Result<(), String> {
    handle_compare_with_path(&runs_log_file(), args, json_mode)
}

pub fn handle_compare_with_path(path: &Path, args: &[String], json_mode: bool) -> Result<(), String> {
    let (diff, text) = build_compare_report(path, args)?;
    if json_mode {
        println!("{diff}");
    } else {
        println!("{text}");
    }
    Ok(())
}

pub(crate) fn build_compare_report(
    path: &Path,
    args: &[String],
) -> Result<(serde_json::Value, String), String> {
    let mut mission: Option<String> = None;
    let mut best = false;
    for a in args {
        if a == "--best" {
            best = true;
        } else if a.starts_with('-') {
            return Err(format!("неизвестный флаг compare: {a}"));
        } else if mission.is_none() {
            mission = Some(a.to_ascii_lowercase());
        } else {
            return Err(format!("лишний аргумент compare: {a}"));
        }
    }

    let text = std::fs::read_to_string(path)
        .map_err(|_| format!("лог прогонов не найден: {}", path.display()))?;
    let entries: Vec<serde_json::Value> = text
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|v| {
            mission
                .as_deref()
                .is_none_or(|m| v.get("mission").and_then(|x| x.as_str()) == Some(m))
        })
        .collect();
    if entries.len() < 2 {
        return Err(format!(
            "недостаточно записей в {} для сравнения (найдено {})",
            path.display(),
            entries.len()
        ));
    }

    let cur = entries.last().unwrap();
    let history = &entries[..entries.len() - 1];
    let dur = |v: &serde_json::Value| {
        v.get("duration_s")
            .and_then(|x| x.as_f64())
            .unwrap_or(f64::INFINITY)
    };
    let prev = if best {
        history
            .iter()
            .filter(|v| v.get("stop_reason").and_then(|x| x.as_str()) == Some("mission_complete"))
            .min_by(|a, b| dur(a).total_cmp(&dur(b)))
            .or_else(|| history.iter().min_by(|a, b| dur(a).total_cmp(&dur(b))))
            .unwrap()
    } else {
        history
            .iter()
            .rev()
            .find(|v| v.get("stop_reason").and_then(|x| x.as_str()) == Some("mission_complete"))
            .unwrap_or(&entries[entries.len() - 2])
    };

    let opt_f = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_f64());
    let opt_i = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_i64());
    let df = |a: Option<f64>, b: Option<f64>| a.zip(b).map(|(x, y)| x - y);
    let di = |a: Option<i64>, b: Option<i64>| a.zip(b).map(|(x, y)| x - y);

    let (c_dur, p_dur) = (opt_f(cur, "duration_s"), opt_f(prev, "duration_s"));
    let (c_avg, p_avg) = (opt_f(cur, "avg_speed"), opt_f(prev, "avg_speed"));
    let (c_net, p_net) = (opt_f(cur, "net_speed"), opt_f(prev, "net_speed"));
    let (c_stuck, p_stuck) = (opt_f(cur, "stuck_s"), opt_f(prev, "stuck_s"));
    let (c_slow, p_slow) = (opt_f(cur, "slow_s"), opt_f(prev, "slow_s"));
    let (c_wh, p_wh) = (opt_i(cur, "wall_hits"), opt_i(prev, "wall_hits"));
    let (c_bt, p_bt) = (opt_i(cur, "backtracks"), opt_i(prev, "backtracks"));
    let (c_ref, p_ref) = (opt_i(cur, "route_refreshes"), opt_i(prev, "route_refreshes"));
    let (c_clips, p_clips) = (opt_i(cur, "wall_clips"), opt_i(prev, "wall_clips"));
    let (c_clr, p_clr) = (opt_f(cur, "min_clearance_m"), opt_f(prev, "min_clearance_m"));
    let (c_a95, p_a95) = (opt_f(cur, "cam_accel_p95"), opt_f(prev, "cam_accel_p95"));
    let (c_amax, p_amax) = (opt_f(cur, "cam_accel_max"), opt_f(prev, "cam_accel_max"));
    let (c_reb, p_reb) = (opt_i(cur, "route_rebuilds"), opt_i(prev, "route_rebuilds"));
    let (c_wp, p_wp) = (opt_f(cur, "hud_wp_valid_pct"), opt_f(prev, "hud_wp_valid_pct"));

    let opt_causes = |v: &serde_json::Value| -> serde_json::Value {
        v.get("top_root_causes").cloned().unwrap_or(serde_json::Value::Null)
    };
    let fmt_causes = |v: &serde_json::Value| -> String {
        v.get("top_root_causes")
            .and_then(|x| x.as_array())
            .filter(|a| !a.is_empty())
            .map(|a| {
                a.iter()
                    .filter_map(|e| e.as_str())
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .unwrap_or_else(|| "-".to_owned())
    };

    let mode = if best { "best" } else { "previous" };
    let diff = serde_json::json!({
        "mode": mode,
        "mission": cur.get("mission"),
        "current": {
            "stop_reason": cur.get("stop_reason"),
            "duration_s": c_dur,
            "avg_speed": c_avg,
            "net_speed": c_net,
            "stuck_s": c_stuck,
            "slow_s": c_slow,
            "wall_hits": c_wh,
            "backtracks": c_bt,
            "route_refreshes": c_ref,
            "wall_clips": c_clips,
            "min_clearance_m": c_clr,
            "cam_accel_p95": c_a95,
            "cam_accel_max": c_amax,
            "route_rebuilds": c_reb,
            "hud_wp_valid_pct": c_wp,
            "top_root_causes": opt_causes(cur),
        },
        "baseline": {
            "stop_reason": prev.get("stop_reason"),
            "duration_s": p_dur,
            "avg_speed": p_avg,
            "net_speed": p_net,
            "stuck_s": p_stuck,
            "slow_s": p_slow,
            "wall_hits": p_wh,
            "backtracks": p_bt,
            "route_refreshes": p_ref,
            "wall_clips": p_clips,
            "min_clearance_m": p_clr,
            "cam_accel_p95": p_a95,
            "cam_accel_max": p_amax,
            "route_rebuilds": p_reb,
            "hud_wp_valid_pct": p_wp,
            "top_root_causes": opt_causes(prev),
        },
        "delta": {
            "duration_s": df(c_dur, p_dur),
            "avg_speed": df(c_avg, p_avg),
            "net_speed": df(c_net, p_net),
            "stuck_s": df(c_stuck, p_stuck),
            "slow_s": df(c_slow, p_slow),
            "wall_hits": di(c_wh, p_wh),
            "backtracks": di(c_bt, p_bt),
            "route_refreshes": di(c_ref, p_ref),
            "wall_clips": di(c_clips, p_clips),
            "min_clearance_m": df(c_clr, p_clr),
            "cam_accel_p95": df(c_a95, p_a95),
            "cam_accel_max": df(c_amax, p_amax),
            "route_rebuilds": di(c_reb, p_reb),
            "hud_wp_valid_pct": df(c_wp, p_wp),
        },
    });

    let ff = |v: Option<f64>, prec: usize, unit: &str| {
        v.map_or_else(|| "-".to_owned(), |x| format!("{x:.prec$}{unit}"))
    };
    let fdf = |v: Option<f64>, prec: usize, unit: &str| {
        v.map_or_else(|| "-".to_owned(), |x| format!("{x:+.prec$}{unit}"))
    };
    let fi = |v: Option<i64>| v.map_or_else(|| "-".to_owned(), |x| x.to_string());
    let fdi = |v: Option<i64>| v.map_or_else(|| "-".to_owned(), |x| format!("{x:+}"));

    let mission_label = cur.get("mission").and_then(|x| x.as_str()).unwrap_or("?");
    let line1 = format!(
        "Сравнение ({mission_label}, {mode}): {} vs {} (Δ={}) · ср. {} vs {} (Δ={}) · net {} vs {} (Δ={}) · wh {} vs {} (Δ={}) · bt {} vs {} (Δ={}) · refreshes {} vs {} (Δ={})",
        ff(c_dur, 1, "с"), ff(p_dur, 1, "с"), fdf(df(c_dur, p_dur), 1, "с"),
        ff(c_avg, 1, " м/с"), ff(p_avg, 1, " м/с"), fdf(df(c_avg, p_avg), 1, ""),
        ff(c_net, 1, " м/с"), ff(p_net, 1, " м/с"), fdf(df(c_net, p_net), 1, ""),
        fi(c_wh), fi(p_wh), fdi(di(c_wh, p_wh)),
        fi(c_bt), fi(p_bt), fdi(di(c_bt, p_bt)),
        fi(c_ref), fi(p_ref), fdi(di(c_ref, p_ref)),
    );
    let line2 = format!(
        "3D: stuck {} vs {} (Δ={}) · slow {} vs {} (Δ={}) · clips {} vs {} (Δ={}) · clear {} vs {} (Δ={}) · cam_a95 {} vs {} (Δ={}) · cam_amax {} vs {} (Δ={}) · rebuilds {} vs {} (Δ={}) · hud_wp {} vs {} (Δ={}) · causes={} vs {}",
        ff(c_stuck, 1, "с"), ff(p_stuck, 1, "с"), fdf(df(c_stuck, p_stuck), 1, "с"),
        ff(c_slow, 1, "с"), ff(p_slow, 1, "с"), fdf(df(c_slow, p_slow), 1, "с"),
        fi(c_clips), fi(p_clips), fdi(di(c_clips, p_clips)),
        ff(c_clr, 2, "м"), ff(p_clr, 2, "м"), fdf(df(c_clr, p_clr), 2, "м"),
        ff(c_a95, 1, ""), ff(p_a95, 1, ""), fdf(df(c_a95, p_a95), 1, ""),
        ff(c_amax, 1, ""), ff(p_amax, 1, ""), fdf(df(c_amax, p_amax), 1, ""),
        fi(c_reb), fi(p_reb), fdi(di(c_reb, p_reb)),
        ff(c_wp, 0, "%"), ff(p_wp, 0, "%"), fdf(df(c_wp, p_wp), 0, "%"),
        fmt_causes(cur), fmt_causes(prev),
    );
    Ok((diff, format!("{line1}\n{line2}")))
}

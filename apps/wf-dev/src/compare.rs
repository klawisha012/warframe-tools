//! `runs.jsonl` logging and `wf-dev compare` implementation.

use crate::dev_proto::RunResponse;
use crate::replay;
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

pub fn append_run_log(path: &Path, mission: &str, res: &RunResponse) {
    let ts_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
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
        "wall_hits": res.report.counters.wall_hits,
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
    let mission = args.first().map(|s| s.to_ascii_lowercase());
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
    let prev = entries[..entries.len() - 1]
        .iter()
        .rev()
        .find(|v| v.get("stop_reason").and_then(|x| x.as_str()) == Some("mission_complete"))
        .unwrap_or(&entries[entries.len() - 2]);
    let f = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
    let i = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_i64()).unwrap_or(0);
    let diff = serde_json::json!({
        "mission": cur.get("mission"),
        "current": { "stop_reason": cur.get("stop_reason"), "duration_s": f(cur, "duration_s"), "avg_speed": f(cur, "avg_speed"), "wall_hits": i(cur, "wall_hits"), "backtracks": i(cur, "backtracks"), "route_refreshes": i(cur, "route_refreshes") },
        "baseline": { "stop_reason": prev.get("stop_reason"), "duration_s": f(prev, "duration_s"), "avg_speed": f(prev, "avg_speed"), "wall_hits": i(prev, "wall_hits"), "backtracks": i(prev, "backtracks"), "route_refreshes": i(prev, "route_refreshes") },
        "delta": { "duration_s": f(cur, "duration_s") - f(prev, "duration_s"), "avg_speed": f(cur, "avg_speed") - f(prev, "avg_speed"), "wall_hits": i(cur, "wall_hits") - i(prev, "wall_hits"), "backtracks": i(cur, "backtracks") - i(prev, "backtracks"), "route_refreshes": i(cur, "route_refreshes") - i(prev, "route_refreshes") },
    });
    if json_mode {
        println!("{diff}");
        return Ok(());
    }
    println!(
        "Сравнение ({:?}): {:.1}с vs {:.1}с (Δ={:+.1}с) · ср. {:.1} vs {:.1} м/с (Δ={:+.1}) · wh {} vs {} (Δ={:+}) · bt {} vs {} (Δ={:+}) · refreshes {} vs {} (Δ={:+})",
        cur.get("mission").and_then(|x| x.as_str()).unwrap_or("?"),
        f(cur, "duration_s"), f(prev, "duration_s"), f(cur, "duration_s") - f(prev, "duration_s"),
        f(cur, "avg_speed"), f(prev, "avg_speed"), f(cur, "avg_speed") - f(prev, "avg_speed"),
        i(cur, "wall_hits"), i(prev, "wall_hits"), i(cur, "wall_hits") - i(prev, "wall_hits"),
        i(cur, "backtracks"), i(prev, "backtracks"), i(cur, "backtracks") - i(prev, "backtracks"),
        i(cur, "route_refreshes"), i(prev, "route_refreshes"), i(cur, "route_refreshes") - i(prev, "route_refreshes"),
    );
    Ok(())
}

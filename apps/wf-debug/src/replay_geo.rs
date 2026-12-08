//! Headless `WFS3` 3D geometry CLI subcommands (`wf-dev replay audit`, `wf-dev replay raycast`).

use crate::replay;
use wf_replay::geometry_audit::{audit_replay_dir, plan_replay, raycast_replay, ClearanceCounts};

fn fmt_opt_m(v: Option<f32>) -> String {
    match v {
        Some(x) => format!("{x:.2}m"),
        None => "-".to_owned(),
    }
}

fn fmt_clearance(c: &ClearanceCounts) -> String {
    format!(
        "clip={} tight={} clear={} · min={} avg={}",
        c.clip_count,
        c.tight_count,
        c.clear_count,
        fmt_opt_m(c.min_clearance_m),
        fmt_opt_m(c.avg_clearance_m)
    )
}

pub fn handle_replay_audit(
    store: &replay::ReplayStore,
    args: &[String],
    json_mode: bool,
) -> Result<(), String> {
    let target = store.resolve_target(args.first().map(String::as_str))?;
    let (meta, audit) = audit_replay_dir(&target)?;
    if json_mode {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "id": meta.id,
                "meta": meta,
                "audit": audit,
            }))
            .unwrap()
        );
        return Ok(());
    }
    if !audit.available {
        println!(
            "WFS3 3D-аудит {}: нет WFS3-сцен (world.wfs отсутствует)",
            meta.id
        );
        return Ok(());
    }
    println!(
        "WFS3 3D-аудит {}: worlds={} · routes={} · wall_clips={}",
        meta.id, audit.worlds_loaded, audit.routes_audited, audit.total_wall_clips
    );
    println!("  route_clearance: {}", fmt_clearance(&audit.route_clearance));
    println!(
        "  trail_clearance: {} · path_dev avg={} max={}",
        fmt_clearance(&audit.trail_clearance),
        fmt_opt_m(audit.avg_path_deviation_m),
        fmt_opt_m(audit.max_path_deviation_m),
    );
    let mut shown_clips = 0usize;
    for ra in &audit.route_audits {
        for c in &ra.wall_clips {
            if shown_clips < 10 {
                println!(
                    "  [CLIP r=v{} w=v{} seg={}] ({:.1},{:.1},{:.1}) -> ({:.1},{:.1},{:.1}) hit@{:.2} ({:.1},{:.1},{:.1})",
                    ra.route_version,
                    ra.world_version,
                    c.seg_idx,
                    c.from[0],
                    c.from[1],
                    c.from[2],
                    c.to[0],
                    c.to[1],
                    c.to[2],
                    c.hit_t,
                    c.hit_pos[0],
                    c.hit_pos[1],
                    c.hit_pos[2],
                );
            }
            shown_clips += 1;
        }
    }
    if shown_clips > 10 {
        println!("  ... и ещё {} wall_clips (используй --json)", shown_clips - 10);
    }
    if !audit.hotspot_contexts.is_empty() {
        println!("  Hotspots 3D ({}):", audit.hotspot_contexts.len());
        for h in &audit.hotspot_contexts {
            let dyn_s = match (h.nearest_dynamic_m, h.nearest_dynamic_kind.as_deref()) {
                (Some(d), Some(k)) => format!("{d:.2}m({k})"),
                _ => "-".to_owned(),
            };
            println!(
                "    #{} pos=({:.1},{:.1},{:.1}) static={} ceil={} dyn={} barrier={} dev={} clips={}",
                h.hotspot_idx,
                h.pos[0],
                h.pos[1],
                h.pos[2],
                fmt_opt_m(h.nearest_static_m),
                fmt_opt_m(h.ceiling_clearance_m),
                dyn_s,
                h.active_barrier_kind.as_deref().unwrap_or("-"),
                fmt_opt_m(h.route_deviation_m),
                h.wall_clips_in_window,
            );
        }
    }
    Ok(())
}

pub fn handle_replay_raycast(
    store: &replay::ReplayStore,
    args: &[String],
    json_mode: bool,
) -> Result<(), String> {
    let usage = "usage: wf-debug replay raycast <ID|last> x0 y0 z0 x1 y1 z1 [--layer collision|view] [--world N]";
    let mut layer = "collision".to_owned();
    let mut world_version = 0u32;
    let mut positional: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--layer" if i + 1 < args.len() => {
                layer = args[i + 1].clone();
                i += 2;
            }
            "--world" if i + 1 < args.len() => {
                world_version = args[i + 1]
                    .parse::<u32>()
                    .map_err(|_| format!("некорректный --world '{}'", args[i + 1]))?;
                i += 2;
            }
            _ => {
                positional.push(&args[i]);
                i += 1;
            }
        }
    }
    if positional.len() < 7 {
        return Err(usage.into());
    }
    let target = store.resolve_target(Some(positional[0]))?;
    let parse_f = |idx: usize| -> Result<f32, String> {
        positional[idx]
            .parse::<f32>()
            .map_err(|_| format!("ожидалось число в позиции {idx}: '{}'", positional[idx]))
    };
    let from = [parse_f(1)?, parse_f(2)?, parse_f(3)?];
    let to = [parse_f(4)?, parse_f(5)?, parse_f(6)?];

    let res = raycast_replay(&target, world_version, from, to, &layer)?;
    if json_mode {
        println!("{}", serde_json::to_string_pretty(&res).unwrap());
        return Ok(());
    }
    if let (true, Some(t), Some(hp)) = (res.hit, res.t, res.hit_pos) {
        println!(
            "raycast [{} w=v{}] ({:.2},{:.2},{:.2}) -> ({:.2},{:.2},{:.2}): HIT t={:.4} dist={:.2}m pos=({:.2},{:.2},{:.2})",
            res.layer,
            res.world_version,
            res.from[0],
            res.from[1],
            res.from[2],
            res.to[0],
            res.to[1],
            res.to[2],
            t,
            res.dist_m,
            hp[0],
            hp[1],
            hp[2],
        );
    } else {
        println!(
            "raycast [{} w=v{}] ({:.2},{:.2},{:.2}) -> ({:.2},{:.2},{:.2}): MISS dist={:.2}m",
            res.layer,
            res.world_version,
            res.from[0],
            res.from[1],
            res.from[2],
            res.to[0],
            res.to[1],
            res.to[2],
            res.dist_m,
        );
    }
    Ok(())
}

pub fn handle_replay_plan(
    store: &replay::ReplayStore,
    args: &[String],
    json_mode: bool,
) -> Result<(), String> {
    let usage = "usage: wf-debug replay plan <ID|last> x0 y0 z0 x1 y1 z1 [--world N] [--max-up M] [--expansions N]";
    let mut world_version = 0u32;
    let mut max_up_m: Option<f32> = None;
    let mut max_expansions: Option<usize> = None;
    let mut positional: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--world" if i + 1 < args.len() => {
                world_version = args[i + 1]
                    .parse::<u32>()
                    .map_err(|_| format!("некорректный --world '{}'", args[i + 1]))?;
                i += 2;
            }
            "--max-up" if i + 1 < args.len() => {
                max_up_m = Some(
                    args[i + 1]
                        .parse::<f32>()
                        .map_err(|_| format!("некорректный --max-up '{}'", args[i + 1]))?,
                );
                i += 2;
            }
            "--expansions" if i + 1 < args.len() => {
                max_expansions = Some(
                    args[i + 1]
                        .parse::<usize>()
                        .map_err(|_| format!("некорректный --expansions '{}'", args[i + 1]))?,
                );
                i += 2;
            }
            _ => {
                positional.push(&args[i]);
                i += 1;
            }
        }
    }
    if positional.len() < 7 {
        return Err(usage.into());
    }
    let target = store.resolve_target(Some(positional[0]))?;
    let parse_f = |idx: usize| -> Result<f32, String> {
        positional[idx]
            .parse::<f32>()
            .map_err(|_| format!("ожидалось число в позиции {idx}: '{}'", positional[idx]))
    };
    let from = [parse_f(1)?, parse_f(2)?, parse_f(3)?];
    let to = [parse_f(4)?, parse_f(5)?, parse_f(6)?];
    let res = plan_replay(&target, world_version, from, to, max_up_m, max_expansions)?;
    if json_mode {
        println!("{}", serde_json::to_string_pretty(&res).unwrap());
        return Ok(());
    }
    println!(
        "plan [w=v{}] ({:.1},{:.1},{:.1}) -> ({:.1},{:.1},{:.1}): found={} reached={} partial={} pts={} exp={} time={:.2}ms",
        res.world_version,
        res.from[0], res.from[1], res.from[2],
        res.to[0], res.to[1], res.to[2],
        res.found, res.reached_goal, res.partial,
        res.pts.len(), res.expanded_nodes, res.compute_us as f64 / 1000.0
    );
    if let Some(last) = res.pts.last() {
        let dx = last[0] - res.to[0];
        let dy = last[1] - res.to[1];
        let dz = last[2] - res.to[2];
        let rem = (dx * dx + dy * dy + dz * dz).sqrt();
        println!("  end=({:.1},{:.1},{:.1}) rem_to_goal={:.1}m", last[0], last[1], last[2], rem);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::replay;
    use crate::replay_cmd::handle_replay_cmd_with_store;
    use wf_replay::geometry::{DynamicObstacle, DynamicObstacleKind, Geometry};
    use wf_replay::scene::SceneDump;

    fn vec_s(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    fn box_tris(lo: [f32; 3], hi: [f32; 3]) -> Vec<[[f32; 3]; 3]> {
        let [x0, y0, z0] = lo;
        let [x1, y1, z1] = hi;
        vec![
            [[x0, y0, z0], [x0, y1, z0], [x1, y1, z0]],
            [[x0, y0, z0], [x1, y1, z0], [x1, y0, z0]],
            [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1]],
            [[x0, y0, z1], [x1, y1, z1], [x0, y1, z1]],
            [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1]],
            [[x0, y0, z0], [x1, y0, z1], [x0, y0, z1]],
            [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1]],
            [[x0, y1, z0], [x1, y1, z1], [x1, y1, z0]],
            [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1]],
            [[x0, y0, z0], [x0, y1, z1], [x0, y1, z0]],
            [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1]],
            [[x1, y0, z0], [x1, y1, z1], [x1, y0, z1]],
        ]
    }

    #[test]
    fn replay_audit_and_raycast_cli_work_in_text_and_json_modes() {
        let root = std::env::temp_dir().join(format!(
            "wf-dev-geo-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let _ = std::fs::remove_dir_all(&root);

        let mut writer =
            replay::ReplayWriter::create(&root, "run_geo_cli", "hepit", "Volt").unwrap();
        let coll = Geometry::from_tris(box_tris([4.0, 0.0, -2.0], [4.4, 3.0, 2.0]));
        let mut coll_val = serde_json::to_value(coll.export_snap()).unwrap();
        for s in coll_val["shapes"].as_array_mut().unwrap() {
            s["info"]["flags"] = serde_json::json!(3);
        }
        let coll_snap = serde_json::from_value(coll_val).unwrap();
        let view = Geometry::from_tris(box_tris([2.0, 0.0, -2.0], [2.2, 3.0, 2.0]));
        let scene = SceneDump {
            name: "cli_test_world".into(),
            sector_id: Some("sec_0_0".into()),
            incident_kind: None,
            ts_ms: 1000,
            player: [0.0, 0.0, 0.0],
            matrix: [0.0; 16],
            phase: "capture".into(),
            collision: Some(coll_snap),
            view: Some(view.export_snap()),
            visual: None,
            route_pts: vec![],
            route_jumps: vec![],
            stop: None,
            trace_samples: vec![],
            dynamic_obstacles: vec![DynamicObstacle {
                lo: [3.0, 0.0, -0.5],
                hi: [3.4, 1.8, 0.5],
                kind: DynamicObstacleKind::PopUpBarrier,
                pose: None,
                shape: None,
            }],
            interactive_barriers: vec![],
        };
        writer.write_world(&scene).unwrap();
        writer
            .push_route(replay::RouteSnapshot {
                generation: 1,
                mode: "hud_local_3d".into(),
                pts: vec![[0.0, 0.0, 0.0], [8.0, 0.0, 0.0]],
                jumps: vec![false, false],
                stop: Some([8.0, 0.0, 0.0]),
                ..Default::default()
            })
            .unwrap();
        for i in 0..35u32 {
            writer
                .push_frame(replay::DecisionFrame {
                    t_ms: i * 100,
                    world_version: 0,
                    route_version: 0,
                    player: [3.6, 0.0, 0.0],
                    speed: 0.3,
                    grounded: true,
                    action: "Sprint".into(),
                    phase: "capture".into(),
                    sector_id: "sec_0_0".into(),
                    close_block: true,
                    ..Default::default()
                })
                .unwrap();
        }
        writer.finish("mission_complete").unwrap();

        let store = replay::ReplayStore::new(&root);
        for cmd in [
            &["audit", "last"][..],
            &["audit", "run_geo_cli"],
            &["raycast", "last", "0", "1", "0", "8", "1", "0"],
            &["raycast", "last", "0", "1", "0", "8", "1", "0", "--layer", "view", "--world", "0"],
            &["raycast", "last", "-1", "1", "5", "8", "1", "5"],
        ] {
            handle_replay_cmd_with_store(&store, &vec_s(cmd), false)
                .unwrap_or_else(|e| panic!("replay {cmd:?} text failed: {e}"));
            handle_replay_cmd_with_store(&store, &vec_s(cmd), true)
                .unwrap_or_else(|e| panic!("replay {cmd:?} json failed: {e}"));
        }

        // Error cases: missing coordinates, invalid layer, missing world version.
        assert!(handle_replay_cmd_with_store(&store, &vec_s(&["raycast", "last", "0", "1"]), false).is_err());
        assert!(handle_replay_cmd_with_store(
            &store,
            &vec_s(&["raycast", "last", "0", "1", "0", "8", "1", "0", "--layer", "invalid"]),
            false
        )
        .is_err());
        assert!(handle_replay_cmd_with_store(
            &store,
            &vec_s(&["raycast", "last", "0", "1", "0", "8", "1", "0", "--world", "9"]),
            false
        )
        .is_err());

        // Missing WFS3 fallback via CLI succeeds gracefully.
        let mut w2 = replay::ReplayWriter::create(&root, "run_no_wfs3", "hepit", "Volt").unwrap();
        w2.push_frame(replay::DecisionFrame {
            t_ms: 0,
            player: [0.0, 0.0, 0.0],
            speed: 10.0,
            ..Default::default()
        })
        .unwrap();
        w2.finish("mission_complete").unwrap();
        handle_replay_cmd_with_store(&store, &vec_s(&["audit", "run_no_wfs3"]), false).unwrap();
        handle_replay_cmd_with_store(&store, &vec_s(&["audit", "run_no_wfs3"]), true).unwrap();

        let _ = std::fs::remove_dir_all(&root);
    }
}

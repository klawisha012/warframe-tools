//! Unified debug CLI and 3D `Run Replay` viewer (`wf-dev`) for live `wf-bot` control,
//! benchmarking, offline `WFR1`/`WFS3` analysis, and interactive 3D replay inspection.

mod compare;
mod live;
mod navmesh_overlay;
mod replay_3d;
mod replay_cmd;
mod replay_geo;
mod replay_inspector;
mod viewer;

pub use wf_proto as dev_proto;
pub use wf_replay::{replay, scene};
pub mod geometry {
    pub use wf_spatial::physx::*;
}

const DEFAULT_TAS_PORT: u16 = 17845;

use dev_proto::*;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

pub(crate) fn usage_text() -> String {
    format!(
        "wf-dev — CLI и 3D-просмотрщик для анализа и тюнинга wf-bot (127.0.0.1:{DEFAULT_TAS_PORT})\n\
         \n\
         Глобальные флаги: [--port N] [--json]\n\
         \n\
         Команды:\n\
           ping                                          Проверка связи с сервером\n\
           state                                         Полное состояние (позиция, скорость, сценарий, walk, лучи, маршрут)\n\
           route [--audit]                               Детали маршрута (`--audit`: пробои стен, зазоры)\n\
           world                                         Живые Dynamic Obstacles, Interactive Barriers, Respawn Pits, Ballistic/Camera\n\
           objects [--filter S] [--category C] [--limit N]  Живые объекты/маркеры с координатами и достижимостью\n\
           raycast x0 y0 z0 x1 y1 z1 [--layer collision|view]  Произвольный луч PhysX\n\
           screenshot [--crop full|minimap|center|hud] [--max-w 960] [--quality 75]\n\
           trace start [--keep] | stop | report | summary | events [--kind K] [--limit N] | samples [--event ID] [--window S] [--limit N]\n\
           tune get | set [key=val...] [--rotations N] [--hack-mode auto|cipher|manual] [--bounty-tier 1..5] | reset | list | save <NAME> | load <NAME>\n\
           ctrl [--walk on|off] [--aim on|off] [--autofire on|off] [--primary on|off] [--secondary on|off] [--melee on|off]\n\
                [--scenario auto|capture|exterminate|off] [--profile NAME] [--rotations N] [--hack-mode auto|cipher|manual] [--bounty-tier 1..5]\n\
           input key <K> [--hold MS] | click <nx> <ny> [--right] [--double] | move <nx> <ny> | moverel <dx> <dy> [--count N] [--interval MS] | type <TEXT>\n\
           mission list | save <NAME> <STEP...> | set [--rotations N] [--hack-mode auto|cipher|manual] [--bounty-tier 1..5]\n\
                   launch <NAME> [--wait SEC] [--rotations N] [--hack-mode auto|cipher|manual] [--bounty-tier 1..5] | abort [--timeout SEC] | restart <NAME> [--wait SEC] [--rotations N] [--hack-mode ...] [--bounty-tier ...] | wait [--timeout SEC]\n\
           run --duration SEC [--parkour on|off] [--sprint on|off] [--aim on|off] [--autofire on|off] [--scenario S] [--profile NAME] [--rotations N] [--hack-mode auto|cipher|manual] [--bounty-tier 1..5] [--auto-dump on|off]\n\
           bench <MISSION> [--runs N] [--duration SEC] [--parkour on|off] [--sprint on|off] [--aim on|off] [--autofire on|off] [--profile NAME] [--rotations N] [--hack-mode auto|cipher|manual] [--bounty-tier 1..5]\n\
           compare [MISSION] [--best]                    Сравнение последнего прогона в runs.jsonl с предыдущим или лучшим (--best)\n\
           replay list | report <ID|last> | hotspots <ID|last> | events <ID|last> | audit <ID|last> | raycast <ID|last> x0 y0 z0 x1 y1 z1 | slice <ID|last> (--t A..B | --hotspot N) [--probes] [--candidates]\n\
           replay diff <A> <B> | batch [--last N] [--mission M] [--anomaly] [--since-rev REV] | pin <ID> | unpin <ID> | open [ID]\n\
           view [ID|PATH]                                Открыть встроенный 3D-просмотрщик реплея (синоним `replay open`)\n\
           reload [--build] [--regress] [--timeout SEC]  Пересборка, регрессия, перезапуск wf-bot и ожидание attach\n\
           cancel                                        Экстренная остановка активного run и walk"
    )
}

fn usage() {
    eprintln!("{}", usage_text());
}

pub(crate) fn http_call(port: u16, method: &str, path: &str, body: Option<&str>, timeout_s: u64) -> Result<(u16, String), String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .map_err(|e| format!("не удалось подключиться к wf-bot на 127.0.0.1:{port} ({e}); убедись, что wf-bot запущен"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(timeout_s)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let payload = body.unwrap_or("");
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    stream.write_all(req.as_bytes()).map_err(|e| format!("write: {e}"))?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).map_err(|e| format!("read: {e}"))?;
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or("некорректный HTTP-ответ")?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let status = head.lines().next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse::<u16>().ok())
        .unwrap_or(500);
    let resp_body = String::from_utf8_lossy(&raw[split + 4..]).into_owned();
    Ok((status, resp_body))
}

pub(crate) fn parse_bool(s: &str) -> Result<bool, String> {
    match s.to_ascii_lowercase().as_str() {
        "1" | "true" | "on" | "yes" => Ok(true),
        "0" | "false" | "off" | "no" => Ok(false),
        _ => Err(format!("ожидалось on/off или true/false, получено '{s}'")),
    }
}

pub(crate) fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub(crate) fn format_hud_waypoint(wp: &HudWaypointTelemetry) -> String {
    let kind = match wp.kind {
        HudWaypointKind::Objective => "objective",
        HudWaypointKind::Extraction => "extraction",
        HudWaypointKind::Doorway => "doorway",
        HudWaypointKind::Unknown => "unknown",
    };
    format!(
        "hud_wp: [{kind}] pos=({:.1},{:.1},{:.1}) age={}ms valid={} src={}",
        wp.pos[0], wp.pos[1], wp.pos[2], wp.age_ms, wp.valid, wp.source
    )
}

pub(crate) fn check(resp: Result<(u16, String), String>) -> Result<String, String> {
    let (code, body) = resp?;
    if (200..300).contains(&code) {
        Ok(body)
    } else {
        Err(format!("HTTP {code}: {body}"))
    }
}

fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.is_empty() || raw.iter().any(|a| a == "-h" || a == "--help") {
        usage();
        return;
    }
    let mut explicit_port: Option<u16> = std::env::var("WF_DEV_PORT")
        .or_else(|_| std::env::var("WF_DEBUG_PORT"))
        .ok()
        .and_then(|s| s.parse().ok());
    let mut json_mode = false;
    let mut args = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        match raw[i].as_str() {
            "--port" if i + 1 < raw.len() => {
                if let Ok(p) = raw[i + 1].parse::<u16>() {
                    explicit_port = Some(p);
                }
                i += 2;
            }
            "--target" if i + 1 < raw.len() => {
                let t = raw[i + 1].to_ascii_lowercase();
                if t != "tas" {
                    eprintln!("Ошибка: поддерживается только --target tas (legacy overlay удалён в ADR-0016)");
                    std::process::exit(1);
                }
                i += 2;
            }
            "--json" => { json_mode = true; i += 1; }
            _ => { args.push(raw[i].clone()); i += 1; }
        }
    }
    if args.is_empty() { usage(); return; }

    let port = explicit_port.unwrap_or(DEFAULT_TAS_PORT);

    let res = run_cmd(port, json_mode, &args);
    if let Err(e) = res {
        eprintln!("Ошибка: {e}");
        std::process::exit(1);
    }
}

pub(crate) fn run_cmd(port: u16, json_mode: bool, args: &[String]) -> Result<(), String> {
    match args[0].as_str() {
        "replay" => replay_cmd::handle_replay_cmd(&args[1..], json_mode),
        "view" => viewer::run_viewer(args.get(1).cloned()),
        "compare" => compare::handle_compare_cmd(&args[1..], json_mode),
        _ => live::handle_live_cmd(port, json_mode, args),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::{append_run_log, build_compare_report, handle_compare_with_path};
    use crate::live::{
        build_tune_set_patch, format_objects, format_report, format_state, format_trace_samples,
        format_world,
    };
    use crate::replay_cmd::handle_replay_cmd_with_store;
    use std::net::TcpListener;

    fn vec_s(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn usage_documents_rotations_hack_mode_and_bounty_tier() {
        let help = usage_text();
        assert!(help.contains("--rotations"));
        assert!(help.contains("--hack-mode auto|cipher|manual"));
        assert!(help.contains("--bounty-tier 1..5"));
    }

    #[test]
    fn director_cli_flags_build_tune_set_patch_and_validate_bounds() {
        let patch = build_tune_set_patch(&vec_s(&[
            "cloud_duration_s=4.5",
            "--rotations",
            "3",
            "--hack-mode",
            "cipher",
            "--bounty-tier",
            "4",
        ]))
        .unwrap();
        assert_eq!(patch.get("cloud_duration_s"), Some(&serde_json::json!(4.5)));
        assert_eq!(patch.get("target_rotations"), Some(&serde_json::json!(3)));
        assert_eq!(patch.get("hack_mode"), Some(&serde_json::json!("cipher")));
        assert_eq!(patch.get("bounty_tier"), Some(&serde_json::json!(4)));

        let kv_patch = build_tune_set_patch(&vec_s(&[
            "target_rotations=5",
            "hack_mode=manual",
            "bounty_tier=2",
        ]))
        .unwrap();
        assert_eq!(kv_patch.get("target_rotations"), Some(&serde_json::json!(5)));
        assert_eq!(kv_patch.get("hack_mode"), Some(&serde_json::json!("manual")));
        assert_eq!(kv_patch.get("bounty_tier"), Some(&serde_json::json!(2)));

        assert!(build_tune_set_patch(&vec_s(&["--rotations", "0"])).is_err());
        assert!(build_tune_set_patch(&vec_s(&["--hack-mode", "invalid"])).is_err());
        assert!(build_tune_set_patch(&vec_s(&["--bounty-tier", "0"])).is_err());
        assert!(build_tune_set_patch(&vec_s(&["--bounty-tier", "6"])).is_err());
    }

    #[test]
    fn tune_set_patch_parses_and_validates_locomotion_policy_keys() {
        let patch = build_tune_set_patch(&vec_s(&[
            "allow_operator=off",
            "allow_archwing=true",
            "allow_kdrive=false",
            "frame_source=titania",
            "allow_titania=on",
            "allow_wukong=false",
            "allow_nova=true",
            "allow_volt=true",
            "allow_gauss=off",
            "allow_zephyr=false",
        ]))
        .unwrap();
        assert_eq!(patch.get("allow_operator"), Some(&serde_json::json!(false)));
        assert_eq!(patch.get("allow_archwing"), Some(&serde_json::json!(true)));
        assert_eq!(patch.get("allow_kdrive"), Some(&serde_json::json!(false)));
        assert_eq!(patch.get("frame_source"), Some(&serde_json::json!("titania")));
        assert_eq!(patch.get("allow_titania"), Some(&serde_json::json!(true)));
        assert_eq!(patch.get("allow_wukong"), Some(&serde_json::json!(false)));
        assert_eq!(patch.get("allow_nova"), Some(&serde_json::json!(true)));
        assert_eq!(patch.get("allow_volt"), Some(&serde_json::json!(true)));
        assert_eq!(patch.get("allow_gauss"), Some(&serde_json::json!(false)));
        assert_eq!(patch.get("allow_zephyr"), Some(&serde_json::json!(false)));

        assert!(build_tune_set_patch(&vec_s(&["frame_source=excalibur"])).is_err());
        assert!(build_tune_set_patch(&vec_s(&["allow_operator=maybe"])).is_err());
    }

    #[test]
    fn tune_and_mission_commands_forward_director_keys_over_http_tune_endpoint() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let mut captured = Vec::new();
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap();
                let raw = String::from_utf8_lossy(&buf[..n]).into_owned();
                let split = raw.find("\r\n\r\n").unwrap();
                let req_line = raw.lines().next().unwrap().to_owned();
                let body: serde_json::Value =
                    serde_json::from_str(&raw[split + 4..]).unwrap();
                captured.push((req_line, body));
                let ok = "{\"ok\":true}";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{ok}",
                    ok.len()
                );
                stream.write_all(resp.as_bytes()).unwrap();
            }
            captured
        });

        run_cmd(
            port,
            true,
            &vec_s(&["tune", "--rotations", "3", "--hack-mode", "auto", "--bounty-tier", "5"]),
        )
        .unwrap();
        run_cmd(
            port,
            true,
            &vec_s(&["mission", "set", "--rotations=2", "--hack-mode=manual", "--bounty-tier=3"]),
        )
        .unwrap();

        let captured = server.join().unwrap();
        assert_eq!(captured[0].0, "POST /tune HTTP/1.1");
        assert_eq!(
            captured[0].1,
            serde_json::json!({
                "target_rotations": 3,
                "hack_mode": "auto",
                "bounty_tier": 5
            })
        );
        assert_eq!(captured[1].0, "POST /tune HTTP/1.1");
        assert_eq!(
            captured[1].1,
            serde_json::json!({
                "target_rotations": 2,
                "hack_mode": "manual",
                "bounty_tier": 3
            })
        );
    }

    #[test]
    fn formats_hud_waypoint_telemetry_line() {
        let wp = HudWaypointTelemetry {
            pos: [108.65, 1.95, 27.24],
            kind: HudWaypointKind::Objective,
            age_ms: 42,
            valid: true,
            source: "CaptureTargetObjectiveMarker".into(),
        };
        let line = format_hud_waypoint(&wp);
        assert!(line.contains("[objective]"), "{line}");
        assert!(line.contains("108.6,2.0,27.2") || line.contains("108.7,2.0,27.2"), "{line}");
        assert!(line.contains("age=42ms"), "{line}");
        assert!(line.contains("valid=true"), "{line}");
        assert!(line.contains("src=CaptureTargetObjectiveMarker"), "{line}");
    }

    #[test]
    fn usage_omits_removed_2d_and_tile_commands_and_documents_3d_cli() {
        let help = usage_text();
        for removed in [
            "tiles list",
            "map [--radius",
            "[--map]",
            "Clearance Field",
            "--clear-avoid",
            "--clear-visited",
            "--radar",
            "strip [--event",
            "по навмешу",
        ] {
            assert!(!help.contains(removed), "help must not mention '{removed}'");
        }
        for kept in [
            "route [--audit]",
            "world",
            "bench",
            "trace",
            "compare [MISSION] [--best]",
            "replay list",
            "report <ID|last>",
            "hotspots <ID|last>",
            "events <ID|last>",
            "audit <ID|last>",
            "raycast <ID|last>",
            "slice <ID|last>",
            "--probes",
            "--candidates",
            "batch",
        ] {
            assert!(help.contains(kept), "help must document '{kept}'");
        }
    }

    #[test]
    fn cli_rejects_removed_tiles_map_and_legacy_flags() {
        for cmd in [
            &["tiles"][..],
            &["tiles", "list"],
            &["tiles", "stats"],
            &["tiles", "inspect", "abc"],
            &["tiles", "mark-avoid"],
            &["tiles", "clear-avoid"],
            &["map"],
            &["map", "--radius", "35"],
            &["replay", "map"],
            &["replay", "map", "last", "--hotspot", "1"],
            &["replay", "slice", "last", "--map"],
            &["trace", "strip"],
            &["trace", "strip", "--event", "1"],
            &["ctrl", "--clear-avoid"],
            &["ctrl", "--parkour", "on"],
            &["ctrl", "--sprint", "on"],
            &["ctrl", "--radar", "on"],
            &["ctrl", "--clear-visited"],
        ] {
            assert!(
                run_cmd(0, false, &vec_s(cmd)).is_err(),
                "expected removed CLI invocation {cmd:?} to fail"
            );
        }
    }

    #[test]
    fn pure_3d_http_commands_route_audit_world_trace_and_bench_work() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for _ in 0..5 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap();
                let raw = String::from_utf8_lossy(&buf[..n]).into_owned();
                let req_line = raw.lines().next().unwrap_or("").to_owned();
                let (status, body) = if req_line.starts_with("GET /route?audit=1 ") {
                    (
                        "200 OK",
                        serde_json::json!({
                            "summary": { "mode": "hud_local_3d", "generation": 3, "stops": 1, "first_m": 12.5, "total_m": 12.5 },
                            "stops": [[10.0, 0.0, 0.0]],
                            "first_leg_pts": [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
                            "first_leg_jumps": [false, false],
                            "audit": { "checked_segments": 1, "wall_clips": [], "min_clearance_m": 1.2, "avg_clearance_m": 1.8 }
                        })
                        .to_string(),
                    )
                } else if req_line.starts_with("GET /world ") {
                    (
                        "200 OK",
                        serde_json::json!({
                            "player": [1.0, 2.0, 3.0],
                            "route_mode": "hud_local_3d",
                            "route_gen": 3,
                            "respawn_pits": 1,
                            "dynamic_obstacles": [{ "kind": "DoorLeaf", "lo": [0.0, 0.0, 0.0], "hi": [1.0, 2.0, 1.0], "dist_m": 4.2 }],
                            "interactive_barriers": [],
                            "ballistic": { "bj_vh": 18.0, "bj_vv": 10.5, "gravity": 19.6 },
                            "camera": { "vel_yaw": 0.1, "vel_pitch": -0.05, "critical_active": false, "handoff_active": false }
                        })
                        .to_string(),
                    )
                } else if req_line.starts_with("GET /trace/summary ") {
                    (
                        "200 OK",
                        serde_json::json!({ "samples": 20, "duration_s": 2.0, "avg_speed": 14.5 }).to_string(),
                    )
                } else if req_line.starts_with("GET /trace/report ") {
                    (
                        "200 OK",
                        serde_json::json!({ "samples": 20, "duration_s": 2.0, "distance_m": 29.0, "avg_speed": 14.5 }).to_string(),
                    )
                } else if req_line.starts_with("POST /tune ") {
                    ("400 Bad Request", "mock_bench_stop".to_owned())
                } else {
                    ("404 Not Found", "unexpected".to_owned())
                };
                seen.push(req_line);
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(resp.as_bytes()).unwrap();
            }
            seen
        });

        run_cmd(port, false, &vec_s(&["route", "--audit"])).unwrap();
        run_cmd(port, false, &vec_s(&["world"])).unwrap();
        run_cmd(port, false, &vec_s(&["trace", "summary"])).unwrap();
        run_cmd(port, false, &vec_s(&["trace", "report"])).unwrap();
        let bench_err = run_cmd(
            port,
            false,
            &vec_s(&["bench", "hepit", "--runs", "1", "--duration", "5", "--rotations", "2"]),
        )
        .unwrap_err();
        assert!(bench_err.contains("mock_bench_stop"), "{bench_err}");

        let seen = server.join().unwrap();
        assert_eq!(
            seen,
            vec![
                "GET /route?audit=1 HTTP/1.1",
                "GET /world HTTP/1.1",
                "GET /trace/summary HTTP/1.1",
                "GET /trace/report HTTP/1.1",
                "POST /tune HTTP/1.1",
            ]
        );
    }

    #[test]
    fn replay_commands_work_in_pure_3d_and_reject_map_subcommands() {
        let root = std::env::temp_dir().join(format!(
            "wf-dev-replay-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let _ = std::fs::remove_dir_all(&root);

        let mut writer = replay::ReplayWriter::create(&root, "run_3d_test", "hepit", "Volt").unwrap();
        writer
            .push_route(replay::RouteSnapshot {
                generation: 1,
                mode: "hud_local_3d".into(),
                rebuild_reason: "initial".into(),
                pts: vec![[0.0, 0.0, 0.0], [12.0, 0.0, 0.0]],
                jumps: vec![false, false],
                stop: Some([12.0, 0.0, 0.0]),
                ..Default::default()
            })
            .unwrap();
        for i in 0..6u32 {
            writer
                .push_frame(replay::DecisionFrame {
                    t_ms: i * 100,
                    player: [i as f32 * 2.0, 0.0, 0.0],
                    speed: 12.0,
                    grounded: true,
                    action: "Sprint".into(),
                    phase: "capture".into(),
                    sector_id: "sec_0_0".into(),
                    ..Default::default()
                })
                .unwrap();
        }
        writer.finish("mission_complete").unwrap();

        let store = replay::ReplayStore::new(&root);
        for ok_cmd in [
            &["list"][..],
            &["report", "last"],
            &["hotspots", "last"],
            &["slice", "last", "--t", "0..1"],
            &["batch"],
        ] {
            handle_replay_cmd_with_store(&store, &vec_s(ok_cmd), false)
                .unwrap_or_else(|e| panic!("replay {ok_cmd:?} failed: {e}"));
            handle_replay_cmd_with_store(&store, &vec_s(ok_cmd), true)
                .unwrap_or_else(|e| panic!("replay {ok_cmd:?} --json failed: {e}"));
        }

        for removed_cmd in [
            &["map"][..],
            &["map", "last"],
            &["slice", "last", "--map"],
        ] {
            assert!(
                handle_replay_cmd_with_store(&store, &vec_s(removed_cmd), false).is_err(),
                "expected replay {removed_cmd:?} to be rejected"
            );
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_tile_id_and_tiles_json_deserialize_into_sector_fields() {
        let legacy_frame: replay::DecisionFrame =
            serde_json::from_str(r#"{"tile_id":"sec_2_-1","speed":10.0}"#).unwrap();
        assert_eq!(legacy_frame.sector_id, "sec_2_-1");

        let legacy_report: TraceReport =
            serde_json::from_str(r#"{"tiles":[{"tile_id":"sec_1_3","duration_s":2.0}]}"#).unwrap();
        assert_eq!(legacy_report.sectors.len(), 1);
        assert_eq!(legacy_report.sectors[0].sector_id, "sec_1_3");

        let legacy_batch: replay::BatchReport =
            serde_json::from_str(r#"{"worst_tiles":[{"tile_id":"sec_0_4","total_lost_s":3.5}]}"#)
                .unwrap();
        assert_eq!(legacy_batch.worst_sectors.len(), 1);
        assert_eq!(legacy_batch.worst_sectors[0].sector_id, "sec_0_4");
    }

    #[test]
    fn trace_start_sends_keep_query_only_when_flag_is_set() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 2048];
                let n = stream.read(&mut buf).unwrap();
                let raw = String::from_utf8_lossy(&buf[..n]).into_owned();
                seen.push(raw.lines().next().unwrap_or("").to_owned());
                let body = r#"{"ok":true}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(resp.as_bytes()).unwrap();
            }
            seen
        });

        run_cmd(port, false, &vec_s(&["trace", "start", "--keep"])).unwrap();
        run_cmd(port, false, &vec_s(&["trace", "start"])).unwrap();

        let seen = server.join().unwrap();
        assert_eq!(
            seen,
            vec![
                "POST /trace/start?keep=1 HTTP/1.1",
                "POST /trace/start HTTP/1.1",
            ]
        );
    }

    #[test]
    fn live_formatters_render_3d_state_world_objects_report_and_samples() {
        let state = StateResponse {
            attached: true,
            error: String::new(),
            pid: 1234,
            focused: true,
            hidden: false,
            rect: [0, 0, 1920, 1080],
            player: [1.0, 2.0, 3.0],
            speed: 16.5,
            vy: 1.2,
            grounded: true,
            cam_forward: Some([0.0, 1.0]),
            cam_right: Some([1.0, 0.0]),
            radar_on: false,
            aim_on: true,
            auto_aim_on: false,
            weakpoint_only: false,
            visible_only: true,
            aim_smoothness: 0.25,
            aim_fov_deg: 100.0,
            combat_range_m: 45.0,
            auto_incarnon: true,
            auto_ads: false,
            autofire_on: true,
            loadout: LoadoutPolicyDto::default(),
            abcurves: Default::default(),
            scenario: ScenarioInfo {
                mode: "auto".into(),
                active: Some("capture".into()),
                switched_from: None,
                phase: "chase".into(),
            },
            walk: WalkInfo {
                on: true,
                sprint: true,
                parkour: true,
                action: "BulletJump".into(),
                status: "ok".into(),
                backtracking: false,
                deadend_attempts: 0,
                stuck_ms: 0,
                bj_clear: 12.0,
                roll_clear: 6.0,
                ceil_ok: true,
                ceil_above: false,
                wall_ahead_air: false,
                close_block: false,
                aligned: true,
                aiming: false,
                stop_dist: 14.3,
                stop_dy: -2.4,
                keys: [true, false, false, false, false],
                bj_reject: String::new(),
                aim_reject: String::new(),
                sector_id: "sec_1_2".into(),
                goal_angle_deg: 5.0,
                leg_idx: 2,
                arc_ok: true,
                cam_vel: 3.2,
                cam_accel: 24.0,
            },
            route: RouteSummary::default(),
            counters: WalkCounters::default(),
            counts: WorldCounts::default(),
            trace_recording: true,
            trace_events: 4,
            hud_waypoint: None,
            mpc_ms: 1.45,
            eval_branches: 18,
            topology: "IndoorCorridor".into(),
            min_clearance: 0.85,
            flick_state: "settled".into(),
            active_replay_id: Some("run_2026_01".into()),
            locomotion: LocomotionStateDto {
                policy: LocomotionPolicy {
                    allow_operator: false,
                    allow_archwing: true,
                    allow_kdrive: false,
                    frame_source: FrameSourceMode::Manual(FrameKind::Titania),
                    frames: FrameAbilityToggles {
                        zephyr: false,
                        ..FrameAbilityToggles::default_const()
                    },
                },
                detected_frame: FrameKind::Volt,
                effective_frame: FrameKind::Titania,
                active_vehicle: VehicleKind::None,
                active_family: "TitaniaRazorwing".into(),
            },
            active_worker: None,
            input_lease: wf_proto::workers::InputLeaseOwner::None,
            guard_verdict: None,
            transition_state: wf_proto::workers::TransitionPhase::Idle,
            abilities: Default::default(),
            completed_waves: 0,
            endless_prompt_open: false,
        };
        let state_txt = format_state(&state);
        for expected in [
            "stop_dist=14.3m",
            "stop_dy=-2.4m",
            "topology=IndoorCorridor",
            "mpc_ms=1.45",
            "eval_branches=18",
            "min_clearance=0.85m",
            "flick_state=settled",
            "active_replay_id=run_2026_01",
            "locomotion: family=TitaniaRazorwing",
            "frame=Titania detected=Volt src=titania",
            "op=false archwing=true kdrive=false",
            "zephyr=false",
        ] {
            assert!(state_txt.contains(expected), "state missing '{expected}':\n{state_txt}");
        }

        let world = WorldSnapshotResponse {
            player: [1.0, 2.0, 3.0],
            route_mode: "hud_local_3d".into(),
            route_gen: 4,
            dynamic_obstacles: vec![],
            interactive_barriers: vec![],
            ballistic: BallisticProfileDto { bj_vh: 18.0, bj_vv: 10.5, gravity: 19.6 },
            camera: CameraArbiterDto {
                vel_yaw: 1.25,
                vel_pitch: -0.45,
                critical_active: false,
                handoff_active: true,
            },
            respawn_pits: 2,
        };
        let world_txt = format_world(&world);
        assert!(world_txt.contains("Interactive Barriers (0):"), "{world_txt}");
        assert!(world_txt.contains("yaw=+1.25, pitch=-0.45"), "{world_txt}");

        let objects = ObjectsResponse {
            total_matched: 1,
            items: vec![ObjectEntry {
                kind: "CaptureTarget".into(),
                label: String::new(),
                distance: 22.5,
                pos: [10.4, 2.1, -33.7],
                dy: 0.5,
                categories: vec!["objective".into()],
            }],
        };
        let obj_txt = format_objects(&objects);
        assert!(obj_txt.contains("pos=(10.4,2.1,-33.7)"), "{obj_txt}");

        let report = TraceReport {
            hotspots: vec![Hotspot {
                pos: [5.0, 1.0, 8.0],
                lost_s: 3.2,
                dominant_reason: "close_block".into(),
                ts_start_ms: 1000,
                ts_end_ms: 4200,
                t_start_s: 12.5,
                t_end_s: 15.7,
                sector_id: "sec_3_-4".into(),
                phase: "extract".into(),
                top_action: "WallSlide".into(),
                top_reject: "low_ceil".into(),
            }],
            ..Default::default()
        };
        let rep_txt = format_report(&report);
        for expected in [
            "t=12.5..15.7s",
            "sector=sec_3_-4",
            "phase=extract",
            "act=WallSlide",
            "rej=low_ceil",
        ] {
            assert!(rep_txt.contains(expected), "report missing '{expected}':\n{rep_txt}");
        }

        let samples = TraceSamplesResponse {
            total_samples: 1,
            center_ts_ms: Some(1500),
            items: vec![TraceSample {
                ts_ms: 1500,
                t_s: 1.5,
                player: [1.0, 2.0, 3.0],
                speed: 9.5,
                grounded: false,
                has_route: true,
                stuck: true,
                backtracking: false,
                close_block: false,
                aiming: false,
                bj_clear: 8.0,
                roll_clear: 4.5,
                stop_dist: 11.2,
                keys: [true, false, false, false, true],
                action: "AirRoll".into(),
                phase: "chase".into(),
                bj_reject: "none".into(),
                aim_reject: String::new(),
                sector_id: "sec_9_-12".into(),
                goal_angle_deg: -12.0,
                leg_idx: 3,
                ceil_ok: true,
                arc_ok: true,
                route_mode: "hud_local_3d".into(),
                route_gen: 7,
                cam_vel: 4.6,
                cam_accel: 52.0,
                dyn_obs_near: 2,
            }],
        };
        let smp_txt = format_trace_samples(&samples);
        for expected in [
            "stop_dist=11.2m",
            "arc_ok=1",
            "cam_vel=4.6",
            "cam_accel=52",
            "dyn_obs_near=2",
            "stuck=1",
            "sector=sec_9_-12",
        ] {
            assert!(smp_txt.contains(expected), "samples missing '{expected}':\n{smp_txt}");
        }
    }

    #[test]
    fn compare_and_compare_best_handle_mixed_legacy_and_3d_runs() {
        let log_path = std::env::temp_dir().join(format!(
            "wf-dev-compare-test-{}-{}.jsonl",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let _ = std::fs::remove_file(&log_path);

        // 1) Legacy 5-field entry (fastest completed run: 42.0s, missing 3D fields)
        let legacy = serde_json::json!({
            "mission": "hepit",
            "stop_reason": "mission_complete",
            "duration_s": 42.0,
            "avg_speed": 15.0,
            "wall_hits": 4,
            "backtracks": 1,
            "route_refreshes": 3
        });
        std::fs::write(&log_path, format!("{legacy}\n")).unwrap();

        // 2) Previous 3D completed run (55.0s)
        let prev_run = RunResponse {
            stop_reason: "mission_complete".into(),
            elapsed_s: 55.0,
            gameplay_s: Some(50.0),
            replay_id: Some("r_prev".into()),
            report: TraceReport {
                duration_s: 55.0,
                avg_speed: 13.0,
                net_speed: 14.2,
                stuck_s: 3.5,
                counters: WalkCounters { wall_hits: 6, backtracks: 2, route_refreshes: 5, ..Default::default() },
                time_loss: TimeLossBreakdown { slow_s: 8.0, ..Default::default() },
                hotspots: vec![Hotspot { dominant_reason: "close_block".into(), lost_s: 3.0, ..Default::default() }],
                ..Default::default()
            },
        };
        let prev_sum = TraceSummaryResponse {
            wall_clips_seen: 4,
            cam_accel_p95: 48.0,
            cam_accel_max: 72.0,
            route_rebuilds: 6,
            hud_waypoint: Some(HudWaypointTelemetry { valid: true, ..Default::default() }),
            ..Default::default()
        };
        append_run_log(&log_path, "hepit", &prev_run, Some(&prev_sum));

        // 3) Current 3D completed run (48.0s)
        let cur_run = RunResponse {
            stop_reason: "mission_complete".into(),
            elapsed_s: 48.0,
            gameplay_s: Some(44.0),
            replay_id: Some("r_cur".into()),
            report: TraceReport {
                duration_s: 48.0,
                avg_speed: 14.5,
                net_speed: 16.0,
                stuck_s: 1.0,
                counters: WalkCounters { wall_hits: 2, backtracks: 0, route_refreshes: 3, ..Default::default() },
                time_loss: TimeLossBreakdown { slow_s: 4.0, ..Default::default() },
                hotspots: vec![Hotspot { dominant_reason: "stuck".into(), lost_s: 1.0, ..Default::default() }],
                ..Default::default()
            },
        };
        let cur_sum = TraceSummaryResponse {
            wall_clips_seen: 1,
            cam_accel_p95: 36.0,
            cam_accel_max: 58.0,
            route_rebuilds: 3,
            hud_waypoint: Some(HudWaypointTelemetry { valid: true, ..Default::default() }),
            ..Default::default()
        };
        append_run_log(&log_path, "hepit", &cur_run, Some(&cur_sum));

        // Default compare: compares current (48.0s) vs previous completed (55.0s)
        let (prev_json, prev_txt) = build_compare_report(&log_path, &vec_s(&["hepit"])).unwrap();
        assert_eq!(prev_json["mode"], "previous");
        assert!((prev_json["delta"]["duration_s"].as_f64().unwrap() - (-7.0)).abs() < 1e-4);
        assert!((prev_json["delta"]["net_speed"].as_f64().unwrap() - 1.8).abs() < 1e-3);
        assert!((prev_json["delta"]["stuck_s"].as_f64().unwrap() - (-2.5)).abs() < 1e-4);
        assert!((prev_json["delta"]["slow_s"].as_f64().unwrap() - (-4.0)).abs() < 1e-4);
        assert_eq!(prev_json["delta"]["wall_clips"], -3);
        assert_eq!(prev_json["delta"]["route_rebuilds"], -3);
        assert!((prev_json["delta"]["cam_accel_p95"].as_f64().unwrap() - (-12.0)).abs() < 1e-4);
        assert!((prev_json["delta"]["cam_accel_max"].as_f64().unwrap() - (-14.0)).abs() < 1e-4);
        assert!(prev_json["delta"]["min_clearance_m"].is_null());
        assert!(prev_txt.contains("previous"), "{prev_txt}");
        assert!(prev_txt.contains("causes=stuck vs close_block"), "{prev_txt}");

        // --best compare: compares current (48.0s) vs fastest completed legacy line (42.0s)
        let (best_json, best_txt) =
            build_compare_report(&log_path, &vec_s(&["hepit", "--best"])).unwrap();
        assert_eq!(best_json["mode"], "best");
        assert!((best_json["baseline"]["duration_s"].as_f64().unwrap() - 42.0).abs() < 1e-4);
        assert!((best_json["delta"]["duration_s"].as_f64().unwrap() - 6.0).abs() < 1e-4);
        // Legacy baseline lacks 3D fields -> null in JSON, '-' in text
        assert!(best_json["baseline"]["net_speed"].is_null());
        assert!(best_json["delta"]["net_speed"].is_null());
        assert!(best_json["baseline"]["wall_clips"].is_null());
        assert!(best_json["delta"]["wall_clips"].is_null());
        assert!(best_json["baseline"]["top_root_causes"].is_null());
        assert!(best_txt.contains("best"), "{best_txt}");
        assert!(best_txt.contains("vs - (Δ=-)"), "{best_txt}");

        // Ensure handle_compare_with_path succeeds in both text and JSON modes
        handle_compare_with_path(&log_path, &vec_s(&["hepit", "--best"]), false).unwrap();
        handle_compare_with_path(&log_path, &vec_s(&["hepit", "--best"]), true).unwrap();

        let _ = std::fs::remove_file(&log_path);
    }
}

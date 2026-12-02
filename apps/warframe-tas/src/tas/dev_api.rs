//! Full `wf-dev bench` & `reload` HTTP API for `warframe-tas.exe`.
//! Listens on `127.0.0.1:<port>` (`WF_TAS_PORT`, default `17845`).
//! Endpoints: `GET /ping`, `GET /state`, `GET /route`, `GET /world`, `GET /objects`,
//! `POST /raycast`, `GET|POST /screenshot`, `GET /ui/ocr`, `POST /mission/launch_vision`,
//! `GET|POST /tune`, `POST /tune/reset`, `POST /input`, `POST /ctrl`, `POST /run`,
//! `POST /cancel` (and `/run/cancel`), `GET /trace/*`, `POST /mission/arm`,
//! `GET /mission/ready`, `POST /reload`.

use crate::runtime::eelog as cinematics;

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use wf_spatial::d3;

use crate::dev_proto::*;
use crate::tas::engine;
use crate::{aim, router, Shared, LIVE, LIVE_PLAYER};

pub const DEFAULT_TAS_PORT: u16 = 17845;
static CANCEL_RUN: AtomicBool = AtomicBool::new(false);

pub fn configured_port() -> u16 {
    if let Some(p) = std::env::args()
        .skip_while(|a| a != "--port")
        .nth(1)
        .and_then(|v| v.parse().ok())
    {
        return p;
    }
    std::env::var("WF_TAS_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(DEFAULT_TAS_PORT)
}

pub fn start(shared: Arc<RwLock<Shared>>) {
    cinematics::start(shared.clone());
    let port = configured_port();
    std::thread::spawn(move || {
        let listener = loop {
            match TcpListener::bind(("127.0.0.1", port)) {
                Ok(l) => break l,
                Err(e) => {
                    eprintln!("[warframe-tas] dev_api bind 127.0.0.1:{port} failed: {e}; retrying...");
                    std::thread::sleep(Duration::from_millis(250));
                }
            }
        };
        for stream in listener.incoming().flatten() {
            let shared = shared.clone();
            std::thread::spawn(move || handle_client(stream, &shared, port));
        }
    });
}

fn handle_client(mut stream: TcpStream, shared: &RwLock<Shared>, port: u16) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 2048];
    let header_end;
    loop {
        match stream.read(&mut tmp) {
            Ok(0) | Err(_) => return,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    header_end = pos + 4;
                    break;
                }
                if buf.len() > 64 * 1024 {
                    return;
                }
            }
        }
    }
    let head = String::from_utf8_lossy(&buf[..header_end]).into_owned();
    let mut lines = head.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let raw_path = parts.next().unwrap_or("/");
    let (path, query_str) = raw_path.split_once('?').unwrap_or((raw_path, ""));
    let content_len: usize = lines
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse().ok())?
        })
        .unwrap_or(0)
        .min(2 * 1024 * 1024);

    while buf.len() < header_end + content_len {
        match stream.read(&mut tmp) {
            Ok(0) | Err(_) => break,
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
        }
    }
    let body = String::from_utf8_lossy(&buf[header_end..buf.len().min(header_end + content_len)]).into_owned();

    let (status, resp_body) = route_request(method, path, query_str, &body, shared, port);
    let reason = if status == 200 { "OK" } else { "ERR" };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
        resp_body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
}

fn parse_query(q: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for pair in q.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if !k.is_empty() {
                map.insert(k.to_owned(), v.to_owned());
            }
        } else if !pair.is_empty() {
            map.insert(pair.to_owned(), "1".to_owned());
        }
    }
    map
}

fn route_request(method: &str, path: &str, query_str: &str, body: &str, shared: &RwLock<Shared>, port: u16) -> (u16, String) {
    let q = parse_query(query_str);
    match (method, path) {
        ("GET", "/ping") => {
            let s = shared.read().unwrap();
            let resp = PingResponse {
                ok: true,
                version: "warframe-tas-0.2".to_owned(),
                port,
                pid: std::process::id(),
                attached: s.snapshot.is_some(),
                error: s.error.clone(),
            };
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("GET", "/state") => {
            let resp = build_state(shared);
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("GET", "/route") => {
            let audit = q.get("audit").is_some_and(|v| v == "1" || v == "true");
            let resp = build_route(shared, audit);
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("GET", "/world") => {
            let resp = build_world(shared);
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("GET", "/objects") => {
            let resp = build_objects(shared, &q);
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("POST", "/raycast") => match serde_json::from_str::<RaycastRequest>(body) {
            Ok(req) => (200, serde_json::to_string(&execute_raycast(&req)).unwrap()),
            Err(e) => (400, format!(r#"{{"error":"invalid raycast json: {e}"}}"#)),
        },
        ("GET" | "POST", "/screenshot") => match execute_screenshot(shared, &q) {
            Ok(r) => (200, serde_json::to_string(&r).unwrap()),
            Err(e) => (500, format!(r#"{{"error":"{e}"}}"#)),
        },
        ("GET", "/ui/ocr") => match execute_ui_ocr(shared) {
            Ok(boxes) => (200, serde_json::to_string(&boxes).unwrap()),
            Err(e) => (500, format!(r#"{{"error":"{e}"}}"#)),
        },
        ("POST", "/mission/launch_vision") => match execute_launch_vision(shared, body) {
            Ok(detail) => (200, serde_json::to_string(&InputResponse { ok: true, detail }).unwrap()),
            Err(e) => (400, serde_json::to_string(&InputResponse { ok: false, detail: e }).unwrap()),
        },
        ("GET", "/tune") => {
            let resp = build_tune_map();
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("POST", "/tune") => match apply_tune_patch(body) {
            Ok(resp) => (200, serde_json::to_string(&resp).unwrap()),
            Err(e) => (400, format!(r#"{{"error":"{e}"}}"#)),
        },
        ("POST", "/tune/reset") => {
            {
                let mut cfg = engine::CONFIG.lock().unwrap();
                cfg.mpc_cfg = engine::default_live_mpc_cfg();
                cfg.abilities = wf_autopilot::abilities::AbilityBuildParams::default_const();
            }
            (200, serde_json::to_string(&build_tune_map()).unwrap())
        }
        ("POST", "/ctrl") => match serde_json::from_str::<CtrlRequest>(body) {
            Ok(req) => {
                apply_ctrl(&req);
                let resp = build_state(shared);
                (200, serde_json::to_string(&resp).unwrap())
            }
            Err(e) => (400, format!(r#"{{"error":"invalid ctrl json: {e}"}}"#)),
        },
        ("POST", "/input") => match serde_json::from_str::<InputRequest>(body) {
            Ok(req) => match execute_input(shared, &req) {
                Ok(r) => (200, serde_json::to_string(&r).unwrap()),
                Err(e) => (400, serde_json::to_string(&InputResponse { ok: false, detail: e }).unwrap()),
            },
            Err(e) => (400, format!(r#"{{"error":"invalid input json: {e}"}}"#)),
        },
        ("POST", "/cancel") | ("POST", "/run/cancel") => {
            CANCEL_RUN.store(true, Ordering::Release);
            engine::set_enabled(false);
            (200, r#"{"ok":true,"detail":"cancelled"}"#.to_owned())
        }
        ("POST", "/trace/start") => {
            if q.get("keep").is_none() {
                engine::clear_trace();
            }
            engine::TRACE_RECORDING.store(true, Ordering::Release);
            (200, r#"{"ok":true,"recording":true}"#.to_owned())
        }
        ("POST", "/trace/stop") => {
            engine::TRACE_RECORDING.store(false, Ordering::Release);
            (200, r#"{"ok":true,"recording":false}"#.to_owned())
        }
        ("GET", "/trace/report") => {
            let counters = engine::TELEMETRY.read().unwrap().counters;
            let resp = build_trace_report(counters);
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("GET", "/trace/summary") => {
            let resp = build_trace_summary();
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("GET", "/trace/events") => {
            let limit = q.get("limit").and_then(|v| v.parse::<usize>().ok()).unwrap_or(50);
            let kind_filter = q.get("kind").map(String::as_str);
            let mut events = build_trace_events();
            if let Some(kf) = kind_filter {
                events.retain(|e| e.kind == kf);
            }
            events.truncate(limit);
            (200, serde_json::to_string(&events).unwrap())
        }
        ("GET", "/trace/samples") => {
            let limit = q.get("limit").and_then(|v| v.parse::<usize>().ok()).unwrap_or(200);
            let samples = engine::TRACE_SAMPLES.lock().unwrap();
            let total_samples = samples.len();
            let start = total_samples.saturating_sub(limit);
            let resp = TraceSamplesResponse {
                total_samples,
                center_ts_ms: samples.last().map(|s| s.ts_ms),
                items: samples[start..].to_vec(),
            };
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("POST", "/run") => match serde_json::from_str::<RunRequest>(body) {
            Ok(req) => {
                let resp = execute_run(shared, &req);
                (200, serde_json::to_string(&resp).unwrap())
            }
            Err(e) => (400, format!(r#"{{"error":"invalid run json: {e}"}}"#)),
        },
        ("POST", "/mission/arm") => {
            let pid = shared.read().unwrap().snapshot.as_ref().map_or(0, |s| s.pid);
            cinematics::arm(pid);
            (200, r#"{"ok":true}"#.to_owned())
        }
        ("GET", "/mission/ready") => (
            200,
            if cinematics::ready() { "true" } else { "false" }.to_owned(),
        ),
        ("POST", "/reload") => {
            let req = serde_json::from_str::<ReloadRequest>(body)
                .unwrap_or(ReloadRequest { build: false });
            match execute_reload(&req, port) {
                Ok(resp) => (200, serde_json::to_string(&resp).unwrap()),
                Err(e) => (500, format!(r#"{{"error":"{e}"}}"#)),
            }
        }
        _ => (404, format!(r#"{{"error":"unknown endpoint {method} {path}"}}"#)),
    }
}

fn apply_ctrl(req: &CtrlRequest) {
    {
        let mut cfg = engine::CONFIG.lock().unwrap();
        if let Some(w) = req.walk {
            cfg.on = w;
        }
        if let Some(a) = req.aim {
            cfg.combat_on = a;
        }
        if let Some(af) = req.autofire {
            cfg.autofire = af;
        }
        if let Some(p) = req.allow_primary {
            cfg.loadout.allow_primary = p;
        }
        if let Some(s) = req.allow_secondary {
            cfg.loadout.allow_secondary = s;
        }
        if let Some(m) = req.allow_melee {
            cfg.loadout.allow_melee = m;
        }
        if let Some(ref prof) = req.profile {
            if let Some(parsed) = engine::parse_profile(prof) {
                cfg.profile = parsed;
            }
        }
    }
    if req.walk == Some(false) {
        engine::release_all();
    }
    if let Some(ref sc) = req.scenario {
        let mut cfg = engine::CONFIG.lock().unwrap();
        cfg.director_enabled = !sc.trim().eq_ignore_ascii_case("off");
    }
}

fn build_state(shared: &RwLock<Shared>) -> StateResponse {
    let s = shared.read().unwrap();
    let snap = s.snapshot.as_ref();
    let cfg = engine::CONFIG.lock().unwrap().clone();
    let tel = engine::TELEMETRY.read().unwrap().clone();

    let player = LIVE_PLAYER
        .read()
        .unwrap()
        .or_else(|| snap.map(|x| x.player))
        .unwrap_or([0.0; 3]);
    let matrix = LIVE
        .read()
        .unwrap()
        .or_else(|| snap.map(|x| x.matrix));
    let (cam_forward, cam_right) = matrix
        .and_then(|m| wf_autopilot::tas_arbiter::camera_basis_from_matrix(&m))
        .map_or((None, None), |b| (Some(b.fwd_xz), Some(b.right_xz)));

    let (pid, focused, hidden, rect, objects, enemies, objectives, exits) = match snap {
        Some(sn) => (
            sn.pid,
            aim::game_focused(sn.pid),
            sn.hidden,
            sn.rect,
            sn.objects.len(),
            sn.objects.iter().filter(|o| o.categories.iter().any(|c| c == "enemies")).count(),
            sn.objects.iter().filter(|o| o.categories.iter().any(|c| c == "objectives")).count(),
            sn.objects.iter().filter(|o| o.categories.iter().any(|c| c == "exit_pad") || o.kind == "ExitMarkerInfo").count(),
        ),
        None => (0, false, true, [0; 4], 0, 0, 0, 0),
    };

    let coll_shapes = router::COLLISION.read().unwrap().as_ref().map_or(0, |g| g.shapes());
    let view_shapes = router::GEOM.read().unwrap().as_ref().map_or(0, |g| g.shapes());

    StateResponse {
        attached: snap.is_some(),
        error: s.error.clone(),
        pid,
        focused,
        hidden,
        rect,
        player,
        speed: tel.cur_speed,
        vy: tel.vy,
        grounded: tel.grounded,
        cam_forward,
        cam_right,
        radar_on: true,
        aim_on: cfg.combat_on,
        autofire_on: cfg.autofire,
        loadout: LoadoutPolicyDto {
            primary: cfg.loadout.allow_primary,
            secondary: cfg.loadout.allow_secondary,
            melee: cfg.loadout.allow_melee,
        },
        scenario: ScenarioInfo {
            mode: if cfg.director_enabled {
                "MissionDirector".to_owned()
            } else {
                "Выкл".to_owned()
            },
            active: (!tel.phase.is_empty()).then(|| tel.phase.clone()),
            switched_from: None,
            phase: tel.phase.clone(),
        },
        walk: WalkInfo {
            on: cfg.on,
            sprint: true,
            parkour: true,
            action: tel.action_name.clone(),
            status: tel.status.clone(),
            backtracking: false,
            deadend_attempts: 0,
            stuck_ms: 0,
            bj_clear: tel.min_clearance,
            roll_clear: tel.min_clearance,
            ceil_ok: true,
            ceil_above: false,
            wall_ahead_air: false,
            close_block: tel.min_clearance < 0.45,
            aligned: true,
            aiming: tel.camera_owner == wf_autopilot::CameraOwner::CombatFreeFrame,
            stop_dist: tel.stop_dist,
            stop_dy: tel.goal.map_or(0.0, |g| g[1] - player[1]),
            keys: tel.keys_wasd_shift,
            bj_reject: tel.last_bj_reject.clone(),
            aim_reject: String::new(),
            sector_id: tel.tile_id.clone(),
            goal_angle_deg: 0.0,
            leg_idx: 0,
            arc_ok: tel.min_clearance > 0.05,
            cam_vel: tel.cam_vel,
            cam_accel: tel.cam_accel,
        },
        route: RouteSummary {
            stops: usize::from(tel.goal.is_some()),
            unreachable: 0,
            total_m: tel.stop_dist,
            first_m: tel.stop_dist,
            jumps: 0,
            objective: tel.goal.is_some(),
            mark_visited: false,
            label: Some(engine::profile_label(cfg.profile).to_owned()),
            mode: format!("{:?}", tel.mode),
            generation: tel.route_gen,
            rebuild_reason: tel.route_rebuild_reason.clone(),
            wall_clips: 0,
        },
        counters: tel.counters,
        counts: WorldCounts {
            objects,
            enemies,
            objectives,
            exits,
            coll_shapes,
            view_shapes,
        },
        trace_recording: engine::TRACE_RECORDING.load(Ordering::Relaxed),
        trace_events: engine::TRACE_SAMPLES.lock().unwrap().len(),
        hud_waypoint: wf_mem::latest_hud_waypoint_telemetry(),
        mpc_ms: 0.0,
        eval_branches: 0,
        topology: String::new(),
        min_clearance: tel.min_clearance,
        flick_state: String::new(),
        active_replay_id: None,
    }
}

fn execute_reload(req: &ReloadRequest, port: u16) -> Result<ReloadResponse, String> {
    use std::os::windows::process::CommandExt;
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let exe_str = exe.to_string_lossy().replace('\'', "''");
    let pid = std::process::id();
    let workdir = exe
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .map(|p| p.to_string_lossy().replace('\'', "''"))
        .unwrap_or_default();
    let build_step = if req.build && !workdir.is_empty() {
        format!("Set-Location '{workdir}'; cargo build --release --bin warframe-tas | Out-Null; ")
    } else {
        String::new()
    };
    let exe_dir = exe
        .parent()
        .map(|p| p.to_string_lossy().replace('\'', "''"))
        .unwrap_or_default();
    let args_clause = if port != DEFAULT_TAS_PORT {
        format!("-ArgumentList @('--port','{port}') ")
    } else {
        String::new()
    };
    let script = format!(
        "Wait-Process -Id {pid} -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 150; \
         {build_step}Start-Process -FilePath '{exe_str}' {args_clause}-WorkingDirectory '{exe_dir}' -WindowStyle Hidden"
    );
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("spawn reload helper: {e}"))?;
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(120));
        engine::request_shutdown();
    });
    Ok(ReloadResponse {
        ok: true,
        detail: if req.build {
            "rebuilding warframe-tas and relaunching headless".into()
        } else {
            "relaunching warframe-tas headless".into()
        },
    })
}

fn execute_run(shared: &RwLock<Shared>, req: &RunRequest) -> RunResponse {
    CANCEL_RUN.store(false, Ordering::Release);
    engine::clear_trace();
    engine::set_run_mission(req.mission.clone());
    engine::TRACE_RECORDING.store(true, Ordering::Release);

    apply_ctrl(&CtrlRequest {
        walk: Some(true),
        aim: req.aim,
        autofire: req.autofire,
        allow_primary: req.allow_primary,
        allow_secondary: req.allow_secondary,
        allow_melee: req.allow_melee,
        scenario: req.scenario.clone(),
        profile: req.profile.clone(),
        ..CtrlRequest::default()
    });

    let start = Instant::now();
    let max_dur = Duration::from_secs_f32(req.duration_s.clamp(1.0, 600.0));
    let start_counters = engine::TELEMETRY.read().unwrap().counters;
    let mut anchor_pos = LIVE_PLAYER.read().unwrap().unwrap_or([0.0; 3]);
    let mut anchor_at = Instant::now();
    let mut lost_snap_since: Option<Instant> = None;

    let mut stop_reason = loop {
        std::thread::sleep(Duration::from_millis(50));
        if CANCEL_RUN.load(Ordering::Acquire) {
            break "cancelled".to_owned();
        }
        if start.elapsed() >= max_dur {
            break "timeout".to_owned();
        }
        if start.elapsed() > Duration::from_secs(5) {
            if let Some(outcome) = cinematics::finish_since(start) {
                break match outcome {
                    cinematics::MissionOutcome::Succeeded(_) => "mission_complete".to_owned(),
                    cinematics::MissionOutcome::Failed => "mission_failed".to_owned(),
                };
            }
        }
        let snap = shared.read().unwrap().snapshot.clone();
        if snap.is_none() {
            if lost_snap_since.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(1200)
                && start.elapsed() > Duration::from_secs(5)
            {
                break "mission_complete".to_owned();
            }
            continue;
        }
        lost_snap_since = None;
        let focused = snap.as_ref().is_some_and(|s| !s.hidden && aim::game_focused(s.pid));
        if !focused && start.elapsed() > Duration::from_millis(1200) {
            break "focus_lost".to_owned();
        }
        if !engine::is_active() {
            break "stopped_manually".to_owned();
        }
        let cur_pos = LIVE_PLAYER.read().unwrap().unwrap_or(anchor_pos);
        if d3(cur_pos, anchor_pos) >= 3.0 {
            anchor_pos = cur_pos;
            anchor_at = Instant::now();
        } else if anchor_at.elapsed() >= Duration::from_secs(60) {
            break "stuck_timeout".to_owned();
        }
    };

    engine::set_enabled(false);
    engine::TRACE_RECORDING.store(false, Ordering::Release);
    // Wait up to 300 ms for planner thread to flush & finalize ReplayWriter before updating meta.json.
    for _ in 0..15 {
        if engine::TELEMETRY.read().unwrap().active_replay_id.is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    let elapsed_s = start.elapsed().as_secs_f64();
    let end_counters = engine::TELEMETRY.read().unwrap().counters;
    let delta_counters = end_counters.delta(start_counters);
    let report = build_trace_report(delta_counters);

    let finish = cinematics::finish_since(start);
    let gameplay_s = match finish {
        Some(cinematics::MissionOutcome::Succeeded(seconds)) => seconds.or(Some(elapsed_s)),
        Some(cinematics::MissionOutcome::Failed) => {
            stop_reason = "mission_failed".to_owned();
            None
        }
        None => {
            if req.require_mission_success && stop_reason == "mission_complete" {
                stop_reason = "snapshot_lost".to_owned();
                None
            } else {
                (stop_reason == "mission_complete").then_some(elapsed_s)
            }
        }
    };

    let replay_id = engine::current_or_last_replay_id();
    if let Some(ref rid) = replay_id {
        // Wait up to 500 ms for AsyncReplayWriter::FinishRun to finalize meta.json before patching it.
        let store = crate::replay::ReplayStore::default_store();
        let meta_path = store.root().join(rid).join("meta.json");
        for _ in 0..25 {
            if let Ok(raw) = std::fs::read_to_string(&meta_path) {
                if raw.contains("\"finalized\": true") {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let phase_refs: Vec<&str> = report.phases.iter().map(|p| p.phase.as_str()).collect();
        let anom = crate::replay::is_anomaly_run(&stop_reason, &phase_refs);
        if let Err(e) = store.update_meta(rid, |m| {
            m.stop_reason = stop_reason.clone();
            if let Some(ref mission) = req.mission {
                m.mission = mission.clone();
            }
            m.gameplay_s = gameplay_s;
            m.git_rev = crate::replay::current_git_rev();
            m.anomaly = anom;
            m.avg_speed = report.avg_speed;
            m.stuck_s = report.stuck_s;
            m.wall_hits = report.counters.wall_hits as u32;
        }) {
            eprintln!("[warframe-tas] update_meta('{rid}') failed: {e}");
        }
    }
    engine::set_run_mission(None);

    RunResponse {
        stop_reason,
        report,
        gameplay_s,
        elapsed_s,
        replay_id,
    }
}

fn pct_f32(vals: &mut [f32], p: f32) -> f32 {
    if vals.is_empty() {
        return 0.0;
    }
    vals.sort_by(|a, b| a.total_cmp(b));
    let idx = ((vals.len() - 1) as f32 * p).round() as usize;
    vals[idx.min(vals.len() - 1)]
}

fn build_trace_report(counters: WalkCounters) -> TraceReport {
    let samples = engine::TRACE_SAMPLES.lock().unwrap().clone();
    if samples.is_empty() {
        return TraceReport { counters, ..TraceReport::default() };
    }
    let duration_s = samples.last().map_or(0.0, |s| s.t_s);
    let mut dist = 0.0f32;
    let mut max_speed = 0.0f32;
    let mut grounded_n = 0usize;
    let mut no_route_n = 0usize;
    let mut stuck_s = 0.0f32;
    let mut aiming_s = 0.0f32;
    let mut close_block_s = 0.0f32;
    let mut no_route_s = 0.0f32;
    let mut slow_s = 0.0f32;
    let mut kneel_s = 0.0f32;
    let mut phase_acc: Vec<PhaseSummary> = Vec::new();
    let mut tile_acc: Vec<(String, f32, f32, usize, usize)> = Vec::new();
    let mut route_rebuilds = 0u64;

    for w in samples.windows(2) {
        let dt = (w[1].t_s - w[0].t_s).clamp(0.0, 0.5);
        let step_d = d3(w[0].player, w[1].player);
        let step_d_clean = if step_d < 20.0 { step_d } else { 0.0 };
        dist += step_d_clean;
        max_speed = max_speed.max(w[1].speed);
        if w[1].grounded {
            grounded_n += 1;
        }
        if !w[1].has_route {
            no_route_n += 1;
            no_route_s += dt;
        }
        if w[1].stuck {
            stuck_s += dt;
        }
        if w[1].aiming {
            aiming_s += dt;
        }
        if w[1].close_block {
            close_block_s += dt;
        }
        if w[1].speed < 4.0 {
            slow_s += dt;
        }
        if w[1].phase == "Захват: захватить [X]" {
            kneel_s += dt;
        }
        if w[1].route_gen != w[0].route_gen {
            route_rebuilds += 1;
        }
        if !w[1].phase.is_empty() {
            if let Some(last) = phase_acc.last_mut().filter(|p| p.phase == w[1].phase) {
                last.duration_s += dt;
                last.distance_m += step_d_clean;
            } else {
                phase_acc.push(PhaseSummary {
                    phase: w[1].phase.clone(),
                    duration_s: dt,
                    distance_m: step_d_clean,
                    ..PhaseSummary::default()
                });
            }
        }
        if !w[1].sector_id.is_empty() {
            if let Some(last) = tile_acc.last_mut().filter(|t| t.0 == w[1].sector_id) {
                last.1 += dt;
                last.2 += step_d_clean;
                last.3 += usize::from(w[1].grounded);
                last.4 += 1;
            } else {
                tile_acc.push((w[1].sector_id.clone(), dt, step_d_clean, usize::from(w[1].grounded), 1));
            }
        }
    }
    for p in &mut phase_acc {
        p.avg_speed = if p.duration_s > 0.05 { p.distance_m / p.duration_s } else { 0.0 };
    }
    let sectors: Vec<SectorSpeed> = tile_acc
        .into_iter()
        .map(|(sector_id, d, m, g, n)| SectorSpeed {
            sector_id,
            duration_s: d,
            distance_m: m,
            avg_speed: if d > 0.05 { m / d } else { 0.0 },
            grounded_pct: 100.0 * g as f32 / n.max(1) as f32,
        })
        .collect();

    // Reuse canonical Stall Hotspot analyzer from `replay.rs` (zero duplicate logic, ADR-0015).
    let synthetic_frames: Vec<crate::replay::DecisionFrame> = samples
        .iter()
        .enumerate()
        .map(|(i, s)| crate::replay::DecisionFrame {
            idx: i as u32,
            t_ms: (s.t_s * 1000.0).round() as u32,
            ts_ms: s.ts_ms,
            player: s.player,
            speed: s.speed,
            grounded: s.grounded,
            action: s.action.clone(),
            phase: s.phase.clone(),
            sector_id: s.sector_id.clone(),
            stuck: s.stuck,
            close_block: s.close_block,
            aiming: s.aiming,
            bj_reject: s.bj_reject.clone(),
            aim_reject: s.aim_reject.clone(),
            cam_vel: s.cam_vel,
            cam_accel: s.cam_accel,
            ..Default::default()
        })
        .collect();
    let analyzed = crate::replay::analyze_frames(&synthetic_frames, &[]);
    let hotspots: Vec<Hotspot> = analyzed
        .hotspots
        .iter()
        .map(|h| Hotspot {
            pos: h.pos,
            lost_s: h.lost_s,
            dominant_reason: h.dominant_reason.clone(),
            ts_start_ms: h.ts_start_ms,
            ts_end_ms: h.ts_end_ms,
            t_start_s: h.t_start_s,
            t_end_s: h.t_end_s,
            sector_id: h.sector_id.clone(),
            phase: h.phase.clone(),
            top_action: h.top_action.clone(),
            top_reject: h.top_reject.clone(),
        })
        .collect();
    let mut counters = counters;
    counters.wall_hits = counters.wall_hits.max(analyzed.wall_hits as u64);
    counters.stuck_events = counters.stuck_events.max(hotspots.len() as u64);
    let stuck_s = analyzed.stuck_s.max(stuck_s);

    let n = samples.len().max(1) as f32;
    let avg_speed = if duration_s > 0.05 { dist / duration_s } else { 0.0 };
    let net_dur = (duration_s - kneel_s).max(0.05);
    let net_speed = dist / net_dur;
    TraceReport {
        recording: engine::TRACE_RECORDING.load(Ordering::Relaxed),
        duration_s,
        samples: samples.len(),
        distance_m: dist,
        avg_speed,
        max_speed,
        grounded_pct: 100.0 * grounded_n as f32 / n,
        no_route_pct: 100.0 * no_route_n as f32 / n,
        stuck_s,
        backtrack_s: 0.0,
        counters,
        phases: phase_acc,
        time_loss: TimeLossBreakdown {
            aiming_s,
            close_block_s,
            backtrack_s: 0.0,
            no_route_s,
            slow_s,
            route_refreshes: route_rebuilds,
        },
        hotspots,
        events_by_kind: BTreeMap::new(),
        recent_events: Vec::new(),
        net_speed,
        kneel_s,
        cutscene_s: 0.0,
        sectors,
        hud_waypoint: wf_mem::latest_hud_waypoint_telemetry(),
    }
}

fn build_trace_summary() -> TraceSummaryResponse {
    let samples = engine::TRACE_SAMPLES.lock().unwrap().clone();
    if samples.is_empty() {
        return TraceSummaryResponse::default();
    }
    let duration_s = samples.last().map_or(0.0, |s| s.t_s);
    let mut buckets = [0.0f32; 5];
    let mut actions_map: BTreeMap<String, usize> = BTreeMap::new();
    let mut speed_sum = 0.0f32;
    let mut slow_s = 0.0f32;
    let mut aiming_s = 0.0f32;
    let mut close_block_s = 0.0f32;
    let mut route_rebuilds = 0usize;
    let mut cam_vels: Vec<f32> = Vec::with_capacity(samples.len());
    let mut cam_accels: Vec<f32> = Vec::with_capacity(samples.len());
    for w in samples.windows(2) {
        let dt = (w[1].t_s - w[0].t_s).clamp(0.0, 0.5);
        let sp = w[1].speed;
        speed_sum += sp;
        let b = if sp < 4.0 {
            0
        } else if sp < 9.0 {
            1
        } else if sp < 15.0 {
            2
        } else if sp < 22.0 {
            3
        } else {
            4
        };
        buckets[b] += dt;
        if sp < 4.0 {
            slow_s += dt;
        }
        if w[1].aiming {
            aiming_s += dt;
        }
        if w[1].close_block {
            close_block_s += dt;
        }
        if w[1].route_gen != w[0].route_gen {
            route_rebuilds += 1;
        }
        cam_vels.push(w[1].cam_vel.abs());
        cam_accels.push(w[1].cam_accel.abs());
        *actions_map.entry(w[1].action.clone()).or_default() += 1;
    }
    let mut actions: Vec<(String, usize)> = actions_map.into_iter().collect();
    actions.sort_by(|a, b| b.1.cmp(&a.1));
    let cam_vel_p50 = pct_f32(&mut cam_vels, 0.50);
    let cam_vel_p95 = pct_f32(&mut cam_vels, 0.95);
    let cam_accel_p50 = pct_f32(&mut cam_accels, 0.50);
    let cam_accel_p95 = pct_f32(&mut cam_accels, 0.95);
    let cam_accel_max = cam_accels.iter().copied().fold(0.0f32, f32::max);
    TraceSummaryResponse {
        samples: samples.len(),
        duration_s,
        avg_speed: speed_sum / samples.len().max(1) as f32,
        slow_pct: if duration_s > 0.05 { 100.0 * slow_s / duration_s } else { 0.0 },
        actions,
        speed_buckets_s: buckets,
        cam_vel_p50,
        cam_vel_p95,
        cam_accel_p50,
        cam_accel_p95,
        cam_accel_max,
        route_rebuilds,
        aiming_s,
        close_block_s,
        hud_waypoint: wf_mem::latest_hud_waypoint_telemetry(),
        ..TraceSummaryResponse::default()
    }
}

// ── Minimal Win32 /input execution (for `wf-dev bench` mission launch/abort) ─────────────────────

#[repr(C)]
#[derive(Clone, Copy)]
struct MouseIn {
    dx: i32,
    dy: i32,
    data: u32,
    flags: u32,
    time: u32,
    _pad: u32,
    extra: usize,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct KeyIn {
    vk: u16,
    scan: u16,
    flags: u32,
    time: u32,
    _pad: u32,
    extra: usize,
    _tail: u64,
}
#[repr(C)]
union RawInData {
    mouse: MouseIn,
    kb: KeyIn,
}
#[repr(C)]
struct RawIn {
    kind: u32,
    _pad: u32,
    data: RawInData,
}

#[link(name = "user32")]
extern "system" {
    fn SendInput(n: u32, inputs: *const RawIn, size: i32) -> u32;
    fn SetCursorPos(x: i32, y: i32) -> i32;
}

pub(crate) fn send_scan(scan: u16, down: bool) {
    let inp = RawIn {
        kind: 1,
        _pad: 0,
        data: RawInData {
            kb: KeyIn {
                vk: 0,
                scan,
                flags: 0x0008 | if down { 0 } else { 0x0002 },
                time: 0,
                _pad: 0,
                extra: 0,
                _tail: 0,
            },
        },
    };
    unsafe { SendInput(1, &inp, std::mem::size_of::<RawIn>() as i32); }
}

fn send_mouse_btn(flags: u32) {
    let inp = RawIn {
        kind: 0,
        _pad: 0,
        data: RawInData {
            mouse: MouseIn { dx: 0, dy: 0, data: 0, flags, time: 0, _pad: 0, extra: 0 },
        },
    };
    unsafe { SendInput(1, &inp, std::mem::size_of::<RawIn>() as i32); }
}

fn send_unicode_char(ch: u16) {
    for flags in [0x0004u32, 0x0004 | 0x0002] {
        let inp = RawIn {
            kind: 1,
            _pad: 0,
            data: RawInData {
                kb: KeyIn { vk: 0, scan: ch, flags, time: 0, _pad: 0, extra: 0, _tail: 0 },
            },
        };
        unsafe { SendInput(1, &inp, std::mem::size_of::<RawIn>() as i32); }
    }
}

pub(crate) fn key_to_scancode(k: &str) -> Option<u16> {
    Some(match k.to_ascii_lowercase().as_str() {
        "esc" | "escape" => 0x01,
        "1" => 0x02, "2" => 0x03, "3" => 0x04, "4" => 0x05, "5" => 0x06,
        "tab" => 0x0F,
        "q" => 0x10, "w" => 0x11, "e" => 0x12, "r" => 0x13, "t" => 0x14, "y" => 0x15,
        "enter" | "return" => 0x1C, "ctrl" | "lctrl" => 0x1D,
        "a" => 0x1E, "s" => 0x1F, "d" => 0x20, "f" => 0x21, "g" => 0x22,
        "shift" | "lshift" => 0x2A,
        "z" => 0x2C, "x" => 0x2D, "c" => 0x2E, "v" => 0x2F,
        "space" => 0x39,
        "f1" => 0x3B, "f2" => 0x3C, "f3" => 0x3D, "f4" => 0x3E,
        "f5" => 0x3F, "f6" => 0x40, "f7" => 0x41, "f8" => 0x42,
        _ => return None,
    })
}

fn execute_input(shared: &RwLock<Shared>, req: &InputRequest) -> Result<InputResponse, String> {
    let snap = shared.read().unwrap().snapshot.clone().ok_or("нет активного снимка игры")?;
    if snap.hidden || !aim::game_focused(snap.pid) {
        return Err("окно Warframe не в фокусе — ввод заблокирован".into());
    }
    let [ox, oy, w, h] = snap.rect;
    match req {
        InputRequest::Key { key, hold_ms } => {
            let scan = key_to_scancode(key).ok_or_else(|| format!("неизвестная клавиша: '{key}'"))?;
            let hold = (*hold_ms).clamp(35, 3000);
            send_scan(scan, true);
            std::thread::sleep(Duration::from_millis(hold));
            send_scan(scan, false);
            Ok(InputResponse { ok: true, detail: format!("key {key} ({hold}ms)") })
        }
        InputRequest::Move { nx, ny } => {
            let x = ox + (nx.clamp(0.0, 1.0) * w as f32).round() as i32;
            let y = oy + (ny.clamp(0.0, 1.0) * h as f32).round() as i32;
            unsafe { SetCursorPos(x, y); }
            Ok(InputResponse { ok: true, detail: format!("move ({x},{y})") })
        }
        InputRequest::Click { nx, ny, right, double } => {
            let x = ox + (nx.clamp(0.0, 1.0) * w as f32).round() as i32;
            let y = oy + (ny.clamp(0.0, 1.0) * h as f32).round() as i32;
            unsafe { SetCursorPos(x, y); }
            std::thread::sleep(Duration::from_millis(40));
            let (down, up) = if *right { (0x0008, 0x0010) } else { (0x0002, 0x0004) };
            let clicks = if *double { 2 } else { 1 };
            for c in 0..clicks {
                send_mouse_btn(down);
                std::thread::sleep(Duration::from_millis(40));
                send_mouse_btn(up);
                if c + 1 < clicks {
                    std::thread::sleep(Duration::from_millis(70));
                }
            }
            Ok(InputResponse { ok: true, detail: format!("click ({x},{y})") })
        }
        InputRequest::Type { text } => {
            for ch in text.encode_utf16() {
                send_unicode_char(ch);
                std::thread::sleep(Duration::from_millis(15));
            }
            Ok(InputResponse { ok: true, detail: format!("typed {} chars", text.chars().count()) })
        }
    }
}

// ── Diagnostic parity handlers (ADR-0015) ────────────────────────────────────────────────────────

fn pt_aabb_dist(p: [f32; 3], lo: [f32; 3], hi: [f32; 3]) -> f32 {
    let mut d2 = 0.0f32;
    for k in 0..3 {
        let v = if p[k] < lo[k] {
            lo[k] - p[k]
        } else if p[k] > hi[k] {
            p[k] - hi[k]
        } else {
            0.0
        };
        d2 += v * v;
    }
    d2.sqrt()
}

/// Direct 3D route clipping & clearance audit over `Static World Collision` (`Geometry`) and
/// solid `DynamicObstacle`s (zero `Navigation Mesh` dependency).
fn audit_route_3d(
    pts: &[[f32; 3]],
    coll: Option<&wf_spatial::physx::Geometry>,
    dynamics: &[wf_spatial::physx::DynamicObstacle],
    fallback_clearance: f32,
) -> RouteAuditDto {
    let mut wall_clips = Vec::new();
    let mut checked = 0usize;
    let solid_dyn: Vec<&wf_spatial::physx::DynamicObstacle> = dynamics
        .iter()
        .filter(|d| d.kind != wf_spatial::physx::DynamicObstacleKind::DoorLeaf)
        .collect();

    if coll.is_some() || !solid_dyn.is_empty() {
        for (seg_idx, w) in pts.windows(2).enumerate() {
            checked += 1;
            let a = [w[0][0], w[0][1] + 0.9, w[0][2]];
            let b = [w[1][0], w[1][1] + 0.9, w[1][2]];
            let mut best_t: Option<f32> = coll
                .and_then(|g| g.raycast(a, b))
                .filter(|&t| t > 0.02 && t < 0.98);
            for d in &solid_dyn {
                if let Some(t) = wf_autopilot::air_field::seg_aabb_hit(a, b, d.lo, d.hi)
                    .filter(|&t| t > 0.02 && t < 0.98)
                {
                    best_t = Some(best_t.map_or(t, |cur| cur.min(t)));
                }
            }
            if let Some(t) = best_t {
                let hit_pos = [
                    a[0] + (b[0] - a[0]) * t,
                    a[1] + (b[1] - a[1]) * t,
                    a[2] + (b[2] - a[2]) * t,
                ];
                wall_clips.push(RouteWallClip {
                    seg_idx,
                    from: w[0],
                    to: w[1],
                    hit_t: t,
                    hit_pos,
                });
            }
        }
    }

    let (min_clearance_m, avg_clearance_m) = if !pts.is_empty() && (coll.is_some() || !solid_dyn.is_empty()) {
        let mut min_c = f32::MAX;
        let mut sum_c = 0.0f32;
        for &p in pts {
            let sample = [p[0], p[1] + 0.9, p[2]];
            let mut c = coll.map_or(5.0f32, |g| g.point_distance(sample, 5.0));
            for d in &solid_dyn {
                c = c.min(pt_aabb_dist(sample, d.lo, d.hi));
            }
            min_c = min_c.min(c);
            sum_c += c;
        }
        (Some(min_c), Some(sum_c / pts.len() as f32))
    } else {
        (Some(fallback_clearance), Some(fallback_clearance))
    };

    RouteAuditDto {
        checked_segments: checked,
        wall_clips,
        min_clearance_m,
        avg_clearance_m,
    }
}

fn build_route(shared: &RwLock<Shared>, audit: bool) -> RouteResponse {
    let st = build_state(shared);
    let tel = engine::TELEMETRY.read().unwrap().clone();
    let pts = if tel.macro_route.len() >= 2 {
        tel.macro_route.clone()
    } else {
        tel.trajectory.clone()
    };
    let jumps = vec![false; pts.len()];
    let stops = tel.goal.into_iter().collect();

    let audit_dto = if audit {
        let coll = router::COLLISION.read().unwrap().clone();
        let dynamics = router::DYNAMIC_OBSTACLES.read().unwrap().clone();
        Some(audit_route_3d(&pts, coll.as_deref(), &dynamics, tel.min_clearance))
    } else {
        None
    };

    let mut summary = st.route;
    if let Some(ref a) = audit_dto {
        summary.wall_clips = a.wall_clips.len();
    }
    RouteResponse {
        summary,
        stops,
        first_leg_pts: pts,
        first_leg_jumps: jumps,
        audit: audit_dto,
    }
}

fn build_world(shared: &RwLock<Shared>) -> WorldSnapshotResponse {
    let s = shared.read().unwrap();
    let player = LIVE_PLAYER
        .read()
        .unwrap()
        .or_else(|| s.snapshot.as_ref().map(|sn| sn.player))
        .unwrap_or([0.0; 3]);
    let tel = engine::TELEMETRY.read().unwrap().clone();
    let dynamics = router::DYNAMIC_OBSTACLES.read().unwrap().clone();
    let dyn_dtos: Vec<DynamicObstacleDto> = dynamics
        .iter()
        .map(|d| {
            let mid = [
                (d.lo[0] + d.hi[0]) * 0.5,
                (d.lo[1] + d.hi[1]) * 0.5,
                (d.lo[2] + d.hi[2]) * 0.5,
            ];
            DynamicObstacleDto {
                kind: format!("{:?}", d.kind),
                lo: d.lo,
                hi: d.hi,
                dist_m: d3(player, mid),
            }
        })
        .collect();

    WorldSnapshotResponse {
        player,
        route_mode: format!("{:?}", tel.mode),
        route_gen: tel.route_gen,
        dynamic_obstacles: dyn_dtos,
        interactive_barriers: Vec::new(),
        ballistic: BallisticProfileDto {
            bj_vh: 15.0 * tel.speed_scale,
            bj_vv: 10.5,
            gravity: 21.0,
        },
        camera: CameraArbiterDto {
            vel_yaw: tel.cam_vel,
            vel_pitch: tel.cam_accel,
            critical_active: tel.camera_owner == wf_autopilot::CameraOwner::MovementImpulse,
            handoff_active: tel.camera_owner == wf_autopilot::CameraOwner::CombatFreeFrame,
        },
        respawn_pits: tel.respawn_pits,
    }
}

fn build_objects(shared: &RwLock<Shared>, q: &BTreeMap<String, String>) -> ObjectsResponse {
    let s = shared.read().unwrap();
    let Some(ref snap) = s.snapshot else {
        return ObjectsResponse { total_matched: 0, items: Vec::new() };
    };
    let player = LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
    let filter = q.get("filter").map(|v| v.to_ascii_lowercase());
    let category = q.get("category").map(|v| v.to_ascii_lowercase());
    let limit = q.get("limit").and_then(|v| v.parse::<usize>().ok()).unwrap_or(40).clamp(1, 300);

    let mut items: Vec<ObjectEntry> = snap
        .objects
        .iter()
        .filter(|o| {
            if let Some(ref f) = filter {
                if !o.kind.to_ascii_lowercase().contains(f) {
                    return false;
                }
            }
            if let Some(ref c) = category {
                if !o.categories.iter().any(|cat| cat.eq_ignore_ascii_case(c)) {
                    return false;
                }
            }
            true
        })
        .map(|o| ObjectEntry {
            kind: o.kind.clone(),
            distance: d3(player, o.pos),
            pos: o.pos,
            dy: o.pos[1] - player[1],
            categories: o.categories.clone(),
        })
        .collect();
    items.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    let total_matched = items.len();
    items.truncate(limit);
    ObjectsResponse { total_matched, items }
}

fn execute_raycast(req: &RaycastRequest) -> RaycastResponse {
    let geom = if req.layer.eq_ignore_ascii_case("view") {
        router::GEOM.read().unwrap().clone()
    } else {
        router::COLLISION.read().unwrap().clone()
    };
    let dist_m = d3(req.from, req.to);
    if let Some(g) = geom {
        if let Some(t) = g.raycast(req.from, req.to) {
            let hit_pos = [
                req.from[0] + (req.to[0] - req.from[0]) * t,
                req.from[1] + (req.to[1] - req.from[1]) * t,
                req.from[2] + (req.to[2] - req.from[2]) * t,
            ];
            return RaycastResponse {
                layer: req.layer.clone(),
                hit: true,
                t: Some(t),
                dist_m: dist_m * t,
                hit_pos: Some(hit_pos),
            };
        }
    }
    RaycastResponse {
        layer: req.layer.clone(),
        hit: false,
        t: None,
        dist_m,
        hit_pos: None,
    }
}

fn execute_screenshot(shared: &RwLock<Shared>, q: &BTreeMap<String, String>) -> Result<ScreenshotResponse, String> {
    let snap = shared.read().unwrap().snapshot.clone().ok_or("нет активного снимка игры")?;
    if snap.hidden {
        return Err("окно Warframe скрыто или свёрнуто".into());
    }
    let [ox, oy, rw, rh] = snap.rect;
    if rw <= 0 || rh <= 0 {
        return Err("некорректный размер окна Warframe".into());
    }
    let crop = q.get("crop").cloned().unwrap_or_else(|| "full".to_owned());
    let (cx, cy, cw, ch) = match crop.as_str() {
        "minimap" => (ox, oy, (rw / 3).max(64), (rh / 3).max(64)),
        "center" => (ox + rw / 4, oy + rh / 4, (rw / 2).max(64), (rh / 2).max(64)),
        _ => (ox, oy, rw, rh),
    };
    let max_w = q.get("max_w").and_then(|v| v.parse::<u32>().ok()).unwrap_or(960).clamp(160, 3840);
    let img = capture_screen_region(cx, cy, cw as u32, ch as u32)?;
    let img = if img.width() > max_w {
        let nh = ((img.height() as f32) * (max_w as f32 / img.width() as f32)).round().max(1.0) as u32;
        image::imageops::resize(&img, max_w, nh, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let out_path = std::env::temp_dir().join("warframe-tas-shot.jpg");
    img.save(&out_path).map_err(|e| format!("save screenshot: {e}"))?;
    let bytes = std::fs::metadata(&out_path).map(|m| m.len() as usize).unwrap_or(0);
    let tel = engine::TELEMETRY.read().unwrap().clone();
    let player = LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
    Ok(ScreenshotResponse {
        path: out_path.display().to_string(),
        crop,
        width: img.width(),
        height: img.height(),
        bytes,
        player,
        action: tel.action_name,
        phase: tel.phase,
    })
}

fn capture_screen_region(x: i32, y: i32, w: u32, h: u32) -> Result<image::RgbImage, String> {
    #[repr(C)]
    struct BitmapInfoHeader {
        bi_size: u32, bi_width: i32, bi_height: i32, bi_planes: u16, bi_bit_count: u16,
        bi_compression: u32, bi_size_image: u32, bi_x_pels: i32, bi_y_pels: i32,
        bi_clr_used: u32, bi_clr_important: u32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetDC(hwnd: isize) -> isize;
        fn ReleaseDC(hwnd: isize, hdc: isize) -> i32;
    }
    #[link(name = "gdi32")]
    extern "system" {
        fn CreateCompatibleDC(hdc: isize) -> isize;
        fn CreateCompatibleBitmap(hdc: isize, cx: i32, cy: i32) -> isize;
        fn SelectObject(hdc: isize, h: isize) -> isize;
        fn BitBlt(dst: isize, x: i32, y: i32, cx: i32, cy: i32, src: isize, sx: i32, sy: i32, rop: u32) -> i32;
        fn GetDIBits(hdc: isize, hbm: isize, start: u32, lines: u32, bits: *mut u8, bmi: *mut BitmapInfoHeader, usage: u32) -> i32;
        fn DeleteObject(h: isize) -> i32;
        fn DeleteDC(hdc: isize) -> i32;
    }
    unsafe {
        let hdc = GetDC(0);
        if hdc == 0 { return Err("GetDC failed".into()); }
        let mem = CreateCompatibleDC(hdc);
        let bmp = CreateCompatibleBitmap(hdc, w as i32, h as i32);
        let old = SelectObject(mem, bmp);
        let ok = BitBlt(mem, 0, 0, w as i32, h as i32, hdc, x, y, 0x00CC0020);
        let mut hdr = BitmapInfoHeader {
            bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
            bi_width: w as i32,
            bi_height: -(h as i32),
            bi_planes: 1,
            bi_bit_count: 32,
            bi_compression: 0,
            bi_size_image: 0, bi_x_pels: 0, bi_y_pels: 0, bi_clr_used: 0, bi_clr_important: 0,
        };
        let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
        if ok != 0 {
            GetDIBits(mem, bmp, 0, h, bgra.as_mut_ptr(), &mut hdr, 0);
        }
        SelectObject(mem, old);
        DeleteObject(bmp);
        DeleteDC(mem);
        ReleaseDC(0, hdc);
        if ok == 0 { return Err("BitBlt failed".into()); }
        let mut rgb = Vec::with_capacity((w as usize) * (h as usize) * 3);
        for px in bgra.chunks_exact(4) {
            rgb.push(px[2]);
            rgb.push(px[1]);
            rgb.push(px[0]);
        }
        image::RgbImage::from_raw(w, h, rgb).ok_or_else(|| "RgbImage::from_raw failed".into())
    }
}

fn execute_ui_ocr(shared: &RwLock<Shared>) -> Result<Vec<crate::ui_vision::OcrTextBox>, String> {
    let snap = shared.read().unwrap().snapshot.clone().ok_or("нет активного снимка игры")?;
    if snap.hidden {
        return Err("окно Warframe скрыто или свёрнуто".into());
    }
    let [ox, oy, rw, rh] = snap.rect;
    if rw <= 0 || rh <= 0 {
        return Err("нулевой размер окна Warframe".into());
    }
    let img = capture_screen_region(ox, oy, rw as u32, rh as u32)?;
    let out_path = std::env::temp_dir().join("warframe-tas-ocr.png");
    img.save(&out_path).map_err(|e| format!("save ocr png: {e}"))?;
    crate::ui_vision::ocr_scan_image_path(&out_path, &["en-US", "ru-RU"])
}

fn execute_launch_vision(shared: &RwLock<Shared>, body: &str) -> Result<String, String> {
    let val: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("invalid launch_vision json: {e}"))?;
    let mission = val
        .get("mission")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("ожидалось поле 'mission'")?;

    let pid = shared
        .read()
        .unwrap()
        .snapshot
        .as_ref()
        .map(|s| s.pid)
        .ok_or("нет активного снимка игры")?;
    let (planet_aliases, node_label) = crate::ui_vision::resolve_mission_planet(mission);
    cinematics::arm(pid);
    let mut trace = Vec::new();
    let mut esc_sent = false;
    let click = |nx: f32, ny: f32| -> Result<InputResponse, String> {
        execute_input(shared, &InputRequest::Click { nx, ny, right: false, double: false })
    };

    for step in 0..7 {
        let boxes = execute_ui_ocr(shared)?;

        // 1. Target node is visible on screen -> click its diamond/label and confirm if a popup opens.
        if let Some(node_box) = crate::ui_vision::find_ui_label(&boxes, &[&node_label]) {
            let click_x = (node_box.min_x - 0.012).clamp(0.02, 0.98);
            let click_y = node_box.center[1].clamp(0.02, 0.98);
            click(click_x, click_y)?;
            trace.push(format!("step{step}:click_node('{}'@{:.3},{:.3})", node_box.text, click_x, click_y));
            std::thread::sleep(Duration::from_millis(900));

            if let Ok(post_boxes) = execute_ui_ocr(shared) {
                if let Some(confirm) = crate::ui_vision::find_ui_label(
                    &post_boxes,
                    &["начать таймер", "start timer", "принять", "accept", "начать миссию", "play now"],
                ) {
                    click(confirm.center[0], confirm.center[1])?;
                    trace.push(format!("confirm('{}'@{:.3},{:.3})", confirm.text, confirm.center[0], confirm.center[1]));
                }
            }
            return Ok(trace.join(" -> "));
        }

        // 2. Orbiter Pause Menu is open -> click "ЗВЁЗДНАЯ КАРТА" / "NAVIGATION" (upper-left menu band only,
        // ignoring the in-world "[X] НАВИГАЦИЯ" interact prompt near the bottom center).
        if let Some(nav_btn) = crate::ui_vision::find_ui_label(
            &boxes,
            &["звездная карта", "навигация", "navigation", "star chart"],
        )
        .filter(|b| b.center[0] < 0.35 && b.center[1] < 0.55)
        {
            click(nav_btn.center[0], nav_btn.center[1])?;
            trace.push(format!("step{step}:open_star_chart({:.3},{:.3})", nav_btn.center[0], nav_btn.center[1]));
            std::thread::sleep(Duration::from_millis(2200));
            continue;
        }

        // 3. Zoomed into a different planet -> click "УМЕНЬШИТЬ МАСШТАБ" / "ZOOM OUT".
        if let Some(zoom_out) = crate::ui_vision::find_ui_label(
            &boxes,
            &["уменьшить масштаб", "zoom out"],
        ) {
            click(zoom_out.center[0], zoom_out.center[1])?;
            trace.push(format!("step{step}:zoom_out({:.3},{:.3})", zoom_out.center[0], zoom_out.center[1]));
            std::thread::sleep(Duration::from_millis(1400));
            continue;
        }

        // 4. Solar System view -> click target planet if known.
        if let Some(ref p_aliases) = planet_aliases {
            let p_refs: Vec<&str> = p_aliases.iter().map(String::as_str).collect();
            if let Some(p_box) = crate::ui_vision::find_ui_label(&boxes, &p_refs) {
                click(p_box.center[0], p_box.center[1])?;
                trace.push(format!("step{step}:click_planet('{}'@{:.3},{:.3})", p_box.text, p_box.center[0], p_box.center[1]));
                std::thread::sleep(Duration::from_millis(1800));
                continue;
            }
        }

        // 5. Otherwise open Pause Menu via Esc once (or retry if still in Orbiter).
        execute_input(shared, &InputRequest::Key { key: "esc".into(), hold_ms: 60 })?;
        trace.push(format!("step{step}:key_esc"));
        esc_sent = true;
        std::thread::sleep(Duration::from_millis(750));
    }

    Err(format!(
        "ui_vision не нашёл узел '{node_label}' (planet={planet_aliases:?}, esc_sent={esc_sent}): {}",
        trace.join(" -> ")
    ))
}

fn build_tune_map() -> serde_json::Value {
    let cfg = engine::CONFIG.lock().unwrap().clone();
    let m = cfg.mpc_cfg;
    let a = cfg.abilities;
    let d = cfg.director_cfg;
    let hack_str = match d.hack_mode {
        wf_proto::HackMode::AutoCipherWithFallback => "auto",
        wf_proto::HackMode::CipherOnly => "cipher",
        wf_proto::HackMode::ManualSolverOnly => "manual",
    };
    serde_json::json!({
        "depth": m.depth,
        "step_dt": m.step_dt,
        "beam_width": m.beam_width,
        "tau_lag_s": m.tau_lag_s,
        "r_comfort": m.r_comfort,
        "w_clear": m.w_clear,
        "w_energy": m.w_energy,
        "w_switch": m.w_switch,
        "hysteresis_bonus": m.hysteresis_bonus,
        "allow_melee_slam": m.allow_melee_slam,
        "allow_operator": m.allow_operator,
        "allow_titania": m.allow_titania,
        "allow_wukong": m.allow_wukong,
        "allow_volt": m.allow_volt,
        "allow_gauss": m.allow_gauss,
        "allow_nova": m.allow_nova,
        "titania_energy_min": a.titania_energy_min,
        "titania_capsule_radius": a.titania_capsule_radius,
        "cloud_duration_s": a.cloud_duration_s,
        "cloud_energy_cost": a.cloud_energy_cost,
        "speed_duration_s": a.speed_duration_s,
        "target_rotations": d.target_rotations,
        "hack_mode": hack_str,
        "bounty_tier": d.bounty_tier,
        "auto_accept_hub_bounty": d.auto_accept_hub_bounty,
        "bounty_repeat": d.bounty_repeat,
        "auto_capabilities": cfg.auto_capabilities,
        "nav_mode": match cfg.nav_mode {
            wf_autopilot::NavigationMode::HudWaypointLocal3D => "hud_waypoint_local_3d",
        },
    })
}

fn apply_tune_patch(body: &str) -> Result<serde_json::Value, String> {
    let patch: BTreeMap<String, serde_json::Value> =
        serde_json::from_str(body).map_err(|e| format!("invalid tune json: {e}"))?;
    {
        let mut cfg = engine::CONFIG.lock().unwrap();
        let as_f32 = |k: &str, v: &serde_json::Value| -> Result<f32, String> {
            v.as_f64().map(|x| x as f32).ok_or_else(|| format!("expected number for '{k}'"))
        };
        let as_usize = |k: &str, v: &serde_json::Value| -> Result<usize, String> {
            v.as_u64().map(|x| x as usize).ok_or_else(|| format!("expected integer for '{k}'"))
        };
        for (k, v) in &patch {
            match k.as_str() {
                "depth" => cfg.mpc_cfg.depth = as_usize(k, v)?.clamp(1, 4),
                "step_dt" => cfg.mpc_cfg.step_dt = as_f32(k, v)?.clamp(0.15, 1.0),
                "beam_width" => cfg.mpc_cfg.beam_width = as_usize(k, v)?.clamp(4, 32),
                "tau_lag_s" => cfg.mpc_cfg.tau_lag_s = as_f32(k, v)?.clamp(0.0, 0.12),
                "r_comfort" => cfg.mpc_cfg.r_comfort = as_f32(k, v)?.clamp(0.25, 1.5),
                "w_clear" => cfg.mpc_cfg.w_clear = as_f32(k, v)?.clamp(0.0, 5.0),
                "w_energy" => cfg.mpc_cfg.w_energy = as_f32(k, v)?.clamp(0.0, 1.0),
                "w_switch" => cfg.mpc_cfg.w_switch = as_f32(k, v)?.clamp(0.0, 2.0),
                "hysteresis_bonus" => cfg.mpc_cfg.hysteresis_bonus = as_f32(k, v)?.clamp(0.0, 1.0),
                "allow_melee_slam" => {
                    cfg.mpc_cfg.allow_melee_slam = v.as_bool().ok_or_else(|| format!("expected bool for '{k}'"))?;
                }
                "allow_operator" => {
                    cfg.mpc_cfg.allow_operator = v.as_bool().ok_or_else(|| format!("expected bool for '{k}'"))?;
                }
                "allow_titania" => {
                    cfg.mpc_cfg.allow_titania = v.as_bool().ok_or_else(|| format!("expected bool for '{k}'"))?;
                }
                "allow_wukong" => {
                    cfg.mpc_cfg.allow_wukong = v.as_bool().ok_or_else(|| format!("expected bool for '{k}'"))?;
                }
                "allow_volt" => {
                    cfg.mpc_cfg.allow_volt = v.as_bool().ok_or_else(|| format!("expected bool for '{k}'"))?;
                }
                "allow_gauss" => {
                    cfg.mpc_cfg.allow_gauss = v.as_bool().ok_or_else(|| format!("expected bool for '{k}'"))?;
                }
                "allow_nova" => {
                    cfg.mpc_cfg.allow_nova = v.as_bool().ok_or_else(|| format!("expected bool for '{k}'"))?;
                }
                "titania_energy_min" => cfg.abilities.titania_energy_min = as_f32(k, v)?.clamp(0.0, 300.0),
                "titania_capsule_radius" => cfg.abilities.titania_capsule_radius = as_f32(k, v)?.clamp(0.15, 0.6),
                "cloud_duration_s" => cfg.abilities.cloud_duration_s = as_f32(k, v)?.clamp(0.5, 15.0),
                "cloud_energy_cost" => cfg.abilities.cloud_energy_cost = as_f32(k, v)?.clamp(1.0, 100.0),
                "speed_duration_s" => cfg.abilities.speed_duration_s = as_f32(k, v)?.clamp(1.0, 60.0),
                "target_rotations" => {
                    let n = v
                        .as_u64()
                        .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
                        .ok_or_else(|| format!("expected integer 1..=20 for '{k}'"))?;
                    cfg.director_cfg.target_rotations = (n as u32).clamp(1, 20);
                }
                "hack_mode" => {
                    let s = v.as_str().ok_or_else(|| format!("expected string for '{k}'"))?;
                    cfg.director_cfg.hack_mode = engine::parse_hack_mode(s).ok_or_else(|| {
                        format!("неизвестный hack_mode '{s}' (ожидался auto|cipher|manual)")
                    })?;
                }
                "nav_mode" => {
                    let s = v.as_str().ok_or_else(|| format!("expected string for '{k}'"))?;
                    cfg.nav_mode = engine::parse_nav_mode(s).ok_or_else(|| {
                        format!("неизвестный nav_mode '{s}' (ожидался hud_waypoint_local_3d)")
                    })?;
                }
                "bounty_tier" => {
                    let n = v
                        .as_u64()
                        .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
                        .ok_or_else(|| format!("expected integer 1..=5 for '{k}'"))?;
                    cfg.director_cfg.bounty_tier = (n as u8).clamp(1, 5);
                }
                "auto_accept_hub_bounty" => {
                    cfg.director_cfg.auto_accept_hub_bounty =
                        v.as_bool().ok_or_else(|| format!("expected bool for '{k}'"))?;
                }
                "bounty_repeat" | "repeat_bounties" => {
                    cfg.director_cfg.bounty_repeat =
                        v.as_bool().ok_or_else(|| format!("expected bool for '{k}'"))?;
                }
                "auto_capabilities" => {
                    cfg.auto_capabilities =
                        v.as_bool().ok_or_else(|| format!("expected bool for '{k}'"))?;
                }
                _ => return Err(format!("неизвестный параметр TAS tune: '{k}'")),
            }
        }
    }
    Ok(build_tune_map())
}

fn build_trace_events() -> Vec<TraceEvent> {
    let counters = engine::TELEMETRY.read().unwrap().counters;
    let rep = build_trace_report(counters);
    rep.hotspots
        .into_iter()
        .enumerate()
        .map(|(i, h)| TraceEvent {
            id: (i + 1) as u64,
            ts_ms: h.ts_start_ms,
            kind: h.dominant_reason.clone(),
            player: h.pos,
            speed: 0.0,
            action: h.top_action,
            phase: h.phase,
            detail: format!("lost={:.1}s sector={} reject={}", h.lost_s, h.sector_id, h.top_reject),
            has_frames: false,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_route_ping_and_tune_default_cipher_work_headless() {
        let shared = RwLock::new(Shared {
            snapshot: None,
            error: String::new(),
        });
        let (st, body) = route_request("GET", "/ping", "", "", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 200);
        let ping: PingResponse = serde_json::from_str(&body).expect("valid ping json");
        assert!(ping.ok);
        assert_eq!(ping.port, DEFAULT_TAS_PORT);

        // Default hack_mode is CipherOnly ("cipher"), and POST /tune updates it cleanly.
        let (st, body) = route_request("GET", "/tune", "", "", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 200);
        let tune: serde_json::Value = serde_json::from_str(&body).expect("valid tune json");
        assert_eq!(tune["hack_mode"], "cipher");

        let (st, body) = route_request(
            "POST",
            "/tune",
            "",
            r#"{"hack_mode":"auto","target_rotations":3}"#,
            &shared,
            DEFAULT_TAS_PORT,
        );
        assert_eq!(st, 200);
        let updated: serde_json::Value = serde_json::from_str(&body).expect("valid updated tune");
        assert_eq!(updated["hack_mode"], "auto");
        assert_eq!(updated["target_rotations"], 3);

        // Restore defaults for other tests sharing global CONFIG.
        let (st, _) = route_request(
            "POST",
            "/tune",
            "",
            r#"{"hack_mode":"cipher","target_rotations":1}"#,
            &shared,
            DEFAULT_TAS_PORT,
        );
        assert_eq!(st, 200);
    }

    #[test]
    fn http_route_ctrl_updates_profile_and_disables_walk_headless() {
        let shared = RwLock::new(Shared {
            snapshot: None,
            error: String::new(),
        });
        let (st, body) = route_request(
            "POST",
            "/ctrl",
            "",
            r#"{"walk":false,"profile":"UniversalParkour"}"#,
            &shared,
            DEFAULT_TAS_PORT,
        );
        assert_eq!(st, 200);
        let state: StateResponse = serde_json::from_str(&body).expect("valid state json");
        assert!(!state.walk.on);
    }

    #[test]
    fn http_removed_map_and_tiles_return_404_and_pure_3d_endpoints_succeed() {
        let shared = RwLock::new(Shared {
            snapshot: None,
            error: String::new(),
        });

        // Removed 2D / tile-cache endpoints must return 404.
        for (method, path) in [
            ("GET", "/map"),
            ("POST", "/map"),
            ("GET", "/tiles"),
            ("GET", "/tiles/stats"),
        ] {
            let (st, _) = route_request(method, path, "", "", &shared, DEFAULT_TAS_PORT);
            assert_eq!(st, 404, "{method} {path} must return 404");
        }

        // Stage synthetic pure 3D PhysX Static World Collision + Dynamic Obstacle without any NavMesh.
        let mut builder = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        builder
            .add_static_box([-10.0, -1.0, -10.0], [30.0, 0.0, 10.0]) // floor
            .add_static_box([4.5, 0.0, -3.0], [5.5, 4.0, 3.0]); // static blocking wall at x=5
        let geom = Arc::new(builder.build());
        let dyn_pillar = wf_spatial::physx::DynamicObstacle {
            lo: [14.5, 0.0, -1.5],
            hi: [15.5, 3.5, 1.5],
            kind: wf_spatial::physx::DynamicObstacleKind::TallPillar,
            pose: None,
            shape: None,
        };

        let prev_coll = router::COLLISION.read().unwrap().clone();
        let prev_dyn = router::DYNAMIC_OBSTACLES.read().unwrap().clone();
        let prev_tel = engine::TELEMETRY.read().unwrap().clone();

        *router::COLLISION.write().unwrap() = Some(geom);
        *router::DYNAMIC_OBSTACLES.write().unwrap() = vec![dyn_pillar];
        {
            let mut t = engine::TELEMETRY.write().unwrap();
            t.tile_id = engine::sector_id_for_pos([1.0, 0.0, 0.0]);
            t.respawn_pits = 2;
            t.goal = Some([20.0, 0.0, 0.0]);
            // Segment 0 clips static wall at x=5; segment 1 clips dynamic pillar at x=15.
            t.macro_route = vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [20.0, 0.0, 0.0]];
        }

        // GET /state (status)
        let (st, body) = route_request("GET", "/state", "", "", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 200);
        let state_val: serde_json::Value = serde_json::from_str(&body).expect("valid state json value");
        assert!(state_val["walk"].get("avoid_zones").is_none());
        assert!(state_val["route"].get("navmesh").is_none());
        assert!(state_val["route"].get("player_off_mesh").is_none());
        assert!(state_val["counts"].get("nav_tris").is_none());
        let state: StateResponse = serde_json::from_value(state_val).expect("valid state json");
        assert!(state.counts.coll_shapes >= 2);
        assert_eq!(state.walk.sector_id, "sec_0_0");

        // GET /world
        let (st, body) = route_request("GET", "/world", "", "", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 200);
        let world_val: serde_json::Value = serde_json::from_str(&body).expect("valid world json value");
        for removed in [
            "clearance_tiles",
            "surface_tiles_cached",
            "surface_tiles_building",
            "surface_tiles_total",
            "air_bridges",
            "physx_surfaces",
        ] {
            assert!(world_val.get(removed).is_none(), "GET /world must omit '{removed}'");
        }
        let world: WorldSnapshotResponse = serde_json::from_value(world_val).expect("valid world json");
        assert_eq!(world.respawn_pits, 2);
        assert_eq!(world.dynamic_obstacles.len(), 1);

        // GET /route?audit=1 (pure 3D PhysX + DynamicObstacle clipping audit)
        let (st, body) = route_request("GET", "/route", "audit=1", "", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 200);
        let route_val: serde_json::Value = serde_json::from_str(&body).expect("valid route json value");
        assert!(route_val["audit"].get("pruned_edges").is_none());
        assert!(route_val["audit"].get("exit_portal_y").is_none());
        let route: RouteResponse = serde_json::from_value(route_val).expect("valid route json");
        let audit = route.audit.expect("audit payload present");
        assert_eq!(audit.checked_segments, 2);
        assert_eq!(
            audit.wall_clips.len(),
            2,
            "expected static wall clip + dynamic pillar clip, got {:?}",
            audit.wall_clips
        );
        assert_eq!(audit.wall_clips[0].seg_idx, 0);
        assert_eq!(audit.wall_clips[1].seg_idx, 1);
        assert_eq!(route.summary.wall_clips, 2);
        assert!(audit.min_clearance_m.is_some());

        // Restore shared globals cleanly.
        *router::COLLISION.write().unwrap() = prev_coll;
        *router::DYNAMIC_OBSTACLES.write().unwrap() = prev_dyn;
        *engine::TELEMETRY.write().unwrap() = prev_tel;
    }
}

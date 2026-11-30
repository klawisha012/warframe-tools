//! Minimal `wf-dev bench` HTTP API for `warframe-tas.exe`.
//! Listens on `127.0.0.1:<port>` (`WF_TAS_PORT`, default `17845`).
//! Endpoints: `GET /ping`, `GET /state`, `POST /input`, `POST /ctrl`, `POST /run`,
//! `POST /cancel` (and `/run/cancel`), `GET /trace/summary`.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use wf_nav::d3;

use crate::dev_proto::*;
use crate::tas::engine;
use crate::{aim, router, scenarios, Shared, LIVE, LIVE_PLAYER};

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
    let port = configured_port();
    std::thread::spawn(move || {
        let Ok(listener) = TcpListener::bind(("127.0.0.1", port)) else {
            return;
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
    let path = raw_path.split('?').next().unwrap_or(raw_path);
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

    let (status, resp_body) = route_request(method, path, &body, shared, port);
    let reason = if status == 200 { "OK" } else { "ERR" };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
        resp_body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
}

fn route_request(method: &str, path: &str, body: &str, shared: &RwLock<Shared>, port: u16) -> (u16, String) {
    match (method, path) {
        ("GET", "/ping") => {
            let s = shared.read().unwrap();
            let resp = PingResponse {
                ok: true,
                version: "warframe-tas-0.1".to_owned(),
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
        ("GET", "/trace/summary") => {
            let resp = build_trace_summary();
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("POST", "/run") => match serde_json::from_str::<RunRequest>(body) {
            Ok(req) => {
                let resp = execute_run(shared, &req);
                (200, serde_json::to_string(&resp).unwrap())
            }
            Err(e) => (400, format!(r#"{{"error":"invalid run json: {e}"}}"#)),
        },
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
        let mode = match sc.to_ascii_lowercase().as_str() {
            "auto" => Some(scenarios::Mode::Auto),
            "capture" => Some(scenarios::Mode::Manual(scenarios::ScenarioId::Capture)),
            "exterminate" => Some(scenarios::Mode::Manual(scenarios::ScenarioId::Exterminate)),
            "off" => Some(scenarios::Mode::Off),
            _ => None,
        };
        if let Some(m) = mode {
            *scenarios::MODE.lock().unwrap() = m;
        }
    }
}

fn build_state(shared: &RwLock<Shared>) -> StateResponse {
    let s = shared.read().unwrap();
    let snap = s.snapshot.as_ref();
    let cfg = engine::CONFIG.lock().unwrap().clone();
    let tel = engine::TELEMETRY.read().unwrap().clone();
    let sc_mode = *scenarios::MODE.lock().unwrap();
    let sc_st = scenarios::STATUS.lock().unwrap().clone();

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
        .and_then(|m| wf_tas_core::tas_arbiter::camera_basis_from_matrix(&m))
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

    let nav_tris = router::NAV.read().unwrap().as_ref().map_or(0, |n| n.triangles());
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
            mode: sc_mode.title().to_owned(),
            active: sc_st.active.map(|id| id.title().to_owned()),
            switched_from: sc_st.switched_from.map(|id| id.title().to_owned()),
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
            aiming: tel.camera_owner == wf_tas_core::CameraOwner::CombatFreeFrame,
            stop_dist: tel.stop_dist,
            stop_dy: tel.goal.map_or(0.0, |g| g[1] - player[1]),
            keys: tel.keys_wasd_shift,
            avoid_zones: Vec::new(),
            bj_reject: String::new(),
            aim_reject: String::new(),
            tile_id: tel.tile_id.clone(),
            goal_angle_deg: 0.0,
            leg_idx: 0,
            arc_ok: tel.min_clearance > 0.05,
            cam_vel: 0.0,
            cam_accel: 0.0,
        },
        route: RouteSummary {
            navmesh: nav_tris > 0,
            player_off_mesh: false,
            stops: usize::from(tel.goal.is_some()),
            unreachable: 0,
            total_m: tel.stop_dist,
            first_m: tel.stop_dist,
            jumps: 0,
            objective: tel.goal.is_some(),
            mark_visited: false,
            label: Some(engine::profile_label(cfg.profile).to_owned()),
            mode: format!("{:?}", tel.mode),
            generation: 0,
            rebuild_reason: String::new(),
            wall_clips: 0,
        },
        counters: tel.counters,
        counts: WorldCounts {
            objects,
            enemies,
            objectives,
            exits,
            nav_tris,
            coll_shapes,
            view_shapes,
        },
        trace_recording: engine::TRACE_RECORDING.load(Ordering::Relaxed),
        trace_events: engine::TRACE_SAMPLES.lock().unwrap().len(),
    }
}

fn execute_run(shared: &RwLock<Shared>, req: &RunRequest) -> RunResponse {
    CANCEL_RUN.store(false, Ordering::Release);
    engine::clear_trace();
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
    let mut saw_nav = router::NAV.read().unwrap().is_some();

    let stop_reason = loop {
        std::thread::sleep(Duration::from_millis(50));
        if CANCEL_RUN.load(Ordering::Acquire) {
            break "cancelled";
        }
        if start.elapsed() >= max_dur {
            break "timeout";
        }
        let has_nav = router::NAV.read().unwrap().is_some();
        if has_nav {
            saw_nav = true;
        } else if saw_nav && start.elapsed() > Duration::from_secs(5) {
            break "mission_complete";
        }
        let attached = shared.read().unwrap().snapshot.is_some();
        if !attached {
            break "detached";
        }
        let cur_pos = LIVE_PLAYER.read().unwrap().unwrap_or(anchor_pos);
        if d3(cur_pos, anchor_pos) >= 3.0 {
            anchor_pos = cur_pos;
            anchor_at = Instant::now();
        } else if anchor_at.elapsed() >= Duration::from_secs(60) {
            break "stuck_timeout";
        }
    };

    engine::set_enabled(false);
    engine::TRACE_RECORDING.store(false, Ordering::Release);

    let elapsed_s = start.elapsed().as_secs_f64();
    let end_counters = engine::TELEMETRY.read().unwrap().counters;
    let delta_counters = end_counters.delta(start_counters);
    let report = build_trace_report(delta_counters);

    RunResponse {
        stop_reason: stop_reason.to_owned(),
        report,
        gameplay_s: (stop_reason == "mission_complete").then_some(elapsed_s),
        elapsed_s,
    }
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
    for w in samples.windows(2) {
        let dt = (w[1].t_s - w[0].t_s).clamp(0.0, 0.5);
        dist += d3(w[0].player, w[1].player);
        max_speed = max_speed.max(w[1].speed);
        if w[1].grounded {
            grounded_n += 1;
        }
        if !w[1].has_route {
            no_route_n += 1;
        }
        if w[1].stuck {
            stuck_s += dt;
        }
    }
    let n = samples.len().max(1) as f32;
    let avg_speed = if duration_s > 0.05 { dist / duration_s } else { 0.0 };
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
        phases: Vec::new(),
        time_loss: TimeLossBreakdown::default(),
        hotspots: Vec::new(),
        events_by_kind: BTreeMap::new(),
        recent_events: Vec::new(),
        net_speed: avg_speed,
        kneel_s: 0.0,
        cutscene_s: 0.0,
        tiles: Vec::new(),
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
        *actions_map.entry(w[1].action.clone()).or_default() += 1;
    }
    let mut actions: Vec<(String, usize)> = actions_map.into_iter().collect();
    actions.sort_by(|a, b| b.1.cmp(&a.1));
    TraceSummaryResponse {
        samples: samples.len(),
        duration_s,
        avg_speed: speed_sum / samples.len().max(1) as f32,
        slow_pct: if duration_s > 0.05 { 100.0 * slow_s / duration_s } else { 0.0 },
        actions,
        speed_buckets_s: buckets,
        aiming_s,
        close_block_s,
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

fn send_scan(scan: u16, down: bool) {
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

fn key_to_scancode(k: &str) -> Option<u16> {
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

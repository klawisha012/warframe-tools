//! Slim agent CLI `wf-dev` for live `warframe-tas` control, benchmarking, and offline `Run Replay` analysis.

pub use wf_proto as dev_proto;
pub use wf_replay::{map_render, replay, scene};
pub mod geometry {
    pub use wf_spatial::physx::*;
}
pub mod nav {
    pub use wf_spatial::navmesh::*;
    pub use wf_spatial::off_mesh::*;
}

const DEFAULT_TAS_PORT: u16 = 17845;

use dev_proto::*;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

fn usage_text() -> String {
    format!(
        "wf-dev — CLI для анализа и тюнинга warframe-tas (127.0.0.1:{DEFAULT_TAS_PORT})\n\
         \n\
         Глобальные флаги: [--port N] [--json]\n\
         \n\
         Команды:\n\
           ping                                          Проверка связи с сервером\n\
           state                                         Полное состояние (позиция, скорость, сценарий, walk, лучи, маршрут)\n\
           route [--audit]                               Детали маршрута (`--audit`: пробои стен, порталы, зазоры)\n\
           world                                         Живые Dynamic Obstacles, Interactive Barriers, Clearance Field, Ballistic/Camera\n\
           objects [--filter S] [--category C] [--limit N]  Живые объекты/маркеры с достижимостью по навмешу\n\
           raycast x0 y0 z0 x1 y1 z1 [--layer collision|view]  Произвольный луч PhysX\n\
           screenshot [--crop full|minimap|center|hud] [--max-w 960] [--quality 75]\n\
           map [--radius 35] [--size 512] [--north] [--clearance]  2D-рентген PNG (+ динамика, порталы, опц. Clearance Field)\n\
           trace start [--keep] | stop | report | summary | events [--kind K] [--limit N] | samples [--event ID] [--window S] [--limit N] | strip [--event ID]\n\
           tune get | set [key=val...] [--rotations N] [--hack-mode auto|cipher|manual] [--bounty-tier 1..5] | reset | list | save <NAME> | load <NAME>\n\
           ctrl [--walk on|off] [--parkour on|off] [--sprint on|off] [--aim on|off] [--autofire on|off] [--primary on|off] [--secondary on|off] [--melee on|off] [--radar on|off]\n\
                [--scenario auto|capture|exterminate|off] [--profile NAME] [--rotations N] [--hack-mode auto|cipher|manual] [--bounty-tier 1..5] [--clear-avoid] [--clear-visited]\n\
           input key <K> [--hold MS] | click <nx> <ny> [--right] [--double] | move <nx> <ny> | type <TEXT>\n\
           mission list | save <NAME> <STEP...> | set [--rotations N] [--hack-mode auto|cipher|manual] [--bounty-tier 1..5]\n\
                   launch <NAME> [--wait SEC] [--rotations N] [--hack-mode auto|cipher|manual] [--bounty-tier 1..5] | abort [--timeout SEC] | restart <NAME> [--wait SEC] [--rotations N] [--hack-mode ...] [--bounty-tier ...] | wait [--timeout SEC]\n\
           run --duration SEC [--parkour on|off] [--sprint on|off] [--aim on|off] [--autofire on|off] [--scenario S] [--profile NAME] [--rotations N] [--hack-mode auto|cipher|manual] [--bounty-tier 1..5] [--auto-dump on|off]\n\
           bench <MISSION> [--runs N] [--duration SEC] [--parkour on|off] [--sprint on|off] [--aim on|off] [--autofire on|off] [--profile NAME] [--rotations N] [--hack-mode auto|cipher|manual] [--bounty-tier 1..5]\n\
           compare [MISSION]                             Сравнение последнего прогона в runs.jsonl с лучшим/предыдущим\n\
           replay list | report <ID|last> | hotspots <ID|last> | slice <ID|last> (--t A..B | --hotspot N) [--map]\n\
           replay diff <A> <B> | batch [--last N] [--mission M] [--anomaly] [--since-rev REV] | pin <ID> | unpin <ID> | open [ID]\n\
           tiles list | inspect <ID> | mark-avoid [ID] [x y z] [--radius R] | clear-avoid [ID] | stats\n\
           reload [--build] [--regress] [--timeout SEC]  Пересборка, регрессия, перезапуск (--minimized) и ожидание attach\n\
           cancel                                        Экстренная остановка активного run и walk"
    )
}

fn usage() {
    eprintln!("{}", usage_text());
}

fn http_call(port: u16, method: &str, path: &str, body: Option<&str>, timeout_s: u64) -> Result<(u16, String), String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .map_err(|e| format!("не удалось подключиться к warframe-tas на 127.0.0.1:{port} ({e}); убедись, что warframe-tas запущен"))?;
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

fn parse_bool(s: &str) -> Result<bool, String> {
    match s.to_ascii_lowercase().as_str() {
        "1" | "true" | "on" | "yes" => Ok(true),
        "0" | "false" | "off" | "no" => Ok(false),
        _ => Err(format!("ожидалось on/off или true/false, получено '{s}'")),
    }
}

fn parse_rotations_arg(s: &str) -> Result<u32, String> {
    let n: u32 = s
        .parse()
        .map_err(|_| format!("ожидалось целое число ротаций >= 1, получено '{s}'"))?;
    if !(1..=99).contains(&n) {
        return Err(format!(
            "число ротаций должно быть в диапазоне 1..=99, получено {n}"
        ));
    }
    Ok(n)
}

fn parse_hack_mode_arg(s: &str) -> Result<&'static str, String> {
    match s.to_ascii_lowercase().as_str() {
        "auto" | "auto_cipher" | "autocipherwithfallback" => Ok("auto"),
        "cipher" | "cipher_only" | "cipheronly" => Ok("cipher"),
        "manual" | "manual_only" | "manualsolveronly" => Ok("manual"),
        _ => Err(format!(
            "ожидалось auto|cipher|manual для --hack-mode, получено '{s}'"
        )),
    }
}

fn parse_bounty_tier_arg(s: &str) -> Result<u8, String> {
    let tier: u8 = s
        .parse()
        .map_err(|_| format!("ожидался тир заказа 1..=5, получено '{s}'"))?;
    if !(1..=5).contains(&tier) {
        return Err(format!(
            "тир заказа должен быть в диапазоне 1..=5, получено {tier}"
        ));
    }
    Ok(tier)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct DirectorCliFlags {
    target_rotations: Option<u32>,
    hack_mode: Option<&'static str>,
    bounty_tier: Option<u8>,
}

impl DirectorCliFlags {
    fn apply_into(&self, patch: &mut serde_json::Map<String, serde_json::Value>) {
        if let Some(r) = self.target_rotations {
            patch.insert("target_rotations".to_owned(), serde_json::Value::from(r));
        }
        if let Some(hm) = self.hack_mode {
            patch.insert(
                "hack_mode".to_owned(),
                serde_json::Value::String(hm.to_owned()),
            );
        }
        if let Some(bt) = self.bounty_tier {
            patch.insert("bounty_tier".to_owned(), serde_json::Value::from(bt));
        }
    }

    fn to_tune_patch(&self) -> Option<serde_json::Map<String, serde_json::Value>> {
        if self.target_rotations.is_none() && self.hack_mode.is_none() && self.bounty_tier.is_none()
        {
            return None;
        }
        let mut patch = serde_json::Map::new();
        self.apply_into(&mut patch);
        Some(patch)
    }
}

fn extract_director_flags(args: &[String]) -> Result<(DirectorCliFlags, Vec<String>), String> {
    let mut flags = DirectorCliFlags::default();
    let mut rest = Vec::with_capacity(args.len());
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--rotations" {
            let v = args
                .get(i + 1)
                .ok_or("укажи число после --rotations <N>")?;
            flags.target_rotations = Some(parse_rotations_arg(v)?);
            i += 2;
        } else if let Some(v) = a.strip_prefix("--rotations=") {
            flags.target_rotations = Some(parse_rotations_arg(v)?);
            i += 1;
        } else if a == "--hack-mode" {
            let v = args
                .get(i + 1)
                .ok_or("укажи auto|cipher|manual после --hack-mode")?;
            flags.hack_mode = Some(parse_hack_mode_arg(v)?);
            i += 2;
        } else if let Some(v) = a.strip_prefix("--hack-mode=") {
            flags.hack_mode = Some(parse_hack_mode_arg(v)?);
            i += 1;
        } else if a == "--bounty-tier" {
            let v = args
                .get(i + 1)
                .ok_or("укажи тир 1..5 после --bounty-tier")?;
            flags.bounty_tier = Some(parse_bounty_tier_arg(v)?);
            i += 2;
        } else if let Some(v) = a.strip_prefix("--bounty-tier=") {
            flags.bounty_tier = Some(parse_bounty_tier_arg(v)?);
            i += 1;
        } else {
            rest.push(args[i].clone());
            i += 1;
        }
    }
    Ok((flags, rest))
}

fn build_tune_set_patch(
    args: &[String],
) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let (flags, rest) = extract_director_flags(args)?;
    let mut patch = serde_json::Map::new();
    for kv in &rest {
        let (k, v) = kv
            .split_once('=')
            .ok_or_else(|| format!("ожидалось key=val, получено '{kv}'"))?;
        let val = match k {
            "target_rotations" => serde_json::Value::from(parse_rotations_arg(v)?),
            "hack_mode" => serde_json::Value::String(parse_hack_mode_arg(v)?.to_owned()),
            "nav_mode" => {
                let norm = match v.to_ascii_lowercase().as_str() {
                    "macro" | "macro_corridor" | "macrocorridor" | "navmesh" => "macro_corridor",
                    "hud" | "hud_waypoint" | "hud_waypoint_local_3d" | "hudwaypointlocal3d" | "local3d" => {
                        "hud_waypoint_local_3d"
                    }
                    _ => {
                        return Err(format!(
                            "ожидалось macro_corridor|hud_waypoint_local_3d для nav_mode, получено '{v}'"
                        ))
                    }
                };
                serde_json::Value::String(norm.to_owned())
            }
            "bounty_tier" => serde_json::Value::from(parse_bounty_tier_arg(v)?),
            _ if v.eq_ignore_ascii_case("true") || v.eq_ignore_ascii_case("on") => {
                serde_json::Value::Bool(true)
            }
            _ if v.eq_ignore_ascii_case("false") || v.eq_ignore_ascii_case("off") => {
                serde_json::Value::Bool(false)
            }
            _ if v.parse::<i64>().is_ok() => serde_json::Value::from(v.parse::<i64>().unwrap()),
            _ if v.parse::<f64>().is_ok() => serde_json::Value::from(v.parse::<f64>().unwrap()),
            _ => serde_json::Value::String(v.to_owned()),
        };
        patch.insert(k.to_owned(), val);
    }
    flags.apply_into(&mut patch);
    if patch.is_empty() {
        return Err(
            "укажи хотя бы один параметр key=val или флаг (--rotations / --hack-mode / --bounty-tier)"
                .into(),
        );
    }
    Ok(patch)
}

fn send_tune_patch(
    port: u16,
    patch: &serde_json::Map<String, serde_json::Value>,
) -> Result<String, String> {
    let payload = serde_json::to_string(&serde_json::Value::Object(patch.clone())).unwrap();
    check(http_call(port, "POST", "/tune", Some(&payload), 5))
}

fn url_encode(s: &str) -> String {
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

#[allow(dead_code)]
fn apply_tune_kv(tp: &mut TuneParams, kv: &str) -> Result<(), String> {
    let (k, v) = kv.split_once('=').ok_or_else(|| format!("ожидалось key=val, получено '{kv}'"))?;
    let f = || v.parse::<f32>().map_err(|_| format!("число f32 для {k}: '{v}'"));
    let u = || v.parse::<u64>().map_err(|_| format!("число u64 для {k}: '{v}'"));
    match k {
        "lookahead_min" => tp.lookahead_min = f()?,
        "lookahead_max" => tp.lookahead_max = f()?,
        "bj_min" => tp.bj_min = f()?,
        "bj_double" => tp.bj_double = f()?,
        "bj_roll" => tp.bj_roll = f()?,
        "roll_min" => tp.roll_min = f()?,
        "bj_stop" => tp.bj_stop = f()?,
        "roll_stop" => tp.roll_stop = f()?,
        "look_up_flat" => tp.look_up_flat = f()?,
        "look_up_climb" => tp.look_up_climb = f()?,
        "bj_shoulder" => tp.bj_shoulder = f()?,
        "ceil_min_clear" => tp.ceil_min_clear = f()?,
        "avoid_radius" => tp.avoid_radius = f()?,
        "avoid_penalty" => tp.avoid_penalty = f()?,
        "backtrack_after_ms" => tp.backtrack_after_ms = u()?,
        "bj_every_ms" => tp.bj_every_ms = u()?,
        "roll_every_ms" => tp.roll_every_ms = u()?,
        "air_roll_after_ms" => tp.air_roll_after_ms = u()?,
        "double_after_ms" => tp.double_after_ms = u()?,
        "wall_strafe_gain" => tp.wall_strafe_gain = f()?,
        "muzzle_clear_m" => tp.muzzle_clear_m = f()?,
        "route_lock_drift" => tp.route_lock_drift = f()?,
        "route_lock_off_path" => tp.route_lock_off_path = f()?,
        "cam_omega" => tp.cam_omega = f()?,
        "cam_max_vel" => tp.cam_max_vel = f()?,
        "cam_max_accel" => tp.cam_max_accel = f()?,
        "cam_px_per_rad" => tp.cam_px_per_rad = f()?,
        "static_off_corridor_m" => tp.static_off_corridor_m = f()?,
        "dyn_target_drift_m" => tp.dyn_target_drift_m = f()?,
        "dyn_replan_ms" => tp.dyn_replan_ms = u()?,
        "arc_max_dist_m" => tp.arc_max_dist_m = f()?,
        "air_redirect_delay_ms" => tp.air_redirect_delay_ms = u()?,
        "door_wait_gap_m" => tp.door_wait_gap_m = f()?,
        _ => return Err(format!("неизвестный параметр tune: '{k}'")),
    }
    Ok(())
}

fn format_hud_waypoint(wp: &HudWaypointTelemetry) -> String {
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

fn print_report(r: &TraceReport) {
    println!(
        "Отчёт ({:.1} с, {} проб, recording={}): дистанция {:.1} м · ср. {:.1} м/с (макс {:.1}) · земля {:.0}% · без маршрута {:.0}% · застревание {:.1} с · возврат {:.1} с",
        r.duration_s, r.samples, r.recording, r.distance_m, r.avg_speed, r.max_speed,
        r.grounded_pct, r.no_route_pct, r.stuck_s, r.backtrack_s
    );
    if let Some(ref wp) = r.hud_waypoint {
        println!("{}", format_hud_waypoint(wp));
    }
    let c = &r.counters;
    println!(
        "Паркур: BJ={} · DJ={} · AirRoll={} · Roll={} · AirRedirect={} · Jump={} · Buff={} · Sling={} | Инциденты: wall_hits={} · stuck={} · backtracks={} · route_refreshes={}",
        c.bullet_jumps, c.double_jumps, c.air_rolls, c.ground_rolls, c.air_redirects, c.jumps, c.speed_buffs, c.void_slings,
        c.wall_hits, c.stuck_events, c.backtracks, c.route_refreshes
    );
    let tl = &r.time_loss;
    println!(
        "Чистая скорость: {:.1} м/с (без кнелинга [X] {:.1}с и катсцены {:.1}с)",
        r.net_speed, r.kneel_s, r.cutscene_s
    );
    if !r.tiles.is_empty() {
        let mut slow: Vec<&TileSpeed> = r.tiles.iter().filter(|t| t.duration_s >= 1.0).collect();
        slow.sort_by(|a, b| a.avg_speed.total_cmp(&b.avg_speed));
        let line: Vec<String> = slow.iter().take(5)
            .map(|t| format!("{}… {:.1}с {:.1}м/с земля {:.0}%", &t.tile_id[..t.tile_id.len().min(8)], t.duration_s, t.avg_speed, t.grounded_pct))
            .collect();
        println!("Медленные тайлы: {}", line.join(" · "));
    }
    println!(
        "Потери времени: slow(<4м/с)={:.1}с · close_block={:.1}с · aiming={:.1}с · backtrack={:.1}с · no_route={:.1}с · refreshes={}",
        tl.slow_s, tl.close_block_s, tl.aiming_s, tl.backtrack_s, tl.no_route_s, tl.route_refreshes
    );
    if !r.phases.is_empty() {
        println!("Фазы:");
        for ph in &r.phases {
            println!(
                "  {:<24} {:5.1}с · {:6.1}м · {:4.1}м/с · wh={} bt={} st={}",
                ph.phase, ph.duration_s, ph.distance_m, ph.avg_speed, ph.wall_hits, ph.backtracks, ph.stuck_events
            );
        }
    }
    if !r.hotspots.is_empty() {
        println!("Топ дыр времени:");
        for (idx, h) in r.hotspots.iter().enumerate() {
            println!(
                "  #{}: -{:.1}с [{}] pos=({:.1},{:.1},{:.1}) ts={}..{}",
                idx + 1, h.lost_s, h.dominant_reason, h.pos[0], h.pos[1], h.pos[2], h.ts_start_ms, h.ts_end_ms
            );
        }
    }
    if !r.events_by_kind.is_empty() {
        let summary: Vec<String> = r.events_by_kind.iter().map(|(k, v)| format!("{k}={v}")).collect();
        println!("События: {}", summary.join(", "));
    }
    for e in r.recent_events.iter().take(8) {
        println!(
            "  #{} [{}] pos=({:.1},{:.1},{:.1}) spd={:.1} act={} phase={} frames={} | {}",
            e.id, e.kind, e.player[0], e.player[1], e.player[2], e.speed, e.action, e.phase, e.has_frames, e.detail
        );
    }
}

fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.is_empty() || raw.iter().any(|a| a == "-h" || a == "--help") {
        usage();
        return;
    }
    let mut explicit_port: Option<u16> = std::env::var("WF_DEV_PORT").ok().and_then(|s| s.parse().ok());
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

fn check(resp: Result<(u16, String), String>) -> Result<String, String> {
    let (code, body) = resp?;
    if code >= 200 && code < 300 {
        Ok(body)
    } else {
        Err(format!("HTTP {code}: {body}"))
    }
}

fn run_cmd(port: u16, json_mode: bool, args: &[String]) -> Result<(), String> {
    match args[0].as_str() {
        "ping" => {
            let body = check(http_call(port, "GET", "/ping", None, 5))?;
            if json_mode { println!("{body}"); return Ok(()); }
            let p: PingResponse = serde_json::from_str(&body).map_err(|e| e.to_string())?;
            println!("OK v{} port={} attached={} err='{}'", p.version, p.port, p.attached, p.error);
        }
        "replay" => {
            handle_replay_cmd(&args[1..], json_mode)?;
            return Ok(());
        }
        "state" => {
            let body = check(http_call(port, "GET", "/state", None, 5))?;
            if json_mode { println!("{body}"); return Ok(()); }
            let s: StateResponse = serde_json::from_str(&body).map_err(|e| e.to_string())?;
            println!(
                "attached={} focused={} player=({:.1},{:.1},{:.1}) spd={:.1} vy={:.1} ground={} nav={} coll={} view={}",
                s.attached, s.focused, s.player[0], s.player[1], s.player[2], s.speed, s.vy, s.grounded,
                s.counts.nav_tris, s.counts.coll_shapes, s.counts.view_shapes
            );
            println!(
                "scenario: mode={} active={:?} phase='{}' | objs={} enemies={} objectives={} exits={}",
                s.scenario.mode, s.scenario.active, s.scenario.phase,
                s.counts.objects, s.counts.enemies, s.counts.objectives, s.counts.exits
            );
            println!(
                "route: mode={} gen={} reason='{}' clips={} stops={} first={:.1}m total={:.1}m jumps={} unreachable={} off_mesh={} label={:?}",
                s.route.mode, s.route.generation, s.route.rebuild_reason, s.route.wall_clips,
                s.route.stops, s.route.first_m, s.route.total_m, s.route.jumps,
                s.route.unreachable, s.route.player_off_mesh, s.route.label
            );
            println!(
                "walk: on={} parkour={} act='{}' bt={} stuck={}ms BJ={:.1}m Roll={:.1}m ceil_ok={} arc_ok={} ceil_above={} wall_air={} aligned={} cam_v={:.1} cam_a={:.0} avoid_zones={} | tile={} leg={} ang={:+.0}° bj_rej='{}' aim_rej='{}'",
                s.walk.on, s.walk.parkour, s.walk.action, s.walk.backtracking, s.walk.stuck_ms,
                s.walk.bj_clear, s.walk.roll_clear, s.walk.ceil_ok, s.walk.arc_ok, s.walk.ceil_above,
                s.walk.wall_ahead_air, s.walk.aligned, s.walk.cam_vel, s.walk.cam_accel, s.walk.avoid_zones.len(),
                s.walk.tile_id, s.walk.leg_idx, s.walk.goal_angle_deg, s.walk.bj_reject, s.walk.aim_reject
            );
            if let Some(ref wp) = s.hud_waypoint {
                println!("{}", format_hud_waypoint(wp));
            }
        }
        "route" => {
            let audit = args.iter().any(|a| a == "--audit");
            let path = if audit { "/route?audit=1" } else { "/route" };
            let body = check(http_call(port, "GET", path, None, 10))?;
            if json_mode { println!("{body}"); return Ok(()); }
            let r: RouteResponse = serde_json::from_str(&body).map_err(|e| e.to_string())?;
            println!(
                "Маршрут [{} gen={} reason='{}' clips={}]: stops={} first={:.1}m total={:.1}m jumps={} unreachable={} label={:?}",
                r.summary.mode, r.summary.generation, r.summary.rebuild_reason, r.summary.wall_clips,
                r.summary.stops, r.summary.first_m, r.summary.total_m, r.summary.jumps, r.summary.unreachable, r.summary.label
            );
            if let Some(au) = r.audit {
                println!(
                    "Аудит коридора: checked={} · wall_clips={} · ballistic_links={} · pruned_edges={} · exit_portal_y={:?} · clearance min={:?}m avg={:?}m",
                    au.checked_segments, au.wall_clips.len(), au.ballistic_links.len(), au.pruned_edges,
                    au.exit_portal_y.map(|v| (v * 10.0).round() / 10.0),
                    au.min_clearance_m.map(|v| (v * 100.0).round() / 100.0),
                    au.avg_clearance_m.map(|v| (v * 100.0).round() / 100.0),
                );
                for c in &au.wall_clips {
                    println!(
                        "  [CLIP seg={}] ({:.1},{:.1},{:.1}) -> ({:.1},{:.1},{:.1}) hit@{:.2} ({:.1},{:.1},{:.1})",
                        c.seg_idx, c.from[0], c.from[1], c.from[2], c.to[0], c.to[1], c.to[2],
                        c.hit_t, c.hit_pos[0], c.hit_pos[1], c.hit_pos[2]
                    );
                }
                for b in &au.ballistic_links {
                    println!(
                        "  [PARKOUR seg={}] {} ({:.1},{:.1},{:.1}) -> ({:.1},{:.1},{:.1}) dy={:+.1}m pitch={:+.0}deg t={:.2}s",
                        b.seg_idx, b.maneuver,
                        b.takeoff[0], b.takeoff[1], b.takeoff[2],
                        b.landing[0], b.landing[1], b.landing[2],
                        b.dy, b.launch_pitch_deg, b.flight_time_s
                    );
                }
            }
            for (i, pt) in r.first_leg_pts.iter().enumerate() {
                let jmp = r.first_leg_jumps.get(i).copied().unwrap_or(false);
                println!("  [{i:02}] ({:.1}, {:.1}, {:.1}){}", pt[0], pt[1], pt[2], if jmp { "  [JUMP]" } else { "" });
            }
        }
        "world" => {
            let body = check(http_call(port, "GET", "/world", None, 5))?;
            if json_mode { println!("{body}"); return Ok(()); }
            let w: WorldSnapshotResponse = serde_json::from_str(&body).map_err(|e| e.to_string())?;
            let warm = w.clearance_tiles.iter().filter(|t| t.warm).count();
            println!(
                "Мир: player=({:.1},{:.1},{:.1}) route=[{} gen={}] | Ballistic vh={:.1} vv={:.1} g={:.1} | Cam vel=({:+.2},{:+.2}) crit={} handoff={}",
                w.player[0], w.player[1], w.player[2], w.route_mode, w.route_gen,
                w.ballistic.bj_vh, w.ballistic.bj_vv, w.ballistic.gravity,
                w.camera.vel_yaw, w.camera.vel_pitch, w.camera.critical_active, w.camera.handoff_active
            );
            println!("Clearance Field: {warm}/{} активных тайлов в кэше", w.clearance_tiles.len());
            println!(
                "PhysX Surface Graph: {}/{} тайлов (в сборке: {}) · узлов={} · 3D-перелётов={} · Respawn Pits={}",
                w.surface_tiles_cached, w.surface_tiles_total, w.surface_tiles_building,
                w.physx_surfaces, w.air_bridges, w.respawn_pits
            );
            println!("Dynamic Obstacles ({}):", w.dynamic_obstacles.len());
            for o in w.dynamic_obstacles.iter().take(15) {
                println!(
                    "  d={:4.1}m {:14} lo=({:.1},{:.1},{:.1}) hi=({:.1},{:.1},{:.1})",
                    o.dist_m, o.kind, o.lo[0], o.lo[1], o.lo[2], o.hi[0], o.hi[1], o.hi[2]
                );
            }
            if !w.interactive_barriers.is_empty() {
                println!("Interactive Barriers ({}):", w.interactive_barriers.len());
                for b in w.interactive_barriers.iter().take(10) {
                    println!("  d={:4.1}m {:18} pos=({:.1},{:.1},{:.1})", b.dist_m, b.kind, b.pos[0], b.pos[1], b.pos[2]);
                }
            }
        }
        "objects" => {
            let (mut filter, mut category, mut limit) = (String::new(), String::new(), 25usize);
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--filter" if i + 1 < args.len() => { filter = args[i + 1].clone(); i += 2; }
                    "--category" if i + 1 < args.len() => { category = args[i + 1].clone(); i += 2; }
                    "--limit" if i + 1 < args.len() => { limit = args[i + 1].parse().unwrap_or(25); i += 2; }
                    _ => i += 1,
                }
            }
            let path = format!("/objects?filter={}&category={}&limit={limit}", url_encode(&filter), url_encode(&category));
            let body = check(http_call(port, "GET", &path, None, 10))?;
            if json_mode { println!("{body}"); return Ok(()); }
            let o: ObjectsResponse = serde_json::from_str(&body).map_err(|e| e.to_string())?;
            println!("Объектов найдено: {} (показано {})", o.total_matched, o.items.len());
            for it in o.items {
                println!(
                    "  d={:5.1}m dy={:+5.1}m mesh={} reach={} cost={:?} cats={:?} | {}",
                    it.distance, it.dy, it.on_navmesh, it.reachable, it.path_cost.map(|c| (c * 10.0).round() / 10.0), it.categories, it.kind
                );
            }
        }
        "raycast" => {
            if args.len() < 7 { return Err("usage: wf-dev raycast x0 y0 z0 x1 y1 z1 [--layer collision|view]".into()); }
            let n = |idx: usize| args[idx].parse::<f32>().map_err(|_| format!("число в позиции {idx}"));
            let mut layer = "collision".to_owned();
            let mut i = 7;
            while i < args.len() {
                if args[i] == "--layer" && i + 1 < args.len() { layer = args[i + 1].clone(); i += 2; } else { i += 1; }
            }
            let req = RaycastRequest { from: [n(1)?, n(2)?, n(3)?], to: [n(4)?, n(5)?, n(6)?], layer };
            let payload = serde_json::to_string(&req).unwrap();
            let body = check(http_call(port, "POST", "/raycast", Some(&payload), 5))?;
            println!("{body}");
        }
        "screenshot" => {
            let (mut crop, mut max_w, mut quality) = ("full".to_owned(), 960u32, 75u8);
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--crop" if i + 1 < args.len() => { crop = args[i + 1].clone(); i += 2; }
                    "--max-w" if i + 1 < args.len() => { max_w = args[i + 1].parse().unwrap_or(960); i += 2; }
                    "--quality" if i + 1 < args.len() => { quality = args[i + 1].parse().unwrap_or(75); i += 2; }
                    _ => i += 1,
                }
            }
            let path = format!("/screenshot?crop={}&max_w={max_w}&quality={quality}", url_encode(&crop));
            let body = check(http_call(port, "POST", &path, None, 10))?;
            if json_mode { println!("{body}"); return Ok(()); }
            let r: ScreenshotResponse = serde_json::from_str(&body).map_err(|e| e.to_string())?;
            println!("{} ({}x{}, {} КБ, crop={}, act='{}', phase='{}')", r.path, r.width, r.height, r.bytes / 1024, r.crop, r.action, r.phase);
        }
        "map" => {
            let (mut radius, mut size, mut north, mut clearance) = (35.0f32, 512u32, false, false);
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--radius" if i + 1 < args.len() => { radius = args[i + 1].parse().unwrap_or(35.0); i += 2; }
                    "--size" if i + 1 < args.len() => { size = args[i + 1].parse().unwrap_or(512); i += 2; }
                    "--north" => { north = true; i += 1; }
                    "--clearance" => { clearance = true; i += 1; }
                    _ => i += 1,
                }
            }
            let path = format!("/map?radius={radius}&size={size}&north={}&clearance={}", if north { 1 } else { 0 }, if clearance { 1 } else { 0 });
            let body = check(http_call(port, "POST", &path, None, 10))?;
            if json_mode { println!("{body}"); return Ok(()); }
            let r: MapResponse = serde_json::from_str(&body).map_err(|e| e.to_string())?;
            println!("{} ({}x{}, r={}м, act='{}', phase='{}')", r.path, r.width, r.height, r.radius_m, r.action, r.phase);
        }
        "trace" => {
            let sub = args.get(1).map(String::as_str).unwrap_or("report");
            match sub {
                "start" => {
                    let keep = args.iter().any(|a| a == "--keep");
                    let body = check(http_call(port, "POST", if keep { "/trace/start?clear=0" } else { "/trace/start?clear=1" }, None, 5))?;
                    println!("{body}");
                }
                "stop" => {
                    let body = check(http_call(port, "POST", "/trace/stop", None, 5))?;
                    if json_mode { println!("{body}"); return Ok(()); }
                    let r: TraceReport = serde_json::from_str(&body).map_err(|e| e.to_string())?;
                    print_report(&r);
                }
                "report" => {
                    let body = check(http_call(port, "GET", "/trace/report", None, 5))?;
                    if json_mode { println!("{body}"); return Ok(()); }
                    let r: TraceReport = serde_json::from_str(&body).map_err(|e| e.to_string())?;
                    print_report(&r);
                }
                "summary" => {
                    let body = check(http_call(port, "GET", "/trace/summary", None, 5))?;
                    if json_mode { println!("{body}"); return Ok(()); }
                    let s: TraceSummaryResponse = serde_json::from_str(&body).map_err(|e| e.to_string())?;
                    println!(
                        "Сводка трассы ({} проб, {:.1} с): ср. {:.1} м/с · slow={:.1}% · door_wait={:.1}с · aiming={:.1}с · close_block={:.1}с · rebuilds={} · wall_clips={}",
                        s.samples, s.duration_s, s.avg_speed, s.slow_pct, s.door_wait_s, s.aiming_s, s.close_block_s, s.route_rebuilds, s.wall_clips_seen
                    );
                    println!(
                        "Камера (Camera Arbiter): vel p50={:.2} p95={:.2} rad/s · accel p50={:.1} p95={:.1} max={:.1} rad/s²",
                        s.cam_vel_p50, s.cam_vel_p95, s.cam_accel_p50, s.cam_accel_p95, s.cam_accel_max
                    );
                    if let Some(ref wp) = s.hud_waypoint {
                        println!("{}", format_hud_waypoint(wp));
                    }
                    let fmt_hist = |v: &[(String, usize)]| v.iter().take(6).map(|(k, c)| format!("{k}={c}")).collect::<Vec<_>>().join(", ");
                    if !s.bj_rejects.is_empty() { println!("  bj_reject: {}", fmt_hist(&s.bj_rejects)); }
                    if !s.aim_rejects.is_empty() { println!("  aim_reject: {}", fmt_hist(&s.aim_rejects)); }
                    if !s.actions.is_empty() { println!("  actions: {}", fmt_hist(&s.actions)); }
                    if !s.rebuild_reasons.is_empty() { println!("  rebuilds: {}", fmt_hist(&s.rebuild_reasons)); }
                    let b = s.speed_buckets_s;
                    if b.iter().sum::<f32>() > 0.1 {
                        println!("  speed_s: <4={:.1}s | 4..9={:.1}s | 9..15={:.1}s | 15..22={:.1}s | >=22={:.1}s", b[0], b[1], b[2], b[3], b[4]);
                    }
                    if !s.slow_breakdown.is_empty() {
                        let sb = s.slow_breakdown.iter().take(8).map(|(k, sec)| format!("{k}={sec:.1}s")).collect::<Vec<_>>().join(", ");
                        println!("  slow_breakdown: {sb}");
                    }
                }
                "events" => {
                    let (mut kind, mut limit) = (String::new(), 30usize);
                    let mut i = 2;
                    while i < args.len() {
                        match args[i].as_str() {
                            "--kind" if i + 1 < args.len() => { kind = args[i + 1].clone(); i += 2; }
                            "--limit" if i + 1 < args.len() => { limit = args[i + 1].parse().unwrap_or(30); i += 2; }
                            _ => i += 1,
                        }
                    }
                    let path = format!("/trace/events?kind={}&limit={limit}", url_encode(&kind));
                    let body = check(http_call(port, "GET", &path, None, 5))?;
                    if json_mode { println!("{body}"); return Ok(()); }
                    let evs: Vec<TraceEvent> = serde_json::from_str(&body).map_err(|e| e.to_string())?;
                    for e in evs {
                        println!("#{} [{}] spd={:.1} act={} phase={} frames={} | {}", e.id, e.kind, e.speed, e.action, e.phase, e.has_frames, e.detail);
                    }
                }
                "samples" => {
                    let (mut ev_id, mut ts_ms, mut window_s, mut limit) = (None::<u64>, None::<u64>, 4.0f32, 120usize);
                    let mut i = 2;
                    while i < args.len() {
                        match args[i].as_str() {
                            "--event" | "--around" if i + 1 < args.len() => { ev_id = args[i + 1].parse().ok(); i += 2; }
                            "--ts" if i + 1 < args.len() => { ts_ms = args[i + 1].parse().ok(); i += 2; }
                            "--window" if i + 1 < args.len() => { window_s = args[i + 1].trim_end_matches('s').parse().unwrap_or(4.0); i += 2; }
                            "--limit" if i + 1 < args.len() => { limit = args[i + 1].parse().unwrap_or(120); i += 2; }
                            _ => i += 1,
                        }
                    }
                    let mut q = vec![format!("window={window_s}"), format!("limit={limit}")];
                    if let Some(id) = ev_id { q.push(format!("event={id}")); }
                    if let Some(ts) = ts_ms { q.push(format!("ts={ts}")); }
                    let path = format!("/trace/samples?{}", q.join("&"));
                    let body = check(http_call(port, "GET", &path, None, 5))?;
                    if json_mode { println!("{body}"); return Ok(()); }
                    let r: TraceSamplesResponse = serde_json::from_str(&body).map_err(|e| e.to_string())?;
                    println!("Сэмплы: {} из {} (center_ts={:?})", r.items.len(), r.total_samples, r.center_ts_ms);
                    for s in r.items {
                        let ks: String = ['W','A','S','D','^'].iter().zip(s.keys).map(|(c, on)| if on { *c } else { '.' }).collect();
                        println!(
                            "  {:5.2}s pos=({:6.1},{:5.1},{:6.1}) spd={:4.1} g={} cb={} aim={} bj={:4.1} rl={:4.1} ang={:+4.0}° leg={} [{ks}] {} | bj={} aim={} tile={} | {}",
                            s.t_s, s.player[0], s.player[1], s.player[2], s.speed,
                            s.grounded as u8, s.close_block as u8, s.aiming as u8, s.bj_clear, s.roll_clear,
                            s.goal_angle_deg, s.leg_idx, s.action, s.bj_reject, s.aim_reject,
                            &s.tile_id[..s.tile_id.len().min(8)], s.phase
                        );
                    }
                }
                "strip" => {
                    let mut eid: Option<u64> = None;
                    let mut i = 2;
                    while i < args.len() {
                        if args[i] == "--event" && i + 1 < args.len() { eid = args[i + 1].parse().ok(); i += 2; } else { i += 1; }
                    }
                    let path = match eid { Some(id) => format!("/trace/strip?event_id={id}"), None => "/trace/strip".into() };
                    let body = check(http_call(port, "POST", &path, None, 10))?;
                    if json_mode { println!("{body}"); return Ok(()); }
                    let r: StripResponse = serde_json::from_str(&body).map_err(|e| e.to_string())?;
                    println!("{} (event #{} [{}], {} кадра, {}x{}, {} КБ)", r.path, r.event_id, r.kind, r.frames, r.width, r.height, r.bytes / 1024);
                }
                _ => return Err(format!("неизвестная подкоманда trace: {sub}")),
            }
        }
        "tune" => {
            let sub = args.get(1).map(String::as_str).unwrap_or("get");
            match sub {
                "get" => {
                    let body = check(http_call(port, "GET", "/tune", None, 5))?;
                    println!("{body}");
                }
                "reset" => {
                    let body = check(http_call(port, "POST", "/tune/reset", None, 5))?;
                    println!("{body}");
                }
                "set" => {
                    let patch = build_tune_set_patch(&args[2..])?;
                    let body = send_tune_patch(port, &patch)?;
                    println!("{body}");
                }
                s if s.starts_with("--") => {
                    let patch = build_tune_set_patch(&args[1..])?;
                    let body = send_tune_patch(port, &patch)?;
                    println!("{body}");
                }
                "list" => {
                    let map = load_tune_presets_dyn(&tune_presets_file());
                    if json_mode { println!("{}", serde_json::to_string(&map).unwrap()); return Ok(()); }
                    if map.is_empty() { println!("Сохранённых пресетов tune нет"); }
                    for k in map.keys() { println!("  {k}"); }
                }
                "save" => {
                    let name = args.get(2).ok_or("usage: wf-dev tune save <name>")?.to_ascii_lowercase();
                    let cur = check(http_call(port, "GET", "/tune", None, 5))?;
                    let tp: serde_json::Value = serde_json::from_str(&cur).map_err(|e| e.to_string())?;
                    let path = tune_presets_file();
                    let mut map = load_tune_presets_dyn(&path);
                    map.insert(name.clone(), tp);
                    save_tune_presets_dyn(&path, &map)?;
                    println!("Пресет tune '{name}' сохранён в {}", path.display());
                }
                "load" => {
                    let name = args.get(2).ok_or("usage: wf-dev tune load <name>")?.to_ascii_lowercase();
                    let map = load_tune_presets_dyn(&tune_presets_file());
                    let tp = map.get(&name).ok_or_else(|| format!("пресет tune '{name}' не найден"))?;
                    let payload = serde_json::to_string(tp).unwrap();
                    let body = check(http_call(port, "POST", "/tune", Some(&payload), 5))?;
                    println!("{body}");
                }
                _ => return Err(format!("неизвестная подкоманда tune: {sub}")),
            }
        }
        "ctrl" => {
            let (dir_flags, rest) = extract_director_flags(&args[1..])?;
            let mut req = CtrlRequest::default();
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--walk" if i + 1 < rest.len() => { req.walk = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--parkour" if i + 1 < rest.len() => { req.parkour = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--sprint" if i + 1 < rest.len() => { req.sprint = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--aim" if i + 1 < rest.len() => { req.aim = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--autofire" if i + 1 < rest.len() => { req.autofire = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--primary" if i + 1 < rest.len() => { req.allow_primary = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--secondary" if i + 1 < rest.len() => { req.allow_secondary = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--melee" if i + 1 < rest.len() => { req.allow_melee = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--radar" if i + 1 < rest.len() => { req.radar = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--scenario" if i + 1 < rest.len() => { req.scenario = Some(rest[i + 1].clone()); i += 2; }
                    "--profile" if i + 1 < rest.len() => { req.profile = Some(rest[i + 1].clone()); i += 2; }
                    "--clear-avoid" => { req.clear_avoid = Some(true); i += 1; }
                    "--clear-visited" => { req.clear_visited = Some(true); i += 1; }
                    other => return Err(format!("неизвестный флаг ctrl: {other}")),
                }
            }
            if let Some(patch) = dir_flags.to_tune_patch() {
                send_tune_patch(port, &patch)?;
            }
            let payload = serde_json::to_string(&req).unwrap();
            let body = check(http_call(port, "POST", "/ctrl", Some(&payload), 5))?;
            if json_mode { println!("{body}"); return Ok(()); }
            let s: StateResponse = serde_json::from_str(&body).map_err(|e| e.to_string())?;
            println!(
                "OK: walk={} parkour={} sprint={} aim={} autofire={} loadout=[P:{} S:{} M:{}] radar={} scenario={}",
                s.walk.on, s.walk.parkour, s.walk.sprint, s.aim_on, s.autofire_on,
                s.loadout.primary, s.loadout.secondary, s.loadout.melee,
                s.radar_on, s.scenario.mode
            );
        }
        "run" => {
            let (dir_flags, rest) = extract_director_flags(&args[1..])?;
            let mut req = RunRequest { duration_s: 15.0, auto_dump: true, ..RunRequest::default() };
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--duration" if i + 1 < rest.len() => {
                        let s = rest[i + 1].trim_end_matches('s');
                        req.duration_s = s.parse().map_err(|_| format!("некорректная длительность: {}", rest[i + 1]))?;
                        i += 2;
                    }
                    "--parkour" if i + 1 < rest.len() => { req.parkour = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--sprint" if i + 1 < rest.len() => { req.sprint = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--aim" if i + 1 < rest.len() => { req.aim = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--autofire" if i + 1 < rest.len() => { req.autofire = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--primary" if i + 1 < rest.len() => { req.allow_primary = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--secondary" if i + 1 < rest.len() => { req.allow_secondary = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--melee" if i + 1 < rest.len() => { req.allow_melee = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--scenario" if i + 1 < rest.len() => { req.scenario = Some(rest[i + 1].clone()); i += 2; }
                    "--profile" if i + 1 < rest.len() => { req.profile = Some(rest[i + 1].clone()); i += 2; }
                    "--auto-dump" if i + 1 < rest.len() => { req.auto_dump = parse_bool(&rest[i + 1])?; i += 2; }
                    other => return Err(format!("неизвестный флаг run: {other}")),
                }
            }
            if let Some(patch) = dir_flags.to_tune_patch() {
                send_tune_patch(port, &patch)?;
            }
            let payload = serde_json::to_string(&req).unwrap();
            let timeout = (req.duration_s.ceil() as u64).saturating_add(15);
            let body = check(http_call(port, "POST", "/run", Some(&payload), timeout))?;
            if json_mode { println!("{body}"); return Ok(()); }
            let r: RunResponse = serde_json::from_str(&body).map_err(|e| e.to_string())?;
            println!("Прогон завершён (причина: {})", r.stop_reason);
            print_report(&r.report);
        }
        "cancel" => {
            let body = check(http_call(port, "POST", "/run/cancel", None, 5))?;
            println!("{body}");
        }
        "input" => {
            let sub = args.get(1).map(String::as_str).ok_or("usage: wf-dev input key|click|move|type ...")?;
            let req = match sub {
                "key" => {
                    let key = args.get(2).ok_or("укажи клавишу")?.clone();
                    let mut hold_ms = 55u64;
                    let mut i = 3;
                    while i < args.len() {
                        if args[i] == "--hold" && i + 1 < args.len() { hold_ms = args[i + 1].parse().unwrap_or(55); i += 2; } else { i += 1; }
                    }
                    InputRequest::Key { key, hold_ms }
                }
                "click" => {
                    let nx: f32 = args.get(2).ok_or("nx")?.parse().map_err(|_| "nx: float 0..1")?;
                    let ny: f32 = args.get(3).ok_or("ny")?.parse().map_err(|_| "ny: float 0..1")?;
                    let right = args.iter().any(|a| a == "--right");
                    let double = args.iter().any(|a| a == "--double");
                    InputRequest::Click { nx, ny, right, double }
                }
                "move" => {
                    let nx: f32 = args.get(2).ok_or("nx")?.parse().map_err(|_| "nx: float 0..1")?;
                    let ny: f32 = args.get(3).ok_or("ny")?.parse().map_err(|_| "ny: float 0..1")?;
                    InputRequest::Move { nx, ny }
                }
                "type" => {
                    let text = args.get(2..).map(|s| s.join(" ")).unwrap_or_default();
                    InputRequest::Type { text }
                }
                _ => return Err(format!("неизвестная подкоманда input: {sub}")),
            };
            let payload = serde_json::to_string(&req).unwrap();
            let body = check(http_call(port, "POST", "/input", Some(&payload), 10))?;
            println!("{body}");
        }
        "mission" => {
            let sub = args.get(1).map(String::as_str).unwrap_or("list");
            let path = missions_file();
            match sub {
                "list" => {
                    let map = load_missions(&path);
                    if json_mode { println!("{}", serde_json::to_string(&map).unwrap()); return Ok(()); }
                    if map.is_empty() { println!("Сохранённых рецептов миссий нет ({})", path.display()); }
                    for (k, steps) in map { println!("  {k}: {}", steps.join(" -> ")); }
                }
                "save" => {
                    let name = args.get(2).ok_or("usage: wf-dev mission save <name> <step...>")?.to_ascii_lowercase();
                    if args.len() < 4 { return Err("укажи шаги, например: key:esc wait:600 click:0.15,0.22".into()); }
                    let steps: Vec<String> = args[3..].to_vec();
                    let mut map = load_missions(&path);
                    map.insert(name.clone(), steps.clone());
                    save_missions(&path, &map)?;
                    println!("Сохранено '{name}' ({} шагов) в {}", steps.len(), path.display());
                }
                "wait" => {
                    let mut timeout = 60u64;
                    let mut i = 2;
                    while i < args.len() {
                        if args[i] == "--timeout" && i + 1 < args.len() { timeout = args[i + 1].parse().unwrap_or(60); i += 2; } else { i += 1; }
                    }
                    let st = wait_mission_loaded(port, timeout)?;
                    if json_mode { println!("{}", serde_json::to_string(&st).unwrap()); return Ok(()); }
                    println!("Миссия загружена: nav={} objectives={} enemies={} phase='{}'", st.counts.nav_tris, st.counts.objectives, st.counts.enemies, st.scenario.phase);
                }
                "set" => {
                    let patch = build_tune_set_patch(&args[2..])?;
                    let body = send_tune_patch(port, &patch)?;
                    println!("{body}");
                }
                s if s.starts_with("--") => {
                    let patch = build_tune_set_patch(&args[1..])?;
                    let body = send_tune_patch(port, &patch)?;
                    println!("{body}");
                }
                "launch" => {
                    let (dir_flags, rest) = extract_director_flags(&args[2..])?;
                    let name = rest.first().ok_or("usage: wf-dev mission launch <name> [--wait SEC] [--rotations N] [--hack-mode auto|cipher|manual] [--bounty-tier 1..5]")?.to_ascii_lowercase();
                    let mut wait_s = 60u64;
                    let mut i = 1;
                    while i < rest.len() {
                        if rest[i] == "--wait" && i + 1 < rest.len() { wait_s = rest[i + 1].parse().unwrap_or(60); i += 2; } else { i += 1; }
                    }
                    let map = load_missions(&path);
                    if let Some(patch) = dir_flags.to_tune_patch() {
                        send_tune_patch(port, &patch)?;
                    }
                    if let Err(v_err) = launch_mission_vision(port, &name) {
                        if let Some(steps) = map.get(&name) {
                            if !json_mode { eprintln!("ui_vision launch fallback ({v_err}), используем рецепт '{name}'"); }
                            launch_steps(port, steps)?;
                        } else {
                            return Err(v_err);
                        }
                    }
                    if wait_s > 0 {
                        let st = wait_mission_loaded(port, wait_s)?;
                        if json_mode { println!("{}", serde_json::to_string(&st).unwrap()); return Ok(()); }
                        println!("Миссия '{name}' загружена: nav={} objectives={} enemies={} phase='{}'", st.counts.nav_tris, st.counts.objectives, st.counts.enemies, st.scenario.phase);
                    } else {
                        println!("Шаги запуска '{name}' выполнены");
                    }
                }
                "abort" => {
                    let mut timeout = 40u64;
                    let mut i = 2;
                    while i < args.len() {
                        if args[i] == "--timeout" && i + 1 < args.len() { timeout = args[i + 1].parse().unwrap_or(40); i += 2; } else { i += 1; }
                    }
                    let st = abort_to_orbiter(port, timeout)?;
                    if json_mode { println!("{}", serde_json::to_string(&st).unwrap()); return Ok(()); }
                    println!("В Орбитере: nav={} attached={}", st.counts.nav_tris, st.attached);
                }
                "restart" => {
                    let (dir_flags, rest) = extract_director_flags(&args[2..])?;
                    let name = rest.first().ok_or("usage: wf-dev mission restart <name> [--wait SEC] [--rotations N] [--hack-mode auto|cipher|manual] [--bounty-tier 1..5]")?.to_ascii_lowercase();
                    let mut wait_s = 60u64;
                    let mut i = 1;
                    while i < rest.len() {
                        if rest[i] == "--wait" && i + 1 < rest.len() { wait_s = rest[i + 1].parse().unwrap_or(60); i += 2; } else { i += 1; }
                    }
                    let _ = abort_to_orbiter(port, 40)?;
                    let map = load_missions(&path);
                    let steps = map.get(&name).ok_or_else(|| format!("миссия '{name}' не сохранена"))?;
                    if let Some(patch) = dir_flags.to_tune_patch() {
                        send_tune_patch(port, &patch)?;
                    }
                    launch_steps(port, steps)?;
                    let st = wait_mission_loaded(port, wait_s)?;
                    if json_mode { println!("{}", serde_json::to_string(&st).unwrap()); return Ok(()); }
                    println!("Миссия '{name}' перезапущена: nav={} objectives={} enemies={} phase='{}'", st.counts.nav_tris, st.counts.objectives, st.counts.enemies, st.scenario.phase);
                }
                _ => return Err(format!("неизвестная подкоманда mission: {sub}")),
            }
        }
        "tiles" => {
            let sub = args.get(1).map(String::as_str).unwrap_or("list");
            match sub {
                "list" | "stats" => {
                    let body = check(http_call(port, "GET", "/tiles", None, 5))?;
                    if json_mode { println!("{body}"); return Ok(()); }
                    let r: TilesListResponse = serde_json::from_str(&body).map_err(|e| e.to_string())?;
                    println!(
                        "Кэш ({}): {:.1}/{:.0} МБ | meshes={} (hits={}/miss={}) · tiles={} (hits={}/miss={}) · knowledge={} · last_run={} · pinned={}",
                        r.cache.root, r.cache.total_mb, r.cache.cap_mb,
                        r.cache.mesh_files, r.cache.mesh_disk_hits, r.cache.mesh_disk_misses,
                        r.cache.tile_files, r.cache.tile_disk_hits, r.cache.tile_disk_misses,
                        r.cache.knowledge_files, r.cache.last_run_files, r.cache.pinned_files
                    );
                    if sub == "stats" { return Ok(()); }
                    println!("Текущий тайл: {:?} · активных в миссии: {} · всего в базе: {}", r.current_tile, r.active_count, r.tiles.len());
                    for t in r.tiles.iter().take(30) {
                        let mark = if r.current_tile.as_deref() == Some(t.tile_id.as_str()) {
                            "*"
                        } else if t.active_in_level {
                            "+"
                        } else {
                            " "
                        };
                        println!(
                            " {mark} {:16} visits={:3} avg={:4.1}м/с best={:4.1}с worst={:4.1}с inc={:2} avoid={}/{}",
                            t.tile_id, t.visits, t.avg_speed, t.best_time_s, t.worst_time_s,
                            t.incidents, t.active_avoids, t.total_avoids
                        );
                    }
                }
                "inspect" => {
                    let id = args.get(2).ok_or("usage: wf-dev tiles inspect <tile_id>")?;
                    let body = check(http_call(port, "GET", &format!("/tiles/inspect?id={}", url_encode(id)), None, 5))?;
                    if json_mode { println!("{body}"); return Ok(()); }
                    let t: TileEntryDto = serde_json::from_str(&body).map_err(|e| e.to_string())?;
                    println!(
                        "Тайл {} (active={}): visits={} avg={:.1}м/с best={:.1}с worst={:.1}с incidents={} avoids={}/{}",
                        t.tile_id, t.active_in_level, t.visits, t.avg_speed, t.best_time_s, t.worst_time_s,
                        t.incidents, t.active_avoids, t.total_avoids
                    );
                    for (i, s) in t.avoid_spots.iter().enumerate() {
                        println!(
                            "  #{i}: local=({:.1},{:.1},{:.1}) r={:.1}м hits={} manual={} active={} reason='{}'",
                            s.local_pos[0], s.local_pos[1], s.local_pos[2], s.radius, s.hits, s.manual, s.active, s.last_reason
                        );
                    }
                }
                "mark-avoid" => {
                    let mut radius: Option<f32> = None;
                    let mut pos_args: Vec<String> = Vec::new();
                    let mut i = 2;
                    while i < args.len() {
                        if args[i] == "--radius" && i + 1 < args.len() {
                            radius = args[i + 1].parse().ok();
                            i += 2;
                        } else {
                            pos_args.push(args[i].clone());
                            i += 1;
                        }
                    }
                    let (tile_id, local_pos) = match pos_args.as_slice() {
                        [] => (Some("current".into()), None),
                        [id] => (Some(id.clone()), None),
                        [id, x, y, z] => {
                            let lp = [
                                x.parse::<f32>().map_err(|_| "x")?,
                                y.parse::<f32>().map_err(|_| "y")?,
                                z.parse::<f32>().map_err(|_| "z")?,
                            ];
                            (Some(id.clone()), Some(lp))
                        }
                        _ => return Err("usage: wf-dev tiles mark-avoid [tile_id] [x y z] [--radius R]".into()),
                    };
                    let req = TileMarkAvoidRequest { tile_id, local_pos, radius, reason: Some("manual".into()) };
                    let body = check(http_call(port, "POST", "/tiles/mark-avoid", Some(&serde_json::to_string(&req).unwrap()), 5))?;
                    println!("{body}");
                }
                "clear-avoid" => {
                    let tile_id = args.get(2).cloned();
                    let req = TileClearAvoidRequest { tile_id };
                    let body = check(http_call(port, "POST", "/tiles/clear-avoid", Some(&serde_json::to_string(&req).unwrap()), 5))?;
                    println!("{body}");
                }
                _ => return Err(format!("неизвестная подкоманда tiles: {sub}")),
            }
        }
        "reload" => {
            let build = args.iter().any(|a| a == "--build");
            let regress = args.iter().any(|a| a == "--regress");
            let mut timeout = 90u64;
            let mut i = 1;
            while i < args.len() {
                if args[i] == "--timeout" && i + 1 < args.len() { timeout = args[i + 1].parse().unwrap_or(90); i += 2; } else { i += 1; }
            }
            if regress {
                if let Some(root) = std::env::current_exe().ok().and_then(|p| p.parent()?.parent()?.parent().map(std::path::PathBuf::from)) {
                    let st = std::process::Command::new("cargo")
                        .args(["test", "--workspace"])
                        .current_dir(&root)
                        .status()
                        .map_err(|e| format!("cargo test --workspace: {e}"))?;
                    if !st.success() {
                        return Err("cargo test --workspace провалился — reload отменён".into());
                    }
                }
            }
            let old_pid = http_call(port, "GET", "/ping", None, 2).ok()
                .and_then(|(_, b)| serde_json::from_str::<PingResponse>(&b).ok())
                .map_or(0, |p| p.pid);
            let req = ReloadRequest { build };
            let payload = serde_json::to_string(&req).unwrap();
            let _ = check(http_call(port, "POST", "/reload", Some(&payload), 5))?;
            std::thread::sleep(Duration::from_millis(300));
            let deadline = std::time::Instant::now() + Duration::from_secs(timeout.clamp(5, 240));
            let mut saw_down = false;
            while std::time::Instant::now() < deadline {
                match http_call(port, "GET", "/ping", None, 2) {
                    Ok((200, body)) => {
                        let new_pid = serde_json::from_str::<PingResponse>(&body).ok().map_or(0, |p| p.pid);
                        if saw_down || (old_pid != 0 && new_pid != 0 && new_pid != old_pid) {
                            // Ждём до 12 с реального attach (`attached=true`), чтобы следующий `bench`/`run` не упирался в «Поиск объектов…».
                            let attach_dl = std::time::Instant::now() + Duration::from_secs(12);
                            let mut final_body = body;
                            while std::time::Instant::now() < attach_dl {
                                if let Ok((200, b)) = http_call(port, "GET", "/ping", None, 2) {
                                    let att = serde_json::from_str::<PingResponse>(&b).ok().is_some_and(|p| p.attached);
                                    final_body = b;
                                    if att { break; }
                                }
                                std::thread::sleep(Duration::from_millis(300));
                            }
                            if json_mode { println!("{final_body}"); } else { println!("Reloaded OK (pid {old_pid} -> {new_pid}): {final_body}"); }
                            return Ok(());
                        }
                    }
                    Ok(_) => {}
                    Err(_) => { saw_down = true; }
                }
                std::thread::sleep(Duration::from_millis(250));
            }
            return Err(format!("оверлей не поднялся после reload за {timeout} с"));
        }
        "bench" => {
            let (dir_flags, rest) = extract_director_flags(&args[1..])?;
            let name = rest.first().ok_or("usage: wf-dev bench <mission> [--runs N] [--duration SEC] ...")?.to_ascii_lowercase();
            let mut runs = 2usize;
            let mut req = RunRequest {
                duration_s: 300.0,
                parkour: Some(true),
                sprint: Some(true),
                aim: Some(true),
                autofire: Some(true),
                allow_primary: None,
                allow_secondary: None,
                allow_melee: None,
                scenario: None,
                profile: None,
                auto_dump: true,
                require_mission_success: true,
                mission: Some(name.clone()),
            };
            let mut i = 1;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--runs" if i + 1 < rest.len() => { runs = rest[i + 1].parse().unwrap_or(2).clamp(1, 20); i += 2; }
                    "--duration" if i + 1 < rest.len() => { req.duration_s = rest[i + 1].trim_end_matches('s').parse().unwrap_or(300.0); i += 2; }
                    "--parkour" if i + 1 < rest.len() => { req.parkour = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--sprint" if i + 1 < rest.len() => { req.sprint = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--aim" if i + 1 < rest.len() => { req.aim = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--autofire" if i + 1 < rest.len() => { req.autofire = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--primary" if i + 1 < rest.len() => { req.allow_primary = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--secondary" if i + 1 < rest.len() => { req.allow_secondary = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--melee" if i + 1 < rest.len() => { req.allow_melee = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--scenario" if i + 1 < rest.len() => { req.scenario = Some(rest[i + 1].clone()); i += 2; }
                    "--profile" if i + 1 < rest.len() => { req.profile = Some(rest[i + 1].clone()); i += 2; }
                    other => return Err(format!("неизвестный флаг bench: {other}")),
                }
            }
            if let Some(patch) = dir_flags.to_tune_patch() {
                send_tune_patch(port, &patch)?;
            }
            let mpath = missions_file();
            let map = load_missions(&mpath);
            let saved_steps = map.get(&name).cloned();
            let prev_best = best_logged_duration(&runs_log_file(), &name);
            let mut results: Vec<RunResponse> = Vec::new();
            for r_idx in 1..=runs {
                let _ = abort_to_orbiter(port, 45)?;
                let launch_once = || -> Result<(), String> {
                    match launch_mission_vision(port, &name) {
                        Ok(detail) => {
                            if !json_mode { eprintln!("[ui_vision] {detail}"); }
                            Ok(())
                        }
                        Err(v_err) => {
                            if let Some(ref steps) = saved_steps {
                                if !json_mode { eprintln!("ui_vision launch fallback ({v_err}), используем рецепт '{name}'"); }
                                launch_steps(port, steps)
                            } else {
                                Err(v_err)
                            }
                        }
                    }
                };
                launch_once()?;
                if let Err(first_error) = wait_mission_loaded(port, 60) {
                    // A return to the Orbiter can consume input while the HUD is still initializing.
                    // Retry only when a fresh snapshot confirms that there is no active mission.
                    wait_orbiter(port, 5).map_err(|_| first_error)?;
                    if !json_mode { eprintln!("Орбитер открыт, повторяем запуск '{name}'"); }
                    launch_once()?;
                    wait_mission_loaded(port, 60)?;
                }
                wait_player_control(port);
                let payload = serde_json::to_string(&req).unwrap();
                let timeout = (req.duration_s.ceil() as u64).saturating_add(15);
                let body = check(http_call(port, "POST", "/run", Some(&payload), timeout))?;
                let res: RunResponse = serde_json::from_str(&body).map_err(|e| e.to_string())?;
                append_run_log(&runs_log_file(), &name, &res);
                if !json_mode {
                    println!("=== Bench {name} #{r_idx}/{runs}: {} ({:.1}с, {:.1}м, {:.1}м/с, wh={}, bt={}) ===",
                        res.stop_reason, run_elapsed(&res), res.report.distance_m, res.report.avg_speed,
                        res.report.counters.wall_hits, res.report.counters.backtracks);
                    if let Some(s) = res.gameplay_s { println!("Управление → эвакуация: {s:.2} с"); }
                    print_report(&res.report);
                    if let Ok((200, sbody)) = http_call(port, "GET", "/trace/summary", None, 5) {
                        if let Ok(sum) = serde_json::from_str::<TraceSummaryResponse>(&sbody) {
                            let b = sum.speed_buckets_s;
                            if b.iter().sum::<f32>() > 0.1 {
                                println!("  speed_s: <4={:.1}s | 4..9={:.1}s | 9..15={:.1}s | 15..22={:.1}s | >=22={:.1}s", b[0], b[1], b[2], b[3], b[4]);
                            }
                            if !sum.slow_breakdown.is_empty() {
                                let sb = sum.slow_breakdown.iter().take(6).map(|(k, sec)| format!("{k}={sec:.1}s")).collect::<Vec<_>>().join(", ");
                                println!("  slow_breakdown: {sb}");
                            }
                            if !sum.bj_rejects.is_empty() {
                                let br = sum.bj_rejects.iter().take(5).map(|(k, cnt)| format!("{k}={cnt}")).collect::<Vec<_>>().join(", ");
                                println!("  bj_reject: {br}");
                            }
                        }
                    }
                }
                results.push(res);
            }
            if json_mode {
                println!("{}", serde_json::to_string(&results).unwrap());
                return Ok(());
            }
            let completes: Vec<f32> = results.iter().filter(|r| r.stop_reason == "mission_complete").map(run_elapsed).collect();
            let gameplay: Vec<f64> = results.iter().filter(|r| r.stop_reason == "mission_complete")
                .filter_map(|r| r.gameplay_s).collect();
            println!("От управления до эвакуации: <70 с {}/{runs}, <60 с {}/{runs}, измерено {}",
                gameplay.iter().filter(|&&s| s < 70.0).count(),
                gameplay.iter().filter(|&&s| s < 60.0).count(), gameplay.len());
            let cur_best = completes.iter().copied().fold(f32::INFINITY, f32::min);
            println!(
                "\nИтого bench '{name}': завершено {}/{runs} · лучшее={:.1}с · пред.лучшее={:?}",
                completes.len(),
                if cur_best.is_finite() { cur_best } else { 0.0 },
                prev_best
            );
        }
        "compare" => {
            let mission = args.get(1).map(|s| s.to_ascii_lowercase());
            let path = runs_log_file();
            let text = std::fs::read_to_string(&path).map_err(|_| format!("лог прогонов не найден: {}", path.display()))?;
            let entries: Vec<serde_json::Value> = text.lines()
                .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
                .filter(|v| mission.as_deref().is_none_or(|m| v.get("mission").and_then(|x| x.as_str()) == Some(m)))
                .collect();
            if entries.len() < 2 {
                return Err(format!("недостаточно записей в {} для сравнения (найдено {})", path.display(), entries.len()));
            }
            let cur = entries.last().unwrap();
            let prev = entries[..entries.len() - 1].iter().rev()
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
            if json_mode { println!("{diff}"); return Ok(()); }
            println!(
                "Сравнение ({:?}): {:.1}с vs {:.1}с (Δ={:+.1}с) · ср. {:.1} vs {:.1} м/с (Δ={:+.1}) · wh {} vs {} (Δ={:+}) · bt {} vs {} (Δ={:+}) · refreshes {} vs {} (Δ={:+})",
                cur.get("mission").and_then(|x| x.as_str()).unwrap_or("?"),
                f(cur, "duration_s"), f(prev, "duration_s"), f(cur, "duration_s") - f(prev, "duration_s"),
                f(cur, "avg_speed"), f(prev, "avg_speed"), f(cur, "avg_speed") - f(prev, "avg_speed"),
                i(cur, "wall_hits"), i(prev, "wall_hits"), i(cur, "wall_hits") - i(prev, "wall_hits"),
                i(cur, "backtracks"), i(prev, "backtracks"), i(cur, "backtracks") - i(prev, "backtracks"),
                i(cur, "route_refreshes"), i(prev, "route_refreshes"), i(cur, "route_refreshes") - i(prev, "route_refreshes"),
            );
        }
        other => return Err(format!("неизвестная команда: {other}. Запусти `wf-dev --help`.")),
    }
    Ok(())
}

fn missions_file() -> std::path::PathBuf {
    std::env::var_os("WF_MISSIONS_FILE")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("missions.json"))))
        .unwrap_or_else(|| std::path::PathBuf::from("missions.json"))
}

fn load_missions(path: &std::path::Path) -> std::collections::BTreeMap<String, Vec<String>> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_missions(path: &std::path::Path, map: &std::collections::BTreeMap<String, Vec<String>>) -> Result<(), String> {
    let text = serde_json::to_string_pretty(map).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| format!("write {}: {e}", path.display()))
}

fn launch_mission_vision(port: u16, mission: &str) -> Result<String, String> {
    let payload = serde_json::json!({ "mission": mission }).to_string();
    let body = check(http_call(port, "POST", "/mission/launch_vision", Some(&payload), 35))?;
    let resp: InputResponse = serde_json::from_str(&body).map_err(|e| format!("launch_vision parse: {e}"))?;
    if resp.ok {
        Ok(resp.detail)
    } else {
        Err(resp.detail)
    }
}

fn launch_steps(port: u16, steps: &[String]) -> Result<(), String> {
    check(http_call(port, "POST", "/mission/arm", Some("{}"), 5))?;
    for step in steps { exec_mission_step(port, step)?; }
    Ok(())
}

// Allow manual or other mission types with different intro assets to run without a log-derived time.
fn wait_player_control(port: u16) {
    let deadline = std::time::Instant::now() + Duration::from_secs(9);
    while std::time::Instant::now() < deadline {
        if check(http_call(port, "GET", "/mission/ready", None, 2)).is_ok_and(|body| body == "true") {
            break;
        }
        std::thread::sleep(Duration::from_millis(55));
    }
}

fn post_input_retry(port: u16, payload: &str, timeout_s: u64) -> Result<String, String> {
    let deadline = std::time::Instant::now() + Duration::from_secs(6);
    loop {
        match http_call(port, "POST", "/input", Some(payload), timeout_s) {
            Ok((code, body)) if (200..300).contains(&code) => return Ok(body),
            Ok((400, body)) if body.contains("нет активного снимка игры") && std::time::Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(250));
            }
            other => return check(other),
        }
    }
}

fn exec_mission_step(port: u16, step: &str) -> Result<(), String> {
    let (op, arg) = step.split_once(':').ok_or_else(|| format!("некорректный шаг '{step}' (ожидалось op:arg)"))?;
    match op {
        "wait" => {
            let ms: u64 = arg.parse().map_err(|_| format!("wait ms: '{arg}'"))?;
            std::thread::sleep(Duration::from_millis(ms.min(30_000)));
        }
        "key" => {
            let req = InputRequest::Key { key: arg.to_owned(), hold_ms: 55 };
            post_input_retry(port, &serde_json::to_string(&req).unwrap(), 10)?;
        }
        "click" | "dclick" | "rclick" => {
            let (xs, ys) = arg.split_once(',').ok_or_else(|| format!("click nx,ny: '{arg}'"))?;
            let (nx, ny) = (xs.parse::<f32>().map_err(|_| "nx")?, ys.parse::<f32>().map_err(|_| "ny")?);
            let req = InputRequest::Click { nx, ny, right: op == "rclick", double: op == "dclick" };
            post_input_retry(port, &serde_json::to_string(&req).unwrap(), 10)?;
        }
        "move" => {
            let (xs, ys) = arg.split_once(',').ok_or_else(|| format!("move nx,ny: '{arg}'"))?;
            let (nx, ny) = (xs.parse::<f32>().map_err(|_| "nx")?, ys.parse::<f32>().map_err(|_| "ny")?);
            let req = InputRequest::Move { nx, ny };
            post_input_retry(port, &serde_json::to_string(&req).unwrap(), 10)?;
        }
        "type" => {
            let req = InputRequest::Type { text: arg.to_owned() };
            post_input_retry(port, &serde_json::to_string(&req).unwrap(), 10)?;
        }
        _ => return Err(format!("неизвестный шаг миссии: '{step}'")),
    }
    Ok(())
}

fn tune_presets_file() -> std::path::PathBuf {
    missions_file().with_file_name("tune_presets.json")
}

fn runs_log_file() -> std::path::PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("warframe-tools");
    let _ = std::fs::create_dir_all(&base);
    base.join("runs.jsonl")
}

fn load_tune_presets_dyn(path: &std::path::Path) -> std::collections::BTreeMap<String, serde_json::Value> {
    std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save_tune_presets_dyn(path: &std::path::Path, map: &std::collections::BTreeMap<String, serde_json::Value>) -> Result<(), String> {
    let text = serde_json::to_string_pretty(map).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| format!("write {}: {e}", path.display()))
}

fn best_logged_duration(path: &std::path::Path, mission: &str) -> Option<f32> {
    let text = std::fs::read_to_string(path).ok()?;
    text.lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|v| v.get("mission").and_then(|x| x.as_str()) == Some(mission)
            && v.get("stop_reason").and_then(|x| x.as_str()) == Some("mission_complete"))
        .filter_map(|v| v.get("duration_s").and_then(|x| x.as_f64()).map(|d| d as f32))
        .fold(None, |acc, d| Some(acc.map_or(d, |b: f32| b.min(d))))
}

fn run_elapsed(res: &RunResponse) -> f32 {
    if res.elapsed_s > 0.0 { res.elapsed_s as f32 } else { res.report.duration_s }
}

fn append_run_log(path: &std::path::Path, mission: &str, res: &RunResponse) {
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

fn wait_orbiter(port: u16, timeout_s: u64) -> Result<StateResponse, String> {
    let deadline = std::time::Instant::now() + Duration::from_secs(timeout_s.clamp(5, 120));
    while std::time::Instant::now() < deadline {
        if let Ok(body) = check(http_call(port, "GET", "/state", None, 5)) {
            if let Ok(st) = serde_json::from_str::<StateResponse>(&body) {
                if st.attached && st.counts.nav_tris > 100 && st.counts.nav_tris <= 750 && st.counts.objectives == 0 && st.counts.exits == 0 && st.counts.enemies <= 2 {
                    return Ok(st);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err(format!("не удалось дождаться Орбитера за {timeout_s} с"))
}

fn abort_to_orbiter(port: u16, timeout_s: u64) -> Result<StateResponse, String> {
    let probe_deadline = std::time::Instant::now() + Duration::from_secs(4);
    let initial_state = loop {
        if let Ok(body) = check(http_call(port, "GET", "/state", None, 5)) {
            if let Ok(st) = serde_json::from_str::<StateResponse>(&body) {
                if st.attached {
                    break Some(st);
                }
            }
        }
        if std::time::Instant::now() >= probe_deadline {
            break None;
        }
        std::thread::sleep(Duration::from_millis(250));
    };
    if let Some(st) = initial_state {
        if st.counts.nav_tris > 100 && st.counts.nav_tris <= 750 && st.counts.objectives == 0 && st.counts.exits == 0 && st.counts.enemies <= 2 {
            let _ = exec_mission_step(port, "click:0.920,0.935");
            std::thread::sleep(Duration::from_millis(700));
            return Ok(st);
        }
        if st.counts.nav_tris > 800 {
            exec_mission_step(port, "key:esc")?;
            std::thread::sleep(Duration::from_millis(600));
            exec_mission_step(port, "click:0.17,0.80")?;
            std::thread::sleep(Duration::from_millis(500));
            exec_mission_step(port, "key:enter")?;
        }
    }
    let first_wait = (timeout_s / 2).max(12);
    let st = match wait_orbiter(port, first_wait) {
        Ok(s) => s,
        Err(_) => {
            // Самовосстановление: если варфрейм погиб на экране оживления, удерживаем [X] 2.4 с и повторяем отмену миссии.
            let _ = http_call(port, "POST", "/input", Some(r#"{"kind":"key","key":"x","hold_ms":2400}"#), 10);
            std::thread::sleep(Duration::from_millis(1200));
            let _ = exec_mission_step(port, "key:esc");
            std::thread::sleep(Duration::from_millis(600));
            let _ = exec_mission_step(port, "click:0.17,0.80");
            std::thread::sleep(Duration::from_millis(500));
            let _ = exec_mission_step(port, "key:enter");
            wait_orbiter(port, timeout_s.saturating_sub(first_wait).max(15))?
        }
    };
    // Закрываем экран итогов миссии кликами по кнопке «ВЫХОД» на 2.5 с и 4.5 с (безопасно, не открывает меню паузы).
    std::thread::sleep(Duration::from_millis(2500));
    let _ = exec_mission_step(port, "click:0.920,0.935");
    std::thread::sleep(Duration::from_millis(2000));
    let _ = exec_mission_step(port, "click:0.920,0.935");
    std::thread::sleep(Duration::from_millis(800));
    Ok(st)
}

fn wait_mission_loaded(port: u16, timeout_s: u64) -> Result<StateResponse, String> {
    let deadline = std::time::Instant::now() + Duration::from_secs(timeout_s.clamp(5, 180));
    while std::time::Instant::now() < deadline {
        if let Ok(body) = check(http_call(port, "GET", "/state", None, 5)) {
            if let Ok(st) = serde_json::from_str::<StateResponse>(&body) {
                // Вне Орбитера (в Орбитере nav_tris ~547 и 0 целей/врагов): миссия загрузилась, когда появились цели/враги и навмеш.
                if st.attached && st.counts.nav_tris > 800 && (st.counts.objectives > 0 || st.counts.enemies > 0) {
                    return Ok(st);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err(format!("миссия не загрузилась за {timeout_s} с"))
}

// ── Offline Run Replay CLI suite (ADR-0015) ─────────────────────────────────────────────────────

fn handle_replay_cmd(args: &[String], json_mode: bool) -> Result<(), String> {
    let store = replay::ReplayStore::default_store();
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

    let filter_entries = |entries: Vec<replay::ReplayEntry>, last_n: Option<usize>, mission: Option<&str>, anomaly_only: bool, since_rev: Option<&str>| -> Vec<replay::ReplayEntry> {
        let mut out: Vec<replay::ReplayEntry> = entries
            .into_iter()
            .filter(|e| {
                if let Some(m) = mission {
                    if !e.meta.mission.eq_ignore_ascii_case(m) {
                        return false;
                    }
                }
                if anomaly_only && !e.meta.anomaly && !replay::is_anomaly_run(&e.meta.stop_reason, &[]) {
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
        "list" => {
            let (last_n, mission, anomaly_only, since_rev) = parse_filters(&args[1..]);
            let entries = filter_entries(store.list(), last_n, mission.as_deref(), anomaly_only, since_rev.as_deref());
            if json_mode {
                let items: Vec<serde_json::Value> = entries
                    .iter()
                    .map(|e| serde_json::json!({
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
                    }))
                    .collect();
                println!("{}", serde_json::to_string_pretty(&items).unwrap());
                return Ok(());
            }
            println!("{:<20} {:>6} {:>6} {:>6} {:<14} {:<10} {:<8} {}", "ID", "Dur", "Frm", "MB", "Stop", "Mission", "Rev", "Flags");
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
                println!("{}", serde_json::to_string_pretty(&serde_json::json!({ "meta": meta, "report": rep })).unwrap());
                return Ok(());
            }
            println!(
                "Run Replay {} [stop={} mission={} rev={}]: {:.1}s ({} frm, {:.1} fps, {} rts) · {:.0}m · avg {:.1} m/s (net {:.1}) · slow {:.1}s · stuck {:.1}s · wh={} · gaps={} (max_dt={}ms)",
                meta.id, meta.stop_reason,
                if meta.mission.is_empty() { "-" } else { &meta.mission },
                if meta.git_rev.is_empty() { "-" } else { &meta.git_rev },
                rep.duration_s, rep.frames, rep.fps, rep.routes, rep.distance_m,
                rep.avg_speed, rep.net_speed, rep.slow_s, rep.stuck_s, rep.wall_hits, rep.attach_gaps, rep.max_dt_ms
            );
            println!("  cam_vel p95={:.1} · cam_accel p95={:.1} max={:.1}", rep.cam_vel_p95, rep.cam_accel_p95, rep.cam_accel_max);
            if !rep.phases.is_empty() {
                println!("  Фазы:");
                for p in &rep.phases {
                    println!("    {:<26} {:5.1}s · {:6.0}m · {:4.1} m/s", p.phase, p.duration_s, p.distance_m, p.avg_speed);
                }
            }
            if !rep.hotspots.is_empty() {
                println!("  Stall Hotspots (топ-5):");
                for h in rep.hotspots.iter().take(5) {
                    println!(
                        "    #{} {:.1}..{:.1}s (-{:.1}s) [{}] tile={} phase='{}' act={} rej={}",
                        h.idx, h.t_start_s, h.t_end_s, h.lost_s, h.dominant_reason,
                        &h.tile_id[..h.tile_id.len().min(12)], h.phase, h.top_action,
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
                println!("{}", serde_json::to_string_pretty(&serde_json::json!({ "id": meta.id, "hotspots": rep.hotspots })).unwrap());
                return Ok(());
            }
            println!("Stall Hotspots для {} ({} шт., всего -{:.1}s):", meta.id, rep.hotspots.len(), rep.stuck_s);
            for h in &rep.hotspots {
                println!(
                    "  #{} {:5.1}..{:5.1}s (-{:4.1}s) [{:<11}] tile={:<12} pos=({:.1},{:.1},{:.1}) phase='{}' act={} rej={}",
                    h.idx, h.t_start_s, h.t_end_s, h.lost_s, h.dominant_reason,
                    &h.tile_id[..h.tile_id.len().min(12)], h.pos[0], h.pos[1], h.pos[2],
                    h.phase, h.top_action, if h.top_reject.is_empty() { "-" } else { &h.top_reject }
                );
            }
        }
        "slice" => {
            let target = store.resolve_target(args.get(1).map(String::as_str))?;
            let (meta, frames, routes) = replay::load_frames_only(&target)?;
            let mut t_range: Option<(f32, f32)> = None;
            let mut hotspot_idx: Option<usize> = None;
            let mut render_map = false;
            let mut radius_m = 30.0f32;
            let mut map_size = 512u32;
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
                    "--map" => { render_map = true; i += 1; }
                    "--radius" if i + 1 < args.len() => { radius_m = args[i + 1].parse().unwrap_or(30.0); i += 2; }
                    "--size" if i + 1 < args.len() => { map_size = args[i + 1].parse().unwrap_or(512); i += 2; }
                    "--stride" if i + 1 < args.len() => { stride = args[i + 1].parse::<usize>().unwrap_or(5).max(1); i += 2; }
                    _ => i += 1,
                }
            }
            let (t_a, t_b) = if let Some(h_idx) = hotspot_idx {
                let rep = replay::analyze_frames(&frames, &routes);
                let h = rep.hotspots.get(h_idx.saturating_sub(1))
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

            let mut map_path_out: Option<String> = None;
            if render_map {
                let loaded = replay::ReplayStore::load(&target)?;
                let mid = slice_frames[slice_frames.len() / 2];
                let world = loaded.worlds.get(mid.world_version as usize).or_else(|| loaded.worlds.first())
                    .ok_or("в реплее нет world.wfs")?;
                let nav_obj = nav::Nav::from_snap(world.nav.clone());
                let geom_obj = world.collision.clone().map(geometry::Geometry::from_snap_simulation);
                let route_pts: Vec<[f32; 3]> = routes
                    .get(mid.route_version as usize)
                    .map(|r| r.pts.clone())
                    .unwrap_or_default();
                let trail: Vec<[f32; 3]> = slice_frames.iter().map(|f| f.player).collect();
                let goal = routes.get(mid.route_version as usize).and_then(|r| r.stop);
                let out_path = std::env::temp_dir().join(format!("wf-replay-{}-{:.0}s.png", meta.id, t_a));
                let _ = map_render::render_topdown_png(
                    &map_render::MapRenderInput {
                        center: mid.player,
                        radius_m,
                        size: map_size,
                        nav: Some(&nav_obj),
                        geom: geom_obj.as_ref(),
                        route: &route_pts,
                        trail: &trail,
                        dynamics: &world.dynamic_obstacles,
                        player: mid.player,
                        goal,
                    },
                    &out_path,
                )?;
                map_path_out = Some(out_path.display().to_string());
            }

            let sampled: Vec<serde_json::Value> = slice_frames
                .iter()
                .step_by(stride)
                .map(|f| serde_json::json!({
                    "t_s": f.t_ms as f32 / 1000.0,
                    "pos": f.player,
                    "speed": f.speed,
                    "grounded": f.grounded,
                    "action": replay::normalize_action_name(&f.action),
                    "phase": f.phase,
                    "tile_id": f.tile_id,
                    "camera_owner": f.camera_owner,
                    "cam_vel": f.cam_vel,
                    "cam_accel": f.cam_accel,
                    "close_block": f.close_block,
                    "bj_clear": f.bj_clear,
                    "bj_reject": f.bj_reject,
                    "candidates": f.candidates,
                }))
                .collect();
            if json_mode {
                println!("{}", serde_json::to_string_pretty(&serde_json::json!({
                    "id": meta.id,
                    "window_s": [t_a, t_b],
                    "total_frames_in_window": slice_frames.len(),
                    "map_path": map_path_out,
                    "frames": sampled,
                })).unwrap());
                return Ok(());
            }
            println!("Срез {} [{:.1}..{:.1}s] ({} кадров, шаг {}):", meta.id, t_a, t_b, slice_frames.len(), stride);
            if let Some(mp) = &map_path_out {
                println!("  2D-карта: {mp}");
            }
            for f in slice_frames.iter().step_by(stride) {
                println!(
                    "  {:5.2}s pos=({:6.1},{:5.1},{:6.1}) spd={:4.1} g={} blk={} act={:<14} cam={:<15} rej={}",
                    f.t_ms as f32 / 1000.0, f.player[0], f.player[1], f.player[2], f.speed,
                    u8::from(f.grounded), u8::from(f.close_block),
                    replay::normalize_action_name(&f.action), f.camera_owner,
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
                println!("{}", serde_json::to_string_pretty(&serde_json::json!({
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
                })).unwrap());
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
            let entries = filter_entries(store.list(), last_n, mission.as_deref(), anomaly_only, since_rev.as_deref());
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
                batch.runs_analyzed, batch.completed, batch.anomalies, batch.avg_duration_s,
                batch.avg_speed, batch.total_lost_s, batch.total_attach_gaps
            );
            let sr: Vec<String> = batch.stop_reasons.iter().map(|(k, v)| format!("{k}={v}")).collect();
            println!("  stop_reasons: {}", sr.join(", "));
            if !batch.worst_tiles.is_empty() {
                println!("  Топ худших Tile по Stall Hotspots:");
                for (i, t) in batch.worst_tiles.iter().take(12).enumerate() {
                    println!(
                        "    #{:<2} {:<14} -{:<6.1}s · runs={:<2} · hs={:<2} · reason={:<11} · sample={}",
                        i + 1, &t.tile_id[..t.tile_id.len().min(14)], t.total_lost_s,
                        t.runs_affected, t.hotspot_count, t.dominant_reason, t.sample_run_id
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
        _ => {
            let target = if sub == "open" { args.get(1).map(String::as_str) } else { Some(sub) };
            let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf()));
            let replay_bin = exe_dir
                .as_ref()
                .map(|d| d.join(if cfg!(windows) { "wf-replay.exe" } else { "wf-replay" }))
                .filter(|p| p.exists())
                .unwrap_or_else(|| std::path::PathBuf::from(if cfg!(windows) { "wf-replay.exe" } else { "wf-replay" }));
            let mut cmd = std::process::Command::new(&replay_bin);
            if let Some(t) = target {
                cmd.arg(t);
            }
            cmd.spawn()
                .map_err(|e| format!("не удалось запустить {}: {e} (собери `cargo build --bin wf-replay`)", replay_bin.display()))?;
            println!("Запущен {} {}", replay_bin.display(), target.unwrap_or("last"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn vec_s(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn tune_kv_updates_fields_and_rejects_unknown_keys() {
        let mut tp = TuneParams::default();
        apply_tune_kv(&mut tp, "bj_min=9.5").unwrap();
        apply_tune_kv(&mut tp, "backtrack_after_ms=1800").unwrap();
        assert!((tp.bj_min - 9.5).abs() < 1e-5);
        assert_eq!(tp.backtrack_after_ms, 1800);
        assert!(apply_tune_kv(&mut tp, "unknown_param=1").is_err());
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
            "beam_width=16",
            "--rotations",
            "3",
            "--hack-mode",
            "cipher",
            "--bounty-tier",
            "4",
        ]))
        .unwrap();
        assert_eq!(patch.get("beam_width"), Some(&serde_json::json!(16)));
        assert_eq!(patch.get("target_rotations"), Some(&serde_json::json!(3)));
        assert_eq!(patch.get("hack_mode"), Some(&serde_json::json!("cipher")));
        assert_eq!(patch.get("bounty_tier"), Some(&serde_json::json!(4)));

        // Key=val form also normalizes & validates director keys.
        let kv_patch = build_tune_set_patch(&vec_s(&[
            "target_rotations=5",
            "hack_mode=manual",
            "bounty_tier=2",
        ]))
        .unwrap();
        assert_eq!(kv_patch.get("target_rotations"), Some(&serde_json::json!(5)));
        assert_eq!(kv_patch.get("hack_mode"), Some(&serde_json::json!("manual")));
        assert_eq!(kv_patch.get("bounty_tier"), Some(&serde_json::json!(2)));

        // Invalid values must error cleanly.
        assert!(build_tune_set_patch(&vec_s(&["--rotations", "0"])).is_err());
        assert!(build_tune_set_patch(&vec_s(&["--hack-mode", "invalid"])).is_err());
        assert!(build_tune_set_patch(&vec_s(&["--bounty-tier", "0"])).is_err());
        assert!(build_tune_set_patch(&vec_s(&["--bounty-tier", "6"])).is_err());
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
}

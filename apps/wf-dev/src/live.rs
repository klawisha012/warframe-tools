//! Live HTTP commands for controlling and diagnosing `warframe-tas`.

use crate::compare::{append_run_log, best_logged_duration, run_elapsed, runs_log_file};
use crate::dev_proto::*;
use crate::{check, format_hud_waypoint, http_call, parse_bool, url_encode};
use std::time::Duration;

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
pub struct DirectorCliFlags {
    pub target_rotations: Option<u32>,
    pub hack_mode: Option<&'static str>,
    pub bounty_tier: Option<u8>,
}

impl DirectorCliFlags {
    pub fn apply_into(&self, patch: &mut serde_json::Map<String, serde_json::Value>) {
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

    pub fn to_tune_patch(&self) -> Option<serde_json::Map<String, serde_json::Value>> {
        if self.target_rotations.is_none() && self.hack_mode.is_none() && self.bounty_tier.is_none()
        {
            return None;
        }
        let mut patch = serde_json::Map::new();
        self.apply_into(&mut patch);
        Some(patch)
    }
}

pub fn extract_director_flags(args: &[String]) -> Result<(DirectorCliFlags, Vec<String>), String> {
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

pub fn build_tune_set_patch(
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
            "bounty_tier" => serde_json::Value::from(parse_bounty_tier_arg(v)?),
            "frame_source" => {
                let mode = LocomotionPolicy::parse_frame_source(v).ok_or_else(|| {
                    format!(
                        "ожидалось auto|abilities_off|titania|wukong|nova|volt|gauss|zephyr для frame_source, получено '{v}'"
                    )
                })?;
                serde_json::Value::String(LocomotionPolicy::format_frame_source(mode).to_owned())
            }
            "allow_operator"
            | "allow_archwing"
            | "allow_kdrive"
            | "allow_titania"
            | "allow_wukong"
            | "allow_nova"
            | "allow_volt"
            | "allow_gauss"
            | "allow_zephyr"
            | "allow_saryn" => serde_json::Value::Bool(parse_bool(v)?),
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

pub(crate) fn format_report(r: &TraceReport) -> String {
    let mut lines = Vec::new();
    lines.push(format!(
        "Отчёт ({:.1} с, {} проб, recording={}): дистанция {:.1} м · ср. {:.1} м/с (макс {:.1}) · земля {:.0}% · без маршрута {:.0}% · застревание {:.1} с · возврат {:.1} с",
        r.duration_s, r.samples, r.recording, r.distance_m, r.avg_speed, r.max_speed,
        r.grounded_pct, r.no_route_pct, r.stuck_s, r.backtrack_s
    ));
    if let Some(ref wp) = r.hud_waypoint {
        lines.push(format_hud_waypoint(wp));
    }
    let c = &r.counters;
    lines.push(format!(
        "Паркур: BJ={} · DJ={} · AirRoll={} · Roll={} · AirRedirect={} · Jump={} · Buff={} · Sling={} | Инциденты: wall_hits={} · stuck={} · backtracks={} · route_refreshes={}",
        c.bullet_jumps, c.double_jumps, c.air_rolls, c.ground_rolls, c.air_redirects, c.jumps, c.speed_buffs, c.void_slings,
        c.wall_hits, c.stuck_events, c.backtracks, c.route_refreshes
    ));
    let tl = &r.time_loss;
    lines.push(format!(
        "Чистая скорость: {:.1} м/с (без кнелинга [X] {:.1}с и катсцены {:.1}с)",
        r.net_speed, r.kneel_s, r.cutscene_s
    ));
    if !r.sectors.is_empty() {
        let mut slow: Vec<&SectorSpeed> = r.sectors.iter().filter(|t| t.duration_s >= 1.0).collect();
        slow.sort_by(|a, b| a.avg_speed.total_cmp(&b.avg_speed));
        let line: Vec<String> = slow.iter().take(5)
            .map(|t| format!("{}… {:.1}с {:.1}м/с земля {:.0}%", &t.sector_id[..t.sector_id.len().min(8)], t.duration_s, t.avg_speed, t.grounded_pct))
            .collect();
        lines.push(format!("Медленные 3D-секторы: {}", line.join(" · ")));
    }
    lines.push(format!(
        "Потери времени: slow(<4м/с)={:.1}с · close_block={:.1}с · aiming={:.1}с · backtrack={:.1}с · no_route={:.1}с · refreshes={}",
        tl.slow_s, tl.close_block_s, tl.aiming_s, tl.backtrack_s, tl.no_route_s, tl.route_refreshes
    ));
    if !r.phases.is_empty() {
        lines.push("Фазы:".to_owned());
        for ph in &r.phases {
            lines.push(format!(
                "  {:<24} {:5.1}с · {:6.1}м · {:4.1}м/с · wh={} bt={} st={}",
                ph.phase, ph.duration_s, ph.distance_m, ph.avg_speed, ph.wall_hits, ph.backtracks, ph.stuck_events
            ));
        }
    }
    if !r.hotspots.is_empty() {
        lines.push("Топ дыр времени:".to_owned());
        for (idx, h) in r.hotspots.iter().enumerate() {
            let sector = if h.sector_id.is_empty() { "-" } else { &h.sector_id };
            let phase = if h.phase.is_empty() { "-" } else { &h.phase };
            let act = if h.top_action.is_empty() { "-" } else { &h.top_action };
            let rej = if h.top_reject.is_empty() { "-" } else { &h.top_reject };
            lines.push(format!(
                "  #{}: -{:.1}с [{}] pos=({:.1},{:.1},{:.1}) t={:.1}..{:.1}s sector={} phase={} act={} rej={}",
                idx + 1, h.lost_s, h.dominant_reason, h.pos[0], h.pos[1], h.pos[2],
                h.t_start_s, h.t_end_s, sector, phase, act, rej
            ));
        }
    }
    if !r.events_by_kind.is_empty() {
        let summary: Vec<String> = r.events_by_kind.iter().map(|(k, v)| format!("{k}={v}")).collect();
        lines.push(format!("События: {}", summary.join(", ")));
    }
    for e in r.recent_events.iter().take(8) {
        lines.push(format!(
            "  #{} [{}] pos=({:.1},{:.1},{:.1}) spd={:.1} act={} phase={} frames={} | {}",
            e.id, e.kind, e.player[0], e.player[1], e.player[2], e.speed, e.action, e.phase, e.has_frames, e.detail
        ));
    }
    lines.join("\n")
}

pub fn print_report(r: &TraceReport) {
    println!("{}", format_report(r));
}

pub(crate) fn format_state(s: &StateResponse) -> String {
    let topo = if s.topology.is_empty() { "-" } else { &s.topology };
    let flick = if s.flick_state.is_empty() { "-" } else { &s.flick_state };
    let replay = s.active_replay_id.as_deref().filter(|v| !v.is_empty()).unwrap_or("-");
    let mut lines = vec![
        format!(
            "attached={} focused={} player=({:.1},{:.1},{:.1}) spd={:.1} vy={:.1} ground={} coll={} view={}",
            s.attached, s.focused, s.player[0], s.player[1], s.player[2], s.speed, s.vy, s.grounded,
            s.counts.coll_shapes, s.counts.view_shapes
        ),
        format!(
            "scenario: mode={} active={:?} phase='{}' | objs={} enemies={} objectives={} exits={}",
            s.scenario.mode, s.scenario.active, s.scenario.phase,
            s.counts.objects, s.counts.enemies, s.counts.objectives, s.counts.exits
        ),
        format!(
            "route: mode={} gen={} reason='{}' clips={} stops={} first={:.1}m total={:.1}m jumps={} unreachable={} label={:?}",
            s.route.mode, s.route.generation, s.route.rebuild_reason, s.route.wall_clips,
            s.route.stops, s.route.first_m, s.route.total_m, s.route.jumps,
            s.route.unreachable, s.route.label
        ),
        format!(
            "walk: on={} parkour={} act='{}' bt={} stuck={}ms stop_dist={:.1}m stop_dy={:+.1}m BJ={:.1}m Roll={:.1}m ceil_ok={} arc_ok={} ceil_above={} wall_air={} aligned={} cam_v={:.1} cam_a={:.0} | sector={} leg={} ang={:+.0}° bj_rej='{}' aim_rej='{}'",
            s.walk.on, s.walk.parkour, s.walk.action, s.walk.backtracking, s.walk.stuck_ms,
            s.walk.stop_dist, s.walk.stop_dy,
            s.walk.bj_clear, s.walk.roll_clear, s.walk.ceil_ok, s.walk.arc_ok, s.walk.ceil_above,
            s.walk.wall_ahead_air, s.walk.aligned, s.walk.cam_vel, s.walk.cam_accel,
            s.walk.sector_id, s.walk.leg_idx, s.walk.goal_angle_deg, s.walk.bj_reject, s.walk.aim_reject
        ),
        format!(
            "3d: topology={} mpc_ms={:.2} eval_branches={} min_clearance={:.2}m flick_state={} active_replay_id={}",
            topo, s.mpc_ms, s.eval_branches, s.min_clearance, flick, replay
        ),
        format!(
            "locomotion: family={} vehicle={:?} frame={:?} detected={:?} src={} op={} archwing={} kdrive={} frames=[titania={} wukong={} nova={} volt={} gauss={} zephyr={} saryn={}]",
            if s.locomotion.active_family.is_empty() { "-" } else { &s.locomotion.active_family },
            s.locomotion.active_vehicle,
            s.locomotion.effective_frame,
            s.locomotion.detected_frame,
            LocomotionPolicy::format_frame_source(s.locomotion.policy.frame_source),
            s.locomotion.policy.allow_operator,
            s.locomotion.policy.allow_archwing,
            s.locomotion.policy.allow_kdrive,
            s.locomotion.policy.frames.titania,
            s.locomotion.policy.frames.wukong,
            s.locomotion.policy.frames.nova,
            s.locomotion.policy.frames.volt,
            s.locomotion.policy.frames.gauss,
            s.locomotion.policy.frames.zephyr,
            s.locomotion.policy.frames.saryn,
        ),
    ];
    if let Some(ref wp) = s.hud_waypoint {
        lines.push(format_hud_waypoint(wp));
    }
    lines.join("\n")
}

pub(crate) fn format_world(w: &WorldSnapshotResponse) -> String {
    let mut lines = vec![
        format!(
            "Мир: player=({:.1},{:.1},{:.1}) route=[{} gen={}] | Ballistic vh={:.1} vv={:.1} g={:.1} | Cam vel=(yaw={:+.2}, pitch={:+.2}) rad/s crit={} handoff={} | Respawn Pits={}",
            w.player[0], w.player[1], w.player[2], w.route_mode, w.route_gen,
            w.ballistic.bj_vh, w.ballistic.bj_vv, w.ballistic.gravity,
            w.camera.vel_yaw, w.camera.vel_pitch, w.camera.critical_active, w.camera.handoff_active,
            w.respawn_pits
        ),
        format!("Dynamic Obstacles ({}):", w.dynamic_obstacles.len()),
    ];
    for o in w.dynamic_obstacles.iter().take(15) {
        lines.push(format!(
            "  d={:4.1}m {:14} lo=({:.1},{:.1},{:.1}) hi=({:.1},{:.1},{:.1})",
            o.dist_m, o.kind, o.lo[0], o.lo[1], o.lo[2], o.hi[0], o.hi[1], o.hi[2]
        ));
    }
    lines.push(format!("Interactive Barriers ({}):", w.interactive_barriers.len()));
    for b in w.interactive_barriers.iter().take(10) {
        lines.push(format!(
            "  d={:4.1}m {:18} pos=({:.1},{:.1},{:.1})",
            b.dist_m, b.kind, b.pos[0], b.pos[1], b.pos[2]
        ));
    }
    lines.join("\n")
}

pub(crate) fn format_objects(o: &ObjectsResponse) -> String {
    let mut lines = vec![format!("Объектов найдено: {} (показано {})", o.total_matched, o.items.len())];
    for it in &o.items {
        lines.push(format!(
            "  d={:5.1}m dy={:+5.1}m pos=({:.1},{:.1},{:.1}) cats={:?} | {}",
            it.distance, it.dy, it.pos[0], it.pos[1], it.pos[2], it.categories, it.kind
        ));
    }
    lines.join("\n")
}

pub(crate) fn format_trace_samples(r: &TraceSamplesResponse) -> String {
    let mut lines = vec![format!(
        "Сэмплы: {} из {} (center_ts={:?})",
        r.items.len(),
        r.total_samples,
        r.center_ts_ms
    )];
    for s in &r.items {
        let ks: String = ['W', 'A', 'S', 'D', '^']
            .iter()
            .zip(s.keys)
            .map(|(c, on)| if on { *c } else { '.' })
            .collect();
        let sector = if s.sector_id.is_empty() { "-" } else { &s.sector_id };
        lines.push(format!(
            "  {:5.2}s pos=({:6.1},{:5.1},{:6.1}) spd={:4.1} g={} stuck={} cb={} aim={} arc_ok={} stop_dist={:4.1}m bj={:4.1} rl={:4.1} ang={:+4.0}° cam_vel={:.1} cam_accel={:.0} dyn_obs_near={} leg={} [{ks}] {} | bj={} aim={} sector={} | {}",
            s.t_s, s.player[0], s.player[1], s.player[2], s.speed,
            s.grounded as u8, s.stuck as u8, s.close_block as u8, s.aiming as u8, s.arc_ok as u8,
            s.stop_dist, s.bj_clear, s.roll_clear, s.goal_angle_deg,
            s.cam_vel, s.cam_accel, s.dyn_obs_near, s.leg_idx,
            s.action, s.bj_reject, s.aim_reject, sector, s.phase
        ));
    }
    lines.join("\n")
}

pub fn handle_live_cmd(port: u16, json_mode: bool, args: &[String]) -> Result<(), String> {
    match args[0].as_str() {
        "ping" => {
            let body = check(http_call(port, "GET", "/ping", None, 5))?;
            if json_mode { println!("{body}"); return Ok(()); }
            let p: PingResponse = serde_json::from_str(&body).map_err(|e| e.to_string())?;
            println!("OK v{} port={} attached={} err='{}'", p.version, p.port, p.attached, p.error);
        }
        "state" => {
            let body = check(http_call(port, "GET", "/state", None, 5))?;
            if json_mode { println!("{body}"); return Ok(()); }
            let s: StateResponse = serde_json::from_str(&body).map_err(|e| e.to_string())?;
            println!("{}", format_state(&s));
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
                    "Аудит коридора: checked={} · wall_clips={} · clearance min={:?}m avg={:?}m",
                    au.checked_segments, au.wall_clips.len(),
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
            println!("{}", format_world(&w));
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
            println!("{}", format_objects(&o));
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
        "trace" => {
            let sub = args.get(1).map(String::as_str).unwrap_or("report");
            match sub {
                "start" => {
                    let keep = args.iter().any(|a| a == "--keep");
                    let path = if keep { "/trace/start?keep=1" } else { "/trace/start" };
                    let body = check(http_call(port, "POST", path, None, 5))?;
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
                        "Сводка трассы ({} проб, {:.1} с): ср. {:.1} м/с · slow={:.1}% · aiming={:.1}с · close_block={:.1}с · rebuilds={} · wall_clips={}",
                        s.samples, s.duration_s, s.avg_speed, s.slow_pct, s.aiming_s, s.close_block_s, s.route_rebuilds, s.wall_clips_seen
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
                    println!("{}", format_trace_samples(&r));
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
                    "--aim" if i + 1 < rest.len() => { req.aim = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--autofire" if i + 1 < rest.len() => { req.autofire = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--primary" if i + 1 < rest.len() => { req.allow_primary = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--secondary" if i + 1 < rest.len() => { req.allow_secondary = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--melee" if i + 1 < rest.len() => { req.allow_melee = Some(parse_bool(&rest[i + 1])?); i += 2; }
                    "--scenario" if i + 1 < rest.len() => { req.scenario = Some(rest[i + 1].clone()); i += 2; }
                    "--profile" if i + 1 < rest.len() => { req.profile = Some(rest[i + 1].clone()); i += 2; }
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
                "OK: walk={} aim={} autofire={} loadout=[P:{} S:{} M:{}] scenario={}",
                s.walk.on, s.aim_on, s.autofire_on,
                s.loadout.primary, s.loadout.secondary, s.loadout.melee,
                s.scenario.mode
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
            let sub = args.get(1).map(String::as_str).ok_or("usage: wf-dev input key|click|move|moverel|type ...")?;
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
                "moverel" => {
                    let dx: i32 = args.get(2).ok_or("dx")?.parse().map_err(|_| "dx: int")?;
                    let dy: i32 = args.get(3).ok_or("dy")?.parse().map_err(|_| "dy: int")?;
                    let mut count = 1u32;
                    let mut interval_ms = 0u64;
                    let mut i = 4;
                    while i < args.len() {
                        if args[i] == "--count" && i + 1 < args.len() { count = args[i + 1].parse().unwrap_or(1); i += 2; }
                        else if args[i] == "--interval" && i + 1 < args.len() { interval_ms = args[i + 1].parse().unwrap_or(0); i += 2; }
                        else { i += 1; }
                    }
                    InputRequest::MoveRel { dx, dy, count, interval_ms }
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
                    println!("Миссия загружена: coll={} objectives={} enemies={} phase='{}'", st.counts.coll_shapes, st.counts.objectives, st.counts.enemies, st.scenario.phase);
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
                        println!("Миссия '{name}' загружена: coll={} objectives={} enemies={} phase='{}'", st.counts.coll_shapes, st.counts.objectives, st.counts.enemies, st.scenario.phase);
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
                    println!("В Орбитере: coll={} attached={}", st.counts.coll_shapes, st.attached);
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
                    println!("Миссия '{name}' перезапущена: coll={} objectives={} enemies={} phase='{}'", st.counts.coll_shapes, st.counts.objectives, st.counts.enemies, st.scenario.phase);
                }
                _ => return Err(format!("неизвестная подкоманда mission: {sub}")),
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
            return Err(format!("wf-bot не поднялся после reload за {timeout} с"));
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
                auto_aim: None,
                weakpoint_only: None,
                visible_only: None,
                aim_smoothness: None,
                aim_fov_deg: None,
                combat_range_m: None,
                auto_incarnon: None,
                auto_ads: None,
                autofire: Some(true),
                allow_primary: None,
                allow_secondary: None,
                allow_melee: None,
                scenario: None,
                profile: None,
                auto_dump: true,
                require_mission_success: true,
                mission: Some(name.clone()),
                ..RunRequest::default()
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
                let summary = http_call(port, "GET", "/trace/summary", None, 5)
                    .ok()
                    .and_then(|(code, sbody)| {
                        (code == 200)
                            .then(|| serde_json::from_str::<TraceSummaryResponse>(&sbody).ok())
                            .flatten()
                    });
                append_run_log(&runs_log_file(), &name, &res, summary.as_ref());
                if !json_mode {
                    println!("=== Bench {name} #{r_idx}/{runs}: {} ({:.1}с, {:.1}м, {:.1}м/с, wh={}, bt={}) ===",
                        res.stop_reason, run_elapsed(&res), res.report.distance_m, res.report.avg_speed,
                        res.report.counters.wall_hits, res.report.counters.backtracks);
                    if let Some(s) = res.gameplay_s { println!("Игровой таймер (загрузка → эвакуация): {s:.2} с"); }
                    print_report(&res.report);
                    if let Some(sum) = summary {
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
                results.push(res);
            }
            if json_mode {
                println!("{}", serde_json::to_string(&results).unwrap());
                return Ok(());
            }
            let completes: Vec<f32> = results.iter().filter(|r| r.stop_reason == "mission_complete").map(run_elapsed).collect();
            let gameplay: Vec<f64> = results.iter().filter(|r| r.stop_reason == "mission_complete")
                .filter_map(|r| r.gameplay_s).collect();
            println!("Игровой таймер (загрузка → эвакуация): <70 с {}/{runs}, <60 с {}/{runs}, измерено {}",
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

fn is_already_in_mission(port: u16) -> bool {
    check(http_call(port, "GET", "/state", None, 2))
        .ok()
        .and_then(|body| serde_json::from_str::<StateResponse>(&body).ok())
        .is_some_and(|st| is_mission_loaded_state(&st))
}

fn launch_steps(port: u16, steps: &[String]) -> Result<(), String> {
    check(http_call(port, "POST", "/mission/arm", Some("{}"), 5))?;
    for step in steps {
        // Never fire stray star-chart LMB clicks once the mission has already loaded
        // (e.g. when `ui_vision` clicked the node right before timing out).
        if is_already_in_mission(port) {
            break;
        }
        exec_mission_step(port, step)?;
    }
    Ok(())
}

fn wait_player_control(port: u16) {
    let start = std::time::Instant::now();
    let deadline = start + Duration::from_secs(9);
    let mut next_skip_tap = start + Duration::from_millis(120);
    while std::time::Instant::now() < deadline {
        if check(http_call(port, "GET", "/mission/ready", None, 2)).is_ok_and(|body| body == "true") {
            break;
        }
        // Proactively tap `space` during the first 7 s after mission load: Warframe's `EE.log`
        // stdio buffer can hold `ShipApproach Start` until cutscene end on warm cached loads,
        // starving `eelog.rs`; `space` opens & confirms "Skip Cinematic?" with zero pause-menu risk.
        let now = std::time::Instant::now();
        if now >= next_skip_tap && now.duration_since(start) < Duration::from_secs(7) {
            let _ = http_call(port, "POST", "/input", Some(r#"{"kind":"key","key":"space","hold_ms":80}"#), 1);
            next_skip_tap = now + Duration::from_millis(240);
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

fn load_tune_presets_dyn(path: &std::path::Path) -> std::collections::BTreeMap<String, serde_json::Value> {
    std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save_tune_presets_dyn(path: &std::path::Path, map: &std::collections::BTreeMap<String, serde_json::Value>) -> Result<(), String> {
    let text = serde_json::to_string_pretty(map).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| format!("write {}: {e}", path.display()))
}

fn is_orbiter_state(st: &StateResponse) -> bool {
    st.attached
        && st.counts.coll_shapes > 0
        && st.counts.objectives == 0
        && st.counts.exits == 0
        && st.counts.enemies <= 2
}

fn is_mission_loaded_state(st: &StateResponse) -> bool {
    st.attached
        && st.counts.coll_shapes > 0
        && (st.counts.objectives > 0 || st.counts.enemies > 0)
}

fn wait_orbiter(port: u16, timeout_s: u64) -> Result<StateResponse, String> {
    let deadline = std::time::Instant::now() + Duration::from_secs(timeout_s.clamp(5, 120));
    while std::time::Instant::now() < deadline {
        if let Ok(body) = check(http_call(port, "GET", "/state", None, 5)) {
            if let Ok(st) = serde_json::from_str::<StateResponse>(&body) {
                if is_orbiter_state(&st) {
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
        if is_orbiter_state(&st) {
            let _ = exec_mission_step(port, "click:0.920,0.935");
            std::thread::sleep(Duration::from_millis(700));
            return Ok(st);
        }
        if st.counts.coll_shapes > 0 {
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
    std::thread::sleep(Duration::from_millis(2500));
    let _ = exec_mission_step(port, "click:0.920,0.935");
    std::thread::sleep(Duration::from_millis(2000));
    let _ = exec_mission_step(port, "click:0.920,0.935");
    std::thread::sleep(Duration::from_millis(800));
    Ok(st)
}

fn wait_mission_loaded(port: u16, timeout_s: u64) -> Result<StateResponse, String> {
    let deadline = std::time::Instant::now() + Duration::from_secs(timeout_s.clamp(5, 180));
    let mut left_orbiter = false;
    let mut next_skip_tap = std::time::Instant::now();
    while std::time::Instant::now() < deadline {
        if let Ok(body) = check(http_call(port, "GET", "/state", None, 5)) {
            if let Ok(st) = serde_json::from_str::<StateResponse>(&body) {
                if is_mission_loaded_state(&st) {
                    return Ok(st);
                }
                if st.attached && !is_orbiter_state(&st) {
                    left_orbiter = true;
                }
                // Once we have left the Orbiter into mission loading / ShipApproach, tap `space`
                // proactively so buffered EE.log or late CaptureTarget spawns never delay intro
                // skip by 4-7 s (harmless no-op during ProgressInputFilter loading screen).
                if left_orbiter && st.attached && std::time::Instant::now() >= next_skip_tap {
                    let _ = http_call(port, "POST", "/input", Some(r#"{"kind":"key","key":"space","hold_ms":80}"#), 1);
                    next_skip_tap = std::time::Instant::now() + Duration::from_millis(240);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(format!("миссия не загрузилась за {timeout_s} с"))
}

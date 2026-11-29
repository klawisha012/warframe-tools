//! Лаборатория манёвров: `wf-dev probe <kind> --n N` в открытом месте повторяет приём N раз
//! (разгон → приём → выбег → разворот) под 100 Гц записью; запись калибрует профиль физики.

use super::{hf_record, RUN_CANCEL};
use crate::input_arbiter::{publish_nav, ActionPulse, NavIntent};
use crate::Shared;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::RwLock;
use std::time::{Duration, Instant};

/// Пока идёт проба, `walk.rs` не публикует пустой `NavIntent`.
pub static PROBE_ACTIVE: AtomicBool = AtomicBool::new(false);

pub const KINDS: [&str; 10] =
    ["sprint", "roll", "slide", "bj", "bj_roll", "bj_ctrl_roll", "bj_glide_roll", "bj_glide", "bj_brake", "bj_slam"];

/// Импульсы приёма: (задержка от начала приёма, импульс). Длительности удержаний ПКМ/Ctrl — отдельно.
fn script(kind: &str) -> (Vec<(u64, ActionPulse)>, u64, u64) {
    use ActionPulse::*;
    // (импульсы, удержание ПКМ мс, удержание приседа мс)
    match kind {
        "roll" => (vec![(0, GroundRoll)], 0, 0),
        "slide" => (vec![], 0, 700),
        "bj" => (vec![(0, BulletJump)], 0, 0),
        "bj_roll" => (vec![(0, BulletJump), (130, AirRoll)], 0, 0),
        "bj_ctrl_roll" => (vec![(0, BulletJump), (130, RollCtrlShift)], 0, 0),
        "bj_glide_roll" => (vec![(0, BulletJump), (90, GlideRoll { glide_ms: 60, ctrl: true })], 0, 0),
        "bj_glide" => (vec![(0, BulletJump)], 700, 0),
        "bj_brake" => (vec![(0, BulletJump), (350, BrakeDoubleJump)], 0, 0),
        "bj_slam" => (vec![(0, BulletJump), (350, MeleeE)], 0, 0),
        _ => (vec![], 0, 0),
    }
}

fn focused(shared: &RwLock<Shared>) -> bool {
    shared.read().unwrap().snapshot.as_ref().is_some_and(|s| !s.hidden && crate::aim::game_focused(s.pid))
}

fn player(shared: &RwLock<Shared>) -> Option<[f32; 3]> {
    let s = shared.read().unwrap().snapshot.as_ref().map(|s| s.player)?;
    Some(crate::LIVE_PLAYER.read().unwrap().unwrap_or(s))
}

/// Держит намерение `dur_ms`, переотправляя его каждые 20 мс (импульсы — один раз в начале).
fn hold(shared: &RwLock<Shared>, mut intent: NavIntent, dir: [f32; 2], dur_ms: u64, extra: &[(u64, ActionPulse)], rmb_ms: u64, crouch_ms: u64) -> bool {
    let t0 = Instant::now();
    let mut sent = vec![false; extra.len()];
    while t0.elapsed() < Duration::from_millis(dur_ms) {
        if RUN_CANCEL.load(Ordering::SeqCst) || !focused(shared) {
            return false;
        }
        let el = t0.elapsed().as_millis() as u64;
        let Some(p) = player(shared) else { return false };
        intent.look_pt = Some([p[0] + dir[0] * 40.0, p[1] + 1.6, p[2] + dir[1] * 40.0]);
        intent.aim_glide = el < rmb_ms;
        intent.crouch_slide = el < crouch_ms;
        intent.pulses = extra.iter().zip(sent.iter_mut()).filter(|((at, _), s)| !**s && el >= *at).map(|((_, p), s)| { *s = true; *p }).collect();
        publish_nav(intent.clone());
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

pub fn run(shared: &RwLock<Shared>, kind: &str, n: u32) -> Result<serde_json::Value, String> {
    if !KINDS.contains(&kind) {
        return Err(format!("неизвестный приём '{kind}', доступны: {}", KINDS.join(", ")));
    }
    if !focused(shared) {
        return Err("окно Warframe не в фокусе".into());
    }
    let p0 = player(shared).ok_or("нет снимка игры")?;
    let m = shared.read().unwrap().snapshot.as_ref().map(|s| s.matrix).ok_or("нет снимка")?;
    let m = crate::LIVE.read().unwrap().unwrap_or(m);
    let fl = (m[3].hypot(m[11])).max(1e-6);
    let mut dir = [m[3] / fl, m[11] / fl];

    let prev_walk = crate::walk::WALK.lock().unwrap().on;
    let prev_aim = crate::aim::AIM.lock().unwrap().on;
    crate::walk::WALK.lock().unwrap().on = false;
    crate::aim::AIM.lock().unwrap().on = false;
    RUN_CANCEL.store(false, Ordering::SeqCst);
    PROBE_ACTIVE.store(true, Ordering::SeqCst);
    hf_record::start("probe", kind);

    let (pulses, rmb_ms, crouch_ms) = script(kind);
    let run = NavIntent { active: true, keys: [true, false, false, false, true], ..Default::default() };
    let idle = NavIntent { active: true, ..Default::default() };
    let mut done = 0u32;
    let mut reason = "ok";
    for _ in 0..n {
        let ok = hold(shared, idle.clone(), dir, 500, &[], 0, 0) // довернуть камеру
            && hold(shared, run.clone(), dir, 900, &[], 0, 0) // разгон
            && hold(shared, run.clone(), dir, 1200, &pulses, rmb_ms, crouch_ms) // приём + выбег
            && hold(shared, idle.clone(), dir, 300, &[], 0, 0);
        if !ok {
            reason = if RUN_CANCEL.load(Ordering::SeqCst) { "cancelled" } else { "focus_lost" };
            break;
        }
        done += 1;
        dir = [-dir[0], -dir[1]];
    }
    publish_nav(NavIntent::default());
    PROBE_ACTIVE.store(false, Ordering::SeqCst);
    crate::walk::WALK.lock().unwrap().on = prev_walk;
    crate::aim::AIM.lock().unwrap().on = prev_aim;
    let p1 = player(shared).unwrap_or(p0);
    let saved = hf_record::stop(reason, 0.0, 0.0);
    Ok(serde_json::json!({
        "kind": kind, "reps": done, "stop_reason": reason,
        "drift_m": (p1[0] - p0[0]).hypot(p1[2] - p0[2]),
        "recording": saved.map(|(d, _)| d.to_string_lossy().into_owned()),
    }))
}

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

/// Самая длинная свободная прямая из точки `p`: капсула на высоте пояса и пол под ногами каждые 2 м (до 40 м).
fn best_runway(p: [f32; 3]) -> Option<([f32; 2], f32)> {
    let g = crate::router::COLLISION.read().unwrap().clone().or_else(|| crate::router::GEOM.read().unwrap().clone())?;
    let cap = crate::geometry::Capsule { radius: 0.45, height: 1.2 };
    (0..24)
        .map(|k| {
            let a = k as f32 * std::f32::consts::TAU / 24.0;
            let d = [a.sin(), a.cos()];
            let mut free = 0.0f32;
            while free < 40.0 {
                let (s0, s1) = (free, free + 2.0);
                let at = |s: f32, y: f32| [p[0] + d[0] * s, p[1] + y, p[2] + d[1] * s];
                let floor = g.blocked(at(s1, 0.4), at(s1, -1.2));
                if g.capsule_blocked(at(s0, 0.5), at(s1, 0.5), cap) || !floor {
                    break;
                }
                free = s1;
            }
            (d, free)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

pub fn run(shared: &RwLock<Shared>, kind: &str, n: u32) -> Result<serde_json::Value, String> {
    if !KINDS.contains(&kind) {
        return Err(format!("неизвестный приём '{kind}', доступны: {}", KINDS.join(", ")));
    }
    if !focused(shared) {
        return Err("окно Warframe не в фокусе".into());
    }
    let p0 = player(shared).ok_or("нет снимка игры")?;
    // Взад-вперёд по самой длинной свободной прямой: на разгон и выбег нужно ~25 м.
    let (mut dir, runway) = best_runway(p0).ok_or("нет геометрии уровня")?;
    if runway < 14.0 {
        return Err(format!("мало места для пробы: самая длинная свободная прямая {runway:.0} м (нужно ≥ 14 м)"));
    }
    // Разгон 0.6 с (~4 м), выбег — сколько позволяет прямая при ~18 м/с.
    let coast_ms = (((runway - 6.0) / 18.0) * 1000.0).clamp(500.0, 1200.0) as u64;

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
            && hold(shared, run.clone(), dir, 600, &[], 0, 0) // разгон
            && hold(shared, run.clone(), dir, coast_ms, &pulses, rmb_ms, crouch_ms) // приём + выбег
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
        "kind": kind, "reps": done, "stop_reason": reason, "runway_m": runway,
        "drift_m": (p1[0] - p0[0]).hypot(p1[2] - p0[2]),
        "recording": saved.map(|(d, _)| d.to_string_lossy().into_owned()),
    }))
}

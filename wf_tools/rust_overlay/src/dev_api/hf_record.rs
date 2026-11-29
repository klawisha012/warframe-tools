//! Живой 100 Гц сэмплер для `recording.rs`: позиция, камера, нажатия, «на земле», контакт со стеной.
//! Нажатия читаются `GetAsyncKeyState` только при фокусе Warframe и только во время явно включённой записи.

use crate::recording::{self, HfSample, RecordMeta, KEY_VKS};
use crate::Shared;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(key: i32) -> i16;
}

const MAX_HF: usize = 60_000; // 10 мин на 100 Гц

struct Session {
    meta: RecordMeta,
    t0: Instant,
    samples: Vec<HfSample>,
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
static SESSION: Mutex<Option<Session>> = Mutex::new(None);

pub fn start(mode: &str, label: &str) {
    let started_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let id = format!("{started_ms}_{mode}{}", if label.is_empty() { String::new() } else { format!("_{label}") });
    let aim = *crate::aim::AIM.lock().unwrap();
    *SESSION.lock().unwrap() = Some(Session {
        meta: RecordMeta {
            id,
            label: label.to_owned(),
            mode: mode.to_owned(),
            started_ms,
            loadout: format!("{:?}", aim.loadout),
            ..Default::default()
        },
        t0: Instant::now(),
        samples: Vec::with_capacity(12_000),
    });
    ACTIVE.store(true, Ordering::SeqCst);
}

/// Останавливает запись и сохраняет её. Возвращает каталог записи.
pub fn stop(stop_reason: &str, distance_m: f32, net_speed: f32) -> Option<(PathBuf, RecordMeta)> {
    ACTIVE.store(false, Ordering::SeqCst);
    let mut sess = SESSION.lock().unwrap().take()?;
    if sess.samples.len() < 10 {
        return None;
    }
    sess.meta.samples = sess.samples.len();
    sess.meta.duration_s = sess.samples.last().map_or(0.0, |s| s.t_ms as f32 / 1000.0);
    sess.meta.stop_reason = stop_reason.to_owned();
    sess.meta.distance_m = distance_m;
    sess.meta.net_speed = net_speed;
    let dir = recording::recordings_root().join(&sess.meta.id);
    match recording::save(&dir, &sess.meta, &sess.samples) {
        Ok(()) => {
            // Онлайн-самокалибровка: каждый прогон бота уточняет профиль физики фрейма.
            if sess.meta.mode == "bot" || sess.meta.mode == "probe" {
                if let Some(m) = recording::calibrate_after_run(&sess.meta, &sess.samples) {
                    *crate::walk::PHYSICS.write().unwrap() = m;
                }
            }
            Some((dir, sess.meta))
        }
        Err(e) => {
            eprintln!("hf_record: {e}");
            None
        }
    }
}

use crate::reader::eye_from_matrix;

/// Направление камеры из view-projection: строка w клип-пространства растёт вдоль взгляда.
fn yaw_pitch(m: &[f32; 16]) -> (f32, f32) {
    let f = [m[3], m[7], m[11]];
    let len = (f[0] * f[0] + f[1] * f[1] + f[2] * f[2]).sqrt();
    if !len.is_finite() || len < 1e-6 {
        return (0.0, 0.0);
    }
    (f[0].atan2(f[2]), (f[1] / len).clamp(-1.0, 1.0).asin())
}

fn wall_contact(g: &crate::geometry::Geometry, p: [f32; 3]) -> bool {
    (0..8).any(|k| {
        let a = k as f32 * std::f32::consts::FRAC_PI_4;
        let o = [p[0], p[1] + 0.9, p[2]];
        g.blocked(o, [o[0] + a.sin() * 0.55, o[1], o[2] + a.cos() * 0.55])
    })
}

pub fn spawn(shared: Arc<RwLock<Shared>>) {
    std::thread::spawn(move || {
        let mut hist: std::collections::VecDeque<(Instant, [f32; 3])> = std::collections::VecDeque::new();
        let mut tile = String::new();
        let mut k: u64 = 0;
        loop {
            std::thread::sleep(Duration::from_millis(10));
            if !ACTIVE.load(Ordering::Relaxed) {
                hist.clear();
                continue;
            }
            k += 1;
            let snap = shared.read().unwrap().snapshot.clone();
            let Some(snap) = snap else { continue };
            let now = Instant::now();
            let pos = crate::LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
            let m = crate::LIVE.read().unwrap().unwrap_or(snap.matrix);
            let (yaw, pitch) = yaw_pitch(&m);
            // vy по окну ≥ 50 мс (как в walk.rs): между соседними пробами позиция может не обновиться, и флаг «на земле» мигал.
            hist.push_back((now, pos));
            while hist.len() > 2 && now.saturating_duration_since(hist[1].0) >= Duration::from_millis(50) {
                hist.pop_front();
            }
            let vy = hist.front().map_or(0.0, |(t, p)| {
                let dt = now.saturating_duration_since(*t).as_secs_f32();
                if dt > 0.03 { (pos[1] - p[1]) / dt } else { 0.0 }
            });
            let focused = !snap.hidden && crate::aim::game_focused(snap.pid);
            let mut keys = 0u32;
            if focused {
                for (bit, vk) in KEY_VKS.iter().enumerate() {
                    if unsafe { GetAsyncKeyState(*vk) } as u16 & 0x8000 != 0 {
                        keys |= 1 << bit;
                    }
                }
            }
            let geom = crate::router::COLLISION.read().unwrap().clone().or_else(|| crate::router::GEOM.read().unwrap().clone());
            let dyn_obs = crate::router::DYNAMIC_OBSTACLES.read().unwrap().clone();
            let grounded = crate::walk_core::is_grounded_with_dynamic(geom.as_deref(), &dyn_obs, None, pos, vy);
            let wall = geom.as_deref().is_some_and(|g| wall_contact(g, pos));
            if k % 10 == 0 || tile.is_empty() {
                tile = crate::cache::locate_tile(pos).map_or_else(String::new, |(t, _)| t.tile_id);
            }
            let tel = crate::walk::telemetry();
            let phase = crate::scenarios::STATUS.lock().unwrap().phase.to_owned();
            let energy = crate::LIVE_VITALS.read().unwrap().energy.unwrap_or(-1.0);
            let mut g = SESSION.lock().unwrap();
            let Some(sess) = g.as_mut() else { continue };
            if sess.samples.len() >= MAX_HF {
                continue;
            }
            sess.samples.push(HfSample {
                t_ms: now.saturating_duration_since(sess.t0).as_millis() as u32,
                pos,
                eye: eye_from_matrix(&m).unwrap_or(pos),
                yaw,
                pitch,
                keys,
                grounded,
                wall,
                operator: snap.in_operator,
                energy,
                phase,
                tile: tile.clone(),
                action: if crate::walk::active() { tel.action.clone() } else { String::new() },
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eye_is_the_null_point_of_clip_x_y_w() {
        // x = px - 3, y = py - 5, w = pz + 2 -> камера в (3, 5, -2).
        let mut m = [0.0f32; 16];
        m[0] = 1.0;
        m[12] = -3.0;
        m[5] = 1.0;
        m[13] = -5.0;
        m[11] = 1.0;
        m[15] = 2.0;
        let e = eye_from_matrix(&m).unwrap();
        assert!((e[0] - 3.0).abs() < 1e-4 && (e[1] - 5.0).abs() < 1e-4 && (e[2] + 2.0).abs() < 1e-4, "{e:?}");
    }

    #[test]
    fn yaw_pitch_reads_view_direction_from_projection_w_row() {
        // w = dot(p, (0.6, 0, 0.8)): взгляд вдоль (+0.6, 0, +0.8) -> yaw = atan2(0.6, 0.8), pitch = 0.
        let mut m = [0.0f32; 16];
        m[3] = 0.6;
        m[7] = 0.0;
        m[11] = 0.8;
        let (y, p) = yaw_pitch(&m);
        assert!((y - 0.6f32.atan2(0.8)).abs() < 1e-5 && p.abs() < 1e-5);
        m[7] = 0.75; // наклон вверх
        let (_, p2) = yaw_pitch(&m);
        assert!(p2 > 0.5);
    }
}

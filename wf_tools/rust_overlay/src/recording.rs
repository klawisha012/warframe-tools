//! Высокочастотная (100 Гц) запись прогона и её разметка на манёвры.
//! Общий модуль: живой сэмплер в `warframe-overlay` (`dev_api/hf_record.rs`) пишет, `wf-dev record ...` читает и анализирует.
//! Формат один для бота и человека: нажатия берутся из `GetAsyncKeyState`, который видит и `SendInput` бота, и клавиатуру человека.
#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

// Биты `HfSample::keys` (игровые бинды по умолчанию).
pub const K_W: u32 = 1 << 0;
pub const K_A: u32 = 1 << 1;
pub const K_S: u32 = 1 << 2;
pub const K_D: u32 = 1 << 3;
pub const K_SHIFT: u32 = 1 << 4;
pub const K_CTRL: u32 = 1 << 5;
pub const K_SPACE: u32 = 1 << 6;
pub const K_LMB: u32 = 1 << 7;
pub const K_RMB: u32 = 1 << 8;
pub const K_E: u32 = 1 << 9;
pub const K_X: u32 = 1 << 10;
pub const K_F: u32 = 1 << 11;
pub const K_R: u32 = 1 << 12;
pub const K_1: u32 = 1 << 13; // 1..5 -> биты 13..17
pub const K_5: u32 = 1 << 17;

/// Виртуальные коды Win32 в порядке битов выше.
pub const KEY_VKS: [i32; 18] = [
    0x57, 0x41, 0x53, 0x44, 0x10, 0x11, 0x20, 0x01, 0x02, 0x45, 0x58, 0x46, 0x52, 0x31, 0x32, 0x33, 0x34, 0x35,
];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HfSample {
    pub t_ms: u32,
    pub pos: [f32; 3],
    /// Направление камеры: рысканье (рад, atan2(fx, fz)) и тангаж (рад, + вверх).
    pub yaw: f32,
    pub pitch: f32,
    pub keys: u32,
    pub grounded: bool,
    /// Капсула касается стены (горизонтальные лучи 0.55 м на высоте пояса).
    pub wall: bool,
    pub operator: bool,
    pub energy: f32,
    pub phase: String,
    pub tile: String,
    /// Метка действия бота (пусто, если ведёт человек).
    pub action: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordMeta {
    pub id: String,
    pub label: String,
    /// "bot" | "human"
    pub mode: String,
    pub started_ms: u64,
    pub duration_s: f32,
    pub samples: usize,
    pub distance_m: f32,
    pub net_speed: f32,
    pub stop_reason: String,
    pub loadout: String,
}

pub fn recordings_root() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("warframe-overlay").join("recordings")
}

pub fn save(dir: &Path, meta: &RecordMeta, samples: &[HfSample]) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("mkdir {}: {e}", dir.display()))?;
    let mut body = String::with_capacity(samples.len() * 200);
    for s in samples {
        body.push_str(&serde_json::to_string(s).map_err(|e| e.to_string())?);
        body.push('\n');
    }
    std::fs::write(dir.join("samples.jsonl"), body).map_err(|e| format!("write samples: {e}"))?;
    let m = serde_json::to_string_pretty(meta).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("meta.json"), m).map_err(|e| format!("write meta: {e}"))
}

pub fn load(dir: &Path) -> Result<(RecordMeta, Vec<HfSample>), String> {
    let meta: RecordMeta = std::fs::read_to_string(dir.join("meta.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let raw = std::fs::read_to_string(dir.join("samples.jsonl")).map_err(|e| format!("read {}: {e}", dir.display()))?;
    let samples = raw.lines().filter(|l| !l.trim().is_empty()).filter_map(|l| serde_json::from_str(l).ok()).collect();
    Ok((meta, samples))
}

/// Все записи, новые первыми.
pub fn list() -> Vec<(PathBuf, RecordMeta)> {
    let Ok(rd) = std::fs::read_dir(recordings_root()) else { return Vec::new() };
    let mut v: Vec<(PathBuf, RecordMeta)> = rd
        .flatten()
        .filter(|e| e.path().join("samples.jsonl").exists())
        .map(|e| {
            let p = e.path();
            let m = std::fs::read_to_string(p.join("meta.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
            (p, m)
        })
        .collect();
    v.sort_by(|a, b| b.1.started_ms.cmp(&a.1.started_ms).then_with(|| b.0.cmp(&a.0)));
    v
}

/// `id` — имя каталога, префикс имени, или `last` / `last-N`.
pub fn resolve(id: &str) -> Option<PathBuf> {
    let all = list();
    if let Some(rest) = id.strip_prefix("last") {
        let n: usize = rest.trim_start_matches('-').parse().unwrap_or(0);
        return all.get(n).map(|(p, _)| p.clone());
    }
    all.into_iter()
        .find(|(p, _)| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(id)))
        .map(|(p, _)| p)
}

// ---------- Анализ ----------

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Maneuver {
    pub t_ms: u32,
    pub kind: String,
    pub pos: [f32; 3],
    /// Горизонтальная скорость за 50 мс до события.
    pub v_before: f32,
    /// Пик горизонтальной скорости в окне 400 мс после.
    pub v_peak: f32,
    /// Средняя горизонтальная скорость за 500 мс после.
    pub v_mean_500: f32,
    /// Горизонтальное смещение через 300 и 600 мс.
    pub d_300: f32,
    pub d_600: f32,
    /// Время до следующего касания земли (0, если событие на земле и сразу на земле).
    pub air_ms: u32,
    /// Для полёта с ПКМ — длительность удержания.
    pub hold_ms: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct KindStats {
    pub n: usize,
    pub v_gain_med: f32,
    pub v_peak_med: f32,
    pub v_mean_500_med: f32,
    pub d_600_med: f32,
    pub air_ms_med: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Analysis {
    pub duration_s: f32,
    pub distance_m: f32,
    pub avg_speed: f32,
    pub grounded_pct: f32,
    pub wall_pct: f32,
    /// Секунды в корзинах горизонтальной скорости: <4, 4..9, 9..15, 15..22, >=22 м/с.
    pub speed_buckets_s: [f32; 5],
    pub per_kind: BTreeMap<String, KindStats>,
    /// Манёвров в 10 с.
    pub cadence_per_10s: f32,
    /// Пиковое угловое ускорение камеры (p95), рад/с².
    pub cam_accel_p95: f32,
    pub maneuvers: Vec<Maneuver>,
}

fn hspeed(s: &[HfSample], i: usize) -> f32 {
    // Центральная разность по ±2 пробам; телепорты (> 45 м/с) обнуляются.
    let a = i.saturating_sub(2);
    let b = (i + 2).min(s.len().saturating_sub(1));
    if b <= a {
        return 0.0;
    }
    let dt = s[b].t_ms.saturating_sub(s[a].t_ms) as f32 / 1000.0;
    if dt <= 0.0 {
        return 0.0;
    }
    let v = (s[b].pos[0] - s[a].pos[0]).hypot(s[b].pos[2] - s[a].pos[2]) / dt;
    if v.is_finite() && v <= 45.0 { v } else { 0.0 }
}

fn median(mut v: Vec<f32>) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

fn wrap_pi(a: f32) -> f32 {
    let mut x = a;
    while x > std::f32::consts::PI { x -= std::f32::consts::TAU; }
    while x < -std::f32::consts::PI { x += std::f32::consts::TAU; }
    x
}

/// Разметка манёвров по фронтам клавиш и состоянию «на земле».
pub fn analyze(s: &[HfSample]) -> Analysis {
    let n = s.len();
    let mut out = Analysis::default();
    if n < 3 {
        return out;
    }
    let speeds: Vec<f32> = (0..n).map(|i| hspeed(s, i)).collect();
    let dur = s[n - 1].t_ms.saturating_sub(s[0].t_ms) as f32 / 1000.0;
    let dt = dur / (n - 1) as f32;
    let mut dist = 0.0;
    for i in 1..n {
        let d = (s[i].pos[0] - s[i - 1].pos[0]).hypot(s[i].pos[2] - s[i - 1].pos[2]);
        if d < 2.0 { dist += d; }
    }
    out.duration_s = dur;
    out.distance_m = dist;
    out.avg_speed = if dur > 0.0 { dist / dur } else { 0.0 };
    out.grounded_pct = s.iter().filter(|x| x.grounded).count() as f32 * 100.0 / n as f32;
    out.wall_pct = s.iter().filter(|x| x.wall).count() as f32 * 100.0 / n as f32;
    for &v in &speeds {
        let b = if v < 4.0 { 0 } else if v < 9.0 { 1 } else if v < 15.0 { 2 } else if v < 22.0 { 3 } else { 4 };
        out.speed_buckets_s[b] += dt;
    }
    // Угловое ускорение камеры по рысканью/тангажу.
    let mut acc = Vec::with_capacity(n);
    for i in 2..n {
        let dt1 = (s[i].t_ms.saturating_sub(s[i - 1].t_ms)).max(1) as f32 / 1000.0;
        let dt0 = (s[i - 1].t_ms.saturating_sub(s[i - 2].t_ms)).max(1) as f32 / 1000.0;
        let w1 = wrap_pi(s[i].yaw - s[i - 1].yaw).hypot(s[i].pitch - s[i - 1].pitch) / dt1;
        let w0 = wrap_pi(s[i - 1].yaw - s[i - 2].yaw).hypot(s[i - 1].pitch - s[i - 2].pitch) / dt0;
        acc.push(((w1 - w0) / dt1).abs());
    }
    acc.sort_by(|a, b| a.total_cmp(b));
    out.cam_accel_p95 = acc.get(((acc.len().saturating_sub(1)) as f32 * 0.95) as usize).copied().unwrap_or(0.0);

    let idx_after = |i: usize, ms: u32| -> usize {
        let t = s[i].t_ms + ms;
        (i..n).find(|&j| s[j].t_ms >= t).unwrap_or(n - 1)
    };
    let disp = |i: usize, j: usize| (s[j].pos[0] - s[i].pos[0]).hypot(s[j].pos[2] - s[i].pos[2]);
    let rising = |i: usize, k: u32| s[i].keys & k != 0 && s[i - 1].keys & k == 0;
    let mut last_bj_ms: Option<u32> = None;
    for i in 1..n {
        let air = !s[i - 1].grounded;
        let mut kinds: Vec<(&str, u32)> = Vec::new();
        if rising(i, K_SPACE) {
            if s[i].keys & K_CTRL != 0 && !air {
                kinds.push(("bullet_jump", 0));
                last_bj_ms = Some(s[i].t_ms);
            } else if air {
                kinds.push(("double_jump", 0));
            } else {
                kinds.push(("jump", 0));
            }
        }
        if rising(i, K_SHIFT) {
            let ctrl = s[i].keys & K_CTRL != 0;
            kinds.push((match (air, ctrl) {
                (true, true) => "air_roll_ctrl_shift",
                (true, false) => "air_roll",
                (false, _) => "ground_roll",
            }, 0));
        }
        if rising(i, K_RMB) && air {
            let end = (i..n).find(|&j| s[j].keys & K_RMB == 0 || s[j].grounded).unwrap_or(n - 1);
            let hold = s[end].t_ms - s[i].t_ms;
            let after_bj = last_bj_ms.is_some_and(|t| s[i].t_ms - t <= 250);
            kinds.push((if after_bj { "glide_after_bj" } else { "glide" }, hold));
        }
        if rising(i, K_E) && air {
            kinds.push(("air_melee", 0));
        }
        if rising(i, K_CTRL) && !air && s[i].keys & K_SPACE == 0 {
            kinds.push(("slide", 0));
        }
        for (kind, hold) in kinds {
            let j3 = idx_after(i, 300);
            let j4 = idx_after(i, 400);
            let j5 = idx_after(i, 500);
            let j6 = idx_after(i, 600);
            // Окно [-70, -20] мс: центральная разность ±2 пробы не захватывает само событие.
            let before: Vec<f32> = (i.saturating_sub(12)..i).filter(|&j| (20..=70).contains(&(s[i].t_ms - s[j].t_ms))).map(|j| speeds[j]).collect();
            let v_before = if before.is_empty() { speeds[i] } else { before.iter().sum::<f32>() / before.len() as f32 };
            let v_peak = speeds[i..=j4].iter().cloned().fold(0.0, f32::max);
            let v_mean_500 = speeds[i..=j5].iter().sum::<f32>() / (j5 - i + 1) as f32;
            let land = (i + 1..n).find(|&j| s[j].grounded && j > i + 2).unwrap_or(i);
            out.maneuvers.push(Maneuver {
                t_ms: s[i].t_ms,
                kind: kind.to_owned(),
                pos: s[i].pos,
                v_before,
                v_peak,
                v_mean_500,
                d_300: disp(i, j3),
                d_600: disp(i, j6),
                air_ms: s[land].t_ms.saturating_sub(s[i].t_ms),
                hold_ms: hold,
            });
        }
    }
    let mut by: BTreeMap<String, Vec<&Maneuver>> = BTreeMap::new();
    for m in &out.maneuvers {
        by.entry(m.kind.clone()).or_default().push(m);
    }
    for (k, ms) in by {
        out.per_kind.insert(k, KindStats {
            n: ms.len(),
            v_gain_med: median(ms.iter().map(|m| m.v_peak - m.v_before).collect()),
            v_peak_med: median(ms.iter().map(|m| m.v_peak).collect()),
            v_mean_500_med: median(ms.iter().map(|m| m.v_mean_500).collect()),
            d_600_med: median(ms.iter().map(|m| m.d_600).collect()),
            air_ms_med: median(ms.iter().map(|m| m.air_ms as f32).collect()),
        });
    }
    out.cadence_per_10s = if dur > 0.0 { out.maneuvers.len() as f32 * 10.0 / dur } else { 0.0 };
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(t_ms: u32, x: f32, keys: u32, grounded: bool) -> HfSample {
        HfSample { t_ms, pos: [x, 0.0, 0.0], keys, grounded, ..Default::default() }
    }

    #[test]
    fn analyze_labels_bj_glide_cancel_and_air_roll_and_measures_speed() {
        // 10 м/с на земле, затем BJ (Ctrl+Space) -> 20 м/с в воздухе, ПКМ через 60 мс (120 мс), перекат Ctrl+Shift, приземление.
        let mut s = Vec::new();
        let mut x = 0.0;
        for k in 0..100u32 {
            let t = k * 10;
            let (v, keys, g) = match t {
                0..=290 => (10.0, K_W, true),
                300..=310 => (20.0, K_W | K_CTRL | K_SPACE, true),
                320..=350 => (20.0, K_W, false),
                360..=470 => (20.0, K_W | K_RMB, false),
                480..=500 => (20.0, K_W | K_CTRL | K_SHIFT, false),
                510..=799 => (20.0, K_W, false),
                _ => (12.0, K_W, true),
            };
            x += v * 0.01;
            s.push(sample(t, x, keys, g));
        }
        let a = analyze(&s);
        let kinds: Vec<&str> = a.maneuvers.iter().map(|m| m.kind.as_str()).collect();
        assert_eq!(kinds, ["bullet_jump", "glide_after_bj", "air_roll_ctrl_shift"], "got {kinds:?}");
        let bj = &a.maneuvers[0];
        assert!((bj.v_before - 10.0).abs() < 1.0, "v_before={}", bj.v_before);
        assert!(bj.v_peak > 18.0 && bj.air_ms >= 450, "{bj:?}");
        assert_eq!(a.maneuvers[1].hold_ms, 120);
        assert!(a.grounded_pct > 40.0 && a.grounded_pct < 60.0);
        assert!((a.distance_m - x).abs() < 0.5);
    }
}

//! Высокочастотная (100 Гц) запись прогона и её разметка на манёвры.
//! Общий модуль: живой сэмплер в `warframe-overlay` (`dev_api/hf_record.rs`) пишет, `wf-dev record ...` читает и анализирует.
//! Формат один для бота и человека: нажатия берутся из `GetAsyncKeyState`, который видит и `SendInput` бота, и клавиатуру человека.
#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

// Биты `HfSample::keys` — одно определение в модели физики.
pub use wf_nav::physics::{K_CTRL, K_E, K_LMB, K_RMB, K_SHIFT, K_SPACE, K_W};
use wf_nav::physics::{Body, Floor, PhysicsModel};

/// Виртуальные коды Win32 в порядке битов выше.
pub const KEY_VKS: [i32; 18] = [
    0x57, 0x41, 0x53, 0x44, 0x10, 0x11, 0x20, 0x01, 0x02, 0x45, 0x58, 0x46, 0x52, 0x31, 0x32, 0x33, 0x34, 0x35,
];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HfSample {
    pub t_ms: u32,
    pub pos: [f32; 3],
    /// Позиция камеры (из view-projection): позиция игрока в памяти иногда замирает на 100–500 мс и прыгает.
    pub eye: [f32; 3],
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

fn app_root() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("warframe-overlay")
}

pub fn recordings_root() -> PathBuf {
    app_root().join("recordings")
}

// ---------- Профили физики ----------

/// Ключ профиля из `RecordMeta.loadout`: только [A-Za-z0-9-], остальное -> `_`; пусто -> `default`.
pub fn profile_key(loadout: &str) -> String {
    let mut k = String::new();
    for c in loadout.chars() {
        if c.is_ascii_alphanumeric() || c == '-' {
            k.push(c);
        } else if !k.is_empty() && !k.ends_with('_') {
            k.push('_');
        }
    }
    let k: String = k.trim_end_matches('_').chars().take(64).collect();
    if k.is_empty() { "default".to_owned() } else { k }
}

pub fn profile_path(key: &str) -> PathBuf {
    app_root().join("physics").join(format!("{key}.json"))
}

/// Профиль фрейма или модель по умолчанию, если профиля нет или он не читается.
pub fn load_profile(key: &str) -> PhysicsModel {
    std::fs::read_to_string(profile_path(key)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn save_profile(key: &str, m: &PhysicsModel) -> Result<PathBuf, String> {
    let p = profile_path(key);
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("mkdir {}: {e}", d.display()))?;
    }
    std::fs::write(&p, serde_json::to_string_pretty(m).map_err(|e| e.to_string())?).map_err(|e| format!("write {}: {e}", p.display()))?;
    Ok(p)
}

/// После прогона бота: подогнать параметры по записи и смешать с профилем фрейма (EMA 0.3). Возвращает новую модель.
pub fn calibrate_after_run(meta: &RecordMeta, samples: &[HfSample]) -> Option<PhysicsModel> {
    let key = profile_key(&meta.loadout);
    let mut m = load_profile(&key);
    let applied = fit(samples, &m).blend_into(&mut m, 0.3);
    if applied.is_empty() {
        return None;
    }
    save_profile(&key, &m).map_err(|e| eprintln!("physics profile: {e}")).ok()?;
    Some(m)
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
    /// Число выстрелов (фронтов ЛКМ) за запись и время от первого выстрела по цели Capture до её падения (с).
    pub shots: usize,
    pub capture_ttk_s: f32,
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
    // Угловое ускорение камеры: скорость по окнам ≥ 30 мс (матрица обновляется не на каждой пробе), ускорение между соседними окнами.
    let mut omegas: Vec<(u32, f32)> = Vec::new();
    let mut a0 = 0usize;
    for i in 1..n {
        let span = s[i].t_ms.saturating_sub(s[a0].t_ms);
        if span >= 30 {
            let w = wrap_pi(s[i].yaw - s[a0].yaw).hypot(s[i].pitch - s[a0].pitch) / (span as f32 / 1000.0);
            omegas.push(((s[i].t_ms + s[a0].t_ms) / 2, w));
            a0 = i;
        }
    }
    let mut acc: Vec<f32> = omegas
        .windows(2)
        .filter(|w| w[1].0 > w[0].0)
        .map(|w| ((w[1].1 - w[0].1) / ((w[1].0 - w[0].0) as f32 / 1000.0)).abs())
        .collect();
    acc.sort_by(|a, b| a.total_cmp(b));
    out.cam_accel_p95 = acc.get(((acc.len().saturating_sub(1)) as f32 * 0.95) as usize).copied().unwrap_or(0.0);

    let idx_after = |i: usize, ms: u32| -> usize {
        let t = s[i].t_ms + ms;
        (i..n).find(|&j| s[j].t_ms >= t).unwrap_or(n - 1)
    };
    let disp = |i: usize, j: usize| (s[j].pos[0] - s[i].pos[0]).hypot(s[j].pos[2] - s[i].pos[2]);
    let rising = |i: usize, k: u32| s[i].keys & k != 0 && s[i - 1].keys & k == 0;
    let mut first_cap_shot_ms: Option<u32> = None;
    let mut cap_down_ms: Option<u32> = None;
    for i in 1..n {
        if rising(i, K_LMB) {
            out.shots += 1;
            if first_cap_shot_ms.is_none() && s[i].phase.contains("цель") {
                first_cap_shot_ms = Some(s[i].t_ms);
            }
        }
        if cap_down_ms.is_none() && s[i].phase.contains("захватить") {
            cap_down_ms = Some(s[i].t_ms);
        }
    }
    if let (Some(t0), Some(t1)) = (first_cap_shot_ms, cap_down_ms) {
        if t1 >= t0 {
            out.capture_ttk_s = (t1 - t0) as f32 / 1000.0;
        }
    }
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
            // Время в воздухе: от события до первого касания после отрыва (0, если в первые 150 мс не оторвались).
            let lift = (i + 1..idx_after(i, 150).max(i + 1)).find(|&j| !s[j].grounded);
            let land = lift.and_then(|l| (l..n).find(|&j| s[j].grounded)).unwrap_or(i);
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

// ---------- Подгонка модели физики ----------

/// Оценка применяется к профилю, только если за ней не меньше стольких независимых окон.
pub const FIT_MIN_N: usize = 5;

/// Фронты этих клавиш обрывают окно «чистого» манёвра.
const EDGES: u32 = K_SPACE | K_SHIFT | K_CTRL | K_RMB | K_E;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Estimate {
    pub value: f32,
    pub n: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FitReport {
    pub params: BTreeMap<String, Estimate>,
}

impl FitReport {
    fn put(&mut self, name: &str, vals: Vec<f32>) {
        let n = vals.len();
        if n > 0 {
            self.params.insert(name.to_owned(), Estimate { value: median(vals), n });
        }
    }

    /// Медиана по пробам маски; n — число непрерывных участков ≥ 100 мс (соседние пробы не независимы).
    fn put_runs(&mut self, name: &str, mask: &[bool], vals: &[f32]) {
        let (mut all, mut cur, mut runs) = (Vec::new(), Vec::new(), 0);
        for (i, &m) in mask.iter().enumerate() {
            if m {
                cur.push(vals[i]);
            }
            if !m || i + 1 == mask.len() {
                if cur.len() >= 10 {
                    runs += 1;
                    all.append(&mut cur);
                }
                cur.clear();
            }
        }
        if runs > 0 {
            self.params.insert(name.to_owned(), Estimate { value: median(all), n: runs });
        }
    }

    /// Объединение отчётов нескольких записей (среднее, взвешенное по n).
    pub fn merge(&mut self, other: &FitReport) {
        for (k, e) in &other.params {
            let cur = self.params.entry(k.clone()).or_default();
            let n = cur.n + e.n;
            cur.value = (cur.value * cur.n as f32 + e.value * e.n as f32) / n.max(1) as f32;
            cur.n = n;
        }
    }

    /// EMA-смешивание оценок с n ≥ `FIT_MIN_N`; значения вне [0.25, 4] × текущего — выбросы. Возвращает применённые имена.
    pub fn blend_into(&self, m: &mut PhysicsModel, alpha: f32) -> Vec<String> {
        let mut applied = Vec::new();
        for (k, e) in &self.params {
            let Some(p) = m.param_mut(k) else { continue };
            if e.n >= FIT_MIN_N && e.value.is_finite() && (0.25..=4.0).contains(&(e.value / *p)) {
                *p += (e.value - *p) * alpha;
                applied.push(k.clone());
            }
        }
        applied
    }
}

/// МНК-парабола y = a + b·t + c·t².
fn fit_parabola(pts: impl Iterator<Item = (f64, f64)>) -> Option<(f64, f64, f64)> {
    let (mut s, mut y) = ([0.0f64; 5], [0.0f64; 3]);
    for (t, v) in pts {
        let mut tp = 1.0;
        for k in 0..5 {
            s[k] += tp;
            if k < 3 {
                y[k] += tp * v;
            }
            tp *= t;
        }
    }
    let a = [[s[0], s[1], s[2]], [s[1], s[2], s[3]], [s[2], s[3], s[4]]];
    let det = |m: [[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let d = det(a);
    if s[0] < 3.0 || d.abs() < 1e-18 {
        return None;
    }
    let solve = |k: usize| {
        let mut m = a;
        for r in 0..3 {
            m[r][k] = y[r];
        }
        det(m) / d
    };
    Some((solve(0), solve(1), solve(2)))
}

/// Оценка параметров модели по одной записи. `prior` нужен для поправок (тангаж BJ, гравитация для ПКМ).
pub fn fit(s: &[HfSample], prior: &PhysicsModel) -> FitReport {
    let mut r = FitReport::default();
    let n = s.len();
    if n < 20 {
        return r;
    }
    let speeds: Vec<f32> = (0..n).map(|i| hspeed(s, i)).collect();
    let dt_s = |a: usize, b: usize| s[b].t_ms.saturating_sub(s[a].t_ms).max(1) as f32 / 1000.0;
    let hv = |a: usize, b: usize| (s[b].pos[0] - s[a].pos[0]).hypot(s[b].pos[2] - s[a].pos[2]) / dt_s(a, b);
    // Плохие пробы: стена, оператор, телепорт (> 45 м/с между соседними пробами).
    let bad: Vec<bool> = (0..n).map(|i| s[i].wall || s[i].operator || (i > 0 && hv(i - 1, i) > 45.0)).collect();
    let edge = |i: usize| i > 0 && s[i].keys & !s[i - 1].keys & EDGES != 0;
    let at = |t: u32| s.partition_point(|x| x.t_ms < t).min(n - 1);
    let a = analyze(s);
    let quiet = |i: usize, allow: &str| {
        let t = s[i].t_ms;
        let k = a.maneuvers.partition_point(|m| m.t_ms + 300 < t);
        a.maneuvers[k..].iter().take_while(|m| m.t_ms <= t + 300).all(|m| m.kind == allow)
    };
    // Установившееся движение: ±300 мс на земле без плохих проб и манёвров (кроме `allow`).
    let steady = |i: usize, allow: &str| {
        (at(s[i].t_ms.saturating_sub(300))..=at(s[i].t_ms + 300)).all(|j| s[j].grounded && !bad[j]) && quiet(i, allow)
    };
    let held = |i: usize, on: u32, off: u32| s[i].keys & on == on && s[i].keys & off == 0;
    let mask = |on: u32, off: u32, allow: &str| -> Vec<bool> {
        (0..n).map(|i| held(i, on, off) && speeds[i] > 1.0 && steady(i, allow)).collect()
    };
    r.put_runs("sprint_speed", &mask(K_W | K_SHIFT, K_CTRL, ""), &speeds);
    r.put_runs("walk_speed", &mask(K_W, K_SHIFT | K_CTRL, ""), &speeds);
    r.put_runs("slide_speed", &mask(K_W | K_CTRL, K_SPACE, "slide"), &speeds);

    // Свободный полёт после BJ: от последней пробы перед отрывом до приземления, нового фронта или 400 мс.
    let (mut grav, mut bj_vv, mut bj_vh) = (Vec::new(), Vec::new(), Vec::new());
    for m in a.maneuvers.iter().filter(|m| m.kind == "bullet_jump") {
        let i = at(m.t_ms);
        if i == 0 {
            continue;
        }
        let y0 = s[i - 1].pos[1];
        let mut j0 = i - 1;
        while j0 + 1 < n && s[j0 + 1].pos[1] <= y0 + 0.005 && s[j0 + 1].t_ms < s[i].t_ms + 100 {
            j0 += 1;
        }
        let mut e = j0;
        while e + 1 < n
            && s[e + 1].t_ms <= s[j0].t_ms + 400
            // Флаг «на земле» в первые 100 мс после отрыва — шум лучей у пола.
            && (s[e + 1].t_ms < s[j0].t_ms + 100 || !s[e + 1].grounded)
            && (e < i || !edge(e + 1))
        {
            e += 1;
        }
        if e < j0 + 8 || (j0..=e).any(|j| bad[j]) {
            continue;
        }
        let t0 = s[j0].t_ms;
        let Some((_, b, c)) = fit_parabola((j0..=e).map(|j| ((s[j].t_ms - t0) as f64 / 1000.0, (s[j].pos[1] - y0) as f64))) else { continue };
        let pitch = s[i].pitch;
        // Короткое окно (бот жмёт перекат через ~90 мс) почти линейно — кривизна там шум.
        if s[e].t_ms - t0 >= 200 {
            grav.push((-2.0 * c) as f32);
        }
        if b > 2.5 {
            bj_vv.push(b as f32 - pitch.sin() * prior.bj_pitch_vv);
        }
        let peak = speeds[j0 + 2..=(j0 + 10).min(e - 2)].iter().cloned().fold(0.0, f32::max);
        bj_vh.push(peak / pitch.cos().max(0.28));
    }
    // Свободное падение: любые ≥ 200 мс в воздухе без стены, ПКМ и фронтов клавиш (сходы с уступов, хвосты прыжков).
    let mut j = 1;
    while j < n {
        if s[j].grounded || bad[j] || s[j].keys & K_RMB != 0 || edge(j) {
            j += 1;
            continue;
        }
        let st = j;
        while j + 1 < n && !s[j + 1].grounded && !bad[j + 1] && s[j + 1].keys & K_RMB == 0 && !edge(j + 1) && s[j + 1].t_ms <= s[st].t_ms + 600 {
            j += 1;
        }
        if s[j].t_ms - s[st].t_ms >= 200 {
            let (t0, y0) = (s[st].t_ms, s[st].pos[1]);
            if let Some((_, _, c)) = fit_parabola((st..=j).map(|k| ((s[k].t_ms - t0) as f64 / 1000.0, (s[k].pos[1] - y0) as f64))) {
                if c < 0.0 {
                    grav.push((-2.0 * c) as f32);
                }
            }
        }
        j += 1;
    }
    r.put("gravity", grav);
    r.put("bj_vv", bj_vv);
    r.put("bj_vh", bj_vh);

    // Полёт с ПКМ: кривизна y(t), пока vy не упёрлась в нижнюю границу.
    let g_ref = r.params.get("gravity").filter(|e| e.n >= FIT_MIN_N).map_or(prior.gravity, |e| e.value);
    let mut glide = Vec::new();
    for m in a.maneuvers.iter().filter(|m| m.kind.starts_with("glide")) {
        let i = at(m.t_ms);
        let mut e = i;
        while e + 1 < n && s[e + 1].keys & K_RMB != 0 && !s[e + 1].grounded && s[e + 1].t_ms <= s[i].t_ms + 400 && !edge(e + 1) {
            e += 1;
        }
        if e < i + 15 || (i..=e).any(|j| bad[j]) {
            continue;
        }
        let (t0, y0, tn) = (s[i].t_ms, s[i].pos[1], (s[e].t_ms - s[i].t_ms) as f64 / 1000.0);
        let Some((_, b, c)) = fit_parabola((i..=e).map(|j| ((s[j].t_ms - t0) as f64 / 1000.0, (s[j].pos[1] - y0) as f64))) else { continue };
        let floor = prior.glide_vy_min as f64 + 0.3;
        if b > floor && b + 2.0 * c * tn > floor {
            glide.push((-2.0 * c) as f32 / g_ref);
        }
    }
    r.put("glide_gravity_scale", glide);

    // Перекаты: окно [-100, +400] мс без плохих проб и посторонних фронтов.
    let clean = |i: usize| {
        let (lo, hi) = (at(s[i].t_ms.saturating_sub(100)), at(s[i].t_ms + 400));
        (lo..=hi).all(|j| !bad[j] && (j == i || !edge(j)))
    };
    let pick = |kind: &str, f: &dyn Fn(&Maneuver) -> f32| -> Vec<f32> {
        a.maneuvers.iter().filter(|m| m.kind == kind && clean(at(m.t_ms))).map(f).collect()
    };
    r.put("ground_roll_speed", pick("ground_roll", &|m| m.v_peak));
    r.put("air_roll_boost", pick("air_roll", &|m| m.v_peak - m.v_before));
    r.put("ctrl_roll_boost", pick("air_roll_ctrl_shift", &|m| m.v_peak - m.v_before));

    // Касание земли: скорость 30 мс после касания / 30 мс до.
    // shortcut: 30 мс вместо 150 мс, иначе в отношение входит трение на земле; при упоре в точность — вычитать трение моделью.
    let mut keep = Vec::new();
    for i in 5..n.saturating_sub(4) {
        if !s[i].grounded
            || s[i - 1].grounded
            || (i - 5..i).any(|j| s[j].grounded)
            || (i..=i + 3).any(|j| !s[j].grounded)
            || (i - 5..=i + 3).any(|j| bad[j] || edge(j))
        {
            continue;
        }
        let (va, vb) = (hv(i - 4, i - 1), hv(i, i + 3));
        if va > 3.0 {
            keep.push(vb / va);
        }
    }
    r.put("landing_keep", keep);
    r
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ModelError {
    /// Окон BJ всего и дошедших до 0.5 / 1.0 с без контакта со стеной.
    pub windows: usize,
    pub n_05: usize,
    pub med_05: f32,
    pub p90_05: f32,
    pub n_10: usize,
    pub med_10: f32,
    pub p90_10: f32,
}

/// Воспроизводит записанные нажатия от каждого BJ (до 1 с, обрыв на контакте со стеной) через `PhysicsModel::step`
/// и меряет горизонтальную ошибку позиции через 0.5 и 1.0 с. Пол — записанные «на земле»/высота.
pub fn model_error(s: &[HfSample], m: &PhysicsModel) -> ModelError {
    let (mut e05, mut e10, mut windows) = (Vec::new(), Vec::new(), 0);
    for mv in analyze(s).maneuvers.iter().filter(|x| x.kind == "bullet_jump") {
        let i = s.partition_point(|x| x.t_ms < mv.t_ms);
        if i < 2 || i >= s.len() {
            continue;
        }
        let (p, q) = (&s[i - 1], &s[i - 2]);
        let dt0 = p.t_ms.saturating_sub(q.t_ms).max(1) as f32 / 1000.0;
        let mut b = Body {
            pos: p.pos,
            vel: [(p.pos[0] - q.pos[0]) / dt0, 0.0, (p.pos[2] - q.pos[2]) / dt0],
            grounded: p.grounded,
            jumps_left: 1,
            air_roll_ok: true,
            roll_s: 0.0,
        };
        windows += 1;
        let mut got05 = false;
        for k in i..s.len() {
            let dt = s[k].t_ms.saturating_sub(s[k - 1].t_ms) as f32 / 1000.0;
            if s[k].wall || s[k].operator || dt <= 0.0 || dt > 0.1 {
                break;
            }
            // Пол шага k: на земле в начале (k-1) или в конце (k) шага.
            let ground = if s[k].grounded {
                Some(s[k].pos[1])
            } else {
                s[k - 1].grounded.then_some(s[k - 1].pos[1])
            };
            m.step(&mut b, s[k].keys, s[k - 1].keys, s[k].yaw, s[k].pitch, Floor { ground, wall: false }, dt);
            let err = (b.pos[0] - s[k].pos[0]).hypot(b.pos[2] - s[k].pos[2]);
            let el = s[k].t_ms - p.t_ms;
            if !got05 && el >= 500 {
                e05.push(err);
                got05 = true;
            }
            if el >= 1000 {
                e10.push(err);
                break;
            }
        }
    }
    let p90 = |v: &[f32]| {
        let mut v = v.to_vec();
        v.sort_by(|a, b| a.total_cmp(b));
        v.get(((v.len().saturating_sub(1)) as f32 * 0.9).round() as usize).copied().unwrap_or(0.0)
    };
    ModelError {
        windows,
        n_05: e05.len(),
        med_05: median(e05.clone()),
        p90_05: p90(&e05),
        n_10: e10.len(),
        med_10: median(e10.clone()),
        p90_10: p90(&e10),
    }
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

    /// 8 циклов: спринт 2.5 с -> BJ (Ctrl+Space) -> полёт без управления, курс меняется каждый цикл. Пол y = 0.
    fn synth(m: &PhysicsModel) -> Vec<HfSample> {
        let mut b = Body { grounded: true, jumps_left: 1, air_roll_ok: true, ..Default::default() };
        let (mut out, mut prev) = (Vec::new(), K_W | K_SHIFT);
        for k in 0..8 * 330u32 {
            let (c, t) = (k / 330, (k % 330) * 10);
            let keys = match t {
                0..=2499 => K_W | K_SHIFT,
                2500..=2529 => K_W | K_SHIFT | K_CTRL | K_SPACE,
                _ => K_SHIFT,
            };
            let yaw = c as f32 * 0.7;
            m.step(&mut b, keys, prev, yaw, 0.0, Floor { ground: Some(0.0), wall: false }, 0.01);
            prev = keys;
            out.push(HfSample { t_ms: k * 10, pos: b.pos, yaw, keys, grounded: b.grounded, ..Default::default() });
        }
        out
    }

    #[test]
    fn fit_recovers_sprint_bj_speed_and_gravity_from_model_generated_run() {
        let truth = PhysicsModel { sprint_speed: 11.0, bj_vh: 21.0, gravity: 17.0, ..Default::default() };
        let r = fit(&synth(&truth), &PhysicsModel::default());
        for (k, want) in [("sprint_speed", 11.0), ("bj_vh", 21.0), ("gravity", 17.0)] {
            let e = r.params.get(k).unwrap_or_else(|| panic!("{k} missing: {r:?}"));
            assert!(e.n >= FIT_MIN_N && (e.value - want).abs() <= want * 0.05, "{k}: {e:?}");
        }
        let mut m = PhysicsModel::default();
        let applied = r.blend_into(&mut m, 1.0);
        assert!(applied.contains(&"bj_vh".to_owned()) && (m.bj_vh - 21.0).abs() < 1.05, "{applied:?}");
    }

    #[test]
    fn model_error_is_zero_on_data_generated_by_the_same_model() {
        let m = PhysicsModel::default();
        let e = model_error(&synth(&m), &m);
        assert!(e.windows == 8 && e.n_10 >= 7, "{e:?}"); // последний BJ не дотягивает до 1 с до конца записи
        assert!(e.med_10 < 0.05 && e.p90_10 < 0.05 && e.med_05 < 0.05, "{e:?}");
    }

    #[test]
    fn profile_key_sanitizes_loadout() {
        assert_eq!(profile_key("LoadoutPolicy { primary: true }"), "LoadoutPolicy_primary_true");
        assert_eq!(profile_key(" {} "), "default");
    }
}

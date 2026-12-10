//! Semi-automated **Mining Assistant** worker (pure-Rust port of
//! `EricZhu-42/Warframe-MiningAssistant`).
//!
//! Zero captures / zero CPU while disabled. When enabled, captures the centered
//! mining reticle ROI only while Warframe is focused and LMB is held, unwraps the
//! circular mining progress ring into a polar strip, detects the progress edge and
//! crit / non-crit target brackets, and releases LMB via `InputLeaseOwner::UiModalOrConsole`
//! at the optimal timing.

use std::f32::consts::TAU;
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use wf_proto::MiningStateDto;

use crate::aim;
use crate::runtime::input_lease::{global_input_lease, InputLeaseOwner};
use crate::ui::capture::{capture_client_roi, find_warframe_window, NormRect, RgbaFrame};
use crate::Shared;

const VK_LBUTTON: i32 = 0x01;
const POLL_INTERVAL: Duration = Duration::from_millis(16);
const IDLE_POLL_INTERVAL: Duration = Duration::from_millis(60);
const RELEASE_LEAD_DELAY: Duration = Duration::from_millis(30);
const POST_RELEASE_COOLDOWN: Duration = Duration::from_millis(350);

/// Base reference width of the unwrapped polar strip at 2560x1440 (`2 * 248 - 2 * 9 = 478`).
const REF_STRIP_WIDTH: f32 = 476.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MiningTargetKind {
    Crit,
    NonCrit,
}

impl MiningTargetKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Crit => "crit",
            Self::NonCrit => "noncrit",
        }
    }
}

#[derive(Clone, Debug)]
pub struct PolarStrip {
    pub width: usize,
    pub height: usize,
    /// HSV Value (`max(R, G, B)` in `0..=255`) per pixel, row-major.
    pub v: Vec<f32>,
    /// BT.601 grayscale (`0.299*R + 0.587*G + 0.114*B` in `0..=255`) per pixel, row-major.
    pub gray: Vec<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MiningEval {
    pub progress: usize,
    pub target: Option<(MiningTargetKind, usize)>,
    pub diff: i32,
    pub release_threshold: i32,
    pub should_release: bool,
}

/// Computes the centered square ROI covering the mining circle (`radius = height * 16/9 * 0.097`).
///
/// Scales by client height so 16:9 matches `int(width * 0.097)` exactly and 21:9/ultrawide
/// keeps the same HUD ring radius without stretching.
pub fn mining_roi(client_w: u32, client_h: u32) -> Option<NormRect> {
    if client_w < 64 || client_h < 64 {
        return None;
    }
    let w = client_w as f32;
    let h = client_h as f32;
    let max_r = (w.min(h) * 0.5 - 1.0).max(16.0);
    let r = (h * (16.0 / 9.0) * 0.097).round().clamp(16.0, max_r);
    NormRect {
        min_x: (w * 0.5 - r) / w,
        min_y: (h * 0.5 - r) / h,
        max_x: (w * 0.5 + r) / w,
        max_y: (h * 0.5 + r) / h,
    }
    .clamped()
}

#[inline]
fn sample_rgb_bilinear(frame: &RgbaFrame, x: f32, y: f32) -> [f32; 3] {
    let max_x = (frame.width.saturating_sub(1)) as f32;
    let max_y = (frame.height.saturating_sub(1)) as f32;
    let cx = x.clamp(0.0, max_x);
    let cy = y.clamp(0.0, max_y);
    let x0 = cx.floor() as u32;
    let y0 = cy.floor() as u32;
    let x1 = (x0 + 1).min(frame.width - 1);
    let y1 = (y0 + 1).min(frame.height - 1);
    let fx = cx - x0 as f32;
    let fy = cy - y0 as f32;

    let p00 = frame.get_px(x0, y0).unwrap_or([0; 4]);
    let p10 = frame.get_px(x1, y0).unwrap_or([0; 4]);
    let p01 = frame.get_px(x0, y1).unwrap_or([0; 4]);
    let p11 = frame.get_px(x1, y1).unwrap_or([0; 4]);

    let w00 = (1.0 - fx) * (1.0 - fy);
    let w10 = fx * (1.0 - fy);
    let w01 = (1.0 - fx) * fy;
    let w11 = fx * fy;

    [
        p00[0] as f32 * w00 + p10[0] as f32 * w10 + p01[0] as f32 * w01 + p11[0] as f32 * w11,
        p00[1] as f32 * w00 + p10[1] as f32 * w10 + p01[1] as f32 * w01 + p11[1] as f32 * w11,
        p00[2] as f32 * w00 + p10[2] as f32 * w10 + p01[2] as f32 * w01 + p11[2] as f32 * w11,
    ]
}

/// Unwraps a centered square mining ROI into a linear polar strip matching
/// `rotate(90° CCW) -> warpPolar(LINEAR) -> rotate(90° CCW) -> crop[:0.77R, 0.04R:-0.04R]`.
pub fn polar_unwrap(frame: &RgbaFrame) -> Option<PolarStrip> {
    let side = frame.width.min(frame.height) as usize;
    if side < 32 {
        return None;
    }
    let radius = side as f32 * 0.5;
    let margin_x = (radius * 0.04) as usize;
    let out_w = side.saturating_sub(2 * margin_x);
    let out_h = (radius * 0.77) as usize;
    if out_w < 32 || out_h < 10 {
        return None;
    }

    let cx = frame.width as f32 * 0.5;
    let cy = frame.height as f32 * 0.5;
    let mut v = Vec::with_capacity(out_w * out_h);
    let mut gray = Vec::with_capacity(out_w * out_h);

    // Precompute sin/cos per column since angle depends only on `ox`.
    let mut sin_phi = Vec::with_capacity(out_w);
    let mut cos_phi = Vec::with_capacity(out_w);
    let inv_side = TAU / side as f32;
    for ox in 0..out_w {
        let phi = (ox + margin_x) as f32 * inv_side;
        sin_phi.push(phi.sin());
        cos_phi.push(phi.cos());
    }

    for oy in 0..out_h {
        let r = (side - 1 - oy) as f32 * 0.5;
        for ox in 0..out_w {
            let sx = cx - r * sin_phi[ox];
            let sy = cy + r * cos_phi[ox];
            let [rc, gc, bc] = sample_rgb_bilinear(frame, sx, sy);
            v.push(rc.max(gc).max(bc));
            gray.push(0.299 * rc + 0.587 * gc + 0.114 * bc);
        }
    }

    Some(PolarStrip {
        width: out_w,
        height: out_h,
        v,
        gray,
    })
}

pub fn moving_average(a: &[f32], n: usize) -> Vec<f32> {
    if n == 0 || a.len() < n {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(a.len() - n + 1);
    let mut sum: f32 = a[..n].iter().sum();
    let inv_n = 1.0 / n as f32;
    out.push(sum * inv_n);
    for i in n..a.len() {
        sum += a[i] - a[i - n];
        out.push(sum * inv_n);
    }
    out
}

/// Matches `utils.py::cumulative_diff(a, n)` (`a[n:] = a[n:] - a[:-n]; return a[n-1:]`).
pub fn cumulative_diff(a: &[f32], n: usize) -> Vec<f32> {
    if n == 0 || a.len() < n {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(a.len() - n + 1);
    out.push(a[n - 1]);
    for i in n..a.len() {
        out.push(a[i] - a[i - n]);
    }
    out
}

fn find_progress(strip: &PolarStrip, ma_n: usize, cd_n: usize) -> usize {
    let y0 = (0.35 * strip.height as f32) as usize;
    let y1 = ((0.65 * strip.height as f32) as usize).min(strip.height);
    if y1 <= y0 {
        return 0;
    }
    let rows = (y1 - y0) as f32;
    let mut col_avg = vec![0.0f32; strip.width];
    for y in y0..y1 {
        let row = &strip.v[y * strip.width..(y + 1) * strip.width];
        for (dst, &val) in col_avg.iter_mut().zip(row.iter()) {
            *dst += val;
        }
    }
    for v in &mut col_avg {
        *v /= rows;
    }

    let ma = moving_average(&col_avg, ma_n);
    let cd = cumulative_diff(&ma, cd_n);
    if let Some((idx, _)) = cd.iter().enumerate().find(|(_, &d)| d < -30.0) {
        (idx + (strip.width as f32 * 0.044) as usize).min(strip.width.saturating_sub(1))
    } else {
        0
    }
}

fn find_crit(strip: &PolarStrip, progress: usize) -> Option<usize> {
    let x_start = progress + 1;
    if x_start >= strip.width {
        return None;
    }
    let y0 = (0.45 * strip.height as f32) as usize;
    let y1 = ((0.55 * strip.height as f32) as usize).min(strip.height);
    if y1 <= y0 {
        return None;
    }
    let rows = (y1 - y0) as f32;
    let mut best_x = x_start;
    let mut best_val = -1.0f32;
    for x in x_start..strip.width {
        let mut sum = 0.0f32;
        for y in y0..y1 {
            if strip.gray[y * strip.width + x] > 210.0 {
                sum += 255.0;
            }
        }
        let avg = sum / rows;
        if avg > best_val {
            best_val = avg;
            best_x = x;
        }
    }
    if best_val > 120.0 {
        Some(best_x)
    } else {
        None
    }
}

fn find_noncrit(strip: &PolarStrip) -> Option<usize> {
    if strip.width < 16 {
        return None;
    }
    let y0 = (0.10 * strip.height as f32) as usize;
    let y1 = ((0.30 * strip.height as f32) as usize).min(strip.height);
    if y1 <= y0 {
        return None;
    }
    let rows = (y1 - y0) as f32;
    let mut col_avg = vec![0.0f32; strip.width];
    for x in 0..strip.width {
        let mut sum = 0.0f32;
        for y in y0..y1 {
            if strip.gray[y * strip.width + x] > 210.0 {
                sum += 255.0;
            }
        }
        col_avg[x] = sum / rows;
    }
    let (best1_x, best1_v) = col_avg
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(x, &v)| (x, v))?;
    if best1_v <= 180.0 {
        return None;
    }
    // Require separation so two adjacent columns of a single bracket never pair with each other.
    let min_sep = (strip.width / 20).max(8);
    let (best2_x, best2_v) = col_avg
        .iter()
        .enumerate()
        .filter(|&(x, _)| x.abs_diff(best1_x) >= min_sep)
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(x, &v)| (x, v))?;
    if best2_v > 180.0 {
        Some((best1_x + best2_x) / 2)
    } else {
        None
    }
}

pub fn evaluate_polar_strip(strip: &PolarStrip) -> MiningEval {
    let scale = strip.width as f32 / REF_STRIP_WIDTH;
    let max_win = (strip.width / 4).max(3);
    let ma_n = ((19.0 * scale).round() as usize).clamp(3, max_win);
    let cd_n = ((11.0 * scale).round() as usize).clamp(3, max_win);
    let release_threshold = ((10.0 * scale).round() as i32).max(6);

    let progress = find_progress(strip, ma_n, cd_n);
    let target = find_crit(strip, progress)
        .map(|x| (MiningTargetKind::Crit, x))
        .or_else(|| find_noncrit(strip).map(|x| (MiningTargetKind::NonCrit, x)));

    let diff = match target {
        Some((_, tx)) => tx as i32 - progress as i32,
        None => strip.width as i32,
    };
    let should_release = progress > 0 && target.is_some() && diff <= release_threshold;

    MiningEval {
        progress,
        target,
        diff,
        release_threshold,
        should_release,
    }
}

struct MiningInner {
    enabled: bool,
    state_dto: MiningStateDto,
    last_release_at: Option<Instant>,
    started: bool,
}

impl Default for MiningInner {
    fn default() -> Self {
        Self {
            enabled: false,
            state_dto: MiningStateDto::default(),
            last_release_at: None,
            started: false,
        }
    }
}

pub struct MiningRuntime {
    inner: Mutex<MiningInner>,
    wake: Condvar,
}

impl MiningRuntime {
    pub fn global() -> &'static Self {
        static GLOBAL: OnceLock<MiningRuntime> = OnceLock::new();
        GLOBAL.get_or_init(|| Self {
            inner: Mutex::new(MiningInner::default()),
            wake: Condvar::new(),
        })
    }

    pub fn start(&'static self, shared: Arc<RwLock<Shared>>) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.started {
            return;
        }
        g.started = true;
        drop(g);

        std::thread::Builder::new()
            .name("mining-worker".into())
            .spawn(move || self.run_loop(shared))
            .expect("spawn mining-worker thread");
    }

    pub fn current_state(&self) -> MiningStateDto {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .state_dto
            .clone()
    }

    pub fn set_enabled(&self, enabled: bool) -> MiningStateDto {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.enabled = enabled;
        g.state_dto.enabled = enabled;
        g.state_dto.last_error = None;
        g.state_dto.status = if enabled {
            "Ожидание ЛКМ при добыче...".to_owned()
        } else {
            "Выключено".to_owned()
        };
        let dto = g.state_dto.clone();
        self.wake.notify_all();
        dto
    }

    pub fn cancel_if_running(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.enabled {
            g.enabled = false;
            g.state_dto.enabled = false;
            g.state_dto.status = "Остановлено (/cancel)".to_owned();
            self.wake.notify_all();
        }
    }

    fn run_loop(&self, shared: Arc<RwLock<Shared>>) {
        loop {
            {
                let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                while !g.enabled {
                    g = self.wake.wait(g).unwrap_or_else(|e| e.into_inner());
                }
            }

            let wait = self.step_once(&shared);

            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.enabled {
                let (next_g, _) = self
                    .wake
                    .wait_timeout(g, wait)
                    .unwrap_or_else(|e| e.into_inner());
                g = next_g;
            }
            drop(g);
        }
    }

    fn step_once(&self, shared: &RwLock<Shared>) -> Duration {
        let pid_and_rect = {
            let s = shared.read().unwrap_or_else(|e| e.into_inner());
            s.snapshot.as_ref().map(|snap| (snap.pid, snap.rect))
        };
        let Some((pid, rect)) = pid_and_rect else {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.state_dto.status = "Ожидание процесса Warframe...".to_owned();
            return IDLE_POLL_INTERVAL;
        };

        if !aim::game_focused(pid) {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.state_dto.status = "Ожидание фокуса окна Warframe...".to_owned();
            return IDLE_POLL_INTERVAL;
        }

        if !crate::key_down(VK_LBUTTON) {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.state_dto.status != "Ожидание ЛКМ при добыче..." {
                g.state_dto.status = "Ожидание ЛКМ при добыче...".to_owned();
            }
            return IDLE_POLL_INTERVAL;
        }

        {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.last_release_at
                .is_some_and(|t| t.elapsed() < POST_RELEASE_COOLDOWN)
            {
                return POLL_INTERVAL;
            }
        }

        let Some(hwnd) = find_warframe_window(Some(pid)) else {
            return IDLE_POLL_INTERVAL;
        };
        let cw = rect[2].max(0) as u32;
        let ch = rect[3].max(0) as u32;
        let Some(roi) = mining_roi(cw, ch) else {
            return IDLE_POLL_INTERVAL;
        };

        let frame = match capture_client_roi(hwnd, roi) {
            Ok(f) => f,
            Err(e) => {
                let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                g.state_dto.last_error = Some(e.to_owned());
                return IDLE_POLL_INTERVAL;
            }
        };

        let Some(strip) = polar_unwrap(&frame) else {
            return POLL_INTERVAL;
        };
        let eval = evaluate_polar_strip(&strip);

        if eval.should_release {
            std::thread::sleep(RELEASE_LEAD_DELAY);
            let still_allowed = {
                let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                g.enabled && aim::game_focused(pid)
            };
            if still_allowed {
                let lease_arc = global_input_lease();
                let mut lease = lease_arc.lock().unwrap_or_else(|e| e.into_inner());
                if lease.acquire(InputLeaseOwner::UiModalOrConsole, Duration::from_millis(500)) {
                    let _ = lease.send_mouse_btn(InputLeaseOwner::UiModalOrConsole, true, false);
                    lease.release(InputLeaseOwner::UiModalOrConsole);
                }
            }

            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.last_release_at = Some(Instant::now());
            g.state_dto.releases = g.state_dto.releases.saturating_add(1);
            g.state_dto.last_target_kind = eval.target.map(|(k, _)| k.as_str().to_owned());
            g.state_dto.last_diff = Some(eval.diff);
            g.state_dto.last_error = None;
            g.state_dto.status = match eval.target {
                Some((MiningTargetKind::Crit, _)) => "Отпущено в крит-зоне".to_owned(),
                Some((MiningTargetKind::NonCrit, _)) => "Отпущено в целевой зоне".to_owned(),
                None => "Отпущено".to_owned(),
            };
        } else if let Some((kind, _)) = eval.target {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.state_dto.last_target_kind = Some(kind.as_str().to_owned());
            g.state_dto.last_diff = Some(eval.diff);
            g.state_dto.last_error = None;
            g.state_dto.status = format!(
                "Отслеживание ({}, diff={})",
                if kind == MiningTargetKind::Crit {
                    "крит"
                } else {
                    "зона"
                },
                eval.diff
            );
        }

        POLL_INTERVAL
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_average_and_cumulative_diff_match_reference() {
        let a = [10.0, 20.0, 30.0, 40.0, 50.0, 60.0];
        let ma = moving_average(&a, 3);
        assert_eq!(ma, vec![20.0, 30.0, 40.0, 50.0]);

        let cd = cumulative_diff(&[100.0, 100.0, 100.0, 50.0, 40.0], 3);
        assert_eq!(cd, vec![100.0, -50.0, -60.0]);
    }

    #[test]
    fn mining_roi_scales_across_1080p_1440p_and_ultrawide() {
        let r1440 = mining_roi(2560, 1440).unwrap();
        let px_w_1440 = ((r1440.max_x - r1440.min_x) * 2560.0).round() as u32;
        assert_eq!(px_w_1440, 496); // 2 * 248

        let r1080 = mining_roi(1920, 1080).unwrap();
        let px_w_1080 = ((r1080.max_x - r1080.min_x) * 1920.0).round() as u32;
        assert_eq!(px_w_1080, 372); // 2 * 186

        let r_uw = mining_roi(3440, 1440).unwrap();
        let px_w_uw = ((r_uw.max_x - r_uw.min_x) * 3440.0).round() as u32;
        assert_eq!(px_w_uw, 496); // same HUD ring size as 16:9 1440p
    }

    fn make_synthetic_ring(side: u32, progress_frac: f32, crit_frac: Option<f32>, noncrit_fracs: Option<(f32, f32)>) -> RgbaFrame {
        let mut frame = RgbaFrame::new_full(side, side, [20, 20, 20, 255]);
        let cx = side as f32 * 0.5;
        let cy = side as f32 * 0.5;
        let r_max = side as f32 * 0.5;

        for y in 0..side {
            for x in 0..side {
                let dx = x as f32 - cx;
                let dy = y as f32 - cy;
                let r = (dx * dx + dy * dy).sqrt();
                if r < r_max * 0.62 || r > r_max {
                    continue;
                }
                // Clockwise angle from bottom (+y) in [0, 1).
                let mut phi = (-dx).atan2(dy);
                if phi < 0.0 {
                    phi += TAU;
                }
                let frac = phi / TAU;
                // Map radius to polar_unwrap's `oy / out_h` in [0, 1].
                let out_h = r_max * 0.77;
                let oy = (side as f32 - 1.0) - 2.0 * r;
                let y_frac = oy / out_h;

                // Warframe mining progress bar is cyan-blue: high HSV-V (235) but grayscale ~136 (< 210).
                if (0.35..=0.65).contains(&y_frac) && frac >= 0.02 && frac <= progress_frac {
                    frame.set_px(x, y, [50, 160, 235, 255]);
                }
                // Crit pip in [0.45, 0.55].
                if let Some(cf) = crit_frac {
                    if (0.45..=0.55).contains(&y_frac) && (frac - cf).abs() < 0.008 {
                        frame.set_px(x, y, [255, 255, 255, 255]);
                    }
                }
                // Non-crit bracket pair in [0.10, 0.30].
                if let Some((f1, f2)) = noncrit_fracs {
                    if (0.10..=0.30).contains(&y_frac)
                        && ((frac - f1).abs() < 0.005 || (frac - f2).abs() < 0.005)
                    {
                        frame.set_px(x, y, [255, 255, 255, 255]);
                    }
                }
            }
        }
        frame
    }

    #[test]
    fn detects_crit_target_and_triggers_near_edge() {
        let far = make_synthetic_ring(496, 0.25, Some(0.55), None);
        let strip_far = polar_unwrap(&far).unwrap();
        let eval_far = evaluate_polar_strip(&strip_far);
        assert_eq!(eval_far.target.map(|(k, _)| k), Some(MiningTargetKind::Crit));
        assert!(!eval_far.should_release);
        assert!(eval_far.diff > eval_far.release_threshold);

        let near = make_synthetic_ring(496, 0.535, Some(0.55), None);
        let strip_near = polar_unwrap(&near).unwrap();
        let eval_near = evaluate_polar_strip(&strip_near);
        assert_eq!(eval_near.target.map(|(k, _)| k), Some(MiningTargetKind::Crit));
        assert!(eval_near.should_release, "expected trigger, got {eval_near:?}");
    }

    #[test]
    fn detects_noncrit_bracket_midpoint_and_triggers() {
        let frame = make_synthetic_ring(496, 0.49, None, Some((0.40, 0.60)));
        let strip = polar_unwrap(&frame).unwrap();
        let eval = evaluate_polar_strip(&strip);
        assert_eq!(eval.target.map(|(k, _)| k), Some(MiningTargetKind::NonCrit));
        assert!(eval.should_release, "expected non-crit trigger, got {eval:?}");
    }
}

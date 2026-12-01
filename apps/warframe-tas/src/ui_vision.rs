//! On-demand client-rect normalized window cropper and pure pixel feature extractors for
//! console puzzles (`Grineer`, `Corpus`) and `EndlessVote` modals (#66).
//!
//! Zero cost (`0` Win32/GDI calls) during normal 3D gameplay (`UiModalState::None`).
#![allow(dead_code)]

use std::f32::consts::{PI, TAU};
use std::sync::atomic::{AtomicU64, Ordering};

use wf_autopilot::minigames::{
    angular_diff_rad, GrineerObservation, GrineerPin, CORPUS_HEX_PITCH_H,
};
use wf_proto::{HackFaction, UiModalState};

/// Telemetry / test counter tracking actual Win32 GDI `BitBlt` captures performed.
static GDI_CAPTURE_CALLS: AtomicU64 = AtomicU64::new(0);

pub fn gdi_capture_count() -> u64 {
    GDI_CAPTURE_CALLS.load(Ordering::Relaxed)
}

/// Client-normalized `[0.0..1.0] x [0.0..1.0]` region of interest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NormRect {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
}

impl NormRect {
    pub const FULL: Self = Self {
        min_x: 0.0,
        min_y: 0.0,
        max_x: 1.0,
        max_y: 1.0,
    };

    #[inline]
    pub fn clamped(self) -> Option<Self> {
        if !self.min_x.is_finite()
            || !self.min_y.is_finite()
            || !self.max_x.is_finite()
            || !self.max_y.is_finite()
        {
            return None;
        }
        let min_x = self.min_x.clamp(0.0, 1.0);
        let min_y = self.min_y.clamp(0.0, 1.0);
        let max_x = self.max_x.clamp(0.0, 1.0);
        let max_y = self.max_y.clamp(0.0, 1.0);
        if max_x - min_x < 1e-3 || max_y - min_y < 1e-3 {
            return None;
        }
        Some(Self {
            min_x,
            min_y,
            max_x,
            max_y,
        })
    }
}

/// Returns the tight normalized ROI to capture for `modal`, or `None` when `UiModalState::None`
/// so normal 3D gameplay incurs literally zero GDI calls.
pub fn modal_roi(modal: UiModalState) -> Option<NormRect> {
    match modal {
        UiModalState::None => None,
        UiModalState::ConsoleHack { .. } => Some(NormRect {
            min_x: 0.20,
            min_y: 0.12,
            max_x: 0.80,
            max_y: 0.88,
        }),
        UiModalState::EndlessVote { .. } => Some(NormRect {
            min_x: 0.10,
            min_y: 0.30,
            max_x: 0.90,
            max_y: 0.72,
        }),
        UiModalState::HubBountyBoard { .. } => Some(NormRect {
            min_x: 0.08,
            min_y: 0.12,
            max_x: 0.92,
            max_y: 0.88,
        }),
    }
}

/// Top-down RGBA8 image buffer backed by either a live cropped client ROI or a synthetic test frame.
#[derive(Clone, Debug)]
pub struct RgbaFrame {
    pub width: u32,
    pub height: u32,
    pub client_width: u32,
    pub client_height: u32,
    pub roi: NormRect,
    pub pixels: Vec<u8>,
}

impl RgbaFrame {
    pub fn new_full(width: u32, height: u32, bg: [u8; 4]) -> Self {
        let len = (width as usize) * (height as usize) * 4;
        let mut pixels = Vec::with_capacity(len);
        for _ in 0..(width as usize * height as usize) {
            pixels.extend_from_slice(&bg);
        }
        Self {
            width,
            height,
            client_width: width,
            client_height: height,
            roi: NormRect::FULL,
            pixels,
        }
    }

    #[inline]
    pub fn aspect_w_over_h(&self) -> f32 {
        (self.client_width.max(1) as f32) / (self.client_height.max(1) as f32)
    }

    /// Maps aspect-preserving height-relative coordinates `(u_h, v_h)` centered at screen midpoint
    /// `(0.5, 0.5)` into full-client normalized `[0.0..1.0] x [0.0..1.0]` coordinates.
    #[inline]
    pub fn centered_vh_to_client_norm(&self, u_h: f32, v_h: f32) -> [f32; 2] {
        [0.5 + u_h / self.aspect_w_over_h(), 0.5 + v_h]
    }

    #[inline]
    pub fn get_px(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        let s = self.pixels.get(idx..idx + 4)?;
        Some([s[0], s[1], s[2], s[3]])
    }

    #[inline]
    pub fn set_px(&mut self, x: u32, y: u32, rgba: [u8; 4]) {
        if x < self.width && y < self.height {
            let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
            if let Some(dst) = self.pixels.get_mut(idx..idx + 4) {
                dst.copy_from_slice(&rgba);
            }
        }
    }

    /// Samples a pixel at full-client normalized coordinates `(norm_x, norm_y)` (`[0.0..1.0]^2`),
    /// transparently accounting for `self.roi` when only a sub-rectangle was captured.
    #[inline]
    pub fn sample_client_norm(&self, norm_x: f32, norm_y: f32) -> Option<[u8; 4]> {
        if self.width == 0 || self.height == 0 {
            return None;
        }
        let rw = self.roi.max_x - self.roi.min_x;
        let rh = self.roi.max_y - self.roi.min_y;
        if rw <= 0.0 || rh <= 0.0 {
            return None;
        }
        let lx = (norm_x - self.roi.min_x) / rw;
        let ly = (norm_y - self.roi.min_y) / rh;
        if !(0.0..=1.0).contains(&lx) || !(0.0..=1.0).contains(&ly) {
            return None;
        }
        let px = ((lx * self.width as f32).round() as i64).clamp(0, self.width as i64 - 1) as u32;
        let py = ((ly * self.height as f32).round() as i64).clamp(0, self.height as i64 - 1) as u32;
        self.get_px(px, py)
    }

    #[inline]
    pub fn sample_centered_vh(&self, u_h: f32, v_h: f32) -> Option<[u8; 4]> {
        let [nx, ny] = self.centered_vh_to_client_norm(u_h, v_h);
        self.sample_client_norm(nx, ny)
    }

    /// Pure in-memory crop matching `capture_client_roi` pixel mapping.
    pub fn crop_norm_roi(&self, sub_roi: NormRect) -> Option<Self> {
        let r = sub_roi.clamped()?;
        let x0 = ((r.min_x * self.client_width as f32).floor() as u32).min(self.client_width);
        let y0 = ((r.min_y * self.client_height as f32).floor() as u32).min(self.client_height);
        let x1 = ((r.max_x * self.client_width as f32).ceil() as u32).min(self.client_width);
        let y1 = ((r.max_y * self.client_height as f32).ceil() as u32).min(self.client_height);
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let w = x1 - x0;
        let h = y1 - y0;
        let mut out_px = vec![0u8; (w as usize) * (h as usize) * 4];
        for yy in 0..h {
            let ny = (y0 + yy) as f32 / (self.client_height.max(1) as f32);
            for xx in 0..w {
                let nx = (x0 + xx) as f32 / (self.client_width.max(1) as f32);
                if let Some(c) = self.sample_client_norm(nx, ny) {
                    let dst = ((yy as usize) * (w as usize) + (xx as usize)) * 4;
                    out_px[dst..dst + 4].copy_from_slice(&c);
                }
            }
        }
        Some(Self {
            width: w,
            height: h,
            client_width: self.client_width,
            client_height: self.client_height,
            roi: NormRect {
                min_x: x0 as f32 / self.client_width as f32,
                min_y: y0 as f32 / self.client_height as f32,
                max_x: x1 as f32 / self.client_width as f32,
                max_y: y1 as f32 / self.client_height as f32,
            },
            pixels: out_px,
        })
    }
}

// ── Win32 GDI Client-Rect ROI Reader (Strict RAII) ───────────────────────────────────────────────

#[repr(C)]
struct WinRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct BitmapInfoHeader {
    bi_size: u32,
    bi_width: i32,
    bi_height: i32,
    bi_planes: u16,
    bi_bit_count: u16,
    bi_compression: u32,
    bi_size_image: u32,
    bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

const _: () = assert!(std::mem::size_of::<BitmapInfoHeader>() == 40);

const SRCCOPY: u32 = 0x00CC_0020;
const BI_RGB: u32 = 0;
const DIB_RGB_COLORS: u32 = 0;

#[link(name = "user32")]
extern "system" {
    fn EnumWindows(cb: extern "system" fn(isize, isize) -> i32, param: isize) -> i32;
    fn IsWindow(hwnd: isize) -> i32;
    fn IsWindowVisible(hwnd: isize) -> i32;
    fn IsIconic(hwnd: isize) -> i32;
    fn GetWindowTextW(hwnd: isize, buf: *mut u16, max: i32) -> i32;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    fn GetClientRect(hwnd: isize, rect: *mut WinRect) -> i32;
    fn GetDC(hwnd: isize) -> isize;
    fn ReleaseDC(hwnd: isize, hdc: isize) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(hdc: isize) -> isize;
    fn DeleteDC(hdc: isize) -> i32;
    fn CreateCompatibleBitmap(hdc: isize, cx: i32, cy: i32) -> isize;
    fn SelectObject(hdc: isize, h: isize) -> isize;
    fn DeleteObject(ho: isize) -> i32;
    fn BitBlt(
        hdc_dest: isize,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        hdc_src: isize,
        x1: i32,
        y1: i32,
        rop: u32,
    ) -> i32;
    fn GetDIBits(
        hdc: isize,
        hbm: isize,
        start: u32,
        lines: u32,
        bits: *mut u8,
        bmi: *mut BitmapInfoHeader,
        usage: u32,
    ) -> i32;
}

struct WindowDcGuard {
    hwnd: isize,
    hdc: isize,
}

impl WindowDcGuard {
    fn acquire(hwnd: isize) -> Result<Self, &'static str> {
        let hdc = unsafe { GetDC(hwnd) };
        if hdc == 0 {
            Err("GetDC failed")
        } else {
            Ok(Self { hwnd, hdc })
        }
    }
}

impl Drop for WindowDcGuard {
    fn drop(&mut self) {
        if self.hdc != 0 {
            unsafe {
                ReleaseDC(self.hwnd, self.hdc);
            }
        }
    }
}

struct MemDcGuard(isize);

impl MemDcGuard {
    fn create(src_hdc: isize) -> Result<Self, &'static str> {
        let hdc = unsafe { CreateCompatibleDC(src_hdc) };
        if hdc == 0 {
            Err("CreateCompatibleDC failed")
        } else {
            Ok(Self(hdc))
        }
    }
}

impl Drop for MemDcGuard {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                DeleteDC(self.0);
            }
        }
    }
}

struct BitmapGuard(isize);

impl BitmapGuard {
    fn create(src_hdc: isize, w: i32, h: i32) -> Result<Self, &'static str> {
        let hbm = unsafe { CreateCompatibleBitmap(src_hdc, w, h) };
        if hbm == 0 {
            Err("CreateCompatibleBitmap failed")
        } else {
            Ok(Self(hbm))
        }
    }
}

impl Drop for BitmapGuard {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                DeleteObject(self.0);
            }
        }
    }
}

struct SelectedObjGuard {
    mem_dc: isize,
    old_obj: isize,
}

impl SelectedObjGuard {
    fn select(mem_dc: isize, obj: isize) -> Result<Self, &'static str> {
        let old = unsafe { SelectObject(mem_dc, obj) };
        if old == 0 || old == -1 {
            Err("SelectObject failed")
        } else {
            Ok(Self {
                mem_dc,
                old_obj: old,
            })
        }
    }
}

impl Drop for SelectedObjGuard {
    fn drop(&mut self) {
        if self.old_obj != 0 {
            unsafe {
                SelectObject(self.mem_dc, self.old_obj);
            }
        }
    }
}

extern "system" fn collect_warframe_hwnd(hwnd: isize, out: isize) -> i32 {
    unsafe {
        if IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 {
            let mut title = [0u16; 16];
            let n = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
            if n == 8 && String::from_utf16_lossy(&title[..8]) == "Warframe" {
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, &mut pid);
                (*(out as *mut Vec<(isize, u32)>)).push((hwnd, pid));
            }
        }
    }
    1
}

/// Locates the visible, non-minimized Warframe window handle (`HWND`), optionally filtered by `pid`.
pub fn find_warframe_window(pid: Option<u32>) -> Option<isize> {
    let mut found: Vec<(isize, u32)> = Vec::new();
    unsafe {
        EnumWindows(collect_warframe_hwnd, &mut found as *mut _ as isize);
    }
    found
        .into_iter()
        .find(|(_, owner)| pid.is_none_or(|p| p == *owner))
        .map(|(hwnd, _)| hwnd)
}

/// Captures a normalized `[0.0..1.0]^2` client-area sub-rectangle of `hwnd` into a top-down `RgbaFrame`.
/// Uses strict RAII guards so `SelectObject`, `DeleteObject`, `DeleteDC`, and `ReleaseDC` always run
/// in reverse order with zero GDI handle leaks on any error path.
pub fn capture_client_roi(hwnd: isize, roi: NormRect) -> Result<RgbaFrame, &'static str> {
    if hwnd == 0 || unsafe { IsWindow(hwnd) == 0 || IsIconic(hwnd) != 0 } {
        return Err("invalid or minimized window");
    }
    let clamped = roi.clamped().ok_or("empty or invalid NormRect")?;

    let mut rc = WinRect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if unsafe { GetClientRect(hwnd, &mut rc) } == 0 {
        return Err("GetClientRect failed");
    }
    let client_w = rc.right - rc.left;
    let client_h = rc.bottom - rc.top;
    if client_w < 64 || client_h < 64 {
        return Err("client rect too small");
    }

    let x0 = ((clamped.min_x * client_w as f32).floor() as i32).clamp(0, client_w - 1);
    let y0 = ((clamped.min_y * client_h as f32).floor() as i32).clamp(0, client_h - 1);
    let x1 = ((clamped.max_x * client_w as f32).ceil() as i32).clamp(x0 + 1, client_w);
    let y1 = ((clamped.max_y * client_h as f32).ceil() as i32).clamp(y0 + 1, client_h);
    let crop_w = x1 - x0;
    let crop_h = y1 - y0;

    GDI_CAPTURE_CALLS.fetch_add(1, Ordering::Relaxed);

    let wnd_dc = WindowDcGuard::acquire(hwnd)?;
    let mem_dc = MemDcGuard::create(wnd_dc.hdc)?;
    let bmp = BitmapGuard::create(wnd_dc.hdc, crop_w, crop_h)?;
    let sel = SelectedObjGuard::select(mem_dc.0, bmp.0)?;

    let blt_ok = unsafe {
        BitBlt(
            mem_dc.0,
            0,
            0,
            crop_w,
            crop_h,
            wnd_dc.hdc,
            x0,
            y0,
            SRCCOPY,
        )
    };
    // Deselect `bmp` from `mem_dc` before calling `GetDIBits` per MSDN contract.
    drop(sel);
    if blt_ok == 0 {
        return Err("BitBlt failed");
    }

    let mut bmi = BitmapInfoHeader {
        bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
        bi_width: crop_w,
        bi_height: -crop_h, // top-down scanlines
        bi_planes: 1,
        bi_bit_count: 32,
        bi_compression: BI_RGB,
        bi_size_image: (crop_w as u32) * (crop_h as u32) * 4,
        bi_x_pels_per_meter: 0,
        bi_y_pels_per_meter: 0,
        bi_clr_used: 0,
        bi_clr_important: 0,
    };

    let mut pixels = vec![0u8; (crop_w as usize) * (crop_h as usize) * 4];
    let lines = unsafe {
        GetDIBits(
            mem_dc.0,
            bmp.0,
            0,
            crop_h as u32,
            pixels.as_mut_ptr(),
            &mut bmi,
            DIB_RGB_COLORS,
        )
    };
    if lines == 0 {
        return Err("GetDIBits failed");
    }

    // Convert BGRA -> RGBA in-place.
    for px in pixels.chunks_exact_mut(4) {
        px.swap(0, 2);
        px[3] = 255;
    }

    Ok(RgbaFrame {
        width: crop_w as u32,
        height: crop_h as u32,
        client_width: client_w as u32,
        client_height: client_h as u32,
        roi: NormRect {
            min_x: x0 as f32 / client_w as f32,
            min_y: y0 as f32 / client_h as f32,
            max_x: x1 as f32 / client_w as f32,
            max_y: y1 as f32 / client_h as f32,
        },
        pixels,
    })
}

// ── Pure `&RgbaFrame` Feature Extractors ─────────────────────────────────────────────────────────

#[inline]
fn signal_v(rgba: [u8; 4]) -> f32 {
    let max_c = rgba[0].max(rgba[1]).max(rgba[2]) as f32 / 255.0;
    let luma = (0.299 * rgba[0] as f32 + 0.587 * rgba[1] as f32 + 0.114 * rgba[2] as f32) / 255.0;
    0.6 * max_c + 0.4 * luma
}

#[inline]
fn sample_vh_v(frame: &RgbaFrame, u_h: f32, v_h: f32) -> Option<f32> {
    frame.sample_centered_vh(u_h, v_h).map(signal_v)
}

/// Extracts Grineer/Orokin rotor needle angle, angular velocity, and toggled/untoggled radial pins
/// from a full or cropped `RgbaFrame` across arbitrary `16:9` / `21:9` resolutions.
pub fn extract_grineer_observation(
    frame: &RgbaFrame,
    prev_needle: Option<(f32, f32)>,
    latency_comp_s: f32,
) -> Option<GrineerObservation> {
    const N_ANG: usize = 360;
    const NEEDLE_RADII: [f32; 4] = [0.228, 0.238, 0.248, 0.258];
    const INNER_PIN_RADII: [f32; 3] = [0.122, 0.133, 0.144];
    const OUTER_PIN_RADII: [f32; 3] = [0.172, 0.183, 0.194];

    // Estimate dark modal backdrop near hub center and outside the wheel.
    let mut bg_sum = 0.0f32;
    let mut bg_cnt = 0u32;
    for k in 0..16 {
        let th = (k as f32) * (TAU / 16.0);
        let (s, c) = th.sin_cos();
        for r in [0.035f32, 0.310f32] {
            if let Some(v) = sample_vh_v(frame, r * c, r * s) {
                bg_sum += v;
                bg_cnt += 1;
            }
        }
    }
    if bg_cnt == 0 {
        return None;
    }
    let bg_v = bg_sum / (bg_cnt as f32);

    let mut needle_ring = [0.0f32; N_ANG];
    let mut inner_ring = [0.0f32; N_ANG];
    let mut outer_ring = [0.0f32; N_ANG];

    for i in 0..N_ANG {
        let th = -PI + (i as f32) * (TAU / N_ANG as f32);
        let (s, c) = th.sin_cos();

        let mut ns = 0.0f32;
        for r in NEEDLE_RADII {
            ns += sample_vh_v(frame, r * c, r * s)?;
        }
        needle_ring[i] = ns / (NEEDLE_RADII.len() as f32) - bg_v;

        let mut ins = 0.0f32;
        for r in INNER_PIN_RADII {
            ins += sample_vh_v(frame, r * c, r * s)?;
        }
        inner_ring[i] = ins / (INNER_PIN_RADII.len() as f32) - bg_v;

        let mut outs = 0.0f32;
        for r in OUTER_PIN_RADII {
            outs += sample_vh_v(frame, r * c, r * s)?;
        }
        outer_ring[i] = outs / (OUTER_PIN_RADII.len() as f32) - bg_v;
    }

    // 1. Needle angle via circular centroid around global peak.
    let (best_idx, &best_needle) = needle_ring
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())?;
    if best_needle < 0.30 {
        return None;
    }

    let mut n_cos = 0.0f32;
    let mut n_sin = 0.0f32;
    for delta in -12i32..=12i32 {
        let idx = (best_idx as i32 + delta).rem_euclid(N_ANG as i32) as usize;
        let w = (needle_ring[idx] - 0.22).max(0.0);
        if w > 0.0 {
            let th = -PI + (idx as f32) * (TAU / N_ANG as f32);
            let (s, c) = th.sin_cos();
            n_cos += c * w;
            n_sin += s * w;
        }
    }
    if n_cos.hypot(n_sin) < 1e-4 {
        return None;
    }
    let needle_angle_rad = n_sin.atan2(n_cos);

    // 2. Pin clusters along combined inner/outer pin rings, starting at an inactive gap so circular
    //    wrap-around never splits a pin in half.
    let mut active = [false; N_ANG];
    for i in 0..N_ANG {
        active[i] = inner_ring[i].max(outer_ring[i]) > 0.25;
    }
    let gap_idx = active.iter().position(|&a| !a)?;

    let mut pins = Vec::with_capacity(8);
    let mut offset = 1usize;
    while offset <= N_ANG {
        let idx = (gap_idx + offset) % N_ANG;
        if !active[idx] {
            offset += 1;
            continue;
        }
        let mut p_cos = 0.0f32;
        let mut p_sin = 0.0f32;
        let mut in_sum = 0.0f32;
        let mut out_sum = 0.0f32;
        let mut width = 0usize;

        while offset <= N_ANG {
            let k = (gap_idx + offset) % N_ANG;
            if !active[k] {
                break;
            }
            let strength = inner_ring[k].max(outer_ring[k]);
            let th = -PI + (k as f32) * (TAU / N_ANG as f32);
            let (s, c) = th.sin_cos();
            p_cos += c * strength;
            p_sin += s * strength;
            in_sum += inner_ring[k].max(0.0);
            out_sum += outer_ring[k].max(0.0);
            width += 1;
            offset += 1;
        }

        if (2..=32).contains(&width) && p_cos.hypot(p_sin) > 1e-4 {
            pins.push(GrineerPin {
                angle_rad: p_sin.atan2(p_cos),
                toggled: in_sum > out_sum,
            });
        }
    }

    if !(1..=8).contains(&pins.len()) {
        return None;
    }
    pins.sort_by(|a, b| a.angle_rad.partial_cmp(&b.angle_rad).unwrap());

    let angular_vel_rad_s = match prev_needle {
        Some((prev_ang, dt_s)) if prev_ang.is_finite() && dt_s.is_finite() && dt_s > 1e-4 => {
            angular_diff_rad(needle_angle_rad, prev_ang) / dt_s
        }
        _ => 0.0,
    };

    Some(GrineerObservation {
        needle_angle_rad,
        angular_vel_rad_s,
        pins,
        latency_comp_s,
    })
}

/// Extracted 7-tile Corpus 6-bit edge masks plus client-normalized click centers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CorpusHexExtraction {
    pub masks: [u8; 7],
    pub centers: [[f32; 2]; 7],
}

/// Extracts the 7-hexagon Corpus edge masks (`0` = center, `1..=6` = clockwise outer ring) and
/// aspect-accurate client-normalized tile centers from `frame`.
pub fn extract_corpus_hex_masks(frame: &RgbaFrame) -> Option<CorpusHexExtraction> {
    const SPOKE_RADII: [f32; 5] = [0.028, 0.039, 0.050, 0.061, 0.072];
    const BG_CORNER_RADIUS: f32 = 0.052;

    let mut tile_vh = [[0.0f32, 0.0f32]; 7];
    for k in 1..=6 {
        let th = -0.5 * PI + ((k - 1) as f32) * (PI / 3.0);
        let (s, c) = th.sin_cos();
        tile_vh[k] = [CORPUS_HEX_PITCH_H * c, CORPUS_HEX_PITCH_H * s];
    }

    let mut masks = [0u8; 7];
    let mut centers = [[0.5f32, 0.5f32]; 7];

    for (t, &[cu, cv]) in tile_vh.iter().enumerate() {
        centers[t] = frame.centered_vh_to_client_norm(cu, cv);

        // Off-spoke baseline sampled toward the 6 hexagon vertices (`theta_d + 30 deg`).
        let mut bg_sum = 0.0f32;
        for d in 0..6 {
            let corner_th = -0.5 * PI + (d as f32) * (PI / 3.0) + (PI / 6.0);
            let (s, c) = corner_th.sin_cos();
            bg_sum += sample_vh_v(frame, cu + BG_CORNER_RADIUS * c, cv + BG_CORNER_RADIUS * s)?;
        }
        let local_bg = bg_sum / 6.0;

        let mut mask = 0u8;
        for d in 0..6u8 {
            let spoke_th = -0.5 * PI + (d as f32) * (PI / 3.0);
            let (s, c) = spoke_th.sin_cos();
            let mut spoke_sum = 0.0f32;
            for r in SPOKE_RADII {
                spoke_sum += sample_vh_v(frame, cu + r * c, cv + r * s)?;
            }
            let spoke_avg = spoke_sum / (SPOKE_RADII.len() as f32);
            if spoke_avg > local_bg + 0.22 {
                mask |= 1 << d;
            }
        }
        masks[t] = mask;
    }

    if masks.iter().all(|&m| m == 0) {
        return None;
    }

    Some(CorpusHexExtraction { masks, centers })
}

/// Detected client-normalized `[norm_x, norm_y]` click centers for Endless mission rotation votes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EndlessVoteButtons {
    pub extract_norm: [f32; 2],
    pub continue_norm: [f32; 2],
}

/// Detects the left (`Extract / Leave`) and right (`Continue / Battle`) choice buttons on
/// `UiModalState::EndlessVote` frames across `16:9` and `21:9` aspect ratios.
pub fn detect_endless_vote_buttons(frame: &RgbaFrame) -> Option<EndlessVoteButtons> {
    // Baseline sampled in the central gap between buttons and below them.
    let mut bg_sum = 0.0f32;
    let mut bg_cnt = 0u32;
    for u in [-0.05f32, 0.0, 0.05] {
        for v in [-0.02f32, 0.02, 0.06, 0.20] {
            if let Some(val) = sample_vh_v(frame, u, v) {
                bg_sum += val;
                bg_cnt += 1;
            }
        }
    }
    if bg_cnt == 0 {
        return None;
    }
    let bg_v = bg_sum / (bg_cnt as f32);

    let scan_panel = |u_lo: f32, u_hi: f32| -> Option<([f32; 2], f32)> {
        const NX: usize = 24;
        const NY: usize = 14;
        let mut sum_u = 0.0f32;
        let mut sum_v = 0.0f32;
        let mut sum_w = 0.0f32;
        let mut bright_sum = 0.0f32;
        let mut active_cnt = 0usize;

        for iy in 0..NY {
            let v_h = -0.07 + (iy as f32 + 0.5) / (NY as f32) * 0.18;
            for ix in 0..NX {
                let u_h = u_lo + (ix as f32 + 0.5) / (NX as f32) * (u_hi - u_lo);
                let val = sample_vh_v(frame, u_h, v_h)?;
                let w = val - (bg_v + 0.22);
                if w > 0.0 {
                    sum_u += u_h * w;
                    sum_v += v_h * w;
                    sum_w += w;
                    bright_sum += val;
                    active_cnt += 1;
                }
            }
        }
        if active_cnt < 24 || sum_w < 1e-3 {
            return None;
        }
        let cu = sum_u / sum_w;
        let cv = sum_v / sum_w;
        Some((
            frame.centered_vh_to_client_norm(cu, cv),
            bright_sum / (active_cnt as f32),
        ))
    };

    let (extract_norm, left_bright) = scan_panel(-0.48, -0.18)?;
    let (continue_norm, right_bright) = scan_panel(0.18, 0.48)?;

    if bg_v + 0.15 >= left_bright || bg_v + 0.15 >= right_bright {
        return None;
    }

    Some(EndlessVoteButtons {
        extract_norm,
        continue_norm,
    })
}

/// Extracts glowing golden/amber Narmer console nodes (`8` radial slots) from a captured ROI.
pub fn extract_narmer_observation(
    frame: &RgbaFrame,
) -> Option<wf_autopilot::minigames::NarmerObservation> {
    const SLOTS: usize = 8;
    const RING_R_H: f32 = 0.22;
    let mut nodes = Vec::new();
    let mut bg_sum = 0.0f32;
    for k in 0..SLOTS {
        let ang = (k as f32) * std::f32::consts::TAU / (SLOTS as f32);
        if let Some(bg) = frame.sample_centered_vh(ang.sin() * 0.11, -ang.cos() * 0.11) {
            bg_sum += (bg[0] as f32 + bg[1] as f32 + bg[2] as f32) / 3.0;
        }
    }
    let bg_avg = bg_sum / SLOTS as f32;
    if !(2.0..=235.0).contains(&bg_avg) {
        return None;
    }

    for k in 0..SLOTS {
        let ang = (k as f32) * std::f32::consts::TAU / (SLOTS as f32);
        let u_h = ang.sin() * RING_R_H;
        let v_h = -ang.cos() * RING_R_H;
        let Some(px) = frame.sample_centered_vh(u_h, v_h) else {
            continue;
        };
        let lum = (px[0] as f32 * 0.35 + px[1] as f32 * 0.45 + px[2] as f32 * 0.20) - bg_avg;
        let warm = (px[0] as i32 - px[2] as i32) >= 28;
        if lum >= 38.0 && warm {
            let [nx, ny] = frame.centered_vh_to_client_norm(u_h, v_h);
            let connected = px[1] >= 210 && px[2] >= 140;
            nodes.push(wf_autopilot::minigames::NarmerNode {
                norm_x: nx,
                norm_y: ny,
                connected,
            });
        }
    }
    if nodes.is_empty() {
        return None;
    }
    Some(wf_autopilot::minigames::NarmerObservation {
        cursor_norm: None,
        mirrored: true,
        nodes,
        align_tol: 0.025,
    })
}

/// High-level output from on-demand modal vision polling.
#[derive(Clone, Debug, PartialEq)]
pub enum ModalVisionResult {
    Grineer(GrineerObservation),
    Corpus(CorpusHexExtraction),
    Narmer(wf_autopilot::minigames::NarmerObservation),
    EndlessVote(EndlessVoteButtons),
}

/// Polls live window vision **strictly on demand**: returns `None` immediately with `0` Win32/GDI
/// calls whenever `modal == UiModalState::None`.
pub fn poll_modal_vision(
    modal: UiModalState,
    hwnd: isize,
    prev_grineer_needle: Option<(f32, f32)>,
    latency_comp_s: f32,
) -> Option<ModalVisionResult> {
    let roi = modal_roi(modal)?;
    let frame = capture_client_roi(hwnd, roi).ok()?;
    analyze_modal_frame(modal, &frame, prev_grineer_needle, latency_comp_s)
}

/// Pure modal dispatcher over an already-captured `RgbaFrame`.
pub fn analyze_modal_frame(
    modal: UiModalState,
    frame: &RgbaFrame,
    prev_grineer_needle: Option<(f32, f32)>,
    latency_comp_s: f32,
) -> Option<ModalVisionResult> {
    match modal {
        UiModalState::None | UiModalState::HubBountyBoard { .. } => None,
        UiModalState::EndlessVote { .. } => {
            detect_endless_vote_buttons(frame).map(ModalVisionResult::EndlessVote)
        }
        UiModalState::ConsoleHack { faction, .. } => match faction {
            HackFaction::Grineer => {
                extract_grineer_observation(frame, prev_grineer_needle, latency_comp_s)
                    .map(ModalVisionResult::Grineer)
            }
            HackFaction::Corpus => {
                extract_corpus_hex_masks(frame).map(ModalVisionResult::Corpus)
            }
            HackFaction::Unknown => extract_corpus_hex_masks(frame)
                .map(ModalVisionResult::Corpus)
                .or_else(|| {
                    extract_grineer_observation(frame, prev_grineer_needle, latency_comp_s)
                        .map(ModalVisionResult::Grineer)
                }),
            HackFaction::Narmer => {
                extract_narmer_observation(frame).map(ModalVisionResult::Narmer)
            }
        },
    }
}

// ── Universal Star Chart / Menu UI Vision (Windows.Media.Ocr, zero hardcoded coordinates) ───────

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct OcrTextBox {
    pub text: String,
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
    pub center: [f32; 2],
}

fn normalize_ui_token(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'ё' | 'Ё' => 'е',
            _ => c,
        })
        .flat_map(|c| c.to_lowercase())
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn edit_distance(a: &str, b: &str) -> usize {
    let av: Vec<char> = a.chars().collect();
    let bv: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=bv.len()).collect();
    let mut cur = vec![0usize; bv.len() + 1];
    for (i, &ca) in av.iter().enumerate() {
        cur[0] = i + 1;
        for (j, &cb) in bv.iter().enumerate() {
            let cost = usize::from(ca != cb);
            cur[j + 1] = (prev[j + 1] + 1).min(cur[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[bv.len()]
}

/// Finds the best matching OCR label among `boxes` for any of `aliases` (case-insensitive,
/// exact token > substring > bounded Levenshtein fuzzy match).
pub fn find_ui_label(boxes: &[OcrTextBox], aliases: &[&str]) -> Option<OcrTextBox> {
    let norm_aliases: Vec<String> = aliases
        .iter()
        .map(|a| normalize_ui_token(a))
        .filter(|a| !a.is_empty())
        .collect();
    if norm_aliases.is_empty() {
        return None;
    }

    let mut best: Option<(u8, usize, &OcrTextBox)> = None;
    for b in boxes {
        let nb = normalize_ui_token(&b.text);
        if nb.is_empty() {
            continue;
        }
        let words: Vec<&str> = nb.split_whitespace().collect();
        for alias in &norm_aliases {
            let a_len = alias.chars().count();
            let candidate = if nb == *alias || words.iter().any(|w| *w == alias.as_str()) {
                Some((0u8, 0usize))
            } else if a_len >= 4 && nb.contains(alias.as_str()) {
                Some((1u8, nb.chars().count().saturating_sub(a_len)))
            } else {
                let max_d = if a_len >= 8 {
                    2
                } else if a_len >= 4 {
                    1
                } else {
                    0
                };
                if max_d > 0 {
                    let d_line = edit_distance(&nb, alias);
                    let d_word = words
                        .iter()
                        .map(|w| edit_distance(w, alias))
                        .min()
                        .unwrap_or(usize::MAX);
                    let d = d_line.min(d_word);
                    (d <= max_d).then_some((2u8, d))
                } else {
                    None
                }
            };
            if let Some((tier, penalty)) = candidate {
                let better = best.is_none_or(|(bt, bp, _)| (tier, penalty) < (bt, bp));
                if better {
                    best = Some((tier, penalty, b));
                }
            }
        }
    }
    best.map(|(_, _, b)| b.clone())
}

const PLANET_ALIASES: &[(&[&str], &[&str])] = &[
    (&["void", "бездна"], &["БЕЗДНА", "VOID"]),
    (&["earth", "земля"], &["ЗЕМЛЯ", "EARTH"]),
    (&["venus", "венера"], &["ВЕНЕРА", "VENUS"]),
    (&["mercury", "меркурий"], &["МЕРКУРИЙ", "MERCURY"]),
    (&["mars", "марс"], &["МАРС", "MARS"]),
    (&["phobos", "фобос"], &["ФОБОС", "PHOBOS"]),
    (&["ceres", "церера"], &["ЦЕРЕРА", "CERES"]),
    (&["jupiter", "юпитер"], &["ЮПИТЕР", "JUPITER"]),
    (&["europa", "европа"], &["ЕВРОПА", "EUROPA"]),
    (&["saturn", "сатурн"], &["САТУРН", "SATURN"]),
    (&["uranus", "уран"], &["УРАН", "URANUS"]),
    (&["neptune", "нептун"], &["НЕПТУН", "NEPTUNE"]),
    (&["pluto", "плутон"], &["ПЛУТОН", "PLUTO"]),
    (&["sedna", "седна"], &["СЕДНА", "SEDNA"]),
    (&["eris", "эрида"], &["ЭРИДА", "ERIS"]),
    (&["deimos", "деймос"], &["ДЕЙМОС", "DEIMOS"]),
    (&["lua", "луа"], &["ЛУА", "LUA"]),
    (&["kuva", "крепость кувы"], &["КРЕПОСТЬ КУВЫ", "KUVA FORTRESS"]),
    (&["zariman", "зариман"], &["ЗАРИМАН", "ZARIMAN"]),
];

const KNOWN_NODE_PLANETS: &[(&str, &str)] = &[
    ("ukko", "void"), ("hepit", "void"), ("mot", "void"), ("oxomoco", "void"),
    ("marduk", "void"), ("taranis", "void"), ("teshub", "void"), ("ani", "void"),
    ("stribog", "void"), ("tiwaz", "void"), ("aten", "void"), ("mithra", "void"), ("belenus", "void"),
    ("mantle", "earth"), ("e prime", "earth"), ("mariana", "earth"), ("pacific", "earth"), ("gaia", "earth"),
    ("hydron", "sedna"), ("adaro", "sedna"), ("kappa", "sedna"), ("rusalka", "sedna"),
    ("cassini", "saturn"), ("helen", "saturn"), ("telesto", "saturn"), ("titan", "saturn"),
    ("apollo", "lua"), ("copernicus", "lua"), ("pavlov", "lua"), ("yuvarium", "lua"), ("circulus", "lua"),
    ("seimeni", "ceres"), ("gabii", "ceres"), ("lex", "ceres"), ("nuovo", "ceres"),
    ("olympus", "mars"), ("ares", "mars"), ("ara", "mars"), ("augustus", "mars"),
    ("io", "jupiter"), ("themisto", "jupiter"), ("elara", "jupiter"), ("ananke", "jupiter"),
    ("laomedeia", "neptune"), ("despina", "neptune"), ("triton", "neptune"),
    ("hieracon", "pluto"), ("hydra", "pluto"), ("oceanum", "pluto"),
    ("ophelia", "uranus"), ("umbriel", "uranus"), ("titania", "uranus"),
    ("ishtar", "venus"), ("venera", "venus"), ("kiliken", "venus"),
    ("termina", "mercury"), ("apollodorus", "mercury"), ("m prime", "mercury"),
    ("magnacidium", "deimos"), ("horend", "deimos"), ("terrorem", "deimos"),
];

/// Resolves `"planet/node"` (in EN or RU) or bare `"node"` into `(planet_ocr_aliases, node_label)`.
pub fn resolve_mission_planet(mission: &str) -> (Option<Vec<String>>, String) {
    let trimmed = mission.trim();
    let lookup_planet = |key: &str| -> Option<Vec<String>> {
        let nk = normalize_ui_token(key);
        for &(keys, labels) in PLANET_ALIASES {
            if keys.iter().any(|k| *k == nk) {
                return Some(labels.iter().map(|s| (*s).to_owned()).collect());
            }
        }
        (!nk.is_empty()).then(|| vec![key.trim().to_owned()])
    };

    if let Some((planet_raw, node_raw)) = trimmed.split_once('/').or_else(|| trimmed.split_once(':')) {
        return (lookup_planet(planet_raw), node_raw.trim().to_owned());
    }

    let n_node = normalize_ui_token(trimmed);
    let planet = KNOWN_NODE_PLANETS
        .iter()
        .find(|(n, _)| *n == n_node)
        .and_then(|(_, p)| lookup_planet(p));
    (planet, trimmed.to_owned())
}

/// Runs built-in `Windows.Media.Ocr` over an image file on disk (`en-US`, `ru-RU`, etc.),
/// returning normalized `[0..1]` text bounding boxes without external crates or hardcoded coordinates.
pub fn ocr_scan_image_path(path: &std::path::Path, langs: &[&str]) -> Result<Vec<OcrTextBox>, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let path_escaped = path.to_string_lossy().replace('\'', "''");
    let langs_ps = langs
        .iter()
        .map(|l| format!("'{}'", l.replace('\'', "''")))
        .collect::<Vec<_>>()
        .join(",");

    let script = format!(
        r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Storage.StorageFile, Windows.Storage, ContentType=WindowsRuntime]
$null = [Windows.Graphics.Imaging.BitmapDecoder, Windows.Graphics.Imaging, ContentType=WindowsRuntime]
$null = [Windows.Media.Ocr.OcrEngine, Windows.Foundation, ContentType=WindowsRuntime]
$null = [Windows.Globalization.Language, Windows.Globalization, ContentType=WindowsRuntime]
$asTask = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {{ $_.Name -eq 'AsTask' -and $_.IsGenericMethod -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -like 'IAsyncOperation*' }})[0]
function Await($op, $type) {{ $m = $asTask.MakeGenericMethod($type); $t = $m.Invoke($null, @($op)); $t.Wait(); $t.Result }}
$file = Await ([Windows.Storage.StorageFile]::GetFileFromPathAsync('{path_escaped}')) ([Windows.Storage.StorageFile])
$stream = Await ($file.OpenAsync([Windows.Storage.FileAccessMode]::Read)) ([Windows.Storage.Streams.IRandomAccessStream])
$decoder = Await ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder])
$bmp = Await ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])
$pw = [double]$bmp.PixelWidth; $ph = [double]$bmp.PixelHeight
$inv = [System.Globalization.CultureInfo]::InvariantCulture
foreach ($lang in @({langs_ps})) {{
  $eng = [Windows.Media.Ocr.OcrEngine]::TryCreateFromLanguage([Windows.Globalization.Language]::new($lang))
  if ($null -eq $eng) {{ continue }}
  $res = Await ($eng.RecognizeAsync($bmp)) ([Windows.Media.Ocr.OcrResult])
  foreach ($line in $res.Lines) {{
    $minX = 1e9; $minY = 1e9; $maxX = 0.0; $maxY = 0.0
    foreach ($w in $line.Words) {{
      $r = $w.BoundingRect
      if ($r.X -lt $minX) {{ $minX = $r.X }}
      if ($r.Y -lt $minY) {{ $minY = $r.Y }}
      if (($r.X + $r.Width) -gt $maxX) {{ $maxX = $r.X + $r.Width }}
      if (($r.Y + $r.Height) -gt $maxY) {{ $maxY = $r.Y + $r.Height }}
    }}
    $txt = ($line.Text -replace "[\r\n\t]+", " ").Trim()
    if ($txt.Length -gt 0) {{
      [Console]::WriteLine(($minX/$pw).ToString('F4',$inv) + "`t" + ($minY/$ph).ToString('F4',$inv) + "`t" + ($maxX/$pw).ToString('F4',$inv) + "`t" + ($maxY/$ph).ToString('F4',$inv) + "`t" + $txt)
    }}
  }}
}}
"#
    );

    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("powershell ocr spawn: {e}"))?;

    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("ocr failed: {}", err.trim()));
    }

    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut boxes = Vec::new();
    for line in stdout.lines() {
        let mut parts = line.splitn(5, '\t');
        let (Some(x0), Some(y0), Some(x1), Some(y1), Some(txt)) =
            (parts.next(), parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let (Ok(min_x), Ok(min_y), Ok(max_x), Ok(max_y)) = (
            x0.trim().parse::<f32>(),
            y0.trim().parse::<f32>(),
            x1.trim().parse::<f32>(),
            y1.trim().parse::<f32>(),
        ) else {
            continue;
        };
        let text = txt.trim().to_owned();
        if !text.is_empty() && max_x > min_x && max_y > min_y {
            boxes.push(OcrTextBox {
                text,
                min_x,
                min_y,
                max_x,
                max_y,
                center: [0.5 * (min_x + max_x), 0.5 * (min_y + max_y)],
            });
        }
    }
    Ok(boxes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wf_autopilot::minigames::{is_corpus_solved, rotate_hex_mask_cw, solve_corpus_board, solve_grineer_step};

    fn paint_disc_vh(frame: &mut RgbaFrame, cu_h: f32, cv_h: f32, radius_h: f32, rgba: [u8; 4]) {
        let h = frame.client_height as f32;
        let r_px = (radius_h * h).ceil() as i32;
        let [cnx, cny] = frame.centered_vh_to_client_norm(cu_h, cv_h);
        let cx = (cnx * frame.width as f32).round() as i32;
        let cy = (cny * frame.height as f32).round() as i32;
        let r2 = (radius_h * h) * (radius_h * h);
        for dy in -r_px..=r_px {
            for dx in -r_px..=r_px {
                if ((dx * dx + dy * dy) as f32) <= r2 {
                    let px = cx + dx;
                    let py = cy + dy;
                    if px >= 0 && py >= 0 {
                        frame.set_px(px as u32, py as u32, rgba);
                    }
                }
            }
        }
    }

    fn paint_segment_vh(
        frame: &mut RgbaFrame,
        u0: f32,
        v0: f32,
        u1: f32,
        v1: f32,
        half_thick_h: f32,
        rgba: [u8; 4],
    ) {
        let steps = (((u1 - u0).hypot(v1 - v0) * frame.client_height as f32) * 2.0)
            .ceil()
            .max(8.0) as usize;
        for i in 0..=steps {
            let t = (i as f32) / (steps as f32);
            paint_disc_vh(
                frame,
                u0 + (u1 - u0) * t,
                v0 + (v1 - v0) * t,
                half_thick_h,
                rgba,
            );
        }
    }

    fn render_synthetic_grineer_frame(
        width: u32,
        height: u32,
        needle_angle: f32,
        pins: &[(f32, bool)],
    ) -> RgbaFrame {
        let mut frame = RgbaFrame::new_full(width, height, [14, 16, 22, 255]);
        // Render sweeping bright needle arc on `r_h in [0.224, 0.262]`.
        let (ns, nc) = needle_angle.sin_cos();
        paint_segment_vh(
            &mut frame,
            0.222 * nc,
            0.222 * ns,
            0.262 * nc,
            0.262 * ns,
            0.008,
            [255, 240, 185, 255],
        );

        // Render toggled pins inward (`r_h in [0.120, 0.146]`) and untoggled pins outward (`[0.170, 0.196]`).
        for &(ang, toggled) in pins {
            let (s, c) = ang.sin_cos();
            let (r0, r1, color) = if toggled {
                (0.118, 0.148, [255, 195, 55, 255])
            } else {
                (0.168, 0.198, [235, 155, 40, 255])
            };
            paint_segment_vh(&mut frame, r0 * c, r0 * s, r1 * c, r1 * s, 0.009, color);
        }
        frame
    }

    fn render_synthetic_corpus_frame(width: u32, height: u32, masks: &[u8; 7]) -> RgbaFrame {
        let mut frame = RgbaFrame::new_full(width, height, [10, 18, 28, 255]);
        let mut tile_vh = [[0.0f32, 0.0f32]; 7];
        for k in 1..=6 {
            let th = -0.5 * PI + ((k - 1) as f32) * (PI / 3.0);
            let (s, c) = th.sin_cos();
            tile_vh[k] = [CORPUS_HEX_PITCH_H * c, CORPUS_HEX_PITCH_H * s];
        }

        for (t, &m) in masks.iter().enumerate() {
            let [cu, cv] = tile_vh[t];
            if m != 0 {
                paint_disc_vh(&mut frame, cu, cv, 0.011, [90, 225, 255, 255]);
            }
            for d in 0..6u8 {
                if ((m >> d) & 1) != 0 {
                    let th = -0.5 * PI + (d as f32) * (PI / 3.0);
                    let (s, c) = th.sin_cos();
                    paint_segment_vh(
                        &mut frame,
                        cu + 0.012 * c,
                        cv + 0.012 * s,
                        cu + 0.082 * c,
                        cv + 0.082 * s,
                        0.0055,
                        [85, 235, 255, 255],
                    );
                }
            }
        }
        frame
    }

    fn render_synthetic_endless_vote_frame(width: u32, height: u32) -> RgbaFrame {
        let mut frame = RgbaFrame::new_full(width, height, [12, 14, 20, 255]);
        // Left Extract button centered at `u_h = -0.33, v_h = +0.02`
        for row in -5..=5 {
            let v = 0.02 + (row as f32) * 0.008;
            paint_segment_vh(&mut frame, -0.44, v, -0.22, v, 0.006, [225, 190, 110, 255]);
        }
        // Right Continue/Battle button centered at `u_h = +0.33, v_h = +0.02`
        for row in -5..=5 {
            let v = 0.02 + (row as f32) * 0.008;
            paint_segment_vh(&mut frame, 0.22, v, 0.44, v, 0.006, [110, 210, 245, 255]);
        }
        frame
    }

    #[test]
    fn poll_modal_vision_is_zero_cost_when_modal_is_none() {
        let before = gdi_capture_count();
        for _ in 0..100 {
            assert_eq!(poll_modal_vision(UiModalState::None, 0, None, 0.02), None);
        }
        assert_eq!(
            gdi_capture_count(),
            before,
            "UiModalState::None must never invoke Win32 GDI capture"
        );
    }

    #[test]
    fn extract_grineer_across_1080p_1440p_16x9_and_3440x1440_21x9() {
        let pins_truth = [
            (-0.5 * PI, true),
            (0.0, false),
            (0.25 * PI, true),
            (0.75 * PI, false),
            (-0.75 * PI, false),
        ];
        // Needle approaching the untoggled pin at `0.0 rad` (`needle = -0.06`, `omega = +3.0`, `lat = 0.02` -> `0.0`).
        let prev_needle = -0.11f32;
        let cur_needle = -0.06f32;
        let dt_s = 1.0 / 60.0; // omega = +3.0 rad/s

        for &(w, h) in &[(1920u32, 1080u32), (2560, 1440), (3440, 1440)] {
            let full = render_synthetic_grineer_frame(w, h, cur_needle, &pins_truth);
            let roi = modal_roi(UiModalState::ConsoleHack {
                faction: HackFaction::Grineer,
                ciphers_blocked: false,
            })
            .unwrap();
            let cropped = full.crop_norm_roi(roi).expect("crop ROI");

            let obs = extract_grineer_observation(&cropped, Some((prev_needle, dt_s)), 0.02)
                .unwrap_or_else(|| panic!("Grineer extraction failed at {w}x{h}"));

            assert!(
                angular_diff_rad(obs.needle_angle_rad, cur_needle).abs() < 0.025,
                "{w}x{h}: needle err too high: got {}, want {cur_needle}",
                obs.needle_angle_rad
            );
            assert!(
                (obs.angular_vel_rad_s - 3.0).abs() < 0.35,
                "{w}x{h}: omega got {}",
                obs.angular_vel_rad_s
            );
            assert_eq!(obs.pins.len(), pins_truth.len(), "{w}x{h}: pin count mismatch");

            for &(want_ang, want_toggled) in &pins_truth {
                let matched = obs
                    .pins
                    .iter()
                    .min_by(|a, b| {
                        angular_diff_rad(a.angle_rad, want_ang)
                            .abs()
                            .partial_cmp(&angular_diff_rad(b.angle_rad, want_ang).abs())
                            .unwrap()
                    })
                    .unwrap();
                assert!(
                    angular_diff_rad(matched.angle_rad, want_ang).abs() < 0.03,
                    "{w}x{h}: pin angle mismatch"
                );
                assert_eq!(matched.toggled, want_toggled, "{w}x{h}: toggled state mismatch");
            }

            let step = solve_grineer_step(&obs);
            assert!(
                step.press_space,
                "{w}x{h}: extracted Grineer frame should trigger Space lead pulse"
            );
        }
    }

    #[test]
    fn extract_corpus_hex_masks_and_solve_across_16x9_and_21x9() {
        // Complex 4-way center hub + outer ring chord, scrambled with arbitrary rotations!
        let mut solved = [0u8; 7];
        // Center `0` connected to `1` (d=0), `2` (d=1), `4` (d=3), `6` (d=5), plus ring `1-2` and `6-1`.
        solved[0] = (1 << 0) | (1 << 1) | (1 << 3) | (1 << 5);
        solved[1] = (1 << 3) | (1 << 2) | (1 << 4);
        solved[2] = (1 << 4) | (1 << 5);
        solved[4] = 1 << 0;
        solved[6] = (1 << 2) | (1 << 1);
        assert!(is_corpus_solved(&solved));

        let rots = [2u8, 5, 4, 0, 5, 0, 3];
        let mut scrambled = [0u8; 7];
        for i in 0..7 {
            scrambled[i] = rotate_hex_mask_cw(solved[i], rots[i]);
        }

        for &(w, h) in &[(1920u32, 1080u32), (2560, 1440), (3440, 1440), (2560, 1080)] {
            let full = render_synthetic_corpus_frame(w, h, &scrambled);
            let roi = modal_roi(UiModalState::ConsoleHack {
                faction: HackFaction::Corpus,
                ciphers_blocked: false,
            })
            .unwrap();
            let cropped = full.crop_norm_roi(roi).expect("crop Corpus ROI");

            let ext = extract_corpus_hex_masks(&cropped)
                .unwrap_or_else(|| panic!("Corpus extraction failed at {w}x{h}"));
            assert_eq!(ext.masks, scrambled, "{w}x{h}: extracted hex masks mismatch");

            let sol = solve_corpus_board(&ext.masks, &ext.centers)
                .unwrap_or_else(|| panic!("Corpus solver failed on extracted masks at {w}x{h}"));
            assert!(is_corpus_solved(&sol.solved_masks));
        }
    }

    #[test]
    fn detect_endless_vote_buttons_across_16x9_and_21x9_and_reject_uniform_frames() {
        for &(w, h) in &[(1920u32, 1080u32), (2560, 1440), (3440, 1440)] {
            let full = render_synthetic_endless_vote_frame(w, h);
            let roi = modal_roi(UiModalState::EndlessVote {
                completed_rotations: 1,
            })
            .unwrap();
            let cropped = full.crop_norm_roi(roi).expect("crop vote ROI");

            let btns = detect_endless_vote_buttons(&cropped)
                .unwrap_or_else(|| panic!("EndlessVote detection failed at {w}x{h}"));

            let want_left = full.centered_vh_to_client_norm(-0.33, 0.02);
            let want_right = full.centered_vh_to_client_norm(0.33, 0.02);
            assert!(
                (btns.extract_norm[0] - want_left[0]).abs() < 0.02
                    && (btns.extract_norm[1] - want_left[1]).abs() < 0.02,
                "{w}x{h}: extract button norm mismatch: got {:?}, want {:?}",
                btns.extract_norm,
                want_left
            );
            assert!(
                (btns.continue_norm[0] - want_right[0]).abs() < 0.02
                    && (btns.continue_norm[1] - want_right[1]).abs() < 0.02,
                "{w}x{h}: continue button norm mismatch: got {:?}, want {:?}",
                btns.continue_norm,
                want_right
            );
        }

        // Uniform dark and uniform bright screens must both return `None` (zero false positives).
        let dark = RgbaFrame::new_full(1920, 1080, [10, 10, 12, 255]);
        let bright = RgbaFrame::new_full(1920, 1080, [245, 245, 245, 255]);
        assert_eq!(detect_endless_vote_buttons(&dark), None);
        assert_eq!(detect_endless_vote_buttons(&bright), None);
        assert_eq!(extract_corpus_hex_masks(&dark), None);
        assert_eq!(extract_corpus_hex_masks(&bright), None);
        assert_eq!(extract_grineer_observation(&dark, None, 0.02), None);
        assert_eq!(extract_grineer_observation(&bright, None, 0.02), None);
    }

    #[test]
    fn ui_vision_find_label_and_resolve_planet_work_for_any_mission() {
        let mk = |text: &str, cx: f32, cy: f32| OcrTextBox {
            text: text.to_owned(),
            min_x: cx - 0.03,
            min_y: cy - 0.015,
            max_x: cx + 0.03,
            max_y: cy + 0.015,
            center: [cx, cy],
        };
        let boxes = vec![
            mk("ЗВЁЗДНАЯ КАРТА", 0.21, 0.32),
            mk("• HEPIT", 0.499, 0.376),
            mk("UKKO", 0.384, 0.711),
            mk("УМЕНЬШИТЬ МАСШТАБ", 0.872, 0.933),
            mk("ОБЕЗДН", 0.292, 0.181),
        ];

        assert_eq!(find_ui_label(&boxes, &["ukko"]).unwrap().center, [0.384, 0.711]);
        assert_eq!(find_ui_label(&boxes, &["HEPIT"]).unwrap().center, [0.499, 0.376]);
        assert_eq!(
            find_ui_label(&boxes, &["звездная карта", "navigation"]).unwrap().center,
            [0.21, 0.32]
        );
        assert_eq!(
            find_ui_label(&boxes, &["уменьшить масштаб", "zoom out"]).unwrap().center,
            [0.872, 0.933]
        );
        assert_eq!(find_ui_label(&boxes, &["hydron"]), None);

        let (void_aliases, node) = resolve_mission_planet("ukko");
        assert_eq!(node, "ukko");
        assert!(void_aliases.unwrap().iter().any(|s| s == "БЕЗДНА"));

        let (sedna_aliases, node2) = resolve_mission_planet("sedna/hydron");
        assert_eq!(node2, "hydron");
        assert!(sedna_aliases.unwrap().iter().any(|s| s == "СЕДНА"));

        let (custom_aliases, node3) = resolve_mission_planet("земля/mantle");
        assert_eq!(node3, "mantle");
        assert!(custom_aliases.unwrap().iter().any(|s| s == "ЗЕМЛЯ"));
    }
}

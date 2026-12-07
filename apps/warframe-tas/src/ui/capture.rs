//! Unified RAII Win32 GDI capture (`capture_client_roi` + `capture_screen_region`).
//!
//! Strict RAII guards ensure `SelectObject`, `DeleteObject`, `DeleteDC`, and `ReleaseDC`
//! always execute in reverse order with zero GDI handle leaks on any error path.

#![allow(dead_code)]

use std::sync::atomic::{AtomicU64, Ordering};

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

    /// Converts this RGBA8 buffer into an `image::RgbImage` (dropping alpha).
    pub fn to_rgb_image(&self) -> Result<image::RgbImage, String> {
        let expected = (self.width as usize) * (self.height as usize) * 4;
        if self.pixels.len() != expected {
            return Err("RgbaFrame pixel buffer length mismatch".into());
        }
        let mut rgb = Vec::with_capacity((self.width as usize) * (self.height as usize) * 3);
        for px in self.pixels.chunks_exact(4) {
            rgb.push(px[0]);
            rgb.push(px[1]);
            rgb.push(px[2]);
        }
        image::RgbImage::from_raw(self.width, self.height, rgb)
            .ok_or_else(|| "RgbImage::from_raw failed".into())
    }
}

// ── Win32 GDI RAII Primitives ───────────────────────────────────────────────────────────────────

#[cfg(windows)]
#[repr(C)]
struct WinRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[cfg(windows)]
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

#[cfg(windows)]
const _: () = assert!(std::mem::size_of::<BitmapInfoHeader>() == 40);

#[cfg(windows)]
const SRCCOPY: u32 = 0x00CC_0020;
#[cfg(windows)]
const BI_RGB: u32 = 0;
#[cfg(windows)]
const DIB_RGB_COLORS: u32 = 0;

#[cfg(windows)]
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

#[cfg(windows)]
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

#[cfg(windows)]
struct WindowDcGuard {
    hwnd: isize,
    hdc: isize,
}

#[cfg(windows)]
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

#[cfg(windows)]
impl Drop for WindowDcGuard {
    fn drop(&mut self) {
        if self.hdc != 0 {
            unsafe {
                ReleaseDC(self.hwnd, self.hdc);
            }
        }
    }
}

#[cfg(windows)]
struct MemDcGuard(isize);

#[cfg(windows)]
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

#[cfg(windows)]
impl Drop for MemDcGuard {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                DeleteDC(self.0);
            }
        }
    }
}

#[cfg(windows)]
struct BitmapGuard(isize);

#[cfg(windows)]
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

#[cfg(windows)]
impl Drop for BitmapGuard {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                DeleteObject(self.0);
            }
        }
    }
}

#[cfg(windows)]
struct SelectedObjGuard {
    mem_dc: isize,
    old_obj: isize,
}

#[cfg(windows)]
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

#[cfg(windows)]
impl Drop for SelectedObjGuard {
    fn drop(&mut self) {
        if self.old_obj != 0 {
            unsafe {
                SelectObject(self.mem_dc, self.old_obj);
            }
        }
    }
}

#[cfg(windows)]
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
#[cfg(windows)]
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

// stub: no Linux window enumeration yet (Linux backend lands in phase 4)
#[cfg(not(windows))]
pub fn find_warframe_window(pid: Option<u32>) -> Option<isize> {
    let _ = pid;
    None
}

/// Shared RAII GDI `BitBlt` + `GetDIBits` core returning top-down RGBA8 bytes.
#[cfg(windows)]
fn bitblt_rgba(
    hwnd: isize,
    src_x: i32,
    src_y: i32,
    w: i32,
    h: i32,
) -> Result<Vec<u8>, &'static str> {
    GDI_CAPTURE_CALLS.fetch_add(1, Ordering::Relaxed);

    let wnd_dc = WindowDcGuard::acquire(hwnd)?;
    let mem_dc = MemDcGuard::create(wnd_dc.hdc)?;
    let bmp = BitmapGuard::create(wnd_dc.hdc, w, h)?;
    let sel = SelectedObjGuard::select(mem_dc.0, bmp.0)?;

    let blt_ok = unsafe { BitBlt(mem_dc.0, 0, 0, w, h, wnd_dc.hdc, src_x, src_y, SRCCOPY) };
    // Deselect `bmp` from `mem_dc` before calling `GetDIBits` per MSDN contract.
    drop(sel);
    if blt_ok == 0 {
        return Err("BitBlt failed");
    }

    let mut bmi = BitmapInfoHeader {
        bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
        bi_width: w,
        bi_height: -h, // top-down scanlines
        bi_planes: 1,
        bi_bit_count: 32,
        bi_compression: BI_RGB,
        bi_size_image: (w as u32) * (h as u32) * 4,
        bi_x_pels_per_meter: 0,
        bi_y_pels_per_meter: 0,
        bi_clr_used: 0,
        bi_clr_important: 0,
    };

    let mut pixels = vec![0u8; (w as usize) * (h as usize) * 4];
    let lines = unsafe {
        GetDIBits(
            mem_dc.0,
            bmp.0,
            0,
            h as u32,
            pixels.as_mut_ptr(),
            &mut bmi,
            DIB_RGB_COLORS,
        )
    };
    if lines == 0 {
        return Err("GetDIBits failed");
    }

    // Convert BGRA -> RGBA in-place.
    bgra_to_rgba(&mut pixels);

    Ok(pixels)
}

// stub: no Linux screen grab yet (Linux backend lands in phase 4)
#[cfg(not(windows))]
fn bitblt_rgba(
    hwnd: isize,
    src_x: i32,
    src_y: i32,
    w: i32,
    h: i32,
) -> Result<Vec<u8>, &'static str> {
    let _ = (hwnd, src_x, src_y, w, h);
    Err("bitblt_rgba: not implemented on this platform yet (Linux backend lands in phase 4)")
}

/// Converts a captured BGRA byte buffer to opaque RGBA in-place.
fn bgra_to_rgba(pixels: &mut [u8]) {
    for px in pixels.chunks_exact_mut(4) {
        px.swap(0, 2);
        px[3] = 255;
    }
}

/// `Err` unless `hwnd` is a valid, non-minimized window.
#[cfg(windows)]
fn check_window(hwnd: isize) -> Result<(), &'static str> {
    if hwnd == 0 || unsafe { IsWindow(hwnd) == 0 || IsIconic(hwnd) != 0 } {
        return Err("invalid or minimized window");
    }
    Ok(())
}

// stub: no Linux window-system binding yet (Linux backend lands in phase 4)
#[cfg(not(windows))]
fn check_window(hwnd: isize) -> Result<(), &'static str> {
    let _ = hwnd;
    Err("capture_client_roi: not implemented on this platform yet (Linux backend lands in phase 4)")
}

/// Client-area `(width, height)` in pixels.
#[cfg(windows)]
fn client_size(hwnd: isize) -> Result<(i32, i32), &'static str> {
    let mut rc = WinRect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if unsafe { GetClientRect(hwnd, &mut rc) } == 0 {
        return Err("GetClientRect failed");
    }
    Ok((rc.right - rc.left, rc.bottom - rc.top))
}

// stub: no Linux window-system binding yet (Linux backend lands in phase 4)
#[cfg(not(windows))]
fn client_size(hwnd: isize) -> Result<(i32, i32), &'static str> {
    let _ = hwnd;
    Err("client_size: not implemented on this platform yet (Linux backend lands in phase 4)")
}

/// Captures a normalized `[0.0..1.0]^2` client-area sub-rectangle of `hwnd` into a top-down `RgbaFrame`.
/// Uses strict RAII guards so `SelectObject`, `DeleteObject`, `DeleteDC`, and `ReleaseDC` always run
/// in reverse order with zero GDI handle leaks on any error path.
pub fn capture_client_roi(hwnd: isize, roi: NormRect) -> Result<RgbaFrame, &'static str> {
    check_window(hwnd)?;
    let clamped = roi.clamped().ok_or("empty or invalid NormRect")?;

    let (client_w, client_h) = client_size(hwnd)?;
    if client_w < 64 || client_h < 64 {
        return Err("client rect too small");
    }

    let x0 = ((clamped.min_x * client_w as f32).floor() as i32).clamp(0, client_w - 1);
    let y0 = ((clamped.min_y * client_h as f32).floor() as i32).clamp(0, client_h - 1);
    let x1 = ((clamped.max_x * client_w as f32).ceil() as i32).clamp(x0 + 1, client_w);
    let y1 = ((clamped.max_y * client_h as f32).ceil() as i32).clamp(y0 + 1, client_h);
    let crop_w = x1 - x0;
    let crop_h = y1 - y0;

    let pixels = bitblt_rgba(hwnd, x0, y0, crop_w, crop_h)?;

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

/// Captures an arbitrary screen-space rectangle `(x, y, w, h)` using the unified RAII GDI pipeline
/// into an `image::RgbImage` (used by `/screenshot` and OCR).
pub fn capture_screen_region(x: i32, y: i32, w: u32, h: u32) -> Result<image::RgbImage, String> {
    if w == 0 || h == 0 || w > 16_384 || h > 16_384 {
        return Err("invalid capture dimensions".into());
    }
    let pixels = bitblt_rgba(0, x, y, w as i32, h as i32).map_err(|e| e.to_owned())?;
    let frame = RgbaFrame {
        width: w,
        height: h,
        client_width: w,
        client_height: h,
        roi: NormRect::FULL,
        pixels,
    };
    frame.to_rgb_image()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_guards_reject_invalid_inputs_without_gdi_calls() {
        let before = gdi_capture_count();
        assert!(capture_client_roi(0, NormRect::FULL).is_err());
        assert!(capture_screen_region(0, 0, 0, 100).is_err());
        assert!(capture_screen_region(0, 0, 100, 0).is_err());
        assert_eq!(gdi_capture_count(), before);
    }

    #[test]
    fn norm_rect_clamped_rejects_degenerate_and_nan() {
        assert_eq!(
            NormRect { min_x: f32::NAN, min_y: 0.0, max_x: 1.0, max_y: 1.0 }.clamped(),
            None
        );
        assert_eq!(
            NormRect { min_x: 0.5, min_y: 0.0, max_x: 0.5, max_y: 1.0 }.clamped(),
            None
        );
        assert_eq!(
            NormRect { min_x: -0.2, min_y: 0.1, max_x: 1.4, max_y: 0.9 }.clamped(),
            Some(NormRect { min_x: 0.0, min_y: 0.1, max_x: 1.0, max_y: 0.9 })
        );
    }

    #[test]
    fn rgba_frame_to_rgb_image_preserves_channels() {
        let mut frame = RgbaFrame::new_full(2, 2, [10, 20, 30, 255]);
        frame.set_px(1, 0, [200, 100, 50, 128]);
        let rgb = frame.to_rgb_image().expect("to_rgb_image");
        assert_eq!(rgb.dimensions(), (2, 2));
        assert_eq!(rgb.get_pixel(0, 0).0, [10, 20, 30]);
        assert_eq!(rgb.get_pixel(1, 0).0, [200, 100, 50]);
    }
}

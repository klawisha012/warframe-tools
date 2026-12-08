//! Unified RAII Win32 GDI capture (`capture_client_roi` + `capture_screen_region`).
//!
//! Strict RAII guards ensure `SelectObject`, `DeleteObject`, `DeleteDC`, and `ReleaseDC`
//! always execute in reverse order with zero GDI handle leaks on any error path.
//!
//! Linux twin: pixels come only from KWin `org.kde.KWin.ScreenShot2.CaptureArea` (ADR 0029) —
//! the compositor hands out the already displayed buffer, nothing is sent to the game.

#![allow(dead_code)]

use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(not(any(windows, target_os = "linux")))]
compile_error!("capture.rs supports Windows (Win32 GDI) and Linux (KWin ScreenShot2) only");

#[cfg(target_os = "linux")]
use std::cell::RefCell;
#[cfg(target_os = "linux")]
use std::collections::HashMap;
#[cfg(target_os = "linux")]
use std::io::{ErrorKind, Read};
#[cfg(target_os = "linux")]
use std::os::fd::AsRawFd;
#[cfg(target_os = "linux")]
use std::sync::{Arc, Mutex};
#[cfg(target_os = "linux")]
use std::time::{Duration, Instant};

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
struct WinPoint {
    x: i32,
    y: i32,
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
    fn ClientToScreen(hwnd: isize, pt: *mut WinPoint) -> i32;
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

/// Linux: единственное окно игры (заголовок `Warframe` + `_NET_WM_PID`), X11 id как `isize`.
#[cfg(target_os = "linux")]
pub fn find_warframe_window(pid: Option<u32>) -> Option<isize> {
    wf_mem::find_game_window(pid).map(|window| window as isize)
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

// ── Linux: KWin ScreenShot2 (ADR 0029) ────────────────────────────────────────────────────────

/// `(шина, объект, интерфейс)` KWin `ScreenShot2`.
#[cfg(target_os = "linux")]
const KWIN: (&str, &str, &str) = ("org.kde.KWin", "/org/kde/KWin/ScreenShot2", "org.kde.KWin.ScreenShot2");
/// Лимит ожидания ответа KWin и записи кадра в канал.
#[cfg(target_os = "linux")]
const KWIN_TIMEOUT: Duration = Duration::from_secs(2);

// Сессионная шина — одно соединение на поток; закрытое (шина упала) пересоздаётся.
#[cfg(target_os = "linux")]
thread_local! {
    static KWIN_BUS: RefCell<Option<zbus::Connection>> = const { RefCell::new(None) };
}

/// Тело вызова `CaptureArea(i x, i y, u width, u height, a{sv} options, h pipe_fd)`;
/// `nativeResolution` удерживает запрошенный размер при дробном масштабировании.
#[cfg(target_os = "linux")]
type CaptureBody = (i32, i32, u32, u32, HashMap<&'static str, zbus::Variant<'static>>, zbus::OwnedFd);

#[cfg(target_os = "linux")]
fn capture_body(x: i32, y: i32, w: u32, h: u32, pipe: zbus::OwnedFd) -> CaptureBody {
    (x, y, w, h, HashMap::from([("nativeResolution", zbus::Variant::Bool(true))]), pipe)
}

/// Метаданные кадра из ответа KWin; `format == 16` — `QImage::Format_RGBX8888`: байты `R, G, B, паддинг`.
#[cfg(target_os = "linux")]
#[derive(Debug, PartialEq)]
struct CaptureReply {
    kind: String,
    format: u32,
    width: u32,
    height: u32,
    stride: u32,
}

/// Ответ KWin — словарь `a{sv}`, а не структура: берутся только `type`, `format`, `width`, `height`,
/// `stride` (`scale` и неизвестные ключи игнорируются); отсутствующее или не того типа поле — ошибка.
#[cfg(target_os = "linux")]
fn capture_reply(reply: &zbus::Message) -> zbus::Result<CaptureReply> {
    let body = reply.body();
    let meta: HashMap<&str, zbus::Variant> = body.deserialize()?;
    let bad = |key: &str| {
        zbus::Error::Failure(format!("KWin ScreenShot2: reply field `{key}` is missing or mistyped"))
    };
    let text = |key: &str| match meta.get(key) {
        Some(zbus::Variant::Str(s)) => Ok(s.as_str().to_owned()),
        _ => Err(bad(key)),
    };
    let number = |key: &str| match meta.get(key) {
        Some(zbus::Variant::U32(v)) => Ok(*v),
        _ => Err(bad(key)),
    };
    Ok(CaptureReply {
        kind: text("type")?,
        format: number("format")?,
        width: number("width")?,
        height: number("height")?,
        stride: number("stride")?,
    })
}

#[cfg(target_os = "linux")]
impl CaptureReply {
    /// Байт на строку; `Err`, если KWin вернул не сырые пиксели запрошенного размера.
    fn checked_stride(&self, w: u32, h: u32) -> Result<usize, &'static str> {
        if self.kind != "raw" || self.format != 16 {
            return Err("KWin ScreenShot2: unexpected type or pixel format");
        }
        if (self.width, self.height) != (w, h) {
            return Err("KWin ScreenShot2: size mismatch");
        }
        let stride = self.stride as usize;
        if stride < w as usize * 4 {
            return Err("KWin ScreenShot2: bad stride");
        }
        stride.checked_mul(h as usize).ok_or("KWin ScreenShot2: frame too large")?;
        Ok(stride)
    }
}

/// Один вызов `CaptureArea`: пиксели KWin пишет в `pipe`, метаданные возвращает ответом.
#[cfg(target_os = "linux")]
async fn capture_area(x: i32, y: i32, w: u32, h: u32, pipe: zbus::OwnedFd) -> zbus::Result<CaptureReply> {
    let bus = match KWIN_BUS.with(|slot| slot.borrow().clone()) {
        Some(bus) => bus,
        None => {
            let bus = zbus::connection::Builder::session().method_timeout(KWIN_TIMEOUT).build().await?;
            KWIN_BUS.with(|slot| *slot.borrow_mut() = Some(bus.clone()));
            bus
        }
    };
    let reply = bus
        .call_method(Some(KWIN.0), KWIN.1, Some(KWIN.2), "CaptureArea", &capture_body(x, y, w, h, pipe))
        .await;
    if reply.as_ref().is_err_and(|_| bus.is_closed()) {
        KWIN_BUS.with(|slot| *slot.borrow_mut() = None);
    }
    capture_reply(&reply?)
}

/// Печатает деталь ошибки в stderr один раз за тему и возвращает тему как статичную строку ошибки.
#[cfg(target_os = "linux")]
fn report(topic: &'static str, err: impl std::fmt::Display) -> &'static str {
    static SEEN: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap();
    if !seen.contains(&topic) {
        seen.push(topic);
        eprintln!("capture: {topic}: {err}");
    }
    topic
}

/// Канал для пикселей: чтение остаётся здесь, запись уходит KWin дескриптором вызова.
#[cfg(target_os = "linux")]
fn capture_pipe() -> std::io::Result<(std::io::PipeReader, zbus::OwnedFd)> {
    let (rd, wr) = std::io::pipe()?;
    Ok((rd, zbus::OwnedFd::from(std::os::fd::OwnedFd::from(wr))))
}

/// Сливает канал KWin в буфер, пока цель (`goal`) не назовёт нужное число байт (`Some(n)`) или не
/// отменит чтение (`Some(0)`); цель известна только из ответа KWin. Чтение идёт параллельно ожиданию
/// ответа: кадр больше буфера канала, а порядок «запись / ответ» KWin ничем не оговорён.
#[cfg(target_os = "linux")]
fn drain_pipe(mut rd: std::io::PipeReader, goal: Arc<Mutex<Option<usize>>>) -> Result<Vec<u8>, &'static str> {
    let deadline = Instant::now() + KWIN_TIMEOUT;
    let (mut data, mut chunk) = (Vec::new(), [0u8; 64 << 10]);
    let mut pfd = libc::pollfd { fd: rd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    loop {
        // unsafe: `pfd` жив на время вызова, `rd` держит дескриптор открытым.
        let ready = unsafe { libc::poll(&mut pfd, 1, 5) };
        if ready < 0 && std::io::Error::last_os_error().kind() != ErrorKind::Interrupted {
            return Err("KWin ScreenShot2: pipe poll failed");
        }
        if goal.lock().unwrap().is_some_and(|n| n == 0 || data.len() >= n) {
            return Ok(data);
        }
        if Instant::now() >= deadline {
            return Err("KWin ScreenShot2: pipe read timed out");
        }
        // После `POLLIN` блокирующее чтение отдаёт данные, не дожидаясь заполнения буфера.
        if ready > 0 {
            match rd.read(&mut chunk) {
                Ok(0) => return Ok(data), // все писатели закрыли канал
                Ok(n) => data.extend_from_slice(&chunk[..n]),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => return Err("KWin ScreenShot2: pipe read failed"),
            }
        }
    }
}

/// Экранные координаты захвата: `window` — `[x, y, ..]` окна (клиентские `src_x`, `src_y` считаются
/// от его начала), `None` — весь экран (координаты уже экранные).
#[cfg(target_os = "linux")]
fn screen_rect(window: Option<[i32; 4]>, src_x: i32, src_y: i32) -> (i32, i32) {
    let [x, y, ..] = window.unwrap_or([0; 4]);
    (x + src_x, y + src_y)
}

/// Строки KWin (`stride` байт, пиксель `R, G, B, x`) → плотный RGBA с альфой 255.
#[cfg(target_os = "linux")]
fn repack_rgbx(src: &[u8], w: usize, stride: usize) -> Vec<u8> {
    src.chunks_exact(stride)
        .flat_map(|row| row[..w * 4].chunks_exact(4).flat_map(|px| [px[0], px[1], px[2], 255]))
        .collect()
}

/// KWin `ScreenShot2.CaptureArea` (ADR 0029): результат тот же, что у Win32 `BitBlt` + `GetDIBits`.
#[cfg(target_os = "linux")]
fn bitblt_rgba(
    hwnd: isize,
    src_x: i32,
    src_y: i32,
    w: i32,
    h: i32,
) -> Result<Vec<u8>, &'static str> {
    GDI_CAPTURE_CALLS.fetch_add(1, Ordering::Relaxed);
    if w <= 0 || h <= 0 {
        return Err("invalid capture dimensions");
    }
    let window = match hwnd {
        0 => None,
        _ => Some(wf_mem::window_rect(hwnd as u64).ok_or("invalid or minimized window")?),
    };
    let (x, y) = screen_rect(window, src_x, src_y);
    let (rd, pipe) = capture_pipe().map_err(|e| report("KWin ScreenShot2: pipe failed", e))?;
    let goal = Arc::new(Mutex::new(None));
    let reader = {
        let goal = goal.clone();
        std::thread::Builder::new()
            .spawn(move || drain_pipe(rd, goal))
            .map_err(|e| report("KWin ScreenShot2: pipe reader spawn failed", e))?
    };
    let (stride, reply_dbg) = match zbus::block_on(capture_area(x, y, w as u32, h as u32, pipe)) {
        Ok(reply) => {
            let dbg = format!("{reply:?}");
            (reply.checked_stride(w as u32, h as u32).map_err(|e| report(e, format_args!("{dbg}"))), dbg)
        }
        Err(e) => (Err(report("KWin ScreenShot2: CaptureArea failed", &e)), String::new()),
    };
    // Ошибка вызова отменяет чтение (`Some(0)`), иначе цель — ровно `stride × h` байт кадра.
    *goal.lock().unwrap() = Some(stride.unwrap_or(0) * h as usize);
    let total = stride? * h as usize;
    let data = reader.join().map_err(|_| "KWin ScreenShot2: pipe reader panicked")??;
    let data = data.get(..total).ok_or_else(|| {
        report("KWin ScreenShot2: incomplete frame on pipe", format_args!("{} of {total} bytes; reply {reply_dbg}", data.len()))
    })?;
    Ok(repack_rgbx(data, w as usize, total / h as usize))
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

/// Linux: окно существует и отображается (свёрнутое — как `IsIconic`).
#[cfg(target_os = "linux")]
fn check_window(hwnd: isize) -> Result<(), &'static str> {
    if hwnd == 0 || !wf_mem::window_usable(hwnd as u64) {
        return Err("invalid or minimized window");
    }
    Ok(())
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

/// Linux: `(ширина, высота)` прямоугольника окна в экранных координатах.
#[cfg(target_os = "linux")]
fn client_size(hwnd: isize) -> Result<(i32, i32), &'static str> {
    let [_, _, w, h] = wf_mem::window_rect(hwnd as u64).ok_or("client rect unavailable")?;
    Ok((w, h))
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

    #[cfg(windows)]
    let pixels = {
        let mut origin = WinPoint { x: x0, y: y0 };
        // Capture via composited desktop DC (`0`) + `ClientToScreen` so DX11/DX12 flip-model windows
        // (Warframe) return live pixels instead of an all-black `GetDC(hwnd)` surface.
        if unsafe { ClientToScreen(hwnd, &mut origin) } != 0 {
            bitblt_rgba(0, origin.x, origin.y, crop_w, crop_h)?
        } else {
            bitblt_rgba(hwnd, x0, y0, crop_w, crop_h)?
        }
    };
    #[cfg(not(windows))]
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

/// Captures a normalized `[0.0..1.0]^2` sub-rectangle of an explicit screen-space client rect
/// `[left, top, right, bottom]` via the composited desktop DC (`0`), avoiding `EnumWindows` title checks.
pub fn capture_rect_roi(rect: [i32; 4], roi: NormRect) -> Result<RgbaFrame, &'static str> {
    let client_w = rect[2] - rect[0];
    let client_h = rect[3] - rect[1];
    if client_w < 64 || client_h < 64 {
        return Err("client rect too small");
    }
    let clamped = roi.clamped().ok_or("empty or invalid NormRect")?;
    let x0 = ((clamped.min_x * client_w as f32).floor() as i32).clamp(0, client_w - 1);
    let y0 = ((clamped.min_y * client_h as f32).floor() as i32).clamp(0, client_h - 1);
    let x1 = ((clamped.max_x * client_w as f32).ceil() as i32).clamp(x0 + 1, client_w);
    let y1 = ((clamped.max_y * client_h as f32).ceil() as i32).clamp(y0 + 1, client_h);
    let crop_w = x1 - x0;
    let crop_h = y1 - y0;

    let pixels = bitblt_rgba(0, rect[0] + x0, rect[1] + y0, crop_w, crop_h)?;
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

/// KWin `ScreenShot2`: чистая логика и канал; без D-Bus.
#[cfg(all(test, target_os = "linux"))]
mod kwin_tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn screen_rect_adds_window_origin_or_passes_screen_coordinates_through() {
        assert_eq!(screen_rect(Some([1920, 52, 3440, 1388]), 100, 200), (2020, 252));
        assert_eq!(screen_rect(None, 100, 200), (100, 200));
    }

    #[test]
    fn repack_rgbx_respects_stride_and_forces_opaque_alpha() {
        // 2×3, stride 12 > 2×4: хвост строки — паддинг, четвёртый байт пикселя (`x`) не фиксируется.
        let frame: Vec<u8> = [10, 20, 30, 7, 40, 50, 60, 0, 99, 99, 99, 99].iter().cycle().take(12 * 3).copied().collect();
        let rgba: Vec<u8> = [10, 20, 30, 255, 40, 50, 60, 255].into_iter().cycle().take(2 * 3 * 4).collect();
        assert_eq!(repack_rgbx(&frame, 2, 12), rgba);
        // Без паддинга (stride == width × 4) — тот же результат.
        let tight: Vec<u8> = [10, 20, 30, 7, 40, 50, 60, 0].iter().cycle().take(8 * 3).copied().collect();
        assert_eq!(repack_rgbx(&tight, 2, 8), rgba);
    }

    #[test]
    fn capture_reply_rejects_wrong_type_format_and_size() {
        let reply = |kind: &str, format: u32, width: u32, height: u32, stride: u32| {
            CaptureReply { kind: kind.into(), format, width, height, stride }
        };
        assert_eq!(reply("raw", 16, 4, 2, 16).checked_stride(4, 2), Ok(16));
        assert_eq!(reply("raw", 16, 4, 2, 20).checked_stride(4, 2), Ok(20));
        assert_eq!(reply("png", 16, 4, 2, 16).checked_stride(4, 2), Err("KWin ScreenShot2: unexpected type or pixel format"));
        assert_eq!(reply("raw", 17, 4, 2, 16).checked_stride(4, 2), Err("KWin ScreenShot2: unexpected type or pixel format"));
        assert_eq!(reply("raw", 16, 5, 2, 20).checked_stride(4, 2), Err("KWin ScreenShot2: size mismatch"));
        assert_eq!(reply("raw", 16, 4, 3, 16).checked_stride(4, 2), Err("KWin ScreenShot2: size mismatch"));
        assert_eq!(reply("raw", 16, 4, 2, 12).checked_stride(4, 2), Err("KWin ScreenShot2: bad stride"));
    }

    /// Тело вызова — ровно `CaptureArea(i x, i y, u width, u height, a{sv} options, h pipe_fd)`.
    #[test]
    fn capture_area_wire_format_matches_kwin_signature() {
        let (_rd, pipe) = capture_pipe().unwrap();
        let msg = zbus::Message::method_call(KWIN.1, "CaptureArea")
            .interface(KWIN.2)
            .destination(KWIN.0)
            .build(&capture_body(1920, 52, 16, 16, pipe))
            .unwrap();
        assert_eq!(msg.body().signature().to_string(), "(iiuua{sv}h)");
        // Дескриптор канала уходит вместе с телом вызова (передача дескриптора), а не числом.
        assert_eq!(msg.data().fds().len(), 1);
    }

    /// Живой KWin отвечает словарём `a{sv}`: лишний `scale` игнорируется, неверный `type` и
    /// отсутствующий `stride` отбрасываются тем же путём, что и захват.
    #[test]
    fn capture_reply_parses_kwin_dictionary_and_rejects_bad_fields() {
        let call = zbus::Message::method_call(KWIN.1, "CaptureArea")
            .interface(KWIN.2)
            .destination(KWIN.0)
            .build(&())
            .unwrap();
        let reply = |kind: &'static str, stride: Option<zbus::Variant<'static>>| {
            let mut pairs: Vec<(&str, zbus::Variant<'static>)> = vec![
                ("type", zbus::Variant::Str(kind.into())),
                ("format", zbus::Variant::U32(16)),
                ("width", zbus::Variant::U32(400)),
                ("height", zbus::Variant::U32(300)),
                ("scale", zbus::Variant::F64(1.0)),
            ];
            pairs.extend(stride.map(|v| ("stride", v)));
            zbus::Message::method_return(&call.header())
                .build(&pairs.into_iter().collect::<HashMap<_, _>>())
                .unwrap()
        };
        let msg = reply("raw", Some(zbus::Variant::U32(1600)));
        assert_eq!(msg.body().signature().to_string(), "a{sv}");
        let parsed = capture_reply(&msg).unwrap();
        assert_eq!(parsed, CaptureReply { kind: "raw".into(), format: 16, width: 400, height: 300, stride: 1600 });
        // `checked_stride` возвращает байт на строку; полный размер кадра считает вызывающий (`× height`).
        assert_eq!(parsed.checked_stride(400, 300), Ok(1600));
        let not_raw = capture_reply(&reply("png", Some(zbus::Variant::U32(1600)))).unwrap();
        assert_eq!(not_raw.checked_stride(400, 300), Err("KWin ScreenShot2: unexpected type or pixel format"));
        let no_stride = capture_reply(&reply("raw", None)).unwrap_err().to_string();
        assert!(no_stride.contains("`stride`"), "{no_stride}");
        assert!(capture_reply(&reply("raw", Some(zbus::Variant::I32(1600)))).is_err());
    }

    #[test]
    fn drain_pipe_reads_a_frame_larger_than_the_pipe_buffer_before_its_size_is_known() {
        let frame: Vec<u8> = (0..300_000u32).map(|i| i as u8).collect();
        let (rd, pipe) = capture_pipe().unwrap();
        let mut wr = std::fs::File::from(std::os::fd::OwnedFd::from(pipe));
        let goal = Arc::new(Mutex::new(None));
        let reader = {
            let goal = goal.clone();
            std::thread::spawn(move || drain_pipe(rd, goal))
        };
        // Писатель блокируется на полном канале (64 КиБ) и канал не закрывает — как KWin, пишущий до ответа.
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            wr.write_all(&frame).unwrap();
            done_tx.send(frame).unwrap();
        });
        let frame = done_rx.recv_timeout(KWIN_TIMEOUT).expect("drain_pipe must drain while the goal is unknown");
        *goal.lock().unwrap() = Some(frame.len());
        assert_eq!(reader.join().unwrap().unwrap(), frame);
    }

    #[test]
    fn drain_pipe_cancel_and_closed_pipe_return_without_waiting_for_a_timeout() {
        let (rd, _pipe) = capture_pipe().unwrap();
        let goal = Arc::new(Mutex::new(None));
        let reader = {
            let goal = goal.clone();
            std::thread::spawn(move || drain_pipe(rd, goal))
        };
        *goal.lock().unwrap() = Some(0); // вызов D-Bus не удался: KWin ничего не напишет
        assert!(reader.join().unwrap().unwrap().is_empty());
        let (rd, pipe) = capture_pipe().unwrap();
        drop(pipe); // все писатели закрыли канал
        assert_eq!(drain_pipe(rd, Arc::new(Mutex::new(None))), Ok(Vec::new()));
    }

    /// Нужны работающий KWin и окно игры: `cargo test -p warframe-tas live_kwin_capture_area -- --ignored`.
    #[test]
    #[ignore]
    fn live_kwin_capture_area() {
        let hwnd = wf_mem::find_game_window(None).expect("окно Warframe не найдено") as isize;
        let pixels = bitblt_rgba(hwnd, 0, 0, 16, 16).expect("KWin ScreenShot2 CaptureArea");
        assert_eq!(pixels.len(), 16 * 16 * 4);
    }

    /// Нужен только работающий KWin (игра не нужна): экранная область без окна.
    /// `cargo test -p warframe-tas live_kwin_capture_screen_corner -- --ignored`.
    #[test]
    #[ignore]
    fn live_kwin_capture_screen_corner() {
        let img = capture_screen_region(0, 0, 16, 16).expect("KWin ScreenShot2 CaptureArea");
        assert_eq!((img.width(), img.height()), (16, 16));
    }
}

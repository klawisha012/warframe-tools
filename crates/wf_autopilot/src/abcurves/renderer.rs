//! Safe Rust wrapper around the vendored ABCurves C99 no-heap Global H80 Renderer.

use std::ffi::{c_int, c_void};
use std::sync::OnceLock;

const RENDERER_BLOB: &[u8] = include_bytes!("../../vendor/abcurves/models/renderer_global_h80.bin");
const DEFAULT_PROFILE_BYTES: &[u8] =
    include_bytes!("../../vendor/abcurves/models/default_profile_256.bin");

const ABC_FIXED_OK: c_int = 0;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct AbcFixedReport {
    dx: i16,
    dy: i16,
}

extern "C" {
    fn abc_online_model_size() -> usize;
    fn abc_online_renderer_size() -> usize;
    fn abc_online_report_size() -> usize;
    fn abc_online_model_init(
        model: *mut c_void,
        combined_blob: *const c_void,
        combined_bytes: usize,
    ) -> c_int;
    fn abc_online_reset(renderer: *mut c_void, model: *const c_void) -> c_int;
    fn abc_online_observe_raw(renderer: *mut c_void, dx: i16, dy: i16) -> c_int;
    fn abc_online_begin(renderer: *mut c_void, event_seed: u64) -> c_int;
    fn abc_online_step(
        renderer: *mut c_void,
        smooth_dx_q16: i32,
        smooth_dy_q16: i32,
        report: *mut AbcFixedReport,
    ) -> c_int;
}

/// Immutable initialized C99 model view + 256-report prepared profile template.
///
/// The C99 runtime keeps `abc_online_renderer_t.model` pointing at `_model_buf`,
/// so this struct lives forever inside a `OnceLock` and is never moved.
struct RendererTemplate {
    _model_buf: Box<[u64]>,
    profile_template: Box<[u64]>,
}

// SAFETY: After initialization (`abc_online_model_init` + 256x `abc_online_observe_raw`),
// both buffers are strictly read-only; each `AbcRendererStream` clones `profile_template`
// into its own private buffer before calling `abc_online_begin`/`abc_online_step`.
unsafe impl Send for RendererTemplate {}
unsafe impl Sync for RendererTemplate {}

fn global_template() -> &'static RendererTemplate {
    static TEMPLATE: OnceLock<RendererTemplate> = OnceLock::new();
    TEMPLATE.get_or_init(|| {
        assert_eq!(
            unsafe { abc_online_report_size() },
            std::mem::size_of::<AbcFixedReport>(),
            "ABCurves C99 report ABI mismatch"
        );
        let model_bytes = unsafe { abc_online_model_size() };
        let renderer_bytes = unsafe { abc_online_renderer_size() };
        let mut model_buf = vec![0u64; model_bytes.div_ceil(8)].into_boxed_slice();
        let rc = unsafe {
            abc_online_model_init(
                model_buf.as_mut_ptr().cast::<c_void>(),
                RENDERER_BLOB.as_ptr().cast::<c_void>(),
                RENDERER_BLOB.len(),
            )
        };
        assert_eq!(rc, ABC_FIXED_OK, "abc_online_model_init failed: {rc}");

        let mut profile_buf = vec![0u64; renderer_bytes.div_ceil(8)].into_boxed_slice();
        let rc = unsafe {
            abc_online_reset(
                profile_buf.as_mut_ptr().cast::<c_void>(),
                model_buf.as_ptr().cast::<c_void>(),
            )
        };
        assert_eq!(rc, ABC_FIXED_OK, "abc_online_reset failed: {rc}");

        assert_eq!(DEFAULT_PROFILE_BYTES.len(), 256 * 4);
        for chunk in DEFAULT_PROFILE_BYTES.chunks_exact(4) {
            let dx = i16::from_le_bytes([chunk[0], chunk[1]]);
            let dy = i16::from_le_bytes([chunk[2], chunk[3]]);
            let rc = unsafe {
                abc_online_observe_raw(profile_buf.as_mut_ptr().cast::<c_void>(), dx, dy)
            };
            assert_eq!(rc, ABC_FIXED_OK, "abc_online_observe_raw failed: {rc}");
        }

        RendererTemplate {
            _model_buf: model_buf,
            profile_template: profile_buf,
        }
    })
}

/// Independent, caller-owned 1 kHz C99 Renderer stream cloned from the prepared profile.
#[derive(Clone)]
pub struct AbcRendererStream {
    state: Box<[u64]>,
    failed: bool,
}

impl std::fmt::Debug for AbcRendererStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AbcRendererStream")
            .field("failed", &self.failed)
            .finish()
    }
}

impl AbcRendererStream {
    pub fn begin(event_seed: u64) -> Self {
        let tpl = global_template();
        let mut state = tpl.profile_template.clone();
        let rc = unsafe { abc_online_begin(state.as_mut_ptr().cast::<c_void>(), event_seed) };
        debug_assert_eq!(rc, ABC_FIXED_OK);
        Self {
            state,
            failed: rc != ABC_FIXED_OK,
        }
    }

    pub fn is_failed(&self) -> bool {
        self.failed
    }

    /// Consumes one smooth canonical (X right, Y up) native-count 1 ms displacement
    /// and emits one signed integer hardware report `(dx, dy_up)`.
    pub fn step(&mut self, smooth_dx: f32, smooth_dy_up: f32) -> Result<(i16, i16), i32> {
        if self.failed {
            return Err(-5);
        }
        let qx = to_q16(smooth_dx).ok_or(-7)?;
        let qy = to_q16(smooth_dy_up).ok_or(-7)?;
        let mut report = AbcFixedReport::default();
        let rc = unsafe {
            abc_online_step(
                self.state.as_mut_ptr().cast::<c_void>(),
                qx,
                qy,
                &mut report,
            )
        };
        if rc != ABC_FIXED_OK {
            self.failed = true;
            return Err(rc);
        }
        Ok((report.dx, report.dy))
    }
}

#[inline]
fn to_q16(value: f32) -> Option<i32> {
    if !value.is_finite() {
        return None;
    }
    let scaled = (value as f64) * 65536.0;
    let rounded = scaled.round_ties_even();
    if !(i32::MIN as f64..=i32::MAX as f64).contains(&rounded) {
        return None;
    }
    Some(rounded as i32)
}

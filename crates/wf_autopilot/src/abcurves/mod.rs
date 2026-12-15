//! Native ABCurves Continuous Planner (B2-23 ProDMP) + C99 Global H80 Renderer
//! integration for human-like 1 kHz combat aiming.

pub mod planner;
pub mod renderer;

use serde::{Deserialize, Serialize};

use self::planner::{prepare_history, ContinuousStream, COMMON_RADIANS_PER_COUNT};
use self::renderer::AbcRendererStream;

/// Runtime configuration for ABCurves combat aiming.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AbCurvesConfig {
    /// Master switch: use ABCurves Continuous Planner for combat aiming instead of S-curve / snap.
    pub enabled: bool,
    /// Pass smooth 1 kHz displacements through the C99 Global H80 hardware-texture Renderer.
    pub renderer: bool,
    /// Warm-start fresh engagements with causal W5-filtered recent camera motion (`prepare_history`).
    pub human_start: bool,
    /// 1 kHz playback speed multiplier (`0.25..=3.0`, `1.0` = authentic human 1 kHz cadence).
    pub time_scale: f32,
    /// Optional manual `CountTransform` gain in radians/count (`0.0` = auto from `PxPerRadCalibrator`).
    pub rad_per_count: f32,
    /// Continuous Planner stochastic RNG seed.
    pub seed: u64,
    /// C99 Renderer `event_seed` controlling hardware micro-texture and quantization cadence.
    pub renderer_seed: u64,
    /// Idle gap (ms) without combat aiming before re-anchoring/resetting the stream.
    pub reanchor_ms: u32,
}

impl AbCurvesConfig {
    pub const fn default_const() -> Self {
        Self {
            enabled: false,
            renderer: true,
            human_start: true,
            time_scale: 1.0,
            rad_per_count: 0.0,
            seed: 2026,
            renderer_seed: 101,
            reanchor_ms: 250,
        }
    }

    pub fn sanitized(self) -> Self {
        Self {
            enabled: self.enabled,
            renderer: self.renderer,
            human_start: self.human_start,
            time_scale: if self.time_scale.is_finite() {
                self.time_scale.clamp(0.25, 3.0)
            } else {
                1.0
            },
            rad_per_count: if self.rad_per_count.is_finite() && self.rad_per_count > 0.0 {
                self.rad_per_count.clamp(0.00005, 0.02)
            } else {
                0.0
            },
            seed: self.seed,
            renderer_seed: self.renderer_seed,
            reanchor_ms: self.reanchor_ms.clamp(50, 2000),
        }
    }
}

impl Default for AbCurvesConfig {
    fn default() -> Self {
        Self::default_const()
    }
}

/// Per-step ABCurves mouse output.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AbCurvesStepOutput {
    pub mouse_dx: i32,
    pub mouse_dy: i32,
    pub dyaw_rad: f32,
    pub dpitch_rad: f32,
}

/// Stateful combat aim driver wrapping `ContinuousStream` + optional `AbcRendererStream`.
///
/// Streams are lazily allocated only when `cfg.enabled` is true.
#[derive(Clone, Debug)]
pub struct AbCurvesAimController {
    cfg: AbCurvesConfig,
    stream: Option<ContinuousStream>,
    renderer: Option<AbcRendererStream>,
    deltas_scratch: Vec<[f64; 2]>,
    // Rolling 164 ms ring of observed camera motion (common counts, X right / Y up) for `prepare_history`.
    recent_raw: [[f64; 2]; 164],
    recent_cursor: usize,
    rem_x: f64,
    rem_y: f64,
    last_step_ms: Option<u64>,
    active_seed: u64,
    active_renderer_seed: u64,
    active_renderer_on: bool,
    active_human_start: bool,
}

impl Default for AbCurvesAimController {
    fn default() -> Self {
        Self::new(AbCurvesConfig::default())
    }
}

impl AbCurvesAimController {
    pub fn new(cfg: AbCurvesConfig) -> Self {
        let cfg = cfg.sanitized();
        Self {
            cfg,
            stream: None,
            renderer: None,
            deltas_scratch: Vec::new(),
            recent_raw: [[0.0; 2]; 164],
            recent_cursor: 0,
            rem_x: 0.0,
            rem_y: 0.0,
            last_step_ms: None,
            active_seed: cfg.seed,
            active_renderer_seed: cfg.renderer_seed,
            active_renderer_on: cfg.renderer,
            active_human_start: cfg.human_start,
        }
    }

    pub fn config(&self) -> AbCurvesConfig {
        self.cfg
    }

    pub fn set_config(&mut self, cfg: AbCurvesConfig) {
        let next = cfg.sanitized();
        let needs_restart = next.seed != self.active_seed
            || next.renderer_seed != self.active_renderer_seed
            || next.renderer != self.active_renderer_on
            || next.human_start != self.active_human_start;
        self.cfg = next;
        if !next.enabled {
            self.reset_stream();
        } else if needs_restart && self.stream.is_some() {
            self.reset_stream();
        }
    }

    /// Resets active planner and renderer streams (e.g. on focus loss, owner handoff, or idle gap).
    pub fn reset_stream(&mut self) {
        self.stream = None;
        self.renderer = None;
        self.rem_x = 0.0;
        self.rem_y = 0.0;
        self.last_step_ms = None;
    }

    /// Records live camera angular displacement into the 164 ms ring buffer for `human_start`.
    pub fn observe_camera_motion(&mut self, dyaw_rad: f32, dpitch_rad: f32, dt_ms: u64) {
        if !dyaw_rad.is_finite() || !dpitch_rad.is_finite() {
            return;
        }
        let ticks = dt_ms.clamp(1, 32) as usize;
        let dx_per_ms = (dyaw_rad as f64 / COMMON_RADIANS_PER_COUNT) / ticks as f64;
        let dy_per_ms = (dpitch_rad as f64 / COMMON_RADIANS_PER_COUNT) / ticks as f64;
        for _ in 0..ticks {
            self.recent_raw[self.recent_cursor] = [dx_per_ms, dy_per_ms];
            self.recent_cursor = (self.recent_cursor + 1) % 164;
        }
    }

    fn build_warm_history(&self) -> Option<[[f64; 2]; planner::WARM_HISTORY_SAMPLES]> {
        if !self.cfg.human_start {
            return None;
        }
        let mut ordered = [[0.0f64; 2]; 164];
        for (i, slot) in ordered.iter_mut().enumerate() {
            *slot = self.recent_raw[(self.recent_cursor + i) % 164];
        }
        let recent_max = ordered[132..]
            .iter()
            .fold(0.0f64, |m, v| m.max(v[0].abs()).max(v[1].abs()));
        if recent_max <= 1e-6 {
            return None;
        }
        Some(prepare_history(&ordered))
    }

    fn ensure_started(&mut self) {
        if self.stream.is_some()
            && (!self.cfg.renderer || self.renderer.is_some())
            && !self.stream.as_ref().is_some_and(ContinuousStream::is_failed)
            && !self
                .renderer
                .as_ref()
                .is_some_and(AbcRendererStream::is_failed)
        {
            return;
        }
        let warm = self.build_warm_history();
        self.stream = Some(ContinuousStream::new(
            self.cfg.seed,
            [0.0, 0.0],
            warm.as_ref(),
        ));
        self.renderer = self
            .cfg
            .renderer
            .then(|| AbcRendererStream::begin(self.cfg.renderer_seed));
        self.rem_x = 0.0;
        self.rem_y = 0.0;
        self.active_seed = self.cfg.seed;
        self.active_renderer_seed = self.cfg.renderer_seed;
        self.active_renderer_on = self.cfg.renderer;
        self.active_human_start = self.cfg.human_start;
    }

    /// Advances the ABCurves stream toward `(err_yaw, err_pitch)` (radians, +yaw right, +pitch up)
    /// and returns integer relative mouse counts `(dx, dy)` (+dy down for OS relative input).
    pub fn step_aim(
        &mut self,
        err_yaw: f32,
        err_pitch: f32,
        px_per_rad_x: f32,
        px_per_rad_y: f32,
        now_ms: u64,
        deadzone_rad: f32,
    ) -> AbCurvesStepOutput {
        if !err_yaw.is_finite() || !err_pitch.is_finite() {
            return AbCurvesStepOutput::default();
        }
        let elapsed_ms = self.last_step_ms.map(|prev| now_ms.saturating_sub(prev));
        if elapsed_ms.is_some_and(|ms| ms >= self.cfg.reanchor_ms as u64) {
            self.reset_stream();
        }
        self.ensure_started();

        let dt_ms = elapsed_ms.map_or(4, |ms| ms.clamp(1, 48));
        self.last_step_ms = Some(now_ms);
        let step_ms = ((dt_ms as f64) * (self.cfg.time_scale as f64))
            .round()
            .clamp(1.0, 64.0) as usize;

        let (rad_per_count_x, rad_per_count_y) = if self.cfg.rad_per_count > 0.0 {
            let r = self.cfg.rad_per_count as f64;
            (r, r)
        } else {
            (
                1.0 / (px_per_rad_x.max(1.0) as f64),
                1.0 / (px_per_rad_y.max(1.0) as f64),
            )
        };
        let native_per_common_x = COMMON_RADIANS_PER_COUNT / rad_per_count_x;
        let native_per_common_y = COMMON_RADIANS_PER_COUNT / rad_per_count_y;

        let stream = self.stream.as_mut().unwrap();
        let cur_xy = stream.current_xy();
        let err_mag = err_yaw.hypot(err_pitch);
        let target_xy = if err_mag <= deadzone_rad {
            cur_xy
        } else {
            [
                cur_xy[0] + (err_yaw as f64) / COMMON_RADIANS_PER_COUNT,
                cur_xy[1] + (err_pitch as f64) / COMMON_RADIANS_PER_COUNT,
            ]
        };
        let now_us = stream.now_us();
        stream.update_target(target_xy, now_us);

        if stream.advance_ms(step_ms, &mut self.deltas_scratch).is_err() {
            self.reset_stream();
            return AbCurvesStepOutput::default();
        }

        let mut total_dx: i32 = 0;
        let mut total_dy: i32 = 0;
        let mut total_common_x = 0.0f64;
        let mut total_common_y = 0.0f64;

        for &d_common in &self.deltas_scratch {
            total_common_x += d_common[0];
            total_common_y += d_common[1];
            let native_dx = d_common[0] * native_per_common_x;
            let native_dy_up = d_common[1] * native_per_common_y;

            if let Some(rend) = self.renderer.as_mut() {
                match rend.step(native_dx as f32, native_dy_up as f32) {
                    Ok((rx, ry_up)) => {
                        total_dx = total_dx.saturating_add(rx as i32);
                        total_dy = total_dy.saturating_add(-(ry_up as i32));
                    }
                    Err(_) => {
                        // Recover from rare Q16 debt overflow by restarting the renderer stream
                        // and quantizing this tick directly.
                        self.renderer = Some(AbcRendererStream::begin(self.cfg.renderer_seed));
                        self.rem_x += native_dx;
                        self.rem_y += -native_dy_up;
                        let qx = self.rem_x.round() as i32;
                        let qy = self.rem_y.round() as i32;
                        self.rem_x -= qx as f64;
                        self.rem_y -= qy as f64;
                        total_dx = total_dx.saturating_add(qx);
                        total_dy = total_dy.saturating_add(qy);
                    }
                }
            } else {
                self.rem_x += native_dx;
                self.rem_y += -native_dy_up;
                let qx = self.rem_x.round() as i32;
                let qy = self.rem_y.round() as i32;
                self.rem_x -= qx as f64;
                self.rem_y -= qy as f64;
                total_dx = total_dx.saturating_add(qx);
                total_dy = total_dy.saturating_add(qy);
            }
        }

        let clamped_dx = total_dx.clamp(-1800, 1800);
        let clamped_dy = total_dy.clamp(-1800, 1800);
        let dyaw = (total_common_x * COMMON_RADIANS_PER_COUNT) as f32;
        let dpitch = (total_common_y * COMMON_RADIANS_PER_COUNT) as f32;

        AbCurvesStepOutput {
            mouse_dx: clamped_dx,
            mouse_dy: clamped_dy,
            dyaw_rad: dyaw,
            dpitch_rad: dpitch,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renderer_matches_upstream_c99_golden() {
        let mut stream = AbcRendererStream::begin(101);
        let expected: [(i16, i16); 10] = [
            (1, 0),
            (2, -1),
            (1, 0),
            (1, -1),
            (1, 0),
            (2, -1),
            (1, 0),
            (1, -1),
            (1, 0),
            (2, -1),
        ];
        for (tick, &exp) in expected.iter().enumerate() {
            let got = stream.step(1.25, -0.5).expect("renderer step");
            assert_eq!(got, exp, "tick {tick} mismatch");
        }
    }

    #[test]
    fn continuous_planner_matches_python_onnx_golden() {
        let mut s = ContinuousStream::new(2026, [0.0, 0.0], None);
        s.update_target([100.0, 30.0], 0);
        let mut deltas = Vec::new();
        let mut pos = [0.0f64; 2];
        let mut trace = Vec::with_capacity(500);
        s.advance_ms(500, &mut deltas).expect("advance 500ms");
        for d in &deltas {
            pos[0] += d[0];
            pos[1] += d[1];
            trace.push(pos);
        }
        // Python ONNX reference golden at seed=2026, target=(100, 30):
        // t=256ms: [0, 0], t=320ms: [37.8065, 17.3944], t=384ms: [81.5044, 37.4413], t=500ms: [98.2182, 28.5348]
        assert_eq!(trace[255], [0.0, 0.0]);
        assert!(
            (trace[319][0] - 37.8065).abs() < 0.05 && (trace[319][1] - 17.3944).abs() < 0.05,
            "t=320ms got {:?}",
            trace[319]
        );
        assert!(
            (trace[383][0] - 81.5044).abs() < 0.1 && (trace[383][1] - 37.4413).abs() < 0.1,
            "t=384ms got {:?}",
            trace[383]
        );
        assert!(
            (trace[499][0] - 98.2182).abs() < 0.25 && (trace[499][1] - 28.5348).abs() < 0.25,
            "t=500ms got {:?}",
            trace[499]
        );
    }

    #[test]
    fn controller_converges_on_target_with_renderer_and_without() {
        for use_renderer in [true, false] {
            let mut ctrl = AbCurvesAimController::new(AbCurvesConfig {
                enabled: true,
                renderer: use_renderer,
                human_start: false,
                time_scale: 1.0,
                rad_per_count: 0.0,
                seed: 2026,
                renderer_seed: 101,
                reanchor_ms: 250,
            });
            let px_per_rad = 420.0f32;
            let mut err_yaw = 0.25f32;
            let mut err_pitch = 0.08f32;
            for step in 0..80 {
                let now_ms = step * 16;
                let out = ctrl.step_aim(err_yaw, err_pitch, px_per_rad, px_per_rad, now_ms, 0.003);
                err_yaw -= out.mouse_dx as f32 / px_per_rad;
                err_pitch += out.mouse_dy as f32 / px_per_rad;
            }
            assert!(
                err_yaw.hypot(err_pitch) < 0.06,
                "renderer={use_renderer} failed to converge: err=({err_yaw}, {err_pitch})"
            );
        }
    }
}

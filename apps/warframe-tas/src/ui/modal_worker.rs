//! On-demand 60-120 Hz `ModalVisionWorker` (`ADR-0022`).
//!
//! Parks on a `Condvar` at 0% CPU and performs zero captures whenever `UiModalState::None`.
//! When a modal (`ConsoleHack`, `EndlessVote`, `HubBountyBoard`) becomes active, wakes
//! immediately and polls at `60..=120 Hz`, publishing the latest `ModalVisionSnapshot`
//! (including `detect_endless_vote_buttons()` with safe aspect-ratio fallback + incident flag).

#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use wf_proto::{HackFaction, UiModalState};

use crate::ui::capture::{capture_client_roi, NormRect, RgbaFrame};
use crate::ui_vision::{
    analyze_modal_frame, detect_endless_vote_buttons, modal_roi, EndlessVoteButtons,
    ModalVisionResult,
};

pub const MIN_POLL_HZ: u32 = 60;
pub const MAX_POLL_HZ: u32 = 120;
pub const DEFAULT_POLL_HZ: u32 = 90;

/// Safe aspect-preserving height-relative fallback centers for `EndlessVote` buttons
/// (`Extract / Leave` on the left, `Continue / Battle` on the right).
const FALLBACK_EXTRACT_VH: (f32, f32) = (-0.33, 0.02);
const FALLBACK_CONTINUE_VH: (f32, f32) = (0.33, 0.02);

/// Result of resolving `EndlessVote` button coordinates from a frame.
#[derive(Clone, Debug, PartialEq)]
pub struct EndlessVoteResolution {
    pub buttons: EndlessVoteButtons,
    pub used_fallback: bool,
    pub incident: Option<String>,
}

/// Runs `detect_endless_vote_buttons(frame)` and falls back to aspect-preserving client-normalized
/// coordinates (with an incident flag) if the visual detector cannot lock onto both panels.
pub fn resolve_endless_vote_buttons(frame: &RgbaFrame) -> EndlessVoteResolution {
    if let Some(buttons) = detect_endless_vote_buttons(frame) {
        return EndlessVoteResolution {
            buttons,
            used_fallback: false,
            incident: None,
        };
    }
    let extract_norm =
        frame.centered_vh_to_client_norm(FALLBACK_EXTRACT_VH.0, FALLBACK_EXTRACT_VH.1);
    let continue_norm =
        frame.centered_vh_to_client_norm(FALLBACK_CONTINUE_VH.0, FALLBACK_CONTINUE_VH.1);
    EndlessVoteResolution {
        buttons: EndlessVoteButtons {
            extract_norm,
            continue_norm,
        },
        used_fallback: true,
        incident: Some(format!(
            "endless_vote_detector_fallback: {}x{} aspect={:.2}",
            frame.client_width,
            frame.client_height,
            frame.aspect_w_over_h()
        )),
    }
}

/// Latest modal vision observation published by `ModalVisionWorker`.
#[derive(Clone, Debug)]
pub struct ModalVisionSnapshot {
    pub modal: UiModalState,
    pub result: ModalVisionResult,
    pub endless_vote_fallback: bool,
    pub incident: Option<String>,
    pub captured_at: Instant,
    pub capture_seq: u64,
}

struct WorkerControl {
    modal: UiModalState,
    hwnd: isize,
    latency_comp_s: f32,
    stop: bool,
}

struct WorkerShared {
    ctrl: Mutex<WorkerControl>,
    wake: Condvar,
    latest: Mutex<Option<ModalVisionSnapshot>>,
    capture_count: AtomicU64,
    parked: AtomicBool,
}

/// On-demand 60-120 Hz modal vision worker thread.
pub struct ModalVisionWorker {
    poll_hz: u32,
    shared: Arc<WorkerShared>,
    handle: Option<JoinHandle<()>>,
}

impl ModalVisionWorker {
    /// Starts the worker using live Win32 RAII GDI capture (`capture_client_roi`).
    pub fn start_live(poll_hz: u32) -> Self {
        Self::start_with_capturer(poll_hz, capture_client_roi)
    }

    /// Starts the worker with an injected frame capturer (seam for deterministic offline tests).
    pub fn start_with_capturer<F>(poll_hz: u32, mut capturer: F) -> Self
    where
        F: FnMut(isize, NormRect) -> Result<RgbaFrame, &'static str> + Send + 'static,
    {
        let clamped_hz = poll_hz.clamp(MIN_POLL_HZ, MAX_POLL_HZ);
        let period = Duration::from_secs_f64(1.0 / (clamped_hz as f64));
        let shared = Arc::new(WorkerShared {
            ctrl: Mutex::new(WorkerControl {
                modal: UiModalState::None,
                hwnd: 0,
                latency_comp_s: 0.02,
                stop: false,
            }),
            wake: Condvar::new(),
            latest: Mutex::new(None),
            capture_count: AtomicU64::new(0),
            parked: AtomicBool::new(false),
        });

        let worker_shared = Arc::clone(&shared);
        let handle = thread::Builder::new()
            .name("modal-vision-worker".into())
            .spawn(move || {
                let mut prev_grineer: Option<(f32, Instant)> = None;
                let mut last_modal = UiModalState::None;

                loop {
                    let (modal, hwnd, latency_comp_s) = {
                        let mut guard = worker_shared.ctrl.lock().unwrap();
                        while !guard.stop && guard.modal == UiModalState::None {
                            prev_grineer = None;
                            last_modal = UiModalState::None;
                            worker_shared.parked.store(true, Ordering::Release);
                            guard = worker_shared.wake.wait(guard).unwrap();
                        }
                        worker_shared.parked.store(false, Ordering::Release);
                        if guard.stop {
                            break;
                        }
                        (guard.modal, guard.hwnd, guard.latency_comp_s)
                    };

                    if modal != last_modal {
                        prev_grineer = None;
                        last_modal = modal;
                    }

                    let tick_start = Instant::now();

                    if let Some(roi) = modal_roi(modal) {
                        if let Ok(frame) = capturer(hwnd, roi) {
                            let seq = worker_shared
                                .capture_count
                                .fetch_add(1, Ordering::Relaxed)
                                + 1;
                            let now = Instant::now();
                            let snapshot = evaluate_modal_frame(
                                modal,
                                &frame,
                                &mut prev_grineer,
                                now,
                                latency_comp_s,
                                seq,
                            );
                            if let Some(snap) = snapshot {
                                // Only publish if modal did not clear while capture was in flight.
                                let still_active =
                                    worker_shared.ctrl.lock().unwrap().modal == modal;
                                if still_active {
                                    *worker_shared.latest.lock().unwrap() = Some(snap);
                                }
                            }
                        }
                    }

                    let elapsed = tick_start.elapsed();
                    if let Some(rem) = period.checked_sub(elapsed) {
                        let guard = worker_shared.ctrl.lock().unwrap();
                        if !guard.stop && guard.modal != UiModalState::None {
                            let _ = worker_shared.wake.wait_timeout(guard, rem).unwrap();
                        }
                    }
                }
            })
            .expect("spawn modal-vision-worker thread");

        Self {
            poll_hz: clamped_hz,
            shared,
            handle: Some(handle),
        }
    }

    pub fn poll_hz(&self) -> u32 {
        self.poll_hz
    }

    pub fn capture_count(&self) -> u64 {
        self.shared.capture_count.load(Ordering::Relaxed)
    }

    /// Returns `true` when the worker thread is parked on its `Condvar` at 0% CPU.
    pub fn is_parked(&self) -> bool {
        self.shared.parked.load(Ordering::Acquire)
    }

    /// Updates the active modal and window handle. Setting `UiModalState::None` clears the latest
    /// snapshot and parks the worker at 0% CPU.
    pub fn set_modal(&self, modal: UiModalState, hwnd: isize) {
        let mut guard = self.shared.ctrl.lock().unwrap();
        let changed = guard.modal != modal || guard.hwnd != hwnd;
        guard.modal = modal;
        guard.hwnd = hwnd;
        if modal == UiModalState::None {
            *self.shared.latest.lock().unwrap() = None;
        }
        if changed {
            self.shared.wake.notify_one();
        }
    }

    /// Sets Grineer lead-compensation latency in seconds.
    pub fn set_latency_comp_s(&self, latency_comp_s: f32) {
        self.shared.ctrl.lock().unwrap().latency_comp_s = latency_comp_s.clamp(0.0, 0.25);
    }

    /// Non-blocking read of the most recent modal vision observation.
    pub fn latest(&self) -> Option<ModalVisionSnapshot> {
        self.shared.latest.lock().unwrap().clone()
    }

    /// Stops and joins the background worker thread cleanly.
    pub fn stop(&mut self) {
        {
            let mut guard = self.shared.ctrl.lock().unwrap();
            guard.stop = true;
            guard.modal = UiModalState::None;
            self.shared.wake.notify_one();
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for ModalVisionWorker {
    fn drop(&mut self) {
        self.stop();
    }
}

fn evaluate_modal_frame(
    modal: UiModalState,
    frame: &RgbaFrame,
    prev_grineer: &mut Option<(f32, Instant)>,
    now: Instant,
    latency_comp_s: f32,
    seq: u64,
) -> Option<ModalVisionSnapshot> {
    match modal {
        UiModalState::None | UiModalState::HubBountyBoard { .. } => None,
        UiModalState::EndlessVote { .. } => {
            let res = resolve_endless_vote_buttons(frame);
            Some(ModalVisionSnapshot {
                modal,
                result: ModalVisionResult::EndlessVote(res.buttons),
                endless_vote_fallback: res.used_fallback,
                incident: res.incident,
                captured_at: now,
                capture_seq: seq,
            })
        }
        UiModalState::ConsoleHack { faction, .. } => {
            let prev_needle_dt = match faction {
                HackFaction::Grineer | HackFaction::Unknown => prev_grineer
                    .map(|(ang, ts)| (ang, now.duration_since(ts).as_secs_f32().max(0.004))),
                _ => None,
            };
            let result = analyze_modal_frame(modal, frame, prev_needle_dt, latency_comp_s)?;
            if let ModalVisionResult::Grineer(ref g) = result {
                *prev_grineer = Some((g.needle_angle_rad, now));
            }
            Some(ModalVisionSnapshot {
                modal,
                result,
                endless_vote_fallback: false,
                incident: None,
                captured_at: now,
                capture_seq: seq,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn render_synthetic_endless_vote_frame(width: u32, height: u32) -> RgbaFrame {
        let mut frame = RgbaFrame::new_full(width, height, [12, 14, 20, 255]);
        for row in -5..=5 {
            let v = 0.02 + (row as f32) * 0.008;
            paint_segment_vh(&mut frame, -0.44, v, -0.22, v, 0.006, [225, 190, 110, 255]);
        }
        for row in -5..=5 {
            let v = 0.02 + (row as f32) * 0.008;
            paint_segment_vh(&mut frame, 0.22, v, 0.44, v, 0.006, [110, 210, 245, 255]);
        }
        frame
    }

    fn wait_until<F: Fn() -> bool>(timeout: Duration, pred: F) -> bool {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if pred() {
                return true;
            }
            thread::sleep(Duration::from_millis(2));
        }
        pred()
    }

    #[test]
    fn modal_worker_clamps_poll_hz_to_60_120_and_performs_zero_captures_when_idle() {
        let mut low = ModalVisionWorker::start_with_capturer(10, |_, _| {
            Err("must not capture while idle")
        });
        assert_eq!(low.poll_hz(), MIN_POLL_HZ);

        let mut high = ModalVisionWorker::start_with_capturer(500, |_, _| {
            Err("must not capture while idle")
        });
        assert_eq!(high.poll_hz(), MAX_POLL_HZ);

        thread::sleep(Duration::from_millis(45));
        assert_eq!(low.capture_count(), 0);
        assert_eq!(high.capture_count(), 0);
        assert!(low.latest().is_none());
        low.stop();
        high.stop();
    }

    #[test]
    fn modal_worker_detects_endless_vote_across_16x9_and_21x9_and_parks_when_cleared() {
        for &(w, h) in &[(1920u32, 1080u32), (3440u32, 1440u32)] {
            let full = render_synthetic_endless_vote_frame(w, h);
            let want_left = full.centered_vh_to_client_norm(-0.33, 0.02);
            let want_right = full.centered_vh_to_client_norm(0.33, 0.02);

            let frame_for_worker = full.clone();
            let mut worker = ModalVisionWorker::start_with_capturer(100, move |_, roi| {
                frame_for_worker
                    .crop_norm_roi(roi)
                    .ok_or("crop failed")
            });

            assert_eq!(worker.capture_count(), 0);
            worker.set_modal(
                UiModalState::EndlessVote {
                    completed_rotations: 1,
                },
                1,
            );

            assert!(
                wait_until(Duration::from_millis(300), || worker.latest().is_some()),
                "{w}x{h}: worker did not publish EndlessVote snapshot"
            );

            let snap = worker.latest().unwrap();
            assert!(!snap.endless_vote_fallback, "{w}x{h}: expected visual detection, not fallback");
            assert!(snap.incident.is_none());
            match snap.result {
                ModalVisionResult::EndlessVote(btns) => {
                    assert!(
                        (btns.extract_norm[0] - want_left[0]).abs() < 0.02
                            && (btns.extract_norm[1] - want_left[1]).abs() < 0.02,
                        "{w}x{h}: extract_norm mismatch: {:?} vs {:?}",
                        btns.extract_norm,
                        want_left
                    );
                    assert!(
                        (btns.continue_norm[0] - want_right[0]).abs() < 0.02
                            && (btns.continue_norm[1] - want_right[1]).abs() < 0.02,
                        "{w}x{h}: continue_norm mismatch: {:?} vs {:?}",
                        btns.continue_norm,
                        want_right
                    );
                }
                other => panic!("unexpected result: {other:?}"),
            }

            // Clearing modal clears snapshot and parks worker (no further captures).
            worker.set_modal(UiModalState::None, 0);
            assert!(worker.latest().is_none());
            assert!(
                wait_until(Duration::from_millis(500), || worker.is_parked()),
                "{w}x{h}: worker did not park after returning to UiModalState::None"
            );
            let count_after_park = worker.capture_count();
            thread::sleep(Duration::from_millis(40));
            assert_eq!(
                worker.capture_count(),
                count_after_park,
                "{w}x{h}: worker must perform zero captures after returning to UiModalState::None"
            );
            worker.stop();
        }
    }

    #[test]
    fn modal_worker_falls_back_with_incident_flag_on_unreadable_endless_vote_frames() {
        for &(w, h) in &[(1920u32, 1080u32), (3440u32, 1440u32)] {
            let blank = RgbaFrame::new_full(w, h, [12, 14, 18, 255]);
            let want_left = blank.centered_vh_to_client_norm(-0.33, 0.02);
            let want_right = blank.centered_vh_to_client_norm(0.33, 0.02);

            let frame_for_worker = blank.clone();
            let mut worker = ModalVisionWorker::start_with_capturer(90, move |_, roi| {
                frame_for_worker
                    .crop_norm_roi(roi)
                    .ok_or("crop failed")
            });

            worker.set_modal(
                UiModalState::EndlessVote {
                    completed_rotations: 2,
                },
                1,
            );
            assert!(wait_until(Duration::from_millis(300), || {
                worker.latest().is_some()
            }));

            let snap = worker.latest().unwrap();
            assert!(snap.endless_vote_fallback);
            assert!(
                snap.incident
                    .as_deref()
                    .is_some_and(|s| s.starts_with("endless_vote_detector_fallback:")),
                "expected fallback incident message, got {:?}",
                snap.incident
            );
            match snap.result {
                ModalVisionResult::EndlessVote(btns) => {
                    assert!((btns.extract_norm[0] - want_left[0]).abs() < 1e-4);
                    assert!((btns.extract_norm[1] - want_left[1]).abs() < 1e-4);
                    assert!((btns.continue_norm[0] - want_right[0]).abs() < 1e-4);
                    assert!((btns.continue_norm[1] - want_right[1]).abs() < 1e-4);
                }
                other => panic!("unexpected result: {other:?}"),
            }
            worker.stop();
        }
    }
}

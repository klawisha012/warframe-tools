//! Decoupled 4-loop lock-free runtime (`PoseSampler 500 Hz`, `WorldStreamer 2–5 Hz`,
//! `BrainRunner 20 Hz`, `HardwareExecutor 250 Hz`) and 1-tick `FocusGuard` (Ticket #60).

use crate::geometry::{DynamicObstacle, Geometry, WorldClearance};
use crate::nav::Nav;
use crate::runtime::arc_slot::{ArcSlot, EyeFillInterpolator};
use crate::runtime::eelog::EeLogState;
use crate::Object;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Once};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use wf_autopilot::{CombatAction, CombatDirective, InteractGate, TasAction};
use wf_proto::{CapabilitySnapshot, CursorMode, FastPose, WorldTopology};
use wf_replay::async_writer::ReplaySender;
use wf_replay::replay::{now_unix_ms, DecisionFrame, RouteSnapshot};
use wf_replay::scene::SceneDump;
use wf_spatial::hpa::HpaGraph;
use wf_spatial::TilePlacement;

#[cfg(target_os = "windows")]
#[link(name = "winmm")]
extern "system" {
    fn timeBeginPeriod(ms: u32) -> u32;
}

fn ensure_high_res_timer() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        #[cfg(target_os = "windows")]
        unsafe {
            timeBeginPeriod(1);
        }
    });
}

/// Paces a real-time loop against `next_deadline` using sleep + short spin tail to avoid
/// Windows scheduler oversleep while returning early if `shutdown` is signaled.
fn pace_until(next_deadline: &mut Instant, period: Duration, shutdown: &AtomicBool) -> bool {
    let spin_margin = Duration::from_micros(2200);
    loop {
        if shutdown.load(Ordering::Acquire) {
            return false;
        }
        let now = Instant::now();
        if now >= *next_deadline {
            break;
        }
        let rem = *next_deadline - now;
        if rem > spin_margin {
            let sleep_dur = (rem - spin_margin).min(Duration::from_millis(12));
            thread::sleep(sleep_dur);
        } else {
            std::hint::spin_loop();
        }
    }
    let now = Instant::now();
    *next_deadline += period;
    // Prevent catch-up burst if the caller intentionally paused or debugged the process.
    if now > *next_deadline + period {
        *next_deadline = now + period;
    }
    !shutdown.load(Ordering::Acquire)
}

/// Immutable `2–5 Hz` world snapshot shared via `ArcSlot` with `0` mesh clones on `BrainRunner`.
#[derive(Clone, Default)]
pub struct WorldSnapshot {
    pub version: u32,
    pub timestamp_ms: u64,
    pub pid: u32,
    pub window_focused: bool,
    pub window_minimized: bool,
    pub window_rect: [i32; 4],
    pub topology: WorldTopology,
    pub nav: Option<Arc<Nav>>,
    pub collision: Option<Arc<Geometry>>,
    pub sight: Option<Arc<Geometry>>,
    pub clearance: Option<Arc<WorldClearance>>,
    pub hpa: Option<Arc<HpaGraph>>,
    pub active_tiles: Arc<Vec<TilePlacement>>,
    pub dynamic_obstacles: Arc<Vec<DynamicObstacle>>,
    pub objects: Arc<Vec<Object>>,
    pub capabilities: CapabilitySnapshot,
    pub eelog: EeLogState,
}

/// Output of `BrainRunner` (`20 Hz`) consumed by `HardwareExecutor` (`250 Hz`) via `ArcSlot`.
#[derive(Clone, Debug)]
pub struct ControlDirective {
    pub seq: u64,
    pub timestamp_ms: u64,
    pub active: bool,
    pub action: Option<TasAction>,
    pub move_dir: [f32; 3],
    pub next_impulse_in_ms: f32,
    pub combat: CombatDirective,
    pub interact_gate: InteractGate,
    pub cursor_mode: CursorMode,
    pub scans_down: Vec<u16>,
    pub mouse_dx: i32,
    pub mouse_dy: i32,
    pub lmb: bool,
    pub rmb: bool,
}

impl Default for ControlDirective {
    fn default() -> Self {
        Self {
            seq: 0,
            timestamp_ms: 0,
            active: false,
            action: None,
            move_dir: [0.0; 3],
            next_impulse_in_ms: 1000.0,
            combat: CombatDirective {
                action: CombatAction::None,
                request_reload: false,
                request_weapon_swap: false,
                need_warframe_weapons: false,
            },
            interact_gate: InteractGate::None,
            cursor_mode: CursorMode::Relative3DCamera,
            scans_down: Vec::new(),
            mouse_dx: 0,
            mouse_dy: 0,
            lmb: false,
            rmb: false,
        }
    }
}

pub struct BrainStepOutput {
    pub directive: ControlDirective,
    pub route_update: Option<RouteSnapshot>,
    pub decision_frame: Option<DecisionFrame>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FocusStatus {
    pub window_focused: bool,
    pub window_minimized: bool,
    pub autopilot_enabled: bool,
    pub run_cancelled: bool,
}

impl FocusStatus {
    #[inline]
    pub fn can_drive(&self) -> bool {
        self.window_focused
            && !self.window_minimized
            && self.autopilot_enabled
            && !self.run_cancelled
    }
}

pub trait InputBackend: Send + 'static {
    fn send_key(&mut self, scan: u16, down: bool);
    fn send_mouse_delta(&mut self, dx: i32, dy: i32);
    fn send_mouse_button(&mut self, right: bool, down: bool);
    fn set_cursor_pos(&mut self, x: i32, y: i32);
}

#[cfg(target_os = "windows")]
mod win32_input {
    use super::InputBackend;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct MouseData {
        dx: i32,
        dy: i32,
        data: u32,
        flags: u32,
        time: u32,
        _pad: u32,
        extra: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct KeyData {
        vk: u16,
        scan: u16,
        flags: u32,
        time: u32,
        _pad: u32,
        extra: usize,
        _tail: u64,
    }

    #[repr(C)]
    union WinInUnion {
        mouse: MouseData,
        kb: KeyData,
    }

    #[repr(C)]
    struct WinIn {
        kind: u32,
        _pad: u32,
        data: WinInUnion,
    }

    const _: () = assert!(std::mem::size_of::<WinIn>() == 40);

    #[link(name = "user32")]
    extern "system" {
        fn SendInput(n: u32, inputs: *const WinIn, size: i32) -> u32;
        fn SetCursorPos(x: i32, y: i32) -> i32;
    }

    #[derive(Default)]
    pub struct Win32InputBackend;

    impl InputBackend for Win32InputBackend {
        fn send_key(&mut self, scan: u16, down: bool) {
            let inp = WinIn {
                kind: 1,
                _pad: 0,
                data: WinInUnion {
                    kb: KeyData {
                        vk: 0,
                        scan,
                        flags: 0x0008 | if down { 0 } else { 0x0002 },
                        time: 0,
                        _pad: 0,
                        extra: 0,
                        _tail: 0,
                    },
                },
            };
            unsafe {
                SendInput(1, &inp, std::mem::size_of::<WinIn>() as i32);
            }
        }

        fn send_mouse_delta(&mut self, dx: i32, dy: i32) {
            if dx == 0 && dy == 0 {
                return;
            }
            let inp = WinIn {
                kind: 0,
                _pad: 0,
                data: WinInUnion {
                    mouse: MouseData {
                        dx,
                        dy,
                        data: 0,
                        flags: 0x0001,
                        time: 0,
                        _pad: 0,
                        extra: 0,
                    },
                },
            };
            unsafe {
                SendInput(1, &inp, std::mem::size_of::<WinIn>() as i32);
            }
        }

        fn send_mouse_button(&mut self, right: bool, down: bool) {
            let flags = match (right, down) {
                (false, true) => 0x0002,
                (false, false) => 0x0004,
                (true, true) => 0x0008,
                (true, false) => 0x0010,
            };
            let inp = WinIn {
                kind: 0,
                _pad: 0,
                data: WinInUnion {
                    mouse: MouseData {
                        dx: 0,
                        dy: 0,
                        data: 0,
                        flags,
                        time: 0,
                        _pad: 0,
                        extra: 0,
                    },
                },
            };
            unsafe {
                SendInput(1, &inp, std::mem::size_of::<WinIn>() as i32);
            }
        }

        fn set_cursor_pos(&mut self, x: i32, y: i32) {
            unsafe {
                SetCursorPos(x, y);
            }
        }
    }
}

#[cfg(target_os = "windows")]
pub use win32_input::Win32InputBackend;

#[derive(Clone, Debug, Default)]
pub struct RecordedInputState {
    pub held_scans: Vec<u16>,
    pub lmb_down: bool,
    pub rmb_down: bool,
    pub key_events: Vec<(u16, bool)>,
    pub mouse_button_events: Vec<(bool, bool)>,
    pub last_cursor: Option<(i32, i32)>,
}

#[derive(Clone, Default)]
pub struct RecordingInputBackend {
    pub state: Arc<Mutex<RecordedInputState>>,
}

impl InputBackend for RecordingInputBackend {
    fn send_key(&mut self, scan: u16, down: bool) {
        let mut s = self.state.lock().unwrap();
        s.key_events.push((scan, down));
        if down {
            if !s.held_scans.contains(&scan) {
                s.held_scans.push(scan);
            }
        } else {
            s.held_scans.retain(|&k| k != scan);
        }
    }

    fn send_mouse_delta(&mut self, _dx: i32, _dy: i32) {}

    fn send_mouse_button(&mut self, right: bool, down: bool) {
        let mut s = self.state.lock().unwrap();
        s.mouse_button_events.push((right, down));
        if right {
            s.rmb_down = down;
        } else {
            s.lmb_down = down;
        }
    }

    fn set_cursor_pos(&mut self, x: i32, y: i32) {
        self.state.lock().unwrap().last_cursor = Some((x, y));
    }
}

/// Enforces immediate (`<= 1` `250 Hz` tick) release of all held scan codes and mouse buttons
/// whenever window focus is lost, the window minimizes, autopilot disables, or a run cancels.
#[derive(Default)]
pub struct FocusGuard {
    held_scans: Vec<u16>,
    lmb_down: bool,
    rmb_down: bool,
    emergency_releases: u64,
}

impl FocusGuard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_holding_any(&self) -> bool {
        !self.held_scans.is_empty() || self.lmb_down || self.rmb_down
    }

    pub fn release_all(&mut self, backend: &mut dyn InputBackend) {
        if !self.is_holding_any() {
            return;
        }
        for &scan in &self.held_scans {
            backend.send_key(scan, false);
        }
        self.held_scans.clear();
        if self.lmb_down {
            self.lmb_down = false;
            backend.send_mouse_button(false, false);
        }
        if self.rmb_down {
            self.rmb_down = false;
            backend.send_mouse_button(true, false);
        }
        self.emergency_releases += 1;
    }

    pub fn step(
        &mut self,
        status: FocusStatus,
        directive: &ControlDirective,
        window_rect: [i32; 4],
        backend: &mut dyn InputBackend,
    ) {
        if !status.can_drive() || !directive.active {
            self.release_all(backend);
            return;
        }

        // Release keys no longer requested.
        let mut idx = 0;
        while idx < self.held_scans.len() {
            let scan = self.held_scans[idx];
            if !directive.scans_down.contains(&scan) {
                backend.send_key(scan, false);
                self.held_scans.remove(idx);
            } else {
                idx += 1;
            }
        }
        // Press newly requested keys.
        for &scan in &directive.scans_down {
            if !self.held_scans.contains(&scan) {
                backend.send_key(scan, true);
                self.held_scans.push(scan);
            }
        }

        let (want_lmb, want_rmb) = match directive.cursor_mode {
            CursorMode::Relative3DCamera => {
                if directive.mouse_dx != 0 || directive.mouse_dy != 0 {
                    backend.send_mouse_delta(directive.mouse_dx, directive.mouse_dy);
                }
                (directive.lmb, directive.rmb)
            }
            CursorMode::AbsoluteUiCursor {
                norm_x,
                norm_y,
                click_left,
                click_right,
            } => {
                let [ox, oy, w, h] = window_rect;
                if w > 0 && h > 0 {
                    let x = ox + (norm_x.clamp(0.0, 1.0) * w as f32).round() as i32;
                    let y = oy + (norm_y.clamp(0.0, 1.0) * h as f32).round() as i32;
                    backend.set_cursor_pos(x, y);
                }
                (click_left || directive.lmb, click_right || directive.rmb)
            }
        };

        if want_lmb != self.lmb_down {
            self.lmb_down = want_lmb;
            backend.send_mouse_button(false, want_lmb);
        }
        if want_rmb != self.rmb_down {
            self.rmb_down = want_rmb;
            backend.send_mouse_button(true, want_rmb);
        }
    }

    pub fn emergency_releases(&self) -> u64 {
        self.emergency_releases
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LoopTimingStats {
    pub ticks: u64,
    pub max_dt_ms: f32,
    pub p99_dt_ms: f32,
    pub overruns_55ms: u64,
}

fn percentile_99(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let idx = ((sorted.len() - 1) as f32 * 0.99).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

pub struct RuntimeConfig {
    pub pose_period: Duration,
    pub world_period: Duration,
    pub brain_period: Duration,
    pub executor_period: Duration,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            pose_period: Duration::from_millis(2),     // 500 Hz
            world_period: Duration::from_millis(250),  // 4 Hz (2-5 Hz)
            brain_period: Duration::from_millis(50),   // 20 Hz
            executor_period: Duration::from_millis(4), // 250 Hz
        }
    }
}

pub struct RuntimeCoordinator {
    shutdown_flag: Arc<AtomicBool>,
    autopilot_enabled: Arc<AtomicBool>,
    run_cancelled: Arc<AtomicBool>,
    pose_slot: Arc<ArcSlot<FastPose>>,
    world_slot: Arc<ArcSlot<WorldSnapshot>>,
    directive_slot: Arc<ArcSlot<ControlDirective>>,
    brain_stats_slot: Arc<ArcSlot<LoopTimingStats>>,
    handles: Mutex<Vec<JoinHandle<()>>>,
}

impl RuntimeCoordinator {
    pub fn spawn<PF, WF, BF, FF, IB>(
        cfg: RuntimeConfig,
        mut pose_fn: PF,
        mut world_fn: WF,
        mut brain_fn: BF,
        mut focus_fn: FF,
        mut input_backend: IB,
        replay: Option<ReplaySender>,
    ) -> Self
    where
        PF: FnMut() -> Option<FastPose> + Send + 'static,
        WF: FnMut(u32) -> Option<(WorldSnapshot, Option<SceneDump>)> + Send + 'static,
        BF: FnMut(&FastPose, &Arc<WorldSnapshot>, f32) -> BrainStepOutput + Send + 'static,
        FF: FnMut() -> (bool, bool) + Send + 'static,
        IB: InputBackend,
    {
        ensure_high_res_timer();

        let shutdown_flag = Arc::new(AtomicBool::new(false));
        let autopilot_enabled = Arc::new(AtomicBool::new(true));
        let run_cancelled = Arc::new(AtomicBool::new(false));
        let pose_slot = Arc::new(ArcSlot::default());
        let world_slot = Arc::new(ArcSlot::default());
        let directive_slot = Arc::new(ArcSlot::default());
        let brain_stats_slot = Arc::new(ArcSlot::default());

        // 1. PoseSampler (500 Hz)
        let pose_stop = Arc::clone(&shutdown_flag);
        let pose_out = Arc::clone(&pose_slot);
        let pose_period = cfg.pose_period;
        let h_pose = thread::Builder::new()
            .name("wf-pose-500hz".into())
            .spawn(move || {
                let mut interp = EyeFillInterpolator::new();
                let mut deadline = Instant::now() + pose_period;
                loop {
                    if pose_stop.load(Ordering::Acquire) {
                        break;
                    }
                    let now_ms = now_unix_ms();
                    if let Some(raw) = pose_fn() {
                        let ts = if raw.timestamp_ms == 0 {
                            now_ms
                        } else {
                            raw.timestamp_ms
                        };
                        let filled = interp.push_and_sample(raw, ts);
                        pose_out.store(filled);
                    } else if let Some(filled) = interp.sample(now_ms) {
                        pose_out.store(filled);
                    }
                    if !pace_until(&mut deadline, pose_period, &pose_stop) {
                        break;
                    }
                }
            })
            .expect("spawn wf-pose-500hz");

        // 2. WorldStreamer (2-5 Hz)
        let world_stop = Arc::clone(&shutdown_flag);
        let world_out = Arc::clone(&world_slot);
        let world_replay = replay.clone();
        let world_period = cfg.world_period;
        let h_world = thread::Builder::new()
            .name("wf-world-streamer".into())
            .spawn(move || {
                let mut next_ver = 0u32;
                let mut deadline = Instant::now();
                loop {
                    if world_stop.load(Ordering::Acquire) {
                        break;
                    }
                    if let Some((mut snap, dump_opt)) = world_fn(next_ver) {
                        snap.version = next_ver;
                        next_ver = next_ver.saturating_add(1);
                        world_out.store(snap);
                        if let (Some(rep), Some(dump)) = (world_replay.as_ref(), dump_opt) {
                            let _ = rep.push_world(dump);
                        }
                    }
                    deadline += world_period;
                    let now = Instant::now();
                    if deadline < now {
                        deadline = now + world_period;
                    }
                    while !world_stop.load(Ordering::Acquire) {
                        let rem = deadline.saturating_duration_since(Instant::now());
                        if rem.is_zero() {
                            break;
                        }
                        thread::sleep(rem.min(Duration::from_millis(10)));
                    }
                }
            })
            .expect("spawn wf-world-streamer");

        // 3. BrainRunner (20 Hz)
        let brain_stop = Arc::clone(&shutdown_flag);
        let brain_pose = Arc::clone(&pose_slot);
        let brain_world = Arc::clone(&world_slot);
        let brain_dir = Arc::clone(&directive_slot);
        let brain_stats_out = Arc::clone(&brain_stats_slot);
        let brain_replay = replay;
        let brain_period = cfg.brain_period;
        let h_brain = thread::Builder::new()
            .name("wf-brain-20hz".into())
            .spawn(move || {
                let mut prev_tick: Option<Instant> = None;
                let mut deadline = Instant::now() + brain_period;
                let mut dt_samples: Vec<f32> = Vec::with_capacity(512);
                let mut stats = LoopTimingStats::default();
                let mut cached_world = brain_world.load();
                let mut world_seq = 0u64;
                let nominal_dt_s = brain_period.as_secs_f32();

                loop {
                    if brain_stop.load(Ordering::Acquire) {
                        break;
                    }
                    let tick_now = Instant::now();
                    let dt_s = if let Some(prev) = prev_tick {
                        let dt_ms = (tick_now - prev).as_secs_f32() * 1000.0;
                        stats.ticks += 1;
                        stats.max_dt_ms = stats.max_dt_ms.max(dt_ms);
                        if dt_ms > 55.0 {
                            stats.overruns_55ms += 1;
                        }
                        if dt_samples.len() >= 1024 {
                            dt_samples.remove(0);
                        }
                        dt_samples.push(dt_ms);
                        stats.p99_dt_ms = percentile_99(&dt_samples);
                        brain_stats_out.store(stats);
                        (dt_ms * 0.001).clamp(0.001, 0.25)
                    } else {
                        nominal_dt_s
                    };
                    prev_tick = Some(tick_now);

                    let pose = brain_pose.load();
                    if let Some(newer_world) = brain_world.load_if_newer(&mut world_seq) {
                        cached_world = newer_world;
                    }
                    let out = brain_fn(&pose, &cached_world, dt_s);
                    brain_dir.store(out.directive);

                    if let Some(rep) = brain_replay.as_ref() {
                        let mut assigned_route_ver = None;
                        if let Some(rt) = out.route_update {
                            assigned_route_ver = rep.push_route(rt);
                        }
                        if let Some(mut fr) = out.decision_frame {
                            if let Some(rv) = assigned_route_ver {
                                fr.route_version = rv;
                            }
                            let _ = rep.try_push_frame(fr);
                        }
                    }

                    if !pace_until(&mut deadline, brain_period, &brain_stop) {
                        break;
                    }
                }
            })
            .expect("spawn wf-brain-20hz");

        // 4. HardwareExecutor (250 Hz)
        let exec_stop = Arc::clone(&shutdown_flag);
        let exec_auto = Arc::clone(&autopilot_enabled);
        let exec_cancel = Arc::clone(&run_cancelled);
        let exec_world = Arc::clone(&world_slot);
        let exec_dir = Arc::clone(&directive_slot);
        let exec_period = cfg.executor_period;
        let h_exec = thread::Builder::new()
            .name("wf-executor-250hz".into())
            .spawn(move || {
                let mut guard = FocusGuard::new();
                let mut cached_world = exec_world.load();
                let mut world_seq = 0u64;
                let mut cached_dir = exec_dir.load();
                let mut dir_seq = 0u64;
                let mut deadline = Instant::now() + exec_period;

                loop {
                    if exec_stop.load(Ordering::Acquire) {
                        break;
                    }
                    let (window_focused, window_minimized) = focus_fn();
                    let status = FocusStatus {
                        window_focused,
                        window_minimized,
                        autopilot_enabled: exec_auto.load(Ordering::Acquire),
                        run_cancelled: exec_cancel.load(Ordering::Acquire),
                    };
                    if let Some(w) = exec_world.load_if_newer(&mut world_seq) {
                        cached_world = w;
                    }
                    if let Some(d) = exec_dir.load_if_newer(&mut dir_seq) {
                        cached_dir = d;
                    }
                    guard.step(
                        status,
                        &cached_dir,
                        cached_world.window_rect,
                        &mut input_backend,
                    );

                    if !pace_until(&mut deadline, exec_period, &exec_stop) {
                        break;
                    }
                }
                // Guaranteed hardware release on loop exit.
                guard.release_all(&mut input_backend);
            })
            .expect("spawn wf-executor-250hz");

        Self {
            shutdown_flag,
            autopilot_enabled,
            run_cancelled,
            pose_slot,
            world_slot,
            directive_slot,
            brain_stats_slot,
            handles: Mutex::new(vec![h_pose, h_world, h_brain, h_exec]),
        }
    }

    pub fn set_autopilot_enabled(&self, enabled: bool) {
        self.autopilot_enabled.store(enabled, Ordering::Release);
    }

    pub fn set_run_cancelled(&self, cancelled: bool) {
        self.run_cancelled.store(cancelled, Ordering::Release);
    }

    pub fn brain_stats(&self) -> LoopTimingStats {
        *self.brain_stats_slot.load()
    }

    pub fn pose_slot(&self) -> &Arc<ArcSlot<FastPose>> {
        &self.pose_slot
    }

    pub fn world_slot(&self) -> &Arc<ArcSlot<WorldSnapshot>> {
        &self.world_slot
    }

    pub fn directive_slot(&self) -> &Arc<ArcSlot<ControlDirective>> {
        &self.directive_slot
    }

    pub fn shutdown(self) {
        self.shutdown_inner();
    }

    fn shutdown_inner(&self) {
        self.shutdown_flag.store(true, Ordering::Release);
        let handles: Vec<JoinHandle<()>> = std::mem::take(
            &mut *self.handles.lock().unwrap_or_else(|e| e.into_inner()),
        );
        for h in handles {
            let _ = h.join();
        }
    }
}

impl Drop for RuntimeCoordinator {
    fn drop(&mut self) {
        self.shutdown_inner();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nav::NavSnap;
    use wf_replay::async_writer::AsyncReplayWriter;
    use wf_replay::replay::ReplayStore;

    #[test]
    fn focus_guard_releases_all_held_keys_and_buttons_within_one_tick() {
        let rec = RecordingInputBackend::default();
        let state = Arc::clone(&rec.state);
        let mut guard = FocusGuard::new();
        let mut backend = rec;

        let active_dir = ControlDirective {
            active: true,
            scans_down: vec![0x11, 0x2A, 0x39], // W + Shift + Space
            lmb: true,
            rmb: true,
            ..Default::default()
        };
        let focused = FocusStatus {
            window_focused: true,
            window_minimized: false,
            autopilot_enabled: true,
            run_cancelled: false,
        };
        guard.step(focused, &active_dir, [0, 0, 1920, 1080], &mut backend);
        {
            let s = state.lock().unwrap();
            assert_eq!(s.held_scans, vec![0x11, 0x2A, 0x39]);
            assert!(s.lmb_down && s.rmb_down);
        }

        // Losing foreground focus must release every held scan code and mouse button in 1 tick.
        let unfocused = FocusStatus {
            window_focused: false,
            ..focused
        };
        guard.step(unfocused, &active_dir, [0, 0, 1920, 1080], &mut backend);
        {
            let s = state.lock().unwrap();
            assert!(
                s.held_scans.is_empty(),
                "held scans not released: {:?}",
                s.held_scans
            );
            assert!(!s.lmb_down && !s.rmb_down, "mouse buttons not released");
        }
        assert_eq!(guard.emergency_releases(), 1);

        // Re-focusing then minimizing or cancelling also releases immediately.
        guard.step(focused, &active_dir, [0, 0, 1920, 1080], &mut backend);
        assert_eq!(state.lock().unwrap().held_scans.len(), 3);
        guard.step(
            FocusStatus {
                window_minimized: true,
                ..focused
            },
            &active_dir,
            [0, 0, 1920, 1080],
            &mut backend,
        );
        assert!(state.lock().unwrap().held_scans.is_empty());
        assert_eq!(guard.emergency_releases(), 2);
    }

    #[test]
    fn brain_runner_20hz_stays_within_55ms_budget_under_250ms_world_rebuild_and_multimb_replay_flush() {
        let tmp = std::env::temp_dir().join(format!(
            "wf_runtime_budget_{}_{}",
            std::process::id(),
            now_unix_ms()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        let replay_writer = AsyncReplayWriter::new(&tmp);
        assert!(replay_writer.start_run("budget_run_01", "Budget Test", "tas"));
        let replay_sender = replay_writer.sender();

        let focused = Arc::new(AtomicBool::new(true));
        let focused_exec = Arc::clone(&focused);
        let rec = RecordingInputBackend::default();
        let rec_state = Arc::clone(&rec.state);

        // Pre-build a multi-megabyte SceneDump (~2.2 MB serialized) to flush concurrently.
        let mut wfn2 = Vec::new();
        wfn2.extend_from_slice(b"WFN2");
        for _ in 0..13 {
            wfn2.extend_from_slice(&0u32.to_le_bytes());
        }
        let nav_snap = NavSnap::from_bytes(&wfn2).unwrap();
        let heavy_route_pts = vec![[12.345f32, 1.5, -45.678]; 80_000];
        let heavy_route_jumps = vec![false; 80_000];

        let t0 = Instant::now();
        let coord = RuntimeCoordinator::spawn(
            RuntimeConfig::default(),
            move || {
                let mut p = FastPose::default();
                p.timestamp_ms = t0.elapsed().as_millis() as u64;
                p.player_pos = [p.timestamp_ms as f32 * 0.01, 0.0, 0.0];
                Some(p)
            },
            move |ver| {
                // Simulate heavy 250 ms Static World Collision BVH rebuild + multi-MB SceneDump flush!
                thread::sleep(Duration::from_millis(250));
                let dump = SceneDump {
                    name: format!("heavy_world_v{ver}"),
                    tile_id: Some("tile_heavy".into()),
                    incident_kind: None,
                    ts_ms: 1_700_000_000_000 + ver as u64 * 250,
                    player: [0.0, 0.0, 0.0],
                    matrix: [
                        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0,
                        1.0,
                    ],
                    phase: "Capture".into(),
                    nav: nav_snap.clone(),
                    collision: None,
                    view: None,
                    visual: None,
                    route_pts: heavy_route_pts.clone(),
                    route_jumps: heavy_route_jumps.clone(),
                    stop: Some([50.0, 0.0, 0.0]),
                    trace_samples: Vec::new(),
                    dynamic_obstacles: Vec::new(),
                    interactive_barriers: Vec::new(),
                };
                Some((
                    WorldSnapshot {
                        version: ver,
                        window_focused: true,
                        window_rect: [0, 0, 1920, 1080],
                        ..Default::default()
                    },
                    Some(dump),
                ))
            },
            move |pose, world, _dt_s| BrainStepOutput {
                directive: ControlDirective {
                    active: true,
                    scans_down: vec![0x11, 0x2A], // W + Shift
                    lmb: true,
                    timestamp_ms: pose.timestamp_ms,
                    seq: world.version as u64,
                    ..Default::default()
                },
                route_update: None,
                decision_frame: Some(DecisionFrame {
                    t_ms: pose.timestamp_ms as u32,
                    ts_ms: 1_700_000_000_000 + pose.timestamp_ms,
                    world_version: world.version,
                    player: pose.player_pos,
                    speed: 12.0,
                    action: "Sprint".into(),
                    phase: "Capture".into(),
                    ..Default::default()
                }),
            },
            move || (focused_exec.load(Ordering::Acquire), false),
            rec,
            Some(replay_sender),
        );

        // Run all 4 loops concurrently for ~650 ms (>= 11 BrainRunner 20 Hz ticks + 2 heavy 250 ms world rebuilds).
        thread::sleep(Duration::from_millis(650));

        // Verify live executor holds inputs while focused, then drop focus and confirm release within <= 15 ms.
        assert!(!rec_state.lock().unwrap().held_scans.is_empty());
        focused.store(false, Ordering::Release);
        thread::sleep(Duration::from_millis(15));
        {
            let s = rec_state.lock().unwrap();
            assert!(
                s.held_scans.is_empty() && !s.lmb_down,
                "live 250 Hz HardwareExecutor must release all held inputs immediately on focus loss"
            );
        }

        let stats = coord.brain_stats();
        coord.shutdown();
        assert!(replay_writer.finish_run("mission_complete"));
        let meta = replay_writer
            .shutdown()
            .expect("replay shutdown")
            .expect("finalized meta");

        assert!(
            stats.ticks >= 10,
            "expected >= 10 BrainRunner ticks at 20 Hz in 650 ms, got {}",
            stats.ticks
        );
        assert!(
            stats.max_dt_ms <= 55.0,
            "BrainRunner max_dt_ms {:.2} ms exceeded 55.0 ms budget under 250 ms WorldStreamer stall",
            stats.max_dt_ms
        );
        assert!(
            stats.p99_dt_ms <= 52.0,
            "BrainRunner p99_dt_ms {:.2} ms exceeded 52.0 ms budget",
            stats.p99_dt_ms
        );
        assert!(meta.finalized);
        assert!(meta.world_versions >= 1);

        let loaded = ReplayStore::load(&tmp.join("budget_run_01")).expect("load streamed replay");
        assert!(!loaded.worlds.is_empty());
        assert!(loaded.frames.len() >= 10);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}

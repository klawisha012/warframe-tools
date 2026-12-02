//! Non-blocking bounded SPSC/MPSC `Run Replay` background writer seam (Ticket #60).

use crate::replay::{DecisionFrame, FinishContext, ReplayMeta, ReplayWriter, RouteSnapshot};
use crate::scene::SceneDump;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

const DEFAULT_FRAME_CAPACITY: usize = 2048;
const DEFAULT_CTRL_CAPACITY: usize = 512;

/// Structured incident attached to an active `Run Replay` without stalling the control loop.
#[derive(Clone)]
pub struct IncidentRecord {
    pub kind: String,
    pub detail: String,
    pub t_ms: u32,
    pub player: [f32; 3],
    pub scene: Option<Box<SceneDump>>,
}

impl std::fmt::Debug for IncidentRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IncidentRecord")
            .field("kind", &self.kind)
            .field("detail", &self.detail)
            .field("t_ms", &self.t_ms)
            .field("player", &self.player)
            .field("has_scene", &self.scene.is_some())
            .finish()
    }
}

/// Asynchronous event submitted from runtime loops into `AsyncReplayWriter`.
#[derive(Clone)]
pub enum ReplayEvent {
    StartRun {
        id: String,
        label: String,
        loadout: String,
    },
    DecisionTick(DecisionFrame),
    RouteUpdate(RouteSnapshot),
    WorldSnapshot(Box<SceneDump>),
    Incident(IncidentRecord),
    FinishRun {
        stop_reason: String,
        ctx: FinishContext,
    },
    FlushAndClose,
}

impl std::fmt::Debug for ReplayEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StartRun { id, label, loadout } => f
                .debug_struct("StartRun")
                .field("id", id)
                .field("label", label)
                .field("loadout", loadout)
                .finish(),
            Self::DecisionTick(fr) => f.debug_tuple("DecisionTick").field(&fr.t_ms).finish(),
            Self::RouteUpdate(rt) => f.debug_tuple("RouteUpdate").field(&rt.version).finish(),
            Self::WorldSnapshot(w) => f.debug_tuple("WorldSnapshot").field(&w.name).finish(),
            Self::Incident(inc) => f.debug_tuple("Incident").field(inc).finish(),
            Self::FinishRun { stop_reason, ctx } => f
                .debug_struct("FinishRun")
                .field("stop_reason", stop_reason)
                .field("ctx", ctx)
                .finish(),
            Self::FlushAndClose => write!(f, "FlushAndClose"),
        }
    }
}

struct SharedCounters {
    next_seq: AtomicU64,
    dropped_frames: AtomicU64,
    world_count: AtomicU32,
    route_count: AtomicU32,
    recording: AtomicBool,
}

impl Default for SharedCounters {
    fn default() -> Self {
        Self {
            next_seq: AtomicU64::new(0),
            dropped_frames: AtomicU64::new(0),
            world_count: AtomicU32::new(0),
            route_count: AtomicU32::new(0),
            recording: AtomicBool::new(false),
        }
    }
}

/// Cloneable lock-free producer handle for submitting `ReplayEvent`s from multiple threads.
#[derive(Clone)]
pub struct ReplaySender {
    ctrl_tx: SyncSender<(u64, ReplayEvent)>,
    frame_tx: SyncSender<(u64, DecisionFrame)>,
    wake_tx: SyncSender<()>,
    counters: Arc<SharedCounters>,
}

impl ReplaySender {
    #[inline]
    fn notify(&self) {
        let _ = self.wake_tx.try_send(());
    }

    pub fn try_send(&self, event: ReplayEvent) -> bool {
        match event {
            ReplayEvent::DecisionTick(frame) => {
                let seq = self.counters.next_seq.fetch_add(1, Ordering::Relaxed);
                match self.frame_tx.try_send((seq, frame)) {
                    Ok(()) => {
                        self.notify();
                        true
                    }
                    Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {
                        self.counters.dropped_frames.fetch_add(1, Ordering::Relaxed);
                        false
                    }
                }
            }
            other => {
                match &other {
                    ReplayEvent::StartRun { .. } => {
                        self.counters.world_count.store(0, Ordering::Release);
                        self.counters.route_count.store(0, Ordering::Release);
                        self.counters.recording.store(true, Ordering::Release);
                    }
                    ReplayEvent::FinishRun { .. } | ReplayEvent::FlushAndClose => {
                        self.counters.recording.store(false, Ordering::Release);
                    }
                    _ => {}
                }
                let seq = self.counters.next_seq.fetch_add(1, Ordering::Relaxed);
                match self.ctrl_tx.try_send((seq, other)) {
                    Ok(()) => {
                        self.notify();
                        true
                    }
                    Err(_) => false,
                }
            }
        }
    }

    pub fn start_run(&self, id: &str, label: &str, loadout: &str) -> bool {
        self.try_send(ReplayEvent::StartRun {
            id: id.to_owned(),
            label: label.to_owned(),
            loadout: loadout.to_owned(),
        })
    }

    pub fn try_push_frame(&self, frame: DecisionFrame) -> bool {
        self.try_send(ReplayEvent::DecisionTick(frame))
    }

    pub fn push_route(&self, route: RouteSnapshot) -> Option<u32> {
        let ver = self.counters.route_count.fetch_add(1, Ordering::AcqRel);
        if self.try_send(ReplayEvent::RouteUpdate(route)) {
            Some(ver)
        } else {
            self.counters.route_count.fetch_sub(1, Ordering::AcqRel);
            None
        }
    }

    pub fn push_world(&self, dump: SceneDump) -> Option<u32> {
        let ver = self.counters.world_count.fetch_add(1, Ordering::AcqRel);
        if self.try_send(ReplayEvent::WorldSnapshot(Box::new(dump))) {
            Some(ver)
        } else {
            self.counters.world_count.fetch_sub(1, Ordering::AcqRel);
            None
        }
    }

    pub fn push_incident(&self, incident: IncidentRecord) -> bool {
        self.try_send(ReplayEvent::Incident(incident))
    }

    pub fn finish_run(&self, stop_reason: &str) -> bool {
        self.finish_run_with(stop_reason, FinishContext::default())
    }

    pub fn finish_run_with(&self, stop_reason: &str, ctx: FinishContext) -> bool {
        self.try_send(ReplayEvent::FinishRun {
            stop_reason: stop_reason.to_owned(),
            ctx,
        })
    }

    pub fn dropped_frames(&self) -> u64 {
        self.counters.dropped_frames.load(Ordering::Relaxed)
    }

    pub fn current_world_version(&self) -> u32 {
        self.counters.world_count.load(Ordering::Acquire).saturating_sub(1)
    }

    pub fn current_route_version(&self) -> u32 {
        self.counters.route_count.load(Ordering::Acquire).saturating_sub(1)
    }

    pub fn is_recording(&self) -> bool {
        self.counters.recording.load(Ordering::Acquire)
    }
}

/// Bounded non-blocking background `Run Replay` writer owning a dedicated disk worker thread.
pub struct AsyncReplayWriter {
    sender: ReplaySender,
    worker: Mutex<Option<JoinHandle<Result<Option<ReplayMeta>, String>>>>,
}

impl AsyncReplayWriter {
    pub fn new(store_root: impl Into<PathBuf>) -> Self {
        Self::with_capacity(store_root, DEFAULT_FRAME_CAPACITY)
    }

    pub fn with_capacity(store_root: impl Into<PathBuf>, frame_capacity: usize) -> Self {
        Self::spawn_worker(store_root.into(), frame_capacity.max(1), Duration::ZERO)
    }

    #[cfg(test)]
    fn with_slow_consumer_for_test(
        store_root: impl Into<PathBuf>,
        frame_capacity: usize,
        per_frame_delay: Duration,
    ) -> Self {
        Self::spawn_worker(store_root.into(), frame_capacity.max(1), per_frame_delay)
    }

    fn spawn_worker(
        store_root: PathBuf,
        frame_capacity: usize,
        per_frame_delay: Duration,
    ) -> Self {
        let (ctrl_tx, ctrl_rx) = mpsc::sync_channel(DEFAULT_CTRL_CAPACITY);
        let (frame_tx, frame_rx) = mpsc::sync_channel(frame_capacity);
        let (wake_tx, wake_rx) = mpsc::sync_channel(1);
        let counters = Arc::new(SharedCounters::default());

        let handle = thread::Builder::new()
            .name("wf-replay-writer".into())
            .spawn(move || worker_loop(store_root, ctrl_rx, frame_rx, wake_rx, per_frame_delay))
            .expect("spawn wf-replay-writer thread");

        Self {
            sender: ReplaySender {
                ctrl_tx,
                frame_tx,
                wake_tx,
                counters,
            },
            worker: Mutex::new(Some(handle)),
        }
    }

    pub fn sender(&self) -> ReplaySender {
        self.sender.clone()
    }

    pub fn try_send(&self, event: ReplayEvent) -> bool {
        self.sender.try_send(event)
    }

    pub fn start_run(&self, id: &str, label: &str, loadout: &str) -> bool {
        self.sender.start_run(id, label, loadout)
    }

    pub fn try_push_frame(&self, frame: DecisionFrame) -> bool {
        self.sender.try_push_frame(frame)
    }

    pub fn push_route(&self, route: RouteSnapshot) -> Option<u32> {
        self.sender.push_route(route)
    }

    pub fn push_world(&self, dump: SceneDump) -> Option<u32> {
        self.sender.push_world(dump)
    }

    pub fn push_incident(&self, incident: IncidentRecord) -> bool {
        self.sender.push_incident(incident)
    }

    pub fn finish_run(&self, stop_reason: &str) -> bool {
        self.sender.finish_run(stop_reason)
    }

    pub fn finish_run_with(&self, stop_reason: &str, ctx: FinishContext) -> bool {
        self.sender.finish_run_with(stop_reason, ctx)
    }

    pub fn dropped_frames(&self) -> u64 {
        self.sender.dropped_frames()
    }

    pub fn current_world_version(&self) -> u32 {
        self.sender.current_world_version()
    }

    pub fn current_route_version(&self) -> u32 {
        self.sender.current_route_version()
    }

    pub fn is_recording(&self) -> bool {
        self.sender.is_recording()
    }

    pub fn shutdown(self) -> Result<Option<ReplayMeta>, String> {
        let _ = self.sender.try_send(ReplayEvent::FlushAndClose);
        let handle = self
            .worker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        match handle {
            Some(h) => h.join().map_err(|_| "AsyncReplayWriter worker panicked".to_owned())?,
            None => Ok(None),
        }
    }
}

impl Drop for AsyncReplayWriter {
    fn drop(&mut self) {
        if let Some(h) = self
            .worker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = self.sender.try_send(ReplayEvent::FlushAndClose);
            let _ = h.join();
        }
    }
}

fn worker_loop(
    store_root: PathBuf,
    ctrl_rx: Receiver<(u64, ReplayEvent)>,
    frame_rx: Receiver<(u64, DecisionFrame)>,
    wake_rx: Receiver<()>,
    per_frame_delay: Duration,
) -> Result<Option<ReplayMeta>, String> {
    let mut active: Option<ReplayWriter> = None;
    let mut last_meta: Option<ReplayMeta> = None;
    let mut last_err: Option<String> = None;
    let mut incident_idx = 0u32;
    let mut saw_incident = false;
    let mut peek_ctrl: Option<(u64, ReplayEvent)> = None;
    let mut peek_frame: Option<(u64, DecisionFrame)> = None;

    loop {
        if peek_ctrl.is_none() {
            peek_ctrl = ctrl_rx.try_recv().ok();
        }
        if peek_frame.is_none() {
            peek_frame = frame_rx.try_recv().ok();
        }

        let take_ctrl = match (&peek_ctrl, &peek_frame) {
            (Some((cs, _)), Some((fs, _))) => cs <= fs,
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (None, None) => {
                match wake_rx.recv_timeout(Duration::from_millis(250)) {
                    Ok(()) | Err(mpsc::RecvTimeoutError::Timeout) => {
                        if let Some(w) = active.as_mut() {
                            let _ = w.flush();
                        }
                        continue;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        if ctrl_rx.try_recv().is_err() && frame_rx.try_recv().is_err() {
                            break;
                        }
                        continue;
                    }
                }
            }
        };

        if !take_ctrl {
            let (_, frame) = peek_frame.take().unwrap();
            if !per_frame_delay.is_zero() {
                thread::sleep(per_frame_delay);
            }
            if let Some(w) = active.as_mut() {
                if let Err(e) = w.push_frame(frame) {
                    last_err = Some(e);
                }
            }
            continue;
        }

        let (ctrl_seq, ev) = peek_ctrl.take().unwrap();
        // Drain any cross-thread frames stamped earlier than a terminal control event.
        if matches!(ev, ReplayEvent::FinishRun { .. } | ReplayEvent::FlushAndClose) {
            while let Some((_, fr)) = peek_frame
                .take()
                .or_else(|| frame_rx.try_recv().ok())
                .filter(|(fs, _)| *fs < ctrl_seq)
            {
                if !per_frame_delay.is_zero() {
                    thread::sleep(per_frame_delay);
                }
                if let Some(w) = active.as_mut() {
                    if let Err(e) = w.push_frame(fr) {
                        last_err = Some(e);
                    }
                }
            }
        }

        match ev {
            ReplayEvent::StartRun { id, label, loadout } => {
                if let Some(prev) = active.take() {
                    let _ = prev.finish("interrupted_by_new_run");
                }
                incident_idx = 0;
                saw_incident = false;
                match ReplayWriter::create(&store_root, &id, &label, &loadout) {
                    Ok(w) => active = Some(w),
                    Err(e) => {
                        eprintln!("[wf-replay] StartRun '{id}' failed: {e}");
                        last_err = Some(e);
                    }
                }
            }
            ReplayEvent::DecisionTick(frame) => {
                if let Some(w) = active.as_mut() {
                    if let Err(e) = w.push_frame(frame) {
                        eprintln!("[wf-replay] push_frame failed: {e}");
                        last_err = Some(e);
                    }
                }
            }
            ReplayEvent::RouteUpdate(route) => {
                if let Some(w) = active.as_mut() {
                    if let Err(e) = w.push_route(route) {
                        eprintln!("[wf-replay] push_route failed: {e}");
                        last_err = Some(e);
                    }
                }
            }
            ReplayEvent::WorldSnapshot(dump) => {
                if let Some(w) = active.as_mut() {
                    if let Err(e) = w.write_world(&dump) {
                        eprintln!("[wf-replay] write_world failed: {e}");
                        last_err = Some(e);
                    }
                }
            }
            ReplayEvent::Incident(mut inc) => {
                saw_incident = true;
                if let Some(w) = active.as_ref() {
                    let line = serde_json::json!({
                        "idx": incident_idx,
                        "t_ms": inc.t_ms,
                        "kind": inc.kind,
                        "detail": inc.detail,
                        "player": inc.player,
                    });
                    if let Ok(mut f) = OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(w.dir().join("incidents.jsonl"))
                    {
                        let _ = writeln!(f, "{line}");
                    }
                    if let Some(mut scene) = inc.scene.take() {
                        scene.incident_kind = Some(inc.kind);
                        let _ = scene.save(&w.dir().join(format!("incident_{incident_idx}.wfs")));
                    }
                    incident_idx += 1;
                }
            }
            ReplayEvent::FinishRun { stop_reason, mut ctx } => {
                if saw_incident && ctx.anomaly.is_none() {
                    ctx.anomaly = Some(true);
                }
                if let Some(w) = active.take() {
                    match w.finish_with(&stop_reason, ctx) {
                        Ok(meta) => last_meta = Some(meta),
                        Err(e) => last_err = Some(e),
                    }
                }
                saw_incident = false;
            }
            ReplayEvent::FlushAndClose => {
                if let Some(w) = active.take() {
                    let mut ctx = FinishContext::default();
                    if saw_incident {
                        ctx.anomaly = Some(true);
                    }
                    match w.finish_with("shutdown", ctx) {
                        Ok(meta) => last_meta = Some(meta),
                        Err(e) => last_err = Some(e),
                    }
                }
                break;
            }
        }
    }

    if let Some(e) = last_err {
        if last_meta.is_none() {
            return Err(e);
        }
    }
    Ok(last_meta)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Geometry;
    use crate::replay::{
        aggregate_batch, analyze_frames, analyze_replay_dir, now_unix_ms, sector_id_for_pos,
        ReplayStore,
    };
    use std::path::Path;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "wf_async_replay_{tag}_{}_{}",
            std::process::id(),
            now_unix_ms()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn minimal_scene(name: &str) -> SceneDump {
        let coll = Geometry::from_tris(vec![[[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 0.0, 10.0]]]);
        SceneDump {
            name: name.to_owned(),
            sector_id: Some("sec_0_0".into()),
            incident_kind: None,
            ts_ms: 1_700_000_000_000,
            player: [1.0, 2.0, 3.0],
            matrix: [
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
            ],
            phase: "Capture".into(),
            collision: Some(coll.export_snap()),
            view: None,
            visual: None,
            route_pts: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
            route_jumps: vec![false, false],
            stop: Some([10.0, 0.0, 0.0]),
            trace_samples: Vec::new(),
            dynamic_obstacles: Vec::new(),
            interactive_barriers: Vec::new(),
        }
    }

    #[test]
    fn async_writer_roundtrip_streams_world_route_frames_and_flushes_meta() {
        let root = temp_dir("roundtrip");
        let writer = AsyncReplayWriter::new(&root);
        assert!(writer.start_run("run_async_01", "Async Test", "tas"));

        let wv = writer.push_world(minimal_scene("w0")).expect("push_world");
        assert_eq!(wv, 0);
        let rv = writer
            .push_route(RouteSnapshot {
                rebuild_reason: "initial".into(),
                pts: vec![[0.0, 0.0, 0.0], [12.0, 0.0, 5.0]],
                jumps: vec![false, false],
                stop: Some([12.0, 0.0, 5.0]),
                ..Default::default()
            })
            .expect("push_route");
        assert_eq!(rv, 0);

        for i in 0..5u32 {
            assert!(writer.try_push_frame(DecisionFrame {
                t_ms: (i + 1) * 50,
                ts_ms: 1_700_000_000_000 + (i as u64 + 1) * 50,
                world_version: wv,
                route_version: rv,
                player: [i as f32 * 2.0, 0.0, 0.0],
                speed: 14.0,
                action: "BulletJump".into(),
                phase: "Захват".into(),
                sector_id: "tile_01".into(),
                ..Default::default()
            }));
        }

        assert!(writer.push_incident(IncidentRecord {
            kind: "wall_pin".into(),
            detail: "corner clip".into(),
            t_ms: 250,
            player: [8.0, 0.0, 0.0],
            scene: None,
        }));
        assert!(writer.finish_run("mission_complete"));

        let meta = writer
            .shutdown()
            .expect("clean shutdown")
            .expect("finalized ReplayMeta");
        assert!(meta.finalized);
        assert_eq!(meta.stop_reason, "mission_complete");
        assert_eq!(meta.frames, 5);
        assert_eq!(meta.world_versions, 1);
        assert!(meta.anomaly, "incident should flag anomaly protection");

        let run_dir: &Path = &root.join("run_async_01");
        let loaded = ReplayStore::load(run_dir).expect("ReplayStore::load");
        assert!(loaded.meta.finalized);
        assert_eq!(loaded.worlds.len(), 1);
        assert_eq!(loaded.routes.len(), 1);
        assert_eq!(loaded.frames.len(), 5);
        assert_eq!(loaded.frames[4].player, [8.0, 0.0, 0.0]);
        assert!(run_dir.join("incidents.jsonl").exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn try_push_frame_stays_under_50us_and_preserves_world_and_finish_under_slow_consumer() {
        let root = temp_dir("slow_consumer");
        let writer =
            AsyncReplayWriter::with_slow_consumer_for_test(&root, 4, Duration::from_millis(25));
        assert!(writer.start_run("run_slow_01", "Slow Consumer", "tas"));
        // Give worker a moment to pick up StartRun and enter its first slow frame sleep.
        let _ = writer.try_push_frame(DecisionFrame {
            t_ms: 10,
            action: "Warmup".into(),
            ..Default::default()
        });
        thread::sleep(Duration::from_millis(5));

        let mut max_call_ns = 0u128;
        for i in 0..32u32 {
            let frame = DecisionFrame {
                t_ms: 50 + i * 50,
                player: [i as f32, 0.0, 0.0],
                action: "Sprint".into(),
                ..Default::default()
            };
            let t0 = std::time::Instant::now();
            let _ = writer.try_push_frame(frame);
            let elapsed_ns = t0.elapsed().as_nanos();
            max_call_ns = max_call_ns.max(elapsed_ns);
        }

        assert!(
            max_call_ns < 50_000,
            "try_push_frame exceeded 50 us budget: {} ns",
            max_call_ns
        );
        assert!(
            writer.dropped_frames() > 0,
            "expected bounded queue to drop frames under slow consumer"
        );

        // Even while frame queue is saturated, control events (WorldSnapshot + FinishRun) must never drop.
        assert_eq!(writer.push_world(minimal_scene("guaranteed_world")), Some(0));
        assert!(writer.finish_run("stuck_timeout"));

        let meta = writer
            .shutdown()
            .expect("shutdown ok")
            .expect("meta finalized");
        assert!(meta.finalized);
        assert_eq!(meta.stop_reason, "stuck_timeout");
        assert_eq!(meta.world_versions, 1);
        assert!(meta.anomaly);

        let loaded = ReplayStore::load(&root.join("run_slow_01")).expect("load slow run");
        assert_eq!(loaded.worlds.len(), 1);
        assert!(!loaded.frames.is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn drop_without_explicit_shutdown_flushes_and_finalizes_active_run() {
        let root = temp_dir("drop_flush");
        {
            let writer = AsyncReplayWriter::new(&root);
            assert!(writer.start_run("run_drop_01", "Drop Test", "tas"));
            assert!(writer.try_push_frame(DecisionFrame {
                t_ms: 100,
                player: [3.0, 0.0, 4.0],
                action: "Slide".into(),
                ..Default::default()
            }));
        }
        let loaded = ReplayStore::load(&root.join("run_drop_01")).expect("load dropped run");
        assert!(loaded.meta.finalized);
        assert_eq!(loaded.meta.stop_reason, "shutdown");
        assert_eq!(loaded.frames.len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn seam2_wfs3_async_roundtrip_hotspot_sectors_and_route_version_continuity() {
        let root = temp_dir("seam2_wfs3");
        let writer = AsyncReplayWriter::new(&root);
        assert!(writer.start_run("run_seam2", "Seam 2 WFS3", "tas"));

        let w0 = writer.push_world(minimal_scene("sector_world_0")).expect("push_world 0");
        assert_eq!(w0, 0);

        let r0 = writer
            .push_route(RouteSnapshot {
                rebuild_reason: "initial".into(),
                pts: vec![[0.0, 0.0, 0.0], [40.0, 0.0, 0.0]],
                jumps: vec![false, false],
                stop: Some([40.0, 0.0, 0.0]),
                ..Default::default()
            })
            .expect("route 0");
        assert_eq!(r0, 0);

        // 0..2s: fast travel in sec_0_0 on route v0
        for i in 0..20u32 {
            let pos = [i as f32 * 1.5, 0.0, 4.0];
            assert!(writer.try_push_frame(DecisionFrame {
                t_ms: i * 100,
                ts_ms: 1_700_000_000_000 + i as u64 * 100,
                world_version: w0,
                route_version: r0,
                player: pos,
                speed: 15.0,
                phase: "Захват: эвакуация".into(),
                sector_id: sector_id_for_pos(pos),
                action: "BulletJump".into(),
                ..Default::default()
            }));
        }

        // Route v1 rebuild: 2..6s wall_pin stall in explicit 3D sector sec_1_0 (x=40, z=5)
        let r1 = writer
            .push_route(RouteSnapshot {
                rebuild_reason: "corridor_replan".into(),
                pts: vec![[40.0, 0.0, 5.0], [-10.0, 0.0, 70.0]],
                jumps: vec![false, false],
                stop: Some([-10.0, 0.0, 70.0]),
                ..Default::default()
            })
            .expect("route 1");
        assert_eq!(r1, 1);
        for i in 20..60u32 {
            let pos = [40.0, 1.0, 5.0];
            assert!(writer.try_push_frame(DecisionFrame {
                t_ms: i * 100,
                ts_ms: 1_700_000_000_000 + i as u64 * 100,
                world_version: w0,
                route_version: r1,
                player: pos,
                speed: 0.3,
                close_block: true,
                phase: "Захват: эвакуация".into(),
                sector_id: sector_id_for_pos(pos),
                action: "Sprint".into(),
                bj_reject: "wall_clip".into(),
                ..Default::default()
            }));
        }

        // Route v2 rebuild: 6..10s fast move then 10..15s oscillation stall with empty tile_id
        // at (-10, 0, 70) -> must auto-group into 3D sector sec_-1_2.
        let r2 = writer
            .push_route(RouteSnapshot {
                rebuild_reason: "detour".into(),
                pts: vec![[40.0, 0.0, 5.0], [-10.0, 0.0, 70.0]],
                jumps: vec![false, false],
                stop: Some([-10.0, 0.0, 70.0]),
                ..Default::default()
            })
            .expect("route 2");
        assert_eq!(r2, 2);
        for i in 60..100u32 {
            let k = (i - 60) as f32 / 40.0;
            let pos = [40.0 - 50.0 * k, 0.0, 5.0 + 65.0 * k];
            assert!(writer.try_push_frame(DecisionFrame {
                t_ms: i * 100,
                ts_ms: 1_700_000_000_000 + i as u64 * 100,
                world_version: w0,
                route_version: r2,
                player: pos,
                speed: 14.0,
                phase: "Захват: эвакуация".into(),
                sector_id: sector_id_for_pos(pos),
                action: "AirRoll".into(),
                ..Default::default()
            }));
        }
        for i in 100..150u32 {
            assert!(writer.try_push_frame(DecisionFrame {
                t_ms: i * 100,
                ts_ms: 1_700_000_000_000 + i as u64 * 100,
                world_version: w0,
                route_version: r2,
                player: [-10.0, 0.0, 70.0],
                speed: 0.4,
                phase: "Захват: эвакуация".into(),
                sector_id: String::new(), // tests automatic 3D sector fallback sec_-1_2
                action: "Sprint".into(),
                ..Default::default()
            }));
        }

        assert!(writer.finish_run("mission_complete"));
        let meta = writer.shutdown().expect("shutdown").expect("meta");
        assert!(meta.finalized);
        assert_eq!(meta.world_versions, 1);

        let run_dir = root.join("run_seam2");
        let raw_world = std::fs::read(run_dir.join("world.wfs")).expect("read world.wfs");
        assert_eq!(&raw_world[0..4], b"WFS3", "world.wfs must use pure-3D WFS3 magic");

        let loaded = ReplayStore::load(&run_dir).expect("ReplayStore::load");
        assert_eq!(loaded.worlds.len(), 1);
        assert!(loaded.worlds[0].collision.is_some());
        assert_eq!(loaded.routes.len(), 3);
        assert_eq!(loaded.frames.len(), 150);
        // Verify route_version continuity across all 3 route snapshots.
        assert_eq!(loaded.frames[0].route_version, 0);
        assert_eq!(loaded.frames[20].route_version, 1);
        assert_eq!(loaded.frames[60].route_version, 2);
        assert_eq!(loaded.frames[149].route_version, 2);
        let route_rebuilds: Vec<&str> = loaded
            .events
            .iter()
            .filter(|e| e.kind == "route_rebuild")
            .map(|e| e.detail.as_str())
            .collect();
        assert_eq!(route_rebuilds, vec!["route v1: corridor_replan", "route v2: detour"]);

        // HotspotAnalyzer: verify stalls grouped by 3D spatial sector sec_X_Z.
        let report = analyze_frames(&loaded.frames, &loaded.routes);
        assert_eq!(report.hotspots.len(), 2, "expected 2 stall hotspots: {:?}", report.hotspots);
        assert_eq!(report.hotspots[0].sector_id, "sec_-1_2");
        assert_eq!(report.hotspots[0].dominant_reason, "unknown_stall");
        assert_eq!(report.hotspots[1].sector_id, "sec_1_0");
        assert_eq!(report.hotspots[1].dominant_reason, "low_clearance_reject");

        let (dir_meta, dir_rep) = analyze_replay_dir(&run_dir).expect("analyze_replay_dir");
        let batch = aggregate_batch(&[(dir_meta, dir_rep)]);
        assert_eq!(batch.worst_sectors.len(), 2);
        assert_eq!(batch.worst_sectors[0].sector_id, "sec_-1_2");
        assert_eq!(batch.worst_sectors[1].sector_id, "sec_1_0");

        let _ = std::fs::remove_dir_all(&root);
    }
}

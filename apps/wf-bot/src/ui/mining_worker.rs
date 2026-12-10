//! Semi-automated **Mining Assistant** worker driven by direct Lua VM memory reading
//! (`wf_mem::mining_reader` -> `/Lotus/Interface/SpecialReticles/MiningLaserReticle.lua`).
//!
//! Zero reads / zero CPU while disabled. When enabled and LMB is held inside a focused
//! Warframe window, polls `nodes[].progression`, `gemSpot`, and `sweetSpot` at 200 Hz
//! and releases LMB via `InputLeaseOwner::UiModalOrConsole` — always stopping on
//! `gemSpot` whenever present (falling back to `sweetSpot` only on veins without `gemSpot`).

use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use wf_mem::mining_reader::{read_live_mining, MiningNodeMem, MiningSpot};
use wf_proto::MiningStateDto;

use crate::aim;
use crate::runtime::input_lease::{global_input_lease, InputLeaseOwner};
use crate::Shared;

const VK_LBUTTON: i32 = 0x01;
const POLL_INTERVAL: Duration = Duration::from_millis(5);
const IDLE_POLL_INTERVAL: Duration = Duration::from_millis(60);
const POST_RELEASE_COOLDOWN: Duration = Duration::from_millis(350);

/// Input-dispatch lead compensation (~12 ms) so narrow `gemSpot` brackets are not overshot.
const RELEASE_LEAD_SEC: f32 = 0.012;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MiningTargetKind {
    GemSpot,
    SweetSpot,
}

impl MiningTargetKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::GemSpot => "gemSpot",
            Self::SweetSpot => "sweetSpot",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MiningDecision {
    pub kind: MiningTargetKind,
    pub spot: MiningSpot,
    pub progression: f32,
    pub should_release: bool,
}

/// Always selects `gemSpot` when present; falls back to `sweetSpot` only when the vein has no `gemSpot`.
pub fn evaluate_node(node: &MiningNodeMem, velocity_per_sec: f32) -> Option<MiningDecision> {
    if node.completed || node.progression <= 0.0 {
        return None;
    }
    let (kind, spot) = if let Some(gem) = node.gem_spot {
        (MiningTargetKind::GemSpot, gem)
    } else if let Some(sweet) = node.sweet_spot {
        (MiningTargetKind::SweetSpot, sweet)
    } else {
        return None;
    };

    let center = spot.center();
    let predicted = node.progression + velocity_per_sec.max(0.0) * RELEASE_LEAD_SEC;
    let max_prog = spot.end.max(center + 0.05);
    let should_release = predicted >= center && node.progression <= max_prog;

    Some(MiningDecision {
        kind,
        spot,
        progression: node.progression,
        should_release,
    })
}

struct MiningInner {
    enabled: bool,
    state_dto: MiningStateDto,
    last_release_at: Option<Instant>,
    prev_sample: Option<(f32, Instant)>,
    started: bool,
}

impl Default for MiningInner {
    fn default() -> Self {
        Self {
            enabled: false,
            state_dto: MiningStateDto::default(),
            last_release_at: None,
            prev_sample: None,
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
        g.prev_sample = None;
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
            g.prev_sample = None;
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
        let pid = {
            let s = shared.read().unwrap_or_else(|e| e.into_inner());
            s.snapshot.as_ref().map(|snap| snap.pid)
        };
        let Some(pid) = pid else {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.prev_sample = None;
            g.state_dto.status = "Ожидание процесса Warframe...".to_owned();
            return IDLE_POLL_INTERVAL;
        };

        if !aim::game_focused(pid) {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.prev_sample = None;
            g.state_dto.status = "Ожидание фокуса окна Warframe...".to_owned();
            return IDLE_POLL_INTERVAL;
        }

        if !crate::key_down(VK_LBUTTON) {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.prev_sample = None;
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

        let snap = match read_live_mining(pid) {
            Ok(Some(s)) => s,
            Ok(None) => {
                let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                g.prev_sample = None;
                g.state_dto.last_error = None;
                g.state_dto.status = "Резак не экипирован (Lua)".to_owned();
                return IDLE_POLL_INTERVAL;
            }
            Err(e) => {
                let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                g.prev_sample = None;
                g.state_dto.last_error = Some(e);
                return IDLE_POLL_INTERVAL;
            }
        };

        let Some(node) = snap.active_node else {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.prev_sample = None;
            g.state_dto.last_error = None;
            g.state_dto.status = format!("Резак активен (точек: {})", snap.total_nodes);
            return POLL_INTERVAL;
        };

        let now = Instant::now();
        let velocity = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let vel = g
                .prev_sample
                .and_then(|(prev_p, prev_t)| {
                    let dt = now.duration_since(prev_t).as_secs_f32();
                    if dt > 1e-4 && dt < 0.25 && node.progression >= prev_p {
                        Some((node.progression - prev_p) / dt)
                    } else {
                        None
                    }
                })
                .unwrap_or(0.0);
            g.prev_sample = Some((node.progression, now));
            vel
        };

        let Some(dec) = evaluate_node(&node, velocity) else {
            return POLL_INTERVAL;
        };

        let diff_permille = ((dec.spot.center() - dec.progression) * 1000.0).round() as i32;

        if dec.should_release {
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
            g.prev_sample = None;
            g.state_dto.releases = g.state_dto.releases.saturating_add(1);
            g.state_dto.last_target_kind = Some(dec.kind.as_str().to_owned());
            g.state_dto.last_diff = Some(diff_permille);
            g.state_dto.last_error = None;
            g.state_dto.status = match dec.kind {
                MiningTargetKind::GemSpot => format!(
                    "Отпущено в gemSpot ({:.0}%)",
                    dec.progression * 100.0
                ),
                MiningTargetKind::SweetSpot => format!(
                    "Отпущено в sweetSpot ({:.0}%)",
                    dec.progression * 100.0
                ),
            };
        } else {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.state_dto.last_target_kind = Some(dec.kind.as_str().to_owned());
            g.state_dto.last_diff = Some(diff_permille);
            g.state_dto.last_error = None;
            g.state_dto.status = format!(
                "{}: {:.0}% → [{:.0}..{:.0}%]",
                dec.kind.as_str(),
                dec.progression * 100.0,
                dec.spot.start * 100.0,
                dec.spot.end * 100.0,
            );
        }

        POLL_INTERVAL
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn always_targets_gem_spot_center_even_when_passing_sweet_spot() {
        let node_in_sweet = MiningNodeMem {
            progression: 0.45,
            completed: false,
            sweet_spot: Some(MiningSpot { start: 0.35, end: 0.55 }),
            gem_spot: Some(MiningSpot { start: 0.72, end: 0.76 }),
        };
        let dec = evaluate_node(&node_in_sweet, 0.5).unwrap();
        assert_eq!(dec.kind, MiningTargetKind::GemSpot);
        assert!(!dec.should_release, "must NOT stop in sweetSpot when gemSpot exists");

        // At start of gemSpot (0.72), center is 0.74 -> wait until center.
        let node_gem_start = MiningNodeMem {
            progression: 0.72,
            ..node_in_sweet
        };
        assert!(!evaluate_node(&node_gem_start, 0.5).unwrap().should_release);

        // At center of gemSpot (0.74) -> release!
        let node_gem_center = MiningNodeMem {
            progression: 0.735,
            ..node_in_sweet
        };
        let dec_gem = evaluate_node(&node_gem_center, 0.5).unwrap();
        assert_eq!(dec_gem.kind, MiningTargetKind::GemSpot);
        assert!(dec_gem.should_release);
    }

    #[test]
    fn stops_at_center_of_sweet_spot_when_no_gem_spot() {
        let node_early = MiningNodeMem {
            progression: 0.41,
            completed: false,
            sweet_spot: Some(MiningSpot { start: 0.40, end: 0.60 }),
            gem_spot: None,
        };
        assert!(!evaluate_node(&node_early, 0.4).unwrap().should_release, "must wait for center (0.50), not stop at start (0.41)");

        let node_center = MiningNodeMem {
            progression: 0.496,
            ..node_early
        };
        let dec = evaluate_node(&node_center, 0.4).unwrap();
        assert_eq!(dec.kind, MiningTargetKind::SweetSpot);
        assert!(dec.should_release);
    }

    #[test]
    fn lead_compensation_triggers_for_scalar_gem_spot_center() {
        let node = MiningNodeMem {
            progression: 0.725,
            completed: false,
            sweet_spot: Some(MiningSpot { start: 0.35, end: 0.55 }),
            gem_spot: Some(MiningSpot { start: 0.74, end: 0.74 }),
        };
        // At 1.5 progress/sec, 12ms lead predicts 0.725 + 0.018 = 0.743 >= 0.74
        let dec = evaluate_node(&node, 1.5).unwrap();
        assert!(dec.should_release);
    }
}
